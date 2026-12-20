//! Non-aggression pacts: the `diplomatic_relation` effect, the condition, the 48-month term, and
//! when a pact may be broken. See docs/country.md#claude-non-aggression.
use super::Command;
use super::CountryId;
use super::DivisionKind;
use super::WarMode;
use super::World;
use crate::diplomacy::RequestKind;
use crate::sim::non_aggression::NapBreakRefusal;
use crate::sim::non_aggression::non_aggression_signed;
use aoww_core::script::contract::roll_random_events;
use aoww_core::script::test_runtime::fire_hourly_events;
use aoww_core::sim::test_runtime::border_forces;
use aoww_core::testkit::scenarios::complete_focus_by_id;
use aoww_core::testkit::scenarios::fire_events;
use aoww_core::testkit::steps::respond_diplomatic_request;
use aoww_core::testkit::steps::send_diplomatic_request;
use aoww_core::testkit::steps::tick_diplomacy_requests;

use crate::testkit::script;
use aoww_core::testkit::diplomacy::check_capitulations;
use aoww_core::testkit::steps::declare_war;

fn world() -> Option<(World, u16, u16, u16)> {
    let (w, data) = crate::testkit::real_world(WarMode::None)?;
    Some((w, data.tag("GER").unwrap(), data.tag("POL").unwrap(), data.tag("SOV").unwrap()))
}

fn pact(w: &mut World, a: u16, b: u16, relation: &str, active: bool) {
    let tag = w.st.tags[b as usize].clone();
    crate::script::effect_dispatch::run_effects(
        w,
        &script(&format!(
            "diplomatic_relation = {{ country = {tag} relation = {relation} active = {} }}",
            if active { "yes" } else { "no" }
        )),
        a,
    );
}

