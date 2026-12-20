use super::{
    ATTACK_MIN_ORG, BattleView, CasRequest, CombatOut, View, attack_target_in_stack, cas::division_fuel_combat_multiplier, front_line,
    is_front, land_air_superiority_penalty_scale, land_combat_intel_receipts,
};
use crate::LandHost;
use crate::division_template::experience_multiplier;
use crate::land_tactics::{TacticEnvironment, select_tactics};
use crate::railway_guns::apply_bombardment;
use aoww_data::defines::Defines;
use aoww_tactics::land_tactics_runtime::{BattleTacticState, current_modifiers};
use aoww_types::rng::{self, Stream};
use aoww_types::{CountryId, NONE, WeatherCondition, cast};
use aoww_world::state::division_template::DivProfile;
use aoww_world::state::paradrop::ParaDrop;
use aoww_world::state::peace::PeaceCombatCredit;
use aoww_world::types::{Division, TacticalDirective, UNREACHED};
use aoww_world::wars::Wars;
use aoww_world::{FULL, NO_HOP, RAIL_LAND, Static};
use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::Ordering::Relaxed;

#[derive(Default)]
struct CombatScratch {
    allocated_defenders: Vec<aoww_tactics::land_combat::AllocatedAttackTarget>,
    allocated_attackers: Vec<aoww_tactics::land_combat::AllocatedAttackSource>,
    take_targets: Vec<aoww_tactics::land_combat::TakeSlotTarget>,
    take_enemy_owners: Vec<u16>,
    take_targeted_combat: Vec<aoww_tactics::land_combat::TakeTargetedBonus>,
    aa_rows: Vec<usize>,
    aa_entries: Vec<(u16, f32)>,
    attackers: Vec<(usize, f32, f32)>,
    defenders: Vec<(usize, f32, f32)>,
    matchup_cache: Vec<((u16, bool), (f32, f32))>,
}

thread_local! {
    static COMBAT_SCRATCH: std::cell::RefCell<CombatScratch> = std::cell::RefCell::new(CombatScratch::default());
}

struct ScratchCandidates {
    vec: Vec<(usize, f32, f32)>,
    slot: fn(&mut CombatScratch) -> &mut Vec<(usize, f32, f32)>,
}

impl ScratchCandidates {
    fn take(slot: fn(&mut CombatScratch) -> &mut Vec<(usize, f32, f32)>) -> Self {
        let mut vec = COMBAT_SCRATCH.with(|cell| std::mem::take(slot(&mut cell.borrow_mut())));
        vec.clear();
        Self { vec, slot }
    }
}

impl std::ops::Deref for ScratchCandidates {
    type Target = Vec<(usize, f32, f32)>;
    fn deref(&self) -> &Self::Target {
        &self.vec
    }
}

impl std::ops::DerefMut for ScratchCandidates {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.vec
    }
}

impl Drop for ScratchCandidates {
    fn drop(&mut self) {
        let mut v = std::mem::take(&mut self.vec);
        v.clear();
        COMBAT_SCRATCH.with(|cell| {
            if let Ok(mut scratch) = cell.try_borrow_mut() {
                let slot = (self.slot)(&mut scratch);
                if v.capacity() >= slot.capacity() {
                    *slot = v;
                }
            }
        });
    }
}

/// One side of a battle: its fighting divisions and summed numbers.
#[derive(Default)]
pub struct Side {
    /// (division index, profile, attack multiplier, defence multiplier).
    pub front: Vec<(usize, DivProfile, f32, f32)>,
    /// Summed attacks this hour against the other side's hardness.
    pub attacks: f32,
    /// Attack-weighted piercing and armour, for armour checks.
    pub piercing: f32,
    pub armor: f32,
    pub hardness: f32,
}

impl Side {
    /// Fills the frontage with `candidates` in order until `width` is used,
    /// then totals the side's numbers.
    pub fn new(
        bt: &BattleView,
        df: &Defines,
        candidates: &[(usize, f32, f32)],
        width: f32,
        enemies: &[u16],
        bonuses: &HashMap<String, f32>,
    ) -> Side {
        let mut side = Side::default();
        let mut used = 0.0;
        for &(i, att, def) in candidates {
            if used >= width {
                break;
            }
            let Some(d) = bt.divisions.get(i) else {
                continue;
            };
            let mut p = bt.profile(d);
            if let Some(m) = bt.extras.country_mods.get(d.owner.index()).filter(|m| m.armor_factor != 0.0) {
                p.armor *= (1.0 + m.armor_factor).max(0.0);
            }
            let training = bt.extras.country_mods.get(d.owner.index()).map_or(0.0, |m| m.max_training);
            let exp = if training != 0.0 {
                cast::f32_to_u16((f32::from(d.exp) / (1.0 + training).max(0.1)).round().clamp(0.0, 10_000.0))
            } else {
                d.exp
            };
            let experience = experience_multiplier(exp, &df.unit_exp_levels, df.experience_combat_factor);
            p.soft_attack *= experience;
            p.hard_attack *= experience;
            p.defense *= experience;
            p.breakthrough *= experience;
            p.breakthrough *= (1.0 + bt.extras.ability(d).breakthrough).max(0.0);
            if !enemies.is_empty() && enemies.iter().all(|&enemy| bt.active_ciphers.contains(&(d.owner.raw(), enemy))) {
                p.defense *= 1.0 + bonuses.get("defense_bonus_against").copied().unwrap_or(0.0);
                p.breakthrough *= 1.0 + bonuses.get("breakthrough_bonus_against").copied().unwrap_or(0.0);
            }
            if d.leader_attack != 0 || d.leader_defense != 0 || d.planning != 0 {
                let (a, g) = (1.0 + (d.leader_attack as f32 + d.planning as f32) / 1000.0, 1.0 + d.leader_defense as f32 / 1000.0);
                p.soft_attack *= a;
                p.hard_attack *= a;
                p.defense *= g;
                p.breakthrough *= a;
            }
            if !bt.paradrops.is_empty()
                && bt
                    .paradrops
                    .binary_search_by_key(&d.id, |x| x.division)
                    .ok()
                    .and_then(|k| bt.paradrops.get(k))
                    .is_some_and(|pd| pd.combat_penalty_active_at_hour(bt.hour, df))
            {
                let m = 1.0 + df.paradrop_penalty;
                p.soft_attack *= m;
                p.hard_attack *= m;
                p.defense *= m;
                p.breakthrough *= m;
            }
            if !bt.landings.is_empty()
                && let Some(landing) = bt.landings.binary_search_by_key(&d.id, |x| x.division).ok().and_then(|k| bt.landings.get(k))
            {
                let mods = bt.extras.landing_mods(d);
                let unit = bt.combat(d).map_or((0.0, 0.0), |c| (c.amphibious_attack, c.amphibious_defense));
                let (attack, defence) = landing.modifiers_with_unit(bt.hour, df, &mods, unit.0, unit.1);
                p.soft_attack *= attack;
                p.hard_attack *= attack;
                p.breakthrough *= attack;
                p.defense *= defence;
            }
            used += p.width;
            side.front.push((i, p, att, def));
        }
        let n = side.front.len().max(1) as f32;
        side.hardness = side.front.iter().map(|f| f.1.hardness).sum::<f32>() / n;
        let over =
            if width > 0.0 && used > width { ((used - width) / width * df.over_width_penalty).min(df.over_width_penalty_max) } else { 0.0 };
        for f in &mut side.front {
            f.2 *= 1.0 - over;
        }
        side
    }

