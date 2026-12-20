//! Pure deterministic land-combat selection, reinforcement, focus allocation,
//! and air/march modifier primitives independent of `World`.

/// A stack's attack is split over at most this many bordering enemy provinces.
pub const ATTACK_SPLIT_MAX: usize = 2;

#[derive(Clone, Copy, Default)]
pub struct CombatOut {
    pub controller: u16,
    pub pressure: i32,
    pub incoming: i32,
    /// On a capture: the strongest attacking province, whose divisions advance.
    pub from: u32,
    /// Candidate combat persists even when no reserve passes its hourly roll.
    pub reserve_battle_active: bool,
    /// Engine rule (docs/land.md#fort-damage): a fortified province attacked
    /// this hour, with the attackers' strongest damage multiplier; 0 otherwise.
    pub fort_siege: f32,
}

/// Country script sums frozen for one battle batch, including dynamic values.
/// Unknown negative reductions must not silently become a known zero.
#[derive(Clone, Copy, Debug)]
pub struct LandAirSuperiorityModifiers {
    pub bonus: Option<f32>,
    pub enemy_bonus: Option<f32>,
}

impl Default for LandAirSuperiorityModifiers {
    fn default() -> Self {
        Self { bonus: Some(0.0), enemy_bonus: Some(0.0) }
    }
}

/// Engine rule (`docs/land.md#ability-modifiers`): one division's active
/// ability effects on marching, supply and weather this hour.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AbilityMarch {
    pub org_loss_when_moving: f32,
    pub keep_dig_in: bool,
    pub heat_attrition: f32,
    pub attrition: f32,
    pub supplied_until_hour: u64,
}

/// Engine rule (`docs/country.md#occupation-threshold-schedule`): a province of
/// an occupied state whose resistance thresholds slow, wear down or keep off
/// the rails the units of the state's holder.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ControllerPenalty {
    pub province: u32,
    pub holder: u16,
    pub speed: f32,
    pub attrition: f32,
    pub no_rail: bool,
}

/// The penalty of `province` for units of `owner`, if any.
pub fn controller_penalty(penalties: &[ControllerPenalty], province: u32, owner: u16) -> Option<&ControllerPenalty> {
    penalties.binary_search_by_key(&(province, owner), |p| (p.province, p.holder)).ok().and_then(|i| penalties.get(i))
}

/// Hourly reserve reinforcement probability clamped to `0..=1`.
pub fn reinforce_chance_with_modifiers(
    reinforce_chance: f32,
    speed_reinforcement_bonus: f32,
    army_initiative_reinforce_factor: f32,
    infantry_base_speed_m_h: f32,
    speed_m_h: f32,
    initiative: f32,
    rate: f32,
) -> f32 {
    let faster = (speed_m_h / infantry_base_speed_m_h - 1.0).clamp(0.0, 2.0);
    (reinforce_chance + speed_reinforcement_bonus * faster + army_initiative_reinforce_factor * initiative + rate).clamp(0.0, 1.0)
}

/// Picks the candidates (in order) that fight this hour. When none held the line last hour (a new
/// battle) they fill the frontage in order; otherwise those that held it stay,
/// and each of the others joins when its `roll` is under its `chance` while there is room.
pub fn pick_front(
    candidates: Vec<(usize, f32, f32)>,
    width: f32,
    held: impl Fn(usize) -> bool,
    width_of: impl Fn(usize) -> f32,
    chance_of: impl Fn(usize) -> f32,
    roll_of: impl Fn(usize) -> f32,
) -> Vec<(usize, f32, f32)> {
    let continuing = candidates.iter().any(|c| held(c.0));
    pick_front_for_battle(candidates, width, continuing, held, width_of, chance_of, roll_of)
}

/// A continuing battle with no remaining line on this side has ended for that
/// side. Its reserves cannot replace a routed line without a reinforcement roll.
pub fn pick_front_for_battle(
    candidates: Vec<(usize, f32, f32)>,
    width: f32,
    continuing: bool,
    held: impl Fn(usize) -> bool,
    width_of: impl Fn(usize) -> f32,
    chance_of: impl Fn(usize) -> f32,
    roll_of: impl Fn(usize) -> f32,
) -> Vec<(usize, f32, f32)> {
    if !continuing {
        return candidates;
    }
    let (mut front, reserves): (Vec<_>, Vec<_>) = candidates.into_iter().partition(|c| held(c.0));
    let mut used: f32 = front.iter().map(|c| width_of(c.0)).sum();
    for c in reserves {
        if used >= width {
            break;
        }
        if roll_of(c.0) < chance_of(c.0) {
            used += width_of(c.0);
            front.push(c);
        }
    }
    front
}

