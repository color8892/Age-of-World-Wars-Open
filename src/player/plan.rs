use super::*;
use crate::sim::EquipmentType;

pub(crate) fn plan(w: &mut World, owner: u16, action: &Action) -> Result<Option<Command>, String> {
    let c = country(w, owner)?;
    Ok(Some(match action {
        Action::SupplyHubMotorization { .. }
        | Action::AgencyCreate
        | Action::AgencyUpgrade { .. }
        | Action::Cipher { .. }
        | Action::AdvisorSet { .. } => administration::plan(w, owner, action)?,
        Action::ParentFleetCreate { .. }
        | Action::ParentFleetRename { .. }
        | Action::ParentFleetReassign { .. }
        | Action::ParentFleetAdmiral { .. }
        | Action::ParentFleetRemove { .. } => parent_fleets::plan(w, owner, action)?.ok_or("missing parent fleet command")?,
        Action::SpymasterSet { .. }
        | Action::AgencyEmblemSet { .. }
        | Action::PlanSharingSet { .. }
        | Action::AlliedPlansVisible { .. }
        | Action::AgencyCancelCreation
        | Action::AgencyCancelUpgrade
        | Action::OperativeRecruit { .. }
        | Action::OperativeEventChoice { .. }
        | Action::OperativeHire { .. }
        | Action::OperativeRetire { .. }
        | Action::IntelCoordinatedStrikePrepare { .. }
        | Action::IntelOperationPrepare { .. }
        | Action::IntelOperationCancel { .. } => intelligence::plan(w, owner, action)?,
        Action::OperativeMissionAssign { .. } | Action::OperativeMissionRecall { .. } => operative_missions::plan(w, owner, action)?,
        Action::Recruit { .. }
        | Action::TrainingPriority { .. }
        | Action::TrainingLocation { .. }
        | Action::TrainingResize { .. }
        | Action::TrainingCancel { .. }
        | Action::TemplateCreate { .. }
        | Action::TemplateCopy { .. }
        | Action::TemplateUpdate { .. }
        | Action::TemplateDelete { .. }
        | Action::TemplateEquipment { .. }
        | Action::TemplateEquipmentDesign { .. }
        | Action::TemplateGarrison { .. }
        | Action::DivisionsConvert { .. } => recruitment::plan(w, owner, action)?,
        Action::ConstructionBuild { .. }
        | Action::ConstructionCatalogCancel { .. }
        | Action::ConstructionCatalogMove { .. }
        | Action::ConstructionRailway { .. }
        | Action::ConstructionRepairs
        | Action::ConstructionCancel { .. }
        | Action::ConstructionMove { .. }
        | Action::TradeAdd { .. }
        | Action::TradeCancel { .. }
        | Action::TradeCancelResource { .. }
        | Action::AirDeploy { .. }
        | Action::ExileAirDeploy { .. }
        | Action::AirMission { .. }
        | Action::AirRebase { .. }
        | Action::AirDisband { .. }
        | Action::AirModels { .. }
        | Action::AirReinforcement { .. }
        | Action::AirDeployModels { .. }
        | Action::AirSplit { .. }
        | Action::AirEmbark { .. }
        | Action::FleetRefuel { .. }
        | Action::FleetRefuelCancel { .. }
        | Action::FleetCreate { .. }
        | Action::FleetTransfer { .. }
        | Action::FleetMission { .. }
        | Action::FleetHold { .. }
        | Action::FleetRebase { .. }
        | Action::FleetDisband { .. }
        | Action::DiplomacyRequest { .. }
        | Action::DiplomacyRespond { .. }
        | Action::DiplomacyGuarantee { .. }
        | Action::DiplomacyLeaveFaction
        | Action::DiplomacyKickFaction { .. }
        | Action::DiplomacyCallAlly { .. }
        | Action::AircraftDesign { .. }
        | Action::NavalDesign { .. }
        | Action::NavalDesignObsolete { .. }
        | Action::DoctrineUseBank { .. }
        | Action::LendLease { .. }
        | Action::LendLeaseCancel { .. }
        | Action::LicenseAccessRequest { .. }
        | Action::LicenseAccessReply { .. }
        | Action::LicenseAccessRevoke { .. }
        | Action::LicenseRequest { .. }
        | Action::LicenseReply { .. }
        | Action::LicenseCancel { .. }
        | Action::LegacyLicenseCancel { .. }
        | Action::SpecialProjectStart { .. }
        | Action::SpecialProjectCancel { .. }
        | Action::ScientistAssign { .. }
        | Action::ScientistRecruit { .. }
        | Action::ScientistSupport { .. }
        | Action::RaidCreate { .. }
        | Action::RaidCreateShip { .. }
        | Action::RaidCreateCapturedLeader { .. }
        | Action::RaidLaunch { .. }
        | Action::RaidCancel { .. }
        | Action::MissileLauncherCreate { .. }
        | Action::MissileLauncherLoad { .. }
        | Action::MissileLauncherUnload { .. }
        | Action::MissileLaunch { .. }
        | Action::MissileProduction { .. }
        | Action::SamDefencePolicy { .. }
        | Action::SamDefenceLauncher { .. }
        | Action::FactionDoctrineSharing { .. }
        | Action::FactionTheaterSet { .. }
        | Action::FactionTheaterRemove { .. }
        | Action::IntelNetworkAssign { .. }
        | Action::IntelNetworkRecall { .. }
        | Action::IntelNetworkQuiet { .. }
        | Action::ArmyAbilityActivate { .. }
        | Action::ArmyHqDeploy { .. }
        | Action::ArmyHqWithdraw { .. }
        | Action::ArmyHqProximity { .. }
        | Action::ArmyHqRoot { .. }
        | Action::ArmyHqRedeploy { .. }
        | Action::VolunteersSend { .. }
        | Action::VolunteersRecall { .. }
        | Action::AirVolunteersSend { .. }
        | Action::AirVolunteersRecall { .. } => operations::plan(w, owner, action)?,
        Action::ResearchStartWithMio { .. }
        | Action::ResearchTeamChange { .. }
        | Action::ResearchStart { .. }
        | Action::ResearchCancel { .. } => plan_research(w, owner, c, action)?,
        Action::FocusStart { .. } | Action::FocusCancel | Action::FocusBypass { .. } => return plan_focus(w, owner, c, action),
        Action::ProductionSet { .. }
        | Action::ProductionAdd { .. }
        | Action::ProductionDesignAdd { .. }
        | Action::ProductionRetool { .. }
        | Action::ProductionConversion { .. }
        | Action::LandDesign { .. }
        | Action::ProductionRemove { .. } => plan_production(w, owner, c, action)?,
        Action::StateRepairs { .. }
        | Action::EnergyPriorities { .. }
        | Action::CarrierStance { .. }
        | Action::PreferredTacticSet { .. }
        | Action::ArmyLeaderRecruit
        | Action::ArmyLeaderPromote { .. }
        | Action::NavyLeaderRecruit
        | Action::MedalAward { .. }
        | Action::SubjectAnnex { .. }
        | Action::FactoryConvert { .. }
        | Action::GameRuleSet { .. }
        | Action::EventChoose { .. }
        | Action::Advance { .. } => return plan_misc(w, owner, c, action),
        Action::DiplomacyJustify { .. } | Action::DiplomacyCancelJustification | Action::DiplomacyDeclareWar { .. } => {
            diplomacy::plan(w, owner, action)?
        }
        Action::PeaceDemand { .. }
        | Action::PeaceWithdraw { .. }
        | Action::PeaceSubmit { .. }
        | Action::PeaceSkip { .. }
        | Action::PeaceDone { .. } => diplomacy::peace_plan(w, owner, action)?,
        Action::DiplomacyBreakNonAggression { .. }
        | Action::DiplomacyImproveRelations { .. }
        | Action::DiplomacyEmbargo { .. }
        | Action::DiplomacyRecallAttache { .. }
        | Action::DiplomacyReleaseCountry { .. }
        | Action::SubjectAutonomy { .. }
        | Action::ExileReinstate { .. }
        | Action::ExileEquip { .. }
        | Action::MarketOffer { .. }
        | Action::MarketBuy { .. }
        | Action::MarketCancel { .. }
        | Action::NavalInvasionCreate { .. }
        | Action::NavalInvasionExecute { .. }
        | Action::NavalInvasionCancel { .. }
        | Action::AirInvasionCreate { .. }
        | Action::AirInvasionTransports { .. }
        | Action::AirInvasionExecute { .. }
        | Action::AirInvasionCancel { .. }
        | Action::AirborneFlightCancel { .. }
        | Action::Paradrop { .. }
        | Action::ScorchedEarth { .. }
        | Action::LawSet { .. }
        | Action::ConscriptionSet { .. }
        | Action::MilitarySpiritSet { .. }
        | Action::DecisionTake { .. }
        | Action::MissionComplete { .. }
        | Action::TargetedDecisionTake { .. }
        | Action::TargetedMissionComplete { .. }
        | Action::DoctrineGrand { .. }
        | Action::DoctrineSub { .. }
        | Action::MioAssign { .. }
        | Action::MioUnlockTrait { .. }
        | Action::MioPolicy { .. }
        | Action::OccupationLaw { .. } => statecraft::plan(w, owner, action)?,
        Action::NavyBuild { .. }
        | Action::NavyRefit { .. }
        | Action::NavyWorkPause { .. }
        | Action::NavyWorkCancel { .. }
        | Action::NavyRepairLimit { .. }
        | Action::NavyRepairPause { .. }
        | Action::NavyPortRepair { .. }
        | Action::FleetRepairPolicy { .. }
        | Action::FleetAggression { .. }
        | Action::NavyRefitScuttle { .. } => navy::plan(w, owner, action)?,
        Action::ArmyGroupCreate { .. }
        | Action::ArmyGroupRename { .. }
        | Action::ArmyGroupDelete { .. }
        | Action::ArmyGroupMarshal { .. }
        | Action::ArmyGroupAssign { .. }
        | Action::ArmyGroupUnassign { .. }
        | Action::BattlePlanCreate { .. }
        | Action::BattlePlansExecute { .. }
        | Action::BattlePlanDelete { .. } => strategy::plan(w, owner, action)?,
        _ => army::plan(w, owner, action)?,
    }))
}

