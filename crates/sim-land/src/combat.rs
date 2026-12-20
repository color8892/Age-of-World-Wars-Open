//! Land combat and division movement: the per-hour battle for one front
//! province (`battle_one`), the moves that follow it, and the helpers they share.

use crate::army_abilities::AbilityCombatModifiers;
use crate::division_template::experience_multiplier;
use crate::land_tactics::TacticEnvironment;
use aoww_data::defines::{Defines, ShoreBombardmentRules};
use aoww_data::map::MapData;
use aoww_data::modifiers::CountryMods;
use aoww_data::unit_medals::{UnitMedal, division_bonus};
use aoww_navy::naval_invasion::Landing;
use aoww_types::rng::{self, Stream};
use aoww_types::{CountryId, NONE, WeatherCondition};
use aoww_world::state::division_template::{DivProfile, TemplateCombat};
use aoww_world::state::paradrop::ParaDrop;
use aoww_world::state::peace::PeaceCombatCredit;
use aoww_world::types::{AirWing, Division, DivisionKind, NO_SLOT};
use aoww_world::wars::Wars;
use aoww_world::{FULL, NO_HOP, Static};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::atomic::{AtomicI32, AtomicU32};

use aoww_types::ai_rules::ATTACK as AI_RULES_ATTACK;

pub trait NavalShorePenalty: Sync {
    fn penalty(
        &self,
        map: &MapData,
        wars: &Wars,
        province: u32,
        victim: CountryId,
        opponents: &[u16],
        rules: &ShoreBombardmentRules,
    ) -> f32;
}

/// Whether land province `p` borders land held by an enemy of its controller.
pub fn is_front(st: &Static, wars: &Wars, controller: &[CountryId], p: usize) -> bool {
    let Some(&c) = controller.get(p) else {
        return false;
    };
    st.land.get(p).copied().unwrap_or(false)
        && c != NONE
        && st.map.neighbors(p).iter().any(|&q| {
            st.land.get(q as usize).copied().unwrap_or(false)
                && controller.get(q as usize).is_some_and(|&cq| wars.at_war(c.raw(), cq.raw()))
        })
}

#[derive(Clone, Debug)]
pub struct LandCombatIntelReceipt {
    pub province: u32,
    pub hour: u32,
    pub observer: u16,
    pub target: u16,
    pub observer_belligerent: u16,
    pub target_belligerent: u16,
    pub committed: u32,
    pub reserve: u32,
    pub planes: u32,
    pub recon: f64,
}

pub fn land_combat_intel_receipts(
    bt: &BattleView<'_>,
    province: usize,
    attackers: &[(usize, f32, f32)],
    defenders: &[(usize, f32, f32)],
    att: &Side,
    def: &Side,
    env: Option<&TacticEnvironment>,
    cas: Option<(u16, u32)>,
) -> Vec<LandCombatIntelReceipt> {
    let mut out = Vec::new();
    for (own, enemy, candidates) in [(att, def, defenders), (def, att, attackers)] {
        if own.front.is_empty() || enemy.front.is_empty() {
            continue;
        }
        let countries: BTreeSet<_> = own
            .front
            .iter()
            .filter_map(|x| {
                let d = bt.divisions.get(x.0)?;
                Some((d.owner, bt.belligerent(d)))
            })
            .collect();
        let front: BTreeSet<_> = enemy.front.iter().map(|x| x.0).collect();
        let mut counts = BTreeMap::<(u16, u16), (u32, u32)>::new();
        for &(index, _, _) in candidates {
            let Some(d) = bt.divisions.get(index) else {
                continue;
            };
            let country = (d.owner.raw(), bt.belligerent(d));
            let n = counts.entry(country).or_default();
            if front.contains(&index) {
                n.0 = n.0.saturating_add(1);
            } else {
                n.1 = n.1.saturating_add(1);
            }
        }
        for (observer, observer_belligerent) in countries {
            let recon = env.map_or(0.0, |env| {
                own.front
                    .iter()
                    .filter(|x| bt.divisions.get(x.0).is_some_and(|d| d.owner == observer))
                    .map(|x| env.reconnaissance_of(x.0) as f64)
                    .fold(0.0f64, f64::max)
            });
            for (&(target, target_belligerent), &(committed, reserve)) in &counts {
                if bt.extras.country_mods.get(observer.index()).is_none() || observer == target {
                    continue;
                }
                let planes = cas.filter(|&(owner, _)| owner == target).map_or(0, |(_, n)| n);
                out.push(LandCombatIntelReceipt {
                    province: aoww_types::cast::to_u32(province),
                    hour: bt.hour,
                    observer: observer.raw(),
                    target,
                    observer_belligerent,
                    target_belligerent,
                    committed,
                    reserve,
                    planes,
                    recon,
                });
            }
        }
    }
    out
}

