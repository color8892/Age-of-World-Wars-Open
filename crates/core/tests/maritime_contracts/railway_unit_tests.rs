//! Data-free unit tests for `supply/railway.rs` invariants.

use aoww_core::country_ai::BuildingKind;
use aoww_core::country_ai::Project;
use aoww_core::sim::EquipmentType;
use aoww_core::sim::NONE;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::testkit::scenarios::damage_railway_edge;
use aoww_core::testkit::scenarios::repairable_railway_segments;
use aoww_core::testkit::scenarios::set_hub_motorization;
use aoww_core::testkit::scenarios::spill_logistics_railway_damage;
use aoww_core::testkit::scenarios::tick_railway_conversion_cooldowns;
use aoww_core::testkit::scenarios::tick_supply_disruption;
use aoww_sim_economy::supply::railway::repair_railway_edge;
use aoww_types::CountryId;
use aoww_world::DISRUPTION_SCALE;
use aoww_world::HUB_MOTORIZATION_LEVELS;
use aoww_world::RAILWAY_SPILL_SCALE;
use std::sync::Arc;

fn railway_fixture(mode: WarMode) -> World {
    let (mut w, _) = aoww_core::testkit::coastal_world(mode);
    w.divisions.clear();
    w.air.wings.clear();
    w.naval.fleet_registry.fleets.clear();
    w.naval.fleets.clear();
    aoww_core::sim::equipment_inventory::reconcile_named_divisions(&mut w);
    aoww_core::sim::equipment_readiness::reconcile_equipment_deficits(&mut w);
    w.capital[0] = aoww_types::ProvinceId(1);
    w.equipment.train_stockpiles.fill(10_000);
    let st = Arc::make_mut(&mut w.st);
    st.naval_bases.fill(0);
    st.naval_base_provinces.clear();
    st.hub.fill(false);
    w
}

#[test]
fn railway_edge_index_damage_and_repair_preserve_symmetry_and_guards() {
    let mut w = railway_fixture(WarMode::None);
    assert!(aoww_sim_economy::supply::railway::raise_railway_path(&mut w, &[1, 13, 25], 2));

    let fwd = w.logistics.railway_edge_index(1, 13).expect("forward edge exists");
    let rev = w.logistics.railway_edge_index(13, 1).expect("reverse edge exists");
    assert_eq!(aoww_sim_economy::supply::railway::railway_edge_level(&w, 1, 13), 2);
    assert_eq!(aoww_sim_economy::supply::railway::railway_edge_level(&w, 13, 1), 2);
    assert_eq!(aoww_sim_economy::supply::railway::railway_edge_damage(&w, 1, 13), 0);
    assert_eq!(w.logistics.railway_edge_index(1, 25), None);
    assert_eq!(w.logistics.railway_edge_index(999, 1), None);

    assert!(damage_railway_edge(&mut w, 1, 13));
    assert_eq!(aoww_sim_economy::supply::railway::railway_edge_level(&w, 1, 13), 1);
    assert_eq!(aoww_sim_economy::supply::railway::railway_edge_level(&w, 13, 1), 1);
    assert_eq!(aoww_sim_economy::supply::railway::railway_edge_damage(&w, 1, 13), 1);
    assert_eq!(aoww_sim_economy::supply::railway::railway_edge_damage(&w, 13, 1), 1);

    assert!(damage_railway_edge(&mut w, 13, 1));
    assert_eq!(aoww_sim_economy::supply::railway::railway_edge_level(&w, 1, 13), 0);
    assert_eq!(aoww_sim_economy::supply::railway::railway_edge_damage(&w, 1, 13), 2);
    assert!(!damage_railway_edge(&mut w, 1, 13), "cannot damage below level 0");

    assert!(repair_railway_edge(&mut w, 1, 13));
    assert_eq!(aoww_sim_economy::supply::railway::railway_edge_level(&w, 1, 13), 1);
    assert_eq!(aoww_sim_economy::supply::railway::railway_edge_damage(&w, 1, 13), 1);
    assert!(repair_railway_edge(&mut w, 13, 1));
    assert_eq!(aoww_sim_economy::supply::railway::railway_edge_level(&w, 1, 13), 2);
    assert_eq!(aoww_sim_economy::supply::railway::railway_edge_damage(&w, 1, 13), 0);
    assert!(!repair_railway_edge(&mut w, 1, 13), "cannot repair with 0 damage");

    // Asymmetric level or damage must be rejected without mutating either direction.
    w.logistics.railway_levels[fwd] = 1;
    w.logistics.railway_levels[rev] = 2;
    assert!(!damage_railway_edge(&mut w, 1, 13));
    assert_eq!(w.logistics.railway_levels[fwd], 1);
    assert_eq!(w.logistics.railway_levels[rev], 2);

    w.logistics.railway_levels[fwd] = 2;
    w.logistics.railway_damage[fwd] = 1;
    w.logistics.railway_damage[rev] = 0;
    assert!(!repair_railway_edge(&mut w, 1, 13));
    assert_eq!(w.logistics.railway_damage[fwd], 1);
    assert_eq!(w.logistics.railway_damage[rev], 0);
}

