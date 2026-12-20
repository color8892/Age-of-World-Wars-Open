use crate::occupation_laws::OccupationLaws;
use crate::occupation_laws::ResistanceComplianceKind as Kind;
use crate::occupation_thresholds::ActiveThresholds;
use crate::occupation_thresholds::ThresholdHooks;
use crate::occupation_thresholds::add_pass;
use crate::occupation_thresholds::remove_pass;
use crate::sim::WarMode;
use aoww_core::script::contract::Scope;
use aoww_core::script::test_runtime::EffectCapture;
use aoww_core::script::test_runtime::IsolatedCountries;
use aoww_core::script::test_runtime::OccupationScope;
use aoww_core::script::test_runtime::ScopeTrail;
use aoww_core::script::test_runtime::WorldThresholdHooks;
use aoww_core::script::test_runtime::isolated_scope_frame;
use aoww_core::script::test_runtime::occupation_threshold_trigger;
use aoww_core::script::test_runtime::record_unknown_effect;
use aoww_core::sim::World;
use aoww_core::testkit::scenarios::occupation_threshold_effect;
use std::sync::Arc;

use crate::testkit::script;
fn world() -> (World, usize, u16, u16) {
    let (w, data) = crate::testkit::world(WarMode::None);
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    let state = w.state_owner.iter().position(|&owner| owner == pol).unwrap();
    (w, state, ger, pol)
}
fn catalog(source: &str) -> OccupationLaws {
    use std::sync::atomic::AtomicU64;
    use std::sync::atomic::Ordering;
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!("aoww-threshold-scope-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("definitions.txt"), source).unwrap();
    let out = OccupationLaws { resistance_compliance: crate::occupation_laws::load_resistance_compliance(&dir), ..Default::default() };
    std::fs::remove_dir_all(dir).unwrap();
    out
}

#[test]
fn occupation_threshold_state_and_core_initial_scopes_mask_and_restore_parent() {
    let (mut w, state, ger, pol) = world();
    w.script_vars.state_flags[state].insert("state_root".into());
    w.event_queue.script_from = ger;
    w.event_queue.script_from_state = state;
    let _parent = IsolatedCountries::enter_scopes(&w, Some(Scope::Country(pol)), Some(ger), None);
    let _trail = ScopeTrail::enter(Scope::Country(pol));
    let before = crate::testkit::world_bytes(&w);
    let state_scope = OccupationScope::State { state, occupier: ger, occupied: pol };
    assert_eq!(
        occupation_threshold_trigger(
            &w,
            &script(
                "ROOT={has_state_flag=state_root} THIS={has_state_flag=state_root} PREV={has_state_flag=state_root} PREV.PREV={has_state_flag=state_root} prev.prev={has_state_flag=state_root} FROM={tag=GER} FROMFROM={tag=POL}"
            ),
            state_scope
        ),
        Some(true)
    );
    let core_scope = OccupationScope::Core { occupier: ger, occupied: pol };
    assert_eq!(
        occupation_threshold_trigger(
            &w,
            &script(
                "ROOT={tag=GER} THIS={tag=GER} PREV={tag=GER} PREV.PREV={tag=GER} prev.prev={tag=GER} FROM={tag=POL} FROMFROM={tag=POL}"
            ),
            core_scope
        ),
        Some(true)
    );
    assert_eq!(crate::script::conditions::trigger(&w, &script("ROOT={tag=POL} FROM={tag=GER}"), pol), Some(true));
    assert_eq!(crate::script::conditions::trigger(&w, &script("FROMFROM={tag=POL}"), pol), None);
    assert_eq!(crate::testkit::world_bytes(&w), before);
}

#[test]
fn occupation_threshold_effects_use_state_root_and_core_country_chain() {
    let (mut w, state, ger, pol) = world();
    let context = OccupationScope::State { state, occupier: ger, occupied: pol };
    occupation_threshold_effect(&mut w, &script("set_state_flag=state_hook ROOT={set_state_flag=root_hook} PREV={set_state_flag=prev_hook} FROM={set_country_flag=occupier_hook} FROMFROM={set_country_flag=occupied_hook}"), context).unwrap();
    assert!(w.script_vars.state_flags[state].contains("state_hook"));
    assert!(w.script_vars.state_flags[state].contains("root_hook"));
    assert!(w.script_vars.state_flags[state].contains("prev_hook"));
    assert!(w.script_vars.flags[ger as usize].contains("occupier_hook"));
    assert!(w.script_vars.flags[pol as usize].contains("occupied_hook"));
    occupation_threshold_effect(&mut w, &script("set_country_flag=core_hook PREV={set_country_flag=core_prev} FROM={set_country_flag=core_source} FROMFROM={set_country_flag=core_source_twice}"), OccupationScope::Core { occupier: ger, occupied: pol }).unwrap();
    assert!(w.script_vars.flags[ger as usize].contains("core_hook"));
    assert!(w.script_vars.flags[ger as usize].contains("core_prev"));
    assert!(w.script_vars.flags[pol as usize].contains("core_source"));
    assert!(w.script_vars.flags[pol as usize].contains("core_source_twice"));
}

#[test]
fn occupation_threshold_invalid_context_unknown_effect_and_unwind_leave_no_scope_capture() {
    let (mut w, state, ger, pol) = world();
    let bad = OccupationScope::State { state: usize::MAX, occupier: ger, occupied: pol };
    let before = crate::sim::world_day::checksum(&w);
    assert_eq!(occupation_threshold_trigger(&w, &script("always=yes"), bad), None);
    assert!(occupation_threshold_effect(&mut w, &script("set_country_flag=bad"), bad).is_err());
    assert_eq!(crate::sim::world_day::checksum(&w), before);
    let context = OccupationScope::Core { occupier: ger, occupied: pol };
    let error = occupation_threshold_effect(
        &mut w,
        &script("set_country_flag=prefix unknown_occupation_callback=yes set_country_flag=suffix"),
        context,
    )
    .unwrap_err();
    assert!(error.contains("unknown_occupation_callback"));
    assert!(
        w.script_vars.flags[ger as usize].contains("prefix") && w.script_vars.flags[ger as usize].contains("suffix"),
        "unsupported callbacks do not promise rollback"
    );
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _scope =
            aoww_core::script::test_runtime::bind_occupation(OccupationScope::State { state, occupier: ger, occupied: pol }, &w).unwrap();
        let _capture = EffectCapture::enter();
        record_unknown_effect("interrupted");
        panic!("test scope unwind");
    }));
    assert!(result.is_err());
    occupation_threshold_effect(&mut w, &script("set_country_flag=after_unwind"), context).unwrap();
    assert!(w.script_vars.flags[ger as usize].contains("after_unwind"));
    assert!(isolated_scope_frame(&w).is_none());
}

