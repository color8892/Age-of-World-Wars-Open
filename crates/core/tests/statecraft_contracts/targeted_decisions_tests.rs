//! Targeted decisions in the world: the adapter's FROM scopes, launch, the daily lifecycle,
//! manual mission completion, saves and a real vanilla decision.
use aoww_core::save::Bin;
use aoww_core::sim::targeted_decisions::complete_targeted_mission;
use aoww_core::sim::targeted_decisions::launch_targeted;
use aoww_core::sim::{Command, CountryId, WarMode};
use aoww_core::targeted_decision_data::TargetedDecisionData;
use aoww_core::testkit::scenarios::targeted_preview;
use aoww_core::{
    pdx::Script,
    sim::{World, targeted_decisions::TargetedMissionError},
    targeted_decision_candidates::TargetId,
    targeted_decision_runtime::{TargetedLaunchError, TargetedVerdict},
};
use std::sync::Arc;

#[path = "targeted_decision_gui_ai_tests.rs"]
mod gui_ai;

/// A synthetic world (AAA, BBB, CCC) whose targeted decisions are `src`; AAA has 500 PP.
fn world_with(src: &str) -> World {
    let data = aoww_core::testkit::grid_data(18, 6, &["AAA", "BBB", "CCC"], 2, 20);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(18, 6, 0)), &data, WarMode::None, 1.0);
    Arc::get_mut(&mut w.st).unwrap().targeted_decisions = Arc::new(TargetedDecisionData::from_str("fixture.txt", src));
    w.politics.political_power[0] = 50_000;
    w
}

fn has_flag(w: &World, c: u16, flag: &str) -> bool {
    w.script_vars.flags[c as usize].contains(flag)
}

fn write_file(w: &mut World, name: &str) -> std::path::PathBuf {
    let mut b = Bin::writer();
    b.header(&mut aoww_core::testkit::steps::save_header(w));
    aoww_core::testkit::steps::state_all(w, &mut b);
    let path = std::env::temp_dir().join(format!("aoww-targeted-{name}-{}.aoww", std::process::id()));
    aoww_core::save::write(&path, b.written().unwrap()).unwrap();
    path
}

const COUNTRY: &str = "cat = { d = { targets = { BBB CCC } target_trigger = { FROM = { has_country_flag = open } } \
    cost = 10 days_remove = 5 days_re_enable = 3 \
    complete_effect = { FROM = { set_country_flag = taken } } remove_effect = { FROM = { set_country_flag = removed } } } }";

#[test]
fn a_country_target_is_judged_and_run_with_from_the_target() {
    let mut w = world_with(COUNTRY);
    w.script_vars.flags[1].insert("open".into());
    let p = targeted_preview(&mut w, 0, "cat", "d").unwrap();
    let verdict = |t: u16| p.entries.iter().find(|e| e.target == TargetId::Country(t)).unwrap().verdict;
    assert_eq!(verdict(1), TargetedVerdict::Allowed, "BBB is open");
    assert_eq!(verdict(2), TargetedVerdict::Rejected, "CCC's FROM trigger fails");
    assert!(matches!(launch_targeted(&mut w, 0, "cat", "d", TargetId::Country(2)), Err(TargetedLaunchError::Rejected(_))));
    assert_eq!(w.politics.political_power[0], 50_000, "a refusal costs nothing");

    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(aoww_core::sim::CountryCommand::TakeTargetedDecision {
            owner: CountryId(0),
            category: "cat".into(),
            decision: "d".into(),
            target: TargetId::Country(1),
        })],
    );
    assert_eq!(w.politics.political_power[0], 49_000);
    assert!(has_flag(&w, 1, "taken"), "complete_effect ran with FROM = BBB");
    assert_eq!(w.statecraft.targeted.active[0].len(), 1);

    for _ in 0..5 {
        w.day += 1;
        aoww_core::testkit::steps::tick_targeted_decisions(&mut w);
    }
    assert!(w.statecraft.targeted.active[0].is_empty(), "removed at its end day");
    assert!(has_flag(&w, 1, "removed"), "remove_effect kept FROM = BBB");
    assert_eq!(w.statecraft.targeted.runtime[0][0].state, 2);
    assert_eq!(w.statecraft.targeted.runtime[0][0].timer, Some(3));
    assert!(launch_targeted(&mut w, 0, "cat", "d", TargetId::Country(1)).is_err(), "cooling down");
    for _ in 0..2 {
        aoww_core::testkit::steps::tick_targeted_decisions(&mut w);
    }
    assert_eq!(w.statecraft.targeted.runtime[0][0].timer, Some(1));
    assert!(launch_targeted(&mut w, 0, "cat", "d", TargetId::Country(1)).is_err(), "one cooldown day left");
    aoww_core::testkit::steps::tick_targeted_decisions(&mut w);
    assert!(launch_targeted(&mut w, 0, "cat", "d", TargetId::Country(1)).is_ok(), "a three-day cooldown ends on its third update");
}

