//! Bounded election scheduling, script, source and independent byte-layout checks.
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::testkit::scenarios::initialize_elections;
use aoww_core::testkit::scenarios::tick_elections;
use std::sync::Arc;

use aoww_core::testkit::script;
fn fixture() -> World {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).on_actions).actions.insert(
        "on_new_term_election".into(),
        aoww_core::on_actions::OnActionDef {
            effects: vec![script("add_to_variable = { terms = 1 } FROM = { set_country_flag = same_country }")],
            ..Default::default()
        },
    );
    let st = Arc::make_mut(&mut w.st);
    st.initial_elections[0] =
        Some(aoww_core::game_data::CountryElections { allowed: true, frequency_months: Some(48), last_election: Some((1932, 5, 1)) });
    initialize_elections(&mut w);
    w
}
use aoww_core::testkit::encode_world_with_header as encode;
fn load(w: &mut World, bytes: &[u8]) -> Result<(), String> {
    let path = aoww_core::testkit::TempSave::new("election");
    std::fs::write(&path, aoww_core::testkit::scenarios::seal(bytes.to_vec())).unwrap();
    let result = aoww_core::sim::save_state::load_from(w, &path);
    result.map_err(String::from)
}
fn run(w: &mut World, text: &str) {
    aoww_core::script::effect_dispatch::run_effects(w, &script(text), 0);
}

#[test]
fn elections_script_updates_are_partial_and_hold_targets_the_named_country() {
    let mut w = fixture();
    run(&mut w, "set_politics = { elections_allowed = no }");
    assert!(!w.countries.elections[0].allowed);
    assert_eq!(w.countries.elections[0].frequency_months, 48);
    w.day = aoww_core::sim::world_day::day_of((1936, 5, 1));
    tick_elections(&mut w);
    assert!(!w.script_vars.country_vars[0].contains_key("terms"));
    run(&mut w, "set_politics = { elections_allowed = yes }");
    assert_eq!(w.countries.elections[0].next_day, aoww_core::sim::world_day::day_of((1940, 5, 1)), "resuming skips missed terms");
    run(&mut w, "set_politics = { election_frequency = 12 }");
    assert_eq!(w.countries.elections[0].year, 1932);
    assert_eq!(w.countries.elections[0].next_day, aoww_core::sim::world_day::day_of((1937, 5, 1)));
    run(&mut w, "set_politics = { last_election = \"1936.7.1\" }");
    assert_eq!(w.countries.elections[0].next_day, aoww_core::sim::world_day::day_of((1936, 7, 1)));
    run(&mut w, "set_politics = { ruling_party = neutrality }");
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_elections = yes"), 0), Some(true));
    run(&mut w, "hold_election = POL");
    assert!(!w.script_vars.country_vars[0].contains_key("terms"));
    assert_eq!(w.script_vars.country_vars[1]["terms"], 1.0);
    assert!(w.script_vars.flags[1].contains("same_country"));
    assert_eq!(w.countries.elections[1].next_day, u32::MAX, "manual election invents no cadence");
}
#[test]
fn elections_disabled_dead_and_missing_cadence_never_schedule() {
    let mut w = fixture();
    w.day = aoww_core::sim::world_day::day_of((1936, 5, 1));
    w.alive[0] = false;
    tick_elections(&mut w);
    assert!(!w.script_vars.country_vars[0].contains_key("terms"));
    w.alive[0] = true;
    w.countries.elections[0].allowed = false;
    tick_elections(&mut w);
    assert!(!w.script_vars.country_vars[0].contains_key("terms"));
    w.countries.elections[0].frequency_months = 0;
    aoww_core::testkit::scenarios::reschedule_election(&mut w.countries.elections[0], w.day);
    w.countries.elections[0].allowed = true;
    tick_elections(&mut w);
    assert!(!w.script_vars.country_vars[0].contains_key("terms"));
    assert_eq!(w.countries.elections[0].next_day, u32::MAX);
}
#[test]
fn elections_initial_day_and_calendar_overflow_have_no_replayed_terms() {
    let mut w = fixture();
    run(&mut w, "set_politics = { last_election = \"1936.1.1\" election_frequency = 1 }");
    tick_elections(&mut w);
    assert!(!w.script_vars.country_vars[0].contains_key("terms"));
    assert_eq!(w.countries.elections[0].next_day, 31);
    assert_eq!(aoww_core::testkit::scenarios::next_election_day(u32::MAX, 1, u32::MAX), u32::MAX);
    assert_eq!(aoww_core::testkit::scenarios::next_election_day(u32::MAX - 1, 1, u32::MAX), u32::MAX);
    assert_eq!(aoww_core::testkit::scenarios::initial_election_anchor(Some((u32::MAX, 1, 1)), 48), None);
    assert_eq!(aoww_core::testkit::scenarios::initial_election_anchor(Some((1936, 2, 31)), 48), Some(58));
    run(&mut w, "set_politics = { election_frequency = 1.5 last_election = \"1936.1.1.extra\" }");
    assert_eq!(w.countries.elections[0].frequency_months, 1);
}
#[test]
fn elections_corrupt_dates_clocks_and_counts_are_rejected_atomically() {
    let mut w = fixture();
    let bytes = encode(&w).unwrap();
    let before = aoww_core::sim::world_day::checksum(&w);
    // Literal count plus two fixed 21-byte records; corrupt the first record's calendar/clock.
    let start = bytes.len() - 42;
    for (offset, value) in [(start + 9, 13u32), (start + 17, 121u32), (start - 4, 1u32)] {
        let mut bad = bytes.clone();
        bad[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        assert!(load(&mut w, &bad).is_err());
        assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    }
    let mut other = w.clone();
    other.countries.elections[0].allowed = false;
    assert_ne!(aoww_core::sim::world_day::checksum(&other), before, "disabled settings are still persistent state");
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn elections_native_world_first_terms_and_script_trigger_use_history() {
    let (mut w, data) = aoww_core::testkit::real_world(WarMode::None).expect("real data required");
    let fra = data.tag("FRA").unwrap() as usize;
    let usa = data.tag("USA").unwrap() as usize;
    let mex = data.tag("MEX").unwrap() as usize;
    let tur = data.tag("TUR").unwrap() as usize;
    assert_eq!(w.countries.elections[fra].next_day, aoww_core::sim::world_day::day_of((1936, 5, 1)));
    assert_eq!(w.countries.elections[usa].next_day, aoww_core::sim::world_day::day_of((1936, 11, 8)));
    assert_eq!(w.countries.elections[mex].next_day, aoww_core::sim::world_day::day_of((1940, 7, 1)));
    assert!(w.countries.elections[tur].allowed);
    assert_eq!(w.countries.elections[tur].next_day, u32::MAX);
    let hun = data.tag("HUN").unwrap();
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_elections = yes"), hun), Some(true));
    assert_ne!(w.politics.ideology[hun as usize], aoww_core::country_ai::Ideology::Democratic);
    assert!(w.st.on_actions.get("on_new_term_election").unwrap().random_events.len() >= 7);
    // Controlled component check, not a 120-day simulation.
    w.day = aoww_core::sim::world_day::day_of((1936, 5, 1));
    tick_elections(&mut w);
    assert_eq!(w.countries.elections[fra].next_day, aoww_core::sim::world_day::day_of((1940, 5, 1)));
}