    /// Attacks against an enemy of `hardness`, and attack-weighted armour and piercing.
    pub fn aim(&mut self, hardness: f32) {
        let (total, weighted) = aoww_tactics::land_combat::side_aim(
            hardness,
            self.front.iter().map(|(_, p, att, _)| (p.soft_attack, p.hard_attack, p.piercing, p.armor, *att)),
        );
        self.attacks = total;
        if let Some((pierce, armor)) = weighted {
            self.piercing = pierce;
            self.armor = armor;
        }
    }

    pub fn allocated_attacks(&self, bt: &BattleView, df: &Defines, enemy: &Side) -> (Vec<Vec<f32>>, f32) {
        COMBAT_SCRATCH.with(|cell| {
            let mut scratch = cell.borrow_mut();
            let CombatScratch { allocated_defenders, allocated_attackers, .. } = &mut *scratch;
            allocated_defenders.clear();
            allocated_defenders.extend(self.front.iter().map(|&(i, p, _, _)| aoww_tactics::land_combat::AllocatedAttackTarget {
                hardness: p.hardness,
                armor: p.armor,
                org_ratio: bt.divisions.get(i).map_or(0.0, |d| d.org as f32 / FULL as f32).clamp(0.0, 1.0),
            }));
            allocated_attackers.clear();
            allocated_attackers.extend(enemy.front.iter().map(|&(attacker, q, attack, _)| {
                aoww_tactics::land_combat::AllocatedAttackSource {
                    soft_attack: q.soft_attack,
                    hard_attack: q.hard_attack,
                    attack_mult: attack,
                    piercing: q.piercing,
                    coordination_bonus: cast::f64_to_f32(
                        f64::from(
                            bt.divisions
                                .get(attacker)
                                .and_then(|d| bt.extras.country_mods.get(d.owner.index()))
                                .map_or(0.0, |m| m.coordination_bonus),
                        )
                        .clamp(0.0, 0.9),
                    ),
                }
            }));
            aoww_tactics::land_combat::allocated_attacks(
                self.hardness,
                enemy.attacks,
                df.land_target_armor_penalty,
                df.land_target_low_org_bonus,
                df.land_target_focus_cap,
                allocated_defenders,
                allocated_attackers,
            )
        })
    }

    pub fn take(&self, bt: &BattleView, df: &Defines, enemy: &Side, attacking: bool, org_factor: f32) {
        if self.front.is_empty() || enemy.attacks <= 0.0 {
            return;
        }

        let (allocated, scale) = self.allocated_attacks(bt, df, enemy);
        let outcomes = COMBAT_SCRATCH.with(|cell| {
            let mut scratch = cell.borrow_mut();
            let CombatScratch { take_targets, take_enemy_owners, take_targeted_combat, .. } = &mut *scratch;
            take_targets.clear();
            take_targets.extend(self.front.iter().map(|&(i, p, _, def)| {
                let pierced = p.armor <= enemy.piercing;
                let (str_deflect, org_deflect) = if let Some(rules) = &df.land_piercing {
                    let factor = rules.damage_factor(enemy.piercing, p.armor);
                    (factor, factor)
                } else if pierced {
                    (1.0, 1.0)
                } else {
                    (df.str_armor_deflection, df.org_armor_deflection)
                };
                let (owner, ability) = bt.divisions.get(i).map_or((NONE, Default::default()), |d| (d.owner.raw(), bt.extras.ability(d)));
                aoww_tactics::land_combat::TakeSlotTarget {
                    owner,
                    base_absorb: (if attacking { p.breakthrough } else { p.defense }) * def,
                    piercing: p.piercing,
                    hp: p.hp,
                    org: p.org,
                    str_deflect,
                    org_deflect,
                    ability_str_damage: ability.str_damage,
                    ability_org_damage: ability.org_damage,
                }
            }));
            take_enemy_owners.clear();
            take_enemy_owners.extend(enemy.front.iter().map(|&(j, _, _, _)| bt.divisions.get(j).map_or(NONE, |d| d.owner.raw())));
            let targeted_combat: &[aoww_tactics::land_combat::TakeTargetedBonus] = if bt.targeted_combat.is_empty() {
                &[]
            } else {
                take_targeted_combat.clear();
                take_targeted_combat.extend(bt.targeted_combat.iter().map(
                    |&(attacker, defender, attack_bonus, defense_bonus_defending, defense_bonus_attacking)| {
                        aoww_tactics::land_combat::TakeTargetedBonus {
                            attacker,
                            defender,
                            attack_bonus,
                            defense_bonus_defending,
                            defense_bonus_attacking,
                        }
                    },
                ));
                take_targeted_combat.as_slice()
            };
            aoww_tactics::land_combat::compute_take_damage(aoww_tactics::land_combat::TakeDamageInput {
                targets: take_targets,
                enemy_owners: take_enemy_owners,
                enemy_attacks: enemy.attacks,
                enemy_armor: enemy.armor,
                attacking,
                org_factor,
                full: FULL,
                df: aoww_tactics::land_combat::TakeDefines {
                    avoid_hit_chance: df.avoid_hit_chance,
                    avoid_hit_chance_no_def: df.avoid_hit_chance_no_def,
                    str_armor_dice: df.str_armor_dice,
                    org_armor_dice: df.org_armor_dice,
                    str_dice: df.str_dice,
                    org_dice: df.org_dice,
                    str_damage_modifier: df.str_damage_modifier,
                    org_damage_modifier: df.org_damage_modifier,
                },
                targeted_combat,
                allocated: &allocated,
                scale,
            })
        });
        for outcome in outcomes {
            let Some(&(i, p, _, _)) = self.front.get(outcome.slot) else {
                continue;
            };
            if let Some(ledger) = bt.peace_credit {
                let total = outcome.attack_total as f64;
                if total > 0.0 {
                    let mut ledger = ledger.borrow_mut();
                    for &(k, a) in &outcome.weights {
                        let weight = a as f64 / total;
                        if weight > 0.0
                            && let Some(&(j, _, _, _)) = enemy.front.get(k)
                            && let (Some(att_div), Some(def_div)) = (bt.divisions.get(j), bt.divisions.get(i))
                        {
                            ledger.push(PeaceCombatCredit {
                                hour: bt.hour,
                                attacker: bt.belligerent(att_div),
                                defender: bt.belligerent(def_div),
                                victim: aoww_types::cast::to_u32(i),
                                hp: outcome.str_hp as f64 * weight,
                                strength_fraction: (outcome.str_hp / p.hp.max(0.01)) as f64 * weight,
                            });
                        }
                    }
                }
            }
            if let Some(slot) = bt.dmg_org.get(i) {
                slot.fetch_add(outcome.org_micro, Relaxed);
            }
            if let Some(slot) = bt.dmg_str.get(i) {
                slot.fetch_add(outcome.str_micro, Relaxed);
            }
        }
    }
}

