//! Resources and trade: civilian-factory trade deals, resource needs, convoys and
//! equipment needs.

mod settlement;
use crate::EconomyHost;
use crate::equipment_conversion::{conversion_inputs, equipment_conversion};
use crate::equipment_designs::{line_resource_cost, production_line_technology_ready};
use crate::equipment_readiness::division_equipment_missing;
use crate::market::{is_embargoed_by, market_civs_paid};
use crate::production::{category_speed, design_speed};
use crate::world_view::{EconomyMut, EconomyRead};
mod extraction;
use aoww_country::ai::CONSUMER_GOODS;
use aoww_economy::market::{BlockedBy, OrderPolicy};
use aoww_economy::trade::{CachedLandRoute, Trade};
use aoww_logistics::shipments::SeaRoute;
use aoww_types::CountryId;
use aoww_world::helpers::state_population;
use aoww_world::{
    Commerce, FULL, KINDS, OFFSITE_CIV, OFFSITE_MIL, World, naval_base_level, res, state_has_core, state_holder, template_of,
};
pub use extraction::{industrial_infrastructure_resource_bonus, resource_production, resource_project_gains};
pub use settlement::{DealReceipt, LineDemand, MarketAccount};
use std::collections::HashMap;

pub trait TradeTermsQuery {
    fn get(&self, seller: CountryId, buyer: CountryId) -> Option<(f64, f64)>;
    fn kept_back(&self, seller: CountryId) -> f64;
    fn kept_back_share(&self, seller: CountryId, buyer: CountryId) -> f64;
}

/// Civilian factories the country spends on its resource import deals
/// or earn it (as a seller), one per deal of 8 units.
pub fn trade_civs(w: &World, c: u16) -> i32 {
    w.commerce.trade.trade_civs(c)
}

/// Units one deal of resource `r` buys, from its `cic` (8 at the vanilla 0.125).
pub fn units_per_deal(w: &World, r: usize) -> i32 {
    w.st.resource_data.units_per_factory(r)
}

pub use aoww_world::subject_tier;

/// Units one deal of `r` buys when `buyer` buys from `seller`.
pub fn deal_units(w: &World, host: &dyn crate::EconomyProductionHost, buyer: CountryId, seller: CountryId, r: usize) -> i32 {
    deal_units_with(w, buyer, r, host.trade_privilege(w, seller, buyer))
}

/// Convoy requirement for a deal `buyer` makes: it ships as many units as the deal buys.
pub fn deal_convoy_need(w: &World, host: &dyn crate::EconomyProductionHost, buyer: CountryId, t: &Trade) -> f32 {
    deal_convoy_need_with(w, buyer, t, host.trade_privilege(w, CountryId(t.seller), buyer))
}

/// Return the row to use and whether it needs to be installed. Read-only
/// queries and daily settlement must agree after relocation or capitulation.
fn land_route(commerce: &Commerce, read: &EconomyRead<'_>, key: (u16, u16)) -> Option<(CachedLandRoute, bool)> {
    let capitals = [*read.capital.get(key.0 as usize)?, *read.capital.get(key.1 as usize)?];
    if let Some(&cached) = commerce.trade.routes.get(&key)
        && cached.capitals == capitals
        && read.day.checked_sub(cached.checked_day).is_some_and(|age| age < 45)
    {
        return Some((cached, false));
    }
    let connected = land_connected_uncached_in(read, key.0, key.1);
    Some((CachedLandRoute { checked_day: read.day, capitals, connected }, true))
}

pub fn land_connected(w: &mut World, a: u16, b: u16) -> bool {
    let (mut econ, read) = crate::world_view::split(w);
    land_connected_in(&mut econ, &read, a, b)
}

pub fn land_connected_in(econ: &mut EconomyMut<'_>, read: &EconomyRead<'_>, a: u16, b: u16) -> bool {
    let key = (a.min(b), a.max(b));
    let Some((route, changed)) = land_route(econ.commerce, read, key) else { return false };
    if changed {
        econ.commerce.trade.routes.insert(key, route);
    }
    route.connected
}

/// Compute a miss without modifying the snapshot.
pub fn land_connected_cached(w: &World, a: u16, b: u16) -> bool {
    land_route(&w.commerce, &crate::world_view::read(w), (a.min(b), a.max(b))).is_some_and(|(route, _)| route.connected)
}

/// Each country's daily market offer of each resource from `production`.
pub fn market_offers(w: &World, host: &dyn EconomyHost, production: &[[i32; res::N]]) -> (Vec<[i32; res::N]>, Vec<[i32; res::N]>) {
    let terms = host.trade_terms(w);
    let need = total_resource_need(w, host, resource_need(w, host));
    market_offers_with(w, production, &need, &*terms)
}

/// The manufacturing need plus what the special projects ask for.
fn total_resource_need(w: &World, host: &dyn crate::EconomyProductionHost, mut need: Vec<[i32; res::N]>) -> Vec<[i32; res::N]> {
    for (country, row) in need.iter_mut().enumerate() {
        let projects = host.special_project_resource_demand(w, CountryId(aoww_types::cast::to_u16(country)));
        for (cell, &proj) in row.iter_mut().zip(projects.iter()) {
            *cell = cell.saturating_add(aoww_types::cast::f64_to_i32(proj.ceil().clamp(0.0, i32::MAX as f64)));
        }
    }
    need
}

/// Serves valid manual contracts, prioritizing trade influence among buyers of the same seller/resource.
pub fn serve_manual_contracts(
    w: &World,
    host: &dyn EconomyHost,
    offers: &mut [[i32; res::N]],
    extra_offers: &mut [[i32; res::N]],
) -> Vec<Vec<i32>> {
    let terms = host.trade_terms(w);
    serve_manual_contracts_with(w, host, &*terms, offers, extra_offers)
}