#[test]
fn raise_railway_path_validates_rebuilds_updates_in_place_and_clamps() {
    let mut w = railway_fixture(WarMode::None);
    let max_level = w.st.defines.max_railway_level;
    assert!(max_level >= 3);

    // Invalid paths are rejected without mutating the graph.
    assert!(!aoww_sim_economy::supply::railway::raise_railway_path(&mut w, &[], 1));
    assert!(!aoww_sim_economy::supply::railway::raise_railway_path(&mut w, &[1], 1));
    assert!(!aoww_sim_economy::supply::railway::raise_railway_path(&mut w, &[1, 13], 0));
    assert!(!aoww_sim_economy::supply::railway::raise_railway_path(&mut w, &[1, 1], 1));
    assert!(!aoww_sim_economy::supply::railway::raise_railway_path(&mut w, &[1, 25], 1), "non-adjacent provinces");
    assert!(!aoww_sim_economy::supply::railway::raise_railway_path(&mut w, &[61, 73], 1), "sea province rejected");
    assert!(!aoww_sim_economy::supply::railway::raise_railway_path(&mut w, &[1, 9999], 1), "out-of-bounds province rejected");

    // CSR rebuild path when adding new edges.
    assert!(aoww_sim_economy::supply::railway::raise_railway_path(&mut w, &[1, 13, 25], 2));
    assert_eq!(aoww_sim_economy::supply::railway::railway_edge_level(&w, 1, 13), 2);
    assert_eq!(aoww_sim_economy::supply::railway::railway_edge_level(&w, 13, 1), 2);
    assert_eq!(aoww_sim_economy::supply::railway::railway_edge_level(&w, 13, 25), 2);
    assert_eq!(aoww_sim_economy::supply::railway::railway_edge_level(&w, 25, 13), 2);

    // Damage one segment, then raise in place: available room is max_level - damage.
    assert!(damage_railway_edge(&mut w, 1, 13));
    assert_eq!(aoww_sim_economy::supply::railway::railway_edge_level(&w, 1, 13), 1);
    assert_eq!(aoww_sim_economy::supply::railway::railway_edge_damage(&w, 1, 13), 1);

    assert!(aoww_sim_economy::supply::railway::raise_railway_path(&mut w, &[1, 13, 25], max_level));
    assert_eq!(aoww_sim_economy::supply::railway::railway_edge_level(&w, 1, 13), max_level - 1);
    assert_eq!(aoww_sim_economy::supply::railway::railway_edge_damage(&w, 1, 13), 1);
    assert_eq!(aoww_sim_economy::supply::railway::railway_edge_level(&w, 13, 25), max_level);

    // Raising again when already at cap returns false.
    assert!(!aoww_sim_economy::supply::railway::raise_railway_path(&mut w, &[1, 13, 25], 1));
}

#[test]
fn spill_logistics_railway_damage_accumulates_carry_and_rotates() {
    let mut w = railway_fixture(WarMode::None);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).air_logistics_railway_damage_spill_factor = 0.5;
    // State 0 is owned/controlled by country 0; provinces 1-13 and 13-25 are inside it.
    assert!(aoww_sim_economy::supply::railway::raise_railway_path(&mut w, &[1, 13, 25], 2));
    let state_idx = aoww_core::sim::world_map_state::state_of_province(&w, 1).expect("province 1 has a state");
    assert_eq!(aoww_core::sim::world_map_state::state_of_province(&w, 13), Some(state_idx));
    assert_eq!(aoww_core::sim::world_map_state::state_of_province(&w, 25), Some(state_idx));

    // Half of RAILWAY_SPILL_SCALE (0.5 * 1_000_000 = 500_000) stays in carry.
    spill_logistics_railway_damage(&mut w, state_idx, CountryId(0), 0, 0, RAILWAY_SPILL_SCALE);
    assert_eq!(w.logistics.railway_spill_carry[state_idx], RAILWAY_SPILL_SCALE / 2);
    assert_eq!(aoww_sim_economy::supply::railway::railway_edge_damage(&w, 1, 13), 0);
    assert_eq!(aoww_sim_economy::supply::railway::railway_edge_damage(&w, 13, 25), 0);

    // Another 1_500_000 * 0.5 = 750_000 -> total 1_250_000 -> 1 damage, 250_000 carry.
    // With day=1, zone=0, offset = 1 % 2 = 1 -> hits second segment (13, 25) first.
    spill_logistics_railway_damage(&mut w, state_idx, CountryId(0), 1, 0, RAILWAY_SPILL_SCALE + RAILWAY_SPILL_SCALE / 2);
    assert_eq!(w.logistics.railway_spill_carry[state_idx], RAILWAY_SPILL_SCALE / 4);
    assert_eq!(aoww_sim_economy::supply::railway::railway_edge_damage(&w, 1, 13), 0);
    assert_eq!(aoww_sim_economy::supply::railway::railway_edge_damage(&w, 13, 25), 1);

    // Wrong owner does not touch carry or edges.
    spill_logistics_railway_damage(&mut w, state_idx, CountryId(1), 0, 0, RAILWAY_SPILL_SCALE * 4);
    assert_eq!(w.logistics.railway_spill_carry[state_idx], RAILWAY_SPILL_SCALE / 4);
}