/// Splits fire across targets in proportion to `score`, with no target
/// receiving more than `cap` of the fire while others can take it.
pub fn focus_shares(score: &[f32], cap: f32) -> Vec<f32> {
    let n = score.len();
    let total: f32 = score.iter().sum();
    if n == 0 {
        return Vec::new();
    }
    if total <= 0.0 {
        return vec![1.0 / n as f32; n];
    }
    let mut share: Vec<f32> = score.iter().map(|s| s / total).collect();
    if n < 2 || cap <= 0.0 || cap * (n as f32) < 1.0 {
        return share;
    }
    let mut capped = vec![false; n];
    loop {
        let over: Vec<usize> = capped.iter().zip(&share).enumerate().filter(|&(_, (&c, &s))| !c && s > cap).map(|(j, _)| j).collect();
        if over.is_empty() {
            return share;
        }
        for j in over {
            if let Some(c) = capped.get_mut(j) {
                *c = true;
            }
        }
        let left = 1.0 - capped.iter().filter(|&&c| c).count() as f32 * cap;
        let free: f32 = capped.iter().zip(score).filter(|&(&c, _)| !c).map(|(_, &s)| s).sum();
        let open = capped.iter().filter(|&&c| !c).count() as f32;
        for ((share_j, &c), &score_j) in share.iter_mut().zip(&capped).zip(score) {
            *share_j = if c {
                cap
            } else if free > 0.0 {
                score_j / free * left
            } else {
                left / open
            };
        }
    }
}

/// The native define comment gives AA relief `a * x^1.5 / (x^1.5 + b)`.
/// The archived Air war source gives linear superiority advantage above 50%.
pub fn air_superiority_multiplier(
    air_superiority_defense: f32,
    air_superiority_defense_steepness: f32,
    ratio: u16,
    aa: f32,
    impact: f32,
) -> f32 {
    let advantage = (2.0 * (ratio.min(100) as f32 / 100.0) - 1.0).max(0.0);
    let xp = (aa.max(0.0) as f64).powf(1.5);
    let relief = if xp == 0.0 { 0.0 } else { air_superiority_defense as f64 * xp / (xp + air_superiority_defense_steepness as f64) };
    (1.0 + impact * advantage * (1.0 - aoww_types::cast::f64_to_f32(relief))).max(0.0)
}

/// Native source keys establish provider/recipient scopes. Country and terrain
/// receiving modifiers add; multiplying the two scopes is documented inference
/// pending an original-game comparison (`docs/air.md#land-air-modifiers-20261011`).
pub fn land_air_superiority_penalty_scale(
    modifiers: &[LandAirSuperiorityModifiers],
    provider: u16,
    recipient: u16,
    terrain: f32,
) -> Option<f32> {
    let provider = modifiers.get(provider as usize).copied().unwrap_or_default().bonus?;
    let recipient = modifiers.get(recipient as usize).copied().unwrap_or_default().enemy_bonus?;
    if !terrain.is_finite() {
        return None;
    }
    let scale = (1.0 + provider).max(0.0) * (1.0 + recipient + terrain).max(0.0);
    scale.is_finite().then_some(scale)
}

/// Mean anti-air across ordered candidate `(owner, anti_air_attack)` entries, plus per-owner totals.
pub fn mean_anti_air_and_owners(entries: &[(u16, f32)]) -> (f32, Vec<(u16, f64)>) {
    if entries.is_empty() {
        return (0.0, Vec::new());
    }
    let mut owners = std::collections::BTreeMap::<u16, f64>::new();
    let mut total = 0.0f64;
    for &(owner, raw_aa) in entries {
        let aa = raw_aa.max(0.0) as f64;
        if aa > 0.0 {
            *owners.entry(owner).or_default() += aa;
        }
        total += aa;
    }
    (aoww_types::cast::f64_to_f32(total / entries.len() as f64), owners.into_iter().collect())
}

/// CAS fort damage mitigation factor (`1.0` when unfortified).
pub fn cas_fort_mitigation_factor(land_fort: f32, cas_fort_mitigation: i32, cas_fort_max_mitigation: i32) -> f32 {
    if land_fort > 0.0 { 1.0 - (land_fort * cas_fort_mitigation as f32).min(cas_fort_max_mitigation as f32) / 100.0 } else { 1.0 }
}

/// Caps available CAS sorties to enemy engaged frontage and scales ground attack proportionally.
pub fn cas_ground_attack_cap(available_cas: f32, enemy_width: f32, cas_per_enemy_width: f32, raw_ground_attack: f32) -> (f32, f32) {
    let z_cas = available_cas.min(enemy_width * cas_per_enemy_width).max(0.0);
    let ground_attack = raw_ground_attack * if available_cas > 0.0 { z_cas / available_cas } else { 0.0 };
    (z_cas, ground_attack)
}

/// Snapshot of scalar inputs for computing one attacking division's `(attack, defence)` multipliers.
#[derive(Clone, Copy, Debug)]
pub struct AttackerBaseInputs {
    pub soft_attack_mod: f32,
    pub core_attack_mod: f32,
    pub supply_lack: f32,
    pub supply_lack_attacker_attack: f32,
    pub supply_lack_attacker_defend: f32,
    pub manned: f32,
    pub ability_offence: f32,
    pub terrain_attack: Option<i8>,
    pub terrain_defense: i32,
    pub fort_level: f32,
    pub fort_attack_penalty: i32,
    pub fort_max_penalty: i32,
    pub special_fort_attack: f32,
    pub ability_fort_attack: f32,
    pub mud: bool,
    pub mud_attack_factor: i32,
    pub fuel_mult: f32,
    pub force_attack: bool,
}