/// The player buys one more deal of `res` from `seller`.
pub fn add_trade(w: &mut World, host: &dyn EconomyHost, owner: CountryId, seller: CountryId, res: u8) {
    let owner = owner.raw();
    let seller = seller.raw();
    if res as usize >= res::N
        || owner == seller
        || owner as usize >= w.st.n_countries
        || seller as usize >= w.st.n_countries
        || w.alive.get(owner as usize).copied() != Some(true)
        || w.alive.get(seller as usize).copied() != Some(true)
        || w.wars.at_war(owner, seller)
        || is_embargoed_by(w, owner, seller)
        || is_embargoed_by(w, seller, owner)
    {
        return;
    }
    let terms = host.trade_terms(w);
    let units = deal_units_with(w, CountryId(owner), res as usize, terms.get(CountryId(seller), CountryId(owner)));
    let production = resource_production(w, host);
    let need = total_resource_need(w, host, resource_need(w, host));
    let (mut offers, mut extra) = market_offers_with(w, &production, &need, &*terms);
    serve_manual_contracts_with(w, host, &*terms, &mut offers, &mut extra);
    let (s, r) = (seller as usize, res as usize);
    let offer_sr = offers.get(s).and_then(|row| row.get(r).copied()).unwrap_or(0);
    let extra_sr = extra.get(s).and_then(|row| row.get(r).copied()).unwrap_or(0);
    let left = offer_sr + aoww_economy::market::usable_kept_back(extra_sr, terms.kept_back_share(CountryId(seller), CountryId(owner)));
    if left < units {
        return;
    }
    let (_, civ, _) = economy_for_imports(w, host).get(owner as usize).copied().unwrap_or((0, 0, 0));
    // A manual order replaces the buyer's AI contracts only after all checks succeed.
    let released: i64 =
        w.commerce.trade.trades.get(owner as usize).into_iter().flatten().filter(|t| !t.manual).map(|t| i64::from(t.factories)).sum();
    if free_civs(w, host, owner, civ) + released <= 0 {
        return;
    }
    let sea = !land_connected(w, owner, seller);
    if sea {
        if !sea_trade_route_cached(w, host, CountryId(owner), CountryId(seller)) {
            return;
        }
        let used: f32 = w
            .commerce
            .trade
            .trades
            .get(owner as usize)
            .into_iter()
            .flatten()
            .filter(|t| t.manual && t.sea)
            .map(|t| deal_convoy_need(w, host, CountryId(owner), t) * t.factories as f32)
            .sum();
        if used + deal_convoy_need(w, host, CountryId(owner), &Trade { seller, res, factories: 1, manual: true, sea })
            > host.free_convoys(w, CountryId(owner)) as f32
        {
            return;
        }
    }
    if let Some(manual_flag) = w.commerce.trade.trade_manual.get_mut(owner as usize) {
        *manual_flag = true;
    }
    if let Some(ts) = w.commerce.trade.trades.get_mut(owner as usize) {
        ts.retain(|t| t.manual);
        match ts.iter_mut().find(|t| t.seller == seller && t.res == res) {
            Some(t) => t.factories += 1,
            None => ts.push(Trade { seller, res, factories: 1, manual: true, sea }),
        }
    }
}

/// `(military, civilian, manpower)` per country, with export deal income.
pub fn economy(w: &World, host: &dyn EconomyHost) -> Vec<(i64, i64, i64)> {
    economy_with(w, host, true)
}

/// `economy` without the factories earned from exports.
pub fn economy_for_imports(w: &World, host: &dyn EconomyHost) -> Vec<(i64, i64, i64)> {
    economy_with(w, host, false)
}

/// Civilian factories free after consumer goods, import deals, agency, licenses, market contracts and operation preparation.
pub fn free_civs(w: &World, host: &dyn EconomyHost, c: u16, civ: i64) -> i64 {
    free_civs_without_intel(w, host, c, civ) - host.intel_preparation_factory_use(w, CountryId(c))
}

/// A country's free civilian factories including factories earned by selling resources.
pub fn free_civ_factories(w: &World, host: &dyn EconomyHost, c: u16) -> i64 {
    let civ = economy(w, host).get(c as usize).map_or(0, |(_, civ, _)| *civ);
    free_civs(w, host, c, civ)
}

/// Equipment still needed by field divisions and the training queue, before subtracting stockpile.
pub fn equipment_need_breakdown(w: &World, owner: CountryId) -> ([i64; KINDS], [i64; KINDS]) {
    let owner = owner.raw();
    let c = owner as usize;
    let units = &w.st.unit_data;
    let mut field = [0i64; KINDS];
    let mut training = [0i64; KINDS];
    for d in w.divisions.iter().filter(|d| d.owner == owner) {
        let full = template_of(&w.training_state.templates, d).map_or_else(|| d.kind.equipment_costs(), |t| t.equipment_costs_from(units));
        let missing = division_equipment_missing(w, d);
        for k in 0..KINDS {
            if let (Some(f), Some(&full_k), Some(&miss_k)) = (field.get_mut(k), full.get(k), missing.get(k)) {
                *f += full_k * (FULL - d.strength) as i64 / FULL as i64 + miss_k;
            }
        }
    }
    for t in w.training_state.training.get(c).into_iter().flatten() {
        if let Some(tmpl) = w.training_state.templates.get(c).and_then(|ts| ts.get(t.template_id as usize)) {
            let full = tmpl.equipment_costs_from(units);
            for (tr, (&f, &eq)) in training.iter_mut().zip(full.iter().zip(t.equipment.iter())) {
                *tr += (f - eq).max(0);
            }
        }
    }
    (field, training)
}

/// Total equipment demand by stockpile slot, before subtracting stock.
pub fn equipment_need(w: &World, owner: CountryId) -> [i64; KINDS] {
    let (field, training) = equipment_need_breakdown(w, owner);
    std::array::from_fn(|k| field.get(k).copied().unwrap_or(0) + training.get(k).copied().unwrap_or(0))
}

/// Days over which imports refill a fuel store below its reserve.
const FUEL_REFILL_DAYS: i64 = 30;
/// Fuel one unit of oil gives a day, before the country's fuel modifiers.
pub(crate) const FUEL_PER_OIL: i64 = 48;

/// `country`'s fuel store minus its reserve, half of its base capacity (negative when short): the
/// level below which the AI forms no new wing (docs/economy-supply.md#fuel-oil).
pub fn fuel_reserve_balance(w: &World, country: CountryId) -> i64 {
    let of = |pool: &[i64]| pool.get(country.index()).copied().unwrap_or(0);
    of(&w.pools.fuel).saturating_sub(of(&w.pools.max_fuel) / 2)
}

