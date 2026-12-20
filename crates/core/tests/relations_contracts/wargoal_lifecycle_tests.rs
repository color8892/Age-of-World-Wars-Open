//! Bounded World-level war-goal lifecycle, atomic load and independent v170 layout witnesses.
//! Prepared in scratch for root to install as a `src/sim` test submodule.
use aoww_core::sim::World;
use aoww_core::sim::{Command, CountryId, WarMode, diplo};
use aoww_core::testkit::steps::consume_wargoal_target;
use aoww_core::testkit::steps::expire_wargoals;
use aoww_core::testkit::steps::grant_wargoal;
use aoww_core::testkit::steps::remove_wargoal_kind;
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

#[test]
fn wargoal_world_overflow_rejects_before_expiring_any_existing_right() {
    let mut w = fixture();
    grant_wargoal(&mut w, CountryId(0), 1, Some("take_state")).unwrap();
    w.day = u32::MAX - 59;
    let before = aoww_core::testkit::world_bytes(&w);
    let checksum = aoww_core::sim::world_day::checksum(&w);
    assert!(grant_wargoal(&mut w, CountryId(0), 2, Some("take_state")).is_err());
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum);
    assert!(w.statecraft.war_goals.wargoals[0].contains(&1), "failed grant did not perform expiry cleanup");
    grant_wargoal(&mut w, CountryId(0), 2, Some("unrecognised_type")).unwrap();
    assert_eq!(entry(&w, 0, 2, "unrecognised_type"), None);
}

fn fixture() -> World {
    let data = aoww_core::testkit::grid_data(18, 3, &["AAA", "BBB", "CCC"], 0, 0);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(18, 3, 0)), &data, WarMode::None, 1.0);
    Arc::make_mut(&mut w.st).wargoal_types = Arc::new(vec![
        aoww_core::game_data::WargoalType { id: "take_state".into(), expire_days: Some(60) },
        aoww_core::game_data::WargoalType { id: "take_state_focus".into(), expire_days: Some(730) },
        aoww_core::game_data::WargoalType { id: "annex_everything".into(), expire_days: None },
    ]);
    w.alive.fill(true);
    w.focus.manual.fill(true);
    w.production.build_manual.fill(true);
    w.production.production_manual.fill(true);
    w.training_state.recruit_manual.fill(true);
    w.session.human_country = Some(0);
    w
}

use aoww_core::testkit::encode_world_with_header as encode;
use aoww_core::testkit::steps::finish_justifications;

fn load(w: &mut World, bytes: &[u8]) -> Result<(), String> {
    static SERIAL: AtomicU64 = AtomicU64::new(0);
    let path =
        std::env::temp_dir().join(format!("aoww-wargoal-v170-{}-{}.aoww", std::process::id(), SERIAL.fetch_add(1, Ordering::Relaxed)));
    aoww_core::save::write(&path, bytes.to_vec()).unwrap();
    let result = aoww_core::sim::save_state::load_from(w, &path);
    std::fs::remove_file(&path).unwrap();
    result.map_err(String::from)
}

fn entry(w: &World, owner: usize, target: u16, kind: &str) -> Option<u32> {
    w.statecraft.war_goals.wargoal_book.rows[owner]
        .iter()
        .find(|e| e.target == target && e.kind == kind)
        .expect("registered typed goal")
        .expire_day
}

fn run(w: &mut World, text: &str) {
    let s = aoww_core::pdx::Script::from_block(&aoww_core::pdx::parse(text).0, &Default::default());
    aoww_core::script::effect_dispatch::run_effects(w, &s, 0);
}

fn expiry_hook_fixture(effect: &str) -> World {
    static SERIAL: AtomicU64 = AtomicU64::new(0);
    let root = std::env::temp_dir().join(format!("aoww-expiry-hook-{}-{}", std::process::id(), SERIAL.fetch_add(1, Ordering::Relaxed)));
    let dir = root.join("common/on_actions");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("expiry.txt");
    std::fs::write(&file, format!("on_actions = {{ on_wargoal_expire = {{ effect = {{ {effect} }} }} }}")).unwrap();
    let hooks = aoww_core::on_actions::load(&root);
    assert_eq!(hooks.get("on_wargoal_expire").unwrap().effects.len(), 1);
    std::fs::remove_file(file).unwrap();
    std::fs::remove_dir(&dir).unwrap();
    std::fs::remove_dir(root.join("common")).unwrap();
    std::fs::remove_dir(root).unwrap();
    let mut w = fixture();
    Arc::make_mut(&mut w.st).on_actions = Arc::new(hooks);
    w
}

