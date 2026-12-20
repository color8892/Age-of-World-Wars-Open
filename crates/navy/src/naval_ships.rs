//! Pure naval ship stat composition, experience scaling, supply ratio, and
//! engagement state validation, independent of `World`.

use crate::naval_admiral::NavalAdmiralSkillModifiers;
use crate::naval_ship_catalog::{ShipRole, ShipStats};
use crate::naval_ship_combat::{CombatShip, NavalEngagement};
use crate::naval_ship_runtime::ShipId;
use aoww_data::defines::{NavalWeatherModifiers, NavyShipExperienceRules};
use aoww_data::modifiers::CountryMods;
use aoww_types::cast::{f64_to_f32, f64_to_i32, f64_to_u32};
use aoww_types::slice::Pairs;
use std::collections::{BTreeMap, BTreeSet};

/// Daily accident probability per point of `naval_accidents_chance`, and the share of its hit points a ship loses.
pub const NAVAL_ACCIDENT_DAILY: f64 = 0.01;
pub const NAVAL_ACCIDENT_DAMAGE: f32 = 0.1;

/// Supply a port of level 1 gives, per further level, and what one ship needs.
pub const NAVAL_SUPPLY_BASE: f64 = 8.0;
pub const NAVAL_SUPPLY_PER_LEVEL: f64 = 3.0;
pub const NAVAL_SHIP_SUPPLY_USE: f64 = 1.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NavalShipExperienceGain {
    pub ship: ShipId,
    pub gain: f32,
    pub cap: f32,
}

/// Resolved inputs, refreshed on every lookup; no raw timer/epoch assumptions.
pub struct NavalCountryStatsInputs {
    pub m: CountryMods,
    pub admiral: NavalAdmiralSkillModifiers,
    pub traits: BTreeMap<String, f32>,
    pub experience_damage: f32,
    pub experience_defense: f32,
}

/// Native unit thresholds applied to the saved 0..1 factor.
pub fn naval_ship_experience_level(experience: f32, unit_exp_levels: &[f32]) -> u8 {
    aoww_types::cast::to_u8(unit_exp_levels.iter().filter(|&&threshold| experience >= threshold).count())
}

/// Piece-wise linear experience modifier across levels 0..=4.
pub fn naval_ship_experience_modifier(level: Option<u8>, endpoints: [f32; 2]) -> f32 {
    match level {
        Some(0) => endpoints[0],
        Some(1) => endpoints[0] * 0.5,
        Some(3) => endpoints[1] * 0.5,
        Some(4) => endpoints[1],
        _ => 0.0,
    }
}

/// Highest ship experience factor reachable via naval training exercises.
pub fn naval_training_experience_cap(training_max_level: u8, unit_exp_levels: &[f32]) -> f32 {
    let level = training_max_level as usize;
    if level == 0 { 0.0 } else { unit_exp_levels.get(level - 1).copied().unwrap_or(1.0) }
}

/// Hourly or mission experience increment for one named ship.
pub fn naval_ship_experience_gain(
    ship: ShipId,
    pride: bool,
    base_points: f64,
    cap: f32,
    rules: NavyShipExperienceRules,
    mods: CountryMods,
) -> NavalShipExperienceGain {
    let factor = (1.0 + mods.navy_unit_experience_factor as f64 + if pride { rules.pride_gain as f64 } else { 0.0 }).max(0.0);
    // NNavy gains are treated as percentage points of the saved factor;
    // flat unit XP is daily, so each accepted hour takes only 1/24.
    let gain = (base_points + mods.navy_unit_experience as f64 / 24.0).max(0.0) * rules.scale as f64 * factor / 100.0;
    NavalShipExperienceGain { ship, gain: f64_to_f32(gain.min(1.0)), cap }
}

/// Projection used for movement when no combat snapshot is required.
/// Both paths apply the same f32 operations, including their order.
#[derive(Clone, Copy, Default)]
pub struct NavalSpeedTraits {
    speed: f32,
    weather_penalty: f32,
}

