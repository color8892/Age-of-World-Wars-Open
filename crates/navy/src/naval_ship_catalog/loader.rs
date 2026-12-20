use super::*;
use aoww_types::cast::f64_to_i32;

/// Clamp a script integer into `u32` (negative to 0, large to `u32::MAX`).
fn clamp_u32(value: i64) -> u32 {
    u32::try_from(value.clamp(0, u32::MAX as i64)).unwrap_or(u32::MAX)
}

impl ShipCatalog {
    /// Replay one country's initial history in source execution order. Dated
    /// blocks apply after undated effects, in calendar order up to `start`.
    /// Unknown limits fail closed; only country-local design effects are read.
    pub fn historical_variants(&self, owner: &str, dlc: &dyn DlcEligibility, start: (u32, u32, u32)) -> Vec<NamedVariant> {
        fn date(key: &str) -> Option<(u32, u32, u32)> {
            let mut parts = key.split('.').map(str::parse::<u32>);
            let date = (parts.next()?.ok()?, parts.next()?.ok()?, parts.next()?.ok()?);
            (parts.next().is_none() && (1..=12).contains(&date.1) && (1..=31).contains(&date.2)).then_some(date)
        }
        fn gate(block: &pdx::Script, dlc: &dyn DlcEligibility, any: bool) -> Tristate {
            let mut unknown = false;
            for item in &block.items {
                let value = match item.key.as_deref() {
                    Some("has_dlc") => item.value.as_str().map_or(Tristate::Unknown, |name| dlc.has_dlc(name)),
                    Some(key) if key.eq_ignore_ascii_case("not") => {
                        item.value.as_block().map_or(Tristate::Unknown, |b| match gate(b, dlc, false) {
                            Tristate::True => Tristate::False,
                            Tristate::False => Tristate::True,
                            Tristate::Unknown => Tristate::Unknown,
                        })
                    }
                    Some(key) if key.eq_ignore_ascii_case("and") => {
                        item.value.as_block().map_or(Tristate::Unknown, |b| gate(b, dlc, false))
                    }
                    Some(key) if key.eq_ignore_ascii_case("or") => item.value.as_block().map_or(Tristate::Unknown, |b| gate(b, dlc, true)),
                    _ => Tristate::Unknown,
                };
                if any && value == Tristate::True {
                    return Tristate::True;
                }
                if !any && value == Tristate::False {
                    return Tristate::False;
                }
                unknown |= value == Tristate::Unknown;
            }
            if unknown {
                Tristate::Unknown
            } else if any {
                Tristate::False
            } else {
                Tristate::True
            }
        }
        fn replay(
            cat: &ShipCatalog,
            root: &pdx::Script,
            owner: &str,
            dlc: &dyn DlcEligibility,
            start: (u32, u32, u32),
            out: &mut Vec<NamedVariant>,
        ) {
            let mut chain: Option<Tristate> = None;
            let mut dated = Vec::new();
            for item in &root.items {
                let Some(key) = item.key.as_deref() else {
                    continue;
                };
                if let Some(day) = date(key) {
                    if day <= start
                        && let Some(block) = item.value.as_block()
                    {
                        dated.push((day, block));
                    }
                    chain = None;
                    continue;
                }
                if key.eq_ignore_ascii_case("if") || key.eq_ignore_ascii_case("else_if") || key.eq_ignore_ascii_case("else") {
                    let Some(block) = item.value.as_block() else {
                        chain = None;
                        continue;
                    };
                    let previous = if key.eq_ignore_ascii_case("if") { Some(Tristate::False) } else { chain };
                    if previous == Some(Tristate::False) {
                        let active = if key.eq_ignore_ascii_case("else") {
                            Tristate::True
                        } else {
                            block.get("limit").and_then(|v| v.as_block()).map_or(Tristate::Unknown, |limit| gate(limit, dlc, false))
                        };
                        if active == Tristate::True {
                            replay(cat, block, owner, dlc, start, out);
                        } else if active == Tristate::False
                            && let Some(other) = block.get("else").and_then(|v| v.as_block())
                        {
                            replay(cat, other, owner, dlc, start, out);
                            chain = Some(Tristate::True);
                            continue;
                        }
                        chain = Some(active);
                    } else {
                        chain = previous;
                    }
                    continue;
                }
                chain = None;
                if key != "create_equipment_variant" {
                    continue;
                }
                let Some(block) = item.value.as_block() else {
                    continue;
                };
                let Some(hull) = block.get_str("type") else {
                    continue;
                };
                if !cat.is_warship_hull(hull) {
                    continue;
                }
                // The effect documentation makes name optional. Preserve its
                // real per-hull version/fit for child patches, without inventing
                // the original game's generated display or runtime name.
                let name = block.get_str("name").unwrap_or_default();
                let parent_version = block.get("parent_version").and_then(|v| v.as_str()).and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
                let parent = out.iter().find(|v| v.hull == hull && v.version == parent_version);
                let mut modules = parent.map(|p| p.modules.clone()).unwrap_or_else(|| cat.default_modules(hull).unwrap_or_default());
                let mut upgrades = parent.map(|p| p.upgrades.clone()).unwrap_or_default();
                if let Some(patch) = block.get("modules").and_then(|v| v.as_block()) {
                    for item in &patch.items {
                        if let (Some(slot), Some(module)) = (item.key.as_deref(), item.value.as_str()) {
                            if module == "empty" {
                                modules.remove(slot);
                            } else {
                                modules.insert(slot.into(), module.into());
                            }
                        }
                    }
                }
                modules.retain(|_, name| name != "empty");
                if let Some(patch) = block.get("upgrades").and_then(|v| v.as_block()) {
                    for item in &patch.items {
                        if let (Some(name), Some(level)) = (item.key.as_deref(), item.value.as_str().and_then(|v| v.parse::<u32>().ok())) {
                            if level == 0 {
                                upgrades.remove(name);
                            } else {
                                upgrades.insert(name.into(), level);
                            }
                        }
                    }
                }
                let name_group = block.get_str("name_group").map(str::to_owned).or_else(|| parent.and_then(|v| v.name_group.clone()));
                let version = out.iter().filter(|v| v.hull == hull).map(|v| v.version).max().unwrap_or(0).saturating_add(1);
                out.push(NamedVariant {
                    owner: owner.into(),
                    hull: hull.into(),
                    name: name.into(),
                    parent_version,
                    version,
                    execution_index: aoww_types::cast::to_u32(out.len()) + 1,
                    design_team: block.get_str("design_team").map(str::to_owned),
                    modules,
                    upgrades,
                    name_group,
                    allow_without_tech: block.get_str("allow_without_tech") == Some("yes"),
                    obsolete: block.get_str("obsolete") == Some("yes"),
                    condition: VariantCondition::ALWAYS,
                });
            }
            dated.sort_by_key(|(day, _)| *day);
            for (_, block) in dated {
                replay(cat, block, owner, dlc, start, out);
            }
        }
        let mut out = Vec::new();
        if let Some(history) = self.histories.get(owner) {
            replay(self, history, owner, dlc, start, &mut out);
        }
        out
    }
    pub fn diagnostic(&mut self, kind: DiagnosticKind, subject: impl Into<String>, detail: impl Into<String>) {
        self.diagnostics.push(CatalogDiagnostic { kind, subject: subject.into(), detail: detail.into() });
    }

