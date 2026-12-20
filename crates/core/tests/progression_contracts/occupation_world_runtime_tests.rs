use aoww_core::occupation_laws::{ResistanceComplianceKind as Kind, ResistanceComplianceModifier};
use aoww_core::occupation_runtime::{ActivePair, CoreOccupationGroup, CountryPair, StateThresholdContext};
use aoww_core::occupation_thresholds::{ActiveThreshold, ActiveThresholds};
use aoww_core::save::Bin;
use aoww_core::script::occupation_threshold_trigger;
use aoww_core::sim::CountryId;
use aoww_core::sim::NONE;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::testkit::steps::add_resistance_rule;
use aoww_core::testkit::steps::clear_occupation_runtime_country;
#[cfg(test)]
use aoww_core::testkit::steps::occupation_identity_candidate;
#[cfg(test)]
use aoww_core::testkit::steps::rebuild_occupation_groups;
use std::collections::BTreeMap;
use std::sync::Arc;

fn fixture() -> World {
    let data = aoww_core::testkit::grid_data(9, 3, &["AAA", "BBB", "CCC", "DDD"], 0, 20);
    aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(9, 3, 0)), &data, WarMode::None, 1.0)
}

fn full(world: &World) -> Result<Vec<u8>, String> {
    let mut world = world.clone();
    let mut b = Bin::writer();
    b.header(&mut aoww_core::testkit::steps::save_header(&world));
    aoww_core::testkit::steps::state_all(&mut world, &mut b);
    b.written().map_err(String::from)
}

use aoww_core::testkit::decode_world as load;

fn active(id: &str, raw: i64) -> ActiveThresholds {
    ActiveThresholds::from_entries(vec![ActiveThreshold { id: id.into(), threshold_raw: raw }]).unwrap()
}

fn catalog_definition(id: &str, kind: Kind, raw: i64, dynamic: bool) -> ResistanceComplianceModifier {
    ResistanceComplianceModifier {
        id: id.into(),
        kind: Some(kind),
        threshold: Some(raw as f64 / 100_000.0),
        margin: Some(200_000.0 / 100_000.0),
        threshold_raw: Some(raw),
        margin_raw: Some(200_000),
        is_dynamic: dynamic,
        visible: None,
        enabled: None,
        on_enable: None,
        on_disable: None,
        state_modifier: None,
        script: aoww_core::pdx::Script::default(),
    }
}

fn install_catalog(world: &mut World, rows: Vec<ResistanceComplianceModifier>) {
    let mut catalog = BTreeMap::new();
    for row in rows {
        catalog.insert(row.id.clone(), row);
    }
    let st = Arc::make_mut(&mut world.st);
    Arc::make_mut(&mut st.occupation_laws).resistance_compliance = catalog;
}

fn core_catalog() -> Vec<ResistanceComplianceModifier> {
    vec![
        catalog_definition("core_r", Kind::CoreResistance, 4_000_000, false),
        catalog_definition("core_c", Kind::CoreCompliance, 4_000_000, false),
        catalog_definition("state_r", Kind::StateResistance, 4_000_000, false),
    ]
}

