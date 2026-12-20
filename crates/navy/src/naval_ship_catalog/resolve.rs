use super::*;

const MAX_CHAIN: usize = 16;

impl ShipCatalog {
    /// The hull inheritance chain, most specific first, ending at the archetype.
    pub(super) fn hull_chain<'s>(&'s self, hull: &str) -> Result<Vec<&'s HullDef>, DesignIssue> {
        let mut chain = Vec::new();
        let mut cur = self.hulls.get(hull);
        while let Some(d) = cur {
            if chain.iter().any(|c: &&HullDef| c.name == d.name) || chain.len() > MAX_CHAIN {
                return Err(DesignIssue::BrokenInheritance(hull.to_owned()));
            }
            chain.push(d);
            cur = d.parent.as_deref().and_then(|p| self.hulls.get(p));
        }
        // Append the archetype once at the end (like `equipment.rs`), unless
        // the chain already reaches it through parents.
        if let Some(d) = chain.first()
            && let Some(a) = d.archetype.as_deref()
            && let Some(ad) = self.hulls.get(a)
            && !chain.iter().any(|c| c.name == a)
        {
            chain.push(ad);
        }
        if chain.is_empty() {
            return Err(DesignIssue::UnknownHull(hull.to_owned()));
        }
        Ok(chain)
    }

    pub(super) fn chain_stat_map(chain: &[&HullDef]) -> StatMap {
        let mut out = StatMap::new();
        for d in chain {
            for (k, v) in &d.stats {
                out.entry(k.clone()).or_insert(*v);
            }
        }
        out
    }

    pub fn default_modules(&self, hull: &str) -> Result<BTreeMap<String, String>, DesignIssue> {
        let mut fit = BTreeMap::new();
        for definition in self.hull_chain(hull)?.into_iter().rev() {
            fit.extend(definition.default_modules.clone());
        }
        Ok(fit)
    }

    /// Resolve each slot independently, including forward aliases and parent rules.
    pub fn effective_slots(&self, hull: &str) -> Result<BTreeMap<String, SlotDef>, DesignIssue> {
        let mut slots = BTreeMap::<String, SlotDef>::new();
        for definition in self.hull_chain(hull)?.into_iter().rev() {
            for (name, rule) in definition.slots.iter().flatten() {
                if rule.reference.as_deref() == Some("inherit") {
                    if !slots.contains_key(name) {
                        return Err(DesignIssue::BrokenSlotReference { slot: name.clone(), reference: "inherit".into() });
                    }
                } else {
                    slots.insert(name.clone(), rule.clone());
                }
            }
        }
        fn follow(name: &str, slots: &BTreeMap<String, SlotDef>, path: &mut Vec<String>) -> Result<SlotDef, DesignIssue> {
            let rule = slots.get(name).ok_or_else(|| DesignIssue::BrokenSlotReference {
                slot: path.first().cloned().unwrap_or_else(|| name.into()),
                reference: name.into(),
            })?;
            if path.iter().any(|s| s == name) {
                return Err(DesignIssue::BrokenSlotReference { slot: path.first().cloned().unwrap_or_default(), reference: name.into() });
            }
            match rule.reference.as_deref() {
                None => Ok(rule.clone()),
                Some(reference) => {
                    path.push(name.into());
                    let result = follow(reference, slots, path);
                    path.pop();
                    result
                }
            }
        }
        slots.keys().map(|name| Ok((name.clone(), follow(name, &slots, &mut Vec::new())?))).collect()
    }

    pub fn allowed_upgrades(&self, hull: &str) -> Result<Vec<String>, DesignIssue> {
        Ok(self.hull_chain(hull)?.iter().find(|d| !d.upgrades.is_empty()).map(|d| d.upgrades.clone()).unwrap_or_default())
    }

    pub fn design_xp(&self, old: Option<&ResolvedDesign>, new: &ResolvedDesign, rules: NavalXpRules) -> Result<i32, String> {
        if [rules.add, rules.replace, rules.convert, rules.remove, rules.upgrade_base, rules.upgrade_ramp].iter().any(|v| *v < 0) {
            return Err("invalid naval design XP rules".into());
        }
        let empty = BTreeMap::new();
        let previous = old.map(|d| &d.modules).unwrap_or(&empty);
        let slots: std::collections::BTreeSet<_> = previous.keys().chain(new.modules.keys()).collect();
        let root = |name: &str| -> Result<String, String> {
            let mut name = name.to_owned();
            let mut seen = std::collections::BTreeSet::new();
            loop {
                if !seen.insert(name.clone()) || seen.len() > MAX_CHAIN {
                    return Err("broken naval module inheritance".into());
                }
                let module = self.modules.get(&name).ok_or("unknown naval module")?;
                match &module.parent {
                    Some(parent) => name = parent.clone(),
                    None => return Ok(name),
                }
            }
        };
        let mut total = 0i32;
        for slot in slots {
            let before = previous.get(slot);
            let after = new.modules.get(slot);
            if before == after {
                continue;
            }
            let fallback = match (before, after) {
                (_, None) => rules.remove,
                (None, Some(_)) => rules.add,
                (Some(before), Some(after)) => {
                    if root(before)? == root(after)? {
                        rules.convert
                    } else {
                        rules.replace
                    }
                }
            };
            let cost = after.and_then(|name| self.modules.get(name)).and_then(|m| m.xp_cost).map_or(Ok(fallback), |xp| {
                if !xp.is_finite() || xp < 0.0 || xp as f64 * 100.0 > i32::MAX as f64 {
                    Err("invalid naval module XP cost".to_owned())
                } else {
                    Ok(aoww_types::cast::f64_to_i32(f64::from((xp * 100.0).round())))
                }
            })?;
            total = total.checked_add(cost).ok_or("naval design XP overflow")?;
        }
        let old_levels = old.map_or(0u64, |d| d.upgrades.values().map(|&v| v as u64).sum());
        let added: u64 = new
            .upgrades
            .iter()
            .map(|(name, &level)| level.saturating_sub(old.and_then(|d| d.upgrades.get(name)).copied().unwrap_or(0)) as u64)
            .sum();
        for level in old_levels..old_levels + added {
            let cost = rules.upgrade_base as i64 + aoww_types::cast::to_i64(level) * rules.upgrade_ramp as i64;
            total = total.checked_add(i32::try_from(cost).map_err(|_| "naval upgrade XP overflow")?).ok_or("naval design XP overflow")?;
        }
        Ok(total)
    }

    /// Structural submission rules. Historical OOB imports can inspect these
    /// diagnostics without losing the original hull or fitted module identity.
    pub fn validate_fit(&self, hull: &str, modules: &BTreeMap<String, String>, upgrades: &BTreeMap<String, u32>) -> Vec<DesignIssue> {
        let chain = match self.hull_chain(hull) {
            Ok(v) => v,
            Err(e) => return vec![e],
        };
        let slots = match self.effective_slots(hull) {
            Ok(v) => v,
            Err(e) => return vec![e],
        };
        let mut issues = Vec::new();
        let mut counts = BTreeMap::<String, u32>::new();
        for (slot, name) in modules {
            if !slots.contains_key(slot) {
                issues.push(DesignIssue::UnknownSlot(slot.clone()));
            }
            if name == "empty" {
                continue;
            }
            let Some(module) = self.modules.get(name) else {
                issues.push(DesignIssue::UnknownModule { slot: slot.clone(), module: name.clone() });
                continue;
            };
            let category = module.category.as_deref().unwrap_or("");
            if let Some(rule) = slots.get(slot)
                && !rule.categories.iter().any(|c| c == category)
            {
                issues.push(DesignIssue::WrongCategory { slot: slot.clone(), module: name.clone(), category: category.into() });
            }
            *counts.entry(category.into()).or_default() += 1;
        }
        for (slot, rule) in slots {
            if rule.required && modules.get(&slot).is_none_or(|name| name == "empty") {
                issues.push(DesignIssue::RequiredSlot(slot));
            }
        }
        let mut checked_categories = std::collections::BTreeSet::new();
        for definition in &chain {
            for limit in &definition.module_count_limits {
                if !checked_categories.insert(limit.category.clone()) {
                    continue;
                }
                let actual = counts.get(&limit.category).copied().unwrap_or(0);
                let valid = match limit.comparison {
                    pdx::Op::Eq | pdx::Op::EqEq => actual == limit.count,
                    pdx::Op::Ne => actual != limit.count,
                    pdx::Op::Lt => actual < limit.count,
                    pdx::Op::Le => actual <= limit.count,
                    pdx::Op::Gt => actual > limit.count,
                    pdx::Op::Ge => actual >= limit.count,
                    pdx::Op::None => false,
                };
                if !valid {
                    issues.push(DesignIssue::ModuleCount {
                        category: limit.category.clone(),
                        actual,
                        comparison: limit.comparison,
                        limit: limit.count,
                    });
                }
            }
        }
        for name in modules.values().filter(|name| name.as_str() != "empty") {
            if let Some(module) = self.modules.get(name) {
                for category in &module.forbid_categories {
                    if counts.get(category).copied().unwrap_or(0) > 0 {
                        let issue = DesignIssue::IncompatibleModules { module: name.clone(), forbidden: category.clone() };
                        if !issues.contains(&issue) {
                            issues.push(issue);
                        }
                    }
                }
            }
        }
        let allowed = self.allowed_upgrades(hull).unwrap_or_default();
        for (name, &level) in upgrades {
            let Some(definition) = self.upgrades.get(name) else {
                issues.push(DesignIssue::UnknownUpgrade(name.clone()));
                continue;
            };
            if !allowed.contains(name) {
                issues.push(DesignIssue::UpgradeNotAllowed(name.clone()));
            }
            if level > definition.max_level {
                issues.push(DesignIssue::UpgradeLevel { upgrade: name.clone(), level, maximum: definition.max_level });
            }
        }
        issues
    }

    /// Per dockyard resource demand inherited from the hull, plus fitted modules.
    pub fn design_resources(&self, design: &ResolvedDesign) -> Result<BTreeMap<String, i32>, DesignIssue> {
        let chain = self.hull_chain(&design.hull)?;
        let mut out = chain.iter().find(|h| !h.resources.is_empty()).map(|h| h.resources.clone()).unwrap_or_default();
        for module in design.modules.values() {
            if let Some(m) = self.modules.get(module) {
                for (resource, amount) in &m.resources {
                    *out.entry(resource.clone()).or_default() += amount;
                }
            }
        }
        Ok(out)
    }

    /// Refit composition from the archived Production wiki: old design fraction,
    /// changed production modifiers, module conversion/add costs and dismantling.
    /// The installed defines expose the 0.2 factor but do not expose this formula.
    pub fn refit_cost(&self, old: &ResolvedDesign, new: &ResolvedDesign, base_factor: f32) -> Result<f32, String> {
        if !self.can_convert_hull(&old.hull, &new.hull) {
            return Err("source hull is not permitted by the conversion target".into());
        }
        let mut changed_modifier = 0.0;
        let production_modifier = 1.0
            + new
                .modules
                .values()
                .filter_map(|m| self.modules.get(m))
                .map(|m| m.multiply_stats.get("build_cost_ic").copied().unwrap_or(0.0))
                .sum::<f32>();
        let mut module_cost = 0.0;
        let mut dismantle = 0.0;
        let slots: std::collections::BTreeSet<_> = old.modules.keys().chain(new.modules.keys()).collect();
        let mut changed = old.hull != new.hull || old.upgrades != new.upgrades;
        for slot in slots {
            let (before, after) = (old.modules.get(slot), new.modules.get(slot));
            if before == after {
                continue;
            }
            changed = true;
            let previous = before.and_then(|m| self.modules.get(m));
            dismantle += previous.map_or(0.0, |m| m.dismantle_cost_ic);
            if let Some(module) = after.and_then(|m| self.modules.get(m)) {
                // Added production modifiers cannot turn module removal into a
                // rebate on the old hull. The exact executable ordering is not
                // exposed; this nonnegative delta is an explicit approximation.
                changed_modifier += (module.multiply_stats.get("build_cost_ic").copied().unwrap_or(0.0)
                    - previous.and_then(|m| m.multiply_stats.get("build_cost_ic")).copied().unwrap_or(0.0))
                .max(0.0);
                let specific = module.conversions.iter().find(|(m, _, _)| m.as_ref().is_some_and(|m| Some(m) == before));
                let category = module
                    .conversions
                    .iter()
                    .find(|(_, cat, _)| cat.is_some() && cat.as_ref() == previous.and_then(|m| m.category.as_ref()));
                module_cost += specific
                    .or(category)
                    .map(|(_, _, c)| *c)
                    .unwrap_or_else(|| module.add_stats.get("build_cost_ic").copied().unwrap_or(0.0));
            }
        }
        if !changed {
            return Err("design has no fitted-module changes".into());
        }
        let cost = old.stats.build_cost_ic * (base_factor + changed_modifier) + module_cost * production_modifier + dismantle;
        if !cost.is_finite() || cost <= 0.0 {
            return Err("refit cost is unavailable".into());
        }
        Ok(cost)
    }

    /// Directional permission comes from the destination hull, never merely its family.
    /// A listed base hull may grant a target descendant the same conversion rule.
    pub fn can_convert_hull(&self, source: &str, destination: &str) -> bool {
        if self.hull_chain(source).is_err() {
            return false;
        }
        let Ok(chain) = self.hull_chain(destination) else {
            return false;
        };
        if source == destination {
            return true;
        }
        chain.iter().find(|h| !h.convert_from.is_empty()).is_some_and(|h| h.convert_from.iter().any(|old| old == source))
    }

    /// Resolves the design a ship reference names. `version` selects a named
    /// variant registered for `owner` on `hull` whose DLC condition is active
    /// under `dlc`; without a version the hull's default modules are used.
    /// Every unsupported reference is an `Err`, never a different ship.
    pub fn resolve(
        &self,
        owner: &str,
        hull: &str,
        version: Option<&str>,
        dlc: &dyn DlcEligibility,
    ) -> Result<ResolvedDesign, Vec<DesignIssue>> {
        self.compose_recipe(self.select_recipe(owner, hull, version, dlc)?)
    }

    pub fn select_recipe(
        &self,
        owner: &str,
        hull: &str,
        version: Option<&str>,
        dlc: &dyn DlcEligibility,
    ) -> Result<NavalDesignRecipe, Vec<DesignIssue>> {
        let mut issues = Vec::new();
        // Defaults are inherited per slot, with explicit `empty` overrides.
        let default_modules = self.default_modules(hull).map_err(|e| vec![e])?;

        let mut variant_key = None;
        let mut name_group = None;
        let mut dangling = None;
        let mut upgrades = BTreeMap::new();
        let module_map = if let Some(vname) = version {
            let key = (owner.to_owned(), hull.to_owned(), vname.to_owned());
            match self.variants.get(&key) {
                Some(candidates) => {
                    // A name may be defined several times under different DLC
                    // conditions (vanilla redefines variants mid-history);
                    // the game executes the file, so the LAST definition
                    // whose condition is active wins.
                    match candidates.iter().rfind(|v| v.condition.eligible(dlc)) {
                        None => {
                            issues.push(DesignIssue::VariantGated {
                                owner: owner.to_owned(),
                                hull: hull.to_owned(),
                                name: vname.to_owned(),
                            });
                            return Err(issues);
                        }
                        Some(v) => {
                            variant_key = Some((owner.to_owned(), vname.to_owned()));
                            name_group = v.name_group.clone();
                            upgrades = v.upgrades.clone();
                            let mut fit = default_modules.clone();
                            fit.extend(v.modules.clone());
                            fit
                        }
                    }
                }
                None => {
                    // Family fallback: vanilla sometimes defines a variant on
                    // the MTG hull name while a legacy OOB references the
                    // legacy hull of the same family (e.g. "Fubuki Class" on
                    // `ship_hull_light_2`, referenced as `destroyer_1`). The
                    // game resolves designs per hull family, so look the name
                    // up on any other hull of the same archetype. The ship
                    // keeps the hull the OOB gave it ??only the module fit
                    // comes from the named design.
                    let family = self.archetype_of(hull);
                    let mut family_hits: Vec<&NamedVariant> = self
                        .variants
                        .iter()
                        .filter(|((o, h, n), _)| o == owner && n == vname && h != hull && self.archetype_of(h) == family)
                        .flat_map(|(_, vs)| vs.iter())
                        .filter(|v| v.condition.eligible(dlc))
                        .collect();
                    match family_hits.pop() {
                        Some(v) => {
                            variant_key = Some((owner.to_owned(), vname.to_owned()));
                            name_group = v.name_group.clone();
                            upgrades = v.upgrades.clone();
                            let mut fit = default_modules.clone();
                            fit.extend(v.modules.clone());
                            fit
                        }
                        // A dangling legacy reference: the MTG equipment rework
                        // removed the pre-MTG variant definitions while the
                        // legacy OOBs kept naming them (JAP's "Kuma Class" on
                        // `light_cruiser_1`, CAN's "Saguenay Class"). Vanilla
                        // has no definition to give either and registers the
                        // ship with the hull's base fit; refuse only for the
                        // modern hull names, where the reference is a real
                        // data error rather than a removed definition.
                        None if !hull.starts_with("ship_hull_") => {
                            dangling = Some(vname.to_owned());
                            default_modules.clone()
                        }
                        None => {
                            issues.push(DesignIssue::UnknownVariant {
                                owner: owner.to_owned(),
                                hull: hull.to_owned(),
                                name: vname.to_owned(),
                            });
                            return Err(issues);
                        }
                    }
                }
            }
        } else {
            default_modules
        };

        Ok(NavalDesignRecipe {
            hull: hull.into(),
            modules: module_map,
            upgrades,
            strict: false,
            variant: variant_key,
            name_group,
            dangling_variant: dangling,
        })
    }

    pub fn compose_recipe(&self, recipe: NavalDesignRecipe) -> Result<ResolvedDesign, Vec<DesignIssue>> {
        let mut result = self.compose_design(&recipe.hull, &recipe.modules, &recipe.upgrades, recipe.strict)?;
        result.variant = recipe.variant;
        result.name_group = recipe.name_group;
        result.dangling_variant = recipe.dangling_variant;
        Ok(result)
    }

    /// Compose an explicit edited fit. Strict mode is for new submissions;
    /// legacy imports retain known modules while reporting structural issues.
    pub fn compose_design(
        &self,
        hull: &str,
        module_map: &BTreeMap<String, String>,
        upgrades: &BTreeMap<String, u32>,
        strict: bool,
    ) -> Result<ResolvedDesign, Vec<DesignIssue>> {
        let chain = self.hull_chain(hull).map_err(|e| vec![e])?;
        let mut issues = if strict { self.validate_fit(hull, module_map, upgrades) } else { Vec::new() };
        let mut ship_kind = chain.iter().find_map(|d| d.ship_kind.clone());

        // Fit the modules; `empty` slots stay empty. A module name that is
        // not defined fails the design (its stats would be invented). A slot
        // the hull does not declare is tolerated: the module's stats are real
        // data, so the ship stays the same ship.
        let mut fitted = BTreeMap::new();
        for (slot, module) in module_map {
            if module == "empty" {
                continue;
            }
            if !self.modules.contains_key(module) {
                let issue = DesignIssue::UnknownModule { slot: slot.clone(), module: module.clone() };
                if !issues.contains(&issue) {
                    issues.push(issue);
                }
                continue;
            }
            fitted.insert(slot.clone(), module.clone());
        }
        if !issues.is_empty() {
            return Err(issues);
        }

        // Stats: hull chain first-set-wins, then the modules.
        let base = Self::chain_stat_map(&chain);
        let mut add = StatMap::new();
        let mut avg_sum = StatMap::new();
        let mut avg_count = StatMap::new();
        let mut mult = StatMap::new();
        for module in fitted.values() {
            // `fitted` holds only known modules.
            let Some(md) = self.modules.get(module) else {
                continue;
            };
            // Deck modules also add the capital category. Keep a carrier's
            // more specific hull type so it retains its physical deck; the
            // same flag still promotes a screen hull fitted with heavy guns.
            if md.add_equipment_type.as_deref() == Some("capital_ship") && ship_kind.as_deref() != Some("carrier") {
                ship_kind = Some("capital_ship".into());
            }
            for (k, v) in &md.add_stats {
                *add.entry(k.clone()).or_insert(0.0) += v;
            }
            for (k, v) in &md.add_average_stats {
                *avg_sum.entry(k.clone()).or_insert(0.0) += v;
                *avg_count.entry(k.clone()).or_insert(0.0) += 1.0;
            }
            for (k, v) in &md.multiply_stats {
                *mult.entry(k.clone()).or_insert(1.0) += v;
            }
        }
        let mut final_stats = base;
        for (k, v) in add {
            *final_stats.entry(k.clone()).or_insert(0.0) += v;
        }
        for (k, sum) in avg_sum {
            let n = avg_count.get(&k).copied().unwrap_or(1.0).max(1.0);
            *final_stats.entry(k.clone()).or_insert(0.0) += sum / n;
        }
        for (k, m) in mult {
            if let Some(v) = final_stats.get_mut(&k) {
                *v *= m;
            }
        }

        let mut upgrade_mult = StatMap::new();
        for (name, &level) in upgrades {
            if level == 0 {
                continue;
            }
            let Some(definition) = self.upgrades.get(name) else {
                issues.push(DesignIssue::UnknownUpgrade(name.clone()));
                continue;
            };
            for (key, delta) in &definition.deltas {
                if key == "carrier_size" {
                    *final_stats.entry(key.clone()).or_default() += delta * level as f32;
                } else {
                    *upgrade_mult.entry(key.clone()).or_default() += delta * level as f32;
                }
            }
        }
        for (key, delta) in upgrade_mult {
            if let Some(value) = final_stats.get_mut(&key) {
                *value *= (1.0 + delta).max(0.0);
            }
        }

        for (key, value) in &final_stats {
            if !value.is_finite() {
                issues.push(DesignIssue::InvalidStat(key.clone()));
            }
        }

        if !issues.is_empty() {
            return Err(issues);
        }
        Ok(ResolvedDesign {
            hull: hull.to_owned(),
            ship_kind,
            variant: None,
            name_group: None,
            dangling_variant: None,
            modules: fitted,
            upgrades: upgrades.iter().filter(|(_, level)| **level > 0).map(|(name, &level)| (name.clone(), level)).collect(),
            stats: ShipStats::from_map(&final_stats),
        })
    }

    /// The role of a ship from its class definition, falling back to the hull's
    /// `type`. Unknown definitions produce `None` (callers must not guess).
    pub fn role_of(&self, class: Option<&str>, hull: Option<&str>) -> Option<ShipRole> {
        if let Some(c) = class
            && let Some(cl) = self.classes.get(c)
        {
            return Some(role_of_categories(&cl.categories));
        }
        if let Some(h) = hull
            && self.hulls.contains_key(h)
            && let Ok(chain) = self.hull_chain(h)
            && let Some(kind) = chain.iter().find_map(|d| d.ship_kind.clone())
        {
            return Some(role_of_categories(&[kind]));
        }
        None
    }

    /// The archetype a hull definition ultimately belongs to (`ship_hull_light_1`
    /// and the legacy `destroyer_1` both end at `ship_hull_light`). Used to
    /// trace an OOB ship's hull back to what its class `need`s.
    pub fn archetype_of(&self, hull: &str) -> Option<&str> {
        let chain = self.hull_chain(hull).ok()?;
        Some(chain.last()?.name.as_str())
    }

    /// The historical hull loader also retains land/air equipment definitions.
    /// Membership in `hulls` alone therefore does not establish naval scope.
    pub fn is_warship_hull(&self, hull: &str) -> bool {
        self.hull_chain(hull).ok().is_some_and(|chain| {
            chain
                .iter()
                .find_map(|d| d.ship_kind.as_deref())
                .is_some_and(|kind| matches!(kind, "screen_ship" | "capital_ship" | "submarine" | "carrier" | "support_ship"))
        })
    }
}

// ---------------------------------------------------------------------------
