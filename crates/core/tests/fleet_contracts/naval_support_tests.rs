//! Explicit prototype geometry/actors, plus separately marked installed-native witnesses.
use aoww_core::map::ProvKind;
use aoww_core::naval_ship_runtime::ShipId;
use aoww_core::naval_ship_runtime::ShipStatus;
use aoww_core::sim::NavalMission;
use aoww_core::sim::World;
use aoww_core::sim::naval_support::NavalSupportEffects;
use aoww_core::testkit::scenarios::NavalSearchStatsCacheExt;
use aoww_core::testkit::scenarios::naval_range_px;
use aoww_core::testkit::scenarios::refresh_airport_ground_supply;
use aoww_core::testkit::scenarios::set_fleet_aggression;
use aoww_core::testkit::scenarios::supply_seeds;
use aoww_world::types::VoyagePhase;

#[test]
fn actual_support_only_named_taskforce_survives_hours_day_and_header_but_invalid_members_do_not() {
    let (mut w, port, original, [combat, support, repair]) = fixture();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::AirNavy(aoww_core::sim::AirNavyCommand::CreateNamedFleet {
            owner: CountryId(0),
            base_prov: port,
            ships: vec![support, repair],
        })],
    );
    let runtime = w.naval.runtime.ship(ShipId(support)).unwrap().fleet.unwrap();
    let taskforce = *w.naval.fleets.iter().find(|(_, id)| **id == runtime).unwrap().0;
    assert_ne!(taskforce, original);
    let original_runtime = w.naval.fleets[&original];
    assert_eq!(w.naval.runtime.ship(ShipId(combat)).unwrap().fleet, Some(original_runtime));
    let formation = w.naval.fleet_registry.fleets.iter().find(|f| f.id == taskforce).unwrap();
    assert_eq!((formation.capitals, formation.screens, formation.submarines), (0, 0, 0));
    assert_eq!(w.naval.runtime.fleet(runtime).unwrap().members.len(), 2);
    assert!(
        [support, repair]
            .iter()
            .all(|&id| w.naval.runtime.ship(ShipId(id)).unwrap().role == aoww_core::naval_ship_catalog::ShipRole::Other)
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[
            Command::AirNavy(aoww_core::sim::AirNavyCommand::SetFleetHold { owner: CountryId(0), fleet_id: taskforce, stay: true }),
            Command::AirNavy(aoww_core::sim::AirNavyCommand::SetFleetMission {
                owner: CountryId(0),
                fleet_id: original,
                mission: NavalMission::Patrol,
                target_zone: Some(0),
            }),
        ],
    );
    // A real active taskforce ensures naval_operations_hour reaches cleanup,
    // rather than its all-Hold/no-voyage fast return.
    let source = w.clone();
    // This calls the real next-hour cleanup, then the normal dated World step.
    naval_operations_hour(&mut w, 1);
    assert_eq!(w.air.hour_runtime.last_navy_hour, Some(1));
    assert!(w.naval.fleet_registry.fleets.iter().any(|f| f.id == taskforce));
    assert_eq!(w.naval.fleets[&taskforce], runtime);
    let day = w.day;
    aoww_core::sim::world_day::step_day(&mut w);
    assert_eq!(w.day, day + 1);
    reconcile_forces(&mut w);
    assert!(w.naval.fleet_registry.fleets.iter().any(|f| f.id == taskforce && f.owner == 0));
    for id in [support, repair] {
        assert_eq!(w.naval.runtime.ship(ShipId(id)).unwrap().fleet, Some(runtime));
    }
    let restored = roundtrip(&w);
    assert_eq!(restored.naval.fleets[&taskforce], runtime);
    // Formal co-located detach creates an actually empty taskforce, not a
    // forged zero aggregate. A true loss uses the runtime's physical sink API.
    let mut empty = source.clone();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut empty,
        &[Command::AirNavy(aoww_core::sim::AirNavyCommand::TransferNamedShips {
            owner: CountryId(0),
            ships: vec![support, repair],
            target: None,
        })],
    );
    assert!(empty.naval.runtime.fleet(runtime).is_none_or(|f| f.members.is_empty()));
    naval_operations_hour(&mut empty, 1);
    assert!(!empty.naval.fleet_registry.fleets.iter().any(|f| f.id == taskforce));
    assert!(!empty.naval.fleets.contains_key(&taskforce));
    let mut sunk = source.clone();
    sunk.naval.runtime.apply_combat_outcomes(&[(ShipId(support), 0.0), (ShipId(repair), 0.0)], sunk.day).unwrap();
    naval_operations_hour(&mut sunk, 1);
    assert!(!sunk.naval.fleet_registry.fleets.iter().any(|f| f.id == taskforce));
    // Deliberately mismatched ownership is a negative structural input; it
    // cannot lend another country's live members to the engine mirror.
    let mut wrong = source.clone();
    wrong.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == taskforce).unwrap().owner = 1;
    naval_operations_hour(&mut wrong, 1);
    assert!(!wrong.naval.fleet_registry.fleets.iter().any(|f| f.id == taskforce));
}