/// Computes `(attack_mult, defend_mult)` for a land or amphibious attacker before landing penalties.
pub fn attacker_base_multipliers(i: &AttackerBaseInputs) -> (f32, f32) {
    let mut att = (1.0 + i.soft_attack_mod + i.core_attack_mod) * (1.0 + i.supply_lack_attacker_attack * i.supply_lack) * i.manned;
    att *= (1.0 + i.ability_offence).max(0.0);
    if let Some(ta) = i.terrain_attack {
        att *= 1.0 + ta as f32 / 100.0;
    }
    att *= 100.0 / i.terrain_defense.max(1) as f32;
    if i.fort_level > 0.0 {
        att *= 1.0 - (i.fort_level * i.fort_attack_penalty as f32).min(i.fort_max_penalty as f32) / 100.0;
        att *= (1.0 + i.special_fort_attack + i.ability_fort_attack).max(0.0);
    }
    if i.mud {
        att *= i.mud_attack_factor as f32 / 100.0;
    }
    att *= i.fuel_mult;
    if i.force_attack {
        att *= 1.25;
    }
    let def = (1.0 + i.supply_lack_attacker_defend * i.supply_lack) * i.manned * i.fuel_mult;
    (att, def)
}

/// Snapshot of scalar inputs for computing one defending division's `(attack, defence)` multipliers.
#[derive(Clone, Copy, Debug)]
pub struct DefenderBaseInputs {
    pub soft_attack_mod: f32,
    pub defense_mod: f32,
    pub core_attack_mod: f32,
    pub core_defense_mod: f32,
    pub supply_lack: f32,
    pub supply_lack_defender_attack: f32,
    pub supply_lack_defender_defend: f32,
    pub manned: f32,
    pub fuel_mult: f32,
    pub ability_defence: f32,
    pub entrench: f32,
    pub ability_entrenchment: f32,
    pub terrain_defense: Option<i8>,
    pub river_battle: bool,
    pub special_river_defense: f32,
    pub fort_battle: bool,
    pub special_fort_defense: f32,
    pub last_stand: bool,
}

/// Computes `(attack_mult, defend_mult)` for a defending division.
pub fn defender_base_multipliers(i: &DefenderBaseInputs) -> (f32, f32) {
    let att =
        (1.0 + i.soft_attack_mod + i.core_attack_mod) * (1.0 + i.supply_lack_defender_attack * i.supply_lack) * i.manned * i.fuel_mult;
    let mut def = (1.0 + i.defense_mod + i.core_defense_mod)
        * (1.0 + i.ability_defence).max(0.0)
        * (1.0 + i.entrench * (1.0 + i.ability_entrenchment).max(0.0) / 100.0)
        * (1.0 + i.supply_lack_defender_defend * i.supply_lack)
        * i.manned;
    def *= i.fuel_mult;
    if let Some(td) = i.terrain_defense {
        def *= 1.0 + td as f32 / 100.0;
    }
    if i.river_battle {
        def *= (1.0 + i.special_river_defense).max(0.0);
    }
    if i.fort_battle {
        def *= (1.0 + i.special_fort_defense).max(0.0);
    }
    if i.last_stand {
        def *= 1.4;
    }
    (att, def)
}

/// Fuel combat multiplier for a division (`1.0` when not fuel-tracked).
pub fn division_fuel_combat_multiplier(unit_fuel_per_mille: Option<i32>, min_mult: f32) -> f32 {
    if let Some(fuel) = unit_fuel_per_mille { min_mult + (1.0 - min_mult) * fuel.min(1000) as f32 / 1000.0 } else { 1.0 }
}

/// Splits CAS AA exposure (`planes`, `expected`) across defenders by AA weights, assigning exact remainder to the last defender (or `none_country` when unattributed).
pub fn split_cas_aa_exposure_weights(
    total_planes: f64,
    total_expected: f64,
    weights: &[(u16, f64)],
    none_country: u16,
) -> Vec<(u16, f64, f64)> {
    let valid: Vec<(u16, f64)> = weights.iter().copied().filter(|(_, w)| w.is_finite() && *w > 0.0).collect();
    let total: f64 = valid.iter().map(|(_, w)| *w).sum();
    if total <= 0.0 || !total.is_finite() {
        return vec![(none_country, total_planes, total_expected)];
    }
    let mut out = Vec::with_capacity(valid.len());
    let (mut planes_left, mut expected_left) = (total_planes, total_expected);
    for (at, &(defender, weight)) in valid.iter().enumerate() {
        let last = at + 1 == valid.len();
        let planes = if last { planes_left } else { (total_planes * weight / total).min(planes_left) };
        let expected = if last { expected_left } else { (total_expected * weight / total).min(expected_left) };
        out.push((defender, planes, expected));
        planes_left -= planes;
        expected_left -= expected;
    }
    out
}

