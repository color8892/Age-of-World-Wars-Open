//! Named design composition, independent of the legacy aggregate stat path.
use super::*;
use aoww_types::cast;
use std::collections::{BTreeMap, BTreeSet};

/// Native equipment-level admission data, separate from whether this engine
/// has a verified industrial cost and a physical inventory adapter for a family.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConversionRules {
    /// Missing is unknown, not an implicit `no` (modular tank chassis omit it).
    pub convertable: Option<bool>,
    /// Exact source equipment IDs declared on the destination; an explicit
    /// empty list permits none. This is not a shared-archetype permission.
    pub sources: Option<BTreeSet<String>>,
}

#[derive(Clone, Debug, Default)]
struct Base {
    /// Original numbered chassis behind a role-derived duplicate (SPG/TD/AA).
    physical_source: Option<String>,
    parent: Option<String>,
    archetype: Option<String>,
    is_archetype: bool,
    types: Option<BTreeSet<String>>,
    stats: BTreeMap<String, f64>,
    resources: Option<[i32; aoww_types::res::N]>,
    defaults: Option<BTreeMap<String, String>>,
    slots: Option<BTreeMap<String, Vec<String>>>,
    required: Option<Vec<String>>,
    upgrades: Option<Vec<String>>,
    conversion: ConversionRules,
}

#[derive(Clone, Debug, Default)]
struct Component {
    parent: Option<String>,
    category: String,
    xp_cost: Option<i32>,
    conversions: Option<Vec<(Option<String>, Option<String>, f64)>>,
    dismantle_cost_ic: Option<f64>,
    allowed_categories: BTreeMap<String, BTreeSet<String>>,
    allowed_equipment_types: Option<BTreeSet<String>>,
    forbid_types: Option<BTreeSet<String>>,
    forbid_exact_types: Option<BTreeSet<String>>,
    forbid_categories: BTreeMap<String, BTreeSet<String>>,
    add: BTreeMap<String, f64>,
    multiply: BTreeMap<String, f64>,
    resources: [i32; aoww_types::res::N],
    max_level: u32,
    thresholds: BTreeMap<u32, [i32; aoww_types::res::N]>,
    linear_xp: Option<i32>,
    level_requirements: BTreeMap<u32, crate::pdx::Script>,
}

#[derive(Clone, Debug, Default)]
pub(super) struct DesignDatabase {
    bases: BTreeMap<String, Base>,
    modules: BTreeMap<String, Component>,
    upgrades: BTreeMap<String, Component>,
}

