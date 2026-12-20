//! Runtime for land combat tactics: eligibility and weights from the catalog,
//! seeded weighted selection with the initiative order, counter resolution and
//! phase transitions, the read-only `BattleTacticModifiers` output, and the
//! per-battle state store with snapshot/restore. No `World` dependency: the
//! host supplies a `BattleContext` adapter each hour. Vanilla rules:
//! `TACTIC_SWAP_FREQUENCEY = 12` (re-select every 12 hours), the initiative
//! loser picks first and the winner second with a counter weight bonus of
//! `INITIATIVE_PICK_COUNTER_ADVANTAGE_FACTOR` (0.35) per point of skill
//! advantage, `RECON_SKILL_IMPACT` (5) bonus skill for the recon side, and a
//! countered tactic has all its effects disabled.

use crate::land_tactics_catalog::{PhaseChange, PhaseReq, TacticCatalog, TacticDef, Trigger, WeightOp};
use aoww_types::rng::{Stream, StreamRng};
use std::collections::BTreeMap;

/// `NMilitary.TACTIC_SWAP_FREQUENCEY` (`game-data/common/defines/00_defines.lua`).
pub const TACTIC_SWAP_FREQUENCY_HOURS: u64 = 12;
/// `NMilitary.RECON_SKILL_IMPACT`: the recon side's skill bonus in the tactic comparison.
pub const RECON_SKILL_IMPACT: f64 = 5.0;
/// `NMilitary.INITIATIVE_PICK_COUNTER_ADVANTAGE_FACTOR`: counter weight bonus
/// per point of skill advantage for the side picking second.
pub const COUNTER_ADVANTAGE_FACTOR: f64 = 0.35;
/// `NMilitary.PREFERRED_TACTIC_CHARACTER_SKILL_LEVEL_REQUIRED`.
pub const PREFERRED_TACTIC_SKILL_REQUIRED: f64 = 5.0;

/// A condition result that may be unknown. Unknown never counts as a pass:
/// the tactic is excluded with the reason instead (unknown eligibility must
/// not be granted).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ternary {
    True,
    False,
    /// The reason, e.g. the unknown trigger key or "no unlock data".
    Unknown(String),
}

/// A combat phase kept in battle state. `Named` ids are the catalog's phase
/// names (`close_combat`, `tactical_withdrawal`, `seize_bridge`, `hold_bridge`,
/// `street_fighting`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum PhaseName {
    #[default]
    Standard,
    Named(String),
}

/// What the host knows about one side of the battle this hour. All numbers are
/// the host's existing model values; the closures adapt engine queries that
/// the tactics module cannot reach (and return Unknown when the host has no
/// data for them).
pub struct SideContext<'a> {
    /// Owner country of the side's divisions (the engine's `u16` tag id).
    pub country: u16,
    /// The country's tag string (for `tag = JAP`).
    pub tag: &'a str,
    pub is_attacker: bool,
    /// The side commander's skill level (`skill > 2` and the initiative comparison).
    pub commander_skill: f64,
    /// The side commander's trait ids (`has_trait = panzer_leader`).
    pub commander_traits: &'a [&'a str],
    /// Whether this side holds the recon advantage for the tactic comparison
    /// (+`RECON_SKILL_IMPACT` skill; the host compares division recon values).
    pub recon_advantage: bool,
    /// The side's own hardness, 0..1 (`hardness > 0.5`).
    pub hardness: f64,
    /// Artillery fraction of the side's fighting battalions
    /// (`has_artillery_ratio > 0.1`).
    pub artillery_ratio: f64,
    /// The side has divisions waiting in reserve (`has_reserves = yes`).
    pub has_reserves: bool,
    /// The side's committed width has filled the battle width (`frontage_full = yes`).
    pub frontage_full: bool,
    /// The country's unlocked tactics (`has_tactic`): True, False or Unknown.
    /// Backed by doctrine/tech `enable_tactic` effects; Unknown excludes
    /// `active = no` tactics instead of granting them.
    pub has_tactic: &'a dyn Fn(&str) -> Ternary,
    /// Division composition query (`has_unit_type = engineer`).
    pub has_unit_type: &'a dyn Fn(&str) -> Ternary,
    /// The side's preferred tactic, if the host models it, and its weight
    /// factor (see the `PREFERRED_TACTIC_*` defines). `None` disables the
    /// feature (the default adapters do).
    pub preferred_tactic: Option<&'a str>,
    pub preferred_tactic_factor: f64,
}