#[test]
fn occupation_world_runtime_v201_full_roundtrip_keeps_unknown_none_false_and_known_empty_distinct() {
    let mut source = fixture();
    let pair = CountryPair { occupier: 0, occupied: 1 };
    source.occupation.occupation_runtime.states[0].selected = Some(NONE);
    source.occupation.occupation_runtime.states[0].eligibility = Some(false);
    source.occupation.occupation_runtime.states[0].thresholds =
        Some(StateThresholdContext { countries: Some(pair), active: ActivePair::default() });
    // State 1 remains unresolved (None), including its threshold context.
    source.occupation.occupation_runtime.states[2].selected = Some(1);
    source.occupation.occupation_runtime.states[2].eligibility = Some(true);
    source.occupation.occupation_runtime.states[2].thresholds = Some(StateThresholdContext {
        countries: Some(CountryPair { occupier: 2, occupied: 1 }),
        active: ActivePair { resistance: active("state_r", 4_000_000), compliance: ActiveThresholds::default() },
    });
    source.occupation.occupation_runtime.groups = Some(vec![]);
    install_catalog(&mut source, core_catalog());

    let bytes = full(&source).unwrap();
    let mut loaded = fixture();
    loaded.st = source.st.clone();
    load(&mut loaded, bytes).unwrap();
    assert_eq!(loaded.occupation.occupation_runtime, source.occupation.occupation_runtime);
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&source));

    let mut unknown_selected = source.clone();
    unknown_selected.occupation.occupation_runtime.states[0].selected = None;
    assert_ne!(
        aoww_core::sim::world_day::checksum(&source),
        aoww_core::sim::world_day::checksum(&unknown_selected),
        "Some(NONE) is resolved absence, not unknown"
    );
    let mut unknown_cache = source.clone();
    unknown_cache.occupation.occupation_runtime.states[0].eligibility = None;
    assert_ne!(
        aoww_core::sim::world_day::checksum(&source),
        aoww_core::sim::world_day::checksum(&unknown_cache),
        "Some(false) is a known cache value"
    );
    let mut unknown_context = source.clone();
    unknown_context.occupation.occupation_runtime.states[0].thresholds = None;
    assert_ne!(
        aoww_core::sim::world_day::checksum(&source),
        aoww_core::sim::world_day::checksum(&unknown_context),
        "known-empty active membership differs from unknown context"
    );
    let mut unknown_group_book = source.clone();
    unknown_group_book.occupation.occupation_runtime.groups = None;
    assert_ne!(
        aoww_core::sim::world_day::checksum(&source),
        aoww_core::sim::world_day::checksum(&unknown_group_book),
        "Some(empty) group book differs from unresolved group book"
    );
}

#[test]
fn occupation_world_runtime_core_order_appends_and_swap_removes_without_sorting_history() {
    let mut world = fixture();
    let state = 0;
    // A deliberately non-sorted but set-equivalent history models source
    // order; the membership vector remains sorted for binary-search callers.
    world.state_grid.state_cores[state] = vec![0, 1, 2];
    world.occupation.occupation_runtime.states[state].core_order = Some(vec![2, 0, 1]);
    aoww_core::testkit::diplomacy::set_state_core(&mut world, state, CountryId(3), true);
    assert_eq!(world.occupation.occupation_runtime.states[state].core_order.as_deref(), Some(&[2, 0, 1, 3][..]));
    assert_eq!(world.state_grid.state_cores[state], vec![0, 1, 2, 3]);
    aoww_core::testkit::diplomacy::set_state_core(&mut world, state, CountryId(2), false);
    assert_eq!(world.occupation.occupation_runtime.states[state].core_order.as_deref(), Some(&[3, 0, 1][..]));
    assert_eq!(world.state_grid.state_cores[state], vec![0, 1, 3]);
}

#[test]
fn occupation_world_runtime_rebuild_retains_active_membership_excludes_false_and_leaves_unknown_unchanged() {
    let mut world = fixture();
    let pair = CountryPair { occupier: 0, occupied: 1 };
    let active_pair = ActivePair { resistance: active("core_r", 4_000_000), compliance: active("core_c", 4_000_000) };
    install_catalog(&mut world, core_catalog());
    // Make state 1 share state 0's controller for this synthetic group fixture.
    for &province in &world.st.states[1].provinces {
        world.controller[province as usize] = aoww_types::CountryId(pair.occupier);
    }
    for row in &mut world.occupation.occupation_runtime.states {
        row.selected = Some(NONE);
        row.eligibility = Some(false);
    }
    world.occupation.occupation_runtime.states[0].selected = Some(pair.occupied);
    world.occupation.occupation_runtime.states[0].eligibility = Some(true);
    world.occupation.occupation_runtime.states[1].selected = Some(pair.occupied);
    world.occupation.occupation_runtime.states[1].eligibility = Some(false);
    world.occupation.occupation_runtime.states[2].selected = Some(NONE);
    world.occupation.occupation_runtime.states[2].eligibility = Some(true);
    world.occupation.occupation_runtime.groups =
        Some(vec![CoreOccupationGroup { countries: pair, members: vec![0, 1], active: Some(active_pair.clone()) }]);

    rebuild_occupation_groups(&mut world).unwrap();
    assert_eq!(
        world.occupation.occupation_runtime.groups,
        Some(vec![CoreOccupationGroup { countries: pair, members: vec![0], active: Some(active_pair.clone()) }])
    );
    assert_eq!(aoww_core::testkit::steps::core_occupation_active(&world, 0, 1, "core_r"), Some(true));
    assert_eq!(aoww_core::testkit::steps::core_occupation_active(&world, 0, 1, "core_c"), Some(true));

    world.occupation.occupation_runtime.states[2].selected = Some(pair.occupied);
    world.occupation.occupation_runtime.states[2].eligibility = None;
    let before = world.occupation.occupation_runtime.groups.clone();
    assert!(rebuild_occupation_groups(&mut world).is_err());
    assert_eq!(world.occupation.occupation_runtime.groups, before, "unknown input must not partially replace the group book");
}

