//! Actual scripted limited-conference paths; synthetic budgets are explicit fixtures.
use aoww_core::sim::World;
use aoww_core::testkit::diplomacy::set_subject_autonomy;
use aoww_core::testkit::steps::record_war_contribution;
use aoww_sim_politics::peace::peace_state_value;

use aoww_core::save::Bin;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::PeaceAction;
use aoww_core::sim::PeaceRules;
use aoww_core::sim::WarMode;
use aoww_core::sim::peace::WarContributionKind;
use aoww_core::testkit::diplomacy::declare_war_with_type;
use aoww_core::testkit::strict_script as script;
use std::sync::Arc;
fn small_world(tags: &[&str]) -> World {
    let cols = tags.len() * 6;
    let data = aoww_core::testkit::grid_data(cols, 3, tags, 0, 0);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(cols, 3, 0)), &data, WarMode::None, 1.0);
    w.diplomacy.factions.leader.fill(None);
    w.session.human_country = Some(0);
    w.war.peace_conference = false;
    let st = Arc::make_mut(&mut w.st);
    st.wargoal_types = Arc::new(vec![
        aoww_core::game_data::WargoalType { id: "take_state".into(), expire_days: None },
        aoww_core::game_data::WargoalType { id: "take_state_focus".into(), expire_days: None },
    ]);
    st.peace_rules.values.insert("STATE_VALUE_BASE".into(), 1000.0);
    st.peace_rules.values.insert("STATE_VALUE_BUILDING_SLOTS_MULT".into(), 0.0);
    st.peace_rules.values.insert("STATE_VALUE_MANPOWER_FACTOR".into(), 0.0);
    st.peace_rules.values.insert("PEACE_SCORE_SCALE_FACTOR".into(), 10.0);
    st.peace_rules.distribution = vec![1.0, 0.0];
    w
}
fn credit(w: &mut World, actor: u16, enemy: u16, n: f64) {
    assert!(record_war_contribution(w, actor, enemy, WarContributionKind::LandDamage, n) > 0.0);
}
fn fixture() -> World {
    let mut w = small_world(&["AAA", "BBB", "CCC", "DDD"]);
    declare_war_with_type(&mut w, CountryId(0), CountryId(1), Some("take_state"));
    declare_war_with_type(&mut w, CountryId(2), CountryId(1), Some("take_state_focus"));
    declare_war_with_type(&mut w, CountryId(0), CountryId(3), Some("take_state_focus"));
    credit(&mut w, 0, 1, 100.0);
    credit(&mut w, 2, 1, 300.0);
    credit(&mut w, 0, 3, 500.0);
    w
}
fn bytes(w: &World) -> Vec<u8> {
    aoww_core::testkit::world_bytes(w)
}
fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6, "{a} != {b}");
}
fn budget(w: &World, losers: &[u16]) -> f64 {
    w.state_owner.iter().enumerate().filter(|(_, c)| losers.contains(&c.raw())).map(|(s, _)| peace_state_value(w, s)).sum::<f64>()
        * w.st.peace_rules.value("PEACE_SCORE_SCALE_FACTOR")
}
fn unrelated(w: &World) -> Vec<(u16, u16, u64)> {
    w.war
        .war_contribution
        .iter()
        .filter(|r| (r.actor, r.enemy) != (0, 1) && (r.actor, r.enemy) != (1, 0))
        .map(|r| (r.actor, r.enemy, r.score.to_bits()))
        .collect()
}
fn assert_unrelated(w: &World, contributions: &[(u16, u16, u64)]) {
    assert!(w.wars.at_war(2, 1) && w.wars.at_war(0, 3));
    assert_eq!(aoww_core::testkit::steps::has_war_with_wargoal_origin(w, CountryId(2), 1, Some("take_state_focus")), Some(true));
    assert_eq!(aoww_core::testkit::steps::has_war_with_wargoal_origin(w, CountryId(0), 3, Some("take_state_focus")), Some(true));
    assert_eq!(unrelated(w), contributions);
}
fn open(w: &mut World, factor: f64) {
    assert_eq!(aoww_core::testkit::diplomacy::start_script_peace_conference(w, 0, 1, factor, "LIMITED", "LIMITED"), Ok(true));
}
fn restore(w: &World) -> World {
    let mut b = Bin::writer();
    b.header(&mut aoww_core::testkit::steps::save_header(w));
    aoww_core::testkit::steps::state_all(&mut w.clone(), &mut b);
    let mut loaded = w.clone();
    loaded.war.peace_pending.clear();
    loaded.war.war_goal_origins.clear();
    aoww_core::testkit::decode_world(&mut loaded, b.written().unwrap()).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(w));
    assert_eq!(bytes(&loaded), bytes(w));
    loaded
}
fn command(w: &mut World, c: Command) {
    aoww_core::sim::peace::peace_validate_command(w, &c).unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(w, &[c]);
}
fn demand_and_submit(w: &mut World) -> u32 {
    let state = w.war.peace_pending[0].states[0];
    command(
        w,
        Command::Peace(aoww_core::sim::PeaceCommand::PeaceDemand {
            owner: CountryId(0),
            defeated: 1,
            state,
            recipient: 0,
            action: PeaceAction::Take,
        }),
    );
    assert_eq!(w.state_owner[state as usize], 1, "a reservation is not an ownership transfer");
    command(w, Command::Peace(aoww_core::sim::PeaceCommand::PeaceSubmit { owner: CountryId(0), defeated: 1 }));
    assert!(w.war.peace_pending[0].bids.iter().any(|b| b.state == state && b.settled));
    state
}