use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::RAIL_LAND;
use aoww_core::sim::WarMode;
use aoww_core::sim::WeatherCondition;
use aoww_core::sim::naval_ships::named_counts;
use aoww_core::sim::res;
use aoww_core::testkit::scenarios::advance_naval_navigation;
use aoww_core::testkit::scenarios::advance_naval_organisation;
use aoww_core::testkit::scenarios::advance_naval_repair_returns;
use aoww_core::testkit::scenarios::advance_naval_support_wear;
use aoww_core::testkit::scenarios::apply_naval_organisation_damage;
use aoww_core::testkit::scenarios::move_named_fleet_to;
use aoww_core::testkit::scenarios::named_naval_combat_hour;
use aoww_core::testkit::scenarios::naval_country_modifiers;
use aoww_core::testkit::scenarios::naval_operations_hour;
use aoww_core::testkit::scenarios::naval_refit_docked;
use aoww_core::testkit::scenarios::naval_resource_need;
use aoww_core::testkit::scenarios::naval_work_day;
use aoww_core::testkit::scenarios::prepare_naval_support_wear_interval;
use aoww_core::testkit::scenarios::reconcile_forces;
use aoww_core::testkit::scenarios::reconcile_naval_support_crews;
use aoww_core::testkit::scenarios::resolve_naval_support_fit;
use aoww_core::testkit::scenarios::settle_naval_refit_port_captures;
use aoww_core::testkit::scenarios::settle_naval_supported_report;
use aoww_core::testkit::scenarios::synchronize_naval_counts;
use aoww_core::testkit::scenarios::tick_naval_search;
use aoww_core::testkit::script;
use std::sync::Arc;
fn fixture() -> (World, u32, u32, [u64; 3]) {
    fixture_with_combat_fuel(0)
}
fn fixture_with_combat_fuel(fuel: u32) -> (World, u32, u32, [u64; 3]) {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "aoww-support-prototype-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(dir.join("common/units/equipment")).unwrap();
    std::fs::create_dir_all(dir.join("common/modifiers")).unwrap();
    std::fs::write(dir.join("common/units/equipment/test.txt"),r#"equipments={
        prototype_combat={type=capital_ship lg_attack=0.25 surface_visibility=10 surface_detection=20 max_strength=400 build_cost_ic=10 naval_range=10000 naval_speed=32 reliability=0.8 manpower=100 fuel_consumption=0}
        support_ship_1={type=support_ship max_strength=30 build_cost_ic=10 naval_range=3500 naval_speed=32 reliability=0.8 manpower=250 fuel_consumption=0 resources={steel=2} modifier_stat={modifier=naval_general_support value=100 type=naval_support}}
        support_ship_refit={archetype=support_ship_1 type=support_ship max_strength=40 build_cost_ic=20 manpower=350 can_convert_from={support_ship_1} modifier_stat={modifier=naval_general_support value=150 type=naval_support}}
        repair_ship_refit={archetype=repair_ship_1 type=support_ship max_strength=40 build_cost_ic=20 manpower=300 can_convert_from={repair_ship_1} modifier_stat={modifier=naval_repair_support value=100 type=naval_support}}
        repair_ship_1={type=support_ship max_strength=30 build_cost_ic=10 naval_range=3500 naval_speed=32 reliability=0.8 manpower=300 fuel_consumption=0 resources={steel=2} modifier_stat={modifier=naval_repair_support value=100 type=naval_support}}
    }"#.replace("manpower=100 fuel_consumption=0}",&format!("manpower=100 fuel_consumption={fuel}}}"))).unwrap();
    std::fs::write(
        dir.join("common/units/test.txt"),
        r#"sub_units={
        prototype_combat={type={capital_ship} need={prototype_combat=1} max_organisation=40}
        support_ship={type={support_ship} need={support_ship_1=1} max_organisation=40}
        repair_ship={type={support_ship} need={repair_ship_1=1} max_organisation=40}
    }"#,
    )
    .unwrap();
    std::fs::write(dir.join("common/modifiers/00_static_modifiers.txt"),"naval_general_support={max_organisation=0.2 navy_max_range_factor=0.2 naval_morale_factor=0.2} naval_repair_support={naval_critical_effect_factor=-0.25 naval_ship_recovery_chance=0.1 naval_attrition=-0.075}").unwrap();
    std::fs::create_dir_all(dir.join("common/technologies")).unwrap();
    std::fs::write(dir.join("common/technologies/test.txt"),"technologies={prototype_wear_stop={naval_repair_support_factor=100 research_cost=1} prototype_no_repair={naval_repair_support_factor=-1 research_cost=1} prototype_recipient_unlock={research_cost=1 enable_equipments={prototype_combat}} prototype_support_axes={research_cost=1 naval_general_support_factor=0.5 naval_general_support_value_factor=0.25 naval_repair_support_factor=-0.25 naval_repair_support_value_factor=0.5}}").unwrap();
    let catalog = aoww_core::naval_ship_catalog::ShipCatalog::load(&dir).unwrap();
    let intel = aoww_core::intelligence::load(&dir).unwrap();
    let tech = aoww_core::tech::load(&dir).unwrap();
    for file in [
        "common/units/equipment/test.txt",
        "common/units/test.txt",
        "common/modifiers/00_static_modifiers.txt",
        "common/technologies/test.txt",
    ] {
        std::fs::remove_file(dir.join(file)).unwrap();
    }
    for sub in ["common/units/equipment", "common/units", "common/modifiers", "common/technologies", "common"] {
        std::fs::remove_dir(dir.join(sub)).unwrap();
    }
    std::fs::remove_dir(dir).unwrap();
    let (_, mut data) = aoww_core::testkit::coastal_world(WarMode::None);
    data.naval_catalog = Arc::new(catalog);
    data.intel_data = Arc::new(intel);
    data.tech = tech;
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(12, 7, 1)), &data, WarMode::None, 1.0);
    w.naval.fleet_registry.fleets.clear();
    w.naval.fleets.clear();
    w.naval.runtime = Default::default();
    w.naval.navigation_runtime = Default::default();
    w.pools.ships.fill(0);
    w.pools.submarines.fill(0);
    w.buildings.offsite_buildings[0][2] = 60;
    w.buildings.state_dock.fill(0);
    w.pools.manpower[0] = 10_000;
    let port = *w.st.naval_base_provinces.iter().find(|&&p| w.controller[p as usize] == 0).unwrap();
    Arc::make_mut(&mut w.st).naval_bases[port as usize] = 5;
    // Explicit prototype research source: even the small catalog grants the
    // combat hull through the same literal-level AST used by native models.
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_technology={prototype_recipient_unlock=1}"), 0);
    assert!(aoww_core::sim::equipment_designs::design_type_unlocked(&w, aoww_types::CountryId(0), "prototype_combat"));
    for (hull, name) in [("prototype_combat", "Combat"), ("support_ship_1", "Support"), ("repair_ship_1", "Repair")] {
        let _ = aoww_core::sim::world_commands::apply_commands(
            &mut w,
            &[Command::AirNavy(aoww_core::sim::AirNavyCommand::BuildNamedShip {
                owner: CountryId(0),
                hull: hull.into(),
                variant: None,
                name: name.into(),
                port,
                dockyards: 5,
            })],
        );
    }
    assert_eq!(w.naval.work.len(), 3);
    let manpower = w.pools.manpower[0];
    naval_work_day(&mut w, &[60, 0]);
    assert!(w.naval.work.iter().all(|q| q.status == "completed"));
    assert_eq!(manpower - w.pools.manpower[0], 550, "only real support hull crew costs are newly modeled");
    let ids = ["Combat", "Support", "Repair"].map(|name| w.naval.runtime.active_ships().find(|s| s.name == name).unwrap().id.0);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::AirNavy(aoww_core::sim::AirNavyCommand::CreateNamedFleet { owner: CountryId(0), base_prov: port, ships: ids.to_vec() })],
    );
    let fleet = w.naval.fleet_registry.fleets.iter().find(|f| f.owner == 0).unwrap().id;
    (w, port, fleet, ids)
}
fn attach(w: &mut World, port: u32, key: &str, value: f64) {
    let state = aoww_core::sim::world_map_state::state_of_province(w, port).unwrap();
    let id = w.st.states[state].id;
    aoww_core::script::effect_dispatch::run_effects(w, &script(&format!("{id}={{add_state_modifier={{modifier={{{key}={value}}}}}}}")), 0);
}
fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6, "{a} != {b}");
}
fn put_at_sea(w: &mut World, fleet: u32, port: u32) -> u32 {
    let sea = *w.st.map.neighbors(port as usize).iter().find(|&&p| w.st.map.defs[p as usize].kind == ProvKind::Sea).unwrap();
    let id = w.naval.fleets[&fleet];
    let row = w.naval.navigation_runtime.fleets.iter_mut().find(|r| r.fleet == id.0).unwrap();
    // Explicit bounded geography placement; all effects still resolve actual
    // registry membership and this physical navigation cursor.
    row.route = vec![sea];
    row.leg = 0;
    row.progress_mm = 0;
    row.last_hour = 0;
    row.destination_zone = None;
    sea
}
fn full(w: &World, _label: &str) -> Vec<u8> {
    let path = aoww_core::testkit::TempSave::new("support");
    aoww_core::sim::save_state::save_to(w, &path).unwrap();
    aoww_core::save::read(&path).unwrap()
}
fn roundtrip(w: &World) -> World {
    let path = aoww_core::testkit::TempSave::new("support-reader");
    aoww_core::sim::save_state::save_to(w, &path).unwrap();
    let bytes = aoww_core::save::read(&path).unwrap();
    let mut restored = w.clone();
    restored.naval.support_runtime = Default::default();
    aoww_core::sim::save_state::load_from(&mut restored, &path).unwrap();
    assert_eq!(full(&restored, "rewritten"), bytes);
    restored
}

#[test]
fn formal_support_builds_crew_and_state_factors_reach_all_six_real_effect_inputs_once() {
    let (mut w, port, _, [combat, support, repair]) = fixture();
    assert_eq!(aoww_core::sim::naval_support::naval_support_crew(&w, support), Some((250, 250)));
    assert_eq!(aoww_core::sim::naval_support::naval_support_crew(&w, repair), Some((300, 300)));
    let base = aoww_core::sim::naval_support::naval_ship_support_info(&w, combat);
    close(base.general_ratio, 0.25);
    close(base.repair_ratio, 0.25);
    close(base.organisation, 0.05);
    close(base.range, 0.05);
    close(base.morale, 0.05);
    close(base.critical_effect, -0.0625);
    close(base.recovery_chance, 0.025);
    close(base.attrition, -0.01875);
    attach(&mut w, port, "naval_general_support_value_factor", 1.0);
    attach(&mut w, port, "naval_general_support_factor", 0.5);
    attach(&mut w, port, "naval_repair_support_value_factor", 1.0);
    attach(&mut w, port, "naval_repair_support_factor", 0.5);
    let boost = aoww_core::sim::naval_support::naval_ship_support_info(&w, combat);
    close(boost.general_ratio, 0.5);
    close(boost.repair_ratio, 0.5);
    close(boost.organisation, 0.15);
    close(boost.range, 0.15);
    close(boost.morale, 0.15);
    close(boost.critical_effect, -0.1875);
    close(boost.recovery_chance, 0.075);
    close(boost.attrition, -0.05625);
    assert_eq!(aoww_core::sim::naval_support::naval_ship_support_sources(&w, combat), vec![support, repair]);
    assert_eq!(aoww_core::sim::naval_condition::naval_ship_organisation(&w, combat), Some((46.0, 46.0)));
    attach(&mut w, port, "naval_general_support_value_factor", -1.0);
    attach(&mut w, port, "naval_general_support_factor", -0.5);
    attach(&mut w, port, "naval_repair_support_value_factor", -1.0);
    attach(&mut w, port, "naval_repair_support_factor", -0.5);
    assert_eq!(
        aoww_core::sim::naval_support::naval_ship_support_info(&w, combat),
        base,
        "zero net ledger has exactly the unmodified source result"
    );
    attach(&mut w, port, "naval_general_support_value_factor", -2.0);
    attach(&mut w, port, "naval_repair_support_factor", -2.0);
    let negative = aoww_core::sim::naval_support::naval_ship_support_info(&w, combat);
    close(negative.general_ratio, 0.0);
    close(negative.organisation, 0.0);
    close(negative.recovery_chance, 0.0);
    close(negative.critical_effect, 0.0);
    close(negative.attrition, 0.0);
}

#[test]
fn damaged_uncrewed_foreign_unavailable_and_other_fleet_sources_cannot_leak() {
    let (mut w, port, fleet, [combat, support, _]) = fixture();
    let base = aoww_core::sim::naval_support::naval_ship_support_info(&w, combat).general_ratio;
    w.naval.runtime.apply_combat_outcomes(&[(ShipId(support), 15.0)], w.day).unwrap();
    close(aoww_core::sim::naval_support::naval_ship_support_info(&w, combat).general_ratio, base * 0.5);
    let mut unavailable = w.clone();
    unavailable.naval.runtime.set_dockyard_unavailable(0, ShipId(support), true).unwrap();
    close(aoww_core::sim::naval_support::naval_ship_support_info(&unavailable, combat).general_ratio, 0.0);
    let mut uncrewed = w.clone();
    let r = uncrewed.naval.support_runtime.crews.iter_mut().find(|r| r.ship == support).unwrap();
    r.staffed = 0;
    uncrewed.pools.manpower[0] = 249;
    reconcile_naval_support_crews(&mut uncrewed);
    assert_eq!(uncrewed.pools.manpower[0], 249);
    close(aoww_core::sim::naval_support::naval_ship_support_info(&uncrewed, combat).general_ratio, 0.0);
    let mut captured = w.clone();
    captured.naval.runtime.capture_ship(ShipId(support), 1).unwrap();
    synchronize_naval_counts(&mut captured, &named_counts(&w));
    close(aoww_core::sim::naval_support::naval_ship_support_info(&captured, combat).general_ratio, 0.0);
    let mut enemy_port = w.clone();
    enemy_port.controller[port as usize] = aoww_types::CountryId(1);
    enemy_port.wars.declare(0, 1);
    assert_eq!(aoww_core::sim::naval_support::naval_ship_support_info(&enemy_port, combat), NavalSupportEffects::default());
    let mut other = w.clone();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut other,
        &[Command::AirNavy(aoww_core::sim::AirNavyCommand::TransferNamedShips { owner: CountryId(0), ships: vec![support], target: None })],
    );
    close(aoww_core::sim::naval_support::naval_ship_support_info(&other, combat).general_ratio, 0.0);
    let mut sea = w.clone();
    attach(&mut sea, port, "naval_general_support_value_factor", 99.0);
    put_at_sea(&mut sea, fleet, port);
    close(aoww_core::sim::naval_support::naval_ship_support_info(&sea, combat).general_ratio, base * 0.5);
}