/// Oil `country` asks for a day to bring its fuel store back to the reserve; none at or above it.
pub fn fuel_oil_need(w: &World, country: CountryId) -> i32 {
    let short = fuel_reserve_balance(w, country).saturating_neg().max(0);
    let per_unit = FUEL_REFILL_DAYS * FUEL_PER_OIL;
    aoww_types::cast::to_i32(short.saturating_add(per_unit - 1) / per_unit)
}

/// What the production lines would consume a day at full rate, plus coal for factories' energy
/// and oil for a fuel store below its reserve.
pub fn resource_need(w: &World, host: &dyn EconomyHost) -> Vec<[i32; res::N]> {
    demand_by_source(w, host, &mut [])
}

fn demand_by_source(w: &World, host: &dyn EconomyHost, accounts: &mut [MarketAccount]) -> Vec<[i32; res::N]> {
    let mut out = vec![[0; res::N]; w.st.n_countries];
    let resolved = crate::production::resolved_production_air_models(w, host);
    let naval = host.naval_resource_need(w);
    let industry = crate::factory_capacity::industry(w, host, None);
    let factories = crate::energy::energy_factories(w, host);
    let demands = crate::energy::energy_demands(w, host, &factories);
    let mio_index = crate::mio::mio_line_index(w);
    for c in 0..w.st.n_countries {
        if w.alive.get(c).copied() != Some(true) {
            continue;
        }
        let Some(out_c) = out.get_mut(c) else { continue };
        if let Some(&naval_c) = naval.get(c) {
            *out_c = naval_c;
        }
        let per_coal = crate::energy::energy_per_coal(w, c);
        let demand_1 = demands.get(c).map_or(0.0, |d| d.1);
        let coal = if per_coal > 0.0 {
            aoww_types::cast::f32_to_i32(((demand_1 - w.st.defines.base_country_energy).max(0.0) / per_coal).ceil())
        } else {
            0
        };
        let fuel_oil = fuel_oil_need(w, CountryId(aoww_types::cast::to_u16(c)));
        if let Some(account) = accounts.get_mut(c) {
            account.naval = *out_c;
            account.energy_coal = coal;
            account.fuel_oil = fuel_oil;
            account.powered_factories = factories.get(c).copied().unwrap_or(0);
        }
        out_c[res::COAL] = out_c[res::COAL].saturating_add(coal);
        out_c[res::OIL] = out_c[res::OIL].saturating_add(fuel_oil);
        let tech_out = w.research.tech_factory_output.get(c).copied().unwrap_or(0.0);
        let c_mods = w.countries.country_mods.get(c).copied().unwrap_or_default();
        let mult = (1.0 + (tech_out + c_mods.factory_output + c_mods.factory_powered_output) as f64).max(0.0);
        let owner = CountryId(aoww_types::cast::to_u16(c));
        let mut licenses = None;
        let lines = w.production.production_lines.get(c).map_or(&[][..], Vec::as_slice);
        let scale = industry.get(c).copied().unwrap_or_default().assignment_scale(lines);
        let mut sources = None;
        for line in lines {
            if line.factories == 0
                || !production_line_technology_ready(w, host, CountryId(aoww_types::cast::to_u16(c)), line)
                || !crate::production::model_ready(line, &resolved)
            {
                continue;
            }
            // Engine rule (docs/economy-supply.md#resource-demand): every assigned factory uses its
            // recipe's resources a day, whatever it manages to build.
            if line.remaining == Some(0)
                || equipment_conversion(w, owner, line.id).is_some_and(|conv| {
                    conv.converted == u64::MAX
                        || sources.get_or_insert_with(|| conversion_inputs(w, owner)).get(&conv.source).is_none_or(|&n| n <= 0)
                })
            {
                continue;
            }
            let bonus = mio_index
                .get(&(aoww_types::cast::to_u16(c), line.id))
                .map(|&m| crate::mio::mio_production_for_design(w, m, line.equipment_type, line.design_id))
                .unwrap_or_default();
            let cost = line_resource_cost(w, host, c, line, bonus.resource_need);
            let assigned = line.factories as f64 * scale;
            let units = cost.map(|u| aoww_types::cast::f64_to_i32((assigned * u).round()));
            for (n, u) in out_c.iter_mut().zip(units) {
                *n = n.saturating_add(u);
            }
            if let Some(account) = accounts.get_mut(c) {
                // Factory time behind these inputs, for ranking which purchase recovers most.
                let mut working =
                    assigned * (1.0 + bonus.capacity as f64).max(0.0) * design_speed(w, host, owner, line, bonus.conversion_speed);
                if line.design_id == 0 && !w.commerce.equipment_market.licenses.is_empty() {
                    let (equipment, train) = licenses.get_or_insert_with(|| {
                        (crate::licenses::license_line_speed(w, host, c), crate::licenses::license_train_line_speed(w, host, c))
                    });
                    working *= category_speed(line, equipment, *train);
                }
                let work = working * mult * (line.efficiency as f64 / 1000.0);
                account.lines.push(LineDemand {
                    id: line.id,
                    design: line.design_id,
                    kind: line.equipment_type as u8,
                    factories: line.factories,
                    working_milli: aoww_types::cast::f64_to_u64((work * 1000.0).round()),
                    efficiency: line.efficiency,
                    units,
                    uses: cost.map(|u| u > 0.0),
                });
            }
        }
    }
    const RESOURCE_COST_KEYS: [&str; res::N] = [
        "state_resource_cost_oil",
        "state_resource_cost_aluminium",
        "state_resource_cost_rubber",
        "state_resource_cost_tungsten",
        "state_resource_cost_steel",
        "state_resource_cost_chromium",
        "state_resource_cost_coal",
    ];
    let mut local = vec![[0.0f64; res::N]; w.st.n_countries];
    for s in 0..w.st.states.len() {
        let holder = state_holder(w, s) as usize;
        if holder < w.st.n_countries
            && w.alive.get(holder).copied() == Some(true)
            && let Some(loc_h) = local.get_mut(holder)
        {
            for (loc_r, key) in loc_h.iter_mut().zip(RESOURCE_COST_KEYS.iter()) {
                *loc_r += crate::catalog_buildings::geographic_state_modifier(w, host, s, key);
            }
        }
    }
    for (c, (needs, local_c)) in out.iter_mut().zip(local.iter()).enumerate() {
        if w.alive.get(c).copied() != Some(true) {
            continue;
        }
        for (need, &loc) in needs.iter_mut().zip(local_c.iter()) {
            *need = aoww_types::cast::f64_to_i32((*need as f64 + loc).round().clamp(0.0, i32::MAX as f64));
        }
    }
    out
}