/// Converts raw CAS damage into fixed-point micro-units relative to `max_stat`.
pub fn cas_damage_micro(damage: f32, max_stat: f32, full: i32) -> i32 {
    // `f32 -> f64` is exact, so this is `as i32` on the `f32` value.
    aoww_types::cast::f64_to_i32(f64::from(((damage / max_stat.max(0.01)) * full as f32 * 1000.0).clamp(0.0, i32::MAX as f32 / 4.0)))
}

/// Snapshot of one defending front slot used to allocate enemy attacks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AllocatedAttackTarget {
    pub hardness: f32,
    pub armor: f32,
    pub org_ratio: f32,
}

/// Snapshot of one attacking front slot used to allocate attacks across defenders.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AllocatedAttackSource {
    pub soft_attack: f32,
    pub hard_attack: f32,
    pub attack_mult: f32,
    pub piercing: f32,
    pub coordination_bonus: f32,
}

/// Splits each attacker's attacks across defenders using hardness-weighted raw
/// damage, armor/low-org target scoring, `focus_shares`, and `coordination_bonus`.
/// Returns `(rows[attacker][defender], scale)`.
pub fn allocated_attacks(
    defender_hardness: f32,
    enemy_attacks: f32,
    land_target_armor_penalty: f32,
    land_target_low_org_bonus: f32,
    land_target_focus_cap: f32,
    defenders: &[AllocatedAttackTarget],
    attackers: &[AllocatedAttackSource],
) -> (Vec<Vec<f32>>, f32) {
    let mut aimed = 0.0f32;
    let rows = attackers
        .iter()
        .map(|q| {
            aimed += (q.soft_attack * (1.0 - defender_hardness) + q.hard_attack * defender_hardness) * q.attack_mult;
            let raw: Vec<f32> = defenders
                .iter()
                .map(|p| ((q.soft_attack * (1.0 - p.hardness) + q.hard_attack * p.hardness) * q.attack_mult).max(0.0))
                .collect();
            let score: Vec<f32> = defenders
                .iter()
                .zip(&raw)
                .map(|(p, &r)| {
                    let pierce = if p.armor > q.piercing { land_target_armor_penalty } else { 1.0 };
                    let org = p.org_ratio.clamp(0.0, 1.0);
                    r * pierce * (1.0 + land_target_low_org_bonus * (1.0 - org))
                })
                .collect();
            let coordinated = q.coordination_bonus.clamp(0.0, 0.9);
            let best = score
                .iter()
                .enumerate()
                .fold(None::<(usize, f32)>, |best, (k, &score_k)| match best {
                    Some((b, score_b)) if score_b >= score_k => Some((b, score_b)),
                    _ => Some((k, score_k)),
                })
                .map(|(b, _)| b);
            raw.iter()
                .zip(focus_shares(&score, land_target_focus_cap))
                .enumerate()
                .map(|(k, (r, s))| r * ((1.0 - coordinated) * s + if Some(k) == best { coordinated } else { 0.0 }))
                .collect()
        })
        .collect();
    (rows, if aimed > 0.0 { enemy_attacks / aimed } else { 0.0 })
}

/// Snapshot of one defending/receiving division slot in `compute_take_damage`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TakeSlotTarget {
    pub owner: u16,
    pub base_absorb: f32,
    pub piercing: f32,
    pub hp: f32,
    pub org: f32,
    pub str_deflect: f32,
    pub org_deflect: f32,
    pub ability_str_damage: f32,
    pub ability_org_damage: f32,
}

/// Targeted combat modifier entry between `(attacker, defender)` countries.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TakeTargetedBonus {
    pub attacker: u16,
    pub defender: u16,
    pub attack_bonus: f32,
    pub defense_bonus_defending: f32,
    pub defense_bonus_attacking: f32,
}

/// Defines constants needed to resolve `compute_take_damage`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TakeDefines {
    pub avoid_hit_chance: f32,
    pub avoid_hit_chance_no_def: f32,
    pub str_armor_dice: f32,
    pub org_armor_dice: f32,
    pub str_dice: f32,
    pub org_dice: f32,
    pub str_damage_modifier: f32,
    pub org_damage_modifier: f32,
}

/// Per-slot damage and peace-credit weight output of `compute_take_damage`.
#[derive(Clone, Debug, PartialEq)]
pub struct TakeSlotOutcome {
    pub slot: usize,
    pub str_micro: i32,
    pub org_micro: i32,
    pub str_hp: f32,
    pub attack_total: f32,
    pub weights: Vec<(usize, f32)>,
}

/// Inputs for resolving per-slot damage in [`compute_take_damage`].
#[derive(Clone, Copy, Debug)]
pub struct TakeDamageInput<'a> {
    pub targets: &'a [TakeSlotTarget],
    pub enemy_owners: &'a [u16],
    pub enemy_attacks: f32,
    pub enemy_armor: f32,
    pub attacking: bool,
    pub org_factor: f32,
    pub full: i32,
    pub df: TakeDefines,
    pub targeted_combat: &'a [TakeTargetedBonus],
    pub allocated: &'a [Vec<f32>],
    pub scale: f32,
}

