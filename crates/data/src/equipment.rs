//! Land equipment combat stats from `common/units/equipment/*.txt`.
//!
//! A variant (`infantry_equipment_1`) inherits every stat it does not set
//! from its `parent` chain and finally its `archetype`. Tank chassis carry no
//! weapons: their stats are the chassis plus its `default_modules`, and a
//! light cannon when the default design leaves the gun slot empty.
use aoww_types::cast;

use crate::pdx::{self, Block};
use std::collections::HashMap;
use std::path::Path;
mod designs;
use aoww_types::equipment_stats::KEYS;
pub use aoww_types::equipment_stats::{DesignPlan, Stats};
pub use designs::ConversionRules;

impl crate::units_data::EquipmentSelectorMatcher for EquipmentData {
    fn equipment_unit_selector_matches(&self, selector: &str, model: &str, types: &[String]) -> bool {
        EquipmentData::equipment_unit_selector_matches(self, selector, model, types)
    }
}

fn tank_chassis_archetype(name: &str) -> bool {
    matches!(
        name,
        "light_tank_chassis"
            | "medium_tank_chassis"
            | "heavy_tank_chassis"
            | "modern_tank_chassis"
            | "super_heavy_tank_chassis"
            | "amphibious_tank_chassis"
    )
}

/// Native duplicate `for_each` applies to numbered models, not the archetype.
/// Only observed literal stat assignment is supported; other gameplay
/// transformations must not silently produce an apparently complete catalog.
fn duplicate_model_sets(name: &str, block: &Block) -> Result<std::collections::BTreeMap<String, f64>, String> {
    let mut sets = std::collections::BTreeMap::new();
    if block.get_all("for_each").count() > 1 {
        return Err(format!("duplicate for_each on {name}"));
    }
    let Some(value) = block.get("for_each") else { return Ok(sets) };
    let each = value.as_block().ok_or_else(|| format!("invalid for_each on {name}"))?;
    for item in &each.items {
        let key = item.key.ok_or_else(|| format!("bare for_each entry on {name}"))?;
        // Display-only native find/replace metadata is intentionally unmodeled.
        if key == "variant_name" {
            continue;
        }
        if item.op != pdx::Op::Eq {
            return Err(format!("invalid duplicate stat operator {key} on {name}"));
        }
        if !(KEYS.contains(&key) || matches!(key, "reliability" | "air_superiority")) {
            return Err(format!("unsupported duplicate gameplay stat {key} on {name}"));
        }
        let operation = item.value.as_block().ok_or_else(|| format!("invalid duplicate stat {key} on {name}"))?;
        let set = match operation.items.as_slice() {
            [set] if set.key == Some("set") && set.op == pdx::Op::Eq => set,
            _ => return Err(format!("unsupported duplicate operation {key} on {name}")),
        };
        let number = set
            .value
            .as_f64()
            .filter(|v| v.is_finite() && v.abs() <= f32::MAX as f64)
            .ok_or_else(|| format!("invalid duplicate numeric set {key} on {name}"))?;
        if sets.insert(key.to_owned(), number).is_some() {
            return Err(format!("duplicate stat set {key} on {name}"));
        }
    }
    Ok(sets)
}

/// Adds every stat of `b` (a module's `add_stats`) to `stats`.
fn add_block(stats: &mut Stats, b: &Block) {
    for k in KEYS {
        if let (Some(v), Some(f)) = (b.get_f64(k), stats.field(k)) {
            *f += cast::f64_to_f32(v);
        }
    }
}

/// One equipment definition as written: only the stats it sets itself.
#[derive(Clone, Debug, Default)]
struct Def {
    year: u32,
    archetype: Option<String>,
    parent: Option<String>,
    set: Vec<(usize, f32)>,
    /// `reliability`, when the definition sets it (read apart from `Stats`).
    reliability: Option<f32>,
    default_modules: Vec<String>,
    /// The `resources` block, when the def sets one (variants usually do;
    /// zeros mean "inherit the archetype's").
    resources: [i32; aoww_types::res::N],
    one_use_only: Option<bool>,
    can_be_produced: Option<pdx::Script>,
    can_be_lend_leased: Option<pdx::Script>,
    invalid_lend_lease_condition: bool,
    lend_lease_cost: Option<f64>,
    allow_mission_type: Option<Vec<String>>,
}

