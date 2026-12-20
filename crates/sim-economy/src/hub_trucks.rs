//! Physically reserved hub trucks, including named model and donor lots.
use crate::equipment_inventory::named_equipment_kinds;
use crate::{EconomyCommandError, EconomyHost};
pub use aoww_logistics::trucks::HubTruckAllocation;
use aoww_types::{CountryId, NONE, Pairs};
use aoww_world::{Bin, HUB_MOTORIZATION_LEVELS, World, built_supply_hub_level, supply_hub_level};

pub fn hub_motorization_truck_cost(level: u8, defines: &aoww_data::defines::Defines) -> i64 {
    let level = level.min(HUB_MOTORIZATION_LEVELS) as f32;
    aoww_types::cast::f32_to_i64(
        (defines.supply_hub_full_motorization_truck_cost.max(0.0) * level / f32::from(HUB_MOTORIZATION_LEVELS)).round(),
    )
}

/// Split the full bonus into diminishing increments across the vanilla two
/// motorization levels, so level 2 sums to exactly FULL_MOTORIZATION_BONUS.
pub fn hub_motorization_bonus(level: u8, defines: &aoww_data::defines::Defines) -> f32 {
    let level = level.min(HUB_MOTORIZATION_LEVELS) as usize;
    if level == 0 {
        return 0.0;
    }
    let decay = defines.supply_hub_motorization_marginal_effect_decay.max(1.0);
    let weights = [1.0, 1.0 / decay];
    let total: f32 = weights.iter().sum();
    let selected: f32 = weights.get(..level).unwrap_or_default().iter().sum();
    defines.supply_hub_full_motorization_bonus.max(0.0) * selected / total
}

pub fn hub_motorization_check(
    w: &World,
    host: &dyn EconomyHost,
    owner: CountryId,
    province: u32,
    level: u8,
) -> Result<(), EconomyCommandError> {
    let c = owner.index();
    let p = province as usize;
    if c >= w.st.n_countries || w.controller.get(p).copied() != Some(owner) || supply_hub_level(w, province) == 0 {
        return Err(EconomyCommandError::forbidden("motorization requires an owned working supply hub"));
    }
    if level > HUB_MOTORIZATION_LEVELS {
        return Err(EconomyCommandError::invalid("motorization level exceeds native maximum"));
    }
    let record = w
        .logistics
        .hub_truck_allocations
        .binary_search_by_key(&province, |r| r.province)
        .ok()
        .and_then(|i| w.logistics.hub_truck_allocations.get(i));
    let assigned_owner = record.map_or_else(|| w.logistics.hub_motorization_owner.get(p).copied().unwrap_or(NONE), |r| r.owner);
    let held = record
        .map_or_else(|| hub_motorization_truck_cost(w.logistics.hub_motorization.get(p).copied().unwrap_or(0), &w.st.defines), |r| r.held);
    if assigned_owner != NONE && assigned_owner != owner && held > 0 {
        return Err(EconomyCommandError::conflict(format!(
            "hub still holds {held} trucks assigned by country {assigned_owner}; capture/return settlement is unresolved"
        )));
    }
    let before = if assigned_owner == owner { held } else { 0 };
    let target = hub_motorization_truck_cost(level, &w.st.defines);
    let trucks = w
        .equipment
        .stockpiles
        .get(c)
        .and_then(|r| r.get(aoww_logistics::equipment_types::EquipmentType::Motorized as usize).copied())
        .unwrap_or(0);
    if target > before && trucks < target - before {
        return Err(EconomyCommandError::insufficient("insufficient actual national trucks for requested motorization"));
    }
    if target < before && trucks.checked_add(before - target).is_none() {
        return Err(EconomyCommandError::forbidden("truck refund would overflow national inventory"));
    }
    host.prospective_hub_truck_sources_checked(w, owner, province, level)
}

pub fn live_hub_trucks_at(w: &World, province: u32) -> i64 {
    let p = province as usize;
    w.logistics.hub_truck_allocations.binary_search_by_key(&province, |r| r.province).ok().map_or_else(
        || {
            // A pre-v165 world not yet materialized still has its physical debit.
            if w.logistics.hub_motorization_owner.get(p).copied() == w.controller.get(p).map(|c| c.raw()) {
                w.logistics.hub_motorization.get(p).map_or(0, |&level| hub_motorization_truck_cost(level, &w.st.defines))
            } else {
                0
            }
        },
        |i| w.logistics.hub_truck_allocations.get(i).filter(|r| w.controller.get(p) == Some(&CountryId(r.owner))).map_or(0, |r| r.held),
    )
}

pub fn materialize_hub_trucks_at(w: &mut World, province: u32) {
    let (mut econ, read) = crate::world_view::split(w);
    materialize_hub_trucks_at_in(&mut econ, &read, province)
}