/// Resolves per-slot hit absorption, dice damage, deflection, and peace-credit
/// weights from `allocated_attacks` output without touching `World`.
pub fn compute_take_damage(input: TakeDamageInput<'_>) -> Vec<TakeSlotOutcome> {
    let TakeDamageInput {
        targets,
        enemy_owners,
        enemy_attacks,
        enemy_armor,
        attacking,
        org_factor,
        full,
        df,
        targeted_combat,
        allocated,
        scale,
    } = input;
    if targets.is_empty() || enemy_attacks <= 0.0 {
        return Vec::new();
    }
    let mean = |n: f32| (n + 1.0) / 2.0;
    let (hit, hit_no_def) = (1.0 - df.avoid_hit_chance / 100.0, 1.0 - df.avoid_hit_chance_no_def / 100.0);
    // `f32 -> f64` is exact, so this is `as i32` on the `f32` value.
    let to_millionths =
        |x: f32, max: f32| aoww_types::cast::f64_to_i32(f64::from(((x / max.max(0.01)) * full as f32 * 1000.0).min(i32::MAX as f32 / 4.0)));

    targets
        .iter()
        .enumerate()
        .map(|(slot, t)| {
            let mut raw_total = 0.0f32;
            let mut attack_bonus = 0.0f32;
            let mut attack_total = 0.0f32;
            let mut defence_bonus = 0.0f32;
            let mut weights = Vec::with_capacity(enemy_owners.len());
            for (k, &actor) in enemy_owners.iter().enumerate() {
                let a_bonus = if attacking {
                    0.0
                } else {
                    targeted_combat.iter().find(|x| x.attacker == actor && x.defender == t.owner).map_or(0.0, |x| x.attack_bonus)
                };
                let d_bonus = targeted_combat
                    .iter()
                    .find(|x| x.attacker == t.owner && x.defender == actor)
                    .map_or(0.0, |x| if attacking { x.defense_bonus_attacking } else { x.defense_bonus_defending });
                let raw = allocated.get(k).and_then(|row| row.get(slot)).copied().unwrap_or(0.0);
                let a = raw * (1.0 + a_bonus).max(0.0);
                raw_total += raw;
                attack_bonus += raw * ((1.0 + a_bonus).max(0.0) - 1.0);
                weights.push((k, a));
                attack_total += a;
                defence_bonus += a * d_bonus;
            }
            let each =
                if enemy_owners.is_empty() { enemy_attacks / targets.len() as f32 } else { scale * (raw_total + attack_bonus).max(0.0) };
            let absorb = if defence_bonus == 0.0 || attack_total <= 0.0 {
                t.base_absorb
            } else {
                t.base_absorb * (1.0 + defence_bonus / attack_total).max(0.0)
            };
            let hits = hit * each.min(absorb) + hit_no_def * (each - absorb).max(0.0);
            let (str_size, org_size) =
                if enemy_armor > t.piercing { (df.str_armor_dice, df.org_armor_dice) } else { (df.str_dice, df.org_dice) };
            let (str_dice, org_dice) = (mean(str_size), mean(org_size));
            let str_hp = hits * str_dice * df.str_damage_modifier * t.str_deflect * (1.0 + t.ability_str_damage).max(0.0);
            let org_pts = hits * org_dice * df.org_damage_modifier * t.org_deflect * org_factor * (1.0 + t.ability_org_damage).max(0.0);
            TakeSlotOutcome {
                slot,
                str_micro: to_millionths(str_hp, t.hp),
                org_micro: to_millionths(org_pts, t.org),
                str_hp,
                attack_total,
                weights,
            }
        })
        .collect()
}