/// Supply a division needs a day (hundredths of supply points): its
/// sub-units' `supply_consumption`.
pub fn supply_need(tc: &[Vec<Option<TemplateCombat>>], d: &Division) -> i32 {
    let need = tc.get(d.owner.index()).and_then(|t| t.get(d.template_id as usize)).copied().flatten().map_or(1.0, |c| c.profile.supply);
    aoww_types::cast::f32_to_i32((need * 100.0).round())
}

/// Province `supply_consumption_factor` applies to the demand of every land
/// division currently there, independently of its owner. The ordered list is
/// frozen before consumption; zero demand is allowed when the factor is -100%.
pub fn supply_need_with_province_modifier(tc: &[Vec<Option<TemplateCombat>>], d: &Division, modifiers: &[(u32, f32)]) -> i32 {
    let factor = modifiers.binary_search_by_key(&d.loc, |x| x.0).ok().and_then(|i| modifiers.get(i)).map_or(0.0, |m| m.1);
    let factor = if factor.is_finite() { (1.0 + factor as f64).max(0.0) } else { 1.0 };
    aoww_types::cast::f64_to_i32((f64::from(supply_need(tc, d).max(0)) * factor).round().clamp(0.0, f64::from(i32::MAX)))
}

/// Per-province strength, division counts, entrenchment, armor, and piercing. Sequential: a few thousand adds.
/// A division's (attack, defence) strength: from its template's combat numbers
/// when known, else from its kind's fixed weight.
#[inline]
pub fn div_power(tc: &[Vec<Option<TemplateCombat>>], named: &HashMap<u32, TemplateCombat>, d: &Division, df: &Defines) -> (i32, i32) {
    let stats = named.get(&d.id).or_else(|| tc.get(d.owner.index())?.get(d.template_id as usize)?.as_ref());
    power_from_stats(stats, d, df)
}

#[inline]
pub(crate) fn power_from_stats(stats: Option<&TemplateCombat>, d: &Division, df: &Defines) -> (i32, i32) {
    let (attack, defense) = match stats {
        Some(c) => (d.power(c.attack as i32), d.power(c.defense as i32)),
        None => {
            let p = d.combat_power();
            (p, p)
        }
    };
    let experience = experience_multiplier(d.exp, &df.unit_exp_levels, df.experience_combat_factor);
    (
        aoww_types::cast::f32_to_i32((attack as f32 * experience).round()),
        aoww_types::cast::f32_to_i32((defense as f32 * experience).round()),
    )
}

/// Per province: the divisions' summed attack and defence power, their
/// count, and the highest entrenchment.
#[allow(clippy::too_many_arguments)]
pub fn occupancy(
    divisions: &[Division],
    tc: &[Vec<Option<TemplateCombat>>],
    named: &HashMap<u32, TemplateCombat>,
    prov_str: &mut [i32],
    prov_def: &mut [i32],
    prov_divs: &mut [u32],
    prov_entrench: &mut [u8],
    df: &Defines,
) {
    occupancy_with_sea(divisions, tc, named, &[], prov_str, prov_def, prov_divs, prov_entrench, df);
}

#[allow(clippy::too_many_arguments)]
pub fn occupancy_with_sea(
    divisions: &[Division],
    tc: &[Vec<Option<TemplateCombat>>],
    named: &HashMap<u32, TemplateCombat>,
    at_sea: &[bool],
    prov_str: &mut [i32],
    prov_def: &mut [i32],
    prov_divs: &mut [u32],
    prov_entrench: &mut [u8],
    df: &Defines,
) {
    prov_str.fill(0);
    prov_def.fill(0);
    prov_divs.fill(0);
    prov_entrench.fill(0);
    for (i, d) in divisions.iter().enumerate() {
        if at_sea.get(i).copied().unwrap_or(false) {
            continue;
        }
        let p = d.loc as usize;
        let (att, def) = div_power(tc, named, d, df);
        if let Some(slot) = prov_str.get_mut(p) {
            *slot += att;
        }
        if let Some(slot) = prov_def.get_mut(p) {
            *slot += def;
        }
        if let Some(slot) = prov_divs.get_mut(p) {
            *slot += 1;
        }
        if let Some(slot) = prov_entrench.get_mut(p) {
            *slot = (*slot).max(d.entrenchment);
        }
    }
}

