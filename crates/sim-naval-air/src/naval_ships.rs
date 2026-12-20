//! Named ships are the authority for their own fleet; anonymous forces retain their old path.
use crate::air_war_score::record_sunk_ship_scores;
use crate::carrier_recovery::carrier_recovery_busy;
use crate::naval_admiral_skills::naval_ship_admiral_modifiers;
use crate::naval_admiral_traits::naval_ship_trait_modifiers;
use crate::naval_air_recon::naval_recon_targets;
use crate::naval_assessment::side_engagement_will;
use crate::naval_condition::{apply_naval_organisation_damage, begin_naval_chases, naval_retreat_hour, naval_ship_escaped_battle};
use crate::naval_engagement_policy::naval_ship_can_join_combat;
use crate::naval_mines::reconcile_naval_mine_runtime;
use crate::naval_navigation::{advance_naval_navigation_checked, naval_order_zone, reconcile_naval_navigation};
use crate::naval_organization::{observe_native_parent_fleets, reconcile_naval_organization};
use crate::naval_refit_voyages::{advance_naval_refit_voyages, naval_refit_transit_fleet, prune_naval_refit_voyages};
use crate::naval_repair_return::{advance_naval_repair_returns, naval_repair_transit_zone, prune_naval_repair_returns};
use crate::naval_spotting::{naval_search_access, naval_search_submarine_visible, reconcile_naval_search};
use crate::naval_support::{
    apply_naval_support_live_stats, invalidate_captured_naval_support_crews, prune_naval_support_wear, settle_naval_supported_report,
};
use crate::naval_transfer_commands::{NavalTransferError, create_named_fleet_in_place, transfer_named_ships_in_place};
use crate::naval_transfer_voyages::{advance_naval_transfer_voyages, prune_naval_transfer_voyages};
use crate::{NavalAirHost, air_hour_runtime, air_operations, naval_search_runtime};
use aoww_data::defines::{NavalWeatherModifiers, NavyShipExperienceRules};
use aoww_data::map::ProvKind;
use aoww_data::modifiers::CountryMods;
use aoww_navy::naval_admiral::NavalAdmiralSkillModifiers;
use aoww_navy::naval_ship_catalog::{NavalOob, ResolvedDesign, ShipRole};
use aoww_navy::naval_ship_combat::{BattleRules, CombatShip, NavalEngagement, group_into_sides};
use aoww_navy::naval_ship_runtime::{FleetId, ForceCounts, ShipId, ShipInstance, ShipRuntime, ShipStatus, SinkRequest};
pub use aoww_navy::naval_ships::NAVAL_ACCIDENT_DAMAGE;
pub use aoww_navy::naval_ships::{NavalCountryStatsInputs, NavalShipExperienceGain};
use aoww_types::{CountryId, WeatherCondition};
use aoww_world::ledger::Asset;
use aoww_world::types::{Fleet, NavalForce, NavalMission};
use aoww_world::{Bin, World, naval_base_level};
use std::collections::{BTreeMap, BTreeSet};

mod hours_and_state;
use hours_and_state::process_named_naval_hours_checked;
pub use hours_and_state::*;

static EMPTY_ADMIRAL_TRAITS: BTreeMap<String, f32> = BTreeMap::new();

/// Per-tick batch index for fleet-level admiral, trait, support, and carrier plane lookups.
pub struct NavalLiveStatsIndex<'a> {
    pub support: crate::naval_support::NavalSupportBatchCache<'a>,
    tf_by_runtime_owner: std::collections::HashMap<(u64, u16), u32>,
    taskforce_parents: std::collections::HashMap<u32, Option<u32>>,
    parent_admiral_traits: std::collections::HashMap<(u16, u32), (NavalAdmiralSkillModifiers, BTreeMap<String, f32>)>,
    carrier_planes_by_ship: Option<std::collections::HashMap<u64, u32>>,
}

impl<'a> NavalLiveStatsIndex<'a> {
    pub fn new(world: &'a World) -> Self {
        let mut tf_by_runtime_owner = std::collections::HashMap::with_capacity(world.naval.fleets.len());
        for tf in &world.naval.fleet_registry.fleets {
            if let Some(&runtime) = world.naval.fleets.get(&tf.id) {
                tf_by_runtime_owner.entry((runtime.0, tf.owner)).or_insert(tf.id);
            }
        }
        Self {
            support: crate::naval_support::NavalSupportBatchCache::new(world),
            tf_by_runtime_owner,
            taskforce_parents: std::collections::HashMap::new(),
            parent_admiral_traits: std::collections::HashMap::new(),
            carrier_planes_by_ship: None,
        }
    }

