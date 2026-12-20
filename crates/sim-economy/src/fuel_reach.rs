use aoww_profile::hot_profile;
use aoww_world::{Flow, FlowReach, World};
use std::{cell::RefCell, sync::Arc};
/// The expensive source-to-province reach map is reused until a source,
/// controller, infrastructure or railway input changes during the day.
#[derive(Default)]
pub struct FuelReachCache {
    st_ptr: usize,
    epoch: u64,
    controller: Vec<aoww_types::CountryId>,
    alive: Vec<bool>,
    capital: Vec<u32>,
    railway_start: Vec<u32>,
    railway_adj: Vec<u32>,
    railway_levels: Vec<u8>,
    railway_damage: Vec<u8>,
    disruption: Vec<u32>,
    train_stockpiles: Vec<i64>,
    state_civ: Vec<i32>,
    state_mil: Vec<i32>,
    state_dock: Vec<i32>,
    range_bits: Vec<u32>,
    /// The map's full inputs besides `controller` (`airport_fuel_reach_from`).
    seeds: Vec<(u32, Flow)>,
    country_seeds: Vec<Vec<(u32, Flow)>>,
    orphan_seeds: Vec<(u32, Flow)>,
    supply_drop: Vec<i32>,
    reachable: Vec<bool>,
    country_reached: Vec<Vec<u32>>,
    orphan_reached: Vec<u32>,
}

fn spread_seed_chunk(world: &World, chunk: &[(u32, Flow)], n_provs: usize) -> Vec<u32> {
    thread_local! {
        static SEEN: RefCell<(Vec<u32>, u32)> = const { RefCell::new((Vec::new(), 0)) };
    }
    SEEN.with(|cell| {
        let mut state = cell.borrow_mut();
        let (seen, stamp) = &mut *state;
        if seen.len() != n_provs {
            seen.resize(n_provs, 0);
        }
        *stamp = stamp.wrapping_add(1);
        if *stamp == 0 {
            seen.fill(0);
            *stamp = 1;
        }
        let stamp_gen = *stamp;
        let mut reach = FlowReach::default();
        let mut marked = Vec::new();
        for &(source, seed) in chunk {
            if seed.cap <= 0 {
                continue;
            }
            hot_profile::count(hot_profile::Hot::Spread);
            aoww_world::spread_flow(&world.st, &world.buildings.supply_drop, &world.controller, source, seed, &mut reach);
            for &(p, flow) in reach.iter() {
                if flow.value() > 0
                    && let Some(slot) = seen.get_mut(p as usize)
                    && *slot != stamp_gen
                {
                    *slot = stamp_gen;
                    marked.push(p);
                }
            }
        }
        marked
    })
}

fn spread_seeds_parallel(world: &World, seeds: &[(u32, Flow)]) -> Vec<u32> {
    if seeds.is_empty() {
        return Vec::new();
    }
    let n_provs = world.controller.len();
    if rayon::current_num_threads() <= 1 || !aoww_types::parallel::FUEL_REACH_SEEDS.open(seeds.len()) {
        return spread_seed_chunk(world, seeds, n_provs);
    }
    use rayon::prelude::*;
    let chunk_size = (seeds.len() / (rayon::current_num_threads() * 2)).max(8);
    let parts: Vec<Vec<u32>> = seeds.par_chunks(chunk_size).map(|chunk| spread_seed_chunk(world, chunk, n_provs)).collect();
    parts.into_iter().flatten().collect()
}

fn group_seeds_by_country(
    seeds: &[(u32, Flow)],
    controller: &[aoww_types::CountryId],
    n_countries: usize,
) -> (Vec<Vec<(u32, Flow)>>, Vec<(u32, Flow)>) {
    let mut by_country = vec![Vec::new(); n_countries];
    let mut orphan = Vec::new();
    for &(source, seed) in seeds {
        let c = controller.get(source as usize).map_or(n_countries, |cid| cid.index());
        if let Some(bucket) = by_country.get_mut(c) {
            bucket.push((source, seed));
        } else {
            orphan.push((source, seed));
        }
    }
    (by_country, orphan)
}