const EXPIRY_SCOPE_EFFECT: &str = r#"
    add_to_variable = { expiry_count = 1 }
    set_variable = { expiry_root = ROOT }
    set_variable = { expiry_from = FROM }
    set_variable = { expiry_prev = PREV }
    ROOT = { set_country_flag = expiry_root_flag }
    FROM = { set_country_flag = expiry_from_flag }
    PREV = {
        set_country_flag = expiry_recipient_flag
        set_variable = { nested_root = ROOT }
        set_variable = { nested_from = FROM }
        set_variable = { nested_prev = PREV }
    }
    if = {
        limit = {
            ROOT = { tag = AAA }
            FROM = { tag = AAA }
            PREV = { tag = BBB }
        }
        set_country_flag = expiry_scope_limit_passed
    }
"#;

#[test]
fn wargoal_expiry_loaded_hook_binds_actor_root_from_and_recipient_prev() {
    let mut w = expiry_hook_fixture(EXPIRY_SCOPE_EFFECT);
    aoww_core::sim::wargoals::grant_wargoal_with_duration(&mut w, CountryId(0), 1, Some("take_state"), 1).unwrap();
    w.day = 1;
    assert_eq!(expire_wargoals(&mut w), vec![(0, 1, "take_state".into())]);
    let actor = &w.script_vars.country_vars[0];
    assert_eq!((actor["expiry_root"], actor["expiry_from"], actor["expiry_prev"]), (0.0, 0.0, 1.0));
    assert_eq!(actor["expiry_count"], 1.0);
    assert!(w.script_vars.flags[0].contains("expiry_root_flag") && w.script_vars.flags[0].contains("expiry_from_flag"));
    assert!(w.script_vars.flags[0].contains("expiry_scope_limit_passed"));
    assert!(w.script_vars.flags[1].contains("expiry_recipient_flag"));
    assert_eq!(
        (
            w.script_vars.country_vars[1]["nested_root"],
            w.script_vars.country_vars[1]["nested_from"],
            w.script_vars.country_vars[1]["nested_prev"]
        ),
        (0.0, 0.0, 0.0)
    );
    assert!(!w.script_vars.flags[0].contains("expiry_recipient_flag"));
    assert!(
        !w.script_vars.flags[2].contains("expiry_root_flag")
            && !w.script_vars.flags[2].contains("expiry_from_flag")
            && !w.script_vars.flags[2].contains("expiry_recipient_flag")
    );
}

#[test]
fn wargoal_expiry_hooks_once_per_typed_receipt_keep_other_rights() {
    let mut w = expiry_hook_fixture("add_to_variable = { expiry_count = 1 }");
    aoww_core::sim::wargoals::grant_wargoal_with_duration(&mut w, CountryId(0), 1, Some("take_state"), 1).unwrap();
    aoww_core::sim::wargoals::grant_wargoal_with_duration(&mut w, CountryId(0), 1, Some("take_state_focus"), 2).unwrap();
    aoww_core::sim::wargoals::grant_wargoal_with_duration(&mut w, CountryId(0), 1, Some("annex_everything"), 0).unwrap();
    aoww_core::sim::wargoals::grant_wargoal_with_duration(&mut w, CountryId(0), 1, None, 0).unwrap();
    aoww_core::sim::wargoals::grant_wargoal_with_duration(&mut w, CountryId(0), 2, Some("take_state"), 1).unwrap();
    assert!(remove_wargoal_kind(&mut w, CountryId(0), 2, Some("take_state")));
    aoww_core::sim::wargoals::grant_wargoal_with_duration(&mut w, CountryId(2), 1, Some("take_state"), 1).unwrap();
    assert!(consume_wargoal_target(&mut w, CountryId(2), 1));
    assert!(expire_wargoals(&mut w).is_empty());
    assert!(!w.script_vars.country_vars[0].contains_key("expiry_count"));
    w.day = 1;
    assert_eq!(expire_wargoals(&mut w), vec![(0, 1, "take_state".into())]);
    assert_eq!(w.script_vars.country_vars[0]["expiry_count"], 1.0);
    assert!(aoww_core::sim::wargoals::has_usable_wargoal(&w, CountryId(0), 1));
    w.day = 2;
    assert_eq!(expire_wargoals(&mut w), vec![(0, 1, "take_state_focus".into())]);
    assert_eq!(w.script_vars.country_vars[0]["expiry_count"], 2.0);
    assert!(aoww_core::sim::wargoals::has_usable_wargoal(&w, CountryId(0), 1));
    assert!(!w.script_vars.country_vars[2].contains_key("expiry_count"));
    let before = aoww_core::testkit::world_bytes(&w);
    let checksum = aoww_core::sim::world_day::checksum(&w);
    assert!(expire_wargoals(&mut w).is_empty());
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum);
}