    pub fn live_carrier_planes(&mut self, world: &'a World, host: &dyn NavalAirHost, ship: &mut CombatShip) {
        if !ship.is_carrier {
            return;
        }
        let map = self.carrier_planes_by_ship.get_or_insert_with(|| {
            let mut by_ship: std::collections::HashMap<u64, u32> = std::collections::HashMap::new();
            for w in &world.air.wings {
                if let Some(ship_id) = crate::carrier_aircraft::carrier_air_wing_ship(world, w.id)
                    && !carrier_recovery_busy(world, w.id)
                {
                    let count = w.count.saturating_sub(crate::carrier_recovery::carrier_airborne_planes(world, host, w.id));
                    by_ship.entry(ship_id).and_modify(|acc| *acc = acc.saturating_add(count)).or_insert(count);
                }
            }
            by_ship
        });
        ship.carrier_planes = map.get(&ship.id.0).copied().unwrap_or(0);
    }

    pub fn ship_admiral_and_traits(
        &mut self,
        world: &'a World,
        host: &dyn NavalAirHost,
        ship: &ShipInstance,
    ) -> (NavalAdmiralSkillModifiers, &BTreeMap<String, f32>) {
        let Some(runtime) = ship.fleet else {
            return (Default::default(), &EMPTY_ADMIRAL_TRAITS);
        };
        let Some(&tf_id) = self.tf_by_runtime_owner.get(&(runtime.0, ship.owner)) else {
            return (Default::default(), &EMPTY_ADMIRAL_TRAITS);
        };
        let Some(parent) =
            *self.taskforce_parents.entry(tf_id).or_insert_with(|| crate::naval_organization::naval_taskforce_parent(world, tf_id))
        else {
            return (Default::default(), &EMPTY_ADMIRAL_TRAITS);
        };
        let (admiral, traits) = self.parent_admiral_traits.entry((ship.owner, parent)).or_insert_with(|| {
            (
                crate::naval_admiral_skills::naval_parent_skill_modifiers(world, host, CountryId(ship.owner), parent),
                crate::naval_admiral_traits::naval_parent_trait_modifiers(world, CountryId(ship.owner), parent)
                    .map(|r| r.modifiers)
                    .unwrap_or_default(),
            )
        });
        (*admiral, traits)
    }

    pub fn country_stats_inputs(
        &mut self,
        world: &'a World,
        host: &dyn NavalAirHost,
        ship: &ShipInstance,
    ) -> Option<NavalCountryStatsInputs> {
        let m = *world.countries.country_mods.get(ship.owner as usize)?;
        // The id-based originals (`naval_ship_admiral_modifiers`, `naval_ship_experience_modifier`) see only
        // ships registered in the runtime; an unregistered instance gets no admiral, traits or experience.
        if world.naval.runtime.ship(ship.id).is_none() {
            return Some(NavalCountryStatsInputs {
                m,
                admiral: Default::default(),
                traits: Default::default(),
                experience_damage: aoww_navy::naval_ships::naval_ship_experience_modifier(
                    None,
                    world.st.defines.navy_ship_experience.damage,
                ),
                experience_defense: aoww_navy::naval_ships::naval_ship_experience_modifier(
                    None,
                    world.st.defines.navy_ship_experience.defense,
                ),
            });
        }
        let (admiral, traits) = self.ship_admiral_and_traits(world, host, ship);
        let traits = traits.clone();
        Some(NavalCountryStatsInputs {
            m,
            admiral,
            traits,
            experience_damage: naval_ship_experience_modifier_for_ship(world, ship, world.st.defines.navy_ship_experience.damage),
            experience_defense: naval_ship_experience_modifier_for_ship(world, ship, world.st.defines.navy_ship_experience.defense),
        })
    }

    pub fn apply_live_support_stats(&mut self, world: &'a World, host: &dyn NavalAirHost, ship: &ShipInstance, combat: &mut CombatShip) {
        self.support.apply_live_stats(world, host, ship, combat);
    }
}

pub fn naval_ship_experience_gain(
    rules: NavyShipExperienceRules,
    country_mods: &[CountryMods],
    ship: &ShipInstance,
    base_points: f64,
    cap: f32,
) -> NavalShipExperienceGain {
    aoww_navy::naval_ships::naval_ship_experience_gain(
        ship.id,
        ship.pride,
        base_points,
        cap,
        rules,
        country_mods.get(ship.owner as usize).copied().unwrap_or_default(),
    )
}