#[test]
fn effective_org_damage_recovery_and_range_consume_real_support_and_source_loss_is_safe() {
    let (mut w, port, fleet, [combat, support, _]) = fixture();
    let mut no_support = w.clone();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut no_support,
        &[Command::AirNavy(aoww_core::sim::AirNavyCommand::TransferNamedShips { owner: CountryId(0), ships: vec![support], target: None })],
    );
    let normal = naval_range_px(&no_support, no_support.naval.fleet_registry.fleets.iter().find(|f| f.id == fleet).unwrap());
    let supported = naval_range_px(&w, w.naval.fleet_registry.fleets.iter().find(|f| f.id == fleet).unwrap());
    let expected = 3150.0 * w.st.defines.naval_range_to_ingame_distance;
    assert!((supported - expected).abs() <= expected.abs() * 4.0 * f32::EPSILON);
    assert!(supported > normal);
    apply_naval_organisation_damage(&mut w, &[(combat, 1.0)], 0, false);
    apply_naval_organisation_damage(&mut no_support, &[(combat, 1.0)], 0, false);
    let before = aoww_core::sim::naval_condition::naval_ship_organisation(&w, combat).unwrap().0;
    let plain = aoww_core::sim::naval_condition::naval_ship_organisation(&no_support, combat).unwrap().0;
    assert!(before > plain);
    advance_naval_organisation(&mut w, 1);
    advance_naval_organisation(&mut no_support, 1);
    assert!(
        aoww_core::sim::naval_condition::naval_ship_organisation(&w, combat).unwrap().0 - before
            > aoww_core::sim::naval_condition::naval_ship_organisation(&no_support, combat).unwrap().0 - plain
    );
    attach(&mut w, port, "naval_general_support_value_factor", -2.0);
    assert!(aoww_core::sim::naval_condition::naval_ship_organisation(&w, combat).unwrap().0 <= 40.0);
    full(&w, "removed-org-source");
}

fn lethal_report(w: &World, ship: u64, hour: u32) -> aoww_core::naval_ship_combat::BattleReport {
    use aoww_core::naval_ship_combat::BattleReport;
    use aoww_core::naval_ship_combat::ShipOutcome;
    use aoww_core::naval_ship_combat::SideOutcome;
    use aoww_core::naval_ship_combat::SunkRecord;
    let s = w.naval.runtime.ship(ShipId(ship)).unwrap();
    BattleReport {
        zone: 0,
        day: w.day,
        hour: Some(hour),
        screening: [1.0; 2],
        hits: vec![],
        sides: [
            SideOutcome {
                ships: vec![ShipOutcome {
                    id: s.id,
                    owner: s.owner,
                    hp_before: s.hp,
                    damage_taken: s.hp,
                    hp_after: 0.0,
                    sunk: true,
                    killed_by: None,
                }],
            },
            SideOutcome::default(),
        ],
        sunk: vec![SunkRecord { ship: s.id, owner: s.owner, side: 0, by: None, weapon: None }],
    }
}
#[test]
fn supported_lethal_settlement_requires_real_repair_budget_and_never_revives_or_rerolls() {
    let (mut w, port, _, [combat, _, repair]) = fixture();
    attach(&mut w, port, "naval_repair_support_factor", 100.0); // true typed source produces bounded chance=1.
    let mut blocked = w.clone();
    aoww_core::sim::naval_construction::work_orders::set_naval_repair_limit(&mut blocked, CountryId(0), 0).unwrap();
    assert!(aoww_core::sim::naval_repair_return::naval_support_recovery_refusal(&blocked, combat).unwrap().contains("budget"));
    let mut fatal = lethal_report(&blocked, combat, 0);
    let got = settle_naval_supported_report(&mut blocked, &mut fatal, 0).unwrap();
    assert!(got.is_empty());
    assert!(fatal.sides[0].ships[0].sunk);
    assert_eq!(blocked.naval.runtime.ship(ShipId(combat)).unwrap().status, ShipStatus::Sunk);
    let mut no_port = w.clone();
    let fleet = no_port.naval.fleet_registry.fleets.iter().find(|f| f.owner == 0).unwrap().id;
    put_at_sea(&mut no_port, fleet, port);
    Arc::make_mut(&mut no_port.st).naval_bases.fill(0);
    aoww_core::script::effect_dispatch::run_effects(&mut no_port, &script("set_technology={prototype_wear_stop=1}"), 0);
    assert!(aoww_core::sim::naval_support::naval_ship_support_info(&no_port, combat).recovery_chance > 1.0);
    assert!(aoww_core::sim::naval_repair_return::naval_support_recovery_refusal(&no_port, combat).unwrap().contains("port"));
    let mut unreachable = lethal_report(&no_port, combat, 0);
    assert!(settle_naval_supported_report(&mut no_port, &mut unreachable, 0).unwrap().is_empty());
    assert_eq!(no_port.naval.runtime.ship(ShipId(combat)).unwrap().status, ShipStatus::Sunk);
    let mut lost_provider = w.clone();
    let mut simultaneous = lethal_report(&lost_provider, combat, 0);
    let donor = lethal_report(&lost_provider, repair, 0);
    simultaneous.sides[0].ships.extend(donor.sides[0].ships.iter().copied());
    simultaneous.sunk.extend(donor.sunk);
    assert!(
        settle_naval_supported_report(&mut lost_provider, &mut simultaneous, 0).unwrap().is_empty(),
        "a provider killed in this actual report cannot rescue the recipient"
    );
    let mut report = lethal_report(&w, combat, 0);
    let recovered = settle_naval_supported_report(&mut w, &mut report, 0).unwrap();
    assert_eq!(recovered, vec![ShipId(combat)]);
    assert!(!report.sides[0].ships[0].sunk);
    assert!(report.sunk.is_empty());
    let ship = w.naval.runtime.ship(ShipId(combat)).unwrap();
    assert_eq!(ship.hp, ship.hp_max * w.st.defines.naval_condition.support_recovery_strength);
    assert!(w.naval.repair_returns.contains_key(&combat));
    assert_eq!(ship.fleet, None, "real repair detachment, no phantom same-fleet support after rescue");
    let voyage = &w.naval.repair_returns[&combat];
    assert_eq!((voyage.phase, voyage.started_hour, voyage.group), (VoyagePhase::Outbound, 0, combat));
    assert_eq!(voyage.route, vec![port]);
    assert_eq!(ship.home_port, None);
    assert_eq!(w.naval.repair_return_last_hour, Some(0));
    assert_eq!(voyage.observed_hp, ship.hp_max);
    let origin = voyage.origin.unwrap();
    let runtime = w.naval.fleets[&origin];
    assert!(w.naval.fleet_registry.fleets.iter().any(|f| f.id == origin && f.owner == ship.owner));
    assert_eq!(w.naval.runtime.fleet(runtime).unwrap().members.len(), 2, "actual support-only origin remains a real fleet");
    roundtrip(&w);
    let retained = ship.hp;
    advance_naval_repair_returns(&mut w, 1);
    naval_work_day(&mut w, &[60, 0]);
    assert!(
        w.naval.runtime.ship(ShipId(combat)).unwrap().hp > retained,
        "real admitted repair scheduler must earn HP with actual yard capacity"
    );
    assert!(w.naval.repair_returns.contains_key(&combat));
    // This is the next chronological settlement after repair hour1, not a
    // retroactive replay at hour0. A final loss clears its live voyage now.
    let mut second = lethal_report(&w, combat, 1);
    assert!(settle_naval_supported_report(&mut w, &mut second, 1).unwrap().is_empty());
    assert_eq!(w.naval.runtime.ship(ShipId(combat)).unwrap().status, ShipStatus::Sunk);
    assert!(!w.naval.repair_returns.contains_key(&combat));
    let before = full(&w, "sunk-before-retry");
    assert!(settle_naval_supported_report(&mut w, &mut second, 1).is_err());
    assert_eq!(full(&w, "sunk-after-retry"), before);
}