pub fn materialize_hub_trucks_at_in(
    econ: &mut crate::world_view::EconomyMut<'_>,
    read: &crate::world_view::EconomyRead<'_>,
    province: u32,
) {
    if econ.logistics.hub_truck_allocations.binary_search_by_key(&province, |r| r.province).is_ok() {
        return;
    }
    let p = province as usize;
    let Some(&level) = econ.logistics.hub_motorization.get(p) else {
        return;
    };
    let owner = econ.logistics.hub_motorization_owner.get(p).copied().unwrap_or(NONE);
    let held = hub_motorization_truck_cost(level, &read.st.defines);
    if level == 0 || owner == NONE || held <= 0 {
        return;
    }
    let i = econ.logistics.hub_truck_allocations.partition_point(|r| r.province < province);
    econ.logistics.hub_truck_allocations.insert(i, HubTruckAllocation { province, owner, held, lots: Default::default() });
}

pub fn loss_hub_trucks(w: &mut World, province: u32, count: i64) -> i64 {
    let (mut econ, read) = crate::world_view::split(w);
    loss_hub_trucks_in(&mut econ, &read, province, count)
}

/// [`loss_hub_trucks`] over the economy's state and the Core state it reads.
pub fn loss_hub_trucks_in(
    econ: &mut crate::world_view::EconomyMut<'_>,
    read: &crate::world_view::EconomyRead<'_>,
    province: u32,
    count: i64,
) -> i64 {
    if count <= 0 {
        return 0;
    }
    crate::truck_wear::settle_truck_natural_wear_at_in(econ, read, read.military_hour());
    materialize_hub_trucks_at_in(econ, read, province);
    let Ok(i) = econ.logistics.hub_truck_allocations.binary_search_by_key(&province, |r| r.province) else {
        return 0;
    };
    let Some(r_owner) = econ.logistics.hub_truck_allocations.get(i).map(|r| r.owner) else {
        return 0;
    };
    if read.controller.get(province as usize) != Some(&CountryId(r_owner)) {
        return 0;
    }
    let kinds = aoww_world::shared_reads::named_equipment_kinds_of(econ.equipment);
    let Some(r) = econ.logistics.hub_truck_allocations.get_mut(i) else {
        return 0;
    };
    let lost = count.min(r.held);
    aoww_logistics::lots::take_lots(&mut r.lots, &kinds, aoww_logistics::equipment_types::EquipmentType::Motorized as usize, r.held, lost);
    r.held -= lost;
    lost
}

pub fn hub_motorization_actual_bonus(w: &World, province: u32) -> f32 {
    let p = province as usize;
    let level = w.logistics.hub_motorization.get(p).copied().unwrap_or(0);
    let target = hub_motorization_truck_cost(level, &w.st.defines);
    if target <= 0 {
        return 0.0;
    }
    hub_motorization_bonus(level, &w.st.defines) * (live_hub_trucks_at(w, province) as f32 / target as f32).clamp(0.0, 1.0)
}

pub fn resize_hub_trucks(w: &mut World, owner: CountryId, province: u32, level: u8) -> bool {
    let (mut econ, read) = crate::world_view::split(w);
    resize_hub_trucks_in(&mut econ, &read, owner, province, level)
}

/// [`resize_hub_trucks`] over the economy's state and the Core state it reads.
pub fn resize_hub_trucks_in(
    econ: &mut crate::world_view::EconomyMut<'_>,
    read: &crate::world_view::EconomyRead<'_>,
    owner: CountryId,
    province: u32,
    level: u8,
) -> bool {
    crate::truck_wear::settle_truck_natural_wear_at_in(econ, read, read.military_hour());
    materialize_hub_trucks_at_in(econ, read, province);
    let c = owner.index();
    let i = econ.logistics.hub_truck_allocations.binary_search_by_key(&province, |r| r.province).ok();
    let alloc = i.and_then(|idx| econ.logistics.hub_truck_allocations.get(idx));
    if alloc.is_some_and(|r| r.owner != owner && r.held > 0) {
        return false;
    }
    let before = alloc.filter(|r| r.owner == owner).map_or(0, |r| r.held);
    let target = hub_motorization_truck_cost(level, &read.st.defines);
    let kind = aoww_logistics::equipment_types::EquipmentType::Motorized as usize;
    let Some(trucks) = econ.equipment.stockpiles.get(c).and_then(|r| r.get(kind).copied()) else {
        return false;
    };
    if target > before && trucks < target - before {
        return false;
    }
    if target < before && trucks.checked_add(before - target).is_none() {
        return false;
    }
    let mut record = i.map(|i| econ.logistics.hub_truck_allocations.remove(i)).filter(|r| r.owner == owner).unwrap_or(HubTruckAllocation {
        province,
        owner: owner.raw(),
        ..Default::default()
    });
    if target > before {
        let (sent, lots) = crate::equipment_inventory::draw_equipment_named_in(econ, c, kind, target - before, false);
        debug_assert_eq!(sent, target - before);
        record.lots.merge(lots);
    } else if target < before {
        let kinds = aoww_world::shared_reads::named_equipment_kinds_of(econ.equipment);
        let returned = before - target;
        let lots = aoww_logistics::lots::take_lots(&mut record.lots, &kinds, kind, before, returned);
        if let Some(slot) = econ.equipment.stockpiles.get_mut(c).and_then(|r| r.get_mut(kind)) {
            *slot += returned;
        }
        if let Some(inv_c) = econ.equipment.named_inventory.stock.get_mut(c) {
            inv_c.merge(lots);
        }
    }
    record.held = target;
    if level > 0 {
        let i = econ.logistics.hub_truck_allocations.partition_point(|r| r.province < province);
        econ.logistics.hub_truck_allocations.insert(i, record);
    }
    true
}