pub fn sea_trade_ports(w: &World, owner: CountryId) -> Vec<u32> {
    crate::logistics_runtime::naval_base_provinces(w)
        .into_iter()
        .filter(|&p| {
            let p = p as usize;
            w.controller.get(p).copied() == Some(owner)
                && w.st.map.defs.get(p).is_some_and(|d| d.coastal)
                && w.st.is_land(p)
                && naval_base_level(w, aoww_types::cast::to_u32(p)) > 0
        })
        .collect()
}

/// Checking only the selected path misses shortcuts that have opened since
/// the search. With fixed geography and weights, a newly better path must use
/// an edge rejected before Dijkstra settled the destination.
fn current_sea_route<'a>(
    w: &'a World,
    host: &dyn EconomyHost,
    buyer: CountryId,
    seller: CountryId,
    from: &[u32],
    to: &[u32],
) -> Option<&'a SeaRoute> {
    let cached = w.naval.sea_trade_routes.get(&(buyer.raw(), seller.raw()))?;
    if cached.from != from || cached.to != to {
        return None;
    }
    let route = cached.route.as_ref()?;
    (host.convoy_route_open(w, buyer, route, false) && !cached.blocked.iter().any(|&(a, b)| host.sea_edge_allowed(w, buyer, a, b, false)))
        .then_some(route)
}

pub fn sea_trade_route(w: &World, host: &dyn EconomyHost, buyer: CountryId, seller: CountryId) -> Option<SeaRoute> {
    let from = sea_trade_ports(w, buyer);
    let to = sea_trade_ports(w, seller);
    if let Some(route) = current_sea_route(w, host, buyer, seller, &from, &to) {
        return Some(route.clone());
    }
    host.trade_convoy_route(w, buyer, from, to).route
}

fn sea_trade_route_cached(w: &mut World, host: &dyn EconomyHost, buyer: CountryId, seller: CountryId) -> bool {
    let from = sea_trade_ports(w, buyer);
    let to = sea_trade_ports(w, seller);
    if current_sea_route(w, host, buyer, seller, &from, &to).is_some() {
        return true;
    }
    let entry = host.trade_convoy_route(w, buyer, from, to);
    let ok = entry.route.is_some();
    w.naval.sea_trade_routes.insert((buyer.raw(), seller.raw()), entry);
    ok
}

pub fn trade(world: &mut World, host: &dyn EconomyHost) {
    settle(world, host);
}

