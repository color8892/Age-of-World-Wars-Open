//! Player construction, imports, bilateral requests and operational air/fleet orders.
use super::{Action, LicenseSelection, diplomacy};
use crate::country_ai::BuildingKind;
use crate::diplomacy::RequestKind;
use crate::sim::CountryId;
use crate::sim::{AirMission, AirWingType, Command, NavalMission, World};
use serde_json::{Value, json};

const BUILDINGS: [BuildingKind; 20] = [
    BuildingKind::CivilFactory,
    BuildingKind::MilitaryFactory,
    BuildingKind::Dockyard,
    BuildingKind::AirBase,
    BuildingKind::Refinery,
    BuildingKind::Infrastructure,
    BuildingKind::LandFort,
    BuildingKind::CoastalFort,
    BuildingKind::AntiAir,
    BuildingKind::Radar,
    BuildingKind::LandFacility,
    BuildingKind::AirFacility,
    BuildingKind::NavalFacility,
    BuildingKind::NuclearFacility,
    BuildingKind::NuclearReactor,
    BuildingKind::HeavyWaterReactor,
    BuildingKind::CommercialReactor,
    BuildingKind::RocketSite,
    BuildingKind::EnergyInfrastructure,
    BuildingKind::IndustrialInfrastructure,
];
const RESOURCES: [&str; 7] = ["oil", "aluminium", "rubber", "tungsten", "steel", "chromium", "coal"];

fn resource(id: &str) -> Result<u8, String> {
    RESOURCES.iter().position(|r| *r == id).map(|i| aoww_types::cast::to_u8(i)).ok_or_else(|| "unknown resource id".into())
}
fn state(w: &World, id: u32) -> Result<u16, String> {
    crate::query::client::state_index(w, id).and_then(|i| u16::try_from(i).ok()).ok_or_else(|| "unknown or unrepresentable state id".into())
}
fn request(id: &str) -> Result<RequestKind, String> {
    Ok(match id {
        "military_access" => RequestKind::MilitaryAccess,
        "non_aggression" => RequestKind::NonAggression,
        "faction_invite" => RequestKind::FactionInvite,
        "faction_join" => RequestKind::FactionJoin,
        "white_peace" => RequestKind::WhitePeace,
        "attache" => RequestKind::Attache,
        "lend_lease" => RequestKind::LendLease,
        _ => return Err("unknown diplomatic request id".into()),
    })
}
fn request_id(kind: RequestKind) -> &'static str {
    match kind {
        RequestKind::MilitaryAccess => "military_access",
        RequestKind::NonAggression => "non_aggression",
        RequestKind::FactionInvite => "faction_invite",
        RequestKind::FactionJoin => "faction_join",
        RequestKind::WhitePeace => "white_peace",
        RequestKind::Attache => "attache",
        RequestKind::LendLease => "lend_lease",
    }
}
fn wing_type(kind: AirWingType) -> &'static str {
    match kind {
        AirWingType::Fighter => "fighter",
        AirWingType::CAS => "cas",
        AirWingType::StrategicBomber => "strategic_bomber",
        AirWingType::Transport => "transport",
        AirWingType::Scout => "scout",
    }
}
fn sortie_sources(s: Option<crate::sim::CarrierSortieModifiers>) -> Value {
    s.map(|s| {
        json!({"base_efficiency":s.base_efficiency,"country_general":s.country_general,
        "country_fighter":s.country_fighter,"ship_experience":s.ship_experience,
        "admiral_general":s.admiral_general,"admiral_fighter":s.admiral_fighter,
        "before_mission_limits":s.efficiency(),"model":"shared additive carrier sortie adapter"})
    })
    .unwrap_or(Value::Null)
}
fn carrier_base(base: &crate::view::presentation::CarrierAirBaseView) -> Value {
    json!({"ship":base.ship,"name":base.name,"deck_capacity":base.capacity,"deck_planes":base.planes,"naval_combat_air":base.naval_combat_air,"mega_carrier":base.mega_carrier,
        "sortie_sources":{"general":sortie_sources(base.generic_sortie),"fighter":sortie_sources(base.fighter_sortie)},
        "province":base.province,"available":base.available,"embark_blocked":base.embark_blocked,
        "offensive_stance":base.offensive_stance,"stance_choices":base.stance_choices,
        "last_cycle_hour":base.last_cycle_hour,"cycle_hours":base.cycle_hours,"last_sorties":base.last_sorties,
        "last_air_losses":base.last_air_losses,"last_fuel_used":base.last_fuel_used,
        "air_damage":base.air_damage,"air_sunk":base.air_sunk})
}
fn air_mission(kind: AirMission) -> &'static str {
    match kind {
        AirMission::None => "none",
        AirMission::AirSuperiority => "air_superiority",
        AirMission::Interception => "interception",
        AirMission::CloseAirSupport => "close_air_support",
        AirMission::StrategicBombing => "strategic_bombing",
        AirMission::LogisticsStrike => "logistics_strike",
        AirMission::AirSupply => "air_supply",
        AirMission::PortStrike => "port_strike",
        AirMission::NavalStrike => "naval_strike",
        AirMission::Training => "training",
        AirMission::Recon => "recon",
        AirMission::NavalPatrol => "naval_patrol",
        AirMission::NavalKamikaze => "naval_kamikaze",
        AirMission::NavalMineLaying => "naval_mines_planting",
        AirMission::NavalMineSweeping => "naval_mines_sweeping",
    }
}
fn design_missions(declared: &[String]) -> Vec<&'static str> {
    declared
        .iter()
        .filter_map(|mission| {
            Some(match mission.as_str() {
                "air_superiority" => "air_superiority",
                "interception" => "interception",
                "cas" => "close_air_support",
                "strategic_bomber" => "strategic_bombing",
                "naval_mines_planting" => "naval_mines_planting",
                "naval_mines_sweeping" => "naval_mines_sweeping",
                "attack_logistics" => "logistics_strike",
                "port_strike" => "port_strike",
                "naval_bomber" => "naval_strike",
                "naval_kamikaze" => "naval_kamikaze",
                "recon" => "recon",
                _ => return None,
            })
        })
        .collect()
}
fn naval_mission(kind: NavalMission) -> &'static str {
    match kind {
        NavalMission::Hold => "hold",
        NavalMission::Patrol => "patrol",
        NavalMission::StrikeForce => "strike_force",
        NavalMission::ConvoyEscort => "convoy_escort",
        NavalMission::ConvoyRaiding => "convoy_raiding",
        NavalMission::NavalInvasionSupport => "naval_invasion_support",
        NavalMission::Training => "training",
        NavalMission::MineLaying => "naval_mines_planting",
        NavalMission::MineSweeping => "naval_mines_sweeping",
    }
}

fn license_source(source: &crate::sim::LicenseSource) -> Value {
    match source {
        crate::sim::LicenseSource::BaseEquipment { equipment } => json!({"kind":"base_equipment","equipment":equipment}),
        crate::sim::LicenseSource::Equipment { design } => json!({"kind":"equipment","design":design}),
        crate::sim::LicenseSource::Naval { hull, version } => json!({"kind":"naval","hull":hull,"version":version}),
    }
}

fn parse_air_wing_type(kind: &str) -> Result<AirWingType, String> {
    match kind {
        "fighter" => Ok(AirWingType::Fighter),
        "cas" => Ok(AirWingType::CAS),
        "strategic_bomber" => Ok(AirWingType::StrategicBomber),
        "transport" => Ok(AirWingType::Transport),
        "scout" => Ok(AirWingType::Scout),
        _ => Err("unknown air wing type".into()),
    }
}

fn finish_operation(w: &World, command: Command) -> Result<Command, String> {
    crate::query::client::naval_validate_command(&crate::query::RULES, w, &command)?;
    crate::query::client::player_operation_validate(&crate::query::RULES, w, &command)?;
    Ok(command)
}

fn plan_army_abilities(w: &World, owner: u16, action: &Action) -> Option<Result<Command, String>> {
    Some(match action {
        Action::ArmyAbilityActivate { scope, id, ability } => {
            let scope = match crate::sim::ArmyAbilityScope::from_player(scope, *id) {
                Ok(s) => s,
                Err(e) => return Some(Err(e)),
            };
            crate::query::army_abilities::activate_command(&crate::query::RULES, w, owner, scope, ability)
        }
        Action::ArmyHqDeploy { scope, id, template, province } => {
            let scope = match crate::sim::ArmyAbilityScope::from_player(scope, *id) {
                Ok(s) => s,
                Err(e) => return Some(Err(e)),
            };
            crate::query::army_abilities::hq_deploy_command(&crate::query::RULES, w, owner, scope, *template, *province)
        }
        Action::ArmyHqWithdraw { scope, id } => {
            let scope = match crate::sim::ArmyAbilityScope::from_player(scope, *id) {
                Ok(s) => s,
                Err(e) => return Some(Err(e)),
            };
            crate::query::army_abilities::hq_withdraw_command(w, owner, scope)
        }
        Action::ArmyHqProximity { scope, id, proximity } => {
            let scope = match crate::sim::ArmyAbilityScope::from_player(scope, *id) {
                Ok(s) => s,
                Err(e) => return Some(Err(e)),
            };
            crate::query::army_abilities::hq_proximity_command(w, owner, scope, *proximity)
        }
        Action::ArmyHqRoot { scope, id, root } => {
            let scope = match crate::sim::ArmyAbilityScope::from_player(scope, *id) {
                Ok(s) => s,
                Err(e) => return Some(Err(e)),
            };
            crate::query::army_abilities::hq_root_command(w, owner, scope, *root)
        }
        Action::ArmyHqRedeploy { scope, id, division } => {
            let scope = match crate::sim::ArmyAbilityScope::from_player(scope, *id) {
                Ok(s) => s,
                Err(e) => return Some(Err(e)),
            };
            crate::query::army_abilities::hq_redeploy_command(&crate::query::RULES, w, owner, scope, *division)
        }
        _ => return None,
    })
}