fn plan_research(w: &World, owner: u16, c: usize, action: &Action) -> Result<Command, String> {
    match action {
        Action::ResearchStartWithMio { slot, technology, organization } => {
            let tech = *w.st.tech.id_to_index.get(technology).ok_or("unknown technology id")?;
            let m = aoww_core::sim::mio::mio_of(w, aoww_types::CountryId(owner), organization).ok_or("organization not owned")?;
            aoww_core::sim::mio::research_team_start_check(w, aoww_types::CountryId(owner), *slot, tech, m)?;
            Ok(Command::Country(crate::sim::CountryCommand::ResearchWithMio {
                owner: CountryId(owner),
                slot: *slot,
                tech,
                organization: organization.clone(),
            }))
        }
        Action::ResearchTeamChange { slot, organization } => {
            crate::query::designers::DesignerQueries::new(w, owner).research_team_command(*slot, organization.as_deref())
        }
        Action::ResearchStart { slot, technology } => {
            if *slot >= w.research.research_slots.get(c).copied().unwrap_or(0) {
                return Err("invalid research slot".into());
            }
            let current = w.research.current_research.get(c).ok_or("invalid country")?;
            if current.get(*slot as usize).copied().flatten().is_some() {
                return Err("research slot is occupied; cancel explicitly before replacing it".into());
            }
            let tech = *w.st.tech.id_to_index.get(technology).ok_or("unknown technology id")?;
            let gate = aoww_core::sim::research_eligibility::research_eligibility(w, CountryId(owner), tech);
            if gate != ResearchEligibility::Allowed {
                return Err(format!("research rejected: {gate:?}"));
            }
            if current.iter().flatten().any(|&(t, _, _)| t == tech) {
                return Err("technology is already being researched".into());
            }
            Ok(Command::Country(crate::sim::CountryCommand::Research { owner: CountryId(owner), slot: *slot, tech }))
        }
        Action::ResearchCancel { slot } => {
            if w.research.current_research.get(c).and_then(|slots| slots.get(*slot as usize)).copied().flatten().is_none() {
                return Err("research slot is empty or invalid".into());
            }
            Ok(Command::Country(crate::sim::CountryCommand::CancelResearch { owner: CountryId(owner), slot: *slot }))
        }
        _ => unreachable!(),
    }
}

