//! Runtime variable/effect -> dynamic license reason integration. These are
//! isolated diplomacy fixtures, not new-game history initialization acceptance.
use super::{GER, POL, license_acceptance_world};
use aoww_core::sim::CountryId;
use aoww_core::sim::{WarMode, World};
use aoww_core::testkit::steps::ai_license_acceptance;
use std::sync::Arc;

use aoww_core::testkit::script;

fn dynamic(w: &mut World, id: &str, text: &str, owner: u16) {
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).visibility.dynamic_modifiers.insert(id.into(), script(text));
    w.countries.country_dynamic_mods[owner as usize].insert(id.into());
}

fn points(w: &World, raw: i64, expected: i32) {
    assert_eq!(w.script_vars.country_vars[GER as usize].known_raw("score"), Some(raw));
    let before = aoww_core::testkit::world_bytes(w);
    assert_eq!(aoww_core::testkit::licenses::license_ideological_acceptance_points(w, CountryId(GER), CountryId(POL)), Some(expected));
    assert_eq!(ai_license_acceptance(w, CountryId(GER), CountryId(POL), None), expected as f64);
    assert_eq!(aoww_core::testkit::world_bytes(w), before, "acceptance reads are immutable");
}

#[test]
fn license_variable_raw_own_country_copy_and_arithmetic_feed_dynamic_reason() {
    let mut w = license_acceptance_world();
    dynamic(&mut w, "raw_reason", "enable = { always = yes } neutrality_acceptance = score", GER);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_variable = { score = 1000 }"), POL);
    // Script numbers keep five decimal places: 49.999999 is 49.99999, not a float reconstruction.
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("set_variable = { seed = 49.999999 } set_variable = { score = seed }"),
        GER,
    );
    points(&w, 4_999_999, 9);
    for (effect, raw, expected) in [
        ("add_to_variable = { score = 9.00001 }", 5_900_000, 11),
        ("subtract_from_variable = { score = 10 }", 4_900_000, 9),
        ("multiply_variable = { score = 1.5 }", 7_350_000, 14),
        ("divide_variable = { score = 2 }", 3_675_000, 7),
        ("round_variable = score", 3_700_000, 7),
        ("clamp_variable = { var = score min = 40 max = 45 }", 4_000_000, 8),
    ] {
        aoww_core::script::effect_dispatch::run_effects(&mut w, &script(effect), GER);
        points(&w, raw, expected);
    }
    assert_eq!(w.script_vars.country_vars[POL as usize].known_raw("score"), Some(100_000_000), "buyer variable is not the seller's source");
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("divide_variable = { score = 0 }"), GER);
    points(&w, 0, 0);
}

#[test]
fn license_variable_raw_unproven_overwrites_invalidate_dynamic_input() {
    let mut w = license_acceptance_world();
    dynamic(&mut w, "raw_reason", "enable = { always = yes } neutrality_acceptance = score", GER);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_variable = { score = 50 }"), GER);
    points(&w, 5_000_000, 10);
    // Computed expression blocks retain the float behavior, but their native
    // conversion is not covered by the proved ordinary scalar contract.
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_variable = { score = { value = 25 multiply = 2 } }"), GER);
    assert_eq!(w.script_vars.country_vars[0].get("score"), Some(&50.0));
    assert_eq!(w.script_vars.country_vars[0].known_raw("score"), None);
    assert_eq!(aoww_core::testkit::licenses::license_ideological_acceptance_points(&w, CountryId(GER), CountryId(POL)), None);
    assert!(ai_license_acceptance(&w, CountryId(GER), CountryId(POL), None).is_nan());
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_variable = { score = 50 }"), GER);
    points(&w, 5_000_000, 10);
    w.script_vars.country_vars[0].insert("score".into(), 50.0);
    assert_eq!(
        aoww_core::testkit::licenses::license_ideological_acceptance_points(&w, CountryId(GER), CountryId(POL)),
        None,
        "same float bits cannot restore raw provenance"
    );
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; runtime source integration only")]
fn license_variable_raw_actual_aus_defaults_runtime_dynamic_reason_ten() {
    let Some((source, _)) = aoww_core::testkit::real_world(WarMode::None) else {
        return;
    };
    let defaults = source.st.decision_data.scripted_effects["aus_set_austrofascism_defaults"].clone();
    let modifier = source.st.intel_data.visibility.dynamic_modifiers["AUS_austrofascism"].clone();
    // Use the real loaded, complete bodies and a clean AUS/GER runtime world.
    // This does not assert that World::new executes AUS history/DLC defaults.
    let data = aoww_core::testkit::grid_data(12, 4, &["AUS", "GER"], 1, 2);
    let (aus, ger) = (data.tag("AUS").unwrap(), data.tag("GER").unwrap());
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(12, 4, 0)), &data, WarMode::None, 1.0);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).decision_data).scripted_effects.insert("aus_set_austrofascism_defaults".into(), defaults);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).visibility.dynamic_modifiers.insert("AUS_austrofascism".into(), modifier);
    w.politics.ideology[ger as usize] = aoww_core::country_ai::Ideology::Fascism;
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("AUS_set_austrofascism_defaults = yes add_dynamic_modifier = { modifier = AUS_austrofascism }"),
        aus,
    );
    assert!(w.countries.country_dynamic_mods[aus as usize].contains("AUS_austrofascism"));
    assert_eq!(w.script_vars.country_vars[aus as usize].known_raw("AUS_austrofascism_fascism_acceptance"), Some(5_000_000));
    assert_eq!(w.script_vars.country_vars[ger as usize].known_raw("AUS_austrofascism_fascism_acceptance"), None);
    aoww_core::testkit::assert_world_unchanged!(
        w,
        assert_eq!(aoww_core::testkit::licenses::license_ideological_acceptance_points(&w, CountryId(aus), CountryId(ger)), Some(10))
    );
}
