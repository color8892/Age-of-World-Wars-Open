use super::{
    DesignerQueries, DivisionDesignerStats, DivisionKind, DivisionRefitPreview, DivisionTemplate, SUPPORT_NAMES, SupportChoice, UnitData,
};

/// Division edits deliberately read the same snapshot/catalog inputs as their caller.
/// Only saved model policies need the optional live scoped service.
pub struct DivisionDesignerQueries<'a, R> {
    units: &'a UnitData,
    templates: &'a [DivisionTemplate],
    defines: &'a aoww_data::defines::Defines,
    army_experience: i32,
    tech: &'a aoww_data::tech::TechData,
    researched: &'a [bool],
    live: Option<DesignerQueries<'a, R>>,
}

impl<'a, R: super::DesignerRules> DivisionDesignerQueries<'a, R> {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        units: &'a UnitData,
        templates: &'a [DivisionTemplate],
        defines: &'a aoww_data::defines::Defines,
        army_experience: i32,
        tech: &'a aoww_data::tech::TechData,
        researched: &'a [bool],
        live: Option<DesignerQueries<'a, R>>,
    ) -> Self {
        Self { units, templates, defines, army_experience, tech, researched, live }
    }
    pub fn live(&self) -> Option<&DesignerQueries<'a, R>> {
        self.live.as_ref()
    }
    pub fn refit_preview(&self, draft: &DivisionTemplate, source: Option<u8>) -> Option<DivisionRefitPreview> {
        self.live.as_ref()?.division_refit_preview(source?, draft)
    }
    pub fn original(&self, source: Option<u8>) -> DivisionTemplate {
        division_reset(source.and_then(|i| self.templates.get(i as usize)))
    }
    pub fn grid(&self, draft: &DivisionTemplate) -> Result<DivisionTemplate, String> {
        division_grid(draft, self.units)
    }
    pub fn line_candidate(
        &self,
        draft: &DivisionTemplate,
        source: Option<u8>,
        cell: Option<usize>,
        code: usize,
    ) -> Result<DivisionTemplate, &'static str> {
        let candidate = division_line_candidate(draft, source, cell, code, self.units, self.templates, self.tech, self.researched)?;
        let empty = Default::default();
        let dlcs = self.live.as_ref().map_or(&empty, |queries| &queries.world.st.installed_dlcs);
        if candidate
            .newly_unavailable_subunit(self.templates, source.map(usize::from), self.tech, self.researched, self.units, dlcs)
            .is_some()
        {
            return Err("ENGINE_DESIGNER_LINE_LOCKED");
        }
        Ok(candidate)
    }
    pub fn equipment_needs(&self, draft: &DivisionTemplate) -> Vec<(String, i64)> {
        division_equipment_needs(draft, self.units)
    }
    pub fn support_choice(&self, draft: &DivisionTemplate, source: Option<u8>, index: usize) -> SupportChoice {
        let enabled = division_support_enabled(draft, index);
        let retained =
            source.and_then(|i| self.templates.get(i as usize)).is_some_and(|original| division_support_enabled(original, index));
        let unlocked = retained
            || SUPPORT_NAMES.get(index).and_then(|name| self.units.get(name)).is_some_and(|unit| {
                let empty = Default::default();
                let dlcs = self.live.as_ref().map_or(&empty, |queries| &queries.world.st.installed_dlcs);
                if draft.is_army_hq {
                    unit.hq_template_available(self.tech, self.researched, dlcs)
                } else {
                    unit.ordinary_template_available(self.tech, self.researched, dlcs)
                }
            });
        let compatible = division_support_compatible_native(draft, index, self.units);
        let allowed = enabled || (unlocked && compatible && draft.support_slots_used() < DivisionTemplate::SUPPORT_SLOTS);
        SupportChoice { enabled, unlocked, compatible, allowed }
    }
    pub fn stats(&self, draft: &DivisionTemplate, source: Option<u8>) -> DivisionDesignerStats {
        DivisionDesignerStats {
            equipment: draft.equipment_costs_from(self.units),
            manpower: draft.manpower_cost_from(self.units),
            training_days: draft.training_days(self.units),
            xp_cost: draft.save_xp_cost(self.templates, source.map(usize::from), self.defines).unwrap_or(0),
            army_experience: self.army_experience,
        }
    }
}

pub fn division_reset(original: Option<&DivisionTemplate>) -> DivisionTemplate {
    original.cloned().unwrap_or_else(DivisionTemplate::standard_infantry)
}
pub fn division_grid(draft: &DivisionTemplate, units: &UnitData) -> Result<DivisionTemplate, String> {
    let mut t = draft.clone();
    t.materialize_layout(units)?;
    Ok(t)
}

#[allow(clippy::too_many_arguments)]
pub fn division_line_candidate(
    draft: &DivisionTemplate,
    source: Option<u8>,
    line_cell: Option<usize>,
    code: usize,
    units: &UnitData,
    templates: &[DivisionTemplate],
    tech: &aoww_data::tech::TechData,
    researched: &[bool],
) -> Result<DivisionTemplate, &'static str> {
    let cell = line_cell.filter(|&c| c < 25).ok_or("ENGINE_DESIGNER_PICK_CELL")?;
    let name = DivisionTemplate::LINE_NAMES.get(code).ok_or("ENGINE_DESIGNER_LINE_MISSING")?;
    if code > 0 && units.get(name).is_none() {
        return Err("ENGINE_DESIGNER_LINE_MISSING");
    }
    let mut candidate = division_grid(draft, units).map_err(|_| "ENGINE_DESIGNER_GRID_UNAVAILABLE")?;
    candidate
        .set_layout_cells(&[(cell / 5, cell % 5, name)], units)
        .map_err(|e| if e == "template needs a line battalion" { "ENGINE_DESIGNER_LAST_LINE" } else { "ENGINE_DESIGNER_COLUMN_GROUP" })?;
    if candidate.newly_locked_subunit(templates, source.map(usize::from), tech, researched).is_some() {
        return Err("ENGINE_DESIGNER_LINE_LOCKED");
    }
    Ok(candidate)
}

