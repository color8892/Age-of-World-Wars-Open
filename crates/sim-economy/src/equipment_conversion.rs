//! Named chassis conversion: actual land/air reserve stock, costs and saved line bindings.
use super::{Bin, CommandError, CountryId, EquipmentType, World, res};
use crate::EconomyHost;
use aoww_types::Pairs;
use std::collections::BTreeMap;

pub fn air_index(kind: EquipmentType) -> Option<usize> {
    match kind {
        EquipmentType::Fighter => Some(0),
        EquipmentType::Cas => Some(1),
        EquipmentType::Bomber => Some(2),
        EquipmentType::Scout => Some(3),
        EquipmentType::Transport => Some(4),
        _ => None,
    }
}

pub use aoww_economy::production::EquipmentConversion;

/// Read-only admission and price used by player interfaces and the binding path.
pub fn equipment_conversion_preview(
    w: &World,
    host: &dyn EconomyHost,
    owner: CountryId,
    line: u32,
    source: Option<u32>,
) -> Result<Option<(i64, [f64; res::N])>, CommandError> {
    if !w.alive.get(owner.index()).copied().unwrap_or(false) {
        return Err(CommandError::forbidden("inactive conversion owner"));
    }
    let production = w
        .production
        .production_lines
        .get(owner.index())
        .and_then(|ls| ls.iter().find(|l| l.id == line))
        .ok_or(CommandError::not_found("conversion production line"))?;
    // The live setter treats an unchanged binding as a no-op, including
    // a temporarily unavailable target; quote its saved profile verbatim.
    if let Some(current) = equipment_conversion(w, owner, line).filter(|x| Some(x.source) == source) {
        return Ok(Some((current.ic_cost, current.resources)));
    }
    source
        .map(|source| {
            if !crate::equipment_designs::production_line_technology_ready(w, host, aoww_types::CountryId(owner.raw()), production) {
                return Err(CommandError::forbidden("conversion target technology is unavailable"));
            }
            let profile = conversion_profile(w, host, owner, source, production.design_id)?;
            // Native production tooltip: only outdated or captured stock can
            // be converted. Obsolete bindings may wait for future stock.
            if !crate::equipment_inventory::equipment_design_any(w, source).is_some_and(|d| d.obsolete) {
                if production.equipment_type.stock_slot().is_some() {
                    if conversion_source_pools(w, owner, source).1 == 0 {
                        return Err(CommandError::forbidden("conversion source must be obsolete or have captured stock"));
                    }
                } else if crate::equipment_designs::equipment_design(w, aoww_types::CountryId(owner.raw()), source).is_some() {
                    return Err(CommandError::forbidden("aircraft conversion source must be obsolete or a foreign design held in reserve"));
                }
            }
            Ok(profile)
        })
        .transpose()
}

/// A daily budget prevents two conversion lines from consuming the same
/// named input. Captured named chassis retain their source identity until used.
pub fn conversion_source_pools(w: &World, owner: CountryId, source: u32) -> (i64, i64) {
    let c = owner.index();
    let Some(design) = crate::equipment_inventory::equipment_design_any(w, source) else { return (0, 0) };
    if c >= w.st.n_countries {
        return (0, 0);
    }
    if let Some(index) = design.kind.and_then(air_index) {
        if !design.obsolete && crate::equipment_designs::equipment_design(w, owner, source).is_some() {
            return (0, 0);
        }
        let totals = [&w.pools.fighters, &w.pools.cas, &w.pools.bombers, &w.pools.scouts, &w.pools.transports];
        let pool_total = totals.get(index).and_then(|v| v.get(c).copied()).unwrap_or(0).max(0) as i64;
        return ((w.air.air_service.aircraft_service.named_stock(owner.raw(), source) as i64).min(pool_total), 0);
    }
    let Some(slot) = design.kind.and_then(|k| k.stock_slot()) else { return (0, 0) };
    let own = if design.obsolete {
        let inv_own = w.equipment.named_inventory.stock.get(c).map_or(0, |s| s.count(source)).max(0);
        let stock_cs = w.equipment.stockpiles.get(c).and_then(|r| r.get(slot).copied()).unwrap_or(0).max(0);
        inv_own.min(stock_cs)
    } else {
        0
    };
    let inv_cap = w.equipment.named_inventory.captured.get(c).map_or(0, |s| s.count(source)).max(0);
    let cap_cs = w.equipment.captured.get(c).and_then(|r| r.get(slot).copied()).unwrap_or(0).max(0);
    let captured = inv_cap.min(cap_cs);
    (own, captured)
}