/// The battle-level adapter for one hour of one engagement.
pub struct BattleContext<'a> {
    /// Stable battle key (the engine's defended province id).
    pub battle_key: u32,
    /// Absolute sim hour (`World::hours` counter).
    pub hour: u64,
    /// The phase the battle is currently in (copied from the battle's state).
    pub phase: PhaseName,
    /// The defended province's terrain id (`is_fighting_in_terrain = urban`).
    pub terrain: &'a str,
    /// Victory points of the defended province (`province_vp > 5`).
    pub province_vp: f64,
    /// Battle-level combat modifier query (`has_combat_modifier = river_crossing`).
    pub has_combat_modifier: &'a dyn Fn(&str) -> Ternary,
    pub attacker: SideContext<'a>,
    pub defender: SideContext<'a>,
}

/// One battle's tactic state (work order item 5): phase, both sides' current
/// tactics, and the reselection schedule. Kept per stable battle key; cleared
/// when the engagement ends; a changed attacker/defender resets it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BattleTacticState {
    pub attacker_country: u16,
    pub defender_country: u16,
    pub phase: PhaseName,
    pub attacker_tactic: Option<String>,
    pub defender_tactic: Option<String>,
    /// Hour of the last pick (the schedule forbids two picks in one hour).
    pub last_pick_hour: u64,
    /// First hour at which a re-selection may happen (`last + 12`).
    pub next_reselect_hour: u64,
    /// Completed pick rounds of this engagement.
    pub rounds: u32,
}

/// Per-battle tactic states keyed by battle key (province). BTreeMap so that
/// snapshots and per-thread merges are order-stable.
#[derive(Debug, Clone, Default)]
pub struct TacticStateStore {
    battles: BTreeMap<u32, BattleTacticState>,
}

/// One battle's exact current tactic state, used for save/restore and ordered merges.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BattleTacticSnapshot {
    pub province: u32,
    pub state: BattleTacticState,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RestoreError {
    UnknownTactic { province: u32, id: String },
    UnknownPhase { province: u32, phase: String },
    BadHours { province: u32, last: u64, next: u64 },
    SameCountries { province: u32 },
    DuplicateProvince { province: u32 },
}

impl std::fmt::Display for RestoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RestoreError::UnknownTactic { province, id } => write!(f, "battle {province}: unknown tactic {id}"),
            RestoreError::UnknownPhase { province, phase } => write!(f, "battle {province}: unknown phase {phase}"),
            RestoreError::BadHours { province, last, next } => write!(f, "battle {province}: next_reselect {next} before last_pick {last}"),
            RestoreError::SameCountries { province } => write!(f, "battle {province}: attacker and defender are the same country"),
            RestoreError::DuplicateProvince { province } => write!(f, "battle {province}: duplicated in the snapshot"),
        }
    }
}

impl TacticStateStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, province: u32) -> Option<&BattleTacticState> {
        self.battles.get(&province)
    }

    pub fn len(&self) -> usize {
        self.battles.len()
    }

    pub fn is_empty(&self) -> bool {
        self.battles.is_empty()
    }

    /// Ensures the entry for the battle at `province`. A changed attacker or
    /// defender (a new engagement or a side swap) resets the state: stale
    /// eligibility and phase from the previous fight must not carry over.
    #[cfg(test)]
    pub fn ensure(&mut self, province: u32, attacker: u16, defender: u16) -> &mut BattleTacticState {
        let entry = self.battles.entry(province).or_default();
        if entry.attacker_country != attacker || entry.defender_country != defender {
            *entry = BattleTacticState { attacker_country: attacker, defender_country: defender, ..Default::default() };
        }
        entry
    }

    /// The engagement ended: drop its tactic state (a later fight starts fresh).
    #[cfg(test)]
    pub fn end_battle(&mut self, province: u32) {
        self.battles.remove(&province);
    }

    pub fn end_all(&mut self) {
        self.battles.clear();
    }

    pub fn snapshot(&self) -> Vec<BattleTacticSnapshot> {
        self.battles.iter().map(|(&province, state)| BattleTacticSnapshot { province, state: state.clone() }).collect()
    }

    /// Restores from a snapshot, validating every reference against the
    /// catalog. Any failure rejects the whole restore.
    pub fn restore(snaps: Vec<BattleTacticSnapshot>, catalog: &TacticCatalog) -> Result<Self, RestoreError> {
        let mut out = Self::new();
        for snap in snaps {
            let BattleTacticSnapshot { province, state } = snap;
            if out.battles.contains_key(&province) {
                return Err(RestoreError::DuplicateProvince { province });
            }
            if state.attacker_country == state.defender_country {
                return Err(RestoreError::SameCountries { province });
            }
            if state.next_reselect_hour < state.last_pick_hour {
                return Err(RestoreError::BadHours { province, last: state.last_pick_hour, next: state.next_reselect_hour });
            }
            if let PhaseName::Named(name) = &state.phase
                && !catalog.phase_known(name)
            {
                return Err(RestoreError::UnknownPhase { province, phase: name.clone() });
            }
            for id in [&state.attacker_tactic, &state.defender_tactic].into_iter().flatten() {
                if catalog.get(id).is_none() {
                    return Err(RestoreError::UnknownTactic { province, id: id.clone() });
                }
            }
            out.battles.insert(province, state);
        }
        Ok(out)
    }
}

