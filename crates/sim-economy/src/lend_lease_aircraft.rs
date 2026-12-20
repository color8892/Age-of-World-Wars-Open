//! Physical reserve batches moved by lend-lease and the equipment market.
use super::{EquipmentType, World, equipment_inventory, lend_lease};
use aoww_air_service::{AircraftServiceLedger, ServiceModelSource, ServicePropertyEntry, ServiceRole};
use aoww_types::CountryId;
use equipment_inventory::{BatchModel, EquipmentBatchKey, EquipmentLots};

fn role_for_plane_index(p: usize) -> ServiceRole {
    match p {
        0 => ServiceRole::Fighter,
        1 => ServiceRole::Cas,
        2 => ServiceRole::Bomber,
        4 => ServiceRole::Scout,
        _ => ServiceRole::Transport,
    }
}

fn put_service_rows(lots: &mut EquipmentLots, rows: Vec<ServicePropertyEntry>, kind: EquipmentType) {
    for row in rows {
        if let (Some(model), Some(sender)) = (row.model, row.sender) {
            *lots.1.entry((model, sender)).or_default() += i64::from(row.count);
        }
        if row.reliability_delta_ppm != 0 || row.model.is_none() && row.sender.is_some() {
            let key = EquipmentBatchKey {
                model: row.model.map_or(BatchModel::Anonymous(kind as u8), BatchModel::Named),
                origin: row.sender,
                reliability_delta_ppm: row.reliability_delta_ppm,
            };
            *lots.2.entry(key).or_default() += i64::from(row.count);
        }
    }
}
fn service_rows(
    owner: CountryId,
    role: ServiceRole,
    model: Option<u32>,
    count: u32,
    kind: EquipmentType,
    lots: &EquipmentLots,
) -> Vec<ServicePropertyEntry> {
    let batch_model = model.map_or(BatchModel::Anonymous(kind as u8), BatchModel::Named);
    let mut groups = std::collections::BTreeMap::<Option<u16>, u32>::new();
    if let Some(model) = model {
        for (&(_, sender), &n) in lots.1.range((model, 0)..=(model, u16::MAX)) {
            groups.insert(Some(sender), aoww_types::cast::to_u32(n));
        }
    } else {
        for (key, &n) in &lots.2 {
            if key.model == batch_model && key.origin.is_some() {
                *groups.entry(key.origin).or_default() += aoww_types::cast::to_u32(n);
            }
        }
    }
    let known: u32 = groups.values().sum();
    if count > known {
        groups.insert(None, count - known);
    }
    let mut rows = Vec::new();
    for (sender, total) in groups {
        let mut baseline = total;
        for (key, &n) in &lots.2 {
            if key.model == batch_model && key.origin == sender {
                let n_u32 = aoww_types::cast::to_u32(n);
                baseline -= n_u32;
                rows.push(ServicePropertyEntry {
                    owner: owner.raw(),
                    role,
                    wing: None,
                    model,
                    sender,
                    reliability_delta_ppm: key.reliability_delta_ppm,
                    count: n_u32,
                });
            }
        }
        if baseline > 0 {
            rows.push(ServicePropertyEntry {
                owner: owner.raw(),
                role,
                wing: None,
                model,
                sender,
                reliability_delta_ppm: 0,
                count: baseline,
            });
        }
    }
    rows
}

pub fn cargo_aircraft_batch_properties_valid(w: &World, lots: &EquipmentLots, counts: &[i64; 5]) -> bool {
    if !lots.origins_valid(Some(w.st.n_countries)) || counts.iter().any(|n| *n < 0) {
        return false;
    }
    let mut named = [0i64; 5];
    let mut properties = [0i64; 5];
    for (&id, &count) in &lots.0 {
        let Some(p) = crate::equipment_inventory::equipment_design_any(w, id).and_then(|d| d.kind).and_then(lend_lease::plane_index) else {
            return false;
        };
        let (Some(named_p), Some(&count_p)) = (named.get_mut(p), counts.get(p)) else {
            return false;
        };
        let Some(total) = named_p.checked_add(count) else {
            return false;
        };
        *named_p = total;
        if total > count_p {
            return false;
        }
    }
    for (key, &count) in &lots.2 {
        let BatchModel::Anonymous(kind) = key.model else {
            continue;
        };
        let Some(p) = lend_lease::PLANES.iter().position(|k| *k as u8 == kind) else {
            return false;
        };
        let (Some(prop_p), Some(&count_p), Some(&named_p)) = (properties.get_mut(p), counts.get(p), named.get(p)) else {
            return false;
        };
        let Some(total) = prop_p.checked_add(count) else {
            return false;
        };
        *prop_p = total;
        if total > count_p - named_p {
            return false;
        }
    }
    true
}