fn numbers(block: &Block) -> BTreeMap<String, f64> {
    block.items.iter().filter_map(|i| Some((i.key?.to_owned(), i.value.as_f64()?))).collect()
}
fn resources(block: &Block) -> [i32; aoww_types::res::N] {
    let mut out = [0; aoww_types::res::N];
    for (slot, name) in out.iter_mut().zip(aoww_types::res::NAMES.iter()) {
        *slot = cast::to_i32(block.get_i64(name).unwrap_or(0).clamp(0, i32::MAX as i64));
    }
    out
}
pub(super) fn type_set(block: &Block, key: &str) -> Option<BTreeSet<String>> {
    if let Some(value) = block.get_str(key) {
        return Some(BTreeSet::from([value.to_owned()]));
    }
    block.get_block(key).map(|b| b.values().filter_map(|v| v.as_str().map(str::to_owned)).collect())
}
fn category_map(block: &Block, key: &str) -> BTreeMap<String, BTreeSet<String>> {
    block
        .get_block(key)
        .map(|b| {
            b.items
                .iter()
                .filter_map(|i| {
                    let key = i.key?;
                    Some((key.to_owned(), type_set(b, key)?))
                })
                .collect()
        })
        .unwrap_or_default()
}
fn component(block: &Block, upgrade: bool) -> Component {
    let mut value = Component {
        parent: block.get_str("parent").map(str::to_owned),
        category: block.get_str("category").unwrap_or("").to_owned(),
        xp_cost: block
            .get_f64("xp_cost")
            .filter(|v| v.is_finite() && *v >= 0.0)
            .map(|v| cast::f64_to_i32((v * 100.0).round().min(i32::MAX as f64))),
        conversions: block.items.iter().any(|i| i.key == Some("can_convert_from")).then(|| {
            block
                .get_all("can_convert_from")
                .map(|v| {
                    v.as_block()
                        .map(|b| {
                            (
                                b.get_str("module").map(str::to_owned),
                                b.get_str("module_category").map(str::to_owned),
                                b.get_f64("convert_cost_ic").unwrap_or(f64::NAN),
                            )
                        })
                        .unwrap_or((None, None, f64::NAN))
                })
                .collect()
        }),
        dismantle_cost_ic: block.get("dismantle_cost_ic").map(|v| v.as_f64().unwrap_or(f64::NAN)),
        allowed_categories: category_map(block, "allowed_module_categories"),
        allowed_equipment_types: type_set(block, "allow_equipment_type"),
        forbid_types: type_set(block, "forbid_equipment_type"),
        forbid_exact_types: type_set(block, "forbid_equipment_type_exact_match"),
        forbid_categories: category_map(block, "forbid_equipment_type_exact_match_for_category"),
        add: block.get_block("add_stats").map(numbers).unwrap_or_default(),
        multiply: block.get_block("multiply_stats").map(numbers).unwrap_or_default(),
        resources: block.get_block("build_cost_resources").map(resources).unwrap_or_default(),
        max_level: cast::to_u32(block.get_i64("max_level").unwrap_or(5).clamp(0, 1000)),
        ..Default::default()
    };
    if upgrade {
        if block.get_str("cost") == Some("land") {
            value.linear_xp = block
                .get_block("linear_cost")
                .and_then(|b| b.get_f64("cost_by_level"))
                .filter(|v| v.is_finite() && *v >= 0.0)
                .map(|v| cast::f64_to_i32((v * 100.0).round().min(i32::MAX as f64)));
        }
        if let Some(requirements) = block.get_block("level_requirements") {
            for item in &requirements.items {
                if let (Some(level), Some(condition)) = (item.key.and_then(|k| k.parse::<u32>().ok()), item.value.as_block()) {
                    value.level_requirements.insert(level, crate::pdx::Script::from_block(condition, &Default::default()));
                }
            }
        }
        value.multiply.extend(numbers(block).into_iter().filter(|(k, _)| !matches!(k.as_str(), "max_level" | "xp_cost")));
        if let Some(thresholds) = block.get_block("resource_cost_thresholds") {
            for item in &thresholds.items {
                if let (Some(level), Some(cost)) = (item.key.and_then(|k| k.parse::<u32>().ok()), item.value.as_block()) {
                    value.thresholds.insert(level, resources(cost));
                }
            }
        }
    }
    value
}