#[test]
fn wargoal_expiry_hook_public_save_replay_runs_once() {
    let mut uninterrupted = expiry_hook_fixture(EXPIRY_SCOPE_EFFECT);
    aoww_core::sim::wargoals::grant_wargoal_with_duration(&mut uninterrupted, CountryId(0), 1, Some("take_state"), 2).unwrap();
    uninterrupted.day = 1;
    let mut resumed = expiry_hook_fixture(EXPIRY_SCOPE_EFFECT);
    load(&mut resumed, &encode(&uninterrupted).unwrap()).unwrap();
    uninterrupted.day = 2;
    resumed.day = 2;
    assert_eq!(expire_wargoals(&mut uninterrupted), expire_wargoals(&mut resumed));
    assert_eq!(resumed.script_vars.country_vars[0]["expiry_count"], 1.0);
    assert_eq!(resumed.script_vars.country_vars[0]["expiry_prev"], 1.0);
    assert_eq!(aoww_core::sim::world_day::checksum(&resumed), aoww_core::sim::world_day::checksum(&uninterrupted));
    let after = aoww_core::testkit::world_bytes(&uninterrupted);
    assert_eq!(aoww_core::testkit::world_bytes(&resumed), after);
    let mut loaded_after = expiry_hook_fixture(EXPIRY_SCOPE_EFFECT);
    load(&mut loaded_after, &encode(&uninterrupted).unwrap()).unwrap();
    assert!(expire_wargoals(&mut loaded_after).is_empty());
    assert_eq!(loaded_after.script_vars.country_vars[0]["expiry_count"], 1.0);
    assert_eq!(aoww_core::testkit::world_bytes(&loaded_after), after);
}

#[test]
fn wargoal_expiry_reentrant_grant_restores_caller_scope_without_replay() {
    let mut w = expiry_hook_fixture(&format!(
        r#"{EXPIRY_SCOPE_EFFECT}
        create_wargoal = {{ type = annex_everything target = CCC expire = 0 }}
        set_variable = {{ after_nested_prev = PREV }}
    "#
    ));
    aoww_core::sim::wargoals::grant_wargoal_with_duration(&mut w, CountryId(0), 1, Some("take_state"), 1).unwrap();
    w.day = 1;
    w.event_queue.script_from = 2;
    let old_state = w.event_queue.script_from_state;
    let script = aoww_core::pdx::Script::from_block(
        &aoww_core::pdx::parse(
            r#"
        AAA = {
            create_wargoal = { type = take_state target = CCC expire = 2 }
            set_variable = { caller_root = ROOT }
            set_variable = { caller_from = FROM }
            set_variable = { caller_prev = PREV }
        }
    "#,
        )
        .0,
        &Default::default(),
    );
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script, 2);
    let actor = &w.script_vars.country_vars[0];
    assert_eq!((actor["expiry_root"], actor["expiry_from"], actor["expiry_prev"]), (0.0, 0.0, 1.0));
    assert_eq!(actor["after_nested_prev"], 1.0);
    assert_eq!((actor["caller_root"], actor["caller_from"], actor["caller_prev"]), (2.0, 2.0, 2.0));
    assert_eq!(actor["expiry_count"], 1.0);
    assert_eq!((w.event_queue.script_from, w.event_queue.script_from_state), (2, old_state));
    assert!(aoww_core::sim::wargoals::has_usable_wargoal(&w, CountryId(0), 2));
    assert!(expire_wargoals(&mut w).is_empty());
    run(&mut w, "set_variable = { independent_prev = PREV }");
    assert_eq!(w.script_vars.country_vars[0]["independent_prev"], 0.0);
    assert_eq!(w.script_vars.country_vars[0]["expiry_count"], 1.0);
}