#[test]
fn limited_peace_script_variable_factor_and_default_scope_create_actual_pending() {
    let mut w = fixture();
    w.script_vars.country_vars[0].insert("peace_fraction".into(), 0.25);
    let total = budget(&w, &[1]);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("start_peace_conference = { tag = BBB score_factor = ROOT.peace_fraction }"),
        0,
    );
    assert_eq!(w.war.peace_pending.len(), 1);
    let p = &w.war.peace_pending[0];
    assert_eq!(p.limited_pairs, Some(vec![(0, 1)]));
    assert_eq!(p.participants.iter().map(|x| x.country).collect::<Vec<_>>(), [0]);
    close(p.participants[0].allocation, total * 0.25);
    assert!(p.participants[0].available() > 0.0);
    assert!(w.wars.at_war(0, 1) && w.wars.at_war(2, 1));
    assert!(!w.war.peace_capitulated[1]);
}

#[test]
fn limited_peace_factor_changes_total_allocation_without_rescaling_contribution_away() {
    let mut half = fixture();
    let mut full = half.clone();
    open(&mut half, 0.5);
    open(&mut full, 1.0);
    close(half.war.peace_pending[0].participants[0].allocation * 2.0, full.war.peace_pending[0].participants[0].allocation);
    close(half.war.peace_pending[0].participants[0].contribution, full.war.peace_pending[0].participants[0].contribution);
}

#[test]
fn limited_peace_positive_factor_does_not_capitulate_or_disarm_the_loser() {
    let mut w = fixture();
    let divisions = w.divisions.iter().map(|d| (d.id, d.owner, d.strength, d.org)).collect::<Vec<_>>();
    assert!(!divisions.is_empty());
    let alive = w.alive.clone();
    open(&mut w, 0.25);
    assert_eq!(w.divisions.iter().map(|d| (d.id, d.owner, d.strength, d.org)).collect::<Vec<_>>(), divisions);
    assert_eq!(w.alive, alive);
    assert!(!w.war.peace_capitulated[1]);
    assert!(w.wars.at_war(0, 1));
}

#[test]
fn limited_peace_zero_factor_immediately_preserves_unselected_wars_and_provenance() {
    let mut w = fixture();
    let other = unrelated(&w);
    let owners = w.state_owner.clone();
    open(&mut w, 0.0);
    assert!(w.war.peace_pending.is_empty());
    assert!(!w.wars.at_war(0, 1));
    assert_eq!(w.state_owner, owners);
    assert_unrelated(&w, &other);
    assert_eq!(aoww_core::testkit::steps::has_war_with_wargoal_origin(&w, CountryId(0), 1, Some("take_state")), Some(false));
    let before = bytes(&w);
    assert!(aoww_core::testkit::diplomacy::start_script_peace_conference(&mut w, 0, 1, 0.0, "LIMITED", "LIMITED").is_ok());
    assert_eq!(bytes(&w), before);
}

#[test]
fn limited_peace_player_demands_submit_done_preserve_third_country_relations() {
    let mut w = fixture();
    let other = unrelated(&w);
    open(&mut w, 0.5);
    let state = demand_and_submit(&mut w);
    command(&mut w, Command::Peace(aoww_core::sim::PeaceCommand::PeaceDone { owner: CountryId(0), defeated: 1 }));
    assert!(w.war.peace_pending.is_empty());
    assert_eq!(w.state_owner[state as usize], 0);
    assert!(!w.wars.at_war(0, 1));
    assert_unrelated(&w, &other);
}

