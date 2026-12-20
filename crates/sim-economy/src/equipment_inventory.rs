//! Named land equipment is a subset of existing category totals, never extra stock.
#[cfg(any(test, feature = "test-support"))]
use super::FULL;
use super::{EquipmentType, KINDS, World, equipment_designs, equipment_slot};
use crate::EconomyHost;
use crate::equipment_readiness::equipment_live_divisions;
use crate::lend_lease_aircraft::cargo_aircraft_batch_properties_valid;
pub use aoww_logistics::lots::split_named_lots;
pub use aoww_logistics::lots::{AssignedEquipment, BatchModel, EquipmentBatchKey, EquipmentLots, NamedInventory, take_lots};
use aoww_types::CountryId;
use std::collections::BTreeMap;

/// `World::draw_equipment` on one country's stockpile and captured pool.
pub fn draw_from(stock: &mut [i64; KINDS], captured: &mut [i64; KINDS], kind: usize, want: i64, allow_foreign: bool) -> i64 {
    let mut got = 0;
    if want > 0
        && let Some(slot) = stock.get_mut(kind)
    {
        let take = want.min((*slot).max(0));
        *slot -= take;
        got += take;
    }
    let left = want - got;
    if left > 0
        && allow_foreign
        && let Some(slot) = captured.get_mut(kind)
    {
        let take = left.min((*slot).max(0));
        *slot -= take;
        got += take;
    }
    got
}

pub fn draw_tracked(
    stock: &mut [i64; aoww_logistics::lots::KINDS],
    captured: &mut [i64; aoww_logistics::lots::KINDS],
    named: &mut EquipmentLots,
    foreign: &mut EquipmentLots,
    kinds: &BTreeMap<u32, usize>,
    kind: usize,
    want: i64,
    allow_foreign: bool,
) -> (i64, EquipmentLots) {
    let before = stock.get(kind).copied().unwrap_or(0);
    let foreign_before = captured.get(kind).copied().unwrap_or(0);
    let taken = draw_from(stock, captured, kind, want, allow_foreign);
    let after = stock.get(kind).copied().unwrap_or(0);
    let foreign_after = captured.get(kind).copied().unwrap_or(0);
    let mut result = take_lots(named, kinds, kind, before, before - after);
    result.merge(take_lots(foreign, kinds, kind, foreign_before, foreign_before - foreign_after));
    (taken, result)
}
pub use aoww_world::shared_reads::{equipment_design_any, equipment_design_any_of};

pub fn change_named_stock(
    w: &mut World,
    host: &dyn EconomyHost,
    owner: CountryId,
    creator: CountryId,
    equipment: &str,
    name: &str,
    amount: i64,
) -> Result<(), String> {
    let d = w
        .equipment
        .equipment_designs
        .get(creator.index())
        .and_then(|ds| ds.iter().find(|d| !d.retired && d.name == name && d.plan.equipment == equipment))
        .ok_or("named equipment not found")?;
    if let Some(kind) = d.kind.filter(|k| {
        matches!(k, EquipmentType::Fighter | EquipmentType::Cas | EquipmentType::Bomber | EquipmentType::Scout | EquipmentType::Transport)
    }) {
        if !d.plan.complete {
            return Err("named aircraft lacks required modules".into());
        }
        let id = d.id;
        return host.change_named_aircraft_stock(w, owner, id, kind, amount);
    }
    if d.kind.is_some_and(EquipmentType::is_missile) {
        let id = d.id;
        return host.change_named_missile_stock(w, owner, id, amount);
    }
    if d.kind == Some(EquipmentType::Train) {
        if !d.plan.complete {
            return Err("named train lacks required modules".into());
        }
        let id = d.id;
        return host.add_train_stock(w, owner, Some(id), amount).map(|_| ());
    }
    let kind = d.kind.and_then(EquipmentType::stock_slot).ok_or("named stock supports land equipment only")?;
    if !d.plan.complete {
        return Err("named equipment lacks required modules".into());
    }
    let id = d.id;
    let c = owner.index();
    let stock = w.equipment.stockpiles.get_mut(c).ok_or("invalid stock owner")?;
    let named_stock = w.equipment.named_inventory.stock.get_mut(c).ok_or("invalid stock owner")?;
    let stock_kind = stock.get_mut(kind).ok_or("invalid stock slot")?;
    let count = named_stock.count(id);
    let actual = if amount >= 0 { amount.min(i64::MAX.saturating_sub(*stock_kind)) } else { -amount.saturating_abs().min(count) };
    *stock_kind += actual;
    if actual < 0 {
        named_stock.take_origin_subset(id, -actual, count);
    }
    let new_count = count + actual;
    if new_count == 0 {
        named_stock.0.remove(&id);
    } else {
        named_stock.0.insert(id, new_count);
    }
    Ok(())
}

