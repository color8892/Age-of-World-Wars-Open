//! World adapter, province-owned hourly tactic state, doctrine gates and persistence.
use aoww_country::doctrines::DoctrineState;
use aoww_country::research::ResearchState;
use aoww_data::characters::CharacterData;
use aoww_data::doctrines::DoctrineReward;
use aoww_data::modifiers::CountryMods;
use aoww_data::units_data::SubUnitModifier;
use aoww_save::Bin;
use aoww_tactics::land_tactics_runtime::{
    BattleContext, BattleTacticModifiers, BattleTacticSnapshot, BattleTacticState, SideContext, TacticStateStore, Ternary, resolve_round,
};
pub use aoww_tactics::preferred::{PREFERRED_TACTIC_COST, PREFERRED_TACTIC_WEIGHT, UNPREFERABLE_TACTICS, dominant_side_country};
use aoww_types::CountryId;
use aoww_world::state::division_template::DivisionTemplate;
pub use aoww_world::state::land_tactics::PreferredTactic;
use aoww_world::state::timed_leader_traits::TimedUnitLeaderTrait;
use aoww_world::types::Division;
use aoww_world::{ArmyCommandState, PeopleState, Static, World};
use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, OnceLock, RwLock};

type TacticTemplateFacts = (Arc<BTreeSet<String>>, u32, u32, f32);
type TacticGeneralFacts = (f64, Arc<Vec<String>>);

#[derive(Default)]
struct TacticDivision {
    skill: f64,
    traits: Option<Arc<Vec<String>>>,
    units: Option<Arc<BTreeSet<String>>>,
    artillery: u32,
    battalions: u32,
    recon: f32,
}

/// Read-only view of the immutable `World` fields needed by `TacticEnvironment`
/// during `hours_batch`, leaving `divisions`, `tactics.land_tactics`, and
/// province buffers free for mutable borrowing.
pub struct TacticWorldView<'a> {
    pub st: &'a Static,
    pub day: u32,
    pub script_military_hour: Option<u64>,
    pub vp_extra: &'a [(u32, i32)],
    pub country_mods: &'a [CountryMods],
    pub enabled_tactics: &'a [BTreeSet<String>],
    pub doctrines: &'a DoctrineState,
    pub research: &'a ResearchState,
    pub templates: &'a [Vec<DivisionTemplate>],
    pub army_command: &'a ArmyCommandState,
    pub people: &'a PeopleState,
    pub character_data: &'a CharacterData,
    pub timed_unit_leader_traits: &'a [TimedUnitLeaderTrait],
}