/// Binding and unbinding discard the old mode's partial IC, as it cannot
/// represent both a whole new piece and a conversion of an existing piece.
/// All checks precede changes to the line, manual mode and saved binding.
pub fn set_equipment_conversion(
    w: &mut World,
    host: &dyn EconomyHost,
    owner: CountryId,
    line: u32,
    source: Option<u32>,
) -> Result<(), CommandError> {
    if !w.alive.get(owner.index()).copied().unwrap_or(false) {
        return Err(CommandError::forbidden("inactive conversion owner"));
    }
    let production = w
        .production
        .production_lines
        .get(owner.index())
        .and_then(|ls| ls.iter().find(|l| l.id == line))
        .ok_or(CommandError::not_found("conversion production line"))?;
    if equipment_conversion(w, owner, line).map(|x| x.source) == source {
        return Ok(());
    }
    let profile = crate::equipment_conversion::equipment_conversion_preview(w, host, owner, line, source)?;
    let prepared = source
        .zip(profile)
        .map(|(source, (ic_cost, resources))| {
            Ok::<_, CommandError>(EquipmentConversion {
                owner: owner.raw(),
                line,
                source,
                target: production.design_id,
                ic_cost,
                resources,
                converted: 0,
            })
        })
        .transpose()?;
    w.equipment.equipment_conversions.retain(|x| (x.owner, x.line) != (owner.raw(), line));
    if let Some(conversion) = prepared {
        match w.equipment.equipment_conversions.binary_search_by_key(&(owner, line), |x| (CountryId(x.owner), x.line)) {
            Err(at) => w.equipment.equipment_conversions.insert(at, conversion),
            Ok(at) => {
                if let Some(slot) = w.equipment.equipment_conversions.get_mut(at) {
                    *slot = conversion;
                }
            }
        }
    }
    if let Some(l) = w.production.production_lines.get_mut(owner.index()).and_then(|ls| ls.iter_mut().find(|l| l.id == line)) {
        l.progress = 0;
    }
    if let Some(flag) = w.production.production_manual.get_mut(owner.index()) {
        *flag = true;
    }
    Ok(())
}

pub fn equipment_conversion(w: &World, owner: CountryId, line: u32) -> Option<&EquipmentConversion> {
    w.equipment
        .equipment_conversions
        .binary_search_by_key(&(owner, line), |x| (CountryId(x.owner), x.line))
        .ok()
        .and_then(|i| w.equipment.equipment_conversions.get(i))
}

fn conversion_profile(
    w: &World,
    host: &dyn crate::EconomyEquipmentHost,
    owner: CountryId,
    source: u32,
    target: u32,
) -> Result<(i64, [f64; res::N]), CommandError> {
    if owner.index() >= w.st.n_countries || source == target {
        return Err(CommandError::invalid("invalid conversion owner or identical model"));
    }
    let old = crate::equipment_inventory::equipment_design_any(w, source).ok_or(CommandError::not_found("conversion source model"))?;
    let new = crate::equipment_designs::equipment_design(w, aoww_types::CountryId(owner.raw()), target)
        .ok_or_else(|| CommandError::not_found("conversion target model not owned"))?;
    let aircraft = new.kind.and_then(air_index).is_some();
    let (cost, resources) = if aircraft {
        if old.kind.and_then(air_index).is_none() {
            return Err(CommandError::forbidden("aircraft conversion requires a physical aircraft source"));
        }
        let source = host.aircraft_inventory(w);
        for id in [old.id, new.id] {
            source
                .resolve_model(id)
                .map_err(|e| e.to_string())
                .map_err(CommandError::invalid)?
                .ok_or(CommandError::invalid("aircraft conversion model is unresolved"))?;
        }
        w.st.equipment
            .aircraft_conversion_profile(
                &old.plan,
                &new.plan,
                w.st.defines.land_conversion_ic_factor,
                w.st.defines.land_conversion_resource_min,
            )
            .map_err(CommandError::invalid)?
    } else {
        if old.kind != Some(EquipmentType::Tanks) || new.kind != old.kind {
            return Err(CommandError::forbidden("conversion requires a target land chassis and compatible source"));
        }
        w.st.equipment
            .land_conversion_profile(
                &old.plan,
                &new.plan,
                w.st.defines.land_conversion_ic_factor,
                w.st.defines.land_conversion_resource_min,
            )
            .map_err(CommandError::invalid)?
    };
    let cost = cost as f64 * (1.0_f64 + new.equipment_bonus("build_cost_ic")).max(0.0);
    if !cost.is_finite() || cost >= i64::MAX as f64 {
        return Err(CommandError::invalid("conversion snapshot cost overflow"));
    }
    let factor = (1.0_f64 + new.equipment_bonus("resources")).max(0.0);
    let resources = resources.map(|value| value * factor);
    if resources.iter().any(|n| !n.is_finite() || *n < 0.0) {
        return Err(CommandError::invalid("invalid conversion snapshot resources"));
    }
    Ok((aoww_types::cast::f64_to_i64(cost.round().max(1.0)), resources))
}

