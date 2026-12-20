//! Per-ship naval combat: a pure, explainable engagement resolution over ship
//! snapshots (see docs/navy.md#ship-ledger).
//!
//! Both sides are snapshotted first, all fire is computed from the snapshots,
//! and the HP losses, sinkings and their sources are applied together at the
//! end ??a ship that dies this engagement still fires with its full
//! pre-battle state, and no ship is ever deleted proportionally. The whole
//! function is deterministic: inputs are sorted internally by ship id, all
//! randomness comes from one seeded splitmix stream, and the same seed and
//! ships give the same report regardless of input order.
//!
//! Known simplifications, by design (each is a named parameter or an explicit
//! branch here, not a hidden guess):
//! - The hit-chance formula is an approximation. `00_defines.lua` supplies the
//!   hit profiles (`GUN_HIT_PROFILES`), the base and minimum chances
//!   (`COMBAT_BASE_HIT_CHANCE`, `COMBAT_MIN_HIT_CHANCE`) and the evasion
//!   factors (`COMBAT_EVASION_TO_HIT_CHANCE*`), but not their composition, so
//!   the composition lives in [`BattleRules`] as injectable parameters.
//! - The live adapter persists hourly reveal/hide, firing reveal, battle phases
//!   and weapon cooldowns. Legacy pure functions retain their one-batch API.
//! - Organisation damage, carrier strikes, mines, weather and escape remain
//!   incomplete. Daily World integration currently batches the actual hours;
//!   it does not yet interleave those hours with all land and air operations.

use crate::naval_ship_catalog::{ShipCatalog, ShipRole, ShipStats};
use crate::naval_ship_runtime::ShipId;
use aoww_data::defines::PositioningEffects;
use aoww_types::cast::f64_to_u64;
use std::collections::{BTreeMap, BTreeSet, HashSet};

/// The combat-relevant snapshot of one ship. Built from a
/// [`crate::naval_ship_runtime::ShipInstance`] and the catalog; nothing in
/// combat mutates it.
#[derive(Debug, Clone)]
pub struct CombatShip {
    pub id: ShipId,
    pub owner: u16,
    pub role: ShipRole,
    pub stats: ShipStats,
    pub hp: f32,
    /// The class's `hit_profile_mult` (`common/units/*.txt`), 1.0 when unset.
    pub hit_profile_mult: f32,
    pub is_carrier: bool,
    /// Derived region weather coefficient, mitigated by the ship's equipment.
    pub weather_hit_chance_factor: f32,
    /// Native naval damage/defense modifiers, composed by the live adapter.
    /// These are transient coefficients; they never alter the saved hull stats.
    pub damage_factor: f32,
    pub defense_factor: f32,
    /// Aircraft on its deck ready to fly (not airborne, not rearming); zero
    /// for non-carriers. Filled by the live adapter (docs/navy.md#carrier-positioning).
    pub carrier_planes: u32,
    pub critical_score_chance_factor: f32,
    pub screening_efficiency_factor: f32,
    pub positioning_bonus: f32,
    pub naval_coordination: f32,
    /// Share of the enemy screening these ships' torpedoes get through (`naval_torpedo_screen_penetration_factor`).
    pub torpedo_screen_penetration: f32,
    /// Screening this side has without a single screen ship (`screening_without_screens`).
    pub screening_floor: f32,
    /// Torpedo fire rate bonus and submarine reveal chance bonus when firing torpedoes.
    pub torpedo_cooldown_factor: f32,
    pub torpedo_reveal_factor: f32,
    /// What the enemy loses in attack for each ship it has more than this side.
    pub fleet_ratio_penalty: f32,
    /// Experience of the ship (0??): the most experienced capital ship of an owner is its pride of the fleet.
    pub experience: f32,
    /// Attack and defence the owner's ships get while their pride of the fleet fights with them.
    pub potf_attack: f32,
    pub potf_defense: f32,
    /// `naval_night_attack` of the owner: offsets the night hit chance penalty.
    pub night_attack: f32,
    /// `navy_capital_ship_attack_factor_against` of the owner: more (or less) damage against capital ships.
    pub attack_vs_capital: f32,
    /// Share of its side that joins the first hour of a battle, `1 + ships_at_battle_start` of the owner.
    pub battle_start_share: f32,
}

impl CombatShip {
    /// Resolves a runtime ship's design through the catalog. `tag_of` maps the
    /// holder's engine country id to its tag (adapter; `None` refuses). The
    /// design source country comes from the ship's named variant when it has
    /// one, so foreign-built ships keep their own stats.
    pub fn from_instance(
        instance: &crate::naval_ship_runtime::ShipInstance,
        catalog: &ShipCatalog,
        tag_of: impl Fn(u16) -> Option<String>,
        dlc: &dyn crate::naval_ship_catalog::DlcEligibility,
    ) -> Result<CombatShip, String> {
        let (design_owner, version) = match &instance.variant {
            Some((owner, name)) => (owner.clone(), Some(name.clone())),
            None => (tag_of(instance.owner).ok_or_else(|| format!("{}: no tag for holder country {}", instance.id, instance.owner))?, None),
        };
        let design = catalog
            .resolve(&design_owner, &instance.hull, version.as_deref(), dlc)
            .map_err(|issues| format!("{}: {}", instance.id, issues.iter().map(|i| i.to_string()).collect::<Vec<_>>().join("; ")))?;
        Ok(Self::from_design(instance, catalog, design))
    }

    pub fn from_design(
        instance: &crate::naval_ship_runtime::ShipInstance,
        catalog: &ShipCatalog,
        design: crate::naval_ship_catalog::ResolvedDesign,
    ) -> CombatShip {
        Self::from_stats(instance, catalog, design.stats, design.ship_kind.as_deref())
    }

