//! Arrangements a targeted modifier makes between two countries (engine rule, docs/country.md#targeted-economy):
//! `cic_to_target_factor` and `mic_to_target_factor` hand a share of the source's civilian and military factories
//! to the target, `extra_trade_to_target_factor` and `trade_cost_for_target_factor` give the target the same trade
//! terms an overlord has. They are the any-country version of what a subject level gives its overlord.

use super::{HashMap, PoliticsHost, World, subject_tier};
use crate::targeted_decision_candidates::TargetId;
use crate::targeted_runtime_state::selected_targeted_instances;
use aoww_script::Script;
use aoww_types::CountryId;

/// The lowest total trade cost factor a buyer can reach by stacking a subject level and targeted terms
/// (engine rule): −0.9, a puppet's level, so a deal buys at most ten times the standard units and the
/// unit division in `deal_units` never reaches zero or below.
pub const MIN_TRADE_COST_FACTOR: f64 = -0.9;

/// One arrangement: `source` hands to `target`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TargetedEconomy {
    pub source: u16,
    pub target: u16,
    pub cic: f64,
    pub mic: f64,
    pub extra_trade: f64,
    pub trade_cost: f64,
}

/// Every (seller, buyer) pair's trade terms and every seller's kept-back pool factor, read once where many deals
/// are priced (the daily market, the manual contracts).
#[derive(Clone, Debug, Default)]
pub struct TradeTerms {
    terms: HashMap<(u16, u16), (f64, f64)>,
    /// Per seller: the share of what it does not offer that it keeps back for its privileged buyers.
    kept_back: Vec<f64>,
}

impl TradeTerms {
    /// [`trade_privilege`] for the pair.
    pub fn get(&self, seller: CountryId, buyer: CountryId) -> Option<(f64, f64)> {
        self.terms.get(&(seller.raw(), buyer.raw())).copied()
    }

    /// The seller's kept-back pool factor (0 when it keeps nothing back).
    pub fn kept_back(&self, seller: CountryId) -> f64 {
        self.kept_back.get(seller.index()).copied().unwrap_or(0.0)
    }

    /// The share of the seller's kept-back pool `buyer` may use (engine rule): its own extra-trade term over the
    /// biggest one the seller grants, so the buyer with the best terms uses the whole pool, a buyer with half of
    /// them half of what is left, and a buyer with no extra-trade term none of it.
    pub fn kept_back_share(&self, seller: CountryId, buyer: CountryId) -> f64 {
        let extra = self.get(seller, buyer).map_or(0.0, |(extra, _)| extra);
        let pool = self.kept_back(seller);
        if extra > 0.0 && pool > 0.0 { (extra / pool).min(1.0) } else { 0.0 }
    }
}

/// Calls `f` with each `targeted_modifier` block in force for `actor`: its ideas, its active ordinary decisions
/// and its selected targeted decisions, each with the country `FROM` stands for and the source constants.
pub fn for_each_targeted_block(w: &World, actor: u16, mut f: impl FnMut(Option<u16>, &Script, Option<&HashMap<String, String>>)) {
    for id in w.politics.ideas.get(actor as usize).into_iter().flatten() {
        if let Some(def) = w.st.idea_data.ideas.get(id) {
            for source in &def.targeted_modifiers {
                f(None, &source.block, Some(&source.constants));
            }
        }
    }
    for &(id, end) in w.statecraft.decisions.decisions_active.get(actor as usize).into_iter().flatten() {
        if end <= w.day {
            continue;
        }
        if let Some(def) = w.st.decision_data.decisions.get(id as usize) {
            for source in &def.targeted_modifiers {
                f(None, &source.block, Some(&source.constants));
            }
        }
    }
    if let Ok(selected) = selected_targeted_instances(w, CountryId(actor)) {
        for instance in selected {
            let from = match instance.target {
                TargetId::Country(c) => Some(c),
                _ => None,
            };
            if let Some(def) = w.st.targeted_decisions.find_record(&instance.category_id, &instance.decision_id) {
                for item in def.raw_body.items.iter().filter(|i| i.key.as_deref() == Some("targeted_modifier")) {
                    if let Some(block) = item.value.as_block() {
                        f(from, block, None);
                    }
                }
            }
        }
    }
}

/// The country a `targeted_modifier` block of `actor` aims at.
pub fn targeted_block_target(w: &World, block: &Script, actor: u16, from: Option<u16>) -> Option<u16> {
    match block.get_str("tag") {
        Some("ROOT" | "THIS") => Some(actor),
        Some("FROM") => from,
        Some(tag) => w.st.tag_lookup.get(tag).copied(),
        None => None,
    }
}