#[test]
fn native_rate_sea_wear_uses_real_ship_hp_and_support_remainders_current_header_and_threads() {
    let (mut w, port, fleet, [combat, _, repair]) = fixture();
    put_at_sea(&mut w, fleet, port);
    let mut unsupported = w.clone();
    unsupported.naval.runtime.set_dockyard_unavailable(0, ShipId(repair), true).unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::AirNavy(aoww_core::sim::AirNavyCommand::SetFleetHold { owner: CountryId(0), fleet_id: fleet, stay: true })],
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut unsupported,
        &[Command::AirNavy(aoww_core::sim::AirNavyCommand::SetFleetHold { owner: CountryId(0), fleet_id: fleet, stay: true })],
    );
    prepare_naval_support_wear_interval(&mut w, 0);
    prepare_naval_support_wear_interval(&mut unsupported, 0);
    advance_naval_support_wear(&mut w, 1);
    advance_naval_support_wear(&mut unsupported, 1);
    let row = |w: &World| w.naval.support_runtime.wear.iter().find(|r| r.ship == combat).unwrap().hp_micro;
    assert!(row(&w) > 0 && row(&w) < row(&unsupported));
    let once = w.naval.support_runtime.clone();
    advance_naval_support_wear(&mut w, 1);
    assert_eq!(w.naval.support_runtime, once);
    let mut loaded = roundtrip(&w);
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let eight = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    one.install(|| aoww_core::sim::world_day::step_day(&mut w));
    eight.install(|| aoww_core::sim::world_day::step_day(&mut loaded));
    assert_eq!(full(&w, "one"), full(&loaded, "eight"));
    let mut bad = w.clone();
    bad.naval.support_runtime.wear[0].hp_micro = 1_000_000;
    let path = aoww_core::testkit::TempSave::new("invalid-support");
    assert!(aoww_core::sim::save_state::save_to(&bad, &path).is_err());
    if path.exists() {}
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "installed native project, technology, support hull/class and static effects")]
fn native_support_equipment_unlocked_designed_built_funded_and_exposed_by_player_queries() {
    let (_, native) = aoww_core::testkit::real_world(WarMode::None).expect("native catalogs required");
    let (_, mut data) = aoww_core::testkit::coastal_world(WarMode::None);
    data.tech = native.tech.clone();
    data.special_projects = native.special_projects.clone();
    data.naval_catalog = native.naval_catalog.clone();
    data.equipment = native.equipment.clone();
    data.intel_data = native.intel_data.clone();
    data.defines = native.defines.clone();
    data.buildings = native.buildings.clone();
    data.installed_dlcs = native.installed_dlcs.clone();
    for state in &mut data.states {
        state.resources[res::STEEL] = 100_000;
        state.resources[res::COAL] = 100_000;
        state.coal = 100_000;
    }
    let (prototype, _, _, _) = fixture();
    // The recipient is explicitly synthetic, while its two providers remain
    // native equipment. Carry its raw-AST technology source into this mixed
    // static catalog rather than bypassing the native nonempty-catalog gate.
    let unlock = prototype.st.tech.get(prototype.st.tech.index("prototype_recipient_unlock").unwrap()).unwrap().clone();
    let index = u16::try_from(data.tech.techs.len()).expect("bounded fixture technology count");
    assert!(data.tech.id_to_index.insert(unlock.id.clone(), index).is_none());
    data.tech.techs.push(unlock);
    let catalog = Arc::make_mut(&mut data.naval_catalog);
    catalog.hulls.insert("prototype_combat".into(), prototype.st.naval_catalog.hulls["prototype_combat"].clone());
    catalog.classes.insert("prototype_combat".into(), prototype.st.naval_catalog.classes["prototype_combat"].clone());
    let map = Arc::new(aoww_core::testkit::grid_map(12, 7, 1));
    let port = data
        .states
        .iter()
        .filter(|s| s.owner == Some(0))
        .flat_map(|s| s.provinces.iter())
        .copied()
        .find(|&p| map.defs[p as usize].kind == ProvKind::Land && map.defs[p as usize].coastal)
        .unwrap();
    // Explicit official history input, not coastal candidacy or a relaxed
    // consumer: initialization must construct the operational port ledger.
    data.states.iter_mut().find(|s| s.provinces.contains(&port)).unwrap().naval_bases.push((port, 5));
    let mut w = aoww_core::sim::new_world(map, &data, WarMode::None, 1.0);
    w.naval.fleet_registry.fleets.clear();
    w.naval.fleets.clear();
    w.naval.runtime = Default::default();
    w.naval.navigation_runtime = Default::default();
    w.pools.ships.fill(0);
    w.pools.submarines.fill(0);
    assert_eq!(w.controller[port as usize], 0);
    assert_eq!(aoww_core::sim::naval_construction::work_orders::naval_port_capacity(&w, CountryId(0), port), 5);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("complete_special_project = sp:sp_naval_support_ships add_offsite_building = { type = dockyard level = 30 }"),
        0,
    );
    assert!(aoww_core::sim::special_projects::special_project_completed(
        &w,
        0,
        w.st.special_projects.project("sp_naval_support_ships").unwrap()
    ));
    let dockyards = w.st.defines.naval_line_max;
    for (hull, name) in [("support_ship_1", "Native support"), ("repair_ship_1", "Native repair")] {
        let _ = aoww_core::sim::world_commands::apply_commands(
            &mut w,
            &[Command::AirNavy(aoww_core::sim::AirNavyCommand::BuildNamedShip {
                owner: CountryId(0),
                hull: hull.into(),
                variant: None,
                name: name.into(),
                port,
                dockyards,
            })],
        );
    }
    assert_eq!(w.naval.work.len(), 2);
    assert!(w.naval.work.iter().all(|q| q.cost == 500.0));
    assert!(!aoww_core::sim::equipment_designs::design_type_unlocked(&w, aoww_types::CountryId(0), "prototype_combat"));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_technology={prototype_recipient_unlock=1}"), 0);
    assert!(aoww_core::sim::equipment_designs::design_type_unlocked(&w, aoww_types::CountryId(0), "prototype_combat"));
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::AirNavy(aoww_core::sim::AirNavyCommand::BuildNamedShip {
            owner: CountryId(0),
            hull: "prototype_combat".into(),
            variant: None,
            name: "Prototype recipient".into(),
            port,
            dockyards: 5,
        })],
    );
    assert_eq!(w.naval.work.len(), 3);
    assert!(naval_resource_need(&w)[0][res::STEEL] > 0);
    for _ in 0..60 {
        if w.naval.work.iter().all(|q| q.status == "completed") {
            break;
        }
        aoww_core::sim::world_day::step_day(&mut w);
    }
    assert!(
        w.naval.work.iter().all(|q| q.status == "completed"),
        "real native cost and actual yard pipeline must finish, no direct progress injection"
    );
    let ids = ["Native support", "Native repair"].map(|n| w.naval.runtime.active_ships().find(|s| s.name == n).unwrap().id.0);
    assert_eq!(aoww_core::sim::naval_support::naval_support_crew(&w, ids[0]), Some((250, 250)));
    assert_eq!(aoww_core::sim::naval_support::naval_support_crew(&w, ids[1]), Some((300, 300)));
    let recipient = w.naval.runtime.active_ships().find(|s| s.name == "Prototype recipient").unwrap().id.0;
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::AirNavy(aoww_core::sim::AirNavyCommand::CreateNamedFleet {
            owner: CountryId(0),
            base_prov: port,
            ships: vec![recipient, ids[0], ids[1]],
        })],
    );
    assert!(w.naval.runtime.ship(ShipId(ids[0])).unwrap().fleet.is_some());
    // Independent native source oracle: these literal parameters come from
    // installed static blocks and the two actually built native equipment.
    for (id, keys) in [
        ("naval_general_support", [("max_organisation", 0.2), ("navy_max_range_factor", 0.2), ("naval_morale_factor", 0.2)]),
        (
            "naval_repair_support",
            [("naval_critical_effect_factor", -0.25), ("naval_ship_recovery_chance", 0.1), ("naval_attrition", -0.075)],
        ),
    ] {
        let block = &w.st.intel_data.static_modifiers[id];
        for (key, expected) in keys {
            close(block.iter().find(|(k, _)| k == key).unwrap().1 as f64, expected);
        }
    }
    let effects = aoww_core::sim::naval_support::naval_ship_support_info(&w, recipient);
    close(effects.general_ratio, 0.25);
    close(effects.repair_ratio, 0.25);
    close(effects.organisation, 0.05);
    close(effects.range, 0.05);
    close(effects.morale, 0.05);
    close(effects.critical_effect, -0.0625);
    close(effects.recovery_chance, 0.025);
    close(effects.attrition, -0.01875);
    // Native choice technology through real AST aggregate, with direct state
    // additions composed once. Synthetic recipient is explicitly not native.
    for id in ["sp_naval_support_ships_pick_a", "sp_naval_repair_ships_pick_a"] {
        let source = w.st.tech.get(w.st.tech.index(id).unwrap()).unwrap().country_modifiers;
        if id == "sp_naval_support_ships_pick_a" {
            close(source.naval_general_support_value_factor as f64, 0.25);
            close(source.naval_general_support_factor as f64, -0.1);
        } else {
            close(source.naval_repair_support_value_factor as f64, 0.25);
            close(source.naval_repair_support_factor as f64, -0.1);
        }
    }
    let grant = script("set_technology={sp_naval_support_ships_pick_a=1 sp_naval_repair_ships_pick_a=1}");
    let remove = script("set_technology={sp_naval_support_ships_pick_a=0 sp_naval_repair_ships_pick_a=0}");
    aoww_core::script::effect_dispatch::run_effects(&mut w, &grant, 0);
    close(w.countries.country_mods[0].naval_general_support_value_factor as f64, 0.25);
    close(w.countries.country_mods[0].naval_general_support_factor as f64, -0.1);
    close(w.countries.country_mods[0].naval_repair_support_value_factor as f64, 0.25);
    close(w.countries.country_mods[0].naval_repair_support_factor as f64, -0.1);
    close(aoww_core::sim::naval_support::naval_ship_support_info(&w, recipient).organisation, 0.2 * 0.25 * 1.25 * 0.9);
    close(aoww_core::sim::naval_support::naval_ship_support_info(&w, recipient).recovery_chance, 0.1 * 0.25 * 1.25 * 0.9);
    attach(&mut w, port, "naval_general_support_value_factor", 0.5);
    attach(&mut w, port, "naval_general_support_factor", 0.2);
    close(aoww_core::sim::naval_support::naval_ship_support_info(&w, recipient).organisation, 0.2 * 0.25 * 1.75 * 1.1);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &remove, 0);
    close(aoww_core::sim::naval_support::naval_ship_support_info(&w, recipient).organisation, 0.2 * 0.25 * 1.5 * 1.2);
    close(aoww_core::sim::naval_support::naval_ship_support_info(&w, recipient).recovery_chance, 0.025);
    // Reapplying the original native sources must reconstruct the same
    // projection, not add onto a stale cache. Reader rebuild follows it too.
    aoww_core::script::effect_dispatch::run_effects(&mut w, &grant, 0);
    let reapplied = aoww_core::sim::naval_support::naval_ship_support_info(&w, recipient);
    close(reapplied.organisation, 0.2 * 0.25 * 1.75 * 1.1);
    close(reapplied.recovery_chance, 0.1 * 0.25 * 1.25 * 0.9);
    aoww_core::testkit::steps::refresh_country_mods_of(&mut w, 0);
    assert_eq!(aoww_core::sim::naval_support::naval_ship_support_info(&w, recipient), reapplied);
    let mut loaded = roundtrip(&w);
    assert_eq!(aoww_core::sim::naval_support::naval_ship_support_info(&loaded, recipient), reapplied);
    for current in [&mut w, &mut loaded] {
        aoww_core::script::effect_dispatch::run_effects(current, &remove, 0);
        close(aoww_core::sim::naval_support::naval_ship_support_info(current, recipient).organisation, 0.2 * 0.25 * 1.5 * 1.2);
        close(aoww_core::sim::naval_support::naval_ship_support_info(current, recipient).recovery_chance, 0.025);
    }
    assert_eq!(full(&w, "native-remove-again"), full(&loaded, "native-remove-again-loaded"));
}

