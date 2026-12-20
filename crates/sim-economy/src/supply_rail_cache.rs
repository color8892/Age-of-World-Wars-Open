//! Exact transient cache of the pure LAND rail solve, before sea projection.
//! No demand/fairness/convoy/air policy is cached here.
use crate::EconomyHost;
use aoww_country::ai::BuildingKind;
use aoww_data::defines::Defines;
pub use aoww_logistics::rail_solver::{
    RailInputs, RailLogisticsBuilding, RailNuclearDamage, RailNuclearDamageKind, RailOutputs, solve, solve_into,
};
use aoww_world::World;
pub use aoww_world::state::rail_cache::RailCache;

fn capture_rules(d: &Defines) -> [u32; 13] {
    [
        d.railway_base_flow.to_bits(),
        d.railway_flow_per_level.to_bits(),
        d.railway_flow_penalty_per_damaged.to_bits(),
        d.railway_min_flow.to_bits(),
        d.node_initial_supply_flow.to_bits(),
        d.node_flow_bonus_per_rail_level.to_bits(),
        d.supply_points_per_train.to_bits(),
        d.num_railways_train_factor.to_bits(),
        d.min_train_requirement.to_bits(),
        d.min_train_supply_factor.to_bits(),
        d.supply_hub_full_motorization_truck_cost.to_bits(),
        d.supply_hub_motorization_marginal_effect_decay.to_bits(),
        d.supply_hub_full_motorization_bonus.to_bits(),
    ]
}

fn map_nuclear_kind(kind: BuildingKind) -> RailNuclearDamageKind {
    match kind {
        BuildingKind::NavalBase => RailNuclearDamageKind::NavalBase,
        BuildingKind::SupplyHub => RailNuclearDamageKind::SupplyHub,
        _ => RailNuclearDamageKind::Other,
    }
}

pub trait RailInputsWorldExt {
    fn capture(w: &World, capital_capacity: &[u32]) -> Self;
    fn matches(&self, w: &World, capital_capacity: &[u32]) -> bool;
    fn update_from(&mut self, w: &World, capital_capacity: &[u32]);
}

impl RailInputsWorldExt for RailInputs {
    fn capture(w: &World, capital_capacity: &[u32]) -> Self {
        let d = &w.st.defines;
        Self {
            n_countries: w.st.n_countries,
            output_lengths: [w.logistics.hub_supply.len(), w.logistics.rail_connected.len(), w.logistics.train_need.len()],
            controller: w.controller.clone(),
            capital: w.capital.iter().map(|c| c.raw()).collect(),
            alive: w.alive.clone(),
            capital_capacity: capital_capacity.to_vec(),
            overlord: w.diplomacy.subjects.overlord.clone(),
            faction_leader: w.diplomacy.factions.leader.clone(),
            railway_start: w.logistics.railway_start.clone(),
            railway_adj: w.logistics.railway_adj.clone(),
            railway_levels: w.logistics.railway_levels.clone(),
            railway_damage: w.logistics.railway_damage.clone(),
            railway_conversion_cooldown: w.logistics.railway_conversion_cooldown.clone(),
            train_stockpiles: w.equipment.train_stockpiles.clone(),
            st_naval_bases: w.st.naval_bases.clone(),
            st_hub: w.st.hub.clone(),
            logistics_buildings: w
                .logistics
                .logistics_buildings
                .iter()
                .map(|b| RailLogisticsBuilding { province: b.province, naval_extra: b.naval_extra, hub_extra: b.hub_extra })
                .collect(),
            nuclear_building_damage: w
                .strategic
                .nuclear_building_damage
                .iter()
                .map(|dmg| RailNuclearDamage { province: dmg.province, kind: map_nuclear_kind(dmg.kind), levels: dmg.levels })
                .collect(),
            hub_motorization: w.logistics.hub_motorization.clone(),
            hub_motorization_owner: w.logistics.hub_motorization_owner.clone(),
            hub_truck_allocations: w.logistics.hub_truck_allocations.iter().map(|r| (r.province, r.owner, r.held)).collect(),
            capital_neighbors: (0..w.st.n_countries)
                .map(|c| {
                    if w.alive.get(c).copied().unwrap_or(false)
                        && let Some(&cap) = w.capital.get(c)
                        && cap != u32::MAX
                    {
                        w.st.map.neighbors(cap.index()).to_vec()
                    } else {
                        Vec::new()
                    }
                })
                .collect(),
            rules: capture_rules(d),
            max_railway_level: d.max_railway_level,
        }
    }

