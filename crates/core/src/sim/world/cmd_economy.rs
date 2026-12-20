//! Player and AI commands: production lines, training, construction, railways and trade.
//! Routed here from `World::apply_command`.

use super::command_error::CommandError;
use super::{Command, CountryId, EconomyCommand, World};
use crate::country_ai::queue_repairs;
use crate::country_ai::queue_state_repairs;
use crate::sim::catalog_buildings::cancel_catalog_construction;
use crate::sim::catalog_buildings::move_catalog_construction;
use crate::sim::catalog_buildings::queue_catalog_constructions;
use crate::sim::economy_host::CORE_ECONOMY_HOST;
use crate::sim::equipment_conversion::set_equipment_conversion;
use crate::sim::equipment_designs::set_production_design;
use crate::sim::mio::attach_mio_policy;
use crate::sim::supply::railway::set_hub_motorization;
use crate::sim::world_commands::apply_statecraft_reporting;
use crate::sim::world_commands::cancel_training_at;
use crate::sim::world_commands::reconcile_after_commands;
use aoww_sim_economy::{mio, production_lines, queues};

pub fn military_factory_counts(w: &World) -> Vec<u32> {
    aoww_sim_economy::factory_capacity::military_factory_counts(w, &CORE_ECONOMY_HOST)
}

pub fn bounded_production_factories(w: &World, owner: CountryId, line_id: Option<u32>, requested: u32) -> u32 {
    aoww_sim_economy::factory_capacity::bounded_production_factories(w, &CORE_ECONOMY_HOST, owner, line_id, requested)
}

/// Player-facing production edits return the core refusal and commit only on
/// success, including any model binding and the usual command reconciliation.
/// Legacy AI commands retain their bounded-factory behavior below.
pub(crate) fn try_apply_production_command(w: &mut World, command: &Command) -> Result<(), CommandError> {
    let Command::Economy(cmd) = command else { return Err(CommandError::WrongDomain("production")) };
    let (owner, line, kind, factories) = match *cmd {
        EconomyCommand::AddProductionLine { owner, equipment_type, factories } => (owner, None, equipment_type, factories),
        EconomyCommand::SetProductionLine { owner, line_id, equipment_type, factories } => {
            (owner, Some(line_id), equipment_type, factories)
        }
        _ => return Err(CommandError::WrongDomain("production")),
    };
    if w.alive.get(owner.index()) != Some(&true) {
        return Err(CommandError::InvalidOwner(owner));
    }
    if bounded_production_factories(w, owner, line, factories) != factories {
        return Err(CommandError::Insufficient("military factories"));
    }
    let mut staged = w.clone();
    if let Some(id) = line {
        production_lines::set(&mut staged, &CORE_ECONOMY_HOST, owner, id, kind, factories)?;
    } else {
        add_production_line(&mut staged, owner, kind, factories)?;
    }
    reconcile_after_commands(&mut staged);
    *w = staged;
    Ok(())
}

fn add_production_line(w: &mut World, owner: CountryId, kind: super::EquipmentType, factories: u32) -> Result<(), CommandError> {
    if owner.index() >= w.production.production_lines.len() {
        return Err(CommandError::InvalidOwner(owner));
    }
    Ok(production_lines::add(w, &CORE_ECONOMY_HOST, owner, kind, factories)?)
}