fn plan_focus(w: &World, owner: u16, c: usize, action: &Action) -> Result<Option<Command>, String> {
    match action {
        Action::FocusStart { focus } => {
            if w.focus.current.get(c).copied().flatten().is_some() {
                return Err("a focus is active; cancel explicitly before replacing it".into());
            }
            let tree = w.focus.tree.get(c).copied().flatten().ok_or("your country has no focus tree")?;
            let focus_tree = w.st.focus.trees.get(tree).ok_or("your country has no focus tree")?;
            let index = focus_tree.focuses.iter().position(|f| &f.id == focus).ok_or("focus id not found in your tree")?;
            if !aoww_core::sim::world_technology::focus_available(w, CountryId(owner), aoww_types::cast::to_u16(index)) {
                return Err("focus rejected: unavailable, unknown conditions, already active or unmet prerequisites".into());
            }
            Ok(Some(Command::Country(crate::sim::CountryCommand::StartFocus {
                owner: CountryId(owner),
                focus: aoww_types::cast::to_u16(index),
            })))
        }
        Action::FocusCancel => {
            if w.focus.current.get(c).copied().flatten().is_none() {
                return Err("no active focus".into());
            }
            Ok(Some(Command::Country(crate::sim::CountryCommand::CancelFocus { owner: CountryId(owner) })))
        }
        Action::FocusBypass { focus } => {
            let tree = w.focus.tree.get(c).copied().flatten().ok_or("your country has no focus tree")?;
            let focus_tree = w.st.focus.trees.get(tree).ok_or("your country has no focus tree")?;
            let index = focus_tree.focuses.iter().position(|f| &f.id == focus).ok_or("focus id not found in your tree")?;
            crate::query::client::focus_bypass_command(&crate::query::RULES, w, owner, aoww_types::cast::to_u16(index)).map(Some)
        }
        _ => unreachable!(),
    }
}

