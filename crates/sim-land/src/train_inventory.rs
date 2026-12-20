//! Known train models are a subset of scalar train stock, never additional stock.

use crate::LandHost;
use aoww_logistics::equipment_types::EquipmentType;
use aoww_logistics::lots::{BatchModel, EquipmentLots};
use aoww_logistics::shipments::TrainLots;
use aoww_save::Bin;
use aoww_types::CountryId;
use aoww_world::World;
use std::collections::BTreeMap;

pub fn lots_empty(lots: &EquipmentLots) -> bool {
    lots.0.is_empty() && lots.1.is_empty() && lots.2.is_empty()
}

pub fn merge_checked<K: Ord>(into: &mut BTreeMap<K, i64>, from: BTreeMap<K, i64>) -> Result<(), String> {
    for (key, n) in from {
        let entry = into.entry(key).or_default();
        *entry = entry.checked_add(n).ok_or("train lot merge overflow")?;
    }
    Ok(())
}

fn put_lots(into: &mut EquipmentLots, from: EquipmentLots) -> Result<(), String> {
    merge_checked(&mut into.0, from.0)?;
    merge_checked(&mut into.1, from.1)?;
    merge_checked(&mut into.2, from.2)
}

fn take_model(lots: &mut EquipmentLots, model: u32, want: i64) -> EquipmentLots {
    let before = lots.count(model);
    let taken = want.min(before);
    if taken == 0 {
        return EquipmentLots::default();
    }
    let out = lots.take_model_subset(model, taken, before);
    if taken == before {
        lots.0.remove(&model);
    } else {
        lots.0.insert(model, before - taken);
    }
    out
}

fn draw_lots(lots: &mut EquipmentLots, total: i64, want: i64) -> (i64, EquipmentLots) {
    let taken = want.min(total);
    let named = lots.0.values().copied().sum::<i64>();
    let mut left = (taken - (total - named)).max(0);
    let mut out = EquipmentLots::default();
    for id in lots.0.keys().copied().collect::<Vec<_>>() {
        let n = left.min(lots.count(id));
        left -= n;
        let part = take_model(lots, id, n);
        out.0.extend(part.0);
        out.1.extend(part.1);
        out.2.extend(part.2);
        if left == 0 {
            break;
        }
    }
    (taken, out)
}

pub fn train_inventory_valid(w: &World, host: &dyn LandHost) -> bool {
    w.logistics.train_inventory.len() == w.st.n_countries
        && w.equipment.train_stockpiles.len() == w.st.n_countries
        && w.logistics
            .train_inventory
            .iter()
            .zip(&w.equipment.train_stockpiles)
            .all(|(lots, &total)| train_lots_valid(w, host, lots, total))
}

pub fn add_train_stock(w: &mut World, host: &dyn LandHost, owner: CountryId, model: Option<u32>, amount: i64) -> Result<i64, String> {
    let c = train_inventory_preflight(w, host, owner)?;
    if model.is_some_and(|id| !train_model_valid(w, host, id)) {
        return Err("global train design required".into());
    }
    if amount >= 0 {
        let stock_c = w.equipment.train_stockpiles.get(c).copied().unwrap_or(0);
        let added = amount.min(i64::MAX - stock_c);
        let mut lots = w.logistics.train_inventory.get(c).cloned().unwrap_or_default();
        if let Some(id) = model
            && added > 0
        {
            let mut incoming = EquipmentLots::default();
            incoming.0.insert(id, added);
            put_lots(&mut lots, incoming)?;
        }
        if let Some(slot) = w.logistics.train_lots_mut(c) {
            *slot = lots;
        }
        if let Some(slot) = w.equipment.train_stock_mut(c) {
            *slot += added;
        }
        Ok(added)
    } else {
        let want = aoww_types::cast::to_i64(amount.unsigned_abs().min(i64::MAX as u64));
        if let Some(id) = model {
            let mut lots = w.logistics.train_inventory.get(c).cloned().unwrap_or_default();
            let out = take_model(&mut lots, id, want);
            let taken = out.count(id);
            if let Some(slot) = w.logistics.train_lots_mut(c) {
                *slot = lots;
            }
            if let Some(slot) = w.equipment.train_stock_mut(c) {
                *slot -= taken;
            }
            Ok(-taken)
        } else {
            take_train_stock(w, host, owner, want).map(|(taken, _)| -taken)
        }
    }
}

pub fn take_train_stock(w: &mut World, host: &dyn LandHost, owner: CountryId, want: i64) -> Result<(i64, EquipmentLots), String> {
    let c = train_inventory_preflight(w, host, owner)?;
    if want < 0 {
        return Err("negative train draw".into());
    }
    let mut lots = w.logistics.train_inventory.get(c).cloned().unwrap_or_default();
    let stock_c = w.equipment.train_stockpiles.get(c).copied().unwrap_or(0);
    let (taken, out) = draw_lots(&mut lots, stock_c, want);
    if let Some(slot) = w.logistics.train_lots_mut(c) {
        *slot = lots;
    }
    if let Some(slot) = w.equipment.train_stock_mut(c) {
        *slot -= taken;
    }
    Ok((taken, out))
}

pub fn put_train_stock(w: &mut World, host: &dyn LandHost, owner: CountryId, amount: i64, lots: EquipmentLots) -> Result<(), String> {
    let c = train_inventory_preflight(w, host, owner)?;
    if !train_lots_valid(w, host, &lots, amount) {
        return Err("invalid returned train lots".into());
    }
    let stock_c = w.equipment.train_stockpiles.get(c).copied().ok_or("train stock owner not found")?;
    let total = stock_c.checked_add(amount).ok_or("train stock capacity exceeded")?;
    let mut merged = w.logistics.train_inventory.get(c).cloned().unwrap_or_default();
    put_lots(&mut merged, lots)?;
    if !train_lots_valid(w, host, &merged, total) {
        return Err("invalid merged train lots".into());
    }
    if let Some(slot) = w.equipment.train_stock_mut(c) {
        *slot = total;
    }
    if let Some(slot) = w.logistics.train_lots_mut(c) {
        *slot = merged;
    }
    Ok(())
}

