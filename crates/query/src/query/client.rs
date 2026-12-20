//! Application command validation and diagnostic projections over private core state.
pub use crate::model::inspection::{
    air_wing_order, division_motion, evaluation_row, fleet_management_targets, fleet_order, game_rule_options, guarantees,
    held_state_factory_counts, next_province_front_distance, original_province_owner, player_command_revision, province_front_distance,
    province_supply_intel_inspection, script_reward_warnings, state_count, state_inspection, state_owner, state_scorched,
    template_can_garrison, template_subunit_counts, world_day,
};
use aoww_types::CountryId;

use aoww_commands::Command;
use aoww_types::NONE;
use aoww_world::World;

pub fn focus_bypass_command(bindings: &crate::Bindings, w: &World, owner: u16, focus: u16) -> Result<Command, String> {
    (bindings.can_bypass_focus)(w, CountryId(owner), focus)?;
    Ok(Command::Country(aoww_commands::CountryCommand::BypassFocus { owner: CountryId(owner), focus }))
}

pub use crate::model::preflight::energy_priority_command;

pub fn energy_policy_view(bindings: &crate::Bindings, w: &World, owner: u16) -> Result<serde_json::Value, String> {
    if owner as usize >= w.st.n_countries {
        return Err("invalid energy policy owner".into());
    }
    let report = aoww_sim_economy::energy::energy_report_checked(w, bindings.economy, owner as usize)?;
    let ranks = w.countries.energy_priorities.get(owner as usize).copied().flatten();
    Ok(serde_json::json!({"mode":if ranks.is_some(){"project_priority_v1"}else{"common_coverage"},
        "rule_id":report.rule_id,"ranks":ranks,"class_order":["civilian","military","dockyard"],
        "production":report.production,"demand":report.demand,"common_coverage":report.coverage,"class_coverage":report.class_coverage,
        "project_extension":ranks.is_some()}))
}

pub fn military_factory_capacity(bindings: &crate::Bindings, w: &World, owner: u16) -> u32 {
    aoww_sim_economy::factory_capacity::military_factory_counts(w, bindings.economy).get(owner as usize).copied().unwrap_or(0)
}

pub fn production_factories_available(bindings: &crate::Bindings, w: &World, owner: u16, line: Option<u32>, requested: u32) -> bool {
    aoww_sim_economy::factory_capacity::bounded_production_factories(w, bindings.economy, CountryId(owner), line, requested) == requested
}