fn plan_production(w: &World, owner: u16, c: usize, action: &Action) -> Result<Command, String> {
    let line = |id: u32| {
        w.production
            .production_lines
            .get(c)
            .and_then(|lines| lines.iter().find(|l| l.id == id))
            .ok_or_else(|| "production line not found in your country".to_owned())
    };
    match action {
        Action::ProductionSet { line_id, factories } => {
            let l = *line(*line_id)?;
            if !crate::query::client::production_factories_available(&crate::query::RULES, w, owner, Some(*line_id), *factories) {
                return Err("not enough military factories".into());
            }
            Ok(Command::Economy(crate::sim::EconomyCommand::SetProductionLine {
                owner: CountryId(owner),
                line_id: *line_id,
                equipment_type: l.equipment_type,
                factories: *factories,
            }))
        }
        Action::ProductionAdd { equipment, factories } => {
            let equipment_type = EquipmentType::from_id(equipment).ok_or("unknown production equipment type")?;
            if !crate::query::client::production_factories_available(&crate::query::RULES, w, owner, None, *factories) {
                return Err("not enough military factories".into());
            }
            if w.production.next_line_id == u32::MAX {
                return Err("production line id exhausted".into());
            }
            Ok(Command::Economy(crate::sim::EconomyCommand::AddProductionLine {
                owner: CountryId(owner),
                equipment_type,
                factories: *factories,
            }))
        }
        Action::ProductionDesignAdd { design, factories } => {
            if !crate::query::client::production_factories_available(&crate::query::RULES, w, owner, None, *factories) {
                return Err("not enough military factories".into());
            }
            aoww_core::sim::equipment_designs::check_add_design_production(w, aoww_types::CountryId(owner), *design, 0.0)?;
            Ok(Command::Economy(crate::sim::EconomyCommand::AddDesignProduction {
                owner: CountryId(owner),
                design_id: *design,
                factories: *factories,
            }))
        }
        Action::ProductionRetool { line_id, design } => {
            line(*line_id)?;
            aoww_core::sim::equipment_designs::check_set_production_design(w, aoww_types::CountryId(owner), *line_id, *design)?;
            Ok(Command::Economy(crate::sim::EconomyCommand::SetProductionDesign {
                owner: CountryId(owner),
                line_id: *line_id,
                design_id: *design,
            }))
        }
        Action::ProductionConversion { line_id, source } => {
            aoww_core::sim::equipment_conversion::equipment_conversion_preview(w, CountryId(owner), *line_id, *source)?;
            Ok(Command::Economy(crate::sim::EconomyCommand::SetEquipmentConversion {
                owner: CountryId(owner),
                line_id: *line_id,
                source: *source,
            }))
        }
        Action::LandDesign { equipment, name, parent, modules, upgrades, organization, inherit_mio } => {
            if *inherit_mio {
                if organization.is_some() {
                    return Err("inherited land design cannot specify an explicit manufacturer".into());
                }
                aoww_core::sim::equipment_designs::create_player_design_with_upgrades(
                    &mut w.clone(),
                    CountryId(owner),
                    equipment,
                    name,
                    *parent,
                    modules,
                    upgrades,
                )?;
                Ok(Command::Economy(crate::sim::EconomyCommand::CreatePlayerDesign {
                    owner: CountryId(owner),
                    equipment: equipment.clone(),
                    name: name.clone(),
                    parent: *parent,
                    modules: modules.clone(),
                    upgrades: upgrades.clone(),
                }))
            } else {
                let mio = organization
                    .as_ref()
                    .map(|token| {
                        aoww_core::sim::mio::mio_of(w, aoww_types::CountryId(owner), token).ok_or_else(|| "unknown manufacturer".to_owned())
                    })
                    .transpose()?;
                aoww_core::sim::equipment_designs::create_player_design_with_upgrades_and_mio(
                    &mut w.clone(),
                    CountryId(owner),
                    equipment,
                    name,
                    *parent,
                    modules,
                    upgrades,
                    mio,
                )?;
                Ok(Command::Economy(crate::sim::EconomyCommand::CreatePlayerDesignWithMio {
                    owner: CountryId(owner),
                    equipment: equipment.clone(),
                    name: name.clone(),
                    parent: *parent,
                    modules: modules.clone(),
                    upgrades: upgrades.clone(),
                    organization: organization.clone(),
                }))
            }
        }
        Action::ProductionRemove { line_id } => {
            line(*line_id)?;
            Ok(Command::Economy(crate::sim::EconomyCommand::RemoveProductionLine { owner: CountryId(owner), line_id: *line_id }))
        }
        _ => unreachable!(),
    }
}

