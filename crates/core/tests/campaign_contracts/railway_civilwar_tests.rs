//! Staged tests for the proven non-core civil-war railway conversion branch.
//! Root installs under sim/supply.rs after the v189 source freeze ends.
//! Civil-war + core precedence is intentionally not asserted without native evidence.
use aoww_core::sim::CountryId;
use aoww_core::sim::DivisionKind;
use aoww_core::sim::RAIL_LAND;
use aoww_core::sim::RAIL_NONE;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::testkit::scenarios::equipment_delivery_ratio;
use aoww_core::testkit::scenarios::tick_railway_conversion_cooldowns;
use aoww_sim_politics::civil_war::civil_war_between;
use std::sync::Arc;

const MID: u32 = 37;
const HUB: u32 = 61;
use aoww_core::testkit::script;
use aoww_core::testkit::steps::declare_war;

fn fixture(core: bool, civil_days: u16) -> World {
    let mut map = aoww_core::testkit::grid_map(12, 6, 0);
    map.railways = vec![aoww_core::map::Railway { level: 2, provinces: vec![1, 13, 25, MID, 49, HUB] }];
    map.supply_nodes = vec![(1, HUB)];
    (map.rail_start, map.rail_adj, map.rail_level) = aoww_core::map::build_rail_graph(&map.railways, map.num_provinces());
    let data = aoww_core::testkit::grid_data(12, 6, &["AAA", "BBB"], 2, 2);
    let mut w = aoww_core::sim::new_world(Arc::new(map), &data, WarMode::None, 1.0);
    w.divisions.clear();
    aoww_core::sim::equipment_inventory::reconcile_named_divisions(&mut w);
    aoww_core::sim::equipment_readiness::reconcile_equipment_deficits(&mut w);
    w.capital[0] = aoww_types::ProvinceId(1);
    w.equipment.train_stockpiles.fill(10_000);
    w.session.human_country = Some(0);
    w.focus.manual.fill(true);
    let state = w.st.state_for_province[MID as usize].index();
    aoww_core::testkit::scenarios::set_state_core(&mut w, state, CountryId(0), core);
    let defs = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
    defs.railway_conversion_cooldown = 10;
    defs.railway_conversion_cooldown_core = 5;
    defs.railway_conversion_cooldown_civilwar = civil_days;
    // A real consumer behind the contested railway. Capital flow alone cannot
    // reach it; local supply must not substitute for national equipment access.
    let division = aoww_core::testkit::equipment::new_division(&mut w, CountryId(0), HUB, DivisionKind::Infantry, 0);
    w.divisions.push(division);
    aoww_core::sim::equipment_inventory::reconcile_named_divisions(&mut w);
    aoww_core::sim::equipment_readiness::reconcile_equipment_deficits(&mut w);
    w.controller[MID as usize] = aoww_types::CountryId(1);
    w.logistics.railway_controller_snapshot = w.controller.iter().map(|c| c.raw()).collect();
    w
}

fn begin_civil_war(w: &mut World) {
    aoww_core::script::effect_dispatch::run_effects(w, &script("declare_war_on = { target = BBB type = civil_war }"), 0);
    assert!(w.wars.at_war(0, 1));
    assert!(civil_war_between(w, 0, 1).is_some(), "use real script-created civil-war provenance");
}

fn capture(w: &mut World) {
    let state = w.st.state_for_province[MID as usize].index();
    let id = w.st.states[state].id;
    // Use the actual controller effect, rather than mutating the cooldown or
    // inserting a fabricated CivilWar record in the integration assertion.
    aoww_core::script::effect_dispatch::run_effects(w, &script(&format!("{id} = {{ set_state_controller = AAA }}")), 0);
    assert_eq!(w.controller[MID as usize], 0);
    assert_eq!(w.logistics.railway_controller_snapshot[MID as usize], 1);
    tick_railway_conversion_cooldowns(w);
    aoww_core::testkit::scenarios::supply(w);
    assert_eq!(w.logistics.railway_controller_snapshot[MID as usize], 0);
}