#[test]
fn railway_build_allowed_and_route_respect_ownership_control_and_blockers() {
    let mut w = railway_fixture(WarMode::None);
    assert!(aoww_sim_economy::supply::railway::railway_build_allowed(&w, aoww_core::sim::economy_rules(), 0, 1, 0));
    assert!(
        !aoww_sim_economy::supply::railway::railway_build_allowed(&w, aoww_core::sim::economy_rules(), 1, 1, 0),
        "foreign builder cannot build in country 0 state"
    );
    assert!(
        !aoww_sim_economy::supply::railway::railway_build_allowed(&w, aoww_core::sim::economy_rules(), 0, 73, 0),
        "sea province is not build-allowed"
    );

    let route =
        aoww_sim_economy::supply::railway::railway_build_route(&w, aoww_core::sim::economy_rules(), 0, 1, 25).expect("inland route exists");
    assert_eq!(route.first().copied(), Some(1));
    assert_eq!(route.last().copied(), Some(25));
    assert_eq!(route.len(), 3, "shortest path from (1,0) to (1,2) is 3 provinces");

    assert_eq!(aoww_sim_economy::supply::railway::railway_build_route(&w, aoww_core::sim::economy_rules(), 0, 1, 1), None);
    assert_eq!(
        aoww_sim_economy::supply::railway::railway_build_route(&w, aoww_core::sim::economy_rules(), 0, 1, 7),
        None,
        "foreign target rejected"
    );
    assert_eq!(aoww_sim_economy::supply::railway::railway_build_route(&w, aoww_core::sim::economy_rules(), 0, 1, 9999), None);

    // Sever all routes from province 1 to the rest of country 0 by flipping neighbors 2 and 13.
    w.controller[2] = CountryId(1);
    w.controller[13] = CountryId(1);
    assert_eq!(aoww_sim_economy::supply::railway::railway_build_route(&w, aoww_core::sim::economy_rules(), 0, 1, 25), None);
}

#[test]
fn railway_queueable_levels_and_repairable_segments_track_damage_and_queue() {
    let mut w = railway_fixture(WarMode::None);
    let max_level = w.st.defines.max_railway_level;
    assert!(aoww_sim_economy::supply::railway::raise_railway_path(&mut w, &[1, 13, 25], 2));
    assert!(damage_railway_edge(&mut w, 1, 13));

    assert_eq!(aoww_sim_economy::supply::railway::railway_queueable_levels(&w, aoww_core::sim::economy_rules(), 0, 1, 13), max_level - 2);
    assert_eq!(
        aoww_sim_economy::supply::railway::railway_queueable_levels(&w, aoww_core::sim::economy_rules(), 0, 1, 25),
        0,
        "non-adjacent pair"
    );
    assert_eq!(
        aoww_sim_economy::supply::railway::railway_queueable_levels(&w, aoww_core::sim::economy_rules(), 1, 1, 13),
        0,
        "foreign builder"
    );

    // Non-repair railway project in reverse direction counts against queueable levels.
    let state = w.st.state_for_province[1].raw();
    w.production.build_queue[0].push(Project {
        state,
        province: 13,
        target_province: 1,
        kind: BuildingKind::Railway,
        repair: false,
        ..Default::default()
    });
    // Repair project does not consume new-build queue capacity.
    w.production.build_queue[0].push(Project {
        state,
        province: 1,
        target_province: 13,
        kind: BuildingKind::Railway,
        repair: true,
        ..Default::default()
    });
    assert_eq!(aoww_sim_economy::supply::railway::railway_queueable_levels(&w, aoww_core::sim::economy_rules(), 0, 1, 13), max_level - 3);

    let repairable = repairable_railway_segments(&w, CountryId(0));
    assert_eq!(repairable, vec![(state, 1, 13, 1)]);

    // Losing control of one endpoint removes the segment from repairable_railway_segments.
    w.controller[13] = CountryId(1);
    assert!(repairable_railway_segments(&w, CountryId(0)).is_empty());
}

