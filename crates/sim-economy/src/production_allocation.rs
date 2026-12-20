use crate::{EquipmentType, ProductionLine};
/// Price a production gap in factory work, including the current manufacturer's
/// rounded item cost and capacity. A stopped line cannot absorb a new allocation.
pub fn factory_work_per_item(base: i64, bonus: aoww_economy::mio::MioProduction) -> Option<i64> {
    let capacity = 1.0 + f64::from(bonus.capacity);
    if base <= 0 || base == i64::MAX || capacity <= 0.0 {
        return None;
    }
    let price = crate::production::adjusted_ic_cost(base, bonus.cost);
    Some(aoww_types::cast::f64_to_i64((price as f64 / capacity).round().max(1.0)))
}

/// The equipment kind an AI strategy's production role names. Roles the engine has no category
/// line for (heavy fighters, naval and carrier aircraft, convoys) name none and are ignored.
pub fn strategy_role_kind(role: &str) -> Option<EquipmentType> {
    Some(match role {
        "infantry" => EquipmentType::InfantryWeapons,
        "support" => EquipmentType::SupportEquipment,
        "artillery" => EquipmentType::Artillery,
        "armor" => EquipmentType::Tanks,
        "motorized" => EquipmentType::Motorized,
        "anti_tank" => EquipmentType::AntiTank,
        "anti_air" => EquipmentType::AntiAir,
        "fighter" => EquipmentType::Fighter,
        "cas" => EquipmentType::Cas,
        "tactical_bomber" | "strategic_bomber" => EquipmentType::Bomber,
        "scout_plane" => EquipmentType::Scout,
        "air_transport" => EquipmentType::Transport,
        "train" => EquipmentType::Train,
        _ => return None,
    })
}

/// Raises each producible kind to its strategy minimum, one factory at a time from the largest
/// other share (ties to the earlier), never below one factory on infantry weapons.
pub fn apply_min_factories(
    ready: impl Fn(&ProductionLine) -> bool,
    mut shares: Vec<(EquipmentType, u32)>,
    mins: &[(EquipmentType, u32)],
) -> Vec<(EquipmentType, u32)> {
    let mut floors = vec![(EquipmentType::InfantryWeapons, 1u32)];
    for &(kind, min) in mins {
        let probe = ProductionLine {
            id: 0,
            equipment_type: kind,
            factories: 1,
            efficiency: 0,
            progress: 0,
            penalty: 0,
            design_id: 0,
            remaining: None,
        };
        if min == 0 || !ready(&probe) {
            continue;
        }
        let at = match shares.iter().position(|(k, _)| *k == kind) {
            Some(i) => i,
            None => {
                shares.push((kind, 0));
                shares.len() - 1
            }
        };
        while shares.get(at).is_some_and(|s| s.1 < min) {
            let Some(donor) = shares
                .iter()
                .enumerate()
                .filter(|&(i, (k, n))| i != at && *n > floors.iter().filter(|(kind, _)| kind == k).map(|(_, n)| *n).max().unwrap_or(0))
                .max_by_key(|&(i, (_, n))| (*n, std::cmp::Reverse(i)))
                .map(|(i, _)| i)
            else {
                break;
            };
            if let Some(d) = shares.get_mut(donor) {
                d.1 -= 1;
            }
            if let Some(s) = shares.get_mut(at) {
                s.1 += 1;
            }
        }
        floors.push((kind, min));
    }
    shares.retain(|&(_, n)| n > 0);
    shares
}

pub fn allocate_factories(scores: &[(EquipmentType, u128)], budget: u32) -> Vec<(EquipmentType, u32)> {
    let total: u128 = scores.iter().map(|&(_, s)| s).sum();
    if total == 0 {
        return vec![(EquipmentType::InfantryWeapons, budget)];
    }
    let mut out: Vec<(EquipmentType, u32)> = Vec::with_capacity(scores.len());
    let mut fractions = Vec::with_capacity(scores.len());
    let mut given = 0u32;
    for (i, &(kind, score)) in scores.iter().enumerate() {
        let numerator = u128::from(budget) * score;
        let whole = u32::try_from(numerator / total).unwrap_or(budget);
        out.push((kind, whole));
        given += whole;
        fractions.push((i, numerator % total));
    }
    fractions.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    for &(i, _) in fractions.iter().take(aoww_types::cast::to_usize(budget.saturating_sub(given))) {
        if let Some(share) = out.get_mut(i) {
            share.1 += 1;
        }
    }
    out.retain(|&(_, n)| n > 0);
    out
}

#[cfg(test)]
include!("production_allocation_direct_tests.rs");