fn plan_volunteers_and_intel(w: &World, owner: u16, action: &Action) -> Option<Result<Command, String>> {
    match action {
        Action::VolunteersSend { target, divisions } => Some((|| {
            let target = diplomacy::target(w, owner, target)?;
            let mut divisions = divisions.clone();
            divisions.sort_unstable();
            aoww_core::sim::volunteers::can_send_volunteers(w, CountryId(owner), CountryId(target), &divisions)?;
            Ok(Command::Operations(crate::sim::OperationsCommand::SendVolunteers { owner: CountryId(owner), target, divisions }))
        })()),
        Action::AirVolunteersSend { target, wing } => Some((|| {
            let target = diplomacy::target(w, owner, target)?;
            aoww_core::sim::air_volunteers::can_send_air_volunteers(w, CountryId(owner), CountryId(target), *wing)?;
            Ok(Command::Operations(crate::sim::OperationsCommand::SendAirVolunteers { owner: CountryId(owner), target, wing: *wing }))
        })()),
        Action::AirVolunteersRecall { wing } => Some((|| {
            if !aoww_core::sim::air_volunteers::air_volunteer_rows(w, CountryId(owner)).iter().any(|r| r.wing == *wing) {
                return Err("no such air volunteers".into());
            }
            Ok(Command::Operations(crate::sim::OperationsCommand::RecallAirVolunteers { owner: CountryId(owner), wing: *wing }))
        })()),
        Action::VolunteersRecall { target } => Some((|| {
            let target = diplomacy::target(w, owner, target)?;
            if !aoww_core::sim::volunteers::has_volunteers(w, CountryId(owner), CountryId(target)) {
                return Err("no volunteers to recall".into());
            }
            Ok(Command::Operations(crate::sim::OperationsCommand::RecallVolunteers { owner: CountryId(owner), target }))
        })()),
        Action::IntelNetworkAssign { target, state: original, operatives } => Some((|| {
            let target = diplomacy::target(w, owner, target)?;
            let state = state(w, *original)?;
            aoww_core::sim::intel_networks::can_assign_network_at(w, CountryId(owner), target, state, operatives)?;
            Ok(Command::Intelligence(crate::sim::IntelligenceCommand::AssignOperativesAt {
                owner: CountryId(owner),
                target,
                state,
                operatives: operatives.clone(),
            }))
        })()),
        Action::IntelNetworkRecall { target } => Some((|| {
            let target = diplomacy::target(w, owner, target)?;
            if !w
                .people
                .agency
                .get(owner as usize)
                .and_then(Option::as_ref)
                .is_some_and(|a| a.operations.iter().any(|op| op.def == u16::MAX && op.target == target))
            {
                return Err("no network assignment to recall".into());
            }
            Ok(Command::Intelligence(crate::sim::IntelligenceCommand::RecallOperatives { owner: CountryId(owner), target }))
        })()),
        Action::IntelNetworkQuiet { target, quiet } => Some((|| {
            let target = diplomacy::target(w, owner, target)?;
            aoww_core::sim::intel_networks::can_quiet_intel_network(w, CountryId(owner), target)?;
            Ok(Command::Operations(crate::sim::OperationsCommand::SetIntelNetworkQuiet { owner: CountryId(owner), target, quiet: *quiet }))
        })()),
        _ => None,
    }
}

fn plan_raids_and_projects(w: &World, owner: u16, action: &Action) -> Option<Result<Command, String>> {
    Some(match action {
        Action::MissileLauncherCreate { state, ship, slot } => {
            crate::query::raids::missile_create_command(&crate::query::RULES, w, owner, *state, *ship, *slot)
        }
        Action::MissileLauncherLoad { launcher, design, amount } => {
            crate::query::raids::missile_load_command(&crate::query::RULES, w, owner, *launcher, *design, *amount)
        }
        Action::MissileLauncherUnload { launcher, amount } => {
            crate::query::raids::missile_unload_command(&crate::query::RULES, w, owner, *launcher, *amount)
        }
        Action::MissileLaunch { launcher, target, amount } => {
            crate::query::raids::missile_launch_command(&crate::query::RULES, w, owner, *launcher, *target, *amount)
        }
        Action::MissileProduction { equipment, factories } => {
            crate::query::raids::missile_production_command(&crate::query::RULES, w, owner, equipment, *factories)
        }
        Action::SamDefencePolicy { mode, target_types } => (|| {
            let mapping = match mode.as_str() {
                "native_unresolved" => 0,
                "project_aa_factor" => 1,
                _ => return Err("unknown SAM mapping mode".into()),
            };
            let targets = target_types
                .iter()
                .map(|id| {
                    crate::sim::EquipmentType::from_id(id).map(|k| k as u8).ok_or_else(|| "unknown explicit SAM target type".to_owned())
                })
                .collect::<Result<Vec<_>, _>>()?;
            crate::query::raids::sam_policy_command(w, owner, mapping, &targets)
        })(),
        Action::SamDefenceLauncher { launcher, enabled } => {
            crate::query::raids::sam_launcher_command(&crate::query::RULES, w, owner, *launcher, *enabled)
        }
        Action::RaidCreate { raid_type, target, source, unit_kind, unit, risk } => {
            crate::query::raids::create_command(&crate::query::RULES, w, owner, raid_type, *target, *source, unit_kind, *unit, *risk)
        }
        Action::RaidCreateCapturedLeader { raid_type, leader, capture_id, source, unit_kind, unit, risk } => {
            crate::query::raids::create_captured_leader_command(
                &crate::query::RULES,
                w,
                owner,
                raid_type,
                *leader,
                *capture_id,
                *source,
                unit_kind,
                *unit,
                *risk,
            )
        }
        Action::RaidCreateShip { raid_type, target, ship, unit_kind, unit, risk } => {
            crate::query::raids::create_ship_command(&crate::query::RULES, w, owner, raid_type, *target, *ship, unit_kind, *unit, *risk)
        }
        Action::RaidLaunch { id } => crate::query::raids::launch_command(&crate::query::RULES, w, owner, *id),
        Action::RaidCancel { id } => crate::query::raids::cancel_command(w, owner, *id),
        Action::SpecialProjectStart { facility, project } => {
            crate::query::special_projects::start_command(&crate::query::RULES, w, owner, *facility, project)
        }
        Action::SpecialProjectCancel { facility } => crate::query::special_projects::cancel_command(w, owner, *facility),
        Action::ScientistAssign { facility, scientist } => {
            crate::query::special_projects::assign_command(&crate::query::RULES, w, owner, *facility, scientist.as_deref())
        }
        Action::ScientistRecruit { specialization } => {
            crate::query::special_projects::recruit_command(&crate::query::RULES, w, owner, specialization)
        }
        Action::ScientistSupport { scientist, facility } => {
            crate::query::special_projects::support_command(&crate::query::RULES, w, owner, scientist, *facility)
        }
        _ => return None,
    })
}

fn plan_faction_and_doctrine(w: &World, owner: u16, action: &Action) -> Option<Result<Command, String>> {
    match action {
        Action::FactionDoctrineSharing { folder, enabled } => {
            Some(crate::query::government::faction_sharing_command(w, owner, folder, *enabled))
        }
        Action::FactionTheaterSet { theater, commander, members, regions } => Some((|| {
            let members = members
                .iter()
                .map(|tag| {
                    w.st.tags
                        .iter()
                        .position(|t| t.eq_ignore_ascii_case(tag))
                        .map(|c| aoww_types::cast::to_u16(c))
                        .ok_or_else(|| format!("unknown faction member {tag}"))
                })
                .collect::<Result<Vec<_>, _>>()?;
            crate::query::government::faction_theater_command(
                &crate::query::RULES,
                w,
                owner,
                *theater,
                *commander,
                members,
                regions.clone(),
            )
        })()),
        Action::FactionTheaterRemove { theater } => Some(crate::query::government::faction_theater_remove_command(w, owner, *theater)),
        Action::DoctrineUseBank { track, amount } => Some((|| {
            aoww_core::sim::branch_doctrine_mastery::check_use_doctrine_mastery_bank(w, CountryId(owner), track, *amount)?;
            Ok(Command::Country(crate::sim::CountryCommand::UseDoctrineMasteryBank {
                owner: CountryId(owner),
                track: track.clone(),
                amount: *amount,
            }))
        })()),
        _ => None,
    }
}