pub(super) fn apply_economy(w: &mut World, cmd: &EconomyCommand) -> Result<(), CommandError> {
    match cmd {
        EconomyCommand::AttachMioPolicy { owner, mio, policy } => {
            attach_mio_policy(w, *owner, *mio, *policy);
        }
        EconomyCommand::CreatePlayerDesign { owner, equipment, name, parent, modules, upgrades } => {
            crate::sim::equipment_designs::create_player_design_with_upgrades(w, *owner, equipment, name, *parent, modules, upgrades)?;
        }
        EconomyCommand::CreatePlayerDesignWithMio { owner, equipment, name, parent, modules, upgrades, organization } => {
            mio::create_design(w, &CORE_ECONOMY_HOST, *owner, equipment, name, *parent, modules, upgrades, organization.as_deref())?
        }
        EconomyCommand::CreateAircraftDesign { owner, airframe, name, modules } => {
            crate::sim::aircraft_designs::create_aircraft_design(w, *owner, airframe, name, modules)?;
        }
        EconomyCommand::CreateAircraftDesignWithMio { owner, airframe, name, modules, mio } => {
            crate::sim::aircraft_designs::create_aircraft_design_with_mio(w, *owner, airframe, name, modules, *mio)?;
        }
        EconomyCommand::DeriveAircraftDesign { owner, parent, name, modules, mio } => {
            crate::sim::aircraft_designs::create_derived_aircraft_design(w, *owner, *parent, name, modules, *mio)?;
        }
        EconomyCommand::SetEquipmentConversion { owner, line_id, source } => {
            set_equipment_conversion(w, *owner, *line_id, *source)?;
        }
        EconomyCommand::AddDesignProduction { owner, design_id, factories } => {
            if owner.index() < w.st.n_countries {
                let factories = crate::sim::cmd_economy::bounded_production_factories(w, *owner, None, *factories);
                crate::sim::equipment_designs::add_design_production(w, *owner, *design_id, factories, 0.0, None, true)?;
            }
        }
        EconomyCommand::SetProductionDesign { owner, line_id, design_id } => {
            if owner.index() < w.st.n_countries {
                set_production_design(w, *owner, *line_id, *design_id)?;
            }
        }
        EconomyCommand::SetProductionLine { owner, line_id, equipment_type, factories } => {
            let factories = bounded_production_factories(w, *owner, Some(*line_id), *factories);
            production_lines::set(w, &CORE_ECONOMY_HOST, *owner, *line_id, *equipment_type, factories)?;
        }
        EconomyCommand::AddProductionLine { owner, equipment_type, factories } => {
            let factories = bounded_production_factories(w, *owner, None, *factories);
            add_production_line(w, *owner, *equipment_type, factories)?;
        }
        EconomyCommand::Recruit { owner, template, count } => {
            if owner.index() >= w.training_state.templates.len() {
                return Err(CommandError::InvalidOwner(*owner));
            }
            queues::recruit(w, &CORE_ECONOMY_HOST, *owner, *template, *count)?;
        }
        EconomyCommand::RecruitColonial { owner, subject, template, count } => {
            queues::recruit_colonial(w, &CORE_ECONOMY_HOST, *owner, *subject, *template, *count)?
        }
        EconomyCommand::SetTrainingPriority { owner, index, count, priority } => {
            queues::set_priority(w, *owner, *index, *count, *priority)?
        }
        EconomyCommand::SetTrainingLocation { owner, index, count, state } => queues::set_location(w, *owner, *index, *count, *state)?,
        EconomyCommand::ResizeTrainingRun { owner, index, count, increase } => {
            queues::resize(w, &CORE_ECONOMY_HOST, *owner, *index, *count, *increase, cancel_training_at)?
        }
        EconomyCommand::CancelTraining { owner, index } => {
            let c = owner.index();
            cancel_training_at(w, c, *index as usize);
        }
        EconomyCommand::Build { owner, state, province, kind, count } => {
            queues::build(w, &CORE_ECONOMY_HOST, *owner, *state, *province, *kind, *count)
        }
        EconomyCommand::ConvertFactories { owner, state, to_military, count } => {
            queues::convert_factories(w, *owner, *state, *to_military, *count)?
        }
        EconomyCommand::BuildRailway { owner, start, target, levels } => {
            queues::build_railway(w, &CORE_ECONOMY_HOST, *owner, *start, *target, *levels)?
        }
        EconomyCommand::QueueRepairs { owner } => {
            queue_repairs(w, owner.raw());
        }
        EconomyCommand::QueueCatalogConstruction { owner, state, province, building, repair, count } => {
            queue_catalog_constructions(w, *owner, *state as usize, *province, building, *repair, *count)?;
        }
        EconomyCommand::CancelCatalogConstruction { owner, index } => {
            cancel_catalog_construction(w, *owner, *index)?;
        }
        EconomyCommand::MoveCatalogConstruction { owner, index, up } => {
            move_catalog_construction(w, *owner, *index, *up)?;
        }
        EconomyCommand::QueueStateRepairs { owner, state } => {
            queue_state_repairs(w, owner.raw(), *state);
        }
        EconomyCommand::SetHubMotorization { owner, province, level } => {
            set_hub_motorization(w, *owner, *province, *level);
        }
        EconomyCommand::AddTrade { owner, seller: CountryId(seller), res } => {
            crate::sim::trade::add_trade(w, aoww_types::CountryId(owner.raw()), aoww_types::CountryId(*seller), *res)
        }
        EconomyCommand::CancelTrade { owner, seller: CountryId(seller), res } => {
            if let Some(c) = w.commerce.trade.trades.get_mut(owner.index()) {
                c.retain(|t| !(t.seller == *seller && t.res == *res));
            }
        }
        EconomyCommand::CancelTradesOf { owner, res } => {
            if let Some(c) = w.commerce.trade.trades.get_mut(owner.index()) {
                c.retain(|t| t.res != *res);
            }
        }
        EconomyCommand::CancelBuild { owner, index } => {
            if let Some(q) = w.production.build_queue.get_mut(owner.index())
                && (*index as usize) < q.len()
            {
                q.remove(*index as usize);
            }
        }
        EconomyCommand::MoveBuild { owner, index, up } => {
            if let Some(q) = w.production.build_queue.get_mut(owner.index()) {
                let i = *index as usize;
                if *up && i > 0 && i < q.len() {
                    q.swap(i - 1, i);
                } else if !*up && i + 1 < q.len() {
                    q.swap(i, i + 1);
                }
            }
        }
        EconomyCommand::RemoveProductionLine { owner, line_id } => {
            production_lines::remove(w, &CORE_ECONOMY_HOST, *owner, *line_id);
        }
        EconomyCommand::UnlockMioTrait { owner, organization, trait_token } => {
            mio::unlock_named_trait(w, &CORE_ECONOMY_HOST, *owner, organization, trait_token)?;
        }
        EconomyCommand::SetMarketOffer { .. }
        | EconomyCommand::BuyFromMarket { .. }
        | EconomyCommand::SetMarketModelOffer { .. }
        | EconomyCommand::BuyModelFromMarket { .. }
        | EconomyCommand::CancelPurchase { .. }
        | EconomyCommand::AssignMio { .. } => {
            apply_statecraft_reporting(w, &Command::Economy(cmd.clone()))?;
        }
    }
    Ok(())
}
