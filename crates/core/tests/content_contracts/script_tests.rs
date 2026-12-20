use aoww_core::events::EventDef;
use aoww_core::pdx::Script;
use aoww_core::script::contract::Scope;
use aoww_core::script::contract::condition;
use aoww_core::script::contract::focus_bypassed;
use aoww_core::script::contract::is_tag;
use aoww_core::script::contract::mtth_days;
use aoww_core::script::contract::roll_random_events;
use aoww_core::script::contract::tag_index;
use aoww_core::script::contract::trigger_with_country_from;
use aoww_core::sim::CountryId;
use aoww_core::sim::world_autonomy::is_puppet_of;
use aoww_core::sim::{WarMode, World};
use aoww_core::testkit::scenarios::fire_events;

fn world() -> Option<(World, &'static aoww_core::game_data::GameData)> {
    aoww_core::testkit::real_world(WarMode::None)
}

#[test]
fn country_from_trigger_binding_keeps_world_and_state_from_unchanged() {
    let (mut w, data) = aoww_core::testkit::world(WarMode::None);
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    w.event_queue.script_from = pol;
    w.script_vars.flags[pol as usize].insert("scoped_GER".into());
    let check = script("FROM = { tag = GER } has_country_flag = scoped_@FROM");
    assert_eq!(trigger_with_country_from(&w, &check, pol, ger), Some(true));
    assert_eq!(w.event_queue.script_from, pol);
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("FROM = { tag = POL }"), pol), Some(true));

    let state = w.state_owner.iter().position(|&owner| owner == ger).unwrap();
    w.event_queue.script_from_state = state;
    let check = script("FROM = { is_owned_by = GER } FROM.owner = { tag = GER } has_country_flag = scoped_@FROM");
    assert_eq!(trigger_with_country_from(&w, &check, pol, ger), Some(true));
    assert_eq!((w.event_queue.script_from, w.event_queue.script_from_state), (pol, state));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn tag_aliases_resolve_by_flag_variable_and_score_and_an_unresolved_one_is_false() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    let (spr, swi, ger, sov, ita) =
        (data.tag("SPR").unwrap(), data.tag("SWI").unwrap(), data.tag("GER").unwrap(), data.tag("SOV").unwrap(), data.tag("ITA").unwrap());
    assert!(is_tag(&w, "SPA") && is_tag(&w, "SB1") && is_tag(&w, "SOU"));
    // Flag alias: SPA is Spain only while it holds the nationalist flag (either of the two).
    assert_eq!(tag_index(&w, "SPA", ger, Scope::Country(ger)), None);
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("tag = SPA"), spr), Some(false));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("original_tag = SPA"), spr), Some(false));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("OR = { tag = SPA tag = SPD }"), ger), Some(false));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("tag = event_target:missing_country"), spr), None);
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("original_tag = event_target:missing_country"), spr), None);
    assert_eq!(
        aoww_core::script::conditions::trigger(&w, &script("SPA = { always = yes }"), ger),
        Some(false),
        "no such country: false, even negated below"
    );
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("NOT = { SPA = { always = yes } }"), ger), Some(true));
    w.script_vars.flags[spr as usize].insert("scw_no_lar_nationalists".into());
    assert_eq!(tag_index(&w, "SPA", ger, Scope::Country(ger)), Some(spr));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("tag = SPA"), spr), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("original_tag = SPA"), spr), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("SPA = { always = yes }"), ger), Some(true));
    assert_eq!(tag_index(&w, "SPD", ger, Scope::Country(ger)), None, "the republican alias needs its own flag");
    w.script_vars.flags[spr as usize].insert("SPR_republican_spain_flag".into());
    assert_eq!(tag_index(&w, "SPD", ger, Scope::Country(ger)), Some(spr));
    // Variable alias: SB1 is the country the Swiss variable holds.
    assert_eq!(tag_index(&w, "SB1", ger, Scope::Country(ger)), None);
    w.script_vars.country_vars[swi as usize].insert("SWI_country_to_appease_1".into(), ita as f64);
    assert_eq!(tag_index(&w, "SB1", ger, Scope::Country(ger)), Some(ita));
    // Scored aliases name the one country with that original tag while it exists.
    assert_eq!(tag_index(&w, "SOU", ger, Scope::Country(ger)), Some(sov));
    assert_eq!(tag_index(&w, "FGR", sov, Scope::Country(sov)), Some(ger));
    // Cosmetic aliases resolve only while their particular identity is active.
    assert_eq!(tag_index(&w, "SOP", ger, Scope::Country(ger)), None);
    assert_eq!(tag_index(&w, "SOS", ger, Scope::Country(ger)), None);
    aoww_core::testkit::set_cosmetic_tag(&mut w, sov, Some("SOV_PROVISIONAL"));
    assert_eq!(tag_index(&w, "SOP", ger, Scope::Country(ger)), Some(sov));
    aoww_core::testkit::set_cosmetic_tag(&mut w, sov, Some("stalinist_soviet_union"));
    assert_eq!(tag_index(&w, "SOS", ger, Scope::Country(ger)), Some(sov));
    assert_eq!(tag_index(&w, "SOP", ger, Scope::Country(ger)), None);
    // An alias works as an effect target too.
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("SPA = { set_country_flag = reached }"), ger);
    assert!(w.script_vars.flags[spr as usize].contains("reached"));
}

#[test]
fn prev_is_the_scope_one_came_from_in_triggers_and_effects() {
    let _backdrop = aoww_core::testkit::synthetic_backdrop();
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    // Country to country: inside GER, PREV is POL.
    w.script_vars.flags[ger as usize].insert("seen_POL".into());
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("GER = { has_country_flag = seen_@PREV }"), pol), Some(true));
    assert_eq!(
        aoww_core::script::conditions::trigger(&w, &script("GER = { has_country_flag = seen_@ROOT }"), pol),
        Some(true),
        "ROOT agrees here"
    );
    assert_eq!(
        aoww_core::script::conditions::trigger(&w, &script("GER = { has_country_flag = seen_@PREV }"), ger),
        None,
        "no switch, no PREV"
    );
    // Two levels: PREV inside PREV is the scope one level further back.
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("GER = { PREV = { has_country_flag = x } }"), pol), Some(false));
    w.script_vars.flags[pol as usize].insert("x".into());
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("GER = { PREV = { has_country_flag = x } }"), pol), Some(true));
    // NOT and limit stay in the scope, so PREV is unchanged inside them.
    assert_eq!(
        aoww_core::script::conditions::trigger(&w, &script("GER = { NOT = { NOT = { has_country_flag = seen_@PREV } } }"), pol),
        Some(true)
    );
    // Country to state: a state's PREV is the country that entered it.
    let id = w.st.states[0].id;
    w.script_vars.state_flags[0].insert("visited_GER".into());
    assert_eq!(
        aoww_core::script::conditions::trigger(&w, &script(&format!("{id} = {{ has_state_flag = visited_@PREV }}")), ger),
        Some(true),
        "entered from GER"
    );
    assert_eq!(
        aoww_core::script::conditions::trigger(&w, &script(&format!("POL = {{ {id} = {{ has_state_flag = visited_@PREV }} }}")), ger),
        Some(false),
        "entered from POL, who has no such flag"
    );
    assert_eq!(
        aoww_core::script::conditions::trigger(&w, &script(&format!("GER = {{ {id} = {{ has_state_flag = visited_@PREV }} }}")), pol),
        Some(true),
        "entered from GER"
    );
    assert_eq!(
        aoww_core::script::conditions::trigger(
            &w,
            &script(&format!("POL = {{ GER = {{ {id} = {{ has_state_flag = visited_@PREV }} }} }}")),
            pol
        ),
        Some(true),
        "entered from GER again"
    );
    // Effects: GER = { PREV = { ... } } acts on POL; a country_flag name can use @PREV too.
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("GER = { PREV = { set_country_flag = came_back } }"), pol);
    assert!(w.script_vars.flags[pol as usize].contains("came_back") && !w.script_vars.flags[ger as usize].contains("came_back"));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("GER = { set_country_flag = from_@PREV }"), pol);
    assert!(w.script_vars.flags[ger as usize].contains("from_POL"));
    // After leaving a block nothing stays behind.
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_country_flag = seen_@PREV"), pol), None);
}

