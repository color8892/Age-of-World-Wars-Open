//! Pure `&World` / `&Static` / `&Defines` query helpers shared across simulation crates.

use crate::state::division_template::{DivProfile, DivisionTemplate, ResolvedBattalion, TemplateCombat};
use crate::types::Division;
use crate::world_state::World;
use crate::world_static::Static;
use aoww_country::ai::BuildingKind;
use aoww_data::defines::Defines;
use aoww_data::equipment::Stats;
use aoww_data::units_data::{SubUnit, SubUnitModifier, SupportStats, UnitData};
use aoww_data::world_data::AutonomyStateDef;
use aoww_tactics::template_terrain::{self, SpecialTerrain};
use aoww_types::{CountryId, StateId};
use std::collections::HashMap;

pub use crate::types::{FULL, NO_HOP, res};
pub use aoww_logistics::equipment_types::BASIC_KINDS;
pub use aoww_logistics::lots::KINDS;
pub use aoww_save::Bin;
pub use aoww_types::NONE;

/// Column of `World::offsite_buildings` rows: civilian factories.
pub const OFFSITE_CIV: usize = 0;
/// Column of `World::offsite_buildings` rows: military factories.
pub const OFFSITE_MIL: usize = 1;
/// Column of `World::offsite_buildings` rows: dockyards.
pub const OFFSITE_DOCK: usize = 2;

/// The offsite column for a building key, if that building can sit off the map.
pub fn offsite_column(kind: &str) -> Option<usize> {
    match kind {
        "industrial_complex" => Some(OFFSITE_CIV),
        "arms_factory" => Some(OFFSITE_MIL),
        "dockyard" => Some(OFFSITE_DOCK),
        _ => None,
    }
}

pub const RAIL_NONE: u8 = 0;
pub const RAIL_LAND: u8 = 1;
pub const RAIL_NAVAL: u8 = 2;

/// Supply sources, for their flow's penalties (see `Flow::step`).
pub const SOURCE_CAPITAL: u8 = 0;
pub const SOURCE_HUB: u8 = 1;
pub const SOURCE_NAVAL: u8 = 2;

pub const HOURS_PER_DAY: u32 = 24;
/// Strength (of FULL) a supplied division regains per day.
pub const REINFORCE_PER_DAY: i32 = 30;
/// Vanilla supply-hub motorization has three states: off, half, and full.
pub const HUB_MOTORIZATION_LEVELS: u8 = 2;
/// Supply disruption accumulators use hundredths so daily recovery and air
/// strike damage remain deterministic without storing floating point state.
pub const DISRUPTION_SCALE: u32 = 100;
/// Fractional railway damage spill uses millionths, like train-loss carry.
pub const RAILWAY_SPILL_SCALE: u64 = 1_000_000;

/// Direct logistics damage is stored as disruption points. Treat each point as
/// one percent of throughput damage, so damage accumulates independently from
/// train losses and is capped at a fully disrupted node.
pub fn supply_disruption_throughput_factor(disruption: u32) -> f32 {
    (1.0 - disruption as f32 / (DISRUPTION_SCALE as f32 * 100.0)).clamp(0.0, 1.0)
}

/// Supply flow reaching a province: what is left of it (`flow`), the most
/// its source can give (`cap`), how many provinces it has stepped, and the
/// kind of source. All in hundredths of supply points.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Flow {
    pub flow: i32,
    pub cap: i32,
    pub steps: u8,
    pub kind: u8,
}

impl Flow {
    pub const NONE: Flow = Flow { flow: 0, cap: 0, steps: 0, kind: 0 };

    /// Supply it gives here.
    pub fn value(self) -> i32 {
        self.flow.min(self.cap).max(0)
    }

    /// The better of two flows: more supply, then more flow left, then fewer steps.
    pub fn max_by_value(self, other: Flow) -> Flow {
        let key = |f: Flow| (f.value(), f.flow, std::cmp::Reverse(f.steps), f.kind);
        if key(other) > key(self) { other } else { self }
    }