impl TacticWorldView<'_> {
    fn active_doctrine_rewards(&self, owner: CountryId) -> Vec<&DoctrineReward> {
        let mut out = Vec::new();
        for p in self.doctrines.doctrine_progress.get(owner.index()).into_iter().flatten() {
            let data = &self.st.doctrine_data;
            if !self.doctrines.grand_doctrines.get(owner.index()).is_some_and(|g| g.contains(&p.grand)) {
                continue;
            }
            if let Some(sub) = data.nodes.get(&p.sub) {
                out.extend(sub.rewards.iter().take(p.unlocked as usize));
            }
            if p.milestone
                && let Some(grand) = data.nodes.get(&p.grand)
                && let Some(i) = grand.tracks.iter().position(|t| t == &p.track)
                && let Some(reward) = grand.milestones.get(i)
            {
                out.push(reward);
            }
        }
        out
    }

    fn unlocked_tactics(&self, c: u16) -> BTreeSet<String> {
        let mut out = self.enabled_tactics.get(c as usize).cloned().unwrap_or_default();
        for id in self.doctrines.grand_doctrines.get(c as usize).into_iter().flatten() {
            if let Some(node) = self.st.doctrine_data.nodes.get(id) {
                out.extend(node.tactics.iter().cloned());
            }
        }
        for progress in self.doctrines.doctrine_progress.get(c as usize).into_iter().flatten() {
            if self.doctrines.grand_doctrines.get(c as usize).is_some_and(|g| g.contains(&progress.grand))
                && let Some(node) = self.st.doctrine_data.nodes.get(&progress.sub)
            {
                out.extend(node.tactics.iter().cloned());
            }
        }
        for reward in self.active_doctrine_rewards(CountryId(c)) {
            out.extend(reward.tactics.iter().cloned());
        }
        for (i, t) in self.st.tech.techs.iter().enumerate() {
            if self.research.researched.get(c as usize).and_then(|r| r.get(i)).copied().unwrap_or(false) {
                out.extend(t.tactics.iter().cloned());
            }
        }
        out
    }

    fn country_sub_unit_modifiers(&self, c: u16) -> HashMap<String, SubUnitModifier> {
        let mut mods: HashMap<String, SubUnitModifier> = HashMap::new();
        let cu = c as usize;
        if let Some(res) = self.research.researched.get(cu) {
            for (idx, &is_researched) in res.iter().enumerate() {
                if is_researched && let Some(tech) = self.st.tech.get(aoww_types::cast::to_u16(idx)) {
                    for (cat, m) in &tech.sub_unit_modifiers {
                        mods.entry(cat.clone()).or_default().add(m);
                    }
                }
            }
        }
        if let Some(doc_ids) = self.doctrines.grand_doctrines.get(cu) {
            for id in doc_ids {
                if let Some(node) = self.st.doctrine_data.nodes.get(id) {
                    for (cat, m) in &node.sub_unit_modifiers {
                        mods.entry(cat.clone()).or_default().add(m);
                    }
                }
            }
        }
        for p in self.doctrines.doctrine_progress.get(cu).into_iter().flatten() {
            if let Some(sub) = self.st.doctrine_data.nodes.get(&p.sub) {
                for (cat, m) in &sub.sub_unit_modifiers {
                    mods.entry(cat.clone()).or_default().add(m);
                }
            }
        }
        for reward in self.active_doctrine_rewards(CountryId(c)) {
            for (cat, m) in &reward.sub_unit_modifiers {
                mods.entry(cat.clone()).or_default().add(m);
            }
        }
        let rocket = self.country_mods.get(cu).map_or(0.0, |m| m.rocket_attack_factor);
        if rocket != 0.0 {
            for name in ["rocket_artillery", "motorized_rocket_artillery"] {
                let e = mods.entry(name.to_owned()).or_default();
                e.soft_attack += rocket;
                e.hard_attack += rocket;
            }
        }
        mods
    }

    fn unit_leader_has_trait(&self, ch: u32, name: &str) -> bool {
        let hour = self.script_military_hour.unwrap_or(self.day as u64 * 24);
        if self.timed_unit_leader_traits.iter().any(|r| r.character == ch && r.name == name && r.due_hour > hour) {
            return true;
        }
        let Some(c) = self.character_data.characters.get(ch as usize) else { return false };
        if self.people.traits_removed.get(&c.id).is_some_and(|r| r.iter().any(|t| t == name)) {
            return false;
        }
        c.leader.as_ref().is_some_and(|l| l.traits.iter().any(|t| t == name))
            || self.people.traits_added.get(&c.id).is_some_and(|a| a.iter().any(|t| t == name))
    }

    fn vp_of(&self, province: usize) -> i32 {
        let base = self.st.vp.get(province).copied().unwrap_or(0);
        let key = aoww_types::cast::to_u32(province);
        let added = self.vp_extra.binary_search_by_key(&key, |&(p, _)| p).ok().and_then(|i| self.vp_extra.get(i)).map_or(0, |&(_, v)| v);
        aoww_types::cast::to_i32((i64::from(base) + i64::from(added)).clamp(0, i64::from(i32::MAX)))
    }
}

pub struct TacticEnvironment<'a> {
    world: TacticWorldView<'a>,
    div_meta: Vec<(u16, u32, i32)>,
    preferred: Vec<Option<String>>,
    divisions: Vec<OnceLock<TacticDivision>>,
    unlocked: Vec<OnceLock<BTreeSet<String>>>,
    modifiers: Vec<OnceLock<HashMap<String, SubUnitModifier>>>,
    template_facts: RwLock<HashMap<(u16, u8), Option<TacticTemplateFacts>>>,
    army_generals: OnceLock<HashMap<(u16, u32), Option<u32>>>,
    leader_ups: OnceLock<HashMap<u32, u8>>,
    general_facts: RwLock<HashMap<u32, Option<TacticGeneralFacts>>>,
}