impl DesignDatabase {
    pub(super) fn set_duplicate_stats(&mut self, name: &str, values: &BTreeMap<String, f64>) {
        let Some(base) = self.bases.get_mut(name) else {
            return;
        };
        base.stats.extend(values.iter().map(|(key, &value)| (key.clone(), value)));
    }
    /// Duplicate a chassis archetype or one numbered chassis definition.
    /// Display aliases and derived GUI names are not gameplay data here.
    pub(super) fn duplicate(
        &mut self,
        name: &str,
        source: &str,
        archetype: Option<&str>,
        parent: Option<String>,
        types: Option<BTreeSet<String>>,
    ) {
        let Some(mut base) = self.bases.get(source).cloned() else {
            return;
        };
        base.archetype = archetype.map(str::to_owned);
        base.parent = parent;
        base.is_archetype = archetype.is_none();
        base.types = types;
        base.physical_source = Some(source.to_owned());
        self.bases.entry(name.to_owned()).or_insert(base);
    }
    pub(super) fn insert_equipment(&mut self, name: &str, block: &Block) -> Result<(), String> {
        let convertable = block
            .get("is_convertable")
            .map(|value| match value.as_str() {
                Some("yes") => Ok(true),
                Some("no") => Ok(false),
                _ => Err(format!("invalid is_convertable on {name}: expected yes or no")),
            })
            .transpose()?;
        let sources = block
            .get("can_convert_from")
            .map(|value| {
                let list = value.as_block().ok_or_else(|| format!("invalid equipment can_convert_from on {name}: expected a list"))?;
                list.items
                    .iter()
                    .map(|item| {
                        if item.key.is_some() || item.op != pdx::Op::None {
                            return Err(format!("invalid equipment can_convert_from on {name}: expected bare equipment IDs"));
                        }
                        item.value
                            .as_str()
                            .filter(|id| !id.is_empty())
                            .ok_or_else(|| format!("invalid equipment can_convert_from on {name}: expected equipment ID"))
                            .map(str::to_owned)
                    })
                    .collect::<Result<BTreeSet<_>, _>>()
            })
            .transpose()?;
        for key in ["is_convertable", "can_convert_from"] {
            if block.get_all(key).count() > 1 {
                return Err(format!("duplicate equipment {key} on {name}"));
            }
        }
        let defaults = block
            .get_block("default_modules")
            .map(|m| m.items.iter().filter_map(|i| Some((i.key?.to_owned(), i.value.as_str()?.to_owned()))).collect());
        let slots = block.get_block("module_slots").map(|slots| {
            slots
                .items
                .iter()
                .filter_map(|i| {
                    let slot = i.value.as_block()?;
                    let categories = slot
                        .get_block("allowed_module_categories")
                        .map(|b| b.values().filter_map(|v| v.as_str().map(str::to_owned)).collect())
                        .unwrap_or_default();
                    Some((i.key?.to_owned(), categories))
                })
                .collect()
        });
        let stats = numbers(block)
            .into_iter()
            .filter(|(k, _)| !matches!(k.as_str(), "year" | "priority" | "visual_level" | "interface_overview_category_index" | "xp_cost"))
            .collect();
        self.bases.insert(
            name.to_owned(),
            Base {
                physical_source: None,
                parent: block.get_str("parent").map(str::to_owned),
                archetype: block.get_str("archetype").map(str::to_owned),
                is_archetype: block.get_str("is_archetype") == Some("yes"),
                types: type_set(block, "type"),
                stats,
                defaults,
                slots,
                required: block.get_block("module_slots").map(|slots| {
                    slots
                        .items
                        .iter()
                        .filter(|i| i.value.as_block().is_some_and(|b| b.get_str("required") == Some("yes")))
                        .map(|i| i.key.unwrap_or("").to_owned())
                        .collect()
                }),
                resources: block.get_block("resources").map(resources),
                upgrades: block.get_block("upgrades").map(|b| b.values().filter_map(|v| v.as_str().map(str::to_owned)).collect()),
                conversion: ConversionRules { convertable, sources },
            },
        );
        Ok(())
    }
    pub(super) fn insert_module(&mut self, name: &str, block: &Block) {
        self.modules.insert(name.to_owned(), component(block, false));
    }
    fn chain(&self, name: &str) -> Result<Vec<&Base>, String> {
        let mut chain = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        let first = self.bases.get(name).ok_or("unknown equipment type")?;
        let mut current = Some(name);
        while let Some(name) = current {
            if !seen.insert(name) || chain.len() >= 32 {
                return Err("equipment inheritance cycle".into());
            }
            let base = self.bases.get(name).ok_or("unknown equipment parent")?;
            chain.push(base);
            current = base.parent.as_deref();
        }
        if let Some(archetype) = first.archetype.as_deref()
            && seen.insert(archetype)
        {
            chain.push(self.bases.get(archetype).ok_or("unknown archetype")?);
        }
        Ok(chain)
    }
    fn module(&self, name: &str) -> Result<Component, String> {
        let mut result = Component::default();
        let mut current = Some(name);
        let mut seen = std::collections::BTreeSet::new();
        while let Some(name) = current {
            if !seen.insert(name) || seen.len() > 32 {
                return Err("module inheritance cycle".into());
            }
            let value = self.modules.get(name).ok_or("unknown module")?;
            if result.category.is_empty() {
                result.category = value.category.clone();
            }
            if result.xp_cost.is_none() {
                result.xp_cost = value.xp_cost;
            }
            if result.conversions.is_none() {
                result.conversions = value.conversions.clone();
            }
            if result.dismantle_cost_ic.is_none() {
                result.dismantle_cost_ic = value.dismantle_cost_ic;
            }
            if result.allowed_equipment_types.is_none() {
                result.allowed_equipment_types = value.allowed_equipment_types.clone();
            }
            if result.forbid_types.is_none() {
                result.forbid_types = value.forbid_types.clone();
            }
            if result.forbid_exact_types.is_none() {
                result.forbid_exact_types = value.forbid_exact_types.clone();
            }
            for (k, v) in &value.allowed_categories {
                result.allowed_categories.entry(k.clone()).or_insert_with(|| v.clone());
            }
            for (k, v) in &value.forbid_categories {
                result.forbid_categories.entry(k.clone()).or_insert_with(|| v.clone());
            }
            for (k, v) in &value.add {
                result.add.entry(k.clone()).or_insert(*v);
            }
            for (k, v) in &value.multiply {
                result.multiply.entry(k.clone()).or_insert(*v);
            }
            for (r, &v) in result.resources.iter_mut().zip(&value.resources) {
                if *r == 0 {
                    *r = v;
                }
            }
            current = value.parent.as_deref();
        }
        Ok(result)
    }
}