#[test]
fn wargoal_generator_scripts_preserve_literal_scalar_and_first_registered_targets() {
    let mut w = fixture();
    run(&mut w, "create_wargoal = { type = take_state_focus target = BBB generator = { 3 1 3 } expire = 3 }");
    assert_eq!(w.statecraft.war_goals.wargoal_book.rows[0][0].generator, Some(vec![1, 3]));
    run(&mut w, "create_wargoal = { type = take_state_focus target = BBB generator = 2 expire = 10 }");
    assert_eq!(w.statecraft.war_goals.wargoal_book.rows[0][0].generator, Some(vec![1, 3]));
    assert_eq!(w.statecraft.war_goals.wargoal_book.rows[0][0].expire_day, Some(3));
    run(&mut w, "create_wargoal = { type = take_state_focus target = CCC generator = 2 }");
    assert_eq!(w.statecraft.war_goals.wargoal_book.rows[0][1].generator, Some(vec![2]));
    w.day = 3;
    assert_eq!(expire_wargoals(&mut w), vec![(0, 1, "take_state_focus".into())]);
    run(&mut w, "create_wargoal = { type = take_state_focus target = BBB generator = 2 }");
    assert_eq!(w.statecraft.war_goals.wargoal_book.rows[0][0].generator, Some(vec![2]));
    run(&mut w, "remove_wargoal = { type = take_state_focus target = BBB }");
    assert!(w.statecraft.war_goals.wargoal_book.rows[0].iter().all(|e| e.target != 1));
}

#[test]
fn wargoal_generator_named_arrays_follow_their_actual_owner_and_freeze_values() {
    let mut w = fixture();
    w.script_vars.country_arrays[0].insert("goal_states".into(), vec!["2".into()]);
    w.script_vars.country_arrays[1].insert("goal_states".into(), vec!["3".into(), "1".into()]);
    run(&mut w, "BBB = { AAA = { create_wargoal = { type = take_state_focus target = PREV generator = PREV.goal_states } } }");
    assert_eq!(
        w.statecraft.war_goals.wargoal_book.rows[0][0].generator,
        Some(vec![1, 3]),
        "PREV array is not the grant owner's same-named array"
    );
    run(
        &mut w,
        "BBB = { AAA = { CCC = { create_wargoal = { type = take_state_focus target = BBB generator = PREV.PREV.goal_states } } } }",
    );
    assert_eq!(w.statecraft.war_goals.wargoal_book.rows[2][0].generator, Some(vec![1, 3]));
    w.script_vars.country_arrays[1].get_mut("goal_states").unwrap().clear();
    assert_eq!(
        w.statecraft.war_goals.wargoal_book.rows[0][0].generator,
        Some(vec![1, 3]),
        "later array edits cannot change the acquired targets"
    );
    run(&mut w, "create_wargoal = { type = take_state_focus target = CCC generator = goal_states }");
    assert_eq!(w.statecraft.war_goals.wargoal_book.rows[0][1].generator, Some(vec![2]));
}

#[test]
fn country_ai_respects_control_and_configured_law_cost() {
    let mut w = fixture();
    w.session.human_country = Some(0);
    w.alive[2] = false;
    w.statecraft.world_tension.tension = 300;
    w.politics.political_power.fill(12345);
    w.pools.manpower.fill(0);
    w.pools.conscription_law.fill(aoww_core::sim::ConscriptionLaw::VolunteerOnly);
    w.politics.war_support.fill(900);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).conscription_upgrade_cost_pp = 12345;
    aoww_core::testkit::steps::try_country_ai(&mut w).unwrap();
    assert_eq!(&w.politics.political_power[..3], &[12345, 0, 12345]);
    assert_eq!(w.pools.conscription_law[1], aoww_core::sim::ConscriptionLaw::LimitedConscription);
}

