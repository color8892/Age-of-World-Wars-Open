//! Immutable observations made once for all planners. Only visible ports,
//! friendly movements and currently funded, navigable lanes contribute.
use super::{AiHost, BTreeMap, BTreeSet, CountryId, ProvKind, SeaPriority, SeaRoute, World};
use aoww_types::NONE;

#[derive(Default)]
pub(super) struct Lanes {
    pub sea: BTreeMap<u16, SeaPriority>,
    pub critical: BTreeMap<u16, u64>,
    // A sea region can intersect several air regions. Keep actual waypoints.
    pub air: BTreeMap<(u16, u16), BTreeSet<usize>>,
}

impl Lanes {
    fn add(&mut self, w: &World, route: &SeaRoute, escort: u64, operation: u64, critical: bool) {
        let mut visited = BTreeSet::new();
        for &point in &route.provinces {
            let p = point as usize;
            if w.st.map.defs.get(p).is_none_or(|d| d.kind != ProvKind::Sea) {
                continue;
            }
            let Some(&zone) = w.st.prov_sea_zone.get(p).filter(|&&z| (z as usize) < w.st.num_sea_zones) else { continue };
            if visited.insert(zone) {
                let priority = self.sea.entry(zone).or_default();
                priority.operation = priority.operation.saturating_add(operation);
                priority.escort = priority.escort.saturating_add(escort);
                priority.live = priority.live.saturating_add(escort);
                if critical {
                    *self.critical.entry(zone).or_default() += 100;
                }
            }
            if let Some(&air) = w.st.prov_air_zone.get(p).filter(|&&z| (z as usize) < w.st.num_air_zones) {
                self.air.entry((zone, air)).or_default().insert(p);
            }
        }
    }
}

pub(super) fn known_lanes(w: &World, host: &dyn AiHost) -> Vec<Lanes> {
    let mut owners: Vec<_> = (0..w.st.n_countries).map(|_| Lanes::default()).collect();
    if w.naval.sea_supply_day == w.day {
        for s in &w.naval.sea_supply_shipments {
            let country = CountryId(s.owner);
            let Some(lanes) = owners.get_mut(country.index()) else { continue };
            let (Some(&from), Some(&to)) = (s.route.provinces.first(), s.route.provinces.last()) else { continue };
            let Some(&holder) = w.controller.get(to as usize) else { continue };
            if s.convoys == 0
                || s.initial_convoys == 0
                || s.capacity100 == 0
                || !w.wars.any(s.owner)
                || w.controller.get(from as usize) != Some(&country)
                || holder == NONE
                || (holder != country && !host.is_ally(w, country, holder))
                || aoww_world::helpers::port_capacity100(w, from) == 0
                || aoww_world::helpers::port_capacity100(w, to) == 0
                || !host.convoy_route_open(w, country, &s.route, false)
            {
                continue;
            }
            // Loss of every hull means there is no convoy left to escort.
            // Surviving but disrupted routes get up to one extra lane's weight.
            let lost = 100 * u64::from(s.initial_convoys.saturating_sub(s.convoys)) / u64::from(s.initial_convoys);
            lanes.add(w, &s.route, 100 + lost + 4 * u64::from(s.convoys.min(25)), 0, false);
        }
    }
    for s in &w.naval.sea_shipments {
        let country = CountryId(s.owner);
        let Some(lanes) = owners.get_mut(country.index()) else { continue };
        if s.convoys == 0
            || !w.wars.any(s.owner)
            || w.wars.at_war(s.owner, s.seller)
            || w.alive.get(s.seller as usize) != Some(&true)
            || w.diplomacy.embargoes.binary_search(&(s.owner, s.seller)).is_ok()
            || w.diplomacy.embargoes.binary_search(&(s.seller, s.owner)).is_ok()
            || !w
                .commerce
                .trade
                .trades
                .get(country.index())
                .is_some_and(|ts| ts.iter().any(|t| t.sea && t.seller == s.seller && t.res == s.res && t.factories > 0))
            || !host.convoy_route_open(w, country, &s.route, false)
        {
            continue;
        }
        let trade = &w.commerce.trade;
        let units =
            |rows: &[[i32; aoww_types::res::N]]| rows.get(country.index()).and_then(|row| row.get(s.res as usize)).copied().unwrap_or(0);
        let critical = units(&trade.res_imported) > 0
            && units(&trade.res_need) > units(&trade.res_production).saturating_sub(units(&trade.res_exported));
        lanes.add(w, &s.route, 100 + 4 * u64::from(s.convoys.min(25)), 0, critical);
    }
    for sailing in &w.logistics.transit.sailings {
        let owner = CountryId(sailing.owner);
        if sailing.convoys > 0
            && w.wars.any(sailing.owner)
            && let Some(lanes) = owners.get_mut(owner.index())
            && let Some(route) = host.sailing_route(w, sailing)
            && host.convoy_route_open(w, owner, &route, true)
        {
            lanes.add(w, &route, 200, 200, false);
        }
    }
    owners
}

/// Sum only partner lanes. Domestic import dependence stays private.
pub(super) fn merge(known: &[Lanes], owner: CountryId, partners: &[u16]) -> Lanes {
    let mut all = Lanes::default();
    for &c in partners {
        let Some(lanes) = known.get(c as usize) else { continue };
        for (&zone, source) in &lanes.sea {
            let dest = all.sea.entry(zone).or_default();
            dest.operation = dest.operation.saturating_add(source.operation);
            dest.escort = dest.escort.saturating_add(source.escort);
            dest.live = dest.live.saturating_add(source.live);
        }
        if c == owner {
            for (&zone, &critical) in &lanes.critical {
                let row = all.sea.entry(zone).or_default();
                row.live = row.live.saturating_add(critical);
                row.escort = row.escort.saturating_add(critical);
            }
        }
        for (&zones, points) in &lanes.air {
            all.air.entry(zones).or_default().extend(points);
        }
    }
    all
}

#[derive(Default, Clone)]
pub(super) struct Front {
    pub weight: u64,
    pub provinces: BTreeSet<usize>,
}

/// Each owner/location pair needs one border check regardless of stack size.
/// Do not request support for troops that have already left on a transport.
pub(super) fn land_fronts(w: &World, host: &dyn AiHost) -> Vec<BTreeMap<u16, Front>> {
    let mut fronts = vec![BTreeMap::<u16, Front>::new(); w.st.n_countries];
    let away = crate::national::in_transit(w, host);
    let mut locations = std::collections::HashMap::new();
    for d in &w.divisions {
        if d.strength <= 0 || !w.wars.any(d.owner.raw()) || away.contains(&d.id) {
            continue;
        }
        let p = d.loc as usize;
        if p >= w.controller.len() {
            continue;
        }
        let Some(owner) = fronts.get_mut(d.owner.index()) else { continue };
        let zone =
            *locations.entry((d.owner, p)).or_insert_with(|| {
                if !w.st.map.neighbors(p).iter().any(|&q| {
                    w.controller.get(q as usize).is_some_and(|holder| *holder != NONE && w.wars.at_war(d.owner.raw(), holder.raw()))
                }) {
                    return None;
                }
                let zone = w.st.prov_air_zone.get(p).copied().filter(|&z| (z as usize) < w.st.num_air_zones)?;
                owner.entry(zone).or_default().provinces.insert(p);
                Some(zone)
            });
        if let Some(zone) = zone {
            let front = owner.entry(zone).or_default();
            front.weight = front.weight.saturating_add(10);
        }
    }
    fronts
}