/// Traces all map pixels crossed by a shortest-wrap straight paradrop route.
pub fn paradrop_route_pixels(width: usize, height: usize, from: (f32, f32), to: (f32, f32)) -> Option<Vec<usize>> {
    if width == 0 || height == 0 {
        return None;
    }
    let (x, y, tx, ty) = (from.0 as f64, from.1 as f64, to.0 as f64, to.1 as f64);
    if [x, y, tx, ty].iter().any(|v| !v.is_finite())
        || x < 0.0
        || x >= width as f64
        || tx < 0.0
        || tx >= width as f64
        || y < 0.0
        || y >= height as f64
        || ty < 0.0
        || ty >= height as f64
    {
        return None;
    }
    let mut dx = tx - x;
    if dx > width as f64 / 2.0 {
        dx -= width as f64;
    }
    if dx < -(width as f64 / 2.0) {
        dx += width as f64;
    }
    let dy = ty - y;
    let mut cuts = vec![0.0, 1.0];
    for (start, delta) in [(x, dx), (y, dy)] {
        if delta == 0.0 {
            continue;
        }
        let end = start + delta;
        for grid in aoww_types::cast::f64_to_i64(start.min(end).floor())..=aoww_types::cast::f64_to_i64(start.max(end).ceil()) {
            let t = (grid as f64 - start) / delta;
            if t > 0.0 && t < 1.0 {
                cuts.push(t);
            }
        }
    }
    cuts.sort_by(f64::total_cmp);
    cuts.dedup();
    let mut pixels = Vec::new();
    let mut add = |t: f64| {
        let (px, py) = (x + dx * t, y + dy * t);
        use aoww_types::cast::f64_to_i64;
        let (ix, iy) = (f64_to_i64(px.floor()), f64_to_i64(py.floor()));
        let xs = if (px - px.round()).abs() < 1e-9 { [f64_to_i64(px.round()) - 1, f64_to_i64(px.round())] } else { [ix, ix] };
        let ys = if (py - py.round()).abs() < 1e-9 { [f64_to_i64(py.round()) - 1, f64_to_i64(py.round())] } else { [iy, iy] };
        for xx in xs {
            for yy in ys {
                if yy >= 0 && yy < aoww_types::cast::to_i64(height) {
                    // `yy` is in `0..height` and `rem_euclid` of a positive width is in `0..width`,
                    // so both always convert.
                    if let (Ok(row), Ok(col)) = (usize::try_from(yy), usize::try_from(xx.rem_euclid(aoww_types::cast::to_i64(width)))) {
                        pixels.push(row * width + col);
                    }
                }
            }
        }
    };
    for (i, &t) in cuts.iter().enumerate() {
        add(t);
        if let Some(&next) = cuts.get(i + 1) {
            add((t + next) / 2.0);
        }
    }
    pixels.sort_unstable();
    pixels.dedup();
    Some(pixels)
}

/// Computes transport planes needed for a paradrop template weight and modifier factor.
pub fn paradrop_weighted_planes(plane_weight: f32, template_weight: Option<f64>, factor: f32) -> u32 {
    let Some(weight) = template_weight.filter(|w| w.is_finite() && *w >= 0.0) else {
        return u32::MAX;
    };
    aoww_types::cast::f64_to_u32(
        (plane_weight.max(0.0) as f64 * weight * (1.0 + factor as f64).max(0.0)).ceil().clamp(0.0, u32::MAX as f64),
    )
}

/// Computes the minimum retained strength when requisitioning from a division,
/// ensuring every equipment category and manpower retains its native minimum.
pub fn army_hq_requisition_strength_floor(minimum: f64, full_scale: i32, requirements: impl IntoIterator<Item = i64>) -> i32 {
    let mut strength = aoww_types::cast::f64_to_i32((minimum * full_scale as f64).ceil());
    for full in requirements {
        if full > 0 {
            let keep = f64_to_i128((full as f64 * minimum).ceil());
            strength =
                strength.max(wrap_i128_to_i32(((keep * full_scale as i128 + full as i128 - 1) / full as i128).min(full_scale as i128)));
        }
    }
    strength.min(full_scale)
}

/// `value as i128`: truncate toward zero, saturate at the bounds, NaN to 0.
#[allow(clippy::cast_possible_truncation)]
fn f64_to_i128(value: f64) -> i128 {
    value as i128
}

/// `value as i32`: the low 32 bits (two's complement), exactly as `as` narrows.
#[allow(clippy::cast_possible_truncation)]
fn wrap_i128_to_i32(value: i128) -> i32 {
    value as i32
}

/// Computes total attack and attack-weighted `(piercing, armor)` for a battle side.
pub fn side_aim(hardness: f32, slots: impl IntoIterator<Item = (f32, f32, f32, f32, f32)>) -> (f32, Option<(f32, f32)>) {
    let (mut total, mut pierce, mut armor) = (0.0, 0.0, 0.0);
    for (soft_attack, hard_attack, piercing, slot_armor, att) in slots {
        let a = (soft_attack * (1.0 - hardness) + hard_attack * hardness) * att;
        total += a;
        pierce += piercing * a;
        armor += slot_armor * a;
    }
    if total > 0.0 { (total, Some((pierce / total, armor / total))) } else { (total, None) }
}

pub fn passage_allows(table: &[bool], countries: usize, owner: u16, controller: u16, none_country: u16) -> bool {
    controller != none_country && table.get(owner as usize * countries + controller as usize).copied().unwrap_or(owner == controller)
}

/// Graph and flow-field inputs for [`next_hop_filtered`].
#[derive(Clone, Copy, Debug)]
pub struct NextHopInput<'a> {
    pub neighbors: &'a [u32],
    pub land: &'a [bool],
    pub field: &'a [u16],
    pub loc: u32,
    pub rail: Option<&'a [u8]>,
    pub rail_land: u8,
    pub no_hop: u32,
}

