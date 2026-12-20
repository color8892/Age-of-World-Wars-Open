use aoww_core::sim::WarMode;
use std::path::PathBuf;

use aoww_core::testkit::script;

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_variable_holds_a_country_as_its_index_and_var_scopes_run_blocks_for_it() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else {
        return;
    };
    let (ger, pol, fra) = (data.tag("GER").unwrap(), data.tag("POL").unwrap(), data.tag("FRA").unwrap());
    // A tag, ROOT and THIS/PREV all store the country's index, as the game does.
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            "set_variable = { boss = POL } set_variable = { me = ROOT } set_variable = { here = THIS } set_variable = { before = PREV } set_variable = { 1 = 1 }",
        ),
        ger,
    );
    let vars = &w.script_vars.country_vars[ger as usize];
    assert_eq!(vars.get("boss"), Some(&(pol as f64)));
    assert_eq!(vars.get("me"), Some(&(ger as f64)));
    assert_eq!((vars.get("here"), vars.get("before")), (Some(&(ger as f64)), Some(&(ger as f64))));
    // `ROOT` keeps pointing at the original country from inside another scope.
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("POL = { set_variable = { who_asked = ROOT } }"), ger);
    assert_eq!(w.script_vars.country_vars[pol as usize].get("who_asked"), Some(&(ger as f64)));
    // `var:name = { ... }` is that country's scope, for effects and for triggers.
    let pp = w.politics.political_power[pol as usize];
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("var:boss = { add_political_power = 7 set_country_flag = asked_by_variable }"),
        ger,
    );
    assert_eq!(w.politics.political_power[pol as usize], pp + 700);
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("var:boss = { has_country_flag = asked_by_variable }"), ger), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("var:boss = { has_country_flag = never_set }"), ger), Some(false));
    assert_eq!(
        aoww_core::script::conditions::trigger(&w, &script("var:me = { has_country_flag = asked_by_variable }"), ger),
        Some(false),
        "ROOT is GER, not POL"
    );
    // The variable is read as a number too: comparing it with a tag compares indexes (`=` alone means "at least").
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("check_variable = { boss == POL }"), ger), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("check_variable = { boss == FRA }"), ger), Some(false));
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("set_variable = { boss = FRA } var:boss = { set_country_flag = second }"),
        ger,
    );
    assert!(w.script_vars.flags[fra as usize].contains("second"));
    assert!(!w.script_vars.flags[pol as usize].contains("second"));
    // Not a country (no variable, a fraction, out of range): the block is not run and the trigger is unknown.
    let before = aoww_core::sim::world_day::checksum(&w);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            "var:missing = { set_country_flag = lost } set_variable = { frac = 1.5 } var:frac = { set_country_flag = lost } set_variable = { far = 99999 } var:far = { set_country_flag = lost }",
        ),
        ger,
    );
    assert!(w.script_vars.country_vars[ger as usize].contains_key("frac"));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("var:missing = { always = yes }"), ger), None);
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("var:far = { always = yes }"), ger), None);
    let _ = before;
    assert!(
        !w.script_vars.flags[ger as usize].contains("lost")
            && !w.script_vars.flags[fra as usize].contains("lost")
            && !w.script_vars.flags[pol as usize].contains("lost")
    );
}

#[test]
fn a_country_has_no_opinion_of_itself_so_a_self_targeted_modifier_changes_nothing() {
    let _backdrop = aoww_core::testkit::synthetic_backdrop();
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else {
        return;
    };
    let ger = data.tag("GER").unwrap();
    let before = aoww_core::sim::world_day::checksum(&w);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            "add_opinion_modifier = { target = ROOT modifier = anti_comintern_pact_opinion } add_opinion_modifier = { target = GER modifier = anti_comintern_pact_opinion }",
        ),
        ger,
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    assert!(w.diplomacy.opinions.modifiers.is_empty());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn actual_bulgarian_effect_and_variable_rewards_survive_save_roundtrip() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else {
        return;
    };
    let bul = data.tag("BUL").unwrap();
    assert!(w.st.decision_data.scripted_effects.contains_key("bul_zveno_low_loyalty_increase_effect"));
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            "set_variable = { BUL_zveno_loyalty = 98 BUL_faction_low_increase = 5 } BUL_zveno_low_loyalty_increase_effect = yes army_experience = BUL_zveno_loyalty",
        ),
        bul,
    );
    assert_eq!(w.script_vars.country_vars[bul as usize].get("BUL_zveno_loyalty"), Some(&100.0));
    assert_eq!(w.experience.army_experience[bul as usize], 10_000);
    let path = PathBuf::from(format!("target/test_saves/script-variables-{}.aoww", std::process::id()));
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = w.clone();
    loaded.script_vars.country_vars[bul as usize].clear();
    loaded.experience.army_experience[bul as usize] = 0;
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(loaded.script_vars.country_vars, w.script_vars.country_vars);
    assert_eq!(loaded.experience.army_experience, w.experience.army_experience);
}
