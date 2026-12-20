//! Preserve physical deployed aircraft and reserve batches under the existing civil split ratio.
use crate::NavalAirHost;
use crate::aircraft_service::commit_aircraft_service_with_crew;
use crate::aircraft_service::ledger_source;
use crate::aircraft_service::transfers::prepare_aircraft_role;
use aoww_air_service::{AircraftServiceLedger, ServiceModelSource, ServiceRole, StockEntry};
use aoww_world::World;

fn index(role: ServiceRole) -> usize {
    match role {
        ServiceRole::Fighter => 0,
        ServiceRole::Cas => 1,
        ServiceRole::Bomber => 2,
        ServiceRole::Scout => 3,
        ServiceRole::Transport => 4,
    }
}

pub fn prepare_civil_aircraft(w: &mut World, host: &dyn NavalAirHost, parent: u16) -> Result<(), String> {
    let source = ledger_source(w, host);
    let mut ledger = w.air.air_service.aircraft_service.clone();
    ledger.check_invariants(&source)?;
    for role in [ServiceRole::Fighter, ServiceRole::Cas, ServiceRole::Bomber, ServiceRole::Scout, ServiceRole::Transport] {
        prepare_aircraft_role(w, &mut ledger, parent, role, &source)?;
    }
    ledger.check_invariants(&source)?;
    commit_aircraft_service_with_crew(w, host, ledger, true)
}

/// Only unassigned stock moves here. Whole deployed wings have already followed their bases.
/// The existing aggregate ratio supplies exact per-role quantities; deterministic stock
/// order preserves identity, origin and property correlation without issuing new equipment.
pub fn split_civil_aircraft_reserves(
    w: &mut World,
    host: &dyn NavalAirHost,
    parent: u16,
    rebel: u16,
    mut quantities: [u32; 5],
) -> Result<(), String> {
    let source = ledger_source(w, host);
    let mut ledger = w.air.air_service.aircraft_service.clone();
    let mut transfers = Vec::new();
    let mut cargo = Vec::new();
    for entry in ledger.snapshot().stock.into_iter().filter(|e| e.owner == parent) {
        let role = match entry.model {
            None => entry.role,
            Some(id) => source.resolve_model(id).map_err(|e| e.to_string())?.ok_or("unknown civil aircraft reserve model")?.role,
        };
        let i = index(role);
        let Some(qty) = quantities.get_mut(i) else {
            continue;
        };
        let count = (*qty).min(entry.count);
        if count == 0 {
            continue;
        }
        *qty -= count;
        let mut physical = ledger.take_stock_physical_batches(parent, role, entry.model, count, entry.count)?;
        for row in &mut physical {
            row.owner = rebel;
        }
        cargo.extend(physical);
        transfers.push((entry, role, count));
    }
    if quantities.iter().any(|&n| n != 0) {
        return Err("civil aircraft reserve ledger does not cover the requested physical split".into());
    }
    let mut snapshot = ledger.snapshot();
    for (entry, role, count) in transfers {
        let same = |e: &StockEntry, owner| e.owner == owner && e.model == entry.model && (e.model.is_some() || e.role == role);
        snapshot.stock.iter_mut().find(|e| same(e, parent)).ok_or("missing civil aircraft reserve source")?.count -= count;
        if let Some(target) = snapshot.stock.iter_mut().find(|e| same(e, rebel)) {
            target.count = target.count.checked_add(count).ok_or("civil aircraft reserve overflow")?;
        } else {
            snapshot.stock.push(StockEntry { owner: rebel, role, model: entry.model, count });
        }
    }
    snapshot.stock.retain(|e| e.count > 0);
    let mut ledger = AircraftServiceLedger::restore(snapshot).map_err(|e| e.to_string())?;
    ledger.receive_stock_physical_batches(&cargo)?;
    ledger.check_invariants(&ledger_source(w, host))?;
    commit_aircraft_service_with_crew(w, host, ledger, false)
}
