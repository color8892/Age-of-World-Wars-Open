use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::testkit::script;
use aoww_core::testkit::steps::diplomatic_opinion_milli;
use aoww_sim_politics::opinion_amounts::tick_opinion_decay;
use aoww_sim_politics::opinion_modifiers::change_opinion_modifier;
use aoww_sim_politics::opinion_modifiers::has_script_opinion_modifier;
#[cfg(test)]
use aoww_sim_politics::opinion_modifiers::script_opinion;
#[cfg(test)]
use aoww_sim_politics::opinion_modifiers::script_opinion_milli;
use aoww_sim_politics::opinion_modifiers::script_opinion_modifier_milli;
#[cfg(test)]
use aoww_sim_politics::opinion_modifiers::script_trade_opinion;
use aoww_sim_politics::opinion_modifiers::tick_opinion_expiry;
use std::collections::HashMap;
use std::sync::Arc;
fn world() -> World {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    Arc::get_mut(&mut w.st).unwrap().opinion_data =
        Arc::new(HashMap::from([("good".into(), Some(25)), ("bad".into(), Some(-10)), ("timed".into(), None)]));
    w
}
fn timed_world() -> World {
    let mut w = world();
    let st = Arc::get_mut(&mut w.st).unwrap();
    Arc::make_mut(&mut st.opinion_data).insert("short".into(), Some(7));
    st.opinion_duration = Arc::new(HashMap::from([("short".into(), 2)]));
    w
}
#[test]
fn timed_opinions_expire_on_daily_steps_accumulate_and_extend_then_remove() {
    let mut w = timed_world();
    change_opinion_modifier(&mut w, 0, 1, "good", false);
    change_opinion_modifier(&mut w, 0, 1, "short", false);
    assert_eq!(script_opinion(&w, 0, 1), 32);
    aoww_core::sim::world_day::step_day(&mut w);
    assert!(has_script_opinion_modifier(&w, 0, 1, "short"));
    change_opinion_modifier(&mut w, 0, 1, "short", false);
    assert_eq!(w.diplomacy.opinions.expiry[0].3, 3);
    assert_eq!(script_opinion(&w, 0, 1), 39);
    aoww_core::sim::world_day::step_day(&mut w);
    assert!(has_script_opinion_modifier(&w, 0, 1, "short"));
    aoww_core::sim::world_day::step_day(&mut w);
    assert!(!has_script_opinion_modifier(&w, 0, 1, "short"));
    assert_eq!(script_opinion(&w, 0, 1), 25);
    assert!(w.diplomacy.opinions.expiry.is_empty());
    change_opinion_modifier(&mut w, 0, 1, "short", false);
    change_opinion_modifier(&mut w, 0, 1, "short", true);
    assert!(w.diplomacy.opinions.expiry.is_empty());
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn original_month_timer_is_loaded_and_the_decaying_light_protest_trends_to_zero() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else {
        return;
    };
    let ger = data.tag("GER").unwrap();
    let pol = data.tag("POL").unwrap();
    assert_eq!(w.st.opinion_duration.get("protest_action_strong"), Some(&360));
    assert_eq!(w.st.opinion_data.get("protest_action_light"), Some(&Some(-10)));
    assert_eq!(w.st.opinion_duration.get("protest_action_light"), Some(&360));
    assert_eq!(w.st.opinion_extra.get("protest_action_light").map(|e| e.decay_milli), Some(1000));
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("add_opinion_modifier = { target = POL modifier = protest_action_strong }"),
        ger,
    );
    assert_eq!(script_opinion(&w, ger, pol), -50);
    w.day = 359;
    assert!(has_script_opinion_modifier(&w, ger, pol, "protest_action_strong"));
    w.day = 360;
    assert!(!has_script_opinion_modifier(&w, ger, pol, "protest_action_strong"));
    assert_eq!(script_opinion(&w, ger, pol), 0);
    tick_opinion_expiry(&mut w);
    assert!(w.diplomacy.opinions.expiry.is_empty());
}
#[test]
fn opinion_rewards_accumulate_directionally_and_are_reversible_and_queryable() {
    let mut w = world();
    let before = aoww_core::sim::world_day::checksum(&w);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            "add_opinion_modifier = { target = POL modifier = good } add_opinion_modifier = { target = POL modifier = good } reverse_add_opinion_modifier = { target = POL modifier = bad } if = { limit = { has_opinion_modifier = { target = POL modifier = good } } navy_experience = 1 }",
        ),
        0,
    );
    assert_eq!(script_opinion(&w, 0, 1), 50);
    assert_eq!(script_opinion(&w, 1, 0), -10);
    assert_eq!(w.experience.navy_experience[0], 100);
    assert_ne!(before, aoww_core::sim::world_day::checksum(&w));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("remove_opinion_modifier = { target = POL modifier = good }"), 0);
    assert_eq!(script_opinion(&w, 0, 1), 0);
    assert_eq!(script_opinion(&w, 1, 0), -10);
    assert_eq!(
        aoww_core::script::conditions::trigger(&w, &script("has_opinion_modifier = { target = POL modifier = good }"), 0),
        Some(false)
    );
}
#[test]
fn unsupported_definitions_and_missing_total_opinion_inputs_remain_unknown() {
    let mut w = world();
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            "add_opinion_modifier = { target = POL modifier = timed } add_opinion_modifier = { target = missing modifier = good } add_opinion_modifier = { target = ROOT modifier = good } add_opinion_modifier = { target = POL modifier = good days = 30 }",
        ),
        0,
    );
    assert!(w.diplomacy.opinions.modifiers.is_empty());
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_opinion_modifier = { target = POL modifier = timed }"), 0), None);
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_opinion = { target = POL value > 0 }"), 0), None);
}
#[test]
fn mio_total_opinion_uses_live_relations_and_preserves_unknown_components() {
    let mut w = world();
    let data = Arc::make_mut(&mut Arc::get_mut(&mut w.st).unwrap().opinion_data);
    for (id, value) in [
        ("different_party_types", -10),
        ("fascists_in_government", 15),
        ("at_war", -75),
        ("in_faction", 50),
        ("non_aggression_pact", 25),
        ("huge", 200),
    ] {
        data.insert(id.into(), Some(value));
    }
    w.politics.ideology[0] = aoww_core::country_ai::Ideology::Fascism;
    w.politics.ideology[1] = aoww_core::country_ai::Ideology::Neutrality;
    w.politics.popularity[1][1] = 0.2;
    assert_eq!(diplomatic_opinion_milli(&w, 0, 1), Some(-10_000), "popularity is not a live opinion modifier producer");
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_opinion = { target = POL value > 0 }"), 0), Some(false));
    assert!(change_opinion_modifier(&mut w, 0, 1, "huge", false));
    assert_eq!(script_opinion(&w, 0, 1), 100, "template trust clamp precedes the relation total");
    assert_eq!(diplomatic_opinion_milli(&w, 0, 1), Some(90_000), "the template cap and relation cap are distinct");
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_opinion = { target = POL value > 89 }"), 0), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_opinion = { target = POL value > 99 }"), 0), Some(false));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_opinion = { target = POL value > 100 }"), 0), Some(false));
    assert_eq!(script_opinion(&w, 1, 0), 0, "direction does not reverse");
    assert!(change_opinion_modifier(&mut w, 0, 1, "huge", true));
    w.politics.popularity[1][1] = 0.0;
    assert_eq!(diplomatic_opinion_milli(&w, 0, 1), Some(-10_000));
    w.diplomacy.non_aggression.push((0, 1, 3, 0));
    assert_eq!(diplomatic_opinion_milli(&w, 0, 1), Some(15_000));
    w.day = 3;
    assert_eq!(diplomatic_opinion_milli(&w, 0, 1), Some(-10_000), "expired NAP contributes nothing");
    w.diplomacy.factions.leader = vec![Some(0), Some(0)];
    assert_eq!(diplomatic_opinion_milli(&w, 0, 1), Some(40_000));
    Arc::make_mut(&mut Arc::get_mut(&mut w.st).unwrap().opinion_data).insert("in_faction".into(), None);
    assert_eq!(diplomatic_opinion_milli(&w, 0, 1), None, "an active unsupported relation definition stays unknown");
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn original_permanent_modifier_is_loaded_and_applied() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else {
        return;
    };
    let ger = data.tag("GER").unwrap();
    let pol = data.tag("POL").unwrap();
    assert_eq!(w.st.opinion_data.get("anti_comintern_pact_opinion"), Some(&Some(25)));
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("add_opinion_modifier = { target = POL modifier = anti_comintern_pact_opinion }"),
        ger,
    );
    assert_eq!(script_opinion(&w, ger, pol), 25);
    assert_eq!(script_opinion(&w, pol, ger), 0);
}
fn decay_world() -> World {
    use aoww_core::opinions::OpinionExtra;
    let mut w = world();
    let st = Arc::get_mut(&mut w.st).unwrap();
    let data = Arc::make_mut(&mut st.opinion_data);
    for (id, v) in [("fade", 10), ("slow", -30), ("capped", 50), ("floored", -50), ("trade_fade", 20), ("trade_flat", 5)] {
        data.insert(id.into(), Some(v));
    }
    st.opinion_duration = Arc::new(HashMap::from([("slow".into(), 3600)]));
    st.opinion_extra = Arc::new(HashMap::from([
        ("fade".into(), OpinionExtra { decay_milli: 500, ..Default::default() }),
        ("slow".into(), OpinionExtra { decay_milli: 125, ..Default::default() }),
        ("capped".into(), OpinionExtra { max_trust: Some(30), ..Default::default() }),
        ("floored".into(), OpinionExtra { min_trust: Some(-10), decay_milli: 1000, ..Default::default() }),
        ("trade_fade".into(), OpinionExtra { decay_milli: 2000, trade: true, ..Default::default() }),
        ("trade_flat".into(), OpinionExtra { trade: true, ..Default::default() }),
    ]));
    w
}
#[test]
fn decay_follows_calendar_months_and_cleanup_removes_zero_whole_instances() {
    let mut w = decay_world();
    change_opinion_modifier(&mut w, 0, 1, "fade", false);
    change_opinion_modifier(&mut w, 0, 1, "slow", false);
    let milli = |w: &World, id: &str| script_opinion_modifier_milli(w, 0, 1, id);
    w.day = 30;
    tick_opinion_decay(&mut w).unwrap();
    assert_eq!(milli(&w, "fade"), Some(10_000), "January31 is not a month transition");
    w.day = 31;
    tick_opinion_decay(&mut w).unwrap();
    assert_eq!((milli(&w, "fade"), milli(&w, "slow")), (Some(9_500), Some(-29_875)));
    for year in 1936..=1937 {
        for month in 1..=12 {
            let day = aoww_core::sim::world_day::day_of((year, month, 1));
            if day > 31 {
                w.day = day;
                tick_opinion_decay(&mut w).unwrap();
            }
        }
    }
    assert_eq!(milli(&w, "fade"), Some(0));
    assert!(has_script_opinion_modifier(&w, 0, 1, "fade"), "cleanup is a separate consumer");
    w.day = 3600;
    assert_eq!(milli(&w, "slow"), None, "the timer is expired");
    tick_opinion_expiry(&mut w);
    assert!(!has_script_opinion_modifier(&w, 0, 1, "fade"));
    assert!(w.diplomacy.opinions.started.is_empty());
    assert!(w.diplomacy.opinions.amounts.is_empty());
}
#[test]
fn duplicate_add_accumulates_current_calendar_decayed_amount() {
    let mut w = decay_world();
    change_opinion_modifier(&mut w, 0, 1, "fade", false);
    w.day = 31;
    tick_opinion_decay(&mut w).unwrap();
    change_opinion_modifier(&mut w, 0, 1, "fade", false);
    assert_eq!(script_opinion_modifier_milli(&w, 0, 1, "fade"), Some(19_500));
    w.day = 59;
    tick_opinion_decay(&mut w).unwrap();
    assert_eq!(script_opinion_modifier_milli(&w, 0, 1, "fade"), Some(19_000));
    change_opinion_modifier(&mut w, 0, 1, "slow", false);
    w.day = 90;
    tick_opinion_decay(&mut w).unwrap();
    assert_eq!(script_opinion_milli(&w, 0, 1, false), 18_500 - 29_875);
    assert_eq!(script_opinion(&w, 0, 1), -11);
    change_opinion_modifier(&mut w, 0, 1, "slow", true);
    assert!(w.diplomacy.opinions.started.iter().all(|e| e.2 != "slow"));
}
#[test]
fn min_and_max_trust_bound_the_value_and_trade_opinion_is_kept_apart() {
    let mut w = decay_world();
    for id in ["capped", "floored", "trade_fade", "trade_flat", "fade"] {
        change_opinion_modifier(&mut w, 0, 1, id, false);
    }
    let milli = |w: &World, id: &str| script_opinion_modifier_milli(w, 0, 1, id).unwrap();
    assert_eq!(milli(&w, "capped"), 30_000, "max_trust 30 caps the 50");
    assert_eq!(milli(&w, "floored"), -10_000, "min_trust -10 holds the -50 up");
    assert_eq!(script_opinion(&w, 0, 1), 30 - 10 + 10, "diplomatic: capped, floored and fade");
    assert_eq!(script_trade_opinion(&w, 0, 1), 25, "trade: 20 and 5");
    w.day = 31;
    tick_opinion_decay(&mut w).unwrap();
    assert_eq!(script_trade_opinion(&w, 0, 1), 23, "trade_fade lost 2");
    assert_eq!(script_opinion(&w, 0, 1), 30 - 9 + 9, "clamped initial -10 decays to -9; fade contributes9.5");
    assert_eq!(script_opinion(&w, 1, 0), 0, "directional");
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn every_original_opinion_modifier_definition_is_now_understood() {
    let Some((w, _)) = aoww_core::testkit::real_world(WarMode::None) else {
        return;
    };
    let unknown: Vec<_> = w.st.opinion_data.iter().filter(|(_, v)| v.is_none()).map(|(k, _)| k.clone()).collect();
    // `guarantee` is defined twice; the later one's `target = yes` is now read (v137).
    assert!(unknown.is_empty(), "definitions with an unsupported key: {unknown:?}");
    let decaying = w.st.opinion_extra.values().filter(|e| e.decay_milli > 0).count();
    let trade = w.st.opinion_extra.values().filter(|e| e.trade).count();
    assert!(decaying >= 37 && trade >= 54, "decaying {decaying}, trade {trade}");
    assert!(w.st.opinion_extra.values().any(|e| e.decay_milli == 125), "0.125 is read exactly");
    assert!(w.st.opinion_extra.values().any(|e| e.min_trust == Some(-10)) && w.st.opinion_extra.values().any(|e| e.max_trust == Some(100)));
}
