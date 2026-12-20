//! Air combat attributes of the aircraft the game files define.
//!
//! The four numbers the air-combat settlement uses (`air_attack`,
//! `air_defence`, `air_agility`, `maximum_speed`) are read from
//! `common/units/equipment/*.txt` (airframes) and `modules/00_plane_modules.txt`
//! (modules), independently of the land-equipment `Stats`.
//!
//! The game has two families of aircraft definitions, and the starting
//! technologies of a country decide which it has:
//! - fixed models (`fighter_equipment_1`, `CAS_equipment_2`,
//!   `strat_bomber_equipment_1`, ...), whose stats sit in the definition;
//! - modular airframes (`small_plane_airframe_1`, `large_plane_airframe_1`,
//!   ...) whose attack comes from fitted modules.
//!
//! The simulation keeps no per-model stock of aircraft, so a country's wings of a
//! role fly one *representative model*: the newest candidate (by `year`, then
//! name) whose airframe a researched technology unlocks (`enable_equipments`),
//! else the oldest candidate. A modular airframe is resolved with its default
//! modules, then each empty slot takes the best researched fitting module
//! (see `role_categories`), then `(base + sum(add_stats)) * (1 + sum(multiply_stats))`.
//! That fit is an engine rule, not a recorded player design.
use aoww_types::cast;

use crate::pdx::{self, Block};
use aoww_types::AirWingRole;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;
use std::sync::{Arc, Mutex};

/// Minimal technology unlock view needed to project representative aircraft stats,
/// decoupling `aircraft_data` from the full `TechData` loader and tree.
pub trait TechUnlockSource {
    fn for_each_unlock(&self, f: &mut dyn FnMut(u16, &[String], &[String]));
}

impl<T: TechUnlockSource + ?Sized> TechUnlockSource for Arc<T> {
    fn for_each_unlock(&self, f: &mut dyn FnMut(u16, &[String], &[String])) {
        (**self).for_each_unlock(f);
    }
}

/// Stats read, in this order: air_attack, air_defence, air_agility, maximum_speed.
const KEYS: [&str; 4] = ["air_attack", "air_defence", "air_agility", "maximum_speed"];
const MAX_CHAIN: usize = 32;

/// Raw air-combat attributes projected from equipment/module definitions.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct AircraftStats {
    pub attack: f32,
    pub defence: f32,
    pub agility: f32,
    pub speed: f32,
}

impl AircraftStats {
    pub const NEUTRAL: Self = Self { attack: 1.0, defence: 1.0, agility: 1.0, speed: 1.0 };
}

fn stats_from_array(v: [f32; 4]) -> AircraftStats {
    AircraftStats {
        attack: v[0].max(0.0) * aoww_types::cast::f64_to_f32(crate::defines::AIR_ATTACK_FACTOR),
        defence: v[1].max(0.0),
        agility: v[2].max(0.0),
        speed: v[3].max(0.0),
    }
}

#[derive(Clone, Debug, Default)]
struct Def {
    parent: Option<String>,
    archetype: Option<String>,
    year: u32,
    ty: Option<String>,
    stats: [Option<f32>; 4],
    defaults: Option<BTreeMap<String, String>>,
    slots: Option<BTreeMap<String, BTreeSet<String>>>,
}

#[derive(Clone, Debug, Default)]
struct Module {
    parent: Option<String>,
    category: Option<String>,
    add: [Option<f32>; 4],
    multiply: [Option<f32>; 4],
    thrust: Option<f32>,
}

#[derive(Clone, Debug)]
struct Candidate {
    name: String,
    /// Definition whose chain supplies the stats (a duplicated archetype's
    /// numbered variant is a copy of the source archetype's variant).
    def: String,
    role: AirWingRole,
    year: u32,
}

/// Technologies that unlock each candidate airframe and each module.
#[derive(Clone, Debug, Default)]
struct Unlocks {
    equipment: HashMap<String, Vec<u16>>,
    modules: HashMap<String, Vec<u16>>,
    /// Plane models some technology can unlock, oldest first.
    candidates: Vec<Candidate>,
    /// Every module with its inheritance resolved (cycles and unknown parents left out).
    resolved: BTreeMap<String, Module>,
}

struct PreparedUnlocks {
    // This owned lease prevents safe mutation of the indexed catalog in place.
    tech: Arc<dyn TechUnlockSource + Send + Sync>,
    unlocks: Arc<Unlocks>,
}

impl std::fmt::Debug for PreparedUnlocks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreparedUnlocks").field("unlocks", &self.unlocks).finish_non_exhaustive()
    }
}