impl NavalSpeedTraits {
    pub fn read(traits: &BTreeMap<String, f32>) -> Self {
        Self {
            speed: traits.get("naval_speed_factor").copied().unwrap_or_default(),
            weather_penalty: traits.get("naval_weather_penalty_factor").copied().unwrap_or_default(),
        }
    }

    pub fn apply(self, stats: &mut ShipStats, country: &CountryMods) {
        stats.naval_weather_penalty_factor += country.naval_weather_penalty_factor + self.weather_penalty;
        stats.naval_speed *= (1.0 + (country.naval_speed_factor + self.speed)).max(0.0);
    }
}

fn speed_with_shortage(speed: f32, penalty: f32, shortage: f32) -> f32 {
    speed * (1.0 + penalty * shortage).max(0.0)
}

fn weather_effect(value: f32, modifier: f32) -> f32 {
    if value < 0.0 { value * (1.0 + modifier).max(0.0) } else { value }
}

fn speed_in_weather(speed: f32, weather: f32, modifier: f32) -> f32 {
    speed * (1.0 + weather_effect(weather, modifier)).max(0.0)
}

/// Navigation reads the speed after national modifiers, fuel and weather.
pub fn movement_speed(stats: &ShipStats, fuel: Option<u16>, penalty: f32, weather: NavalWeatherModifiers) -> f32 {
    let speed = fuel.map_or(stats.naval_speed, |ratio| speed_with_shortage(stats.naval_speed, penalty, 1.0 - ratio as f32 / 1000.0));
    speed_in_weather(speed, weather.speed, stats.naval_weather_penalty_factor)
}

/// Apply resolved country, admiral, trait, and ship experience modifiers to a combat snapshot.
pub fn apply_naval_country_stats(ship: &mut CombatShip, inputs: &NavalCountryStatsInputs) {
    let m = &inputs.m;
    let admiral = &inputs.admiral;
    let traits = &inputs.traits;
    let bonus = |key: &str| traits.get(key).copied().unwrap_or(0.0);
    ship.damage_factor += admiral.damage.unwrap_or(0.0) + m.naval_damage_factor + bonus("naval_damage_factor") + inputs.experience_damage;
    ship.defense_factor +=
        admiral.defense.unwrap_or(0.0) + m.naval_defense_factor + bonus("naval_defense_factor") + inputs.experience_defense;
    // Role-specific defence adds to the general defence factor.
    ship.defense_factor += match ship.role {
        ShipRole::Capital => m.navy_capital_defence + bonus("navy_capital_ship_defence_factor"),
        ShipRole::Screen => m.navy_screen_defence + bonus("navy_screen_defence_factor"),
        ShipRole::Submarine => m.navy_submarine_defence + bonus("navy_submarine_defence_factor"),
        ShipRole::Other => 0.0,
    };
    ship.critical_score_chance_factor += m.naval_critical_score_chance_factor + bonus("naval_critical_score_chance_factor");
    ship.screening_efficiency_factor += m.screening_efficiency + bonus("screening_efficiency");
    ship.positioning_bonus += m.positioning + bonus("positioning");
    ship.naval_coordination += m.naval_coordination + bonus("naval_coordination");
    ship.torpedo_screen_penetration += m.naval_torpedo_screen_penetration + bonus("naval_torpedo_screen_penetration_factor");
    ship.screening_floor += m.screening_without_screens;
    ship.torpedo_cooldown_factor += m.naval_torpedo_cooldown;
    ship.torpedo_reveal_factor += m.naval_torpedo_reveal;
    ship.fleet_ratio_penalty += m.naval_enemy_fleet_ratio_penalty;
    ship.potf_attack += m.naval_potf_attack;
    ship.potf_defense += m.naval_potf_defense;
    ship.night_attack += m.naval_night_attack;
    ship.attack_vs_capital += m.navy_capital_ship_attack_against;
    ship.battle_start_share += m.ships_at_battle_start;
    ship.stats.critical_receive_chance += m.critical_receive_chance;
    let s = &mut ship.stats;
    let attack = 1.0
        + match ship.role {
            ShipRole::Capital => m.navy_capital_ship_attack_factor + bonus("navy_capital_ship_attack_factor"),
            ShipRole::Screen => m.navy_screen_attack_factor + bonus("navy_screen_attack_factor"),
            ShipRole::Submarine => m.navy_submarine_attack_factor + bonus("navy_submarine_attack_factor"),
            ShipRole::Other => 0.0,
        };
    let scale = |x: f32| (1.0 + x).max(0.0);
    s.lg_attack *= attack.max(0.0);
    s.hg_attack *= attack.max(0.0);
    s.torpedo_attack *= attack.max(0.0);
    s.naval_light_gun_hit_chance_factor += m.naval_light_gun_hit_chance_factor + bonus("naval_light_gun_hit_chance_factor");
    s.naval_heavy_gun_hit_chance_factor += m.naval_heavy_gun_hit_chance_factor + bonus("naval_heavy_gun_hit_chance_factor");
    s.naval_torpedo_hit_chance_factor += m.naval_torpedo_hit_chance_factor + bonus("naval_torpedo_hit_chance_factor");
    s.naval_torpedo_damage_reduction_factor += m.naval_torpedo_damage_reduction_factor + bonus("naval_torpedo_damage_reduction_factor");
    s.naval_torpedo_enemy_critical_chance_factor +=
        m.naval_torpedo_enemy_critical_chance_factor + bonus("naval_torpedo_enemy_critical_chance_factor");
    NavalSpeedTraits::read(traits).apply(s, m);
    s.sub_attack *= attack.max(0.0);
    s.anti_air_attack *= scale(m.navy_anti_air_attack_factor + bonus("navy_anti_air_attack_factor"));
    s.sub_detection *= scale(m.navy_submarine_detection_factor + bonus("navy_submarine_detection_factor"));
    s.surface_detection *= scale(m.naval_detection + bonus("naval_detection"));
}