    /// The flow after stepping into a province with drop multiplier `mult`
    /// (per mille): the source's starting penalty plus its added penalty for
    /// every step already taken.
    pub fn step(self, d: &Defines, mult: i32) -> Flow {
        let (start, added) = match self.kind {
            SOURCE_CAPITAL => (d.capital_starting_penalty_per_province, d.capital_added_penalty_per_province),
            SOURCE_HUB => (d.node_starting_penalty_per_province, d.node_added_penalty_per_province),
            _ => (d.naval_base_starting_penalty_per_province, d.naval_base_added_penalty_per_province),
        };
        let drop = aoww_types::cast::f32_to_i32(((start + added * self.steps as f32) * mult as f32 / 10.0).round());
        Flow { flow: self.flow - drop, steps: self.steps.saturating_add(1), ..self }
    }
}

/// A spread's reached provinces in visiting order, and each province's
/// position in that list (`u32::MAX` when unreached), reused across spreads.
#[derive(Default)]
pub struct FlowReach {
    pub reach: Vec<(u32, Flow)>,
    slot: Vec<u32>,
    previous: Vec<u32>,
}

impl FlowReach {
    pub fn physical_path(&self, source: u32, target: u32) -> Option<Vec<u32>> {
        let mut path = vec![target];
        let mut at = target;
        for _ in 0..self.reach.len() {
            if at == source {
                path.reverse();
                return Some(path);
            }
            at = *self.previous.get(at as usize)?;
            if at == u32::MAX || path.contains(&at) {
                return None;
            }
            path.push(at);
        }
        None
    }
}

impl std::ops::Deref for FlowReach {
    type Target = [(u32, Flow)];
    fn deref(&self) -> &[(u32, Flow)] {
        &self.reach
    }
}

/// The provinces a source's flow reaches, with the best flow for each:
/// breadth-first over provinces its controller holds, until the growing
/// drop uses the flow up (a few provinces). `reach` is a reused buffer.
pub fn spread_flow(st: &Static, supply_drop: &[i32], controller: &[CountryId], source: u32, seed: Flow, reach: &mut FlowReach) {
    let FlowReach { reach, slot, previous } = reach;
    // Only the entries of the previous spread are set, so clearing them restores all-MAX.
    for &(p, _) in reach.iter() {
        if let Some(s) = slot.get_mut(p as usize) {
            *s = u32::MAX;
        }
    }
    reach.clear();
    if slot.len() < controller.len() {
        slot.resize(controller.len(), u32::MAX);
    }
    previous.resize(controller.len(), u32::MAX);
    if let Some(p) = previous.get_mut(source as usize) {
        *p = source;
    }
    let Some(&c) = controller.get(source as usize) else {
        return;
    };
    if let Some(s) = slot.get_mut(source as usize) {
        *s = 0;
    }
    reach.push((source, seed));
    let mut layer_start = 0;
    while layer_start < reach.len() {
        let layer_end = reach.len();
        for i in layer_start..layer_end {
            let Some(&(p, f)) = reach.get(i) else {
                continue;
            };
            for (q, river) in st.map.neighbors_with_river(p as usize) {
                let qu = q as usize;
                if !st.land.get(qu).copied().unwrap_or(false) || controller.get(qu).copied() != Some(c) {
                    continue;
                }
                let crossing = st.defines.river_class(river).is_some();
                let drop_val = supply_drop.get(qu).copied().unwrap_or(0);
                let mult = if crossing {
                    aoww_types::cast::f32_to_i32(
                        (drop_val as f32 * (1.0 + st.defines.supply_flow_penalty_crossing_rivers.max(0.0))).round(),
                    )
                } else {
                    drop_val
                };
                let next = f.step(&st.defines, mult);
                if next.flow <= 0 {
                    continue;
                }
                match slot.get(qu).copied().unwrap_or(u32::MAX) {
                    u32::MAX => {
                        if let Some(s) = slot.get_mut(qu) {
                            *s = aoww_types::cast::to_u32(reach.len());
                        }
                        reach.push((q, next));
                        if let Some(prev) = previous.get_mut(qu) {
                            *prev = p;
                        }
                    }
                    at => {
                        let Some(entry) = reach.get_mut(at as usize) else {
                            continue;
                        };
                        let old = &mut entry.1;
                        let selected = old.max_by_value(next);
                        if selected != *old
                            && let Some(prev) = previous.get_mut(qu)
                        {
                            *prev = p;
                        }
                        *old = selected;
                    }
                }
            }
        }
        layer_start = layer_end;
    }
}

