//! Checked native truce durations through requests, effects and saved play.
use aoww_core::diplomacy::DiplomaticRequest;
use aoww_core::diplomacy::RequestKind;
use aoww_core::save::Bin;
use aoww_core::sim::CountryId;
use aoww_core::sim::World;
use aoww_core::testkit::steps::expire_wargoals;
use aoww_core::testkit::steps::respond_diplomatic_request;
use aoww_core::testkit::steps::send_diplomatic_request;
use std::sync::Arc;
/// Truce rows without their start day.
fn ends(w: &World) -> Vec<(u16, u16, u32)> {
    w.diplomacy.truces.iter().map(|r| (r.0, r.1, r.2)).collect()
}

fn world() -> World {
    let data = aoww_core::testkit::grid_data(18, 3, &["AAA", "BBB", "CCC"], 0, 0);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(18, 3, 0)), &data, WarMode::None, 1.0);
    w.alive.fill(true);
    w.focus.manual.fill(true);
    w.production.build_manual.fill(true);
    w.production.production_manual.fill(true);
    w.training_state.recruit_manual.fill(true);
    w.session.human_country = Some(1);
    w
}
use aoww_core::sim::WarMode;
use aoww_core::testkit::scenarios::declare_war_with_generator;
use aoww_core::testkit::steps::player_declare;
use aoww_core::testkit::strict_script as script;
fn rules(days: i32) -> Arc<aoww_core::defines::Defines> {
    static SERIAL: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let path = std::env::temp_dir().join(format!(
        "aoww-truce-clock-{}-{}",
        std::process::id(),
        SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&path).unwrap();
    let file = path.join("00_truce.lua");
    std::fs::write(&file, format!("NDefines.NDiplomacy.BASE_TRUCE_PERIOD = {days}\n")).unwrap();
    let loaded = aoww_core::defines::load(&path).unwrap();
    std::fs::remove_file(file).unwrap();
    std::fs::remove_dir(path).unwrap();
    assert_eq!(loaded.truce_period_days, days);
    Arc::new(loaded)
}
fn roundtrip(w: &World) -> World {
    let mut b = Bin::writer();
    b.header(&mut aoww_core::testkit::steps::save_header(w));
    aoww_core::testkit::steps::state_all(&mut w.clone(), &mut b);
    let mut result = w.clone();
    aoww_core::testkit::decode_world(&mut result, b.written().unwrap()).unwrap();
    result
}

#[test]
fn accepted_white_peace_uses_loaded_base_duration_and_cannot_replay_a_response() {
    let mut w = world();
    Arc::make_mut(&mut w.st).defines = rules(37);
    w.day = 10;
    w.wars.declare(0, 1);
    w.wars.declare(0, 2);
    send_diplomatic_request(&mut w, 0, 1, RequestKind::WhitePeace);
    assert_eq!(w.diplomacy.pending_diplomacy.len(), 1);
    respond_diplomatic_request(&mut w, 1, 0, RequestKind::WhitePeace, true);
    assert!(!w.wars.at_war(0, 1));
    assert!(w.wars.at_war(0, 2));
    assert_eq!(ends(&w), vec![(0, 1, 47)]);
    assert!(w.diplomacy.pending_diplomacy.is_empty());
    assert_eq!(w.diplomacy.diplomacy_outcomes.len(), 1);
    assert!(w.diplomacy.diplomacy_outcomes[0].accepted);
    let checksum = aoww_core::sim::world_day::checksum(&w);
    respond_diplomatic_request(&mut w, 1, 0, RequestKind::WhitePeace, true);
    assert!(!aoww_core::testkit::diplomacy::make_white_peace(&mut w, 0, 1).unwrap());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum);
}

#[test]
fn rejected_white_peace_leaves_war_and_truce_intact() {
    let mut w = world();
    w.wars.declare(0, 1);
    send_diplomatic_request(&mut w, 0, 1, RequestKind::WhitePeace);
    respond_diplomatic_request(&mut w, 1, 0, RequestKind::WhitePeace, false);
    assert!(w.wars.at_war(0, 1));
    assert!(w.diplomacy.truces.is_empty());
    assert!(w.diplomacy.pending_diplomacy.is_empty());
    assert_eq!(w.diplomacy.diplomacy_outcomes.len(), 1);
    assert!(!w.diplomacy.diplomacy_outcomes[0].accepted);
}

