use aoww_core::sim::FULL;
use aoww_core::sim::NONE;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::sim::res;
use aoww_core::sim::value_flags::ResistanceRule;
use aoww_core::testkit::scenarios::legacy_resisting_country;
use aoww_core::testkit::scenarios::occupation_selected_country;
use aoww_core::testkit::scenarios::occupation_selected_eligibility;
use aoww_core::testkit::scenarios::occupation_threshold_effect;
use aoww_core::testkit::scenarios::refresh_garrisons;
use aoww_core::testkit::scenarios::start_resistance;
use aoww_core::testkit::steps::add_resistance_rule;
use aoww_core::testkit::steps::resistance_eligibility;
use aoww_core::testkit::steps::resistance_eligibility_for;
use aoww_sim_politics::civil_war::original_tag_of;
use std::sync::Arc;

fn fixture() -> World {
    let data = aoww_core::testkit::grid_data(9, 3, &["AAA", "BBB", "CCC", "DDD"], 0, 0);
    let mut world = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(9, 3, 0)), &data, WarMode::None, 1.0);
    // Keep the three source identities deliberately different: original=0,
    // current legal owner=1, installed resisting country=3, controller=2.
    world.state_owner[0] = aoww_types::CountryId(1);
    for &province in &world.st.states[0].provinces {
        world.controller[province as usize] = aoww_types::CountryId(2);
    }
    world.occupation.state_compliance_owner[0] = 2;
    world.occupation.occupation_runtime.states[0].selected = Some(3);
    world.occupation.occupation_runtime.states[0].eligibility = Some(false);
    world
}

fn force(world: &mut World, occupied: u16, enable: bool) {
    add_resistance_rule(world, ResistanceRule { state: 0, occupier: 2, occupied, enable }, false);
}

#[test]
fn installed_identity_reads_raw_saved_country_before_legacy_override_and_original_owner() {
    let mut world = fixture();
    world.occupation.resistance_country = vec![(0, 1)];
    world.countries.dynamic_original[3] = 1;
    let before = aoww_core::testkit::world_bytes(&world);
    assert_eq!(original_tag_of(&world, 3), 1);
    assert_eq!(aoww_core::sim::value_flags::resisting_country(&world, 0), 3, "restoring/querying an identity does not normalize it again");
    assert_eq!(occupation_selected_country(&world, 0), Some(3));
    assert_eq!(legacy_resisting_country(&world, 0), 1);
    assert_eq!(aoww_core::testkit::world_bytes(&world), before);

    world.occupation.occupation_runtime.states[0].selected = Some(NONE);
    assert_eq!(aoww_core::sim::value_flags::resisting_country(&world, 0), NONE, "known absence must not resurrect an override");
    world.occupation.occupation_runtime.states[0].selected = None;
    assert_eq!(occupation_selected_country(&world, 0), None);
    assert_eq!(occupation_selected_eligibility(&world, 0, 2), None);
    assert_eq!(
        aoww_core::sim::value_flags::resisting_country(&world, 0),
        1,
        "only unknown history retains the named compatibility projection"
    );
    world.occupation.resistance_country.clear();
    assert_eq!(aoww_core::sim::value_flags::resisting_country(&world, 0), 0);
    assert_eq!(occupation_selected_country(&world, usize::MAX), None);
}

#[test]
fn installed_identity_fresh_eligibility_uses_selected_pair_without_rewriting_cached_result() {
    let mut world = fixture();
    force(&mut world, NONE, false);
    force(&mut world, 3, true);
    let before = aoww_core::testkit::world_bytes(&world);
    assert_eq!(occupation_selected_eligibility(&world, 0, 2), Some(true));
    assert_eq!(resistance_eligibility(&world, 0, 2), Some(true));
    assert_eq!(resistance_eligibility_for(&world, 0, 2, 0), Some(false));
    assert_eq!(world.occupation.occupation_runtime.states[0].eligibility, Some(false));
    assert_eq!(aoww_core::testkit::world_bytes(&world), before);
    world.occupation.occupation_runtime.states[0].selected = Some(NONE);
    assert_eq!(occupation_selected_eligibility(&world, 0, 2), Some(false));
    assert_eq!(resistance_eligibility(&world, 0, 2), Some(false));
}

#[test]
fn installed_active_start_effect_is_noop_even_with_stale_false_cache_or_other_requested_country() {
    let mut world = fixture();
    force(&mut world, 3, true);
    world.occupation.state_resistance[0] = 0;
    let before = aoww_core::testkit::world_bytes(&world);
    start_resistance(&mut world, 0, Some(0)).unwrap();
    start_resistance(&mut world, 0, None).unwrap();
    let script = aoww_core::pdx::Script::from_block(&aoww_core::pdx::parse("start_resistance=AAA").0, &Default::default());
    occupation_threshold_effect(&mut world, &script, aoww_core::script::OccupationScope::State { state: 0, occupier: 2, occupied: 3 })
        .unwrap();
    assert_eq!(aoww_core::testkit::world_bytes(&world), before, "native active guard is fresh, not cached; do not seed >=1");
}