pub fn province_has_core(w: &World, country: CountryId, province: usize) -> bool {
    w.st.state_for_province
        .get(province)
        .copied()
        .filter(|state| !state.is_none())
        .is_some_and(|state| state_has_core(w, country, state.index()))
}

/// A state's population: the 1936 figure of the game data plus what monthly growth added.
pub fn state_population(w: &World, state: usize) -> i64 {
    state_population_in(&w.st, &w.state_grid.state_population_growth, state)
}

/// [`state_population`] for a caller that holds a view of the World, not the World itself.
pub fn state_population_in(st: &Static, growth: &[i64], state: usize) -> i64 {
    let base = st.states.get(state).map_or(0, |s| s.manpower);
    base.saturating_add(growth.get(state).copied().unwrap_or(0)).max(0)
}

pub fn is_in_faction(w: &World, c: u16) -> bool {
    w.diplomacy.factions.leader.get(c as usize).copied().flatten().is_some()
}

/// The autonomy level a subject is at (None for a country that is nobody's subject).
pub fn subject_tier(w: &World, c: u16) -> Option<&AutonomyStateDef> {
    subject_tier_in(&w.diplomacy.subjects, &w.st, c)
}

/// [`subject_tier`] for a caller that holds a view of the World, not the World itself.
pub fn subject_tier_in<'a>(subjects: &aoww_diplomacy::subjects::SubjectState, st: &'a Static, c: u16) -> Option<&'a AutonomyStateDef> {
    subjects.overlord.get(c as usize).copied().flatten()?;
    let id = subjects.autonomy_state.get(c as usize)?;
    st.autonomy_states.iter().find(|t| &t.id == id)
}

/// The value in force: a script's `set_rule`, else the last of the country's ideas that gives
/// the rule a value, else the rule of the autonomy level it is a subject at. None when nothing
/// does.
pub fn country_rule(w: &World, c: u16, rule: &str) -> Option<bool> {
    if let Some(value) = w.script_vars.country_rules.get(c as usize)?.get(rule) {
        return Some(*value);
    }
    let from_ideas = w
        .politics
        .ideas
        .get(c as usize)?
        .iter()
        .rev()
        .filter_map(|id| w.st.idea_data.ideas.get(id.as_str()))
        .find_map(|idea| idea.rules.iter().rev().find(|(k, _)| k == rule).map(|&(_, v)| v));
    from_ideas.or_else(|| subject_tier(w, c)?.rules.iter().rev().find(|(k, _)| k == rule).map(|&(_, v)| v))
}

pub fn military_hour(w: &World) -> u64 {
    military_hour_of(w.event_queue.script_military_hour, w.day)
}

/// [`military_hour`] over the script's military hour and the day, for a rule that holds only those.
pub fn military_hour_of(script_military_hour: Option<u64>, day: u32) -> u64 {
    script_military_hour.unwrap_or(day as u64 * 24)
}

pub fn built_naval_base_level(w: &World, p: u32) -> u8 {
    w.st.naval_bases
        .get(p as usize)
        .copied()
        .unwrap_or(0)
        .saturating_add(
            w.logistics
                .logistics_buildings
                .binary_search_by_key(&p, |v| v.province)
                .ok()
                .and_then(|i| w.logistics.logistics_buildings.get(i))
                .map_or(0, |b| b.naval_extra),
        )
        .min(10)
}

pub fn built_supply_hub_level(w: &World, p: u32) -> u8 {
    u8::from(w.st.hub.get(p as usize).copied().unwrap_or(false))
        .saturating_add(
            w.logistics
                .logistics_buildings
                .binary_search_by_key(&p, |v| v.province)
                .ok()
                .and_then(|i| w.logistics.logistics_buildings.get(i))
                .map_or(0, |b| b.hub_extra),
        )
        .min(1)
}