fn plan_diplomacy_and_licenses(w: &World, owner: u16, action: &Action) -> Option<Result<Command, String>> {
    let c = owner as usize;
    match action {
        Action::LendLease { target, lines } => Some((|| {
            let target = diplomacy::target(w, owner, target)?;
            if lines.is_empty() || lines.len() > 100 {
                return Err("lend-lease requires 1..100 equipment lines".into());
            }
            let mut selected = Vec::new();
            for line in lines {
                let kind = if line.equipment == "fuel" {
                    crate::sim::LEND_LEASE_FUEL
                } else {
                    crate::sim::EquipmentType::from_id(&line.equipment)
                        .filter(|k| crate::sim::lend_lease_kind(*k as u8).is_some())
                        .ok_or("unknown lend-lease equipment category")? as u8
                };
                let (amount, percent) = match (line.quantity, line.production_share_per_mille) {
                    (Some(n), None) => (n, false),
                    (None, Some(n)) => (n, true),
                    _ => return Err("select quantity or production_share_per_mille for each lend-lease line".into()),
                };
                if amount == 0 {
                    return Err("lend-lease amount must be positive".into());
                }
                let (monthly, daily) = match line.frequency.as_str() {
                    "once" => (false, false),
                    "monthly" => (true, false),
                    "daily" => (true, true),
                    _ => return Err("lend-lease frequency must be once, monthly or daily".into()),
                };
                selected.push(crate::sim::LendLeaseLine {
                    kind,
                    amount,
                    percent,
                    monthly,
                    daily,
                    model: line.model.unwrap_or(0),
                    ..Default::default()
                });
            }
            aoww_core::sim::lend_lease::check_lend_lease_offer(w, aoww_types::CountryId(owner), aoww_types::CountryId(target), &selected)
                .map_err(|e| e.message().to_owned())?;
            Ok(Command::Diplomacy(crate::sim::DiplomacyCommand::LendLease { owner: CountryId(owner), target, lines: selected }))
        })()),
        Action::LendLeaseCancel { target } => Some((|| {
            let target = aoww_types::cast::to_u16(
                w.st.tags.iter().position(|tag| tag.eq_ignore_ascii_case(target)).ok_or("unknown lend-lease partner")?,
            );
            if aoww_core::sim::lend_lease::lend_lease(w, aoww_types::CountryId(owner), aoww_types::CountryId(target)).is_none() {
                return Err("lend-lease agreement not found".into());
            }
            Ok(Command::Diplomacy(crate::sim::DiplomacyCommand::CancelLendLease { owner: CountryId(owner), target }))
        })()),
        Action::LicenseAccessRequest { seller } => Some((|| {
            let seller = diplomacy::target(w, owner, seller)?;
            aoww_core::sim::licenses::license_versions::request_license_access(
                &mut w.clone(),
                aoww_types::CountryId(owner),
                aoww_types::CountryId(seller),
            )?;
            Ok(Command::Diplomacy(crate::sim::DiplomacyCommand::RequestLicenseAccess {
                owner: CountryId(owner),
                seller: CountryId(seller),
            }))
        })()),
        Action::LicenseAccessReply { request, accept } => Some((|| {
            aoww_core::sim::licenses::license_versions::reply_license_access(
                &mut w.clone(),
                aoww_types::CountryId(owner),
                *request,
                *accept,
            )?;
            Ok(Command::Diplomacy(crate::sim::DiplomacyCommand::ReplyLicenseAccess {
                owner: CountryId(owner),
                request: *request,
                accept: *accept,
            }))
        })()),
        Action::LicenseAccessRevoke { buyer } => Some((|| {
            let buyer =
                aoww_types::cast::to_u16(w.st.tags.iter().position(|tag| tag.eq_ignore_ascii_case(buyer)).ok_or("unknown license buyer")?);
            aoww_core::sim::licenses::license_versions::revoke_license_access(
                &mut w.clone(),
                aoww_types::CountryId(owner),
                aoww_types::CountryId(buyer),
            )?;
            Ok(Command::Diplomacy(crate::sim::DiplomacyCommand::RevokeLicenseAccess { owner: CountryId(owner), buyer }))
        })()),
        Action::LicenseRequest { seller, source, cost_factor } => Some((|| {
            let seller = diplomacy::target(w, owner, seller)?;
            let source = match source {
                LicenseSelection::BaseEquipment { equipment } => crate::sim::LicenseSource::BaseEquipment { equipment: equipment.clone() },
                LicenseSelection::Equipment { design } => crate::sim::LicenseSource::Equipment { design: *design },
                LicenseSelection::Naval { hull, version } => {
                    crate::sim::LicenseSource::Naval { hull: hull.clone(), version: version.clone() }
                }
            };
            let factor = cost_factor.unwrap_or(1.0);
            aoww_core::sim::licenses::license_versions::request_named_production_license(
                &mut w.clone(),
                CountryId(owner),
                CountryId(seller),
                source.clone(),
                factor,
            )?;
            Ok(Command::Diplomacy(crate::sim::DiplomacyCommand::RequestProductionLicense {
                owner: CountryId(owner),
                seller: CountryId(seller),
                source,
                cost_factor: factor,
            }))
        })()),
        Action::LicenseReply { request, accept } => Some((|| {
            aoww_core::sim::license_imports::reply_named_production_license(&mut w.clone(), CountryId(owner), *request, *accept)?;
            Ok(Command::Diplomacy(crate::sim::DiplomacyCommand::ReplyProductionLicense {
                owner: CountryId(owner),
                request: *request,
                accept: *accept,
            }))
        })()),
        Action::LicenseCancel { license } => Some((|| {
            aoww_core::sim::licenses::license_versions::cancel_named_production_license(
                &mut w.clone(),
                aoww_types::CountryId(owner),
                *license,
            )?;
            Ok(Command::Diplomacy(crate::sim::DiplomacyCommand::CancelNamedProductionLicense {
                owner: CountryId(owner),
                license: *license,
            }))
        })()),
        Action::LegacyLicenseCancel { seller, buyer, equipment } => Some((|| {
            let licensor =
                aoww_types::cast::to_u16(w.st.tags.iter().position(|t| t.eq_ignore_ascii_case(seller)).ok_or("Unknown license seller")?);
            let licensee =
                aoww_types::cast::to_u16(w.st.tags.iter().position(|t| t.eq_ignore_ascii_case(buyer)).ok_or("Unknown license buyer")?);
            let remaining = aoww_core::sim::licenses::license_cancellation_remaining(w, CountryId(owner), licensor, licensee, equipment)?;
            if remaining != 0 {
                return Err(format!("Production license must remain active for {remaining} more day(s)"));
            }
            Ok(Command::Diplomacy(crate::sim::DiplomacyCommand::CancelProductionLicense {
                owner: CountryId(owner),
                licensor,
                licensee,
                equipment: equipment.clone(),
            }))
        })()),
        Action::DiplomacyRequest { target, request: id } => Some((|| {
            let target = diplomacy::target(w, owner, target)?;
            let kind = request(id)?;
            if !aoww_core::diplomacy::can_request(w, owner, target, kind) {
                return Err("diplomatic request unavailable or already pending".into());
            }
            if w.day > u32::MAX - 14 {
                return Err("diplomatic request expiration overflow".into());
            }
            Ok(Command::Diplomacy(crate::sim::DiplomacyCommand::SendDiplomaticRequest { owner: CountryId(owner), target, kind }))
        })()),
        Action::DiplomacyRespond { from, request: id, accept } => Some((|| {
            let from = diplomacy::target(w, owner, from)?;
            let kind = request(id)?;
            if !w.diplomacy.pending_diplomacy.iter().any(|r| r.from == from && r.to == owner && r.kind == kind && r.expires > w.day) {
                return Err("incoming diplomatic request not found or expired".into());
            }
            Ok(Command::Diplomacy(crate::sim::DiplomacyCommand::RespondDiplomaticRequest {
                owner: CountryId(owner),
                from,
                kind,
                accept: *accept,
            }))
        })()),
        Action::DiplomacyGuarantee { target, enabled } => Some((|| {
            let target = diplomacy::target(w, owner, target)?;
            if w.wars.at_war(owner, target) {
                return Err("cannot guarantee a country at war with you".into());
            }
            if *enabled
                && !crate::query::client::guarantees(w, owner, target)
                && w.politics.political_power.get(c).copied().unwrap_or_default() < 2500
            {
                return Err("insufficient political power for guarantee".into());
            }
            Ok(Command::Diplomacy(crate::sim::DiplomacyCommand::SetGuarantee { owner: CountryId(owner), target, enabled: *enabled }))
        })()),
        Action::DiplomacyLeaveFaction => Some((|| {
            if w.diplomacy.factions.leader.get(c).copied().flatten().is_none() || w.wars.any(owner) {
                return Err("leaving a faction requires membership and peace".into());
            }
            Ok(Command::Diplomacy(crate::sim::DiplomacyCommand::LeaveFaction { owner: CountryId(owner) }))
        })()),
        Action::DiplomacyKickFaction { target: tag } => Some((|| {
            let target = diplomacy::target(w, owner, tag)?;
            aoww_core::sim::faction_membership::can_kick_faction(w, owner, target)?;
            Ok(Command::Diplomacy(crate::sim::DiplomacyCommand::KickFaction { owner: CountryId(owner), target }))
        })()),
        Action::DiplomacyCallAlly { ally, enemy } => Some((|| {
            let ally = diplomacy::target(w, owner, ally)?;
            let enemy = diplomacy::target(w, owner, enemy)?;
            aoww_core::country_ai::diplomacy_war::call_ally_check(w, CountryId(owner), ally, enemy).map_err(str::to_owned)?;
            Ok(Command::Diplomacy(crate::sim::DiplomacyCommand::CallAlly {
                owner: CountryId(owner),
                ally: CountryId(ally),
                enemy: CountryId(enemy),
            }))
        })()),
        _ => None,
    }
}