pub fn next_hop_filtered(input: NextHopInput<'_>, mut allowed: impl FnMut(usize) -> bool) -> u32 {
    let NextHopInput { neighbors, land, field, loc, rail, rail_land, no_hop } = input;
    if let Some(r) = rail
        && r.get(loc as usize) != Some(&rail_land)
    {
        return no_hop;
    }
    let Some(&here) = field.get(loc as usize) else { return no_hop };
    let mut best = (here, no_hop);
    for &q in neighbors {
        let qu = q as usize;
        // `allowed` runs exactly when it did before: after the land and rail tests pass.
        if land.get(qu) == Some(&true)
            && rail.is_none_or(|r| r.get(qu) == Some(&rail_land))
            && allowed(qu)
            && let Some(&fq) = field.get(qu)
            && fq < best.0
        {
            best = (fq, q);
        }
    }
    best.1
}

/// Inputs for [`fan_hop`].
#[derive(Clone, Copy, Debug)]
pub struct FanHopInput<'a> {
    pub neighbors: &'a [u32],
    pub land: &'a [bool],
    pub field: &'a [u16],
    pub controller: &'a [aoww_types::CountryId],
    pub loc: u32,
    pub owner: u16,
    pub rank: u32,
    pub unreached: u16,
    pub no_hop: u32,
}

pub fn fan_hop(input: FanHopInput<'_>) -> u32 {
    let FanHopInput { neighbors, land, field, controller, loc, owner, rank, unreached, no_hop } = input;
    const FAN_SLACK: u16 = 2;
    let Some(&here) = field.get(loc as usize) else { return no_hop };
    let mut c: [(u16, u32); 16] = [(unreached, no_hop); 16];
    let mut len = 0;
    for &q in neighbors {
        let qu = q as usize;
        if let (Some(&holder), Some(&true), Some(&fq)) = (controller.get(qu), land.get(qu), field.get(qu))
            && holder == owner
            && fq < here
            && let Some(slot) = c.get_mut(len)
        {
            *slot = (fq, q);
            len += 1;
        }
    }
    let Some(c) = c.get_mut(..len) else { return no_hop };
    c.sort_unstable();
    pick_fan(c, rank, FAN_SLACK, no_hop)
}

/// Inputs for [`spill_hop`].
#[derive(Clone, Copy, Debug)]
pub struct SpillHopInput<'a> {
    pub neighbors: &'a [u32],
    pub land: &'a [bool],
    pub field: &'a [u16],
    pub controller: &'a [aoww_types::CountryId],
    pub owner: u16,
    pub rank: u32,
    pub unreached: u16,
    pub no_hop: u32,
}

pub fn spill_hop(input: SpillHopInput<'_>) -> u32 {
    let SpillHopInput { neighbors, land, field, controller, owner, rank, unreached, no_hop } = input;
    let mut c: Vec<(u16, u32)> = neighbors
        .iter()
        .copied()
        .filter_map(|q| {
            let qu = q as usize;
            match (controller.get(qu), land.get(qu), field.get(qu)) {
                (Some(&holder), Some(&true), Some(&fq)) if holder == owner && fq != unreached => Some((fq, q)),
                _ => None,
            }
        })
        .collect();
    c.sort_unstable();
    pick_fan(&c, rank, 2, no_hop)
}

/// Among sorted `(field, province)` candidates, the ones within `slack` of the
/// best field take turns by `rank`; `no_hop` when there are none.
fn pick_fan(c: &[(u16, u32)], rank: u32, slack: u16, no_hop: u32) -> u32 {
    let Some(&(best, _)) = c.first() else { return no_hop };
    let good = c.iter().take_while(|x| x.0 <= best.saturating_add(slack)).count();
    c.get(rank as usize % good).map_or(no_hop, |x| x.1)
}

/// Inputs for [`division_template_change_xp_cost`].
#[derive(Clone, Copy, Debug)]
pub struct DivisionTemplateChangeXpInput<const N: usize> {
    pub before: [u8; N],
    pub after: [u8; N],
    pub layout_cost: Option<i32>,
    pub support_diffs: u32,
    pub support_extra_xor_ones: u32,
    pub support_extended_xor_ones: u32,
    pub group_cost_xp: i32,
    pub change_cost_xp: i32,
    pub support_cost_xp: i32,
}

/// Computes XP cost for changing a division template's battalions and support slots.
pub fn division_template_change_xp_cost<const N: usize>(input: DivisionTemplateChangeXpInput<N>) -> i32 {
    let DivisionTemplateChangeXpInput {
        before,
        after,
        layout_cost,
        support_diffs,
        support_extra_xor_ones,
        support_extended_xor_ones,
        group_cost_xp,
        change_cost_xp,
        support_cost_xp,
    } = input;
    let mut cost = 0i32;
    for (old, new) in before.into_iter().zip(after) {
        if old == 0 && new > 0 {
            cost = cost.saturating_add(group_cost_xp);
        }
        cost = cost.saturating_add((new as i32 - old as i32).abs().saturating_mul(change_cost_xp));
    }
    if let Some(lc) = layout_cost {
        cost = lc;
    }
    cost = cost.saturating_add(aoww_types::cast::to_i32(support_diffs) * support_cost_xp);
    cost = cost.saturating_add(aoww_types::cast::to_i32(support_extra_xor_ones) * support_cost_xp);
    cost = cost.saturating_add(aoww_types::cast::to_i32(support_extended_xor_ones) * support_cost_xp);
    cost
}

