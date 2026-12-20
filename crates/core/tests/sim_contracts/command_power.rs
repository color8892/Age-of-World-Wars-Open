//! Command power from `NCountry` (STARTING_COMMAND_POWER 0, BASE_COMMAND_POWER_GAIN 0.4,
//! BASE_MAX_COMMAND_POWER 80) and the four command power modifiers.
use aoww_core::sim::WarMode;

use aoww_core::testkit::script;

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn command_power_follows_the_ncountry_defines() {
    let Some((w, _)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    let d = &w.st.defines;
    assert_eq!((d.command_power_start, d.command_power_daily, d.command_power_cap), (0, 40, 80_00));
    assert!(w.experience.command_power.iter().all(|&cp| cp == 0), "every country starts with none");
}

#[test]
fn modifiers_change_the_gain_and_the_cap() {
    let _backdrop = aoww_core::testkit::synthetic_backdrop();
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    let c = data.tag("GER").unwrap() as usize;
    w.countries.country_mods[c] = Default::default();
    assert_eq!(
        (aoww_core::sim::world_country::command_power_gain(&w, c), aoww_core::sim::world_country::command_power_cap(&w, c)),
        (40, 80_00)
    );
    w.countries.country_mods[c].command_power_gain = 0.1;
    w.countries.country_mods[c].command_power_gain_mult = 0.5;
    assert_eq!(aoww_core::sim::world_country::command_power_gain(&w, c), 75, "(0.4 + 0.1) x 1.5");
    w.countries.country_mods[c].max_command_power = 20.0;
    w.countries.country_mods[c].max_command_power_mult = 0.1;
    assert_eq!(aoww_core::sim::world_country::command_power_cap(&w, c), 11_000, "(80 + 20) x 1.1");
    w.countries.country_mods[c].command_power_gain = -1.0;
    assert_eq!(aoww_core::sim::world_country::command_power_gain(&w, c), 0, "never negative");
}

#[test]
fn command_power_grows_to_its_cap_and_scripts_respect_it() {
    let _backdrop = aoww_core::testkit::synthetic_backdrop();
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let c = ger as usize;
    let gain = aoww_core::sim::world_country::command_power_gain(&w, c);
    aoww_core::sim::world_day::step_day(&mut w);
    assert_eq!(w.experience.command_power[c], gain.min(aoww_core::sim::world_country::command_power_cap(&w, c)));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_command_power = 500"), ger);
    assert_eq!(w.experience.command_power[c], aoww_core::sim::world_country::command_power_cap(&w, c), "held at the cap");
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_command_power = -500"), ger);
    assert_eq!(w.experience.command_power[c], 0);
}

#[test]
fn the_command_power_trigger_compares_the_available_points() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    w.experience.command_power[0] = 25_00;
    for (text, expected) in [
        ("command_power > 24", true),
        ("command_power > 25", false),
        ("command_power = 25", true),
        ("command_power = 26", false),
        ("command_power < 25.5", true),
        ("has_command_power > 24", true),
    ] {
        assert_eq!(aoww_core::script::conditions::trigger(&w, &script(text), 0), Some(expected), "{text}");
    }
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("command_power > 0"), 1), Some(false), "the other country has none");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn vanilla_command_power_costs_are_evaluated() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    // Every decision whose custom cost asks for command power, with the country it belongs to: a
    // cost given by a variable (`command_power > GER_fort_construction_cp_cost`, set in that
    // country's history) names it by its tag prefix; literal costs are checked for Germany.
    let costs: Vec<(u16, aoww_core::pdx::Script)> =
        w.st.decision_data
            .decisions
            .iter()
            .filter_map(|d| {
                let cost = d.custom_cost_trigger.clone()?;
                let value = cost.items.iter().find(|i| i.key.as_deref() == Some("command_power"))?.value.as_str()?.to_owned();
                let owner = if value.parse::<f64>().is_ok() { "GER" } else { value.get(..3)? };
                Some((data.tag(owner)?, cost))
            })
            .collect();
    assert!(costs.len() >= 10, "vanilla decisions cost command power: {}", costs.len());
    assert!(
        costs.iter().any(|(_, s)| s.items.iter().any(|i| i.value.as_str().is_some_and(|v| v.parse::<f64>().is_err()))),
        "some costs are variables"
    );
    for (owner, cost) in &costs {
        let c = *owner as usize;
        w.experience.command_power[c] = 0;
        assert_eq!(
            aoww_core::script::conditions::trigger(&w, cost, *owner),
            Some(false),
            "{} cannot pay {:?} with no command power",
            w.st.tags[c],
            cost.items.iter().map(|i| i.value.as_str()).collect::<Vec<_>>()
        );
        (w.experience.command_power[c], w.politics.political_power[c]) = (10_000, 100_000);
        (w.experience.army_experience[c], w.experience.navy_experience[c], w.air.experience[c]) = (100_000, 100_000, 100_000);
        assert_eq!(
            aoww_core::script::conditions::trigger(&w, cost, *owner),
            Some(true),
            "{} can pay {:?}",
            w.st.tags[c],
            cost.items.iter().map(|i| i.value.as_str()).collect::<Vec<_>>()
        );
    }
}