fn has(w: &World, a: u16, b: u16) -> Option<bool> {
    let tag = w.st.tags[b as usize].clone();
    crate::script::conditions::trigger(w, &script(&format!("has_non_aggression_pact_with = {tag}")), a)
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn the_term_and_breaking_rules_come_from_the_defines() {
    let Some((w, _, _, _)) = world() else { return };
    let df = &w.st.defines;
    assert_eq!((df.nap_expiry_months, df.nap_unbreakable_months, df.nap_force_balance_rule_months), (48, 12, 6));
    assert_eq!(df.nap_break_force_balance, [2.0, 1.0, 0.5]);
}

#[test]
fn months_follow_the_365_day_calendar() {
    let start = crate::sim::world_day::day_of((1936, 1, 1));
    assert_eq!(crate::sim::non_aggression::add_months(start, 48), crate::sim::world_day::day_of((1940, 1, 1)));
    assert_eq!(
        crate::sim::non_aggression::add_months(crate::sim::world_day::day_of((1939, 8, 23)), 48),
        crate::sim::world_day::day_of((1943, 8, 23))
    );
    // A short month ends the term on its last day: there is no 31 February.
    assert_eq!(
        crate::sim::non_aggression::add_months(crate::sim::world_day::day_of((1936, 1, 31)), 1),
        crate::sim::world_day::day_of((1936, 2, 28))
    );
    assert_eq!(
        crate::sim::non_aggression::add_months(crate::sim::world_day::day_of((1936, 12, 31)), 2),
        crate::sim::world_day::day_of((1937, 2, 28))
    );
    assert_eq!(crate::sim::non_aggression::months_between(start, crate::sim::world_day::day_of((1937, 1, 1))), 12);
    assert_eq!(
        crate::sim::non_aggression::months_between(start, crate::sim::world_day::day_of((1936, 12, 31))),
        11,
        "a day short of the month"
    );
    assert_eq!(crate::sim::non_aggression::months_between(crate::sim::world_day::day_of((1937, 1, 1)), start), 0);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn the_diplomatic_relation_effect_signs_and_dissolves_a_pact_once() {
    let Some((mut w, ger, pol, _)) = world() else { return };
    assert_eq!(has(&w, ger, pol), Some(false));
    pact(&mut w, ger, pol, "non_aggression_pact", true);
    assert_eq!((has(&w, ger, pol), has(&w, pol, ger)), (Some(true), Some(true)), "the pact is mutual");
    let until = crate::diplomacy::non_aggression_until(&w, ger, pol).unwrap();
    assert_eq!(until, crate::sim::non_aggression::add_months(w.day, 48));
    assert_eq!(non_aggression_signed(&w, ger, pol), Some(w.day));
    // Repeating it, from either side, keeps one record.
    pact(&mut w, ger, pol, "non_aggression_pact", true);
    pact(&mut w, pol, ger, "non_aggression_pact", true);
    assert_eq!(w.diplomacy.non_aggression.len(), 1);
    // Ending it, even when there is none, is fine.
    pact(&mut w, pol, ger, "non_aggression_pact", false);
    assert_eq!((has(&w, ger, pol), w.diplomacy.non_aggression.len()), (Some(false), 0));
    pact(&mut w, ger, pol, "non_aggression_pact", false);
    // Without `active` the effect signs.
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script("diplomatic_relation = { country = POL relation = non_aggression_pact }"),
        ger,
    );
    assert_eq!(has(&w, ger, pol), Some(true));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn invalid_targets_wars_and_unmodelled_relations_change_nothing() {
    let Some((mut w, ger, pol, sov)) = world() else { return };
    // Itself, an unknown tag, a country that is gone.
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script("diplomatic_relation = { country = GER relation = non_aggression_pact }"),
        ger,
    );
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script("diplomatic_relation = { country = XXX relation = non_aggression_pact }"),
        ger,
    );
    w.alive[sov as usize] = false;
    pact(&mut w, ger, sov, "non_aggression_pact", true);
    w.alive[sov as usize] = true;
    assert!(w.diplomacy.non_aggression.is_empty());
    // At war: no pact starts.
    w.wars.declare(ger, pol);
    pact(&mut w, ger, pol, "non_aggression_pact", true);
    assert!(w.diplomacy.non_aggression.is_empty());
    w.wars.end(ger, pol);
    // A relation the engine has no state for does nothing to the pacts.
    pact(&mut w, ger, pol, "docking_rights", true);
    pact(&mut w, ger, pol, "no_such_relation", true);
    assert!(w.diplomacy.non_aggression.is_empty());
    assert!(w.diplomacy.military_access.is_empty());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn guarantees_and_military_access_go_from_the_scoped_country_to_the_target() {
    let Some((mut w, ger, pol, _)) = world() else { return };
    pact(&mut w, ger, pol, "guarantee", true);
    assert!(w.diplomacy.guarantees[ger as usize].contains(&pol) && !w.diplomacy.guarantees[pol as usize].contains(&ger));
    assert_eq!(crate::script::conditions::trigger(&w, &script("has_guaranteed = POL"), ger), Some(true));
    pact(&mut w, ger, pol, "guarantee", true);
    assert_eq!(w.diplomacy.guarantees[ger as usize].iter().filter(|&&g| g == pol).count(), 1);
    pact(&mut w, ger, pol, "guarantee", false);
    assert!(!w.diplomacy.guarantees[ger as usize].contains(&pol));
    // GER gives POL military access: POL has access to GER.
    pact(&mut w, ger, pol, "military_access", true);
    assert_eq!(crate::script::conditions::trigger(&w, &script("has_military_access_to = GER"), pol), Some(true));
    assert_eq!(crate::script::conditions::trigger(&w, &script("has_military_access_to = POL"), ger), Some(false));
    pact(&mut w, ger, pol, "military_access", true);
    assert_eq!(w.diplomacy.military_access.len(), 1);
    pact(&mut w, ger, pol, "military_access", false);
    assert!(w.diplomacy.military_access.is_empty());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_truce_is_not_a_non_aggression_pact_and_a_pact_ends_with_its_term() {
    let Some((mut w, ger, pol, _)) = world() else { return };
    let until = w.day + 100;
    aoww_sim_politics::peace::lifecycle::add_truce(&mut w, ger, pol, until);
    assert_eq!((has(&w, ger, pol), has(&w, pol, ger)), (Some(false), Some(false)), "a truce is no pact");
    pact(&mut w, ger, pol, "non_aggression_pact", true);
    let until = crate::diplomacy::non_aggression_until(&w, ger, pol).unwrap();
    w.day = until - 1;
    assert_eq!(has(&w, ger, pol), Some(true), "the last day of the term");
    w.day = until;
    assert_eq!(has(&w, ger, pol), Some(false), "the term is over");
    // An expired record is cleaned up, and a new pact can start in its place.
    tick_diplomacy_requests(&mut w);
    assert!(w.diplomacy.non_aggression.is_empty());
    pact(&mut w, ger, pol, "non_aggression_pact", true);
    assert_eq!(w.diplomacy.non_aggression.len(), 1);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_pact_blocks_declaring_war_until_it_ends_or_is_broken() {
    let Some((mut w, ger, pol, _)) = world() else { return };
    w.statecraft.war_goals.wargoals[ger as usize].push(pol);
    pact(&mut w, ger, pol, "non_aggression_pact", true);
    declare_war(&mut w, CountryId(ger), CountryId(pol));
    assert!(!w.wars.at_war(ger, pol), "the pact stops the declaration even with a war goal");
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(crate::sim::DiplomacyCommand::DeclareWar { owner: CountryId(ger), target: pol })],
    );
    assert!(!w.wars.at_war(ger, pol), "and the player's");
    pact(&mut w, ger, pol, "non_aggression_pact", false);
    declare_war(&mut w, CountryId(ger), CountryId(pol));
    assert!(w.wars.at_war(ger, pol), "once it is gone the war goes ahead");
}

/// Two countries with a common border, and a province each side of it.
fn border(w: &World, a: u16, b: u16) -> (u32, u32) {
    (0..w.controller.len())
        .filter(|&p| w.controller[p] == a && w.st.land[p])
        .find_map(|p| {
            w.st.map.neighbors(p).iter().find(|&&q| w.controller[q as usize] == b && w.st.land[q as usize]).map(|&q| (p as u32, q))
        })
        .unwrap()
}

/// Leaves each country `n` divisions on its side of the border and nothing else.
fn stage_forces(w: &mut World, a: u16, b: u16, na: usize, nb: usize) {
    let (pa, pb) = border(w, a, b);
    w.divisions.retain(|d| d.owner != a && d.owner != b);
    for _ in 0..na {
        let d = aoww_core::testkit::equipment::new_division(w, CountryId(a), pa, DivisionKind::Infantry, 0);
        w.divisions.push(d);
    }
    for _ in 0..nb {
        let d = aoww_core::testkit::equipment::new_division(w, CountryId(b), pb, DivisionKind::Infantry, 0);
        w.divisions.push(d);
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_pact_cannot_be_broken_in_the_first_year_or_without_a_border_and_then_by_force_ratio() {
    let Some((mut w, ger, pol, _)) = world() else { return };
    pact(&mut w, ger, pol, "non_aggression_pact", true);
    let signed = w.day;
    let at = |w: &mut World, months: u32| w.day = crate::sim::non_aggression::add_months(signed, months);
    stage_forces(&mut w, ger, pol, 4, 1);
    // First twelve months: never, whatever the forces.
    at(&mut w, 11);
    assert_eq!(crate::sim::non_aggression::can_break_non_aggression(&w, ger, pol), Err(NapBreakRefusal::Unbreakable { months_left: 1 }));
    // Twelve to eighteen months: two to one.
    at(&mut w, 12);
    assert_eq!(crate::sim::non_aggression::can_break_non_aggression(&w, ger, pol), Ok(()));
    stage_forces(&mut w, ger, pol, 1, 1);
    assert!(
        matches!(crate::sim::non_aggression::can_break_non_aggression(&w, ger, pol), Err(NapBreakRefusal::TooFewForces { needed, .. }) if needed == 2.0)
    );
    stage_forces(&mut w, ger, pol, 2, 1);
    assert_eq!(crate::sim::non_aggression::can_break_non_aggression(&w, ger, pol), Ok(()), "two to one is enough");
    at(&mut w, 17);
    stage_forces(&mut w, ger, pol, 3, 2);
    assert!(crate::sim::non_aggression::can_break_non_aggression(&w, ger, pol).is_err(), "still two to one");
    // Eighteen to twenty-four: one to one.
    at(&mut w, 18);
    assert_eq!(crate::sim::non_aggression::can_break_non_aggression(&w, ger, pol), Ok(()), "three to two is above one to one");
    stage_forces(&mut w, ger, pol, 1, 2);
    assert!(
        matches!(crate::sim::non_aggression::can_break_non_aggression(&w, ger, pol), Err(NapBreakRefusal::TooFewForces { needed, .. }) if needed == 1.0)
    );
    at(&mut w, 23);
    assert!(crate::sim::non_aggression::can_break_non_aggression(&w, ger, pol).is_err());
    // From twenty-four months: one to two.
    at(&mut w, 24);
    assert_eq!(crate::sim::non_aggression::can_break_non_aggression(&w, ger, pol), Ok(()), "one to two is enough now");
    stage_forces(&mut w, ger, pol, 1, 3);
    assert!(
        matches!(crate::sim::non_aggression::can_break_non_aggression(&w, ger, pol), Err(NapBreakRefusal::TooFewForces { needed, .. }) if needed == 0.5)
    );
    at(&mut w, 47);
    assert!(crate::sim::non_aggression::can_break_non_aggression(&w, ger, pol).is_err(), "the last stage stays");
    // The command breaks it only when allowed.
    crate::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Diplomacy(crate::sim::DiplomacyCommand::BreakNonAggression { owner: CountryId(ger), target: pol }),
    );
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(crate::sim::DiplomacyCommand::BreakNonAggression { owner: CountryId(ger), target: pol })],
    );
    assert_eq!(has(&w, ger, pol), Some(true), "refused: too few forces");
    stage_forces(&mut w, ger, pol, 2, 3);
    crate::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Diplomacy(crate::sim::DiplomacyCommand::BreakNonAggression { owner: CountryId(ger), target: pol }),
    );
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(crate::sim::DiplomacyCommand::BreakNonAggression { owner: CountryId(ger), target: pol })],
    );
    assert_eq!(has(&w, ger, pol), Some(false), "allowed: the pact is gone");
    assert_eq!(crate::sim::non_aggression::can_break_non_aggression(&w, ger, pol), Err(NapBreakRefusal::NoPact));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_pact_between_countries_that_do_not_touch_cannot_be_broken() {
    let Some((mut w, ger, _, _)) = world() else { return };
    let far = (0..w.st.n_countries as u16).find(|&c| c != ger && w.alive[c as usize] && w.st.tags[c as usize] == "USA").unwrap();
    let signed = w.day;
    assert!(crate::sim::non_aggression::sign_non_aggression(&mut w, ger, far));
    w.day = crate::sim::non_aggression::add_months(signed, 13);
    assert!(!border_forces(&w, ger, far).2);
    assert_eq!(crate::sim::non_aggression::can_break_non_aggression(&w, ger, far), Err(NapBreakRefusal::NoCommonBorder));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn requests_use_the_defines_term_and_record_the_signing_day() {
    let Some((mut w, ger, pol, _)) = world() else { return };
    w.session.human_country = Some(pol);
    w.day = 400;
    send_diplomatic_request(&mut w, ger, pol, RequestKind::NonAggression);
    respond_diplomatic_request(&mut w, pol, ger, RequestKind::NonAggression, true);
    assert_eq!(non_aggression_signed(&w, ger, pol), Some(400));
    assert_eq!(crate::diplomacy::non_aggression_until(&w, ger, pol), Some(crate::sim::non_aggression::add_months(400, 48)));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_save_with_a_duplicate_or_backwards_pact_is_refused() {
    let Some((mut w, ger, pol, _)) = world() else { return };
    let path = crate::testkit::TempSave::new("nap");
    let loads = |w: &World| {
        let saved = w.clone();
        crate::sim::save_state::save_to(&saved, &path).unwrap();
        let mut loaded = w.clone();

        crate::sim::save_state::load_from(&mut loaded, &path).is_ok()
    };
    let (a, b) = (ger.min(pol), ger.max(pol));
    w.diplomacy.non_aggression = vec![(a, b, 5000, 100)];
    assert!(loads(&w));
    w.diplomacy.non_aggression = vec![(a, b, 5000, 100), (a, b, 6000, 200)];
    assert!(!loads(&w), "one pact per pair");
    w.diplomacy.non_aggression = vec![(a, b, 50, 100)];
    assert!(!loads(&w), "signed after it ends");
    w.diplomacy.non_aggression = vec![(b, a, 5000, 100)];
    assert!(!loads(&w), "the pair is stored sorted");
}

// --- The installed game's scripts. -------------------------------------------------------------

fn answer(w: &mut World, country: u16, id: &str, option: u16) {
    let e = w.st.events.index[id];
    assert_eq!(w.event_queue.player_events[country as usize].front().map(|p| p.0), Some(e), "expected {id}");
    let _ = crate::sim::world_commands::apply_commands(
        w,
        &[Command::Country(crate::sim::CountryCommand::EventChoice { owner: CountryId(country), option })],
    );
}

fn fire_queued(w: &mut World, country: u16, id: &str) {
    let e = w.st.events.index[id];
    let hour = w.event_queue.pending_hourly_events.iter().find(|p| p.1 == e && p.2 == country).expect("scripted hourly event").0;
    w.day = (hour / 24) as u32;
    fire_hourly_events(w, hour);
}

fn sign_mr_pact(w: &mut World, ger: u16, sov: u16) {
    w.focus.manual[ger as usize] = true;
    w.focus.manual[sov as usize] = true;
    let tree = w.st.focus_tree[ger as usize].unwrap();
    w.focus.done[ger as usize] = vec![false; w.st.focus.trees[tree].focuses.len()];
    complete_focus_by_id(w, ger, "GER_molotov_ribbentrop_pact");
    fire_queued(w, sov, "germany.11");
    answer(w, sov, "germany.11", 0);
    fire_queued(w, ger, "germany.12");
    answer(w, ger, "germany.12", 0);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn the_molotov_ribbentrop_events_sign_a_real_pact_and_the_partition_refusal_ends_it() {
    let Some((mut w, ger, pol, sov)) = world() else { return };
    assert_eq!(has(&w, ger, sov), Some(false));
    sign_mr_pact(&mut w, ger, sov);
    // germany.12.a: `diplomatic_relation = { country = SOV relation = non_aggression_pact }`.
    assert_eq!((has(&w, ger, sov), has(&w, sov, ger)), (Some(true), Some(true)));
    assert_eq!(
        crate::diplomacy::non_aggression_until(&w, ger, sov),
        Some(crate::sim::non_aggression::add_months(non_aggression_signed(&w, ger, sov).unwrap(), 48))
    );
    // The pact holds the Germans back from the Soviets whatever their war goals.
    w.statecraft.war_goals.wargoals[ger as usize].push(sov);
    declare_war(&mut w, CountryId(ger), CountryId(sov));
    assert!(!w.wars.at_war(ger, sov));
    // Conquer Poland, and refuse the partition: germany.14.b dissolves the pact.
    w.wars.declare(ger, pol);
    for i in 0..w.st.states.len() {
        if w.state_owner[i] == pol {
            for &p in &w.st.states[i].provinces {
                if w.st.is_land(p as usize) {
                    w.controller[p as usize] = aoww_types::CountryId(ger);
                }
            }
        }
    }
    check_capitulations(&mut w);
    assert!(!w.alive[pol as usize]);
    let e = w.st.events.index["germany.14"];
    for _ in 0..128 {
        w.day += 1;
        roll_random_events(&mut w);
        w.event_queue.pending_events.retain(|p| p.1 == e && p.2 == ger);
        if !w.event_queue.pending_events.is_empty() {
            break;
        }
    }
    assert!(!w.event_queue.pending_events.is_empty(), "germany.14 is offered");
    fire_events(&mut w);
    assert_eq!(has(&w, ger, sov), Some(true), "still in force before the choice");
    answer(&mut w, ger, "germany.14", 1);
    assert_eq!((has(&w, ger, sov), has(&w, sov, ger)), (Some(false), Some(false)), "germany.14.b ends it");
    assert!(w.diplomacy.non_aggression.is_empty());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn an_event_that_tests_the_pact_before_ending_it_now_sees_the_real_pact() {
    let Some((mut w, ger, pol, _)) = world() else { return };
    // germany.88.a ends Poland's pact with Germany only `limit = { POL = { has_non_aggression_pact_with = GER } }`.
    w.focus.manual[ger as usize] = true;
    pact(&mut w, ger, pol, "non_aggression_pact", true);
    crate::script::effect_dispatch::run_effects(&mut w, &script("country_event = { id = germany.88 }"), ger);
    fire_queued(&mut w, ger, "germany.88");
    answer(&mut w, ger, "germany.88", 0);
    assert_eq!((has(&w, ger, pol), has(&w, pol, ger)), (Some(false), Some(false)));
    // A truce would not have counted: with only a truce the event leaves the (absent) pact alone.
    let until = w.day + 100;
    aoww_sim_politics::peace::lifecycle::add_truce(&mut w, ger, pol, until);
    crate::script::effect_dispatch::run_effects(&mut w, &script("country_event = { id = germany.88 }"), ger);
    fire_queued(&mut w, ger, "germany.88");
    answer(&mut w, ger, "germany.88", 0);
    assert!(w.diplomacy.non_aggression.is_empty() && !w.diplomacy.truces.is_empty());
}
