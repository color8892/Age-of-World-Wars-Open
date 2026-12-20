//! The tank designs the AI makes for itself. A modular tank chassis cannot be built as a
//! category line: it needs a named design with every required module fitted. Engine procedure,
//! not a script: the AI spends army experience, like the player's designer does, on the newest
//! chassis it has researched, fitting each slot that is needed with the unlocked module that
//! gives the most combat value for its cost.
use crate::EconomyHost;
use crate::equipment_designs::{
    create_player_design_with_upgrades_and_mio, design_missing_modules, design_technology_ready, design_type_unlocked,
};
use crate::{CommandError, CountryId, EquipmentType, World};
use aoww_data::equipment::DesignPlan;
use aoww_economy::equipment_designs::EquipmentDesign;
use std::collections::BTreeMap;

/// Name prefix of the designs the AI makes; production planning manages only tank lines built on them.
pub const AI_DESIGN_PREFIX: &str = "AI ";

/// Combat value per unit of cost, in thousandths.
fn design_score(plan: &DesignPlan) -> i64 {
    let s = plan.combat_stats();
    let value = f64::from(s.soft_attack + s.hard_attack + s.defense + s.breakthrough + s.armor);
    aoww_types::cast::f64_to_i64(value * 1000.0 * 100.0 / plan.ic_cost.max(1) as f64)
}

/// The design the AI builds tanks with: ready, current, of the newest chassis, then the best value.
pub fn best_tank_design<'a>(w: &'a World, host: &dyn EconomyHost, owner: CountryId) -> Option<&'a EquipmentDesign> {
    w.equipment
        .equipment_designs
        .get(owner.index())?
        .iter()
        .filter(|d| {
            d.kind == Some(EquipmentType::Tanks)
                && d.ready
                && !d.retired
                && !d.obsolete
                && d.plan.complete
                && d.plan.ic_cost > 0
                && design_technology_ready(w, host, owner, d)
        })
        .max_by_key(|d| (w.st.equipment.year_of(&d.plan.equipment).unwrap_or(0), design_score(&d.plan), d.id))
}

/// Modules for a chassis: only what completes it, each slot filled with the best unlocked module.
fn tank_modules(w: &World, host: &dyn EconomyHost, owner: CountryId, equipment: &str) -> Option<BTreeMap<String, String>> {
    let slots = w.st.equipment.design_slots(equipment).ok()?;
    let researched = w.research.researched.get(owner.index())?;
    let modules = w.st.equipment.design_modules("");
    let resolve = |changes: &BTreeMap<String, String>| w.st.equipment.resolve_design(equipment, None, changes, &BTreeMap::new()).ok();
    let mut changes = BTreeMap::new();
    let mut plan = resolve(&changes)?;
    for (slot, categories) in &slots {
        let current = plan.modules.get(slot).map_or("empty", String::as_str);
        let usable = current == "empty" || w.st.tech.module_unlocked(researched, current);
        if plan.complete && usable {
            continue;
        }
        let mut best: Option<(&str, i64)> = None;
        for (name, category) in &modules {
            if !categories.contains(category) || !w.st.tech.module_unlocked(researched, name) {
                continue;
            }
            let mut trial = changes.clone();
            trial.insert(slot.clone(), name.clone());
            let Some(fitted) = resolve(&trial) else { continue };
            let score = design_score(&fitted);
            if best.is_none_or(|(_, top)| score > top) {
                best = Some((name, score));
            }
        }
        match best {
            Some((name, _)) => {
                changes.insert(slot.clone(), name.to_owned());
            }
            None if !usable => {
                changes.insert(slot.clone(), "empty".to_owned());
            }
            None => continue,
        }
        plan = resolve(&changes)?;
    }
    let draft = EquipmentDesign { plan: plan.clone(), ..Default::default() };
    (plan.complete && design_missing_modules(w, host, owner, &draft).is_empty()).then_some(changes)
}

/// Make a design when the newest unlocked modular chassis has none yet. Costs army experience;
/// an AI that cannot pay waits for more. At most one design per call.
pub fn ensure_tank_design(w: &mut World, host: &dyn EconomyHost, owner: CountryId) {
    if w.alive.get(owner.index()) != Some(&true) || w.experience.army_experience.get(owner.index()).is_none_or(|&xp| xp <= 0) {
        return;
    }
    let have = best_tank_design(w, host, owner).and_then(|d| w.st.equipment.year_of(&d.plan.equipment));
    let mut chassis: Vec<(u32, String)> =
        w.st.equipment
            .design_types_for_kind(EquipmentType::Tanks)
            .into_iter()
            .filter(|name| design_type_unlocked(w, owner, name) && w.st.equipment.design_slots(name).is_ok_and(|slots| !slots.is_empty()))
            .map(|name| (w.st.equipment.year_of(&name).unwrap_or(0), name))
            .filter(|(year, _)| have.is_none_or(|have| *year > have))
            .collect();
    chassis.sort_by(|a, b| b.cmp(a));
    for (_, equipment) in chassis {
        let Some(changes) = tank_modules(w, host, owner, &equipment) else { continue };
        let name = format!("{AI_DESIGN_PREFIX}{equipment} {}", w.equipment.next_design_id);
        match create_player_design_with_upgrades_and_mio(w, host, owner, &equipment, &name, None, &changes, &BTreeMap::new(), None) {
            Ok(_) => return,
            Err(CommandError::Insufficient(_)) => return,
            Err(_) => {}
        }
    }
}
