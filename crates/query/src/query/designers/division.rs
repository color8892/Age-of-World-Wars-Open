use super::{SUPPORT_NAMES, division_line_candidate, division_support_compatible_native, division_support_enabled};
use aoww_data::units_data::UnitData;
use aoww_world::{World, state::division_template::DivisionTemplate};
/// Division submission and edit rules evaluated against the displayed snapshot.
/// The world contributes only the immutable unit catalog used by grid edits.
pub struct DivisionSnapshotQueries<'a> {
    snapshot: &'a crate::view::Snapshot,
    units: &'a UnitData,
    data: &'a dyn aoww_data::world_data::ScenarioCatalog,
    owner: u16,
    dlcs: &'a std::collections::HashSet<String>,
}

impl<'a> DivisionSnapshotQueries<'a> {
    pub fn new(
        world: &'a World,
        snapshot: &'a crate::view::Snapshot,
        data: &'a dyn aoww_data::world_data::ScenarioCatalog,
        owner: u16,
    ) -> Self {
        Self { snapshot, units: &world.st.unit_data, data, owner, dlcs: &world.st.installed_dlcs }
    }
    fn templates(&self) -> &'a [DivisionTemplate] {
        self.snapshot.templates.get(self.owner as usize).map(Vec::as_slice).unwrap_or(&[])
    }
    fn researched(&self) -> &'a [bool] {
        self.snapshot.researched.get(self.owner as usize).map(Vec::as_slice).unwrap_or(&[])
    }
    pub fn support_over_limit(&self, draft: &DivisionTemplate) -> bool {
        draft.support_slots_used() > DivisionTemplate::SUPPORT_SLOTS
    }
    pub fn newly_locked_subunit(&self, draft: &DivisionTemplate, source: Option<u8>) -> Option<&'static str> {
        draft.newly_unavailable_subunit(
            self.templates(),
            source.map(usize::from),
            self.data.tech(),
            self.researched(),
            self.units,
            self.dlcs,
        )
    }
    pub fn save_cost(&self, draft: &DivisionTemplate, source: Option<u8>) -> Option<i32> {
        self.snapshot
            .templates
            .get(self.owner as usize)
            .and_then(|templates| draft.save_xp_cost(templates, source.map(usize::from), self.data.defines()))
    }
    pub fn experience_available(&self, cost: i32) -> bool {
        self.snapshot.army_experience.get(self.owner as usize).copied().unwrap_or(0) >= cost.saturating_mul(100)
    }
    pub fn original(&self, source: Option<u8>) -> Option<&'a DivisionTemplate> {
        source.and_then(|i| self.snapshot.templates.get(self.owner as usize)?.get(i as usize))
    }
    pub fn in_use(&self, index: u8) -> bool {
        self.snapshot.units.iter().any(|u| u.owner == self.owner && u.template_id == index)
            || self.snapshot.training.iter().any(|&(t, ..)| t == index)
    }
    pub fn line_candidate(
        &self,
        draft: &DivisionTemplate,
        source: Option<u8>,
        cell: Option<usize>,
        code: usize,
    ) -> Result<DivisionTemplate, &'static str> {
        division_line_candidate(draft, source, cell, code, self.units, self.templates(), self.data.tech(), self.researched()).and_then(
            |candidate| {
                if candidate
                    .newly_unavailable_subunit(
                        self.templates(),
                        source.map(usize::from),
                        self.data.tech(),
                        self.researched(),
                        self.units,
                        self.dlcs,
                    )
                    .is_some()
                {
                    Err("ENGINE_DESIGNER_LINE_LOCKED")
                } else {
                    Ok(candidate)
                }
            },
        )
    }
    pub fn support_edit_unlocked(&self, draft: &DivisionTemplate, _source: Option<u8>, index: usize) -> bool {
        division_support_enabled(draft, index)
            || (SUPPORT_NAMES.get(index).and_then(|name| self.units.get(name)).is_some_and(|unit| {
                if draft.is_army_hq {
                    unit.hq_template_available(self.data.tech(), self.researched(), self.dlcs)
                } else {
                    unit.ordinary_template_available(self.data.tech(), self.researched(), self.dlcs)
                }
            }) && division_support_compatible_native(draft, index, self.units))
    }
}