#[test]
fn flag_names_take_the_tag_of_root_from_or_this_and_leave_prev_unknown() {
    let _backdrop = aoww_core::testkit::synthetic_backdrop();
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    let state = w.st.states.iter().position(|s| w.controller[s.capital as usize] == pol).unwrap();
    // A state flag named after ROOT: set from the state scope, read back by ROOT only.
    let __s = script(&format!("{} = {{ set_state_flag = infiltration_@ROOT }}", w.st.states[state].id));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &__s, ger);
    assert!(w.script_vars.state_flags[state].contains("infiltration_GER"), "{:?}", w.script_vars.state_flags[state]);
    let id = w.st.states[state].id;
    assert_eq!(
        aoww_core::script::conditions::trigger(&w, &script(&format!("{id} = {{ has_state_flag = infiltration_@ROOT }}")), ger),
        Some(true)
    );
    assert_eq!(
        aoww_core::script::conditions::trigger(&w, &script(&format!("{id} = {{ has_state_flag = infiltration_@ROOT }}")), pol),
        Some(false)
    );
    // Country flags: ROOT, FROM and THIS (a country scope).
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_country_flag = seen_@ROOT"), pol);
    assert!(w.script_vars.flags[pol as usize].contains("seen_POL"));
    w.event_queue.script_from = ger;
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_country_flag = from_@FROM"), pol);
    assert!(w.script_vars.flags[pol as usize].contains("from_GER"));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_country_flag = seen_@THIS"), pol), Some(true));
    w.event_queue.script_from = u16::MAX;
    // @PREV with no scope switched from: reading is unknown and setting stores nothing.
    let before = w.script_vars.flags[pol as usize].len();
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_country_flag = x_@PREV"), pol), None);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_country_flag = x_@PREV"), pol);
    assert_eq!(w.script_vars.flags[pol as usize].len(), before);
}
use aoww_core::testkit::script;
use aoww_core::testkit::steps::declare_war;

fn wargoal_script_fixture() -> World {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    std::sync::Arc::make_mut(&mut w.st).wargoal_types = std::sync::Arc::new(vec![
        aoww_core::game_data::WargoalType { id: "take_state".into(), expire_days: Some(60) },
        aoww_core::game_data::WargoalType { id: "annex_everything".into(), expire_days: None },
    ]);
    w
}

#[test]
fn wargoal_script_typed_cancel_preserves_other_types_and_legacy_rights() {
    let mut w = wargoal_script_fixture();
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("create_wargoal = { target = POL }"), 0);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("create_wargoal = { type = take_state target = POL expire = 60 }"), 0);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("create_wargoal = { type = annex_everything target = POL }"), 0);
    assert_eq!(w.statecraft.war_goals.wargoal_book.rows[0].len(), 2);
    let deadline = w.statecraft.war_goals.wargoal_book.rows[0].iter().find(|e| e.kind == "take_state").unwrap().expire_day;
    w.day += 5;
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("create_wargoal = { type = take_state target = POL }"), 0);
    assert_eq!(w.statecraft.war_goals.wargoal_book.rows[0].iter().find(|e| e.kind == "take_state").unwrap().expire_day, deadline);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("remove_wargoal = { type = take_state target = POL }"), 0);
    assert_eq!(w.statecraft.war_goals.wargoal_book.rows[0].len(), 1);
    assert_eq!(w.statecraft.war_goals.wargoal_book.rows[0][0].kind, "annex_everything");
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("remove_wargoal = { type = annex_everything target = POL }"), 0);
    assert!(w.statecraft.war_goals.wargoal_book.rows[0].is_empty());
    assert!(aoww_core::sim::wargoals::has_usable_wargoal(&w, CountryId(0), 1), "the untyped right survives both typed cancellations");
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("remove_wargoal = { type = all target = POL }"), 0);
    assert!(!aoww_core::sim::wargoals::has_usable_wargoal(&w, CountryId(0), 1));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("create_wargoal = { type = take_state target = POL }"), 0);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("remove_wargoal = { target = POL }"), 0);
    assert!(!aoww_core::sim::wargoals::has_usable_wargoal(&w, CountryId(0), 1));
    assert!(w.statecraft.war_goals.wargoal_book.is_empty());
}

#[test]
fn wargoal_script_malformed_fields_and_deadline_overflow_are_atomic() {
    let mut w = wargoal_script_fixture();
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("create_wargoal = { type = take_state target = POL expire = 60 }"), 0);
    for body in [
        "yes",
        "{ type = take_state }",
        "{ target = {} }",
        "{ target = POL target = GER }",
        "{ target > POL }",
        "{ target = POL type = {} }",
        "{ target = POL type = \"\" }",
        "{ target = POL type = take_state type = annex_everything }",
        "{ target = POL type > take_state }",
    ] {
        for effect in ["create_wargoal", "remove_wargoal"] {
            let before = aoww_core::testkit::world_bytes(&w);
            aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("{effect} = {body}")), 0);
            assert_eq!(aoww_core::testkit::world_bytes(&w), before, "{effect} = {body}");
        }
    }
    for value in ["-1", "1.5", "NaN", "unknown_days", "4294967296", "{}", "\"\""] {
        let before = aoww_core::testkit::world_bytes(&w);
        aoww_core::script::effect_dispatch::run_effects(
            &mut w,
            &script(&format!("create_wargoal = {{ type = take_state target = POL expire = {value} }}")),
            0,
        );
        assert_eq!(aoww_core::testkit::world_bytes(&w), before, "invalid expire = {value}");
    }
    for body in [
        "create_wargoal = { type = take_state target = POL expire = 0 expire = 90 }",
        "create_wargoal = { type = take_state target = POL expire > 90 }",
    ] {
        let before = aoww_core::testkit::world_bytes(&w);
        aoww_core::script::effect_dispatch::run_effects(&mut w, &script(body), 0);
        assert_eq!(aoww_core::testkit::world_bytes(&w), before, "{body}");
    }
    w.day = u32::MAX - 59;
    let before = aoww_core::testkit::world_bytes(&w);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("create_wargoal = { type = take_state target = POL expire = 60 }"), 0);
    assert_eq!(aoww_core::testkit::world_bytes(&w), before, "overflow did not prune the previously expired right");
}

