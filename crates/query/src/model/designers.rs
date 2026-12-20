//! Live designer eligibility and draft previews without renderer or runner dependencies.
use crate::view::designers::*;
use aoww_data::aircraft_design_draft::AircraftDraft;
use aoww_data::units_data::UnitData;
use aoww_logistics::equipment_types::EquipmentType;
use aoww_types::CountryId;
use aoww_types::equipment_stats::DesignPlan;
use aoww_world::{World, state::division_template::DivisionTemplate, types::DivisionKind};
use std::collections::BTreeMap;

pub use aoww_script::Script;
pub use aoww_sim_economy::{EconomyCommandError, EconomyHost};
pub use aoww_sim_naval_air::NavalAirHost;

/// Runtime services shared by land, air and naval draft previews.
pub trait DesignerRules: Copy {
    fn economy() -> &'static dyn EconomyHost;
    fn naval_air() -> &'static dyn NavalAirHost;
    fn trigger(w: &World, script: &Script, owner: u16) -> Option<bool>;
    fn cosmetic_tag(w: &World, owner: CountryId) -> Option<&str>;
    fn reason(error: EconomyCommandError) -> String;
    fn mio_line_panel(w: &World, owner: u16, selected: Option<&str>, line: Option<u32>) -> crate::view::economy_ui::MioManagementPanel;
    fn air_preview(
        w: &World,
        owner: CountryId,
        draft: &AirDraft,
        mio: Option<u32>,
    ) -> Result<aoww_data::aircraft_design_validation::SubmissionPreview, String>;
}

const LEGACY_SUPPORT_NAMES: [&str; 14] = [
    "artillery",
    "engineer",
    "recon",
    "anti_tank",
    "anti_air",
    "field_hospital",
    "logistics_company",
    "maintenance_company",
    "signal_company",
    "military_police",
    "rocket_artillery",
    "mot_recon",
    "light_tank_recon",
    "super_heavy_armor",
];
pub const SUPPORT_NAMES: [&str; 68] = {
    let [l0, l1, l2, l3, l4, l5, l6, l7, l8, l9, l10, l11, l12, l13] = LEGACY_SUPPORT_NAMES;
    let [
        e0,
        e1,
        e2,
        e3,
        e4,
        e5,
        e6,
        e7,
        e8,
        e9,
        e10,
        e11,
        e12,
        e13,
        e14,
        e15,
        e16,
        e17,
        e18,
        e19,
        e20,
        e21,
        e22,
        e23,
        e24,
        e25,
        e26,
        e27,
        e28,
        e29,
        e30,
        e31,
        e32,
        e33,
        e34,
        e35,
        e36,
        e37,
        e38,
        e39,
        e40,
        e41,
        e42,
        e43,
        e44,
        e45,
        e46,
        e47,
        e48,
        e49,
        e50,
        e51,
        e52,
        e53,
    ] = DivisionTemplate::EXTENDED_SUPPORT;
    [
        l0, l1, l2, l3, l4, l5, l6, l7, l8, l9, l10, l11, l12, l13, e0, e1, e2, e3, e4, e5, e6, e7, e8, e9, e10, e11, e12, e13, e14, e15,
        e16, e17, e18, e19, e20, e21, e22, e23, e24, e25, e26, e27, e28, e29, e30, e31, e32, e33, e34, e35, e36, e37, e38, e39, e40, e41,
        e42, e43, e44, e45, e46, e47, e48, e49, e50, e51, e52, e53,
    ]
};

/// Personnel and XP projections before replacements are actually delivered.
pub struct DivisionRefitPreview {
    pub divisions: usize,
    pub personnel_shortage: i64,
    pub manpower_returned: i64,
    pub experience_retention: f64,
    pub training_reservations_reset: usize,
}

/// A scoped read service. Its world and country are deliberately private.
#[derive(Clone, Copy)]
pub struct DesignerQueries<'a, R> {
    rules: std::marker::PhantomData<R>,
    world: &'a World,
    owner: u16,
}

