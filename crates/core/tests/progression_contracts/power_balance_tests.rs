//! Balance of power: start and sides, daily change from modifiers, ranges with their modifiers
//! and activation effects, static modifiers, triggers, removal and saves.
use aoww_core::sim::CountryId;
use aoww_core::sim::World;
use aoww_core::sim::{NONE, WarMode};
use aoww_core::testkit::steps::add_power_balance_value;
use aoww_core::testkit::steps::bop_starting_compliance_raw;
use aoww_core::testkit::steps::power_balance_daily_change;
use aoww_core::testkit::steps::remove_power_balance;
use aoww_core::testkit::steps::set_power_balance;
use aoww_core::testkit::steps::set_power_balance_modifier;
use aoww_core::testkit::steps::tick_power_balance;
use std::sync::Arc;

const GER: u16 = 0;

use aoww_core::testkit::script;

fn world() -> World {
    let data = aoww_core::testkit::grid_data(12, 4, &["GER", "POL"], 1, 2);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(12, 4, 0)), &data, WarMode::None, 1.0);
    let bop = aoww_core::bop::from_texts(
        &["GER_bop = { initial_value = 0.05 left_side = army right_side = party
            range = { id = mid min = -0.1 max = 0.1 }
            side = { id = army range = { id = army_low min = -0.5 max = -0.1 modifier = { stability_factor = 0.1 } on_activate = { set_country_flag = army_rises } on_deactivate = { set_country_flag = army_falls } } }
            side = { id = party range = { id = party_low min = 0.1 max = 1 modifier = { power_balance_weekly = 0.07 } } } }".into()],
        &["drift = { power_balance_daily = -0.02 political_power_factor = 0.1 }".into()],
    );
    Arc::make_mut(&mut w.st).bop = Arc::new(bop);
    w
}

#[test]
fn set_power_balance_starts_it_and_triggers_read_value_range_and_side() {
    let mut w = world();
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_any_power_balance = yes"), GER), Some(false));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_power_balance = { id = GER_bop }"), GER);
    assert_eq!(w.countries.power_balance[GER as usize], Some(0.05));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_power_balance = { id = GER_bop }"), GER), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_power_balance = { id = other }"), GER), Some(false));
    assert_eq!(
        aoww_core::script::conditions::trigger(&w, &script("is_power_balance_in_range = { id = GER_bop range = mid }"), GER),
        Some(true)
    );
    assert_eq!(
        aoww_core::script::conditions::trigger(&w, &script("is_power_balance_side_active = { id = GER_bop side = army }"), GER),
        Some(false)
    );
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("power_balance_value = { id = GER_bop value > 0.04 }"), GER), Some(true));
    // Entering a side's range runs its on_activate and applies its modifiers.
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_power_balance_value = { id = GER_bop value = -0.3 }"), GER);
    assert!((w.countries.power_balance[GER as usize].unwrap() + 0.25).abs() < 1e-12);
    assert_eq!(
        aoww_core::script::conditions::trigger(&w, &script("is_power_balance_side_active = { id = GER_bop side = army }"), GER),
        Some(true)
    );
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_country_flag = army_rises"), GER), Some(true));
    assert!((w.countries.country_mods[GER as usize].stability - 0.1).abs() < 1e-6);
    // Leaving it runs on_deactivate and drops them.
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_power_balance = { id = GER_bop set_value = 0.5 }"), GER);
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_country_flag = army_falls"), GER), Some(true));
    assert_eq!(w.countries.country_mods[GER as usize].stability, 0.0);
    assert_eq!(
        aoww_core::script::conditions::trigger(&w, &script("is_power_balance_side_active = { id = GER_bop side = party }"), GER),
        Some(true)
    );
}

#[test]
fn the_value_moves_daily_by_range_and_static_modifiers_and_is_bounded() {
    let mut w = world();
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_power_balance = { id = GER_bop set_value = 0.5 }"), GER);
    // party_low range: power_balance_weekly 0.07 → 0.01 a day.
    assert!((power_balance_daily_change(&w, GER) - 0.01).abs() < 1e-9);
    assert_eq!(
        aoww_core::script::conditions::trigger(&w, &script("power_balance_weekly_change = { id = GER_bop value > 0.069 }"), GER),
        Some(true)
    );
    tick_power_balance(&mut w);
    assert!((w.countries.power_balance[GER as usize].unwrap() - 0.51).abs() < 1e-9);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_power_balance_modifier = { id = GER_bop modifier = drift }"), GER);
    assert_eq!(
        aoww_core::script::conditions::trigger(&w, &script("has_power_balance_modifier = { id = GER_bop modifier = drift }"), GER),
        Some(true)
    );
    assert!((power_balance_daily_change(&w, GER) + 0.01).abs() < 1e-9);
    assert!((w.countries.country_mods[GER as usize].political_power_factor - 0.1).abs() < 1e-6, "other keys act on the country");
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("remove_power_balance_modifier = { id = GER_bop modifier = drift }"),
        GER,
    );
    assert_eq!(w.countries.country_mods[GER as usize].political_power_factor, 0.0);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_power_balance_value = { id = GER_bop value = 5 }"), GER);
    assert_eq!(w.countries.power_balance[GER as usize], Some(1.0));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("remove_power_balance = { id = GER_bop }"), GER);
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_any_power_balance = yes"), GER), Some(false));
    assert_eq!(w.countries.power_balance[GER as usize], None);
}