/// Physical working port levels. Static starting levels are never mutated;
/// the existing persistent building-damage ledger disables damaged levels.
pub fn naval_base_level(w: &World, province: u32) -> u8 {
    let base = built_naval_base_level(w, province);
    let damaged = w
        .strategic
        .nuclear_building_damage
        .iter()
        .find(|d| d.province == province && d.kind == BuildingKind::NavalBase)
        .map_or(0, |d| d.levels);
    aoww_types::cast::to_u8((base as u16).saturating_sub(damaged))
}

/// Physical port throughput in hundredths, after building damage and disruption.
pub fn port_capacity100(w: &World, p: u32) -> u32 {
    let d = &w.st.defines;
    let level = naval_base_level(w, p);
    if level == 0 {
        return 0;
    }
    let raw = d.naval_base_flow + d.naval_flow_per_level * level as f32;
    aoww_types::cast::f32_to_u32(
        (raw.max(0.0)
            * 100.0
            * supply_disruption_throughput_factor(w.logistics.supply_disruption.get(p as usize).copied().unwrap_or_default()))
        .round(),
    )
}

/// A damaged one-level supply hub stops originating supply until repaired.
/// The country's capital remains a separate source, even when co-located.
pub fn supply_hub_level(w: &World, province: u32) -> u8 {
    let base = built_supply_hub_level(w, province) as u16;
    let damaged = w
        .strategic
        .nuclear_building_damage
        .iter()
        .find(|d| d.province == province && d.kind == BuildingKind::SupplyHub)
        .map_or(0, |d| d.levels);
    aoww_types::cast::to_u8(base.saturating_sub(damaged))
}

pub const RAILWAY_GUN_ATTACK_SCALE: f32 = 3.0;
pub const RAILWAY_GUN_HARD_SHARE: f32 = 0.5;
pub const RAILWAY_GUN_HP: f32 = 40.0;
pub const SUPER_HEAVY_RAILWAY_GUN_HP: f32 = 60.0;
pub const RAILWAY_GUN_ORG: f32 = 25.0;
pub const RAILWAY_GUN_WIDTH: f32 = 3.0;
pub const RAILWAY_GUN_DEFENSE: f32 = 10.0;
pub const RAILWAY_GUN_PIERCING: f32 = 20.0;

pub fn railway_gun_profile(attack: f32, guns: u32, super_heavy: u32, supply: f32) -> DivProfile {
    let soft = attack * RAILWAY_GUN_ATTACK_SCALE;
    DivProfile {
        org: RAILWAY_GUN_ORG,
        hp: ((guns - super_heavy.min(guns)) as f32 * RAILWAY_GUN_HP + super_heavy as f32 * SUPER_HEAVY_RAILWAY_GUN_HP).max(1.0),
        width: (guns as f32 * RAILWAY_GUN_WIDTH).max(1.0),
        soft_attack: soft,
        hard_attack: soft * RAILWAY_GUN_HARD_SHARE,
        defense: RAILWAY_GUN_DEFENSE * guns as f32,
        breakthrough: 0.0,
        hardness: 0.0,
        armor: 0.0,
        piercing: RAILWAY_GUN_PIERCING,
        supply,
    }
}

pub fn attack_score(s: &Stats) -> f32 {
    s.soft_attack * 0.9 + s.hard_attack * 0.1 + s.breakthrough * 0.25
}

pub struct TemplateCombatPlan<'a> {
    resolved: Vec<ResolvedBattalion<'a>>,
    battalions: Vec<(&'a SubUnit, u32)>,
    terrain: ([i8; 8], [i8; 8], [f32; 8]),
    special: (SpecialTerrain, f32, f32),
}

impl<'a> TemplateCombatPlan<'a> {
    pub fn new(t: &DivisionTemplate, units: &'a UnitData, sub_unit_mods: &HashMap<String, SubUnitModifier>) -> Self {
        let resolved = t.resolve_battalions(units, sub_unit_mods);
        let battalions: Vec<(&SubUnit, u32)> = resolved.iter().map(|r| (r.unit, r.count)).collect();
        let terrain = template_terrain::aggregate(&battalions, sub_unit_mods);
        let special = template_terrain::aggregate_special(&battalions, sub_unit_mods);
        Self { resolved, battalions, terrain, special }
    }

    pub fn resolved(&self) -> &[ResolvedBattalion<'a>] {
        &self.resolved
    }
}