    /// Copy just the mutable stats from a batch's shared design.
    pub fn from_shared_design(
        instance: &crate::naval_ship_runtime::ShipInstance,
        catalog: &ShipCatalog,
        design: &crate::naval_ship_catalog::ResolvedDesign,
    ) -> CombatShip {
        Self::from_stats(instance, catalog, design.stats.clone(), design.ship_kind.as_deref())
    }

    fn from_stats(
        instance: &crate::naval_ship_runtime::ShipInstance,
        catalog: &ShipCatalog,
        stats: crate::naval_ship_catalog::ShipStats,
        kind: Option<&str>,
    ) -> CombatShip {
        let hit_profile_mult = catalog.classes.get(&instance.class).map_or(1.0, |c| c.hit_profile_mult);
        let is_carrier = instance.role != ShipRole::Submarine && kind == Some("carrier");
        CombatShip {
            id: instance.id,
            owner: instance.owner,
            role: instance.role,
            stats,
            hp: instance.hp,
            hit_profile_mult,
            is_carrier,
            weather_hit_chance_factor: 0.0,
            damage_factor: 0.0,
            defense_factor: 0.0,
            carrier_planes: 0,
            critical_score_chance_factor: 0.0,
            screening_efficiency_factor: 0.0,
            positioning_bonus: 0.0,
            naval_coordination: 0.0,
            torpedo_screen_penetration: 0.0,
            screening_floor: 0.0,
            torpedo_cooldown_factor: 0.0,
            torpedo_reveal_factor: 0.0,
            fleet_ratio_penalty: 0.0,
            experience: instance.experience,
            potf_attack: 0.0,
            potf_defense: 0.0,
            night_attack: 0.0,
            attack_vs_capital: 0.0,
            battle_start_share: 1.0,
        }
    }
}

/// Engine rule: at night every ship's hit chance is multiplied by `1 - NAVAL_NIGHT_PENALTY`, and the
/// `naval_night_attack` of its country is added back to that multiplier (never above `NAVAL_NIGHT_MAX`).
pub const NAVAL_NIGHT_PENALTY: f32 = 0.25;
pub const NAVAL_NIGHT_MAX: f32 = 2.0;

/// The named combat-rule parameters. Every value carries its source; values
/// the data files do not determine are marked *approximation* and exist so
/// the integration can tune them without touching the code.
#[derive(Debug, Clone, Copy)]
pub struct BattleRules {
    /// Whether it is night in the battle zone this hour (set by the caller each hour).
    pub night: bool,
    /// `COMBAT_BASE_HIT_CHANCE = 0.1` (`00_defines.lua`).
    pub base_hit_chance: f32,
    /// `COMBAT_MIN_HIT_CHANCE = 0.005` (`00_defines.lua`).
    pub min_hit_chance: f32,
    /// Ceiling for the composed chance. *Approximation* (no define).
    pub max_hit_chance: f32,
    /// `HIT_PROFILE_MULT = 100.0` (`00_defines.lua`).
    pub profile_mult: f32,
    /// `HIT_PROFILE_SPEED_FACTOR = 0.5`, `HIT_PROFILE_SPEED_BASE = 20`
    /// (`00_defines.lua`): the speed term of a target's hit profile.
    pub profile_speed_factor: f32,
    pub profile_speed_base: f32,
    /// Calibration of the profile?hance mapping. *Approximation* (the game's
    /// own composition is not in the data files).
    pub profile_chance_scale: f32,
    /// `GUN_HIT_PROFILES = { 70.0 big guns, 100.0 torpedoes, 45.0 small guns }`
    /// (`00_defines.lua`).
    pub gun_profile_big: f32,
    pub gun_profile_torpedo: f32,
    pub gun_profile_small: f32,
    /// Screens per capital ship for full torpedo screening. Live games read
    /// `SCREEN_RATIO_FOR_FULL_SCREENING_FOR_CAPITALS` (3 in current native data);
    /// legacy pure default callers retain the historical four-screen fixture.
    pub screens_per_capital: f32,
    /// Heavy guns against screens when the enemy has no capitals. *Approximation*
    /// (wiki-sourced, not a define).
    pub heavy_vs_screen_penalty: f32,
    /// Light guns against capitals. 1.0 = no extra penalty beyond the profile
    /// mechanics. *Approximation*.
    pub light_vs_capital_penalty: f32,
    /// `COMBAT_EVASION_TO_HIT_CHANCE = 0.007` and
    /// `COMBAT_EVASION_TO_HIT_CHANCE_TORPEDO_MULT = 10.0` (`00_defines.lua`),
    /// applied to the target's `evasion` stat (0 on most vanilla hulls).
    pub evasion_to_hit: f32,
    pub evasion_torpedo_mult: f32,
    /// Damage share of a gun hit that does not pierce the target's armor.
    /// *Approximation*.
    pub unpierced_damage_share: f32,
    /// HP per attack point per hit. *Approximation*: public NNavy has
    /// COMBAT_DAMAGE_TO_STR_FACTOR=.6, but this legacy composition/default
    /// does not yet consume that factor, randomness and critical mechanics.
    pub damage_scale: f32,
    /// Shots per attack point per firing cycle (legacy pure calls are one batch).
    /// *Approximation*.
    pub shots_per_attack_point: f32,
    /// `DEPTH_CHARGES_HIT_CHANCE_MULT = 1.1`, `DEPTH_CHARGES_DAMAGE_MULT = 0.7`
    /// (`00_defines.lua`), applied to the small-gun profile path against
    /// detected submarines.
    pub depth_charge_hit_mult: f32,
    pub depth_charge_damage_mult: f32,
    /// `COMBAT_DAMAGE_RANDOMNESS`: a hit deals between (1 ??this) and all of its damage.
    pub damage_randomness: f32,
    /// `COMBAT_BASE_CRITICAL_CHANCE` / `COMBAT_CRITICAL_DAMAGE_MULT` for guns (the multiplier falls
    /// to 1 at full target reliability, the wiki's "1x at 100% to 5x at 0%"), and
    /// `COMBAT_TORPEDO_CRITICAL_CHANCE` / `_DAMAGE_MULT` for torpedoes.
    pub crit_chance: f32,
    pub crit_mult: f32,
    pub torpedo_crit_chance: f32,
    pub torpedo_crit_mult: f32,
    /// `NAVY_PIERCING_THRESHOLDS`: piercing 繩 armor at least this deals the damage (and critical
    /// chance factor) at the same index.
    pub piercing_thresholds: [f32; 6],
    pub piercing_damage: [f32; 6],
    pub piercing_critical: [f32; 6],
}

