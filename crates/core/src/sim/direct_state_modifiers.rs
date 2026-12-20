//! Permanent geographic STATE attachments. See docs/direct-state-modifiers.md.
use super::{Bin, Division, NONE, World, res};
use crate::sim::CountryId;
use crate::sim::airborne_flight::division_in_airborne_transit;
use crate::sim::catalog_buildings::catalog_modifier_key;
pub use aoww_world::state::direct_state_modifiers::DirectStateModifiers;
const LITERALS: &[&str] = &[
    "mobilization_speed",
    "truck_attrition",
    "truck_attrition_factor",
    "enemy_truck_attrition_factor",
    "naval_general_support_factor",
    "naval_general_support_value_factor",
    "naval_repair_support_factor",
    "naval_repair_support_value_factor",
    "army_speed_factor_for_controller",
    "coastal_bunker_effectiveness_factor",
    "land_bunker_effectiveness_factor",
    "compliance_gain",
    "compliance_growth",
    "compliance_growth_on_our_occupied_states",
    "no_compliance_gain",
    "starting_compliance",
    "disable_strategic_redeployment",
    "disable_strategic_redeployment_for_controller",
    "enemy_army_speed_factor",
    "enemy_attrition",
    "equipment_capture_for_controller",
    "equipment_capture_factor_for_controller",
    "local_building_slots",
    "local_building_slots_factor",
    "local_factories",
    "local_factory_energy_consumption",
    "local_factory_energy_consumption_per_infrastructure",
    "local_factory_sabotage",
    "local_intel_to_enemies",
    "enemy_spy_negative_status_factor",
    "local_manpower",
    "local_non_core_manpower",
    "non_core_manpower",
    "recruitable_population",
    "recruitable_population_factor",
    "local_resource_gain_efficiency_per_infrastructure",
    "local_resources",
    "local_resources_factor",
    "state_resources_factor",
    "local_supplies",
    "enemy_local_supplies",
    "local_supplies_for_controller",
    "local_supply_impact_factor",
    "local_non_core_supply_impact_factor",
    "supply_factor",
    "required_garrison_factor",
    "resistance_activity",
    "resistance_damage_to_garrison",
    "resistance_damage_to_garrison_on_our_occupied_states",
    "resistance_decay",
    "resistance_decay_on_our_occupied_states",
    "resistance_garrison_penetration_chance",
    "resistance_growth",
    "resistance_growth_on_our_occupied_states",
    "resistance_target",
    "resistance_target_on_our_occupied_states",
    "intel_network_gain",
    "intel_network_gain_factor",
    "enemy_intel_network_gain_factor_over_occupied_tag",
    "state_production_speed_buildings_factor",
    "state_production_speed_facility_factor",
];
/// Holder-only geographic rows; do not expose through foreign intel projections.
pub fn direct_state_modifier_rows(w: &World, observer: u16, state: usize) -> Option<Vec<(String, String)>> {
    if w.st.states.get(state).is_none() || observer == NONE || crate::sim::world_map_state::state_holder(w, state) != observer {
        return None;
    }
    let mut rows = w.state_grid.direct_state_modifiers.get(state)?.0.iter().map(|(k, v)| (k.clone(), v.to_string())).collect::<Vec<_>>();
    let ncc = w.state_grid.state_recruitment.get(state)?.direct_non_core;
    if ncc != 0 {
        rows.push(("local_non_core_manpower".into(), (ncc as f64 / 1_000_000.0).to_string()));
        rows.sort_by(|a, b| a.0.cmp(&b.0));
    }
    Some(rows)
}

pub(crate) fn direct_state_modifier(w: &World, state: usize, key: &str) -> f64 {
    w.state_grid.direct_state_modifiers.get(state).and_then(|m| m.0.get(key)).copied().unwrap_or(0.0)
}

pub(crate) fn direct_state_key_supported(w: &World, key: &str) -> bool {
    if LITERALS.contains(&key) {
        return true;
    }
    if catalog_modifier_key(w, key) {
        return true;
    }
    if res::NAMES.iter().any(|id| {
        key == format!("state_resource_{id}")
            || key == format!("temporary_state_resource_{id}")
            || key == format!("state_resources_{id}_factor")
            || key == format!("state_resource_cost_{id}")
    }) {
        return true;
    }
    w.st.special_projects.projects.iter().any(|p| key == format!("{}_speed_factor", p.id))
}

pub(crate) fn state_direct_modifiers(w: &mut World, b: &mut Bin) {
    b.serde(&mut w.state_grid.direct_state_modifiers);
    if w.state_grid.direct_state_modifiers.len() != w.st.states.len() {
        b.fail("invalid direct state modifier dimensions");
        return;
    }
    for row in &w.state_grid.direct_state_modifiers {
        if row.0.iter().any(|(key, value)| {
            key == "local_non_core_manpower"
                || !direct_state_key_supported(w, key)
                || !value.is_finite()
                || *value == 0.0
                || value.abs() > 1_000_000.0
        }) {
            b.fail("invalid direct state modifier entry");
            return;
        }
    }
}

pub(crate) fn direct_state_occupied_modifier(w: &World, state: usize, key: &str) -> f64 {
    let holder = crate::sim::world_map_state::state_holder(w, state);
    if holder == NONE
        || crate::sim::world_map_state::state_has_core(w, CountryId(holder), state)
        || !crate::sim::value_flags::resists(w, state, holder)
    {
        return 0.0;
    }
    crate::sim::catalog_buildings::geographic_state_modifier(w, state, key)
}