pub fn template_combat_with_mods(
    t: &DivisionTemplate,
    base: &Stats,
    units: &UnitData,
    equipment: impl Fn(&str) -> Stats,
    sub_unit_mods: &HashMap<String, SubUnitModifier>,
) -> Option<TemplateCombat> {
    if units.sub_units.is_empty() {
        return None;
    }
    template_combat_with_plan(t, base, units, &TemplateCombatPlan::new(t, units, sub_unit_mods), equipment)
}

pub fn template_combat_with_plan(
    t: &DivisionTemplate,
    base: &Stats,
    units: &UnitData,
    plan: &TemplateCombatPlan<'_>,
    equipment: impl Fn(&str) -> Stats,
) -> Option<TemplateCombat> {
    let equipment = &equipment;
    let s = DivisionTemplate::stats_with_resolved(units, &plan.resolved, |a| equipment(a))?;
    let pct = |v: f32, b: f32| aoww_types::cast::f32_to_u16((100.0 * v / b.max(0.01)).clamp(10.0, 1000.0));
    let battalions = &plan.battalions;
    let total: u32 = battalions.iter().map(|&(_, n)| n).sum();
    let line_total: u32 = battalions.iter().filter(|&&(u, _)| !u.is_support).map(|&(_, n)| n).sum();
    let is_special_forces = battalions.iter().any(|&(u, n)| n > 0 && u.special_forces);
    let is_marine = battalions.iter().any(|&(u, n)| n > 0 && u.marines);
    let (terrain_attack, terrain_defense, terrain_movement) = plan.terrain;
    let (special, amphibious_attack, amphibious_defense) = plan.special;
    let (mut org, mut hp, mut width, mut hardness, mut supply, mut line, mut supply_factor) = (0f32, 0f32, 0f32, 0f32, 0f32, 0f32, 0f32);
    let mut bonus_support = SupportStats::default();
    let (mut morale, mut entrenchment, mut initiative, mut suppression) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    let mut speed_factor = f32::INFINITY;
    for r in &plan.resolved {
        let (u, n, u_mod) = (r.unit, r.count, r.modifier);
        let (share, flat) = (r.share, r.flat);
        let weight = n as f32 / line_total.max(1) as f32;
        bonus_support.add(&SupportStats {
            reliability: (share.reliability + flat.reliability) * weight,
            equipment_capture: (share.equipment_capture + flat.equipment_capture) * weight,
            ..Default::default()
        });
        morale += ((u.default_morale + u_mod.default_morale) * (1.0 + share.default_morale) + flat.default_morale).max(0.0) * n as f32;
        entrenchment += ((u.entrenchment + u_mod.entrenchment) * (1.0 + share.entrenchment) + flat.entrenchment).max(0.0) * n as f32;
        initiative += ((u.initiative + u_mod.initiative) * (1.0 + share.initiative) + flat.initiative).max(0.0)
            * if u.is_support { n as f32 } else { weight };
        suppression += (u.suppression * (1.0 + share.suppression) + flat.suppression).max(0.0) * n as f32;
        if !u.is_support {
            let base = (1.0 + u.maximum_speed).max(0.01);
            speed_factor =
                speed_factor.min(((base + u_mod.maximum_speed) * (1.0 + share.maximum_speed) + flat.maximum_speed).max(0.0) / base);
        }
        let n = n as f32;
        supply +=
            (u.supply_consumption * (1.0 + u_mod.supply_consumption + share.supply_consumption).max(0.05) + flat.supply_consumption) * n;
        supply_factor += (u.supply_factor + u_mod.supply_factor) * n;
        org +=
            ((u.max_organisation + u_mod.max_organisation) * (1.0 + share.max_organisation).max(0.0) + flat.max_organisation).max(0.0) * n;
        hp += (u.max_strength * (1.0 + share.max_strength).max(0.0) + flat.max_strength) * n;
        width += (u.combat_width + u_mod.combat_width).max(0.0) * n;
        if !u.is_support {
            hardness += u.need.keys().map(|a| equipment(a).hardness).fold(0.0, f32::max) * n;
            line += n;
        }
    }
    supply *= (1.0 + supply_factor).max(0.05);
    let mut support = bonus_support;
    for r in &plan.resolved {
        let (u, n, u_mod) = (r.unit, r.count, r.modifier);
        let weight = if u.is_support { n as f32 } else { n as f32 / (line_total.max(1) as f32) };
        let (own, extra) = if u.is_support { (u.support, u_mod.support) } else { (Default::default(), u_mod.support) };
        for part in [own, extra] {
            support.add(&SupportStats {
                casualty_trickleback: part.casualty_trickleback * weight,
                experience_loss: part.experience_loss * weight,
                reliability: part.reliability * weight,
                equipment_capture: part.equipment_capture * weight,
                suppression: part.suppression * weight,
                fuel: part.fuel * weight,
            });
        }
    }
    let profile = DivProfile {
        org: org / total.max(1) as f32,
        hp: hp.max(1.0),
        width: width.max(1.0),
        soft_attack: s.soft_attack,
        hard_attack: s.hard_attack,
        defense: s.defense,
        breakthrough: s.breakthrough,
        hardness: (hardness / line.max(1.0)).clamp(0.0, 1.0),
        armor: s.armor,
        piercing: s.ap_attack,
        supply,
    };
    let guns = t.railway_guns();
    let (profile, s) = if guns > 0 {
        let attack: f32 = battalions
            .iter()
            .filter(|&&(u, _)| u.need.keys().any(|a| a.contains("railway_gun")))
            .map(|&(u, n)| u.need.keys().map(|a| equipment(a).soft_attack).fold(0.0, f32::max) * n as f32)
            .sum();
        let p = railway_gun_profile(attack, guns, t.super_heavy_railway_guns(), profile.supply);
        let mut s = s;
        s.soft_attack = p.soft_attack;
        s.hard_attack = p.hard_attack;
        s.defense = p.defense;
        s.breakthrough = 0.0;
        s.armor = 0.0;
        s.ap_attack = p.piercing;
        (p, s)
    } else {
        (profile, s)
    };
    Some(TemplateCombat {
        profile,
        attack: pct(attack_score(&s), attack_score(base)),
        defense: pct(s.defense, base.defense),
        armor: aoww_types::cast::f32_to_u8(s.armor.clamp(0.0, 255.0)),
        piercing: aoww_types::cast::f32_to_u8(s.ap_attack.clamp(0.0, 255.0)),
        anti_air_attack: s.air_attack,
        terrain_attack,
        terrain_defense,
        terrain_movement,
        amphibious_attack,
        amphibious_defense,
        special,
        support,
        morale: morale / total.max(1) as f32,
        entrenchment,
        speed_factor: if speed_factor.is_finite() { speed_factor } else { 1.0 },
        initiative,
        suppression,
        reliability: 1.0,
        is_special_forces,
        is_marine,
    })
}