/// Read-only data combat needs about the world this hour.
pub struct View<'a> {
    pub st: &'a Static,
    pub wars: &'a Wars,
    pub controller: &'a [CountryId],
    /// Defending strength per province.
    pub prov_def: &'a [i32],
    pub soft_attack: &'a [f32],
    pub defense: &'a [f32],
    pub cas: &'a [i32],
    pub weather: &'a [WeatherCondition],
    pub land_forts: &'a [u8],
    pub coastal_forts: &'a [u8],
    pub prov_entrench: &'a [u8],
    pub zone_air_superiority: &'a [Option<(u16, u16)>],
    /// Daily assessed wings are immutable throughout the hourly team run.
    pub air_wings: &'a [AirWing],
}

pub use aoww_tactics::land_combat::{
    ATTACK_SPLIT_MAX, AbilityMarch, CombatOut, ControllerPenalty, LandAirSuperiorityModifiers, controller_penalty,
    land_air_superiority_penalty_scale, pick_front, pick_front_for_battle,
};
/// Combat width: the most strength a single province's stack can bring into a
/// battle, attacking or defending (8 full divisions). Piling more divisions into
/// one province does not make it stronger; covering more frontage does.
pub const FRONTAGE: i64 = 8 * FULL as i64;

/// Counting sort of the living divisions by province: `start[p]..start[p + 1]`
/// of `list` are the indices of the divisions in `p`, in index order.
pub fn index_divisions(divisions: &[Division], start: &mut [u32], list: &mut [u32], fill: &mut [u32]) {
    index_divisions_with_sea(divisions, &[], start, list, fill);
}

pub fn index_divisions_with_sea(divisions: &[Division], at_sea: &[bool], start: &mut [u32], list: &mut [u32], fill: &mut [u32]) {
    start.fill(0);
    for (_, d) in divisions.iter().enumerate().filter(|(i, d)| d.strength > 0 && !at_sea.get(*i).copied().unwrap_or(false)) {
        if let Some(slot) = start.get_mut(d.loc as usize + 1) {
            *slot += 1;
        }
    }
    for p in 1..start.len() {
        if let Some(prev) = start.get(p - 1).copied()
            && let Some(slot) = start.get_mut(p)
        {
            *slot += prev;
        }
    }
    fill.copy_from_slice(start);
    for (i, d) in divisions.iter().enumerate().filter(|(i, d)| d.strength > 0 && !at_sea.get(*i).copied().unwrap_or(false)) {
        if let Some(pos) = fill.get_mut(d.loc as usize) {
            if let Some(slot) = list.get_mut(*pos as usize) {
                *slot = aoww_types::cast::to_u32(i);
            }
            *pos += 1;
        }
    }
}

/// Daily battle data beyond `View`: governments in exile with the countries holding their cores
/// (sorted by exile, occupiers sorted), the cores by state, and the defence factor of provinces
/// with a province modifier (`army_defence_factor`, sorted by province). Empty when unused.
#[derive(Clone, Copy, Default)]
pub struct CombatExtras<'a> {
    pub fort_effectiveness: &'a [(u32, f32, f32)],
    pub naval_shore: Option<&'a dyn NavalShorePenalty>,
    pub air_superiority_modifiers: &'a [LandAirSuperiorityModifiers],
    pub cas_requests: Option<&'a std::cell::RefCell<Vec<CasRequest>>>,
    pub cas_damage_reduction: &'a [(u32, Option<f64>)],
    /// Sorted division IDs whose war participant differs from the physical owner.
    pub volunteer_belligerents: &'a [(u32, u16)],
    pub ability_combat: &'a [(u32, AbilityCombatModifiers)],
    /// Country/assigned commander/HQ rate, frozen by actual division identity.
    pub reinforcement_modifiers: &'a [(u32, Option<f32>)],
    pub unit_fuel: &'a [Option<u16>],
    /// Forward aircraft profiles: daylight physical sorties, attack and fighters by province/country.
    pub aircraft_support: Option<&'a BTreeMap<(u32, u16), (f32, f32, f32)>>,
    pub aircraft_night_support: Option<&'a BTreeMap<(u32, u16), (f32, f32)>>,
    pub exiles: &'a [(u16, Vec<u16>)],
    pub state_cores: &'a [Vec<u16>],
    /// The claims on each state, sorted (`army_claim_*_factor`).
    pub state_claims: &'a [Vec<u16>],
    /// Medals of the divisions, (division id, medal index) sorted, and the medal definitions.
    pub unit_medals: &'a [(u32, u8)],
    pub medal_defs: &'a [UnitMedal],
    pub province_defence: &'a [(u32, f32)],
    pub country_mods: &'a [CountryMods],
    pub landing_modifiers: &'a [(u32, CountryMods)],
}