#[derive(Debug, Default)]
pub struct AircraftData {
    defs: HashMap<String, Def>,
    modules: HashMap<String, Module>,
    /// Duplicated archetype -> (source archetype, type).
    duplicates: BTreeMap<String, (String, String)>,
    /// Problems met while reading (cycles, unknown modules), for diagnostics.
    pub issues: std::sync::Arc<std::sync::Mutex<BTreeSet<String>>>,
    prepared: Mutex<Option<PreparedUnlocks>>,
    #[cfg(test)]
    projection_builds: std::sync::atomic::AtomicUsize,
}

impl Clone for AircraftData {
    fn clone(&self) -> Self {
        Self {
            defs: self.defs.clone(),
            modules: self.modules.clone(),
            duplicates: self.duplicates.clone(),
            issues: Arc::clone(&self.issues),
            // A cloned data object starts with no catalog binding or retained lease.
            prepared: Mutex::new(None),
            #[cfg(test)]
            projection_builds: Default::default(),
        }
    }
}

/// Slot kinds filled by the best researched module and the categories each
/// role accepts there. Fighters carry guns in weapon slots; strategic
/// bombers defend themselves with turrets in special slots; every airframe
/// takes the best engine. CAS carries bombs and rockets (`cas_weapon`), which
/// add no `air_attack`, so a modular CAS plane has none. Anything else (bombs,
/// cameras, armour) adds none of the four stats here and stays at its default.
fn role_categories(role: AirWingRole, slot: &str) -> Option<&'static [&'static str]> {
    if slot.contains("engine") {
        return Some(&[]);
    }
    match role {
        AirWingRole::Fighter if slot.contains("weapon") => Some(&["fighter_weapon"]),
        AirWingRole::StrategicBomber if slot.starts_with("special_type_slot") => {
            Some(&["plane_special_module_defense_turret", "plane_special_module_defense_turret_x2"])
        }
        _ => None,
    }
}

fn first_type(b: &Block) -> Option<String> {
    if let Some(s) = b.get_str("type") {
        return Some(s.to_owned());
    }
    b.get_block("type").and_then(|t| t.values().find_map(|v| v.as_str().map(str::to_owned)))
}

fn read_stats(block: &Block, key: &str) -> [Option<f32>; 4] {
    let mut out = [None; 4];
    if let Some(b) = block.get_block(key) {
        for (slot, k) in out.iter_mut().zip(KEYS) {
            *slot = b.get_f64(k).map(cast::f64_to_f32).filter(|v| v.is_finite());
        }
    }
    out
}

impl AircraftData {
    /// Reads the plane definitions of `dir` (`common/units/equipment`) and its `modules` folder.
    pub fn load(dir: &Path) -> AircraftData {
        let mut data = AircraftData::default();
        data.read_dir(dir, false);
        data.read_dir(&dir.join("modules"), true);
        data
    }