#[derive(Clone, Debug, Default)]
pub struct EquipmentData {
    designs: designs::DesignDatabase,
    defs: HashMap<String, Def>,
    /// All declared duplicate selectors, including roles without physical variants.
    selector_aliases: std::collections::BTreeMap<String, (String, Vec<String>)>,
    /// Compatibility-only duplicate aliases do not create another physical
    /// unit for the ordinary source airframe. None retains a malformed flag.
    unit_alias_only: std::collections::BTreeMap<String, Option<bool>>,
    /// Module name -> its `add_stats`.
    modules: HashMap<String, Stats>,
    /// Archetype -> its numbered variants (`<archetype>_<n>`) with their
    /// years, oldest first.
    variants: HashMap<String, Vec<(u32, String)>>,
    /// Archetype -> the resources one unit costs (`sim::res` indexed).
    pub archetypes: HashMap<String, [i32; aoww_types::res::N]>,
    /// Archetype -> `lend_lease_cost`: the space one unit takes in a convoy.
    pub lend_lease: HashMap<String, f32>,
    /// Air-combat attributes of the plane models (read-only, not saved).
    pub aircraft: crate::aircraft_data::AircraftData,
}

/// Gun fitted to tank designs whose default gun slot is empty.
const DEFAULT_TANK_GUN: &str = "tank_small_cannon";