pub fn state_has_core(w: &World, country: CountryId, state: usize) -> bool {
    w.state_grid.state_cores.get(state).is_some_and(|cores| cores.binary_search(&country.raw()).is_ok())
}

/// The state a province belongs to (provinces belong to one state at most).
pub fn state_of_province(w: &World, province: u32) -> Option<usize> {
    w.st.state_for_province.get(province as usize).copied().filter(|s| !s.is_none()).map(StateId::index)
}

/// Who works state `i`: the controller of its capital. Its owner (`state_owner`) holds it in
/// law and changes only by peace, annexation or script; while a war goes on the two can differ.
pub fn state_holder(w: &World, i: usize) -> u16 {
    state_holder_in(&w.st, &w.controller, i)
}

/// [`state_holder`] for a caller that holds a view of the World, not the World itself.
pub fn state_holder_in(st: &Static, controller: &[CountryId], i: usize) -> u16 {
    st.states.get(i).and_then(|s| controller.get(s.capital as usize)).map_or(CountryId::NONE.raw(), |c| c.raw())
}

/// Whether the country has the technology of the paratrooper battalion (or none gates it).
/// Air transport, wings of transports and airborne operations are for these countries only.
pub fn paratroopers_researched(w: &World, c: usize) -> bool {
    w.research.researched.get(c).is_some_and(|researched| w.st.tech.subunit_unlocked(researched, "paratrooper"))
}