pub fn state_index(w: &World, id: u32) -> Option<usize> {
    aoww_world::inspection::state_by_id(w, id)
}
pub fn player_operation_validate(bindings: &crate::Bindings, w: &World, command: &Command) -> Result<(), String> {
    (bindings.player_operation_validate)(w, command).map_err(|error| error.to_string())
}
pub fn player_air_bases(bindings: &crate::Bindings, w: &World, owner: u16) -> Vec<(u32, u8)> {
    aoww_sim_naval_air::air_navy::player_air_bases(w, bindings.naval_air, CountryId(owner))
}
/// Whether `owner` may base wings in state `s`: the rule the rebase and deploy commands apply,
/// allied and exile hosts' airfields included (docs/air.md#air-allied-bases).
fn is_player_air_base(bindings: &crate::Bindings, w: &World, s: usize, owner: u16) -> bool {
    aoww_sim_naval_air::air_navy::is_air_base_of(w, bindings.naval_air, s, CountryId(owner))
}
/// The airfields `owner` may use: its own, and those held by a host or an ally.
pub fn player_air_base_counts(bindings: &crate::Bindings, w: &World, owner: u16) -> (usize, usize) {
    let usable = (0..w.st.states.len()).filter(|&s| is_player_air_base(bindings, w, s, owner));
    usable.fold((0, 0), |(own, hosted), s| if aoww_world::state_holder(w, s) == owner { (own + 1, hosted) } else { (own, hosted + 1) })
}
#[derive(Clone)]
pub struct AirBatchRow {
    pub model: Option<u32>,
    pub name: String,
    pub available: u32,
    pub held: u32,
}
#[derive(Clone)]
pub struct AirBatchView {
    pub wing: u32,
    pub count: u32,
    pub rows: Vec<AirBatchRow>,
    pub reinforcement_rule: u8,
}
pub struct AirBatchQueries<'a> {
    bindings: &'a crate::Bindings,
    world: &'a World,
    owner: u16,
    wing: u32,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AirWingIdentityView {
    pub status: &'static str,
    pub unit: Option<String>,
    pub capacity: Option<u32>,
    pub absolute_max: u32,
    pub reason: Option<String>,
}
#[derive(Clone, Debug)]
pub struct AirReserveBatchView {
    pub wing_type: aoww_world::types::AirWingType,
    pub model: Option<u32>,
    pub name: String,
    pub available: u32,
    pub identity: AirWingIdentityView,
    pub deploy_limit: u32,
}
pub fn air_deployment_reserves(bindings: &crate::Bindings, w: &World, owner: u16) -> Result<Vec<AirReserveBatchView>, String> {
    use aoww_world::types::AirWingType;
    let mut rows = Vec::new();
    for kind in [AirWingType::Fighter, AirWingType::CAS, AirWingType::StrategicBomber, AirWingType::Scout, AirWingType::Transport] {
        for (model, available) in
            aoww_sim_naval_air::air_wing_reorganization::air_reserve_batches(w, bindings.naval_air, CountryId(owner), kind)?
        {
            let (status, unit, capacity, reason) = match model
                .map(|id| {
                    aoww_sim_naval_air::air_wing_sizes::native_aircraft_unit_spec(
                        w,
                        bindings.naval_air,
                        id,
                        aoww_data::units_data::AirWingBase::Land,
                    )
                })
                .transpose()
            {
                Ok(Some(Some(spec))) => ("known", Some(spec.unit), Some(spec.size), None),
                Ok(_) => ("unknown", None, None, None),
                Err(e) => ("unresolved", None, None, Some(e)),
            };
            let limit = capacity
                .unwrap_or_else(|| if model.is_none() { aoww_types::cast::to_u32(w.st.defines.wing_size.max(1)) } else { 0 })
                .min(w.st.defines.air_wing_max_size);
            let name = model
                .and_then(|id| aoww_sim_economy::equipment_inventory::equipment_design_any(w, id))
                .map_or_else(|| "ENGINE_AIR_BATCH_ANONYMOUS".into(), |d| d.name.clone());
            rows.push(AirReserveBatchView {
                wing_type: kind,
                model,
                name,
                available,
                deploy_limit: limit,
                identity: AirWingIdentityView { status, unit, capacity, absolute_max: w.st.defines.air_wing_max_size, reason },
            });
        }
    }
    Ok(rows)
}
pub fn air_wing_identity(bindings: &crate::Bindings, w: &World, owner: u16, id: u32) -> Option<AirWingIdentityView> {
    let wing = w.air.wings.iter().find(|a| a.owner == owner && a.id == id)?;
    let (status, unit, capacity, reason) = match aoww_sim_naval_air::air_wing_sizes::air_wing_native_spec(w, bindings.naval_air, wing) {
        Ok(Some(s)) => ("known", Some(s.unit), Some(s.size), None),
        Ok(None) => ("unknown", None, None, None),
        Err(e) => ("unresolved", None, None, Some(e)),
    };
    Some(AirWingIdentityView { status, unit, capacity, absolute_max: w.st.defines.air_wing_max_size, reason })
}
impl<'a> AirBatchQueries<'a> {
    pub fn new(bindings: &'a crate::Bindings, world: &'a World, owner: u16, wing: u32) -> Self {
        Self { bindings, world, owner, wing }
    }
    pub fn view(&self) -> Result<AirBatchView, String> {
        let wing = air_wing_order(self.world, self.owner, self.wing).ok_or("unknown owned wing")?;
        let rows = aoww_sim_naval_air::aircraft_service::operations::aircraft_model_batch_choices(
            self.world,
            self.bindings.naval_air,
            CountryId(self.owner),
            self.wing,
        )?
        .into_iter()
        .map(|(model, name, available, held)| AirBatchRow { model, name, available, held })
        .collect();
        Ok(AirBatchView {
            wing: self.wing,
            count: wing.count,
            rows,
            reinforcement_rule: aoww_sim_naval_air::air_reinforcement::air_reinforcement_rule(self.world, self.wing),
        })
    }
    pub fn split_command(&self, batches: &[(Option<u32>, u32)]) -> Result<Command, String> {
        let command = Command::AirNavy(aoww_commands::AirNavyCommand::SplitAirWing {
            owner: CountryId(self.owner),
            wing_id: self.wing,
            batches: batches.to_vec(),
            name: None,
        });
        player_operation_validate(self.bindings, self.world, &command)?;
        Ok(command)
    }
    pub fn reinforcement_command(&self, rule: u8) -> Result<Command, String> {
        let command =
            Command::AirNavy(aoww_commands::AirNavyCommand::SetAirReinforcement { owner: CountryId(self.owner), wing_id: self.wing, rule });
        player_operation_validate(self.bindings, self.world, &command)?;
        Ok(command)
    }
    pub fn command(&self, batches: &[(Option<u32>, u32)]) -> Result<Command, String> {
        let command = Command::AirNavy(aoww_commands::AirNavyCommand::AssignAircraftModels {
            owner: CountryId(self.owner),
            wing_id: self.wing,
            batches: batches.to_vec(),
        });
        player_operation_validate(self.bindings, self.world, &command)?;
        Ok(command)
    }
    pub fn validate_assign(&self, batches: &[(Option<u32>, u32)]) -> Result<(), String> {
        self.command(batches).map(|_| ())
    }
    pub fn validate_split(&self, batches: &[(Option<u32>, u32)]) -> Result<(), String> {
        self.split_command(batches).map(|_| ())
    }
    pub fn validate_reinforcement(&self, rule: u8) -> Result<(), String> {
        self.reinforcement_command(rule).map(|_| ())
    }
}
pub fn active_truce_until(w: &World, a: u16, b: u16) -> Option<u32> {
    aoww_sim_politics::peace::truce_between(w, a, b).map(|(until, _)| until)
}

pub fn peace_validate_command(bindings: &crate::Bindings, w: &World, command: &Command) -> Result<(), String> {
    (bindings.peace_validate_command)(w, command).map_err(|error| error.to_string())
}

/// Preflight uses an isolated world so command rejection cannot alter the live yard.
pub fn naval_refit_fleet_locked(w: &World, fleet: u32) -> bool {
    aoww_sim_naval_air::naval_refit_voyages::refit_fleet_locked(w, fleet)
}

