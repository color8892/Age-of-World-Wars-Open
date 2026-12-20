//! Physical native initial carrier placement, without reclassifying unknown anonymous old saves.
use super::{AirMission, AirWingType, BTreeMap, CountryId, EquipmentType, World};
use crate::history_oob::carriers::OobCarrierAircraft;
use crate::sim::air_navy::new_wing;
use crate::sim::air_wing_names::set_air_wing_name;
use crate::sim::air_wing_sizes::aircraft_wing_base;
use crate::sim::air_wing_sizes::native_aircraft_wing_size;
use crate::sim::aircraft_service::transfers::assign_aircraft_models;
use crate::sim::aircraft_service::transfers::receive_service_production_batch;
use crate::sim::carrier_platforms::carrier_model_allowed_on;
use crate::sim::initial_carrier_models::initial_aircraft_model;
use crate::sim::initial_carrier_models::initial_carrier_model;
#[derive(Clone, Debug, Default)]
pub struct InitialCarrierAirReport {
    pub carriers: usize,
    pub planes: u64,
    pub land_bases: usize,
    pub land_planes: u64,
    pub pending: Vec<String>,
}
struct InitialWing {
    model: u32,
    kind: EquipmentType,
    count: u32,
    name: Option<String>,
    capacity: u32,
    native: bool,
}
struct Placement {
    wings: Vec<InitialWing>,
    ship: Option<u64>,
    owner: u16,
    base: u16,
    models: BTreeMap<u32, (EquipmentType, u32)>,
    old: [u32; 5],
}
fn slot(kind: EquipmentType) -> Option<usize> {
    match kind {
        EquipmentType::Fighter => Some(0),
        EquipmentType::Cas => Some(1),
        EquipmentType::Bomber => Some(2),
        EquipmentType::Transport => Some(3),
        EquipmentType::Scout => Some(4),
        _ => None,
    }
}
fn initial_carrier_plan(
    w: &mut World,
    data: &crate::game_data::GameData,
    owner: CountryId,
    name: &str,
    rows: &[&OobCarrierAircraft],
) -> Result<Placement, String> {
    let ships: Vec<_> =
        w.naval.runtime.active_ships().filter(|s| s.owner == owner && s.name == name && s.hp > 0.0).map(|s| s.id.0).collect();
    let [ship] = ships.as_slice() else {
        return Err("carrier name is missing or ambiguous".into());
    };
    let ship = *ship;
    let count = rows.iter().map(|r| r.count as u64).sum::<u64>();
    if count > i32::MAX as u64 || crate::sim::carrier_aircraft::carrier_deck_capacity(w, ship) == 0 {
        return Err("native carrier has no usable deck or an unrepresentable plane count".into());
    }
    let port = w
        .naval
        .runtime
        .ship(crate::naval_ship_runtime::ShipId(ship))
        .and_then(|s| s.home_port)
        .ok_or("initial carrier home port missing")?;
    let base =
        aoww_types::cast::to_u16(w.st.states.iter().position(|s| s.provinces.contains(&port)).ok_or("carrier home port state missing")?);
    let mut plan = Placement { wings: Vec::new(), ship: Some(ship), owner: owner.raw(), base, models: BTreeMap::new(), old: [0; 5] };
    for row in rows {
        if data.tag(&row.owner) != Some(owner.raw()) {
            return Err("aircraft owner differs from its explicit OOB receiver".into());
        }
        if !row.unresolved.is_empty() {
            return Err(format!("unrepresented initial aircraft fields: {:?}", row.unresolved));
        }
        let (id, kind) = if crate::sim::carrier_platforms::mega_carrier_platform(w, ship) {
            initial_aircraft_model(w, data, row, false)?
        } else {
            initial_carrier_model(w, data, row)?
        };
        if !carrier_model_allowed_on(w, ship, id) {
            return Err("initial aircraft are not admitted by their physical platform".into());
        }
        let base = aircraft_wing_base(w, Some(ship))?;
        let native_capacity = native_aircraft_wing_size(w, id, base)?;
        let capacity =
            native_capacity.unwrap_or_else(|| aoww_types::cast::to_u32(w.st.defines.wing_size.max(1))).min(w.st.defines.air_wing_max_size);
        plan.wings.push(InitialWing {
            model: id,
            kind,
            count: row.count,
            name: row.wing_name.clone(),
            capacity,
            native: native_capacity.is_some(),
        });
        let entry = plan.models.entry(id).or_insert((kind, 0));
        entry.1 = entry.1.checked_add(row.count).ok_or("initial aircraft count overflow")?;
        for (slot, n) in plan.old.iter_mut().zip(&row.legacy_counts) {
            *slot = slot.checked_add(*n).ok_or("legacy air count overflow")?;
        }
    }
    Ok(plan)
}