impl Default for BattleRules {
    fn default() -> Self {
        BattleRules {
            base_hit_chance: 0.1,
            min_hit_chance: 0.005,
            max_hit_chance: 0.95,
            profile_mult: 100.0,
            profile_speed_factor: 0.5,
            profile_speed_base: 20.0,
            profile_chance_scale: 1000.0,
            gun_profile_big: 70.0,
            gun_profile_torpedo: 100.0,
            gun_profile_small: 45.0,
            screens_per_capital: 4.0,
            heavy_vs_screen_penalty: 0.25,
            light_vs_capital_penalty: 1.0,
            evasion_to_hit: 0.007,
            evasion_torpedo_mult: 10.0,
            unpierced_damage_share: 0.25,
            damage_scale: 1.0,
            shots_per_attack_point: 1.0,
            depth_charge_hit_mult: 1.1,
            depth_charge_damage_mult: 0.7,
            damage_randomness: 0.0,
            crit_chance: 0.0,
            crit_mult: 1.0,
            torpedo_crit_chance: 0.0,
            torpedo_crit_mult: 1.0,
            piercing_thresholds: [0.0; 6],
            piercing_damage: [1.0; 6],
            piercing_critical: [1.0; 6],
            night: false,
        }
    }
}

impl BattleRules {
    /// The game's rules from `NNavy`, as the wiki's naval battle article composes them: hit chance
    /// = max(base ? min((ship hit profile 繩 weapon hit profile)簡, 1), minimum); damage ? (1 ??
    /// randomness ??1) ? the piercing table ? `COMBAT_DAMAGE_TO_STR_FACTOR`; criticals.
    pub fn from_defines(d: &aoww_data::defines::Defines) -> BattleRules {
        BattleRules {
            base_hit_chance: d.naval_base_hit,
            min_hit_chance: d.naval_min_hit,
            max_hit_chance: 1.0,
            heavy_vs_screen_penalty: 1.0,
            screens_per_capital: d.naval_condition.screens_per_capital,
            damage_scale: d.naval_damage_to_str,
            damage_randomness: d.naval_damage_randomness.clamp(0.0, 1.0),
            crit_chance: d.naval_crit_chance,
            crit_mult: d.naval_crit_mult.max(1.0),
            torpedo_crit_chance: d.naval_torpedo_crit_chance,
            torpedo_crit_mult: d.naval_torpedo_crit_mult.max(1.0),
            piercing_thresholds: d.naval_piercing_thresholds,
            piercing_damage: d.naval_piercing_damage,
            piercing_critical: d.naval_piercing_critical,
            night: false,
            ..Default::default()
        }
    }

    /// Index into the piercing tables for `piercing` against `armor` (no armor: the first).
    fn piercing_index(&self, piercing: f32, armor: f32) -> usize {
        if armor <= 0.0 || piercing.is_infinite() {
            return 0;
        }
        let ratio = piercing / armor;
        self.piercing_thresholds.iter().position(|&t| ratio >= t).unwrap_or(self.piercing_thresholds.len() - 1)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum WeaponKind {
    HeavyGun,
    LightGun,
    Torpedo,
    DepthCharge,
    /// Aviation-phase report source. Never fired by the naval gun producer.
    CarrierAirStrike,
}

impl std::fmt::Display for WeaponKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = match self {
            WeaponKind::HeavyGun => "heavy gun",
            WeaponKind::LightGun => "light gun",
            WeaponKind::Torpedo => "torpedo",
            WeaponKind::DepthCharge => "depth charge",
            WeaponKind::CarrierAirStrike => "carrier air strike",
        };
        f.write_str(s)
    }
}

/// Where and when the engagement happens; both enter the RNG seed.
#[derive(Debug, Clone, Copy)]
pub struct BattleContext {
    pub zone: u16,
    /// The first hour of the engagement: only part of each side may fight (`ships_at_battle_start`).
    pub first_hour: bool,
    pub day: u32,
    /// Caller-chosen seed (e.g. the engine's RNG stream). Same context and
    /// ships ??same report.
    pub seed: u64,
}