    /// Loads hulls, modules, classes and country named variants from
    /// `game_dir` (`common/...`). Never reads `history/units` ??the OOB files
    /// are loaded separately so callers can pick countries.
    pub fn load(game_dir: &Path) -> Result<ShipCatalog, String> {
        let mut cat = ShipCatalog::default();
        cat.load_hulls(&game_dir.join("common/units/equipment"));
        cat.load_modules(&game_dir.join("common/units/equipment/modules"));
        cat.load_upgrades(&game_dir.join("common/units/equipment/upgrades"));
        cat.load_classes(&game_dir.join("common/units"));
        let legacy = cfg!(any(feature = "original-data", feature = "real-data-tests"))
            && aoww_data::pack::load_manifest(game_dir)?.source == aoww_data::pack::Source::Original;
        cat.load_country_variants(&game_dir.join("history/countries"), legacy)?;
        cat.load_name_groups(&game_dir.join("common/units/names_ships"));
        Ok(cat)
    }

    pub(super) fn load_name_groups(&mut self, dir: &Path) {
        let mut paths: Vec<_> = std::fs::read_dir(dir)
            .map(|entries| entries.flatten().map(|e| e.path()).filter(|p| p.extension().and_then(|s| s.to_str()) == Some("txt")).collect())
            .unwrap_or_default();
        paths.sort();
        for path in paths {
            let result = (|| -> Result<Vec<(String, ShipNameGroup)>, String> {
                let source = pdx::read_text(&path).map_err(|e| e.to_string())?;
                let (root, warnings) = pdx::parse(&source);
                if !warnings.is_empty() {
                    return Err(format!("ship name parser warnings: {warnings:?}"));
                }
                fn names(block: &Block<'_>) -> Result<Vec<String>, String> {
                    block
                        .items
                        .iter()
                        .map(|item| {
                            if item.key.is_some() {
                                return Err("ship name list requires bare strings".into());
                            }
                            item.value
                                .as_str()
                                .filter(|s| !s.is_empty())
                                .map(str::to_owned)
                                .ok_or_else(|| "invalid ship name string".into())
                        })
                        .collect()
                }
                let mut groups = Vec::new();
                for item in &root.items {
                    let key = item.key.ok_or("unnamed ship name group")?;
                    let block = item.value.as_block().ok_or("ship name group requires a block")?;
                    if block.get_str("type") != Some("ship") {
                        continue;
                    }
                    let mut group = ShipNameGroup::default();
                    for (field, target) in [
                        ("for_countries", &mut group.countries),
                        ("ship_types", &mut group.ship_types),
                        ("link_numbering_with", &mut group.linked),
                    ] {
                        if let Some(value) = block.get(field) {
                            *target = names(value.as_block().ok_or("ship name selector requires a list")?)?.into_iter().collect();
                        }
                    }
                    for (field, target) in [("prefix", &mut group.prefix), ("fallback_name", &mut group.fallback)] {
                        if let Some(value) = block.get(field) {
                            *target = value.as_str().ok_or("ship name format requires a string")?.into();
                        }
                    }
                    if let Some(value) = block.get("unique") {
                        group.unique = names(value.as_block().ok_or("unique ship names require a list")?)?;
                    }
                    if let Some(value) = block.get("ordered") {
                        for entry in &value.as_block().ok_or("ordered ship names require a block")?.items {
                            let index =
                                entry.key.and_then(|s| s.parse::<u32>().ok()).filter(|&n| n > 0).ok_or("invalid ordered ship number")?;
                            let choices = names(entry.value.as_block().ok_or("ordered ship entry requires a list")?)?;
                            if choices.is_empty() || group.ordered.insert(index, choices).is_some() {
                                return Err("empty or duplicate ordered ship entry".into());
                            }
                        }
                    }
                    if let Some(value) = block.get("can_use") {
                        group.can_use = Some(pdx::Script::from_block(
                            value.as_block().ok_or("ship name availability requires a trigger")?,
                            &Default::default(),
                        ));
                    }
                    groups.push((key.to_owned(), group));
                }
                Ok(groups)
            })();
            match result {
                Ok(groups) => {
                    for (key, group) in groups {
                        if let Some(existing) = self.name_groups.get_mut(&key) {
                            if existing.can_use.is_some() && group.can_use.is_some() {
                                existing.alternatives.push(group);
                            } else {
                                self.diagnostic(DiagnosticKind::UnreadableFile, key, "duplicate unconditional ship name group");
                            }
                        } else {
                            self.name_groups.insert(key, group);
                        }
                    }
                }
                Err(error) => self.diagnostic(DiagnosticKind::UnreadableFile, path.display().to_string(), &error),
            }
        }
    }