impl FuelReachCache {
    pub fn inputs_match(&self, world: &World) -> bool {
        let st_ptr = Arc::as_ptr(&world.st) as usize;
        !self.reachable.is_empty()
            && self.st_ptr == st_ptr
            && self.train_stockpiles == world.equipment.train_stockpiles
            && self.state_civ == world.buildings.state_civ
            && self.state_mil == world.buildings.state_mil
            && self.state_dock == world.buildings.state_dock
            && self.epoch == world.logistics.fuel_reach_epoch
            && self.controller == world.controller
            && self.alive == world.alive
            && self.capital == world.capital
            && self.railway_start == world.logistics.railway_start
            && self.railway_adj == world.logistics.railway_adj
            && self.railway_levels == world.logistics.railway_levels
            && self.railway_damage == world.logistics.railway_damage
            && self.disruption == world.logistics.supply_disruption
            && self.supply_drop == world.buildings.supply_drop
            && self.range_bits.iter().copied().eq(world.countries.country_mods.iter().map(|m| m.supply_node_range.to_bits()))
    }

    pub fn reach<'a>(&'a mut self, world: &World, supply_seeds: fn(&World) -> Vec<(u32, Flow)>) -> &'a [bool] {
        let st_ptr = Arc::as_ptr(&world.st) as usize;
        let n_countries = world.st.n_countries;
        if self.inputs_match(world) {
            hot_profile::count(hot_profile::Hot::FuelReachHit);
            return &self.reachable;
        }
        // A supply refresh or rail change often leaves every source as it was:
        // the map is then the same function of the same inputs.
        let seeds = {
            let _hot = hot_profile::timed(hot_profile::Hot::FuelSeeds);
            supply_seeds(world)
        };
        if !self.reachable.is_empty()
            && self.st_ptr == st_ptr
            && self.country_reached.len() == n_countries
            && seeds == self.seeds
            && self.controller == world.controller
            && self.supply_drop == world.buildings.supply_drop
        {
            hot_profile::count(hot_profile::Hot::FuelReachHit);
        } else if self.reachable.is_empty()
            || self.st_ptr != st_ptr
            || self.controller.len() != world.controller.len()
            || self.supply_drop.len() != world.buildings.supply_drop.len()
            || self.country_reached.len() != n_countries
        {
            let (country_seeds, orphan_seeds) = group_seeds_by_country(&seeds, &world.controller, n_countries);
            let marked = {
                let _hot = hot_profile::timed(hot_profile::Hot::FuelReach);
                spread_seeds_parallel(world, &seeds)
            };
            self.reachable.clear();
            self.reachable.resize(world.controller.len(), false);
            self.country_reached.clear();
            self.country_reached.resize_with(n_countries, Vec::new);
            self.orphan_reached.clear();
            for p in marked {
                if let Some(slot) = self.reachable.get_mut(p as usize)
                    && !*slot
                {
                    *slot = true;
                    if let Some(bucket) = world.controller.get(p as usize).and_then(|cid| self.country_reached.get_mut(cid.index())) {
                        bucket.push(p);
                    } else {
                        self.orphan_reached.push(p);
                    }
                }
            }
            self.st_ptr = st_ptr;
            self.country_seeds = country_seeds;
            self.orphan_seeds = orphan_seeds;
            self.seeds = seeds;
            if self.supply_drop != world.buildings.supply_drop {
                self.supply_drop.clone_from(&world.buildings.supply_drop);
            }
        } else {
            let mut dirty = vec![false; n_countries];
            let mut orphan_dirty = false;
            for p in 0..world.controller.len() {
                let Some(&old_c) = self.controller.get(p) else {
                    continue;
                };
                let Some(&new_c) = world.controller.get(p) else {
                    continue;
                };
                if old_c != new_c {
                    if let Some(d) = dirty.get_mut(old_c.index()) {
                        *d = true;
                    } else {
                        orphan_dirty = true;
                    }
                    if let Some(d) = dirty.get_mut(new_c.index()) {
                        *d = true;
                    } else {
                        orphan_dirty = true;
                    }
                } else if self.supply_drop.get(p) != world.buildings.supply_drop.get(p) {
                    if let Some(d) = dirty.get_mut(new_c.index()) {
                        *d = true;
                    } else {
                        orphan_dirty = true;
                    }
                }
            }
            let (new_country_seeds, new_orphan_seeds) = group_seeds_by_country(&seeds, &world.controller, n_countries);
            for c in 0..n_countries {
                if let Some(d) = dirty.get_mut(c)
                    && !*d
                    && new_country_seeds.get(c) != self.country_seeds.get(c)
                {
                    *d = true;
                }
            }
            if !orphan_dirty && new_orphan_seeds != self.orphan_seeds {
                orphan_dirty = true;
            }
            for (c, &is_dirty) in dirty.iter().enumerate() {
                if is_dirty && let Some(reached) = self.country_reached.get_mut(c) {
                    for &p in reached.iter() {
                        if let Some(slot) = self.reachable.get_mut(p as usize) {
                            *slot = false;
                        }
                    }
                    reached.clear();
                }
            }
            if orphan_dirty {
                for &p in &self.orphan_reached {
                    if let Some(slot) = self.reachable.get_mut(p as usize) {
                        *slot = false;
                    }
                }
                self.orphan_reached.clear();
            }
            let mut dirty_seeds = Vec::new();
            for (c, &is_dirty) in dirty.iter().enumerate() {
                if is_dirty && let Some(seeds) = new_country_seeds.get(c) {
                    dirty_seeds.extend_from_slice(seeds);
                }
            }
            if orphan_dirty {
                dirty_seeds.extend_from_slice(&new_orphan_seeds);
            }
            let marked = {
                let _hot = hot_profile::timed(hot_profile::Hot::FuelReach);
                spread_seeds_parallel(world, &dirty_seeds)
            };
            for p in marked {
                if let Some(slot) = self.reachable.get_mut(p as usize)
                    && !*slot
                {
                    *slot = true;
                    if let Some(bucket) = world.controller.get(p as usize).and_then(|cid| self.country_reached.get_mut(cid.index())) {
                        bucket.push(p);
                    } else {
                        self.orphan_reached.push(p);
                    }
                }
            }
            self.country_seeds = new_country_seeds;
            self.orphan_seeds = new_orphan_seeds;
            self.seeds = seeds;
            if self.supply_drop != world.buildings.supply_drop {
                self.supply_drop.clone_from(&world.buildings.supply_drop);
            }
        }
        self.disruption.clone_from(&world.logistics.supply_disruption);
        self.range_bits.clear();
        self.range_bits.extend(world.countries.country_mods.iter().map(|m| m.supply_node_range.to_bits()));
        self.train_stockpiles.clone_from(&world.equipment.train_stockpiles);
        self.state_civ.clone_from(&world.buildings.state_civ);
        self.state_mil.clone_from(&world.buildings.state_mil);
        self.state_dock.clone_from(&world.buildings.state_dock);
        self.epoch = world.logistics.fuel_reach_epoch;
        if self.controller != world.controller {
            self.controller.clone_from(&world.controller);
        }
        if self.alive != world.alive {
            self.alive.clone_from(&world.alive);
        }
        if self.capital != world.capital {
            self.capital = world.capital.iter().map(|c| c.raw()).collect();
        }
        if self.railway_start != world.logistics.railway_start {
            self.railway_start.clone_from(&world.logistics.railway_start);
        }
        if self.railway_adj != world.logistics.railway_adj {
            self.railway_adj.clone_from(&world.logistics.railway_adj);
        }
        if self.railway_levels != world.logistics.railway_levels {
            self.railway_levels.clone_from(&world.logistics.railway_levels);
        }
        if self.railway_damage != world.logistics.railway_damage {
            self.railway_damage.clone_from(&world.logistics.railway_damage);
        }
        &self.reachable
    }
}