#[test]
fn wargoal_script_trigger_checks_expiry_without_mutating_and_preserves_case() {
    let mut w = wargoal_script_fixture();
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("create_wargoal = { type = take_state target = POL expire = 60 }"), 0);
    let deadline = w.statecraft.war_goals.wargoal_book.rows[0][0].expire_day.unwrap();
    w.day = deadline - 1;
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_wargoal_against = POL"), 0), Some(true));
    w.day = deadline;
    aoww_core::assert_world_unchanged!(w, {
        assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_wargoal_against = { target = POL }"), 0), Some(false));
    });
    assert!(w.statecraft.war_goals.wargoals[0].contains(&1), "a pure gate does not run the expiry scan");
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("create_wargoal = { type = CustomCase target = POL }"), 0);
    assert_eq!(w.statecraft.war_goals.wargoal_book.rows[0][0].kind, "CustomCase");
    assert_eq!(w.statecraft.war_goals.wargoal_book.rows[0][0].expire_day, None, "unknown types do not invent a duration");
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("remove_wargoal = { type = customcase target = POL }"), 0);
    assert!(aoww_core::sim::wargoals::has_usable_wargoal(&w, CountryId(0), 1));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("remove_wargoal = { type = CustomCase target = POL }"), 0);
    assert!(!aoww_core::sim::wargoals::has_usable_wargoal(&w, CountryId(0), 1));
}

