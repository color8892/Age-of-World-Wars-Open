use crate::script::World;
use crate::sim::CountryId;

// Deployed means assigned to a wing, including idle wings. Anonymous aircraft
// have only a service role, so they cannot establish a specialist subtype.
pub(super) fn deployed_aircraft(w: &World, owner: CountryId, kind: Option<&str>) -> Option<u64> {
    use aoww_world::types::AirWingType;
    let role = match kind {
        None | Some("heavy_fighter" | "naval_bomber" | "tactical_bomber") => None,
        Some("fighter") => Some(AirWingType::Fighter),
        Some("cas") => Some(AirWingType::CAS),
        Some("strategic_bomber") => Some(AirWingType::StrategicBomber),
        Some("transport_plane") => Some(AirWingType::Transport),
        Some("scout_plane") => Some(AirWingType::Scout),
        _ => return None,
    };
    let mut count = 0u64;
    for wing in w.air.wings.iter().filter(|a| a.owner == owner.raw() && a.count > 0) {
        let Some(kind) = kind else {
            count += u64::from(wing.count);
            continue;
        };
        let generic = role == Some(wing.wing_type);
        let Some(batch) = w.air.air_service.aircraft_service.wing_assignment(wing.id) else {
            if generic {
                count += u64::from(wing.count);
            }
            continue;
        };
        if generic {
            count += u64::from(batch.anonymous);
        }
        for (&model, &planes) in &batch.named {
            let design = w.equipment.equipment_designs.iter().flatten().find(|d| d.id == model)?;
            let types = w.st.equipment.equipment_types(&design.plan.equipment);
            if types.contains(kind) || (types.is_empty() && generic) {
                count += u64::from(planes);
            }
        }
    }
    Some(count)
}