/// Native unit thresholds applied to the saved 0..1 factor. The shared
/// level mapping/interpolation is explicit in docs/navy.md.
pub fn naval_ship_experience_level(w: &World, ship: u64) -> Option<u8> {
    let ship = w.naval.runtime.ship(ShipId(ship))?;
    Some(aoww_navy::naval_ships::naval_ship_experience_level(ship.experience, &w.st.defines.unit_exp_levels))
}

pub fn naval_training_experience_cap(w: &World) -> f32 {
    aoww_navy::naval_ships::naval_training_experience_cap(w.st.defines.training_max_level, &w.st.defines.unit_exp_levels)
}

pub fn naval_country_modifiers_with_index<'a>(
    w: &'a World,
    host: &dyn NavalAirHost,
    index: &mut NavalLiveStatsIndex<'a>,
    instance: &ShipInstance,
    ship: &mut CombatShip,
    ratio: impl FnOnce(u64) -> Option<u16>,
) {
    index.live_carrier_planes(w, host, ship);
    let Some(inputs) = index.country_stats_inputs(w, host, instance) else {
        return;
    };
    apply_naval_country_stats(ship, &inputs);
    naval_support_and_fuel_with_index(w, host, index, instance, ship, ratio);
}

/// The steps of `naval_country_modifiers_with_index` after the country stats, in the same
/// order: live support, then the fuel shortage. The caller has already set the carrier
/// plane count and applied the country stats.
pub fn naval_support_and_fuel_with_index<'a>(
    w: &'a World,
    host: &dyn NavalAirHost,
    index: &mut NavalLiveStatsIndex<'a>,
    instance: &ShipInstance,
    ship: &mut CombatShip,
    ratio: impl FnOnce(u64) -> Option<u16>,
) {
    index.apply_live_support_stats(w, host, instance, ship);
    let rules = &w.st.defines.supply_routing;
    let ratio = ratio(ship.id.0);
    apply_naval_fuel_stats(
        ship,
        ratio,
        [rules.navy_out_of_fuel_attack_factor, rules.navy_out_of_fuel_torpedo_factor, rules.navy_out_of_fuel_speed_factor],
    );
}

/// Engine rule (docs/country.md#naval-supply): the share of its ships' supply need a country can meet. Each
/// port it can use gives `NAVAL_SUPPLY_BASE + NAVAL_SUPPLY_PER_LEVEL × (level − 1)` (8 at level 1, 35 at level
/// 10), and `floating_harbor_supply` adds a flat amount; every available ship needs `NAVAL_SHIP_SUPPLY_USE`,
/// scaled by `1 + naval_supply_consumption_factor`. The share is 1 when there is no need.
pub fn naval_supply_ratio(w: &World, host: &dyn NavalAirHost, owner: CountryId) -> f64 {
    let m = w.countries.country_mods.get(owner.index()).copied().unwrap_or_default();
    let port_levels = host
        .naval_base_provinces(w)
        .into_iter()
        .filter(|&p| crate::air_navy::is_port_of(w, host, p as usize, owner))
        .map(|p| naval_base_level(w, p));
    let ships = w.naval.runtime.active_ships().filter(|s| s.owner == owner && s.status == ShipStatus::Available && s.hp > 0.0).count();
    aoww_navy::naval_ships::naval_supply_ratio(m.floating_harbor_supply, port_levels, ships, m.naval_supply_consumption_factor)
}

fn naval_ship_experience_modifier(w: &World, ship: u64, endpoints: [f32; 2]) -> f32 {
    aoww_navy::naval_ships::naval_ship_experience_modifier(naval_ship_experience_level(w, ship), endpoints)
}

pub fn naval_ship_experience_modifier_for_ship(w: &World, ship: &ShipInstance, endpoints: [f32; 2]) -> f32 {
    let level = aoww_navy::naval_ships::naval_ship_experience_level(ship.experience, &w.st.defines.unit_exp_levels);
    aoww_navy::naval_ships::naval_ship_experience_modifier(Some(level), endpoints)
}

/// Carrier experience's native modifier belongs only to fighter sorties.
pub fn naval_ship_fighter_sortie_experience(w: &World, _host: &dyn NavalAirHost, ship: u64) -> f32 {
    let Some(instance) = w.naval.runtime.ship(ShipId(ship)).filter(|s| s.status != ShipStatus::Sunk) else {
        return 0.0;
    };
    if !crate::naval_construction::designs::shared_service_design(w, instance).is_ok_and(|d| d.ship_kind.as_deref() == Some("carrier")) {
        return 0.0;
    }
    naval_ship_experience_modifier(w, ship, w.st.defines.navy_ship_experience.fighter_sortie)
}