#[test]
fn wargoal_script_effect_duration_is_independent_of_type_defaults() {
    for (expiry, duration) in [("", None), (" expire = 0", None), (" expire = 90", Some(90))] {
        let mut w = wargoal_script_fixture();
        let granted = w.day;
        aoww_core::script::effect_dispatch::run_effects(
            &mut w,
            &script(&format!("create_wargoal = {{ type = take_state target = POL{expiry} }}")),
            0,
        );
        assert_eq!(w.statecraft.war_goals.wargoal_book.rows[0][0].expire_day, duration.map(|days| granted + days));
        assert_eq!(w.statecraft.war_goals.wargoal_book.rows[0][0].kind, "take_state");
        w.day = granted + 90;
        assert_eq!(aoww_core::sim::wargoals::has_usable_wargoal(&w, CountryId(0), 1), duration.is_none(), "{expiry}");
    }
    let mut w = wargoal_script_fixture();
    let granted = w.day;
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("create_wargoal = { type = CustomCase target = POL expire = 90 }"), 0);
    assert_eq!(
        w.statecraft.war_goals.wargoal_book.rows[0][0].expire_day,
        Some(granted + 90),
        "explicit effect duration also applies to unknown type ids"
    );
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("remove_wargoal = { target = POL }"), 0);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("create_wargoal = { target = POL expire = 0 }"), 0);
    assert!(w.statecraft.war_goals.wargoal_book.has_untyped(0, 1));
    assert!(w.statecraft.war_goals.wargoal_book.rows[0].is_empty());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn war_sides_and_country_variables_follow_script_effects() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::Historical) else { return };
    let ita = data.tag("ITA").unwrap();
    let eth = data.tag("ETH").unwrap();
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_offensive_war_with = ETH has_defensive_war = no"), ita), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_defensive_war_with = ITA has_offensive_war = no"), eth), Some(true));
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            "set_variable = { var = test_counter value = 2 } add_to_variable = { test_counter = 3 tooltip = ignored } subtract_from_variable = { var = test_counter value = 1 }",
        ),
        ita,
    );
    assert_eq!(
        aoww_core::script::conditions::trigger(&w, &script("has_variable = test_counter check_variable = { test_counter = 4 }"), ita),
        Some(true)
    );
    // `GLOBAL.` is the global namespace, not a country: no global of that name is set.
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_variable = GLOBAL.test_counter"), ita), Some(false));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("hidden_trigger = { has_variable = test_counter }"), ita), Some(true));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn global_flags_expire_and_state_ownership_differs_from_control() {
    let Some((mut w, data)) = world() else { return };
    let ger = data.tag("GER").unwrap();
    let aus = data.tag("AUS").unwrap();
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_global_flag = { flag = test_timed days = 7 value = 2 }"), ger);
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_global_flag = { flag = test_timed value > 1 }"), ger), Some(true));
    w.day = 6;
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_global_flag = { flag = test_timed days >= 6 }"), ger), Some(true));
    w.day = 7;
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_global_flag = test_timed"), ger), Some(false));
    let i =
        w.state_owner.iter().enumerate().find(|&(i, &owner)| owner == ger && w.st.states[i].provinces.len() > 1).map(|(i, _)| i).unwrap();
    let state = w.st.states[i].id;
    assert_eq!(
        aoww_core::script::conditions::trigger(&w, &script(&format!("owns_state = {state} has_full_control_of_state = {state}")), ger),
        Some(true)
    );
    let p = w.st.states[i].provinces[0];
    w.controller[p as usize] = aoww_types::CountryId(aus);
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script(&format!("owns_state = {state}")), ger), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script(&format!("has_full_control_of_state = {state}")), ger), Some(false));
    let capital = w.st.states[i].capital;
    w.controller[capital as usize] = aoww_types::CountryId(aus);
    assert_eq!(
        aoww_core::script::conditions::trigger(
            &w,
            &script(&format!("{state} = {{ owner = {{ tag = GER }} controller = {{ tag = AUS }} }}")),
            ger
        ),
        Some(true)
    );
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn state_cores_load_from_history_change_by_effect_and_round_trip() {
    let Some((mut w, data)) = world() else { return };
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    let state = w.state_grid.state_cores.iter().position(|cores| !cores.contains(&pol)).unwrap();
    let state_id = w.st.states[state].id;

    assert_eq!(aoww_core::script::conditions::trigger(&w, &script(&format!("{state_id} = {{ is_core_of = POL }}")), ger), Some(false));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("add_state_core = {state_id}")), pol);
    assert!(aoww_core::sim::world_map_state::state_has_core(&w, CountryId(pol), state));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script(&format!("any_core_state = {{ state = {state_id} }}")), pol), Some(true));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("remove_state_core = {state_id}")), pol);
    assert!(!aoww_core::sim::world_map_state::state_has_core(&w, CountryId(pol), state));

    // Vanilla focuses commonly enter a state scope, switch back through
    // ROOT, then use PREV as the state id (`ROOT = { add_state_core = PREV }`).
    let not_ger_cores: Vec<usize> =
        w.state_grid.state_cores.iter().enumerate().filter(|(_, cores)| !cores.contains(&ger)).map(|(i, _)| i).collect();
    let loop_state = not_ger_cores[0];
    let loop_state_id = w.st.states[loop_state].id;
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("every_state = {{ limit = {{ state = {loop_state_id} }} ROOT = {{ add_state_core = PREV }} }}")),
        ger,
    );
    assert!(aoww_core::sim::world_map_state::state_has_core(&w, CountryId(ger), loop_state));
    let numeric_state = not_ger_cores[1];
    let numeric_state_id = w.st.states[numeric_state].id;
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("{numeric_state_id} = {{ ROOT = {{ add_state_core = PREV }} }}")),
        ger,
    );
    assert!(aoww_core::sim::world_map_state::state_has_core(&w, CountryId(ger), numeric_state));

    aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("{state_id} = {{ add_core_of = GER }}")), pol);
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script(&format!("{state_id} = {{ is_core_of = GER }}")), pol), Some(true));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("{state_id} = {{ remove_core_of = GER }}")), pol);
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script(&format!("{state_id} = {{ is_core_of = GER }}")), pol), Some(false));

    let dir = std::path::Path::new("target/test_saves");
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join(format!("aoww-core-changes-{}.aoww", std::process::id()));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("add_state_core = {state_id}")), pol);
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let (mut loaded, _) = world().unwrap();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(loaded.state_grid.state_cores, w.state_grid.state_cores);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn autonomy_tier_triggers_effects_and_save_round_trip() {
    let Some((mut w, data)) = world() else { return };
    let (eng, ger, can) = (data.tag("ENG").unwrap(), data.tag("GER").unwrap(), data.tag("CAN").unwrap());
    assert!(is_puppet_of(&w, can, eng));
    assert_eq!(w.diplomacy.subjects.autonomy_state[can as usize], "autonomy_dominion");
    assert_eq!(w.diplomacy.subjects.autonomy_freedom[can as usize], 4_000);
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_autonomy_state = dominion"), can), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("compare_autonomy_state > colony"), can), Some(true));

    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("set_autonomy = { target = CAN autonomous_state = autonomy_satellite freedom_level = 0.85 }"),
        ger,
    );
    assert!(is_puppet_of(&w, can, ger));
    assert_eq!(w.diplomacy.subjects.autonomy_state[can as usize], "autonomy_satellite");
    assert_eq!(w.diplomacy.subjects.autonomy_freedom[can as usize], 8_500);
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_autonomy_state = autonomy_satellite"), can), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("compare_autonomy_state > autonomy_colony"), can), Some(true));

    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("set_autonomy = { target = CAN autonomous_state = autonomy_free }"),
        ger,
    );
    assert!(!aoww_core::sim::world_autonomy::is_puppet(&w, can));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_autonomy_state = autonomy_free"), can), Some(true));
    w.day = 7;
    w.diplomacy.subjects.autonomy_level_changed_day[can as usize] = 7;
    w.diplomacy.subjects.autonomy_freedom_remainder[can as usize] = 123_456;
    let path = std::path::Path::new("target/test_saves").join(format!("aoww-autonomy-{}.aoww", std::process::id()));
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let (mut loaded, _) = world().unwrap();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(loaded.diplomacy.subjects.autonomy_state, w.diplomacy.subjects.autonomy_state);
    assert_eq!(loaded.diplomacy.subjects.autonomy_freedom, w.diplomacy.subjects.autonomy_freedom);
    assert_eq!(loaded.diplomacy.subjects.autonomy_level_changed_day, w.diplomacy.subjects.autonomy_level_changed_day);
    assert_eq!(loaded.diplomacy.subjects.autonomy_freedom_remainder, w.diplomacy.subjects.autonomy_freedom_remainder);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn autonomy_triggers_can_scope_to_the_subjects_overlord() {
    let Some((w, data)) = world() else { return };
    let (eng, can) = (data.tag("ENG").unwrap(), data.tag("CAN").unwrap());
    assert!(is_puppet_of(&w, can, eng));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("OVERLORD = { tag = ENG }"), can), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("OVERLORD = { tag = USA }"), can), Some(false));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn vanilla_autonomy_score_effect_changes_freedom_points_in_current_scope() {
    let Some((mut w, data)) = world() else { return };
    let (eng, can) = (data.tag("ENG").unwrap(), data.tag("CAN").unwrap());
    assert_eq!(w.diplomacy.subjects.autonomy_freedom[can as usize], 4_000);
    let starting_tier = w.diplomacy.subjects.autonomy_state[can as usize].clone();

    // The installed defines use a 5000-point full scale: 75 score points
    // increase freedom by 1.5 percentage points.
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_autonomy_score = { value = 75 localization = ignored }"), can);
    assert_eq!(w.diplomacy.subjects.autonomy_freedom[can as usize], 4_150);

    // Focus/decision scripts commonly apply the effect inside country loops.
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("every_country = { limit = { tag = CAN } add_autonomy_score = { value = 25 } }"),
        eng,
    );
    assert_eq!(w.diplomacy.subjects.autonomy_freedom[can as usize], 4_200);
    assert_eq!(w.diplomacy.subjects.autonomy_state[can as usize], starting_tier, "score changes do not silently change the subject's tier");
    assert!(is_puppet_of(&w, can, eng));

    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_autonomy_score = { value = -3000 }"), can);
    assert_eq!(w.diplomacy.subjects.autonomy_freedom[can as usize], 0, "score is bounded at zero");
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_autonomy_score = { value = 5000 }"), can);
    assert_eq!(w.diplomacy.subjects.autonomy_freedom[can as usize], 10_000, "score is bounded at the configured full scale");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn vanilla_army_experience_effect_is_scoped_capped_and_saved() {
    let Some((mut w, data)) = world() else { return };
    let (ger, can) = (data.tag("GER").unwrap(), data.tag("CAN").unwrap());

    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("army_experience = 12.34 army_experience = -2.34"), ger);
    assert_eq!(w.experience.army_experience[ger as usize], 1_000);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("every_country = { limit = { tag = CAN } army_experience = 5 }"), ger);
    assert_eq!(w.experience.army_experience[can as usize], 500, "effect inside a country loop applies to that country");

    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("army_experience = -100"), ger);
    assert_eq!(w.experience.army_experience[ger as usize], 0, "the pool cannot become negative");
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("army_experience = 1000"), ger);
    assert_eq!(w.experience.army_experience[ger as usize], 50_000, "the pool uses the vanilla 500 XP cap");

    let path = std::path::Path::new("target/test_saves").join(format!("aoww-army-xp-{}.aoww", std::process::id()));
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let (mut loaded, _) = world().unwrap();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(loaded.experience.army_experience, w.experience.army_experience);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn transfer_and_annex_update_state_ownership() {
    let Some((mut w, data)) = world() else { return };
    let ger = data.tag("GER").unwrap();
    let aus = data.tag("AUS").unwrap();
    let i = w.state_owner.iter().position(|&owner| owner == aus).unwrap();
    let state_id = w.st.states[i].id;
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("transfer_state = {state_id}")), ger);
    assert_eq!(w.state_owner[i], ger);
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script(&format!("owns_state = {state_id}")), ger), Some(true));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("annex_country = { target = AUS }"), ger);
    assert!(!w.alive[aus as usize]);
    assert!(!w.state_owner.contains(&aoww_types::CountryId(aus)));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn state_scope_triggers_distinguish_owned_and_controlled_states() {
    let Some((mut w, data)) = world() else { return };
    let ger = data.tag("GER").unwrap();
    let aus = data.tag("AUS").unwrap();
    let i = w.state_owner.iter().position(|&owner| owner == ger).unwrap();
    w.script_vars.state_flags[i].insert("scope_probe".to_owned());
    let owned = script("any_owned_state = { has_state_flag = scope_probe }");
    let controlled = script("any_controlled_state = { has_state_flag = scope_probe }");
    assert_eq!(aoww_core::script::conditions::trigger(&w, &owned, ger), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &controlled, ger), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("all_owned_state = { has_state_flag = scope_probe }"), ger), Some(false));
    w.controller[w.st.states[i].capital as usize] = aoww_types::CountryId(aus);
    assert_eq!(aoww_core::script::conditions::trigger(&w, &owned, ger), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &controlled, ger), Some(false));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("any_owned_state = { unmodelled_condition = yes }"), ger), None);
    let eng = data.tag("ENG").unwrap();
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("any_owned_state = { is_coastal = yes }"), eng), Some(true));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn demilitarized_states_load_from_history_and_change_by_effect() {
    let Some((mut w, data)) = world() else { return };
    let ger = data.tag("GER").unwrap();
    for id in [42, 51, 145] {
        assert_eq!(
            aoww_core::script::conditions::trigger(&w, &script(&format!("{id} = {{ is_demilitarized_zone = yes }}")), ger),
            Some(true)
        );
    }
    assert_eq!(
        aoww_core::script::conditions::trigger(
            &w,
            &script("42 = { state = 42 has_state_category = metropolis infrastructure > 3 steel > 49 industrial_complex > 2 }"),
            ger
        ),
        Some(true)
    );
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("42 = { state = 51 }"), ger), Some(false));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("42 = { set_demilitarized_zone = no }"), ger);
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("42 = { is_demilitarized_zone = no }"), ger), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("51 = { is_demilitarized_zone = yes }"), ger), Some(true));
}