/// The result of one `resolve_round` call: the current pair of tactics, who is
/// countered, the phase, the modifiers, and human-readable notes.
#[derive(Debug, Clone)]
pub struct RoundOutcome {
    pub attacker_tactic: Option<String>,
    pub defender_tactic: Option<String>,
    pub attacker_countered: bool,
    pub defender_countered: bool,
    pub phase: PhaseName,
    pub picked_this_round: bool,
    pub modifiers: BattleTacticModifiers,
    pub notes: Vec<String>,
}

/// Read-only modifier set the host applies to the battle this hour. All values
/// are percentage-point sums over the applied (non-countered) tactics; the
/// host multiplies by (1 + value) exactly once per quantity, on the outgoing
/// side only. See the delivery report for the exact application points.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BattleTacticModifiers {
    /// Attacker-side damage (str and org) multiplier contribution.
    pub attacker_damage: f32,
    /// Defender-side damage (str and org) multiplier contribution.
    pub defender_damage: f32,
    /// Battle combat-width multiplier contribution.
    pub combat_width: f32,
    /// Attacker movement speed multiplier contribution (approximate in this engine).
    pub attacker_speed: f32,
    /// Org damage dealt by the attacker, multiplier contribution.
    pub attacker_org_damage: f32,
    /// Org damage dealt by the defender, multiplier contribution.
    pub defender_org_damage: f32,
}

/// One candidate from `preview_candidates`: read-only, no state change.
#[derive(Debug, Clone, PartialEq)]
pub struct CandidatePreview {
    pub id: String,
    /// Computed weight (base steps applied); 0 when ineligible for weight reasons.
    pub weight: f64,
    pub eligible: bool,
    /// Why the tactic is excluded (empty when eligible).
    pub reasons: Vec<String>,
}

/// Effective skill for the tactic comparison: commander skill plus the recon
/// bonus. A side's `skill_advantage` is its effective skill minus the enemy's.
fn effective_skill(side: &SideContext) -> f64 {
    side.commander_skill + if side.recon_advantage { RECON_SKILL_IMPACT } else { 0.0 }
}

/// The counter weight bonus multiplier for the side picking second with
/// `advantage` points of skill advantage (0.35 per point, i.e. 1.7x at 2).
pub fn counter_bonus_multiplier(advantage: f64) -> f64 {
    1.0 + COUNTER_ADVANTAGE_FACTOR * advantage.max(0.0)
}