impl EquipmentData {
    /// Parent overrides archetype, and a role-derived duplicate inherits the
    /// original numbered model's data. Unknown references/cycles are errors.
    pub fn equipment_conversion_rules(&self, equipment: &str) -> Result<ConversionRules, String> {
        let chain = self.designs.chain(equipment)?;
        Ok(ConversionRules {
            convertable: chain.iter().find_map(|b| b.conversion.convertable),
            sources: chain.iter().find_map(|b| b.conversion.sources.clone()),
        })
    }
    /// Conversion uses the same numbered physical chassis, including native
    /// role-derived duplicates. A shared archetype does not permit a newer chassis.
    pub fn land_conversion_profile(
        &self,
        old: &DesignPlan,
        new: &DesignPlan,
        base_factor: f64,
        resource_min: f64,
    ) -> Result<(i64, [f64; aoww_types::res::N]), String> {
        if !self.equipment_types(&new.equipment).contains("armor") {
            return Err("conversion requires complete land chassis designs".into());
        }
        self.chassis_conversion_profile(old, new, base_factor, resource_min)
    }

    /// Aircraft use the same explicit module replacement/dismantling contract.
    /// World additionally validates the real aircraft model adapter and roles.
    pub fn aircraft_conversion_profile(
        &self,
        old: &DesignPlan,
        new: &DesignPlan,
        base_factor: f64,
        resource_min: f64,
    ) -> Result<(i64, [f64; aoww_types::res::N]), String> {
        if !old.stats.contains_key("air_defence") || !new.stats.contains_key("air_defence") {
            return Err("conversion requires complete aircraft designs".into());
        }
        self.chassis_conversion_profile(old, new, base_factor, resource_min)
    }