fn prepare_naval_mission_experience(w: &World, _host: &dyn NavalAirHost) -> Vec<NavalShipExperienceGain> {
    let rules = w.st.defines.navy_ship_experience;
    let mut eligible_fleets: std::collections::HashMap<u64, &Fleet> = std::collections::HashMap::new();
    for fleet in &w.naval.fleet_registry.fleets {
        if fleet.mission != NavalMission::Hold
            && fleet.mission_efficiency > 0
            && w.alive.get(fleet.owner as usize) == Some(&true)
            && (fleet.mission == NavalMission::Training || fleet.target_zone.is_some())
            && let Some(&id) = w.naval.fleets.get(&fleet.id)
        {
            eligible_fleets.insert(id.0, fleet);
        }
    }
    if eligible_fleets.is_empty() {
        return Vec::new();
    }
    let chasing = crate::naval_condition::chase_members(w);
    let has_spent = !w.naval.condition_runtime.spent_ships.is_empty();
    let mut design_ok_cache: std::collections::HashMap<(u16, &str, Option<(&str, &str)>), bool> = std::collections::HashMap::new();
    let mut gains = Vec::new();
    for ship in w.naval.runtime.active_ships() {
        if ship.status != ShipStatus::Available || ship.hp <= 0.0 {
            continue;
        }
        let Some(fleet_id) = ship.fleet else {
            continue;
        };
        let Some(&fleet) = eligible_fleets.get(&fleet_id.0) else {
            continue;
        };
        if ship.owner != fleet.owner {
            continue;
        }
        if (!chasing.is_empty() && chasing.contains(&ship.id.0))
            || (has_spent && w.naval.condition_runtime.spent_ships.binary_search(&ship.id.0).is_ok())
        {
            continue;
        }
        let training = fleet.mission == NavalMission::Training;
        if training && ship.hp / ship.hp_max < rules.min_strength {
            continue;
        }
        let design_key = (ship.owner, ship.hull.as_str(), ship.variant.as_ref().map(|v| (v.0.as_str(), v.1.as_str())));
        let design_ok = *design_ok_cache
            .entry(design_key)
            .or_insert_with(|| crate::naval_construction::designs::shared_service_design(w, ship).is_ok());
        if !design_ok {
            continue;
        }
        let index = match fleet.mission {
            NavalMission::Hold => 0,
            NavalMission::Patrol => 1,
            NavalMission::StrikeForce => 2,
            NavalMission::ConvoyRaiding => 3,
            NavalMission::ConvoyEscort => 4,
            NavalMission::Training => 7,
            NavalMission::NavalInvasionSupport => 9,
            NavalMission::MineLaying => 5,
            NavalMission::MineSweeping => 6,
        };
        let base =
            if training { rules.training_daily } else { rules.mission_daily * rules.mission_ratios.get(index).copied().unwrap_or(0.0) };
        let cap = if training { naval_training_experience_cap(w) } else { 1.0 };
        let gain = naval_ship_experience_gain(w.st.defines.navy_ship_experience, &w.countries.country_mods, ship, base as f64 / 24.0, cap);
        let efficiency = (fleet.mission_efficiency as f32 / 100.0).clamp(0.0, 1.0);
        gains.push(NavalShipExperienceGain { gain: gain.gain * efficiency, ..gain });
    }
    gains.sort_unstable_by_key(|g| g.ship);
    gains
}

fn settle_naval_ship_experience(w: &mut World, gains: &[NavalShipExperienceGain], exclude: &BTreeSet<ShipId>) {
    for gain in gains.iter().filter(|g| !exclude.contains(&g.ship)) {
        if w.naval.runtime.ship(gain.ship).is_some_and(|s| s.status == ShipStatus::Available) {
            let _ = w.naval.runtime.gain_ship_experience(gain.ship, gain.gain, gain.cap);
        }
    }
}

pub fn settle_naval_chase_experience(w: &mut World, sides: &[Vec<CombatShip>; 2]) {
    let rules = w.st.defines.navy_ship_experience;
    let gains = sides
        .iter()
        .flatten()
        .filter_map(|s| {
            let ship = w.naval.runtime.ship(s.id)?;
            let base = rules.combat_hour as f64 * if s.is_carrier { rules.combat_carrier } else { rules.combat_non_carrier } as f64;
            Some(naval_ship_experience_gain(w.st.defines.navy_ship_experience, &w.countries.country_mods, ship, base, 1.0))
        })
        .collect::<Vec<_>>();
    settle_naval_ship_experience(w, &gains, &BTreeSet::new());
}