fn eval_trigger(t: &Trigger, ctx: &BattleContext, side: &SideContext, advantage: f64, phase: &PhaseName) -> Ternary {
    match t {
        Trigger::All(v) => {
            let mut unknown = None;
            for t in v {
                match eval_trigger(t, ctx, side, advantage, phase) {
                    Ternary::True => {}
                    Ternary::False => return Ternary::False,
                    Ternary::Unknown(r) => unknown = unknown.or(Some(r)),
                }
            }
            unknown.map_or(Ternary::True, Ternary::Unknown)
        }
        Trigger::Any(v) => {
            let mut unknown = None;
            for t in v {
                match eval_trigger(t, ctx, side, advantage, phase) {
                    Ternary::True => return Ternary::True,
                    Ternary::False => {}
                    Ternary::Unknown(r) => unknown = unknown.or(Some(r)),
                }
            }
            unknown.map_or(Ternary::False, Ternary::Unknown)
        }
        Trigger::Not(inner) => match eval_trigger(inner, ctx, side, advantage, phase) {
            Ternary::True => Ternary::False,
            Ternary::False => Ternary::True,
            Ternary::Unknown(r) => Ternary::Unknown(r),
        },
        Trigger::CustomTooltip(inner) => eval_trigger(inner, ctx, side, advantage, phase),
        Trigger::OwnerScope(inner) => eval_trigger(inner, ctx, side, advantage, phase),
        Trigger::IsAttacker(b) => {
            if side.is_attacker == *b {
                Ternary::True
            } else {
                Ternary::False
            }
        }
        Trigger::Phase(PhaseReq::Standard) => {
            if *phase == PhaseName::Standard {
                Ternary::True
            } else {
                Ternary::False
            }
        }
        Trigger::Phase(PhaseReq::Named(name)) => {
            if matches!(phase, PhaseName::Named(p) if p == name) {
                Ternary::True
            } else {
                Ternary::False
            }
        }
        Trigger::Skill(c, n) => {
            if c.eval(side.commander_skill, *n) {
                Ternary::True
            } else {
                Ternary::False
            }
        }
        Trigger::SkillAdvantage(c, n) => {
            if c.eval(advantage, *n) {
                Ternary::True
            } else {
                Ternary::False
            }
        }
        Trigger::HasTrait(tr) => {
            if side.commander_traits.contains(&tr.as_str()) {
                Ternary::True
            } else {
                Ternary::False
            }
        }
        Trigger::HasArtilleryRatio(c, n) => {
            if c.eval(side.artillery_ratio, *n) {
                Ternary::True
            } else {
                Ternary::False
            }
        }
        Trigger::FrontageFull(b) => {
            if side.frontage_full == *b {
                Ternary::True
            } else {
                Ternary::False
            }
        }
        Trigger::HasReserves(b) => {
            if side.has_reserves == *b {
                Ternary::True
            } else {
                Ternary::False
            }
        }
        Trigger::Hardness(c, n) => {
            if c.eval(side.hardness, *n) {
                Ternary::True
            } else {
                Ternary::False
            }
        }
        Trigger::FightingInTerrain(t) => {
            if ctx.terrain == t.as_str() {
                Ternary::True
            } else {
                Ternary::False
            }
        }
        Trigger::HasCombatModifier(m) => (ctx.has_combat_modifier)(m),
        Trigger::Tag(t) => {
            if side.tag == t.as_str() {
                Ternary::True
            } else {
                Ternary::False
            }
        }
        Trigger::HasTactic(id) => (side.has_tactic)(id),
        Trigger::ProvinceVp(c, n) => {
            if c.eval(ctx.province_vp, *n) {
                Ternary::True
            } else {
                Ternary::False
            }
        }
        Trigger::HasUnitType(u) => (side.has_unit_type)(u),
        Trigger::Unknown { key, .. } => Ternary::Unknown(key.clone()),
    }
}

/// The tactic's weight from its `base` steps (start at 1, `add` adds,
/// `factor` multiplies, in file order) plus the preferred-tactic factor.
/// Unknown step conditions fail the whole weight: the tactic is excluded with
/// the reason instead of getting a silently-fixed weight.
fn weight_of(def: &TacticDef, ctx: &BattleContext, side: &SideContext, advantage: f64, phase: &PhaseName) -> Result<f64, String> {
    let mut w = 1.0f64;
    for step in &def.weight {
        match eval_trigger(&step.cond, ctx, side, advantage, phase) {
            Ternary::True => match step.op {
                WeightOp::Add(x) => w += x,
                WeightOp::Factor(x) => w *= x,
            },
            Ternary::False => {}
            Ternary::Unknown(reason) => return Err(format!("weight condition unknown ({reason})")),
        }
    }
    if !w.is_finite() {
        return Err("weight not finite".into());
    }
    if side.preferred_tactic == Some(def.id.as_str())
        && side.preferred_tactic_factor > 0.0
        && side.commander_skill >= PREFERRED_TACTIC_SKILL_REQUIRED
    {
        // Approximation: the define names the value a "weight multiplier"; the
        // game binary's exact preferred-tactic arithmetic is not documented.
        w *= side.preferred_tactic_factor;
    }
    Ok(w)
}

