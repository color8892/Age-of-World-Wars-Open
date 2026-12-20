//! Pure naval drafts, eligibility and exact backend submission previews for front ends.
use crate::model::designers::DesignerRules;
use crate::view::naval_designer::*;
use aoww_commands::Command;
use aoww_navy::naval_ship_catalog::{DesignIssue, ResolvedDesign};
use aoww_types::CountryId;
use aoww_world::World;
use std::collections::BTreeSet;

pub struct NavalDesignerQueries<'a, R> {
    rules: std::marker::PhantomData<R>,
    world: &'a World,
    owner: u16,
}

/// Shared semantic refusals; the GUI never parses engine state itself.
pub fn error_key(error: &str) -> &'static str {
    if error.starts_with("ENGINE_") {
        return "ENGINE_NAVAL_UNAVAILABLE";
    }
    if error.contains("experience") {
        "ENGINE_NAVAL_XP_LOW"
    } else if error.contains("name required") {
        "ENGINE_TANK_NAME_EMPTY"
    } else if error.contains("reserved") {
        "ENGINE_TANK_DUPLICATE"
    } else if error.contains("technology") || error.contains("level requirement") {
        "ENGINE_TANK_LOCKED"
    } else if error.contains("RequiredSlot") {
        "ENGINE_TANK_INCOMPLETE"
    } else if error.contains("MIO") {
        "ENGINE_NAVAL_MIO_UNAVAILABLE"
    } else if error.contains("module editing is not enabled") {
        "ENGINE_NAVAL_MTG_REQUIRED"
    } else if error.contains("retired") || error.contains("source") || error.contains("inactive") || error.contains("history") {
        "ENGINE_NAVAL_UNAVAILABLE"
    } else {
        "ENGINE_TANK_INVALID"
    }
}

