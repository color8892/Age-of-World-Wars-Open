//! One formula for today's extraction and the yield of a proposed project.
//! The forecast is local, with no changes to ownership, rights or world caches.
use crate::EconomyHost;
use crate::resource_effects::state_resource_deposits;
use aoww_types::{CountryId, NONE, cast, res};
use aoww_world::state::resource_effects::ResourceRight;
use aoww_world::{FULL, World, state_holder};
use std::collections::HashMap;

const RESOURCE_FACTOR_KEYS: [&str; res::N] = [
    "state_resources_oil_factor",
    "state_resources_aluminium_factor",
    "state_resources_rubber_factor",
    "state_resources_tungsten_factor",
    "state_resources_steel_factor",
    "state_resources_chromium_factor",
    "state_resources_coal_factor",
];

fn working_levels(w: &World, state: usize) -> (i32, i32) {
    let Some(def) = w.st.states.get(state) else { return (0, 0) };
    let cap = crate::catalog_buildings::state_level_cap(w, "infrastructure");
    def.provinces.iter().fold((0, 0), |(current, improved), &p| {
        let p = p as usize;
        let base = w.st.infra.get(p).copied().unwrap_or(0) + i32::from(w.buildings.infra_bonus.get(p).copied().unwrap_or(0));
        let damage = i32::from(w.buildings.infra_damage.get(p).copied().unwrap_or(0));
        let level = base - damage;
        let next = level + i32::from(damage > 0 || base < cap);
        (current.max(level), improved.max(next))
    })
}

fn industrial_rate(w: &World) -> f64 {
    w.st.buildings
        .defs
        .get("industrial_infrastructure")
        .and_then(|def| def.state_modifiers.get("local_resource_gain_efficiency_per_infrastructure"))
        .copied()
        .filter(|rate| rate.is_finite())
        .unwrap_or(0.0)
}

pub fn industrial_infrastructure_resource_bonus(w: &World, state: usize) -> f64 {
    let level = w.buildings.state_industrial_infrastructure.get(state).copied().unwrap_or(0);
    if level == 0 {
        return 0.0;
    }
    industrial_rate(w) * f64::from(level) * f64::from(working_levels(w, state).0)
}

#[derive(Clone, Copy)]
struct Deposit {
    value: i32,
    fraction: f32,
    reactor: f64,
    state: f64,
    local: f64,
    specific: f64,
    infra_factor: f64,
    rate: f64,
}

impl Deposit {
    fn output(self, infra: i32, industrial: i32) -> i32 {
        let industrial = self.rate * f64::from(industrial) * f64::from(infra);
        let bonus = self.reactor + industrial + self.state + self.local + self.specific + f64::from(infra) * self.infra_factor;
        if bonus == 0.0 {
            cast::f32_to_i32(self.value as f32 * self.fraction)
        } else {
            cast::f64_to_i32((f64::from(self.value) * f64::from(self.fraction) * (1.0 + bonus).max(0.0)).min(f64::from(i32::MAX)))
        }
    }
}

fn deposits(
    w: &World,
    host: &dyn EconomyHost,
    owner: CountryId,
    i: usize,
    rights: &[&ResourceRight],
    mut visit: impl FnMut(CountryId, usize, Deposit, (i32, i32), i32),
) {
    let mut resources = state_resource_deposits(w, host, i);
    for cut in w.resources.resource_sabotage.iter().filter(|c| c.state as usize == i && c.until > w.day) {
        if let Some(r) = resources.get_mut(cut.res as usize) {
            *r = r.saturating_sub(i32::from(cut.amount)).max(0);
        }
    }
    if resources.iter().all(|&n| n == 0) {
        return;
    }
    let levels = working_levels(w, i);
    let industrial = i32::from(w.buildings.state_industrial_infrastructure.get(i).copied().unwrap_or(0));
    let frac = w.state_grid.state_eff.get(i).copied().unwrap_or(0).min(host.controlled_factory_cap(w, i));
    let fraction = (frac as f32 / FULL as f32 + host.controlled_resource_bonus(w, i)).clamp(0.0, 1.0);
    let reactor = host.reactor_state_modifier(w, i, "state_resources_factor");
    let state = crate::catalog_buildings::geographic_state_modifier(w, host, i, "state_resources_factor");
    let local = crate::catalog_buildings::geographic_state_modifier(w, host, i, "local_resources_factor");
    let infra_factor = crate::catalog_buildings::geographic_state_modifier(w, host, i, "local_resource_gain_efficiency_per_infrastructure");
    let rate = industrial_rate(w);
    // The holder's own technologies, ideas and traits, also for deposits it has signed away.
    let mods = w.countries.country_mods.get(owner.index());
    for (r, (value, key)) in resources.into_iter().zip(RESOURCE_FACTOR_KEYS).enumerate() {
        if value == 0 {
            continue;
        }
        let receiver = rights
            .iter()
            .find(|right| right.grantor == owner && right.resources & (1 << r) != 0)
            .map_or(owner, |right| CountryId(right.receiver));
        let specific = crate::catalog_buildings::geographic_state_modifier(w, host, i, key)
            + mods.map_or(0.0, |m| f64::from(m.local_resources_factor) + f64::from(m.resource_factor.get(r).copied().unwrap_or(0.0)));
        visit(receiver, r, Deposit { value, fraction, reactor, state, local, specific, infra_factor, rate }, levels, industrial);
    }
}