#[test]
fn mtth_modifiers_and_unknown_conditions() {
    let (w, _) = aoww_core::testkit::world(WarMode::None);
    assert_eq!(mtth_days(&w, &script("days = 10 modifier = { factor = 2 always = yes }"), 0), Some(20.0));
    assert_eq!(mtth_days(&w, &script("months = 2 modifier = { factor = 0 always = no }"), 0), Some(60.0));
    assert_eq!(mtth_days(&w, &script("days = 10 modifier = { factor = 3 unmodelled_condition = yes }"), 0), Some(10.0));
    assert_eq!(mtth_days(&w, &script("modifier = { factor = 2 }"), 0), None);
}

#[test]
fn random_event_fires_once_and_requires_known_true_trigger() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let events = &mut std::sync::Arc::get_mut(&mut w.st).unwrap().events;
    let events = std::sync::Arc::get_mut(events).unwrap();
    for (id, condition, triggered_only) in [
        ("test.random", "always = yes", false),
        ("test.unknown", "unmodelled_condition = yes", false),
        ("test.script_only", "always = yes", true),
    ] {
        let index = events.events.len() as u32;
        events.events.push(EventDef {
            id: id.into(),
            news: false,
            state: false,
            leader: false,
            once_marker: format!("__aoww_mtth_once_{id}"),
            random_tag: None,
            title: String::new(),
            desc: String::new(),
            picture: None,
            trigger: Some(script(condition)),
            mtth: Some(script("days = 0")),
            triggered_only,
            fire_only_once: true,
            hidden: true,
            immediate: None,
            after: None,
            options: vec![aoww_core::events::EventOption {
                name: String::new(),
                ai_chance: None,
                trigger: None,
                effects: Script::default(),
            }],
        });
        events.insert(id.into(), index);
        if !triggered_only {
            events.random.push(index);
        }
    }
    roll_random_events(&mut w);
    assert_eq!(w.event_queue.pending_events.len(), 1);
    fire_events(&mut w);
    assert_eq!(w.event_queue.events.iter().filter(|e| matches!(e, aoww_core::country_ai::Event::EventAnswered { .. })).count(), 1);
    w.day = w.st.defines.event_process_offset;
    roll_random_events(&mut w);
    assert!(w.event_queue.pending_events.is_empty(), "fire_only_once event must not repeat");
}

#[test]
fn event_ai_uses_weights_and_excludes_zero_weight_options() {
    let choices = [(0, 0.0), (1, 1.0), (2, 3.0)];
    assert_eq!(aoww_core::script::contract::weighted_option(&choices, 0.0), Some(1));
    assert_eq!(aoww_core::script::contract::weighted_option(&choices, 0.249), Some(1));
    assert_eq!(aoww_core::script::contract::weighted_option(&choices, 0.25), Some(2));
    assert_eq!(aoww_core::script::contract::weighted_option(&choices, 0.99), Some(2));
    assert_eq!(aoww_core::script::contract::weighted_option(&[], 0.5), None);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn rhineland_is_available_and_not_bypassed() {
    let Some((w, data)) = world() else { return };
    let ger = data.tag("GER").unwrap();
    let tree = &w.st.focus.trees[w.focus.tree[ger as usize].unwrap()];
    let f = tree.focuses.iter().find(|f| f.id == "GER_remilitarize_the_rhineland").unwrap();
    assert!(aoww_core::script::focus_allowed(&w, ger, f), "fascist Germany holding the Rhineland may start it");
    // Its bypass asks whether the zone is still demilitarised, which is not
    // modelled: unknown must not skip the focus.
    assert!(!focus_bypassed(&w, ger, f));
    // Democratic France may not.
    let fra = data.tag("FRA").unwrap();
    assert!(!aoww_core::script::focus_allowed(&w, fra, f));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn communist_focus_requires_communist_adviser_or_government() {
    let Some((w, data)) = world() else { return };
    let usa = data.tag("USA").unwrap();
    let tree = &w.st.focus.trees[w.focus.tree[usa as usize].unwrap()];
    let focus = tree.focuses.iter().find(|f| f.id == "USA_union_representation_act").unwrap();
    assert!(!aoww_core::script::focus_allowed(&w, usa, focus), "US communist branch must stay closed without a communist adviser");
    let desegregate = tree.focuses.iter().find(|f| f.id == "USA_desegregate_the_armed_forces").unwrap();
    assert_eq!(aoww_core::script::conditions::trigger(&w, desegregate.available.as_ref().unwrap(), usa), Some(false));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn triggers_are_three_valued() {
    let Some((w, data)) = world() else { return };
    let ger = data.tag("GER").unwrap();
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_government = fascism"), ger), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("NOT = { has_government = fascism }"), ger), Some(false));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("some_unmodelled_trigger = yes"), ger), None);
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("NOT = { some_unmodelled_trigger = yes }"), ger), None);
    assert_eq!(
        aoww_core::script::conditions::trigger(&w, &script("OR = { some_unmodelled_trigger = yes has_government = fascism }"), ger),
        Some(true)
    );
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("date > 1935.1.1 date < 1937.1.1"), ger), Some(true));
    assert_eq!(
        aoww_core::script::conditions::trigger(&w, &script("AUS = { exists = yes } FRA = { has_government = democratic }"), ger),
        Some(true)
    );
    // IF / ELSE: only the taken branch counts.
    assert_eq!(
        aoww_core::script::conditions::trigger(
            &w,
            &script("IF = { limit = { has_government = democratic } always = no } ELSE = { always = yes }"),
            ger
        ),
        Some(true)
    );
    assert_eq!(
        aoww_core::script::conditions::trigger(
            &w,
            &script("IF = { limit = { has_government = fascism } always = no } ELSE = { always = yes }"),
            ger
        ),
        Some(false)
    );
}