/// Commit the same market as normal gameplay, returning its transient accounts.
pub fn settle(world: &mut World, host: &dyn EconomyHost) -> Vec<MarketAccount> {
    let nc = world.st.n_countries;
    let production = resource_production(world, host);
    let mut accounts = vec![MarketAccount::default(); nc];
    let manufacturing_need = demand_by_source(world, host, &mut accounts);
    let need = total_resource_need(world, host, manufacturing_need.clone());
    for (account, required) in accounts.iter_mut().zip(&need) {
        account.required = *required;
    }
    let terms = host.trade_terms(world);
    let (mut offers, mut extra_offers) = market_offers_with(world, &production, &need, &*terms);
    for (buyer, ts) in world.commerce.trade.trades.iter_mut().enumerate() {
        ts.retain(|t| {
            t.manual
                && t.factories > 0
                && (t.res as usize) < res::N
                && world.alive.get(buyer).copied() == Some(true)
                && t.seller as usize != buyer
                && world.alive.get(t.seller as usize) == Some(&true)
                && !world.wars.at_war(aoww_types::cast::to_u16(buyer), t.seller)
                && world.diplomacy.embargoes.binary_search(&(aoww_types::cast::to_u16(buyer), t.seller)).is_err()
                && world.diplomacy.embargoes.binary_search(&(t.seller, aoww_types::cast::to_u16(buyer))).is_err()
        });
    }
    let mut modes: HashMap<(u16, u16), (bool, bool)> = HashMap::new();
    for b in 0..world.commerce.trade.trades.len() {
        let len = world.commerce.trade.trades.get(b).map_or(0, Vec::len);
        for i in 0..len {
            let Some(seller) = world.commerce.trade.trades.get(b).and_then(|ts| ts.get(i)).map(|t| t.seller) else {
                continue;
            };
            modes.entry((aoww_types::cast::to_u16(b), seller)).or_insert_with(|| {
                let sea = !land_connected(world, aoww_types::cast::to_u16(b), seller);
                (sea, !sea || sea_trade_route_cached(world, host, CountryId(aoww_types::cast::to_u16(b)), CountryId(seller)))
            });
        }
    }
    for (b, ts) in world.commerce.trade.trades.iter_mut().enumerate() {
        ts.retain_mut(|t| {
            let (sea, valid) = modes.get(&(aoww_types::cast::to_u16(b), t.seller)).copied().unwrap_or((false, false));
            t.sea = sea;
            valid
        });
    }
    let mut delivered = serve_manual_contracts_with(world, host, &*terms, &mut offers, &mut extra_offers);
    let fits: Vec<Vec<i32>> = world
        .commerce
        .trade
        .trades
        .iter()
        .enumerate()
        .map(|(buyer, ts)| {
            ts.iter()
                .zip(delivered.get(buyer).map_or(&[][..], Vec::as_slice))
                .map(|(t, &units)| {
                    let per_deal = deal_units_with(
                        world,
                        CountryId(aoww_types::cast::to_u16(buyer)),
                        t.res as usize,
                        terms.get(CountryId(t.seller), CountryId(aoww_types::cast::to_u16(buyer))),
                    );
                    aoww_economy::trade::manual_contract_deal_fit(units, per_deal, t.factories)
                })
                .collect()
        })
        .collect();
    for (buyer, ts) in world.commerce.trade.trades.iter_mut().enumerate() {
        let fits_b = fits.get(buyer).map_or(&[][..], Vec::as_slice);
        let mut fit = fits_b.iter();
        ts.retain_mut(|t| {
            t.factories = fit.next().copied().unwrap_or(0);
            t.factories > 0
        });
        if let Some(del_b) = delivered.get_mut(buyer) {
            let mut fit = fits_b.iter();
            del_b.retain(|_| fit.next().is_some_and(|&f| f > 0));
        }
    }
    for row in world.commerce.trade.res_imported.iter_mut().take(nc) {
        *row = [0; res::N];
    }
    for row in world.commerce.trade.res_exported.iter_mut().take(nc) {
        *row = [0; res::N];
    }
    let economies = economy_for_imports(world, host);
    let budgets = free_civs_by_country(world, host, &economies);
    for c in 0..aoww_types::cast::to_u16(nc) {
        let cu = c as usize;
        if world.alive.get(cu).copied() != Some(true) || world.commerce.trade.trade_manual.get(cu).copied() == Some(true) {
            continue;
        }
        let mut deficits = [0i32; res::N];
        if let (Some(need_cu), Some(prod_cu)) = (need.get(cu), production.get(cu)) {
            for (def, (&n, &p)) in deficits.iter_mut().zip(need_cu.iter().zip(prod_cu.iter())) {
                *def = n - p;
            }
        }
        // Surviving manual contracts reserve actual units before automatic
        // orders. A clipped contract covers only the units the seller supplied.
        if let (Some(contracts), Some(units)) = (world.commerce.trade.trades.get(cu), delivered.get(cu)) {
            for (contract, &filled) in contracts.iter().zip(units) {
                if let Some(uncovered) = deficits.get_mut(contract.res as usize) {
                    *uncovered = uncovered.saturating_sub(filled.max(0));
                }
            }
        }
        if deficits.iter().all(|&d| d <= 0) {
            continue;
        }
        let Some(account) = accounts.get_mut(cu) else { continue };
        let convoys_used = world
            .commerce
            .trade
            .trades
            .get(cu)
            .into_iter()
            .flatten()
            .filter(|t| t.sea)
            .map(|t| deal_convoy_need_with(world, CountryId(c), t, terms.get(CountryId(t.seller), CountryId(c))) * t.factories as f32)
            .sum::<f32>();
        let buyer = aoww_economy::market::Buyer {
            id: c,
            deficits: &deficits,
            free_civs: budgets.get(cu).copied().unwrap_or(0),
            convoys_used,
            free_convoys: host.free_convoys(world, CountryId(c)) as f32,
        };
        let priority = |remaining: &[i32; res::N], r, units| account.priority(remaining, r, units);
        let policy = if world.st.ai_legacy.get(cu).copied().unwrap_or(0) & aoww_types::ai_rules::PRODUCTION != 0 {
            OrderPolicy::InOrder
        } else {
            OrderPolicy::Productive(&priority)
        };
        let orders = aoww_economy::market::clear_orders(
            &mut WorldMarket { w: world, host, terms: &*terms },
            buyer,
            aoww_types::cast::to_u16(nc),
            &mut offers,
            &mut extra_offers,
            policy,
        );
        account.stopped = orders.stopped;
        if let Some(ts) = world.commerce.trade.trades.get_mut(cu) {
            for deal in orders.deals {
                let (seller, r, sea) = (deal.seller, deal.resource, deal.sea);
                match ts.iter().position(|t| !t.manual && t.seller == seller && t.res == aoww_types::cast::to_u8(r)) {
                    Some(i) => {
                        if let Some(slot) = ts.get_mut(i) {
                            slot.factories += 1;
                            slot.sea = sea;
                        }
                        if let Some(del_slot) = delivered.get_mut(cu).and_then(|d| d.get_mut(i)) {
                            *del_slot += deal.units;
                        }
                    }
                    None => {
                        ts.push(Trade { seller, res: aoww_types::cast::to_u8(r), factories: 1, manual: false, sea });
                        if let Some(del_cu) = delivered.get_mut(cu) {
                            del_cu.push(deal.units);
                        }
                    }
                }
            }
        }
    }
    host.refresh_sea_shipments(world);
    let shipment_convoys = if world.naval.sea_shipments.is_empty() {
        None
    } else {
        let mut map = HashMap::with_capacity(world.naval.sea_shipments.len());
        for s in &world.naval.sea_shipments {
            map.entry((s.owner, s.seller, s.res)).or_insert(s.convoys);
        }
        Some(map)
    };
    let mut resources_sent_to_overlord = vec![0i64; nc];
    for (c, ts) in world.commerce.trade.trades.iter().enumerate() {
        let need_by_key = if ts.iter().any(|t| t.sea) {
            let mut map = HashMap::new();
            for other in ts {
                if other.sea {
                    let add = deal_convoy_need_with(
                        world,
                        CountryId(aoww_types::cast::to_u16(c)),
                        other,
                        terms.get(CountryId(other.seller), CountryId(aoww_types::cast::to_u16(c))),
                    ) * other.factories as f32;
                    *map.entry((other.seller, other.res)).or_insert(0.0f32) += add;
                }
            }
            Some(map)
        } else {
            None
        };
        for (i, t) in ts.iter().enumerate() {
            let ratio = if t.sea {
                let need = need_by_key.as_ref().and_then(|m| m.get(&(t.seller, t.res)).copied()).unwrap_or(0.0);
                if need > 0.0 {
                    let allocated = shipment_convoys
                        .as_ref()
                        .and_then(|m| m.get(&(aoww_types::cast::to_u16(c), t.seller, t.res)).copied())
                        .unwrap_or(0);
                    (allocated as f32 / need).min(1.0)
                } else {
                    1.0
                }
            } else {
                1.0
            };
            let awarded = delivered.get(c).and_then(|d| d.get(i)).copied().unwrap_or(0);
            let units = if ratio >= 1.0 { awarded } else { aoww_types::cast::f32_to_i32(awarded as f32 * ratio).clamp(0, awarded.max(0)) };
            if let Some(account) = accounts.get_mut(c) {
                account.receipts.push(DealReceipt { awarded, received: units });
            }
            if units < awarded
                && let Some(lost) = accounts.get_mut(c).and_then(|row| row.undelivered.get_mut(t.res as usize))
            {
                *lost = lost.saturating_add(awarded - units);
            }
            if let Some(imp) = world.commerce.trade.res_imported.get_mut(c).and_then(|r| r.get_mut(t.res as usize)) {
                *imp += units;
            }
            if world.alive.get(t.seller as usize).copied() == Some(true) {
                if let Some(exp) = world.commerce.trade.res_exported.get_mut(t.seller as usize).and_then(|r| r.get_mut(t.res as usize)) {
                    *exp += units;
                }
                if world.diplomacy.subjects.overlord.get(t.seller as usize).copied().flatten() == Some(aoww_types::cast::to_u16(c))
                    && let Some(sent) = resources_sent_to_overlord.get_mut(t.seller as usize)
                {
                    *sent += units.max(0) as i64;
                }
            }
        }
    }
    let base = world.st.defines.resource_sent_autonomy_daily_base as f64;
    let per_resource = world.st.defines.resource_sent_autonomy_daily_factor as f64;
    for subject in 0..nc {
        let sent = resources_sent_to_overlord.get(subject).copied().unwrap_or(0);
        if sent == 0
            || world.diplomacy.subjects.overlord.get(subject).copied().flatten().is_none()
            || world.alive.get(subject).copied() != Some(true)
        {
            continue;
        }
        let Some(aut_id) = world.diplomacy.subjects.autonomy_state.get(subject) else {
            continue;
        };
        let Some(tier) = world.st.autonomy_states.iter().find(|tier| tier.id == *aut_id) else {
            continue;
        };
        let mods = world.countries.country_mods.get(subject).copied().unwrap_or_default();
        let global_factor = (aoww_types::cast::f64_to_f32(tier.autonomy_gain_global_factor) + mods.autonomy_gain_global_factor).max(-1.0);
        let trade_factor = mods.autonomy_gain_trade_factor.max(-1.0);
        let delta = (base + per_resource * sent as f64) * (1.0 + global_factor as f64) * (1.0 + trade_factor as f64);
        host.add_autonomy_score(world, CountryId(aoww_types::cast::to_u16(subject)), delta);
    }
    for c in 0..nc {
        let (Some(prod_c), Some(need_c), Some(exp_c), Some(imp_c), Some(short_c)) = (
            production.get(c),
            need.get(c),
            world.commerce.trade.res_exported.get(c),
            world.commerce.trade.res_imported.get(c),
            world.commerce.trade.res_shortage.get_mut(c),
        ) else {
            continue;
        };
        for r in 0..res::N {
            let prod = prod_c.get(r).copied().unwrap_or(0);
            let exp = exp_c.get(r).copied().unwrap_or(0);
            let imp = imp_c.get(r).copied().unwrap_or(0);
            let need_r = need_c.get(r).copied().unwrap_or(0);
            let covered = prod - exp + imp;
            let lacking = (need_r - covered).max(0);
            if let Some(account) = accounts.get_mut(c)
                && let Some(reason) = account.stopped.get_mut(r)
            {
                if lacking == 0 {
                    *reason = None
                } else if account.undelivered.get(r).copied().unwrap_or(0) >= lacking {
                    *reason = Some(BlockedBy::Shipment)
                } else if world.commerce.trade.trade_manual.get(c) == Some(&true) {
                    *reason = Some(BlockedBy::Manual)
                }
            }
            if let Some(s) = short_c.get_mut(r) {
                *s = if need_r > 0 { lacking as f32 / need_r as f32 } else { 0.0 };
            }
        }
    }
    world.commerce.trade.res_production = production;
    world.commerce.trade.res_need = manufacturing_need;
    accounts
}

