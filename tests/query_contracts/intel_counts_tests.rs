//! Intel ledger source cardinality, independent gates and read-only projections.
use crate::query::intel_counts::{counts, navy_categories, raid_warning};
use crate::view::government::CountryIntelCounts;
use aoww_core::intel_visibility::IntelCount;
use aoww_core::sim::{Agency, CountryId, Operative, WarMode};
use aoww_world::types::AirWingType;
use aoww_world::{FULL, World};
use std::sync::Arc;

use aoww_core::testkit::script;
fn fixture() -> World {
    let data = aoww_core::testkit::grid_data(24, 3, &["AAA", "BBB", "CCC"], 0, 20);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(24, 3, 0)), &data, WarMode::None, 1.0);
    for ideas in &mut w.politics.ideas {
        ideas.clear();
    }
    w.people.country_leaders.fill(None);
    w.politics.ideology.fill(aoww_core::country_ai::Ideology::Neutrality);
    w
}
fn open(w: &mut World, levels: [f32; 4]) {
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).idea_data).ideas.insert(
        "intel_projection_fixture".into(),
        aoww_core::ideas_data::IdeaDef {
            modifiers: ["civilian_intel_to_others", "army_intel_to_others", "navy_intel_to_others", "airforce_intel_to_others"]
                .into_iter()
                .zip(levels)
                .map(|(k, v)| (k.into(), v))
                .collect(),
            ..Default::default()
        },
    );
    w.politics.ideas[1] = vec!["intel_projection_fixture".into()];
}

#[test]
fn intel_ledger_counts_use_physical_quantities_and_keep_unknown_sources_explicit() {
    let mut w = fixture();
    open(&mut w, [100.0; 4]);
    w.equipment.stockpiles[1][4] = 123;
    w.equipment.captured[1][4] = 7;
    w.equipment.train_stockpiles[1] = 31;
    w.air.wings = vec![
        aoww_core::sim::AirWing { id: 1, owner: 1, wing_type: AirWingType::Fighter, count: 19, ..Default::default() },
        aoww_core::sim::AirWing { id: 2, owner: 1, wing_type: AirWingType::Fighter, count: 11, ..Default::default() },
        aoww_core::sim::AirWing { id: 3, owner: 2, wing_type: AirWingType::Fighter, count: 777, ..Default::default() },
    ];
    w.pools.fighters[1] = 30;
    w.pools.fighters[2] = 777;
    let mut d = *w.divisions.iter().find(|d| d.owner == 1).unwrap();
    d.strength = FULL;
    let full = w.training_state.templates[1][d.template_id as usize].manpower_cost_from(&w.st.unit_data) as u64;
    let mut half = d;
    half.strength = FULL / 2;
    let mut dead = d;
    dead.strength = 0;
    w.divisions = vec![d, half, dead];
    let actual = counts(&aoww::query::RULES, &w, 0, 1);
    assert_eq!(actual.trucks, IntelCount::Exact(130));
    assert_eq!(actual.trains, IntelCount::Exact(31));
    assert_eq!(actual.army_manpower, IntelCount::Exact(full + full / 2));
    assert_eq!(
        actual
            .template_units
            .unwrap()
            .iter()
            .map(|r| match r.count {
                IntelCount::Exact(n) => n,
                _ => panic!("full intel"),
            })
            .sum::<u64>(),
        2
    );
    assert_eq!(actual.airwing_types[0].count, IntelCount::Exact(30), "physical aircraft, not two wings or one type");
    assert_eq!(actual.army_stockpile[4].count, IntelCount::Exact(130));
    assert_eq!(actual.supply, IntelCount::Unknown);
    assert_eq!(actual.fleets, IntelCount::Unknown);
    assert_eq!(actual.air_manpower, IntelCount::Unknown, "unresolved aircraft manpower is not guessed");
    assert_eq!(counts(&aoww::query::RULES, &w, 1, 1).fleets, IntelCount::Unknown, "own access cannot reconstruct a missing hierarchy");
    open(&mut w, [-100.0; 4]);
    let hidden = counts(&aoww::query::RULES, &w, 0, 1);
    assert_eq!(hidden.trucks, IntelCount::Unknown);
    assert_eq!(hidden.army_manpower, IntelCount::Unknown);
    assert!(hidden.template_units.is_none() && hidden.ship_types.is_none());
    assert!(hidden.army_stockpile.iter().chain(&hidden.airwing_types).all(|r| r.count == IntelCount::Unknown));
    open(&mut w, [100.0, 0.0, 0.0, 0.0]);
    let independent = counts(&aoww::query::RULES, &w, 0, 1);
    assert_eq!(independent.trucks, IntelCount::Exact(130));
    assert!(matches!(independent.army_manpower, IntelCount::Range { .. }));
    assert!(independent.template_units.is_none());
}