#[test]
fn a_state_target_binds_from_to_the_state() {
    let mut w = world_with("");
    let state = (0..w.st.states.len()).find(|&i| w.state_owner[i] == 1).unwrap();
    let id = w.st.states[state].id;
    let src = format!(
        "cat = {{ s = {{ state_target = yes targets = {{ {id} }} target_trigger = {{ FROM = {{ is_owned_by = BBB }} }} \
        available = {{ NOT = {{ owns_state = FROM }} }} complete_effect = {{ FROM.owner = {{ set_country_flag = lost }} transfer_state = FROM }} }} }}"
    );
    Arc::get_mut(&mut w.st).unwrap().targeted_decisions = Arc::new(TargetedDecisionData::from_str("fixture.txt", &src));
    let p = targeted_preview(&mut w, 0, "cat", "s").unwrap();
    assert_eq!(p.entries[0].verdict, TargetedVerdict::Allowed, "{:?}", p.entries[0].issues);
    launch_targeted(&mut w, 0, "cat", "s", TargetId::State(id)).unwrap();
    assert!(has_flag(&w, 1, "lost"), "FROM.owner was BBB when the effect ran");
    assert_eq!(w.state_owner[state], 0, "transfer_state = FROM moved the state");
    assert_eq!(w.event_queue.script_from_state, usize::MAX, "FROM is unbound again");
    let p = targeted_preview(&mut w, 0, "cat", "s").unwrap();
    assert_eq!(p.entries[0].verdict, TargetedVerdict::Rejected, "now owned: neither trigger holds");
}

const MISSION: &str = "cat = { m = { targets = { BBB } days_mission_timeout = 10 selectable_mission = yes \
    available = { FROM = { has_country_flag = ready } } cancel_trigger = { FROM = { has_country_flag = gone } } \
    complete_effect = { set_country_flag = won } timeout_effect = { set_country_flag = lapsed } cancel_effect = { set_country_flag = cancelled } } }";