enum CandidateStatus {
    Eligible(f64),
    TriggerNotMet,
    Excluded(Vec<String>),
}

/// Evaluates eligibility and weight in a single pass so `weight_of` is never
/// computed twice and ordinary trigger failures do not allocate.
fn evaluate_candidate(def: &TacticDef, ctx: &BattleContext, side: &SideContext, advantage: f64, phase: &PhaseName) -> CandidateStatus {
    let mut reasons = Vec::new();
    if !def.valid {
        reasons.push("catalog flagged this tactic invalid (see diagnostics)".into());
    }
    if let Some(only) = &def.only_show_for
        && side.tag != only.as_str()
    {
        reasons.push(format!("only_show_for {only}"));
    }
    if def.active == Some(false) {
        match (side.has_tactic)(&def.id) {
            Ternary::True => {}
            Ternary::False => reasons.push("inactive and not unlocked (has_tactic = false)".into()),
            Ternary::Unknown(r) => reasons.push(format!("inactive and unlock unknown: {r}")),
        }
    }
    if !reasons.is_empty() {
        return CandidateStatus::Excluded(reasons);
    }
    match eval_trigger(&def.trigger, ctx, side, advantage, phase) {
        Ternary::True => {}
        Ternary::False => return CandidateStatus::TriggerNotMet,
        Ternary::Unknown(r) => {
            reasons.push(format!("trigger unknown: {r}"));
            return CandidateStatus::Excluded(reasons);
        }
    }
    match weight_of(def, ctx, side, advantage, phase) {
        Ok(w) if w > 0.0 => CandidateStatus::Eligible(w),
        Ok(w) => {
            reasons.push(format!("weight {w} is not positive"));
            CandidateStatus::Excluded(reasons)
        }
        Err(r) => {
            reasons.push(r);
            CandidateStatus::Excluded(reasons)
        }
    }
}

#[cfg(test)]
/// Why the tactic cannot be picked this hour; empty when it can.
fn exclusion_reasons(def: &TacticDef, ctx: &BattleContext, side: &SideContext, advantage: f64, phase: &PhaseName) -> Vec<String> {
    match evaluate_candidate(def, ctx, side, advantage, phase) {
        CandidateStatus::Eligible(_) => Vec::new(),
        CandidateStatus::TriggerNotMet => vec!["trigger not met".into()],
        CandidateStatus::Excluded(reasons) => reasons,
    }
}

#[allow(clippy::too_many_arguments)]
fn build_pool_into(
    catalog: &TacticCatalog,
    ctx: &BattleContext,
    side: &SideContext,
    advantage: f64,
    enemy_pick: Option<&str>,
    second_pick: bool,
    phase: &PhaseName,
    notes: &mut Vec<String>,
) -> Vec<(usize, f64)> {
    let mut pool = Vec::new();
    let enemy_def = if second_pick { enemy_pick.and_then(|e| catalog.get(e)) } else { None };
    for (i, def) in catalog.tactics.iter().enumerate() {
        if def.is_attacker != side.is_attacker {
            continue;
        }
        let mut w = match evaluate_candidate(def, ctx, side, advantage, phase) {
            CandidateStatus::Eligible(w) => w,
            CandidateStatus::TriggerNotMet => continue,
            CandidateStatus::Excluded(reasons) => {
                // Only unusual exclusions are worth a note; ordinary trigger
                // failures are normal gameplay.
                notes.push(format!("{} excluded: {}", def.id, reasons.join("; ")));
                continue;
            }
        };
        if let (Some(enemy), Some(edef)) = (enemy_pick, enemy_def)
            && edef.countered_by.iter().any(|c| c == &def.id)
        {
            let bonus = counter_bonus_multiplier(advantage);
            w *= bonus;
            notes.push(format!("{} counters {}: weight x {bonus:.2}", def.id, enemy));
        }
        pool.push((i, w));
    }
    pool
}