/// Apply shortage penalties when a ship has an active fuel deficit ratio (`0..1000`).
pub fn apply_naval_fuel_stats(ship: &mut CombatShip, ratio: Option<u16>, penalties: [f32; 3]) {
    let s = &mut ship.stats;
    if let Some(ratio) = ratio {
        let shortage = 1.0 - ratio as f32 / 1000.0;
        let attack = (1.0 + penalties[0] * shortage).max(0.0);
        s.lg_attack *= attack;
        s.hg_attack *= attack;
        s.sub_attack *= attack;
        s.torpedo_attack *= (1.0 + penalties[1] * shortage).max(0.0);
        s.naval_speed = speed_with_shortage(s.naval_speed, penalties[2], shortage);
    }
}

/// Apply mitigated zone weather modifiers onto a combat ship snapshot.
pub fn apply_naval_weather(ship: &mut CombatShip, weather: NavalWeatherModifiers) {
    let modifier = ship.stats.naval_weather_penalty_factor;
    let effect = |value: f32| weather_effect(value, modifier);
    ship.weather_hit_chance_factor = effect(weather.hit_chance);
    ship.stats.naval_speed = speed_in_weather(ship.stats.naval_speed, weather.speed, modifier);
    let detection = (1.0 + effect(weather.detection)).max(0.0);
    ship.stats.surface_detection *= detection;
    ship.stats.sub_detection *= detection;
}

/// Engine rule (`docs/country.md#naval-supply`): share of ships' supply need met by owned ports + floating harbors.
pub fn naval_supply_ratio(
    floating_harbor_supply: f32,
    port_levels: impl IntoIterator<Item = u8>,
    available_ships: usize,
    naval_supply_consumption_factor: f32,
) -> f64 {
    let mut capacity = f64::from(floating_harbor_supply);
    for port_level in port_levels {
        let level = f64::from(port_level.max(1));
        capacity += NAVAL_SUPPLY_BASE + NAVAL_SUPPLY_PER_LEVEL * (level - 1.0);
    }
    let demand = available_ships as f64 * NAVAL_SHIP_SUPPLY_USE * (1.0 + f64::from(naval_supply_consumption_factor)).max(0.0);
    if demand <= 0.0 { 1.0 } else { (capacity / demand).min(1.0) }
}

