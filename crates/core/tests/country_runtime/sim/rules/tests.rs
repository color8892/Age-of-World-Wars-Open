use crate::diplomacy::RequestKind;
use crate::sim::CountryId;
use crate::sim::WarMode;
use aoww_core::sim::test_runtime::may_create_factions;
use aoww_core::sim::test_runtime::may_generate_wargoals;
use aoww_core::sim::test_runtime::may_join_factions;
use aoww_core::sim::test_runtime::set_country_rule;
use aoww_core::testkit::steps::is_faction_leader;

#[test]
fn rules_default_to_unrestricted_and_only_known_ones_are_stored() {
    let (mut w, _) = crate::testkit::world(WarMode::None);
    assert!(may_create_factions(&w, 0) && may_join_factions(&w, 0) && may_generate_wargoals(&w, 0));
    assert!(set_country_rule(&mut w, 0, "can_create_factions", false));
    assert!(set_country_rule(&mut w, 0, "can_not_declare_war", true));
    assert!(!set_country_rule(&mut w, 0, "can_puppet", false), "unmodelled rules are refused, not stored");
    assert!(!may_create_factions(&w, 0) && !may_generate_wargoals(&w, 0) && may_join_factions(&w, 0));
    assert!(may_create_factions(&w, 1), "other countries are untouched");
    assert!(set_country_rule(&mut w, 0, "can_create_factions", true));
    assert!(may_create_factions(&w, 0));
}

use crate::testkit::script;

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn set_rule_in_a_script_blocks_factions_and_wars_and_can_be_undone() {
    let Some((mut w, data)) = crate::testkit::real_world(WarMode::None) else { return };
    let (ger, ita, pol) = (data.tag("GER").unwrap(), data.tag("ITA").unwrap(), data.tag("POL").unwrap());
    // can_create_factions is kept but does not hold back the create_faction effect.
    w.diplomacy.factions.leader[ger as usize] = None;
    crate::script::effect_dispatch::run_effects(&mut w, &script("set_rule = { can_create_factions = no }"), ger);
    assert_eq!(aoww_core::sim::rules::country_rule(&w, ger, "can_create_factions"), Some(false));
    crate::script::effect_dispatch::run_effects(&mut w, &script("create_faction = test"), ger);
    assert!(is_faction_leader(&w, ger), "focuses create factions for countries that may not do it themselves");
    crate::script::effect_dispatch::run_effects(&mut w, &script("clear_rule = { can_create_factions = yes }"), ger);
    assert_eq!(
        aoww_core::sim::rules::country_rule(&w, ger, "can_create_factions"),
        Some(true),
        "cleared: the rule of Germany's own idea (sour_loser) applies again"
    );
    // Joining: ITA refuses once it may not join; the leader's invitation is not possible either.
    w.diplomacy.factions.leader[ita as usize] = None;
    assert!(crate::diplomacy::can_request(&w, ger, ita, RequestKind::FactionInvite));
    crate::script::effect_dispatch::run_effects(&mut w, &script("set_rule = { can_join_factions = no }"), ita);
    assert!(!crate::diplomacy::can_request(&w, ger, ita, RequestKind::FactionInvite));
    assert!(!crate::diplomacy::can_request(&w, ita, ger, RequestKind::FactionJoin));
    // War: no justifying, no declaring, not picked by the war AI.
    w.politics.political_power[pol as usize] = 100_000;
    assert_ne!(crate::country_ai::diplomacy_war::diplo_status(&w, CountryId(pol), ger) & crate::sim::diplo::CAN_JUSTIFY, 0);
    crate::script::effect_dispatch::run_effects(&mut w, &script("set_rule = { can_not_declare_war = yes }"), pol);
    assert_eq!(crate::country_ai::diplomacy_war::diplo_status(&w, CountryId(pol), ger) & crate::sim::diplo::CAN_JUSTIFY, 0);
    w.statecraft.war_goals.wargoals[pol as usize].push(ger);
    assert_ne!(
        crate::country_ai::diplomacy_war::diplo_status(&w, CountryId(pol), ger) & crate::sim::diplo::CAN_DECLARE,
        0,
        "a war goal it already has can still be used"
    );
    // An idea's `rule = { }` block applies while the country holds it; a script overrides it.
    let eth = data.tag("ETH").unwrap();
    assert!(may_join_factions(&w, eth));
    w.politics.ideas[eth as usize].push("ETH_on_our_own_idea".into());
    assert!(!may_join_factions(&w, eth), "the idea forbids joining factions");
    assert_eq!(aoww_core::sim::rules::country_rule(&w, eth, "can_join_factions"), Some(false));
    crate::script::effect_dispatch::run_effects(&mut w, &script("set_rule = { can_join_factions = yes }"), eth);
    assert!(may_join_factions(&w, eth), "set_rule wins over the idea");
    crate::script::effect_dispatch::run_effects(&mut w, &script("clear_rule = { can_join_factions = yes }"), eth);
    assert!(!may_join_factions(&w, eth), "cleared: the idea applies again");
    w.politics.ideas[eth as usize].retain(|i| i != "ETH_on_our_own_idea");
    assert!(may_join_factions(&w, eth));
    // A rule that is not modelled is left alone (and reported, not stored).
    crate::script::effect_dispatch::run_effects(&mut w, &script("set_rule = { can_puppet = no }"), pol);
    assert_eq!(aoww_core::sim::rules::country_rule(&w, pol, "can_puppet"), None);
}