pub mod cas;
pub use cas::*;

impl CombatExtras<'_> {
    pub fn ability(&self, d: &Division) -> AbilityCombatModifiers {
        self.ability_combat
            .binary_search_by_key(&d.id, |r| r.0)
            .ok()
            .and_then(|i| self.ability_combat.get(i))
            .map_or_else(Default::default, |r| r.1)
    }
    pub fn landing_mods(&self, d: &Division) -> CountryMods {
        self.landing_modifiers
            .binary_search_by_key(&d.id, |x| x.0)
            .ok()
            .and_then(|i| self.landing_modifiers.get(i))
            .map(|x| x.1)
            .unwrap_or_else(|| self.country_mods.get(d.owner.index()).copied().unwrap_or_default())
    }

    /// `army_core_attack_factor` and `army_core_defence_factor`: what `owner` adds to its attack and
    /// defence when the battle is in a province of one of its own cores. Zero without the modifiers.
    pub fn core_modifiers(&self, st: &Static, owner: CountryId, p: usize) -> (f32, f32) {
        let Some(m) = self.country_mods.get(owner.index()) else { return (0.0, 0.0) };
        if m.army_core_attack == 0.0 && m.army_core_defence == 0.0 {
            return (0.0, 0.0);
        }
        let state = st.state_for_province.get(p).copied().filter(|s| !s.is_none());
        if state.and_then(|s| self.state_cores.get(s.index())).is_some_and(|cores| cores.binary_search(&owner.raw()).is_ok()) {
            (m.army_core_attack, m.army_core_defence)
        } else {
            (0.0, 0.0)
        }
    }

    /// The medals of the divisions on `side` add their attack, defence and breakthrough, scaled by the
    /// `unit_medal_effectiveness` of their country.
    pub fn apply_medals(&self, side: &mut Side, id_owner_of: &dyn Fn(usize) -> (u32, u16)) {
        if self.unit_medals.is_empty() {
            return;
        }
        for f in &mut side.front {
            let (id, owner) = id_owner_of(f.0);
            let effectiveness = self.country_mods.get(owner as usize).map_or(0.0, |m| m.unit_medal_effectiveness);
            let [attack, defence, breakthrough, _] = division_bonus(self.unit_medals, self.medal_defs, id, effectiveness);
            f.2 *= (1.0 + attack).max(0.0);
            f.3 *= (1.0 + defence).max(0.0);
            f.1.breakthrough *= (1.0 + breakthrough).max(0.0);
        }
    }

    /// What a division of `owner` adds to its attack and defence in the battle at province `p`
    /// against `enemies`: `ground_attack_factor`, the major/minor matchups, the non-core and
    /// against-cores modifiers and, for special forces, their own. Returned as multipliers.
    pub fn matchup(&self, st: &Static, owner: CountryId, p: usize, enemies: &[u16], special_forces: bool) -> (f32, f32) {
        let Some(m) = self.country_mods.get(owner.index()) else { return (1.0, 1.0) };
        let all = [
            m.ground_attack,
            m.army_attack_against_major,
            m.army_defence_against_major,
            m.army_attack_against_minor,
            m.army_defence_against_minor,
            m.army_non_core_attack,
            m.army_non_core_defence,
            m.attack_bonus_against_cores,
            m.special_forces_attack,
            m.special_forces_defence,
            m.exiled_divisions_attack,
            m.exiled_divisions_defense,
            m.army_claim_attack,
            m.army_claim_defence,
        ];
        if all.iter().all(|&x| x == 0.0) {
            return (1.0, 1.0);
        }
        let is_major = |c: u16| st.major.get(c as usize).copied().unwrap_or(false);
        let (mut attack, mut defence) = (m.ground_attack, 0.0f32);
        if enemies.iter().any(|&e| is_major(e)) {
            attack += m.army_attack_against_major;
            defence += m.army_defence_against_major;
        }
        if enemies.iter().any(|&e| e != owner && !is_major(e)) {
            attack += m.army_attack_against_minor;
            defence += m.army_defence_against_minor;
        }
        let state = st.state_for_province.get(p).copied().filter(|s| !s.is_none());
        let cores = state.and_then(|s| self.state_cores.get(s.index()));
        if !cores.is_some_and(|c| c.binary_search(&owner.raw()).is_ok()) {
            attack += m.army_non_core_attack;
            defence += m.army_non_core_defence;
        }
        if enemies.iter().any(|e| cores.is_some_and(|c| c.binary_search(e).is_ok())) {
            attack += m.attack_bonus_against_cores;
        }
        if special_forces {
            attack += m.special_forces_attack;
            defence += m.special_forces_defence;
        }
        // The `army_claim_*_factor`: on a state the country claims.
        if state.and_then(|s| self.state_claims.get(s.index())).is_some_and(|c| c.binary_search(&owner.raw()).is_ok()) {
            attack += m.army_claim_attack;
            defence += m.army_claim_defence;
        }
        // The `exiled_divisions_*_factor` of a government in exile.
        if self.exiles.binary_search_by_key(&owner, |e| CountryId(e.0)).is_ok() {
            attack += m.exiled_divisions_attack;
            defence += m.exiled_divisions_defense;
        }
        ((1.0 + attack).max(0.0), (1.0 + defence).max(0.0))
    }

    /// Scales what the country modifiers change in the numbers of a built side: the breakthrough
    /// against a major or minor enemy (`army_breakthrough_against_*_factor`) and, at night, the
    /// attack (`land_night_attack`).
    pub fn apply_matchup_extras(
        &self,
        st: &Static,
        owner_of: &dyn Fn(usize) -> u16,
        side: &mut Side,
        enemies: &[u16],
        night: bool,
        pocketed: bool,
    ) {
        let is_major = |c: u16| st.major.get(c as usize).copied().unwrap_or(false);
        for f in &mut side.front {
            let owner = owner_of(f.0);
            let Some(m) = self.country_mods.get(owner as usize) else { continue };
            let mut breakthrough = 0.0;
            if enemies.iter().any(|&e| is_major(e)) {
                breakthrough += m.army_breakthrough_against_major;
            }
            if enemies.iter().any(|&e| e != owner && !is_major(e)) {
                breakthrough += m.army_breakthrough_against_minor;
            }
            if breakthrough != 0.0 {
                f.1.breakthrough *= (1.0 + breakthrough).max(0.0);
            }
            if night && m.land_night_attack != 0.0 {
                f.2 *= (1.0 + m.land_night_attack).max(0.0);
            }
            // Engine rule: cut off from everything of its own (all land neighbours of the province are held
            // by enemies), a division fights at `POCKET_COMBAT_PENALTY` less, scaled by `1 + pocket_penalty`.
            if pocketed {
                let keep = (1.0 - POCKET_COMBAT_PENALTY * (1.0 + m.pocket_penalty).max(0.0)).clamp(0.0, 1.0);
                f.2 *= keep;
                f.3 *= keep;
            }
        }
    }

    /// Attack and defence multipliers of a division of `owner` fighting in province `p` against
    /// `enemies`: `GIE_DIVISION_*_BONUS_ON_CORE` on one of its cores, and
    /// `GIE_DIVISION_*_BONUS_AGAINST_OCCUPIER` when an enemy in the battle holds its cores.
    /// None for a country not in exile.
    pub fn bonus(&self, st: &Static, owner: CountryId, p: usize, enemies: &[u16]) -> Option<(f32, f32)> {
        if self.exiles.is_empty() {
            return None;
        }
        let k = self.exiles.binary_search_by_key(&owner, |e| CountryId(e.0)).ok()?;
        let df = &st.defines;
        let (mut attack, mut defense) = (1.0, 1.0);
        let state = st.state_for_province.get(p).copied().filter(|s| !s.is_none());
        if state.and_then(|s| self.state_cores.get(s.index())).is_some_and(|cores| cores.binary_search(&owner.raw()).is_ok()) {
            attack *= 1.0 + df.gie_attack_on_core;
            defense *= 1.0 + df.gie_defense_on_core;
        }
        if self.exiles.get(k).is_some_and(|e| enemies.iter().any(|en| e.1.binary_search(en).is_ok())) {
            attack *= 1.0 + df.gie_attack_vs_occupier;
            defense *= 1.0 + df.gie_defense_vs_occupier;
        }
        Some((attack, defense))
    }
}