#[test]
fn white_peace_block_accepts_localization_message_and_dynamic_target_scopes() {
    let mut w = world();
    Arc::make_mut(&mut w.st).defines = rules(23);
    w.day = 5;
    w.wars.declare(0, 1);
    w.event_queue.script_from = 1;
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("white_peace = { tag = FROM message = FIN_agree_peace }"), 0);
    assert!(!w.wars.at_war(0, 1));
    assert_eq!(ends(&w), vec![(0, 1, 28)]);
    assert_eq!(w.event_queue.script_from, 1);
    let checksum = aoww_core::sim::world_day::checksum(&w);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("white_peace = { tag = BBB message = FIN_agree_peace }"), 0);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum, "already at peace is a no-op");
    w.wars.declare(0, 2);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("white_peace = CCC"), 0);
    assert!(!w.wars.at_war(0, 2));
    assert!(ends(&w).contains(&(0, 2, 28)));
}

#[test]
fn nested_country_white_peace_uses_the_acting_country_for_winner_hooks() {
    let mut w = world();
    w.wars.declare(0, 1);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).on_actions).actions.insert(
        "on_peaceconference_ended".into(),
        aoww_core::on_actions::OnActionDef {
            effects: vec![script("add_to_variable = { won = 1 } FROM = { add_to_variable = { lost = 1 } }")],
            ..Default::default()
        },
    );
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("AAA = { white_peace = { tag = BBB } }"), 2);
    assert!(!w.wars.at_war(0, 1));
    assert_eq!(w.script_vars.country_vars[0]["won"], 1.0);
    assert_eq!(w.script_vars.country_vars[1]["lost"], 1.0);
    assert!(!w.script_vars.country_vars[2].contains_key("won"));
}

#[test]
fn malformed_white_peace_blocks_do_not_end_wars_or_create_partial_truces() {
    let mut w = world();
    w.wars.declare(0, 1);
    for body in [
        "message = peace",
        "tag = BBB tag = CCC",
        "tag = BBB message = {}",
        "tag > BBB",
        "tag = BBB unknown = yes",
        "tag = {}",
        "tag = MISSING",
    ] {
        let checksum = aoww_core::sim::world_day::checksum(&w);
        aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("white_peace = {{ {body} }}")), 0);
        assert!(w.wars.at_war(0, 1), "{body}");
        assert!(w.diplomacy.truces.is_empty(), "{body}");
        assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum, "{body}");
    }
}

#[test]
fn white_peace_returns_only_peacetime_occupation_and_preserves_state_owners() {
    let mut w = world();
    w.wars.declare(0, 1);
    w.wars.declare(0, 2);
    let own = w.state_owner.clone();
    let b = w.state_owner.iter().position(|&c| c == 1).unwrap();
    let c = w.state_owner.iter().position(|&c| c == 2).unwrap();
    let bp = w.st.states[b].capital as usize;
    let cp = w.st.states[c].capital as usize;
    w.controller[bp] = aoww_types::CountryId(0);
    w.controller[cp] = aoww_types::CountryId(0);
    assert!(aoww_core::testkit::diplomacy::make_white_peace(&mut w, 0, 1).unwrap());
    assert_eq!(w.state_owner, own);
    assert_eq!(w.controller[bp], 1);
    assert_eq!(w.controller[cp], 0);
    assert!(w.wars.at_war(0, 2));
}

