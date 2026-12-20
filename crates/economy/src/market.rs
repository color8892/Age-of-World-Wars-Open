//! The daily resource market: an AI buyer fills each resource deficit deal by deal,
//! first come, first served (engine rule, docs/economy-supply.md#resource-market).

use aoww_types::CountryId;

/// What the market reads from the world while one buyer fills its deficits. The route
/// checks take `&mut self` because the world caches them; they are called lazily, in
/// the same order as the sellers are tried, so the caches fill exactly as before.
pub trait MarketWorld {
    /// Whether `seller` may sell to `buyer` at all: alive, not at war, no embargo either way.
    fn may_sell(&self, buyer: CountryId, seller: CountryId) -> bool;
    /// Units one deal of `resource` buys when `buyer` buys from `seller`.
    fn deal_units(&self, buyer: CountryId, seller: CountryId, resource: usize) -> i32;
    /// The share (0 to 1) of what `seller` still keeps back that `buyer`'s trade terms open to it.
    fn kept_back_share(&self, seller: CountryId, buyer: CountryId) -> f64;
    /// Convoys one unit of `resource` needs over sea.
    fn convoys_per_unit(&self, resource: usize) -> f32;
    /// Whether the two capitals are connected over land.
    fn land_connected(&mut self, buyer: CountryId, seller: CountryId) -> bool;
    /// Whether a sea trade route from `seller` to `buyer` exists.
    fn sea_route_open(&mut self, buyer: CountryId, seller: CountryId) -> bool;
}

/// The units of a seller's kept-back share `left` a buyer with `share` of it may take: all of it at a share
/// of 1, none at 0, otherwise that share of what is left, rounded down.
pub fn usable_kept_back(left: i32, share: f64) -> i32 {
    if share >= 1.0 {
        left
    } else if share > 0.0 {
        aoww_types::cast::f64_to_i32((left.max(0) as f64 * share).floor())
    } else {
        0
    }
}

/// One deal a buyer placed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Deal {
    pub seller: u16,
    pub resource: usize,
    pub units: i32,
    pub sea: bool,
}

/// What one buyer brings to the market.
#[derive(Clone, Copy, Debug)]
pub struct Buyer<'a, const N: usize> {
    pub id: u16,
    /// Need minus own production per resource; only positive entries are bought.
    pub deficits: &'a [i32; N],
    /// Civilian factories still free to pay for deals; each deal costs one.
    pub free_civs: i64,
    /// Convoys already promised to the buyer's kept deals.
    pub convoys_used: f32,
    /// Convoys the buyer has free.
    pub free_convoys: f32,
}

/// Fills `buyer`'s deficits from the offers, resource by resource. For each deal the
/// sellers are tried in country order and the first that can fill a whole deal wins; a
/// privileged buyer takes from its share of the seller's kept-back units (`extra_offers`) first. A
/// deficit stops when it is covered, the buyer has no free factory left, or no seller
/// can fill a deal. Returns the deals in the order they were placed.
pub fn fill_deficits<const N: usize>(
    world: &mut impl MarketWorld,
    buyer: Buyer<'_, N>,
    countries: u16,
    offers: &mut [[i32; N]],
    extra_offers: &mut [[i32; N]],
) -> Vec<Deal> {
    clear_orders(world, buyer, countries, offers, extra_offers, OrderPolicy::InOrder).deals
}

/// Furthest step reached by an unsatisfied order. Only actual seller checks
/// contribute to this result. A factory exhausted before quoting has priority.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum BlockedBy {
    NoWholeLot,
    Access,
    SeaRoute,
    Convoys,
    Factories,
    Manual,
    Shipment,
}

pub struct Settlement<const N: usize> {
    pub deals: Vec<Deal>,
    pub stopped: [Option<BlockedBy>; N],
}

pub type Priority<'a, const N: usize> = &'a dyn Fn(&[i32; N], usize, i32) -> (u64, u64);

/// A scored buyer re-evaluates its bottlenecks after each transaction. Its
/// first viable land quote conserves convoys for markets reachable only by sea.
#[derive(Clone, Copy)]
pub enum OrderPolicy<'a, const N: usize> {
    InOrder,
    Productive(Priority<'a, N>),
}

#[derive(Clone, Copy)]
struct Quote {
    deal: Deal,
    reserved: i32,
    convoys: f32,
}

struct Offers<'a, const N: usize> {
    public: &'a mut [[i32; N]],
    reserved: &'a mut [[i32; N]],
    countries: u16,
}