    fn chassis_conversion_profile(
        &self,
        old: &DesignPlan,
        new: &DesignPlan,
        base_factor: f64,
        resource_min: f64,
    ) -> Result<(i64, [f64; aoww_types::res::N]), String> {
        if !base_factor.is_finite() || base_factor < 0.0 || !resource_min.is_finite() || !(0.0..=1.0).contains(&resource_min) {
            return Err("invalid conversion defines".into());
        }
        let source_rules = self.equipment_conversion_rules(&old.equipment)?;
        let target_rules = self.equipment_conversion_rules(&new.equipment)?;
        if source_rules.convertable == Some(false) || target_rules.convertable == Some(false) {
            return Err("native equipment forbids conversion".into());
        }
        if target_rules.sources.as_ref().is_some_and(|sources| !sources.contains(&old.equipment)) {
            return Err("source is absent from native equipment can_convert_from".into());
        }
        let physical = |name: &str| -> Result<String, String> {
            let mut name = name.to_owned();
            let mut seen = BTreeSet::new();
            loop {
                if !seen.insert(name.clone()) || seen.len() > 32 {
                    return Err("conversion chassis cycle".into());
                }
                let base = self.designs.bases.get(&name).ok_or("unknown conversion chassis")?;
                let Some(source) = &base.physical_source else { return Ok(name) };
                name = source.clone();
            }
        };
        if physical(&old.equipment)? != physical(&new.equipment)? {
            return Err("conversion requires the same numbered physical chassis".into());
        }
        if !old.complete || !new.complete {
            return Err("conversion requires complete chassis designs".into());
        }
        // Engine rule (docs/equipment.md#conversion-upgrade-cost): each level an
        // upgrade gains adds its per-level `add_stats` build_cost_ic; levels it
        // loses are free. A stored zero is the same level as an omitted entry.
        let mut upgrade_cost = 0.0;
        let mut upgrades_changed = false;
        let names: BTreeSet<&String> = old.upgrades.keys().chain(new.upgrades.keys()).collect();
        for name in names {
            let before = old.upgrades.get(name).copied().unwrap_or(0);
            let after = new.upgrades.get(name).copied().unwrap_or(0);
            if after == before {
                continue;
            }
            upgrades_changed = true;
            if after < before {
                continue;
            }
            let upgrade = self.designs.upgrades.get(name).ok_or("unknown conversion upgrade")?;
            let per_level = upgrade.add.get("build_cost_ic").copied().unwrap_or(0.0);
            if !per_level.is_finite() {
                return Err("invalid upgrade conversion cost".into());
            }
            upgrade_cost += (after - before) as f64 * per_level.max(0.0);
        }
        let chain = self.designs.chain(&new.equipment)?;
        let chassis_cost = chain.iter().find_map(|b| b.stats.get("build_cost_ic")).copied().ok_or("missing chassis cost")?;
        // The wiki: (base chassis cost ? (0.9 ??tech) + new module cost) ? production modifiers +
        // dismantle costs. The modifiers are the new design's modules' `multiply_stats`
        // `build_cost_ic`; conversion technologies act on the saving (`World::conversion_speed`).
        let mut cost = chassis_cost * base_factor + upgrade_cost;
        let mut dismantled = 0.0;
        let mut multiplier = 1.0;
        for name in new.modules.values().filter(|m| m.as_str() != "empty") {
            multiplier *= 1.0 + self.designs.module(name)?.multiply.get("build_cost_ic").copied().unwrap_or(0.0);
        }
        let mut changed = old.equipment != new.equipment || upgrades_changed;
        let slots: BTreeSet<_> = old.modules.keys().chain(new.modules.keys()).collect();
        for slot in slots {
            let before = old.modules.get(slot).filter(|m| m.as_str() != "empty");
            let after = new.modules.get(slot).filter(|m| m.as_str() != "empty");
            if before == after {
                continue;
            }
            changed = true;
            let previous = before.map(|m| self.designs.module(m)).transpose()?;
            let dismantle = previous.as_ref().and_then(|m| m.dismantle_cost_ic).unwrap_or(0.0);
            if !dismantle.is_finite() || dismantle < 0.0 {
                return Err("invalid module dismantle cost".into());
            }
            if let Some(name) = after {
                let module = self.designs.module(name)?;
                let rules = module.conversions.as_deref().unwrap_or_default();
                if rules.iter().any(|(id, category, n)| (id.is_some() == category.is_some()) || !n.is_finite() || *n < 0.0) {
                    return Err("invalid module conversion rule".into());
                }
                let specific = rules.iter().find(|(id, _, _)| id.as_ref().is_some_and(|id| Some(id) == before));
                let category = rules
                    .iter()
                    .find(|(_, category, _)| category.as_ref().is_some_and(|c| previous.as_ref().is_some_and(|m| m.category == *c)));
                let added = module.add.get("build_cost_ic").copied().unwrap_or(0.0);
                match specific.or(category) {
                    Some((_, _, n)) => cost += *n,
                    None => {
                        cost += added;
                        dismantled += dismantle;
                    }
                }
            } else {
                dismantled += dismantle;
            }
        }
        let cost = cost * multiplier.max(0.0) + dismantled;
        if !changed {
            return Err("conversion has no chassis-role or module changes".into());
        }
        if !cost.is_finite() || cost <= 0.0 || cost * 100.0 >= i64::MAX as f64 {
            return Err("invalid conversion industry cost".into());
        }
        if old.resources.iter().chain(&new.resources).any(|n| *n < 0) {
            return Err("invalid conversion resources".into());
        }
        let mut resources = [0.0; aoww_types::res::N];
        for ((slot, &new_amount), &old_amount) in resources.iter_mut().zip(&new.resources).zip(&old.resources) {
            *slot = ((new_amount - old_amount).max(0) as f64).max(new_amount as f64 * resource_min);
        }
        Ok((cast::f64_to_i64((cost * 100.0).round().max(1.0)), resources))
    }

    /// Original equipment type categories, taking the first definition along
    /// the variant/parent/archetype chain that explicitly sets `type`.
    pub fn equipment_types(&self, equipment: &str) -> BTreeSet<String> {
        self.designs.chain(equipment).ok().and_then(|chain| chain.iter().find_map(|b| b.types.clone())).unwrap_or_default()
    }
    /// Native module-enabled roles, used for selectors rather than inventing
    /// a flame/AA/other role merely from a generic armour chassis.
    pub fn module_allows_equipment_type(&self, module: &str, role: &str) -> bool {
        self.designs.module(module).ok().and_then(|module| module.allowed_equipment_types).is_some_and(|types| types.contains(role))
    }