/// One aggregated fire entry: everything `attacker` landed on `target` with
/// `weapon` this engagement.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hit {
    pub attacker: ShipId,
    pub target: ShipId,
    pub weapon: WeaponKind,
    pub hits: u32,
    pub damage: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShipOutcome {
    pub id: ShipId,
    pub owner: u16,
    pub hp_before: f32,
    pub damage_taken: f32,
    pub hp_after: f32,
    pub sunk: bool,
    /// The ship that dealt the most damage to this one when it sank (ties
    /// broken by weapon rank, then attacker id).
    pub killed_by: Option<(ShipId, WeaponKind)>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SideOutcome {
    pub ships: Vec<ShipOutcome>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SunkRecord {
    pub ship: ShipId,
    pub owner: u16,
    pub side: usize,
    pub by: Option<ShipId>,
    pub weapon: Option<WeaponKind>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BattleReport {
    pub zone: u16,
    pub day: u32,
    /// Absolute simulation hour for an integrated hourly battle, None for legacy pure callers.
    pub hour: Option<u32>,
    /// Torpedo screening efficiency per side, 0?? (explainability output).
    pub screening: [f32; 2],
    pub hits: Vec<Hit>,
    pub sides: [SideOutcome; 2],
    pub sunk: Vec<SunkRecord>,
}

/// The battle's draws: one shared stream per purpose, keyed by the battle's
/// seed, zone and day and by what the draw is about.
struct Rng(aoww_types::rng::StreamRng);

impl Rng {
    fn new(stream: aoww_types::rng::Stream, ctx: &BattleContext, key: u64) -> Rng {
        Rng(aoww_types::rng::StreamRng::new(stream, &[ctx.seed, u64::from(ctx.zone), u64::from(ctx.day), key]))
    }
    /// Uniform in [0, 1).
    fn unit(&mut self) -> f32 {
        self.0.unit_f32()
    }
    fn below(&mut self, n: usize) -> usize {
        self.0.index(n)
    }
}

fn weapon_profile(weapon: WeaponKind, rules: &BattleRules) -> f32 {
    match weapon {
        WeaponKind::HeavyGun => rules.gun_profile_big,
        WeaponKind::Torpedo => rules.gun_profile_torpedo,
        WeaponKind::LightGun | WeaponKind::DepthCharge => rules.gun_profile_small,
        WeaponKind::CarrierAirStrike => 0.0,
    }
}

/// Torpedo screening efficiency of one side: screens / (capitals ? screens per
/// capital), clamped to 0??. A side without capitals needs no screening.
fn screening_efficiency(side: &[CombatShip], rules: &BattleRules) -> f32 {
    let capitals = side.iter().filter(|s| s.role == ShipRole::Capital).count() as f32;
    let screens = side.iter().filter(|s| s.role == ShipRole::Screen).count() as f32;
    if capitals <= 0.0 {
        return 1.0;
    }
    let floor = if side.is_empty() { 0.0 } else { side.iter().map(|s| s.screening_floor).sum::<f32>() / side.len() as f32 };
    let base = (screens / (capitals * rules.screens_per_capital.max(f32::EPSILON))).max(floor.max(0.0));
    let bonus = if side.is_empty() { 0.0 } else { side.iter().map(|s| s.screening_efficiency_factor).sum::<f32>() / side.len() as f32 };
    (base * (1.0 + bonus).max(0.0)).clamp(0.0, 1.0)
}

/// Engine rule: a side with more ships than the other loses attack (`damage_factor`) by the mean
/// `naval_enemy_fleet_size_ratio_penalty_factor` of the smaller side times the surplus (ships ratio ??1),
/// at most 90%.
fn apply_fleet_ratio_penalty(sides: &mut [Vec<CombatShip>; 2]) {
    let [side_a, side_b] = sides;
    let (a, b) = (side_a.len() as f32, side_b.len() as f32);
    if a <= 0.0 || b <= 0.0 || a == b {
        return;
    }
    let (larger, smaller) = if a > b { (side_a, side_b) } else { (side_b, side_a) };
    let factor = smaller.iter().map(|s| s.fleet_ratio_penalty).sum::<f32>() / smaller.len() as f32;
    if factor == 0.0 {
        return;
    }
    let ratio = larger.len() as f32 / smaller.len() as f32;
    let cut = (factor * (ratio - 1.0)).clamp(0.0, 0.9);
    for s in larger.iter_mut() {
        s.damage_factor = (1.0 + s.damage_factor) * (1.0 - cut) - 1.0;
    }
}

/// Engine rule: on each side the most experienced capital ship of an owner (ties to the lower id) is that
/// owner's pride of the fleet. While it is in the battle, all of the owner's ships on the side get its
/// `naval_has_potf_in_combat_attack` as damage and `naval_has_potf_in_combat_defense` as defence.
pub fn apply_pride_of_the_fleet(sides: &mut [Vec<CombatShip>; 2]) {
    for side in sides.iter_mut() {
        let mut owners: Vec<u16> = side.iter().map(|s| s.owner).collect();
        owners.sort_unstable();
        owners.dedup();
        for owner in owners {
            let pride = side
                .iter()
                .filter(|s| s.owner == owner && s.role == ShipRole::Capital && s.hp > 0.0)
                .max_by(|a, b| a.experience.total_cmp(&b.experience).then_with(|| b.id.cmp(&a.id)))
                .map(|s| (s.potf_attack, s.potf_defense));
            let Some((attack, defense)) = pride else { continue };
            if attack == 0.0 && defense == 0.0 {
                continue;
            }
            for s in side.iter_mut().filter(|s| s.owner == owner) {
                s.damage_factor = (1.0 + s.damage_factor) * (1.0 + attack).max(0.0) - 1.0;
                s.defense_factor = (1.0 + s.defense_factor) * (1.0 + defense).max(0.0) - 1.0;
            }
        }
    }
}

/// A plain ship for tests of other modules.
pub fn test_ship(id: u64, owner: u16, role: ShipRole) -> CombatShip {
    CombatShip {
        id: ShipId(id),
        owner,
        role,
        stats: ShipStats::default(),
        hp: 100.0,
        hit_profile_mult: 1.0,
        is_carrier: false,
        weather_hit_chance_factor: 0.0,
        damage_factor: 0.0,
        defense_factor: 0.0,
        carrier_planes: 0,
        critical_score_chance_factor: 0.0,
        screening_efficiency_factor: 0.0,
        positioning_bonus: 0.0,
        naval_coordination: 0.0,
        torpedo_screen_penetration: 0.0,
        screening_floor: 0.0,
        torpedo_cooldown_factor: 0.0,
        torpedo_reveal_factor: 0.0,
        fleet_ratio_penalty: 0.0,
        experience: 0.0,
        potf_attack: 0.0,
        potf_defense: 0.0,
        night_attack: 0.0,
        attack_vs_capital: 0.0,
        battle_start_share: 1.0,
    }
}

/// The share of the enemy screening that the torpedoes of `side` get through: the mean
/// `naval_torpedo_screen_penetration_factor` of its ships, within 0??.
fn torpedo_penetration(side: &[CombatShip]) -> f32 {
    if side.is_empty() {
        return 0.0;
    }
    (side.iter().map(|s| s.torpedo_screen_penetration).sum::<f32>() / side.len() as f32).clamp(0.0, 1.0)
}

/// Precomputed per-side target pools over one enemy side: `(index, torpedo
/// weight)` for torpedoes and ship indices for other weapons. Pools are
/// role-filtered and explainable: heavy guns hunt capitals, light guns hunt
/// screens, torpedoes get through screening only as far as it fails, depth
/// charges hunt detected submarines. When the preferred class is absent the
/// weapon fires at its fallback class instead (the chance penalty for that
/// lives in `hit_chance`).
struct SideTargetPools {
    heavy: Vec<usize>,
    light: Vec<usize>,
    torpedo: Vec<(usize, f32)>,
    torpedo_total: f32,
    depth_charge: Vec<usize>,
}

impl SideTargetPools {
    fn new(enemy: &[CombatShip], enemy_screening: f32, detected: &BTreeSet<ShipId>) -> Self {
        let mut capitals = Vec::new();
        let mut screens = Vec::new();
        let mut depth_charge = Vec::new();
        let det_set: Option<HashSet<ShipId>> = if detected.is_empty() { None } else { Some(detected.iter().copied().collect()) };
        for (i, s) in enemy.iter().enumerate() {
            match s.role {
                ShipRole::Capital => capitals.push(i),
                ShipRole::Screen => screens.push(i),
                ShipRole::Submarine => {
                    if det_set.as_ref().is_some_and(|set| set.contains(&s.id)) {
                        depth_charge.push(i);
                    }
                }
                ShipRole::Other => {}
            }
        }
        let mut torpedo = Vec::with_capacity(screens.len() + capitals.len());
        for &i in &screens {
            torpedo.push((i, 1.0f32));
        }
        let capital_weight = 1.0 - enemy_screening;
        if capital_weight > f32::EPSILON {
            for &i in &capitals {
                torpedo.push((i, capital_weight));
            }
        }
        let torpedo_total = torpedo.iter().map(|(_, w)| *w).sum();
        let (heavy, light) = if capitals.is_empty() {
            (screens.clone(), screens)
        } else if screens.is_empty() {
            (capitals.clone(), capitals)
        } else {
            (capitals, screens)
        };
        Self { heavy, light, torpedo, torpedo_total, depth_charge }
    }
}

/// Uniform pick over a pool; for torpedo pools the second tuple element is the
/// weight (capitals get `1 - screening`), with `total` precomputed per pool.
fn weighted_pick(pool: &[(usize, f32)], total: f32, rng: &mut Rng) -> usize {
    if total <= f32::EPSILON {
        // Callers pass a non-empty pool.
        return pool.get(rng.below(pool.len())).map_or(0, |p| p.0);
    }
    let mut roll = rng.unit() * total;
    for &(i, w) in pool {
        roll -= w;
        if roll <= 0.0 {
            return i;
        }
    }
    pool.last().map_or(0, |&(i, _)| i)
}

/// The composed hit chance, one explainable product of named parameters:
/// base ? weapon profile share ? visibility factor ??evasion, times the
/// weapon-vs-class penalty, clamped to the define's floor and the parameter
/// ceiling.
fn hit_chance(weapon: WeaponKind, attacker: &CombatShip, target: &CombatShip, rules: &BattleRules) -> f32 {
    // The wiki: base ? min((ship hit profile 繩 weapon hit profile)簡, 1), the ship's profile being
    // 100 ? visibility 繩 (0.5 ? speed + 20).
    let profile = weapon_profile(weapon, rules);
    let ship = target.stats.surface_visibility.max(0.0) * rules.profile_mult * target.hit_profile_mult.max(0.0)
        / (rules.profile_speed_factor * target.stats.naval_speed.max(0.0) + rules.profile_speed_base).max(f32::EPSILON);
    let mut chance = rules.base_hit_chance * if profile > 0.0 { (ship / profile).powi(2).min(1.0) } else { 1.0 };
    let evasion =
        target.stats.evasion.max(0.0) * rules.evasion_to_hit * if weapon == WeaponKind::Torpedo { rules.evasion_torpedo_mult } else { 1.0 };
    chance -= evasion;
    // Weapon-vs-class penalties: heavy guns at screens and light guns at
    // capitals are fallback fire (their pool said so by construction), and
    // depth charges multiply the small-gun chance per the defines.
    let penalty = match (weapon, target.role) {
        (WeaponKind::HeavyGun, ShipRole::Screen) => rules.heavy_vs_screen_penalty,
        (WeaponKind::LightGun, ShipRole::Capital) => rules.light_vs_capital_penalty,
        (WeaponKind::DepthCharge, ShipRole::Submarine) => rules.depth_charge_hit_mult,
        _ => 1.0,
    };
    chance *= penalty;
    let modifier = match weapon {
        WeaponKind::LightGun => attacker.stats.naval_light_gun_hit_chance_factor,
        WeaponKind::HeavyGun => attacker.stats.naval_heavy_gun_hit_chance_factor,
        WeaponKind::Torpedo => attacker.stats.naval_torpedo_hit_chance_factor,
        WeaponKind::DepthCharge | WeaponKind::CarrierAirStrike => 0.0,
    };
    chance *=
        (1.0 + modifier).max(0.0) * (1.0 + attacker.weather_hit_chance_factor).max(0.0) * (1.0 + attacker.naval_coordination).max(0.0);
    if rules.night {
        chance *= (1.0 - NAVAL_NIGHT_PENALTY + attacker.night_attack).clamp(0.0, NAVAL_NIGHT_MAX);
    }
    chance.clamp(rules.min_hit_chance, rules.max_hit_chance)
}

/// Tie-break rank for the weapon that dealt the killing hit (heavier first).
fn weapon_rank(w: WeaponKind) -> u8 {
    match w {
        WeaponKind::HeavyGun => 0,
        WeaponKind::Torpedo => 1,
        WeaponKind::LightGun => 2,
        WeaponKind::DepthCharge => 3,
        WeaponKind::CarrierAirStrike => 4,
    }
}

/// Engine rule (docs/navy.md#naval-engagement): a side's Lanchester strength
/// against `enemy`, firepower ? durability over living ships. Gun efficiency
/// blends the light/heavy aggression defines by the enemy's capital HP share;
/// armor efficiency is armor 繩 the enemy's HP-weighted best piercing, capped.
#[cfg(test)]
pub fn engagement_strength(own: &[CombatShip], enemy: &[CombatShip], a: &aoww_data::defines::NavalAggression) -> f32 {
    let (mut enemy_hp, mut heavy_hp, mut piercing) = (0.0f32, 0.0f32, 0.0f32);
    for s in enemy.iter().filter(|s| s.hp > 0.0) {
        enemy_hp += s.hp;
        if s.role == ShipRole::Capital || s.is_carrier {
            heavy_hp += s.hp;
        }
        piercing += s.hp * s.stats.lg_armor_piercing.max(s.stats.hg_armor_piercing);
    }
    let heavy = if enemy_hp > 0.0 { heavy_hp / enemy_hp } else { 0.0 };
    let blend = |light: f32, heavy_eff: f32| light * (1.0 - heavy) + heavy_eff * heavy;
    let (e_lg, e_hg, e_torp) = (
        blend(a.light_on_light, a.light_on_heavy),
        blend(a.heavy_on_light, a.heavy_on_heavy),
        blend(a.torpedo_on_light, a.torpedo_on_heavy),
    );
    let piercing = if enemy_hp > 0.0 { piercing / enemy_hp } else { 0.0 };
    let (mut fire, mut durability) = (0.0f32, 0.0f32);
    for s in own.iter().filter(|s| s.hp > 0.0) {
        fire += (s.stats.lg_attack * e_lg + s.stats.hg_attack * e_hg + s.stats.torpedo_attack * e_torp) * (1.0 + s.damage_factor).max(0.0);
        let armor =
            if piercing > 0.0 { (s.stats.armor_value / piercing * a.armor_mult).clamp(a.armor_min, a.armor_max) } else { a.armor_max };
        durability += s.hp * armor / (1.0 - s.defense_factor).max(0.1);
    }
    fire.max(0.0) * durability.max(0.0)
}

/// Splits a mixed force into coalitions: a ship joins the first side whose
/// members are all not at war with it. Allies end up together; enemies split.
/// Greedy and deterministic for a given input order.
pub fn group_into_sides(all: Vec<CombatShip>, at_war: impl Fn(u16, u16) -> bool) -> Vec<Vec<CombatShip>> {
    let mut sides: Vec<Vec<CombatShip>> = Vec::new();
    for ship in all {
        let mut joined = false;
        for side in &mut sides {
            if side.iter().all(|s| !at_war(ship.owner, s.owner)) {
                side.push(ship.clone());
                joined = true;
                break;
            }
        }
        if !joined {
            sides.push(vec![ship]);
        }
    }
    sides
}

/// Per-target ledger while firing.
#[derive(Default, Clone, Copy)]
struct LedgerEntry {
    total: f32,
    /// `(damage, weapon_rank, attacker_id, weapon)` of the single heaviest hit.
    best_killer: Option<(f32, u8, u64, WeaponKind)>,
}

impl LedgerEntry {
    fn record_hit(&mut self, attacker: ShipId, weapon: WeaponKind, dmg: f32) {
        self.total += dmg;
        let cand = (dmg, weapon_rank(weapon), attacker.0, weapon);
        let better = match self.best_killer {
            None => true,
            Some(b) => cand.0 > b.0 || (cand.0 == b.0 && (cand.1 < b.1 || (cand.1 == b.1 && cand.2 < b.2))),
        };
        if better {
            self.best_killer = Some(cand);
        }
    }
}

/// Resolves one engagement between two sides. Both sides are snapshotted
/// (copied) up front, fire is computed from the snapshots, and losses are
/// applied together: simultaneous damage, each ship sinks at most once, and no
/// ship loses more HP than it has. Ships already at 0 HP neither fire nor get
/// targeted; callers pass live ships from the runtime's active set.
pub fn resolve_naval_battle(
    ctx: &BattleContext,
    side_a: &[CombatShip],
    side_b: &[CombatShip],
    rules: &BattleRules,
    // Per side: whether that side's caller reports the *enemy* submarines as
    // detected this engagement (spotting is caller-side; depth charges need
    // it).
    subs_detected: [bool; 2],
) -> BattleReport {
    let detected =
        [side_b, side_a].map(|ships| ships.iter().filter(|s| s.role == ShipRole::Submarine).map(|s| s.id).collect::<BTreeSet<_>>());
    let empty = BTreeSet::new();
    resolve_naval_battle_with_detection(
        ctx,
        side_a,
        side_b,
        rules,
        [if subs_detected[0] { &detected[0] } else { &empty }, if subs_detected[1] { &detected[1] } else { &empty }],
    )
}

/// Daily approximation of NNavy's hourly passive reveal formula. Each target
/// gets its own stable draw; reordering ships or adding another target cannot
/// change that draw. Reveal/hide timers, firing reveal, weather and air spotting
/// remain outside this day-step model.
#[cfg(test)]
pub fn detect_submarines(
    ctx: &BattleContext,
    observers: &[CombatShip],
    targets: &[CombatShip],
    defines: &aoww_data::defines::Defines,
) -> BTreeSet<ShipId> {
    let mut active: Vec<_> = observers.iter().filter(|s| s.hp > 0.0).collect();
    active.sort_by_key(|s| s.id);
    let detection = active.iter().map(|s| s.stats.sub_detection.max(0.0) as f64).sum::<f64>() / active.len().max(1) as f64;
    let observers: Vec<u64> = active.iter().map(|s| s.id.0).collect();
    let observer_seed = aoww_types::rng::roll(aoww_types::rng::Stream::NavalSubDetection, &observers);
    targets
        .iter()
        .filter(|s| s.hp > 0.0 && s.role == ShipRole::Submarine)
        .filter(|s| {
            let stealth = (defines.submarine_base_stealth as f64 - s.stats.sub_visibility as f64).max(0.1);
            let hourly = (detection * defines.submarine_reveal_detection_mult as f64 / stealth).clamp(0.0, 1.0);
            let daily = 1.0 - (1.0 - hourly).powi(24);
            aoww_types::rng::chance(
                aoww_types::rng::Stream::NavalSubDetection,
                &[ctx.seed, u64::from(ctx.zone), u64::from(ctx.day), observer_seed, s.id.0],
                daily,
            )
        })
        .map(|s| s.id)
        .collect()
}

/// Per-target detection: depth charges can only hit the disclosed identities.
pub fn resolve_naval_battle_with_detection(
    ctx: &BattleContext,
    side_a: &[CombatShip],
    side_b: &[CombatShip],
    rules: &BattleRules,
    detected: [&BTreeSet<ShipId>; 2],
) -> BattleReport {
    resolve_naval_battle_with_shots(ctx, side_a, side_b, rules, detected, None, [PositioningEffects::FULL; 2])
}

fn resolve_naval_battle_with_shots(
    ctx: &BattleContext,
    side_a: &[CombatShip],
    side_b: &[CombatShip],
    rules: &BattleRules,
    detected: [&BTreeSet<ShipId>; 2],
    shot_schedule: Option<&BTreeMap<(ShipId, WeaponKind), u32>>,
    positioning: [PositioningEffects; 2],
) -> BattleReport {
    let mut a: Vec<CombatShip> = side_a.iter().filter(|s| s.hp > 0.0).cloned().collect();
    let mut b: Vec<CombatShip> = side_b.iter().filter(|s| s.hp > 0.0).cloned().collect();
    a.sort_by_key(|s| s.id);
    b.sort_by_key(|s| s.id);
    // In the first hour of the engagement only `battle_start_share` of the ships of each side join (the lowest
    // ids), at least one; the rest fight from the next hour on.
    if ctx.first_hour {
        for side in [&mut a, &mut b] {
            if side.is_empty() {
                continue;
            }
            let share = (side.iter().map(|s| s.battle_start_share).sum::<f32>() / side.len() as f32).clamp(0.0, 1.0);
            // `f32 as usize` through the exact f64 widening: truncate and saturate alike.
            let keep =
                usize::try_from(f64_to_u64(f64::from((share * side.len() as f32).ceil()))).unwrap_or(usize::MAX).clamp(1, side.len());
            side.truncate(keep);
        }
    }
    let mut sides = [a, b];
    apply_fleet_ratio_penalty(&mut sides);
    apply_pride_of_the_fleet(&mut sides);

    // The torpedoes of one side get through some of the screening of the other.
    let penetration = torpedo_penetration;
    let screening = [
        screening_efficiency(&sides[0], rules) * positioning[0].screening * (1.0 - penetration(&sides[1])),
        screening_efficiency(&sides[1], rules) * positioning[1].screening * (1.0 - penetration(&sides[0])),
    ];
    let mut rng = Rng::new(aoww_types::rng::Stream::NavalCombat, ctx, 0);

    // Every ship of both sides fires in one global ship-id order, so which
    // side was passed first cannot change the RNG stream or the report.
    let mut keyed: Vec<(ShipId, usize, usize)> = Vec::new();
    for (side, ships) in sides.iter().enumerate() {
        for (i, ship) in ships.iter().enumerate() {
            keyed.push((ship.id, side, i));
        }
    }
    keyed.sort_by_key(|&(id, side, _)| (id, side));
    let order: Vec<(usize, usize)> = keyed.into_iter().map(|(_, side, i)| (side, i)).collect();

    let pools = [SideTargetPools::new(&sides[1], screening[1], detected[0]), SideTargetPools::new(&sides[0], screening[0], detected[1])];
    let mut ledger: [Vec<LedgerEntry>; 2] = [vec![LedgerEntry::default(); sides[0].len()], vec![LedgerEntry::default(); sides[1].len()]];
    let mut hits: BTreeMap<(u64, u64, WeaponKind), (u32, f32)> = BTreeMap::new();

    for &(side, attacker_idx) in &order {
        let enemy = (side + 1) % 2;
        let (Some(attacker), Some(enemy_ships), Some(pool), Some(side_positioning)) =
            (sides.get(side).and_then(|s| s.get(attacker_idx)), sides.get(enemy), pools.get(side), positioning.get(side))
        else {
            continue;
        };
        // Weapons in a fixed order; the attack value decides the shot
        // count. Torpedoes and depth charges do not check armor piercing
        // (flagged infinite).
        let weapons = [
            (WeaponKind::HeavyGun, attacker.stats.hg_attack, attacker.stats.hg_armor_piercing),
            (WeaponKind::LightGun, attacker.stats.lg_attack, attacker.stats.lg_armor_piercing),
            (WeaponKind::Torpedo, attacker.stats.torpedo_attack, f32::INFINITY),
            (WeaponKind::DepthCharge, attacker.stats.sub_attack, f32::INFINITY),
        ];
        for (weapon, attack, piercing) in weapons {
            if attack <= 0.0 {
                continue;
            }
            // Anti-submarine warfare is partial: it needs detection the
            // caller asserts (no spotting model in this batch).
            let pool_empty = match weapon {
                WeaponKind::HeavyGun => pool.heavy.is_empty(),
                WeaponKind::LightGun => pool.light.is_empty(),
                WeaponKind::Torpedo => pool.torpedo.is_empty(),
                WeaponKind::DepthCharge => pool.depth_charge.is_empty(),
                WeaponKind::CarrierAirStrike => true,
            };
            if pool_empty {
                continue;
            }
            let shots = shot_schedule.map_or_else(
                || f64_to_u64(f64::from((attack.max(0.0) * rules.shots_per_attack_point).round())),
                |schedule| schedule.get(&(attacker.id, weapon)).copied().unwrap_or(0) as u64,
            );
            for _ in 0..shots {
                // Torpedoes weight capitals by how much screening lets
                // them through; everything else is uniform over its pool.
                let pick = match weapon {
                    WeaponKind::HeavyGun => pool.heavy.get(rng.below(pool.heavy.len())).copied(),
                    WeaponKind::LightGun => pool.light.get(rng.below(pool.light.len())).copied(),
                    WeaponKind::Torpedo => Some(weighted_pick(&pool.torpedo, pool.torpedo_total, &mut rng)),
                    WeaponKind::DepthCharge => pool.depth_charge.get(rng.below(pool.depth_charge.len())).copied(),
                    WeaponKind::CarrierAirStrike => unreachable!(),
                };
                // Pools hold indices of enemy ships.
                let Some((pick, target)) = pick.and_then(|pick| enemy_ships.get(pick).map(|target| (pick, target))) else {
                    continue;
                };
                let chance = hit_chance(weapon, attacker, target, rules);
                if rng.unit() >= chance {
                    continue;
                }
                let index = rules.piercing_index(piercing, target.stats.armor_value);
                // piercing_index is below the six piercing bands.
                let (Some(&pierce_factor), Some(&pierce_critical)) = (rules.piercing_damage.get(index), rules.piercing_critical.get(index))
                else {
                    continue;
                };
                let random = 1.0 - rules.damage_randomness * rng.unit();
                let crit_chance_factor =
                    (1.0 + attacker.critical_score_chance_factor).max(0.0) * (1.0 + target.stats.critical_receive_chance).max(0.0);
                let critical = if weapon == WeaponKind::Torpedo {
                    let chance = (rules.torpedo_crit_chance
                        * crit_chance_factor
                        * (1.0 - target.stats.naval_torpedo_enemy_critical_chance_factor).max(0.0))
                    .clamp(0.0, 1.0);
                    if rng.unit() < chance { rules.torpedo_crit_mult } else { 1.0 }
                } else if rng.unit() < (rules.crit_chance * crit_chance_factor * pierce_critical).clamp(0.0, 1.0) {
                    1.0 + (rules.crit_mult - 1.0) * (1.0 - target.stats.reliability.clamp(0.0, 1.0))
                } else {
                    1.0
                };
                let critical = if target.stats.naval_critical_effect_factor != 0.0 {
                    1.0 + (critical - 1.0) * (1.0 + target.stats.naval_critical_effect_factor).max(0.0)
                } else {
                    critical
                };
                let dmg = attack
                    * rules.damage_scale
                    * pierce_factor
                    * random
                    * critical
                    * side_positioning.damage
                    * (1.0 + attacker.damage_factor).max(0.0)
                    * if target.role == ShipRole::Capital { (1.0 + attacker.attack_vs_capital).max(0.0) } else { 1.0 }
                    * (1.0 - target.defense_factor).max(0.0)
                    * if weapon == WeaponKind::DepthCharge { rules.depth_charge_damage_mult } else { 1.0 }
                    * if weapon == WeaponKind::Torpedo { (1.0 - target.stats.naval_torpedo_damage_reduction_factor).max(0.0) } else { 1.0 };
                if let Some(entry) = ledger.get_mut(enemy).and_then(|entries| entries.get_mut(pick)) {
                    entry.record_hit(attacker.id, weapon, dmg);
                }
                let h = hits.entry((attacker.id.0, target.id.0, weapon)).or_insert((0, 0.0));
                h.0 += 1;
                h.1 += dmg;
            }
        }
    }

    // Apply the ledger to both sides at once; every ship keeps at least 0 HP,
    // and sinking happens exactly once, here.
    let mut side_out = [SideOutcome::default(), SideOutcome::default()];
    let mut sunk = Vec::new();
    for (side, ((ships, entries), out)) in sides.iter().zip(&ledger).zip(&mut side_out).enumerate() {
        for (ship, entry) in ships.iter().zip(entries) {
            let hp_before = ship.hp;
            let total = entry.total;
            let hp_after = (hp_before - total).max(0.0);
            let sunk_now = hp_after <= 0.0;
            let killed_by = if sunk_now { entry.best_killer.map(|(_, _, id, w)| (ShipId(id), w)) } else { None };
            out.ships.push(ShipOutcome {
                id: ship.id,
                owner: ship.owner,
                hp_before,
                damage_taken: hp_before - hp_after,
                hp_after,
                sunk: sunk_now,
                killed_by,
            });
            if sunk_now {
                sunk.push(SunkRecord {
                    ship: ship.id,
                    owner: ship.owner,
                    side,
                    by: killed_by.map(|(s, _)| s),
                    weapon: killed_by.map(|(_, w)| w),
                });
            }
        }
        out.ships.sort_by_key(|o| o.id);
    }
    sunk.sort_by_key(|s| (s.side, s.ship));

    let hits =
        hits.into_iter().map(|((a, t, w), (n, d))| Hit { attacker: ShipId(a), target: ShipId(t), weapon: w, hits: n, damage: d }).collect();

    BattleReport { zone: ctx.zone, day: ctx.day, hour: None, screening, hits, sides: side_out, sunk }
}

mod engagement;
pub use engagement::{NavalEngagement, ShipEngagementState};

#[cfg(test)]
mod tests;