#[test]
fn wargoal_generator_scoped_temp_arrays_resolve_previous_owner_and_expire() {
    let mut w = fixture();
    w.script_vars.country_arrays[1].insert("locations".into(), vec!["3".into()]);
    run(
        &mut w,
        "
        add_to_temp_array = { array = locations value = 3 }
        add_to_temp_array = { array = CCC.locations value = 2 }
        BBB = { 1 = { add_to_temp_array = { array = PREV.locations value = THIS } }
                ROOT = { create_wargoal = { type = take_state_focus target = PREV generator = PREV.locations } } }
        create_wargoal = { type = take_state_focus target = CCC generator = CCC.locations }
    ",
    );
    let rows = &w.statecraft.war_goals.wargoal_book.rows[0];
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].generator, Some(vec![1]));
    assert_eq!(rows[1].generator, Some(vec![2]));
    assert_eq!(w.script_vars.country_arrays[1]["locations"], ["3"]);
    run(&mut w, "CCC = { create_wargoal = { type = take_state_focus target = BBB generator = BBB.locations } }");
    assert_eq!(w.statecraft.war_goals.wargoal_book.rows[2][0].generator, Some(vec![3]));
    let path = aoww_core::testkit::TempSave::new("scoped-array");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = fixture();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(loaded.statecraft.war_goals.wargoal_book.rows[0][0].generator, Some(vec![1]));
}

#[test]
fn wargoal_generator_empty_unspecified_and_unresolved_do_not_alias() {
    let mut omitted = fixture();
    omitted.script_vars.country_arrays[0].insert("empty_targets".into(), Vec::new());
    let mut empty = omitted.clone();
    run(&mut omitted, "create_wargoal = { type = take_state_focus target = BBB }");
    run(&mut empty, "create_wargoal = { type = take_state_focus target = BBB generator = empty_targets }");
    assert_eq!(omitted.statecraft.war_goals.wargoal_book.rows[0][0].generator, None);
    assert_eq!(empty.statecraft.war_goals.wargoal_book.rows[0][0].generator, Some(Vec::new()));
    assert_ne!(aoww_core::sim::world_day::checksum(&omitted), aoww_core::sim::world_day::checksum(&empty));
    run(&mut empty, "create_wargoal = { type = take_state_focus target = CCC generator = {} }");
    assert_eq!(empty.statecraft.war_goals.wargoal_book.rows[0][1].generator, Some(Vec::new()));
    // Test the effect itself: bad generator input must not expire an unrelated
    // due goal or grant a broad fallback right on a different target.
    let mut w = fixture();
    grant_wargoal(&mut w, CountryId(0), 1, Some("take_state")).unwrap();
    w.day = 60;
    w.script_vars.country_arrays[0].insert("bad_targets".into(), vec!["1".into(), "missing".into()]);
    w.script_vars.country_arrays[0].insert("4294967295".into(), vec!["1".into()]);
    for generator in [
        "unknown_targets",
        "THIS",
        "bad_targets",
        "999999",
        "4294967295",
        "{ 1 missing }",
        "{ 0 }",
        "{ 1 = 2 }",
        "{ { 1 } }",
        "{ 1 } generator = { 2 }",
    ] {
        let before = aoww_core::testkit::world_bytes(&w);
        run(&mut w, &format!("create_wargoal = {{ type = take_state_focus target = CCC generator = {generator} }}"));
        assert_eq!(aoww_core::testkit::world_bytes(&w), before, "bad generator {generator} changed the world");
    }
}

#[test]
fn wargoal_world_legacy_permanent_right_survives_later_typed_expiry() {
    let mut w = fixture();
    // This is precisely the v169 representation: no type or acquisition day.
    w.statecraft.war_goals.wargoals[0].push(1);
    assert!(w.statecraft.war_goals.wargoal_book.rows[0].is_empty() && w.statecraft.war_goals.wargoal_book.untyped[0].is_empty());
    w.day = 100;
    grant_wargoal(&mut w, CountryId(0), 1, Some("take_state")).unwrap();
    assert!(w.statecraft.war_goals.wargoal_book.untyped[0].contains(&1), "preserve the pre-existing unknown permanent right");
    assert_eq!(entry(&w, 0, 1, "take_state"), Some(160));
    w.day = 160;
    assert_eq!(expire_wargoals(&mut w), vec![(0, 1, "take_state".into())]);
    assert!(w.statecraft.war_goals.wargoal_book.rows[0].is_empty());
    assert!(w.statecraft.war_goals.wargoals[0].contains(&1) && aoww_core::sim::wargoals::has_usable_wargoal(&w, CountryId(0), 1));
    assert!(expire_wargoals(&mut w).is_empty(), "a second scan cannot expire the same registration again");
    consume_wargoal_target(&mut w, CountryId(0), 1);
    assert!(!aoww_core::sim::wargoals::has_usable_wargoal(&w, CountryId(0), 1));
    assert!(!w.statecraft.war_goals.wargoal_book.untyped[0].contains(&1));
}

