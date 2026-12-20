use aoww_core::occupation_laws::OccupationLaws;
use aoww_core::occupation_runtime::{ActivePair, CoreOccupationGroup, CountryPair, StateThresholdContext};
use aoww_core::occupation_thresholds::{ActiveThreshold, ActiveThresholds};
use aoww_core::save::Bin;
use aoww_core::sim::CountryId;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::testkit::steps::OccupationThresholdTarget as Target;
use aoww_core::testkit::steps::clear_occupation_runtime_country;
use aoww_core::testkit::steps::refresh_occupation_threshold_group;
use aoww_core::testkit::steps::refresh_occupation_threshold_pair;
use std::sync::Arc;

fn fixture() -> (World, u16, u16, u16, u16) {
    let data = aoww_core::testkit::grid_data(9, 3, &["GER", "POL", "ITA", "FRA"], 0, 20);
    let tag = |name: &str| data.tag(name).unwrap();
    let world = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(9, 3, 0)), &data, WarMode::None, 1.0);
    (world, tag("GER"), tag("POL"), tag("ITA"), tag("FRA"))
}

fn catalog(source: &str) -> OccupationLaws {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!("aoww-occupation-refresh-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("definitions.txt"), source).unwrap();
    let laws = OccupationLaws { resistance_compliance: aoww_core::occupation_laws::load_resistance_compliance(&dir), ..Default::default() };
    std::fs::remove_dir_all(dir).unwrap();
    laws
}

fn install(world: &mut World, source: &str) {
    Arc::make_mut(&mut world.st).occupation_laws = Arc::new(catalog(source));
}

fn active(id: &str, raw: i64) -> ActiveThresholds {
    ActiveThresholds::from_entries(vec![ActiveThreshold { id: id.into(), threshold_raw: raw }]).unwrap()
}

fn core_target(countries: CountryPair) -> Target {
    Target::Core { countries }
}
fn state_target(state: usize, countries: CountryPair) -> Target {
    Target::State { state, countries }
}

fn set_state_context(world: &mut World, state: usize, countries: CountryPair, active: ActivePair) {
    world.occupation.occupation_runtime.states[state].thresholds = Some(StateThresholdContext { countries: Some(countries), active });
}

fn set_core_group(world: &mut World, countries: CountryPair, members: Vec<u32>, active: Option<ActivePair>) {
    world.occupation.occupation_runtime.groups = Some(vec![CoreOccupationGroup { countries, members, active }]);
}

fn full(world: &World) -> Result<Vec<u8>, String> {
    let mut world = world.clone();
    let mut b = Bin::writer();
    b.header(&mut aoww_core::testkit::steps::save_header(&world));
    aoww_core::testkit::steps::state_all(&mut world, &mut b);
    b.written().map_err(String::from)
}

use aoww_core::testkit::decode_world as load;

fn has_flag(world: &World, country: u16, flag: &str) -> bool {
    world.script_vars.flags[country as usize].contains(flag)
}

#[test]
fn refresh_core_gates_and_callbacks_observe_both_kind_lists_at_old_and_committed_points() {
    let (mut world, ger, pol, _, _) = fixture();
    let countries = CountryPair { occupier: ger, occupied: pol };
    install(
        &mut world,
        r#"
        old_c = { type=core_compliance_modifier threshold=5 margin=2 }
        r_live = { type=core_resistance_modifier threshold=10 margin=2
            enabled={ has_core_occupation_modifier={ occupied_country_tag=POL modifier=old_c } }
            on_enable={ if={ limit={ has_core_occupation_modifier={ occupied_country_tag=POL modifier=old_c } } set_country_flag=r_gate_saw_old_c } }
        }
        c_new = { type=core_compliance_modifier threshold=20 margin=2
            enabled={ has_core_occupation_modifier={ occupied_country_tag=POL modifier=r_live } }
            on_enable={ if={ limit={ has_core_occupation_modifier={ occupied_country_tag=POL modifier=r_live } } set_country_flag=c_gate_saw_committed_r } }
        }
    "#,
    );
    set_core_group(
        &mut world,
        countries,
        vec![0],
        Some(ActivePair { resistance: ActiveThresholds::default(), compliance: active("old_c", 500_000) }),
    );

    // Resistance gates/effects see the pre-existing compliance membership.
    refresh_occupation_threshold_pair(&mut world, core_target(countries), 1_000_000, 1_500_000).unwrap();
    assert!(has_flag(&world, ger, "r_gate_saw_old_c"));
    assert_eq!(aoww_core::testkit::steps::core_occupation_active(&world, ger, pol, "old_c"), Some(true));
    assert_eq!(aoww_core::testkit::steps::core_occupation_active(&world, ger, pol, "r_live"), Some(true));

    // The next compliance gate sees resistance already committed by the prior
    // refresh; the on_enable trigger reads the same live two-list group book.
    refresh_occupation_threshold_pair(&mut world, core_target(countries), 1_000_000, 2_000_000).unwrap();
    assert!(has_flag(&world, ger, "c_gate_saw_committed_r"));
    assert_eq!(aoww_core::testkit::steps::core_occupation_active(&world, ger, pol, "r_live"), Some(true));
    assert_eq!(aoww_core::testkit::steps::core_occupation_active(&world, ger, pol, "c_new"), Some(true));
}

#[test]
fn refresh_same_kind_selects_all_removals_before_first_disable_effect() {
    let (mut world, ger, pol, _, _) = fixture();
    let countries = CountryPair { occupier: ger, occupied: pol };
    install(
        &mut world,
        r#"
        first = { type=core_resistance_modifier threshold=10 margin=2 enabled={has_country_flag=open_gate}
            on_disable={set_country_flag=first_disabled set_country_flag=open_gate} }
        second = { type=core_resistance_modifier threshold=20 margin=2 enabled={has_country_flag=open_gate}
            on_disable={set_country_flag=second_disabled clr_country_flag=open_gate} }
    "#,
    );
    set_core_group(
        &mut world,
        countries,
        vec![0],
        Some(ActivePair {
            resistance: ActiveThresholds::from_entries(vec![
                ActiveThreshold { id: "first".into(), threshold_raw: 1_000_000 },
                ActiveThreshold { id: "second".into(), threshold_raw: 2_000_000 },
            ])
            .unwrap(),
            compliance: ActiveThresholds::default(),
        }),
    );

    refresh_occupation_threshold_pair(&mut world, core_target(countries), 3_000_000, 0).unwrap();
    assert!(has_flag(&world, ger, "first_disabled"));
    assert!(has_flag(&world, ger, "second_disabled"), "second was selected while open_gate was still false");
    assert!(!has_flag(&world, ger, "open_gate"));
    assert!(world.occupation.occupation_runtime.groups.as_ref().unwrap()[0].active.as_ref().unwrap().resistance.entries().is_empty());
    let _ = pol;
}

#[test]
fn refresh_resistance_enable_effect_opens_compliance_gate_in_same_pair_call() {
    let (mut world, ger, pol, _, _) = fixture();
    let countries = CountryPair { occupier: ger, occupied: pol };
    install(
        &mut world,
        r#"
        opens = { type=core_resistance_modifier threshold=10 margin=2 on_enable={set_country_flag=gate_open} }
        follows = { type=core_compliance_modifier threshold=10 margin=2 enabled={has_country_flag=gate_open} on_enable={set_country_flag=compliance_followed} }
    "#,
    );
    set_core_group(&mut world, countries, vec![0], Some(ActivePair::default()));
    refresh_occupation_threshold_pair(&mut world, core_target(countries), 1_000_000, 1_000_000).unwrap();
    assert!(has_flag(&world, ger, "gate_open"));
    assert!(has_flag(&world, ger, "compliance_followed"));
    assert_eq!(aoww_core::testkit::steps::core_occupation_active(&world, ger, pol, "opens"), Some(true));
    assert_eq!(aoww_core::testkit::steps::core_occupation_active(&world, ger, pol, "follows"), Some(true));
}

#[test]
fn refresh_unknown_book_missing_context_and_country_mismatch_are_effect_free() {
    let (mut world, ger, pol, ita, _) = fixture();
    let requested = CountryPair { occupier: ger, occupied: pol };
    install(
        &mut world,
        r#"
        core = { type=core_resistance_modifier threshold=10 margin=2 on_enable={set_country_flag=should_not_fire} }
        state = { type=state_resistance_modifier threshold=10 margin=2 on_enable={set_country_flag=should_not_fire} }
    "#,
    );
    let before_flags = world.script_vars.flags.clone();
    let before_runtime = world.occupation.occupation_runtime.clone();

    assert!(refresh_occupation_threshold_pair(&mut world, core_target(requested), 1_000_000, 0).is_err());
    assert_eq!(world.script_vars.flags, before_flags);
    assert_eq!(world.occupation.occupation_runtime, before_runtime);

    world.occupation.occupation_runtime.groups = Some(vec![]);
    assert!(refresh_occupation_threshold_pair(&mut world, core_target(requested), 1_000_000, 0).is_err());
    assert_eq!(world.script_vars.flags, before_flags);

    assert!(refresh_occupation_threshold_pair(&mut world, state_target(0, requested), 1_000_000, 0).is_err());
    assert_eq!(world.script_vars.flags, before_flags);
    world.occupation.occupation_runtime.states[0].thresholds =
        Some(StateThresholdContext { countries: Some(CountryPair { occupier: ger, occupied: ita }), active: ActivePair::default() });
    let mismatched = world.occupation.occupation_runtime.clone();
    assert!(refresh_occupation_threshold_pair(&mut world, state_target(0, requested), 1_000_000, 0).is_err());
    assert_eq!(world.script_vars.flags, before_flags);
    assert_eq!(world.occupation.occupation_runtime, mismatched);
}

#[test]
fn refresh_callback_failure_keeps_committed_prefix_roundtrips_and_is_not_replayed() {
    let (mut world, ger, pol, _, _) = fixture();
    let countries = CountryPair { occupier: ger, occupied: pol };
    install(
        &mut world,
        r#"
        interrupted = { type=core_resistance_modifier threshold=10 margin=2
            on_enable={set_country_flag=prefix_seen unknown_threshold_callback=yes} }
    "#,
    );
    set_core_group(&mut world, countries, vec![0], Some(ActivePair::default()));

    assert!(refresh_occupation_threshold_pair(&mut world, core_target(countries), 1_000_000, 0).is_err());
    assert!(has_flag(&world, ger, "prefix_seen"));
    assert_eq!(aoww_core::testkit::steps::core_occupation_active(&world, ger, pol, "interrupted"), Some(true));

    let bytes = full(&world).unwrap();
    let mut loaded = fixture().0;
    loaded.st = world.st.clone();
    load(&mut loaded, bytes).unwrap();
    assert_eq!(loaded.occupation.occupation_runtime, world.occupation.occupation_runtime);
    assert_eq!(loaded.script_vars.flags, world.script_vars.flags);

    // The failed callback's membership was committed, so a fresh refresh skips
    // that occupied candidate instead of replaying its side effect.
    assert!(refresh_occupation_threshold_pair(&mut loaded, core_target(countries), 1_000_000, 0).is_ok());
    assert_eq!(loaded.occupation.occupation_runtime, world.occupation.occupation_runtime);
}

#[test]
fn refresh_zero_margin_same_value_can_disable_then_reenable_once_per_refresh() {
    let (mut world, ger, pol, _, _) = fixture();
    let countries = CountryPair { occupier: ger, occupied: pol };
    install(
        &mut world,
        r#"
        zero_margin = { type=core_resistance_modifier threshold=10 margin=0
            on_disable={set_country_flag=was_disabled}
            on_enable={if={limit={has_country_flag=was_disabled} set_country_flag=reenabled}} }
    "#,
    );
    set_core_group(&mut world, countries, vec![0], Some(ActivePair::default()));
    refresh_occupation_threshold_pair(&mut world, core_target(countries), 1_000_000, 0).unwrap();
    assert_eq!(aoww_core::testkit::steps::core_occupation_active(&world, ger, pol, "zero_margin"), Some(true));
    assert!(!has_flag(&world, ger, "reenabled"));

    refresh_occupation_threshold_pair(&mut world, core_target(countries), 1_000_000, 0).unwrap();
    assert!(has_flag(&world, ger, "was_disabled"));
    assert!(has_flag(&world, ger, "reenabled"), "same raw value removes at zero margin, then sequential add commits once");
    assert_eq!(
        world.occupation.occupation_runtime.groups.as_ref().unwrap()[0].active.as_ref().unwrap().resistance.entries(),
        &[ActiveThreshold { id: "zero_margin".into(), threshold_raw: 1_000_000 },]
    );
}

#[test]
fn refresh_missing_or_reset_group_never_runs_callbacks_on_another_group() {
    let (mut world, ger, pol, ita, fra) = fixture();
    let retained = CountryPair { occupier: ger, occupied: pol };
    let removed = CountryPair { occupier: ger, occupied: ita };
    let absent = CountryPair { occupier: ger, occupied: fra };
    install(
        &mut world,
        r#"
        active = { type=core_resistance_modifier threshold=10 margin=2
            on_disable={set_country_flag=wrong_group_callback}
            on_enable={set_country_flag=wrong_group_callback} }
    "#,
    );
    let old = ActivePair { resistance: active("active", 1_000_000), compliance: ActiveThresholds::default() };
    let mut groups = vec![
        CoreOccupationGroup { countries: removed, members: vec![1], active: Some(old.clone()) },
        CoreOccupationGroup { countries: retained, members: vec![0], active: Some(old.clone()) },
    ];
    groups.sort_by_key(|group| group.countries);
    world.occupation.occupation_runtime.groups = Some(groups);
    let before = world.occupation.occupation_runtime.groups.clone();
    assert!(refresh_occupation_threshold_pair(&mut world, core_target(absent), 0, 0).is_err());
    assert_eq!(world.occupation.occupation_runtime.groups, before);
    assert!(!has_flag(&world, ger, "wrong_group_callback"));

    clear_occupation_runtime_country(&mut world, CountryId(removed.occupied));
    let after_reset = world.occupation.occupation_runtime.groups.clone();
    assert!(refresh_occupation_threshold_pair(&mut world, core_target(removed), 0, 0).is_err());
    assert_eq!(world.occupation.occupation_runtime.groups, after_reset);
    assert_eq!(world.occupation.occupation_runtime.groups.as_ref().unwrap()[0].countries, retained);
    assert!(!has_flag(&world, ger, "wrong_group_callback"));
}

#[test]
fn refresh_group_samples_after_each_state_callback_then_uses_integer_average_for_core_gate() {
    let (mut world, ger, pol, _, _) = fixture();
    let countries = CountryPair { occupier: ger, occupied: pol };
    install(
        &mut world,
        r#"
        state_marker = { type=state_compliance_modifier threshold=1 margin=0
            on_enable={add_compliance=0 FROM={set_country_flag=state_refresh_seen}} }
        core_floor = { type=core_compliance_modifier threshold=45.00666 margin=1 enabled={has_country_flag=state_refresh_seen}
            on_enable={set_country_flag=core_floor_added} }
        core_ceiling = { type=core_compliance_modifier threshold=45.00667 margin=1 enabled={has_country_flag=state_refresh_seen}
            on_enable={set_country_flag=core_ceiling_added} }
    "#,
    );
    for (state, value) in [4_500u16, 4_501, 4_501].into_iter().enumerate() {
        world.occupation.state_compliance[state] = value;
        set_state_context(&mut world, state, countries, ActivePair::default());
    }
    set_core_group(&mut world, countries, vec![0, 1, 2], Some(ActivePair::default()));
    refresh_occupation_threshold_group(&mut world, countries).unwrap();

    // (4,500,000 + 4,501,000 + 4,501,000) / 3 truncates to 4,500,666.
    assert_eq!(world.occupation.state_compliance[..3], [4_500, 4_501, 4_501]);
    assert!(has_flag(&world, ger, "state_refresh_seen"));
    assert_eq!(aoww_core::testkit::steps::core_occupation_active(&world, ger, pol, "core_floor"), Some(true));
    assert_eq!(aoww_core::testkit::steps::core_occupation_active(&world, ger, pol, "core_ceiling"), Some(false));
    assert!(has_flag(&world, ger, "core_floor_added"));
    assert!(!has_flag(&world, ger, "core_ceiling_added"));
}

fn run_ordered_group(members: Vec<u32>) -> (World, u16, u16) {
    let (mut world, ger, pol, _, _) = fixture();
    let countries = CountryPair { occupier: ger, occupied: pol };
    install(
        &mut world,
        r#"
        state_first = { type=state_compliance_modifier threshold=5 margin=0
            on_enable={every_state={limit={has_state_flag=sampled_first} set_compliance=99} add_compliance=0 set_state_flag=sampled_first} }
        core_twenty = { type=core_compliance_modifier threshold=20 margin=0
            on_enable={set_country_flag=core_twenty_added} }
    "#,
    );
    world.occupation.state_compliance[0] = 1_000;
    world.occupation.state_compliance[1] = 2_000;
    for state in 0..2 {
        set_state_context(&mut world, state, countries, ActivePair::default());
    }
    set_core_group(&mut world, countries, members, Some(ActivePair::default()));
    refresh_occupation_threshold_group(&mut world, countries).unwrap();
    (world, ger, pol)
}

#[test]
fn refresh_group_persists_member_order_and_does_not_resample_earlier_state_after_later_callback() {
    let (forward, ger, pol) = run_ordered_group(vec![0, 1]);
    let (reverse, _, _) = run_ordered_group(vec![1, 0]);
    assert_eq!(forward.occupation.state_compliance[0], 9_900);
    assert_eq!(forward.occupation.state_compliance[1], 2_000);
    assert_eq!(reverse.occupation.state_compliance[0], 1_000);
    assert_eq!(reverse.occupation.state_compliance[1], 9_900);
    assert_eq!(aoww_core::testkit::steps::core_occupation_active(&forward, ger, pol, "core_twenty"), Some(false));
    assert_eq!(aoww_core::testkit::steps::core_occupation_active(&reverse, ger, pol, "core_twenty"), Some(false));
    assert!(!has_flag(&forward, ger, "core_twenty_added"));
    assert!(!has_flag(&reverse, ger, "core_twenty_added"));
}

#[test]
fn refresh_group_empty_and_unknown_state_context_fail_before_any_callback() {
    let (mut world, ger, pol, _, _) = fixture();
    let countries = CountryPair { occupier: ger, occupied: pol };
    install(
        &mut world,
        r#"
        state_mark = { type=state_compliance_modifier threshold=1 margin=0 on_enable={FROM={set_country_flag=must_not_fire}} }
        core_mark = { type=core_compliance_modifier threshold=1 margin=0 on_enable={set_country_flag=must_not_fire} }
    "#,
    );
    set_core_group(&mut world, countries, vec![], Some(ActivePair::default()));
    let before = world.occupation.occupation_runtime.clone();
    assert!(refresh_occupation_threshold_group(&mut world, countries).is_err());
    assert_eq!(world.occupation.occupation_runtime, before);
    assert!(!has_flag(&world, ger, "must_not_fire"));

    set_core_group(&mut world, countries, vec![0], Some(ActivePair::default()));
    world.occupation.state_compliance[0] = 100;
    let before = world.occupation.occupation_runtime.clone();
    assert!(refresh_occupation_threshold_group(&mut world, countries).is_err());
    assert_eq!(world.occupation.occupation_runtime, before);
    assert!(!has_flag(&world, ger, "must_not_fire"));
}