impl<'a> TacticEnvironment<'a> {
    pub fn from_world_view(world: TacticWorldView<'a>, divisions: &[Division], preferred_tactics: &[PreferredTactic]) -> Self {
        let n_countries = world.st.n_countries;
        let mut preferred = vec![None; n_countries];
        for p in preferred_tactics {
            if let Some(slot) = preferred.get_mut(p.country as usize) {
                *slot = Some(p.tactic.clone());
            }
        }
        let div_meta = divisions.iter().map(|d| (d.owner.raw(), d.template_id as u32, d.army as i32)).collect();
        TacticEnvironment {
            world,
            div_meta,
            preferred,
            divisions: std::iter::repeat_with(OnceLock::new).take(divisions.len()).collect(),
            unlocked: std::iter::repeat_with(OnceLock::new).take(n_countries).collect(),
            modifiers: std::iter::repeat_with(OnceLock::new).take(n_countries).collect(),
            template_facts: RwLock::new(HashMap::new()),
            army_generals: OnceLock::new(),
            leader_ups: OnceLock::new(),
            general_facts: RwLock::new(HashMap::new()),
        }
    }

    fn unlocked_of(&self, c: u16) -> Option<&BTreeSet<String>> {
        self.unlocked.get(c as usize).map(|cell| cell.get_or_init(|| self.world.unlocked_tactics(c)))
    }

    fn division(&self, division: usize) -> Option<&TacticDivision> {
        self.divisions.get(division).map(|cell| cell.get_or_init(|| self.compute_division(division)))
    }

    fn compute_division(&self, division: usize) -> TacticDivision {
        let Some(&(owner, template_id, army)) = self.div_meta.get(division) else {
            return TacticDivision::default();
        };
        let template_id_u8 = aoww_types::cast::to_u8(template_id);
        let mut facts = TacticDivision::default();
        let cached_tmpl = self.template_facts.read().unwrap_or_else(|e| e.into_inner()).get(&(owner, template_id_u8)).cloned();
        let tmpl = match cached_tmpl {
            Some(v) => v,
            None => {
                let computed = self.world.templates.get(owner as usize).and_then(|ts| ts.get(template_id as usize)).map(|t| {
                    if let Some(slot) = self.modifiers.get(owner as usize) {
                        let mods = slot.get_or_init(|| self.world.country_sub_unit_modifiers(owner));
                        compute_tactic_template_facts(&self.world, t, mods)
                    } else {
                        let mods = self.world.country_sub_unit_modifiers(owner);
                        compute_tactic_template_facts(&self.world, t, &mods)
                    }
                });
                self.template_facts.write().unwrap_or_else(|e| e.into_inner()).entry((owner, template_id_u8)).or_insert(computed).clone()
            }
        };
        if let Some((units, battalions, artillery, recon)) = tmpl {
            facts.units = Some(units);
            facts.battalions = battalions;
            facts.artillery = artillery;
            facts.recon = recon;
        }
        let army_generals = self.army_generals.get_or_init(|| {
            let mut map = HashMap::with_capacity(self.world.army_command.armies.len());
            for a in &self.world.army_command.armies {
                map.entry((a.owner, a.id)).or_insert(a.general);
            }
            map
        });
        if let Some(g) = army_generals.get(&(owner, army.cast_unsigned())).copied().flatten() {
            let cached_general = self.general_facts.read().unwrap_or_else(|e| e.into_inner()).get(&g).cloned();
            let general = match cached_general {
                Some(v) => v,
                None => {
                    let leader_ups = self.leader_ups.get_or_init(|| {
                        let mut map = HashMap::with_capacity(self.world.people.leader_progress.len());
                        for p in &self.world.people.leader_progress {
                            map.entry(p.character).or_insert(p.ups);
                        }
                        map
                    });
                    let computed = compute_tactic_general_facts(&self.world, g, leader_ups);
                    self.general_facts.write().unwrap_or_else(|e| e.into_inner()).entry(g).or_insert(computed).clone()
                }
            };
            if let Some((skill, traits)) = general {
                facts.skill = skill;
                facts.traits = Some(traits);
            }
        }
        facts
    }

    pub fn reconnaissance_of(&self, division: usize) -> f32 {
        self.division(division).map_or(0.0, |d| d.recon.max(0.0))
    }
}

