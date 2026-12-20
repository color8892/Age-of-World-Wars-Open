use super::CorePoliticsHost;
use crate::pdx::Script;
use crate::sim::{CountryId, World};

use aoww_sim_politics::PoliticsOccupationHost;

impl PoliticsOccupationHost for CorePoliticsHost {
    fn trigger_with_isolated_countries(&self, w: &World, script: &Script, owner: CountryId, target: Option<u16>) -> Option<bool> {
        crate::script::trigger_with_isolated_countries(w, script, owner.raw(), target)
    }

    fn refresh_occupation_threshold_pair(
        &self,
        w: &mut World,
        state: Option<usize>,
        occupier: CountryId,
        occupied: u16,
        resistance_raw: i64,
        compliance_raw: i64,
    ) -> Result<(), String> {
        let countries = crate::occupation_runtime::CountryPair { occupier: occupier.raw(), occupied };
        let target = match state {
            Some(state) => crate::sim::occupation_threshold_refresh::OccupationThresholdTarget::State { state, countries },
            None => crate::sim::occupation_threshold_refresh::OccupationThresholdTarget::Core { countries },
        };
        crate::sim::occupation_threshold_refresh::refresh_occupation_threshold_pair(w, target, resistance_raw, compliance_raw)
            .map_err(|e| format!("{e:?}"))
    }

    fn refresh_occupation_threshold_group(&self, w: &mut World, occupier: CountryId, occupied: u16) -> Result<(), String> {
        let countries = crate::occupation_runtime::CountryPair { occupier: occupier.raw(), occupied };
        crate::sim::occupation_threshold_refresh::refresh_occupation_threshold_group(w, countries).map_err(|e| format!("{e:?}"))
    }

    fn reconcile_state_recruitment(&self, w: &mut World) -> Result<(), String> {
        crate::sim::state_recruitment::reconcile_state_recruitment(w)
    }

    fn resists(&self, w: &World, state: usize, occupier: CountryId) -> bool {
        crate::sim::value_flags::resists(w, state, occupier.raw())
    }

    fn resistance_eligibility(&self, w: &World, state: usize, occupier: CountryId) -> Option<bool> {
        crate::sim::resistance_rules::resistance_eligibility(w, state, occupier.raw())
    }

    fn resistance_eligibility_for(&self, w: &World, state: usize, occupier: CountryId, occupied: u16) -> Option<bool> {
        crate::sim::resistance_rules::resistance_eligibility_for(w, state, occupier.raw(), occupied)
    }

    fn reconcile_captured_army_leaders(&self, w: &mut World) {
        crate::sim::captured_army_leaders::reconcile_captured_army_leaders(w);
    }

    fn direct_state_occupied_modifier(&self, w: &World, state: usize, key: &str) -> f64 {
        crate::sim::direct_state_modifiers::direct_state_occupied_modifier(w, state, key)
    }

    fn garrison_take_lots(&self, w: &mut World, c: CountryId, kind: usize, committed: i64, amount: i64) {
        let kinds = crate::sim::equipment_inventory::named_equipment_kinds(w);
        if let Some(garrisons) = w.equipment.named_inventory.garrisons.get_mut(c.index()) {
            let _ = crate::sim::equipment_inventory::take_lots(garrisons, &kinds, kind, committed, amount);
        }
    }

    fn garrison_return_lots(&self, w: &mut World, c: CountryId, kind: usize, committed: i64, returned: i64) {
        let kinds = crate::sim::equipment_inventory::named_equipment_kinds(w);
        let lots = w
            .equipment
            .named_inventory
            .garrisons
            .get_mut(c.index())
            .map(|garrisons| crate::sim::equipment_inventory::take_lots(garrisons, &kinds, kind, committed, returned));
        if let (Some(lots), Some(s)) = (lots, w.equipment.named_inventory.stock.get_mut(c.index())) {
            s.merge(lots);
        }
    }

    fn garrison_draw_template_equipment(&self, w: &mut World, c: CountryId, template: u8, kind: usize, want: i64) -> i64 {
        let (sent, lots) = crate::sim::equipment_refit::draw_template_equipment(w, c.index(), template, kind, want, false);
        if let Some(g) = w.equipment.named_inventory.garrisons.get_mut(c.index()) {
            g.merge(lots);
        }
        sent
    }

    fn refresh_infra_at(&self, w: &mut World, province: usize) {
        crate::sim::world_map_state::refresh_infra_at(w, province);
    }

    fn damage_nuclear_building(&self, w: &mut World, state: usize, province: u32, kind: aoww_country::ai::BuildingKind, requested: u32) {
        crate::sim::nuclear_strikes::damage_nuclear_building(w, state, province, kind, requested);
    }

    fn state_resource_deposits(&self, w: &World, state: usize) -> [i32; crate::sim::res::N] {
        crate::sim::resource_effects::state_resource_deposits(w, state)
    }

    fn hand_over_capitulation_spoils(
        &self,
        w: &mut World,
        c: CountryId,
        enemies: &[u16],
        taken: &[u32],
        winner: u16,
        keep: f64,
        escaped: &std::collections::BTreeSet<u32>,
        abandoned: [i64; crate::sim::KINDS],
    ) {
        crate::country_ai::capitulation::hand_over_capitulation_spoils(w, c.raw(), enemies, taken, winner, keep, escaped, abandoned);
    }

    fn add_tension(&self, w: &mut World, delta: i32, cause: aoww_diplomacy::tension::TensionCause, a: CountryId, b: u16) {
        crate::sim::air_navy::add_tension(w, delta, cause, a.raw(), b);
    }
}