#[test]
fn missing_or_nonfinite_native_static_source_is_visible_and_cannot_accept_fake_effects() {
    let (w, port, _, [combat, _, _]) = fixture();
    for nonfinite in [false, true] {
        let mut bad = w.clone();
        let intel = Arc::make_mut(&mut Arc::make_mut(&mut bad.st).intel_data);
        if nonfinite {
            intel
                .static_modifiers
                .get_mut("naval_general_support")
                .unwrap()
                .iter_mut()
                .find(|(k, _)| k == "naval_morale_factor")
                .unwrap()
                .1 = f32::NAN;
        } else {
            intel.static_modifiers.remove("naval_repair_support");
        }
        attach(&mut bad, port, "naval_general_support_factor", 100.0);
        assert_eq!(aoww_core::sim::naval_support::naval_ship_support_info(&bad, combat), NavalSupportEffects::default());
        let reason = aoww_core::sim::naval_support::naval_support_catalog_refusal(&bad).unwrap();
        assert!(reason.contains(if nonfinite { "non-finite" } else { "missing" }));
    }
}

#[test]
fn actual_docked_refit_capture_immediately_saves_pending_cohort_and_new_owner_funds_exactly_once() {
    let (mut w, port, _, [combat, support, repair]) = fixture();
    let old_pool = w.pools.manpower[0];
    // Ordinary foreign annex does not inherit ships. A real occupied refit
    // yard captures only the live ships actually docked there.
    assert_eq!(aoww_core::sim::naval_construction::work_orders::naval_port_capacity(&w, CountryId(0), port), 5);
    assert!(aoww_core::sim::naval_construction::work_orders::naval_dockyard_counts(&w)[0] >= 2);
    for (id, target) in [(support, "support_ship_refit"), (repair, "repair_ship_refit")] {
        // Same-hull/same-module requests are correctly refused as no change.
        // Use a real permitted hull conversion and keep it queued at the yard.
        let order = aoww_core::sim::naval_construction::work_orders::queue_ship_refit(&mut w, CountryId(0), id, target, None, 1).unwrap();
        let queued = w.naval.work.iter().find(|q| q.id == order).unwrap();
        assert!(queued.cost > 0.0);
        assert_eq!(queued.progress, 0.0);
        assert_eq!(queued.status, "queued");
        assert!(naval_refit_docked(&w, id, port));
        assert_eq!(w.naval.runtime.ship(ShipId(id)).unwrap().status, ShipStatus::Repairing);
    }
    let state = aoww_core::sim::world_map_state::state_of_province(&w, port).unwrap();
    let state_id = w.st.states[state].id;
    let winner = w.st.tags[1].clone();
    w.wars.declare(0, 1);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("{state_id}={{transfer_state_to={winner}}}")), 1);
    assert_eq!(w.controller[port as usize], 1);
    settle_naval_refit_port_captures(&mut w);
    assert!(w.alive[0]);
    assert_eq!(w.naval.runtime.ship(ShipId(support)).unwrap().owner, 1);
    assert_eq!(aoww_core::sim::naval_support::naval_support_crew(&w, support), Some((0, 250)));
    assert_eq!(aoww_core::sim::naval_support::naval_support_crew(&w, repair), Some((0, 300)));
    assert_eq!(aoww_core::sim::naval_support::naval_ship_support_info(&w, combat), NavalSupportEffects::default());
    assert_eq!(w.pools.manpower[0], old_pool, "captured cohort never refunds spent men");
    // No intervening hour/reconcile before the actual current Header reader.
    let mut loaded = roundtrip(&w);
    loaded.pools.manpower[1] = 249;
    reconcile_naval_support_crews(&mut loaded);
    assert_eq!(loaded.pools.manpower[1], 249);
    assert_eq!(aoww_core::sim::naval_support::naval_support_crew(&loaded, support), Some((0, 250)));
    loaded.pools.manpower[1] = 550;
    reconcile_naval_support_crews(&mut loaded);
    assert_eq!(loaded.pools.manpower[1], 0);
    assert_eq!(aoww_core::sim::naval_support::naval_support_crew(&loaded, support), Some((250, 250)));
    assert_eq!(aoww_core::sim::naval_support::naval_support_crew(&loaded, repair), Some((300, 300)));
    reconcile_naval_support_crews(&mut loaded);
    assert_eq!(loaded.pools.manpower[1], 0);
    roundtrip(&loaded);
}

#[test]
fn full_header_reader_and_writer_reject_forged_crew_identity_requirement_and_pending_owner() {
    let (w, _, _, [combat, _, _]) = fixture();
    let bytes = full(&w, "valid-crew-book");
    let original = postcard::to_stdvec(&w.naval.support_runtime).unwrap();
    let offsets =
        bytes.windows(original.len()).enumerate().filter_map(|(i, b)| (b == original.as_slice()).then_some(i)).collect::<Vec<_>>();
    assert_eq!(offsets.len(), 1, "unique complete support section required for payload witness");
    for case in 0..4 {
        let mut bad = w.clone();
        let row = &mut bad.naval.support_runtime.crews[0];
        match case {
            0 => row.ship = combat,
            1 => row.required += 1,
            2 => row.pending_owner = Some(1),
            _ => row.staffed = row.required + 1,
        }
        let path = aoww_core::testkit::TempSave::new("support-invalid");
        assert!(aoww_core::sim::save_state::save_to(&bad, &path).is_err(), "writer case {case}");
        let payload = postcard::to_stdvec(&bad.naval.support_runtime).unwrap();
        let mut tampered = bytes.clone();
        tampered.splice(offsets[0]..offsets[0] + original.len(), payload);
        aoww_core::save::write(&path, tampered).unwrap();
        let mut restored = w.clone();
        let error = aoww_core::sim::save_state::load_from(&mut restored, &path).unwrap_err();
        assert!(error.to_string().contains("naval support"), "reader case {case}: {error}");
    }
}

#[test]
fn stationary_active_leg_and_paused_entered_edge_use_native_moving_parameter_only_when_moving() {
    let (mut stationary, port, fleet, [combat, _, _]) = fixture();
    let sea = put_at_sea(&mut stationary, fleet, port);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut stationary,
        &[Command::AirNavy(aoww_core::sim::AirNavyCommand::SetFleetHold { owner: CountryId(0), fleet_id: fleet, stay: true })],
    );
    let mut moving = stationary.clone();
    moving.naval.hold_orders.remove(&fleet);
    let next = *moving.st.map.neighbors(sea as usize).iter().find(|&&p| moving.st.map.defs[p as usize].kind == ProvKind::Sea).unwrap();
    let runtime = moving.naval.fleets[&fleet];
    let nav = moving.naval.navigation_runtime.fleets.iter_mut().find(|v| v.fleet == runtime.0).unwrap();
    nav.route = vec![sea, next];
    let mut paused = moving.clone();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut paused,
        &[Command::AirNavy(aoww_core::sim::AirNavyCommand::SetFleetHold { owner: CountryId(0), fleet_id: fleet, stay: true })],
    );
    for w in [&mut stationary, &mut moving, &mut paused] {
        prepare_naval_support_wear_interval(w, 0);
    }
    let rate = |w: &World| w.naval.support_runtime.pending.iter().find(|e| e.ship == combat).unwrap().hp_per_hour_micro;
    assert_eq!(rate(&stationary), rate(&paused));
    assert!(rate(&moving) > rate(&stationary));
    let expected = (400.0_f64
        * (stationary.st.defines.naval_condition.attrition_strength as f64)
        * (1.0 - 0.8_f32 as f64)
        * stationary.st.defines.naval_condition.attrition_chance as f64
        * stationary.st.defines.naval_condition.attrition_moving as f64
        * (1.0 + aoww_core::sim::naval_support::naval_ship_support_info(&stationary, combat).attrition)
        / 24.0
        * 1_000_000.0)
        .round() as u64;
    assert_eq!(rate(&moving), expected);
}