/// Share a division loses of its attack and defence when it is in a pocket (before `pocket_penalty`).
pub const POCKET_COMBAT_PENALTY: f32 = 0.3;

/// Per-hour battle data besides `View` (see docs/land.md#land-combat).
pub struct BattleView<'a> {
    pub targeted_combat: &'a [(u16, u16, f32, f32, f32)],
    pub extras: CombatExtras<'a>,
    pub peace_credit: Option<&'a std::cell::RefCell<Vec<PeaceCombatCredit>>>,
    pub intel_credit: Option<&'a std::cell::RefCell<Vec<LandCombatIntelReceipt>>>,
    pub active_ciphers: &'a [(u16, u16)],
    /// Recently parachuted divisions (sorted by id) and today's date: their combat penalty.
    pub paradrops: &'a [ParaDrop],
    pub day: u32,
    /// Divisions still invading after a landing from the sea (sorted by id) and the hour of the game.
    pub landings: &'a [Landing],
    pub hour: u32,
    pub divisions: &'a [Division],
    /// Division indices by province: `div_list[div_start[p]..div_start[p + 1]]`.
    pub div_start: &'a [u32],
    pub div_list: &'a [u32],
    pub tc: &'a [Vec<Option<TemplateCombat>>],
    pub named_combat: &'a HashMap<u32, TemplateCombat>,
    /// Player move orders' distance fields (see `World::order_fields`).
    pub orders: &'a [Vec<u16>],
    /// Damage taken this hour per division index, in millionths of `FULL`;
    /// written with atomics only.
    pub dmg_org: &'a [AtomicI32],
    pub dmg_str: &'a [AtomicI32],
    /// Who held the front line last hour, and who fights this hour (None: every division that fits
    /// the frontage fights, as at the start of a battle).
    pub reserve: Option<ReserveView<'a>>,
}