pub fn battle_one(v: &View, bt: &BattleView, host: &dyn LandHost, p: usize, pressure: i32) -> CombatOut {
    battle_one_with_sea(v, bt, host, p, pressure, &[], &[])
}

/// Sea attackers are absent from the land index and fight only their own target.
pub fn battle_one_with_sea(
    v: &View,
    bt: &BattleView,
    host: &dyn LandHost,
    p: usize,
    pressure: i32,
    arrivals: &[(usize, u32)],
    at_sea: &[bool],
) -> CombatOut {
    battle_one_with_tactics(v, bt, host, p, pressure, arrivals, at_sea, None)
}

pub fn battle_one_with_tactics(
    v: &View,
    bt: &BattleView,
    host: &dyn LandHost,
    p: usize,
    pressure: i32,
    arrivals: &[(usize, u32)],
    at_sea: &[bool],
    mut tactics: Option<(&TacticEnvironment, &mut Option<BattleTacticState>)>,
) -> CombatOut {
    let st = v.st;
    let Some(&c) = v.controller.get(p) else {
        if let Some((_, slot)) = tactics {
            *slot = None;
        }
        return CombatOut { controller: NONE, pressure: 0, incoming: 0, from: NO_HOP, reserve_battle_active: false, fort_siege: 0.0 };
    };
    let quiet = CombatOut { controller: c.raw(), pressure: 0, incoming: 0, from: NO_HOP, reserve_battle_active: false, fort_siege: 0.0 };
    if !st.land.get(p).copied().unwrap_or(false) || c == NONE {
        if let Some((_, slot)) = tactics {
            *slot = None;
        }
        return quiet;
    }
    let terrain = st.prov_terrain.get(p).copied().unwrap_or(u8::MAX) as usize;
    let land_fort = v.land_forts.get(p).copied().unwrap_or(0) as f32 * bt.extras.state_fort_factor(aoww_types::cast::to_u32(p), false);
    let mud = v.weather.get(p).copied() == Some(WeatherCondition::Mud);

    let mut attackers = ScratchCandidates::take(|s| &mut s.attackers);
    let mut from_count: Vec<(u32, u32)> = Vec::new();
    let mut attacker_country = NONE;
    let mut river_battle = false;
    let mut fort_siege = 0.0f32;
    for (q, border_river) in st.map.neighbors_with_river(p) {
        let qu = q as usize;
        if !v.controller.get(qu).is_some_and(|qc| v.wars.at_war(c.raw(), qc.raw())) {
            continue;
        }
        let river = st.defines.river_class(border_river);
        let before = attackers.len();
        let mut choices = None;
        for i in bt.in_province(qu) {
            let Some(d) = bt.divisions.get(i) else {
                continue;
            };
            if d.strength <= 0 || (d.org < ATTACK_MIN_ORG && bt.extras.ability_combat.is_empty()) {
                continue;
            }
            let bell = bt.belligerent(d);
            if !v.wars.at_war(c.raw(), bell)
                || (d.org >= ATTACK_MIN_ORG
                    && d.next != NO_HOP
                    && d.next != aoww_types::cast::to_u32(p)
                    && (d.manual
                        || (st.land.get(d.next as usize).copied().unwrap_or(false)
                            && v.controller.get(d.next as usize).is_some_and(|nc| v.wars.at_war(bell, nc.raw())))))
                || attack_target_in_stack(v, bt, d, qu, bell, &mut choices) != aoww_types::cast::to_u32(p)
            {
                continue;
            }
            let e = d.owner.index();
            let lack = bt.supply_lack(d, p, st);
            let ability = bt.extras.ability(d);
            let tc = bt.combat(d);
            let mut att = (1.0 + v.soft_attack.get(e).copied().unwrap_or(0.0) + bt.extras.core_modifiers(st, d.owner, p).0)
                * (1.0 + st.defines.combat_supply_lack_attacker_attack * lack)
                * d.strength as f32
                / FULL as f32;
            att *= (1.0 + ability.offence).max(0.0);
            if let Some(tc) = tc
                && let Some(&atk) = tc.terrain_attack.get(terrain)
            {
                att *= 1.0 + atk as f32 / 100.0;
            }
            att *= 100.0 / st.terrain_defense.get(p).copied().unwrap_or(100).max(1) as f32;
            if land_fort > 0.0 {
                att *= 1.0 - (land_fort * st.defines.land_fort_attack_penalty as f32).min(st.defines.land_fort_max_penalty as f32) / 100.0;
                att *= (1.0 + tc.map_or(0.0, |tc| tc.special.fort_attack) + ability.fort_attack).max(0.0);
                fort_siege =
                    fort_siege.max((1.0 + ability.fortification_damage).max(0.0) * (1.0 + ability.fortification_collateral).max(0.0));
            }
            if let Some(class) = river {
                let against = bt.extras.country_mods.get(c.index()).map_or(0.0, |m| m.river_crossing_against);
                let river_atk = st.defines.river_attack.get(class).copied().unwrap_or(0.0);
                let crossing = if ability.river_crossing != 0.0 || against != 0.0 {
                    river_atk * (1.0 + ability.river_crossing + against).max(0.0)
                } else {
                    river_atk
                };
                att *= (1.0 + crossing + tc.map_or(0.0, |tc| tc.special.river_attack) + ability.river_attack).max(0.0);
                river_battle = true;
            }
            if mud || v.weather.get(qu).copied() == Some(WeatherCondition::Mud) {
                att *= st.defines.mud_attack_factor as f32 / 100.0;
            }
            let fuel_mult = division_fuel_combat_multiplier(v, bt, i);
            att *= fuel_mult;
            if d.directive == TacticalDirective::ForceAttack {
                att *= 1.25;
            }
            attackers.push((
                i,
                att,
                (1.0 + st.defines.combat_supply_lack_attacker_defend * lack) * d.strength as f32 / FULL as f32 * fuel_mult,
            ));
            attacker_country = bell;
        }
        if attackers.len() > before {
            from_count.push((aoww_types::cast::to_u32(attackers.len() - before), q));
        }
    }
    let before_air = attackers.len();
    for i in bt.in_province(p) {
        let Some(d) = bt.divisions.get(i) else {
            continue;
        };
        if d.strength <= 0
            || d.org < ATTACK_MIN_ORG
            || !v.wars.at_war(c.raw(), bt.belligerent(d))
            || !bt
                .paradrops
                .binary_search_by_key(&d.id, |x| x.division)
                .ok()
                .and_then(|k| bt.paradrops.get(k))
                .is_some_and(|pd| pd.target == aoww_types::cast::to_u32(p))
        {
            continue;
        }
        let lack = bt.supply_lack(d, p, st);
        let manned = d.strength as f32 / FULL as f32;
        let ability = bt.extras.ability(d);
        let tc = bt.combat(d);
        let (att, def) = aoww_tactics::land_combat::attacker_base_multipliers(&aoww_tactics::land_combat::AttackerBaseInputs {
            soft_attack_mod: v.soft_attack.get(d.owner.index()).copied().unwrap_or(0.0),
            core_attack_mod: bt.extras.core_modifiers(st, d.owner, p).0,
            supply_lack: lack,
            supply_lack_attacker_attack: st.defines.combat_supply_lack_attacker_attack,
            supply_lack_attacker_defend: st.defines.combat_supply_lack_attacker_defend,
            manned,
            ability_offence: ability.offence,
            terrain_attack: tc.and_then(|c| c.terrain_attack.get(terrain).copied()),
            terrain_defense: st.terrain_defense.get(p).copied().unwrap_or(100),
            fort_level: land_fort,
            fort_attack_penalty: st.defines.land_fort_attack_penalty,
            fort_max_penalty: st.defines.land_fort_max_penalty,
            special_fort_attack: tc.map_or(0.0, |c| c.special.fort_attack),
            ability_fort_attack: ability.fort_attack,
            mud,
            mud_attack_factor: st.defines.mud_attack_factor,
            fuel_mult: division_fuel_combat_multiplier(v, bt, i),
            force_attack: d.directive == TacticalDirective::ForceAttack,
        });
        attackers.push((i, att, def));
        attacker_country = bt.belligerent(d);
    }
    if attackers.len() > before_air {
        from_count.push((aoww_types::cast::to_u32(attackers.len() - before_air), NO_HOP));
    }
    let before_sea = attackers.len();
    for &(i, target) in arrivals {
        let Some(d) = bt.divisions.get(i) else {
            continue;
        };
        if target as usize != p
            || !at_sea.get(i).copied().unwrap_or(false)
            || d.strength <= 0
            || d.org < ATTACK_MIN_ORG
            || !v.wars.at_war(c.raw(), bt.belligerent(d))
        {
            continue;
        }
        let lack = bt.supply_lack(d, p, st);
        let manned = d.strength as f32 / FULL as f32;
        let fort = v.coastal_forts.get(p).copied().unwrap_or(0) as f32 * bt.extras.state_fort_factor(aoww_types::cast::to_u32(p), true);
        let ability = bt.extras.ability(d);
        let tc = bt.combat(d);
        let (mut att, mut defence) = aoww_tactics::land_combat::attacker_base_multipliers(&aoww_tactics::land_combat::AttackerBaseInputs {
            soft_attack_mod: v.soft_attack.get(d.owner.index()).copied().unwrap_or(0.0),
            core_attack_mod: bt.extras.core_modifiers(st, d.owner, p).0,
            supply_lack: lack,
            supply_lack_attacker_attack: st.defines.combat_supply_lack_attacker_attack,
            supply_lack_attacker_defend: st.defines.combat_supply_lack_attacker_defend,
            manned,
            ability_offence: ability.offence,
            terrain_attack: tc.and_then(|c| c.terrain_attack.get(terrain).copied()),
            terrain_defense: st.terrain_defense.get(p).copied().unwrap_or(100),
            fort_level: fort,
            fort_attack_penalty: st.defines.coastal_fort_attack_penalty,
            fort_max_penalty: st.defines.coastal_fort_max_penalty,
            special_fort_attack: tc.map_or(0.0, |c| c.special.fort_attack),
            ability_fort_attack: ability.fort_attack,
            mud,
            mud_attack_factor: st.defines.mud_attack_factor,
            fuel_mult: division_fuel_combat_multiplier(v, bt, i),
            force_attack: false,
        });
        let landing_mods = bt.extras.landing_mods(d);
        if let Some(landing) = bt.landings.binary_search_by_key(&d.id, |l| l.division).ok().and_then(|k| bt.landings.get(k))
            && landing.progress_with_country(bt.hour, &st.defines, &landing_mods) >= 1.0
        {
            let unit = tc.map_or((0.0, 0.0), |c| (c.amphibious_attack, c.amphibious_defense));
            att *= landing.attack_penalty_with_unit(&st.defines, &landing_mods, unit.0);
            defence *= landing.defence_penalty_with_unit(&st.defines, &landing_mods, unit.1);
        }
        if d.directive == TacticalDirective::ForceAttack {
            att *= 1.25;
        }
        attackers.push((i, att, defence));
        attacker_country = bt.belligerent(d);
    }
    if attackers.len() > before_sea {
        from_count.push((aoww_types::cast::to_u32(attackers.len() - before_sea), NO_HOP));
    }
    if attackers.is_empty() {
        if let Some((_, slot)) = tactics {
            *slot = None;
        }
        return quiet;
    }
    let from = from_count.iter().max_by_key(|&&(n, q)| (n, std::cmp::Reverse(q))).map_or(NO_HOP, |&(_, q)| q);

    let entrench = v.prov_entrench.get(p).copied().unwrap_or(0) as f32;
    let mut defenders = ScratchCandidates::take(|s| &mut s.defenders);
    for i in bt.in_province(p) {
        let Some(d) = bt.divisions.get(i) else {
            continue;
        };
        let ability = bt.extras.ability(d);
        if d.strength <= 0
            || (d.org <= 0 && !(ability.cannot_retreat_defending && ability.previous_battle == Some(aoww_types::cast::to_u32(p))))
            || v.wars.at_war(c.raw(), bt.belligerent(d))
        {
            continue;
        }
        let o = d.owner.index();
        let manned = d.strength as f32 / FULL as f32;
        let lack = bt.supply_lack(d, p, st);
        let core_mods = bt.extras.core_modifiers(st, d.owner, p);
        let tc = bt.combat(d);
        let (att, def) = aoww_tactics::land_combat::defender_base_multipliers(&aoww_tactics::land_combat::DefenderBaseInputs {
            soft_attack_mod: v.soft_attack.get(o).copied().unwrap_or(0.0),
            defense_mod: v.defense.get(o).copied().unwrap_or(0.0),
            core_attack_mod: core_mods.0,
            core_defense_mod: core_mods.1,
            supply_lack: lack,
            supply_lack_defender_attack: st.defines.combat_supply_lack_defender_attack,
            supply_lack_defender_defend: st.defines.combat_supply_lack_defender_defend,
            manned,
            fuel_mult: division_fuel_combat_multiplier(v, bt, i),
            ability_defence: ability.defence,
            entrench,
            ability_entrenchment: ability.entrenchment,
            terrain_defense: tc.and_then(|c| c.terrain_defense.get(terrain).copied()),
            river_battle: river_battle && tc.is_some(),
            special_river_defense: tc.map_or(0.0, |c| c.special.river_defense),
            fort_battle: tc.is_some()
                && (land_fort > 0.0 || (attackers.len() > before_sea && v.coastal_forts.get(p).copied().unwrap_or(0) > 0)),
            special_fort_defense: tc.map_or(0.0, |c| c.special.fort_defense),
            last_stand: d.directive == TacticalDirective::LastStand,
        });
        defenders.push((i, att, def));
    }
    if defenders.is_empty() {
        let bonus =
            tactics.as_ref().and_then(|(_, slot)| slot.as_ref()).map_or(0.0, |s| current_modifiers(&st.land_tactics, s).0.attacker_speed);
        let terrain_spd = st.terrain_speed.get(p).copied().unwrap_or(100);
        let speed = cast::f32_to_i32((4000 * terrain_spd / 100).max(1) as f32 * (1.0 + bonus).max(0.01)).max(1);
        let hours = if from == NO_HOP { 1 } else { (edge_length(st, from, aoww_types::cast::to_u32(p)) / speed).max(1) };
        return if pressure + 1 >= hours {
            CombatOut { controller: attacker_country, pressure: 0, incoming: 0, from, ..quiet }
        } else {
            CombatOut { controller: c.raw(), pressure: pressure + 1, incoming: 0, from: NO_HOP, ..quiet }
        };
    }

    let (w, support_w) = st.prov_width.get(p).copied().unwrap_or((70, 35));
    let width = w as f32 + support_w as f32 * from_count.len().saturating_sub(1) as f32;
    let tactic_mods = match tactics.as_mut() {
        Some((env, slot)) => select_tactics(v.st, bt.divisions, bt.hour, p, &attackers, &defenders, env, slot, &|side| {
            let base = Side::new(bt, &v.st.defines, side, width, &[], &v.st.intel_data.active_cipher_modifiers);
            let used: f32 = base.front.iter().map(|f| f.1.width).sum();
            (base.hardness, base.front.len() < side.len(), used >= width)
        }),
        None => Default::default(),
    };
    let width = width * (1.0 + tactic_mods.combat_width).max(0.01);
    let df = &*st.defines;
    let stack_limit = df.stacking_start as usize + df.stacking_extra as usize * from_count.len().saturating_sub(1);
    let stacking = |n: usize| 1.0 - df.stacking_penalty * n.saturating_sub(stack_limit) as f32;
    let (sa, sd) = (stacking(attackers.len()), stacking(defenders.len()));
    for a in attackers.iter_mut() {
        a.1 *= sa;
    }
    for d in defenders.iter_mut() {
        d.1 *= sd;
        d.2 *= sd;
    }
    if let Some(pd) =
        bt.extras.province_defence.binary_search_by_key(&cast::to_u32(p), |x| x.0).ok().and_then(|k| bt.extras.province_defence.get(k))
    {
        let factor = (1.0 + pd.1).max(0.0);
        for d in defenders.iter_mut() {
            d.2 *= factor;
        }
    }
    let (cand_att_countries, cand_def_countries) = (sorted_belligerents(bt, &attackers), sorted_belligerents(bt, &defenders));
    if !bt.extras.exiles.is_empty() {
        for a in attackers.iter_mut() {
            if let Some(div) = bt.divisions.get(a.0)
                && let Some((attack, _)) = bt.extras.bonus(st, div.owner, p, &cand_def_countries)
            {
                a.1 *= attack;
            }
        }
        for d in defenders.iter_mut() {
            if let Some(div) = bt.divisions.get(d.0)
                && let Some((attack, defense)) = bt.extras.bonus(st, div.owner, p, &cand_att_countries)
            {
                d.1 *= attack;
                d.2 *= defense;
            }
        }
    }
    let apply_matchup = |side: &mut [(usize, f32, f32)], enemies: &[u16], apply_def: bool| {
        COMBAT_SCRATCH.with(|cell| {
            let mut scratch = cell.borrow_mut();
            let cache = &mut scratch.matchup_cache;
            cache.clear();
            for entry in side {
                let Some(div) = bt.divisions.get(entry.0) else {
                    continue;
                };
                let sf = bt.combat(div).is_some_and(|c| c.is_special_forces);
                let key = (div.owner.raw(), sf);
                let (attack, defence) = if let Some(&(_, vals)) = cache.iter().find(|&&(k, _)| k == key) {
                    vals
                } else {
                    let vals = bt.extras.matchup(st, div.owner, p, enemies, sf);
                    cache.push((key, vals));
                    vals
                };
                entry.1 *= attack;
                if apply_def {
                    entry.2 *= defence;
                }
            }
        });
    };
    apply_matchup(&mut attackers, &cand_def_countries, false);
    apply_matchup(&mut defenders, &cand_att_countries, true);
    let mean_aa = |candidates: &[(usize, f32, f32)]| -> (f32, Vec<(u16, f64)>) {
        match candidates {
            [] => (0.0, Vec::new()),
            [(i, _, _)] => {
                let Some(d) = bt.divisions.get(*i) else {
                    return (0.0, Vec::new());
                };
                let entry = [(d.owner.raw(), bt.combat(d).map_or(0.0, |c| c.anti_air_attack))];
                aoww_tactics::land_combat::mean_anti_air_and_owners(&entry)
            }
            _ => COMBAT_SCRATCH.with(|cell| {
                let mut scratch = cell.borrow_mut();
                let CombatScratch { aa_rows, aa_entries, .. } = &mut *scratch;
                aa_rows.clear();
                aa_rows.extend(candidates.iter().map(|&(i, _, _)| i));
                aa_rows.sort_by_key(|&i| bt.divisions.get(i).map_or(u32::MAX, |d| d.id));
                aa_entries.clear();
                aa_entries.extend(
                    aa_rows
                        .iter()
                        .filter_map(|&i| bt.divisions.get(i).map(|d| (d.owner.raw(), bt.combat(d).map_or(0.0, |c| c.anti_air_attack)))),
                );
                aoww_tactics::land_combat::mean_anti_air_and_owners(aa_entries)
            }),
        }
    };
    let ((att_aa, att_aa_countries), (def_aa, def_aa_countries)) = (mean_aa(&attackers), mean_aa(&defenders));
    let intel_candidates = bt.intel_credit.map(|_| (attackers.clone(), defenders.clone()));
    let att_vec = std::mem::take(&mut *attackers);
    *attackers = front_line(bt, df, att_vec, width, p);
    let def_vec = std::mem::take(&mut *defenders);
    *defenders = front_line(bt, df, def_vec, width, p);
    let (att_countries, def_countries) = (sorted_belligerents(bt, &attackers), sorted_belligerents(bt, &defenders));
    let mut att_side = Side::new(bt, df, &attackers, width, &def_countries, &st.intel_data.active_cipher_modifiers);
    let mut def_side = Side::new(bt, df, &defenders, width, &att_countries, &st.intel_data.active_cipher_modifiers);

    let zone = st.prov_air_zone.get(p).copied().unwrap_or(0) as usize;
    let e = attacker_country as usize;
    if let Some(Some((dom, ratio))) = v.zone_air_superiority.get(zone) {
        for side in [&mut att_side, &mut def_side] {
            apply_air_superiority(side, df, *ratio, |i| {
                let d = bt.divisions.get(i)?;
                if !v.wars.at_war(*dom, bt.belligerent(d)) {
                    return None;
                }
                let terrain = st.terrain_enemy_air_superiority.get(p).copied().unwrap_or(0.0);
                let scale = land_air_superiority_penalty_scale(bt.extras.air_superiority_modifiers, *dom, d.owner.raw(), terrain)?
                    * (1.0 + bt.extras.country_mods.get(*dom as usize).map_or(0.0, |m| m.air_superiority_bonus_in_combat)).max(0.0);
                Some((bt.combat(d).map_or(0.0, |c| c.anti_air_attack), scale))
            });
        }
    }
    if bt.extras.naval_shore.is_some() {
        let att_front_countries;
        let att_c = if att_side.front.len() == attackers.len() {
            &att_countries[..]
        } else {
            att_front_countries = sorted_side_belligerents(bt, &att_side);
            &att_front_countries[..]
        };
        let def_front_countries;
        let def_c = if def_side.front.len() == defenders.len() {
            &def_countries[..]
        } else {
            def_front_countries = sorted_side_belligerents(bt, &def_side);
            &def_front_countries[..]
        };
        apply_shore_bombardment_with_countries(v, bt, p, &mut att_side, &mut def_side, att_c, def_c);
    }
    {
        let night = host.air_operations_is_night(&st.map, p, bt.hour);
        let owner_of = |i: usize| bt.divisions.get(i).map_or(NONE, |d| d.owner.raw());
        let neighbours = st.map.neighbors(p);
        let pocketed = !neighbours.is_empty()
            && neighbours
                .iter()
                .filter(|&&q| st.is_land(q as usize))
                .all(|&q| v.controller.get(q as usize).is_some_and(|qc| v.wars.at_war(c.raw(), qc.raw())))
            && neighbours.iter().any(|&q| st.is_land(q as usize));
        bt.extras.apply_matchup_extras(st, &owner_of, &mut att_side, &def_countries, night, false);
        bt.extras.apply_matchup_extras(st, &owner_of, &mut def_side, &att_countries, night, pocketed);
        let id_owner_of = |i: usize| bt.divisions.get(i).map_or((0, NONE), |d| (d.id, d.owner.raw()));
        bt.extras.apply_medals(&mut att_side, &id_owner_of);
        bt.extras.apply_medals(&mut def_side, &id_owner_of);
        apply_bombardment(bt, &mut att_side, &mut def_side);
    }
    att_side.aim(def_side.hardness);
    def_side.aim(att_side.hardness);
    let forward = bt.extras.aircraft_support.and_then(|map| map.get(&(aoww_types::cast::to_u32(p), attacker_country)));
    let is_night = host.air_operations_is_night(&st.map, p, bt.hour);
    let local_night = if is_night {
        bt.extras.aircraft_night_support.and_then(|map| map.get(&(aoww_types::cast::to_u32(p), attacker_country)))
    } else {
        None
    };
    let night = if is_night { st.defines.air_cas_night_factor } else { 1.0 };
    let national_cas = v.cas.get(e).copied().unwrap_or(0) as f32;
    let available_cas = local_night.map_or_else(
        || {
            forward.map_or_else(
                || host.cas_sorties_at(st, v.air_wings, p, CountryId(attacker_country), bt.hour).min(national_cas),
                |s| s.0 * night,
            )
        },
        |s| s.0,
    );
    let enemy_width = defenders.iter().filter_map(|&(i, _, _)| bt.divisions.get(i).map(|d| bt.profile(d).width)).sum::<f32>();
    let raw_ground_attack = local_night.map_or_else(|| forward.map_or(available_cas, |s| s.1 * night), |s| s.1);
    let (z_cas, ground_attack) =
        aoww_tactics::land_combat::cas_ground_attack_cap(available_cas, enemy_width, df.bombing.cas_per_enemy_width, raw_ground_attack);
    let mut cas_owner = None;
    if let Some(ledger) = bt.extras.cas_requests {
        let fort_factor = aoww_tactics::land_combat::cas_fort_mitigation_factor(
            land_fort,
            st.defines.cas_fort_mitigation,
            st.defines.cas_fort_max_mitigation,
        );
        let mut requests = Vec::new();
        for (side, friendly, enemy, factor, enemy_aa, aa_countries) in [
            (0u8, &att_side, &def_side, fort_factor, def_aa, &def_aa_countries),
            (1u8, &def_side, &att_side, 1.0, att_aa, &att_aa_countries),
        ] {
            if friendly.front.is_empty() || enemy.front.is_empty() {
                continue;
            }
            let owners = friendly.front.iter().filter_map(|f| bt.divisions.get(f.0).map(|d| d.owner)).collect::<BTreeSet<_>>();
            let enemy_width = enemy.front.iter().map(|f| f.1.width).sum::<f32>();
            let mut targets = enemy.front.iter().collect::<Vec<_>>();
            targets.sort_by_key(|target| bt.divisions.get(target.0).map_or(u32::MAX, |d| d.id));
            for owner in owners {
                let roll = rng::unit(
                    Stream::LandCombat,
                    &[0, u64::from(bt.day), u64::from(bt.hour), p as u64, u64::from(owner.raw()), side as u64],
                );
                let Some(&target) =
                    targets.get(cast::f64_to_usize((roll * targets.len() as f64).floor().clamp(0.0, (targets.len() - 1) as f64)))
                else {
                    continue;
                };
                let Some(target_div) = bt.divisions.get(target.0) else {
                    continue;
                };
                let ability = bt.extras.ability(target_div);
                let reduction = bt
                    .extras
                    .cas_damage_reduction
                    .binary_search_by_key(&target_div.id, |r| r.0)
                    .ok()
                    .and_then(|i| bt.extras.cas_damage_reduction.get(i))
                    .map_or(Some(0.0), |r| r.1);
                let protected = reduction.map_or(0.0, |r| cast::f64_to_f32((1.0 - r).max(0.0)));
                requests.push(CasRequest {
                    province: aoww_types::cast::to_u32(p),
                    owner: owner.raw(),
                    battle_side: side,
                    enemy_width,
                    target_index: target.0,
                    target_hp: target.1.hp,
                    target_org: target.1.org,
                    payload_factor: factor
                        * protected
                        * (1.0 - df.cas_aa_damage_reduction(enemy_aa))
                        * (1.0 + bt.extras.country_mods.get(owner.index()).map_or(0.0, |m| m.air_cas_present)).max(0.0),
                    enemy_anti_air: enemy_aa,
                    aa_countries: aa_countries.clone(),
                    str_factor: (1.0 + ability.str_damage).max(0.0),
                    org_factor: (1.0 + ability.org_damage).max(0.0)
                        * (1.0 + bt.extras.country_mods.get(owner.index()).map_or(0.0, |m| m.air_cas_org_damage)).max(0.0),
                });
            }
        }
        ledger.borrow_mut().extend(requests);
    } else if z_cas > 0.0 {
        let mut cas = z_cas;
        if land_fort > 0.0 {
            cas *= 1.0 - (land_fort * st.defines.cas_fort_mitigation as f32).min(st.defines.cas_fort_max_mitigation as f32) / 100.0;
        }
        if ground_attack > 0.0 && !att_side.front.is_empty() && !def_side.front.is_empty() {
            let mut targets = def_side.front.iter().collect::<Vec<_>>();
            targets.sort_by_key(|target| bt.divisions.get(target.0).map_or(u32::MAX, |d| d.id));
            let roll = rng::unit(Stream::LandCombat, &[1, u64::from(bt.day), u64::from(bt.hour), p as u64, u64::from(attacker_country)]);
            if let Some(&target) =
                targets.get(cast::f64_to_usize((roll * targets.len() as f64).floor().clamp(0.0, (targets.len() - 1) as f64)))
                && let Some(target_div) = bt.divisions.get(target.0)
            {
                let reduction = bt
                    .extras
                    .cas_damage_reduction
                    .binary_search_by_key(&target_div.id, |r| r.0)
                    .ok()
                    .and_then(|i| bt.extras.cas_damage_reduction.get(i))
                    .map_or(Some(0.0), |r| r.1);
                let protected = reduction.map_or(0.0, |r| cast::f64_to_f32((1.0 - r).max(0.0)));
                let factor = ((cas / z_cas).clamp(0.0, 1.0) * protected * (1.0 - df.cas_aa_damage_reduction(def_aa))).clamp(0.0, 1.0);
                let cas_mods = bt.extras.country_mods.get(attacker_country as usize).copied().unwrap_or_default();
                let payload = ground_attack * factor * (1.0 + cas_mods.air_cas_present).max(0.0);
                if payload > 0.0 {
                    let (hp, org) = df.bombing.cas_damage(payload);
                    let ability = bt.extras.ability(target_div);
                    let hp = hp * (1.0 + ability.str_damage).max(0.0);
                    let org = org * (1.0 + ability.org_damage).max(0.0) * (1.0 + cas_mods.air_cas_org_damage).max(0.0);
                    let to_millionths = |damage: f32, max: f32| {
                        cast::f32_to_i32(((damage / max.max(0.01)) * FULL as f32 * 1000.0).clamp(0.0, i32::MAX as f32 / 4.0))
                    };
                    if let Some(slot) = bt.dmg_str.get(target.0) {
                        slot.fetch_add(to_millionths(hp, target.1.hp), Relaxed);
                    }
                    if let Some(slot) = bt.dmg_org.get(target.0) {
                        slot.fetch_add(to_millionths(org, target.1.org), Relaxed);
                    }
                    cas_owner = Some(attacker_country);
                }
            }
        }
    }
    if let (Some(ledger), Some((intel_attackers, intel_defenders))) = (bt.intel_credit, intel_candidates.as_ref()) {
        let env = tactics.as_ref().map(|(env, _)| *env);
        let cas = cas_owner.map(|owner| (owner, cast::f32_to_u32(z_cas.max(0.0).floor().min(u32::MAX as f32))));
        ledger.borrow_mut().extend(land_combat_intel_receipts(bt, p, intel_attackers, intel_defenders, &att_side, &def_side, env, cas));
    }
    att_side.attacks *= (1.0 + tactic_mods.attacker_damage).max(0.0);
    if !att_side.front.is_empty() {
        let speed = att_side
            .front
            .iter()
            .filter_map(|f| bt.divisions.get(f.0))
            .map(|d| bt.extras.country_mods.get(d.owner.index()).map_or(0.0, |m| m.army_attack_speed_factor))
            .sum::<f32>()
            / att_side.front.len() as f32;
        att_side.attacks *= (1.0 + speed).max(0.0);
    }
    def_side.attacks *= (1.0 + tactic_mods.defender_damage).max(0.0);
    let last_stand = |i: usize| bt.divisions.get(i).is_some_and(|d| d.directive == TacticalDirective::LastStand);
    def_side.take(
        bt,
        df,
        &att_side,
        false,
        (if def_side.front.iter().all(|f| last_stand(f.0)) { 0.7 } else { 1.0 }) * (1.0 + tactic_mods.attacker_org_damage).max(0.0),
    );
    att_side.take(bt, df, &def_side, true, (1.0 + tactic_mods.defender_org_damage).max(0.0));
    if let Some(r) = &bt.reserve {
        for f in att_side.front.iter().chain(&def_side.front) {
            if let Some(slot) = r.fought.get(f.0) {
                slot.fetch_min(aoww_types::cast::to_u32(p), Relaxed);
            }
        }
    }
    CombatOut { controller: c.raw(), pressure: 0, incoming: 100, from: NO_HOP, reserve_battle_active: true, fort_siege }
}