#[test]
fn actual_day_settles_all_24_hours_before_boundary_source_change_and_resumes_current_header_one_eight() {
    let (mut w, port, fleet, [combat, _, _]) = fixture();
    put_at_sea(&mut w, fleet, port);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::AirNavy(aoww_core::sim::AirNavyCommand::SetFleetHold { owner: CountryId(0), fleet_id: fleet, stay: true })],
    );
    let event_id = "test.naval_support_boundary".to_string();
    let defs = Arc::make_mut(&mut Arc::make_mut(&mut w.st).events);
    let event = defs.events.len() as u32;
    defs.insert(event_id.clone(), event);
    defs.events.push(aoww_core::events::EventDef {
        id: event_id.clone(),
        news: false,
        state: false,
        leader: false,
        once_marker: "support_boundary_once".into(),
        random_tag: None,
        trigger: None,
        mtth: None,
        triggered_only: true,
        fire_only_once: false,
        title: String::new(),
        desc: String::new(),
        picture: None,
        hidden: true,
        immediate: Some(script("set_technology={prototype_wear_stop=1}")),
        after: None,
        options: Vec::new(),
    });
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("country_event={{id={event_id} hours=24}}")), 0);
    assert_eq!(w.event_queue.pending_hourly_events.first().copied(), Some((24, event, 0, 0)));
    let rules = &w.st.defines.naval_condition;
    let effect = aoww_core::sim::naval_support::naval_ship_support_info(&w, combat);
    let rate =
        (400.0_f64 * rules.attrition_strength as f64 * (1.0 - 0.8_f32 as f64) * rules.attrition_chance as f64 * (1.0 + effect.attrition)
            / 24.0
            * 1_000_000.0)
            .round() as u64;
    assert!(rate > 0 && rate * 24 < 1_000_000, "bounded no-integer-loss fixture keeps source readiness constant");
    let mut loaded = roundtrip(&w);
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let eight = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    one.install(|| aoww_core::sim::world_day::step_day(&mut w));
    eight.install(|| aoww_core::sim::world_day::step_day(&mut loaded));
    assert_eq!(full(&w, "boundary-one"), full(&loaded, "boundary-eight"));
    assert_eq!(w.naval.support_runtime.last_hour, Some(24));
    assert!(w.naval.support_runtime.pending.is_empty());
    let carry = w.naval.support_runtime.wear.iter().find(|r| r.ship == combat).unwrap().hp_micro;
    assert_eq!(carry, rate * 24, "day1's final hour belongs to old source, not tomorrow's technology");
    assert!(w.countries.country_mods[0].naval_repair_support_factor > 99.0);
    close(aoww_core::sim::naval_support::naval_ship_support_info(&w, combat).attrition, -0.01875 * 101.0);
    let mut continued = roundtrip(&w);
    one.install(|| aoww_core::sim::world_day::step_day(&mut w));
    eight.install(|| aoww_core::sim::world_day::step_day(&mut continued));
    assert_eq!(full(&w, "continue-one"), full(&continued, "continue-eight"));
    assert_eq!(
        w.naval.support_runtime.wear.iter().find(|r| r.ship == combat).unwrap().hp_micro,
        carry,
        "new source clamps future attrition to zero only"
    );
    // A real hull newly placed at sea at day2 cannot inherit 48 hours of work.
    let (mut fresh, fresh_port, fresh_fleet, [fresh_combat, _, _]) = fixture();
    fresh.day = 2;
    put_at_sea(&mut fresh, fresh_fleet, fresh_port);
    prepare_naval_support_wear_interval(&mut fresh, 48);
    advance_naval_support_wear(&mut fresh, 49);
    assert!(fresh.naval.support_runtime.wear.iter().find(|r| r.ship == fresh_combat).unwrap().hp_micro < rate * 2);
}

#[test]
fn real_supported_snapshot_reduces_only_critical_excess_and_zero_source_preserves_gun_and_org_bits() {
    use aoww_core::naval_ship_combat::BattleContext;
    use aoww_core::naval_ship_combat::BattleRules;
    use aoww_core::naval_ship_combat::CombatShip;
    use aoww_core::naval_ship_combat::WeaponKind;
    use aoww_core::naval_ship_combat::resolve_naval_battle;
    let (w, _, _, [combat, _, repair]) = fixture();
    let instance = w.naval.runtime.ship(ShipId(combat)).unwrap();
    let raw = CombatShip::from_design(
        instance,
        &w.st.naval_catalog,
        aoww_core::sim::naval_construction::designs::resolve_naval_service_design(&w, instance).unwrap(),
    );
    let mut target = raw.clone();
    naval_country_modifiers(&w, &mut target);
    close(target.stats.naval_critical_effect_factor as f64, -0.0625);
    let mut unsupported = w.clone();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut unsupported,
        &[Command::AirNavy(aoww_core::sim::AirNavyCommand::TransferNamedShips { owner: CountryId(0), ships: vec![repair], target: None })],
    );
    let mut zero = raw.clone();
    naval_country_modifiers(&unsupported, &mut zero);
    assert_eq!(zero.stats.naval_critical_effect_factor.to_bits(), 0.0_f32.to_bits());
    let mut attacker = raw.clone();
    attacker.id = ShipId(999);
    attacker.owner = 1;
    attacker.stats.hg_attack = 1.0;
    attacker.stats.hg_armor_piercing = 100.0;
    let rules = BattleRules {
        base_hit_chance: 1.0,
        min_hit_chance: 1.0,
        max_hit_chance: 1.0,
        crit_chance: 1.0,
        crit_mult: 3.0,
        damage_randomness: 0.0,
        ..Default::default()
    };
    let ctx = BattleContext { zone: 0, first_hour: false, day: w.day, seed: 17 };
    let before = resolve_naval_battle(&ctx, &[attacker.clone()], &[zero.clone()], &rules, [false, false]);
    let after = resolve_naval_battle(&ctx, &[attacker.clone()], &[target.clone()], &rules, [false, false]);
    let old = before.hits.iter().find(|h| h.weapon == WeaponKind::HeavyGun).unwrap();
    let new = after.hits.iter().find(|h| h.weapon == WeaponKind::HeavyGun).unwrap();
    let excess = 2.0 * (1.0 - zero.stats.reliability.clamp(0.0, 1.0)) as f64;
    assert_eq!(old.hits, new.hits);
    close(new.damage as f64, old.damage as f64 * (1.0 + excess * (1.0 - 0.0625)) / (1.0 + excess));
    let no_crit = BattleRules { crit_chance: 0.0, ..rules };
    let ordinary = resolve_naval_battle(&ctx, &[attacker.clone()], &[zero.clone()], &no_crit, [false, false]);
    let protected = resolve_naval_battle(&ctx, &[attacker.clone()], &[target], &no_crit, [false, false]);
    assert_eq!(ordinary.hits, protected.hits, "support changes critical excess only");
    let mut legacy = zero.clone();
    legacy.stats.naval_critical_effect_factor = 0.0;
    assert_eq!(
        resolve_naval_battle(&ctx, &[attacker], &[legacy], &rules, [false, false]),
        before,
        "zero-support exact original critical path"
    );
    let mut plain = w.clone();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut plain,
        &[Command::AirNavy(aoww_core::sim::AirNavyCommand::TransferNamedShips {
            owner: CountryId(0),
            ships: vec![repair, aoww_core::sim::naval_support::naval_ship_support_sources(&w, combat)[0]],
            target: None,
        })],
    );
    let conversion = plain.st.defines.naval_condition.damage_to_org / plain.st.defines.naval_damage_to_str;
    apply_naval_organisation_damage(&mut plain, &[(combat, 1.0)], 0, false);
    assert_eq!(
        aoww_core::sim::naval_condition::naval_ship_organisation(&plain, combat).unwrap().0.to_bits(),
        (40.0 - conversion).max(0.0).to_bits()
    );
}

#[test]
fn formal_refit_completion_reconciles_changed_native_crew_requirement_before_immediate_header() {
    let (mut w, _, _, [_, support, _]) = fixture();
    let manpower = w.pools.manpower[0];
    let id =
        aoww_core::sim::naval_construction::work_orders::queue_ship_refit(&mut w, CountryId(0), support, "support_ship_refit", None, 5)
            .unwrap();
    for _ in 0..20 {
        if w.naval.work.iter().find(|q| q.id == id).unwrap().status == "completed" {
            break;
        }
        naval_work_day(&mut w, &[60, 0]);
    }
    assert_eq!(w.naval.work.iter().find(|q| q.id == id).unwrap().status, "completed");
    assert_eq!(w.naval.runtime.ship(ShipId(support)).unwrap().hull, "support_ship_refit");
    assert_eq!(aoww_core::sim::naval_support::naval_support_crew(&w, support), Some((350, 350)));
    assert_eq!(manpower - w.pools.manpower[0], 100);
    // Formal completion updates both the resolved design and funding book in
    // the same operation, without waiting for the next hourly callback.
    roundtrip(&w);
    reconcile_naval_support_crews(&mut w);
    assert_eq!(manpower - w.pools.manpower[0], 100);
}

