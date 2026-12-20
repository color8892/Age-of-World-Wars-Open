use aoww_core::game_rules::from_texts;
use aoww_core::pdx;
use std::collections::HashMap;

#[test]
fn rules_take_the_default_option_and_strategies_their_desires() {
    let rules =
        "a = { option = { name = X } default = { name = Y } option = { name = Z } }\nb = { option = { name = P } option = { name = Q } }";
    let strat = "S = { allowed = { original_tag = GER } enable = { has_war = yes } ai_strategy = { type = send_lend_lease_desire id = CHI value = -999 } ai_strategy = { type = befriend id = ITA value = 50 } }\nT = { ai_strategy = { type = befriend id = ITA value = 50 } }";
    let d = from_texts(&[rules.into()], &[strat.into()]);
    assert_eq!(d.rule("a").unwrap().default, "Y");
    assert_eq!(d.rule("a").unwrap().options, ["X", "Y", "Z"]);
    assert_eq!(d.rule("b").unwrap().default, "P");
    assert_eq!(d.lend_lease_desires.len(), 1);
    assert_eq!(d.lend_lease_desires[0].entries, [("CHI".to_owned(), -999)]);
    assert!(d.lend_lease_desires[0].allowed.is_some() && d.lend_lease_desires[0].enable.is_some());
}

#[test]
fn history_wars_keep_their_limits_and_skip_dated_blocks() {
    let (root, _) = pdx::parse(
        "declare_war_on = { target = AAA type = annex_everything }
if = { limit = { has_start_date < 1936.01.02 } declare_war_on = { target = BBB } }
1939.1.1 = { declare_war_on = { target = CCC } }",
    );
    let mut wars = Vec::new();
    aoww_data::world_data::find_history_wars(&root, &mut Vec::new(), &mut wars);
    let found: Vec<_> = wars.iter().map(|w| (w.target.as_str(), w.kind.as_deref(), w.limits.len())).collect();
    assert_eq!(found, [("AAA", Some("annex_everything"), 0), ("BBB", None, 1)]);
}

#[test]
fn strategies_give_their_production_preferences() {
    let strat = "S = { enable = { has_war = yes } ai_strategy = { type = equipment_production_factor id = infantry value = 20 } ai_strategy = { type = equipment_production_min_factories_archetype id = artillery_equipment value = 1 } ai_strategy = { type = equipment_production_min_factories id = armor value = 2 } ai_strategy = { type = role_ratio id = marines value = 0 } }";
    let d = from_texts(&[], &[strat.into()]);
    assert_eq!(d.production_strategies.len(), 1);
    let s = &d.production_strategies[0];
    assert!(s.enable.is_some() && s.allowed.is_none());
    assert_eq!(s.factors.iter().map(|p| (p.id.as_str(), p.archetype, p.value)).collect::<Vec<_>>(), [("infantry", false, 20)]);
    assert_eq!(
        s.min_factories.iter().map(|p| (p.id.as_str(), p.archetype, p.value)).collect::<Vec<_>>(),
        [("artillery_equipment", true, 1), ("armor", false, 2)]
    );
    assert!(d.lend_lease_desires.is_empty());
}

#[test]
fn strategies_give_their_research_preferences() {
    let strat = "S = { allowed = { always = yes } ai_strategy = { type = research_weight_factor id = radar value = 150 } ai_strategy = { type = research_tech id = jet value = 100 } ai_strategy = { type = research_tech id = never value = 0 } }";
    let d = from_texts(&[], &[strat.into()]);
    assert_eq!(d.research_strategies.len(), 1);
    let s = &d.research_strategies[0];
    assert!(s.allowed.is_some() && s.enable.is_none());
    assert_eq!(s.weights, [("radar".to_owned(), 150)]);
    assert_eq!(s.forced, ["jet".to_owned()], "a research_tech with a value of zero is not forced");
    assert!(d.production_strategies.is_empty() && d.lend_lease_desires.is_empty());
}

#[test]
fn strategies_give_their_construction_preferences() {
    let strat = "S = { enable = { has_war = yes } ai_strategy = { type = build_building id = arms_factory target = 1036 value = 25 } ai_strategy = { type = build_building id = infrastructure value = 5 } ai_strategy = { type = building_target id = industrial_complex value = 85 } }";
    let d = from_texts(&[], &[strat.into()]);
    assert_eq!(d.build_strategies.len(), 1);
    let s = &d.build_strategies[0];
    assert!(s.enable.is_some() && s.allowed.is_none());
    assert_eq!(
        s.builds.iter().map(|b| (b.id.as_str(), b.target, b.value)).collect::<Vec<_>>(),
        [("arms_factory", Some(1036), 25), ("infrastructure", None, 5)]
    );
    assert_eq!(s.targets, [("industrial_complex".to_owned(), 85)]);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn has_game_rule_answers_the_defaults_including_country_ai_behaviour() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(aoww_core::sim::WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let rule = |w: &aoww_core::sim::World, r: &str, o: &str| {
        let s =
            aoww_core::pdx::Script::from_block(&pdx::parse(&format!("has_game_rule = {{ rule = {r} option = {o} }}")).0, &HashMap::new());
        aoww_core::script::conditions::trigger(w, &s, ger)
    };
    assert_eq!(rule(&w, "obsolete_focus_branches_visibility", "HIDE"), Some(true));
    assert_eq!(rule(&w, "obsolete_focus_branches_visibility", "SHOW"), Some(false));
    assert_eq!(rule(&w, "allow_wargoals", "LIMITED"), Some(true));
    // Country AI behaviour rules answer from their default too, so historical AI plans gated on
    // `GER_ai_behavior = DEFAULT` can enable.
    assert_eq!(rule(&w, "GER_ai_behavior", "DEFAULT"), Some(true));
    assert_eq!(rule(&w, "GER_ai_behavior", "FASCIST"), Some(false));
    assert_eq!(rule(&w, "no_such_rule", "X"), Some(false));
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[aoww_core::sim::Command::Country(aoww_core::sim::CountryCommand::SetGameRule {
            rule: "allow_wargoals".into(),
            option: "FREE_50".into(),
        })],
    );
    assert_eq!(rule(&w, "allow_wargoals", "FREE_50"), Some(true));
    assert_eq!(rule(&w, "allow_wargoals", "LIMITED"), Some(false));
}