pub fn naval_validate_command(bindings: &crate::Bindings, w: &World, command: &Command) -> Result<(), String> {
    if matches!(
        command,
        Command::SeaRefuel(aoww_commands::SeaRefuelCommand::LaunchSeaRefuel { .. })
            | Command::SeaRefuel(aoww_commands::SeaRefuelCommand::CancelSeaRefuel { .. })
    ) {
        return (bindings.sea_refuel_check)(w, command).map_err(|error| error.to_string());
    }
    if let Command::AirNavy(aoww_commands::AirNavyCommand::SetFleetAggression { owner: CountryId(owner), fleet_id, level }) = command {
        return aoww_sim_naval_air::naval_engagement_policy::fleet_aggression_check(
            w,
            bindings.naval_air,
            CountryId(*owner),
            *fleet_id,
            *level,
        )
        .map_err(aoww_commands::CommandError::from)
        .map_err(|error| error.to_string());
    }
    if let Command::AirNavy(aoww_commands::AirNavyCommand::SetFleetHold { owner: CountryId(owner), fleet_id, stay }) = command {
        return aoww_sim_naval_air::naval_hold::fleet_hold_order_check(w, bindings.naval_air, CountryId(*owner), *fleet_id, *stay)
            .map_err(aoww_commands::CommandError::from)
            .map_err(|error| error.to_string());
    }
    match command {
        Command::AirNavy(aoww_commands::AirNavyCommand::SetFleetMission { fleet_id, .. })
        | Command::AirNavy(aoww_commands::AirNavyCommand::RebaseFleet { fleet_id, .. })
        | Command::AirNavy(aoww_commands::AirNavyCommand::DisbandFleet { fleet_id, .. })
            if aoww_sim_naval_air::naval_refit_voyages::refit_fleet_locked(w, *fleet_id) =>
        {
            return Err("refit detachment remains reserved until physical return".into());
        }
        Command::AirNavy(aoww_commands::AirNavyCommand::TransferNamedShips { ships, target, .. })
            if ships.iter().any(|id| w.naval.refit_voyages.contains_key(id))
                || target.is_some_and(|id| aoww_sim_naval_air::naval_refit_voyages::refit_fleet_locked(w, id)) =>
        {
            return Err("refit detachment remains reserved until physical return".into());
        }
        Command::AirNavy(aoww_commands::AirNavyCommand::CreateNamedFleet { ships, .. })
            if ships.iter().any(|id| w.naval.refit_voyages.contains_key(id)) =>
        {
            return Err("refit detachment remains reserved until physical return".into());
        }
        _ => {}
    }
    if !matches!(
        command,
        Command::AirNavy(aoww_commands::AirNavyCommand::BuildNamedShip { .. })
            | Command::AirNavy(aoww_commands::AirNavyCommand::RefitNamedShip { .. })
            | Command::AirNavy(aoww_commands::AirNavyCommand::SetNavalWorkPaused { .. })
            | Command::AirNavy(aoww_commands::AirNavyCommand::CancelNavalWork { .. })
            | Command::AirNavy(aoww_commands::AirNavyCommand::SetNavalRepairLimit { .. })
            | Command::AirNavy(aoww_commands::AirNavyCommand::SetNamedRepairPaused { .. })
            | Command::AirNavy(aoww_commands::AirNavyCommand::SetNavalPortRepairPolicy { .. })
            | Command::AirNavy(aoww_commands::AirNavyCommand::SetFleetRepairPolicy { .. })
            | Command::AirNavy(aoww_commands::AirNavyCommand::ScuttleNavalRefit { .. })
    ) {
        return Ok(());
    }
    let mut preview = w.clone();
    match command {
        Command::AirNavy(aoww_commands::AirNavyCommand::BuildNamedShip {
            owner: CountryId(owner),
            hull,
            variant,
            name,
            port,
            dockyards,
        }) => aoww_sim_naval_air::naval_construction::work_orders::queue_named_ship(
            &mut preview,
            bindings.naval_air,
            CountryId(*owner),
            hull,
            variant.as_deref(),
            name,
            *port,
            *dockyards,
        )
        .map_err(aoww_commands::CommandError::from)
        .map(|_| ())
        .map_err(|error| error.to_string()),
        Command::AirNavy(aoww_commands::AirNavyCommand::RefitNamedShip { owner: CountryId(owner), ship, hull, variant, dockyards }) => {
            aoww_sim_naval_air::naval_construction::work_orders::queue_ship_refit(
                &mut preview,
                bindings.naval_air,
                CountryId(*owner),
                *ship,
                hull,
                variant.as_deref(),
                *dockyards,
            )
            .map_err(aoww_commands::CommandError::from)
            .map(|_| ())
            .map_err(|error| error.to_string())
        }
        Command::AirNavy(aoww_commands::AirNavyCommand::SetNavalWorkPaused { owner: CountryId(owner), id, paused }) => {
            aoww_sim_naval_air::naval_construction::work_orders::set_naval_work_paused(&mut preview, CountryId(*owner), *id, *paused)
                .map_err(aoww_commands::CommandError::from)
                .map_err(|error| error.to_string())
        }
        Command::AirNavy(aoww_commands::AirNavyCommand::CancelNavalWork { owner: CountryId(owner), id }) => {
            aoww_sim_naval_air::naval_construction::work_orders::cancel_naval_work(&mut preview, bindings.naval_air, CountryId(*owner), *id)
                .map_err(aoww_commands::CommandError::from)
                .map_err(|error| error.to_string())
        }
        Command::AirNavy(aoww_commands::AirNavyCommand::SetNavalRepairLimit { owner: CountryId(owner), limit }) => {
            aoww_sim_naval_air::naval_construction::work_orders::set_naval_repair_limit(&mut preview, CountryId(*owner), *limit)
                .map_err(aoww_commands::CommandError::from)
                .map_err(|error| error.to_string())
        }
        Command::AirNavy(aoww_commands::AirNavyCommand::SetNamedRepairPaused { owner: CountryId(owner), ship, paused }) => {
            aoww_sim_naval_air::naval_construction::work_orders::set_named_repair_paused(&mut preview, CountryId(*owner), *ship, *paused)
                .map_err(aoww_commands::CommandError::from)
                .map_err(|error| error.to_string())
        }
        Command::AirNavy(aoww_commands::AirNavyCommand::SetNavalPortRepairPolicy { owner: CountryId(owner), port, priority, enabled }) => {
            aoww_sim_naval_air::naval_construction::work_orders::set_naval_port_repair_policy(
                &mut preview,
                CountryId(*owner),
                *port,
                *priority,
                *enabled,
            )
            .map_err(aoww_commands::CommandError::from)
            .map_err(|error| error.to_string())
        }
        Command::AirNavy(aoww_commands::AirNavyCommand::SetFleetRepairPolicy { owner: CountryId(owner), fleet_id, priority, split }) => {
            aoww_sim_naval_air::naval_repair_return::set_fleet_repair_policy(&mut preview, CountryId(*owner), *fleet_id, *priority, *split)
                .map_err(aoww_commands::CommandError::from)
                .map_err(|error| error.to_string())
        }
        Command::AirNavy(aoww_commands::AirNavyCommand::ScuttleNavalRefit { owner: CountryId(owner), id }) => {
            aoww_sim_naval_air::naval_construction::work_orders::scuttle_naval_refit(
                &mut preview,
                bindings.naval_air,
                CountryId(*owner),
                *id,
            )
            .map_err(aoww_commands::CommandError::from)
            .map_err(|error| error.to_string())
        }
        _ => Ok(()),
    }
}