fn sorted_belligerents(bt: &BattleView, side: &[(usize, f32, f32)]) -> Vec<u16> {
    let mut out: Vec<_> = side.iter().filter_map(|&(i, _, _)| bt.divisions.get(i).map(|d| bt.belligerent(d))).collect();
    out.sort_unstable();
    out.dedup();
    out
}

fn sorted_side_belligerents(bt: &BattleView, side: &Side) -> Vec<u16> {
    let mut out: Vec<_> = side.front.iter().filter_map(|f| bt.divisions.get(f.0).map(|d| bt.belligerent(d))).collect();
    out.sort_unstable();
    out.dedup();
    out
}

pub fn apply_shore_bombardment(v: &View, bt: &BattleView, p: usize, att: &mut Side, def: &mut Side) {
    if bt.extras.naval_shore.is_none() {
        return;
    }
    let attackers = sorted_side_belligerents(bt, att);
    let defenders = sorted_side_belligerents(bt, def);
    apply_shore_bombardment_with_countries(v, bt, p, att, def, &attackers, &defenders);
}

fn apply_shore_bombardment_with_countries(
    v: &View,
    bt: &BattleView,
    p: usize,
    att: &mut Side,
    def: &mut Side,
    attackers: &[u16],
    defenders: &[u16],
) {
    let Some(snapshot) = bt.extras.naval_shore else {
        return;
    };
    for (side, opponents) in [(att, defenders), (def, attackers)] {
        for f in &mut side.front {
            let Some(div) = bt.divisions.get(f.0) else {
                continue;
            };
            let victim = bt.belligerent(div);
            let penalty =
                snapshot.penalty(&v.st.map, v.wars, aoww_types::cast::to_u32(p), CountryId(victim), opponents, &v.st.defines.naval_shore);
            let relief = bt.extras.country_mods.get(div.owner.index()).map_or(0.0, |m| m.shore_bombardment_bonus);
            let penalty = penalty * (1.0 - relief).clamp(0.0, 2.0);
            f.2 *= 1.0 - penalty;
            f.3 *= 1.0 - penalty;
        }
    }
}