impl<'a, R: DesignerRules> DesignerQueries<'a, R> {
    pub fn new(world: &'a World, owner: u16) -> Self {
        Self { world, owner, rules: std::marker::PhantomData }
    }
    pub fn owner(&self) -> u16 {
        self.owner
    }
    pub fn mio_line_management(&self, selected: Option<&str>, line: Option<u32>) -> crate::view::economy_ui::MioManagementPanel {
        R::mio_line_panel(self.world, self.owner, selected, line)
    }
    /// Explicit legal design-team choices for this actual active research job.
    pub fn research_team_choices(&self, slot: u8) -> Vec<(String, u32, f32)> {
        let Some((tech, _, _)) =
            self.world.research.current_research.get(self.owner as usize).and_then(|r| r.get(slot as usize)).copied().flatten()
        else {
            return Vec::new();
        };
        self.world
            .production
            .mio
            .mios
            .iter()
            .enumerate()
            .filter(|(_, i)| i.country == self.owner)
            .filter_map(|(m, _)| {
                let preview = aoww_sim_economy::mio::preview_research_team_change(
                    self.world,
                    R::economy(),
                    aoww_types::CountryId(self.owner),
                    slot,
                    tech,
                    Some(aoww_types::cast::to_u32(m)),
                )?;
                let def = aoww_sim_economy::mio::mio_def(self.world, aoww_types::cast::to_u32(m))?;
                Some((def.token.clone(), preview.remaining_days, preview.pp_per_day))
            })
            .collect()
    }
    pub fn research_team_current(&self, slot: u8) -> Option<String> {
        aoww_sim_economy::mio::mio_research_team(self.world, aoww_types::CountryId(self.owner), slot)
            .and_then(|m| aoww_sim_economy::mio::mio_def(self.world, m))
            .map(|d| d.token.clone())
    }
    pub fn research_team_command(&self, slot: u8, organization: Option<&str>) -> Result<aoww_commands::Command, String> {
        let (tech, _, _) = self
            .world
            .research
            .current_research
            .get(self.owner as usize)
            .and_then(|r| r.get(slot as usize))
            .copied()
            .flatten()
            .ok_or("research slot is empty")?;
        let m = organization
            .map(|token| {
                aoww_sim_economy::mio::mio_of(self.world, aoww_types::CountryId(self.owner), token).ok_or("organization not owned")
            })
            .transpose()?;
        aoww_sim_economy::mio::preview_research_team_change(self.world, R::economy(), aoww_types::CountryId(self.owner), slot, tech, m)
            .ok_or("organization unavailable, unknown conditions, incompatible technology or task capacity exhausted")?;
        Ok(aoww_commands::Command::Country(aoww_commands::CountryCommand::ChangeResearchMio {
            owner: CountryId(self.owner),
            slot,
            tech,
            organization: organization.map(str::to_owned),
        }))
    }
    pub fn army_experience(&self) -> i32 {
        self.world.experience.army_experience.get(self.owner as usize).copied().unwrap_or(0)
    }
    pub fn division_refit_preview(&self, source: u8, draft: &DivisionTemplate) -> Option<DivisionRefitPreview> {
        let old = self.world.training_state.templates.get(self.owner as usize)?.get(source as usize)?;
        let old_mp = old.manpower_cost_from(&self.world.st.unit_data);
        let new_mp = draft.manpower_cost_from(&self.world.st.unit_data);
        if old_mp <= 0 || new_mp <= 0 {
            return None;
        }
        let mut p = DivisionRefitPreview {
            divisions: 0,
            personnel_shortage: 0,
            manpower_returned: 0,
            experience_retention: aoww_sim_economy::equipment_refit::division_refit_experience_retention(self.world, old, draft),
            training_reservations_reset: 0,
        };
        for d in self.world.divisions.iter().filter(|d| d.owner == self.owner && d.template_id == source && d.strength > 0) {
            let (_, kept, returned) = aoww_sim_economy::equipment_refit::division_refit_personnel(self.world, d, old, draft)?;
            p.divisions += 1;
            p.personnel_shortage += new_mp - kept;
            p.manpower_returned += returned;
        }
        if old_mp != new_mp {
            p.training_reservations_reset = self
                .world
                .training_state
                .training
                .get(self.owner as usize)
                .map_or(0, |row| row.iter().filter(|t| t.template_id == source && t.started).count());
        }
        Some(p)
    }
    pub fn air_experience(&self) -> i32 {
        self.world.air.experience.get(self.owner as usize).copied().unwrap_or(0)
    }
    pub fn design_type_unlocked(&self, equipment: &str) -> bool {
        aoww_sim_economy::equipment_designs::design_type_unlocked(self.world, aoww_types::CountryId(self.owner), equipment)
    }
    fn unique_name(&self, prefix: &str) -> String {
        (1..)
            .map(|n| format!("{prefix} {n}"))
            .find(|name| {
                self.world
                    .equipment
                    .equipment_designs
                    .get(self.owner as usize)
                    .is_none_or(|ds| ds.iter().all(|d| d.retired || d.name != *name))
            })
            .unwrap_or_else(|| format!("{prefix} 1"))
    }
    pub fn tank_chassis(&self) -> Vec<String> {
        self.world
            .st
            .equipment
            .design_types_for_kind(EquipmentType::Tanks)
            .into_iter()
            .filter(|e| self.world.st.equipment.design_slots(e).is_ok_and(|s| !s.is_empty()))
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect()
    }
    pub fn tank_open(&self) -> TankDraft {
        let chassis = self.tank_chassis();
        let equipment = chassis.iter().find(|e| self.design_type_unlocked(e)).or(chassis.first());
        equipment.map_or_else(TankDraft::default, |e| self.tank_select(e, None))
    }
    pub fn tank_select(&self, equipment: &str, parent: Option<u32>) -> TankDraft {
        let prefix = parent
            .and_then(|id| aoww_sim_economy::equipment_designs::equipment_design(self.world, aoww_types::CountryId(self.owner), id))
            .map_or("Tank design", |d| d.name.as_str());
        TankDraft { equipment: equipment.into(), parent, name: self.unique_name(prefix), inherit_mio: true, ..Default::default() }
    }
    pub fn tank_chassis_choice(&self, index: usize) -> Result<TankDraft, String> {
        let equipment = self.tank_chassis().get(index).cloned().ok_or("ENGINE_TANK_UNAVAILABLE")?;
        if !self.design_type_unlocked(&equipment) {
            return Err("ENGINE_TANK_LOCKED".into());
        }
        Ok(self.tank_select(&equipment, None))
    }
    pub fn tank_parent_choice(&self, id: u32) -> Result<TankDraft, String> {
        let equipment = self.tank_parent_equipment(id)?;
        Ok(self.tank_select(&equipment, Some(id)))
    }
    pub fn tank_slot_available(&self, draft: &TankDraft, slot: &str) -> Result<(), String> {
        if !self.tank_slots(&draft.equipment)?.iter().any(|s| s == slot) {
            return Err("ENGINE_TANK_UNAVAILABLE".into());
        }
        Ok(())
    }
    pub fn tank_set_module(&self, draft: &mut TankDraft, slot: Option<&str>, module: &str) -> Result<(), String> {
        if !self.tank_candidates(draft, slot).iter().any(|(id, unlocked)| id == module && *unlocked) {
            return Err("ENGINE_TANK_LOCKED".into());
        }
        draft.modules.insert(slot.ok_or("ENGINE_TANK_UNAVAILABLE")?.into(), module.into());
        Ok(())
    }
    pub fn tank_parent_equipment(&self, id: u32) -> Result<String, String> {
        let design = aoww_sim_economy::equipment_designs::equipment_design(self.world, aoww_types::CountryId(self.owner), id)
            .ok_or("ENGINE_TANK_UNAVAILABLE")?;
        let equipment = &design.plan.equipment;
        if self.world.st.equipment.kind_of(equipment) != Some(EquipmentType::Tanks)
            || self.world.st.equipment.design_slots(equipment)?.is_empty()
        {
            return Err("ENGINE_TANK_UNAVAILABLE".into());
        }
        Ok(equipment.clone())
    }
    pub fn tank_bases(&self) -> Vec<(u32, String)> {
        self.world
            .equipment
            .equipment_designs
            .get(self.owner as usize)
            .into_iter()
            .flatten()
            .filter(|d| {
                !d.retired
                    && self.world.st.equipment.kind_of(&d.plan.equipment) == Some(EquipmentType::Tanks)
                    && self.world.st.equipment.design_slots(&d.plan.equipment).is_ok_and(|s| !s.is_empty())
            })
            .map(|d| (d.id, d.name.clone()))
            .collect()
    }
    pub fn tank_slots(&self, equipment: &str) -> Result<Vec<String>, String> {
        self.world.st.equipment.design_slots(equipment).map(|slots| slots.into_keys().collect())
    }
    pub fn tank_plan(&self, draft: &TankDraft) -> Result<DesignPlan, String> {
        if draft.inherit_mio {
            aoww_sim_economy::equipment_designs::tank_display_plan(
                self.world,
                R::economy(),
                aoww_types::CountryId(self.owner),
                &draft.equipment,
                draft.parent,
                &draft.modules,
                &draft.upgrades,
            )
            .map_err(R::reason)
        } else {
            (aoww_sim_economy::equipment_designs::tank_display_plan_with_mio(
                self.world,
                R::economy(),
                aoww_types::CountryId(self.owner),
                &draft.equipment,
                draft.parent,
                &draft.modules,
                &draft.upgrades,
                self.tank_mio_index(draft)?,
            ))
            .map_err(R::reason)
        }
    }
    pub fn tank_preview(&self, draft: &TankDraft) -> Result<(DesignPlan, i32, u32), String> {
        if !draft.inherit_mio {
            return (aoww_sim_economy::equipment_designs::preview_player_design_with_upgrades_and_mio(
                self.world,
                R::economy(),
                aoww_types::CountryId(self.owner),
                &draft.equipment,
                &draft.name,
                draft.parent,
                &draft.modules,
                &draft.upgrades,
                self.tank_mio_index(draft)?,
            ))
            .map_err(R::reason);
        }
        aoww_sim_economy::equipment_designs::preview_player_design_with_upgrades(
            self.world,
            R::economy(),
            aoww_types::CountryId(self.owner),
            &draft.equipment,
            &draft.name,
            draft.parent,
            &draft.modules,
            &draft.upgrades,
        )
        .map_err(R::reason)
    }
    pub fn tank_submission(&self, draft: &TankDraft) -> Result<(), String> {
        let (_, cost, _) = self.tank_preview(draft)?;
        if self.army_experience() < cost {
            return Err("ENGINE_TANK_XP_LOW".into());
        }
        Ok(())
    }
    pub fn tank_mios(&self, draft: &TankDraft) -> Vec<AirMioChoice> {
        self.world
            .production
            .mio
            .mios
            .iter()
            .enumerate()
            .filter_map(|(index, _)| {
                if !aoww_sim_economy::mio::mio_can_design_equipment(
                    self.world,
                    R::economy(),
                    aoww_types::CountryId(self.owner),
                    &draft.equipment,
                    EquipmentType::Tanks,
                    aoww_types::cast::to_u32(index),
                ) {
                    return None;
                }
                let def = aoww_sim_economy::mio::mio_def(self.world, aoww_types::cast::to_u32(index))?;
                Some(AirMioChoice { token: def.token.clone(), name: def.name.clone().unwrap_or_else(|| def.token.clone()) })
            })
            .collect()
    }
    pub fn tank_mio_selection(&self, draft: &mut TankDraft, token: Option<&str>, inherit: bool) -> Result<(), String> {
        if token.is_some_and(|token| !self.tank_mios(draft).iter().any(|m| m.token == token)) {
            return Err("ENGINE_AIR_MIO_UNAVAILABLE".into());
        }
        draft.mio = token.map(str::to_owned);
        draft.inherit_mio = inherit;
        Ok(())
    }
    pub fn tank_mio_label(&self, draft: &TankDraft) -> Option<String> {
        if !draft.inherit_mio {
            return self
                .tank_mio_index(draft)
                .ok()
                .flatten()
                .and_then(|m| aoww_sim_economy::mio::mio_def(self.world, m))
                .map(|d| d.name.clone().unwrap_or_else(|| d.token.clone()));
        }
        let org = aoww_sim_economy::equipment_designs::equipment_design(self.world, aoww_types::CountryId(self.owner), draft.parent?)?
            .design_team?;
        self.world.st.mio.organizations.get(org as usize).map(|d| d.name.clone().unwrap_or_else(|| d.token.clone()))
    }
    fn tank_mio_index(&self, draft: &TankDraft) -> Result<Option<u32>, String> {
        draft
            .mio
            .as_deref()
            .map(|token| {
                aoww_sim_economy::mio::mio_of(self.world, aoww_types::CountryId(self.owner), token)
                    .filter(|&m| {
                        aoww_sim_economy::mio::mio_can_design_equipment(
                            self.world,
                            R::economy(),
                            aoww_types::CountryId(self.owner),
                            &draft.equipment,
                            EquipmentType::Tanks,
                            m,
                        )
                    })
                    .ok_or_else(|| "ENGINE_AIR_MIO_UNAVAILABLE".to_owned())
            })
            .transpose()
    }
    pub fn tank_command(&self, draft: &TankDraft) -> Result<aoww_commands::Command, String> {
        self.tank_submission(draft)?;
        if draft.inherit_mio {
            Ok(aoww_commands::Command::Economy(aoww_commands::EconomyCommand::CreatePlayerDesign {
                owner: CountryId(self.owner),
                equipment: draft.equipment.clone(),
                name: draft.name.clone(),
                parent: draft.parent,
                modules: draft.modules.clone(),
                upgrades: draft.upgrades.clone(),
            }))
        } else {
            self.tank_mio_index(draft)?;
            Ok(aoww_commands::Command::Economy(aoww_commands::EconomyCommand::CreatePlayerDesignWithMio {
                owner: CountryId(self.owner),
                equipment: draft.equipment.clone(),
                name: draft.name.clone(),
                parent: draft.parent,
                modules: draft.modules.clone(),
                upgrades: draft.upgrades.clone(),
                organization: draft.mio.clone(),
            }))
        }
    }
    pub fn tank_candidates(&self, draft: &TankDraft, slot: Option<&str>) -> Vec<(String, bool)> {
        let Some(slot) = slot else { return Vec::new() };
        let mut names = vec!["empty".to_owned()];
        names.extend(self.world.st.equipment.design_modules("").into_iter().map(|(id, _)| id));
        names
            .into_iter()
            .filter_map(|name| {
                let mut candidate = draft.clone();
                candidate.modules.insert(slot.into(), name.clone());
                self.tank_plan(&candidate).ok()?;
                let unlocked = name == "empty"
                    || self
                        .world
                        .research
                        .researched
                        .get(self.owner as usize)
                        .is_some_and(|r| self.world.st.tech.module_unlocked(r, &name));
                Some((name, unlocked))
            })
            .collect()
    }
    pub fn tank_upgrade(&self, draft: &TankDraft, upgrade: &str, delta: &str) -> Result<u32, String> {
        if !matches!(upgrade, "tank_nsb_engine_upgrade" | "tank_nsb_armor_upgrade") {
            return Err("ENGINE_TANK_UNAVAILABLE".into());
        }
        let old = self.tank_plan(draft)?.upgrades.get(upgrade).copied().unwrap_or(0);
        let level = old.saturating_add_signed(delta.parse::<i32>().map_err(|_| "ENGINE_TANK_UNAVAILABLE")?);
        let mut candidate = draft.clone();
        candidate.upgrades.insert(upgrade.into(), level);
        let plan = self.tank_plan(&candidate)?;
        if self
            .world
            .st
            .equipment
            .design_upgrade_requirements(&plan)
            .any(|(_, _, condition)| R::trigger(self.world, condition, self.owner) != Some(true))
        {
            return Err("ENGINE_TANK_LOCKED".into());
        }
        Ok(level)
    }
    pub fn airframes(&self) -> Vec<String> {
        let Some(catalog) = aoww_sim_naval_air::aircraft_designs::aircraft_catalog(self.world) else {
            return Vec::new();
        };
        catalog
            .airframes
            .keys()
            // An airframe whose role comes from its main weapon (`type_override`) has no kind
            // until armed: its archetype's own type stands in for the list.
            .filter(|id| {
                aoww_sim_naval_air::aircraft_designs::aircraft_kind(self.world, id, &BTreeMap::new()).is_some()
                    || catalog.resolve_airframe(id).is_ok_and(|f| {
                        f.types.iter().any(|t| {
                            matches!(
                                t.as_str(),
                                "fighter"
                                    | "interceptor"
                                    | "heavy_fighter"
                                    | "cas"
                                    | "strategic_bomber"
                                    | "strat_bomber"
                                    | "tactical_bomber"
                                    | "naval_bomber"
                                    | "air_transport"
                            )
                        })
                    })
            })
            .filter(|id| {
                catalog.resolve_airframe(id).is_ok_and(|f| matches!(f.module_slots, aoww_data::aircraft_catalog::ResolvedSlots::Block(_)))
            })
            .cloned()
            .collect()
    }
    pub fn air_slots(&self, airframe: &str) -> Vec<String> {
        let Some(catalog) = aoww_sim_naval_air::aircraft_designs::aircraft_catalog(self.world) else {
            return Vec::new();
        };
        match catalog.resolve_airframe(airframe).map(|f| f.module_slots) {
            Ok(aoww_data::aircraft_catalog::ResolvedSlots::Block(slots)) => slots.keys().cloned().collect(),
            _ => Vec::new(),
        }
    }
    pub fn air_open(&self) -> AirDraft {
        let frames = self.airframes();
        let frame = frames.iter().rev().find(|f| self.design_type_unlocked(f)).or(frames.first());
        frame.map_or_else(AirDraft::default, |f| self.air_select(f))
    }
    pub fn airframe_choice(&self, index: usize) -> Result<AirDraft, String> {
        let airframe = self.airframes().get(index).cloned().ok_or("ENGINE_TANK_UNAVAILABLE")?;
        if !self.design_type_unlocked(&airframe) {
            return Err("ENGINE_TANK_LOCKED".into());
        }
        Ok(self.air_select(&airframe))
    }
    pub fn air_bases(&self) -> Vec<(u32, String)> {
        self.world
            .equipment
            .equipment_designs
            .get(self.owner as usize)
            .into_iter()
            .flatten()
            .filter(|d| {
                !d.retired
                    && aoww_sim_naval_air::aircraft_designs::aircraft_catalog(self.world).is_some_and(|c| {
                        c.resolve_airframe(&d.plan.equipment)
                            .is_ok_and(|f| matches!(f.module_slots, aoww_data::aircraft_catalog::ResolvedSlots::Block(_)))
                    })
            })
            .filter(|d| {
                d.kind.is_some_and(|k| {
                    matches!(k, EquipmentType::Fighter | EquipmentType::Cas | EquipmentType::Bomber | EquipmentType::Scout)
                })
            })
            .map(|d| (d.id, d.name.clone()))
            .collect()
    }
    pub fn air_parent_choice(&self, parent: u32) -> Result<AirDraft, String> {
        if !self.air_bases().iter().any(|(id, _)| *id == parent) {
            return Err("ENGINE_TANK_UNAVAILABLE".into());
        }
        let model = aoww_sim_economy::equipment_designs::equipment_design(self.world, aoww_types::CountryId(self.owner), parent)
            .ok_or("ENGINE_TANK_UNAVAILABLE")?;
        Ok(AirDraft {
            airframe: model.plan.equipment.clone(),
            parent: Some(parent),
            name: self.unique_name(&format!("{} Mk", model.name)),
            modules: model.plan.modules.clone(),
            mio: None,
        })
    }
    pub fn air_mios(&self, draft: &AirDraft) -> Vec<AirMioChoice> {
        let Some(kind) = aoww_sim_naval_air::aircraft_designs::aircraft_kind(self.world, &draft.airframe, &draft.modules) else {
            return Vec::new();
        };
        self.world
            .production
            .mio
            .mios
            .iter()
            .enumerate()
            .filter_map(|(index, _)| {
                if !aoww_sim_economy::mio::mio_can_design_equipment(
                    self.world,
                    R::economy(),
                    aoww_types::CountryId(self.owner),
                    &draft.airframe,
                    kind,
                    aoww_types::cast::to_u32(index),
                ) {
                    return None;
                }
                let def = aoww_sim_economy::mio::mio_def(self.world, aoww_types::cast::to_u32(index))?;
                Some(AirMioChoice { token: def.token.clone(), name: def.name.clone().unwrap_or_else(|| def.token.clone()) })
            })
            .collect()
    }
    pub fn air_mio_selection(&self, draft: &mut AirDraft, token: Option<&str>) -> Result<(), String> {
        if let Some(token) = token
            && !self.air_mios(draft).iter().any(|m| m.token == token)
        {
            return Err("ENGINE_AIR_MIO_UNAVAILABLE".into());
        }
        draft.mio = token.map(str::to_owned);
        Ok(())
    }
    pub fn air_mio_label(&self, draft: &AirDraft) -> Option<String> {
        if let Some(token) = &draft.mio {
            return aoww_sim_economy::mio::mio_of(self.world, aoww_types::CountryId(self.owner), token)
                .and_then(|m| aoww_sim_economy::mio::mio_def(self.world, m))
                .map(|m| m.name.clone().unwrap_or_else(|| m.token.clone()));
        }
        let parent = aoww_sim_economy::equipment_designs::equipment_design(self.world, aoww_types::CountryId(self.owner), draft.parent?)?;
        self.world.st.mio.organizations.get(parent.design_team? as usize).map(|m| m.name.clone().unwrap_or_else(|| m.token.clone()))
    }
    fn air_mio_index(&self, draft: &AirDraft) -> Result<Option<u32>, String> {
        draft
            .mio
            .as_deref()
            .map(|token| {
                aoww_sim_economy::mio::mio_of(self.world, aoww_types::CountryId(self.owner), token)
                    .filter(|&m| {
                        aoww_sim_naval_air::aircraft_designs::aircraft_kind(self.world, &draft.airframe, &draft.modules).is_some_and(
                            |kind| {
                                aoww_sim_economy::mio::mio_can_design_equipment(
                                    self.world,
                                    R::economy(),
                                    aoww_types::CountryId(self.owner),
                                    &draft.airframe,
                                    kind,
                                    m,
                                )
                            },
                        )
                    })
                    .ok_or_else(|| "ENGINE_AIR_MIO_UNAVAILABLE".to_owned())
            })
            .transpose()
    }
    pub fn air_command(&self, draft: &AirDraft) -> Result<aoww_commands::Command, String> {
        self.air_submission(draft)?;
        let mio = self.air_mio_index(draft)?;
        Ok(match draft.parent {
            Some(parent) => aoww_commands::Command::Economy(aoww_commands::EconomyCommand::DeriveAircraftDesign {
                owner: CountryId(self.owner),
                parent,
                name: draft.name.trim().into(),
                modules: draft.modules.clone(),
                mio,
            }),
            None => aoww_commands::Command::Economy(aoww_commands::EconomyCommand::CreateAircraftDesignWithMio {
                owner: CountryId(self.owner),
                airframe: draft.airframe.clone(),
                name: draft.name.trim().into(),
                modules: draft.modules.clone(),
                mio,
            }),
        })
    }
    pub fn air_slot_available(&self, draft: &AirDraft, slot: &str) -> Result<(), String> {
        if !self.air_slots(&draft.airframe).iter().any(|s| s == slot) {
            return Err("ENGINE_TANK_UNAVAILABLE".into());
        }
        Ok(())
    }
    pub fn air_set_module(&self, draft: &mut AirDraft, slot: Option<&str>, module: &str) -> Result<(), String> {
        if !self.air_candidates(&draft.airframe, slot).iter().any(|(id, unlocked)| id == module && *unlocked) {
            return Err("ENGINE_TANK_LOCKED".into());
        }
        draft.modules.insert(slot.ok_or("ENGINE_TANK_UNAVAILABLE")?.into(), module.into());
        Ok(())
    }
    pub fn air_select(&self, airframe: &str) -> AirDraft {
        AirDraft { airframe: airframe.into(), name: self.unique_name("Aircraft design"), ..Default::default() }
    }
    pub fn air_preview(&self, draft: &AirDraft) -> Result<aoww_data::aircraft_design_validation::SubmissionPreview, String> {
        let mio = self.air_mio_index(draft)?;
        if let Some(parent) = draft.parent
            && aoww_sim_economy::equipment_designs::equipment_design(self.world, CountryId(self.owner), parent)
                .is_none_or(|d| d.plan.equipment != draft.airframe)
        {
            return Err("ENGINE_TANK_UNAVAILABLE".into());
        }
        R::air_preview(self.world, CountryId(self.owner), draft, mio)
    }
    pub fn air_submission(&self, draft: &AirDraft) -> Result<(), String> {
        let preview = self.air_preview(draft)?;
        if let Some(reason) = preview.blockers().next() {
            return Err(air_error_key(reason.code).into());
        }
        if self
            .world
            .equipment
            .equipment_designs
            .get(self.owner as usize)
            .is_some_and(|ds| ds.iter().any(|d| !d.retired && d.name == draft.name.trim()))
        {
            return Err("ENGINE_TANK_DUPLICATE".into());
        }
        if draft.name.trim().is_empty() {
            return Err("ENGINE_TANK_NAME_EMPTY".into());
        }
        Ok(())
    }
    pub fn air_candidates(&self, airframe: &str, slot: Option<&str>) -> Vec<(String, bool)> {
        let (Some(slot), Some(catalog)) = (slot, aoww_sim_naval_air::aircraft_designs::aircraft_catalog(self.world)) else {
            return Vec::new();
        };
        let Ok(draft) = AircraftDraft::new(catalog, airframe) else {
            return Vec::new();
        };
        let Ok(found) = draft.eligible_modules(catalog, slot) else {
            return Vec::new();
        };
        let mut names = vec!["empty".to_owned()];
        names.extend(found.candidates);
        names
            .into_iter()
            .map(|name| {
                let unlocked = name == "empty"
                    || self
                        .world
                        .research
                        .researched
                        .get(self.owner as usize)
                        .is_some_and(|r| self.world.st.tech.module_unlocked(r, &name));
                (name, unlocked)
            })
            .collect()
    }
    pub fn policy_open(&self, index: Option<u8>, draft: &DivisionTemplate) -> Result<ModelPolicyDraft, &'static str> {
        let index = index.ok_or("ENGINE_MODEL_SAVE_FIRST")?;
        let saved = self
            .world
            .training_state
            .templates
            .get(self.owner as usize)
            .and_then(|ts| ts.get(index as usize))
            .ok_or("ENGINE_MODEL_TEMPLATE_CHANGED")?;
        if saved != draft {
            return Err("ENGINE_MODEL_SAVE_FIRST");
        }
        let costs = saved.equipment_costs_from(&self.world.st.unit_data);
        let kind = costs.iter().position(|&n| n > 0).ok_or("ENGINE_MODEL_NO_CATEGORY")?;
        let mut state = ModelPolicyDraft {
            index,
            expected: saved.clone(),
            kind,
            design: 0,
            order: Vec::new(),
            blocked: Vec::new(),
            automatic: true,
            strict: false,
        };
        self.policy_load_category(&mut state, kind);
        Ok(state)
    }
    pub fn policy_costs(&self, state: &ModelPolicyDraft) -> [i64; aoww_world::KINDS] {
        state.expected.equipment_costs_from(&self.world.st.unit_data)
    }
    pub fn policy_load_category(&self, state: &mut ModelPolicyDraft, kind: usize) -> bool {
        if self.policy_costs(state).get(kind).is_none_or(|&n| n <= 0) {
            return false;
        }
        state.kind = kind;
        let policy =
            aoww_sim_economy::equipment_refit::preferred_equipment(self.world, aoww_types::CountryId(self.owner), state.index, kind);
        state.design = policy.map_or(0, |p| p.design);
        state.order = policy.map_or_else(Vec::new, |p| p.order());
        state.blocked = policy.map_or_else(Vec::new, |p| p.blocked.clone());
        state.automatic = policy.is_none_or(|p| p.automatic);
        state.strict = policy.is_some_and(|p| p.strict);
        true
    }
    pub fn policy_rows(&self, state: &ModelPolicyDraft) -> Vec<ModelPolicyRow> {
        let mut rows = Vec::new();
        for (producer, designs) in self.world.equipment.equipment_designs.iter().enumerate() {
            for d in designs {
                if d.kind.and_then(EquipmentType::stock_slot) != Some(state.kind) {
                    continue;
                }
                let stock = self.world.equipment.named_inventory.stock.get(self.owner as usize).map_or(0, |s| s.count(d.id));
                let captured = self.world.equipment.named_inventory.captured.get(self.owner as usize).map_or(0, |s| s.count(d.id));
                if producer != self.owner as usize
                    && stock == 0
                    && captured == 0
                    && !state.order.contains(&d.id)
                    && !state.blocked.contains(&d.id)
                {
                    continue;
                }
                let refusal = if !d.plan.complete {
                    Some("ENGINE_MODEL_INCOMPLETE")
                } else if state.kind == 3 && state.expected.mixed_armor() {
                    Some("ENGINE_MODEL_MIXED")
                } else if !aoww_sim_economy::equipment_refit::model_fits(self.world, &state.expected, d.id, state.kind) {
                    Some("ENGINE_MODEL_INCOMPATIBLE")
                } else if producer != self.owner as usize && !state.expected.foreign_equipment {
                    Some("ENGINE_MODEL_FOREIGN_BLOCKED")
                } else {
                    None
                };
                let fallback = self.world.st.tags.get(producer).cloned().unwrap_or_default();
                let party = self
                    .world
                    .politics
                    .ideology
                    .get(producer)
                    .and_then(|&id| aoww_data::world_data::PARTIES.get(id as usize))
                    .copied()
                    .unwrap_or("");
                let producer_keys = R::cosmetic_tag(self.world, aoww_types::CountryId(aoww_types::cast::to_u16(producer)))
                    .into_iter()
                    .chain(std::iter::once(fallback.as_str()))
                    .flat_map(|tag| [format!("{tag}_{party}"), tag.to_owned()])
                    .collect();
                rows.push(ModelPolicyRow {
                    id: d.id,
                    producer: aoww_types::cast::to_u16(producer),
                    producer_keys,
                    producer_fallback: fallback,
                    name: d.name.clone(),
                    stock,
                    captured,
                    refusal,
                    production_ready: producer == self.owner as usize
                        && aoww_sim_economy::equipment_designs::design_production_kind(
                            self.world,
                            R::economy(),
                            aoww_types::CountryId(self.owner),
                            d.id,
                        )
                        .is_ok(),
                    obsolete: d.obsolete,
                });
            }
        }
        rows.sort_by_key(|r| {
            (
                state.order.iter().position(|&id| id == r.id).unwrap_or(usize::MAX),
                !state.blocked.contains(&r.id),
                r.producer != self.owner,
                r.id,
            )
        });
        rows
    }
    pub fn policy_choose(&self, state: &mut ModelPolicyDraft, id: u32) -> Result<(), &'static str> {
        if id != 0 {
            let row = self.policy_rows(state).into_iter().find(|r| r.id == id).ok_or("ENGINE_MODEL_UNAVAILABLE")?;
            if let Some(reason) = row.refusal {
                return Err(reason);
            }
        }
        state.design = id;
        if id == 0 {
            state.order.clear();
            state.blocked.clear();
            state.strict = false;
        } else {
            state.blocked.retain(|&blocked| blocked != id);
            if !state.order.contains(&id) {
                state.order.push(id);
            }
        }
        Ok(())
    }
    pub fn policy_toggle_block(&self, state: &mut ModelPolicyDraft, id: u32) -> Result<(), &'static str> {
        if state.blocked.contains(&id) {
            state.blocked.retain(|&model| model != id);
        } else {
            let row = self.policy_rows(state).into_iter().find(|r| r.id == id).ok_or("ENGINE_MODEL_UNAVAILABLE")?;
            if let Some(reason) = row.refusal.filter(|&r| r != "ENGINE_MODEL_FOREIGN_BLOCKED") {
                return Err(reason);
            }
            policy_remove_priority(state, id);
            state.blocked.push(id);
            state.blocked.sort_unstable();
        }
        Ok(())
    }
    pub fn policy_current(&self, state: &ModelPolicyDraft) -> bool {
        self.world.training_state.templates.get(self.owner as usize).and_then(|ts| ts.get(state.index as usize)) == Some(&state.expected)
    }
    pub fn policy_submission(&self, state: &ModelPolicyDraft) -> Result<(), &'static str> {
        if !self.policy_current(state) {
            return Err("ENGINE_MODEL_TEMPLATE_CHANGED");
        }
        aoww_sim_economy::equipment_refit::validate_equipment_priority(
            self.world,
            aoww_types::CountryId(self.owner),
            state.index,
            state.kind,
            &state.order,
            &state.blocked,
            state.strict,
        )
        .map_err(|_| "ENGINE_MODEL_UNAVAILABLE")
    }
    pub fn policy_stock(&self, kind: usize) -> (i64, i64) {
        (
            self.world.equipment.stockpiles.get(self.owner as usize).and_then(|s| s.get(kind)).copied().unwrap_or(0),
            self.world.equipment.captured.get(self.owner as usize).and_then(|s| s.get(kind)).copied().unwrap_or(0),
        )
    }
}

