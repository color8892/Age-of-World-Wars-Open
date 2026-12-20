//! Physical docking shared by refit work, port raids and own-force projections.
use aoww_navy::naval_ship_runtime::{FleetId, ShipId, ShipInstance, ShipStatus};
use aoww_world::World;
use aoww_world::types::{Fleet, NavalMission, VoyagePhase};

/// Return the actual docked province, independently of access or ownership.
/// A home port and a Hold order do not override a known voyage position.
pub fn named_ship_physical_port(w: &World, ship: u64) -> Option<u32> {
    let instance = w.naval.runtime.ship(ShipId(ship))?;
    physical_port(w, instance, |owner, fleet| {
        w.naval.fleet_registry.fleets.iter().find(|order| order.owner == owner && w.naval.fleets.get(&order.id) == Some(&fleet))
    })
}

/// Return the actual docked province of a task force's first active named
/// hull, or `f.base_prov` for an anonymous fleet.
pub fn fleet_task_force_physical_port(w: &World, f: &Fleet) -> Option<u32> {
    let Some(&runtime) = w.naval.fleets.get(&f.id) else {
        return Some(f.base_prov);
    };
    let fleet = w.naval.runtime.fleet(runtime)?;
    fleet
        .members
        .iter()
        .filter_map(|&id| w.naval.runtime.ship(ShipId(id)))
        .find(|s| s.status != ShipStatus::Sunk && s.owner == f.owner && s.fleet == Some(runtime))
        .and_then(|s| physical_port(w, s, |_, _| Some(f)))
}

/// The batched projection already has the instance and can index the initial
/// orders. Only consult those orders if no explicit position takes precedence.
pub(crate) fn physical_port<'a>(
    w: &World,
    instance: &ShipInstance,
    initial_order: impl FnOnce(u16, FleetId) -> Option<&'a Fleet>,
) -> Option<u32> {
    let ship = instance.id.0;
    if instance.status == ShipStatus::Sunk || instance.hp <= 0.0 {
        return None;
    }
    // Ordinary detach/merge is still a voyage even at its departure vertex.
    // Arrival clears the record and establishes the real reserve dock.
    if w.naval.transfer_voyages.contains_key(&ship) || crate::naval_condition::naval_ship_in_chase(w, ship) {
        return None;
    }
    let land = |province: u32| w.st.land.get(province as usize) == Some(&true);
    if let Some(voyage) = w.naval.repair_returns.get(&ship) {
        if voyage.phase != VoyagePhase::Docked || voyage.progress_mm != 0 {
            return None;
        }
        return voyage.route.get(voyage.leg as usize).copied().filter(|&p| land(p));
    }
    if let Some(fleet) = instance.fleet {
        let position = w
            .naval
            .navigation_runtime
            .fleets
            .binary_search_by_key(&fleet.0, |row| row.fleet)
            .ok()
            .and_then(|i| w.naval.navigation_runtime.fleets.get(i));
        if let Some(position) = position {
            if position.progress_mm != 0 {
                return None;
            }
            return position.route.get(position.leg as usize).copied().filter(|&p| land(p));
        }
        // Initial OOB fleets have no navigation row yet. Require a real
        // matching initial base and Hold; never turn an unknown Patrol into a dock.
        let order = initial_order(instance.owner, fleet)?;
        if order.mission != NavalMission::Hold || instance.home_port != Some(order.base_prov) {
            return None;
        }
    }
    let port = instance.home_port?;
    (land(port) && (w.st.naval_base_provinces.contains(&port) || aoww_world::helpers::built_naval_base_level(w, port) > 0)).then_some(port)
}