#[test]
fn a_targeted_mission_completes_by_hand_times_out_or_is_cancelled() {
    let mut w = world_with(MISSION);
    w.script_vars.flags[1].insert("ready".into());
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &Script::from_block(&aoww_core::pdx::parse("activate_targeted_decision = { decision = m target = BBB }").0, &Default::default()),
        0,
    );
    assert_eq!(w.statecraft.targeted.runtime[0][0].state, 0);
    assert!(!has_flag(&w, 0, "won"));
    w.script_vars.flags[1].remove("ready");
    assert_eq!(complete_targeted_mission(&mut w, 0, "cat", "m", TargetId::Country(1)), Err(TargetedMissionError::Unavailable));
    w.script_vars.flags[1].insert("ready".into());
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(aoww_core::sim::CountryCommand::CompleteTargetedMission {
            owner: CountryId(0),
            category: "cat".into(),
            decision: "m".into(),
            target: TargetId::Country(1),
        })],
    );
    assert!(has_flag(&w, 0, "won"));
    assert_eq!((w.statecraft.targeted.runtime[0][0].state, w.statecraft.targeted.runtime[0][0].timer), (1, Some(1)));
    assert_eq!(complete_targeted_mission(&mut w, 0, "cat", "m", TargetId::Country(1)), Err(TargetedMissionError::NotActive));
    aoww_core::testkit::steps::tick_targeted_decisions(&mut w); // selected mission naturally ends without remove_effect
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &Script::from_block(&aoww_core::pdx::parse("activate_targeted_decision = { decision = m target = BBB }").0, &Default::default()),
        0,
    );
    for _ in 0..9 {
        aoww_core::testkit::steps::tick_targeted_decisions(&mut w);
    }
    assert_eq!(
        (w.statecraft.targeted.runtime[0][0].state, w.statecraft.targeted.runtime[0][0].timer),
        (0, Some(1)),
        "one day of the ten-day timeout left: still selectable"
    );
    aoww_core::testkit::steps::tick_targeted_decisions(&mut w);
    assert!(has_flag(&w, 0, "lapsed"));
    assert_eq!(w.statecraft.targeted.runtime[0][0].state, 1, "a good mission that times out becomes active");
    for _ in 0..13 {
        aoww_core::testkit::steps::tick_targeted_decisions(&mut w);
    }
    assert_eq!(w.statecraft.targeted.runtime[0][0].state, 2);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &Script::from_block(&aoww_core::pdx::parse("activate_targeted_decision = { decision = m target = BBB }").0, &Default::default()),
        0,
    );
    w.script_vars.flags[1].insert("gone".into());
    assert_eq!(complete_targeted_mission(&mut w, 0, "cat", "m", TargetId::Country(1)), Err(TargetedMissionError::Cancelled));
    aoww_core::testkit::steps::tick_targeted_decisions(&mut w);
    assert!(has_flag(&w, 0, "cancelled"));
    assert_eq!(w.statecraft.targeted.runtime[0][0].state, 2);
}

#[test]
fn fire_only_once_is_kept_per_target() {
    let mut w = world_with("cat = { o = { targets = { BBB CCC } fire_only_once = yes } }");
    launch_targeted(&mut w, 0, "cat", "o", TargetId::Country(1)).unwrap();
    assert!(launch_targeted(&mut w, 0, "cat", "o", TargetId::Country(1)).is_err());
    assert!(launch_targeted(&mut w, 0, "cat", "o", TargetId::Country(2)).is_ok(), "another target is another instance");
    assert_eq!(w.statecraft.targeted.taken[0].len(), 2);
}

#[test]
fn a_save_naming_an_unknown_decision_or_target_is_refused() {
    for case in 0..3 {
        let mut w = world_with(COUNTRY);
        w.script_vars.flags[1].insert("open".into());
        launch_targeted(&mut w, 0, "cat", "d", TargetId::Country(1)).unwrap();
        match case {
            0 => w.statecraft.targeted.runtime[0][0].decision_id = "unknown".into(),
            1 => w.statecraft.targeted.runtime[0][0].target = TargetId::State(999_999),
            _ => {
                let twin = w.statecraft.targeted.runtime[0][0].clone();
                w.statecraft.targeted.runtime[0].push(twin);
            }
        }
        let path = aoww_core::testkit::TempSave::new("invalid-targeted-book");
        assert!(aoww_core::sim::save_state::save_to(&w, &path).is_err(), "invalid authoritative producer case {case}");
        if path.exists() {}
    }
}

/// Austria hands Bosnia to its Croatian puppet: the real decision, its cost, its five-day
/// timer and its removal effect that moves states 804 and 104 to FROM.
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn austria_hands_bosnia_to_croatia_in_the_real_world() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    let (aus, cro) = (data.tag("AUS").unwrap(), data.tag("CRO").unwrap());
    let (cat, dec) = ("AUS_subjugating_the_lands_of_old_category", "AUS_hand_bosnia_to_our_cro_puppet");
    let record = w.st.targeted_decisions.find_record(cat, dec).cloned().expect("loaded from AUS.txt");
    assert!(record.fire_only_once);
    let p = targeted_preview(&mut w, aus, cat, dec).unwrap();
    assert_eq!(p.pool.candidates.iter().copied().collect::<Vec<_>>(), [TargetId::Country(cro)]);
    // The decision needs a Croatian puppet that exists: refused in 1936.
    assert_ne!(p.entries[0].verdict, TargetedVerdict::Allowed);
    assert!(launch_targeted(&mut w, aus, cat, dec, TargetId::Country(cro)).is_err());
}