pub fn policy_toggle_mode(state: &mut ModelPolicyDraft) {
    if !state.order.is_empty() {
        state.strict = !state.strict;
    }
}
pub fn policy_toggle_automatic(state: &mut ModelPolicyDraft) {
    if !state.order.is_empty() {
        state.automatic = !state.automatic;
    }
}
pub fn policy_remove_priority(state: &mut ModelPolicyDraft, id: u32) {
    state.order.retain(|&model| model != id);
    if state.order.is_empty() {
        state.strict = false;
    }
}
pub fn policy_move_priority(state: &mut ModelPolicyDraft, id: u32, up: bool) {
    let Some(index) = state.order.iter().position(|&model| model == id) else {
        return;
    };
    let target = if up { index.checked_sub(1) } else { (index + 1 < state.order.len()).then_some(index + 1) };
    if let Some(target) = target {
        state.order.swap(index, target);
    }
}
pub fn air_error_key(code: &str) -> &'static str {
    match code {
        "insufficient_xp" => "ENGINE_AIR_XP_LOW",
        "airframe_tech_locked" | "module_tech_locked" => "ENGINE_TANK_LOCKED",
        "name_taken" => "ENGINE_TANK_DUPLICATE",
        "name_invalid" => "ENGINE_TANK_NAME_EMPTY",
        "structure_invalid" => "ENGINE_TANK_INCOMPLETE",
        _ => "ENGINE_TANK_INVALID",
    }
}

mod division;
pub use division::*;

#[cfg(test)]
#[path = "designers_tests.rs"]
mod tests;