#[derive(Clone, Debug)]
pub struct CasSourceInput<'a> {
    pub source_index: usize,
    pub wing: u32,
    pub model: Option<u32>,
    pub owner: u16,
    pub planes: f64,
    pub targets: &'a std::collections::BTreeMap<u32, (f64, f64)>,
    pub window_hour: u32,
}

#[derive(Clone, Debug)]
pub struct CasRequestInput<'a> {
    pub owner: u16,
    pub province: u32,
    pub battle_side: u8,
    pub enemy_width: f32,
    pub payload_factor: f32,
    pub enemy_anti_air: f32,
    pub aa_countries: &'a [(u16, f64)],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CasAllocationEntry {
    pub source_index: usize,
    pub wing: u32,
    pub model: Option<u32>,
    pub planes: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CasAaExposureEntry {
    pub owner: u16,
    pub wing: u32,
    pub model: Option<u32>,
    pub hour: u32,
    pub defender: u16,
    pub planes: f64,
    pub expected: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CasAllocationSettlement {
    pub planes: Vec<f64>,
    pub payload: Vec<f64>,
    pub allocations: Vec<Vec<CasAllocationEntry>>,
    pub aa_exposures: Vec<CasAaExposureEntry>,
}

/// Distributes CAS source planes across active battle requests and computes AA exposures.
pub fn settle_cas_allocations(
    sources: &[CasSourceInput<'_>],
    requests: &[CasRequestInput<'_>],
    cas_per_enemy_width: f32,
    absolute_hour: u32,
    none_country: u16,
    aa_loss_fraction: impl Fn(f32) -> f64,
) -> CasAllocationSettlement {
    let mut slots = requests.iter().map(|r| (r.enemy_width * cas_per_enemy_width).max(0.0) as f64).collect::<Vec<_>>();
    let mut planes = vec![0.0f64; requests.len()];
    let mut payload = vec![0.0f64; requests.len()];
    let mut allocations = vec![Vec::new(); requests.len()];
    let mut aa_exposures = Vec::new();
    let mut ordered = sources.iter().filter(|s| s.window_hour == absolute_hour).collect::<Vec<_>>();
    ordered.sort_by_key(|s| (s.owner, s.wing, s.model));
    for source in ordered {
        let mut remaining = source.planes;
        let eligible = requests
            .iter()
            .enumerate()
            .filter(|(_, r)| r.owner == source.owner && source.targets.contains_key(&r.province))
            .map(|(i, _)| i)
            .collect::<Vec<_>>();
        while remaining > 1e-9 {
            let weight = eligible
                .iter()
                .filter_map(|&i| match (slots.get(i), requests.get(i)) {
                    (Some(&slot), Some(r)) if slot > 1e-9 => Some(r.enemy_width.max(0.0) as f64),
                    _ => None,
                })
                .sum::<f64>();
            if weight <= 0.0 {
                break;
            }
            let offered = remaining;
            let mut used = 0.0;
            for &i in &eligible {
                // `eligible` holds indices of `requests`, and every per-request vector has
                // one entry per request; `source.targets` contains each eligible province.
                let (Some(request), Some(&slot)) = (requests.get(i), slots.get(i)) else { continue };
                if slot <= 1e-9 {
                    continue;
                }
                let n = (offered * request.enemy_width.max(0.0) as f64 / weight).min(slot);
                let Some(&(night, attack)) = source.targets.get(&request.province) else { continue };
                for (other, other_slot) in requests.iter().zip(slots.iter_mut()) {
                    if other.province == request.province && other.battle_side == request.battle_side {
                        *other_slot = (*other_slot - n).max(0.0);
                    }
                }
                let (Some(planes_i), Some(payload_i), Some(allocations_i)) =
                    (planes.get_mut(i), payload.get_mut(i), allocations.get_mut(i))
                else {
                    continue;
                };
                *planes_i += n * night;
                *payload_i += n * attack * request.payload_factor.clamp(0.0, 1.0) as f64;
                used += n;
                allocations_i.push(CasAllocationEntry {
                    source_index: source.source_index,
                    wing: source.wing,
                    model: source.model,
                    planes: n * night,
                });
                let expected = n * aa_loss_fraction(request.enemy_anti_air);
                if n > 0.0 && expected > 0.0 {
                    for (defender, planes, expected) in split_cas_aa_exposure_weights(n, expected, request.aa_countries, none_country) {
                        aa_exposures.push(CasAaExposureEntry {
                            owner: source.owner,
                            wing: source.wing,
                            model: source.model,
                            hour: absolute_hour,
                            defender,
                            planes,
                            expected,
                        });
                    }
                }
            }
            if used <= 1e-9 {
                break;
            }
            remaining = (remaining - used).max(0.0);
        }
    }
    CasAllocationSettlement { planes, payload, allocations, aa_exposures }
}

#[cfg(test)]
#[path = "land_combat_unit_tests.rs"]
mod tests;