#[test]
fn wargoal_world_mixed_kinds_typed_remove_and_untyped_grant_preserve_other_rights() {
    let mut w = fixture();
    w.day = 10;
    grant_wargoal(&mut w, CountryId(0), 1, Some("take_state")).unwrap();
    grant_wargoal(&mut w, CountryId(0), 1, Some("take_state_focus")).unwrap();
    assert!(!w.statecraft.war_goals.wargoal_book.untyped[0].contains(&1), "a second known kind must not manufacture a permanent right");
    assert!(remove_wargoal_kind(&mut w, CountryId(0), 1, Some("take_state")));
    assert_eq!(entry(&w, 0, 1, "take_state_focus"), Some(740));
    assert!(aoww_core::sim::wargoals::has_usable_wargoal(&w, CountryId(0), 1));
    aoww_core::assert_world_unchanged!(w, {
        assert!(!remove_wargoal_kind(&mut w, CountryId(0), 1, Some("take_state")));
    });
    grant_wargoal(&mut w, CountryId(0), 1, None).unwrap();
    assert!(w.statecraft.war_goals.wargoal_book.untyped[0].contains(&1));
    assert!(remove_wargoal_kind(&mut w, CountryId(0), 1, Some("take_state_focus")));
    assert!(aoww_core::sim::wargoals::has_usable_wargoal(&w, CountryId(0), 1), "typed cancellation leaves the explicit untyped grant");
    assert!(remove_wargoal_kind(&mut w, CountryId(0), 1, None));
    assert!(!aoww_core::sim::wargoals::has_usable_wargoal(&w, CountryId(0), 1));
    assert!(w.statecraft.war_goals.wargoal_book.rows[0].is_empty() && w.statecraft.war_goals.wargoal_book.untyped[0].is_empty());
}

#[test]
fn wargoal_world_boundary_reacquisition_starts_a_new_term_without_extending_live_duplicate() {
    let mut w = fixture();
    grant_wargoal(&mut w, CountryId(0), 1, Some("take_state")).unwrap();
    w.day = 59;
    grant_wargoal(&mut w, CountryId(0), 1, Some("take_state")).unwrap();
    assert_eq!(entry(&w, 0, 1, "take_state"), Some(60));
    assert!(aoww_core::sim::wargoals::has_usable_wargoal(&w, CountryId(0), 1));
    w.day = 60;
    assert!(!aoww_core::sim::wargoals::has_usable_wargoal(&w, CountryId(0), 1));
    // Do not pre-scan: grant must distinguish an expired known registration
    // from a legacy target even though both still exist in the bare target set.
    grant_wargoal(&mut w, CountryId(0), 1, Some("take_state")).unwrap();
    assert_eq!(entry(&w, 0, 1, "take_state"), Some(120));
    assert_eq!(w.statecraft.war_goals.wargoal_book.rows[0].len(), 1);
    assert!(!w.statecraft.war_goals.wargoal_book.untyped[0].contains(&1));
    assert!(aoww_core::sim::wargoals::has_usable_wargoal(&w, CountryId(0), 1));
    assert!(expire_wargoals(&mut w).is_empty());
    w.day = 120;
    assert_eq!(expire_wargoals(&mut w), vec![(0, 1, "take_state".into())]);
    assert!(!aoww_core::sim::wargoals::has_usable_wargoal(&w, CountryId(0), 1));
}