pub fn air_superiority_multiplier(df: &Defines, ratio: u16, aa: f32, impact: f32) -> f32 {
    aoww_tactics::land_combat::air_superiority_multiplier(
        df.air_superiority_defense,
        df.air_superiority_defense_steepness,
        ratio,
        aa,
        impact,
    )
}

pub fn air_superiority_defence_multiplier(df: &Defines, ratio: u16, aa: f32) -> f32 {
    air_superiority_multiplier(df, ratio, aa, df.air_superiority_impact)
}

pub fn regional_air_speed_multiplier(
    st: &Static,
    zones: &[Option<(u16, u16)>],
    wars: &Wars,
    province: usize,
    belligerent: u16,
    aa: f32,
) -> f32 {
    let Some(&(dom, share)) = st.prov_air_zone.get(province).and_then(|&zone| zones.get(zone as usize)).and_then(Option::as_ref) else {
        return 1.0;
    };
    if !wars.at_war(dom, belligerent) {
        return 1.0;
    }
    air_superiority_multiplier(&st.defines, share, aa, st.defines.air_superiority_speed_impact)
}

pub fn apply_air_superiority(side: &mut Side, df: &Defines, ratio: u16, hostile_aa: impl Fn(usize) -> Option<(f32, f32)>) {
    for d in &mut side.front {
        if let Some((aa, scale)) = hostile_aa(d.0) {
            d.3 *= air_superiority_multiplier(df, ratio, aa, df.air_superiority_impact * scale);
        }
    }
}