fn plan_designs_and_economy(w: &World, owner: u16, action: &Action) -> Option<Result<Command, String>> {
    match action {
        Action::AircraftDesign { airframe, name, modules, parent, mio } => Some((|| {
            let mut preview = w.clone();
            if let Some(parent) = parent {
                if airframe.is_some() {
                    return Err("derived aircraft design takes parent without an airframe override".into());
                }
                aoww_core::sim::aircraft_designs::create_derived_aircraft_design(
                    &mut preview,
                    CountryId(owner),
                    *parent,
                    name,
                    modules,
                    *mio,
                )?;
                return Ok(Command::Economy(crate::sim::EconomyCommand::DeriveAircraftDesign {
                    owner: CountryId(owner),
                    parent: *parent,
                    name: name.clone(),
                    modules: modules.clone(),
                    mio: *mio,
                }));
            }
            let airframe = airframe.as_ref().ok_or("new aircraft design requires an airframe")?;
            aoww_core::sim::aircraft_designs::create_aircraft_design_with_mio(
                &mut preview,
                CountryId(owner),
                airframe,
                name,
                modules,
                *mio,
            )?;
            Ok(Command::Economy(crate::sim::EconomyCommand::CreateAircraftDesignWithMio {
                owner: CountryId(owner),
                airframe: airframe.clone(),
                name: name.clone(),
                modules: modules.clone(),
                mio: *mio,
            }))
        })()),
        Action::NavalDesign { hull, name, source, modules, upgrades, mio } => Some((|| {
            aoww_core::sim::naval_construction::designs::create_naval_design(
                &mut w.clone(),
                CountryId(owner),
                hull,
                name,
                source.as_deref(),
                modules,
                upgrades,
                *mio,
            )?;
            Ok(Command::AirNavy(crate::sim::AirNavyCommand::CreateNavalDesign {
                owner: CountryId(owner),
                hull: hull.clone(),
                name: name.clone(),
                source: source.clone(),
                modules: modules.clone(),
                upgrades: upgrades.clone(),
                mio: *mio,
            }))
        })()),
        Action::NavalDesignObsolete { design, obsolete } => Some((|| {
            aoww_core::sim::naval_construction::designs::set_naval_design_obsolete(&mut w.clone(), CountryId(owner), *design, *obsolete)?;
            Ok(Command::AirNavy(crate::sim::AirNavyCommand::SetNavalDesignObsolete {
                owner: CountryId(owner),
                design: *design,
                obsolete: *obsolete,
            }))
        })()),
        Action::ConstructionBuild { state: id, province, building, count } => Some((|| {
            let Some(kind) = BUILDINGS.into_iter().find(|b| b.vanilla_id() == building) else {
                let state = state(w, *id)? as usize;
                aoww_core::sim::catalog_buildings::check_queue_catalog_constructions(
                    w,
                    CountryId(owner),
                    state,
                    province.unwrap_or(0),
                    building,
                    false,
                    *count,
                )?;
                return Ok(Command::Economy(crate::sim::EconomyCommand::QueueCatalogConstruction {
                    owner: CountryId(owner),
                    state: aoww_types::cast::to_u32(state),
                    province: province.unwrap_or(0),
                    building: building.clone(),
                    repair: false,
                    count: *count,
                }));
            };
            if kind.is_provincial() && province.is_none() {
                return Err("provincial buildings require a province".into());
            }
            if !kind.is_provincial() && province.is_some() {
                return Err("state buildings do not take a province".into());
            }
            finish_operation(
                w,
                Command::Economy(crate::sim::EconomyCommand::Build {
                    owner: CountryId(owner),
                    state: state(w, *id)? as u32,
                    province: province.unwrap_or(0),
                    kind,
                    count: *count,
                }),
            )
        })()),
        Action::ConstructionCatalogCancel { index } => Some(finish_operation(
            w,
            Command::Economy(crate::sim::EconomyCommand::CancelCatalogConstruction { owner: CountryId(owner), index: *index }),
        )),
        Action::ConstructionCatalogMove { index, up } => Some(finish_operation(
            w,
            Command::Economy(crate::sim::EconomyCommand::MoveCatalogConstruction { owner: CountryId(owner), index: *index, up: *up }),
        )),
        Action::ConstructionRailway { start, target, levels } => Some(finish_operation(
            w,
            Command::Economy(crate::sim::EconomyCommand::BuildRailway {
                owner: CountryId(owner),
                start: *start,
                target: *target,
                levels: *levels,
            }),
        )),
        Action::ConstructionRepairs => {
            Some(finish_operation(w, Command::Economy(crate::sim::EconomyCommand::QueueRepairs { owner: CountryId(owner) })))
        }
        Action::ConstructionCancel { index } => {
            Some(finish_operation(w, Command::Economy(crate::sim::EconomyCommand::CancelBuild { owner: CountryId(owner), index: *index })))
        }
        Action::ConstructionMove { index, up } => Some(finish_operation(
            w,
            Command::Economy(crate::sim::EconomyCommand::MoveBuild { owner: CountryId(owner), index: *index, up: *up }),
        )),
        Action::TradeAdd { seller, resource: id } => Some((|| {
            finish_operation(
                w,
                Command::Economy(crate::sim::EconomyCommand::AddTrade {
                    owner: CountryId(owner),
                    seller: CountryId(diplomacy::target(w, owner, seller)?),
                    res: resource(id)?,
                }),
            )
        })()),
        Action::TradeCancel { seller, resource: id } => Some((|| {
            finish_operation(
                w,
                Command::Economy(crate::sim::EconomyCommand::CancelTrade {
                    owner: CountryId(owner),
                    seller: CountryId(aoww_types::cast::to_u16(
                        w.st.tags.iter().position(|t| t.eq_ignore_ascii_case(seller)).ok_or("unknown seller country")?,
                    )),
                    res: resource(id)?,
                }),
            )
        })()),
        Action::TradeCancelResource { resource: id } => Some((|| {
            finish_operation(
                w,
                Command::Economy(crate::sim::EconomyCommand::CancelTradesOf { owner: CountryId(owner), res: resource(id)? }),
            )
        })()),
        _ => None,
    }
}