#[cfg(test)]
fn build_pool(
    catalog: &TacticCatalog,
    ctx: &BattleContext,
    side: &SideContext,
    advantage: f64,
    enemy_pick: Option<&str>,
    second_pick: bool,
    phase: &PhaseName,
) -> (Vec<(usize, f64)>, Vec<String>) {
    let mut notes = Vec::new();
    let pool = build_pool_into(catalog, ctx, side, advantage, enemy_pick, second_pick, phase, &mut notes);
    (pool, notes)
}

/// Weighted pick over the pool (catalog order). Weights may not be negative.
fn weighted_select(pool: &[(usize, f64)], rng: &mut StreamRng) -> Option<usize> {
    let total: f64 = pool.iter().map(|p| p.1).sum();
    if total.is_nan() || total <= 0.0 {
        return None;
    }
    let mut r = rng.unit() * total;
    for &(idx, w) in pool {
        r -= w;
        if r < 0.0 {
            return Some(idx);
        }
    }
    pool.last().map(|p| p.0)
}

/// The only randomness source, keyed by battle-identity values so results do
/// not depend on thread count or execution order.
fn rng_for(ctx: &BattleContext, st: &BattleTacticState) -> StreamRng {
    StreamRng::new(
        Stream::LandTactics,
        &[u64::from(ctx.battle_key), ctx.hour, u64::from(st.attacker_country), u64::from(st.defender_country), u64::from(st.rounds)],
    )
}

/// Read-only candidate and weight preview for one side (work order item 3).
/// No state is touched; the host can show the pool or log it.
#[cfg(test)]
pub fn preview_candidates(catalog: &TacticCatalog, ctx: &BattleContext, is_attacker: bool) -> Vec<CandidatePreview> {
    let (side, advantage) = if is_attacker {
        (&ctx.attacker, effective_skill(&ctx.attacker) - effective_skill(&ctx.defender))
    } else {
        (&ctx.defender, effective_skill(&ctx.defender) - effective_skill(&ctx.attacker))
    };
    let mut out = Vec::new();
    for def in &catalog.tactics {
        if def.is_attacker != is_attacker {
            continue;
        }
        let reasons = exclusion_reasons(def, ctx, side, advantage, &ctx.phase);
        let weight = if reasons.is_empty() { weight_of(def, ctx, side, advantage, &ctx.phase).unwrap_or(0.0) } else { 0.0 };
        out.push(CandidatePreview { id: def.id.clone(), weight, eligible: reasons.is_empty(), reasons });
    }
    out
}

fn apply_tactic_mods(mods: &mut BattleTacticModifiers, t: &TacticDef) {
    use aoww_types::cast::f64_to_f32;
    mods.attacker_damage += f64_to_f32(t.mods.attacker);
    mods.defender_damage += f64_to_f32(t.mods.defender);
    mods.combat_width += f64_to_f32(t.mods.combat_width);
    mods.attacker_speed += f64_to_f32(t.mods.attacker_movement_speed);
    mods.attacker_org_damage += f64_to_f32(t.mods.attacker_org_damage_modifier);
    mods.defender_org_damage += f64_to_f32(t.mods.defender_org_damage_modifier);
}

fn push_tactic_applied_note(notes: &mut Vec<String>, t: &TacticDef, side: &str) {
    use std::fmt::Write;
    let mut msg = format!("{side} tactic {} applies ", t.id);
    let mut any = false;
    for (name, v) in [
        ("attacker damage", t.mods.attacker),
        ("defender damage", t.mods.defender),
        ("combat width", t.mods.combat_width),
        ("attacker speed", t.mods.attacker_movement_speed),
        ("attacker org damage", t.mods.attacker_org_damage_modifier),
        ("defender org damage", t.mods.defender_org_damage_modifier),
    ] {
        if v != 0.0 {
            if any {
                msg.push_str(", ");
            }
            let _ = write!(msg, "{name} {v:+.2}");
            any = true;
        }
    }
    if !any {
        msg.push_str("no modifiers");
    }
    notes.push(msg);
}