pub fn refresh_equipment_conversion_rewards(w: &mut World, host: &dyn EconomyHost, owner: CountryId) -> Result<(), String> {
    let updates: Vec<_> = w
        .equipment
        .equipment_conversions
        .iter()
        .enumerate()
        .filter(|(_, x)| x.owner == owner)
        .map(|(i, x)| conversion_profile(w, host, owner, x.source, x.target).map(|profile| (i, profile)))
        .collect::<Result<_, _>>()
        .map_err(|e| format!("{e:?}"))?;
    for (i, (cost, resources)) in updates {
        if let Some(conv) = w.equipment.equipment_conversions.get_mut(i) {
            conv.ic_cost = cost;
            conv.resources = resources;
        }
    }
    Ok(())
}

pub fn remove_equipment_conversion(w: &mut World, owner: CountryId, line: u32) {
    let (mut econ, _) = crate::world_view::split(w);
    remove_equipment_conversion_in(&mut econ, owner, line)
}

pub fn remove_equipment_conversion_in(econ: &mut crate::world_view::EconomyMut<'_>, owner: CountryId, line: u32) {
    econ.equipment.equipment_conversions.retain(|x| (x.owner, x.line) != (owner.raw(), line));
}

pub fn conversion_inputs(w: &World, owner: CountryId) -> BTreeMap<u32, i64> {
    let mut inputs = BTreeMap::new();
    for conversion in w.equipment.equipment_conversions.iter().filter(|x| x.owner == owner) {
        let (own, captured) = crate::equipment_conversion::conversion_source_pools(w, owner, conversion.source);
        inputs.insert(conversion.source, own.saturating_add(captured));
    }
    inputs
}

pub fn conversion_line_ready(w: &World, owner: CountryId, line: u32) -> bool {
    equipment_conversion(w, owner, line)
        .is_none_or(|x| conversion_inputs(w, owner).get(&x.source).copied().unwrap_or(0) > 0 && x.converted < u64::MAX)
}

/// Conversion speed bonuses (`CONVERSION_SPEED_BONUS`, `equipment_conversion_speed`, the
/// manufacturer's) enlarge the saving against building the model new, as the wiki says: the
/// effective cost is full − (full − conversion) × (1 + bonus), at least 1% of full. Returned as
/// the speed factor on the line's stored conversion cost.
pub fn conversion_speed(w: &World, owner: CountryId, line: u32, manufacturer_factor: f32) -> f64 {
    let Some(conversion) = equipment_conversion(w, owner, line) else { return 1.0 };
    let conv_speed = w.countries.country_mods.get(owner.index()).map_or(0.0, |m| m.equipment_conversion_speed as f64);
    let bonus = w.st.defines.conversion_speed_bonus as f64 + conv_speed + manufacturer_factor as f64;
    let converted = conversion.ic_cost as f64;
    let full = crate::equipment_designs::equipment_design(w, aoww_types::CountryId(owner.raw()), conversion.target)
        .map_or(converted, |d| d.plan.ic_cost as f64 * (1.0 + d.equipment_bonus("build_cost_ic")).max(0.0));
    let effective = (full - (full - converted).max(0.0) * (1.0 + bonus).max(0.0)).max(full * 0.01).max(1.0);
    (converted / effective).max(0.0)
}