    fn matches(&self, w: &World, capital_capacity: &[u32]) -> bool {
        let d = &w.st.defines;
        self.n_countries == w.st.n_countries
            && self.output_lengths == [w.logistics.hub_supply.len(), w.logistics.rail_connected.len(), w.logistics.train_need.len()]
            && self.max_railway_level == d.max_railway_level
            && self.capital_capacity.as_slice() == capital_capacity
            && self.train_stockpiles.as_slice() == w.equipment.train_stockpiles.as_slice()
            && self.alive.as_slice() == w.alive.as_slice()
            && self.capital.as_slice() == w.capital.as_slice()
            && self.controller.as_slice() == w.controller.as_slice()
            && self.railway_levels.as_slice() == w.logistics.railway_levels.as_slice()
            && self.railway_damage.as_slice() == w.logistics.railway_damage.as_slice()
            && self.railway_conversion_cooldown.as_slice() == w.logistics.railway_conversion_cooldown.as_slice()
            && self.hub_motorization.as_slice() == w.logistics.hub_motorization.as_slice()
            && self.hub_motorization_owner.as_slice() == w.logistics.hub_motorization_owner.as_slice()
            && self.hub_truck_allocations.len() == w.logistics.hub_truck_allocations.len()
            && self
                .hub_truck_allocations
                .iter()
                .zip(&w.logistics.hub_truck_allocations)
                .all(|(&(p, o, h), r)| p == r.province && o == r.owner && h == r.held)
            && self.st_naval_bases.as_slice() == w.st.naval_bases.as_slice()
            && self.st_hub.as_slice() == w.st.hub.as_slice()
            && self.logistics_buildings.len() == w.logistics.logistics_buildings.len()
            && self
                .logistics_buildings
                .iter()
                .zip(&w.logistics.logistics_buildings)
                .all(|(a, b)| a.province == b.province && a.naval_extra == b.naval_extra && a.hub_extra == b.hub_extra)
            && self.nuclear_building_damage.len() == w.strategic.nuclear_building_damage.len()
            && self
                .nuclear_building_damage
                .iter()
                .zip(&w.strategic.nuclear_building_damage)
                .all(|(a, b)| a.province == b.province && a.kind == map_nuclear_kind(b.kind) && a.levels == b.levels)
            && self.overlord.as_slice() == w.diplomacy.subjects.overlord.as_slice()
            && self.faction_leader.as_slice() == w.diplomacy.factions.leader.as_slice()
            && self.railway_start.as_slice() == w.logistics.railway_start.as_slice()
            && self.railway_adj.as_slice() == w.logistics.railway_adj.as_slice()
            && self.rules == capture_rules(d)
            && self.capital_neighbors.len() == w.st.n_countries
            && (0..w.st.n_countries).all(|c| {
                let expected = if w.alive.get(c).copied().unwrap_or(false)
                    && let Some(&cap) = w.capital.get(c)
                    && cap != u32::MAX
                {
                    w.st.map.neighbors(cap.index())
                } else {
                    &[]
                };
                self.capital_neighbors.get(c).map(Vec::as_slice) == Some(expected)
            })
    }

    fn update_from(&mut self, w: &World, capital_capacity: &[u32]) {
        let d = &w.st.defines;
        self.n_countries = w.st.n_countries;
        self.output_lengths = [w.logistics.hub_supply.len(), w.logistics.rail_connected.len(), w.logistics.train_need.len()];
        self.controller.clone_from(&w.controller);
        self.capital = w.capital.iter().map(|c| c.raw()).collect();
        self.alive.clone_from(&w.alive);
        self.capital_capacity.clear();
        self.capital_capacity.extend_from_slice(capital_capacity);
        self.overlord.clone_from(&w.diplomacy.subjects.overlord);
        self.faction_leader.clone_from(&w.diplomacy.factions.leader);
        self.railway_start.clone_from(&w.logistics.railway_start);
        self.railway_adj.clone_from(&w.logistics.railway_adj);
        self.railway_levels.clone_from(&w.logistics.railway_levels);
        self.railway_damage.clone_from(&w.logistics.railway_damage);
        self.railway_conversion_cooldown.clone_from(&w.logistics.railway_conversion_cooldown);
        self.train_stockpiles.clone_from(&w.equipment.train_stockpiles);
        self.st_naval_bases.clone_from(&w.st.naval_bases);
        self.st_hub.clone_from(&w.st.hub);
        self.logistics_buildings.clear();
        self.logistics_buildings.extend(w.logistics.logistics_buildings.iter().map(|b| RailLogisticsBuilding {
            province: b.province,
            naval_extra: b.naval_extra,
            hub_extra: b.hub_extra,
        }));
        self.nuclear_building_damage.clear();
        self.nuclear_building_damage.extend(w.strategic.nuclear_building_damage.iter().map(|dmg| RailNuclearDamage {
            province: dmg.province,
            kind: map_nuclear_kind(dmg.kind),
            levels: dmg.levels,
        }));
        self.hub_motorization.clone_from(&w.logistics.hub_motorization);
        self.hub_motorization_owner.clone_from(&w.logistics.hub_motorization_owner);
        self.hub_truck_allocations.clear();
        self.hub_truck_allocations.extend(w.logistics.hub_truck_allocations.iter().map(|r| (r.province, r.owner, r.held)));
        self.capital_neighbors.resize_with(w.st.n_countries, Vec::new);
        for (c, neighbors) in self.capital_neighbors.iter_mut().enumerate().take(w.st.n_countries) {
            neighbors.clear();
            if w.alive.get(c).copied().unwrap_or(false)
                && let Some(&cap) = w.capital.get(c)
                && cap != u32::MAX
            {
                neighbors.extend_from_slice(w.st.map.neighbors(cap.index()));
            }
        }
        self.rules = capture_rules(d);
        self.max_railway_level = d.max_railway_level;
    }
}