#[test]
fn frozen_old_owner_exposure_is_paid_once_after_actual_title_transfer_and_does_not_borrow_new_owner_source() {
    let (mut w, port, fleet, [combat, _, _]) = fixture();
    put_at_sea(&mut w, fleet, port);
    prepare_naval_support_wear_interval(&mut w, 0);
    let rate = w.naval.support_runtime.pending.iter().find(|r| r.ship == combat).unwrap().hp_per_hour_micro;
    let state = aoww_core::sim::world_map_state::state_of_province(&w, port).unwrap();
    let state_id = w.st.states[state].id;
    let winner = w.st.tags[1].clone();
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("{state_id}={{transfer_state_to={winner}}} set_technology={{prototype_wear_stop=1}}")),
        1,
    );
    // Same atomic wrapper contract used by civil inheritance: engine mirror
    // and real named fleet change title together, never a fabricated report.
    w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == fleet).unwrap().owner = 1;
    move_named_fleet_to(&mut w, fleet, 1);
    assert_eq!(w.naval.runtime.ship(ShipId(combat)).unwrap().owner, 1);
    advance_naval_support_wear(&mut w, 1);
    assert_eq!(w.naval.support_runtime.wear.iter().find(|r| r.ship == combat).unwrap().hp_micro, rate);
    let settled = w.naval.support_runtime.clone();
    advance_naval_support_wear(&mut w, 1);
    assert_eq!(settled, w.naval.support_runtime);
    roundtrip(&w);
}

#[test]
fn formal_instant_equipment_reward_updates_fitted_crew_and_reliability_once_before_header() {
    let (mut w, port, fleet, [_, support, _]) = fixture();
    let pool = w.pools.manpower[0];
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("add_equipment_bonus={bonus={support_ship_1={manpower=0.5 reliability=0.125 instant=yes}}}"),
        0,
    );
    assert_eq!(aoww_core::sim::naval_support::naval_support_crew(&w, support), Some((375, 375)));
    assert_eq!(pool - w.pools.manpower[0], 125);
    roundtrip(&w);
    let before = full(&w, "before-invalid-crew-fit");
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("add_equipment_bonus={bonus={support_ship_1={manpower=-1.5 instant=yes}}}"),
        0,
    );
    assert_eq!(full(&w, "after-invalid-crew-fit"), before, "actual source commit rejects zero fitted crew requirement atomically");
    put_at_sea(&mut w, fleet, port);
    prepare_naval_support_wear_interval(&mut w, 0);
    let rate = w.naval.support_runtime.pending.iter().find(|e| e.ship == support).unwrap().hp_per_hour_micro;
    let fitted_reliability = (0.8_f32 as f64 * 1.125) as f32;
    let expected = (30.0_f64
        * w.st.defines.naval_condition.attrition_strength as f64
        * (1.0 - fitted_reliability as f64)
        * w.st.defines.naval_condition.attrition_chance as f64
        / 24.0
        * 1_000_000.0)
        .round() as u64;
    assert_eq!(rate, expected, "real equipped snapshot changes physical wear exactly once");
    advance_naval_support_wear(&mut w, 1);
    roundtrip(&w);
}

#[test]
fn uncrewed_slowest_real_fleet_member_makes_active_route_stationary_for_wear() {
    let (mut w, port, fleet, [combat, support, _]) = fixture();
    let sea = put_at_sea(&mut w, fleet, port);
    let next = *w.st.map.neighbors(sea as usize).iter().find(|&&p| w.st.map.defs[p as usize].kind == ProvKind::Sea).unwrap();
    let runtime = w.naval.fleets[&fleet];
    w.naval.navigation_runtime.fleets.iter_mut().find(|v| v.fleet == runtime.0).unwrap().route = vec![sea, next];
    w.naval.support_runtime.crews.iter_mut().find(|r| r.ship == support).unwrap().staffed = 0;
    w.pools.manpower[0] = 0;
    let mut held = w.clone();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut held,
        &[Command::AirNavy(aoww_core::sim::AirNavyCommand::SetFleetHold { owner: CountryId(0), fleet_id: fleet, stay: true })],
    );
    prepare_naval_support_wear_interval(&mut w, 0);
    prepare_naval_support_wear_interval(&mut held, 0);
    let rate = |w: &World| w.naval.support_runtime.pending.iter().find(|e| e.ship == combat).unwrap().hp_per_hour_micro;
    assert_eq!(rate(&w), rate(&held));
    advance_naval_navigation(&mut w, 1);
    assert_eq!(w.naval.navigation_runtime.fleets.iter().find(|v| v.fleet == runtime.0).unwrap().progress_mm, 0);
}

#[test]
fn actual_named_gun_battle_generates_lethal_report_rescues_to_real_repair_and_credits_only_final_sinking() {
    let (mut w, port, fleet, [combat, _, repair]) = fixture();
    let enemy_port = *w.st.naval_base_provinces.iter().find(|&&p| w.controller[p as usize] == 1).unwrap();
    Arc::make_mut(&mut w.st).naval_bases[enemy_port as usize] = 5;
    w.buildings.offsite_buildings[1][2] = 60;
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_technology={prototype_recipient_unlock=1}"), 1);
    assert!(aoww_core::sim::equipment_designs::design_type_unlocked(&w, aoww_types::CountryId(1), "prototype_combat"));
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::AirNavy(aoww_core::sim::AirNavyCommand::BuildNamedShip {
            owner: CountryId(1),
            hull: "prototype_combat".into(),
            variant: None,
            name: "Actual enemy".into(),
            port: enemy_port,
            dockyards: 5,
        })],
    );
    naval_work_day(&mut w, &[60, 60]);
    let enemy = w.naval.runtime.active_ships().find(|s| s.name == "Actual enemy").unwrap().id.0;
    let enemy_fleet = aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(1), enemy_port, &[enemy]).unwrap();
    for (owner, fleet_id) in [(0, fleet), (1, enemy_fleet)] {
        let _ = aoww_core::sim::world_commands::apply_commands(
            &mut w,
            &[Command::AirNavy(aoww_core::sim::AirNavyCommand::SetFleetMission {
                owner: CountryId(owner),
                fleet_id,
                mission: NavalMission::Patrol,
                target_zone: Some(0),
            })],
        );
        set_fleet_aggression(&mut w, CountryId(owner), fleet_id, 4).unwrap();
    }
    put_at_sea(&mut w, fleet, port);
    put_at_sea(&mut w, enemy_fleet, enemy_port);
    w.naval.runtime.apply_combat_outcomes(&[(ShipId(combat), 0.001)], w.day).unwrap();
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_technology={prototype_wear_stop=1}"), 0);
    assert_eq!(w.countries.country_mods[0].naval_repair_support_factor, 100.0);
    assert!(aoww_core::sim::naval_support::naval_ship_support_info(&w, combat).recovery_chance > 1.0);
    // Explicit bounded engine-rule combat fixture: certain contact/hits,
    // native-shaped static/country sources, genuine issued weapon snapshots.
    let defines = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
    defines.naval_base_hit = 1.0;
    defines.naval_min_hit = 1.0;
    defines.naval_all_activate_hours = 0;
    defines.naval_search.base = 10_000.0;
    w.pools.fuel.fill(100_000);
    w.state_grid.weather.fill(WeatherCondition::Clear);
    w.wars.declare(0, 1);
    w.day = 1;
    let mut zero = w.clone();
    aoww_core::script::effect_dispatch::run_effects(&mut zero, &script("set_technology={prototype_wear_stop=0 prototype_no_repair=1}"), 0);
    assert_eq!(aoww_core::sim::naval_support::naval_ship_support_info(&zero, combat).recovery_chance, 0.0);
    let mut loaded = roundtrip(&w);
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let eight = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    for hour in 24..48 {
        one.install(|| {
            tick_naval_search(&mut w, hour);
            named_naval_combat_hour(&mut w, hour as u32);
        });
        eight.install(|| {
            tick_naval_search(&mut loaded, hour);
            named_naval_combat_hour(&mut loaded, hour as u32);
        });
        tick_naval_search(&mut zero, hour);
        named_naval_combat_hour(&mut zero, hour as u32);
        if w.naval.repair_returns.contains_key(&combat) {
            break;
        }
    }
    assert!(w.naval.repair_returns.contains_key(&combat), "real deterministic battle must rescue within the bounded window");
    assert_eq!(full(&w, "actual-gun-one"), full(&loaded, "actual-gun-eight"));
    let final_report = w.naval.battles.iter().find(|r| r.hits.iter().any(|h| h.target == ShipId(combat) && h.damage > 0.0)).unwrap();
    let final_row = final_report.sides.iter().flat_map(|s| s.ships.iter()).find(|s| s.id == ShipId(combat)).unwrap();
    assert!(!final_row.sunk && final_row.hp_after > 0.0);
    assert!(!final_report.sunk.iter().any(|r| r.ship == ShipId(combat)));
    assert!(w.naval.runtime.ship(ShipId(repair)).unwrap().hp > 0.0);
    assert_eq!(zero.naval.runtime.ship(ShipId(combat)).unwrap().status, ShipStatus::Sunk);
    assert_eq!(zero.naval.battles.iter().flat_map(|r| r.sunk.iter()).filter(|r| r.ship == ShipId(combat)).count(), 1);
    let score = |w: &World| w.war.war_contribution.iter().map(|r| r.score).sum::<f64>();
    assert_eq!(score(&w), 0.0);
    assert!(score(&zero) > 0.0);
    let retained = w.naval.runtime.ship(ShipId(combat)).unwrap().hp;
    let mut continued = roundtrip(&w);
    // Stop new battle work while the real admitted physical voyage docks.
    w.wars.end(0, 1);
    continued.wars.end(0, 1);
    for _ in 0..2 {
        one.install(|| aoww_core::sim::world_day::step_day(&mut w));
        eight.install(|| aoww_core::sim::world_day::step_day(&mut continued));
    }
    assert_eq!(full(&w, "actual-repair-one"), full(&continued, "actual-repair-eight"));
    assert!(w.naval.runtime.ship(ShipId(combat)).unwrap().hp > retained, "actual repair schedule earns HP after real voyage");
}