pub fn assign_named_equipment(w: &mut World, division: u32, strength: i32, lots: EquipmentLots) {
    let (mut econ, _) = crate::world_view::split(w);
    assign_named_equipment_in(&mut econ, division, strength, lots)
}

pub fn assign_named_equipment_in(econ: &mut crate::world_view::EconomyMut<'_>, division: u32, strength: i32, lots: EquipmentLots) {
    if lots.is_empty() && !econ.equipment.named_inventory.divisions.contains_key(&division) {
        return;
    }
    let assignment = econ.equipment.named_inventory.divisions.entry(division).or_insert_with(|| AssignedEquipment {
        division,
        strength,
        lots: EquipmentLots::default(),
    });
    assignment.strength = strength;
    assignment.lots.merge(lots);
}

pub fn reconcile_named_divisions(w: &mut World) {
    let (mut econ, read) = crate::world_view::split(w);
    reconcile_named_divisions_in(&mut econ, &read);
}

pub fn reconcile_named_divisions_in(econ: &mut crate::world_view::EconomyMut<'_>, read: &crate::world_view::EconomyRead<'_>) {
    if econ.equipment.named_inventory.divisions.is_empty() {
        return;
    }
    let strengths: BTreeMap<_, _> = read.equipment_live_divisions().map(|d| (d.id, d.strength.max(0))).collect();
    let kinds = named_equipment_kinds_of(econ.equipment);
    let holdings: BTreeMap<_, _> = read
        .equipment_live_divisions()
        .filter_map(|d| {
            let assigned = econ.equipment.named_inventory.divisions.get(&d.id)?;
            let mut previous = *d;
            previous.strength = assigned.strength;
            Some((
                d.id,
                (
                    crate::equipment_readiness::division_equipment_held_of(econ.equipment, read.st, read.templates, &previous),
                    crate::equipment_readiness::division_equipment_held_of(econ.equipment, read.st, read.templates, d),
                ),
            ))
        })
        .collect();
    econ.equipment.named_inventory.divisions.retain(|id, a| {
        let Some(&strength) = strengths.get(id) else {
            return false;
        };
        if strength < a.strength {
            let before = a.lots.clone();
            for count in a.lots.0.values_mut() {
                *count = aoww_types::cast::to_i64((i128::from(*count) * i128::from(strength)) / i128::from(a.strength.max(1)));
            }
            a.lots.0.retain(|_, n| *n > 0);
            a.lots.retain_origin_counts(&before);
            if let Some((old, new)) = holdings.get(id) {
                a.lots.retain_anonymous_counts(&before, &kinds, old, new);
            }
        }
        a.strength = strength;
        !a.lots.is_empty()
    });
}

#[cfg(any(test, feature = "test-support"))]
pub fn named_inventory_valid(w: &World) -> bool {
    let kinds = named_equipment_kinds(w);
    let nc = w.st.n_countries;
    if w.equipment.named_inventory.stock.len() != nc
        || w.equipment.named_inventory.captured.len() != nc
        || w.equipment.named_inventory.garrisons.len() != nc
        || w.equipment.stockpiles.len() != nc
        || w.equipment.captured.len() != nc
        || w.training_state.training.len() != nc
    {
        return false;
    }
    let sums = |lots: &EquipmentLots| -> Option<[i64; aoww_logistics::lots::KINDS]> {
        if !lots.origins_valid(Some(nc)) {
            return None;
        }
        let mut out = [0i64; aoww_logistics::lots::KINDS];
        for (id, &count) in &lots.0 {
            if count <= 0 {
                return None;
            }
            let k = *kinds.get(id)?;
            out[k] = out[k].checked_add(count)?;
        }
        Some(out)
    };
    for c in 0..nc {
        for (lots, total) in [
            (&w.equipment.named_inventory.stock[c], &w.equipment.stockpiles[c]),
            (&w.equipment.named_inventory.captured[c], &w.equipment.captured[c]),
            (&w.equipment.named_inventory.garrisons[c], &w.occupation.garrison_equipment[c]),
        ] {
            let Some(named) = sums(lots) else {
                return false;
            };
            if (0..aoww_logistics::lots::KINDS).any(|k| named[k] > total[k].max(0)) {
                return false;
            }
        }
        for t in &w.training_state.training[c] {
            let Some(named) = sums(&t.named_equipment) else {
                return false;
            };
            if (0..aoww_logistics::lots::KINDS).any(|k| named[k] > t.equipment[k]) {
                return false;
            }
        }
    }
    for (&id, a) in &w.equipment.named_inventory.divisions {
        if id != a.division
            || !(1..=FULL).contains(&a.strength)
            || !equipment_live_divisions(w).any(|d| d.id == id)
            || a.lots.is_empty()
            || sums(&a.lots).is_none()
        {
            return false;
        }
    }
    true
}