/// The ship owner's naval modifiers on its combat snapshot: attack of capital ships, screens and
/// submarines (`navy_*_attack_factor`), anti-air, speed, submarine and surface detection
/// (`naval_detection`). Weapon hit chance and torpedo defence terms join the
/// corresponding equipment percentages; combat consumes them per shot/target.
pub fn naval_country_modifiers(w: &World, host: &dyn NavalAirHost, ship: &mut CombatShip) {
    naval_country_modifiers_with_ratio(w, host, ship, |id| crate::repair_ship_fuel::naval_ship_fuel_ratio(w, host, id));
}

pub fn naval_country_modifiers_with_ratio(
    w: &World,
    host: &dyn NavalAirHost,
    ship: &mut CombatShip,
    ratio: impl FnOnce(u64) -> Option<u16>,
) {
    naval_live_carrier_planes(w, host, ship);
    let Some(inputs) = naval_country_stats_inputs(w, host, ship.id.0, CountryId(ship.owner)) else {
        return;
    };
    apply_naval_country_stats(ship, &inputs);
    apply_naval_support_live_stats(w, host, ship);
    let rules = &w.st.defines.supply_routing;
    let ratio = ratio(ship.id.0);
    apply_naval_fuel_stats(
        ship,
        ratio,
        [rules.navy_out_of_fuel_attack_factor, rules.navy_out_of_fuel_torpedo_factor, rules.navy_out_of_fuel_speed_factor],
    );
}

pub fn naval_live_carrier_planes(world: &World, host: &dyn NavalAirHost, ship: &mut CombatShip) {
    if ship.is_carrier {
        ship.carrier_planes = world
            .air
            .wings
            .iter()
            .filter(|w| {
                crate::carrier_aircraft::carrier_air_wing_ship(world, w.id) == Some(ship.id.0) && !carrier_recovery_busy(world, w.id)
            })
            .map(|w| w.count.saturating_sub(crate::carrier_recovery::carrier_airborne_planes(world, host, w.id)))
            .fold(0u32, |a, n| a.saturating_add(n));
    }
}

pub fn naval_country_stats_inputs(w: &World, host: &dyn NavalAirHost, id: u64, owner: CountryId) -> Option<NavalCountryStatsInputs> {
    let m = *w.countries.country_mods.get(owner.index())?;
    Some(NavalCountryStatsInputs {
        m,
        admiral: naval_ship_admiral_modifiers(w, host, id),
        traits: naval_ship_trait_modifiers(w, host, id),
        experience_damage: naval_ship_experience_modifier(w, id, w.st.defines.navy_ship_experience.damage),
        experience_defense: naval_ship_experience_modifier(w, id, w.st.defines.navy_ship_experience.defense),
    })
}

pub fn apply_naval_country_stats(ship: &mut CombatShip, inputs: &NavalCountryStatsInputs) {
    aoww_navy::naval_ships::apply_naval_country_stats(ship, inputs);
}

pub fn apply_naval_fuel_stats(ship: &mut CombatShip, ratio: Option<u16>, penalties: [f32; 3]) {
    aoww_navy::naval_ships::apply_naval_fuel_stats(ship, ratio, penalties);
}

/// Coarse seasonal province weather, averaged over the sea region's area.
/// Ships have no exact battle position yet; no land-only weather contributes.
/// Whether it is night in sea zone `zone` at `hour`, by the position of its first sea province.
pub fn naval_zone_is_night(w: &World, zone: u16, hour: u32) -> bool {
    w.st.prov_sea_zone.provinces(zone).first().copied().is_some_and(|p| air_operations::is_night(&w.st.map, p, hour))
}

/// Engine rule: a ship of a country with `naval_accidents_chance` above zero is hurt by an accident on a day
/// with probability `NAVAL_ACCIDENT_DAILY` times that value (a fixed hash of the day and the ship decides),
/// losing `NAVAL_ACCIDENT_DAMAGE` of its hit points.
pub fn tick_naval_accidents(w: &mut World, host: &dyn NavalAirHost) {
    let mut hits: Vec<(ShipId, f32)> = Vec::new();
    for s in w.naval.runtime.active_ships() {
        if s.status != ShipStatus::Available || s.hp <= 0.0 {
            continue;
        }
        let chance = f64::from(w.countries.country_mods.get(s.owner as usize).map_or(0.0, |m| m.naval_accidents_chance));
        if aoww_navy::naval_ships::naval_accident_triggered(w.day, s.id.0, chance) {
            hits.push((s.id, s.hp * (1.0 - NAVAL_ACCIDENT_DAMAGE)));
        }
    }
    if !hits.is_empty() {
        let before = named_counts(w);
        if w.naval.runtime.apply_combat_outcomes(&hits, w.day).is_ok() {
            synchronize_naval_counts(w, host, &before);
        }
    }
}