impl EquipmentData {
    /// Native country predicate, with FROM supplied by the caller as receiver.
    /// Absence means no additional equipment-specific restriction (engine interpretation).
    pub fn equipment_lend_lease_condition(&self, equipment: &str) -> Result<Option<&pdx::Script>, &'static str> {
        let mut at = Some(equipment);
        for _ in 0..64 {
            let Some(id) = at else {
                return Ok(None);
            };
            let d = self.defs.get(id).ok_or("equipment definition unavailable")?;
            if d.invalid_lend_lease_condition {
                return Err("invalid native can_be_lend_leased predicate");
            }
            if let Some(s) = &d.can_be_lend_leased {
                return Ok(Some(s));
            }
            at = d.parent.as_deref().or(d.archetype.as_deref());
        }
        Err("equipment inheritance cycle or excessive depth")
    }
    pub fn equipment_lend_lease_cost(&self, equipment: &str) -> Option<f64> {
        self.checked_equipment_lend_lease_cost(equipment).ok().flatten()
    }
    /// Distinguish a complete inheritance chain with no declaration from a
    /// malformed value or unresolved/cyclic source. Callers may only apply an
    /// explicit engine default to the former.
    pub fn checked_equipment_lend_lease_cost(&self, equipment: &str) -> Result<Option<f64>, String> {
        let mut at = Some(equipment);
        let mut seen = std::collections::BTreeSet::new();
        let mut resolved = None;
        for _ in 0..64 {
            let Some(id) = at else {
                return Ok(resolved);
            };
            if !seen.insert(id) {
                return Err("cyclic equipment cargo weight inheritance".into());
            }
            let d = self.defs.get(id).ok_or_else(|| format!("equipment cargo weight source is unavailable: {id}"))?;
            if resolved.is_none()
                && let Some(v) = d.lend_lease_cost
            {
                if !v.is_finite() || v < 0.0 {
                    return Err(format!("invalid declared cargo weight: {id}"));
                }
                resolved = Some(v);
            }
            at = d.parent.as_deref().or(d.archetype.as_deref());
        }
        Err("equipment cargo weight inheritance is too deep".into())
    }
    /// Inherited native missile flags. A usable missile must declare one-use
    /// semantics; an abstract archetype is never invented into a flying model.
    pub fn missile_one_use_only(&self, equipment: &str) -> bool {
        let mut at = Some(equipment);
        for _ in 0..64 {
            let Some(def) = at.and_then(|id| self.defs.get(id)) else {
                return false;
            };
            if let Some(value) = def.one_use_only {
                return value;
            }
            at = def.parent.as_deref().or(def.archetype.as_deref());
        }
        false
    }
    pub fn equipment_production_condition(&self, equipment: &str) -> Option<&pdx::Script> {
        let mut at = Some(equipment);
        for _ in 0..64 {
            let def = at.and_then(|id| self.defs.get(id))?;
            if let Some(condition) = &def.can_be_produced {
                return Some(condition);
            }
            at = def.parent.as_deref().or(def.archetype.as_deref());
        }
        None
    }
    pub fn missile_missions(&self, equipment: &str) -> &[String] {
        let mut at = Some(equipment);
        for _ in 0..64 {
            let Some(def) = at.and_then(|id| self.defs.get(id)) else {
                return &[];
            };
            if let Some(missions) = &def.allow_mission_type {
                return missions;
            }
            at = def.parent.as_deref().or(def.archetype.as_deref());
        }
        &[]
    }
    pub fn missile_models(&self) -> Vec<String> {
        let mut names: Vec<_> = self
            .defs
            .keys()
            .filter(|name| self.kind_of(name).is_some_and(aoww_types::EquipmentKind::is_missile) && self.missile_one_use_only(name))
            .cloned()
            .collect();
        names.sort();
        names
    }
    /// Definition's equipment family, including archetypes themselves.
    pub fn archetype_of(&self, name: &str) -> Option<&str> {
        let d = self.defs.get(name)?;
        d.archetype.as_deref().or_else(|| self.archetypes.get_key_value(name).map(|(key, _)| key.as_str()))
    }
    /// Resources one unit of `name` costs: its own `resources` block, else
    /// its archetype's (`sim::res` indexed; all zero when neither lists any).
    pub fn resources(&self, name: &str) -> Option<[i32; aoww_types::res::N]> {
        let d = self.defs.get(name)?;
        if d.resources != [0; aoww_types::res::N] {
            return Some(d.resources);
        }
        d.archetype.as_deref().and_then(|a| self.archetypes.get(a)).copied()
    }

    /// The production-line kind an equipment belongs to, via its archetype
    /// (and the name for the plane kinds, whose kinds share one archetype).
    pub fn kind_of(&self, name: &str) -> Option<aoww_types::EquipmentKind> {
        let d = self.defs.get(name)?;
        // A declared duplicate of a supported physical tank chassis remains
        // tank stock/production, including AA/flame/amphibious/modern roles.
        if d.archetype
            .as_deref()
            .and_then(|a| self.selector_aliases.get(a))
            .is_some_and(|(source, roles)| tank_chassis_archetype(source) && roles.iter().any(|r| r == "armor"))
        {
            return Some(aoww_types::EquipmentKind::Tanks);
        }
        Some(match d.archetype.as_deref()? {
            "infantry_equipment" => aoww_types::EquipmentKind::InfantryWeapons,
            "support_equipment" => aoww_types::EquipmentKind::SupportEquipment,
            "artillery_equipment" => aoww_types::EquipmentKind::Artillery,
            "light_tank_artillery_chassis"
            | "medium_tank_artillery_chassis"
            | "heavy_tank_artillery_chassis"
            | "light_tank_destroyer_chassis"
            | "medium_tank_destroyer_chassis"
            | "heavy_tank_destroyer_chassis" => aoww_types::EquipmentKind::Tanks,
            "light_tank_chassis"
            | "medium_tank_chassis"
            | "heavy_tank_chassis"
            | "modern_tank_chassis"
            | "super_heavy_tank_chassis"
            | "amphibious_tank_chassis" => aoww_types::EquipmentKind::Tanks,
            "armored_car_equipment" => aoww_types::EquipmentKind::ArmoredCar,
            "armored_support_vehicle" => aoww_types::EquipmentKind::ArmoredSupportVehicle,
            "helicopter_equipment" => aoww_types::EquipmentKind::Helicopter,
            "land_cruiser_chassis" => aoww_types::EquipmentKind::LandCruiser,
            "motorbike_equipment" => aoww_types::EquipmentKind::Motorbike,
            "self_propelled_super_heavy_artillery_equipment" => aoww_types::EquipmentKind::SelfPropelledSuperHeavyArtillery,
            "super_heavy_artillery_equipment" => aoww_types::EquipmentKind::SuperHeavyArtillery,
            "railway_gun_equipment" | "super_heavy_railway_gun_equipment" => aoww_types::EquipmentKind::RailwayGun,
            "motorized_equipment" => aoww_types::EquipmentKind::Motorized,
            "mechanized_equipment" | "amphibious_mechanized_equipment" => aoww_types::EquipmentKind::Mechanized,
            "anti_tank_equipment" => aoww_types::EquipmentKind::AntiTank,
            "anti_air_equipment" => aoww_types::EquipmentKind::AntiAir,
            "rocket_artillery_equipment" | "motorized_rocket_equipment" => aoww_types::EquipmentKind::RocketArtillery,
            "train_equipment" => aoww_types::EquipmentKind::Train,
            "guided_missile_equipment" => aoww_types::EquipmentKind::GuidedMissile,
            "ballistic_missile_equipment" => aoww_types::EquipmentKind::BallisticMissile,
            "nuclear_missile_equipment" => aoww_types::EquipmentKind::NuclearMissile,
            "sam_missile_equipment" => aoww_types::EquipmentKind::SamMissile,
            "large_plane_airframe" => aoww_types::EquipmentKind::Bomber,
            "transport_plane_equipment" => aoww_types::EquipmentKind::Transport,
            "medium_plane_scout_plane_airframe" | "scout_plane_equipment" => aoww_types::EquipmentKind::Scout,
            "small_plane_airframe" if name.contains("cas") => aoww_types::EquipmentKind::Cas,
            "small_plane_airframe" => aoww_types::EquipmentKind::Fighter,
            // Native duplicate airframes carry their role in the declared type.
            _ => {
                return self.equipment_types(name).iter().find_map(|kind| match kind.as_str() {
                    "scout_plane" => Some(aoww_types::EquipmentKind::Scout),
                    "fighter" | "interceptor" | "heavy_fighter" => Some(aoww_types::EquipmentKind::Fighter),
                    "cas" | "tactical_bomber" | "naval_bomber" => Some(aoww_types::EquipmentKind::Cas),
                    "strategic_bomber" | "strat_bomber" => Some(aoww_types::EquipmentKind::Bomber),
                    "air_transport" => Some(aoww_types::EquipmentKind::Transport),
                    _ => None,
                });
            }
        })
    }

    /// Exact model/archetype or a real inherited native equipment type.
    /// Unknown selectors must not become an unrestricted generic bonus.
    pub fn equipment_selector_known(&self, selector: &str) -> bool {
        self.selector_aliases.contains_key(selector)
            || self.defs.contains_key(selector)
            || self.defs.keys().any(|name| self.equipment_types(name).contains(selector))
    }
    pub fn equipment_selector_matches(&self, selector: &str, equipment: &str, categories: &[String]) -> bool {
        if let Some((source, types)) = self.selector_aliases.get(selector) {
            let base = self.archetype_of(equipment);
            return (equipment == source || base == Some(source.as_str()) || base == Some(selector))
                && !types.is_empty()
                && types.iter().all(|role| categories.contains(role));
        }
        selector == equipment
            || self.archetype_of(equipment) == Some(selector)
            || self.equipment_types(equipment).contains(selector)
            || categories.iter().any(|category| category == selector)
    }
    pub fn equipment_unit_selector_matches(&self, selector: &str, equipment: &str, categories: &[String]) -> bool {
        if selector == equipment || self.archetype_of(equipment) == Some(selector) {
            return true;
        }
        if matches!(self.unit_alias_only.get(selector), Some(None | Some(true))) {
            return false;
        }
        self.equipment_selector_matches(selector, equipment, categories)
    }

    /// The `year` of equipment `name`, when the game defines it.
    pub fn year_of(&self, name: &str) -> Option<u32> {
        self.defs.get(name).map(|d| d.year)
    }

    /// The year of the newest numbered variant of `archetype` among those `enabled`.
    pub fn newest_enabled_year(&self, archetype: &str, enabled: &std::collections::HashSet<&str>) -> Option<u32> {
        self.variants(archetype).filter(|(n, _)| enabled.contains(n.as_str())).map(|(_, d)| d.year).max()
    }

    /// Resolved stats of equipment `name` (inheritance and tank modules applied).
    pub fn stats(&self, name: &str) -> Stats {
        // Collect the chain, most specific first: name, parents, archetype.
        let mut chain: Vec<&Def> = Vec::new();
        let mut cur = self.defs.get(name);
        while let Some(d) = cur {
            if chain.len() > 16 {
                break;
            }
            chain.push(d);
            cur = d.parent.as_deref().and_then(|p| self.defs.get(p));
        }
        if let Some(a) = chain.first().and_then(|d| d.archetype.as_deref()).and_then(|a| self.defs.get(a)) {
            chain.push(a);
        }
        let mut s = Stats::default();
        let mut done = [false; KEYS.len()];
        for d in &chain {
            for &(i, v) in &d.set {
                if let Some(seen) = done.get_mut(i)
                    && !*seen
                {
                    *seen = true;
                    if let Some(slot) = KEYS.get(i).and_then(|&key| s.field(key)) {
                        *slot = v;
                    }
                }
            }
        }
        let modules = chain.iter().find(|d| !d.default_modules.is_empty()).map(|d| &d.default_modules);
        if let Some(mods) = modules {
            let mut has_gun = false;
            for m in mods {
                if let Some(ms) = self.modules.get(m) {
                    s.soft_attack += ms.soft_attack;
                    s.air_attack += ms.air_attack;
                    s.hard_attack += ms.hard_attack;
                    s.defense += ms.defense;
                    s.breakthrough += ms.breakthrough;
                    s.ap_attack += ms.ap_attack;
                    s.armor += ms.armor;
                    has_gun |= ms.soft_attack > 0.0 || ms.hard_attack > 0.0;
                }
            }
            if !has_gun && let Some(g) = self.modules.get(DEFAULT_TANK_GUN) {
                s.soft_attack += g.soft_attack;
                s.hard_attack += g.hard_attack;
                s.ap_attack += g.ap_attack;
                s.breakthrough += g.breakthrough;
            }
        }
        s
    }

    /// The newest numbered variant of `archetype` (`<archetype>_<n>`)
    /// available in `year` (its stats), or the archetype itself when it has
    /// none yet. Other designs on the same archetype (special variants in
    /// other files) are not the standard line and are skipped.
    pub fn best(&self, archetype: &str, year: u32) -> Stats {
        self.newest(archetype, |_, d| d.year <= year)
    }

    /// The newest numbered variant of `archetype` among those `enabled`
    /// (unlocked by technology), else its oldest variant: every country has
    /// the first generation of basic equipment.
    pub fn best_enabled(&self, archetype: &str, enabled: &std::collections::HashSet<&str>) -> Stats {
        self.stats(self.best_enabled_model(archetype, enabled))
    }

    /// The representative's real data key, without assigning identities to old stock.
    pub fn best_enabled_model<'a>(&'a self, archetype: &'a str, enabled: &std::collections::HashSet<&str>) -> &'a str {
        if self.variants(archetype).any(|(n, _)| enabled.contains(n.as_str())) {
            self.variants(archetype)
                .filter(|(n, _)| enabled.contains(n.as_str()))
                .max_by(|a, b| (a.1.year, a.0).cmp(&(b.1.year, b.0)))
                .map_or(archetype, |(n, _)| n.as_str())
        } else {
            let oldest = self.variants(archetype).min_by(|a, b| (a.1.year, a.0).cmp(&(b.1.year, b.0)));
            oldest.map_or(archetype, |(n, _)| n.as_str())
        }
    }

    /// `reliability` of equipment `name`: its own, else its parents', else its
    /// archetype's; 0 when no definition on the chain sets one.
    pub fn reliability_of(&self, name: &str) -> f32 {
        let mut cur = self.defs.get(name);
        let mut archetype = None;
        for _ in 0..16 {
            let Some(d) = cur else { break };
            if let Some(r) = d.reliability {
                return r;
            }
            archetype = archetype.or(d.archetype.as_deref());
            cur = match d.parent.as_deref() {
                Some(p) => self.defs.get(p),
                None => archetype.take().and_then(|a| self.defs.get(a)),
            };
        }
        0.0
    }

    /// Reliability of the model `best_enabled(archetype, enabled)` picks.
    pub fn best_enabled_reliability(&self, archetype: &str, enabled: &std::collections::HashSet<&str>) -> f32 {
        let pick = if self.variants(archetype).any(|(n, _)| enabled.contains(n.as_str())) {
            self.variants(archetype).filter(|(n, _)| enabled.contains(n.as_str())).max_by(|a, b| (a.1.year, a.0).cmp(&(b.1.year, b.0)))
        } else {
            self.variants(archetype).min_by(|a, b| (a.1.year, a.0).cmp(&(b.1.year, b.0)))
        };
        self.reliability_of(pick.map_or(archetype, |(n, _)| n.as_str()))
    }

    fn variants<'s>(&'s self, archetype: &str) -> impl Iterator<Item = (&'s String, &'s Def)> + 's {
        self.variants.get(archetype).into_iter().flatten().filter_map(|(_, n)| self.defs.get_key_value(n))
    }

    fn newest(&self, archetype: &str, allowed: impl Fn(&str, &Def) -> bool) -> Stats {
        let best = self.variants(archetype).filter(|(n, d)| allowed(n, d)).max_by(|a, b| (a.1.year, a.0).cmp(&(b.1.year, b.0)));
        self.stats(best.map_or(archetype, |(n, _)| n.as_str()))
    }

    pub fn is_empty(&self) -> bool {
        self.defs.is_empty()
    }
}