impl<'a, R: DesignerRules> NavalDesignerQueries<'a, R> {
    pub fn new(world: &'a World, owner: u16) -> Self {
        Self { world, owner, rules: std::marker::PhantomData }
    }
    pub fn modular(&self) -> bool {
        self.world.st.installed_dlcs.contains("Man the Guns")
    }
    pub fn navy_experience(&self) -> i32 {
        self.world.experience.navy_experience.get(self.owner as usize).copied().unwrap_or(0)
    }
    pub fn obsolete_toggle(&self, draft: &NavalDraft) -> Option<(Command, bool)> {
        if !self.alive() {
            return None;
        }
        let source = draft.source.as_deref()?;
        let d =
            self.world.naval.designs.get(self.owner as usize)?.iter().find(|d| !d.retired && d.hull == draft.hull && d.name == source)?;
        Some((
            Command::AirNavy(aoww_commands::AirNavyCommand::SetNavalDesignObsolete {
                owner: CountryId(self.owner),
                design: d.id,
                obsolete: !d.obsolete,
            }),
            d.obsolete,
        ))
    }
    fn alive(&self) -> bool {
        self.world.alive.get(self.owner as usize).copied().unwrap_or(false)
    }
    pub fn hulls(&self) -> Vec<NavalHullChoice> {
        if !self.alive() {
            return Vec::new();
        }
        self.world
            .st
            .naval_catalog
            .hulls
            .iter()
            .filter(|(h, d)| !d.is_archetype && self.world.st.naval_catalog.is_warship_hull(h))
            .map(|(h, _)| NavalHullChoice {
                hull: h.clone(),
                unlocked: aoww_sim_economy::equipment_designs::design_type_unlocked(self.world, aoww_types::CountryId(self.owner), h),
            })
            .collect()
    }
    fn unique_name(&self, hull: &str, prefix: &str) -> String {
        let c = self.owner as usize;
        (1..)
            .map(|n| format!("{prefix} {n}"))
            .find(|name| {
                self.world.naval.designs.get(c).is_none_or(|ds| ds.iter().all(|d| d.hull != hull || d.name != *name))
                    && self.world.naval.historical_designs.get(c).is_none_or(|ds| ds.iter().all(|d| d.hull != hull || d.name != *name))
                    && self
                        .world
                        .st
                        .tags
                        .get(c)
                        .is_none_or(|tag| !self.world.st.naval_catalog.variants.contains_key(&(tag.clone(), hull.into(), name.clone())))
            })
            .unwrap_or_else(|| format!("{prefix} 1"))
    }
    pub fn open(&self) -> NavalDraft {
        let hulls = self.hulls();
        hulls
            .iter()
            .find(|h| h.unlocked)
            .or(hulls.first())
            .map(|h| NavalDraft { hull: h.hull.clone(), name: self.unique_name(&h.hull, "Naval design"), ..Default::default() })
            .unwrap_or_default()
    }
    pub fn hull_choice(&self, hull: &str) -> Result<NavalDraft, String> {
        let choice = self.hulls().into_iter().find(|h| h.hull == hull).ok_or("ENGINE_NAVAL_UNAVAILABLE")?;
        if !choice.unlocked {
            return Err("ENGINE_TANK_LOCKED".into());
        }
        Ok(NavalDraft { hull: hull.into(), name: self.unique_name(hull, "Naval design"), ..Default::default() })
    }
    pub fn bases(&self) -> Vec<NavalBaseChoice> {
        if !self.alive() {
            return Vec::new();
        }
        let c = self.owner as usize;
        let mut keys = BTreeSet::new();
        for d in self.world.naval.designs.get(c).into_iter().flatten().filter(|d| !d.retired) {
            keys.insert((d.hull.clone(), d.name.clone()));
        }
        for d in self.world.naval.historical_designs.get(c).into_iter().flatten().filter(|d| !d.pending && !d.retired && !d.name.is_empty())
        {
            keys.insert((d.hull.clone(), d.name.clone()));
        }
        // Older worlds without executed-history records still have their DLC-gated catalog namespace.
        if self.world.naval.history_start_day.is_none()
            && let Some(owner_tag) = self.world.st.tags.get(c)
        {
            for (tag, hull, name) in self.world.st.naval_catalog.variants.keys().filter(|(tag, _, _)| tag == owner_tag) {
                let _ = tag;
                keys.insert((hull.clone(), name.clone()));
            }
        }
        keys.into_iter()
            .filter(|(h, n)| {
                self.world.st.naval_catalog.is_warship_hull(h)
                    && aoww_sim_naval_air::naval_construction::naming_history::frozen_naval_design_snapshot(
                        self.world,
                        R::naval_air(),
                        self.owner,
                        h,
                        Some(n),
                    )
                    .is_ok_and(|(d, _)| d.dangling_variant.is_none())
            })
            .map(|(hull, name)| NavalBaseChoice { hull, name })
            .collect()
    }
    pub fn parent_choice(&self, hull: &str, name: &str) -> Result<NavalDraft, String> {
        if !self.bases().iter().any(|b| b.hull == hull && b.name == name) {
            return Err("ENGINE_NAVAL_UNAVAILABLE".into());
        }
        let (_, snapshot) = aoww_sim_naval_air::naval_construction::naming_history::frozen_naval_design_snapshot(
            self.world,
            R::naval_air(),
            self.owner,
            hull,
            Some(name),
        )
        .map_err(|e| error_key(&e).to_owned())?;
        let mut draft =
            NavalDraft { hull: hull.into(), source: Some(name.into()), name: self.unique_name(hull, name), ..Default::default() };
        // A native parent automatically keeps its currently available organization. The
        // existing license backend separately inherits a foreign frozen snapshot on None.
        draft.mio = snapshot
            .design_org
            .and_then(|org| self.world.st.mio.organizations.get(org as usize))
            .map(|org| org.token.clone())
            .filter(|token| self.mios(&draft).iter().any(|m| &m.token == token));
        Ok(draft)
    }
    fn fit(&self, draft: &NavalDraft) -> Result<ResolvedDesign, String> {
        if !self.alive() {
            return Err("ENGINE_NAVAL_UNAVAILABLE".into());
        }
        if draft.source.as_deref().is_some_and(|source| !self.bases().iter().any(|b| b.hull == draft.hull && b.name == source)) {
            return Err("ENGINE_NAVAL_UNAVAILABLE".into());
        }
        let tag = self.world.st.tags.get(self.owner as usize).ok_or("ENGINE_NAVAL_UNAVAILABLE")?;
        let source =
            aoww_sim_naval_air::naval_construction::designs::resolve_naval_reference(self.world, tag, &draft.hull, draft.source.as_deref())
                .map_err(|e| error_key(&e.to_string()).to_owned())?;
        let mut modules = source.modules;
        modules.extend(draft.modules.clone());
        let mut upgrades = source.upgrades;
        for (name, &level) in &draft.upgrades {
            if level == 0 {
                upgrades.remove(name);
            } else {
                upgrades.insert(name.clone(), level);
            }
        }
        self.world.st.naval_catalog.compose_design(&draft.hull, &modules, &upgrades, false).map_err(|_| "ENGINE_TANK_INVALID".into())
    }
    pub fn slots(&self, draft: &NavalDraft) -> Vec<NavalSlotChoice> {
        let fit = self.fit(draft).ok();
        self.world
            .st
            .naval_catalog
            .effective_slots(&draft.hull)
            .ok()
            .into_iter()
            .flatten()
            .map(|(slot, rule)| {
                let module = fit.as_ref().and_then(|f| f.modules.get(&slot)).cloned();
                NavalSlotChoice { slot, required: rule.required, module }
            })
            .collect()
    }
    pub fn candidates(&self, draft: &NavalDraft, slot: &str) -> Vec<NavalModuleChoice> {
        if !self.modular() {
            return Vec::new();
        }
        let Ok(slots) = self.world.st.naval_catalog.effective_slots(&draft.hull) else {
            return Vec::new();
        };
        let Some(rule) = slots.get(slot) else {
            return Vec::new();
        };
        let mut names = vec!["empty".to_owned()];
        names.extend(
            self.world
                .st
                .naval_catalog
                .modules
                .iter()
                .filter(|(_, m)| m.category.as_ref().is_some_and(|c| rule.categories.contains(c)))
                .map(|(n, _)| n.clone()),
        );
        names.into_iter().map(|module| {
            let unlocked=module=="empty"||self.world.research.researched.get(self.owner as usize).is_some_and(|r|self.world.st.tech.module_unlocked(r,&module));
            let mut candidate=draft.clone();candidate.modules.insert(slot.into(),module.clone());
            let compatible=self.fit(&candidate).is_ok_and(|f|self.world.st.naval_catalog.validate_fit(&draft.hull,&f.modules,&f.upgrades).iter().all(|issue|
                matches!(issue,DesignIssue::RequiredSlot(_)) || matches!(issue,DesignIssue::ModuleCount{actual,limit,comparison:aoww_script::Op::Gt|aoww_script::Op::Ge|aoww_script::Op::Eq|aoww_script::Op::EqEq,..} if actual<limit)));
            NavalModuleChoice {module,unlocked,compatible}
        }).collect()
    }
    pub fn set_module(&self, draft: &mut NavalDraft, slot: &str, module: &str) -> Result<(), String> {
        let candidate = self.candidates(draft, slot).into_iter().find(|m| m.module == module).ok_or("ENGINE_NAVAL_UNAVAILABLE")?;
        if !candidate.unlocked {
            return Err("ENGINE_TANK_LOCKED".into());
        }
        if !candidate.compatible {
            return Err("ENGINE_TANK_INVALID".into());
        }
        draft.modules.insert(slot.into(), module.into());
        Ok(())
    }
    pub fn mios(&self, draft: &NavalDraft) -> Vec<NavalMioChoice> {
        let Ok(fit) = self.fit(draft) else {
            return Vec::new();
        };
        let categories = aoww_sim_naval_air::naval_construction::work_orders::naval_mio_categories(self.world, &fit);
        self.world
            .production
            .mio
            .mios
            .iter()
            .enumerate()
            .filter(|(i, _)| {
                aoww_sim_economy::mio::mio_can_design_model(
                    self.world,
                    R::economy(),
                    aoww_types::CountryId(self.owner),
                    &draft.hull,
                    &categories,
                    aoww_types::cast::to_u32(*i),
                )
            })
            .filter_map(|(_, m)| self.world.st.mio.organizations.get(m.org as usize))
            .map(|d| NavalMioChoice { token: d.token.clone(), name: d.name.clone().unwrap_or_else(|| d.token.clone()) })
            .collect()
    }
    fn mio_index(&self, draft: &NavalDraft) -> Result<Option<u32>, String> {
        let Some(token) = draft.mio.as_deref() else {
            return Ok(None);
        };
        if !self.mios(draft).iter().any(|m| m.token == token) {
            return Err("ENGINE_NAVAL_MIO_UNAVAILABLE".into());
        }
        self.world
            .production
            .mio
            .mios
            .iter()
            .position(|m| m.country == self.owner && self.world.st.mio.organizations.get(m.org as usize).is_some_and(|d| d.token == token))
            .map(|i| Some(aoww_types::cast::to_u32(i)))
            .ok_or_else(|| "ENGINE_NAVAL_MIO_UNAVAILABLE".into())
    }
    pub fn select_mio(&self, draft: &mut NavalDraft, token: Option<&str>) -> Result<(), String> {
        if token.is_some_and(|t| !self.mios(draft).iter().any(|m| m.token == t)) {
            return Err("ENGINE_NAVAL_MIO_UNAVAILABLE".into());
        }
        draft.mio = token.map(str::to_owned);
        Ok(())
    }
    pub fn mio_label(&self, draft: &NavalDraft) -> Option<String> {
        if let Some(token) = draft.mio.as_deref() {
            return self.mios(draft).into_iter().find(|m| m.token == token).map(|m| m.name);
        }
        // The engine's foreign license inheritance may still publish a frozen organization.
        self.preview_design(draft)
            .ok()
            .and_then(|(d, _, _)| d.snapshot.design_org)
            .and_then(|org| self.world.st.mio.organizations.get(org as usize))
            .map(|d| d.name.clone().unwrap_or_else(|| d.token.clone()))
    }
    fn preview_design(&self, draft: &NavalDraft) -> Result<(aoww_economy::naval_designs::NavalDesign, ResolvedDesign, i32), String> {
        let mio = self.mio_index(draft)?;
        if draft.source.as_deref().is_some_and(|source| !self.bases().iter().any(|b| b.hull == draft.hull && b.name == source)) {
            return Err("ENGINE_NAVAL_UNAVAILABLE".into());
        }
        aoww_sim_naval_air::naval_construction::designs::preview_naval_design(
            self.world,
            R::naval_air(),
            CountryId(self.owner),
            &draft.hull,
            &draft.name,
            draft.source.as_deref(),
            &draft.modules,
            &draft.upgrades,
            mio,
        )
        .map_err(|e| error_key(&e.to_string()).to_owned())
    }
    pub fn preview(&self, draft: &NavalDraft) -> NavalPreview {
        let navy_experience = self.navy_experience();
        match self.preview_design(draft) {
            Ok((design, fit, xp)) => {
                let factor = (1.0 + design.snapshot.combined_bonus().get("resources").copied().unwrap_or(0.0)).max(0.0);
                let resources = self
                    .world
                    .st
                    .naval_catalog
                    .design_resources(&fit)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|(k, v)| (k, v as f64 * factor))
                    .collect();
                NavalPreview {
                    stats: Some(fit.stats),
                    resources,
                    xp_cost: Some(xp),
                    navy_experience,
                    blocker: (xp > navy_experience).then(|| "ENGINE_NAVAL_XP_LOW".into()),
                }
            }
            Err(blocker) => {
                let fit = self.fit(draft).ok();
                let resources = fit
                    .as_ref()
                    .and_then(|f| self.world.st.naval_catalog.design_resources(f).ok())
                    .unwrap_or_default()
                    .into_iter()
                    .map(|(k, v)| (k, v as f64))
                    .collect();
                NavalPreview { stats: fit.map(|f| f.stats), resources, xp_cost: None, navy_experience, blocker: Some(blocker) }
            }
        }
    }
    pub fn command(&self, draft: &NavalDraft) -> Result<Command, String> {
        let (_, _, xp) = self.preview_design(draft)?;
        if self.navy_experience() < xp {
            return Err("ENGINE_NAVAL_XP_LOW".into());
        }
        Ok(Command::AirNavy(aoww_commands::AirNavyCommand::CreateNavalDesign {
            owner: CountryId(self.owner),
            hull: draft.hull.clone(),
            name: draft.name.trim().into(),
            source: draft.source.clone(),
            modules: draft.modules.clone(),
            upgrades: draft.upgrades.clone(),
            mio: self.mio_index(draft)?,
        }))
    }
    pub fn upgrades(&self, draft: &NavalDraft) -> Vec<NavalUpgradeChoice> {
        if self.modular() {
            return Vec::new();
        }
        let Ok(fit) = self.fit(draft) else {
            return Vec::new();
        };
        self.world
            .st
            .naval_catalog
            .allowed_upgrades(&draft.hull)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|token| {
                let def = self.world.st.naval_catalog.upgrades.get(&token)?;
                let level = fit.upgrades.get(&token).copied().unwrap_or(0);
                let can_raise = level < def.max_level
                    && def
                        .level_requirements
                        .range(..=level.saturating_add(1))
                        .all(|(_, condition)| R::trigger(self.world, condition, self.owner) == Some(true));
                Some(NavalUpgradeChoice { token, level, maximum: def.max_level, can_raise })
            })
            .collect()
    }
    pub fn upgrade(&self, draft: &mut NavalDraft, token: &str, delta: i32) -> Result<(), String> {
        let row = self.upgrades(draft).into_iter().find(|r| r.token == token).ok_or("ENGINE_NAVAL_UNAVAILABLE")?;
        if delta > 0 && !row.can_raise {
            return Err("ENGINE_TANK_LOCKED".into());
        }
        let level = row.level.saturating_add_signed(delta).min(row.maximum);
        draft.upgrades.insert(token.into(), level);
        Ok(())
    }
}