#[test]
fn occupation_world_runtime_core_query_uses_persisted_resistance_and_compliance_membership() {
    let mut world = fixture();
    install_catalog(&mut world, core_catalog());
    let pair = CountryPair { occupier: 0, occupied: 1 };
    world.occupation.state_resistance[0] = 3_900;
    world.occupation.state_compliance[0] = 3_900;
    world.occupation.occupation_runtime.groups = Some(vec![CoreOccupationGroup {
        countries: pair,
        members: vec![0],
        active: Some(ActivePair { resistance: active("core_r", 4_000_000), compliance: active("core_c", 4_000_000) }),
    }]);
    // Both 39% values are inside the synthetic 40% threshold / 2-point
    // hysteresis band. This adapter reports stored membership; it does not
    // recalculate a threshold transition from the current average.
    assert_eq!(aoww_core::testkit::steps::core_occupation_active(&world, 0, 1, "core_r"), Some(true));
    assert_eq!(aoww_core::testkit::steps::core_occupation_active(&world, 0, 1, "core_c"), Some(true));
    assert_eq!(aoww_core::testkit::steps::core_occupation_active(&world, 0, 1, "state_r"), Some(false));
    assert_eq!(aoww_core::testkit::steps::core_occupation_active(&world, 0, 1, "missing"), None);

    world.occupation.occupation_runtime.groups = Some(vec![]);
    assert_eq!(aoww_core::testkit::steps::core_occupation_active(&world, 0, 1, "core_r"), Some(false));
    world.occupation.occupation_runtime.groups = None;
    assert_eq!(aoww_core::testkit::steps::core_occupation_active(&world, 0, 1, "core_r"), None);
}

#[test]
fn occupation_world_runtime_rejects_active_catalog_kind_threshold_and_dynamic_mismatches() {
    let mut world = fixture();
    world.occupation.occupation_runtime.groups = Some(vec![CoreOccupationGroup {
        countries: CountryPair { occupier: 0, occupied: 1 },
        members: vec![0],
        active: Some(ActivePair { resistance: active("core_r", 4_000_000), compliance: ActiveThresholds::default() }),
    }]);
    install_catalog(&mut world, core_catalog());
    assert!(full(&world).is_ok());

    let mut wrong_kind = world.clone();
    let mut definitions = core_catalog();
    definitions[0].kind = Some(Kind::StateResistance);
    install_catalog(&mut wrong_kind, definitions);
    assert!(full(&wrong_kind).is_err());

    let mut wrong_threshold = world.clone();
    let mut definitions = core_catalog();
    definitions[0].threshold_raw = Some(4_000_001);
    install_catalog(&mut wrong_threshold, definitions);
    assert!(full(&wrong_threshold).is_err());

    let mut dynamic = world;
    let mut definitions = core_catalog();
    definitions[0].is_dynamic = true;
    install_catalog(&mut dynamic, definitions);
    assert!(full(&dynamic).is_err());
}