#[test]
fn limited_peace_ai_resolves_actual_demands_without_ending_unselected_pairs() {
    let mut w = fixture();
    let other = unrelated(&w);
    w.session.human_country = None;
    open(&mut w, 0.075);
    let state = w.war.peace_pending[0].states[0];
    let cost = aoww_core::sim::peace::peace_cost(&w, 1, 0, state, 0, PeaceAction::Take).unwrap();
    let available = w.war.peace_pending[0].participants[0].available();
    assert!(available >= cost && available < 2.0 * cost, "fixture funds one of two equal states, avoiding annexation: {available}/{cost}");
    let original = w.state_owner.clone();
    for _ in 0..8 {
        if w.war.peace_pending.is_empty() {
            break;
        }
        aoww_core::testkit::steps::tick_peace_conferences(&mut w);
    }
    assert!(w.war.peace_pending.is_empty());
    assert!(!w.wars.at_war(0, 1));
    assert!(original.iter().enumerate().any(|(s, &c)| c == 1 && w.state_owner[s] == 0), "actual AI bids must transfer an awarded state");
    assert!(w.state_owner.contains(&aoww_types::CountryId(1)), "loser retains a state for its independent third-country war");
    assert_unrelated(&w, &other);
}

#[test]
fn limited_peace_full_world_pending_roundtrip_retains_pair_budget_and_finish() {
    let mut w = fixture();
    let other = unrelated(&w);
    open(&mut w, 0.5);
    let state = demand_and_submit(&mut w);
    let mut loaded = restore(&w);
    let saved = bytes(&loaded);
    assert!(aoww_core::testkit::diplomacy::start_script_peace_conference(&mut loaded, 0, 1, 0.5, "LIMITED", "LIMITED").is_ok());
    assert_eq!(bytes(&loaded), saved);
    for world in [&mut w, &mut loaded] {
        command(world, Command::Peace(aoww_core::sim::PeaceCommand::PeaceDone { owner: CountryId(0), defeated: 1 }));
        assert_unrelated(world, &other);
        assert_eq!(world.state_owner[state as usize], 0);
    }
    assert_eq!(bytes(&w), bytes(&loaded));
    assert_eq!(aoww_core::sim::world_day::checksum(&w), aoww_core::sim::world_day::checksum(&loaded));
}

#[test]
fn limited_peace_direct_subject_and_leader_scopes_freeze_only_active_sorted_pairs() {
    let mut w = small_world(&["AAA", "BBB", "CCC", "DDD"]);
    w.diplomacy.factions.leader[0] = Some(0);
    w.diplomacy.factions.leader[2] = Some(0);
    assert!(set_subject_autonomy(&mut w, CountryId(3), CountryId(0), "autonomy_puppet", 0.4));
    for actor in [0, 2, 3] {
        w.wars.declare(actor, 1);
        credit(&mut w, actor, 1, (actor + 1) as f64 * 100.0);
    }
    let mut limited = w.clone();
    assert_eq!(aoww_core::testkit::diplomacy::start_script_peace_conference(&mut limited, 0, 1, 0.5, "LIMITED", "LIMITED"), Ok(true));
    assert_eq!(limited.war.peace_pending[0].participants.iter().map(|x| x.country).collect::<Vec<_>>(), [0, 3]);
    assert_eq!(limited.war.peace_pending[0].limited_pairs, Some(vec![(0, 1), (1, 3)]));
    assert_eq!(aoww_core::testkit::diplomacy::start_script_peace_conference(&mut w, 0, 1, 0.5, "LIMITED_FACTION", "LIMITED"), Ok(true));
    assert_eq!(w.war.peace_pending[0].participants.iter().map(|x| x.country).collect::<Vec<_>>(), [0, 2, 3]);
    assert_eq!(w.war.peace_pending[0].limited_pairs, Some(vec![(0, 1), (1, 2), (1, 3)]));
    let total = budget(&w, &[1]) * 0.5;
    close(w.war.peace_pending[0].participants.iter().map(|x| x.allocation).sum(), total);
}