pub fn full_world_batch_properties_valid(w: &World, host: &dyn crate::EconomyEquipmentHost) -> bool {
    let countries = w.st.n_countries;
    let kinds = named_equipment_kinds(w);
    let valid = |lots: &EquipmentLots, total: &[i64; KINDS]| lots.properties_valid_for_totals(countries, &kinds, total);
    for owner in 0..countries {
        let (Some(n_stock), Some(stock), Some(n_cap), Some(cap), Some(n_gar), Some(gar)) = (
            w.equipment.named_inventory.stock.get(owner),
            w.equipment.stockpiles.get(owner),
            w.equipment.named_inventory.captured.get(owner),
            w.equipment.captured.get(owner),
            w.equipment.named_inventory.garrisons.get(owner),
            w.occupation.garrison_equipment.get(owner),
        ) else {
            return false;
        };
        if !valid(n_stock, stock) || !valid(n_cap, cap) || !valid(n_gar, gar) {
            return false;
        }
        for row in w.training_state.training.get(owner).into_iter().flatten() {
            if !valid(&row.named_equipment, &row.equipment) {
                return false;
            }
        }
    }
    let live: BTreeMap<_, _> = equipment_live_divisions(w).map(|d| (d.id, d)).collect();
    for (&id, assigned) in &w.equipment.named_inventory.divisions {
        let Some(d) = live.get(&id) else {
            return false;
        };
        if !valid(&assigned.lots, &crate::equipment_readiness::division_equipment_held(w, d)) {
            return false;
        }
    }
    for shipment in &w.commerce.lend_lease.lend_lease_shipments {
        if !valid(&shipment.models, &shipment.land) {
            return false;
        }
        if !cargo_aircraft_batch_properties_valid(w, &shipment.aircraft_models, &shipment.planes)
            || !shipment.missile_models.origins_valid(Some(countries))
            || !shipment.missile_models.2.is_empty()
        {
            return false;
        }
    }
    for hub in &w.logistics.hub_truck_allocations {
        let mut held = [0; KINDS];
        if let Some(slot) = held.get_mut(EquipmentType::Motorized as usize) {
            *slot = hub.held;
        }
        if !valid(&hub.lots, &held) {
            return false;
        }
    }
    let scalar_valid = |lots: &EquipmentLots, equipment: &str, amount: i64| {
        if let Some(slot) = equipment_slot(equipment) {
            let mut held = [0; KINDS];
            if let Some(cell) = held.get_mut(slot) {
                *cell = amount;
            }
            valid(lots, &held)
        } else {
            let expected = w.st.equipment.kind_of(equipment).map(|kind| kind as u8);
            let Some(named) = lots.0.values().try_fold(0i64, |total, n| total.checked_add(*n)) else {
                return false;
            };
            let mut anonymous = 0i64;
            if named > amount
                || lots
                    .0
                    .keys()
                    .any(|id| crate::equipment_inventory::equipment_design_any(w, *id).and_then(|d| d.kind).map(|k| k as u8) != expected)
            {
                return false;
            }
            lots.origins_valid(Some(countries))
                && lots.2.iter().all(|(key, count)| match key.model {
                    BatchModel::Named(id) => crate::equipment_inventory::equipment_design_any(w, id).is_some() && *count <= amount,
                    BatchModel::Anonymous(slot) => {
                        anonymous = anonymous.saturating_add(*count);
                        expected == Some(slot) && anonymous <= amount.saturating_sub(named)
                    }
                    BatchModel::Unset => false,
                })
        }
    };
    for raid in &w.war.conflicts.active_raids {
        for cargo in &raid.cargo {
            if !scalar_valid(&cargo.lots, &cargo.equipment, cargo.amount as i64) {
                return false;
            }
        }
        if let Some(assigned) = &raid.division_equipment {
            let Some(d) = raid.division.as_ref() else {
                return false;
            };
            let mut held = crate::equipment_readiness::division_equipment_required(w, d);
            if let Some(deficit) = &raid.division_deficit {
                for (h, &m) in held.iter_mut().zip(deficit.missing.iter()) {
                    *h = h.saturating_sub(m).max(0);
                }
            }
            if !valid(&assigned.lots, &held) {
                return false;
            }
        }
    }
    for bill in &w.intel.preparation.bills {
        for row in &bill.equipment {
            if !host.intel_cost_equipment_lots_valid(w, &row.id, &row.lots, row.collected) {
                return false;
            }
        }
    }
    host.full_aircraft_batch_properties_valid(w)
}