#[test]
fn occupation_threshold_callback_control_unknown_does_not_choose_a_branch() {
    let (mut w, _, ger, pol) = world();
    let context = OccupationScope::Core { occupier: ger, occupied: pol };
    for source in [
        "if=no",
        "if={limit=no set_country_flag=bad_branch}",
        "if={limit={unknown_threshold_gate=yes} set_country_flag=bad_branch} else={set_country_flag=bad_else}",
        "if={limit={} limit={} set_country_flag=bad_branch}",
        "ROOT=no",
        "FROMFROM > {set_country_flag=bad_origin}",
    ] {
        assert!(occupation_threshold_effect(&mut w, &script(source), context).is_err(), "{source}");
    }
    assert!(!w.script_vars.flags[ger as usize].contains("bad_branch"));
    assert!(!w.script_vars.flags[ger as usize].contains("bad_else"));
    assert!(!w.script_vars.flags[pol as usize].contains("bad_origin"));
    occupation_threshold_effect(&mut w, &script("if={limit={always=yes} set_country_flag=known_branch} else_if={limit={unknown_threshold_gate=yes} set_country_flag=bad_branch} else={set_country_flag=bad_else}"), context).unwrap();
    assert!(w.script_vars.flags[ger as usize].contains("known_branch"));
}