pub fn naval_weather_modifiers(w: &World) -> Vec<NavalWeatherModifiers> {
    // The weather reduction is independent for each zone. Preserve province
    // order within each accumulator and skip unmapped land in one step.
    let samples =
        w.st.prov_sea_zone
            .groups()
            .filter(|(z, _)| (*z as usize) < w.st.num_sea_zones)
            .flat_map(|(z, rows)| rows.iter().map(move |&p| (p, z)))
            .filter_map(|(p, z)| {
                if w.st.map.defs.get(p).is_none_or(|d| d.kind != ProvKind::Sea) {
                    return None;
                }
                let weight = crate::air_training::province_weight(&w.st, p);
                let effects = match w.state_grid.weather.get(p).copied().unwrap_or_default() {
                    WeatherCondition::MonsoonRain => w.st.defines.naval_rain_weather,
                    WeatherCondition::DeepSnow => w.st.defines.naval_blizzard_weather,
                    _ => Default::default(),
                };
                Some((z, weight, effects))
            });
    aoww_navy::naval_ships::aggregate_naval_weather_zones(w.st.num_sea_zones, samples)
}

pub fn apply_naval_weather(ship: &mut CombatShip, weather: NavalWeatherModifiers) {
    aoww_navy::naval_ships::apply_naval_weather(ship, weather);
}

/// Registers each native naval OOB's ships and task forces and mirrors them in
/// the fleet registry. `copies` above 1 is the benchmark-only `ForceScale::navy`:
/// each further copy registers the same OOB again with its ship names suffixed
/// `#2`, `#3`, ..., so the originals keep unique names (initial carrier aircraft
/// are matched by name), and only the originals form native parent fleets.
pub fn initialize_naval_ships(w: &mut World, host: &dyn NavalAirHost, naval_oobs: &[Option<NavalOob>], copies: u32) {
    let mut owners = BTreeSet::new();
    let mut parent_reports = Vec::new();
    for (c, oob) in naval_oobs.iter().enumerate().filter_map(|(c, o)| o.as_ref().map(|o| (c, o))) {
        let owner_tag = w.st.tags.get(c).map_or("", String::as_str);
        let mut resolved = BTreeMap::new();
        for ship in oob.fleets.iter().flat_map(|f| &f.task_forces).flat_map(|f| &f.ships) {
            let Some(eq) = ship.equipment.iter().find(|e| e.amount >= 1) else {
                continue;
            };
            let source = eq.design_owner.as_deref().unwrap_or(owner_tag);
            let result = if let Some(source_id) = w.st.tags.iter().position(|tag| tag == source) {
                crate::naval_construction::naming_history::frozen_naval_design_snapshot(
                    w,
                    host,
                    aoww_types::cast::to_u16(source_id),
                    &eq.hull,
                    eq.version_name.as_deref(),
                )
                .map(|(mut design, snapshot)| {
                    design.stats.apply_equipment_bonus(&snapshot.combined_bonus());
                    design
                })
            } else {
                crate::naval_construction::designs::resolve_naval_reference(w, source, &eq.hull, eq.version_name.as_deref())
                    .ok()
                    .ok_or_else(|| "naval reference unresolved".to_owned())
            };
            resolved.insert((source.to_owned(), eq.hull.clone(), eq.version_name.clone()), result);
        }
        for copy in 0..copies.max(1) {
            // Benchmark-only repeats (`ForceScale::navy`) register the same OOB again
            // under suffixed ship names, so the originals keep their unique names.
            let copy_oob = if copy == 0 {
                std::borrow::Cow::Borrowed(oob)
            } else {
                let suffix = copy + 1;
                let mut repeated = oob.clone();
                for ship in repeated.fleets.iter_mut().flat_map(|f| &mut f.task_forces).flat_map(|t| &mut t.ships) {
                    ship.name = format!("{} #{suffix}", ship.name);
                }
                std::borrow::Cow::Owned(repeated)
            };
            let report = w.naval.runtime.instantiate_naval_oob_with_resolver(
                &w.st.naval_catalog,
                owner_tag,
                aoww_types::cast::to_u16(c),
                &copy_oob,
                &|source, hull, name| {
                    resolved
                        .get(&(source.into(), hull.into(), name.map(str::to_owned)))
                        .cloned()
                        .unwrap_or_else(|| Err("unprepared naval OOB design reference".into()))
                },
            );
            for id in &report.registered {
                let Some(ship) = w.naval.runtime.ship(*id) else {
                    continue;
                };
                if let Some((source, name)) = &ship.variant
                    && let Some(owner) = w.st.tags.iter().position(|tag| tag == source)
                    && let Ok((_, snapshot)) = crate::naval_construction::naming_history::frozen_naval_design_snapshot(
                        w,
                        host,
                        aoww_types::cast::to_u16(owner),
                        &ship.hull,
                        Some(name),
                    )
                    && snapshot.has_equipment_bonus()
                {
                    w.naval.equipment_snapshots.insert(id.0, snapshot);
                }
            }
            if copy > 0 {
                continue;
            }
            for skipped in report.skipped {
                host.diag(&format!("{owner_tag} ship {} not registered: {}", skipped.ship, skipped.reason));
            }
            for warning in report.warnings {
                host.diag(&format!("{owner_tag} ship note: {warning}"));
            }
            if !report.registered.is_empty() {
                owners.insert(aoww_types::cast::to_u16(c));
            }
            parent_reports.push((aoww_types::cast::to_u16(c), report.parent_fleets));
        }
    }
    w.naval.fleet_registry.fleets.retain(|f| !owners.contains(&f.owner));
    let records: Vec<_> = w.naval.runtime.fleets().cloned().collect();
    for f in records {
        let Some(counts) = w.naval.runtime.fleet_counts(f.id) else {
            continue;
        };
        if counts.total() == 0 {
            continue;
        }
        let Some(port) = f.base_prov.filter(|&p| (p as usize) < w.controller.len()) else {
            continue;
        };
        let id = w.naval.fleet_registry.next_fleet_id;
        w.naval.fleet_registry.next_fleet_id += 1;
        w.naval.fleets.insert(id, f.id);
        w.naval.fleet_registry.fleets.push(Fleet {
            id,
            owner: f.owner,
            base_prov: port,
            target_zone: w.st.coastal_sea_zone.get(port as usize).copied().filter(|&z| z != u16::MAX),
            mission: NavalMission::Hold,
            capitals: counts.capitals,
            screens: counts.screens,
            submarines: counts.submarines,
            mission_efficiency: 100,
        });
    }
    for (owner, groups) in parent_reports {
        if w.alive.get(owner as usize) == Some(&true) {
            let _ = observe_native_parent_fleets(w, CountryId(owner), &groups);
        }
    }
}