pub fn grow_front(
    st: &Static,
    wars: &Wars,
    controller: &[CountryId],
    in_front: &mut [bool],
    front: &mut [u32],
    front_len: usize,
    captured: &mut [Vec<(u32, u32)>],
) -> usize {
    let mut len = front_len;
    for list in captured.iter_mut() {
        for (p, _) in list.drain(..) {
            for &q in st.map.neighbors(p as usize) {
                let q = q as usize;
                if in_front.get(q) == Some(&false) && is_front(st, wars, controller, q) {
                    if let Some(slot) = in_front.get_mut(q) {
                        *slot = true;
                    }
                    if let Some(slot) = front.get_mut(len) {
                        *slot = cast::to_u32(q);
                        len += 1;
                    }
                }
            }
        }
    }
    if let Some(slice) = front.get_mut(front_len..len) {
        slice.sort_unstable();
    }
    len
}

pub fn next_hop_filtered(st: &Static, field: &[u16], loc: u32, rail: Option<&[u8]>, allowed: impl FnMut(usize) -> bool) -> u32 {
    aoww_tactics::land_combat::next_hop_filtered(
        aoww_tactics::land_combat::NextHopInput {
            neighbors: st.map.neighbors(loc as usize),
            land: &st.land,
            field,
            loc,
            rail,
            rail_land: RAIL_LAND,
            no_hop: NO_HOP,
        },
        allowed,
    )
}