pub fn clear_equipment_lot_origins_country(w: &mut World, country: CountryId) {
    w.air.air_service.aircraft_service.clear_origin_sender(country.raw());
    for lots in &mut w.logistics.train_inventory {
        lots.clear_origin_sender(country.raw());
    }
    for lots in w
        .equipment
        .named_inventory
        .stock
        .iter_mut()
        .chain(w.equipment.named_inventory.captured.iter_mut())
        .chain(w.equipment.named_inventory.garrisons.iter_mut())
    {
        lots.clear_origin_sender(country.raw());
    }
    for assigned in w.equipment.named_inventory.divisions.values_mut() {
        assigned.lots.clear_origin_sender(country.raw());
    }
    w.training_state.clear_training_origin_sender(country.raw());
    for shipment in &mut w.commerce.lend_lease.lend_lease_shipments {
        for lots in [&mut shipment.models, &mut shipment.aircraft_models, &mut shipment.missile_models] {
            lots.clear_origin_sender(country.raw());
        }
    }
    for raid in &mut w.war.conflicts.active_raids {
        for cargo in &mut raid.cargo {
            cargo.lots.clear_origin_sender(country.raw());
        }
        if let Some(a) = &mut raid.division_equipment {
            a.lots.clear_origin_sender(country.raw());
        }
    }
    for hub in &mut w.logistics.hub_truck_allocations {
        hub.lots.clear_origin_sender(country.raw());
    }
    for bill in &mut w.intel.preparation.bills {
        for row in &mut bill.equipment {
            row.lots.clear_origin_sender(country.raw());
        }
    }
}

pub fn equipment_lot_origins_valid(w: &World) -> bool {
    let n = Some(w.st.n_countries);
    w.equipment
        .named_inventory
        .stock
        .iter()
        .chain(w.equipment.named_inventory.captured.iter())
        .chain(w.equipment.named_inventory.garrisons.iter())
        .all(|lots| lots.origins_valid(n))
        && w.equipment.named_inventory.divisions.values().all(|a| a.lots.origins_valid(n))
        && w.training_state.training.iter().flatten().all(|t| t.named_equipment.origins_valid(n))
        && w.commerce
            .lend_lease
            .lend_lease_shipments
            .iter()
            .all(|s| s.models.origins_valid(n) && s.aircraft_models.origins_valid(n) && s.missile_models.origins_valid(n))
}

pub fn clear_named_garrison_country(w: &mut World, c: u16) {
    let (mut econ, _) = crate::world_view::split(w);
    clear_named_garrison_country_in(&mut econ, c)
}

pub fn clear_named_garrison_country_in(econ: &mut crate::world_view::EconomyMut<'_>, c: u16) {
    if let Some(lots) = econ.equipment.named_inventory.garrisons.get_mut(c as usize) {
        *lots = Default::default();
    }
}

/// The rebel receives physical named stock from its parent's existing
/// ordinary and captured pools, with each source classification retained.
pub fn split_named_equipment_to(
    w: &mut World,
    parent: u16,
    rebel: u16,
    share: f64,
    moved_stock: &[i64; KINDS],
    moved_captured: &[i64; KINDS],
) {
    let (mut econ, _) = crate::world_view::split(w);
    split_named_equipment_to_in(&mut econ, parent, rebel, share, moved_stock, moved_captured)
}