fn compute_tactic_template_facts(
    world: &TacticWorldView<'_>,
    t: &DivisionTemplate,
    mods: &HashMap<String, SubUnitModifier>,
) -> TacticTemplateFacts {
    let battalions = t.battalion_counts().iter().map(|&n| n as u32).sum();
    let artillery = t.artillery_battalions as u32;
    let units = t.sub_units();
    let unit_set: BTreeSet<String> = units.iter().filter(|(_, n)| *n > 0).map(|(name, _)| (*name).to_owned()).collect();
    let mut recon = 0.0f32;
    for &(name, n) in &units {
        if n == 0 {
            continue;
        }
        if let Some(unit) = world.st.unit_data.get(name) {
            let extra = mods.get(name).map_or(0.0, |m| m.recon)
                + unit.categories.iter().map(|cat| mods.get(cat).map_or(0.0, |m| m.recon)).sum::<f32>();
            recon = recon.max(unit.recon + extra);
        }
    }
    (Arc::new(unit_set), battalions, artillery, recon)
}

fn compute_tactic_general_facts(world: &TacticWorldView<'_>, g: u32, leader_ups: &HashMap<u32, u8>) -> Option<TacticGeneralFacts> {
    let ch = world.character_data.characters.get(g as usize)?;
    let leader = ch.leader.as_ref()?;
    let skill = leader.skill as f64 + leader_ups.get(&g).copied().unwrap_or(0) as f64;
    let names: BTreeSet<_> = leader.traits.iter().chain(world.people.traits_added.get(&ch.id).into_iter().flatten()).cloned().collect();
    let traits = Arc::new(names.into_iter().filter(|t| world.unit_leader_has_trait(g, t)).collect());
    Some((skill, traits))
}

pub fn unlocked_tactics(w: &World, c: u16) -> BTreeSet<String> {
    tactic_world_view(w).unlocked_tactics(c)
}

fn tactic_world_view(w: &World) -> TacticWorldView<'_> {
    TacticWorldView {
        st: &w.st,
        day: w.day,
        script_military_hour: w.event_queue.script_military_hour,
        vp_extra: &w.countries.vp_extra,
        country_mods: &w.countries.country_mods,
        enabled_tactics: &w.combat.tactics.enabled_tactics,
        doctrines: &w.research.doctrines,
        research: &w.research,
        templates: &w.training_state.templates,
        army_command: &w.army_command,
        people: &w.people,
        character_data: &w.people.character_data,
        timed_unit_leader_traits: &w.people.timed_unit_leader_traits,
    }
}

pub fn state_land_tactics(w: &mut World, b: &mut Bin) {
    b.vec_len(&mut w.combat.tactics.land_tactics, w.controller.len());
    b.vec_len(&mut w.combat.tactics.enabled_tactics, w.st.n_countries);
    if !b.is_err() {
        let snaps: Vec<_> = w
            .combat
            .tactics
            .land_tactics
            .iter()
            .enumerate()
            .filter_map(|(p, s)| s.as_ref().map(|s| BattleTacticSnapshot { province: aoww_types::cast::to_u32(p), state: s.clone() }))
            .collect();
        if snaps.iter().any(|s| {
            s.state.attacker_country as usize >= w.st.n_countries
                || s.state.defender_country as usize >= w.st.n_countries
                || !w.st.land.get(s.province as usize).copied().unwrap_or(false)
                || s.state.last_pick_hour > w.day as u64 * 24 + 23
                || s.state.rounds == 0
        }) || w.combat.tactics.enabled_tactics.iter().flatten().any(|id| w.st.land_tactics.get(id).is_none())
            || TacticStateStore::restore(snaps, &w.st.land_tactics).is_err()
        {
            b.fail("invalid saved land tactics");
        }
    }
}