/// Deterministic daily accident roll for one active ship given the country's `naval_accidents_chance`.
pub fn naval_accident_triggered(day: u32, ship_id: u64, chance: f64) -> bool {
    if chance <= 0.0 {
        return false;
    }
    aoww_types::rng::chance(aoww_types::rng::Stream::NavalAccident, &[u64::from(day), ship_id], NAVAL_ACCIDENT_DAILY * chance)
}

/// Summarize observed enemy `[submarines, screens, capitals]` per `(observer, target)` pair.
pub fn collect_combat_intel_contacts(sides: [&[CombatShip]; 2], detected: [&BTreeSet<ShipId>; 2]) -> Vec<(u16, u16, [u32; 3])> {
    let mut intel_contacts = Vec::new();
    // Each side observes the other one (`sides[1 - side]`).
    for ((own, enemy), seen) in sides.iter().zip(sides.iter().rev()).zip(detected) {
        let observers = own.iter().filter(|s| s.hp > 0.0).map(|s| s.owner).collect::<BTreeSet<_>>();
        let mut enemies = BTreeMap::<u16, [u32; 3]>::new();
        for ship in enemy.iter().filter(|s| s.hp > 0.0) {
            if ship.role == ShipRole::Submarine && !seen.contains(&ship.id) {
                continue;
            }
            let kind = match ship.role {
                ShipRole::Submarine => 0,
                ShipRole::Screen => 1,
                ShipRole::Capital => 2,
                ShipRole::Other => continue,
            };
            if let Some(count) = enemies.entry(ship.owner).or_default().get_mut(kind) {
                *count += 1;
            }
        }
        for observer in observers {
            for (&target, &counts) in &enemies {
                intel_contacts.push((observer, target, counts));
            }
        }
    }
    intel_contacts
}

/// Validate saved hourly engagement record invariants against world zone bounds and live ship ids.
pub fn validate_naval_engagement(
    state: &NavalEngagement,
    num_sea_zones: usize,
    max_joining_work: u32,
    ship_exists: impl Fn(u64) -> bool,
) -> bool {
    let mut ids = BTreeSet::new();
    (state.zone as usize) < num_sea_zones
        && state.last_hour.is_none_or(|h| h >= state.started_hour)
        && state.positioning_join_work.iter().all(|&work| work <= max_joining_work)
        && (state.last_hour.is_some() || state.positioning_join_work == [0; 2])
        && state
            .participants
            .iter()
            .all(|side| !side.is_empty() && side.pairs().all(|p| p[0] < p[1]) && side.iter().all(|&id| ids.insert(id) && ship_exists(id)))
        && state.ships.pairs().all(|p| p[0].ship < p[1].ship)
        && state.ships.iter().all(|s| ids.contains(&s.ship) && s.shot_work.iter().all(|&work| work < 1_000_000))
}

/// Area-weighted average of naval weather modifiers per sea zone.
pub fn aggregate_naval_weather_zones(
    num_sea_zones: usize,
    samples: impl IntoIterator<Item = (u16, u64, aoww_data::defines::NavalWeatherModifiers)>,
) -> Vec<aoww_data::defines::NavalWeatherModifiers> {
    let mut sums = vec![(0u64, 0.0_f64, 0.0_f64, 0.0_f64); num_sea_zones];
    for (zone, weight, effects) in samples {
        let Some((area, hit, speed, detection)) = sums.get_mut(zone as usize) else {
            continue;
        };
        *area += weight;
        *hit += weight as f64 * effects.hit_chance as f64;
        *speed += weight as f64 * effects.speed as f64;
        *detection += weight as f64 * effects.detection as f64;
    }
    sums.into_iter()
        .map(|(area, hit, speed, detection)| {
            if area == 0 {
                Default::default()
            } else {
                aoww_data::defines::NavalWeatherModifiers {
                    hit_chance: f64_to_f32(hit / area as f64),
                    speed: f64_to_f32(speed / area as f64),
                    detection: f64_to_f32(detection / area as f64),
                }
            }
        })
        .collect()
}

