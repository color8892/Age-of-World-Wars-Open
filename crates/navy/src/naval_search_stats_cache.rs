//! Non-persistent, exact-input naval-search templates and byte-key builders.

use crate::naval_ship_catalog::{ResolvedDesign, ShipRole, ShipStats};
use crate::naval_ship_combat::CombatShip;
use crate::naval_ship_runtime::ShipInstance;
use aoww_data::defines::NavalWeatherModifiers;
use std::collections::HashMap;

#[derive(Default)]
pub struct CacheCounts {
    pub lookups: u64,
    pub base_misses: u64,
    pub country_misses: u64,
    pub final_misses: u64,
}

pub struct NavalSearchStatsCache {
    /// Only ID lookups and pruning. Simulation order comes from the ship registry.
    pub entries: HashMap<u64, Box<SearchStatsEntry>>,
    pub counts: CacheCounts,
    pub profile: bool,
}

impl Default for NavalSearchStatsCache {
    fn default() -> Self {
        Self { entries: HashMap::new(), counts: Default::default(), profile: std::env::var_os("AOWW_NAVAL_STATS_PROFILE").is_some() }
    }
}

// World::clone is also used by save/fingerprint and staged atomic operations.
// No warm cache, counters, Arc/Weak ownership or hidden gameplay state survives it.
impl Clone for NavalSearchStatsCache {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl NavalSearchStatsCache {
    pub fn prune(&mut self, ships: &HashMap<u64, CombatShip>) {
        self.entries.retain(|id, _| ships.contains_key(id));
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

pub struct SearchStatsBaseKey {
    /// Retain the immutable resolved fit. A new catalog or recipe gets a
    /// different allocation, even when the old catalog address is reused.
    pub design: std::sync::Arc<ResolvedDesign>,
    pub class_hit: u32,
    pub role: ShipRole,
    pub equipment: Vec<u8>,
}

pub struct SearchStatsLayer {
    pub key: Vec<u8>,
    pub template: SearchStatsTemplate,
}

pub struct SearchStatsEntry {
    pub key: SearchStatsBaseKey,
    pub base: SearchStatsTemplate,
    pub country: Option<SearchStatsLayer>,
    pub final_layer: Option<SearchStatsLayer>,
}

#[derive(Clone)]
pub struct SearchStatsTemplate {
    pub stats: ShipStats,
    pub hit_profile_mult: f32,
    pub is_carrier: bool,
    pub weather_hit_chance_factor: f32,
    pub damage_factor: f32,
    pub defense_factor: f32,
    pub critical_score_chance_factor: f32,
    pub screening_efficiency_factor: f32,
    pub positioning_bonus: f32,
    pub naval_coordination: f32,
    pub torpedo_screen_penetration: f32,
    pub screening_floor: f32,
    pub torpedo_cooldown_factor: f32,
    pub torpedo_reveal_factor: f32,
    pub fleet_ratio_penalty: f32,
    pub potf_attack: f32,
    pub potf_defense: f32,
    pub night_attack: f32,
    pub attack_vs_capital: f32,
    pub battle_start_share: f32,
}

impl SearchStatsTemplate {
    pub fn capture(s: &CombatShip) -> Self {
        Self {
            stats: s.stats.clone(),
            hit_profile_mult: s.hit_profile_mult,
            is_carrier: s.is_carrier,
            weather_hit_chance_factor: s.weather_hit_chance_factor,
            damage_factor: s.damage_factor,
            defense_factor: s.defense_factor,
            critical_score_chance_factor: s.critical_score_chance_factor,
            screening_efficiency_factor: s.screening_efficiency_factor,
            positioning_bonus: s.positioning_bonus,
            naval_coordination: s.naval_coordination,
            torpedo_screen_penetration: s.torpedo_screen_penetration,
            screening_floor: s.screening_floor,
            torpedo_cooldown_factor: s.torpedo_cooldown_factor,
            torpedo_reveal_factor: s.torpedo_reveal_factor,
            fleet_ratio_penalty: s.fleet_ratio_penalty,
            potf_attack: s.potf_attack,
            potf_defense: s.potf_defense,
            night_attack: s.night_attack,
            attack_vs_capital: s.attack_vs_capital,
            battle_start_share: s.battle_start_share,
        }
    }

    pub fn assemble(&self, s: &ShipInstance) -> CombatShip {
        CombatShip {
            id: s.id,
            owner: s.owner,
            role: s.role,
            hp: s.hp,
            stats: self.stats.clone(),
            hit_profile_mult: self.hit_profile_mult,
            is_carrier: self.is_carrier,
            weather_hit_chance_factor: self.weather_hit_chance_factor,
            damage_factor: self.damage_factor,
            defense_factor: self.defense_factor,
            carrier_planes: 0,
            critical_score_chance_factor: self.critical_score_chance_factor,
            screening_efficiency_factor: self.screening_efficiency_factor,
            positioning_bonus: self.positioning_bonus,
            naval_coordination: self.naval_coordination,
            torpedo_screen_penetration: self.torpedo_screen_penetration,
            screening_floor: self.screening_floor,
            torpedo_cooldown_factor: self.torpedo_cooldown_factor,
            torpedo_reveal_factor: self.torpedo_reveal_factor,
            fleet_ratio_penalty: self.fleet_ratio_penalty,
            experience: s.experience,
            potf_attack: self.potf_attack,
            potf_defense: self.potf_defense,
            night_attack: self.night_attack,
            attack_vs_capital: self.attack_vs_capital,
            battle_start_share: self.battle_start_share,
        }
    }
}

#[derive(Default)]
pub struct SearchStatsKey(pub Vec<u8>);

impl SearchStatsKey {
    pub fn n(&mut self, x: u64) {
        self.0.extend_from_slice(&x.to_le_bytes());
    }

    pub fn f(&mut self, x: f32) {
        self.n(x.to_bits() as u64);
    }

    pub fn s(&mut self, s: &str) {
        self.n(s.len() as u64);
        self.0.extend_from_slice(s.as_bytes());
    }

    pub fn opt_f(&mut self, x: Option<f32>) {
        self.n(x.is_some() as u64);
        if let Some(x) = x {
            self.f(x);
        }
    }

    pub fn final_tail(ratio: Option<u16>, penalties: [f32; 3], zone: u16, weather: Option<NavalWeatherModifiers>) -> Vec<u8> {
        let mut k = Self::default();
        k.n(ratio.is_some() as u64);
        if let Some(r) = ratio {
            k.n(r as u64);
        }
        for x in penalties {
            k.f(x);
        }
        k.n(zone as u64);
        k.n(weather.is_some() as u64);
        if let Some(w) = weather {
            for x in [w.hit_chance, w.speed, w.detection] {
                k.f(x);
            }
        }
        k.0
    }
}