pub fn next_hop(st: &Static, field: &[u16], controller: &[CountryId], loc: u32, owner: CountryId) -> u32 {
    next_hop_filtered(st, field, loc, None, |qu| controller.get(qu).copied() == Some(owner))
}

pub fn next_hop_rail(st: &Static, field: &[u16], controller: &[CountryId], rail: &[u8], loc: u32, owner: CountryId) -> u32 {
    next_hop_filtered(st, field, loc, Some(rail), |qu| controller.get(qu).copied() == Some(owner))
}

pub fn passage_allows(table: &[bool], countries: usize, owner: CountryId, controller: CountryId) -> bool {
    aoww_tactics::land_combat::passage_allows(table, countries, owner.raw(), controller.raw(), NONE)
}

pub fn next_hop_passage(st: &Static, field: &[u16], controller: &[CountryId], loc: u32, owner: CountryId, passage: &[bool]) -> u32 {
    next_hop_filtered(st, field, loc, None, |qu| controller.get(qu).is_some_and(|c| passage_allows(passage, st.n_countries, owner, *c)))
}

pub fn next_hop_passage_rail(
    st: &Static,
    field: &[u16],
    controller: &[CountryId],
    rail: &[u8],
    loc: u32,
    owner: CountryId,
    passage: &[bool],
) -> u32 {
    next_hop_filtered(st, field, loc, Some(rail), |qu| {
        controller.get(qu).is_some_and(|c| passage_allows(passage, st.n_countries, owner, *c))
    })
}