/// High-level mission classification used to compute sea-zone naval presence,
/// raiding, and escort totals without coupling `aoww-navy` to `World` types.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavalMissionKind {
    Patrol,
    StrikeForce,
    NavalInvasionSupport,
    ConvoyEscort,
    ConvoyRaiding,
    Inactive,
}

/// Snapshot of one active fleet's contribution to regional sea-zone presence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FleetPresenceInput {
    pub zone: usize,
    pub owner: usize,
    pub mission_efficiency: u8,
    pub capitals: u32,
    pub screens: u32,
    pub submarines: u32,
    pub mission: NavalMissionKind,
}

/// Aggregated sea-zone naval presence, raiders, escorts, and supremacy results.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ZoneNavalPresence {
    pub presence: Vec<Vec<u32>>,
    pub raiders: Vec<Vec<u32>>,
    pub escorts: Vec<Vec<u32>>,
    pub supremacy: Vec<Option<(u16, u16)>>,
}

/// Computes a fleet's daily mission efficiency (`0` when empty, otherwise `10..=100`).
pub fn fleet_mission_efficiency(has_ships: bool, fuel_ratio_milli: u16, port_ok: bool) -> u8 {
    if !has_ships {
        return 0;
    }
    let ratio = fuel_ratio_milli as f64 / 1000.0;
    let fuel_mult = 0.25 + 0.75 * ratio;
    let port_mult = if port_ok { 1.0 } else { 0.5 };
    // Clamped to 10..=100 (NaN maps to 0 like `as u8`), so it fits u8.
    u8::try_from(f64_to_u32((100.0_f64 * fuel_mult * port_mult).clamp(10.0, 100.0))).unwrap_or(u8::MAX)
}

/// Percentage of a fleet's strength that counts as presence on this mission.
/// The single source of the mission weights used by zone presence and sea balance.
pub fn mission_presence_weight(mission: NavalMissionKind) -> u32 {
    match mission {
        NavalMissionKind::Patrol | NavalMissionKind::StrikeForce => 100,
        NavalMissionKind::NavalInvasionSupport => 80,
        NavalMissionKind::ConvoyEscort => 60,
        NavalMissionKind::ConvoyRaiding => 40,
        NavalMissionKind::Inactive => 0,
    }
}

/// Coarse fleet weight used by sea-route balance checks (sea supply and access).
/// `has_fuel` is the owner's national fuel stock; `base_friendly` is whether the
/// fleet's base is controlled by the owner or an ally. Integer steps are part of the rule.
pub fn sea_balance_points(
    capitals: u32,
    screens: u32,
    submarines: u32,
    has_fuel: bool,
    base_friendly: bool,
    mission: NavalMissionKind,
    air_dominant: bool,
) -> u64 {
    let fuel: u64 = if has_fuel { 100 } else { 25 };
    let port: u64 = if base_friendly { 100 } else { 50 };
    let eff = (fuel * port / 100).clamp(10, 100);
    let points =
        (capitals as u64 * 50 + screens as u64 * 15 + submarines as u64 * 5) * eff / 100 * mission_presence_weight(mission) as u64 / 100;
    if air_dominant { points * 125 / 100 } else { points }
}

fn reset_matrix(matrix: &mut Vec<Vec<u32>>, nz: usize, nc: usize) {
    matrix.resize_with(nz, Vec::new);
    for row in matrix.iter_mut() {
        if row.len() == nc {
            row.fill(0);
        } else {
            row.clear();
            row.resize(nc, 0);
        }
    }
}