fn pair_outcome_into(
    catalog: &TacticCatalog,
    attacker: &str,
    defender: &str,
    known_counters: Option<(bool, bool)>,
    notes: &mut Vec<String>,
) -> Result<(bool, bool, BattleTacticModifiers), String> {
    let att = catalog.get(attacker).ok_or_else(|| format!("unknown attacker tactic {attacker}"))?;
    let def = catalog.get(defender).ok_or_else(|| format!("unknown defender tactic {defender}"))?;
    // The file declares `countered_by` on the countered tactic: A is
    // countered when the enemy picks a tactic listed in A.countered_by.
    let (attacker_countered, defender_countered) =
        known_counters.unwrap_or_else(|| (att.countered_by.iter().any(|c| c == &def.id), def.countered_by.iter().any(|c| c == &att.id)));
    let mut mods = BattleTacticModifiers::default();
    let mut apply = |t: &TacticDef, countered: bool, side: &str, enemy: &str| {
        if countered {
            notes.push(format!("{side} tactic {} countered by {enemy}: effects disabled", t.id));
            return;
        }
        apply_tactic_mods(&mut mods, t);
        push_tactic_applied_note(notes, t, side);
    };
    apply(att, attacker_countered, "attacker", defender);
    apply(def, defender_countered, "defender", attacker);
    Ok((attacker_countered, defender_countered, mods))
}

/// Modifiers and counter flags for an explicit tactic pair, without battle
/// state: the shareable core of `resolve_round` (also used for fixtures and
/// host-side previews of a given pair).
pub fn pair_outcome(
    catalog: &TacticCatalog,
    attacker: &str,
    defender: &str,
) -> Result<(bool, bool, BattleTacticModifiers, Vec<String>), String> {
    let mut notes = Vec::new();
    let (attacker_countered, defender_countered, mods) = pair_outcome_into(catalog, attacker, defender, None, &mut notes)?;
    Ok((attacker_countered, defender_countered, mods, notes))
}

/// `pick` is countered when its own `countered_by` list contains the enemy's
/// picked tactic (the file declares countered_by on the countered side).
fn is_countered(catalog: &TacticCatalog, pick: Option<&str>, enemy: Option<&str>) -> bool {
    match (pick, enemy) {
        (Some(a), Some(d)) => catalog.get(a).is_some_and(|e| e.countered_by.iter().any(|c| c == d)),
        _ => false,
    }
}

/// Applies a picked tactic's `phase` change. A countered tactic's phase change
/// is disabled along with its other effects.
fn apply_phase_change(catalog: &TacticCatalog, phase: &mut PhaseName, id: Option<&str>, countered: bool) {
    if countered {
        return;
    }
    let Some(change) = id.and_then(|id| catalog.get(id)).and_then(|def| def.phase.as_ref()) else { return };
    *phase = match change {
        PhaseChange::Standard => PhaseName::Standard,
        PhaseChange::Named(name) => PhaseName::Named(name.clone()),
    };
}

fn current_modifiers_into(
    catalog: &TacticCatalog,
    st: &BattleTacticState,
    known_counters: Option<(bool, bool)>,
    notes: &mut Vec<String>,
) -> (bool, bool, BattleTacticModifiers) {
    match (st.attacker_tactic.as_deref(), st.defender_tactic.as_deref()) {
        (Some(a), Some(d)) => match pair_outcome_into(catalog, a, d, known_counters, notes) {
            Ok((ac, dc, mods)) => (ac, dc, mods),
            Err(e) => {
                notes.push(e);
                (false, false, BattleTacticModifiers::default())
            }
        },
        (Some(id), None) | (None, Some(id)) => {
            let Some(def) = catalog.get(id) else { return (false, false, BattleTacticModifiers::default()) };
            let mut mods = BattleTacticModifiers::default();
            apply_tactic_mods(&mut mods, def);
            notes.push(format!("tactic {id} applies alone (the other side picked nothing)"));
            (false, false, mods)
        }
        (None, None) => {
            notes.push("both sides picked nothing".to_string());
            (false, false, BattleTacticModifiers::default())
        }
    }
}

/// Modifiers of the current pair; a side that picked nothing contributes
/// nothing and cannot be countered.
pub fn current_modifiers(catalog: &TacticCatalog, st: &BattleTacticState) -> (BattleTacticModifiers, Vec<String>) {
    let mut notes = Vec::new();
    let (_, _, mods) = current_modifiers_into(catalog, st, None, &mut notes);
    (mods, notes)
}