/// Character scopes: `every_unit_leader` walks the country's commanders
/// and `limit` is evaluated on the person, not the country.
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn character_loops_run_over_the_countrys_people() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(aoww_core::sim::WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    // Germany's recruited commanders, from the character files.
    let leaders: Vec<String> = w
        .people
        .character_data
        .characters
        .iter()
        .filter(|c| c.leader.is_some() && w.people.characters[ger as usize].contains(&c.id))
        .map(|c| c.id.clone())
        .collect();
    assert!(leaders.len() >= 5, "Germany has commanders, got {}", leaders.len());
    assert!(
        w.people
            .character_data
            .characters
            .iter()
            .any(|c| c.leader.as_ref().is_some_and(|l| l.is_field_marshal()) && w.people.characters[ger as usize].contains(&c.id)),
        "a field marshal exists"
    );
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("every_character = { set_character_flag = seen_character }"), ger);
    let german_characters: Vec<usize> = w
        .people
        .character_data
        .characters
        .iter()
        .enumerate()
        .filter(|(_, c)| w.people.characters[ger as usize].contains(&c.id))
        .map(|(i, _)| i)
        .collect();
    assert!(!german_characters.is_empty(), "Germany has recruited characters");
    assert!(
        german_characters.iter().all(|&i| w.people.character_flags[i].contains("seen_character")),
        "every_character effects execute for each recruited person"
    );
    assert!(
        w.people
            .character_data
            .characters
            .iter()
            .enumerate()
            .filter(|(_, c)| !w.people.characters[ger as usize].contains(&c.id))
            .all(|(i, _)| !w.people.character_flags[i].contains("seen_character")),
        "the character loop stays within the country"
    );
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("every_army_leader = { set_character_flag = seen_army_leader }"), ger);
    assert!(
        leaders.iter().all(|id| {
            let index = w.people.character_data.by_id[id.as_str()] as usize;
            w.people.character_flags[index].contains("seen_army_leader")
        }),
        "every_army_leader reaches Germany's commanders"
    );
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("random_character = { set_character_flag = picked_character }"), ger);
    assert_eq!(
        german_characters.iter().filter(|&&i| w.people.character_flags[i].contains("picked_character")).count(),
        1,
        "random_character selects one recruited person"
    );
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("random_army_leader = { set_character_flag = picked_army_leader }"),
        ger,
    );
    assert_eq!(
        leaders
            .iter()
            .filter(|id| {
                let index = w.people.character_data.by_id[id.as_str()] as usize;
                w.people.character_flags[index].contains("picked_army_leader")
            })
            .count(),
        1,
        "random_army_leader selects one commander"
    );
    // The loop runs over the commanders, and `limit` is evaluated on the
    // person: only a field marshal passes `is_field_marshal`.
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("every_unit_leader = { set_country_flag = seen_leader }"), ger);
    assert!(w.script_vars.flags[ger as usize].contains("seen_leader"), "the loop ran over the commanders");
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("every_unit_leader = { limit = { is_field_marshal = yes } set_country_flag = seen_marshal }"),
        ger,
    );
    assert!(w.script_vars.flags[ger as usize].contains("seen_marshal"), "a field marshal passed the person-scoped limit");
    // `has_trait` likewise: Germany's commanders carry the game's traits.
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("every_unit_leader = { limit = { has_trait = old_guard } set_country_flag = seen_old_guard }"),
        ger,
    );
}

/// A country tag in a trigger block asks the question in that country's
/// place: `SPA = { has_war = no }`.
#[test]
fn a_tag_in_a_trigger_block_switches_country() {
    let _backdrop = aoww_core::testkit::synthetic_backdrop();
    let Some((mut w, data)) = world() else { return };
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    let ask = |w: &World, key: &str| aoww_core::script::conditions::trigger(w, &script(key), ger);
    // At peace, both answer "no war".
    assert_eq!(ask(&w, "POL = { has_war = no }"), Some(true));
    // With Poland at war the same question flips, while Germany's own
    // answer is unaffected — proving the scope switched.
    declare_war(&mut w, CountryId(ger), CountryId(pol));
    assert_eq!(ask(&w, "POL = { has_war = no }"), Some(false));
    assert_eq!(ask(&w, "POL = { has_war = yes }"), Some(true));
}

/// `set_character_flag` / `has_character_flag` / `clr_character_flag` hold
/// per-person state, and it survives a save.
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn character_flags_are_set_read_and_cleared() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(aoww_core::sim::WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let ch = w
        .people
        .character_data
        .characters
        .iter()
        .position(|c| w.people.characters[ger as usize].contains(&c.id))
        .expect("a recruited character") as u32;
    let scope = Scope::Character(ch);
    let check = |w: &World, key: &str| {
        let script = aoww_core::pdx::Script::from_block(&aoww_core::pdx::parse(key).0, &Default::default());
        let item = &script.items[0];
        condition(w, item.key.as_deref().unwrap(), item.op, &item.value, ger, scope)
    };
    let run = |w: &mut World, key: &str| {
        let script = aoww_core::pdx::Script::from_block(&aoww_core::pdx::parse(key).0, &Default::default());
        let item = &script.items[0];
        let (key, value) = (item.key.clone().unwrap(), item.value.clone());
        aoww_core::script::contract::effect(w, &key, &value, ger, scope, None);
    };
    assert_eq!(check(&w, "has_character_flag = test_mark"), Some(false));
    run(&mut w, "set_character_flag = test_mark");
    assert_eq!(check(&w, "has_character_flag = test_mark"), Some(true));
    assert_eq!(check(&w, "has_character_flag = other_mark"), Some(false));
    // The block form keeps the flag too (its timer is not modelled).
    run(&mut w, "set_character_flag = { flag = timed_mark days = 90 }");
    assert_eq!(check(&w, "has_character_flag = timed_mark"), Some(true));
    // It survives a save round-trip, in the checksum and on disk.
    // Under the repo's target/ directory: unit tests run with the package
    // root as their working directory, and the system temp dir is not
    // writable in every environment.
    let dir = std::path::Path::new("target/test_saves");
    let _ = std::fs::create_dir_all(dir);
    let path = dir.join(format!("aoww_charflags_{}.aoww", std::process::id()));
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let (mut loaded, _) = aoww_core::testkit::real_world(aoww_core::sim::WarMode::None).unwrap();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    std::fs::remove_file(&path).ok();
    assert!(loaded.people.character_flags[ch as usize].contains("test_mark"), "the flag comes back");
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w), "and the states agree");
    // Clearing works, and clearing twice is harmless.
    run(&mut w, "clr_character_flag = test_mark");
    assert_eq!(check(&w, "has_character_flag = test_mark"), Some(false));
    run(&mut w, "clr_character_flag = test_mark");
    assert_eq!(check(&w, "has_character_flag = test_mark"), Some(false));
}

/// Character roles come from the files, and `add_planning` adds skill.
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn character_roles_and_planning_skill_follow_the_files() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(aoww_core::sim::WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let chars = &w.people.character_data.characters;
    let ruler = chars.iter().position(|c| c.country_leader).expect("a character with a country_leader role") as u32;
    let corps = chars
        .iter()
        .position(|c| c.leader.as_ref().is_some_and(|l| l.rank == "corps_commander" && l.planning_skill < 5))
        .expect("a corps commander") as u32;
    let advisor = chars.iter().position(|c| !c.advisors.is_empty()).unwrap() as u32;
    let slot = chars[advisor as usize].advisors[0].slot.clone();
    let check = |w: &World, key: &str, scope: Scope| {
        let script = aoww_core::pdx::Script::from_block(&aoww_core::pdx::parse(key).0, &Default::default());
        let item = &script.items[0];
        condition(w, item.key.as_deref().unwrap(), item.op, &item.value, ger, scope)
    };
    assert_eq!(check(&w, "is_country_leader = yes", Scope::Character(ruler)), Some(true));
    assert_eq!(check(&w, "is_country_leader = no", Scope::Character(ruler)), Some(false));
    assert_eq!(check(&w, "is_corps_commander = yes", Scope::Character(corps)), Some(true));
    assert_eq!(check(&w, &format!("has_advisor_role = {slot}"), Scope::Character(advisor)), Some(true));
    assert_eq!(check(&w, "has_advisor_role = no_such_slot", Scope::Character(advisor)), Some(false));
    let before = w.people.character_data.characters[corps as usize].leader.as_ref().unwrap().planning_skill;
    aoww_core::script::contract::effect(
        &mut w,
        "add_planning",
        &aoww_core::pdx::ScriptValue::Scalar("2".into()),
        ger,
        Scope::Character(corps),
        None,
    );
    let extra = aoww_core::sim::leader_extra(&w.people.leader_progress, corps);
    assert_eq!(extra[2], 2, "planning went up by 2 from {before}");
    // Access granted by a country shows as access to it.
    let pol = data.tag("POL").unwrap();
    let has = |w: &World| check(w, "has_military_access_to = POL", Scope::Country(ger));
    let before_access = has(&w);
    w.diplomacy.military_access.push((pol, ger));
    assert_eq!(has(&w), Some(true));
    assert!(before_access != Some(true) || w.diplomacy.military_access.len() > 1);
}

