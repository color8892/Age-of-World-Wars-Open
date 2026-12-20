//! Both physical carrier launch paths, paid-flight admission and saved commander timing.
use aoww_core::naval_ship_runtime::ShipId;
use aoww_core::naval_ship_runtime::TransferPlan;
use aoww_core::naval_ship_runtime::TransferStep;
use aoww_core::sim::AirMission;
use aoww_core::sim::AirWingType;
use aoww_core::sim::CountryId;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::sim::carrier_aircraft::land_carrier_air_wing;
use aoww_core::sim::carrier_recovery::tick_carrier_sortie_phases;
use aoww_core::testkit::deck::bomber;
use aoww_core::testkit::deck::cycle;
use aoww_core::testkit::deck::fixture as deck;
use aoww_core::testkit::deck::settle;
use aoww_core::testkit::scenarios::add_timed_unit_leader_trait;
use aoww_core::testkit::scenarios::air_mission_base_assessment_with_fuel_at;
use aoww_core::testkit::scenarios::navy_leader_has_trait;
use aoww_core::testkit::scenarios::prepare_air_flights_day;
use aoww_core::testkit::scenarios::tick_carrier_recoveries;
use aoww_core::testkit::scenarios::tick_timed_unit_leader_traits;
use aoww_sim_naval_air::navy_character_traits::change_navy_leader_trait;
use std::collections::BTreeMap;
use std::sync::Arc;
fn fixture(enhanced: bool) -> (World, u32, u32, u64, u64, u32, u32) {
    let (mut w, wing, model, ship, enemy) = deck();
    let ch = w.people.character_data.characters.len() as u32;
    let data = Arc::make_mut(&mut w.people.character_data);
    data.navy_traits.extend_script("leader_traits = { flight_deck_manager = { type = navy modifier = { sortie_efficiency = 0.1 } } fighter_director = { type = navy modifier = { fighter_sortie_efficiency = 0.2 } } }");
    data.by_id.insert("SORTIE_ADMIRAL".into(), ch);
    data.characters.push(aoww_core::characters::Character {
        id: "SORTIE_ADMIRAL".into(),
        name: "Sortie Admiral".into(),
        navy_leader: Some(aoww_core::characters::Leader {
            rank: "navy_leader".into(),
            skill: 3,
            traits: vec!["flight_deck_manager".into(), "fighter_director".into()],
            ..Default::default()
        }),
        ..Default::default()
    });
    w.people.characters[0].insert("SORTIE_ADMIRAL".into());
    w.people.character_flags.resize(w.people.character_data.characters.len(), Default::default());
    let st = Arc::make_mut(&mut w.st);
    st.character_data = w.people.character_data.clone();
    let d = Arc::make_mut(&mut st.defines);
    d.carrier_sortie_efficiency = 0.5;
    d.carrier_battle.default_stance = 4;
    let tf = w
        .naval
        .fleet_registry
        .fleets
        .iter()
        .find(|f| w.naval.fleets.get(&f.id) == w.naval.runtime.ship(ShipId(ship)).unwrap().fleet.as_ref())
        .unwrap()
        .id;
    let parent = aoww_core::sim::naval_organization::create_parent_fleet(&mut w, CountryId(0), "Carrier group", &[tf]).unwrap();
    aoww_core::sim::naval_organization::set_parent_fleet_admiral(&mut w, CountryId(0), parent, Some(ch)).unwrap();
    let order = w.air.wings.iter_mut().find(|a| a.id == wing).unwrap();
    order.mission = AirMission::AirSuperiority;
    order.target_zone = Some(0);
    if enhanced {
        w.countries.country_mods[0].carrier_sortie_efficiency = 0.1;
        w.countries.country_mods[0].carrier_fighter_sortie_efficiency = 0.1;
        w.naval.runtime.gain_ship_experience(ShipId(ship), 0.45, 1.0).unwrap();
    }
    (w, wing, model, ship, enemy, parent, ch)
}
fn regional(w: &World, wing: u32) -> aoww_core::sim::air_operations::AirMissionAssessment {
    let mut peaceful = w.clone();
    peaceful.wars.end(0, 1);
    peaceful.naval.engagements.clear();
    peaceful.air.hour_runtime.wings.clear();
    let a = peaceful.air.wings.iter().find(|a| a.id == wing).unwrap();
    air_mission_base_assessment_with_fuel_at(&peaceful, a, 1.0, Some(24))
}
fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6, "{a} != {b}");
}
fn path(label: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("aoww-carrier-sortie-{label}-{}.aoww", std::process::id()))
}
#[test]
fn carrier_sortie_shared_sources_reach_regional_and_physical_battle_fighter_and_bomber_once() {
    let (mut w, wing, _, ship, enemy, _, _) = fixture(true);
    let (bomb, _) = bomber(&mut w, ship);
    let a = w.air.wings.iter_mut().find(|a| a.id == bomb).unwrap();
    a.mission = AirMission::NavalStrike;
    a.target_zone = Some(0);
    let f = aoww_core::sim::carrier_sortie_modifiers::carrier_sortie_modifiers(&w, CountryId(0), ship, AirWingType::Fighter).unwrap();
    near(f.base_efficiency as f64, 0.5);
    near(f.country_general as f64, 0.1);
    near(f.country_fighter as f64, 0.1);
    near(f.ship_experience as f64, 0.1);
    near(f.admiral_general as f64, 0.1);
    near(f.admiral_fighter as f64, 0.2);
    near(f.efficiency(), 0.8);
    let n = aoww_core::sim::carrier_sortie_modifiers::carrier_sortie_modifiers(&w, CountryId(0), ship, AirWingType::CAS).unwrap();
    near(n.efficiency(), 0.6);
    assert_eq!((n.country_fighter, n.ship_experience, n.admiral_fighter), (0.0, 0.0, 0.0));
    let a = regional(&w, wing);
    assert_eq!(a.blocked, None);
    near(a.coverage, 1.0);
    near(a.weather, 1.0);
    assert_eq!((a.efficiency, a.sorties), (80, 8));
    let b = regional(&w, bomb);
    assert_eq!(b.blocked, None);
    assert_eq!((b.efficiency, b.sorties), (60, 6));
    cycle(&mut w, ship, enemy, 0, false);
    assert_eq!(aoww_core::sim::carrier_battle::carrier_battle_deck(&w, ship).unwrap().sorties, 14);
}
#[test]
fn carrier_sortie_fighter_sources_do_not_reach_land_wings_foreign_owners_or_detached_commanders() {
    let (mut w, wing, _, ship, _, parent, ch) = fixture(true);
    assert!(aoww_core::sim::carrier_sortie_modifiers::carrier_sortie_modifiers(&w, CountryId(1), ship, AirWingType::Fighter).is_none());
    assert!(aoww_core::sim::carrier_sortie_modifiers::carrier_sortie_modifiers(&w, CountryId(0), u64::MAX, AirWingType::Fighter).is_none());
    let mut land = w.clone();
    land_carrier_air_wing(&mut land, wing);
    settle(&mut land, wing);
    // Same actual land wing, before/after extreme carrier-only national fields.
    land.wars.end(0, 1);
    let a = *land.air.wings.iter().find(|a| a.id == wing).unwrap();
    let before = air_mission_base_assessment_with_fuel_at(&land, &a, 1.0, Some(24));
    land.countries.country_mods[0].carrier_sortie_efficiency = 9.0;
    land.countries.country_mods[0].carrier_fighter_sortie_efficiency = 9.0;
    let after = air_mission_base_assessment_with_fuel_at(&land, &a, 1.0, Some(24));
    assert_eq!(before, after);
    aoww_core::sim::naval_organization::set_parent_fleet_admiral(&mut w, CountryId(0), parent, None).unwrap();
    let a = aoww_core::sim::carrier_sortie_modifiers::carrier_sortie_modifiers(&w, CountryId(0), ship, AirWingType::Fighter).unwrap();
    near(a.efficiency(), 0.65);
    assert_eq!((a.admiral_general, a.admiral_fighter), (0.0, 0.0));
    aoww_core::sim::naval_organization::set_parent_fleet_admiral(&mut w, CountryId(0), parent, Some(ch)).unwrap();
    w.naval.runtime.apply_transfer(&TransferPlan { owner: 0, steps: vec![TransferStep::ToReserve { ship: ShipId(ship) }] }).unwrap();
    let a = aoww_core::sim::carrier_sortie_modifiers::carrier_sortie_modifiers(&w, CountryId(0), ship, AirWingType::Fighter).unwrap();
    assert_eq!((a.admiral_general, a.admiral_fighter), (0.0, 0.0));
}
#[test]
fn carrier_sortie_activation_after_real_regional_payment_cannot_mint_cycles_or_double_charge_and_reloads() {
    let (mut w, wing, _, ship, enemy, _, ch) = fixture(false);
    assert!(change_navy_leader_trait(&mut w, ch, "flight_deck_manager", false));
    assert!(change_navy_leader_trait(&mut w, ch, "fighter_director", false));
    w.wars.end(0, 1);
    prepare_air_flights_day(&mut w);
    let paid = w.air.wing_flights.iter().find(|r| r.wing == wing && r.last_day == Some(w.day)).unwrap().clone();
    assert_eq!((paid.efficiency, paid.sorties), (50, 5));
    assert!(paid.fuel_used > 0);
    let fuel = w.pools.fuel[0];
    assert!(change_navy_leader_trait(&mut w, ch, "flight_deck_manager", true));
    assert!(change_navy_leader_trait(&mut w, ch, "fighter_director", true));
    w.naval.runtime.gain_ship_experience(ShipId(ship), 0.45, 1.0).unwrap();
    near(
        aoww_core::sim::carrier_sortie_modifiers::carrier_sortie_modifiers(&w, CountryId(0), ship, AirWingType::Fighter)
            .unwrap()
            .efficiency(),
        0.7,
    );
    w.wars.declare(0, 1);
    cycle(&mut w, ship, enemy, 0, false);
    assert_eq!(aoww_core::sim::carrier_battle::carrier_battle_deck(&w, ship).unwrap().sorties, 5);
    assert_eq!(w.pools.fuel[0], fuel);
    assert_eq!(w.air.wing_flights.iter().find(|r| r.wing == wing).unwrap().fuel_used, paid.fuel_used);
    let file = path("paid");
    aoww_core::sim::save_state::save_to(&w, &file).unwrap();
    let (mut fresh, _, _, _, _, _, _) = fixture(false);
    aoww_core::sim::save_state::load_from(&mut fresh, &file).unwrap();
    std::fs::remove_file(file).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&fresh), aoww_core::sim::world_day::checksum(&w));
    for state in [&mut w, &mut fresh] {
        let hash = aoww_core::sim::world_day::checksum(state);
        cycle(state, ship, enemy, 0, false);
        assert_eq!(aoww_core::sim::world_day::checksum(state), hash);
        cycle(state, ship, enemy, 3, false);
        assert!(aoww_core::sim::carrier_battle::carrier_battle_deck(state, ship).unwrap().sorties <= 5);
        assert_eq!(state.pools.fuel[0], fuel);
    }
    assert_eq!(aoww_core::sim::world_day::checksum(&fresh), aoww_core::sim::world_day::checksum(&w));
}
#[test]
fn carrier_sortie_timer_expiry_and_reassignment_change_both_launch_paths_after_fresh_restore() {
    let (mut w, wing, _, ship, enemy, parent, ch) = fixture(false);
    assert!(change_navy_leader_trait(&mut w, ch, "flight_deck_manager", false));
    assert!(change_navy_leader_trait(&mut w, ch, "fighter_director", false));
    assert!(add_timed_unit_leader_trait(&mut w, ch, "fighter_director", 1, 24));
    near(
        aoww_core::sim::carrier_sortie_modifiers::carrier_sortie_modifiers(&w, CountryId(0), ship, AirWingType::Fighter)
            .unwrap()
            .efficiency(),
        0.6,
    );
    assert_eq!(regional(&w, wing).efficiency, 60);
    cycle(&mut w, ship, enemy, 0, false);
    assert_eq!(aoww_core::sim::carrier_battle::carrier_battle_deck(&w, ship).unwrap().sorties, 6);
    let file = path("expiry");
    aoww_core::sim::save_state::save_to(&w, &file).unwrap();
    let (mut fresh, _, _, _, _, _, _) = fixture(false);
    aoww_core::sim::save_state::load_from(&mut fresh, &file).unwrap();
    std::fs::remove_file(file).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&fresh), aoww_core::sim::world_day::checksum(&w));
    for state in [&mut w, &mut fresh] {
        state.day = 2;
        state.event_queue.script_military_hour = Some(48);
        tick_timed_unit_leader_traits(state, 48);
        tick_carrier_recoveries(state, 48);
        tick_carrier_sortie_phases(state, 48);
        near(
            aoww_core::sim::carrier_sortie_modifiers::carrier_sortie_modifiers(state, CountryId(0), ship, AirWingType::Fighter)
                .unwrap()
                .efficiency(),
            0.5,
        );
        cycle(state, ship, enemy, 24, false);
        assert_eq!(aoww_core::sim::carrier_battle::carrier_battle_deck(state, ship).unwrap().sorties, 5);
        aoww_core::sim::naval_organization::set_parent_fleet_admiral(state, CountryId(0), parent, None).unwrap();
        assert_eq!(
            aoww_core::sim::carrier_sortie_modifiers::carrier_sortie_modifiers(state, CountryId(0), ship, AirWingType::Fighter)
                .unwrap()
                .admiral_fighter,
            0.0
        );
    }
    assert_eq!(aoww_core::sim::world_day::checksum(&fresh), aoww_core::sim::world_day::checksum(&w));
}
#[test]
fn carrier_sortie_negative_total_clamps_before_actual_plane_count_without_inventing_floor() {
    let (mut w, wing, _, ship, enemy, _, _) = fixture(false);
    w.countries.country_mods[0].carrier_sortie_efficiency = -2.0;
    near(
        aoww_core::sim::carrier_sortie_modifiers::carrier_sortie_modifiers(&w, CountryId(0), ship, AirWingType::Fighter)
            .unwrap()
            .efficiency(),
        0.0,
    );
    let a = regional(&w, wing);
    assert_eq!((a.efficiency, a.sorties), (0, 0));
    let fuel = w.pools.fuel[0];
    cycle(&mut w, ship, enemy, 0, false);
    assert_eq!(aoww_core::sim::carrier_battle::carrier_battle_deck(&w, ship).unwrap().last_cycle_hour, None);
    assert_eq!(w.pools.fuel[0], fuel);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native carrier, admiral and sortie trait rows")]
fn native_carrier_sortie_country_aliases_and_director_trait_have_actual_carrier_sources() {
    let (mut w, data) = aoww_core::testkit::real_world(WarMode::None).expect("native data required");
    let rows = &data.characters.navy_traits.traits;
    near(rows["air_controller"].modifiers["sortie_efficiency"] as f64, 0.1);
    near(rows["flight_deck_manager"].modifiers["sortie_efficiency"] as f64, 0.1);
    near(rows["fighter_director"].modifiers["fighter_sortie_efficiency"] as f64, 0.2);
    let mut m = aoww_core::modifiers::CountryMods::default();
    m.add("sortie_efficiency", 0.1);
    m.add("fighter_sortie_efficiency", 0.2);
    near(m.carrier_sortie_efficiency as f64, 0.1);
    near(m.carrier_fighter_sortie_efficiency as f64, 0.2);
    let carrier = w
        .naval
        .runtime
        .active_ships()
        .find(|s| {
            s.fleet.is_some()
                && aoww_core::sim::carrier_aircraft::carrier_deck_capacity(&w, s.id.0) > 0
                && !aoww_core::sim::naval_organization::naval_parent_admiral_candidates(&w, CountryId(s.owner)).is_empty()
        })
        .unwrap();
    let (ship, owner, runtime) = (carrier.id.0, carrier.owner, carrier.fleet.unwrap());
    let tf = *w.naval.fleets.iter().find(|(_, id)| **id == runtime).unwrap().0;
    let parent = aoww_core::sim::naval_organization::naval_taskforce_parent(&w, tf).unwrap();
    let ch = aoww_core::sim::naval_organization::naval_parent_admiral_candidates(&w, CountryId(owner))[0];
    aoww_core::sim::naval_organization::set_parent_fleet_admiral(&mut w, CountryId(owner), parent, Some(ch)).unwrap();
    if navy_leader_has_trait(&w, ch, "fighter_director") {
        assert!(change_navy_leader_trait(&mut w, ch, "fighter_director", false));
    }
    let before =
        aoww_core::sim::carrier_sortie_modifiers::carrier_sortie_modifiers(&w, CountryId(owner), ship, AirWingType::Fighter).unwrap();
    let general = aoww_core::sim::carrier_sortie_modifiers::carrier_sortie_modifiers(&w, CountryId(owner), ship, AirWingType::CAS).unwrap();
    assert!(before.efficiency() > 0.0);
    assert!(change_navy_leader_trait(&mut w, ch, "fighter_director", true));
    let after =
        aoww_core::sim::carrier_sortie_modifiers::carrier_sortie_modifiers(&w, CountryId(owner), ship, AirWingType::Fighter).unwrap();
    near((after.admiral_fighter - before.admiral_fighter) as f64, 0.2);
    near(after.efficiency() - before.efficiency(), before.base_efficiency as f64 * 0.2);
    assert_eq!(
        aoww_core::sim::carrier_sortie_modifiers::carrier_sortie_modifiers(&w, CountryId(owner), ship, AirWingType::CAS).unwrap(),
        general
    );
    assert!(
        !aoww_core::sim::naval_admiral_traits::naval_parent_trait_modifiers(&w, CountryId(owner), parent)
            .unwrap()
            .unsupported
            .iter()
            .any(|k| k == "fighter_director.fighter_sortie_efficiency")
    );
}

#[test]
fn carrier_module_capital_flag_preserves_deck_type_and_cruiser_promotion() {
    use aoww_core::naval_ship_catalog::HullDef;
    use aoww_core::naval_ship_catalog::ModuleDef;
    use aoww_core::naval_ship_catalog::ShipCatalog;
    let mut catalog = ShipCatalog::default();
    for (id, kind) in [("carrier_base", "carrier"), ("cruiser", "screen_ship")] {
        catalog.hulls.insert(
            id.into(),
            HullDef {
                name: id.into(),
                ship_kind: Some(kind.into()),
                stats: BTreeMap::from([("max_strength".into(), 100.0)]),
                ..Default::default()
            },
        );
    }
    catalog.hulls.insert(
        "carrier_child".into(),
        HullDef { name: "carrier_child".into(), parent: Some("carrier_base".into()), ..Default::default() },
    );
    catalog.modules.insert(
        "capital_module".into(),
        ModuleDef {
            name: "capital_module".into(),
            add_equipment_type: Some("capital_ship".into()),
            add_stats: BTreeMap::from([("carrier_size".into(), 3.0)]),
            ..Default::default()
        },
    );
    let fit = BTreeMap::from([("slot".into(), "capital_module".into())]);
    for hull in ["carrier_base", "carrier_child"] {
        let d = catalog.compose_design(hull, &fit, &BTreeMap::new(), false).unwrap();
        assert_eq!(d.ship_kind.as_deref(), Some("carrier"));
        assert_eq!(d.stats.carrier_size, 3.0);
    }
    assert_eq!(catalog.compose_design("cruiser", &fit, &BTreeMap::new(), false).unwrap().ship_kind.as_deref(), Some("capital_ship"));
}