/// A national ledger threshold cannot invent a unit identity or a location.
/// Foreign units first need a current local contact. Their health, experience
/// and commands lack source-backed disclosure thresholds and remain unknown.
pub fn country_division_intel_inspections(
    bindings: &crate::Bindings,
    w: &World,
    observer: u16,
    target: u16,
) -> Vec<crate::view::client::DivisionIntelInspection> {
    if w.alive.get(observer as usize) != Some(&true) || w.alive.get(target as usize) != Some(&true) {
        return Vec::new();
    }
    let snap = crate::query::take_snapshot(bindings, w);
    let flags = crate::query::app::province_flags(w, &snap, observer, true);
    let capabilities = aoww_sim_intel::intel_visibility::country_intel_capabilities(bindings.intel, w, observer, target);
    let owned = observer == target;
    w.divisions
        .iter()
        .filter(|d| d.owner == target && d.strength > 0)
        .filter(|d| owned || flags.get(d.loc as usize).is_some_and(|f| f & 1 != 0))
        .map(|d| {
            let template = w.training_state.templates.get(target as usize).and_then(|t| t.get(d.template_id as usize));
            crate::view::client::DivisionIntelInspection {
                id: d.id,
                owner: d.owner.raw(),
                province: d.loc,
                kind: (owned || capabilities.basic_templates).then_some(d.kind),
                strength: owned.then_some(aoww_types::cast::to_u16(d.strength.clamp(0, 1000))),
                organization: owned.then_some(aoww_types::cast::to_u16(d.org.clamp(0, 1000))),
                template_index: (owned || capabilities.exact_templates).then_some(d.template_id),
                template_name: if owned || capabilities.basic_templates { template.map(|t| t.name.clone()) } else { None },
                experience: owned.then_some(d.exp),
                army_id: if owned && d.army != NONE { Some(d.army) } else { None },
                front_enemy: if owned && d.front != NONE { Some(d.front.raw()) } else { None },
                move_target: if owned && d.order != aoww_world::NO_HOP { Some(d.order) } else { None },
                manual: owned.then_some(d.manual),
            }
        })
        .collect()
}
#[cfg(feature = "test-support")]
pub fn division_intel_inspection(
    bindings: &crate::Bindings,
    w: &World,
    observer: u16,
    id: u32,
) -> Option<crate::view::client::DivisionIntelInspection> {
    let target = w.divisions.iter().find(|d| d.id == id)?.owner;
    country_division_intel_inspections(bindings, w, observer, target.raw()).into_iter().find(|d| d.id == id)
}

/// The installed technology tree has twelve visible folders. A published
/// category count must never silently omit an unclassified modded technology.
fn technology_intel_category(folder: &str) -> Option<usize> {
    match folder {
        "electronics_folder" | "industry_folder" => Some(0),
        "infantry_folder" | "support_folder" | "armour_folder" | "nsb_armour_folder" | "artillery_folder" => Some(1),
        "naval_folder" | "mtgnavalfolder" | "mtgnavalsupportfolder" => Some(2),
        "air_techs_folder" | "bba_air_techs_folder" => Some(3),
        _ => None,
    }
}