/// The hourly front-line bookkeeping: see docs/land.md#battle-capture-reserves.
pub struct ReserveView<'a> {
    /// Per division index: 1 if it fought in the previous hour.
    pub engaged: &'a [u8],
    /// Previous-hour battle province per division index, or MAX. A seat in a
    /// different battle does not make a newly arriving division front-line.
    pub previous_front: &'a [u32],
    pub active_battles: &'a [u8],
    /// Per division index: the lowest front province it fights in this hour (`u32::MAX`: none).
    /// Atomics only.
    pub fought: &'a [AtomicU32],
}

pub fn reinforce_chance(df: &Defines, kind: DivisionKind, initiative: f32) -> f32 {
    reinforce_chance_at_speed(df, kind.base_speed_m_h() as f32, initiative)
}

pub fn reinforce_chance_at_speed(df: &Defines, speed_m_h: f32, initiative: f32) -> f32 {
    reinforce_chance_with_modifiers(df, speed_m_h, initiative, 0.0)
}

pub fn reinforce_chance_with_modifiers(df: &Defines, speed_m_h: f32, initiative: f32, rate: f32) -> f32 {
    aoww_tactics::land_combat::reinforce_chance_with_modifiers(
        df.reinforce_chance,
        df.speed_reinforcement_bonus,
        df.army_initiative_reinforce_factor,
        DivisionKind::Infantry.base_speed_m_h() as f32,
        speed_m_h,
        initiative,
        rate,
    )
}

/// `pick_front` for one side of the battle at province `p` (see docs/land.md#battle-capture-reserves).
pub fn front_line(bt: &BattleView, df: &Defines, candidates: Vec<(usize, f32, f32)>, width: f32, p: usize) -> Vec<(usize, f32, f32)> {
    let Some(r) = &bt.reserve else { return candidates };
    pick_front_for_battle(
        candidates,
        width,
        r.active_battles.get(p) == Some(&1),
        |i| {
            r.engaged.get(i).copied().unwrap_or(0) != 0
                && u32::try_from(p).ok().is_some_and(|p_u32| r.previous_front.get(i) == Some(&p_u32))
        },
        |i| bt.divisions.get(i).map_or(0.0, |d| bt.profile(d).width),
        |i| {
            let Some(d) = bt.divisions.get(i) else {
                return 0.0;
            };
            let c = bt.combat(d);
            let rate = match bt.extras.reinforcement_modifiers.get(i).filter(|r| r.0 == d.id) {
                Some(row) => row.1,
                None => Some(bt.extras.country_mods.get(d.owner.index()).map_or(0.0, |m| m.land_reinforce_rate)),
            };
            let Some(rate) = rate else {
                return 0.0;
            };
            reinforce_chance_with_modifiers(
                df,
                d.kind.base_speed_m_h() as f32 * c.map_or(1.0, |v| v.speed_factor),
                c.map_or(0.0, |v| v.initiative)
                    * (1.0 + bt.extras.country_mods.get(d.owner.index()).map_or(0.0, |m| m.initiative_factor)).max(0.0),
                rate + bt.extras.ability(d).land_reinforce_rate,
            )
        },
        |i| {
            let Some(d) = bt.divisions.get(i) else {
                return 0.0;
            };
            aoww_types::cast::f64_to_f32(rng::unit(
                Stream::LandReinforce,
                &[u64::from(bt.day), u64::from(bt.hour), p as u64, u64::from(d.id), u64::from(d.owner.raw())],
            ))
        },
    )
}