/// Computes sea-zone naval presence, raiders, escorts, air-superiority bonus, and supremacy.
pub fn compute_zone_naval_presence(
    nz: usize,
    nc: usize,
    fleets: &[FleetPresenceInput],
    air_superiority: &[Option<(u16, u16)>],
    sea_zone_air_zone: &[u16],
    none_country: u16,
) -> ZoneNavalPresence {
    let mut out = ZoneNavalPresence { presence: Vec::new(), raiders: Vec::new(), escorts: Vec::new(), supremacy: Vec::new() };
    compute_zone_naval_presence_into(&mut out, nz, nc, fleets, air_superiority, sea_zone_air_zone, none_country);
    out
}

/// [`compute_zone_naval_presence`] into existing buffers, reusing their allocations.
pub fn compute_zone_naval_presence_into(
    out: &mut ZoneNavalPresence,
    nz: usize,
    nc: usize,
    fleets: &[FleetPresenceInput],
    air_superiority: &[Option<(u16, u16)>],
    sea_zone_air_zone: &[u16],
    none_country: u16,
) {
    reset_matrix(&mut out.presence, nz, nc);
    reset_matrix(&mut out.raiders, nz, nc);
    reset_matrix(&mut out.escorts, nz, nc);
    let ZoneNavalPresence { presence, raiders, escorts, supremacy } = out;

    for f in fleets {
        if f.mission_efficiency == 0 || f.zone >= nz || f.owner >= nc {
            continue;
        }
        let eff = f.mission_efficiency as u32;
        let cap_pts = f.capitals * 50 * eff / 100;
        let scr_pts = f.screens * 15 * eff / 100;
        let sub_pts = f.submarines * 5 * eff / 100;
        let mission_mult = mission_presence_weight(f.mission);
        let total_pts = (cap_pts + scr_pts + sub_pts) * mission_mult / 100;
        // zone < nz and owner < nc: every matrix was just reset to nz x nc.
        if let Some(v) = presence.get_mut(f.zone).and_then(|row| row.get_mut(f.owner)) {
            *v += total_pts;
        }

        if f.mission == NavalMissionKind::ConvoyRaiding
            && let Some(v) = raiders.get_mut(f.zone).and_then(|row| row.get_mut(f.owner))
        {
            *v += f.submarines + f.screens / 2;
        }
        if f.mission == NavalMissionKind::ConvoyEscort
            && let Some(v) = escorts.get_mut(f.zone).and_then(|row| row.get_mut(f.owner))
        {
            *v += f.screens + f.capitals / 2;
        }
    }

    for (z, row) in presence.iter_mut().enumerate() {
        let air_zone = sea_zone_air_zone.get(z).copied().unwrap_or(0) as usize;
        if let Some(Some((dom, _))) = air_superiority.get(air_zone) {
            let c = *dom as usize;
            if c < nc
                && let Some(v) = row.get_mut(c)
            {
                *v = *v * 125 / 100;
            }
        }
    }

    supremacy.clear();
    supremacy.resize(nz, None);
    for (sup, row) in supremacy.iter_mut().zip(presence.iter()) {
        let mut best_c = none_country;
        let mut best_p = 0u32;
        let mut second_p = 0u32;
        for (c, &p) in row.iter().enumerate() {
            if p > best_p {
                second_p = best_p;
                best_p = p;
                best_c = aoww_types::cast::to_u16(c);
            } else if p > second_p {
                second_p = p;
            }
        }
        if best_p >= 50 && (best_p * 10 > second_p * 15 || second_p == 0) {
            let ratio = aoww_types::cast::to_u16((best_p * 100) / (best_p + second_p).max(1));
            *sup = Some((best_c, ratio));
        }
    }
}

/// Scales raw sea-zone raiders and escorts by country efficiency modifiers.
pub fn scaled_raiders_and_escorts(raiders: u32, escorts: u32, raiding_eff_factor: f32, escort_eff_factor: f32) -> (i32, i32) {
    let r = f64_to_i32((raiders as f64 * (1.0 + raiding_eff_factor as f64).max(0.0)).round());
    let e = f64_to_i32((escorts as f64 * (1.0 + escort_eff_factor as f64).max(0.0)).round());
    (r, e)
}

#[cfg(test)]
#[path = "naval_ships_unit_tests.rs"]
mod tests;