pub fn load(dir: &Path) -> Result<EquipmentData, String> {
    let mut data = EquipmentData::default();
    let mut duplicates = std::collections::BTreeMap::new();
    let Ok(rd) = std::fs::read_dir(dir) else { return Ok(data) };
    let mut files: Vec<_> = rd.flatten().map(|entry| entry.path()).collect();
    files.sort();
    for p in files {
        if p.extension().and_then(|s| s.to_str()) != Some("txt") {
            continue;
        }
        let Ok(src) = pdx::read_text(&p) else { continue };
        let (root, _) = pdx::parse(&src);
        if let Some(block) = root.get_block("duplicate_archetypes") {
            for item in &block.items {
                let name = item.key.ok_or_else(|| "duplicate archetype requires a name".to_owned())?;
                let declaration = item.value.as_block().ok_or_else(|| format!("invalid duplicate declaration {name}"))?;
                let source = declaration
                    .get_str("archetype")
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| format!("duplicate {name} requires an archetype"))?;
                if declaration.get_all("archetype").count() != 1 {
                    return Err(format!("repeated duplicate source on {name}"));
                }
                {
                    let types = designs::type_set(declaration, "type");
                    if let Some(list) = declaration.get("type").and_then(|v| v.as_block())
                        && !list.items.iter().all(|i| i.key.is_none() && i.op == pdx::Op::None && i.value.as_str().is_some())
                    {
                        return Err(format!("invalid duplicate type list on {name}"));
                    }
                    if declaration.get_all("type").count() != 1 || !types.as_ref().is_some_and(|t| !t.is_empty()) {
                        return Err(format!("duplicate {name} requires explicit types"));
                    }
                    data.selector_aliases.insert(
                        name.to_owned(),
                        (source.to_owned(), types.as_ref().map(|types| types.iter().cloned().collect()).unwrap_or_default()),
                    );
                    data.unit_alias_only.insert(
                        name.to_owned(),
                        match declaration.get_all("only_duplicate_archetype").count() {
                            0 => Some(false),
                            1 => match declaration.get_str("only_duplicate_archetype") {
                                Some("yes") => Some(true),
                                Some("no") => Some(false),
                                _ => None,
                            },
                            _ => None,
                        },
                    );
                    let aircraft = types.as_ref().is_some_and(|types| {
                        types.iter().any(|t| {
                            matches!(
                                t.as_str(),
                                "fighter"
                                    | "interceptor"
                                    | "cas"
                                    | "naval_bomber"
                                    | "heavy_fighter"
                                    | "scout_plane"
                                    | "tactical_bomber"
                                    | "strategic_bomber"
                                    | "maritime_patrol_plane"
                                    | "suicide"
                            )
                        })
                    });
                    let armor = types.as_ref().is_some_and(|types| types.contains("armor"));
                    if armor && !tank_chassis_archetype(source) {
                        return Err(format!("unsupported armor duplicate source {source} for {name}"));
                    }
                    if armor || name.ends_with("_artillery_chassis") || name.ends_with("_destroyer_chassis") || aircraft {
                        let sets = duplicate_model_sets(name, declaration)?;
                        if duplicates.insert(name.to_owned(), (source.to_owned(), types, sets)).is_some() {
                            return Err(format!("duplicate archetype declaration {name}"));
                        }
                    }
                }
            }
        }
        if let Some(eqs) = root.get_block("equipments") {
            for item in &eqs.items {
                let (Some(name), Some(b)) = (item.key, item.value.as_block()) else { continue };
                let one_use_only = b
                    .get_str("one_use_only")
                    .map(|v| match v {
                        "yes" => Ok(true),
                        "no" => Ok(false),
                        _ => Err(format!("invalid one_use_only on {name}")),
                    })
                    .transpose()?;
                let mut d = Def {
                    year: cast::wrap_i64_to_u32(b.get_i64("year").unwrap_or(0)),
                    archetype: b.get_str("archetype").map(str::to_owned),
                    parent: b.get_str("parent").map(str::to_owned),
                    reliability: b.get_f64("reliability").map(cast::f64_to_f32).filter(|v| v.is_finite()),
                    one_use_only,
                    can_be_produced: b.get_block("can_be_produced").map(|v| pdx::Script::from_block(v, &Default::default())),
                    can_be_lend_leased: b.get_block("can_be_lend_leased").map(|v| pdx::Script::from_block(v, &Default::default())),
                    invalid_lend_lease_condition: b.get("can_be_lend_leased").is_some() && b.get_block("can_be_lend_leased").is_none(),
                    lend_lease_cost: b.get("lend_lease_cost").map(|_| b.get_f64("lend_lease_cost").unwrap_or(f64::NAN)),
                    allow_mission_type: b
                        .get_block("allow_mission_type")
                        .map(|v| v.values().filter_map(|v| v.as_str()).map(str::to_owned).collect()),
                    ..Default::default()
                };
                data.designs.insert_equipment(name, b)?;
                for (i, k) in KEYS.iter().enumerate() {
                    if let Some(v) = b.get_f64(k) {
                        d.set.push((i, cast::f64_to_f32(v)));
                    }
                }
                // Railway guns state their attack as `railway_gun_attack`: it is their soft attack (engine rule).
                if let Some(v) = b.get_f64("railway_gun_attack").filter(|_| b.get_f64("soft_attack").is_none()) {
                    d.set.push((0, cast::f64_to_f32(v)));
                }
                if let Some(m) = b.get_block("default_modules") {
                    d.default_modules =
                        m.items.iter().filter_map(|i| i.value.as_str()).filter(|&s| s != "empty").map(str::to_owned).collect();
                }
                if b.get_str("is_archetype").is_some()
                    && let Some(v) = b.get_f64("lend_lease_cost")
                {
                    data.lend_lease.insert(name.to_owned(), cast::f64_to_f32(v));
                }
                if b.get_str("is_archetype").is_some()
                    && let Some(r) = b.get_block("resources")
                {
                    let mut cost = [0; aoww_types::res::N];
                    for (slot, name) in cost.iter_mut().zip(aoww_types::res::NAMES.iter()) {
                        *slot = cast::wrap_i64_to_i32(r.get_i64(name).unwrap_or(0));
                    }
                    data.archetypes.insert(name.to_owned(), cost);
                }
                let mut resources = [0; aoww_types::res::N];
                if let Some(r) = b.get_block("resources") {
                    for (slot, name) in resources.iter_mut().zip(aoww_types::res::NAMES.iter()) {
                        *slot = cast::wrap_i64_to_i32(r.get_i64(name).unwrap_or(0));
                    }
                }
                data.defs.insert(name.to_owned(), Def { resources, ..d });
            }
        }
    }
    // Resolve after all files, independently of directory enumeration order.
    for (name, (source, types, sets)) in duplicates {
        let mut archetype = data.defs.get(&source).cloned().ok_or_else(|| format!("unknown duplicate source {source} for {name}"))?;
        archetype.archetype = None;
        archetype.parent = None;
        data.defs.entry(name.clone()).or_insert(archetype);
        if let Some(&resources) = data.archetypes.get(&source) {
            data.archetypes.entry(name.clone()).or_insert(resources);
        }
        data.designs.duplicate(&name, &source, None, None, types);
        // Numbered physical variants are needed by representative aircraft fuel
        // and payload queries as well as by the land designer.
        let mut variants: Vec<_> = data
            .defs
            .iter()
            .filter(|(n, d)| {
                d.archetype.as_deref() == Some(source.as_str())
                    && n.strip_prefix(&source)
                        .is_some_and(|suffix| suffix.starts_with('_') && suffix[1..].bytes().all(|b| b.is_ascii_digit()))
            })
            .map(|(n, d)| (n.clone(), d.clone()))
            .collect();
        variants.sort_by(|a, b| a.0.cmp(&b.0));
        for (original, mut def) in variants {
            let derived = format!("{name}{}", &original[source.len()..]);
            def.archetype = Some(name.clone());
            def.parent = def.parent.map(|p| if p.starts_with(&source) { format!("{name}{}", &p[source.len()..]) } else { p });
            if !data.defs.contains_key(&derived) {
                // Match the native exception: archetypes keep source stats;
                // only the generated numbered physical models get these sets.
                for (key, &value) in &sets {
                    if let Some(index) = KEYS.iter().position(|k| *k == key) {
                        def.set.retain(|(i, _)| *i != index);
                        def.set.push((index, cast::f64_to_f32(value)));
                    } else if key == "reliability" {
                        def.reliability = Some(cast::f64_to_f32(value));
                    }
                }
                data.designs.duplicate(&derived, &original, Some(&name), def.parent.clone(), None);
                data.designs.set_duplicate_stats(&derived, &sets);
            }
            data.defs.entry(derived).or_insert(def);
        }
    }
    load_modules(&dir.join("modules"), &mut data);
    designs::load_upgrades(&dir.join("upgrades"), &mut data.designs);
    #[expect(clippy::iter_over_hash_type, reason = "each variant list is sorted right after")]
    for (name, d) in &data.defs {
        let Some(a) = d.archetype.as_deref() else { continue };
        let numbered =
            name.strip_prefix(a).and_then(|r| r.strip_prefix('_')).is_some_and(|r| !r.is_empty() && r.bytes().all(|b| b.is_ascii_digit()));
        if numbered {
            data.variants.entry(a.to_owned()).or_default().push((d.year, name.clone()));
        }
    }
    #[expect(clippy::iter_over_hash_type, reason = "sorts each list in place")]
    for v in data.variants.values_mut() {
        v.sort();
    }
    data.aircraft = crate::aircraft_data::AircraftData::load(dir);
    Ok(data)
}

fn load_modules(dir: &Path, data: &mut EquipmentData) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for entry in rd.flatten() {
        let Ok(src) = pdx::read_text(&entry.path()) else { continue };
        let (root, _) = pdx::parse(&src);
        for mods in root.items.iter().filter(|item| item.key == Some("equipment_modules")).filter_map(|item| item.value.as_block()) {
            for item in &mods.items {
                let (Some(name), Some(b)) = (item.key, item.value.as_block()) else { continue };
                let mut s = Stats::default();
                data.designs.insert_module(name, b);
                if let Some(add) = b.get_block("add_stats") {
                    add_block(&mut s, add);
                }
                data.modules.insert(name.to_owned(), s);
            }
        }
    }
}

#[cfg(test)]
#[path = "equipment_unit_tests.rs"]
mod tests;