fn deal_units_with(w: &World, buyer: CountryId, r: usize, privilege: Option<(f64, f64)>) -> i32 {
    let bonus = w.countries.country_mods.get(buyer.index()).map_or(0.0, |m| m.resource_trade_cost_bonus_per_factory);
    aoww_economy::trade::deal_units_for_terms(units_per_deal(w, r), bonus as f64, privilege.map(|(_, cost)| cost))
}

fn deal_convoy_need_with(w: &World, buyer: CountryId, t: &Trade, privilege: Option<(f64, f64)>) -> f32 {
    w.st.resource_data.convoys_per_unit(t.res as usize) * deal_units_with(w, buyer, t.res as usize, privilege) as f32
}

pub fn land_connected_uncached(w: &World, a: u16, b: u16) -> bool {
    land_connected_uncached_in(&crate::world_view::read(w), a, b)
}

pub fn land_connected_uncached_in(read: &EconomyRead<'_>, a: u16, b: u16) -> bool {
    let (Some(&cap_a), Some(&cap_b)) = (read.capital.get(a as usize), read.capital.get(b as usize)) else {
        return false;
    };
    if cap_a.index() >= read.controller.len() || cap_b.index() >= read.controller.len() {
        return false;
    }
    let st = read.st;
    let mut seen = vec![false; read.controller.len()];
    if let Some(slot) = seen.get_mut(cap_a.index()) {
        *slot = true;
    }
    let mut queue = std::collections::VecDeque::from([cap_a.index()]);
    while let Some(p) = queue.pop_front() {
        if p == cap_b.index() {
            return true;
        }
        for &q in st.map.neighbors(p) {
            if seen.get(q as usize).copied() == Some(false)
                && st.is_land(q as usize)
                && let Some(slot) = seen.get_mut(q as usize)
            {
                *slot = true;
                queue.push_back(q as usize);
            }
        }
    }
    false
}

