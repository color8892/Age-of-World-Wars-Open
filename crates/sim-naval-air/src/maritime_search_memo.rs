//! Invocation-local memo only. No World fields, cross-hour entries or RNG.
use crate::NavalAirHost;
use crate::air_recon::recon_hostile;
use aoww_navy::naval_ship_runtime::ShipInstance;
use aoww_world::World;
use aoww_world::types::{AirWing, NavalMission};
use std::collections::BTreeMap;
use std::rc::Rc;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub topology_lookups: u64,
    pub topology_misses: u64,
    pub visibility_lookups: u64,
    pub visibility_misses: u64,
    pub detection_lookups: u64,
    pub detection_misses: u64,
    pub reach_builds: u64,
    pub property_reads: u64,
}

pub struct Topology {
    pub sizes: BTreeMap<u16, u64>,
    pub size: u64,
    pub ships: Vec<ShipInstance>,
}

fn topology(w: &World, host: &dyn NavalAirHost, observer: u16, zone: u16) -> Topology {
    let fleets: Vec<_> = w
        .naval
        .fleet_registry
        .fleets
        .iter()
        .filter(|f| {
            (if crate::naval_refit_voyages::naval_refit_transit_fleet(w, f.id) {
                crate::naval_navigation::naval_order_zone(w, f) == Some(zone)
            } else {
                f.target_zone == Some(zone)
            }) && f.mission_efficiency > 0
                && (!matches!(f.mission, NavalMission::Hold | NavalMission::Training)
                    || crate::naval_refit_voyages::naval_refit_transit_fleet(w, f.id))
                && recon_hostile(w, observer, f.owner)
        })
        .collect();
    let mut sizes: BTreeMap<u16, u64> = BTreeMap::new();
    for f in fleets {
        *sizes.entry(f.owner).or_default() += f.capitals as u64 + f.screens as u64 + f.submarines as u64;
    }
    let ships: Vec<_> = w
        .naval
        .runtime
        .active_ships()
        .filter(|s| recon_hostile(w, observer, s.owner) && crate::naval_air_recon::naval_recon_ship_zone(w, host, s.id.0) == Some(zone))
        .cloned()
        .collect();
    for ship in ships.iter().filter(|s| s.fleet.is_none()) {
        *sizes.entry(ship.owner).or_default() += 1;
    }
    let size = sizes.values().sum();
    Topology { sizes, size, ships }
}

pub struct Memo {
    profile: bool,
    counts: Counts,
    topology: BTreeMap<(u16, u16), Rc<Topology>>,
    visibility: BTreeMap<u64, Option<[f64; 2]>>,
}

impl Memo {
    pub fn new() -> Self {
        Self {
            profile: std::env::var_os("AOWW_AIR_SEARCH_PROFILE").is_some(),
            counts: Default::default(),
            topology: BTreeMap::new(),
            visibility: BTreeMap::new(),
        }
    }

    pub fn topology(&mut self, w: &World, host: &dyn NavalAirHost, observer: u16, zone: u16) -> Rc<Topology> {
        self.counts.topology_lookups += 1;
        if let Some(row) = self.topology.get(&(observer, zone)) {
            return row.clone();
        }
        self.counts.topology_misses += 1;
        let row = Rc::new(topology(w, host, observer, zone));
        self.topology.insert((observer, zone), row.clone());
        row
    }

    pub fn visibility(&mut self, w: &World, host: &dyn NavalAirHost, ship: &ShipInstance) -> Option<[f64; 2]> {
        self.counts.visibility_lookups += 1;
        if let Some(row) = self.visibility.get(&ship.id.0) {
            return *row;
        }
        self.counts.visibility_misses += 1;
        let row = crate::naval_construction::designs::resolve_naval_service_design(w, ship).ok().map(|design| {
            let mut target = aoww_navy::naval_ship_combat::CombatShip::from_design(ship, &w.st.naval_catalog, design);
            if let Some(snapshot) = w.naval.equipment_snapshots.get(&ship.id.0) {
                target.stats.apply_equipment_bonus(&snapshot.combined_bonus());
            }
            crate::naval_ships::naval_country_modifiers(w, host, &mut target);
            [
                target.stats.surface_visibility.max(0.0) as f64 * w.st.defines.air_recon.naval_detection_balance,
                target.stats.sub_visibility.max(0.0) as f64,
            ]
        });
        self.visibility.insert(ship.id.0, row);
        row
    }

    pub fn detection(
        &mut self,
        wing_cache: &mut WingDetection,
        w: &World,
        host: &dyn NavalAirHost,
        wing: &AirWing,
        p: usize,
        sub: bool,
    ) -> (u64, f64) {
        self.counts.detection_lookups += 1;
        if let Some(row) = wing_cache.provinces.get(&(p, sub)) {
            return *row;
        }
        self.counts.detection_misses += 1;
        let property = if sub { "sub_detection" } else { "surface_detection" };
        let mut capable = 0u64;
        let mut detection = 0.0;
        {
            let batches = wing_cache.batches.get_or_insert_with(|| {
                crate::aircraft_designs::aircraft_wing_batches(w, wing)
                    .into_iter()
                    .filter(|&(_, n)| n > 0)
                    .map(|(model, count)| {
                        self.counts.reach_builds += 1;
                        Batch { model, count, properties: [None, None] }
                    })
                    .collect()
            });
            for batch in batches {
                if !crate::aircraft_designs::aircraft_batch_reaches(w, host, wing, batch.model, p) {
                    continue;
                }
                capable += batch.count as u64;
                let Some(slot) = batch.properties.get_mut(usize::from(sub)) else {
                    continue;
                };
                let value = slot.get_or_insert_with(|| {
                    self.counts.property_reads += 1;
                    crate::aircraft_designs::aircraft_batch_property(w, host, wing, batch.model, property).unwrap_or(0.0).max(0.0)
                });
                detection += batch.count as f64 * *value;
            }
        }
        let row = (capable, detection);
        wing_cache.provinces.insert((p, sub), row);
        row
    }

    pub fn finish(self) -> Counts {
        if self.profile {
            eprintln!("AOWW_AIR_SEARCH_PROFILE {:?}", self.counts);
        }
        self.counts
    }
}

impl Default for Memo {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Default)]
pub struct WingDetection {
    batches: Option<Vec<Batch>>,
    provinces: BTreeMap<(usize, bool), (u64, f64)>,
}

struct Batch {
    model: Option<u32>,
    count: u32,
    properties: [Option<f64>; 2],
}