#[test]
fn wargoal_world_expired_queries_and_player_declaration_are_read_only_without_a_scan() {
    let mut w = fixture();
    grant_wargoal(&mut w, CountryId(0), 1, Some("take_state")).unwrap();
    w.day = 60;
    assert!(w.statecraft.war_goals.wargoals[0].contains(&1), "exercise the pure gate before cleanup");
    let before = aoww_core::testkit::world_bytes(&w);
    let checksum = aoww_core::sim::world_day::checksum(&w);
    assert!(!aoww_core::sim::wargoals::has_usable_wargoal(&w, CountryId(0), 1));
    assert_eq!(aoww_core::country_ai::diplomacy_war::diplo_status(&w, CountryId(0), 1) & (diplo::WARGOAL | diplo::CAN_DECLARE), 0);
    let has_goal = aoww_core::pdx::Script::from_block(&aoww_core::pdx::parse("has_wargoal_against = BBB").0, &Default::default());
    assert_eq!(aoww_core::script::conditions::trigger(&w, &has_goal, 0), Some(false));
    // Exercise the player command router directly, without apply_commands'
    // unrelated reconciliation of routes, fuel and faction state.
    aoww_core::testkit::diplomacy::apply(
        &mut w,
        &Command::Diplomacy(aoww_core::sim::DiplomacyCommand::DeclareWar { owner: CountryId(0), target: 1 }),
    );
    assert!(!w.wars.at_war(0, 1));
    assert_eq!(aoww_core::testkit::world_bytes(&w), before, "rejected declaration cannot consume or clean state");
    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum);
}

#[test]
fn wargoal_world_one_day_advance_publishes_expiry_before_the_next_player_command() {
    let mut w = fixture();
    grant_wargoal(&mut w, CountryId(0), 1, Some("take_state")).unwrap();
    w.day = 59;
    assert!(aoww_core::sim::wargoals::has_usable_wargoal(&w, CountryId(0), 1));
    aoww_core::sim::world_day::try_step_day(&mut w).unwrap();
    assert_eq!(w.day, 60);
    assert!(!w.wars.at_war(0, 1), "the fixture keeps the player out of AI declaration");
    assert!(!w.statecraft.war_goals.wargoals[0].contains(&1), "day-end cleanup must precede the published new-day state");
    assert!(w.statecraft.war_goals.wargoal_book.rows[0].is_empty());
    let before = aoww_core::testkit::world_bytes(&w);
    assert!(!aoww_core::sim::wargoals::has_usable_wargoal(&w, CountryId(0), 1));
    assert_eq!(aoww_core::country_ai::diplomacy_war::diplo_status(&w, CountryId(0), 1) & diplo::CAN_DECLARE, 0);
    aoww_core::testkit::diplomacy::apply(
        &mut w,
        &Command::Diplomacy(aoww_core::sim::DiplomacyCommand::DeclareWar { owner: CountryId(0), target: 1 }),
    );
    assert!(!w.wars.at_war(0, 1));
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
}

#[test]
fn wargoal_world_script_writers_and_typed_remover_use_the_same_book() {
    let mut w = fixture();
    run(&mut w, "create_wargoal = { type = take_state target = BBB expire = 60 }");
    run(&mut w, "create_wargoal = { type = take_state_focus target = BBB expire = 730 }");
    assert_eq!(w.statecraft.war_goals.wargoal_book.rows[0].len(), 2);
    assert!(!w.statecraft.war_goals.wargoal_book.untyped[0].contains(&1));
    run(&mut w, "remove_wargoal = { type = take_state target = BBB }");
    assert_eq!(entry(&w, 0, 1, "take_state_focus"), Some(730));
    run(&mut w, "create_wargoal = { target = BBB }");
    run(&mut w, "remove_wargoal = { type = take_state_focus target = BBB }");
    assert!(aoww_core::sim::wargoals::has_usable_wargoal(&w, CountryId(0), 1));
    run(&mut w, "remove_wargoal = { target = BBB }");
    assert!(!aoww_core::sim::wargoals::has_usable_wargoal(&w, CountryId(0), 1));
    w.statecraft.war_goals.justifying[0] = Some((2, w.day));
    finish_justifications(&mut w);
    assert_eq!(entry(&w, 0, 2, "take_state"), Some(60));
    assert!(w.statecraft.war_goals.justifying[0].is_none());
}