impl<const N: usize> Offers<'_, N> {
    fn quote(&self, world: &mut impl MarketWorld, buyer: Buyer<'_, N>, resource: usize, prefer_land: bool) -> Result<Quote, BlockedBy> {
        let id = CountryId(buyer.id);
        let mut blocked = BlockedBy::NoWholeLot;
        let mut overseas = None;
        for seller in 0..self.countries {
            if seller == buyer.id {
                continue;
            }
            let s = CountryId(seller);
            let (Some(&open), Some(&held)) =
                (self.public.get(s.index()).and_then(|r| r.get(resource)), self.reserved.get(s.index()).and_then(|r| r.get(resource)))
            else {
                continue;
            };
            if open <= 0 && held <= 0 {
                continue;
            }
            let units = world.deal_units(id, s, resource);
            if units <= 0 || open.saturating_add(held) < units {
                continue;
            }
            let extra = usable_kept_back(held, world.kept_back_share(s, id));
            if !world.may_sell(id, s) || open.saturating_add(extra) < units {
                blocked = blocked.max(BlockedBy::Access);
                continue;
            }
            let sea = !world.land_connected(id, s);
            if sea && overseas.is_some() {
                continue;
            }
            if sea && !world.sea_route_open(id, s) {
                blocked = blocked.max(BlockedBy::SeaRoute);
                continue;
            }
            let convoys = if sea { world.convoys_per_unit(resource) * units as f32 } else { 0.0 };
            if sea && buyer.convoys_used + convoys > buyer.free_convoys {
                blocked = BlockedBy::Convoys;
                continue;
            }
            let quote = Quote { deal: Deal { seller, resource, units, sea }, reserved: units.min(extra), convoys };
            if !prefer_land || !sea {
                return Ok(quote);
            }
            overseas = Some(quote);
        }
        overseas.ok_or(blocked)
    }

    fn place(&mut self, quote: Quote) {
        let Deal { resource, seller, units, .. } = quote.deal;
        if let Some(cell) = self.public.get_mut(seller as usize).and_then(|r| r.get_mut(resource)) {
            *cell -= units - quote.reserved;
        }
        if let Some(cell) = self.reserved.get_mut(seller as usize).and_then(|r| r.get_mut(resource)) {
            *cell -= quote.reserved;
        }
    }
}

pub fn clear_orders<const N: usize>(
    world: &mut impl MarketWorld,
    mut buyer: Buyer<'_, N>,
    countries: u16,
    offers: &mut [[i32; N]],
    extra_offers: &mut [[i32; N]],
    policy: OrderPolicy<'_, N>,
) -> Settlement<N> {
    let mut book = Offers { public: offers, reserved: extra_offers, countries };
    let mut result = Settlement { deals: Vec::new(), stopped: [None; N] };
    let mut remaining = *buyer.deficits;
    let mut quotes: [Option<Quote>; N] = [None; N];
    while buyer.free_civs > 0 {
        let mut best = None;
        for (r, ((&deficit, cached), stopped)) in remaining.iter().zip(&mut quotes).zip(&mut result.stopped).enumerate() {
            if deficit <= 0 || stopped.is_some() {
                continue;
            }
            // Other resources cannot spend this seller's stock. Only a shared
            // convoy reservation can invalidate an outstanding quote.
            let quote = match *cached {
                Some(q) if !q.deal.sea || buyer.convoys_used + q.convoys <= buyer.free_convoys => q,
                _ => match book.quote(world, buyer, r, matches!(policy, OrderPolicy::Productive(_))) {
                    Ok(q) => {
                        *cached = Some(q);
                        q
                    }
                    Err(reason) => {
                        *stopped = Some(reason);
                        continue;
                    }
                },
            };
            let score = match policy {
                OrderPolicy::InOrder => {
                    best = Some(((0, 0), quote));
                    break;
                }
                OrderPolicy::Productive(priority) => priority(&remaining, r, quote.deal.units.min(deficit)),
            };
            if best.is_none_or(|(old, _)| score > old) {
                best = Some((score, quote))
            }
        }
        let Some((_, quote)) = best else { break };
        let r = quote.deal.resource;
        let (Some(deficit), Some(cached)) = (remaining.get_mut(r), quotes.get_mut(r)) else { break };
        book.place(quote);
        buyer.free_civs -= 1;
        buyer.convoys_used += quote.convoys;
        *deficit -= quote.deal.units;
        *cached = None;
        result.deals.push(quote.deal);
    }
    for (&left, reason) in remaining.iter().zip(&mut result.stopped) {
        if left > 0 && reason.is_none() {
            *reason = Some(BlockedBy::Factories)
        }
    }
    result
}

#[cfg(test)]
#[path = "market_tests.rs"]
mod tests;