#[test]
fn occupation_world_runtime_identity_adapter_queries_current_candidates_without_installing_them() {
    let mut world = fixture();
    aoww_core::testkit::diplomacy::set_state_core(&mut world, 0, CountryId(0), false);
    aoww_core::testkit::diplomacy::set_state_core(&mut world, 0, CountryId(1), true);
    add_resistance_rule(
        &mut world,
        aoww_core::sim::value_flags::ResistanceRule { state: 0, enable: true, occupier: 0, occupied: 1 },
        false,
    );
    let before = aoww_core::testkit::world_bytes(&world);
    assert_eq!(occupation_identity_candidate(&world, 0), Ok(Some(1)));
    assert_eq!(world.occupation.occupation_runtime.states[0].selected, None);
    assert_eq!(aoww_core::testkit::world_bytes(&world), before);
    world.controller[world.st.states[0].capital as usize] = aoww_types::CountryId(NONE);
    assert_eq!(occupation_identity_candidate(&world, 0), Ok(None), "no controller is outside the proved selector input domain");
}

#[test]
fn occupation_world_runtime_script_reads_both_core_kinds_and_unknown_callback_never_uses_projection() {
    use aoww_core::script::OccupationScope;
    let mut world = fixture();
    install_catalog(&mut world, core_catalog());
    let pair = CountryPair { occupier: 0, occupied: 1 };
    world.occupation.occupation_runtime.groups = Some(vec![CoreOccupationGroup {
        countries: pair,
        members: vec![0],
        active: Some(ActivePair { resistance: active("core_r", 4_000_000), compliance: active("core_c", 4_000_000) }),
    }]);
    for id in ["core_r", "core_c"] {
        let text = format!("has_core_occupation_modifier={{occupied_country_tag=BBB modifier={id}}}");
        let script = aoww_core::pdx::Script::from_block(&aoww_core::pdx::parse(&text).0, &Default::default());
        assert_eq!(aoww_core::script::conditions::trigger(&world, &script, 0), Some(true));
        assert_eq!(occupation_threshold_trigger(&world, &script, OccupationScope::Core { occupier: 0, occupied: 1 }), Some(true));
        world.occupation.occupation_runtime.groups = None;
        assert_eq!(occupation_threshold_trigger(&world, &script, OccupationScope::Core { occupier: 0, occupied: 1 }), None);
        world.occupation.occupation_runtime.groups = Some(vec![CoreOccupationGroup {
            countries: pair,
            members: vec![0],
            active: Some(ActivePair { resistance: active("core_r", 4_000_000), compliance: active("core_c", 4_000_000) }),
        }]);
    }
}

#[test]
fn occupation_world_runtime_slot_cleanup_keeps_unrelated_active_history() {
    let mut world = fixture();
    let unrelated =
        CoreOccupationGroup { countries: CountryPair { occupier: 2, occupied: 3 }, members: vec![2], active: Some(ActivePair::default()) };
    world.occupation.occupation_runtime.groups = Some(vec![
        CoreOccupationGroup { countries: CountryPair { occupier: 0, occupied: 1 }, members: vec![0], active: Some(ActivePair::default()) },
        unrelated.clone(),
    ]);
    world.occupation.occupation_runtime.states[0].selected = Some(1);
    world.occupation.occupation_runtime.states[0].eligibility = Some(true);
    world.occupation.occupation_runtime.states[0].thresholds =
        Some(StateThresholdContext { countries: Some(CountryPair { occupier: 0, occupied: 1 }), active: ActivePair::default() });
    clear_occupation_runtime_country(&mut world, CountryId(1));
    assert_eq!(world.occupation.occupation_runtime.states[0].selected, None);
    assert_eq!(world.occupation.occupation_runtime.states[0].eligibility, None);
    assert_eq!(world.occupation.occupation_runtime.states[0].thresholds, None);
    assert_eq!(world.occupation.occupation_runtime.groups, Some(vec![unrelated]));
}