pub fn named_counts(w: &World) -> Vec<ForceCounts> {
    let mut counts = vec![ForceCounts::default(); w.st.n_countries];
    for s in w.naval.runtime.active_ships() {
        if let Some(n) = counts.get_mut(s.owner as usize) {
            match s.role {
                ShipRole::Capital => n.capitals += 1,
                ShipRole::Screen => n.screens += 1,
                ShipRole::Submarine => n.submarines += 1,
                ShipRole::Other => n.other += 1,
            }
        }
    }
    counts
}

pub fn synchronize_naval_counts(w: &mut World, host: &dyn NavalAirHost, before: &[ForceCounts]) {
    let after = named_counts(w);
    for (c, old) in before.iter().enumerate() {
        let now = after.get(c).copied().unwrap_or_default();
        w.pools.credit(
            Asset::Ships,
            c,
            aoww_types::cast::to_i32(now.capitals + now.screens) - aoww_types::cast::to_i32(old.capitals + old.screens),
        );
        w.pools.credit(Asset::Submarines, c, aoww_types::cast::to_i32(now.submarines) - aoww_types::cast::to_i32(old.submarines));
    }
    refresh_naval_roster(w, host);
}

/// Refresh the fleet and contact projections after a transfer within an
/// owner's existing roster. No country gained or lost any ships.
pub(crate) fn refresh_naval_roster(w: &mut World, host: &dyn NavalAirHost) {
    reconcile_naval_navigation(w);
    prune_naval_support_wear(w);
    invalidate_captured_naval_support_crews(w);
    // Every count is a pure query of the ship registry. Write only the
    // matching order, preserving aliases and leaving anonymous fleets alone.
    let refresh = |f: &mut aoww_world::types::Fleet| {
        if let Some(&id) = w.naval.fleets.get(&f.id)
            && let Some(n) = w.naval.runtime.fleet_counts(id)
        {
            f.capitals = n.capitals;
            f.screens = n.screens;
            f.submarines = n.submarines;
        }
    };
    let orders = &mut w.naval.fleet_registry.fleets;
    if aoww_types::parallel::FLEET_REFRESH.open(orders.len()) && rayon::current_num_threads() > 1 {
        use rayon::prelude::*;
        orders.par_iter_mut().with_min_len(64).for_each(refresh);
    } else {
        orders.iter_mut().for_each(refresh);
    }
    reconcile_naval_search(w, host);
}