pub fn hub_trucks_valid(w: &World) -> bool {
    let kinds = named_equipment_kinds(w);
    let kind = aoww_logistics::equipment_types::EquipmentType::Motorized as usize;
    w.logistics.hub_truck_allocations.pairs().all(|r| r[0].province < r[1].province)
        && w.logistics.hub_truck_allocations.iter().all(|r| {
            let p = r.province as usize;
            let mot_owner = w.logistics.hub_motorization_owner.get(p).copied().unwrap_or(NONE);
            let mot_lvl = w.logistics.hub_motorization.get(p).copied().unwrap_or(0);
            (r.owner as usize) < w.st.n_countries
                && p < w.controller.len()
                && built_supply_hub_level(w, r.province) > 0
                && r.held >= 0
                && r.held <= hub_motorization_truck_cost(HUB_MOTORIZATION_LEVELS, &w.st.defines)
                && ((mot_owner == r.owner && mot_lvl > 0 && r.held <= hub_motorization_truck_cost(mot_lvl, &w.st.defines))
                    || (mot_lvl == 0 && mot_owner == NONE))
                && r.lots.0.values().try_fold(0i64, |sum, &n| sum.checked_add(n)).is_some_and(|n| n <= r.held)
                && r.lots.0.iter().all(|(&model, &n)| n > 0 && kinds.get(&model) == Some(&kind))
                && r.lots.origins_valid(Some(w.st.n_countries))
        })
        && w.logistics.hub_motorization.iter().enumerate().all(|(p, &level)| {
            level == 0 || w.logistics.hub_truck_allocations.binary_search_by_key(&aoww_types::cast::to_u32(p), |r| r.province).is_ok()
        })
}

pub fn state_hub_trucks(w: &mut World, b: &mut Bin) {
    let (mut econ, _) = crate::world_view::split(w);
    state_hub_trucks_in(&mut econ, b)
}

pub fn state_hub_trucks_in(econ: &mut crate::world_view::EconomyMut<'_>, b: &mut Bin) {
    #[cfg(feature = "layout-proofs")]
    let start = b.schema_position();
    b.vec(&mut econ.logistics.hub_truck_allocations);
    #[cfg(feature = "layout-proofs")]
    b.record_schema_extension(start, "hub truck allocations");
    if econ.logistics.hub_truck_allocations.pairs().any(|r| r[0].province >= r[1].province)
        || econ.logistics.hub_truck_allocations.iter().any(|r| r.held < 0)
    {
        b.fail("invalid hub truck allocation quantities");
    }
}

/// Engine rule (docs/economy-supply.md#captured-hub-trucks): when a hub
/// changes hands, its new controller seizes `hub_truck_capture_share` plus
/// its `equipment_capture_factor` of the reserved trucks (rounded down)
/// into its captured stock, keeping model and origin; the rest are lost.
pub fn settle_captured_hub_trucks(w: &mut World, provinces: &[u32]) {
    let (mut econ, read) = crate::world_view::split(w);
    settle_captured_hub_trucks_in(&mut econ, &read, provinces);
}

pub fn settle_captured_hub_trucks_in(
    econ: &mut crate::world_view::EconomyMut<'_>,
    read: &crate::world_view::EconomyRead<'_>,
    provinces: &[u32],
) {
    let kind = aoww_logistics::equipment_types::EquipmentType::Motorized as usize;
    let kinds = crate::equipment_inventory::named_equipment_kinds_of(econ.equipment);
    for &province in provinces {
        let Ok(i) = econ.logistics.hub_truck_allocations.binary_search_by_key(&province, |r| r.province) else {
            continue;
        };
        let captor = read.controller.get(province as usize).copied().unwrap_or(CountryId(NONE));
        if captor == NONE
            || econ.logistics.hub_truck_allocations.get(i).is_some_and(|r| captor == r.owner)
            || captor.index() >= read.st.n_countries
        {
            continue;
        }
        let mut record = econ.logistics.hub_truck_allocations.remove(i);
        let share = (read.st.defines.hub_truck_capture_share as f64
            + read.country_mods.get(captor.index()).map_or(0.0, |m| m.equipment_capture as f64))
        .clamp(0.0, 1.0);
        let seized = aoww_types::cast::f64_to_i64((record.held.max(0) as f64 * share).floor()).min(record.held.max(0));
        let lots = aoww_logistics::lots::take_lots(&mut record.lots, &kinds, kind, record.held, seized);
        let c = captor.index();
        if let Some(slot) = econ.equipment.captured.get_mut(c).and_then(|r| r.get_mut(kind)) {
            *slot = slot.saturating_add(seized);
        }
        if let Some(cap_inv) = econ.equipment.named_inventory.captured.get_mut(c) {
            cap_inv.merge(lots);
        }
    }
}