    fn read_dir(&mut self, dir: &Path, modules: bool) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        let mut paths: Vec<_> = rd.flatten().map(|e| e.path()).filter(|p| p.extension().and_then(|s| s.to_str()) == Some("txt")).collect();
        paths.sort();
        for p in paths {
            let Ok(src) = pdx::read_text(&p) else { continue };
            let (root, _) = pdx::parse(&src);
            if modules {
                if let Some(mods) = root.get_block("equipment_modules") {
                    for item in &mods.items {
                        if let (Some(name), Some(b)) = (item.key, item.value.as_block()) {
                            self.modules.insert(
                                name.to_owned(),
                                Module {
                                    parent: b.get_str("parent").map(str::to_owned),
                                    category: b.get_str("category").map(str::to_owned),
                                    add: read_stats(b, "add_stats"),
                                    multiply: read_stats(b, "multiply_stats"),
                                    thrust: b.get_block("add_stats").and_then(|a| a.get_f64("thrust")).map(cast::f64_to_f32),
                                },
                            );
                        }
                    }
                }
                continue;
            }
            if let Some(dups) = root.get_block("duplicate_archetypes") {
                for item in &dups.items {
                    if let (Some(name), Some(b)) = (item.key, item.value.as_block())
                        && let (Some(source), Some(ty)) = (b.get_str("archetype"), first_type(b))
                    {
                        self.duplicates.insert(name.to_owned(), (source.to_owned(), ty));
                    }
                }
            }
            if let Some(eqs) = root.get_block("equipments") {
                for item in &eqs.items {
                    let (Some(name), Some(b)) = (item.key, item.value.as_block()) else { continue };
                    let defaults = b
                        .get_block("default_modules")
                        .map(|m| m.items.iter().filter_map(|i| Some((i.key?.to_owned(), i.value.as_str()?.to_owned()))).collect());
                    // `module_slots = inherit` is a plain value: no block, so the chain continues.
                    let slots = b.get_block("module_slots").map(|s| {
                        s.items
                            .iter()
                            .filter_map(|i| {
                                let slot = i.value.as_block()?;
                                let cats = slot
                                    .get_block("allowed_module_categories")
                                    .map(|c| c.values().filter_map(|v| v.as_str().map(str::to_owned)).collect())
                                    .unwrap_or_default();
                                Some((i.key?.to_owned(), cats))
                            })
                            .collect()
                    });
                    let mut stats = [None; 4];
                    for (slot, k) in stats.iter_mut().zip(KEYS) {
                        *slot = b.get_f64(k).map(cast::f64_to_f32).filter(|v| v.is_finite());
                    }
                    self.defs.insert(
                        name.to_owned(),
                        Def {
                            parent: b.get_str("parent").map(str::to_owned),
                            archetype: b.get_str("archetype").map(str::to_owned),
                            year: aoww_types::cast::to_u32(b.get_i64("year").unwrap_or(0).max(0)),
                            ty: first_type(b),
                            stats,
                            defaults,
                            slots,
                        },
                    );
                }
            }
        }
    }

    /// Role and defining entry of an equipment name, if it is a plane model
    /// that matters here: a fighter, CAS or strategic bomber (not carrier variants).
    fn classify(&self, name: &str) -> Option<(AirWingRole, String)> {
        if name.starts_with("cv_") {
            return None;
        }
        let (def, dup_type) = if self.defs.contains_key(name) {
            (name.to_owned(), None)
        } else {
            // `<duplicate>_<n>` is a copy of `<source>_<n>` with the duplicate's type.
            let (dup, (source, ty)) = self.duplicates.iter().find(|(d, _)| {
                name.strip_prefix(d.as_str())
                    .and_then(|r| r.strip_prefix('_'))
                    .is_some_and(|r| !r.is_empty() && r.bytes().all(|b| b.is_ascii_digit()))
            })?;
            let suffix = &name[dup.len()..];
            (format!("{source}{suffix}"), Some(ty.clone()))
        };
        let ty = dup_type.or_else(|| self.chain_type(&def))?;
        let role = match ty.as_str() {
            "fighter" => AirWingRole::Fighter,
            "cas" => AirWingRole::CAS,
            "strategic_bomber" => AirWingRole::StrategicBomber,
            "air_transport" => AirWingRole::Transport,
            "scout_plane" => AirWingRole::Scout,
            _ => return None,
        };
        // A fixed model whose archetype is a duplicate (CAS_equipment_n) is typed by it.
        Some((role, def))
    }

    fn chain_type(&self, def: &str) -> Option<String> {
        let mut seen = BTreeSet::new();
        let mut cur = Some(def.to_owned());
        let mut archetype_next = None;
        while let Some(name) = cur {
            if !seen.insert(name.clone()) || seen.len() > MAX_CHAIN {
                self.note(format!("inheritance cycle at {name}"));
                return None;
            }
            if let Some((_, ty)) = self.duplicates.get(&name) {
                return Some(ty.clone());
            }
            let d = self.defs.get(&name)?;
            if let Some(t) = &d.ty {
                return Some(t.clone());
            }
            archetype_next = archetype_next.or_else(|| d.archetype.clone());
            cur = d.parent.clone().or_else(|| archetype_next.take());
        }
        None
    }

    fn note(&self, msg: String) {
        if let Ok(mut set) = self.issues.lock() {
            set.insert(msg);
        }
    }

    fn build_unlocks(&self, tech: &dyn TechUnlockSource) -> Unlocks {
        #[cfg(test)]
        self.projection_builds.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut u = Unlocks::default();
        tech.for_each_unlock(&mut |i, enables, enables_modules| {
            for e in enables {
                u.equipment.entry(e.clone()).or_default().push(i);
            }
            for m in enables_modules {
                u.modules.entry(m.clone()).or_default().push(i);
            }
        });
        // A plane model must be unlockable by a technology to be a candidate.
        u.candidates = u
            .equipment
            .keys()
            .filter_map(|name| {
                let (role, def) = self.classify(name)?;
                let year = self.defs.get(&def)?.year;
                Some(Candidate { name: name.clone(), def, role, year })
            })
            .collect();
        u.candidates.sort_by(|a, b| (a.year, &a.name).cmp(&(b.year, &b.name)));
        u.resolved = self.modules.keys().filter_map(|n| Some((n.clone(), self.module_values(n)?))).collect();
        u
    }

    fn prepared_unlocks<T: TechUnlockSource + Send + Sync + 'static>(&self, tech: &Arc<T>) -> Arc<Unlocks> {
        // Recover the last completed binding after poison; a different immutable
        // input is rebuilt. No partially built value is ever published.
        let tech_dyn: Arc<dyn TechUnlockSource + Send + Sync> = Arc::clone(tech) as Arc<dyn TechUnlockSource + Send + Sync>;
        let mut prepared = self.prepared.lock().unwrap_or_else(|error| error.into_inner());
        if let Some(binding) = prepared.as_ref()
            && Arc::ptr_eq(&binding.tech, &tech_dyn)
        {
            return Arc::clone(&binding.unlocks);
        }
        let unlocks = Arc::new(self.build_unlocks(tech.as_ref()));
        *prepared = Some(PreparedUnlocks { tech: tech_dyn, unlocks: Arc::clone(&unlocks) });
        unlocks
    }

    /// Whether a module may be fitted given the researched technologies:
    /// modules no technology gates are always available (as `TechData::module_unlocked`).
    fn module_ready(unlocks: &Unlocks, researched: &[bool], name: &str) -> bool {
        match unlocks.modules.get(name) {
            None => true,
            Some(list) => list.iter().any(|&i| researched.get(i as usize).copied().unwrap_or(false)),
        }
    }

    /// Whether `name` resolves cleanly without module cycles or unknown parents.
    pub fn has_resolved_module(&self, name: &str) -> bool {
        self.module_values(name).is_some()
    }

    /// A module's four add/multiply values and thrust, child over parent.
    fn module_values(&self, name: &str) -> Option<Module> {
        let mut out = Module::default();
        let mut seen = BTreeSet::new();
        let mut cur = Some(name);
        while let Some(n) = cur {
            if !seen.insert(n) || seen.len() > MAX_CHAIN {
                self.note(format!("module inheritance cycle at {n}"));
                return None;
            }
            let Some(m) = self.modules.get(n) else {
                self.note(format!("unknown module {n}"));
                return None;
            };
            if out.category.is_none() {
                out.category = m.category.clone();
            }
            for (own, inherited) in out.add.iter_mut().zip(m.add).chain(out.multiply.iter_mut().zip(m.multiply)) {
                *own = own.or(inherited);
            }
            out.thrust = out.thrust.or(m.thrust);
            cur = m.parent.as_deref();
        }
        Some(out)
    }

    /// Inheritance chain of a definition: itself, its parents, then the
    /// archetype of the first definition. `None` on a cycle.
    fn chain(&self, def: &str) -> Option<Vec<&Def>> {
        let mut out = Vec::new();
        let mut seen = BTreeSet::new();
        let mut cur = Some(def);
        while let Some(n) = cur {
            if !seen.insert(n) || out.len() >= MAX_CHAIN {
                self.note(format!("inheritance cycle at {n}"));
                return None;
            }
            let d = self.defs.get(n)?;
            out.push(d);
            cur = d.parent.as_deref();
        }
        if let Some(a) = out.first().and_then(|d| d.archetype.as_deref())
            && seen.insert(a)
            && let Some(ad) = self.defs.get(a)
        {
            out.push(ad);
        }
        Some(out)
    }

    /// Stats of one candidate for a country that has researched `researched`.
    fn resolve(&self, unlocks: &Unlocks, researched: &[bool], c: &Candidate) -> Option<AircraftStats> {
        let chain = self.chain(&c.def)?;
        let mut v = [0f32; 4];
        for (i, slot) in v.iter_mut().enumerate() {
            *slot = chain.iter().find_map(|d| d.stats.get(i).copied().flatten()).unwrap_or(0.0);
        }
        // A model that states `air_attack` itself is a fixed one: nothing is fitted.
        let fixed = chain.iter().any(|d| d.stats[0].is_some());
        let mut add = [0f32; 4];
        let mut mult = [0f32; 4];
        let mut fitted: Vec<String> = Vec::new();
        let defaults = chain.iter().find_map(|d| d.defaults.as_ref());
        let slots = chain.iter().find_map(|d| d.slots.as_ref());
        if let Some(defaults) = defaults {
            fitted.extend(defaults.values().filter(|m| *m != "empty").cloned());
        }
        if !fixed && let Some(slots) = slots {
            for (slot, allowed) in slots {
                let Some(role_cats) = role_categories(c.role, slot) else { continue };
                // The default fit of this slot is replaced by the best researched module.
                let engine = slot.contains("engine");
                let mut best: Option<(f32, &str)> = None;
                for (name, mv) in &unlocks.resolved {
                    let Some(cat) = mv.category.as_deref() else { continue };
                    if !allowed.contains(cat) || !(engine || role_cats.contains(&cat)) {
                        continue;
                    }
                    if !Self::module_ready(unlocks, researched, name) {
                        continue;
                    }
                    let score = if engine { mv.thrust.unwrap_or(0.0) } else { mv.add[0].unwrap_or(0.0) };
                    if score <= 0.0 {
                        continue;
                    }
                    if best.is_none_or(|(s, n)| score > s || (score == s && name.as_str() < n)) {
                        best = Some((score, name.as_str()));
                    }
                }
                if let Some((_, name)) = best {
                    if let Some(old) = defaults.and_then(|d| d.get(slot)) {
                        fitted.retain(|m| m != old);
                    }
                    fitted.push(name.to_owned());
                }
            }
        }
        for name in &fitted {
            let Some(m) = self.module_values(name) else { continue };
            for (sum, value) in add.iter_mut().zip(m.add) {
                *sum += value.unwrap_or(0.0);
            }
            for (sum, value) in mult.iter_mut().zip(m.multiply) {
                *sum += value.unwrap_or(0.0);
            }
        }
        let mut out = [0f32; 4];
        for (((slot, base), add), mult) in out.iter_mut().zip(v).zip(add).zip(mult) {
            *slot = (base + add) * (1.0 + mult);
        }
        out.iter().all(|x| x.is_finite()).then(|| stats_from_array(out))
    }

    /// The stats a country's wings of `role` fly, given its researched
    /// technologies; `NEUTRAL` when the data defines no model of the role.
    pub fn representative(&self, tech: &dyn TechUnlockSource, researched: &[bool], role: AirWingRole) -> AircraftStats {
        self.representative_model(tech, researched, role).map_or(AircraftStats::NEUTRAL, |(_, s)| s)
    }

    /// Name and stats of the representative model.
    pub fn representative_model(
        &self,
        tech: &dyn TechUnlockSource,
        researched: &[bool],
        role: AirWingRole,
    ) -> Option<(String, AircraftStats)> {
        // A borrowed catalog may be a different instance or have changed in place.
        // Build once for this query and share the projection through all inner fits.
        self.representative_from_unlocks(&self.build_unlocks(tech), researched, role)
    }

    /// World hot path: retain a real immutable Arc lease, never a naked address key.
    /// A catalog mutation through Arc::make_mut creates a new allocation and binding.
    pub fn representative_model_shared<T: TechUnlockSource + Send + Sync + 'static>(
        &self,
        tech: &Arc<T>,
        researched: &[bool],
        role: AirWingRole,
    ) -> Option<(String, AircraftStats)> {
        self.representative_from_unlocks(&self.prepared_unlocks(tech), researched, role)
    }

    pub fn representative_shared<T: TechUnlockSource + Send + Sync + 'static>(
        &self,
        tech: &Arc<T>,
        researched: &[bool],
        role: AirWingRole,
    ) -> AircraftStats {
        self.representative_model_shared(tech, researched, role).map_or(AircraftStats::NEUTRAL, |(_, stats)| stats)
    }

    fn representative_from_unlocks(&self, unlocks: &Unlocks, researched: &[bool], role: AirWingRole) -> Option<(String, AircraftStats)> {
        let all = &unlocks.candidates;
        let of_role = || all.iter().filter(|c| c.role == role);
        let enabled = |c: &&Candidate| {
            unlocks.equipment.get(&c.name).is_some_and(|l| l.iter().any(|&i| researched.get(i as usize).copied().unwrap_or(false)))
        };
        let resolved = |c: &Candidate| self.resolve(unlocks, researched, c).map(|s| (c.name.clone(), s));
        // Newest first among the unlocked; every country has the oldest generation.
        // A model that cannot be resolved (a cycle) is skipped, not guessed.
        of_role().filter(enabled).rev().find_map(resolved).or_else(|| of_role().find_map(resolved))
    }
}

#[cfg(test)]
#[path = "aircraft_data_unit_tests.rs"]
mod tests;