/// Engine rule: a country offers nothing it needs itself. The forced minimum export and the kept-back
/// offer together are capped at what production leaves after the country's own need, so a country that
/// is short of a resource never exports it.
fn market_offers_with(
    w: &World,
    production: &[[i32; res::N]],
    need: &[[i32; res::N]],
    terms: &dyn TradeTermsQuery,
) -> (Vec<[i32; res::N]>, Vec<[i32; res::N]>) {
    let min_export_shares: Vec<f32> = w.countries.country_mods.iter().map(|m| m.min_export_share(res::DEFAULT_MIN_EXPORT)).collect();
    let kept_back_shares: Vec<f64> = (0..w.st.n_countries).map(|s| terms.kept_back(CountryId(aoww_types::cast::to_u16(s)))).collect();
    let (mut offers, mut extra) = aoww_economy::trade::compute_market_offers(production, &min_export_shares, &kept_back_shares);
    for (c, (offer_row, extra_row)) in offers.iter_mut().zip(extra.iter_mut()).enumerate() {
        let made = production.get(c).copied().unwrap_or_default();
        let needed = need.get(c).copied().unwrap_or_default();
        for ((offer, reserve), (made, needed)) in offer_row.iter_mut().zip(extra_row).zip(made.into_iter().zip(needed)) {
            let surplus = (made - needed).max(0);
            *offer = (*offer).min(surplus);
            *reserve = (*reserve).min(surplus - *offer);
        }
    }
    (offers, extra)
}

fn serve_manual_contracts_with(
    w: &World,
    host: &dyn EconomyHost,
    terms: &dyn TradeTermsQuery,
    offers: &mut [[i32; res::N]],
    extra_offers: &mut [[i32; res::N]],
) -> Vec<Vec<i32>> {
    let mut delivered: Vec<Vec<i32>> = w.commerce.trade.trades.iter().map(|ts| vec![0; ts.len()]).collect();
    let mut order = Vec::new();
    let mut buckets = std::collections::BTreeMap::<(u16, u8), Vec<usize>>::new();
    for (buyer, ts) in w.commerce.trade.trades.iter().enumerate() {
        for (i, t) in ts.iter().enumerate().filter(|(_, t)| t.manual && t.factories > 0) {
            buckets.entry((t.seller, t.res)).or_default().push(order.len());
            order.push((buyer, i));
        }
    }
    for positions in buckets.values() {
        let mut contracts: Vec<_> = positions.iter().filter_map(|&p| order.get(p).copied()).collect();
        let priority = |buyer: usize, index: usize| {
            let seller = w.commerce.trade.trades.get(buyer).and_then(|ts| ts.get(index))?.seller;
            host.trade_opinion_milli(w, CountryId(seller), CountryId(aoww_types::cast::to_u16(buyer))).map(|opinion| {
                let factor = (1.0 + w.countries.country_mods.get(buyer).map_or(0.0, |m| m.trade_opinion_factor as f64)).max(0.0);
                host.operative_trade_influence(w, CountryId(aoww_types::cast::to_u16(buyer)), seller)
                    + opinion as f64 / 1000.0 * w.st.defines.relation_trade_factor * factor
            })
        };
        if contracts.iter().any(|&(buyer, index)| priority(buyer, index).is_none()) {
            continue;
        }
        contracts.sort_by(|&(a, ai), &(b, bi)| {
            match (priority(a, ai), priority(b, bi)) {
                (Some(a_score), Some(b_score)) => b_score.total_cmp(&a_score),
                _ => std::cmp::Ordering::Equal,
            }
            .then_with(|| (a, ai).cmp(&(b, bi)))
        });
        for (&p, contract) in positions.iter().zip(contracts) {
            if let Some(slot) = order.get_mut(p) {
                *slot = contract;
            }
        }
    }
    for (buyer, i) in order {
        let Some(t) = w.commerce.trade.trades.get(buyer).and_then(|ts| ts.get(i)) else {
            continue;
        };
        let (seller, r) = (t.seller as usize, t.res as usize);
        if !t.manual
            || t.factories <= 0
            || r >= res::N
            || seller == buyer
            || w.alive.get(buyer).copied() != Some(true)
            || w.alive.get(seller) != Some(&true)
            || w.wars.at_war(aoww_types::cast::to_u16(buyer), t.seller)
        {
            continue;
        }
        if t.sea && sea_trade_route(w, host, CountryId(aoww_types::cast::to_u16(buyer)), CountryId(t.seller)).is_none() {
            continue;
        }
        let extra_val = extra_offers.get(seller).and_then(|row| row.get(r).copied()).unwrap_or(0);
        let extra = aoww_economy::market::usable_kept_back(
            extra_val,
            terms.kept_back_share(CountryId(t.seller), CountryId(aoww_types::cast::to_u16(buyer))),
        );
        let wanted = t.factories.saturating_mul(deal_units_with(
            w,
            CountryId(aoww_types::cast::to_u16(buyer)),
            r,
            terms.get(CountryId(t.seller), CountryId(aoww_types::cast::to_u16(buyer))),
        ));
        let offer_val = offers.get(seller).and_then(|row| row.get(r).copied()).unwrap_or(0);
        let units = wanted.min(offer_val.saturating_add(extra)).max(0);
        let from_extra = units.min(extra);
        if let Some(slot) = extra_offers.get_mut(seller).and_then(|row| row.get_mut(r)) {
            *slot -= from_extra;
        }
        if let Some(slot) = offers.get_mut(seller).and_then(|row| row.get_mut(r)) {
            *slot -= units - from_extra;
        }
        if let Some(slot) = delivered.get_mut(buyer).and_then(|row| row.get_mut(i)) {
            *slot = units;
        }
    }
    delivered
}

fn economy_with(w: &World, host: &dyn EconomyHost, export_income: bool) -> Vec<(i64, i64, i64)> {
    economy_with_damage(w, host, export_income, false)
}