#[test]
fn loaded_truce_deadline_survives_full_save_and_gates_player_declaration_at_exact_boundary() {
    let mut w = world();
    Arc::make_mut(&mut w.st).defines = rules(37);
    w.day = 10;
    w.wars.declare(0, 1);
    assert!(aoww_core::testkit::diplomacy::make_white_peace(&mut w, 0, 1).unwrap());
    aoww_core::sim::wargoals::grant_wargoal_with_duration(&mut w, CountryId(0), 1, Some("take_state"), 400).unwrap();
    let checksum = aoww_core::sim::world_day::checksum(&w);
    let mut resumed = roundtrip(&w);
    assert_eq!(aoww_core::sim::world_day::checksum(&resumed), checksum);
    resumed.day = 46;
    assert_eq!(aoww_core::script::conditions::trigger(&resumed, &script("has_truce_with = BBB"), 0), Some(true));
    assert_eq!(aoww_core::country_ai::diplomacy_war::diplo_status(&resumed, CountryId(0), 1) & aoww_core::sim::diplo::CAN_DECLARE, 0);
    player_declare(&mut resumed, CountryId(0), 1);
    assert!(!resumed.wars.at_war(0, 1));
    assert!(aoww_core::sim::wargoals::has_usable_wargoal(&resumed, CountryId(0), 1));
    resumed.day = 47;
    assert_eq!(aoww_core::script::conditions::trigger(&resumed, &script("has_truce_with = BBB"), 0), Some(false));
    assert_ne!(aoww_core::country_ai::diplomacy_war::diplo_status(&resumed, CountryId(0), 1) & aoww_core::sim::diplo::CAN_DECLARE, 0);
    player_declare(&mut resumed, CountryId(0), 1);
    assert!(resumed.wars.at_war(0, 1));
    assert!(!aoww_core::sim::wargoals::has_usable_wargoal(&resumed, CountryId(0), 1));
}

#[test]
fn invalid_white_peace_dates_fail_before_request_war_or_hook_mutation() {
    for days in [-1, 100] {
        let mut w = world();
        Arc::make_mut(&mut w.st).defines = rules(days);
        w.day = if days < 0 { 10 } else { u32::MAX - 6 };
        w.wars.declare(0, 1);
        w.diplomacy.pending_diplomacy.push(DiplomaticRequest {
            from: 0,
            to: 1,
            kind: RequestKind::WhitePeace,
            expires: if days < 0 { 24 } else { u32::MAX },
        });
        Arc::make_mut(&mut Arc::make_mut(&mut w.st).on_actions).actions.insert(
            "on_before_peace_conference_start".into(),
            aoww_core::on_actions::OnActionDef { effects: vec![script("set_country_flag = wrongly_started")], ..Default::default() },
        );
        assert!(!aoww_core::diplomacy::can_request(&w, 1, 0, RequestKind::WhitePeace));
        assert!(aoww_core::testkit::diplomacy::make_white_peace(&mut w, 0, 1).is_err());
        let pending = w.diplomacy.pending_diplomacy.clone();
        respond_diplomatic_request(&mut w, 1, 0, RequestKind::WhitePeace, true);
        assert_eq!(w.diplomacy.pending_diplomacy, pending);
        assert!(w.diplomacy.diplomacy_outcomes.is_empty());
        assert!(w.wars.at_war(0, 1));
        assert!(w.diplomacy.truces.is_empty());
        assert!(!w.script_vars.flags[0].contains("wrongly_started"));
    }
    let mut w = world();
    Arc::make_mut(&mut w.st).defines = rules(1);
    w.day = u32::MAX - 6;
    w.wars.declare(0, 1);
    send_diplomatic_request(&mut w, 0, 1, RequestKind::WhitePeace);
    assert!(w.diplomacy.pending_diplomacy.is_empty(), "request's own 14-day envelope cannot wrap");
    assert!(w.wars.at_war(0, 1));
}

#[test]
fn script_truce_replacement_is_checked_before_existing_agreements_are_removed() {
    let mut w = world();
    w.day = 10;
    w.diplomacy.truces = vec![(0, 1, 100, 0), (0, 2, 200, 0)];
    for days in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, u32::MAX as f64 + 1.0] {
        let before = w.diplomacy.truces.clone();
        assert!(aoww_core::testkit::scenarios::set_script_truce(&mut w, 0, 1, days).is_err());
        assert_eq!(w.diplomacy.truces, before);
    }
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_truce = { target = BBB days = 12 }"), 0);
    assert!(ends(&w).contains(&(0, 1, 22)));
    assert!(ends(&w).contains(&(0, 2, 200)));
    assert_eq!(w.diplomacy.truces.iter().filter(|r| (r.0, r.1) == (0, 1)).count(), 1);
    let saved = w.diplomacy.truces.clone();
    w.day = u32::MAX - 4;
    assert!(aoww_core::testkit::scenarios::set_script_truce(&mut w, 0, 1, 5.0).is_err());
    assert_eq!(w.diplomacy.truces, saved);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_truce = { target = BBB days = 5 }"), 0);
    assert_eq!(w.diplomacy.truces, saved);
}