/// The native source files each belong to one of the four tree families.
/// Folderless carrier variants, armour variants and older nuclear/rocket
/// entries can use this source only after explicit hidden and parent checks.
fn source_intel_category(file: &str) -> Option<usize> {
    match file {
        "electronic_mechanical_engineering.txt" | "industry.txt" => Some(0),
        "armor.txt" | "artillery.txt" | "infantry.txt" | "NSB_armor.txt" | "support.txt" => Some(1),
        "MTG_naval.txt" | "MTG_naval_Support.txt" | "naval.txt" => Some(2),
        "air_techs.txt" | "bba_air_techs.txt" => Some(3),
        _ => None,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ResearchTechnologyKind {
    Visible(usize),
    Hidden,
    Unknown,
}

/// An error means an unknown or conflicting definition; an inner `None`
/// marks a confirmed hidden special-project technology.
pub(crate) fn research_technology_categories(
    tech: &aoww_data::tech::TechData,
    projects: &aoww_data::special_projects::SpecialProjectData,
) -> Result<Vec<Option<usize>>, String> {
    let mut project_outputs = vec![false; tech.techs.len()];
    let output_indices = projects
        .projects
        .iter()
        .filter_map(|p| p.output.tech)
        .chain(projects.rewards.iter().flat_map(|r| r.options.iter().filter_map(|o| o.output.tech)));
    for index in output_indices {
        *project_outputs.get_mut(index as usize).ok_or_else(|| format!("unknown project output technology index {index}"))? = true;
    }
    let mut categories: Vec<_> = tech
        .techs
        .iter()
        .enumerate()
        .map(|(index, t)| {
            if project_outputs.get(index).copied().unwrap_or(false)
                || t.source_file == "special_projects_tech.txt"
                || t.allow.as_ref().is_some_and(|s| s.get_str("always") == Some("no"))
            {
                return ResearchTechnologyKind::Hidden;
            }
            let source = source_intel_category(&t.source_file);
            if !t.source_file.is_empty() && source.is_none() {
                return ResearchTechnologyKind::Unknown;
            }
            if !t.folder.is_empty() {
                return match technology_intel_category(&t.folder) {
                    Some(category) if source.is_none_or(|native| native == category) => ResearchTechnologyKind::Visible(category),
                    _ => ResearchTechnologyKind::Unknown,
                };
            }
            source.map_or(ResearchTechnologyKind::Unknown, ResearchTechnologyKind::Visible)
        })
        .collect();
    // Only `sub_technologies` expresses a tree parent here. Research `path`
    // edges may unlock a different family and are not category inheritance.
    loop {
        let mut changed = false;
        for (index, t) in tech.techs.iter().enumerate() {
            let Some(ResearchTechnologyKind::Visible(category)) = categories.get(index).copied() else { continue };
            if t.sub_technology_parents.iter().any(|&parent| match categories.get(parent as usize) {
                Some(ResearchTechnologyKind::Visible(ancestor)) => *ancestor != category,
                Some(ResearchTechnologyKind::Hidden) => false,
                _ => true,
            }) {
                if let Some(slot) = categories.get_mut(index) {
                    *slot = ResearchTechnologyKind::Unknown;
                }
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    if let Some(index) = categories.iter().position(|kind| *kind == ResearchTechnologyKind::Unknown)
        && let Some(t) = tech.techs.get(index)
    {
        return Err(format!(
            "unclassified technology {} from {} folder {:?} sub-parents {:?}",
            t.id, t.source_file, t.folder, t.sub_technology_parents
        ));
    }
    categories
        .into_iter()
        .map(|kind| match kind {
            ResearchTechnologyKind::Visible(category) => Ok(Some(category)),
            ResearchTechnologyKind::Hidden => Ok(None),
            ResearchTechnologyKind::Unknown => Err("unclassified research technology".to_string()),
        })
        .collect()
}

/// Foreign research publishes only the fields earned by civilian/army/navy/air
/// intelligence. Neither current progress nor blocked identifiers are carried
/// alongside `None`, so consumers cannot accidentally serialize hidden values.
pub fn foreign_research_intel(
    bindings: &crate::Bindings,
    w: &World,
    observer: u16,
    target: u16,
) -> Option<crate::view::client::ForeignResearchIntel> {
    use crate::view::client::ForeignResearchIntel;
    if w.alive.get(observer as usize) != Some(&true) || w.alive.get(target as usize) != Some(&true) {
        return None;
    }
    let categories = research_technology_categories(&w.st.tech, &w.st.special_projects).ok()?;
    let researched = w.research.researched.get(target as usize)?;
    let work = w.research.current_research.get(target as usize)?;
    if researched.len() != categories.len() {
        return None;
    }
    let own = observer == target;
    let caps = aoww_sim_intel::intel_visibility::country_intel_capabilities(bindings.intel, w, observer, target);
    let mut counts = [0u32; 4];
    let mut completed: [Vec<String>; 4] = std::array::from_fn(|_| Vec::new());
    let mut current: [Vec<String>; 4] = std::array::from_fn(|_| Vec::new());
    for (index, tech) in w.st.tech.techs.iter().enumerate() {
        if researched.get(index).copied().unwrap_or(false) {
            let Some(category) = categories.get(index).copied().flatten() else { continue };
            if let Some(count) = counts.get_mut(category) {
                *count = count.saturating_add(1);
            }
            if (own || caps.previous_research.get(category).copied().unwrap_or(false))
                && let Some(list) = completed.get_mut(category)
            {
                list.push(tech.id.clone());
            }
        }
    }
    for &(tech, _, _) in work.iter().flatten() {
        let index = tech as usize;
        let Some(category) = *categories.get(index)? else { continue };
        if (own || caps.current_research.get(category).copied().unwrap_or(false))
            && let Some(list) = current.get_mut(category)
            && let Some(t) = w.st.tech.techs.get(index)
        {
            list.push(t.id.clone());
        }
    }
    for names in completed.iter_mut().chain(current.iter_mut()) {
        names.sort();
        names.dedup();
    }
    Some(ForeignResearchIntel {
        completed_counts: std::array::from_fn(|i| {
            (own || caps.tech_counts.get(i).copied().unwrap_or(false)).then_some(counts.get(i).copied().unwrap_or(0))
        }),
        completed: std::array::from_fn(|i| {
            (own || caps.previous_research.get(i).copied().unwrap_or(false))
                .then(|| completed.get_mut(i).map(std::mem::take).unwrap_or_default())
        }),
        current: std::array::from_fn(|i| {
            (own || caps.current_research.get(i).copied().unwrap_or(false))
                .then(|| current.get_mut(i).map(std::mem::take).unwrap_or_default())
        }),
    })
}

#[derive(Clone, Debug)]
pub struct ForeignSupplyIntel {
    /// Public route geometry only; working level and damage require the tooltip threshold.
    pub railways: Vec<(u32, u32, Option<u8>, Option<u8>)>,
    pub hubs: Vec<(u32, Option<u8>, Option<f32>)>,
}
pub fn foreign_supply_intel(bindings: &crate::Bindings, w: &World, observer: u16, target: u16) -> Option<ForeignSupplyIntel> {
    if w.alive.get(observer as usize) != Some(&true) || w.alive.get(target as usize) != Some(&true) {
        return None;
    }
    let caps = aoww_sim_intel::intel_visibility::country_intel_capabilities(bindings.intel, w, observer, target);
    let own = observer == target;
    if !own && !caps.supply_routes {
        return None;
    }
    let detail = own || caps.supply_tooltips;
    let rail_detail = own || caps.railway_status;
    let mut railways = Vec::new();
    let mut hubs = Vec::new();
    for p in 0..w.controller.len() {
        if w.controller.get(p).copied() != Some(aoww_types::CountryId(target)) {
            continue;
        }
        if aoww_world::built_supply_hub_level(w, aoww_types::cast::to_u32(p)) > 0 {
            hubs.push((
                aoww_types::cast::to_u32(p),
                detail.then(|| aoww_world::supply_hub_level(w, aoww_types::cast::to_u32(p))),
                detail.then(|| w.logistics.hub_supply.get(p).copied().unwrap_or(0.0)),
            ));
        }
        let Some((&start, &end)) = w.logistics.railway_start.get(p).zip(w.logistics.railway_start.get(p + 1)) else {
            continue;
        };
        for &q in w.logistics.railway_adj.get(start as usize..end as usize).into_iter().flatten() {
            if q as usize <= p || w.controller.get(q as usize) != Some(&aoww_types::CountryId(target)) {
                continue;
            }
            railways.push((
                aoww_types::cast::to_u32(p),
                q,
                rail_detail.then(|| aoww_sim_economy::supply::railway::railway_edge_level(w, aoww_types::cast::to_u32(p), q)),
                rail_detail.then(|| aoww_sim_economy::supply::railway::railway_edge_damage(w, aoww_types::cast::to_u32(p), q)),
            ));
        }
    }
    Some(ForeignSupplyIntel { railways, hubs })
}
pub fn foreign_supply_map(bindings: &crate::Bindings, w: &World, observer: u16) -> Vec<ForeignSupplyIntel> {
    (0..aoww_types::cast::to_u16(w.st.n_countries))
        .filter(|&target| target != observer)
        .filter_map(|target| foreign_supply_intel(bindings, w, observer, target))
        .collect()
}

/// Foreign-country details use the same category guards as diplomacy and raids.
pub fn country_intel_inspection(
    bindings: &crate::Bindings,
    w: &World,
    observer: u16,
    target: u16,
) -> Option<crate::view::government::CountryIntelView> {
    crate::query::government::country_intel_row(bindings, w, observer, target)
}

/// The unguarded state_inspection remains an internal diagnostic/own-state API.
/// Clients inspecting foreign states should consume this copied projection.
pub fn state_intel_inspection(
    bindings: &crate::Bindings,
    w: &World,
    observer: u16,
    index: usize,
) -> Option<crate::view::government::IntelStateInspection> {
    use aoww_intel::visibility::IntelCount;
    use aoww_intel::visibility::IntelCountKind;
    let state = w.st.states.get(index)?;
    let holder = aoww_world::state_holder(w, index);
    if w.alive.get(observer as usize) != Some(&true) || w.alive.get(holder as usize) != Some(&true) {
        return None;
    }
    let intel = aoww_sim_intel::intel_visibility::state_intel(bindings.intel, w, observer, index)?;
    let factories = [
        w.buildings.state_civ.get(index).copied().unwrap_or(0),
        w.buildings.state_mil.get(index).copied().unwrap_or(0),
        w.buildings.state_dock.get(index).copied().unwrap_or(0),
    ]
    .map(|actual| {
        if observer == holder {
            IntelCount::Exact(aoww_types::cast::to_u64(actual.max(0)))
        } else if !intel.modifier_valid.get(IntelCountKind::Production.category().index()).copied().unwrap_or(false) {
            IntelCount::Unknown
        } else {
            w.st.intel_data.visibility.count(IntelCountKind::Production, intel.levels, aoww_types::cast::to_u64(actual.max(0)))
        }
    });
    Some(crate::view::government::IntelStateInspection {
        index,
        id: state.id,
        owner: w.state_owner.get(index).map_or(NONE, |c| c.raw()),
        holder,
        factories,
        anti_air_reduction: (observer == holder
            || aoww_sim_intel::intel_visibility::state_intel_capabilities(bindings.intel, w, observer, index).anti_air_reduction)
            .then(|| 1.0 - aoww_sim_naval_air::air_defense::state_bombing_damage_multiplier(w, index)),
        capital: state.capital,
        provinces: state.provinces.clone(),
    })
}

#[cfg(any(test, feature = "test-support"))]
pub fn owned_states(w: &World, owner: u16) -> Vec<crate::view::client::StateInspection> {
    (0..w.st.states.len()).filter(|&i| w.state_owner[i] == owner).filter_map(|i| state_inspection(w, i)).collect()
}

pub fn colonial_manpower_share(w: &World, subject: u16) -> Option<f64> {
    aoww_world::subject_tier(w, subject).map(|t| t.manpower_share)
}

/// Uses the actual equipment archetype/subunit matching rules for a client selector.
pub fn template_model_fits(w: &World, owner: u16, index: u8, kind: usize, model: u32) -> bool {
    w.training_state
        .templates
        .get(owner as usize)
        .and_then(|ts| ts.get(index as usize))
        .is_some_and(|template| aoww_sim_economy::equipment_refit::model_fits(w, template, model, kind))
}

pub fn division_at_sea(w: &World, id: u32) -> bool {
    aoww_sim_naval_air::naval_invasion::division_at_sea(w, id)
}

/// Validate the complete selection using the same land/political flood as plan_orders.
/// Neither the private passage matrix nor the transient reachability array escapes.
pub fn validate_division_move(w: &World, owner: u16, origins: &[u32], target: u32) -> Result<(), String> {
    let passage = aoww_world::inspection::passage_table(w);
    let passable = |p: usize| {
        w.st.map.defs.get(p).is_some_and(|d| d.kind == aoww_data::map::ProvKind::Land) && {
            let c = w.controller.get(p).map_or(usize::MAX, |c| c.index());
            c < w.st.n_countries
                && (passage.get(owner as usize * w.st.n_countries + c).copied().unwrap_or(false)
                    || w.wars.at_war(owner, aoww_types::cast::to_u16(c)))
        }
    };
    if !passable(target as usize) {
        return Err("target is not accessible land".into());
    }
    let mut reached = vec![false; w.controller.len()];
    let mut queue = vec![target];
    if let Some(r) = reached.get_mut(target as usize) {
        *r = true;
    }
    let mut head = 0;
    while let Some(&p_u32) = queue.get(head) {
        let p = p_u32 as usize;
        head += 1;
        for &q in w.st.map.neighbors(p) {
            if !reached.get(q as usize).copied().unwrap_or(true) && passable(q as usize) {
                if let Some(r) = reached.get_mut(q as usize) {
                    *r = true;
                }
                queue.push(q);
            }
        }
    }
    if origins.iter().any(|&p| !reached.get(p as usize).copied().unwrap_or(false)) {
        return Err("target is unreachable for part of the selection".into());
    }
    Ok(())
}

pub fn technology_catalog(w: &World) -> &aoww_data::tech::TechData {
    &w.st.tech
}

pub fn air_deploy_reserve(w: &World, owner: u16, wing_type: aoww_world::types::AirWingType) -> i32 {
    let reserve = aoww_sim_naval_air::air_navy::reserves(w).get(owner as usize).copied().unwrap_or_default();
    match wing_type {
        aoww_world::types::AirWingType::Fighter => reserve.fighters,
        aoww_world::types::AirWingType::CAS => reserve.cas,
        aoww_world::types::AirWingType::StrategicBomber => reserve.bombers,
        aoww_world::types::AirWingType::Transport => reserve.transports,
        aoww_world::types::AirWingType::Scout => reserve.scouts,
    }
}

pub fn fleet_deploy_reserve(bindings: &crate::Bindings, w: &World, owner: u16, submarines: bool) -> i32 {
    // The deploy affordance counts ready physical hulls, not anonymous stock
    // estimates or ships still completing a reserve/repair/merge voyage.
    let ports: std::collections::BTreeSet<_> = w
        .naval
        .runtime
        .active_ships()
        .filter(|s| s.owner == owner && s.fleet.is_none())
        .filter_map(|s| aoww_sim_naval_air::naval_physical_ports::named_ship_physical_port(w, s.id.0))
        .collect();
    let mut ships = std::collections::BTreeSet::new();
    for port in ports {
        ships.extend(
            aoww_sim_naval_air::naval_transfer_commands::named_reserve_deploy_candidates(
                w,
                bindings.naval_air,
                CountryId(owner),
                port,
                submarines,
                usize::MAX,
            )
            .into_iter()
            .map(|id| id.0),
        );
    }
    aoww_types::cast::to_i32(ships.len().min(i32::MAX as usize))
}

/// Active named ships retain runtime iteration order and the aggregate fleet's split size.
pub fn named_fleet_split(bindings: &crate::Bindings, w: &World, owner: u16, id: u32) -> Option<Command> {
    let fleet = w.naval.fleet_registry.fleets.iter().find(|f| f.owner == owner && f.id == id)?;
    let &fid = w.naval.fleets.get(&id)?;
    let ships: Vec<_> = w.naval.runtime.active_ships().filter(|s| s.owner == owner && s.fleet == Some(fid)).map(|s| s.id).collect();
    if ships.len() < 2 {
        return None;
    }
    let selected: Vec<_> = ships.into_iter().take((fleet.capitals + fleet.screens + fleet.submarines) as usize / 2).collect();
    if selected.iter().any(|id| {
        aoww_sim_naval_air::naval_transfer_commands::named_ship_manual_transfer_available(w, bindings.naval_air, CountryId(owner), id.0)
            .map_err(aoww_commands::CommandError::from)
            .is_err()
    }) || aoww_sim_naval_air::naval_transfer_commands::can_create_named_fleet(
        w,
        bindings.naval_air,
        CountryId(owner),
        fleet.base_prov,
        &selected,
    )
    .is_err()
    {
        return None;
    }
    Some(Command::AirNavy(aoww_commands::AirNavyCommand::CreateNamedFleet {
        owner: CountryId(owner),
        base_prov: fleet.base_prov,
        ships: selected.into_iter().map(|id| id.0).collect(),
    }))
}

/// Map orders preserve live world eligibility and the displayed snapshot controller timing.
pub fn map_unit_command(
    bindings: &crate::Bindings,
    w: &World,
    snap: &crate::view::Snapshot,
    owner: u16,
    order: crate::view::client::MapUnitOrder,
    p: usize,
    state: u32,
    selection: &[u32],
) -> Result<Option<Command>, crate::view::client::MapUnitOrderBlock> {
    use crate::view::client::{MapUnitOrder, MapUnitOrderBlock};
    let command = match order {
        MapUnitOrder::AirTarget(wing_id) => {
            let wing = w.air.wings.iter().find(|w| w.owner == owner && w.id == wing_id);
            let zone = w.st.prov_air_zone.get(p).copied().filter(|&z| z != u16::MAX);
            if let (Some(selected_wing), Some(z)) = (wing, zone)
                && aoww_sim_naval_air::air_operations::air_mission_order_error(
                    w,
                    bindings.naval_air,
                    CountryId(owner),
                    wing_id,
                    selected_wing.mission,
                    Some(z),
                )
                .map(aoww_commands::CommandError::from)
                .is_some()
            {
                return Err(MapUnitOrderBlock::AirOutOfRange);
            }
            wing.zip(zone).map(|(w, z)| {
                aoww_commands::Command::AirNavy(aoww_commands::AirNavyCommand::SetAirMission {
                    owner: CountryId(owner),
                    wing_id,
                    mission: w.mission,
                    target_zone: Some(z),
                })
            })
        }
        MapUnitOrder::AirRebase(wing_id) => {
            let s = state as usize;
            if !is_player_air_base(bindings, w, s, owner) {
                return Err(MapUnitOrderBlock::NoAirBase);
            }
            w.air.wings.iter().any(|w| w.owner == owner && w.id == wing_id).then_some(aoww_commands::Command::AirNavy(
                aoww_commands::AirNavyCommand::RebaseAirWing {
                    owner: CountryId(owner),
                    wing_id,
                    new_base_state: aoww_types::cast::to_u16(s),
                },
            ))
        }
        MapUnitOrder::AirDeployBatch(kind, model, count) => {
            let s = state as usize;
            if !is_player_air_base(bindings, w, s, owner) {
                return Err(MapUnitOrderBlock::NoAirBase);
            }
            let available = air_deployment_reserves(bindings, w, owner).ok().is_some_and(|rows| {
                rows.iter().any(|r| r.wing_type == kind && r.model == model && r.available >= count && count > 0 && count <= r.deploy_limit)
            });
            available.then_some(Command::AirNavy(aoww_commands::AirNavyCommand::DeployAircraftModels {
                owner: CountryId(owner),
                base_state: aoww_types::cast::to_u16(s),
                wing_type: kind,
                batches: vec![(model, count)],
                name: None,
            }))
        }
        MapUnitOrder::AirDeploy(wing_type) => {
            let s = state as usize;
            if !is_player_air_base(bindings, w, s, owner) {
                return Err(MapUnitOrderBlock::NoAirBase);
            }
            let available = air_deploy_reserve(w, owner, wing_type);
            (available > 0).then_some(aoww_commands::Command::AirNavy(aoww_commands::AirNavyCommand::DeployAirWing {
                owner: CountryId(owner),
                base_state: aoww_types::cast::to_u16(s),
                wing_type,
                count: aoww_types::cast::to_u32(available.clamp(0, 100)).min(w.st.defines.air_wing_max_size),
            }))
        }
        MapUnitOrder::FleetTarget(fleet_id) => {
            if aoww_sim_naval_air::naval_refit_voyages::refit_fleet_locked(w, fleet_id) {
                return Ok(None);
            }
            let fleet = w.naval.fleet_registry.fleets.iter().find(|f| f.owner == owner && f.id == fleet_id);
            let zone = w.st.prov_sea_zone.get(p).copied().filter(|&z| z != u16::MAX);
            if let (Some(f), Some(z)) = (fleet, zone)
                && !(bindings.sea_zone_in_range)(w, f, z)
            {
                return Err(MapUnitOrderBlock::NavyOutOfRange);
            }
            fleet.zip(zone).map(|(fleet, z)| {
                aoww_commands::Command::AirNavy(aoww_commands::AirNavyCommand::SetFleetMission {
                    owner: CountryId(owner),
                    fleet_id,
                    mission: fleet.mission,
                    target_zone: Some(z),
                })
            })
        }
        MapUnitOrder::FleetRebase(fleet_id) => {
            if aoww_sim_naval_air::naval_refit_voyages::refit_fleet_locked(w, fleet_id) {
                return Ok(None);
            }
            (w.naval.fleet_registry.fleets.iter().any(|f| f.owner == owner && f.id == fleet_id)
                && snap.controller.get(p).copied() == Some(owner)
                && w.st.map.defs.get(p).is_some_and(|d| d.coastal))
            .then_some(aoww_commands::Command::AirNavy(aoww_commands::AirNavyCommand::RebaseFleet {
                owner: CountryId(owner),
                fleet_id,
                new_base_prov: aoww_types::cast::to_u32(p),
            }))
        }
        MapUnitOrder::ArmyFront(army_id) => {
            // The country whose land the clicked province belongs to (its
            // controller), when it is a live enemy at war.
            let enemy = snap.controller.get(p).copied().unwrap_or(aoww_types::NONE);
            let ok = enemy != aoww_types::NONE && enemy != owner && w.alive.get(enemy as usize).copied().unwrap_or(false);
            let exists = w.army_command.armies.iter().any(|a| a.id == army_id && a.owner == owner);
            (exists && ok).then_some(aoww_commands::Command::Army(aoww_commands::ArmyCommand::SetArmyPlan {
                owner: CountryId(owner),
                army_id,
                plan: aoww_world::types::ArmyPlan { kind: aoww_world::types::PlanKind::Front, enemy, target: 0, executing: true },
            }))
        }
        MapUnitOrder::ArmyMove(army_id) => (w.army_command.armies.iter().any(|a| a.id == army_id && a.owner == owner)).then_some(
            aoww_commands::Command::Army(aoww_commands::ArmyCommand::SetArmyPlan {
                owner: CountryId(owner),
                army_id,
                plan: aoww_world::types::ArmyPlan {
                    kind: aoww_world::types::PlanKind::Move,
                    enemy: aoww_types::NONE,
                    target: aoww_types::cast::to_u32(p),
                    executing: true,
                },
            }),
        ),
        MapUnitOrder::SelectionFront => {
            let enemy = snap.controller.get(p).copied().unwrap_or(aoww_types::NONE);
            if enemy == aoww_types::NONE || enemy == owner || !w.alive.get(enemy as usize).copied().unwrap_or(false) {
                return Err(MapUnitOrderBlock::NeedEnemy);
            }
            (!selection.is_empty()).then(|| {
                aoww_commands::Command::Army(aoww_commands::ArmyCommand::Front {
                    owner: CountryId(owner),
                    divisions: selection.to_vec(),
                    enemy: CountryId(enemy),
                })
            })
        }
        MapUnitOrder::SelectionMove => (!selection.is_empty() && w.st.is_land(p)).then(|| {
            aoww_commands::Command::Army(aoww_commands::ArmyCommand::Move {
                owner: CountryId(owner),
                divisions: selection.to_vec(),
                target: aoww_types::cast::to_u32(p),
            })
        }),
        MapUnitOrder::FleetDeploy(submarines) => {
            if snap.controller.get(p).copied() != Some(owner) || !w.st.map.defs.get(p).is_some_and(|d| d.coastal) {
                None
            } else {
                let ships = aoww_sim_naval_air::naval_transfer_commands::named_reserve_deploy_candidates(
                    w,
                    bindings.naval_air,
                    CountryId(owner),
                    aoww_types::cast::to_u32(p),
                    submarines,
                    10,
                );
                if ships.is_empty()
                    || aoww_sim_naval_air::naval_transfer_commands::can_create_named_fleet(
                        w,
                        bindings.naval_air,
                        CountryId(owner),
                        aoww_types::cast::to_u32(p),
                        &ships,
                    )
                    .is_err()
                {
                    None
                } else {
                    Some(aoww_commands::Command::AirNavy(aoww_commands::AirNavyCommand::CreateNamedFleet {
                        owner: CountryId(owner),
                        base_prov: aoww_types::cast::to_u32(p),
                        ships: ships.into_iter().map(|id| id.0).collect(),
                    }))
                }
            }
        }
        MapUnitOrder::TrainingDeploy(index, count) => {
            (crate::query::app::state_held_by(w, state as usize, owner) && w.st.is_land(p)).then_some(aoww_commands::Command::Economy(
                aoww_commands::EconomyCommand::SetTrainingLocation { owner: CountryId(owner), index, count, state },
            ))
        }
    };
    Ok(command)
}

/// Owned, immutable underway-replenishment choices and selected-source quote.
pub fn sea_refuel_panel(
    bindings: &crate::Bindings,
    w: &World,
    owner: u16,
    fleet: u32,
    port: Option<u32>,
    fuel: u64,
) -> Result<aoww_sim_naval_air::sea_refuel::SeaRefuelPanel, String> {
    aoww_sim_naval_air::sea_refuel::sea_refuel_panel(w, bindings.naval_air, CountryId(owner), fleet, port, fuel)
}