fn economy_with_damage(w: &World, host: &dyn EconomyHost, export_income: bool, include_damage: bool) -> Vec<(i64, i64, i64)> {
    let raw = economy_raw_with_damage(w, host, include_damage);
    let mut out = raw.clone();
    for (s, m, civ_share, mil_share) in host.factory_handovers(w) {
        let Some(&theirs) = raw.get(s as usize) else { continue };
        let (mil, civ) =
            (aoww_types::cast::f64_to_i64(theirs.0 as f64 * mil_share), aoww_types::cast::f64_to_i64(theirs.1 as f64 * civ_share));
        if let Some(slot) = out.get_mut(s as usize) {
            slot.0 -= mil;
            slot.1 -= civ;
        }
        if let Some(slot) = out.get_mut(m as usize) {
            slot.0 += mil;
            slot.1 += civ;
        }
    }
    if export_income {
        for ts in &w.commerce.trade.trades {
            for t in ts {
                if let Some(slot) = out.get_mut(t.seller as usize) {
                    slot.1 += t.factories as i64;
                }
            }
        }
        for l in &w.commerce.equipment_market.licenses {
            if let Some(slot) = out.get_mut(l.licensor as usize) {
                slot.1 += crate::licenses::license_cost(w, host, l);
            }
        }
        for (c, factories) in out.iter_mut().enumerate() {
            factories.1 += crate::licenses::license_versions::named_license_civs_received(w, host, CountryId(aoww_types::cast::to_u16(c)));
        }
        for p in &w.commerce.equipment_market.purchase_contracts {
            if let Some(slot) = out.get_mut(p.seller as usize) {
                slot.1 += p.factories as i64;
            }
        }
    }
    out
}

pub fn economy_raw(w: &World, host: &dyn EconomyHost) -> Vec<(i64, i64, i64)> {
    economy_raw_with_damage(w, host, false)
}

fn economy_raw_with_damage(w: &World, host: &dyn crate::EconomyProductionHost, include_damage: bool) -> Vec<(i64, i64, i64)> {
    let mut raw: Vec<(i64, i64, i64)> =
        w.buildings.offsite_buildings.iter().map(|off| (off[OFFSITE_MIL] as i64, off[OFFSITE_CIV] as i64, 0)).collect();
    raw.resize(w.st.n_countries, (0, 0, 0));
    for (out, (mil, civ)) in raw.iter_mut().zip(host.gie_host_factories(w)) {
        out.0 += mil as i64;
        out.1 += civ as i64;
    }
    for i in 0..w.st.states.len() {
        let o = state_holder(w, i);
        let Some(out) = raw.get_mut(o as usize) else { continue };
        let core = state_has_core(w, CountryId(o), i);
        let mil = w.buildings.state_mil.get(i).copied().unwrap_or(0) as i64
            + if include_damage { w.buildings.state_mil_damage.get(i).copied().unwrap_or(0).max(0) as i64 } else { 0 };
        let civ = w.buildings.state_civ.get(i).copied().unwrap_or(0) as i64
            + if include_damage { w.buildings.state_civ_damage.get(i).copied().unwrap_or(0).max(0) as i64 } else { 0 };
        out.0 += if core { mil } else { mil / 8 };
        out.1 += if core { civ } else { civ / 8 };
        let population = state_population(w, i);
        out.2 += if core { population } else { population / 10 };
    }
    raw
}

pub fn free_civs_without_intel(w: &World, host: &dyn EconomyHost, c: u16, civ: i64) -> i64 {
    after_commitments(w, host, c, civ - consumer_goods_factories(w, host, c))
}

fn after_commitments(w: &World, host: &dyn crate::EconomyProductionHost, c: u16, civ: i64) -> i64 {
    civ - trade_civs(w, c) as i64
        - host.agency_factory_use(w, CountryId(c))
        - host.license_civs_paid(w, CountryId(c))
        - market_civs_paid(w, c)
}

pub fn consumer_goods_factories(w: &World, host: &dyn EconomyHost, c: u16) -> i64 {
    let counts = economy_with_damage(w, host, false, true);
    goods_for(w, c as usize, &counts)
}

/// All buyers see the same physical industry and damage, before spending
/// anything on new orders. Reuse that census for the full decision phase.
pub fn free_civs_by_country(w: &World, host: &dyn EconomyHost, economies: &[(i64, i64, i64)]) -> Vec<i64> {
    let counts = economy_with_damage(w, host, false, true);
    economies
        .iter()
        .enumerate()
        .map(|(i, &(_, civ, _))| {
            let c = aoww_types::cast::to_u16(i);
            after_commitments(w, host, c, civ - goods_for(w, i, &counts)) - host.intel_preparation_factory_use(w, CountryId(c))
        })
        .collect()
}

fn goods_for(w: &World, c: usize, counts: &[(i64, i64, i64)]) -> i64 {
    let Some(m) = w.countries.country_mods.get(c) else { return 0 };
    let Some(&(mil, civ, _)) = counts.get(c) else { return 0 };
    let total = mil.saturating_add(civ).max(0);
    if total == 0 {
        return 0;
    }
    let fraction = m.consumer_goods_fraction(CONSUMER_GOODS).max(w.st.defines.consumer_goods_min_fraction);
    aoww_types::cast::f64_to_i64((total as f64 * fraction).floor()).max(w.st.defines.consumer_goods_min_factories).min(total)
}

struct WorldMarket<'a> {
    w: &'a mut World,
    host: &'a dyn EconomyHost,
    terms: &'a dyn TradeTermsQuery,
}

impl aoww_economy::market::MarketWorld for WorldMarket<'_> {
    fn may_sell(&self, buyer: CountryId, seller: CountryId) -> bool {
        let w = &*self.w;
        w.alive.get(seller.index()).copied().unwrap_or(false)
            && !w.wars.at_war(buyer.raw(), seller.raw())
            && !is_embargoed_by(w, buyer.raw(), seller.raw())
            && !is_embargoed_by(w, seller.raw(), buyer.raw())
    }
    fn deal_units(&self, buyer: CountryId, seller: CountryId, resource: usize) -> i32 {
        deal_units_with(self.w, buyer, resource, self.terms.get(seller, buyer))
    }
    fn kept_back_share(&self, seller: CountryId, buyer: CountryId) -> f64 {
        self.terms.kept_back_share(seller, buyer)
    }
    fn convoys_per_unit(&self, resource: usize) -> f32 {
        self.w.st.resource_data.convoys_per_unit(resource)
    }
    fn land_connected(&mut self, buyer: CountryId, seller: CountryId) -> bool {
        land_connected(self.w, buyer.raw(), seller.raw())
    }
    fn sea_route_open(&mut self, buyer: CountryId, seller: CountryId) -> bool {
        sea_trade_route_cached(self.w, self.host, buyer, seller)
    }
}