#[test]
fn malformed_script_truces_do_not_replace_an_existing_pair() {
    let mut w = world();
    w.diplomacy.truces = vec![(0, 1, 100, 0)];
    for body in [
        "target = BBB days = NaN",
        "target = BBB days = 1e100",
        "target = BBB days = 10 days = 20",
        "target = BBB days = {}",
        "target = BBB days = 10 extra = 1",
    ] {
        aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("set_truce = {{ {body} }}")), 0);
        assert_eq!(ends(&w), vec![(0, 1, 100)], "{body}");
    }
}

#[test]
fn setting_a_truce_does_not_rewrite_existing_nap_or_wargoal_deadlines() {
    let mut w = world();
    w.day = 10;
    assert!(aoww_core::sim::non_aggression::sign_non_aggression(&mut w, 0, 1));
    aoww_core::sim::wargoals::grant_wargoal_with_duration(&mut w, CountryId(0), 1, Some("take_state"), 5).unwrap();
    let pact = w.diplomacy.non_aggression.clone();
    let goal = w.statecraft.war_goals.wargoal_book.rows[0][0].expire_day;
    aoww_core::testkit::scenarios::set_script_truce(&mut w, 0, 1, 100.0).unwrap();
    assert_eq!(w.diplomacy.non_aggression, pact);
    assert_eq!(w.statecraft.war_goals.wargoal_book.rows[0][0].expire_day, goal);
    w.day = 15;
    let expired = expire_wargoals(&mut w);
    assert_eq!(expired.len(), 1);
    assert!(!aoww_core::sim::wargoals::has_usable_wargoal(&w, CountryId(0), 1));
    assert_eq!(w.diplomacy.non_aggression, pact);
    assert_eq!(ends(&w), vec![(0, 1, 110)]);
}

#[test]
fn unrepresentable_conference_deadline_does_not_capitulate_or_fire_callbacks() {
    let mut w = world();
    w.war.peace_conference = true;
    w.wars.declare(0, 1);
    w.day = u32::MAX - 4;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).on_actions).actions.insert(
        "on_before_peace_conference_start".into(),
        aoww_core::on_actions::OnActionDef { effects: vec![script("set_country_flag = wrongly_started")], ..Default::default() },
    );
    let strengths: Vec<_> = w.divisions.iter().map(|d| (d.id, d.strength)).collect();
    let capital = w.capital.clone();
    let stock = w.equipment.stockpiles.clone();
    assert!(!aoww_core::testkit::steps::hold_peace_conference(&mut w, 1));
    assert!(w.war.peace_pending.is_empty());
    assert!(!w.war.peace_capitulated[1]);
    assert_eq!(w.divisions.iter().map(|d| (d.id, d.strength)).collect::<Vec<_>>(), strengths);
    assert_eq!(w.capital, capital);
    assert_eq!(w.equipment.stockpiles, stock);
    assert!(w.wars.at_war(0, 1));
    assert!(!w.script_vars.flags[0].contains("wrongly_started"));
}

#[test]
fn unresolved_contribution_does_not_repeat_before_hooks_without_a_conference() {
    let mut w = world();
    w.war.peace_conference = true;
    w.wars.declare(0, 1);
    w.wars.declare(2, 1);
    w.diplomacy.subjects.overlord[0] = Some(2);
    w.diplomacy.subjects.autonomy_state[0] = "missing_fixture_tier".into();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).on_actions).actions.insert(
        "on_before_peace_conference_start".into(),
        aoww_core::on_actions::OnActionDef { effects: vec![script("set_country_flag = wrongly_started")], ..Default::default() },
    );
    for _ in 0..2 {
        assert!(aoww_core::testkit::steps::hold_peace_conference(&mut w, 1));
        assert!(w.war.peace_pending.is_empty());
    }
    assert!(!w.script_vars.flags[0].contains("wrongly_started"));
    assert!(!w.script_vars.flags[2].contains("wrongly_started"));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed native truce definitions and effect documentation")]