pub(crate) fn direct_state_construction_factor(w: &World, state: usize, kind: crate::country_ai::BuildingKind, repair: bool) -> f64 {
    let no_direct = w.state_grid.direct_state_modifiers.get(state).is_none_or(|m| m.0.is_empty());
    let first = w.buildings.catalog_buildings.partition_point(|row| (row.state as usize) < state);
    let no_catalog = w.buildings.catalog_buildings.get(first).is_none_or(|row| row.state as usize != state);
    if no_direct && no_catalog {
        return 1.0;
    }
    if repair {
        (1.0 + crate::sim::catalog_buildings::geographic_state_modifier(
            w,
            state,
            &format!("state_repair_speed_{}_factor", kind.vanilla_id()),
        ))
        .max(0.0)
    } else {
        (1.0 + crate::sim::catalog_buildings::geographic_state_modifier(w, state, "state_production_speed_buildings_factor")
            + crate::sim::catalog_buildings::geographic_state_modifier(
                w,
                state,
                &format!("state_production_speed_{}_factor", kind.vanilla_id()),
            )
            + if kind.is_facility() {
                crate::sim::catalog_buildings::geographic_state_modifier(w, state, "state_production_speed_facility_factor")
            } else {
                0.0
            })
        .max(0.0)
    }
}

pub(crate) fn direct_state_capture_share(w: &World, province: u32, captor: u16, base: f64) -> f64 {
    let Some(state) = crate::sim::world_map_state::state_of_province(w, province) else {
        return base;
    };
    if crate::sim::world_map_state::state_holder(w, state) != captor {
        return base;
    }
    ((base + crate::sim::catalog_buildings::geographic_state_modifier(w, state, "equipment_capture_for_controller"))
        * (1.0 + crate::sim::catalog_buildings::geographic_state_modifier(w, state, "equipment_capture_factor_for_controller")).max(0.0))
    .clamp(0.0, 1.0)
}

pub(crate) fn direct_state_supply_need_factor(w: &World, state: usize, owner: CountryId) -> f64 {
    if owner != crate::sim::world_map_state::state_holder(w, state) {
        return 1.0;
    }
    let noncore = if crate::sim::world_map_state::state_has_core(w, owner, state) {
        0.0
    } else {
        crate::sim::catalog_buildings::geographic_state_modifier(w, state, "local_non_core_supply_impact_factor")
    };
    ((1.0 + crate::sim::catalog_buildings::geographic_state_modifier(w, state, "local_supply_impact_factor") + noncore)
        / (1.0 + crate::sim::catalog_buildings::geographic_state_modifier(w, state, "supply_factor")).max(0.01))
    .max(0.0)
}

/// One finite local enemy-supply budget per province, in the existing
/// hundredths-of-supply-point unit (combat::supply_need / refresh_infra_at).
/// Residual units go to the lowest stable division IDs, never HashMap order.
pub(crate) fn direct_enemy_supply_grant(w: &World, d: &Division) -> i64 {
    let Some(state) = crate::sim::world_map_state::state_of_province(w, d.loc) else {
        return 0;
    };
    let raw = crate::sim::catalog_buildings::geographic_state_modifier(w, state, "enemy_local_supplies");
    if raw == 0.0 {
        return 0;
    }
    let holder = crate::sim::world_map_state::state_holder(w, state);
    if holder == NONE || !w.wars.at_war(d.owner.raw(), holder) || crate::sim::world_autonomy::is_ally(w, d.owner.raw(), holder) {
        return 0;
    }
    let mut count = 0u64;
    let mut rank = 0u64;
    let mut found = false;
    for unit in &w.divisions {
        if unit.loc == d.loc
            && unit.strength > 0
            && w.wars.at_war(unit.owner.raw(), holder)
            && !crate::sim::world_autonomy::is_ally(w, unit.owner.raw(), holder)
            && !crate::sim::naval_invasion::division_at_sea(w, unit.id)
            && !division_in_airborne_transit(w, unit.id)
        {
            count += 1;
            rank += u64::from(unit.id < d.id);
            found |= unit.id == d.id;
        }
    }
    if !found {
        return 0;
    }
    let budget = aoww_types::cast::f64_to_i64((raw * 100.0).round());
    let magnitude = budget.unsigned_abs();
    budget.signum() * aoww_types::cast::to_i64((magnitude / count) + u64::from(rank < magnitude % count))
}

pub(crate) fn direct_state_fort_effectiveness(w: &World) -> Vec<(u32, f32, f32)> {
    let mut rows = Vec::new();
    for (state, physical) in w.st.states.iter().enumerate() {
        let land = aoww_types::cast::f64_to_f32(crate::sim::catalog_buildings::geographic_state_modifier(
            w,
            state,
            "land_bunker_effectiveness_factor",
        ));
        let coast = aoww_types::cast::f64_to_f32(crate::sim::catalog_buildings::geographic_state_modifier(
            w,
            state,
            "coastal_bunker_effectiveness_factor",
        ));
        if land == 0.0 && coast == 0.0 {
            continue;
        }
        for &province in &physical.provinces {
            rows.push((province, land, coast));
        }
    }
    rows.sort_by_key(|r| r.0);
    rows
}