#[test]
fn warm_search_cache_assembles_live_physical_support_stats_after_country_layers_without_double_apply() {
    let (mut w, port, _, [combat, support, repair]) = fixture();
    let mut cache = aoww_navy::naval_search_stats_cache::NavalSearchStatsCache::default();
    let get = |cache: &mut aoww_navy::naval_search_stats_cache::NavalSearchStatsCache, w: &World, id: u64| {
        let ship = w.naval.runtime.ship(ShipId(id)).unwrap();
        cache.ship(w, ship, 0, None).unwrap()
    };
    let first = get(&mut cache, &w, combat);
    close(first.stats.naval_critical_effect_factor as f64, -0.0625);
    assert_eq!(get(&mut cache, &w, support).stats.manpower, 250.0);
    attach(&mut w, port, "naval_repair_support_factor", 1.0);
    close(get(&mut cache, &w, combat).stats.naval_critical_effect_factor as f64, -0.125);
    w.naval.runtime.apply_combat_outcomes(&[(ShipId(repair), 15.0)], w.day).unwrap();
    close(get(&mut cache, &w, combat).stats.naval_critical_effect_factor as f64, -0.0625);
    w.naval.support_runtime.crews.iter_mut().find(|r| r.ship == support).unwrap().staffed = 0;
    assert_eq!(get(&mut cache, &w, support).stats.manpower, 0.0);
    assert_eq!(cache.counts.base_misses, 2, "physical source changes must not require a recipe-cache invalidation");
    let last = get(&mut cache, &w, combat);
    let instance = w.naval.runtime.ship(ShipId(combat)).unwrap();
    let mut uncached = aoww_core::naval_ship_combat::CombatShip::from_design(
        instance,
        &w.st.naval_catalog,
        aoww_core::sim::naval_construction::designs::resolve_naval_service_design(&w, instance).unwrap(),
    );
    naval_country_modifiers(&w, &mut uncached);
    assert_eq!(last.stats, uncached.stats);
}

#[test]
fn parsed_technology_support_axes_rebuild_once_and_remove_through_real_ast_before_physical_consumers() {
    let (mut w, _, _, [combat, _, _]) = fixture();
    let id = w.st.tech.index("prototype_support_axes").unwrap();
    let parsed = w.st.tech.get(id).unwrap().country_modifiers;
    assert_eq!(
        (
            parsed.naval_general_support_factor,
            parsed.naval_general_support_value_factor,
            parsed.naval_repair_support_factor,
            parsed.naval_repair_support_value_factor
        ),
        (0.5, 0.25, -0.25, 0.5)
    );
    let base = aoww_core::sim::naval_support::naval_ship_support_info(&w, combat);
    assert!(!w.research.researched[0][id as usize]);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_technology={prototype_support_axes=1}"), 0);
    assert!(w.research.researched[0][id as usize]);
    let actual = |w: &World| {
        let m = w.countries.country_mods[0];
        (
            m.naval_general_support_factor,
            m.naval_general_support_value_factor,
            m.naval_repair_support_factor,
            m.naval_repair_support_value_factor,
        )
    };
    assert_eq!(actual(&w), (0.5, 0.25, -0.25, 0.5));
    let effects = aoww_core::sim::naval_support::naval_ship_support_info(&w, combat);
    close(effects.general_ratio, 0.3125);
    close(effects.repair_ratio, 0.375);
    close(effects.organisation, 0.09375);
    close(effects.recovery_chance, 0.028125);
    aoww_core::testkit::steps::refresh_country_mods_of(&mut w, 0);
    aoww_core::testkit::steps::refresh_country_mods_of(&mut w, 0);
    assert_eq!(actual(&w), (0.5, 0.25, -0.25, 0.5));
    assert_eq!(aoww_core::sim::naval_support::naval_ship_support_info(&w, combat), effects);
    // Independent researched entries add once in catalog order; a negative
    // effective factor stays a legal source and reaches the bounded consumer.
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_technology={prototype_no_repair=1}"), 0);
    assert_eq!(w.countries.country_mods[0].naval_repair_support_factor, -1.25);
    assert_eq!(aoww_core::sim::naval_support::naval_ship_support_info(&w, combat).recovery_chance, 0.0);
    let mut loaded = roundtrip(&w);
    assert_eq!(actual(&loaded), actual(&w));
    for current in [&mut w, &mut loaded] {
        aoww_core::script::effect_dispatch::run_effects(
            current,
            &script("set_technology={prototype_support_axes=0 prototype_no_repair=0}"),
            0,
        );
        assert_eq!(actual(current), (0.0, 0.0, 0.0, 0.0));
        assert_eq!(aoww_core::sim::naval_support::naval_ship_support_info(current, combat), base);
    }
    assert_eq!(full(&w, "axes-cleared"), full(&loaded, "axes-cleared-loaded"));
}

#[test]
fn final_supported_settlement_loses_actual_paid_carried_fuel_once_and_saves_before_any_outer_tail() {
    let (mut w, port, fleet, [combat, _, _]) = fixture_with_combat_fuel(1);
    attach(&mut w, port, "naval_repair_support_factor", 100.0);
    let ship = w.naval.runtime.ship(ShipId(combat)).unwrap();
    assert_eq!(resolve_naval_support_fit(&w, ship).unwrap().stats.fuel_consumption, 1.0);
    // The coastal fixture's port is beyond the capital's unconnected last
    // mile. Supply it through actual owned rail edges and real train stock;
    // scalar supply or national oil alone cannot create a port fuel source.
    assert_eq!((w.capital[0].raw(), port), (1, 61));
    let rail = [1_u32, 13, 25, 37, 49, 61];
    assert!(rail.iter().all(|&p| w.controller[p as usize] == 0 && w.st.is_land(p as usize)));
    assert_eq!(aoww_core::testkit::scenarios::add_train_stock(&mut w, CountryId(0), None, 10_000).unwrap(), 10_000);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("build_railway={level=1 path={1 13 25 37 49 61}}"), 0);
    refresh_airport_ground_supply(&mut w);
    assert!(aoww_core::testkit::scenarios::train_inventory_valid(&w));
    assert_eq!(w.logistics.rail_connected[port as usize], RAIL_LAND);
    assert!(w.logistics.hub_supply[port as usize] > 0.0);
    assert!(supply_seeds(&w).iter().any(|&(p, flow)| p == port && flow.value() > 0));
    assert!(aoww_sim_land::unit_fuel::buffers::supply_fuel_ratio(&w, port as usize) > 0.0);
    assert!(aoww_core::sim::airport_fuel::airport_fuel_reach(&w)[port as usize]);
    w.pools.fuel[0] = 10_000;
    let national = |w: &World| aoww_logistics::fuel::national_available(w.pools.fuel[0], w.air.fuel_carry[0]);
    let available = national(&w);
    aoww_core::testkit::scenarios::prepare_navy_fuel_buffers(&mut w, 0);
    let paid = available - national(&w);
    assert!(paid > 0, "actual national debit must fund the fleet's physical tank");
    let fleet_oil = w.logistics.unit_fuel_buffers.iter().find(|b| b.branch == 1 && b.owner == 0 && b.id == fleet).unwrap();
    assert!(fleet_oil.stored_micro > 0);
    assert_eq!(fleet_oil.transferred_micro, paid);
    let mut rescue = lethal_report(&w, combat, 0);
    assert_eq!(settle_naval_supported_report(&mut w, &mut rescue, 0).unwrap(), vec![ShipId(combat)]);
    let carried = w.logistics.repair_ship_fuel.iter().find(|b| b.owner == 0 && b.ship == combat).unwrap().clone();
    assert!(carried.stored_micro > 0, "real detachment carries its paid oil, not an injected receipt");
    let mut loaded = roundtrip(&w);
    let before_national = national(&w);
    let mut fatal = lethal_report(&w, combat, 0);
    for current in [&mut w, &mut loaded] {
        let mut report = fatal.clone();
        assert!(settle_naval_supported_report(current, &mut report, 0).unwrap().is_empty());
        assert_eq!(current.naval.runtime.ship(ShipId(combat)).unwrap().status, ShipStatus::Sunk);
        assert!(!current.naval.repair_returns.contains_key(&combat));
        let oil = current.logistics.repair_ship_fuel.iter().find(|b| b.owner == 0 && b.ship == combat).unwrap();
        assert_eq!(oil.stored_micro, 0);
        assert_eq!(oil.lost_micro, carried.lost_micro + carried.stored_micro);
        assert_eq!(oil.returned_micro, carried.returned_micro);
        assert_eq!(national(current), before_national, "sinking never refunds national oil");
        assert_eq!(
            oil.stored_micro as u128
                + oil.consumed_micro as u128
                + oil.lost_micro as u128
                + oil.transferred_out_micro as u128
                + oil.returned_micro as u128,
            oil.transferred_micro as u128 + oil.transferred_in_micro as u128
        );
    }
    assert_eq!(full(&w, "paid-final-loss"), full(&loaded, "paid-final-loss-loaded"));
    roundtrip(&w);
    let settled = full(&w, "paid-before-retry");
    assert!(settle_naval_supported_report(&mut w, &mut fatal, 0).is_err());
    assert_eq!(full(&w, "paid-after-retry"), settled, "duplicate failed report cannot lose oil twice or publish cleanup");
}