impl BattleView<'_> {
    pub fn belligerent(&self, d: &Division) -> u16 {
        self.extras
            .volunteer_belligerents
            .binary_search_by_key(&d.id, |v| v.0)
            .ok()
            .and_then(|i| self.extras.volunteer_belligerents.get(i))
            .map_or(d.owner.raw(), |v| v.1)
    }
    pub fn in_province(&self, p: usize) -> impl Iterator<Item = usize> + '_ {
        let range = self.div_start.get(p).copied().unwrap_or(0) as usize..self.div_start.get(p + 1).copied().unwrap_or(0) as usize;
        self.div_list.get(range).unwrap_or(&[]).iter().map(|&i| i as usize)
    }

    pub fn combat(&self, d: &Division) -> Option<TemplateCombat> {
        self.named_combat
            .get(&d.id)
            .copied()
            .or_else(|| self.tc.get(d.owner.index()).and_then(|t| t.get(d.template_id as usize)).copied().flatten())
    }

    pub fn profile(&self, d: &Division) -> DivProfile {
        self.combat(d).map_or_else(|| DivProfile::fallback(d.kind), |c| c.profile)
    }
    pub fn supply_lack(&self, d: &Division, p: usize, st: &Static) -> f32 {
        if self
            .paradrops
            .binary_search_by_key(&d.id, |p| p.division)
            .is_ok_and(|i| self.paradrops.get(i).is_some_and(|p| p.supply_grace_active_at_hour(self.hour)))
        {
            0.0
        } else {
            let mut lack = d.supply_lack as f32 / 1000.0;
            if lack > 0.0 {
                let m = self.extras.country_mods.get(d.owner.index());
                let state = st.state_for_province.get(p).copied().filter(|s| !s.is_none());
                let on_core = state
                    .and_then(|s| self.extras.state_cores.get(s.index()))
                    .is_some_and(|cores| cores.binary_search(&d.owner.raw()).is_ok());
                if on_core && let Some(m) = m {
                    lack *= (1.0 + m.supply_combat_penalties_on_core_factor).max(0.0);
                }
                let is_sf = self.combat(d).is_some_and(|c| c.is_special_forces);
                if is_sf && let Some(m) = m {
                    lack *= (1.0 + m.special_forces_out_of_supply_factor).max(0.0);
                }
            }
            lack
        }
    }
}

/// Organisation (of FULL) a division needs to go on attacking.
pub const ATTACK_MIN_ORG: i32 = FULL / 10;

/// The enemy province division `d`, standing in `q`, attacks this hour, or `NO_HOP`.
pub fn attack_target(v: &View, bt: &BattleView, d: &Division, q: usize) -> u32 {
    attack_target_in_stack(v, bt, d, q, bt.belligerent(d), &mut None)
}

/// Local to one neighboring stack in one battle. The score depends on the
/// belligerent and assessment policy. Orders, rail readiness, organisation
/// and the division id still apply individually.
struct AttackChoices {
    belligerent: u16,
    assess: bool,
    ranked: [(i32, u32); ATTACK_SPLIT_MAX],
    count: usize,
}