fn fresh_round_trip(w: &mut World, core: bool, civil_days: u16) -> World {
    let path = aoww_core::testkit::TempSave::new("civil-rail");
    let before = aoww_core::testkit::world_bytes(w);
    let checksum = aoww_core::sim::world_day::checksum(w);
    aoww_core::sim::save_state::save_to(w, &path).unwrap();
    assert_eq!(aoww_core::testkit::world_bytes(w), before, "saving must not repair the tested state");
    let mut loaded = fixture(core, civil_days);
    assert!(civil_war_between(&loaded, 0, 1).is_none(), "destination is an independent fresh world");
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(aoww_core::testkit::world_bytes(&loaded), before);
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), checksum);
    loaded
}

fn assert_player_projection(w: &World, days: u16) {
    assert_eq!(w.logistics.railway_conversion_cooldown[MID as usize], days);
}

#[test]
fn railway_civilwar_native_zero_noncore_capture_unblocks_real_supply_and_fresh_load() {
    let mut w = fixture(false, 0);
    begin_civil_war(&mut w);
    aoww_core::testkit::scenarios::supply(&mut w);
    assert_eq!(w.logistics.rail_connected[HUB as usize], RAIL_NONE);
    assert_eq!(equipment_delivery_ratio(&w, &w.divisions[0]), 0);
    capture(&mut w);
    assert_eq!(w.logistics.railway_conversion_cooldown[MID as usize], 0, "native civil-war zero adds no railway conversion lockout");
    assert_eq!(w.logistics.rail_connected[HUB as usize], RAIL_LAND);
    assert!(w.logistics.hub_supply[HUB as usize] > 0.0);
    assert!(equipment_delivery_ratio(&w, &w.divisions[0]) > 0);
    assert_player_projection(&w, 0);
    let mut loaded = fresh_round_trip(&mut w, false, 0);
    assert!(civil_war_between(&loaded, 0, 1).is_some());
    tick_railway_conversion_cooldowns(&mut w);
    aoww_core::testkit::scenarios::supply(&mut w);
    tick_railway_conversion_cooldowns(&mut loaded);
    aoww_core::testkit::scenarios::supply(&mut loaded);
    assert_eq!(aoww_core::testkit::world_bytes(&loaded), aoww_core::testkit::world_bytes(&w));
    assert_player_projection(&loaded, 0);
}

#[test]
fn railway_civilwar_ordinary_capture_keeps_existing_core_and_noncore_durations() {
    // These two cases have no civil/core overlap, so they preserve established
    // behavior without asserting an undocumented special-case precedence.
    for (core, expected) in [(false, 10), (true, 5)] {
        let mut w = fixture(core, 17);
        declare_war(&mut w, CountryId(0), CountryId(1));
        assert!(civil_war_between(&w, 0, 1).is_none());
        capture(&mut w);
        assert_eq!(w.logistics.railway_conversion_cooldown[MID as usize], expected);
        assert_eq!(w.logistics.rail_connected[HUB as usize], RAIL_NONE);
        assert_player_projection(&w, expected);
    }
}

#[test]
fn railway_civilwar_peacetime_controller_transfer_does_not_create_conversion() {
    let mut w = fixture(false, 17);
    capture(&mut w);
    assert_eq!(w.logistics.railway_conversion_cooldown[MID as usize], 0);
    assert_eq!(w.logistics.rail_connected[HUB as usize], RAIL_LAND);
}

#[cfg(feature = "real-data-tests")]
#[test]
fn railway_civilwar_native_installed_cooldown_values_match_the_loaded_namespace() {
    let dir = aoww_core::testkit::game_dir().expect("requires installed native game files");
    let sections = aoww_core::defines::read_sections(&dir.join("common/defines"));
    let supply = sections.get("NSUPPLY").unwrap();
    for (name, expected) in
        [("RAILWAY_CONVERSION_COOLDOWN", "10"), ("RAILWAY_CONVERSION_COOLDOWN_CORE", "5"), ("RAILWAY_CONVERSION_COOLDOWN_CIVILWAR", "0")]
    {
        assert_eq!(supply.get(name).map(String::as_str), Some(expected));
    }
    let defs = aoww_core::defines::load(&dir.join("common/defines")).unwrap();
    assert_eq!(
        (defs.railway_conversion_cooldown, defs.railway_conversion_cooldown_core, defs.railway_conversion_cooldown_civilwar),
        (10, 5, 0)
    );
}