pub fn fan_hop(st: &Static, field: &[u16], controller: &[CountryId], loc: u32, owner: CountryId, rank: u32) -> u32 {
    aoww_tactics::land_combat::fan_hop(aoww_tactics::land_combat::FanHopInput {
        neighbors: st.map.neighbors(loc as usize),
        land: &st.land,
        field,
        controller,
        loc,
        owner: owner.raw(),
        rank,
        unreached: UNREACHED,
        no_hop: NO_HOP,
    })
}

pub fn spill_hop(st: &Static, field: &[u16], controller: &[CountryId], loc: u32, owner: CountryId, rank: u32) -> u32 {
    aoww_tactics::land_combat::spill_hop(aoww_tactics::land_combat::SpillHopInput {
        neighbors: st.map.neighbors(loc as usize),
        land: &st.land,
        field,
        controller,
        owner: owner.raw(),
        rank,
        unreached: UNREACHED,
        no_hop: NO_HOP,
    })
}

pub use aoww_world::shared_reads::edge_length;

pub fn forced_retreat_required(
    st: &Static,
    controller: &[CountryId],
    wars: &Wars,
    passage: &[bool],
    paradrops: &[ParaDrop],
    d: &Division,
    belligerent: u16,
) -> bool {
    if d.strength <= 0 {
        return false;
    }
    let loc = d.loc as usize;
    let ctrl = controller.get(loc).copied().unwrap_or(CountryId(NONE));
    let airborne = paradrops
        .binary_search_by_key(&d.id, |p| p.division)
        .ok()
        .and_then(|i| paradrops.get(i))
        .is_some_and(|p| p.target == d.loc && wars.at_war(belligerent, ctrl.raw()) && d.org >= ATTACK_MIN_ORG);
    !passage_allows(passage, st.n_countries, CountryId(belligerent), ctrl) && !airborne
}