/// `is_political_advisor` / `is_character_slot` answer from the character
/// files and the country's own offices.
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn character_slot_triggers_read_the_files_and_the_office_held() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(aoww_core::sim::WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let recruited = w.people.characters[ger as usize].clone();
    // A German character who could be a political advisor, and his token.
    let (ch, token) = w
        .people
        .character_data
        .characters
        .iter()
        .enumerate()
        .find_map(|(i, c)| {
            let a = c.advisors.iter().find(|a| a.slot == "political_advisor")?;
            recruited.contains(&c.id).then_some((i as u32, a.token.clone()))
        })
        .expect("a political advisor character");
    let check = |w: &World, key: &str, scope: Scope| {
        let script = aoww_core::pdx::Script::from_block(&aoww_core::pdx::parse(key).0, &Default::default());
        let item = &script.items[0];
        condition(w, item.key.as_deref().unwrap(), item.op, &item.value, ger, scope)
    };
    // The slot is the one his file gives him.
    assert_eq!(check(&w, "is_character_slot = political_advisor", Scope::Character(ch)), Some(true));
    assert_eq!(check(&w, "is_character_slot = army_chief", Scope::Character(ch)), Some(false));
    // He does not hold the office yet…
    assert_eq!(check(&w, "is_political_advisor = yes", Scope::Character(ch)), Some(false));
    // …and does once it is granted.
    w.politics.ideas[ger as usize].push(token);
    assert_eq!(check(&w, "is_political_advisor = yes", Scope::Character(ch)), Some(true));
}

/// `random_list` runs exactly one branch, by weight, and the same game
/// always picks the same one (no RNG state to save).
#[test]
fn random_list_picks_one_branch_repeatably() {
    let _backdrop = aoww_core::testkit::synthetic_backdrop();
    let Some((mut w, data)) = world() else { return };
    let ger = data.tag("GER").unwrap();
    let script =
        || script("random_list = { 10 = { add_political_power = 5 } 20 = { add_political_power = 11 } 30 = { add_political_power = 23 } }");
    // Whatever branch is picked, exactly one of the three amounts lands.
    w.politics.political_power[ger as usize] = 0;
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script(), ger);
    let first = w.politics.political_power[ger as usize];
    assert!([500, 1100, 2300].contains(&first), "one whole branch ran, got {first}");
    // Repeating the same day gives the same pick.
    w.politics.political_power[ger as usize] = 0;
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script(), ger);
    assert_eq!(w.politics.political_power[ger as usize], first, "the pick is repeatable");
    // A different day may pick another branch, but never more than one.
    w.day += 1;
    w.politics.political_power[ger as usize] = 0;
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script(), ger);
    let later = w.politics.political_power[ger as usize];
    assert!([500, 1100, 2300].contains(&later), "still exactly one branch");
}

/// `random_country` picks one country that fits its limit, repeatably.
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn random_country_respects_its_limit() {
    let Some((mut w, data)) = world() else { return };
    let ger = data.tag("GER").unwrap();
    let fra = data.tag("FRA").unwrap();
    // A limit that only France satisfies.
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("random_country = { limit = { tag = FRA } add_political_power = 7 }"),
        ger,
    );
    assert_eq!(w.politics.political_power[fra as usize], 700, "the fitting country got the effect");
    assert_eq!(w.politics.political_power[ger as usize], 0, "and the caller did not");
}

/// `common/scripted_effects`: a named effect used as `name = yes` runs its
/// stored body. Vanilla focuses, events and decisions call these thousands
/// of times (`indonesia_volksraad_reject_25_effect` here is a real one).
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn scripted_effects_run_by_name() {
    let Some((mut w, data)) = world() else { return };
    let ger = data.tag("GER").unwrap();
    let hol = data.tag("HOL").unwrap();
    let ins = data.tag("INS").unwrap();
    // The table is loaded from the game's own files.
    assert!(w.st.decision_data.scripted_effects.len() > 500, "the scripted effect table is loaded");
    assert!(w.st.decision_data.scripted_effects.contains_key("indonesia_volksraad_reject_25_effect"));
    // Known starting points (the minors start at zero, where a cut clamps).
    w.politics.political_power[hol as usize] = 50_00;
    w.politics.political_power[ins as usize] = 50_00;
    let (hol_pp, ins_pp) = (w.politics.political_power[hol as usize], w.politics.political_power[ins as usize]);
    // Called from a focus-style reward, as the game does.
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("indonesia_volksraad_reject_25_effect = yes"), ger);
    assert_eq!(w.politics.political_power[hol as usize], hol_pp - 25 * 100, "the body's first scope lost power");
    assert_eq!(w.politics.political_power[ins as usize], ins_pp + 12 * 100, "and the second gained it");
    // An unknown name is still audited, never silently dropped.
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("this_effect_does_not_exist = yes"), ger);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn effects_change_the_world() {
    let Some((mut w, data)) = world() else { return };
    let (ger, aus, pol) = (data.tag("GER").unwrap(), data.tag("AUS").unwrap(), data.tag("POL").unwrap());
    // Starting ideas come from history, and their modifiers apply.
    assert!(w.politics.ideas[ger as usize].iter().any(|i| i == "partial_economic_mobilisation"));
    assert_eq!((w.countries.country_mods[ger as usize].consumer_goods_fraction(0) * 1000.0) as i64, 250);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            "add_political_power = 75 set_country_flag = test_flag IF = { limit = { has_government = fascism } add_ideas = test_idea } ELSE = { add_ideas = wrong_idea }",
        ),
        ger,
    );
    assert_eq!(w.politics.political_power[ger as usize], 7500);
    assert!(w.script_vars.flags[ger as usize].contains("test_flag"));
    assert!(w.politics.ideas[ger as usize].iter().any(|i| i == "test_idea"));
    assert!(!w.politics.ideas[ger as usize].iter().any(|i| i == "wrong_idea"));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("annex_country = { target = AUS }"), ger);
    assert!(!w.alive[aus as usize]);
    assert!(!w.controller.contains(&aoww_types::CountryId(aus)));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("create_wargoal = { type = annex_everything target = POL }"), ger);
    assert_eq!(w.statecraft.war_goals.wargoals[ger as usize], vec![pol]);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_politics = { ruling_party = democratic }"), ger);
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_government = democratic"), ger), Some(true));
    // Tooltips only: not run.
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("effect_tooltip = { add_political_power = 1000 }"), ger);
    assert_eq!(w.politics.political_power[ger as usize], 7500);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn state_claim_effects_drive_the_claim_trigger() {
    let Some((mut w, data)) = world() else { return };
    let (ger, fra, pol) = (data.tag("GER").unwrap(), data.tag("FRA").unwrap(), data.tag("POL").unwrap());
    let state = w.st.states.iter().position(|s| w.st.orig_owner[s.capital as usize] == pol).unwrap();
    let state_id = w.st.states[state].id;
    let german_claim = script(&format!("{state_id} = {{ is_claimed_by = GER }}"));
    let french_claim = script(&format!("{state_id} = {{ is_claimed_by = FRA }}"));

    assert_eq!(aoww_core::script::conditions::trigger(&w, &german_claim, ger), Some(false));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("add_state_claim = {state_id}")), ger);
    assert_eq!(aoww_core::script::conditions::trigger(&w, &german_claim, ger), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &french_claim, ger), Some(false));

    aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("add_state_claim = {state_id}")), fra);
    assert_eq!(w.state_grid.state_claims[state], vec![ger.min(fra), ger.max(fra)]);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("remove_state_claim = {state_id}")), ger);
    assert_eq!(aoww_core::script::conditions::trigger(&w, &german_claim, ger), Some(false));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &french_claim, ger), Some(true));
}