fn native_base_truce_and_white_peace_block_reach_actual_script_and_request_consumers() {
    let dir = aoww_core::testkit::game_dir().expect("native game data REQUIRED");
    let defines = aoww_core::defines::load(&dir.join("common/defines")).unwrap();
    assert_eq!(defines.truce_period_days, 180);
    let docs = aoww_core::pdx::read_text(&dir.join("documentation/effects_documentation.md")).unwrap();
    assert!(docs.contains("white_peace = {"));
    assert!(docs.contains("message = FIN_agree_peace"));
    for via_request in [false, true] {
        let mut w = world();
        Arc::make_mut(&mut w.st).defines = Arc::new(defines.clone());
        w.day = 7;
        w.wars.declare(0, 1);
        if via_request {
            send_diplomatic_request(&mut w, 0, 1, RequestKind::WhitePeace);
            respond_diplomatic_request(&mut w, 1, 0, RequestKind::WhitePeace, true);
        } else {
            aoww_core::script::effect_dispatch::run_effects(&mut w, &script("white_peace = { tag = BBB message = FIN_agree_peace }"), 0);
        }
        assert!(!w.wars.at_war(0, 1));
        assert_eq!(ends(&w), vec![(0, 1, 187)]);
    }
}

#[test]
fn truce_clock_keeps_one_row_blocks_declarations_and_prices_joining() {
    let mut w = world();
    w.day = 100;
    aoww_core::sim::peace::lifecycle::add_truce(&mut w, 1, 0, 300);
    w.day = 150;
    aoww_core::sim::peace::lifecycle::add_truce(&mut w, 0, 1, 200);
    assert_eq!(w.diplomacy.truces, vec![(0, 1, 300, 100)], "a shorter truce keeps the later row and its start");
    aoww_core::sim::peace::lifecycle::add_truce(&mut w, 0, 1, 400);
    assert_eq!(w.diplomacy.truces, vec![(0, 1, 400, 150)]);
    assert!(declare_war_with_generator(&mut w, CountryId(0), CountryId(1), None, None).is_err());
    assert!(!w.wars.at_war(0, 1));
    // Half of the 250-day truce is left at day 275: half of TRUCE_BREAK_COST_PP.
    w.day = 275;
    let cost = (w.st.defines.truce_break_cost_pp * 100.0 / 2.0).ceil() as i32;
    assert_eq!(aoww_core::testkit::scenarios::truce_break_cost(&w, 0, 1), Some(cost));
    w.politics.political_power[0] = cost - 1;
    assert!(!aoww_core::testkit::scenarios::settle_war_join(&mut w, 0, 1));
    assert!(aoww_core::testkit::diplomacy::has_truce(&w, 0, 1));
    w.politics.political_power[0] = cost;
    assert!(aoww_core::testkit::scenarios::settle_war_join(&mut w, 0, 1));
    assert_eq!(w.politics.political_power[0], 0);
    assert!(!aoww_core::testkit::diplomacy::has_truce(&w, 0, 1));
}

#[test]
fn joining_a_war_on_an_unbreakable_pact_partner_costs_war_support_and_ends_it() {
    let mut w = world();
    w.day = 10;
    assert!(aoww_core::sim::non_aggression::sign_non_aggression(&mut w, 0, 2));
    w.politics.war_support[0] = 500;
    assert!(aoww_core::testkit::scenarios::settle_war_join(&mut w, 0, 2));
    let kept = (500.0 * (1.0 - w.st.defines.joining_nap_war_penalty as f64)).round() as i32;
    assert_eq!(w.politics.war_support[0], kept);
    assert!(aoww_core::diplomacy::non_aggression_until(&w, 0, 2).is_none());
}