/// Draw only reserve planes, reserving explicit models before the category draw.
/// An anonymous legacy pool stays anonymous; deployed wing batches are never touched.
pub fn draw_cargo_aircraft(
    w: &mut World,
    owner: CountryId,
    p: usize,
    want: i64,
    selected: &equipment_inventory::EquipmentLots,
) -> (i64, equipment_inventory::EquipmentLots) {
    let spare = aoww_world::shared_reads::reserves(w).get(owner.index()).copied().unwrap_or_default();
    let available =
        i64::from([spare.fighters, spare.cas, spare.bombers, spare.transports, spare.scouts].get(p).copied().unwrap_or(0).max(0));
    let want = want.max(0).min(available);
    let mut lots = equipment_inventory::EquipmentLots::default();
    let Some(&kind) = lend_lease::PLANES.get(p) else {
        return (0, lots);
    };
    if want == 0 {
        return (0, lots);
    }
    let mut snapshot = w.air.air_service.aircraft_service.snapshot();
    let mut metadata = w.air.air_service.aircraft_service.clone();
    let before_models: std::collections::BTreeMap<_, _> =
        snapshot.stock.iter().filter_map(|e| (e.owner == owner).then_some(e.model).flatten().map(|id| (id, e.count))).collect();
    let role = role_for_plane_index(p);
    let matching: std::collections::BTreeSet<_> =
        w.equipment.equipment_designs.iter().flatten().filter(|d| d.kind == Some(kind)).map(|d| d.id).collect();
    let named_before: i64 = snapshot
        .stock
        .iter()
        .filter(|e| e.owner == owner && e.model.is_some_and(|m| matching.contains(&m)))
        .map(|e| i64::from(e.count))
        .sum();
    let mut remaining = want;
    for (&id, &n) in &selected.0 {
        if !matching.contains(&id) {
            continue;
        }
        if let Some(e) = snapshot.stock.iter_mut().find(|e| e.owner == owner && e.model == Some(id)) {
            let take = n.max(0).min(i64::from(e.count)).min(remaining);
            e.count -= aoww_types::cast::to_u32(take);
            remaining -= take;
            if take > 0 {
                lots.0.insert(id, take);
            }
        }
    }
    // Category transfers follow the land inventory convention: anonymous first, then id order.
    let anonymous = remaining.min((available - named_before).max(0));
    remaining -= anonymous;
    let mut tracked = anonymous;
    for e in snapshot.stock.iter_mut().filter(|e| e.owner == owner && e.model.is_none() && e.role == role) {
        let take = tracked.min(i64::from(e.count));
        e.count -= aoww_types::cast::to_u32(take);
        tracked -= take;
    }
    for e in snapshot.stock.iter_mut().filter(|e| e.owner == owner && e.model.is_some_and(|m| matching.contains(&m))) {
        let take = remaining.min(i64::from(e.count));
        e.count -= aoww_types::cast::to_u32(take);
        remaining -= take;
        if take > 0
            && let Some(model) = e.model
        {
            *lots.0.entry(model).or_default() += take;
        }
    }
    let taken = want - remaining;
    let named = lots.0.clone();
    for (id, n) in named {
        if let Ok(rows) = metadata.take_stock_physical_batches(
            owner.raw(),
            role,
            Some(id),
            aoww_types::cast::to_u32(n),
            before_models.get(&id).copied().unwrap_or(0),
        ) {
            put_service_rows(&mut lots, rows, kind);
        }
    }
    let anonymous_before = w
        .air
        .air_service
        .aircraft_service
        .snapshot()
        .stock
        .iter()
        .filter(|e| e.owner == owner && e.model.is_none() && e.role == role)
        .map(|e| e.count)
        .sum();
    let tracked_taken = aoww_types::cast::to_u32(anonymous - tracked);
    if tracked_taken > 0
        && let Ok(rows) = metadata.take_stock_physical_batches(owner.raw(), role, None, tracked_taken, anonymous_before)
    {
        put_service_rows(&mut lots, rows, kind);
    }
    let frozen = metadata.snapshot();
    snapshot.origins = frozen.origins;
    snapshot.properties = frozen.properties;
    snapshot.stock.retain(|e| e.count > 0);
    if let Ok(restored) = AircraftServiceLedger::restore(snapshot) {
        w.air.air_service.aircraft_service = restored;
    }
    let total = match p {
        0 => &mut w.pools.fighters,
        1 => &mut w.pools.cas,
        2 => &mut w.pools.bombers,
        4 => &mut w.pools.scouts,
        _ => &mut w.pools.transports,
    };
    if let Some(slot) = total.get_mut(owner.index()) {
        *slot -= aoww_types::cast::to_i32(taken);
    }
    (taken, lots)
}