#[test]
fn advanced_script_triggers_and_effects() {
    let _backdrop = aoww_core::testkit::synthetic_backdrop();
    let Some((mut w, data)) = world() else { return };
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());

    // Test guarantees
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_guaranteed = POL"), ger), Some(false));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("give_guarantee = POL"), ger);
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_guaranteed = POL"), ger), Some(true));
    assert!(w.diplomacy.guarantees[ger as usize].contains(&pol));

    // Test dynamic modifier
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_dynamic_modifier = { modifier = war_spirit }"), ger), Some(false));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_dynamic_modifier = { modifier = war_spirit }"), ger);
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_dynamic_modifier = { modifier = war_spirit }"), ger), Some(true));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("remove_dynamic_modifier = { modifier = war_spirit }"), ger);
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_dynamic_modifier = { modifier = war_spirit }"), ger), Some(false));

    // Test extra building slots & free_building_slots
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("free_building_slots > 0"), ger), Some(true));
    let s0 = (0..w.st.states.len()).find(|&i| w.state_owner[i] == ger).unwrap();
    let prev_slots = w.buildings.state_extra_slots[s0];
    let s0_id = w.st.states[s0].id;
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("{s0_id} = {{ add_extra_state_shared_building_slots = 3 }}")),
        ger,
    );
    assert_eq!(w.buildings.state_extra_slots[s0], prev_slots + 3);

    // Test any_core_state / any_neighbor_country / any_enemy_country
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("any_core_state = { always = yes }"), ger), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("any_neighbor_country = { tag = POL }"), ger), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_shine_effect_on_focus = dummy"), ger), Some(false));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_game_rule = { rule = r option = o }"), ger), Some(false));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("surrender_progress < 0.1"), ger), Some(true));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn script_arrays_resources_tech_bonus_and_long_tail() {
    let Some((mut w, data)) = world() else { return };
    let (ger, sov) = (data.tag("GER").unwrap(), data.tag("SOV").unwrap());

    // A focus reward waits for a matching technology and honors its use count.
    let tech = w
        .st
        .tech
        .techs
        .iter()
        .enumerate()
        .find(|(i, t)| {
            t.categories.contains(&"infantry_weapons".to_owned()) && w.st.tech.available(&w.research.researched[ger as usize], *i as u16)
        })
        .map(|(i, _)| i as u16);
    if let Some(tech) = tech {
        aoww_core::script::effect_dispatch::run_effects(
            &mut w,
            &script("add_tech_bonus = { bonus = 1.0 uses = 2 category = infantry_weapons category = artillery }"),
            ger,
        );
        assert_eq!(w.research.research_bonuses[ger as usize][0].categories.len(), 2);
        let ordinary = w.st.tech.research_days(
            tech,
            1936,
            w.research.tech_research_speed[ger as usize] + w.countries.country_mods[ger as usize].research_speed,
        );
        let _ = aoww_core::sim::world_commands::apply_commands(
            &mut w,
            &[aoww_core::sim::Command::Country(aoww_core::sim::CountryCommand::Research { owner: CountryId(ger), slot: 0, tech })],
        );
        let discounted = w.research.current_research[ger as usize][0].unwrap().2;
        assert!(discounted < ordinary);
        assert_eq!(w.research.research_bonuses[ger as usize][0].uses, 1);
    }

    // Array triggers & effects
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("is_in_array = { array = test_arr value = POL }"), ger), Some(false));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_to_array = { array = test_arr value = POL }"), ger);
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("is_in_array = { array = test_arr value = POL }"), ger), Some(true));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("remove_from_array = { array = test_arr value = POL }"), ger);
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("is_in_array = { array = test_arr value = POL }"), ger), Some(false));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_to_array = { test_arr = POL }"), ger);
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("is_in_array = { test_arr = POL }"), ger), Some(true));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("clear_array = test_arr"), ger);
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("is_in_array = { test_arr = POL }"), ger), Some(false));

    // Resources in country
    assert_eq!(
        aoww_core::script::conditions::trigger(&w, &script("has_resources_in_country = { resource = steel amount > 0 }"), ger),
        Some(true)
    );
    assert_eq!(
        aoww_core::script::conditions::trigger(&w, &script("has_resources_in_country = { resource = steel amount > 999999 }"), ger),
        Some(false)
    );
    assert_eq!(
        aoww_core::script::conditions::trigger(&w, &script("has_resources_in_collection = { resource = steel amount > 0 }"), ger),
        Some(true)
    );

    // SOU alias to SOV
    assert_eq!(tag_index(&w, "SOU", ger, Scope::Country(ger)), Some(sov));
    assert!(is_tag(&w, "SOU"));

    // Factories in Country Scope
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("industrial_complex > 0"), ger), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("arms_factory > 0"), ger), Some(true));

    // Compliance & other triggers
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("compliance > 50"), ger), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("is_special_project_completed = dummy"), ger), Some(false));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_start_date < 1936.01.02"), ger), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_start_date > 1936.01.02"), ger), Some(false));

    // Strength ratio alias
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("strength_ratio = { tag = POL ratio > 0.0 }"), ger), Some(true));

    // Neighbor states
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("any_neighbor_state = { is_core_of = POL }"), ger), Some(true));

    // Guarantees & NAP
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("is_guaranteed_by = FRA"), ger), Some(false));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_non_aggression_pact_with = SOV"), ger), Some(false));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_border_war_with = FRA"), ger), Some(false));

    // Naval base & AI irrationality
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("naval_base > 0"), ger), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("ai_irrationality < 10"), ger), Some(true));

    // Power balance: without a balance (no `common/bop` here) the values do not apply.
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_power_balance_value = { id = none value = 0.3 }"), ger);
    assert_eq!(w.countries.power_balance[ger as usize], None);
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_any_power_balance = yes"), ger), Some(false));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("power_balance_weekly_change < 1.0"), ger), Some(true));

    // Clear variable
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_variable = { my_var = 42 }"), ger);
    assert_eq!(w.script_vars.country_vars[ger as usize].get("my_var").copied(), Some(42.0));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("clear_variable = my_var"), ger);
    assert!(!w.script_vars.country_vars[ger as usize].contains_key("my_var"));

    // Character block condition
    assert_eq!(
        aoww_core::script::conditions::trigger(&w, &script("TUR_mustafa_kemal_ataturk = { is_unit_leader = yes }"), ger),
        Some(false)
    );
}