/// Settle the day's accepted outputs. Aggregate requirements are validated
/// before any input is removed; the production caller must cap using the
/// single daily budget before it adds target inventory.
pub fn settle_equipment_conversions(
    w: &mut World,
    host: &dyn crate::EconomyEquipmentHost,
    made: &[(u16, u32, i64)],
) -> Result<BTreeMap<(u16, u32, u32, u16), i64>, String> {
    let mut required: BTreeMap<(u16, u32), i64> = BTreeMap::new();
    let mut totals: BTreeMap<(u16, u32), u64> = BTreeMap::new();
    for &(owner, line, count) in made {
        if count <= 0 {
            continue;
        }
        let Some(conversion) = equipment_conversion(w, CountryId(owner), line) else { continue };
        let n = required.entry((owner, conversion.source)).or_default();
        *n = n.checked_add(count).ok_or("conversion input count overflow")?;
        let n = totals.entry((owner, line)).or_default();
        *n = n.checked_add(aoww_types::cast::to_u64(count)).ok_or("conversion history overflow")?;
        conversion.converted.checked_add(*n).ok_or("conversion history overflow")?;
    }
    for (&(owner, source), &count) in &required {
        if conversion_inputs(w, CountryId(owner)).get(&source).copied().unwrap_or(0) < count {
            return Err("conversion source budget was exceeded".into());
        }
    }
    // Validate every aircraft transformation on one candidate ledger before
    // touching any land stock. Existing wings are outside this reserve pool.
    let mut air_requests = Vec::new();
    for &(owner, line, count) in made {
        if count <= 0 {
            continue;
        }
        let Some(conversion) = equipment_conversion(w, CountryId(owner), line) else {
            continue;
        };
        if crate::equipment_inventory::equipment_design_any(w, conversion.target).and_then(|d| d.kind).and_then(air_index).is_none() {
            continue;
        }
        air_requests.push((
            owner,
            conversion.source,
            conversion.target,
            u32::try_from(count).map_err(|_| "aircraft conversion count overflow")?,
        ));
    }
    let aircraft = if air_requests.is_empty() {
        None
    } else {
        let mut ledger = w.air.air_service.aircraft_service.clone();
        ledger.convert_reserve_models(&host.aircraft_inventory(w), &air_requests)?;
        Some(ledger)
    };
    let mut origins = BTreeMap::new();
    for &(owner, line, count) in made {
        if count <= 0 {
            continue;
        }
        let Some(conversion) = equipment_conversion(w, CountryId(owner), line) else {
            continue;
        };
        let (source, target) = (conversion.source, conversion.target);
        let c = owner as usize;
        let Some(slot) = crate::equipment_inventory::equipment_design_any(w, source).and_then(|d| d.kind).and_then(|k| k.stock_slot())
        else {
            continue;
        };
        let own = crate::equipment_conversion::conversion_source_pools(w, CountryId(owner), source).0.min(count);
        let captured = count - own;
        if let (Some(stock_inv), Some(cap_inv)) =
            (w.equipment.named_inventory.stock.get_mut(c), w.equipment.named_inventory.captured.get_mut(c))
        {
            for (pool, removed) in [(stock_inv, own), (cap_inv, captured)] {
                if removed == 0 {
                    continue;
                }
                let provenance = pool.take_origin_subset(source, removed, pool.count(source));
                for ((_, sender), n) in provenance {
                    *origins.entry((owner, line, target, sender)).or_default() += n;
                }
                let remainder = pool.count(source) - removed;
                if remainder == 0 {
                    pool.0.remove(&source);
                } else {
                    pool.0.insert(source, remainder);
                }
            }
        }
        if let Some(slot_mut) = w.equipment.stockpiles.get_mut(c).and_then(|r| r.get_mut(slot)) {
            *slot_mut -= own;
        }
        if let Some(slot_mut) = w.equipment.captured.get_mut(c).and_then(|r| r.get_mut(slot)) {
            *slot_mut -= captured;
        }
    }
    for ((owner, line), count) in totals {
        if let Ok(at) = w.equipment.equipment_conversions.binary_search_by_key(&(owner, line), |x| (x.owner, x.line))
            && let Some(conv) = w.equipment.equipment_conversions.get_mut(at)
        {
            conv.converted += count;
        }
    }
    if let Some(ledger) = aircraft {
        w.air.air_service.aircraft_service = ledger;
    }
    Ok(origins)
}

pub fn equipment_conversions_valid(w: &World, host: &dyn EconomyHost) -> bool {
    w.equipment.equipment_conversions.pairs().all(|p| (p[0].owner, p[0].line) < (p[1].owner, p[1].line))
        && w.equipment.equipment_conversions.iter().all(|x| {
            w.production.production_lines.get(x.owner as usize).and_then(|ls| ls.iter().find(|l| l.id == x.line)).is_some_and(|l| {
                l.design_id == x.target && (l.equipment_type == EquipmentType::Tanks || air_index(l.equipment_type).is_some())
            }) && conversion_profile(w, host, CountryId(x.owner), x.source, x.target)
                .is_ok_and(|(cost, resources)| cost == x.ic_cost && resources == x.resources)
        })
}

pub fn state_equipment_conversions(w: &mut World, b: &mut Bin) {
    let (mut econ, _) = crate::world_view::split(w);
    state_equipment_conversions_in(&mut econ, b)
}

pub fn state_equipment_conversions_in(econ: &mut crate::world_view::EconomyMut<'_>, b: &mut Bin) {
    b.vec(&mut econ.equipment.equipment_conversions);
    // Validation belongs at the end of state_all, after designs and MIOs.
}