#[test]
fn hourly_occupation_sources_follow_levels_groups_and_control_without_advancing_time() {
    use aoww_core::sim::{catalog_buildings::CatalogBuilding, politics_rules};
    use aoww_core::testkit::script;
    use aoww_sim_politics::occupation_threshold_schedule::{
        controller_occupation_penalties_raw, effective_local_supply, occupation_threshold_modifier,
    };
    let mut w = fixture();
    let host = politics_rules();
    let state = 0;
    let capital = w.st.states[state].capital;
    w.controller[capital as usize] = CountryId(0);
    w.buildings.local_supply.fill(100);
    let mut local = catalog_definition("local", Kind::StateCompliance, 1, false);
    local.state_modifier = Some(script("local_supplies_for_controller = 0.25 attrition_for_controller = 0.25"));
    let mut common = catalog_definition("common", Kind::CoreResistance, 1, false);
    common.state_modifier = Some(script("local_supplies_for_controller = -0.50 army_speed_factor_for_controller = -0.5"));
    install_catalog(&mut w, vec![local, common]);
    let check = |w: &World, supply: i32, speed: f32, attrition: f32, blocked: bool| {
        let local = effective_local_supply(w, host);
        let penalties = controller_occupation_penalties_raw(w, host);
        let holder = w.controller[capital as usize].raw();
        assert_eq!(local[capital as usize], supply);
        assert_eq!(occupation_threshold_modifier(w, host, state, "army_speed_factor_for_controller"), speed);
        assert_eq!(occupation_threshold_modifier(w, host, state, "attrition_for_controller"), attrition);
        for &p in &w.st.states[state].provinces {
            assert_eq!(local[p as usize], supply);
            let found = penalties.iter().find(|r| (r.0, r.1) == (p, holder));
            if speed == 0.0 && attrition == 0.0 && !blocked {
                assert!(found.is_none());
            } else {
                assert_eq!(found, Some(&(p, holder, speed, attrition, blocked)));
            }
        }
    };
    check(&w, 100, 0.0, 0.0, false);
    let pair = CountryPair { occupier: 0, occupied: 1 };
    w.occupation.occupation_runtime.states[state].thresholds =
        Some(StateThresholdContext { countries: Some(pair), active: ActivePair { compliance: active("local", 1), ..Default::default() } });
    check(&w, 125, 0.0, 0.25, false);
    w.occupation.occupation_runtime.groups = Some(vec![CoreOccupationGroup {
        countries: pair,
        members: vec![state as u32],
        active: Some(ActivePair { resistance: active("common", 1), ..Default::default() }),
    }]);
    check(&w, 75, -0.5, 0.25, false);
    w.occupation.occupation_runtime.states[state].thresholds.as_mut().unwrap().active = Default::default();
    check(&w, 50, -0.5, 0.0, false);
    w.controller[capital as usize] = CountryId(1);
    check(&w, 100, 0.0, 0.0, false);
    w.controller[capital as usize] = CountryId(0);
    w.occupation.occupation_runtime.groups.as_mut().unwrap()[0].members.clear();
    check(&w, 100, 0.0, 0.0, false);
    let def = Arc::make_mut(&mut Arc::make_mut(&mut w.st).buildings).defs.entry("supply_test".into()).or_default();
    def.state_modifiers.insert("local_supplies".into(), 0.5);
    def.state_modifiers.insert("attrition_for_controller".into(), 0.25);
    w.buildings.catalog_buildings.push(CatalogBuilding {
        state: state as u32,
        province: 0,
        id: "supply_test".into(),
        levels: 2,
        ..Default::default()
    });
    check(&w, 200, 0.0, 0.5, false);
    w.buildings.catalog_buildings.last_mut().unwrap().damage_milli = 1000;
    check(&w, 150, 0.0, 0.25, false);
    w.buildings.catalog_buildings.clear();
    w.state_grid.direct_state_modifiers[state].0.insert("local_supplies".into(), -0.5);
    w.state_grid.direct_state_modifiers[state].0.insert("disable_strategic_redeployment_for_controller".into(), 1.0);
    check(&w, 50, 0.0, 0.0, true);
    w.state_grid.direct_state_modifiers[state].0.clear();
    check(&w, 100, 0.0, 0.0, false);
}
