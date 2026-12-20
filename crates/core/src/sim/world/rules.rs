//! Country rules (`set_rule = { can_create_factions = no ... }`, and the `rule = { }` block of an
//! idea): what a country may do. See docs/scripting.md#script-country-rules.
//!
//! A rule nobody gave a value is not a restriction, so countries behave as before until a script
//! or an idea says otherwise. A script's `set_rule` is kept per country and wins over the rules of
//! the ideas the country holds; between ideas the later one in the country's list wins (the game
//! does not document how ideas combine).
use super::World;

/// The rules that are honoured, with where they bite.
pub(crate) const RULES: [&str; 6] = [
    // Kept and readable. The game's "create faction" diplomatic action is not modelled, and the
    // `create_faction` effect is not held back by it (focuses create factions for countries that
    // may not do so by themselves).
    "can_create_factions",
    // Faction invitations and join requests involving the country are refused.
    "can_join_factions",
    // The country cannot justify a war goal, and the war AI does not pick it as an attacker. A war
    // goal it already has can still be used, and scripted `declare_war_on` is not blocked: the
    // game says the rule "prevents generating wargoals, but not using existing ones".
    "can_not_declare_war",
    // The country cannot use the equipment market (`has_market_access_with`, purchases, sales).
    "can_access_market",
    "can_use_kamikaze_pilots",
    "can_send_volunteers",
];

pub use aoww_world::country_rule;

/// Sets a rule for `c`. False for a rule that is not modelled (the caller reports it).
pub(crate) fn set_country_rule(w: &mut World, c: u16, rule: &str, value: bool) -> bool {
    if !RULES.contains(&rule) {
        return false;
    }
    match w.script_vars.country_rules.get_mut(c as usize) {
        Some(rules) => {
            rules.insert(rule.to_owned(), value);
            true
        }
        None => false,
    }
}

/// `clear_rule`: forgets what a script set, so the ideas' rules (or none) apply again.
pub(crate) fn clear_country_rule(w: &mut World, c: u16, rule: &str) -> bool {
    w.script_vars.country_rules.get_mut(c as usize).is_some_and(|rules| rules.remove(rule).is_some())
}

#[cfg(any(test, feature = "test-support"))]
pub fn may_create_factions(w: &World, c: u16) -> bool {
    crate::sim::rules::country_rule(w, c, "can_create_factions") != Some(false)
}

pub(crate) fn may_join_factions(w: &World, c: u16) -> bool {
    crate::sim::rules::country_rule(w, c, "can_join_factions") != Some(false)
}

pub(crate) fn may_generate_wargoals(w: &World, c: u16) -> bool {
    crate::sim::rules::country_rule(w, c, "can_not_declare_war") != Some(true)
}

/// A subject that may not start wars: it is a subject and nothing (its autonomy level, an idea
/// or a script) says it may. Such a country neither justifies war goals nor picks fights.
pub(crate) fn restricted_subject(w: &World, c: u16) -> bool {
    crate::sim::world_autonomy::is_puppet(w, c) && crate::sim::rules::country_rule(w, c, "can_not_declare_war") != Some(false)
}

pub(crate) fn state_country_rules(w: &mut World, b: &mut crate::save::Bin) {
    b.vec(&mut w.script_vars.country_rules);
    if w.script_vars.country_rules.len() != w.st.n_countries
        || w.script_vars.country_rules.iter().flatten().any(|(k, _)| !RULES.contains(&k.as_str()))
    {
        b.fail("invalid country rules");
    }
}