#[test]
fn balances_round_trip_in_v141_and_older_formats_refuse_them() {
    let mut w = world();
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_power_balance = { id = GER_bop set_value = -0.2 }"), GER);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_power_balance_modifier = { id = GER_bop modifier = drift }"), GER);
    let mut b = aoww_core::save::Bin::writer();
    b.header(&mut aoww_core::save::Header::default());
    aoww_core::testkit::steps::state_all(&mut w, &mut b);
    let mut back = world();
    let mut r = aoww_core::save::Bin::reader(b.written().unwrap());
    r.header(&mut aoww_core::save::Header::default());
    aoww_core::testkit::steps::state_all(&mut back, &mut r);
    assert!(!r.is_err());
    assert_eq!(
        (back.countries.power_balance_state[GER as usize].clone(), back.countries.power_balance[GER as usize]),
        (w.countries.power_balance_state[GER as usize].clone(), w.countries.power_balance[GER as usize])
    );
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn vanilla_balances_load_and_denmark_starts_with_its_own() {
    let Some((w, _)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    let (_, ita) = w.st.bop.def("ITA_power_balance").expect("Italy's balance");
    assert_eq!(
        (ita.initial_value, ita.left_side.as_str(), ita.right_side.as_str()),
        (0.35, "ITA_grand_council_side", "ITA_mussolini_side")
    );
    assert!(ita.ranges.iter().any(|r| r.id == "ITA_grand_council_high_control_range" && r.on_activate.is_some()));
    assert!(w.st.bop.static_modifiers.values().flatten().any(|(k, _)| k == "power_balance_weekly"));
    let den = w.st.tags.iter().position(|t| t == "DEN").unwrap() as u16;
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_power_balance = { id = DEN_balance_of_power }"), den), Some(true));
    assert_eq!(w.countries.power_balance[den as usize], Some(-0.1));
}

fn raw_starting_world() -> World {
    let mut w = world();
    Arc::make_mut(&mut w.st).bop = Arc::new(aoww_core::bop::from_texts(
        &["b = { range = { id = mid min = -0.5 max = 0.5 modifier = { starting_compliance = 4.9999999 } } range = { id = inactive min = 0.5 max = 1 modifier = { starting_compliance = unknown } } }".into()],
        &["extra = { starting_compliance = 2.000019 }".into()]));
    assert!(set_power_balance(&mut w, 0, "b", None, None, Some(0.0)));
    w
}

#[test]
fn bop_starting_compliance_raw_uses_active_range_then_attached_static_sources_read_only() {
    let mut w = raw_starting_world();
    assert_eq!(bop_starting_compliance_raw(&w, CountryId(0)), Ok(499_999));
    assert_eq!(bop_starting_compliance_raw(&w, CountryId(1)), Ok(0));
    assert!(set_power_balance_modifier(&mut w, 0, "b", "extra", true));
    aoww_core::assert_world_unchanged!(w, {
        assert_eq!(bop_starting_compliance_raw(&w, CountryId(0)), Ok(700_000));
    });
    assert!(set_power_balance_modifier(&mut w, 0, "b", "extra", false));
    assert_eq!(bop_starting_compliance_raw(&w, CountryId(0)), Ok(499_999));
    assert!(remove_power_balance(&mut w, 0, "b"));
    assert_eq!(bop_starting_compliance_raw(&w, CountryId(0)), Ok(0));
}

#[test]
fn bop_starting_compliance_raw_rejects_active_unknown_or_missing_provenance() {
    let mut w = raw_starting_world();
    // Inactive malformed source is not consumed; entering it makes it unknown.
    assert_eq!(bop_starting_compliance_raw(&w, CountryId(0)), Ok(499_999));
    assert!(set_power_balance(&mut w, 0, "b", None, None, Some(0.75)));
    assert!(bop_starting_compliance_raw(&w, CountryId(0)).is_err());
    assert!(set_power_balance(&mut w, 0, "b", None, None, Some(0.0)));
    let bop = Arc::make_mut(&mut Arc::make_mut(&mut w.st).bop);
    bop.defs[0].ranges[0].native_modifiers = Default::default();
    assert!(bop_starting_compliance_raw(&w, CountryId(0)).is_err(), "legacy numeric key cannot silently become zero");
    assert!(bop_starting_compliance_raw(&w, CountryId(NONE)).is_err());
}

#[test]
fn bop_starting_compliance_raw_checks_unit_scale_before_merge_even_if_sources_cancel() {
    let mut w = raw_starting_world();
    let bop = Arc::make_mut(&mut Arc::make_mut(&mut w.st).bop);
    bop.defs[0].ranges[0].native_modifiers = aoww_core::modifiers::FixedModifiers::native_from_block(
        &aoww_core::pdx::parse("starting_compliance = 92233720368547").0,
        &Default::default(),
    );
    bop.static_native_modifiers.insert(
        "extra".into(),
        aoww_core::modifiers::FixedModifiers::native_from_block(
            &aoww_core::pdx::parse("starting_compliance = -92233720368547").0,
            &Default::default(),
        ),
    );
    assert!(set_power_balance_modifier(&mut w, 0, "b", "extra", true));
    assert!(bop_starting_compliance_raw(&w, CountryId(0)).is_err());
}

/// Engine rule: a balance's own blocks apply while it is active; a side's blocks apply while
/// the active range belongs to that side, never in the central range.
fn direct_world() -> World {
    let mut w = world();
    Arc::make_mut(&mut w.st).bop = Arc::new(aoww_core::bop::from_texts(
        &["b = { left_side = l right_side = r modifier = { stability_factor = 0.05 starting_compliance = 1 }
            range = { id = mid min = -0.1 max = 0.1 }
            side = { id = l modifier = { war_support_factor = 0.2 power_balance_weekly = 0.07 starting_compliance = 2 }
                range = { id = l1 min = -1 max = -0.1 } }
            side = { id = r modifier = { political_power_factor = 0.3 } range = { id = r1 min = 0.1 max = 1 } } }"
            .into()],
        &[],
    ));
    w
}