#[test]
fn intel_ledger_detached_raiding_divisions_conserve_manpower_and_template_counts() {
    let mut w = fixture();
    open(&mut w, [100.0; 4]);
    let index = w.divisions.iter().position(|d| d.owner == 1 && d.strength > 0).unwrap();
    w.divisions[index].strength = FULL;
    let before = counts(&aoww::query::RULES, &w, 0, 1);
    let template_counts = |r: CountryIntelCounts| r.template_units.unwrap().into_iter().map(|t| (t.key, t.count)).collect::<Vec<_>>();
    let original_templates = template_counts(before.clone());
    // This is the physical partition established by launch_raid: the same
    // division leaves World.divisions and belongs to the outbound raid.
    let detached = w.divisions.remove(index);
    let full = w.training_state.templates[1][detached.template_id as usize].manpower_cost_from(&w.st.unit_data) as u64;
    let template_id = detached.template_id.to_string();
    let raid = aoww_core::sim::raids::ActiveRaid {
        id: 1,
        actor: 1,
        victim: 0,
        unit: aoww_core::sim::raids::RaidUnit { kind: aoww_core::sim::raids::RaidUnit::DIVISION, id: detached.id },
        launched: Some(w.day),
        return_enabled: true,
        division: Some(detached),
        ..Default::default()
    };
    w.war.conflicts.active_raids.push(raid);
    let checksum = aoww_core::sim::world_day::checksum(&w);
    let outbound = counts(&aoww::query::RULES, &w, 0, 1);
    assert_eq!(outbound.army_manpower, before.army_manpower);
    assert_eq!(template_counts(outbound), original_templates);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum, "the query does not move a detached unit back into ordinary combat");
    w.war.conflicts.active_raids[0].returning = true;
    w.war.conflicts.active_raids[0].result = Some(2);
    let returning = counts(&aoww::query::RULES, &w, 0, 1);
    assert_eq!(returning.army_manpower, before.army_manpower);
    assert_eq!(template_counts(returning), original_templates);
    w.war.conflicts.active_raids[0].division.as_mut().unwrap().strength = FULL / 2;
    let damaged = counts(&aoww::query::RULES, &w, 0, 1);
    let IntelCount::Exact(original_mp) = before.army_manpower else {
        panic!("full army intel");
    };
    assert_eq!(damaged.army_manpower, IntelCount::Exact(original_mp - full + full / 2));
    assert_eq!(template_counts(damaged), original_templates, "a damaged living raider is still one division");
    w.war.conflicts.active_raids[0].division.as_mut().unwrap().strength = 0;
    let destroyed = counts(&aoww::query::RULES, &w, 0, 1);
    assert_eq!(destroyed.army_manpower, IntelCount::Exact(original_mp - full));
    let original_count = original_templates.iter().find(|(key, _)| *key == template_id).unwrap().1.clone();
    let IntelCount::Exact(original_count) = original_count else {
        panic!("full template intel");
    };
    assert_eq!(
        destroyed.template_units.unwrap().iter().find(|t| t.key == template_id).unwrap().count,
        IntelCount::Exact(original_count - 1)
    );
    let mut returned = w.war.conflicts.active_raids.remove(0).division.unwrap();
    returned.strength = FULL;
    w.divisions.push(returned);
    let restored = counts(&aoww::query::RULES, &w, 0, 1);
    assert_eq!(restored.army_manpower, IntelCount::Exact(original_mp));
    assert_eq!(template_counts(restored), original_templates);
}