fn initial_land_air_plan(
    w: &mut World,
    data: &crate::game_data::GameData,
    owner: CountryId,
    state: u32,
    rows: &[&crate::history_oob::carriers::OobLandAircraft],
) -> Result<Placement, String> {
    let base = w.st.states.iter().position(|s| s.id == state).ok_or("native air base state does not exist")?;
    if w.buildings.state_air_base.get(base).copied().unwrap_or(0) == 0 {
        return Err("native air base has no airfield".into());
    }
    // The OOB itself explicitly places these planes at this state; preserve
    // foreign basing without inventing a general access grant or changing control.
    let mut plan = Placement {
        wings: Vec::new(),
        ship: None,
        owner: owner.raw(),
        base: aoww_types::cast::to_u16(base),
        models: BTreeMap::new(),
        old: [0; 5],
    };
    let mut count = 0u64;
    for record in rows {
        let row = &record.aircraft;
        if data.tag(&row.owner) != Some(owner.raw()) || !row.unresolved.is_empty() {
            return Err("unrepresented land aircraft ownership or fields".into());
        }
        let (id, kind) = initial_aircraft_model(w, data, row, false)?;
        let native_capacity = native_aircraft_wing_size(w, id, crate::units_data::AirWingBase::Land)?;
        let capacity =
            native_capacity.unwrap_or_else(|| aoww_types::cast::to_u32(w.st.defines.wing_size.max(1))).min(w.st.defines.air_wing_max_size);
        plan.wings.push(InitialWing {
            model: id,
            kind,
            count: row.count,
            name: row.wing_name.clone(),
            capacity,
            native: native_capacity.is_some(),
        });
        let entry = plan.models.entry(id).or_insert((kind, 0));
        entry.1 = entry.1.checked_add(row.count).ok_or("initial land aircraft count overflow")?;
        count += row.count as u64;
        if count > i32::MAX as u64 {
            return Err("initial land aircraft count overflow".into());
        }
        for (slot, n) in plan.old.iter_mut().zip(&row.legacy_counts) {
            *slot = slot.checked_add(*n).ok_or("legacy land air count overflow")?;
        }
    }
    Ok(plan)
}