fn plan_air_and_fleet(w: &World, owner: u16, action: &Action) -> Option<Result<Command, String>> {
    match action {
        Action::ExileAirDeploy { exile, state: id, wing_type: kind, count } => Some((|| {
            let exile = aoww_types::cast::to_u16(
                w.st.tags.iter().position(|tag| tag.eq_ignore_ascii_case(exile)).ok_or("unknown exile nationality")?,
            );
            let wing_type = parse_air_wing_type(kind)?;
            crate::query::government::exile_air_command(&crate::query::RULES, w, owner, exile, state(w, *id)?, wing_type, *count)
        })()),
        Action::AirDeploy { state: id, wing_type: kind, count } => Some((|| {
            aoww_core::sim::air_wing_sizes::air_deploy_count_check(w, *count)?;
            let wing_type = parse_air_wing_type(kind)?;
            finish_operation(
                w,
                Command::AirNavy(crate::sim::AirNavyCommand::DeployAirWing {
                    owner: CountryId(owner),
                    base_state: state(w, *id)?,
                    wing_type,
                    count: *count,
                }),
            )
        })()),
        Action::AirDeployModels { state: id, wing_type: kind, batches, name } => Some((|| {
            let wing_type = parse_air_wing_type(kind)?;
            finish_operation(
                w,
                Command::AirNavy(crate::sim::AirNavyCommand::DeployAircraftModels {
                    owner: CountryId(owner),
                    base_state: state(w, *id)?,
                    wing_type,
                    batches: batches.iter().map(|b| (b.model, b.count)).collect(),
                    name: name.clone(),
                }),
            )
        })()),
        Action::AirSplit { wing_id, batches, name } => Some(finish_operation(
            w,
            Command::AirNavy(crate::sim::AirNavyCommand::SplitAirWing {
                owner: CountryId(owner),
                wing_id: *wing_id,
                batches: batches.iter().map(|b| (b.model, b.count)).collect(),
                name: name.clone(),
            }),
        )),
        Action::AirMission { wing_id, mission, zone } => Some((|| {
            let mission = match mission.as_str() {
                "none" => AirMission::None,
                "air_superiority" => AirMission::AirSuperiority,
                "interception" => AirMission::Interception,
                "close_air_support" => AirMission::CloseAirSupport,
                "strategic_bombing" => AirMission::StrategicBombing,
                "logistics_strike" => AirMission::LogisticsStrike,
                "air_supply" => AirMission::AirSupply,
                "port_strike" => AirMission::PortStrike,
                "naval_strike" => AirMission::NavalStrike,
                "training" => AirMission::Training,
                "recon" => AirMission::Recon,
                "naval_patrol" => AirMission::NavalPatrol,
                "naval_kamikaze" => AirMission::NavalKamikaze,
                "naval_mines_planting" => AirMission::NavalMineLaying,
                "naval_mines_sweeping" => AirMission::NavalMineSweeping,
                _ => return Err("unknown air mission".into()),
            };
            finish_operation(
                w,
                Command::AirNavy(crate::sim::AirNavyCommand::SetAirMission {
                    owner: CountryId(owner),
                    wing_id: *wing_id,
                    mission,
                    target_zone: *zone,
                }),
            )
        })()),
        Action::AirRebase { wing_id, state: id } => Some((|| {
            finish_operation(
                w,
                Command::AirNavy(crate::sim::AirNavyCommand::RebaseAirWing {
                    owner: CountryId(owner),
                    wing_id: *wing_id,
                    new_base_state: state(w, *id)?,
                }),
            )
        })()),
        Action::AirDisband { wing_id } => Some(finish_operation(
            w,
            Command::AirNavy(crate::sim::AirNavyCommand::DisbandAirWing { owner: CountryId(owner), wing_id: *wing_id }),
        )),
        Action::AirModels { wing_id, batches } => Some(finish_operation(
            w,
            Command::AirNavy(crate::sim::AirNavyCommand::AssignAircraftModels {
                owner: CountryId(owner),
                wing_id: *wing_id,
                batches: batches.iter().map(|b| (b.model, b.count)).collect(),
            }),
        )),
        Action::AirReinforcement { wing_id, rule } => Some((|| {
            let rule = crate::sim::AIR_REINFORCEMENT_RULES
                .iter()
                .find(|(name, _)| *name == rule.as_str())
                .map(|r| r.1)
                .ok_or("unknown air reinforcement rule")?;
            finish_operation(
                w,
                Command::AirNavy(crate::sim::AirNavyCommand::SetAirReinforcement { owner: CountryId(owner), wing_id: *wing_id, rule }),
            )
        })()),
        Action::AirEmbark { wing_id, ship } => Some(finish_operation(
            w,
            Command::AirNavy(crate::sim::AirNavyCommand::EmbarkAirWing { owner: CountryId(owner), wing_id: *wing_id, ship: *ship }),
        )),
        Action::FleetCreate { port, ships } => Some(finish_operation(
            w,
            Command::AirNavy(crate::sim::AirNavyCommand::CreateNamedFleet {
                owner: CountryId(owner),
                base_prov: *port,
                ships: ships.clone(),
            }),
        )),
        Action::FleetTransfer { ships, fleet_id } => Some(finish_operation(
            w,
            Command::AirNavy(crate::sim::AirNavyCommand::TransferNamedShips {
                owner: CountryId(owner),
                ships: ships.clone(),
                target: *fleet_id,
            }),
        )),
        Action::FleetHold { fleet_id, stay } => Some(finish_operation(
            w,
            Command::AirNavy(crate::sim::AirNavyCommand::SetFleetHold { owner: CountryId(owner), fleet_id: *fleet_id, stay: *stay }),
        )),
        Action::FleetRefuel { fleet_id, source_port, fuel, expected } => Some(finish_operation(
            w,
            Command::SeaRefuel(crate::sim::SeaRefuelCommand::LaunchSeaRefuel {
                owner: CountryId(owner),
                fleet: *fleet_id,
                source_port: *source_port,
                fuel: *fuel,
                expected: expected.clone(),
            }),
        )),
        Action::FleetRefuelCancel { id } => Some(finish_operation(
            w,
            Command::SeaRefuel(crate::sim::SeaRefuelCommand::CancelSeaRefuel { owner: CountryId(owner), id: *id }),
        )),
        Action::FleetMission { fleet_id, mission, zone } => Some((|| {
            if mission == "hold" {
                if zone.is_some() {
                    return Err("Hold cancels the mission; set its operational zone separately".into());
                }
                let command = Command::AirNavy(crate::sim::AirNavyCommand::SetFleetHold {
                    owner: CountryId(owner),
                    fleet_id: *fleet_id,
                    stay: false,
                });
                crate::query::client::player_operation_validate(&crate::query::RULES, w, &command)?;
                return Ok(command);
            }
            let mission = match mission.as_str() {
                "hold" => NavalMission::Hold,
                "patrol" => NavalMission::Patrol,
                "strike_force" => NavalMission::StrikeForce,
                "convoy_escort" => NavalMission::ConvoyEscort,
                "convoy_raiding" => NavalMission::ConvoyRaiding,
                "naval_invasion_support" => NavalMission::NavalInvasionSupport,
                "training" => NavalMission::Training,
                "naval_mines_planting" => NavalMission::MineLaying,
                "naval_mines_sweeping" => NavalMission::MineSweeping,
                _ => return Err("unknown naval mission".into()),
            };
            finish_operation(
                w,
                Command::AirNavy(crate::sim::AirNavyCommand::SetFleetMission {
                    owner: CountryId(owner),
                    fleet_id: *fleet_id,
                    mission,
                    target_zone: *zone,
                }),
            )
        })()),
        Action::FleetRebase { fleet_id, port } => Some(finish_operation(
            w,
            Command::AirNavy(crate::sim::AirNavyCommand::RebaseFleet {
                owner: CountryId(owner),
                fleet_id: *fleet_id,
                new_base_prov: *port,
            }),
        )),
        Action::FleetDisband { fleet_id } => Some(finish_operation(
            w,
            Command::AirNavy(crate::sim::AirNavyCommand::DisbandFleet { owner: CountryId(owner), fleet_id: *fleet_id }),
        )),
        _ => None,
    }
}

pub(super) fn plan(w: &World, owner: u16, action: &Action) -> Result<Command, String> {
    if let Some(result) = plan_army_abilities(w, owner, action)
        .or_else(|| plan_volunteers_and_intel(w, owner, action))
        .or_else(|| plan_raids_and_projects(w, owner, action))
        .or_else(|| plan_faction_and_doctrine(w, owner, action))
        .or_else(|| plan_diplomacy_and_licenses(w, owner, action))
        .or_else(|| plan_designs_and_economy(w, owner, action))
        .or_else(|| plan_air_and_fleet(w, owner, action))
    {
        return result;
    }
    Err("unsupported player operation".into())
}