/// Receive only the accepted part of each batch after convoy losses and aggregate caps.
pub fn receive_cargo_aircraft(
    w: &mut World,
    host: &dyn crate::EconomyEquipmentHost,
    owner: CountryId,
    counts: &[i64; 5],
    models: &equipment_inventory::EquipmentLots,
) -> ([i64; 5], equipment_inventory::EquipmentLots) {
    let c = owner.index();
    let mut accepted = [0i64; 5];
    // No planes: nothing is accepted and the ledger would be committed unchanged.
    if counts.iter().all(|&n| n <= 0) {
        return (accepted, Default::default());
    }
    for (p, pool) in [&mut w.pools.fighters, &mut w.pools.cas, &mut w.pools.bombers, &mut w.pools.transports, &mut w.pools.scouts]
        .into_iter()
        .enumerate()
    {
        if let (Some(acc), Some(pool_c), Some(&count_p)) = (accepted.get_mut(p), pool.get_mut(c), counts.get(p)) {
            *acc = count_p.max(0).min(i64::from(i32::MAX) - i64::from((*pool_c).max(0)));
            *pool_c += aoww_types::cast::to_i32(*acc);
        }
    }
    let src = host.aircraft_inventory(w);
    let mut ledger = w.air.air_service.aircraft_service.clone();
    let mut budget = accepted;
    let mut kept = equipment_inventory::EquipmentLots::default();
    let mut roles = std::collections::BTreeSet::new();
    for (&id, &count) in &models.0 {
        let Some(kind) = crate::equipment_inventory::equipment_design_any(w, id).and_then(|d| d.kind) else { continue };
        let Some(p) = lend_lease::plane_index(kind) else { continue };
        let Some(budget_p) = budget.get_mut(p) else { continue };
        let n = aoww_types::cast::to_u32(count.max(0).min(*budget_p).min(i64::from(u32::MAX)));
        if n == 0 {
            continue;
        }
        let Some(resolved) = src.resolve_model(id).ok().flatten() else {
            continue;
        };
        let role = resolved.role;
        let _ = ledger.receive(&src, owner.raw(), role, Some(id), n);
        let mut source = models.clone();
        let subset = source.take_model_subset(id, i64::from(n), count);
        let _ = ledger.receive_stock_physical_batches(&service_rows(owner, role, Some(id), n, kind, &subset));
        *budget_p -= i64::from(n);
        kept.merge(subset);
        roles.insert(role);
    }
    let mut source = models.clone();
    for (p, &kind) in lend_lease::PLANES.iter().enumerate() {
        let role = role_for_plane_index(p);
        let named: i64 = models
            .0
            .iter()
            .filter(|(id, _)| crate::equipment_inventory::equipment_design_any(w, **id).and_then(|d| d.kind) == Some(kind))
            .map(|(_, n)| *n)
            .sum();
        let before = (counts.get(p).copied().unwrap_or(0) - named).max(0);
        let n = aoww_types::cast::to_u32(budget.get(p).copied().unwrap_or(0).max(0).min(before).min(i64::from(u32::MAX)));
        if n == 0 {
            continue;
        }
        let subset = source.take_anonymous_properties(usize::from(kind as u8), i64::from(n), before);
        let _ = ledger.receive(&src, owner.raw(), role, None, n);
        let _ = ledger.receive_stock_physical_batches(&service_rows(owner, role, None, n, kind, &subset));
        kept.merge(subset);
        roles.insert(role);
    }
    let reserves_only = ledger.clone();
    for role in roles {
        let _ = host.prepare_aircraft_role(w, &mut ledger, owner.raw(), role, src.as_ref());
    }
    if host.commit_aircraft_service_with_crew(w, ledger, true).is_err() {
        let _ = host.commit_aircraft_service_with_crew(w, reserves_only, false);
    }
    (accepted, kept)
}