#[test]
fn intel_ledger_plane_types_include_reserves_without_double_counting_wing_allocations() {
    let mut w = fixture();
    open(&mut w, [100.0; 4]);
    w.pools.fighters[1] = 43;
    w.pools.cas[1] = 17;
    w.pools.bombers[1] = 23;
    w.pools.transports[1] = 5;
    w.pools.scouts[1] = 9;
    w.pools.fighters[2] = 999;
    w.air.wings = vec![
        aoww_core::sim::AirWing { id: 1, owner: 1, wing_type: AirWingType::Fighter, count: 19, ..Default::default() },
        aoww_core::sim::AirWing { id: 2, owner: 1, wing_type: AirWingType::Fighter, count: 11, ..Default::default() },
        aoww_core::sim::AirWing { id: 3, owner: 1, wing_type: AirWingType::CAS, count: 7, ..Default::default() },
        aoww_core::sim::AirWing { id: 4, owner: 2, wing_type: AirWingType::Fighter, count: 999, ..Default::default() },
    ];
    let projected = |w: &World| counts(&aoww::query::RULES, w, 0, 1).airwing_types.into_iter().map(|r| r.count).collect::<Vec<_>>();
    let expected = vec![IntelCount::Exact(43), IntelCount::Exact(17), IntelCount::Exact(23), IntelCount::Exact(5), IntelCount::Exact(9)];
    let checksum = aoww_core::sim::world_day::checksum(&w);
    assert_eq!(projected(&w), expected);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum);
    // Deployment/reorganization partitions existing aircraft; it does not
    // alter the country's physical total or add the wing count again.
    w.air.wings[0].count = 43;
    w.air.wings[1].count = 0;
    assert_eq!(projected(&w), expected);
    w.air.wings.retain(|a| a.owner != 1);
    assert_eq!(projected(&w), expected, "all aircraft may remain in reserve");
    w.pools.fighters[1] = -1;
    assert_eq!(projected(&w)[0], IntelCount::Unknown, "an invalid total is not an enormous unsigned count");
}

#[test]
fn intel_ledger_trade_and_state_aa_are_gated_live_read_only_and_holder_scoped() {
    let mut w = fixture();
    let s = (0..w.st.states.len()).find(|&s| aoww_world::state_holder(&w, s) == 1).unwrap();
    w.commerce.trade.res_imported[1] = [3, 5, 7, 11, 13, 17, 19];
    w.commerce.trade.res_exported[1] = [23, 29, 31, 37, 41, 43, 47];
    w.buildings.state_anti_air[s] = 5;
    open(&mut w, [0.0; 4]);
    let before = aoww_core::testkit::world_bytes(&w);
    let hidden = crate::query::government::country_intel_row(&aoww::query::RULES, &w, 0, 1).unwrap();
    assert_eq!(hidden.trade_amounts.unwrap().imported, [3, 5, 7, 11, 13, 17, 19]);
    assert!(hidden.anti_air_reduction.is_none());
    assert!(crate::query::client::state_intel_inspection(&aoww::query::RULES, &w, 0, s).unwrap().anti_air_reduction.is_none());
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    open(&mut w, [10.0, 0.0, 0.0, 0.0]);
    let visible = crate::query::client::state_intel_inspection(&aoww::query::RULES, &w, 0, s).unwrap().anti_air_reduction.unwrap();
    assert!((visible - 0.6).abs() < 1e-6);
    let row = crate::query::government::country_intel_row(&aoww::query::RULES, &w, 0, 1).unwrap();
    assert_eq!(row.trade_amounts.unwrap().exported, [23, 29, 31, 37, 41, 43, 47]);
    let capital = w.st.states[s].capital;
    w.controller[capital as usize] = aoww_types::CountryId(0);
    let occupied = crate::query::client::state_intel_inspection(&aoww::query::RULES, &w, 0, s).unwrap();
    assert_eq!(occupied.holder, 0);
    assert!(occupied.anti_air_reduction.is_some());
    assert!(
        crate::query::government::country_intel_row(&aoww::query::RULES, &w, 0, 1)
            .unwrap()
            .anti_air_reduction
            .unwrap()
            .iter()
            .all(|(state, _)| *state != w.st.states[s].id)
    );
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data)
        .visibility
        .dynamic_modifiers
        .insert("unknown_intel".into(), script("civilian_intel_factor = missing"));
    w.countries.country_dynamic_mods[0].insert("unknown_intel".into());
    assert!(crate::query::government::country_intel_row(&aoww::query::RULES, &w, 0, 1).unwrap().trade_amounts.is_none());
}