pub(super) fn query(w: &World, owner: u16, topic: &str) -> Vec<Value> {
    let c = owner as usize;
    match topic {
        "sea_refuel"=>aoww_core::sim::sea_refuel::sea_refuel_voyages(w, CountryId(owner)).into_iter().map(|v|serde_json::to_value(v).unwrap_or(Value::Null)).collect(),
        "faction_theaters"=>{
            let mut rows=vec![json!({"kind":"initiative","balance":aoww_core::sim::faction_theaters::faction_initiative_balance(w, CountryId(owner))})];
            let mut folders=w.st.doctrine_data.nodes.values().map(|n|n.folder.clone()).collect::<Vec<_>>();folders.sort();folders.dedup();
            rows.extend(folders.into_iter().map(|folder|json!({"kind":"sharing","enabled":aoww_core::sim::faction_theaters::faction_doctrine_sharing_enabled(w, CountryId(owner), &folder),"folder":folder})));
            rows.extend(aoww_core::sim::faction_theaters::faction_theater_rows(w, owner).into_iter().map(|r|json!({"kind":"theater","id":r.id,"commander":r.commander,"members":r.members.into_iter().filter_map(|c|w.st.tags.get(c as usize).cloned()).collect::<Vec<_>>(),"regions":r.regions})));rows
        }
        "volunteers"=>aoww_core::sim::volunteers::volunteer_rows(w, owner).into_iter().map(|(sender,receiver,phase,due_hour,ids)|json!({"sender":w.st.tags.get(sender as usize),"receiver":w.st.tags.get(receiver as usize),"phase":phase,"due_hour":due_hour,"divisions":ids})).collect(),
        "army_abilities"=>{
            let panel=crate::query::army_abilities::panel(&crate::query::RULES, w,owner);
            let mut rows=vec![json!({"kind":"stock","owner":panel.owner,"hour":panel.hour,"command_power_cp":panel.command_power})];
            for scope in panel.scopes {
                rows.push(json!({"kind":"scope","scope":scope.kind,"id":scope.id,"name":scope.name,
                    "commander":scope.commander,"commander_name_key":scope.commander_name_key,"battalions":scope.battalions}));
                rows.extend(scope.abilities.into_iter().map(|a|json!({"kind":"ability","scope":scope.kind,"scope_id":scope.id,
                    "id":a.id,"name_key":a.name_key,"description_key":a.description_key,"cost_cp":a.cost_cp,"duration_hours":a.duration_hours,
                    "active_hours_left":a.active_hours_left,"cooldown_hours_left":a.cooldown_hours_left,"strength_per_mille":a.strength_per_mille,
                    "blocked":a.blocked,"unsupported_modifiers":a.unsupported_modifiers})));
            }
            rows
        }
        "intel_networks" | "intel_tokens" => {
            let mut rows=Vec::new();
            for target in 0..aoww_types::cast::to_u16(w.st.n_countries) {
                let Some(view)=crate::query::government::intelligence_network_view(w,owner,target) else {continue;};
                if topic=="intel_tokens" {
                    rows.extend(view.tokens.into_iter().map(|t|json!({"target":w.st.tags.get(target as usize),"id":t.id,"name":t.name,"category":t.category,"intel_gain":t.intel_gain,"targeted_modifiers":t.targeted_modifiers,"targeted_modifier_error":t.targeted_modifier_error})));
                } else {
                    rows.push(json!({"target":w.st.tags.get(target as usize),"strength":view.strength,"coverage":view.coverage,
                        "legacy_unlocated":view.legacy_unlocated,"legacy_tokens_unbound":view.legacy_tokens,
                        "anchors":view.anchors.into_iter().map(|a|json!({"state":a.id,"name":a.name,"eligible":a.eligible,"strength":a.strength,"operative_slots":a.slots})).collect::<Vec<_>>(),
                        "states":view.nodes.into_iter().map(|n|json!({"state":n.id,"name":n.name,"strength":n.strength,"target_controlled":n.target_controlled})).collect::<Vec<_>>()}));
                }
            }
            rows
        }
        "airport_fuel" => {
            let panel=crate::query::airport_fuel::panel(&crate::query::RULES, w,owner);
            let mut rows=vec![json!({"kind":"stock","owner":panel.owner,"national_available_micro":panel.national_available_micro})];
            rows.extend(panel.bases.into_iter().map(|b|json!({"kind":"base","province":b.province,"capacity_micro":b.capacity_micro,
                "stored_micro":b.stored_micro,"transferred_micro":b.transferred_micro,"consumed_micro":b.consumed_micro,"lost_micro":b.lost_micro,
                "last_refill_day":b.last_refill_day,"planned_fuel_micro":b.planned_fuel_micro,"refill_pending":b.refill_pending,
                "base_available":b.base_available,"route_available":b.route_available,"supply_per_mille":b.supply_per_mille})));
            rows
        }
        "raids" => {
            let panel = crate::query::raids::panel(&crate::query::RULES, w, owner);
            let mut rows = vec![json!({"kind":"stock","nuclear_bombs":panel.available_nukes[0],"thermonuclear_bombs":panel.available_nukes[1],"allocated_command_power":panel.allocated_command_power,
                "nuclear_progress":panel.nuclear_progress,"nuclear_daily_rate":panel.nuclear_daily_rate,
                "reactors":panel.reactors.iter().map(|r| json!({"state":r.state,"building":r.building,"levels":r.levels,"damaged":r.damaged,"damage_fraction":r.damage_fraction})).collect::<Vec<_>>()})];
            rows.push(json!({"kind":"sam_policy","mode":if panel.sam_policy.0==1{"project_aa_factor"}else{"native_unresolved"},"target_types":panel.sam_policy.1.iter().filter_map(|&k|crate::sim::EquipmentType::from_u8(k).map(|k|k.id())).collect::<Vec<_>>(),"native_probability_verified":false,"native_target_eligibility_verified":false}));
            rows.extend(panel.types.into_iter().map(|r| json!({"kind":"type","id":r.id,"category":r.category,"prepare_days":r.prepare_days,"command_power":r.command_power,"cooldown_days":r.cooldown_days,"fire_only_once":r.once,"equipment":r.equipment})));
            rows.extend(panel.missile_models.into_iter().map(|m|json!({"kind":"missile_model","design":m.design,"name":m.name,"equipment":m.equipment,"stock":m.available,"range_km":m.range_km,"speed_kmh":m.speed_kmh,"production_ready":m.production_ready})));
            rows.extend(panel.missile_production.into_iter().map(|l|json!({"kind":"missile_production","id":l.id,"design":l.design,"equipment":l.equipment,"factories":l.factories})));
            let flight_json=|s:crate::view::raids::MissileFlightView|json!({"kind":if s.damage.is_some(){"missile_result"}else{"missile_flight"},"id":s.id,"launcher":s.launcher,"target":s.target,"design":s.design,"equipment":s.equipment,"amount":s.amount,"mission":s.mission,"launched_hour":s.launched_hour,"due_hour":s.due_hour,"remaining_hours":s.remaining_hours,"payload":s.payload,"effective_payload":s.effective_payload,"damage":s.damage});
            rows.extend(panel.missile_flights.into_iter().map(flight_json));rows.extend(panel.missile_results.into_iter().map(flight_json));
            rows.extend(panel.missile_launchers.into_iter().map(|l|json!({"kind":"missile_launcher","id":l.id,"state":l.state,"ship":l.ship,"slot":l.slot,"province":l.province,"name":l.name,"design":l.design,"equipment":l.equipment,"count":l.count,"capacity":l.capacity,"available":l.available,"busy":l.busy,"sam_enabled":l.sam_enabled})));
            rows.extend(panel.active.into_iter().map(|r| json!({"kind":"active","id":r.id,"raid_type":r.raid_type,"target":r.target,"target_leader":r.target_leader,"target_capture":r.target_capture,"source":r.source,"source_ship":r.source_ship,"victim":r.victim,"unit_kind":r.unit_kind,"unit":r.unit,"risk":r.risk,
                "returning":r.returning,"return_destination":r.return_destination,"return_blocked":r.return_blocked,"result":r.result,
                "missile":r.missile.map(|(design,equipment,amount)|json!({"design":design,"equipment":equipment,"spent":amount})),
                "preparation":r.preparation,"prepare_days":r.prepare_days,"launched":r.launched,"remaining_hours":r.remaining_hours,"chances":r.chances,"launch_blocked":r.launch_blocked,"equipment":r.equipment,
                "launched_hour":r.launched_hour,"arrival_hour":r.arrival_hour,"travel":r.travel.map(|t| json!({"distance_km":t.distance_km,"range_km":t.range_km,"speed_kmh":t.speed_kmh,"hours":t.hours})),
                "route":r.route.map(|p| json!({"mode":p.mode,"provinces":p.provinces,"current_province":p.current_province,"leg":p.leg,"remaining_km":p.remaining_km,"blocked":p.blocked}))})));
            rows.extend(panel.history.into_iter().map(|r| json!({"kind":"result","id":r.id,"raid_type":r.raid_type,"target":r.target,"target_leader":r.target_leader,"target_capture":r.target_capture,"source_ship":r.source_ship,"victim":r.victim,"day":r.day,"hour":r.hour,"outcome":r.outcome,"chances":r.chances})));
            rows.extend(panel.nuclear_strikes.into_iter().map(|s| json!({"kind":"nuclear_strike","id":s.id,"actor":s.actor,"target":s.target,"weapon":s.weapon,
                "launched_hour":s.launched_hour,"due_hour":s.due_hour,"remaining_hours":s.remaining_hours})));
            rows.extend(panel.nuclear_history.into_iter().map(|r| json!({"kind":"nuclear_result","id":r.strike.id,"actor":r.strike.actor,"target":r.strike.target,"weapon":r.strike.weapon,
                "hour":r.strike.due_hour,"victim":r.victim,"strength_damage":r.strength_damage,"aircraft_lost":r.aircraft_lost,"war_support_lost":r.war_support_lost})));
            rows
        }
        "lend_lease" => {
            let mut rows:Vec<Value> = w.commerce.lend_lease.lend_leases.iter().filter(|l| l.sender == owner || l.receiver == owner)
            .map(|l| json!({"kind":"contract","sender":w.st.tags.get(l.sender as usize),"receiver":w.st.tags.get(l.receiver as usize),"next_delivery":l.next_delivery,
                "lines":l.lines.iter().map(|x| json!({"equipment":if x.kind == crate::sim::LEND_LEASE_FUEL {"fuel"} else {crate::sim::EquipmentType::from_u8(x.kind).map_or("unknown", |kind| kind.id())},
                    "model":(x.model != 0).then_some(x.model),"amount":x.amount,"production_share":x.percent,
                    "frequency":if x.daily {"daily"} else if x.monthly {"monthly"} else {"once"},"pending":x.pending})).collect::<Vec<_>>(),"delivered":l.delivered})).collect();
            let origins = |lots:&[crate::view::government::MissileOriginView]| lots.iter().map(|l|json!({"count":l.count,"chain":l.chain})).collect::<Vec<_>>();
            rows.extend(crate::query::government::missile_lend_lease_shipments(w,owner).into_iter().map(|s| json!({
                "kind":"missile_shipment","sender":w.st.tags.get(s.sender as usize),"receiver":w.st.tags.get(s.receiver as usize),
                "model":s.model,"equipment":s.equipment,"cargo_at_departure":s.count,"convoys":s.convoys,"sailed":s.sailed,
                "arrives":s.arrives,"losses_settled_at_arrival":true,"origins":origins(&s.origins)})));
            rows.extend(crate::query::government::missile_lend_lease_inventory(w,owner).into_iter().map(|s| json!({
                "kind":if s.launcher.is_some(){"missile_loaded"}else{"missile_stock"},"launcher":s.launcher,
                "model":s.model,"equipment":s.equipment,"count":s.count,"origins":origins(&s.origins)})));
            rows
        },
        "licenses" => {
            let mut rows = Vec::new();
            rows.extend(w.commerce.equipment_market.production_licensing.access.iter().filter(|a| a.buyer == owner || a.seller == owner)
                .map(|a| json!({"kind":"access","buyer":w.st.tags.get(a.buyer as usize),"seller":w.st.tags.get(a.seller as usize)})));
            rows.extend(w.commerce.equipment_market.production_licensing.requests.iter().filter(|r| r.buyer == owner || r.seller == owner)
                .map(|r| json!({"kind":"request","id":r.id,"buyer":w.st.tags.get(r.buyer as usize),"seller":w.st.tags.get(r.seller as usize),"source":r.source.as_ref().map(license_source),"cost_factor":r.cost_factor as f64/1000.0})));
            rows.extend(w.commerce.equipment_market.production_licensing.imports.iter().filter(|l| l.buyer == owner || l.seller == owner)
                .map(|l| json!({"kind":"license","id":l.id,"buyer":w.st.tags.get(l.buyer as usize),"seller":w.st.tags.get(l.seller as usize),"source":license_source(&l.source),"local_design":l.local_id,"naval":l.snapshot.is_naval(),"active":l.active})));
            rows.extend(w.commerce.equipment_market.licenses.iter().filter(|l|l.licensee==owner||l.licensor==owner).map(|l|json!({"kind":"legacy_license","buyer":w.st.tags.get(l.licensee as usize),"seller":w.st.tags.get(l.licensor as usize),"equipment":l.equipment,"since":l.since,"cost_factor":l.cost_factor as f64/1000.0,"daily_factories":aoww_core::sim::licenses::license_cost(w, l),"remaining_days":aoww_core::sim::licenses::license_cancellation_remaining(w, CountryId(owner),l.licensor,l.licensee,&l.equipment).ok()})));
            rows
        }
        "aircraft_designs" => w.equipment.equipment_designs.get(c).into_iter().flatten().filter(|d| w.st.aircraft_catalog.as_ref().as_ref().is_some_and(|catalog| catalog.airframes.contains_key(&d.plan.equipment)))
            .map(|d| json!({"id":d.id,"name":d.name,"airframe":d.plan.equipment,"modules":d.plan.modules,"ready":aoww_core::sim::equipment_designs::design_technology_ready(w, aoww_types::CountryId(owner),d),"created":d.ready,"obsolete":d.obsolete,"retired":d.retired,
                "missions":w.air.air_service.aircraft_design_profiles.iter().find(|p| p.design==d.id).map(|p| design_missions(&p.allowed_missions)),
                "declared_missions":w.air.air_service.aircraft_design_profiles.iter().find(|p| p.design==d.id).map(|p| &p.allowed_missions)})).collect(),
        "naval_designs" => w.naval.designs.get(c).into_iter().flatten().map(|d| json!({"id":d.id,"name":d.name,"hull":d.hull,"modules":d.modules,"upgrades":d.upgrades,"obsolete":d.obsolete,"retired":d.retired})).collect(),
        "doctrine_banks" => w.research.doctrines.doctrine_mastery_banks.iter().filter(|b| b.owner == owner).map(|b| json!({"grand":b.grand,"track":b.track,"mastery_milli":b.milli,"remainder_micro":b.remainder_micro})).collect(),
        "construction" => {
            let mut rows: Vec<_> = w.production.build_queue.get(c).into_iter().flatten().enumerate().map(|(i, p)| json!({"kind":"project", "index":i,
                "state":crate::query::client::state_intel_inspection(&crate::query::RULES, w,owner,p.state as usize).map(|s| s.id), "province":p.province, "target_province":p.target_province,
                "building":p.kind.vanilla_id(), "progress":p.progress, "cost":aoww_core::sim::special_projects::construction_project_cost(w, owner, p), "repair":p.repair})).collect();
            rows.extend((0..crate::query::client::state_count(w)).filter(|i| aoww_core::country_ai::master_build_allowed(w, owner, aoww_types::cast::to_u32(*i)))
                .filter_map(|i| crate::query::client::state_intel_inspection(&crate::query::RULES, w,owner,i).map(|state| json!({"kind":"state", "state":state.id, "holder":w.st.tags.get(state.holder as usize),
                    "buildings":BUILDINGS.iter().filter(|b| !b.is_provincial()).map(|b| json!({"building":b.vanilla_id(),"available_levels":aoww_core::country_ai::queueable_levels(w, owner,aoww_types::cast::to_u32(i),0,*b)})).collect::<Vec<_>>(),
                    "provinces":state.provinces,"direct_state_modifiers":aoww_core::sim::direct_state_modifiers::direct_state_modifier_rows(w, owner,i)}))));
            rows.extend(aoww_core::sim::catalog_buildings::catalog_building_rows(w, owner));
            rows
        }
        "special_projects" => {
            let panel = crate::query::special_projects::panel(&crate::query::RULES, w, owner);
            let mut rows: Vec<Value> = panel.breakthroughs.iter().map(|(id, points)| json!({"kind":"breakthrough", "specialization":id, "points":points})).collect();
            rows.extend(panel.facilities.iter().map(|f| json!({"kind":"facility", "facility":f.id, "province":f.province,
                "specialization":f.specialization_id,"scientist":f.scientist,"level":f.scientist_level,"injured_days":f.injured_days,"damage":f.damage,
                "supporters":f.supporters,"support_speed":f.support_speed,
                "project":f.active_project,"progress":f.progress,"iteration_days":f.iteration_days,"prototype_time":f.prototype_time,
                "projects":f.projects.iter().map(|p| json!({"project":p.token,"completed":p.completed,"progress":p.progress,"blocked":p.blocked})).collect::<Vec<_>>()})));
            rows.push(json!({"kind":"support_sharing","faction_sharing_bonus":panel.faction_sharing_bonus}));
            rows.extend(panel.equipment_rewards.iter().map(|r|json!({"kind":"equipment_bonus","id":r.id,"name":r.name,"prefix":r.prefix,"project":r.project,
                "equipment":r.equipment,"instant":r.instant,"stats":r.stats.iter().map(|(key,value)|(key.clone(),*value)).collect::<std::collections::BTreeMap<_,_>>()})));
            rows.extend(panel.support_targets.iter().map(|f| json!({"kind":"support_target","facility":f.facility,"host":f.host,"project":f.project,
                "specialization":f.specialization,"filled":f.filled,"limit":f.limit,
                "candidates":f.candidates.iter().map(|s| json!({"scientist":s.id,"name":s.name,"level":s.level})).collect::<Vec<_>>()})));
            rows.extend(panel.supporting.iter().map(|s| json!({"kind":"supporting","scientist":s.id,"name":s.name,"facility":s.facility,"host":s.host,"project":s.project,"active":s.active})));
            rows
        }
        "scientists" => crate::query::special_projects::scientists(&crate::query::RULES, w, owner).into_iter()
            .map(|x| json!({"scientist":x.id,"name":x.name,
                "skills":x.skills.iter().map(|(id,level)| json!({"specialization":id,"level":level})).collect::<Vec<_>>(),
                "traits":x.traits,"injured_days":x.injured_days,"facility":x.facility,"support_facility":x.support_facility,"recruit_cost":aoww_core::sim::special_projects::scientist_recruit_cost(w, owner)})).collect(),
        "trade" => w.commerce.trade.trades.get(c).into_iter().flatten().map(|t| json!({"seller":w.st.tags.get(t.seller as usize),"resource":RESOURCES.get(t.res as usize),
            "factories":t.factories,"manual":t.manual,"sea":t.sea})).collect(),
        "air_recon" => crate::query::government::air_recon_rows(&crate::query::RULES, w,owner).into_iter().map(|r|json!({
            "target":r.appearance.original_tag,"civilian":r.levels[0],"army":r.levels[1],"navy":r.levels[2],"air":r.levels[3],
            "observed_provinces":r.provinces,"observed_fleets":r.fleets,
            "observed_ships":r.ships.iter().map(|s|json!({"ship":s.ship,"zone":s.zone,"fleet":(s.fleet!=0).then_some(s.fleet),"observed_hour":s.observed_hour,"quality":s.quality})).collect::<Vec<_>>()})).collect(),
        "airborne" => {
            let overview=crate::query::paradrop::overview(&crate::query::RULES, w,owner);
            let mut rows:Vec<Value>=overview.plans.into_iter().map(|p|json!({"kind":"airborne_plan","id":p.id,"target":p.target,"divisions":p.divisions,"selected_wings":p.selected_wings,"days_left":p.assessment.days_left})).collect();
            rows.extend(overview.flights.into_iter().map(|f|json!({"kind":"airborne_flight","id":f.id,"plan":f.plan,"division":f.division,"source":f.source,"target":f.target,
                "started_hour":f.started_hour,"last_hour":f.last_hour,"arrived":f.arrived,"cancelled":f.cancelled,"delivered":f.delivered,"departed":f.departed,"survived":f.survived,"cancel_available":f.cancel_available,
                "wings":f.wings.into_iter().map(|a|json!({"wing":a.wing,"base":a.base,"return_base":a.return_base,"phase":a.phase,"departed":a.departed,"survived":a.survived})).collect::<Vec<_>>()})));
            rows.extend(overview.outcomes.into_iter().map(|h|json!({"kind":"airborne_outcome","id":h.id,"division":h.division,"source":h.source,"target":h.target,"started_hour":h.started_hour,"finished_hour":h.finished_hour,"departed":h.departed,"delivered":h.delivered,"result":h.result})));
            rows
        }
        "air" => {
            let stock = aoww_core::sim::air_navy::reserves(w).get(c).copied().unwrap_or_default();
            let mut rows = vec![json!({"kind":"reserve","fighter":stock.fighters,"cas":stock.cas,"strategic_bomber":stock.bombers,"transport":stock.transports,"scout":stock.scouts})];
            match crate::query::client::air_deployment_reserves(&crate::query::RULES, w,owner) {
                Ok(batches)=>rows.extend(batches.into_iter().map(|r|json!({"kind":"reserve_batch","wing_type":wing_type(r.wing_type),"model":r.model,"name":r.name,"available":r.available,"deploy_limit":r.deploy_limit,"unit_identity":{"status":r.identity.status,"unit":r.identity.unit,"capacity":r.identity.capacity,"absolute_max":r.identity.absolute_max,"reason":r.identity.reason}}))),
                Err(reason)=>rows.push(json!({"kind":"reserve_batch_error","reason":reason})),
            }
            rows.extend(crate::query::client::player_air_bases(&crate::query::RULES, w, owner).into_iter().map(|(id, level)| json!({"kind":"base","state":id,"level":level})));
            rows.extend(crate::query::presentation::carrier_air_bases(&crate::query::RULES, w, owner).iter().map(|base| {
                let mut row = carrier_base(base); if let Some(obj) = row.as_object_mut() { obj.insert("kind".into(), json!("carrier_base")); } row
            }));
            rows.extend(w.air.wings.iter().filter(|wing| wing.owner == owner).filter_map(|wing| {
                let orders = crate::query::presentation::air_wing_orders(&crate::query::RULES, w, owner, wing.id)?;
                let assessment = orders.assessment;
                  let mut row=json!({"kind":"wing","id":wing.id,"exile_nationality":crate::query::government::air_wing_nationality(w,owner,wing.id),
                "reinforcement_rule":aoww_core::sim::air_reinforcement::air_reinforcement_rule_name(w, wing.id),"reinforcement_choices":crate::sim::AIR_REINFORCEMENT_RULES.iter().map(|r|r.0).collect::<Vec<_>>(),
                "state":orders.carrier.is_none().then(||crate::query::client::state_intel_inspection(&crate::query::RULES, w,owner,wing.base_state as usize).map(|s|s.id)).flatten(),"wing_type":wing_type(wing.wing_type),"count":wing.count,
                "unit_identity":crate::query::client::air_wing_identity(&crate::query::RULES, w,owner,wing.id).map(|i|json!({"status":i.status,"unit":i.unit,"capacity":i.capacity,"absolute_max":i.absolute_max,"reason":i.reason})),
                "carrier":orders.carrier.as_ref().map(carrier_base),"carrier_choices":orders.carrier_choices.iter().map(carrier_base).collect::<Vec<_>>(),
                "carrier_airborne_planes":aoww_core::sim::carrier_recovery::carrier_airborne_planes(w, wing.id),"carrier_recover_hour":aoww_core::sim::carrier_recovery::carrier_recovery(w, wing.id).map(|r|r.recover_hour),
                "mission":air_mission(wing.mission),"zone":wing.target_zone,
                "experience":orders.experience,"experience_level":orders.experience_level,"training_max":orders.training_max,
                "region_recovery":crate::query::air_recovery::wing(w,owner,wing.id),
                "training_fuel_estimate":orders.training_fuel_estimate,
                "training_fuel_used":orders.training_fuel_used,
                "training_settled_day":orders.training_settled_day,
                "mission_fuel_estimate":orders.mission_fuel_estimate,"mission_fuel_used":orders.mission_fuel_used,
                "flight_settled_day":orders.flight_settled_day,"flight_settled_mission":orders.flight_settled_mission.map(air_mission),
                "fuel_shortfall":orders.fuel_shortfall,
                "completion_day":orders.completion_day,"completed_sorties":orders.completed_sorties,
                "allowed_missions":orders.missions.iter().map(|&(_,m)|air_mission(m)).collect::<Vec<_>>(),
                "assessment":{"blocked":assessment.blocked.map(|reason|reason.text()),"efficiency":assessment.efficiency,"sorties":assessment.sorties,"coverage":assessment.coverage}});if let Some(name)=orders.name && let Some(fields)=row.as_object_mut() {fields.insert("name".into(),json!(name));}Some(row)
            }));
            rows.extend((0..w.st.num_air_zones).map(|zone| json!({"kind":"zone","zone":zone})));
            rows
        }
        "parent_fleets" => super::parent_fleets::query_rows(w,owner),
        "fleets" => {
            let mut rows: Vec<_> = w.naval.fleet_registry.fleets.iter().filter(|f| f.owner == owner).map(|f| json!({"kind":"fleet","id":f.id,
                "port":f.base_prov,"mission":naval_mission(f.mission),"zone":f.target_zone,"capitals":f.capitals,"screens":f.screens,"submarines":f.submarines,"refit_return_locked":crate::query::client::naval_refit_fleet_locked(w,f.id),
                "hold":crate::query::presentation::fleet_orders(w,owner,f.id).and_then(|v|v.hold).map(|h|json!({"stay":h.stay,"port":h.port,"blocked":h.blocked}))})).collect();
            rows.extend((0..w.st.num_sea_zones).map(|zone| json!({"kind":"zone","zone":zone})));
            rows.extend(super::parent_fleets::query_rows(w,owner));
            rows
        }
        "diplomacy_requests" => {
            let mut rows: Vec<_> = w.diplomacy.pending_diplomacy.iter().filter(|r| r.from == owner || r.to == owner).map(|r| json!({"kind":"pending",
                "from":w.st.tags.get(r.from as usize),"to":w.st.tags.get(r.to as usize),"request":request_id(r.kind),"expires":r.expires,"incoming":r.to==owner})).collect();
            rows.extend(w.diplomacy.diplomacy_outcomes.iter().filter(|r| r.from == owner || r.to == owner).map(|r| json!({"kind":"outcome",
                "from":w.st.tags.get(r.from as usize),"to":w.st.tags.get(r.to as usize),"request":request_id(r.kind),"accepted":r.accepted,"day":r.day})));
            rows
        }
        _ => Vec::new(),
    }
}

#[cfg(test)]
#[path = "intel_operations_tests.rs"]
mod intel_network_tests;

#[cfg(test)]
#[path = "missile_lend_lease_tests.rs"]
mod missile_lend_lease_tests;

#[cfg(test)]
#[path = "air_wing_names_tests.rs"]
mod air_wing_name_tests;

#[cfg(all(test, feature = "real-data-tests"))]
#[path = "operations_sea_refuel_player_tests.rs"]
mod sea_refuel_player_tests;