fn live_rights(w: &World) -> impl Iterator<Item = &ResourceRight> {
    w.resources.resource_rights.iter().filter(|right| w.alive.get(right.receiver as usize) == Some(&true))
}

/// Daily production follows the controlling country unless a concession
/// redirects the deposit. Synthetic refineries always benefit the controller.
pub fn resource_production(w: &World, host: &dyn EconomyHost) -> Vec<[i32; res::N]> {
    let mut out = vec![[0i32; res::N]; w.st.n_countries];
    let mut rights = HashMap::<usize, Vec<&ResourceRight>>::new();
    for right in live_rights(w) {
        rights.entry(right.state as usize).or_default().push(right);
    }
    for i in 0..w.st.states.len() {
        let owner = CountryId(state_holder(w, i));
        if owner == NONE {
            continue;
        }
        let applicable = rights.get(&i).map_or(&[][..], Vec::as_slice);
        deposits(w, host, owner, i, applicable, |receiver, r, deposit, (infra, _), industrial| {
            if let Some(cell) = out.get_mut(receiver.index()).and_then(|row| row.get_mut(r)) {
                *cell = cell.saturating_add(deposit.output(infra, industrial));
            }
        });
        let refineries = w.buildings.state_refinery.get(i).copied().unwrap_or(0);
        if refineries > 0
            && let Some(cell) = out.get_mut(owner.index()).and_then(|row| row.get_mut(res::RUBBER))
        {
            *cell = cell.saturating_add(refineries.saturating_mul(aoww_world::refinery_rubber_per_level(w, owner.index())));
        }
    }
    // Resources a country gets without a deposit; a country that no longer exists gets none.
    for (c, row) in out.iter_mut().enumerate() {
        if w.alive.get(c) != Some(&true) {
            continue;
        }
        let Some(mods) = w.countries.country_mods.get(c) else { continue };
        for (cell, &units) in row.iter_mut().zip(&mods.country_resource) {
            *cell = cell.saturating_add(cast::f32_to_i32(units.round())).max(0);
        }
    }
    out
}

/// Additional whole units retained after one ordinary or industrial
/// infrastructure level respectively. Build permissions are checked separately.
pub fn resource_project_gains(w: &World, host: &dyn EconomyHost, owner: CountryId, state: usize) -> [[i32; res::N]; 2] {
    let mut gains = [[0; res::N]; 2];
    if owner == NONE || state_holder(w, state) != owner.raw() {
        return gains;
    }
    let applicable: Vec<_> = live_rights(w).filter(|right| right.state as usize == state).collect();
    deposits(w, host, owner, state, &applicable, |receiver, r, deposit, (infra, raised), industrial| {
        if receiver != owner {
            return;
        }
        let current = deposit.output(infra, industrial);
        let potential = [deposit.output(raised, industrial), deposit.output(infra, industrial + 1)];
        for (row, after) in gains.iter_mut().zip(potential) {
            if let Some(cell) = row.get_mut(r) {
                *cell = after.saturating_sub(current);
            }
        }
    });
    gains
}