/// Whether `synchronize_naval_counts(w, before)` would leave the world as it is. It only drops
/// navigation rows, hold orders, support wear and crew rows and search contacts, and stores
/// navigation owners, crew pending owners, the ship and submarine pools and the fleet registry
/// counts, so equal row counts and equal stored values mean it would change nothing.
pub fn naval_counts_synchronized(w: &World, host: &dyn NavalAirHost, before: &[ForceCounts]) -> bool {
    let mut probe = w.clone();
    synchronize_naval_counts(&mut probe, host, before);
    let navigation = |x: &World| x.naval.navigation_runtime.fleets.iter().map(|r| (r.fleet, r.owner)).collect::<Vec<_>>();
    let crews = |x: &World| x.naval.support_runtime.crews.iter().map(|r| (r.ship, r.pending_owner)).collect::<Vec<_>>();
    let registry = |x: &World| x.naval.fleet_registry.fleets.iter().map(|f| (f.capitals, f.screens, f.submarines)).collect::<Vec<_>>();
    let pools = |x: &World| x.pools.ships.iter().chain(x.pools.submarines.iter()).copied().collect::<Vec<_>>();
    let rows = |x: &World| (x.naval.hold_orders.len(), x.naval.support_runtime.wear.len(), x.naval.search_runtime.contacts.len());
    navigation(&probe) == navigation(w)
        && crews(&probe) == crews(w)
        && registry(&probe) == registry(w)
        && pools(&probe) == pools(w)
        && rows(&probe) == rows(w)
}

/// Pure per-ship settlement is used when the zone contains only named fleets.
/// Legacy and mixed forces retain aggregate combat, with losses resolved to actual identities.
pub fn named_naval_combat(
    w: &mut World,
    host: &dyn NavalAirHost,
    fuel_ratio: Option<&mut dyn FnMut(&World, u64) -> Option<u16>>,
) -> BTreeSet<u16> {
    w.naval.battles.clear();
    process_named_naval_hours(w, host, w.day.saturating_mul(24), 24, fuel_ratio)
}

/// Actual hourly adapter. Calling the same hour twice is harmless; the live
/// engagement owns its last-hour gate and cooldown/reveal clocks.
pub fn named_naval_combat_hour(
    w: &mut World,
    host: &dyn NavalAirHost,
    hour: u32,
    fuel_ratio: Option<&mut dyn FnMut(&World, u64) -> Option<u16>>,
) -> BTreeSet<u16> {
    named_naval_combat_hour_checked(w, host, hour, fuel_ratio).0
}

pub fn named_naval_combat_hour_checked(
    w: &mut World,
    host: &dyn NavalAirHost,
    hour: u32,
    fuel_ratio: Option<&mut dyn FnMut(&World, u64) -> Option<u16>>,
) -> (BTreeSet<u16>, bool) {
    if hour.is_multiple_of(24) && w.naval.battles.iter().all(|r| r.hour != Some(hour)) {
        w.naval.battles.clear();
    }
    process_named_naval_hours_checked(w, host, hour, 1, fuel_ratio)
}

/// Zones reserved for individual ship combat, without settling any shots.
pub fn named_naval_zones(w: &World) -> BTreeSet<u16> {
    let mut named = BTreeSet::new();
    named.extend(
        w.naval.repair_returns.keys().chain(w.naval.transfer_voyages.keys()).filter_map(|&ship| naval_repair_transit_zone(w, ship)),
    );
    let mut mixed = BTreeSet::new();
    for fleet in w
        .naval
        .fleet_registry
        .fleets
        .iter()
        .filter(|f| (f.mission != NavalMission::Hold || naval_refit_transit_fleet(w, f.id)) && f.mission_efficiency > 0)
    {
        let Some(zone) = naval_order_zone(w, fleet) else {
            continue;
        };
        if w.naval.fleets.contains_key(&fleet.id) {
            named.insert(zone);
        } else if fleet.capitals + fleet.screens + fleet.submarines > 0 {
            mixed.insert(zone);
        }
    }
    named.retain(|z| !mixed.contains(z));
    named
}