/// Host-side facts are derived before the parallel loop. A province writes only its own slot.
pub fn select_tactics(
    st: &Static,
    divisions: &[Division],
    hour: u32,
    p: usize,
    attackers: &[(usize, f32, f32)],
    defenders: &[(usize, f32, f32)],
    env: &TacticEnvironment<'_>,
    slot: &mut Option<BattleTacticState>,
    side_summary: &dyn Fn(&[(usize, f32, f32)]) -> (f32, bool, bool),
) -> BattleTacticModifiers {
    if st.land_tactics.tactics.is_empty() {
        *slot = None;
        return Default::default();
    }
    let dominant = |side: &[(usize, f32, f32)]| {
        dominant_side_country(side.iter().filter_map(|&(i, _, _)| divisions.get(i).map(|d| (d.owner.raw(), i64::from(d.strength)))))
    };
    let (Some(ac), Some(dc)) = (dominant(attackers), dominant(defenders)) else {
        *slot = None;
        return Default::default();
    };
    if ac == dc {
        *slot = None;
        return Default::default();
    }
    let state = match slot {
        Some(s) if s.attacker_country == ac && s.defender_country == dc => s,
        _ => slot.insert(BattleTacticState { attacker_country: ac, defender_country: dc, ..Default::default() }),
    };
    let commander = |side: &[(usize, f32, f32)], c| {
        side.iter()
            .filter_map(|&(i, _, _)| divisions.get(i).filter(|d| d.owner == c).map(|d| (i, d)))
            .max_by_key(|&(_, d)| (d.strength, std::cmp::Reverse(d.id)))
            .and_then(|(i, _)| env.division(i))
    };
    let (Some(a), Some(d)) = (commander(attackers, ac), commander(defenders, dc)) else {
        return Default::default();
    };
    let at: Vec<_> = a.traits.as_deref().map_or(&[][..], Vec::as_slice).iter().map(String::as_str).collect();
    let dt: Vec<_> = d.traits.as_deref().map_or(&[][..], Vec::as_slice).iter().map(String::as_str).collect();
    let recon = |side: &[(usize, f32, f32)]| side.iter().filter_map(|&(i, _, _)| env.division(i).map(|d| d.recon)).fold(0.0f32, f32::max);
    let (ar, dr) = (recon(attackers), recon(defenders));
    let artillery = |side: &[(usize, f32, f32)]| {
        let total: u32 = side.iter().filter_map(|&(i, _, _)| env.division(i).map(|d| d.battalions)).sum();
        let arts: u32 = side.iter().filter_map(|&(i, _, _)| env.division(i).map(|d| d.artillery)).sum();
        arts as f64 / total.max(1) as f64
    };
    let has_unit = |side: &[(usize, f32, f32)], name: &str| {
        if side.iter().any(|&(i, _, _)| env.division(i).is_some_and(|d| d.units.as_ref().is_some_and(|s| s.contains(name)))) {
            Ternary::True
        } else if side.iter().any(|&(i, _, _)| env.division(i).is_some_and(|d| d.units.is_none())) {
            Ternary::Unknown("missing division template".into())
        } else {
            Ternary::False
        }
    };
    let au = |name: &str| has_unit(attackers, name);
    let du = |name: &str| has_unit(defenders, name);
    let unlock = |c: u16, name: &str| {
        if env.unlocked_of(c).is_some_and(|u| u.contains(name)) { Ternary::True } else { Ternary::False }
    };
    let ag = |name: &str| unlock(ac, name);
    let dg = |name: &str| unlock(dc, name);
    let unknown = |name: &str| Ternary::Unknown(format!("combat modifier {name} is not modelled"));
    let make = |side: &[(usize, f32, f32)],
                c: u16,
                is_attacker: bool,
                commander: &TacticDivision,
                traits,
                has_tactic,
                has_unit_type,
                recon_advantage| {
        let (hardness, has_reserves, frontage_full) = side_summary(side);
        SideContext {
            country: c,
            tag: st.tags.get(c as usize).map_or("", String::as_str),
            is_attacker,
            commander_skill: commander.skill,
            commander_traits: traits,
            recon_advantage,
            hardness: hardness as f64,
            artillery_ratio: artillery(side),
            has_reserves,
            frontage_full,
            has_tactic,
            has_unit_type,
            preferred_tactic: env.preferred.get(c as usize).and_then(|o| o.as_deref()),
            preferred_tactic_factor: PREFERRED_TACTIC_WEIGHT,
        }
    };
    let ctx = BattleContext {
        battle_key: aoww_types::cast::to_u32(p),
        hour: hour as u64,
        phase: state.phase.clone(),
        terrain: st.map.defs.get(p).map_or("", |d| d.terrain.as_str()),
        province_vp: env.world.vp_of(p) as f64,
        has_combat_modifier: &unknown,
        attacker: make(attackers, ac, true, a, &at, &ag, &au, ar > dr),
        defender: make(defenders, dc, false, d, &dt, &dg, &du, dr > ar),
    };
    resolve_round(&st.land_tactics, state, &ctx).modifiers
}