/// The arrangements `actor` makes as the source, merged per target, in the order the blocks are read.
fn targeted_economy_from(w: &World, host: &dyn PoliticsHost, actor: u16) -> Vec<TargetedEconomy> {
    let mut out: Vec<TargetedEconomy> = Vec::new();
    if w.alive.get(actor as usize) != Some(&true) {
        return out;
    }
    for_each_targeted_block(w, actor, |from, block, constants| {
        let Some(target) = targeted_block_target(w, block, actor, from).filter(|&t| t != actor && w.alive.get(t as usize) == Some(&true))
        else {
            return;
        };
        let mut row = TargetedEconomy { source: actor, target, ..Default::default() };
        let mut any = false;
        for item in &block.items {
            let Some(key) = item.key.as_deref() else { continue };
            let slot = match key {
                "cic_to_target_factor" => &mut row.cic,
                "mic_to_target_factor" => &mut row.mic,
                "extra_trade_to_target_factor" => &mut row.extra_trade,
                "trade_cost_for_target_factor" => &mut row.trade_cost,
                _ => continue,
            };
            if let Some(v) = crate::decision_lifecycle::targeted_modifier_number(w, host, &item.value, CountryId(actor), constants) {
                *slot += v;
                any = true;
            }
        }
        if !any {
            return;
        }
        match out.iter_mut().find(|r| r.target == target) {
            Some(r) => {
                r.cic += row.cic;
                r.mic += row.mic;
                r.extra_trade += row.extra_trade;
                r.trade_cost += row.trade_cost;
            }
            None => out.push(row),
        }
    });
    out
}

/// Every arrangement now in force, merged per (source, target).
pub fn targeted_economy_pairs(w: &World, host: &dyn PoliticsHost) -> Vec<TargetedEconomy> {
    (0..aoww_types::cast::to_u16(w.st.n_countries)).flat_map(|actor| targeted_economy_from(w, host, actor)).collect()
}

/// The trade terms `seller` grants, per buyer in the order they arise: the overlord of a subject has the terms
/// of the level; a target of a targeted modifier has what the modifier gives, added on top. Only `seller`'s own
/// level and blocks are read, so one seller's terms are cheap.
fn seller_terms(w: &World, host: &dyn PoliticsHost, seller: CountryId) -> Vec<(u16, (f64, f64))> {
    let mut terms: Vec<(u16, (f64, f64))> = Vec::new();
    if let Some(buyer) = w.diplomacy.subjects.overlord.get(seller.index()).copied().flatten() {
        let resources = w.countries.country_mods.get(seller.index()).map_or(0.0, |m| f64::from(m.resources_to_overlord_factor));
        if let Some(tier) = subject_tier(w, seller.raw()) {
            terms.push((buyer, (tier.extra_trade_to_overlord * (1.0 + resources).max(0.0), tier.overlord_trade_cost)));
        }
    }
    for r in targeted_economy_from(w, host, seller.raw()) {
        // An arrangement that only hands over factories gives no trade terms.
        if r.extra_trade <= 0.0 && r.trade_cost == 0.0 {
            continue;
        }
        let at = match terms.iter().position(|(b, _)| *b == r.target) {
            Some(at) => at,
            None => {
                terms.push((r.target, (0.0, 0.0)));
                terms.len() - 1
            }
        };
        if let Some((_, (extra, cost))) = terms.get_mut(at) {
            *extra += r.extra_trade.max(0.0);
            *cost += r.trade_cost;
        }
    }
    // Stacked terms never make a deal buy more than the best subject level allows.
    for (_, (_, cost)) in &mut terms {
        *cost = cost.max(MIN_TRADE_COST_FACTOR);
    }
    terms
}

/// The trade terms `buyer` has with `seller` besides a plain market deal: the share of what the seller keeps back
/// that the terms give, and the (negative) cost factor on what it pays. `None` for no terms.
pub fn trade_privilege(w: &World, host: &dyn PoliticsHost, seller: CountryId, buyer: CountryId) -> Option<(f64, f64)> {
    seller_terms(w, host, seller).into_iter().find(|(b, _)| *b == buyer).map(|(_, terms)| terms)
}

/// [`trade_privilege`] for every pair, and each seller's kept-back pool: as big as the best extra-trade
/// term it grants any buyer. Built once.
pub fn trade_terms(w: &World, host: &dyn PoliticsHost) -> TradeTerms {
    let n = w.st.n_countries;
    let mut out = TradeTerms { terms: HashMap::new(), kept_back: vec![0.0; n] };
    for seller in 0..aoww_types::cast::to_u16(n) {
        for (buyer, terms) in seller_terms(w, host, CountryId(seller)) {
            if let Some(slot) = out.kept_back.get_mut(seller as usize) {
                *slot = slot.max(terms.0);
            }
            out.terms.insert((seller, buyer), terms);
        }
    }
    out
}