#[test]
fn limited_peace_invalid_api_and_script_inputs_are_atomic() {
    let w = fixture();
    for factor in [f64::NAN, f64::INFINITY, -0.01, 1.01] {
        let mut bad = w.clone();
        let before = bytes(&bad);
        assert!(aoww_core::testkit::diplomacy::start_script_peace_conference(&mut bad, 0, 1, factor, "LIMITED", "LIMITED").is_err());
        assert_eq!(bytes(&bad), before);
    }
    for body in [
        "tag = BBB",
        "tag = BBB score_factor = bad_missing_variable",
        "tag = BBB score_factor = 0.2 score_factor = 0.3",
        "tag = BBB score_factor = 0.2 winner_scope = INVALID",
        "tag = BBB score_factor = 0.2 tag = CCC",
        "tag = BBB score_factor = {}",
    ] {
        let mut bad = w.clone();
        let before = bytes(&bad);
        aoww_core::script::effect_dispatch::run_effects(&mut bad, &script(&format!("start_peace_conference = {{ {body} }}")), 0);
        assert_eq!(bytes(&bad), before, "{body}");
    }
}

#[test]
fn limited_peace_pending_retry_and_recursive_reverse_request_do_not_duplicate_callbacks() {
    let mut w = fixture();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).on_actions).actions.insert("on_before_peace_conference_start".into(),
        aoww_core::on_actions::OnActionDef{effects:vec![script("add_to_variable = { before = 1 } start_peace_conference = { tag = FROM score_factor = 0.5 } FROM = { start_peace_conference = { tag = ROOT score_factor = 0.5 } }")],..Default::default()});
    open(&mut w, 0.5);
    assert_eq!(w.war.peace_pending.len(), 1);
    assert_eq!(w.script_vars.country_vars[0].get("before"), Some(&1.0));
    let before = bytes(&w);
    assert!(aoww_core::testkit::diplomacy::start_script_peace_conference(&mut w, 0, 1, 0.5, "LIMITED", "LIMITED").is_ok());
    assert_eq!(bytes(&w), before);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed native Italian conditional-peace script and peace rules")]
fn native_limited_peace_loader_executes_real_italian_and_ethiopian_score_branches() {
    let root = aoww_core::testkit::game_dir().expect("native data REQUIRED");
    let decisions = Arc::new(aoww_core::decisions::load(&root));
    let native =
        decisions.scripted_effects.get("ita_forced_italo_ethiopian_peace_deal").expect("actual native conditional-peace effect REQUIRED");
    fn count(s: &aoww_core::pdx::Script) -> usize {
        s.items
            .iter()
            .map(|i| {
                usize::from(i.key.as_deref() == Some("start_peace_conference"))
                    + if let aoww_core::pdx::ScriptValue::Block(b) = &i.value { count(b) } else { 0 }
            })
            .sum()
    }
    assert_eq!(count(native), 10);
    let rules = PeaceRules::load(&root).expect("native peace rules REQUIRED");
    for (winner, loser, factor) in [(0u16, 1u16, 0.15), (1u16, 0u16, 0.1)] {
        let mut w = small_world(&["ITA", "ETH", "CCC"]);
        Arc::make_mut(&mut w.st).decision_data = decisions.clone();
        Arc::make_mut(&mut w.st).peace_rules = rules.clone();
        w.wars.declare(0, 1);
        w.wars.declare(loser, 2);
        credit(&mut w, winner, loser, 100.0);
        // Exactly half the loser's original VP states are occupied: this
        // selects the native >.49 branch while retaining the other core state.
        let s = w.state_owner.iter().position(|&c| c == loser).unwrap();
        for &p in &w.st.states[s].provinces {
            w.controller[p as usize] = aoww_types::CountryId(winner);
        }
        let expected = budget(&w, &[loser]) * factor;
        aoww_core::script::effect_dispatch::run_effects(&mut w, &script("ITA_forced_italo_ethiopian_peace_deal = yes"), winner);
        assert_eq!(w.war.peace_pending.len(), 1, "the native scripted-effect branch must actually open a conference");
        assert_eq!(w.war.peace_pending[0].defeated, loser);
        assert_eq!(w.war.peace_pending[0].winner, winner);
        assert_eq!(w.war.peace_pending[0].limited_pairs, Some(vec![(0, 1)]));
        close(w.war.peace_pending[0].participants.iter().map(|p| p.allocation).sum(), expected);
        command(&mut w, Command::Peace(aoww_core::sim::PeaceCommand::PeaceDone { owner: CountryId(winner), defeated: loser }));
        assert!(!w.wars.at_war(0, 1));
        assert!(w.wars.at_war(loser, 2));
    }
}