pub fn transfer_train_stock(w: &mut World, host: &dyn LandHost, from: u16, to: u16, want: i64) -> Result<i64, String> {
    let a = train_inventory_preflight(w, host, CountryId(from))?;
    let b = train_inventory_preflight(w, host, CountryId(to))?;
    if want < 0 {
        return Err("negative train transfer".into());
    }
    if a == b {
        return Ok(0);
    }
    let stock_a = w.equipment.train_stockpiles.get(a).copied().ok_or("source train stock not found")?;
    let stock_b = w.equipment.train_stockpiles.get(b).copied().ok_or("destination train stock not found")?;
    let amount = want.min(i64::MAX - stock_b);
    let mut source = w.logistics.train_inventory.get(a).cloned().unwrap_or_default();
    let mut destination = w.logistics.train_inventory.get(b).cloned().unwrap_or_default();
    let (taken, lots) = draw_lots(&mut source, stock_a, amount);
    put_lots(&mut destination, lots)?;
    let source_total = stock_a - taken;
    let destination_total = stock_b + taken;
    if !train_lots_valid(w, host, &source, source_total) || !train_lots_valid(w, host, &destination, destination_total) {
        return Err("invalid train transfer result".into());
    }
    if let Some(slot) = w.equipment.train_stock_mut(a) {
        *slot = source_total;
    }
    if let Some(slot) = w.logistics.train_lots_mut(a) {
        *slot = source;
    }
    if let Some(slot) = w.equipment.train_stock_mut(b) {
        *slot = destination_total;
    }
    if let Some(slot) = w.logistics.train_lots_mut(b) {
        *slot = destination;
    }
    Ok(taken)
}

fn train_model_valid(w: &World, host: &dyn LandHost, id: u32) -> bool {
    id != 0 && host.equipment_design_any(w, id).is_some_and(|d| d.kind == Some(EquipmentType::Train))
}

fn train_lots_valid(w: &World, host: &dyn LandHost, lots: &EquipmentLots, total: i64) -> bool {
    if total < 0 {
        return false;
    }
    let mut named = 0i64;
    for (&id, &n) in &lots.0 {
        if n <= 0 || !train_model_valid(w, host, id) {
            return false;
        }
        let Some(sum) = named.checked_add(n) else {
            return false;
        };
        named = sum;
        if named > total {
            return false;
        }
    }
    if lots.2.keys().any(|key| !matches!(key.model, BatchModel::Named(id) if train_model_valid(w, host, id))) {
        return false;
    }
    lots.origins_valid(Some(w.st.n_countries))
}

fn train_inventory_preflight(w: &World, host: &dyn LandHost, owner: CountryId) -> Result<usize, String> {
    if !train_inventory_valid(w, host) {
        return Err("invalid train inventory; mutation refused".into());
    }
    let c = owner.index();
    if c >= w.st.n_countries {
        return Err("invalid train inventory owner".into());
    }
    Ok(c)
}

pub fn take_train_model_stock(
    w: &mut World,
    host: &dyn LandHost,
    owner: CountryId,
    model: u32,
    want: i64,
) -> Result<(i64, EquipmentLots), String> {
    let c = train_inventory_preflight(w, host, owner)?;
    if want < 0 {
        return Err("negative train draw".into());
    }
    if !train_model_valid(w, host, model) {
        return Err("global train design required".into());
    }
    let mut lots = w.logistics.train_inventory.get(c).cloned().unwrap_or_default();
    let out = take_model(&mut lots, model, want);
    let taken = out.count(model);
    if let Some(slot) = w.logistics.train_lots_mut(c) {
        *slot = lots;
    }
    if let Some(slot) = w.equipment.train_stock_mut(c) {
        *slot -= taken;
    }
    Ok((taken, out))
}

pub fn clear_train_inventory_owner(w: &mut World, host: &dyn LandHost, owner: CountryId) -> Result<(), String> {
    let c = train_inventory_preflight(w, host, owner)?;
    if let Some(slot) = w.logistics.train_lots_mut(c) {
        *slot = EquipmentLots::default();
    }
    if let Some(slot) = w.equipment.train_stock_mut(c) {
        *slot = 0;
    }
    Ok(())
}

pub fn state_train_inventory(w: &mut World, host: &dyn LandHost, b: &mut Bin) {
    if b.writing() && !train_inventory_valid(w, host) {
        b.fail("invalid train inventory");
        return;
    }
    let mut rows: Vec<TrainLots> = w.logistics.train_inventory.iter().cloned().map(TrainLots).collect();
    b.vec_len(&mut rows, w.st.n_countries);
    if !b.writing() && !b.is_err() {
        let candidate: Vec<_> = rows.into_iter().map(|r| r.0).collect();
        if w.equipment.train_stockpiles.len() != w.st.n_countries
            || !candidate.iter().zip(&w.equipment.train_stockpiles).all(|(lots, &n)| train_lots_valid(w, host, lots, n))
        {
            b.fail("invalid train inventory");
            return;
        }
        w.logistics.replace_train_lots(candidate);
    }
    if !b.is_err() && !train_inventory_valid(w, host) {
        b.fail("invalid train inventory");
    }
}
