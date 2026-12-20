//! Trade state: each country's active imports and its daily resource books
//! (production, need, shortage, imports, exports), plus the capital-to-capital
//! route cache. The daily market run that fills them stays in Core, which reads
//! the other domains; this module owns the records and their save encoding.

use aoww_save::{Bin, Saveable};
use aoww_types::res;
use std::collections::HashMap;

/// An active import: `factories` deals of one resource, each deal worth the
/// resource's `cic` in civilian factories (8 units at 0.125) and, over sea,
/// costing its `convoys` per unit in shipping.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct Trade {
    pub seller: u16,
    /// Index in `res::NAMES`.
    pub res: u8,
    pub factories: i32,
    /// Placed by the player: the AI leaves it alone (and adds none for the
    /// country once it has any).
    pub manual: bool,
    /// The route runs over sea and needs convoys.
    pub sea: bool,
}

impl Saveable for Trade {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}

/// Derived overland reachability for a pair of countries in ascending ID order.
/// A capital can move or disappear without advancing the day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CachedLandRoute {
    pub checked_day: u32,
    pub capitals: [aoww_types::ProvinceId; 2],
    pub connected: bool,
}

#[derive(Clone)]
pub struct TradeState {
    /// Per country: active imports (see `Trade`), the trade panel's rows.
    pub trades: Vec<Vec<Trade>>,
    /// Per country: the player manages its imports, so the AI adds none.
    pub trade_manual: Vec<bool>,
    /// Resources produced per day (controlled states plus synthetic
    /// refineries), what the production lines would consume, and what was
    /// bought and sold on the market today. Derived, but saved so a load
    /// shows the trade panel at once.
    pub res_production: Vec<[i32; res::N]>,
    pub res_need: Vec<[i32; res::N]>,
    /// How much of that need was not covered, per resource (0..1): it caps
    /// the affected production lines' output.
    pub res_shortage: Vec<[f32; res::N]>,
    pub res_imported: Vec<[i32; res::N]>,
    pub res_exported: Vec<[i32; res::N]>,
    /// Rechecked on a change of either endpoint or after 45 days. Not saved.
    pub routes: HashMap<(u16, u16), CachedLandRoute>,
}

impl TradeState {
    /// Empty books for `countries` countries.
    pub fn new(countries: usize) -> Self {
        Self {
            trades: vec![Vec::new(); countries],
            trade_manual: vec![false; countries],
            res_production: vec![[0; res::N]; countries],
            res_need: vec![[0; res::N]; countries],
            res_shortage: vec![[0.0; res::N]; countries],
            res_imported: vec![[0; res::N]; countries],
            res_exported: vec![[0; res::N]; countries],
            routes: HashMap::new(),
        }
    }

    /// Civilian factories a country spends on its imports.
    pub fn trade_civs(&self, c: u16) -> i32 {
        self.trades.get(c as usize).map_or(0, |ts| ts.iter().map(|t| t.factories).sum())
    }

    /// The saved fields, in save order; the route cache is rebuilt, not saved.
    pub fn state(&mut self, b: &mut Bin, countries: usize) {
        b.vec_len(&mut self.trades, countries);
        b.vec_len(&mut self.trade_manual, countries);
        b.res_vec_len(&mut self.res_production, countries);
        b.res_vec_len(&mut self.res_need, countries);
        b.res_vec_len(&mut self.res_shortage, countries);
        b.res_vec_len(&mut self.res_imported, countries);
        b.res_vec_len(&mut self.res_exported, countries);
    }
}

/// Units one trade deal buys given base resource units, buyer cost bonus, and optional privilege cost factor.
pub fn deal_units_for_terms(base_units: i32, buyer_cost_bonus: f64, privilege_cost_factor: Option<f64>) -> i32 {
    let bonus = aoww_types::cast::f64_to_i32(buyer_cost_bonus.round());
    let Some(cost) = privilege_cost_factor else {
        return (base_units - bonus).max(1);
    };
    ((aoww_types::cast::f64_to_i32(((base_units as f64) / (1.0 + cost) + 1e-6).floor())).max(base_units) - bonus).max(1)
}

/// Shrinks a manual trade contract's factory count to the deals its delivered units still fill.
pub fn manual_contract_deal_fit(delivered_units: i32, per_deal: i32, max_factories: i32) -> i32 {
    let per_deal = per_deal.max(1);
    ((delivered_units + per_deal - 1) / per_deal).min(max_factories)
}

/// Computes public export offers and privileged kept-back offers per country.
pub fn compute_market_offers<const N: usize>(
    production: &[[i32; N]],
    min_export_shares: &[f32],
    kept_back_shares: &[f64],
) -> (Vec<[i32; N]>, Vec<[i32; N]>) {
    let offers: Vec<[i32; N]> = production
        .iter()
        .zip(min_export_shares)
        .map(|(&p, &share)| p.map(|v| aoww_types::cast::f64_to_i32(f64::from(v as f32 * share))))
        .collect();
    let mut extra_offers = vec![[0i32; N]; production.len()];
    for (s, &extra) in kept_back_shares.iter().enumerate() {
        if extra > 0.0 && s < extra_offers.len() {
            let (Some(slot), Some(produced), Some(offered)) = (extra_offers.get_mut(s), production.get(s), offers.get(s)) else {
                continue;
            };
            for (value, (&made, &sold)) in slot.iter_mut().zip(produced.iter().zip(offered)) {
                *value = aoww_types::cast::f64_to_i32(extra * (made - sold).max(0) as f64);
            }
        }
    }
    (offers, extra_offers)
}

#[cfg(test)]
#[path = "trade_unit_tests.rs"]
mod tests;
