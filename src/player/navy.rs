//! Player naval yard queries and preflight against the actual runtime operations.
use super::Action;
use crate::sim::CountryId;
use crate::sim::{Command, VoyagePhase, World};
use serde_json::{Value, json};

pub(super) fn query(w: &World, owner: u16) -> Vec<Value> {
    let yard = crate::query::presentation::naval_yard(&crate::query::RULES, w, owner);
    let positions = crate::query::app::naval_ship_positions(&crate::query::RULES, w, owner);
    let mut rows = vec![
        json!({"kind":"capacity", "dockyards":yard.dockyards, "daily_used":yard.daily_used, "repair_limit":yard.repair_limit,"allocation_basis":"work allocated and daily_used record the last daily tick; repair_dockyards previews the current repair-first schedule"}),
    ];
    rows.push(json!({"kind":"shore_rules","cap":w.st.defines.naval_shore.cap,
        "heavy_percent":w.st.defines.naval_shore.heavy_percent,"light_percent":w.st.defines.naval_shore.light_percent,
        "commander_bonus_verified":false,"collateral_verified":false}));
    rows.extend(crate::query::app::naval_shore_sources(&crate::query::RULES, w, owner).into_iter().map(|s| {
        json!({"kind":"shore_source","ship":s.ship,"fleet_id":s.fleet,"province":s.province,
            "heavy_attack":s.heavy,"light_attack":s.light,"raw_fraction":s.raw_fraction})
    }));
    rows.extend(yard.designs.iter().map(|d| {
        json!({"kind":"design","hull":d.hull,"variant":d.variant,"name":d.name,"cost":d.cost,"max_dockyards":d.max_dockyards,
        "next_ship_name":aoww_core::sim::naval_construction::naming_history::preview_naval_ship_name(w, CountryId(owner),&d.hull,d.variant.as_deref()).ok()})
    }));
    rows.extend(yard.ports.iter().map(|p| json!({"kind":"port","province":p.0,"capacity":p.1})));
    rows.extend(yard.work.iter().map(|q| json!({"kind":"work","id":q.id,"ship":q.ship,"hull":q.hull,"variant":q.variant,"name":q.name,"port":q.port,"progress":q.progress,"cost":q.cost,"dockyards":q.dockyards,"allocated":q.allocated,"paused":q.paused,"status":q.status})));
    rows.extend(yard.ships.iter().map(|s| {
        let position=positions.iter().find(|p|p.ship==s.id);
        let status=position.filter(|p|p.transfer_kind.is_some()||p.status=="unknown").map_or(s.status.as_str(),|p|p.status);
        json!({"kind":"ship","id":s.id,"name":s.name,"hull":s.hull,"variant":s.variant,"hp":s.hp,"hp_max":s.hp_max,
            "port":s.port,"configured_port":s.port,"configured_base":position.and_then(|p|p.configured_base),
            "position":position.and_then(|p|p.position),"physical_port":position.and_then(|p|p.physical_port),
            "reserve_ready":position.is_some_and(|p|p.reserve_ready),"status":status,"repair_paused":s.repair_paused,"repair_dockyards":s.repair_dockyards,
            "experience":s.experience,"experience_level":s.experience_level,"training_max":s.training_max,
            "repair_supplier":aoww_core::sim::naval_construction::naval_ship_repair_supplier(w, s.id).and_then(|owner|w.st.tags.get(owner as usize))})
    }));
    rows.extend(
        w.naval
            .port_repair_policies
            .iter()
            .filter(|(_, p)| p.owner == owner)
            .map(|(port, p)| json!({"kind":"port_repair_policy","port":port,"priority":p.priority,"enabled":p.enabled})),
    );
    rows.extend(crate::query::naval_policy::panel(&crate::query::RULES, w, owner).fleets.into_iter().map(|p| {
        json!({"kind":"fleet_engagement_policy",
        "fleet_id":p.fleet,"level":p.aggression,"value":w.st.defines.naval_aggression.values.get(usize::from(p.aggression)),
        "available":p.aggression_error.is_none(),"reason":p.aggression_error,
        "ready_to_join":p.readiness_error.is_none(),"readiness_reason":p.readiness_error})
    }));
    rows.extend(
        w.naval
            .fleet_repair_policies
            .values()
            .filter(|p| p.owner == owner)
            .map(|p| json!({"kind":"fleet_repair_policy","fleet_id":p.fleet,"priority":p.priority,"split":p.split})),
    );
    rows.extend(w.naval.repair_returns.values().filter(|r|r.owner==owner).map(|r|json!({"kind":"repair_return","ship":r.ship,"origin_fleet":r.origin,
        "phase":match r.phase {VoyagePhase::Outbound=>"returning_to_port",VoyagePhase::Docked=>"waiting_in_port",VoyagePhase::Returning=>"rejoining"},"position":r.position(),"destination":r.destination(),"leg":r.leg,"progress_mm":r.progress_mm,"waiting_hours":r.waiting_hours})));
    rows.extend(crate::query::app::naval_refit_voyages(w, owner).into_iter().map(|voyage| {
        json!({"kind":"refit_voyage", "ship":voyage.ship, "work":voyage.work,
            "fleet_id":voyage.fleet, "origin_fleet":voyage.origin, "origin_runtime":voyage.origin_runtime,
            "port":voyage.port, "phase":match voyage.phase {VoyagePhase::Outbound=>"travelling_to_refit",VoyagePhase::Docked=>"docked_refit",VoyagePhase::Returning=>"rejoining"},
            "cancelled":voyage.cancelled, "position":voyage.position,
            "leg":voyage.leg, "progress_mm":voyage.progress_mm,
            "physical_port":voyage.physical_port})
    }));
    rows.extend(positions.into_iter().map(ship_position_json));
    rows
}