#[test]
fn intel_ledger_navy_categories_do_not_reveal_classes_counts_or_anonymous_guesses() {
    use aoww_core::naval_ship_runtime::{ShipDraft, ShipRole};
    let mut w = fixture();
    open(&mut w, [0.0; 4]);
    w.naval.runtime = Default::default();
    w.pools.ships[1] = 3;
    w.pools.submarines[1] = 0;
    let catalog = Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog);
    catalog.classes.insert(
        "carrier".into(),
        aoww_core::naval_ship_catalog::ShipClass { categories: vec!["capital_ship".into(), "carrier".into()], ..Default::default() },
    );
    catalog.classes.insert(
        "destroyer".into(),
        aoww_core::naval_ship_catalog::ShipClass { categories: vec!["screen_ship".into()], ..Default::default() },
    );
    for class in ["carrier", "carrier", "destroyer"] {
        w.naval
            .runtime
            .register(ShipDraft {
                owner: 1,
                class: class.into(),
                role: ShipRole::Capital,
                hull: "unresolved_hull".into(),
                variant: None,
                name: "private name".into(),
                fleet: None,
                home_port: None,
                hp: 1.0,
                hp_max: 1.0,
                experience: 0.0,
                pride: false,
            })
            .unwrap();
    }
    assert_eq!(navy_categories(&aoww::query::RULES, &w, 0, 1), Some(vec!["capital_ship".into(), "carrier".into(), "screen_ship".into()]));
    assert!(counts(&aoww::query::RULES, &w, 0, 1).ship_types.is_none(), "20 percent sees categories, not counted ship types");
    open(&mut w, [0.0, 0.0, 10.0, 0.0]);
    let types = counts(&aoww::query::RULES, &w, 0, 1).ship_types.unwrap();
    assert!(types.iter().all(|r| matches!(r.count, IntelCount::Range { .. })));
    open(&mut w, [0.0, 0.0, 50.0, 0.0]);
    let types = counts(&aoww::query::RULES, &w, 0, 1).ship_types.unwrap();
    assert_eq!(types[0].count, IntelCount::Exact(2));
    assert_eq!(types[1].count, IntelCount::Exact(1));
    assert_eq!(
        counts(&aoww::query::RULES, &w, 0, 1).navy_manpower,
        IntelCount::Unknown,
        "unknown ship design cannot fabricate crew demand"
    );
    // An active anonymous world ship still leaves physical identities unknown.
    w.pools.ships[1] = 4;
    assert!(navy_categories(&aoww::query::RULES, &w, 0, 1).is_none() && counts(&aoww::query::RULES, &w, 0, 1).ship_types.is_none());
    open(&mut w, [0.0, 0.0, -100.0, 0.0]);
    assert!(navy_categories(&aoww::query::RULES, &w, 0, 1).is_none());
}