pub fn split_named_equipment_to_in(
    econ: &mut crate::world_view::EconomyMut<'_>,
    parent: u16,
    rebel: u16,
    share: f64,
    moved_stock: &[i64; KINDS],
    moved_captured: &[i64; KINDS],
) {
    let (p, r) = (parent as usize, rebel as usize);
    let kinds = named_equipment_kinds_of(econ.equipment);
    let mut stock = econ.equipment.named_inventory.stock.get_mut(p).map(std::mem::take).unwrap_or_default();
    let mut rebel_stock = econ.equipment.named_inventory.stock.get_mut(r).map(std::mem::take).unwrap_or_default();
    if let (Some(stock_p), Some(stock_r)) = (econ.equipment.stockpiles.get(p), econ.equipment.stockpiles.get(r)) {
        split_named_lots(&mut stock, &mut rebel_stock, &kinds, share, stock_p, stock_r, moved_stock);
    }
    if let Some(slot) = econ.equipment.named_inventory.stock.get_mut(p) {
        *slot = stock;
    }
    if let Some(slot) = econ.equipment.named_inventory.stock.get_mut(r) {
        *slot = rebel_stock;
    }
    let mut captured = econ.equipment.named_inventory.captured.get_mut(p).map(std::mem::take).unwrap_or_default();
    let mut rebel_captured = econ.equipment.named_inventory.captured.get_mut(r).map(std::mem::take).unwrap_or_default();
    if let (Some(cap_p), Some(cap_r)) = (econ.equipment.captured.get(p), econ.equipment.captured.get(r)) {
        split_named_lots(&mut captured, &mut rebel_captured, &kinds, share, cap_p, cap_r, moved_captured);
    }
    if let Some(slot) = econ.equipment.named_inventory.captured.get_mut(p) {
        *slot = captured;
    }
    if let Some(slot) = econ.equipment.named_inventory.captured.get_mut(r) {
        *slot = rebel_captured;
    }
}

/// Return unissued model lots with their source labels. Issued division
/// lots stay under their globally unique division IDs through inheritance.
pub fn inherit_named_equipment_from(world: &mut World, winner: u16, loser: u16) {
    let (mut econ, _) = crate::world_view::split(world);
    inherit_named_equipment_from_in(&mut econ, winner, loser)
}

pub fn inherit_named_equipment_from_in(econ: &mut crate::world_view::EconomyMut<'_>, winner: u16, loser: u16) {
    let (w, l) = (winner as usize, loser as usize);
    let stock = econ.equipment.named_inventory.stock.get_mut(l).map(std::mem::take).unwrap_or_default();
    if let Some(slot) = econ.equipment.named_inventory.stock.get_mut(w) {
        slot.merge(stock);
    }
    let captured = econ.equipment.named_inventory.captured.get_mut(l).map(std::mem::take).unwrap_or_default();
    if let Some(slot) = econ.equipment.named_inventory.captured.get_mut(w) {
        slot.merge(captured);
    }
}

pub fn equipment_design_index(w: &World) -> std::collections::HashMap<u32, &equipment_designs::EquipmentDesign> {
    let count: usize = w.equipment.equipment_designs.iter().map(Vec::len).sum();
    let mut index = std::collections::HashMap::with_capacity(count);
    for d in w.equipment.equipment_designs.iter().flatten() {
        index.entry(d.id).or_insert(d);
    }
    index
}

pub use aoww_world::shared_reads::{named_equipment_kinds, named_equipment_kinds_of};

pub fn draw_equipment_named(w: &mut World, c: usize, kind: usize, want: i64, foreign_ok: bool) -> (i64, EquipmentLots) {
    let (mut econ, _) = crate::world_view::split(w);
    draw_equipment_named_in(&mut econ, c, kind, want, foreign_ok)
}

pub fn draw_equipment_named_in(
    econ: &mut crate::world_view::EconomyMut<'_>,
    c: usize,
    kind: usize,
    want: i64,
    foreign_ok: bool,
) -> (i64, EquipmentLots) {
    let (Some(stock_c), Some(cap_c), Some(named_c), Some(foreign_c)) = (
        econ.equipment.stockpiles.get_mut(c),
        econ.equipment.captured.get_mut(c),
        econ.equipment.named_inventory.stock.get_mut(c),
        econ.equipment.named_inventory.captured.get_mut(c),
    ) else {
        return (0, EquipmentLots::default());
    };
    if named_c.is_empty() && foreign_c.is_empty() {
        return (draw_from(stock_c, cap_c, kind, want, foreign_ok), EquipmentLots::default());
    }
    let kinds = named_equipment_kinds_of(econ.equipment);
    let (Some(stock_c), Some(cap_c), Some(named_c), Some(foreign_c)) = (
        econ.equipment.stockpiles.get_mut(c),
        econ.equipment.captured.get_mut(c),
        econ.equipment.named_inventory.stock.get_mut(c),
        econ.equipment.named_inventory.captured.get_mut(c),
    ) else {
        return (0, EquipmentLots::default());
    };
    draw_tracked(stock_c, cap_c, named_c, foreign_c, &kinds, kind, want, foreign_ok)
}