#[test]
fn set_hub_motorization_allocates_refunds_and_guards() {
    let mut w = railway_fixture(WarMode::None);
    let hub = 49usize;
    let non_hub = 37usize;
    Arc::make_mut(&mut w.st).hub[hub] = true;
    w.equipment.stockpiles[0][EquipmentType::Motorized as usize] = 500;

    // Non-hub province is ignored.
    set_hub_motorization(&mut w, CountryId(0), non_hub as u32, 1);
    assert_eq!(w.logistics.hub_motorization[non_hub], 0);
    assert_eq!(w.equipment.stockpiles[0][EquipmentType::Motorized as usize], 500);

    // Upgrade to max motorization allocates trucks and records owner.
    set_hub_motorization(&mut w, CountryId(0), hub as u32, HUB_MOTORIZATION_LEVELS);
    assert_eq!(w.logistics.hub_motorization[hub], HUB_MOTORIZATION_LEVELS);
    assert_eq!(w.logistics.hub_motorization_owner[hub], 0);
    let after_upgrade = w.equipment.stockpiles[0][EquipmentType::Motorized as usize];
    assert!(after_upgrade < 500);

    // Downgrade to 0 refunds all trucks and clears owner to NONE.
    set_hub_motorization(&mut w, CountryId(0), hub as u32, 0);
    assert_eq!(w.logistics.hub_motorization[hub], 0);
    assert_eq!(w.logistics.hub_motorization_owner[hub], NONE);
    assert_eq!(w.equipment.stockpiles[0][EquipmentType::Motorized as usize], 500);
}

#[test]
fn tick_supply_disruption_and_conversion_cooldowns_cover_core_and_non_core_captures() {
    let mut w = railway_fixture(WarMode::Chaos);
    let p_core = 13usize;
    let s_core = aoww_core::sim::world_map_state::state_of_province(&w, p_core as u32).expect("p_core has a state");
    let p_non_core = (1..73usize)
        .find(|&p| {
            w.controller[p] == CountryId(0) && aoww_core::sim::world_map_state::state_of_province(&w, p as u32).is_some_and(|s| s != s_core)
        })
        .expect("distinct state controlled by country 0");
    let s_non_core = aoww_core::sim::world_map_state::state_of_province(&w, p_non_core as u32).expect("p_non_core has a state");
    let p_peace = 14usize;

    // Supply disruption recovers daily and clamps at 0.
    w.logistics.supply_disruption[p_core] = 10;
    w.logistics.supply_disruption[p_non_core] = 500;
    tick_supply_disruption(&mut w);
    assert_eq!(w.logistics.supply_disruption[p_core], 0);
    let expected_recovery = (w.st.defines.supply_disruption_daily_recovery * DISRUPTION_SCALE as f32).round() as u32;
    assert_eq!(w.logistics.supply_disruption[p_non_core], 500u32.saturating_sub(expected_recovery));

    // Set initial snapshots to country 0, then flip controllers to country 1 (at war).
    w.logistics.railway_controller_snapshot[p_core] = 0;
    w.logistics.railway_controller_snapshot[p_non_core] = 0;
    w.logistics.railway_controller_snapshot[p_peace] = NONE;
    w.controller[p_core] = CountryId(1);
    w.controller[p_non_core] = CountryId(1);
    w.controller[p_peace] = CountryId(1);

    // Give country 1 a core on s_core and ensure no core on s_non_core.
    aoww_core::testkit::diplomacy::set_state_core(&mut w, s_core, CountryId(1), true);
    aoww_core::testkit::diplomacy::set_state_core(&mut w, s_non_core, CountryId(1), false);

    tick_railway_conversion_cooldowns(&mut w);
    assert_eq!(w.logistics.railway_conversion_cooldown[p_core], w.st.defines.railway_conversion_cooldown_core);
    assert_eq!(w.logistics.railway_conversion_cooldown[p_non_core], w.st.defines.railway_conversion_cooldown);
    assert_eq!(w.logistics.railway_conversion_cooldown[p_peace], 0, "NONE -> country transfer has no war cooldown");
    assert_eq!(w.logistics.railway_controller_snapshot[p_core], 1);
    assert_eq!(w.logistics.railway_controller_snapshot[p_non_core], 1);
    assert_eq!(w.logistics.railway_controller_snapshot[p_peace], 1);

    // Subsequent tick with unchanged controller decrements cooldown by 1.
    tick_railway_conversion_cooldowns(&mut w);
    assert_eq!(w.logistics.railway_conversion_cooldown[p_non_core], w.st.defines.railway_conversion_cooldown.saturating_sub(1));
}