#[test]
fn occupation_threshold_loaded_candidates_drive_world_gates_effects_and_hysteresis() {
    let (mut w, _, ger, pol) = world();
    let laws = catalog(
        "first={type=core_compliance_modifier threshold=10 margin=2 visible={ROOT={tag=GER} FROM={tag=POL} FROMFROM={tag=POL} PREV={tag=GER}} on_enable={set_country_flag=open_later FROM={set_country_flag=origin_seen}}} second={type=core_compliance_modifier threshold=20 margin=2 enabled={has_country_flag=open_later} on_enable={set_country_flag=second_on} on_disable={set_country_flag=second_off}}",
    );
    let candidates = laws.threshold_candidates(&Kind::CoreCompliance).unwrap();
    Arc::make_mut(&mut w.st).occupation_laws = Arc::new(laws);
    let mut hooks = WorldThresholdHooks(OccupationScope::Core { occupier: ger, occupied: pol });
    let mut active = ActiveThresholds::default();
    assert_eq!(add_pass(&mut active, &candidates, 2_000_000, &mut w, &mut hooks), Ok(2));
    assert!(w.script_vars.flags[ger as usize].contains("second_on"));
    assert!(w.script_vars.flags[pol as usize].contains("origin_seen"));
    assert_eq!(remove_pass(&mut active, 1_800_001, &mut w, &mut hooks), Ok(0));
    assert_eq!(remove_pass(&mut active, 1_800_000, &mut w, &mut hooks), Ok(1));
    assert!(w.script_vars.flags[ger as usize].contains("second_off"));
    assert_eq!(active.entries()[0].id, "first");
}

#[test]
fn occupation_threshold_world_adapter_rejects_malformed_gates_callbacks_and_wrong_kind() {
    let (mut w, state, ger, pol) = world();
    let laws = catalog(
        "bad_gate={type=core_compliance_modifier threshold=10 visible=no} duplicate={type=core_compliance_modifier threshold=20 enabled={} enabled={}} bad_callback={type=core_compliance_modifier threshold=30 on_enable=no} ordinary={type=core_compliance_modifier threshold=40}",
    );
    let definitions = laws.threshold_candidates(&Kind::CoreCompliance).unwrap();
    Arc::make_mut(&mut w.st).occupation_laws = Arc::new(laws);
    let mut hooks = WorldThresholdHooks(OccupationScope::Core { occupier: ger, occupied: pol });
    assert_eq!(hooks.visible(&mut w, &definitions[0]), None);
    assert_eq!(hooks.enabled(&mut w, &definitions[1]), None);
    let mut active = ActiveThresholds::default();
    assert!(add_pass(&mut active, &definitions[2..3], 4_000_000, &mut w, &mut hooks).is_err());
    assert_eq!(active.entries()[0].id, "bad_callback", "membership committed before failed callback");
    let mut wrong_scope = WorldThresholdHooks(OccupationScope::State { state, occupier: ger, occupied: pol });
    assert_eq!(wrong_scope.visible(&mut w, &definitions[3]), None);
    let mut invalid = WorldThresholdHooks(OccupationScope::Core { occupier: ger, occupied: crate::sim::NONE });
    assert_eq!(invalid.visible(&mut w, &definitions[3]), None);
    assert_eq!(hooks.attached(&mut w, &definitions[3]), None);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native occupation definitions")]
fn original_occupation_threshold_compliance40_world_adapter_keeps_active_band() {
    let Some(dir) = crate::testkit::game_dir() else {
        return;
    };
    let (mut w, _, ger, pol) = world();
    let laws = OccupationLaws {
        resistance_compliance: crate::occupation_laws::load_resistance_compliance(&dir.join("common/resistance_compliance_modifiers")),
        ..Default::default()
    };
    let definitions = laws.threshold_candidates(&Kind::CoreCompliance).unwrap();
    Arc::make_mut(&mut w.st).occupation_laws = Arc::new(laws);
    let mut hooks = WorldThresholdHooks(OccupationScope::Core { occupier: ger, occupied: pol });
    let mut active = ActiveThresholds::default();
    assert_eq!(add_pass(&mut active, &definitions, 4_000_000, &mut w, &mut hooks), Ok(3));
    assert_eq!(remove_pass(&mut active, 3_800_001, &mut w, &mut hooks), Ok(0));
    assert_eq!(remove_pass(&mut active, 3_800_000, &mut w, &mut hooks), Ok(1));
    assert_eq!(active.entries().iter().map(|entry| entry.id.as_str()).collect::<Vec<_>>(), ["compliance_15", "compliance_25"]);
}
