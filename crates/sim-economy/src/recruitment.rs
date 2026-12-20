use crate::{
    EconomyHost,
    equipment_inventory::{EquipmentLots, assign_named_equipment},
    equipment_refit::{
        draw_template_equipment, preferred_equipment, replenish_training_armor, template_equipment_available, upgrade_training_equipment,
    },
};
use aoww_world::DivisionOwnerMethods;
use aoww_world::{
    KINDS, Static, World,
    state::division_template::DEFAULT_TEMPLATES,
    types::{Division, DivisionKind, kit_from_basic},
};

pub const DIVISION_COST: i64 = 1500;
pub const MANPOWER_PER_DIVISION: i64 = 10_000;

pub struct RecruitmentOrder {
    pub kind: DivisionKind,
    pub template_id: u8,
    pub manpower: i64,
    equipment: [i64; KINDS],
}

pub fn quote(w: &World, st: &Static, c: usize, kind: DivisionKind, template_id: u8) -> Option<RecruitmentOrder> {
    let templates = w.training_state.templates.get(c);
    let affordable = |kind, template_id: u8| {
        let (equipment, manpower) = templates.and_then(|ts| ts.get(template_id as usize)).map_or_else(
            || (kit_from_basic([DIVISION_COST, 0, 0, 0, 0]), MANPOWER_PER_DIVISION),
            |t| (t.equipment_costs_from(&st.unit_data), t.manpower_cost_from(&st.unit_data)),
        );
        equipment
            .iter()
            .enumerate()
            .all(|(k, &qty)| template_equipment_available(w, c, template_id, k, false) >= qty)
            .then_some(RecruitmentOrder { kind, template_id, manpower, equipment })
    };
    // Only an equipment shortage allows a fallback. Manpower is checked after this choice.
    affordable(kind, template_id).or_else(|| {
        if kind == DivisionKind::Infantry {
            return None;
        }
        let fallback = templates
            .into_iter()
            .flatten()
            .enumerate()
            .skip(DEFAULT_TEMPLATES as usize)
            .find(|(_, t)| t.kind == DivisionKind::Infantry && !t.can_paradrop(&st.unit_data))
            .map_or(0, |(i, _)| aoww_types::cast::to_u8(i.min(u8::MAX as usize)));
        affordable(DivisionKind::Infantry, fallback)
    })
}

impl RecruitmentOrder {
    pub fn draw(self, w: &mut World, host: &dyn EconomyHost, c: usize) -> EquipmentLots {
        let mut lots = EquipmentLots::default();
        for (k, want) in self.equipment.into_iter().enumerate() {
            let (_, drawn) = draw_template_equipment(w, host, c, self.template_id, k, want, false);
            lots.merge(drawn);
        }
        lots
    }
}
pub fn deploy(w: &mut World, division: Division, lots: EquipmentLots) {
    assign_named_equipment(w, division.id, division.strength, lots);
    w.divisions.add_division(division);
}

/// Draw stock before testing readiness. A partially equipped queue entry keeps
/// its named lots and still advances the training clock.
pub fn advance_training(
    w: &mut World,
    host: &dyn EconomyHost,
    st: &Static,
    owner: aoww_types::CountryId,
    t: &mut crate::Training,
    mixed_armor_ready: fn(&World, &crate::DivisionTemplate, &EquipmentLots) -> bool,
) -> bool {
    let c = owner.index();
    let Some(tmpl) = w.training_state.templates.get(c).and_then(|ts| ts.get(t.template_id as usize)) else { return false };
    let need = tmpl.equipment_costs_from(&st.unit_data);
    let foreign_ok = tmpl.foreign_equipment;
    let has_armor = !tmpl.armor_needs(&st.unit_data, aoww_world::types::FULL).is_empty();
    for k in 0..KINDS {
        if k == 3 && has_armor {
            let _ = replenish_training_armor(w, host, c, t);
            continue;
        }
        let want = (need.get(k).copied().unwrap_or(0) - t.equipment.get(k).copied().unwrap_or(0)).clamp(0, i64::MAX);
        let (drawn, lots) = draw_template_equipment(w, host, c, t.template_id, k, want, foreign_ok);
        if let Some(slot) = t.equipment.get_mut(k) {
            *slot += drawn;
        }
        t.named_equipment.merge(lots);
    }
    upgrade_training_equipment(w, c, t);
    t.days_left = t.days_left.saturating_sub(1);
    if has_armor
        && let Some(tmpl) = w.training_state.templates.get(c).and_then(|ts| ts.get(t.template_id as usize))
        && !mixed_armor_ready(w, tmpl, &t.named_equipment)
    {
        return false;
    }
    t.days_left == 0
        && need.iter().enumerate().all(|(k, &required)| {
            t.equipment.get(k).copied().unwrap_or(0) >= required
                && preferred_equipment(w, owner, t.template_id, k).is_none_or(|policy| {
                    !policy.strict || policy.order().iter().map(|&id| t.named_equipment.count(id)).sum::<i64>() >= required
                })
        })
}