pub(super) fn plan(w: &World, owner: u16, action: &Action) -> Result<Command, String> {
    let command = match action {
        Action::NavyBuild { hull, variant, name, port, dockyards } => Command::AirNavy(crate::sim::AirNavyCommand::BuildNamedShip {
            owner: CountryId(owner),
            hull: hull.clone(),
            variant: variant.clone(),
            name: name.clone(),
            port: *port,
            dockyards: *dockyards,
        }),
        Action::NavyRefit { ship, hull, variant, dockyards } => Command::AirNavy(crate::sim::AirNavyCommand::RefitNamedShip {
            owner: CountryId(owner),
            ship: *ship,
            hull: hull.clone(),
            variant: variant.clone(),
            dockyards: *dockyards,
        }),
        Action::NavyWorkPause { id, paused } => {
            Command::AirNavy(crate::sim::AirNavyCommand::SetNavalWorkPaused { owner: CountryId(owner), id: *id, paused: *paused })
        }
        Action::NavyWorkCancel { id } => Command::AirNavy(crate::sim::AirNavyCommand::CancelNavalWork { owner: CountryId(owner), id: *id }),
        Action::NavyRepairLimit { limit } => {
            Command::AirNavy(crate::sim::AirNavyCommand::SetNavalRepairLimit { owner: CountryId(owner), limit: *limit })
        }
        Action::NavyRepairPause { ship, paused } => {
            Command::AirNavy(crate::sim::AirNavyCommand::SetNamedRepairPaused { owner: CountryId(owner), ship: *ship, paused: *paused })
        }
        Action::NavyPortRepair { port, priority, enabled } => Command::AirNavy(crate::sim::AirNavyCommand::SetNavalPortRepairPolicy {
            owner: CountryId(owner),
            port: *port,
            priority: *priority,
            enabled: *enabled,
        }),
        Action::FleetRepairPolicy { fleet_id, priority, split } => Command::AirNavy(crate::sim::AirNavyCommand::SetFleetRepairPolicy {
            owner: CountryId(owner),
            fleet_id: *fleet_id,
            priority: *priority,
            split: *split,
        }),
        Action::FleetAggression { fleet_id, level } => {
            Command::AirNavy(crate::sim::AirNavyCommand::SetFleetAggression { owner: CountryId(owner), fleet_id: *fleet_id, level: *level })
        }
        Action::NavyRefitScuttle { id } => {
            Command::AirNavy(crate::sim::AirNavyCommand::ScuttleNavalRefit { owner: CountryId(owner), id: *id })
        }
        _ => return Err("unknown naval action".into()),
    };
    crate::query::client::naval_validate_command(&crate::query::RULES, w, &command)?;
    Ok(command)
}

#[cfg(test)]
#[path = "navy_unit_tests.rs"]
mod tests;

fn ship_position_json(s: crate::view::navy::NavalShipPositionView) -> Value {
    json!({"kind":"ship_position","ship":s.ship,"fleet_id":s.fleet,
        "configured_port":s.configured_port,"configured_base":s.configured_base,
        "position":s.position,"next":s.next,"leg":s.leg,"progress_mm":s.progress_mm,"last_hour":s.last_hour,
        "physical_port":s.physical_port,"transfer_kind":s.transfer_kind,"target_fleet":s.target_fleet,
        "destination":s.destination,"blocked":s.blocked,"status":s.status,"reserve_ready":s.reserve_ready,
        "manual_transfer_available":s.manual_transfer_available,"transfer_unavailable":s.transfer_unavailable})
}

#[cfg(test)]
#[path = "navy_ordinary_transfer_json_tests.rs"]
mod ordinary_transfer_json_tests;

#[cfg(test)]
#[path = "naval_engagement_tests.rs"]
mod engagement_tests;
