//! All native peace action modifiers share the formal quote/demand consumer.
use super::{PeaceAction, World};
use crate::PoliticsHost;
use aoww_script::Script;
use aoww_types::CountryId;
use std::collections::BTreeSet;

fn unresolved(host: &dyn PoliticsHost, id: &str, reason: &str) {
    static SEEN: std::sync::OnceLock<std::sync::Mutex<BTreeSet<(String, String)>>> = std::sync::OnceLock::new();
    if let Ok(mut seen) = SEEN.get_or_init(Default::default).lock()
        && seen.len() < 64
        && seen.insert((id.to_owned(), reason.to_owned()))
    {
        host.diag_msg(&format!("peace cost unresolved: {id}: {reason}"));
    }
}
pub(super) fn peace_action_modified_cost(
    w: &World,
    host: &dyn PoliticsHost,
    defeated: u16,
    bidder: u16,
    state: u32,
    recipient: u16,
    action: PeaceAction,
    base: f64,
) -> Option<f64> {
    let token = match action {
        PeaceAction::Take => "take_states",
        PeaceAction::Puppet => "puppet",
        PeaceAction::Liberate => "liberate",
    };
    let mut selected = BTreeSet::new();
    if let Some(leader) = *w.diplomacy.factions.leader.get(bidder as usize)? {
        for rule in w.diplomacy.factions.rules.get(leader as usize)? {
            let Some(definition) = w.st.faction_rule_defs.rules.get(rule) else {
                unresolved(host, rule, "unknown active faction rule");
                return None;
            };
            if definition.kind == "peace_conference_rules" {
                selected.extend(definition.peace_action_modifiers.iter().map(String::as_str));
            }
        }
    }
    // Resolve references before multiplication; missing identities are not
    // neutral factors. Duplicate references in different rules apply once.
    for id in &selected {
        if !w.st.peace_rules.cost_modifiers.get(*id).is_some_and(|m| m.faction) {
            unresolved(host, id, "active faction reference is missing or not a faction modifier");
            return None;
        }
    }
    // Borrow rows in deterministic catalog ID order. The rules reducer
    // preserves per-step multiplication and evaluates only applicable gates.
    let modifiers = w.st.peace_rules.cost_modifiers.iter().map(|(id, modifier)| aoww_rules::peace_quote::ModifierView {
        id: id.as_str(),
        actions: &modifier.actions,
        faction: modifier.faction,
        selected: modifier.faction && selected.contains(id.as_str()),
        multiplier: modifier.multiplier,
        enable: modifier.enable.as_ref(),
    });
    match aoww_rules::peace_quote::modified_cost(base, token, modifiers, |enable: Option<&Script>| {
        enable
            .map_or(Some(true), |script| host.peace_cost_modifier_answer(w, defeated, CountryId(bidder), state, recipient, action, script))
    }) {
        Ok(cost) => Some(cost),
        Err(error) => {
            unresolved(host, error.id, error.reason.message());
            None
        }
    }
}