fn plan_misc(w: &mut World, owner: u16, c: usize, action: &Action) -> Result<Option<Command>, String> {
    Ok(Some(match action {
        Action::StateRepairs { state } => {
            let state = crate::query::client::state_index(w, *state).and_then(|s| u16::try_from(s).ok()).ok_or("unknown state id")?;
            aoww_core::country_ai::queue_state_repairs_check(w, owner, state)?;
            Command::Economy(crate::sim::EconomyCommand::QueueStateRepairs { owner: CountryId(owner), state })
        }
        Action::EnergyPriorities { mode, ranks } => crate::query::client::energy_priority_command(w, owner, mode, *ranks)?,
        Action::CarrierStance { ship, stance } => {
            aoww_core::sim::carrier_battle::carrier_offensive_stance_check(w, CountryId(owner), *ship, *stance)?;
            Command::Operations(crate::sim::OperationsCommand::SetCarrierOffensiveStance {
                owner: CountryId(owner),
                ship: *ship,
                stance: *stance,
            })
        }
        Action::PreferredTacticSet { tactic } => {
            Command::Country(crate::sim::CountryCommand::SetPreferredTactic { owner: CountryId(owner), tactic: tactic.clone() })
        }
        Action::ArmyLeaderRecruit => Command::Country(crate::sim::CountryCommand::RecruitLeader { owner: CountryId(owner) }),
        Action::ArmyLeaderPromote { character } => {
            Command::Country(crate::sim::CountryCommand::PromoteLeader { owner: CountryId(owner), character: *character })
        }
        Action::NavyLeaderRecruit => Command::Country(crate::sim::CountryCommand::RecruitNavyLeader { owner: CountryId(owner) }),
        Action::MedalAward { division, medal } => {
            Command::Country(crate::sim::CountryCommand::AwardMedal { owner: CountryId(owner), division: *division, medal: *medal })
        }
        Action::SubjectAnnex { subject } => {
            let subject = diplomacy::target(w, owner, subject)?;
            Command::Country(crate::sim::CountryCommand::AnnexSubject { owner: CountryId(owner), subject })
        }
        Action::FactoryConvert { state, to_military, count } => Command::Economy(crate::sim::EconomyCommand::ConvertFactories {
            owner: CountryId(owner),
            state: crate::query::client::state_index(w, *state).and_then(|s| u32::try_from(s).ok()).ok_or("unknown state id")?,
            to_military: *to_military,
            count: *count,
        }),
        Action::GameRuleSet { rule, option } => {
            let definition = w.st.game_rules.rule(rule).ok_or("unknown game rule")?;
            if !definition.options.contains(option) {
                return Err("unknown game rule option".into());
            }
            Command::Country(crate::sim::CountryCommand::SetGameRule { rule: rule.clone(), option: option.clone() })
        }
        Action::EventChoose { event, option } => {
            let &(e, from) = w.event_queue.player_events.get(c).and_then(|q| q.front()).ok_or("no player event is waiting")?;
            if w.st.events.events.get(e as usize).is_none_or(|ev| ev.id != *event) {
                return Err("event no longer matches the active player event".into());
            }
            if !crate::script::event_sources::player_event_choices(w, e, crate::sim::CountryId(owner), from).contains(option) {
                return Err("event option is absent, hidden or unknown".into());
            }
            Command::Country(crate::sim::CountryCommand::EventChoice { owner: CountryId(owner), option: *option })
        }
        Action::Advance { days } => {
            if !(1..=7).contains(days) {
                return Err("days must be 1..7".into());
            }
            return Ok(None);
        }
        _ => unreachable!(),
    }))
}