    pub fn design_categories(&self, plan: &DesignPlan) -> Result<Vec<String>, String> {
        let mut categories = self.equipment_types(&plan.equipment);
        for name in plan.modules.values().filter(|name| name.as_str() != "empty") {
            if let Some(types) = self.designs.module(name)?.allowed_equipment_types {
                categories.extend(types);
            }
        }
        Ok(categories.into_iter().collect())
    }

    pub fn design_slots(&self, equipment: &str) -> Result<BTreeMap<String, Vec<String>>, String> {
        let chain = self.designs.chain(equipment)?;
        Ok(chain.iter().find_map(|b| b.slots.clone()).unwrap_or_default())
    }
    pub fn design_modules(&self, filter: &str) -> Vec<(String, String)> {
        self.designs
            .modules
            .keys()
            .filter(|n| n.contains(filter))
            .filter_map(|n| self.designs.module(n).ok().map(|m| (n.clone(), m.category)))
            .collect()
    }
    /// Base module cost calculation; country/designer reductions are not yet applied.
    pub fn design_module_xp(&self, parent: Option<&DesignPlan>, plan: &DesignPlan, rules: &crate::defines::Defines) -> Result<i32, String> {
        let mut total = 0i32;
        let empty = BTreeMap::new();
        let old = parent.map(|p| &p.modules).unwrap_or(&empty);
        let slots: BTreeSet<_> = old.keys().chain(plan.modules.keys()).collect();
        for slot in slots {
            let before = old.get(slot).map(String::as_str).filter(|m| *m != "empty");
            let after = plan.modules.get(slot).map(String::as_str).filter(|m| *m != "empty");
            if before == after {
                continue;
            }
            let cost = if let Some(name) = after {
                let module = self.designs.module(name)?;
                let fallback = if let Some(previous) = before {
                    let root = |mut name: String| -> Result<String, String> {
                        let mut seen = BTreeSet::new();
                        loop {
                            if !seen.insert(name.clone()) || seen.len() > 32 {
                                return Err("module inheritance cycle".into());
                            }
                            let m = self.designs.modules.get(&name).ok_or("unknown module")?;
                            let Some(p) = &m.parent else { return Ok(name) };
                            name = p.clone();
                        }
                    };
                    if root(name.into())? == root(previous.into())? { rules.module_convert_xp } else { rules.module_replace_xp }
                } else {
                    rules.module_add_xp
                };
                module.xp_cost.unwrap_or(fallback)
            } else {
                rules.module_remove_xp
            };
            total = total.checked_add(cost).ok_or("design experience cost overflow")?;
        }
        Ok(total)
    }
    pub fn design_upgrade_requirements<'a>(&'a self, plan: &'a DesignPlan) -> impl Iterator<Item = (&'a str, u32, &'a crate::pdx::Script)> {
        plan.upgrades.iter().flat_map(move |(name, &level)| {
            self.designs.upgrades.get(name).into_iter().flat_map(move |upgrade| {
                upgrade.level_requirements.range(..=level).map(move |(&threshold, condition)| (name.as_str(), threshold, condition))
            })
        })
    }
    pub fn design_upgrade_xp(&self, parent: Option<&DesignPlan>, plan: &DesignPlan) -> Result<i32, String> {
        let mut total = 0i32;
        for (name, &level) in &plan.upgrades {
            let upgrade = self.designs.upgrades.get(name).ok_or("unknown upgrade")?;
            if level == 0 {
                continue;
            }
            let cost = upgrade.linear_xp.ok_or("player upgrade requires supported land linear XP cost")?;
            let before = parent.and_then(|p| p.upgrades.get(name)).copied().unwrap_or(0);
            let added = level.saturating_sub(before);
            let cost = cost.checked_mul(aoww_types::cast::to_i32(added)).ok_or("upgrade experience cost overflow")?;
            total = total.checked_add(cost).ok_or("upgrade experience cost overflow")?;
        }
        Ok(total)
    }
    pub fn is_design_type(&self, equipment: &str) -> bool {
        self.designs.bases.get(equipment).is_some_and(|b| !b.is_archetype && b.archetype.is_some())
    }
    /// Exact original numbered physical model of an instantiated duplicate.
    /// Archetype aliases are selectors, not manufactured physical models.
    pub fn duplicate_source(&self, equipment: &str) -> Option<&str> {
        let base = self.designs.bases.get(equipment)?;
        if base.is_archetype || base.archetype.is_none() {
            return None;
        }
        let source = base.physical_source.as_deref()?;
        self.designs.bases.get(source).filter(|b| !b.is_archetype && b.archetype.is_some())?;
        Some(source)
    }

    /// Stable exact model IDs for qualification/pickers, including declared
    /// roles not independently listed in a technology's enable_equipments.
    pub fn design_types_for_kind(&self, kind: aoww_types::EquipmentKind) -> Vec<String> {
        self.designs
            .bases
            .iter()
            .filter(|(name, base)| !base.is_archetype && base.archetype.is_some() && self.kind_of(name) == Some(kind))
            .map(|(name, _)| name.clone())
            .collect()
    }
    pub fn resolve_design(
        &self,
        equipment: &str,
        parent: Option<&DesignPlan>,
        changes: &BTreeMap<String, String>,
        upgrades: &BTreeMap<String, u32>,
    ) -> Result<DesignPlan, String> {
        Self::resolve_design_from(&self.designs, equipment, parent, changes, upgrades)
    }

    fn resolve_design_from(
        database: &DesignDatabase,
        equipment: &str,
        parent: Option<&DesignPlan>,
        changes: &BTreeMap<String, String>,
        upgrades: &BTreeMap<String, u32>,
    ) -> Result<DesignPlan, String> {
        if !database.bases.get(equipment).is_some_and(|b| !b.is_archetype && b.archetype.is_some()) {
            return Err("type must be equipment, not an archetype".into());
        }
        let chain = database.chain(equipment)?;
        let mut plan = DesignPlan { equipment: equipment.to_owned(), ..Default::default() };
        // These vanilla non-designer light tanks provide complete fixed stats.
        // Their shared chassis archetype's modular requirements do not apply.
        let fixed_light =
            matches!(equipment, "gw_tank_equipment" | "light_tank_equipment_1" | "light_tank_equipment_2" | "light_tank_equipment_3");
        let fixed_air =
            [
                "fighter_equipment_",
                "cv_fighter_equipment_",
                "CAS_equipment_",
                "cv_CAS_equipment_",
                "nav_bomber_equipment_",
                "cv_nav_bomber_equipment_",
                "heavy_fighter_equipment_",
                "scout_plane_equipment_",
                "tac_bomber_equipment_",
                "strat_bomber_equipment_",
                "jet_fighter_equipment_",
                "jet_tac_bomber_equipment_",
                "jet_strat_bomber_equipment_",
                "rocket_interceptor_equipment_",
                "rocket_suicide_equipment_",
            ]
            .iter()
            .any(|prefix| {
                equipment.strip_prefix(prefix).is_some_and(|suffix| !suffix.is_empty() && suffix.bytes().all(|c| c.is_ascii_digit()))
            }) && chain.first().is_some_and(|base| base.stats.contains_key("air_attack") && base.stats.contains_key("maximum_speed"));
        if fixed_light && (!changes.is_empty() || parent.is_some_and(|p| !p.modules.is_empty())) {
            return Err("fixed light tank equipment cannot fit designer modules".into());
        }
        if fixed_air && (!changes.is_empty() || parent.is_some_and(|p| !p.modules.is_empty())) {
            return Err("fixed aircraft equipment cannot fit designer modules".into());
        }
        for base in &chain {
            for (k, v) in &base.stats {
                plan.stats.entry(k.clone()).or_insert(*v);
            }
        }
        plan.resources = chain.iter().find_map(|b| b.resources).unwrap_or_default();
        let slots = chain.iter().find_map(|b| b.slots.as_ref());
        plan.modules = parent
            .filter(|p| p.equipment == equipment)
            .map(|p| p.modules.clone())
            .unwrap_or_else(|| chain.iter().find_map(|b| b.defaults.clone()).unwrap_or_default());
        plan.upgrades = parent.filter(|p| p.equipment == equipment).map(|p| p.upgrades.clone()).unwrap_or_default();
        if fixed_light || fixed_air {
            plan.modules.clear();
        }
        plan.modules.extend(changes.clone());
        plan.upgrades.extend(upgrades.clone());
        plan.complete = chain
            .iter()
            .find_map(|b| b.required.as_ref())
            .is_none_or(|required| required.iter().all(|slot| plan.modules.get(slot).is_some_and(|m| m != "empty")));
        if (fixed_light || fixed_air) && plan.modules.is_empty() {
            plan.complete = true;
        }
        let types = chain.iter().find_map(|b| b.types.as_ref()).cloned().unwrap_or_default();
        let mut expanded_slots = slots.cloned().unwrap_or_default();
        let mut installed = BTreeMap::new();
        for (slot, name) in &plan.modules {
            if !expanded_slots.contains_key(slot) {
                return Err("unknown module slot".into());
            }
            if name == "empty" {
                continue;
            }
            let module = database.module(name)?;
            // A provider must fit its original slot before it can grant categories.
            if !module.allowed_categories.is_empty() && !slots.and_then(|s| s.get(slot)).is_some_and(|a| a.contains(&module.category)) {
                return Err(format!("module {name} is incompatible with {slot}"));
            }
            installed.insert(slot.clone(), module);
        }
        for module in installed.values() {
            for (slot, categories) in &module.allowed_categories {
                let allowed = expanded_slots.get_mut(slot).ok_or("unknown extended module slot")?;
                for category in categories {
                    if !allowed.contains(category) {
                        allowed.push(category.clone());
                    }
                }
            }
        }
        for (slot, module) in &installed {
            let name = plan.modules.get(slot).ok_or("unknown extended module slot")?;
            if !expanded_slots.get(slot).ok_or("unknown extended module slot")?.contains(&module.category) {
                return Err(format!("module {name} is incompatible with {slot}"));
            }
            if module.forbid_types.as_ref().is_some_and(|f| !f.is_disjoint(&types))
                || module.forbid_exact_types.as_ref().is_some_and(|f| f == &types)
                || module
                    .forbid_categories
                    .iter()
                    .any(|(category, forbidden)| forbidden == &types && installed.values().any(|m| &m.category == category))
            {
                return Err(format!("module {name} forbids this equipment type or weapon category"));
            }
        }
        let mut add = BTreeMap::<String, f64>::new();
        let mut multiply = BTreeMap::<String, f64>::new();
        let mut apply = |component: &Component, level: u32| {
            for (key, value) in &component.add {
                *add.entry(key.clone()).or_default() += value * level as f64;
            }
            for (key, value) in &component.multiply {
                *multiply.entry(key.clone()).or_default() += value * level as f64;
            }
            let cost = component.thresholds.range(..=level).next_back().map(|(_, cost)| cost).unwrap_or(&component.resources);
            for (r, &value) in plan.resources.iter_mut().zip(cost) {
                *r = r.saturating_add(value);
            }
        };
        for module in installed.values() {
            apply(module, 1);
        }
        let allowed_upgrades = chain.iter().find_map(|b| b.upgrades.as_ref());
        for (name, &level) in &plan.upgrades {
            let upgrade = database.upgrades.get(name).ok_or("unknown upgrade")?;
            if !allowed_upgrades.is_some_and(|allowed| allowed.contains(name)) || level > upgrade.max_level {
                return Err("incompatible upgrade or excessive level".into());
            }
            apply(upgrade, level);
        }
        for (key, value) in add {
            *plan.stats.entry(key).or_default() += value;
        }
        for (key, value) in multiply {
            *plan.stats.entry(key).or_default() *= 1.0 + value;
        }
        if plan.stats.values().any(|v| !v.is_finite()) {
            return Err("invalid design statistics".into());
        }
        let cost = *plan.stats.get("build_cost_ic").ok_or("missing design cost")?;
        if !(0.0 < cost && cost < 100_000_000.0) {
            return Err("invalid design cost".into());
        }
        plan.ic_cost = cast::f64_to_i64((cost * 100.0).round().max(1.0));
        Ok(plan)
    }
}

pub(super) fn load_upgrades(dir: &Path, data: &mut DesignDatabase) {
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("txt"))
        .collect();
    files.sort();
    for file in files {
        let Ok(text) = pdx::read_text(&file) else {
            continue;
        };
        let (root, _) = pdx::parse(&text);
        if let Some(block) = root.get_block("upgrades") {
            for item in &block.items {
                if let (Some(name), Some(block)) = (item.key, item.value.as_block()) {
                    data.upgrades.insert(name.to_owned(), component(block, true));
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "designs_unit_tests.rs"]
mod slot_rules_tests;

#[cfg(test)]
#[path = "designs_player_design_cost_tests.rs"]
mod player_design_cost_tests;