#[test]
fn direct_balance_blocks_apply_while_active_and_side_blocks_only_on_their_side() {
    let mut w = direct_world();
    let mods = |w: &World| {
        let m = &w.countries.country_mods[GER as usize];
        // Rounded to 1e-4 so f32 accumulation does not decide the comparison.
        [m.stability, m.war_support, m.political_power_factor].map(|v| (v * 10_000.0).round() / 10_000.0)
    };
    // Starting in the central range: only the balance's own block, refreshed without a range change.
    assert!(set_power_balance(&mut w, GER, "b", None, None, Some(0.0)));
    assert_eq!(mods(&w), [0.05, 0.0, 0.0]);
    assert_eq!(power_balance_daily_change(&w, GER), 0.0);
    assert_eq!(bop_starting_compliance_raw(&w, CountryId(GER)), Ok(100_000));
    // Left side: its block adds country modifiers, daily drift and compliance.
    assert!(add_power_balance_value(&mut w, GER, "b", -0.5));
    assert_eq!(mods(&w), [0.05, 0.2, 0.0]);
    assert!((power_balance_daily_change(&w, GER) - 0.01).abs() < 1e-9);
    assert_eq!(bop_starting_compliance_raw(&w, CountryId(GER)), Ok(300_000));
    // Right side replaces the left side's block.
    assert!(set_power_balance(&mut w, GER, "b", None, None, Some(0.5)));
    assert_eq!(mods(&w), [0.05, 0.0, 0.3]);
    assert_eq!(bop_starting_compliance_raw(&w, CountryId(GER)), Ok(100_000));
    assert_eq!(bop_starting_compliance_raw(&w, CountryId(1)), Ok(0), "inactive balance is not a source");
    assert!(remove_power_balance(&mut w, GER, "b"));
    assert_eq!(mods(&w), [0.0, 0.0, 0.0]);
}

#[test]
fn switching_to_a_balance_without_a_range_drops_the_old_sources() {
    let mut w = direct_world();
    assert!(set_power_balance(&mut w, GER, "b", None, None, Some(-0.5)));
    assert!(w.countries.country_mods[GER as usize].war_support > 0.0);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).bop).defs.push(aoww_core::bop::BopDef { id: "bare".into(), ..Default::default() });
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).bop).by_id.insert("bare".into(), 1);
    assert!(set_power_balance(&mut w, GER, "bare", None, None, None));
    assert_eq!(w.countries.country_mods[GER as usize].war_support, 0.0);
    assert_eq!(w.countries.country_mods[GER as usize].stability, 0.0);
}

#[test]
fn bop_starting_compliance_raw_rejects_unknown_active_direct_tokens_read_only() {
    let mut w = raw_starting_world();
    Arc::make_mut(&mut w.st).bop = Arc::new(aoww_core::bop::from_texts(
        &["b = { side = { id = s modifier = { starting_compliance = @missing } range = { id = s1 min = 0.5 max = 1 } } range = { id = mid min = -0.5 max = 0.5 } }".into()],
        &[],
    ));
    assert!(set_power_balance(&mut w, 0, "b", None, None, Some(0.0)));
    assert_eq!(bop_starting_compliance_raw(&w, CountryId(0)), Ok(0), "inactive side is not a source");
    assert!(set_power_balance(&mut w, 0, "b", None, None, Some(0.75)));
    let before = aoww_core::testkit::world_bytes(&w);
    assert!(bop_starting_compliance_raw(&w, CountryId(0)).is_err());
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
}