fn attack_target_in_stack(v: &View, bt: &BattleView, d: &Division, q: usize, bell: u16, cache: &mut Option<AttackChoices>) -> u32 {
    let Some(&ctrl_q) = v.controller.get(q) else {
        return NO_HOP;
    };
    if d.strength <= 0 || ctrl_q == NONE {
        return NO_HOP;
    }
    if v.wars.at_war(bell, ctrl_q.raw()) {
        return NO_HOP;
    }
    // A railway gun that has just moved is still setting up (engine rule, docs/land.md#railway-guns).
    if d.kind == DivisionKind::RailwayGun && bt.hour < d.rail_ready_hour {
        return NO_HOP;
    }
    let st = v.st;
    let enemy = |p: u32| {
        st.land.get(p as usize).copied().unwrap_or(false) && v.controller.get(p as usize).is_some_and(|&c| v.wars.at_war(bell, c.raw()))
    };
    if d.org < ATTACK_MIN_ORG {
        let ability = bt.extras.ability(d);
        return ability
            .previous_battle
            .filter(|&p| ability.cannot_retreat_attacking && st.map.neighbors(q).contains(&p) && enemy(p))
            .unwrap_or(NO_HOP);
    }
    if d.next != NO_HOP && (d.manual || enemy(d.next)) {
        return if enemy(d.next) { d.next } else { NO_HOP };
    }
    if d.manual {
        if d.order != NO_HOP && d.order_slot != NO_SLOT {
            let Some(field) = bt.orders.get(d.order_slot as usize) else {
                return NO_HOP;
            };
            return st
                .map
                .neighbors(q)
                .iter()
                .copied()
                .filter(|&p| enemy(p))
                .min_by_key(|&p| (field.get(p as usize).copied().unwrap_or(u16::MAX), p))
                .unwrap_or(NO_HOP);
        }
        if d.front == NONE {
            return NO_HOP;
        }
    }
    let assess =
        st.defines.ai_attack_min_ratio > 0 && !d.manual && st.ai_legacy.get(d.owner.index()).copied().unwrap_or(0) & AI_RULES_ATTACK == 0;
    if cache.as_ref().is_some_and(|plan| plan.belligerent != bell || plan.assess != assess) {
        *cache = None;
    }
    let plan = cache.get_or_insert_with(|| {
        let mut best = [(i32::MAX, NO_HOP); ATTACK_SPLIT_MAX];
        for &p in st.map.neighbors(q) {
            if !enemy(p) {
                continue;
            }
            let key = (v.prov_def.get(p as usize).copied().unwrap_or(i32::MAX), p);
            if let Some(slot) = best.iter().position(|&b| key < b) {
                if let Some(tail) = best.get_mut(slot..) {
                    tail.rotate_right(1);
                }
                if let Some(entry) = best.get_mut(slot) {
                    *entry = key;
                }
            }
        }
        let min_ratio = st.defines.ai_attack_min_ratio as i64;
        if assess {
            // Engine rule (docs/ai.md#ai-attack-assessment): the attack power of the stack standing
            // here, with the modifiers the battle applies to its attackers (the target's terrain,
            // fort and a river crossing), against the defence power of the target province.
            let df = &st.defines;
            let power: f32 = bt
                .in_province(q)
                .filter_map(|i| bt.divisions.get(i))
                .filter(|o| o.strength > 0 && !o.manual && bt.belligerent(o) == bell)
                .map(|o| div_power(bt.tc, bt.named_combat, o, df).0 as f32)
                .sum();
            for slot in best.iter_mut().filter(|b| b.1 != NO_HOP) {
                let p = slot.1 as usize;
                let fort =
                    v.land_forts.get(p).copied().unwrap_or(0) as f32 * bt.extras.state_fort_factor(aoww_types::cast::to_u32(p), false);
                let mut mult = 1.0 - (fort * df.land_fort_attack_penalty as f32).min(df.land_fort_max_penalty as f32) / 100.0;
                mult *= 100.0 / st.terrain_defense.get(p).copied().unwrap_or(100).max(1) as f32;
                let river = st.map.neighbors_with_river(q).find(|&(n, _)| n as usize == p).and_then(|(_, r)| df.river_class(r));
                if let Some(class) = river {
                    mult *= (1.0 + df.river_attack.get(class).copied().unwrap_or(0.0)).max(0.0);
                }
                if power * mult * 1000.0 < min_ratio as f32 * v.prov_def.get(p).copied().unwrap_or(0) as f32 {
                    *slot = (i32::MAX, NO_HOP);
                }
            }
            best.sort();
        }
        let count = best.iter().filter(|b| b.1 != NO_HOP).count();
        AttackChoices { belligerent: bell, assess, ranked: best, count }
    });
    if plan.count == 0 { NO_HOP } else { plan.ranked.get(d.id as usize % plan.count).map_or(NO_HOP, |b| b.1) }
}

pub mod side;
pub use side::*;

pub mod battle;
pub use battle::*;