#[test]
fn intel_ledger_raid_warning_uses_native_category_and_only_current_attacks_on_observer() {
    let mut w = fixture();
    open(&mut w, [0.0; 4]);
    let raids = Arc::make_mut(&mut Arc::make_mut(&mut w.st).raids);
    *raids = aoww_core::raids::RaidData::from_texts(&["air_test = { intel_source = air }"], &["warning_test = { category = air_test }"])
        .unwrap();
    let raid = aoww_core::sim::raids::ActiveRaid {
        id: 99,
        actor: 1,
        victim: 0,
        raid_type: 0,
        unit: aoww_core::sim::raids::RaidUnit { kind: aoww_core::sim::raids::RaidUnit::DIVISION, id: 456 },
        launched: Some(w.day),
        ..Default::default()
    };
    w.war.conflicts.active_raids = vec![raid];
    assert!(raid_warning(&aoww::query::RULES, &w, 0, 1), "paratrooper-style division uses Air, not Army");
    open(&mut w, [100.0, 100.0, 100.0, -100.0]);
    assert!(!raid_warning(&aoww::query::RULES, &w, 0, 1));
    open(&mut w, [-100.0, -100.0, -100.0, 100.0]);
    assert!(raid_warning(&aoww::query::RULES, &w, 0, 1));
    w.war.conflicts.active_raids[0].launched = None;
    assert!(!raid_warning(&aoww::query::RULES, &w, 0, 1));
    w.war.conflicts.active_raids[0].launched = Some(w.day);
    w.war.conflicts.active_raids[0].victim = 2;
    assert!(!raid_warning(&aoww::query::RULES, &w, 0, 1));
    w.war.conflicts.active_raids[0].victim = 0;
    w.war.conflicts.active_raids[0].returning = true;
    assert!(!raid_warning(&aoww::query::RULES, &w, 0, 1));
    w.war.conflicts.active_raids[0].returning = false;
    w.war.conflicts.active_raids[0].result = Some(0);
    assert!(!raid_warning(&aoww::query::RULES, &w, 0, 1));
    w.war.conflicts.active_raids[0].result = None;
    w.war.conflicts.raid_history.push(aoww_core::sim::raids::RaidHistory { id: 99, actor: 1, victim: 0, ..Default::default() });
    assert!(!raid_warning(&aoww::query::RULES, &w, 0, 1), "a settled history cannot become a second outbound warning");
}

fn network(w: &mut World, strength: u32) {
    let state = (0..w.st.states.len()).find(|&s| aoww_world::state_holder(w, s) == 1).unwrap() as u16;
    w.intel.network_state.networks = vec![aoww_core::sim::intel_networks::GeographicNetwork {
        owner: 0,
        target: 1,
        quiet: true,
        nodes: vec![aoww_core::sim::intel_networks::NetworkNode { state, strength_micro: strength }],
        ..Default::default()
    }];
}
#[test]
fn intel_operation_display_override_keeps_fractional_strength_unknown_and_cancel_gates_separate() {
    let mut w = fixture();
    w.people.agency[0] = Some(Agency {
        created: true,
        operatives: (0..2).map(|slot| Operative { slot, ready: true, ..Default::default() }).collect(),
        ..Default::default()
    });
    let operation = aoww_core::intelligence::OperationDef {
        id: "operation_infiltrate_civilian".into(),
        network_strength: 40,
        operatives: 2,
        visible: Some(script("network_strength = { target = FROM value > 25 } network_national_coverage = { target = FROM value > 0 }")),
        ..Default::default()
    };
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).operations = vec![operation.clone()];
    network(&mut w, 25_000_000);
    assert_eq!(crate::query::government::operation_display_visibility(&aoww::query::RULES, &w, 0, 1, &operation), Some(false));
    network(&mut w, 25_010_000);
    assert_eq!(crate::query::government::operation_display_visibility(&aoww::query::RULES, &w, 0, 1, &operation), Some(true));
    assert!(
        aoww_core::sim::cmd_intelligence::can_prepare_operation(&w, CountryId(0), 0, 1, &[0, 1]).is_err(),
        "visible is not sufficient strength for prepare"
    );
    let snap = crate::query::take_snapshot_for(&aoww::query::RULES, &w, Some(0));
    assert_eq!(crate::query::government::intelligence_panel(&aoww::query::RULES, &w, &snap, 0, Some(1)).operations.len(), 1);
    network(&mut w, 40_000_000);
    assert!(aoww_core::sim::cmd_intelligence::can_prepare_operation(&w, CountryId(0), 0, 1, &[0, 1]).is_ok());
    let mut unknown = operation.clone();
    unknown.visible = Some(script("unsupported_display = yes"));
    assert_eq!(crate::query::government::operation_display_visibility(&aoww::query::RULES, &w, 0, 1, &unknown), None);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).operations[0] = unknown;
    assert!(crate::query::government::intelligence_panel(&aoww::query::RULES, &w, &snap, 0, Some(1)).operations.is_empty());
    w.people.agency[0].as_mut().unwrap().operations.push(aoww_core::sim::RunningOperation {
        def: 0,
        target: 1,
        days_left: 2,
        operatives: vec![0, 1],
    });
    let snap = crate::query::take_snapshot_for(&aoww::query::RULES, &w, Some(0));
    let running = crate::query::government::intelligence_panel(&aoww::query::RULES, &w, &snap, 0, Some(1));
    assert_eq!(running.operations.len(), 1);
    assert!(running.operations[0].can_cancel);
    w.alive[1] = false;
    assert_eq!(crate::query::government::operation_display_visibility(&aoww::query::RULES, &w, 0, 1, &operation), Some(false));
}