/// New-game-only conversion of the documented coarse projection. Existing save restore
/// replaces these ledgers normally; it never attaches old anonymous wings by guessed name.
pub(super) fn initialize_historical_carrier_aircraft(world: &mut World, data: &crate::game_data::GameData) -> InitialCarrierAirReport {
    let mut report = InitialCarrierAirReport::default();
    if !world.naval.carrier_air_wings.is_empty()
        || (data.oob.carrier_air.values().all(Vec::is_empty) && data.oob.land_air.values().all(Vec::is_empty))
    {
        return report;
    }
    let service = world.air.air_service.aircraft_service.snapshot();
    if !service.stock.is_empty() || !service.wings.is_empty() {
        report.pending.push("new-game carrier placement requires untouched coarse aircraft ledgers".into());
        return report;
    }
    let mut staged = world.clone();
    let mut plans = Vec::new();
    for (owner, tag) in data.countries.iter().enumerate().map(|(i, c)| (aoww_types::cast::to_u16(i), &c.tag)) {
        let rows = data.oob.carrier_air.get(tag).map(Vec::as_slice).unwrap_or(&[]);
        let mut ships = BTreeMap::<&str, Vec<&OobCarrierAircraft>>::new();
        for row in rows {
            ships.entry(&row.ship).or_default().push(row);
        }
        for (name, rows) in ships {
            let mut candidate = staged.clone();
            match initial_carrier_plan(&mut candidate, data, CountryId(owner), name, &rows) {
                Ok(plan) => {
                    staged = candidate;
                    plans.push(plan);
                }
                Err(e) => report.pending.push(format!("{tag}/{name}: {e}")),
            }
        }
    }
    for (owner, tag) in data.countries.iter().enumerate().map(|(i, c)| (aoww_types::cast::to_u16(i), &c.tag)) {
        if world.alive.get(owner as usize) != Some(&true) {
            continue;
        }
        let Some(rows) = data.oob.land_air.get(tag) else {
            continue;
        };
        let mut bases = BTreeMap::<u32, Vec<&crate::history_oob::carriers::OobLandAircraft>>::new();
        for row in rows {
            bases.entry(row.state).or_default().push(row);
        }
        for (state, rows) in bases {
            let mut candidate = staged.clone();
            match initial_land_air_plan(&mut candidate, data, CountryId(owner), state, &rows) {
                Ok(plan) => {
                    staged = candidate;
                    plans.push(plan);
                }
                Err(e) => report.pending.push(format!("{tag}/state {state}: {e}")),
            }
        }
    }
    let result = (|| -> Result<(), String> {
        let mut old = BTreeMap::<u16, [u32; 5]>::new();
        let mut new = Vec::new();
        for p in &plans {
            let row = old.entry(p.owner).or_default();
            for (slot, n) in row.iter_mut().zip(&p.old) {
                *slot = slot.checked_add(*n).ok_or("initial air projection overflow")?;
            }
            for (&model, &(kind, n)) in &p.models {
                new.push((p.owner, kind, model, n));
            }
        }
        for (owner, counts) in old {
            for (i, &n) in counts.iter().enumerate() {
                let pool = match i {
                    0 => &mut staged.pools.fighters,
                    1 => &mut staged.pools.cas,
                    2 => &mut staged.pools.bombers,
                    3 => &mut staged.pools.transports,
                    _ => &mut staged.pools.scouts,
                };
                let Some(total) = pool.get_mut(owner as usize) else {
                    return Err("invalid carrier owner".into());
                };
                if *total < aoww_types::cast::to_i32(n) {
                    return Err("coarse initial aircraft total smaller than its explicit source".into());
                }
                *total -= aoww_types::cast::to_i32(n);
                let mut left = n;
                for w in staged.air.wings.iter_mut().rev().filter(|w| w.owner == owner) {
                    let k = match w.wing_type {
                        AirWingType::Fighter => 0,
                        AirWingType::CAS => 1,
                        AirWingType::StrategicBomber => 2,
                        AirWingType::Transport => 3,
                        AirWingType::Scout => 4,
                    };
                    if k == i {
                        let take = left.min(w.count);
                        w.count -= take;
                        left -= take;
                    }
                }
            }
        }
        staged.air.wings.retain(|w| w.count > 0);
        crate::sim::air_wing_names::reconcile_air_wing_names(&mut staged);
        for &(owner, kind, _, n) in &new {
            let pool = match slot(kind).ok_or("invalid carrier role")? {
                0 => &mut staged.pools.fighters,
                1 => &mut staged.pools.cas,
                2 => &mut staged.pools.bombers,
                3 => &mut staged.pools.transports,
                _ => &mut staged.pools.scouts,
            };
            let Some(total) = pool.get_mut(owner as usize) else {
                return Err("invalid carrier owner".into());
            };
            *total = total.checked_add(aoww_types::cast::to_i32(n)).ok_or("initial carrier aggregate overflow")?;
        }
        receive_service_production_batch(&mut staged, &new)?;
        for p in &plans {
            for source in &p.wings {
                let (model, kind, n) = (source.model, source.kind, source.count);
                let wt = match kind {
                    EquipmentType::Fighter => AirWingType::Fighter,
                    EquipmentType::Cas => AirWingType::CAS,
                    EquipmentType::Bomber => AirWingType::StrategicBomber,
                    EquipmentType::Transport => AirWingType::Transport,
                    EquipmentType::Scout => AirWingType::Scout,
                    _ => return Err("invalid initial wing role".into()),
                };
                if let Some(name) = source.name.as_deref()
                    && n > source.capacity
                {
                    report.pending.push(format!("initial wing name awaits oversized source-group semantics: {name}"));
                }
                let mut left = n;
                while left > 0 {
                    let count = left.min(source.capacity);
                    left -= count;
                    let mut w = new_wing(&mut staged, CountryId(p.owner), p.base, wt, count);
                    w.mission = AirMission::None;
                    w.target_zone = None;
                    let id = w.id;
                    staged.air.wings.push(w);
                    if n <= source.capacity
                        && let Some(name) = &source.name
                    {
                        set_air_wing_name(&mut staged, id, name)?;
                    }
                    assign_aircraft_models(&mut staged, CountryId(p.owner), id, &[(Some(model), count)])?;
                    if let Some(ship) = p.ship {
                        staged.naval.carrier_air_wings.push(super::carrier_aircraft::CarrierAirWing {
                            wing: id,
                            ship: Some(ship),
                            reinforce_after: 0,
                            mega_carrier: crate::sim::carrier_platforms::mega_carrier_platform(&staged, ship),
                            models: vec![super::carrier_aircraft::CarrierTargetBatch {
                                model,
                                count: if source.native { source.capacity } else { count },
                            }],
                        });
                    }
                }
            }
        }
        staged.naval.carrier_air_wings.sort_by_key(|r| r.wing);
        Ok(())
    })();
    match result {
        Ok(()) => {
            report.carriers = plans.iter().filter(|p| p.ship.is_some()).count();
            report.planes = plans.iter().filter(|p| p.ship.is_some()).flat_map(|p| p.models.values()).map(|r| r.1 as u64).sum();
            report.land_bases = plans.iter().filter(|p| p.ship.is_none()).count();
            report.land_planes = plans.iter().filter(|p| p.ship.is_none()).flat_map(|p| p.models.values()).map(|r| r.1 as u64).sum();
            *world = staged;
        }
        Err(e) => report.pending.push(format!("initial carrier placement transaction refused: {e}")),
    }
    report
}