/// Resolves the tactics for one hour of the battle (work order items 3-5):
/// re-selects when due (first pick of the engagement, or 12 hours since the
/// last pick, never twice in the same hour), resolves counters against the
/// current pair, updates the phase from non-countered picks in pick order
/// (loser first, winner second: the later change wins), and returns the
/// outcome with modifiers. Failing eligibility at commit time cannot corrupt
/// the state: a side with no eligible tactic simply picks nothing this round.
pub fn resolve_round(catalog: &TacticCatalog, st: &mut BattleTacticState, ctx: &BattleContext) -> RoundOutcome {
    let mut notes = Vec::new();
    let mut picked = false;
    let mut known_counters = None;
    let due = st.attacker_tactic.is_none() || st.defender_tactic.is_none() || ctx.hour >= st.next_reselect_hour;
    if due {
        let eff_att = effective_skill(&ctx.attacker);
        let eff_def = effective_skill(&ctx.defender);
        let att_advantage = eff_att - eff_def;
        let def_advantage = -att_advantage;
        // The initiative loser picks first and cannot react; the winner picks
        // second with the counter weight bonus. On a tie the defender picks
        // second (the bonus is 1.0 at advantage 0, so the order is immaterial).
        let attacker_picks_second = eff_att > eff_def;
        let (first_side, second_side): (&SideContext, &SideContext) =
            if attacker_picks_second { (&ctx.defender, &ctx.attacker) } else { (&ctx.attacker, &ctx.defender) };
        let (first_adv, second_adv) = if attacker_picks_second { (def_advantage, att_advantage) } else { (att_advantage, def_advantage) };
        let first_name = if attacker_picks_second { "defender" } else { "attacker" };
        let second_name = if attacker_picks_second { "attacker" } else { "defender" };

        let current_phase = st.phase.clone();
        let pool1 = build_pool_into(catalog, ctx, first_side, first_adv, None, false, &current_phase, &mut notes);
        let mut rng = rng_for(ctx, st);
        let first_pick = weighted_select(&pool1, &mut rng).and_then(|i| catalog.tactics.get(i)).map(|t| t.id.clone());
        if first_pick.is_none() {
            notes.push(format!("{first_name} side has no eligible tactic this round"));
        }
        let pool2 = build_pool_into(catalog, ctx, second_side, second_adv, first_pick.as_deref(), true, &current_phase, &mut notes);
        let second_pick = weighted_select(&pool2, &mut rng).and_then(|i| catalog.tactics.get(i)).map(|t| t.id.clone());
        if second_pick.is_none() {
            notes.push(format!("{second_name} side has no eligible tactic this round"));
        }
        let (att_id, def_id) = if attacker_picks_second { (second_pick, first_pick) } else { (first_pick, second_pick) };
        st.attacker_tactic = att_id.clone();
        st.defender_tactic = def_id.clone();
        st.last_pick_hour = ctx.hour;
        st.next_reselect_hour = ctx.hour.saturating_add(TACTIC_SWAP_FREQUENCY_HOURS);
        st.rounds += 1;
        picked = true;

        let att_countered = is_countered(catalog, att_id.as_deref(), def_id.as_deref());
        let def_countered = is_countered(catalog, def_id.as_deref(), att_id.as_deref());
        known_counters = Some((att_countered, def_countered));
        // Phase changes apply in pick order (loser first, winner second): the
        // later change wins. A countered tactic's change is disabled too.
        let (first_id, first_countered, second_id, second_countered) = if attacker_picks_second {
            (def_id.as_deref(), def_countered, att_id.as_deref(), att_countered)
        } else {
            (att_id.as_deref(), att_countered, def_id.as_deref(), def_countered)
        };
        apply_phase_change(catalog, &mut st.phase, first_id, first_countered);
        apply_phase_change(catalog, &mut st.phase, second_id, second_countered);
    }

    let (att_countered, def_countered, mods) = current_modifiers_into(catalog, st, known_counters, &mut notes);
    RoundOutcome {
        attacker_tactic: st.attacker_tactic.clone(),
        defender_tactic: st.defender_tactic.clone(),
        attacker_countered: att_countered,
        defender_countered: def_countered,
        phase: st.phase.clone(),
        picked_this_round: picked,
        modifiers: mods,
        notes,
    }
}

#[cfg(test)]
#[path = "land_tactics_runtime_tests.rs"]
mod tests;