/// A province's victory points: the game's plus what scripts added.
pub fn vp_of(w: &World, province: usize) -> i32 {
    let base = w.st.vp.get(province).copied().unwrap_or(0);
    let added = w
        .countries
        .vp_extra
        .binary_search_by_key(&aoww_types::cast::to_u32(province), |&(p, _)| p)
        .ok()
        .and_then(|i| w.countries.vp_extra.get(i))
        .map_or(0, |&(_, v)| v);
    aoww_types::cast::to_i32((i64::from(base) + i64::from(added)).clamp(0, i64::from(i32::MAX)))
}

pub fn master(w: &World, c: u16) -> Option<u16> {
    w.diplomacy.subjects.overlord.get(c as usize).copied().flatten()
}

pub fn is_puppet_of(w: &World, c: u16, master_id: u16) -> bool {
    w.diplomacy.subjects.overlord.get(c as usize).copied().flatten() == Some(master_id)
}

/// Rubber a day from one synthetic refinery level: one, plus what the country's researched
/// technologies and its focus and character effects add.
pub fn refinery_rubber_per_level(w: &World, c: usize) -> i32 {
    let researched = w.research.researched.get(c).map_or(&[][..], Vec::as_slice);
    let base = 1 + i32::from(w.resources.refinery_rubber_bonus.get(c).copied().unwrap_or(0));
    w.st.tech.techs.iter().zip(researched).filter(|(_, done)| **done).fold(base, |sum, (t, _)| sum.saturating_add(t.refinery_rubber))
}

pub fn same_faction(w: &World, a: u16, b: u16) -> bool {
    same_faction_of(&w.diplomacy.factions.leader, a, b)
}

/// [`same_faction`] over each country's faction leader, for a rule that holds only that.
pub fn same_faction_of(leader: &[Option<u16>], a: u16, b: u16) -> bool {
    if a == b {
        return true;
    }
    let la = leader.get(a as usize).copied().flatten();
    let lb = leader.get(b as usize).copied().flatten();
    la.is_some() && la == lb
}

pub fn is_ally(w: &World, a: u16, b: u16) -> bool {
    if a == b {
        return true;
    }
    is_puppet_of(w, a, b) || is_puppet_of(w, b, a) || (master(w, a).is_some() && master(w, a) == master(w, b)) || same_faction(w, a, b)
}

/// The template a division was built from, if its owner still has it.
pub fn template_of<'t>(templates: &'t [Vec<DivisionTemplate>], d: &Division) -> Option<&'t DivisionTemplate> {
    templates.get(d.owner.index())?.get(d.template_id as usize)
}

pub fn radar_range(level: u8, d: &Defines) -> f64 {
    if level == 0 {
        return 0.0;
    }
    d.radar_range_base as f64
        + d.radar_range_min as f64
        + (d.radar_range_max - d.radar_range_min).max(0.0) as f64 * (level.min(15) - 1) as f64 / 14.0
}

/// `date` for any day of the campaign (the tension window's rows).
pub fn date_of(day: u32) -> (u32, u32, u32) {
    const MONTH_DAYS: [u32; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let mut d = day % 365;
    let mut m = 0usize;
    for (idx, &len) in MONTH_DAYS.iter().enumerate() {
        if d < len {
            m = idx;
            break;
        }
        d -= len;
    }
    (1936 + day / 365, aoww_types::cast::to_u32(m) + 1, d + 1)
}

/// The campaign day a calendar date falls on (the inverse of `date_of`).
pub fn day_of(date: (u32, u32, u32)) -> u32 {
    const MONTH_DAYS: [u32; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let (y, m, d) = (date.0.max(1936), date.1.clamp(1, 12) as usize, date.2.clamp(1, 31));
    (y - 1936) * 365 + MONTH_DAYS.iter().take(m - 1).sum::<u32>() + d - 1
}

/// Decode the typed state source of a v147 event; legacy country sources and NONE
/// keep their original values. The returned index is resolved by the data/query owner.
pub fn event_from_state(from: u16) -> Option<usize> {
    (from != NONE && from & 0x8000 != 0).then_some((from & 0x7fff) as usize)
}