#[test]
fn intel_operation_documented_default_is_distinct_from_hard_cost_and_uses_loaded_threshold() {
    let mut w = fixture();
    w.people.agency[0] =
        Some(Agency { created: true, operatives: vec![Operative { slot: 0, ready: true, ..Default::default() }], ..Default::default() });
    let mut op = aoww_core::intelligence::OperationDef { network_strength: 70, operatives: 2, ..Default::default() };
    network(&mut w, 34_999_999);
    assert_eq!(crate::query::government::operation_display_visibility(&aoww::query::RULES, &w, 0, 1, &op), Some(false));
    network(&mut w, 35_000_000);
    assert_eq!(crate::query::government::operation_display_visibility(&aoww::query::RULES, &w, 0, 1, &op), Some(true));
    op.operatives = 3;
    assert_eq!(crate::query::government::operation_display_visibility(&aoww::query::RULES, &w, 0, 1, &op), Some(false));
    op.operatives = 2;
    network(&mut w, 0);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data)
        .network_rules
        .values
        .insert("INTEL_NETWORK_MIN_DEFAULT_FOR_SHOWING".into(), 80.0);
    assert_eq!(crate::query::government::operation_display_visibility(&aoww::query::RULES, &w, 0, 1, &op), Some(true));
    op.visible = Some(script("always = no"));
    assert_eq!(
        crate::query::government::operation_display_visibility(&aoww::query::RULES, &w, 0, 1, &op),
        Some(false),
        "override does not fall back to default"
    );
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native operation visibility and ledger labels")]
fn intel_ledger_native_visibility_coverage_override_and_physical_type_sources() {
    let game = aoww_core::testkit::game_dir().expect("native intel ledger sources");
    let data = aoww_core::intelligence::load(&game).unwrap();
    let operation = data.operations[data.operation_index["operation_infiltrate_civilian"]].clone();
    assert!(operation.visible.is_some());
    assert_eq!(operation.network_strength, 35);
    let mut w = fixture();
    w.people.agency[0] = Some(Agency { created: true, ..Default::default() });
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).clone_from(&data);
    network(&mut w, 1_000_000);
    assert_eq!(
        crate::query::government::operation_display_visibility(&aoww::query::RULES, &w, 0, 1, &operation),
        Some(true),
        "native coverage trigger must keep first infiltration visible"
    );
    network(&mut w, 0);
    assert_eq!(crate::query::government::operation_display_visibility(&aoww::query::RULES, &w, 0, 1, &operation), Some(false));
    let ledger = aoww_core::pdx::read_text(&game.join("localisation/english/intel_ledger_l_english.yml")).unwrap();
    assert!(ledger.contains("Number of planes with this type"));
    assert!(ledger.contains("Number of divisions with this template"));
    assert!(ledger.contains("Supply Fulfillment"));
    assert_eq!(data.network_rules.number("INTEL_NETWORK_MIN_DEFAULT_FOR_SHOWING"), 25.0);
}