#[test]
fn installed_inactive_start_rejects_noncore_and_unknown_without_legacy_partial_writes() {
    let mut world = fixture();
    world.occupation.occupation_runtime.states[0].selected = Some(NONE);
    let before = aoww_core::testkit::world_bytes(&world);
    start_resistance(&mut world, 0, Some(1)).unwrap();
    assert_eq!(aoww_core::testkit::world_bytes(&world), before, "a noncore explicit target is an unchanged rejection");
    force(&mut world, 0, true);
    let before = aoww_core::testkit::world_bytes(&world);
    assert!(start_resistance(&mut world, 0, Some(0)).is_err(), "do not guess unresolved native seed/modifier/group inputs");
    let script = aoww_core::pdx::Script::from_block(&aoww_core::pdx::parse("start_resistance=AAA").0, &Default::default());
    assert!(
        occupation_threshold_effect(&mut world, &script, aoww_core::script::OccupationScope::State { state: 0, occupier: 2, occupied: 3 })
            .is_err(),
        "the interpreter must report the unresolved install, not silently succeed"
    );
    assert_eq!(aoww_core::testkit::world_bytes(&world), before);
    assert!(start_resistance(&mut world, usize::MAX, None).is_err());
    world.occupation.occupation_runtime.states[0].selected = Some(3);
    world.occupation.resistance_rules.clear();
    let trigger = aoww_core::pdx::Script::from_block(&aoww_core::pdx::parse("unknown_identity_gate=yes").0, &Default::default());
    Arc::make_mut(&mut Arc::make_mut(&mut world.st).decision_data).register_scripted_trigger("should_initiate_resistance", trigger);
    let before = aoww_core::testkit::world_bytes(&world);
    assert!(start_resistance(&mut world, 0, Some(1)).is_err());
    assert_eq!(aoww_core::testkit::world_bytes(&world), before, "unknown current admission is not a false gate");
}

fn install_laws(world: &mut World) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!("aoww-identity-laws-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("laws.txt"),
        "baseline={default_law=yes} installed={state_modifier={local_factories=0.5 local_resources=0.2 required_garrison_factor=-1}}",
    )
    .unwrap();
    let laws = aoww_core::occupation_laws::load(&dir);
    std::fs::remove_dir_all(&dir).unwrap();
    let baseline = laws.default;
    let installed = laws.laws.iter().position(|law| law.id == "installed").unwrap() as u16;
    Arc::make_mut(&mut world.st).occupation_laws = Arc::new(laws);
    world.occupation.default_occupation_law.fill(baseline);
    world.occupation.occupation_policies = vec![(2, 3, u32::from(installed))];
}

#[test]
fn installed_identity_law_drives_real_production_cap_and_resource_production() {
    let mut world = fixture();
    install_laws(&mut world);
    Arc::make_mut(&mut Arc::make_mut(&mut world.st).defines).non_core_efficiency_cap = 250;
    world.state_grid.state_eff.fill(FULL);
    world.production.production_lines.iter_mut().for_each(Vec::clear);
    world.buildings.state_mil[0] = 10;
    world.resources.state_resources[0][res::OIL] = 100;
    let mut legacy = world.clone();
    legacy.occupation.occupation_runtime.states[0].selected = None;
    aoww_core::testkit::scenarios::try_production(&mut world).unwrap();
    aoww_core::testkit::scenarios::try_production(&mut legacy).unwrap();
    assert_eq!(world.state_grid.state_eff[0], 750);
    assert_eq!(legacy.state_grid.state_eff[0], 250);
    assert_eq!(aoww_core::sim::trade::resource_production(&world)[2][res::OIL], 95);
    assert_eq!(aoww_core::sim::trade::resource_production(&legacy)[2][res::OIL], 25);
}

#[test]
fn daily_occupation_uses_installed_identity_while_known_none_does_not_fall_back() {
    let mut active = fixture();
    force(&mut active, 3, true);
    active.occupation.state_compliance[0] = 0;
    active.occupation.state_resistance[0] = 1_000;
    let mut absent = active.clone();
    absent.occupation.occupation_runtime.states[0].selected = Some(NONE);
    aoww_core::sim::occupation::tick_occupation(&mut active);
    aoww_core::sim::occupation::tick_occupation(&mut absent);
    assert_eq!(aoww_core::sim::value_flags::resisting_country(&active, 0), 3);
    assert_eq!(aoww_core::sim::value_flags::resisting_country(&absent, 0), NONE);
    assert!(active.occupation.state_resistance_target[0] > 0);
    assert_eq!(absent.occupation.state_resistance_target[0], 0);
    assert_eq!(absent.occupation.state_resistance[0], 0);
    assert_eq!(active.occupation.occupation_runtime.states[0].eligibility, Some(false), "this change is not a cache-phase implementation");
}

#[test]
fn garrison_coverage_uses_the_admitted_identity_instead_of_original_owner_equality() {
    let mut world = fixture();
    install_laws(&mut world);
    let law = world.occupation.occupation_policies[0].2;
    world.occupation.occupation_policies = vec![(0, 3, law)];
    for &province in &world.st.states[0].provinces {
        world.controller[province as usize] = aoww_types::CountryId(0);
    }
    add_resistance_rule(&mut world, ResistanceRule { state: 0, occupier: 0, occupied: 3, enable: true }, false);
    let mut absent = world.clone();
    absent.occupation.occupation_runtime.states[0].selected = Some(NONE);
    refresh_garrisons(&mut world);
    refresh_garrisons(&mut absent);
    assert_eq!(
        world.occupation.state_garrison_coverage[0], 1_000,
        "a force-admitted installed identity uses its no-garrison law even in the original owner's state"
    );
    assert_eq!(absent.occupation.state_garrison_coverage[0], 0);
}