    pub(super) fn load_hulls(&mut self, dir: &Path) {
        let mut entries: Vec<_> = std::fs::read_dir(dir)
            .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.extension().and_then(|s| s.to_str()) == Some("txt")).collect())
            .unwrap_or_default();
        entries.sort();
        for path in entries {
            let Ok(src) = pdx::read_text(&path) else {
                self.diagnostic(DiagnosticKind::UnreadableFile, path.display().to_string(), "could not read hull file");
                continue;
            };
            let (root, _) = pdx::parse(&src);
            let Some(eqs) = root.get_block("equipments") else { continue };
            for item in &eqs.items {
                let (Some(name), Some(b)) = (item.key, item.value.as_block()) else { continue };
                if self.hulls.contains_key(name) {
                    self.diagnostic(DiagnosticKind::DuplicateHull, name, path.display().to_string());
                    continue;
                }
                let mut slots: Option<BTreeMap<String, SlotDef>> = None;
                if let Some(sb) = b.get_block("module_slots") {
                    let mut map = BTreeMap::new();
                    for s in &sb.items {
                        let Some(slot) = s.key else { continue };
                        match s.value.as_block() {
                            Some(def) => {
                                let cats = def
                                    .get_block("allowed_module_categories")
                                    .map(|c| c.values().filter_map(|v| v.as_str()).map(str::to_owned).collect())
                                    .unwrap_or_default();
                                map.insert(
                                    slot.to_owned(),
                                    SlotDef {
                                        categories: cats,
                                        required: def.get_str("required").is_some_and(|r| r == "yes"),
                                        reference: None,
                                    },
                                );
                            }
                            None => {
                                map.insert(
                                    slot.to_owned(),
                                    SlotDef { reference: s.value.as_str().map(str::to_owned), ..Default::default() },
                                );
                            }
                        }
                    }
                    slots = Some(map);
                }
                let mut default_modules = BTreeMap::new();
                if let Some(dm) = b.get_block("default_modules") {
                    for d in &dm.items {
                        if let (Some(slot), Some(m)) = (d.key, d.value.as_str()) {
                            default_modules.insert(slot.to_owned(), m.to_owned());
                        }
                    }
                }
                let mut resources = BTreeMap::new();
                if let Some(r) = b.get_block("resources") {
                    for item in &r.items {
                        if let (Some(k), Some(v)) = (item.key, item.value.as_i64()) {
                            // Resource counts are small; an out-of-range one saturates instead of wrapping.
                            resources.insert(k.to_owned(), i32::try_from(v).unwrap_or(if v < 0 { i32::MIN } else { i32::MAX }));
                        }
                    }
                }
                self.hulls.insert(
                    name.to_owned(),
                    HullDef {
                        name: name.to_owned(),
                        year: b.get_i64("year").unwrap_or(0),
                        archetype: b.get_str("archetype").map(str::to_owned),
                        parent: b.get_str("parent").map(str::to_owned),
                        is_archetype: b.get_str("is_archetype").is_some(),
                        ship_kind: b.get_str("type").map(str::to_owned),
                        slots,
                        default_modules,
                        stats: stat_map_from_block(b),
                        resources,
                        convert_from: b
                            .get_all("can_convert_from")
                            .filter_map(|v| v.as_block())
                            .flat_map(|list| list.values())
                            .filter_map(|v| v.as_str())
                            .map(str::to_owned)
                            .collect(),
                        module_count_limits: b
                            .get_all("module_count_limit")
                            .filter_map(|v| {
                                let limit = v.as_block()?;
                                let count = limit.items.iter().find(|i| i.key == Some("count"))?;
                                Some(ModuleCountLimit {
                                    category: limit.get_str("category")?.into(),
                                    comparison: count.op,
                                    count: clamp_u32(count.value.as_i64()?),
                                })
                            })
                            .collect(),
                        upgrades: b
                            .get_block("upgrades")
                            .map(|v| v.values().filter_map(|v| v.as_str()).map(str::to_owned).collect())
                            .unwrap_or_default(),
                    },
                );
            }
        }
    }

    pub(super) fn load_modules(&mut self, dir: &Path) {
        let mut entries: Vec<_> = std::fs::read_dir(dir)
            .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.extension().and_then(|s| s.to_str()) == Some("txt")).collect())
            .unwrap_or_default();
        entries.sort();
        for path in entries {
            let Ok(src) = pdx::read_text(&path) else {
                self.diagnostic(DiagnosticKind::UnreadableFile, path.display().to_string(), "could not read module file");
                continue;
            };
            let (root, _) = pdx::parse(&src);
            let Some(mods) = root.get_block("equipment_modules") else { continue };
            for item in &mods.items {
                let (Some(name), Some(b)) = (item.key, item.value.as_block()) else { continue };
                // The file's DLC gate (`limit = { has_dlc = ... }`), not a module.
                if name.eq_ignore_ascii_case("limit") || name.eq_ignore_ascii_case("if") || name.eq_ignore_ascii_case("else") {
                    continue;
                }
                if self.modules.contains_key(name) {
                    self.diagnostic(DiagnosticKind::DuplicateModule, name, path.display().to_string());
                    continue;
                }
                self.modules.insert(
                    name.to_owned(),
                    ModuleDef {
                        name: name.to_owned(),
                        resources: b
                            .get_block("build_cost_resources")
                            .map(|r| r.items.iter().filter_map(|i| Some((i.key?.to_owned(), f64_to_i32(i.value.as_f64()?)))).collect())
                            .unwrap_or_default(),
                        dismantle_cost_ic: f64_to_f32(b.get("dismantle_cost_ic").and_then(|v| v.as_f64()).unwrap_or(0.0)),
                        conversions: b
                            .get_all("can_convert_from")
                            .filter_map(|v| v.as_block())
                            .map(|v| {
                                (
                                    v.get_str("module").map(str::to_owned),
                                    v.get_str("module_category").map(str::to_owned),
                                    f64_to_f32(v.get("convert_cost_ic").and_then(|x| x.as_f64()).unwrap_or(0.0)),
                                )
                            })
                            .collect(),
                        category: b.get_str("category").map(str::to_owned),
                        add_equipment_type: b.get_str("add_equipment_type").map(str::to_owned),
                        allow_equipment_type: b
                            .get_block("allow_equipment_type")
                            .map(|v| v.values().filter_map(|v| v.as_str()).map(str::to_owned).collect())
                            .unwrap_or_else(|| b.get_str("allow_equipment_type").map(|v| vec![v.to_owned()]).unwrap_or_default()),
                        mega_carrier: match b.get_all("mega_carrier").count() {
                            0 => None,
                            1 => b.get("mega_carrier").map(|v| v.as_str().unwrap_or("<invalid>").to_owned()),
                            _ => Some("<duplicate>".into()),
                        },
                        add_stats: b.get_block("add_stats").map(stat_map_from_block).unwrap_or_default(),
                        add_average_stats: b.get_block("add_average_stats").map(stat_map_from_block).unwrap_or_default(),
                        multiply_stats: b.get_block("multiply_stats").map(stat_map_from_block).unwrap_or_default(),
                        parent: b.get_str("parent").map(str::to_owned),
                        forbid_categories: b
                            .get_block("forbid_module_categories")
                            .map(|v| v.values().filter_map(|v| v.as_str()).map(str::to_owned).collect())
                            .unwrap_or_default(),
                        xp_cost: b.get_f64("xp_cost").map(f64_to_f32),
                    },
                );
            }
        }
    }

    pub(super) fn load_upgrades(&mut self, dir: &Path) {
        let mut entries: Vec<_> = std::fs::read_dir(dir)
            .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.extension().and_then(|s| s.to_str()) == Some("txt")).collect())
            .unwrap_or_default();
        entries.sort();
        for path in entries {
            let Ok(source) = pdx::read_text(&path) else {
                continue;
            };
            let (root, _) = pdx::parse(&source);
            let Some(definitions) = root.get_block("upgrades") else {
                continue;
            };
            for item in &definitions.items {
                let (Some(name), Some(block)) = (item.key, item.value.as_block()) else {
                    continue;
                };
                if block.get_str("cost") != Some("naval") {
                    continue;
                }
                let mut deltas = stat_map_from_block(block);
                deltas.remove("max_level");
                let requirements = block
                    .get_block("level_requirements")
                    .map(|b| {
                        b.items
                            .iter()
                            .filter_map(|i| Some((i.key?.parse().ok()?, pdx::Script::from_block(i.value.as_block()?, &Default::default()))))
                            .collect()
                    })
                    .unwrap_or_default();
                self.upgrades.insert(
                    name.into(),
                    NavalUpgradeDef {
                        max_level: clamp_u32(block.get_i64("max_level").unwrap_or(5)),
                        deltas,
                        level_requirements: requirements,
                    },
                );
            }
        }
    }

    pub(super) fn load_classes(&mut self, dir: &Path) {
        let mut entries: Vec<_> = std::fs::read_dir(dir)
            .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.extension().and_then(|s| s.to_str()) == Some("txt")).collect())
            .unwrap_or_default();
        entries.sort();
        for path in entries {
            let Ok(src) = pdx::read_text(&path) else { continue };
            let (root, _) = pdx::parse(&src);
            let Some(sus) = root.get_block("sub_units") else { continue };
            for item in &sus.items {
                let (Some(name), Some(b)) = (item.key, item.value.as_block()) else { continue };
                let categories: Vec<String> = match b.get_block("type") {
                    Some(t) => t.values().filter_map(|v| v.as_str()).map(str::to_owned).collect(),
                    // A few sub-units write `type = x` as a bare scalar.
                    None => b.get_str("type").map(|t| vec![t.to_owned()]).unwrap_or_default(),
                };
                // Only ship classes are catalogued; land sub-units are ignored.
                let is_support_ship = categories.iter().any(|c| c == "support_ship");
                if role_of_categories(&categories) == ShipRole::Other && !is_support_ship {
                    continue;
                }
                let hull_need = b
                    .get_block("need_equipment")
                    .or_else(|| b.get_block("need"))
                    .and_then(|n| n.items.iter().find_map(|i| i.key.map(str::to_owned)));
                self.classes.insert(
                    name.to_owned(),
                    ShipClass {
                        name: name.to_owned(),
                        categories,
                        is_support_ship,
                        hull_need,
                        max_organisation: f64_to_f32(b.get_f64("max_organisation").unwrap_or(0.0)),
                        hit_profile_mult: f64_to_f32(b.get_f64("hit_profile_mult").unwrap_or(1.0)),
                        priority: f64_to_f32(b.get_f64("priority").unwrap_or(0.0)),
                    },
                );
            }
        }
    }

    /// Loads `create_equipment_variant` blocks from `history/countries/*.txt`.
    /// The country tag is the file-name part before ` - `. Vanilla wraps the
    /// variants in `if = { limit = { has_dlc = ... } }` blocks (the MTG and
    /// legacy sets side by side), so the scan is recursive and records each
    /// definition's DLC condition; a limit the loader does not model marks the
    /// variants `unknown`, which [`ShipCatalog::resolve`] refuses (fail
    /// closed). Variants whose `type` is not a known hull are counted as
    /// diagnostics, not loaded (they are the land-equipment variants the rest
    /// of the engine owns).
    pub(super) fn load_country_variants(&mut self, dir: &Path, legacy: bool) -> Result<(), String> {
        let mut entries: Vec<_> = std::fs::read_dir(dir)
            .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.extension().and_then(|s| s.to_str()) == Some("txt")).collect())
            .unwrap_or_default();
        entries.sort();
        for path in entries {
            let Some(tag) = path.file_name().and_then(|n| n.to_str()).and_then(|n| n.split(" - ").next()).map(str::to_owned) else {
                continue;
            };
            if tag.len() != 3 || !tag.bytes().all(|b| b.is_ascii_uppercase()) {
                continue;
            }
            let src = pdx::read_text(&path).map_err(|error| format!("unreadable naval country history {}: {error}", path.display()))?;
            self.load_country_history_text(&tag, &src, &path.display().to_string(), legacy)?;
        }
        Ok(())
    }

    /// Country histories share the lenient parser contract with GameData.
    /// A missing brace in an unrelated effect or an outer EOF wrapper is a
    /// diagnostic; each actual naval design must still be complete on its own.
    pub(super) fn load_country_history_text(&mut self, tag: &str, src: &str, subject: &str, legacy: bool) -> Result<(), String> {
        fn trivia(bytes: &[u8], pos: &mut usize) {
            loop {
                while bytes.get(*pos).is_some_and(u8::is_ascii_whitespace) {
                    *pos += 1;
                }
                if bytes.get(*pos) == Some(&b'#') {
                    while bytes.get(*pos).is_some_and(|&b| b != b'\n') {
                        *pos += 1;
                    }
                } else {
                    return;
                }
            }
        }
        // AST keys borrow their exact source token. Inspect just that effect's
        // balanced source extent, ignoring comments and quoted braces, rather
        // than treating an EOF warning in a parent country block as ship damage.
        fn extent(src: &str, key: &str) -> Result<(usize, usize), String> {
            let bytes = src.as_bytes();
            let offset = key.as_ptr() as usize - src.as_ptr() as usize;
            let quoted = offset > 0 && bytes.get(offset - 1) == Some(&b'"') && bytes.get(offset + key.len()) == Some(&b'"');
            let start = offset - usize::from(quoted);
            let mut pos = offset + key.len() + usize::from(quoted);
            trivia(bytes, &mut pos);
            if bytes.get(pos) != Some(&b'=') {
                return Err("naval design requires an assignment".into());
            }
            pos += 1;
            trivia(bytes, &mut pos);
            if bytes.get(pos) != Some(&b'{') {
                return Err("naval design requires a block".into());
            }
            let mut depth = 0u32;
            while let Some(&byte) = bytes.get(pos) {
                match byte {
                    b'#' => {
                        while bytes.get(pos).is_some_and(|&b| b != b'\n') {
                            pos += 1;
                        }
                        continue;
                    }
                    b'"' => {
                        pos += 1;
                        while let Some(&b) = bytes.get(pos)
                            && b != b'"'
                        {
                            if b == b'\\' {
                                pos += 1;
                            }
                            pos += 1;
                        }
                        if pos >= bytes.len() {
                            return Err("unclosed quoted value in naval design".into());
                        }
                    }
                    b'{' => depth += 1,
                    b'}' => {
                        depth -= 1;
                        if depth == 0 {
                            return Ok((start, pos + 1));
                        }
                    }
                    _ => {}
                }
                pos += 1;
            }
            Err("unclosed naval design or module/upgrade block".into())
        }
        fn naval_block(cat: &ShipCatalog, block: &Block<'_>) -> bool {
            if let Some(h) = block.get_str("type") {
                return cat.is_warship_hull(h)
                    || h.starts_with("ship_hull_")
                    || ["destroyer", "submarine", "battleship", "battle_cruiser", "light_cruiser", "heavy_cruiser", "carrier"]
                        .iter()
                        .any(|prefix| h == *prefix || h.strip_prefix(*prefix).is_some_and(|tail| tail.starts_with('_')));
            }
            block.get_block("modules").is_some_and(|m| {
                m.items
                    .iter()
                    .any(|i| i.value.as_str().is_some_and(|module| module.starts_with("ship_") || cat.modules.contains_key(module)))
            })
        }
        fn validate(cat: &ShipCatalog, src: &str, root: &Block<'_>) -> Result<(), String> {
            for item in &root.items {
                if let (Some(key @ "create_equipment_variant"), Some(block)) = (item.key, item.value.as_block())
                    && naval_block(cat, block)
                {
                    let (start, end) = extent(src, key)?;
                    let (_, warnings) = pdx::parse(&src[start..end]);
                    if !warnings.is_empty() {
                        return Err(format!("naval design parser warnings: {warnings:?}"));
                    }
                    if item.op != pdx::Op::Eq || block.get_str("type").is_none_or(str::is_empty) {
                        return Err("naval design requires a concrete type".into());
                    }
                    if block.get("name").is_some_and(|v| v.as_str().is_none_or(str::is_empty)) {
                        return Err("invalid explicit naval name".into());
                    }
                    if block.get("parent_version").is_some_and(|v| v.as_str().is_none_or(|s| s.parse::<u32>().is_err())) {
                        return Err("invalid naval parent_version".into());
                    }
                    for field in ["name_group", "design_team"] {
                        if block.get(field).is_some_and(|v| v.as_str().is_none_or(str::is_empty)) {
                            return Err(format!("invalid naval {field}"));
                        }
                    }
                    if block.get("allow_without_tech").is_some_and(|v| !matches!(v.as_str(), Some("yes" | "no"))) {
                        return Err("naval allow_without_tech requires yes or no".into());
                    }
                    for field in ["modules", "upgrades"] {
                        if let Some(value) = block.get(field) {
                            let patch = value.as_block().ok_or_else(|| format!("naval {field} requires a block"))?;
                            for entry in &patch.items {
                                if entry.op != pdx::Op::Eq
                                    || entry.key.is_none_or(str::is_empty)
                                    || entry.value.as_str().is_none_or(str::is_empty)
                                    || field == "upgrades" && entry.value.as_str().is_none_or(|v| v.parse::<u32>().is_err())
                                {
                                    return Err(format!("invalid naval {field} entry"));
                                }
                            }
                        }
                    }
                }
                if let Some(block) = item.value.as_block() {
                    validate(cat, src, block)?;
                }
            }
            Ok(())
        }
        // A shipped history ends after the second complete conditional in
        // the 1939 wrapper. Never repair a truncated child or a different file.
        let repaired;
        let src = if legacy
            && tag == "NOR"
            && let (parsed, warnings) = pdx::parse(src)
            && let [warning] = warnings.as_slice()
            && warning.msg == "unclosed block at end of file"
            && let Some(last) = parsed.items.last()
            && last.key == Some("1939.1.1")
            && let Some(date) = last.value.as_block()
            && date.items.len() == 2
            && date.items.iter().all(|item| item.key == Some("if") && item.key.is_some_and(|key| extent(src, key).is_ok()))
        {
            repaired = format!("{src}\n}}");
            &repaired
        } else {
            src
        };
        let (root, warnings) = pdx::parse(src);
        validate(self, src, &root).map_err(|error| format!("malformed naval design in {subject}: {error}"))?;
        if self.histories.contains_key(tag) {
            return Err(format!("multiple country history programs for {tag}; execution order is not established"));
        }
        for warning in warnings {
            let detail = format!("line {}: {}; individually parsed naval design blocks remain complete", warning.line, warning.msg);
            eprintln!("naval catalog country history {subject}: {detail}");
            self.diagnostic(DiagnosticKind::CountryHistoryParseWarning, subject, detail);
        }
        self.histories.insert(tag.into(), pdx::Script::from_block(&root, &Default::default()));
        Self::scan_variant_block(&root, &VariantCondition::ALWAYS, tag, self);
        Ok(())
    }

    /// Recursively collects `create_equipment_variant` blocks, tracking the
    /// `if = { limit = { has_dlc = ... } }` context. `else` inherits the
    /// negated condition of the `if` before it; an unmodelled limit (or an
    /// `else` without a modelled `if`) marks everything inside unknown.
    pub(super) fn scan_variant_block(b: &Block, cond: &VariantCondition, tag: &str, cat: &mut ShipCatalog) {
        let mut last_if: Option<VariantCondition> = None;
        for item in &b.items {
            match item.key {
                Some("create_equipment_variant") => {
                    let Some(vb) = item.value.as_block() else { continue };
                    let Some(hull) = vb.get_str("type") else {
                        continue;
                    };
                    let Some(name) = vb.get_str("name") else {
                        if cat.is_warship_hull(hull) {
                            cat.diagnostic(DiagnosticKind::UnnamedNavalVariant,format!("{tag}/{hull}"),
                                "name omitted; original generated name unavailable; execution retains the version and fit for parent inheritance");
                        }
                        continue;
                    };
                    if !cat.hulls.contains_key(hull) {
                        if hull.starts_with("ship_hull") {
                            cat.diagnostic(DiagnosticKind::VariantOnUnknownHull, format!("{tag}/{name}"), hull);
                        }
                        continue;
                    }
                    let mut modules = BTreeMap::new();
                    if let Some(mb) = vb.get_block("modules") {
                        for m in &mb.items {
                            if let (Some(slot), Some(module)) = (m.key, m.value.as_str()) {
                                modules.insert(slot.to_owned(), module.to_owned());
                            }
                        }
                    }
                    let key = (tag.to_owned(), hull.to_owned(), name.to_owned());
                    let duplicate = cat.variants.get(&key).is_some_and(|list| list.iter().any(|v| v.condition == *cond));
                    if duplicate {
                        // Vanilla lets a later definition replace the earlier
                        // one; the diagnostic records that this happened.
                        cat.diagnostic(DiagnosticKind::DuplicateVariant, format!("{tag}/{name}"), hull);
                    }
                    let list = cat.variants.entry(key).or_default();
                    let replacement = NamedVariant {
                        owner: tag.to_owned(),
                        hull: hull.to_owned(),
                        name: name.to_owned(),
                        parent_version: clamp_u32(vb.get_i64("parent_version").unwrap_or(0)),
                        version: 0,
                        execution_index: 0,
                        design_team: vb.get_str("design_team").map(str::to_owned),
                        allow_without_tech: vb.get_str("allow_without_tech") == Some("yes"),
                        modules,
                        upgrades: vb
                            .get_block("upgrades")
                            .map(|b| b.items.iter().filter_map(|i| Some((i.key?.to_owned(), clamp_u32(i.value.as_i64()?)))).collect())
                            .unwrap_or_default(),
                        obsolete: vb.get_str("obsolete").is_some_and(|o| o == "yes"),
                        name_group: vb.get_str("name_group").map(str::to_owned),
                        condition: cond.clone(),
                    };
                    match list.iter_mut().find(|v| v.condition == *cond) {
                        Some(slot) => *slot = replacement,
                        None => list.push(replacement),
                    }
                }
                Some(k) if k.eq_ignore_ascii_case("if") => {
                    let Some(ib) = item.value.as_block() else { continue };
                    let sub_cond =
                        ib.get_block("limit").and_then(parse_dlc_limit).map_or_else(VariantCondition::unknown, VariantCondition::of);
                    Self::scan_variant_block(ib, &sub_cond, tag, cat);
                    last_if = Some(sub_cond);
                }
                Some(k) if k.eq_ignore_ascii_case("else") => {
                    if let Some(eb) = item.value.as_block() {
                        // `else` of a single-term `if` is the negation; of a
                        // conjunction it is a disjunction we do not model.
                        let sub_cond = match last_if.as_ref().and_then(|c| c.dlc.as_deref()) {
                            Some([(name, negated)]) => VariantCondition::of(vec![(name.clone(), !negated)]),
                            _ => VariantCondition::unknown(),
                        };
                        Self::scan_variant_block(eb, &sub_cond, tag, cat);
                    }
                }
                _ => {
                    if let Some(b2) = item.value.as_block() {
                        Self::scan_variant_block(b2, cond, tag, cat);
                    }
                }
            }
        }
    }
}

/// The only limits the variant loader models: `has_dlc = "X"` and
/// `not = { has_dlc = "X" }`. Anything else yields `None` ??the variants
/// behind it become `unknown` and never activate.
pub(super) fn parse_dlc_limit(limit: &Block) -> Option<Vec<(String, bool)>> {
    // The data writes both `not =` and `NOT =`; compare keys case-insensitively.
    let is = |k: Option<&str>, want: &str| k.is_some_and(|k| k.eq_ignore_ascii_case(want));
    let mut terms = Vec::new();
    for item in &limit.items {
        if is(item.key, "has_dlc") {
            let name = item.value.as_str()?;
            terms.push((name.to_owned(), false));
        } else if is(item.key, "not") {
            let nb = item.value.as_block()?;
            if let [only] = nb.items.as_slice()
                && is(only.key, "has_dlc")
            {
                let name = only.value.as_str()?;
                terms.push((name.to_owned(), true));
            } else {
                return None;
            }
        } else {
            return None;
        }
    }
    Some(terms)
}