/// Named battalion and support counts used in the division designer summary.
pub fn division_subunits(draft: &DivisionTemplate) -> [(&'static str, u32); DivisionTemplate::SUBUNIT_COUNT] {
    draft.sub_units()
}

pub fn division_equipment_needs(draft: &DivisionTemplate, units: &UnitData) -> Vec<(String, i64)> {
    let mut needs = std::collections::BTreeMap::new();
    for (name, count) in draft.sub_units().into_iter().filter(|&(_, n)| n > 0) {
        if let Some(unit) = units.get(name) {
            for (equipment, &amount) in &unit.need {
                *needs.entry(equipment.clone()).or_insert(0) += count as i64 * amount as i64;
            }
        }
    }
    needs.into_iter().filter(|&(_, n)| n > 0).collect()
}

pub fn division_adjust(draft: &mut DivisionTemplate, index: usize, delta: i8) {
    // Aggregate counters cannot represent special battalions or mixed armour cells.
    if !draft.line_layout.is_empty() {
        return;
    }
    let count = match index {
        0 => &mut draft.infantry_battalions,
        1 => &mut draft.cavalry_battalions,
        2 => &mut draft.artillery_battalions,
        3 => &mut draft.tank_battalions,
        4 => &mut draft.motorized_battalions,
        _ => return,
    };
    *count = aoww_types::cast::to_u8((*count as i16 + delta as i16).clamp(0, 25));
    draft.kind = if draft.tank_battalions > 0 {
        DivisionKind::Armor
    } else if draft.motorized_battalions > draft.infantry_battalions {
        DivisionKind::Motorized
    } else if draft.cavalry_battalions > draft.infantry_battalions {
        DivisionKind::Cavalry
    } else {
        DivisionKind::Infantry
    };
}

pub fn division_support_enabled(draft: &DivisionTemplate, index: usize) -> bool {
    match index {
        0 => draft.support_artillery,
        1 => draft.engineer,
        2 => draft.recon,
        3..=67 => SUPPORT_NAMES.get(index).is_some_and(|name| draft.has_extra_support(name)),
        _ => false,
    }
}

pub fn division_support_unlocked(
    source: Option<u8>,
    index: usize,
    templates: &[DivisionTemplate],
    tech: &aoww_data::tech::TechData,
    researched: &[bool],
) -> bool {
    let Some(&name) = SUPPORT_NAMES.get(index) else {
        return false;
    };
    let held = |t: &DivisionTemplate| t.sub_units().iter().any(|&(n, count)| n == name && count > 0);
    tech.subunit_unlocked(researched, name)
        || match source {
            Some(i) => templates.get(i as usize).is_some_and(held),
            None => templates.iter().any(held),
        }
}

pub fn division_toggle_support(draft: &mut DivisionTemplate, index: usize) -> bool {
    if index >= SUPPORT_NAMES.len()
        || (!division_support_enabled(draft, index) && draft.support_slots_used() >= DivisionTemplate::SUPPORT_SLOTS)
    {
        return false;
    }
    if !division_support_enabled(draft, index) && !division_support_compatible(draft, index) {
        return false;
    }
    match index {
        0 => draft.support_artillery = !draft.support_artillery,
        1 => draft.engineer = !draft.engineer,
        2 => draft.recon = !draft.recon,
        _ => {
            let Some(&name) = SUPPORT_NAMES.get(index) else {
                return false;
            };
            let enabled = !division_support_enabled(draft, index);
            if draft.set_extra_support_named(name, enabled).is_err() {
                return false;
            }
        }
    }
    true
}

fn division_support_compatible(draft: &DivisionTemplate, index: usize) -> bool {
    match index {
        2 => !draft.has_extra_support("mot_recon") && !draft.has_extra_support("light_tank_recon"),
        11 => !draft.recon && !draft.has_extra_support("light_tank_recon"),
        12 => !draft.recon && !draft.has_extra_support("mot_recon"),
        _ => true,
    }
}
pub fn division_support_compatible_native(draft: &DivisionTemplate, index: usize, units: &UnitData) -> bool {
    let Some(&name) = SUPPORT_NAMES.get(index) else {
        return false;
    };
    let Some(candidate) = units.get(name) else {
        return false;
    };
    if division_support_enabled(draft, index) {
        return true;
    }
    draft
        .sub_units()
        .into_iter()
        .filter(|(_, count)| *count > 0)
        .filter_map(|(name, _)| units.get(name))
        .filter(|unit| unit.is_support)
        .all(|unit| unit.same_support_types.iter().all(|group| !candidate.same_support_types.contains(group)))
}

pub fn division_valid(draft: &DivisionTemplate) -> bool {
    !draft.name.trim().is_empty()
        && draft.support_slots_used() <= DivisionTemplate::SUPPORT_SLOTS
        && draft.support_selection_valid()
        && draft.layout_consistent()
        && draft.sub_units().iter().any(|&(name, count)| count > 0 && !SUPPORT_NAMES.contains(&name))
}

pub fn division_set_priority(draft: &mut DivisionTemplate, index: u8) {
    draft.priority = index.min(DivisionTemplate::PRIORITY_HIGH);
}

pub fn division_toggle_foreign_equipment(draft: &mut DivisionTemplate) {
    draft.foreign_equipment = !draft.foreign_equipment;
}