pub trait RailOutputsWorldExt {
    fn capture_from(&mut self, w: &World);
    fn restore(&self, w: &mut World);
    #[cfg(any(test, feature = "test-support"))]
    fn assert_world(&self, w: &World);
}

impl RailOutputsWorldExt for RailOutputs {
    fn capture_from(&mut self, w: &World) {
        self.hub_supply.clone_from(&w.logistics.hub_supply);
        self.rail_connected.clone_from(&w.logistics.rail_connected);
        self.train_need.clone_from(&w.logistics.train_need);
    }

    fn restore(&self, w: &mut World) {
        w.logistics.hub_supply.clone_from(&self.hub_supply);
        w.logistics.rail_connected.clone_from(&self.rail_connected);
        w.logistics.train_need.clone_from(&self.train_need);
    }

    #[cfg(any(test, feature = "test-support"))]
    fn assert_world(&self, w: &World) {
        assert_eq!(
            self.hub_supply.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            w.logistics.hub_supply.iter().map(|v| v.to_bits()).collect::<Vec<_>>()
        );
        assert_eq!(
            self.train_need.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            w.logistics.train_need.iter().map(|v| v.to_bits()).collect::<Vec<_>>()
        );
        assert_eq!(self.rail_connected, w.logistics.rail_connected);
    }
}

pub fn restore_land(cache: &mut RailCache, w: &mut World, host: &dyn EconomyHost, capital_capacity: &[u32]) {
    cache.counts.lookups += 1;
    let hit = {
        let _profile = cache.profile.then(|| host.hot_profile_named("supply rail exact compare"));
        cache.entry.as_ref().is_some_and(|(key, _)| key.matches(w, capital_capacity))
    };
    if hit {
        cache.counts.hits += 1;
        let _profile = cache.profile.then(|| host.hot_profile_named("supply rail output restore"));
        if let Some((_, output)) = cache.entry.as_ref() {
            output.restore(w);
        }
        return;
    }
    cache.counts.misses += 1;
    if let Some((inputs, output)) = cache.entry.as_mut() {
        {
            let _profile = cache.profile.then(|| host.hot_profile_named("supply rail input projection"));
            inputs.update_from(w, capital_capacity);
        }
        {
            let _profile = cache.profile.then(|| host.hot_profile_named("supply rail solve miss"));
            solve_into(inputs, &mut w.logistics.hub_supply, &mut w.logistics.rail_connected, &mut w.logistics.train_need);
        }
        let _profile = cache.profile.then(|| host.hot_profile_named("supply rail output capture"));
        output.capture_from(w);
    } else {
        let inputs = {
            let _profile = cache.profile.then(|| host.hot_profile_named("supply rail input projection"));
            RailInputs::capture(w, capital_capacity)
        };
        {
            let _profile = cache.profile.then(|| host.hot_profile_named("supply rail solve miss"));
            solve_into(&inputs, &mut w.logistics.hub_supply, &mut w.logistics.rail_connected, &mut w.logistics.train_need);
        }
        let output = {
            let _profile = cache.profile.then(|| host.hot_profile_named("supply rail output capture"));
            RailOutputs {
                hub_supply: w.logistics.hub_supply.clone(),
                rail_connected: w.logistics.rail_connected.clone(),
                train_need: w.logistics.train_need.clone(),
            }
        };
        cache.entry = Some((inputs, output));
    }
}
