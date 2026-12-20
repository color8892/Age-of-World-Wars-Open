//! Exact donated missile lots, including physical loading and onward transfer chains.
use super::equipment_inventory::EquipmentLots;
use super::{Bin, CountryId, EquipmentType, World};
use crate::EconomyHost;
use aoww_world::state::missiles::MissileLauncher;
use std::collections::BTreeMap;

pub use aoww_logistics::shipments::{MissileOriginLot, MissileOriginPool};
use aoww_logistics::shipments::{draw_lots, surviving_lots};
pub use aoww_logistics::shipments::{lot_total, lots_valid, merge_lots, remove_ancestor};
pub fn draw_launcher_origins(l: &mut MissileLauncher, want: u32) -> Vec<MissileOriginLot> {
    draw_lots(&mut l.origins, l.count, want)
}
pub fn missile_lend_lease_model_allowed(w: &World, host: &dyn EconomyHost, sender: CountryId, receiver: CountryId, model: u32) -> bool {
    let Some(d) = crate::equipment_inventory::equipment_design_any(w, model)
        .filter(|_| aoww_world::shared_reads::missile_model_valid_of(&w.st, &w.equipment, model))
    else {
        return false;
    };
    match w.st.equipment.equipment_lend_lease_condition(&d.plan.equipment) {
        Ok(None) => true,
        Ok(Some(s)) => {
            // The equipment contract binds FROM to the receiver, even when entered
            // from a script that happened to have a state FROM.
            if w.event_queue.script_from_state < w.st.states.len() {
                let mut context = w.clone();
                context.event_queue.script_from_state = usize::MAX;
                host.trigger_with_country_from(&context, s, sender, receiver.raw()) == Some(true)
            } else {
                host.trigger_with_country_from(w, s, sender, receiver.raw()) == Some(true)
            }
        }
        Err(_) => false,
    }
}

pub fn missile_lend_lease_convoy_points(w: &World, model: u32, n: i64) -> Option<f64> {
    let d = crate::equipment_inventory::equipment_design_any(w, model)?;
    let cost = w.st.equipment.equipment_lend_lease_cost(&d.plan.equipment)?;
    let points = n.max(0) as f64 * cost * w.st.defines.convoys_per_lend_lease_point as f64;
    (points.is_finite() && points >= 0.0).then_some(points)
}

pub fn draw_missile_stock(w: &mut World, owner: CountryId, model: u32, wanted: u32) -> (u32, Vec<MissileOriginLot>) {
    let held = aoww_world::shared_reads::missile_stock_count(&w.strategic.missile_stock, owner, model);
    let n = wanted.min(held);
    let lots = w.strategic.draw_missile_origins(owner, model, held, n);
    w.strategic.take_missile_stock(owner, model, held, n);
    (n, lots)
}

pub fn add_missile_stock_origins(w: &mut World, owner: CountryId, model: u32, lots: Vec<MissileOriginLot>) {
    w.strategic.add_missile_origins(owner, model, lots);
}

pub fn missile_lend_lease_origins_valid(w: &World) -> bool {
    w.strategic.missile_lend_lease_origins.windows(2).all(|p| matches!(p, [a, b] if (a.owner, a.model) < (b.owner, b.model)))
        && w.strategic.missile_lend_lease_origins.iter().all(|p| {
            (p.owner as usize) < w.st.n_countries
                && aoww_world::shared_reads::missile_model_valid_of(&w.st, &w.equipment, p.model)
                && !p.lots.is_empty()
                && lots_valid(
                    &p.lots,
                    p.owner,
                    aoww_world::shared_reads::missile_stock_count(&w.strategic.missile_stock, CountryId(p.owner), p.model) as u64,
                    w.st.n_countries,
                )
        })
}

pub fn state_missile_lend_lease_origins(w: &mut World, b: &mut Bin) {
    b.vec(&mut w.strategic.missile_lend_lease_origins);
    if !b.is_err() && !missile_lend_lease_origins_valid(w) {
        b.fail("invalid physical missile lend-lease origin chain");
    }
}

pub fn draw_cargo_missiles(
    world: &mut World,
    sender: CountryId,
    receiver: CountryId,
    selected: &EquipmentLots,
) -> (EquipmentLots, Vec<MissileOriginPool>) {
    let mut models = EquipmentLots::default();
    let mut pools = Vec::new();
    for (&model, &want) in &selected.0 {
        if want <= 0 || !aoww_world::shared_reads::missile_model_valid_of(&world.st, &world.equipment, model) {
            continue;
        }
        let (n, mut origins) = draw_missile_stock(world, sender, model, aoww_types::cast::to_u32(want.min(i64::from(u32::MAX))));
        if n == 0 {
            continue;
        }
        let domestic = n as u64 - lot_total(&origins);
        for l in &mut origins {
            l.chain.push(receiver.raw());
        }
        if domestic > 0 {
            merge_lots(
                &mut origins,
                vec![MissileOriginLot { chain: vec![sender.raw(), receiver.raw()], count: aoww_types::cast::to_u32(domestic) }],
            );
        }
        origins.sort_by(|a, b| a.chain.cmp(&b.chain));
        models.0.insert(model, n as i64);
        pools.push(MissileOriginPool { owner: receiver.raw(), model, lots: origins });
    }
    (models, pools)
}

pub fn receive_cargo_missiles(
    world: &mut World,
    host: &dyn crate::EconomyEquipmentHost,
    receiver: CountryId,
    models: &EquipmentLots,
    pools: &[MissileOriginPool],
) -> (Vec<(u8, u64)>, f64) {
    let mut delivered = BTreeMap::<u8, u64>::new();
    let mut ic = 0.0;
    for (&model, &count) in &models.0 {
        let Some(d) = crate::equipment_inventory::equipment_design_any(world, model)
            .filter(|_| aoww_world::shared_reads::missile_model_valid_of(&world.st, &world.equipment, model))
        else {
            continue;
        };
        let Some(kind) = d.kind else {
            continue;
        };
        let kind = kind as u8;
        let cost = d.effective_ic_cost();
        let n = aoww_types::cast::to_u32(
            count
                .max(0)
                .min(i64::from(u32::MAX - aoww_world::shared_reads::missile_stock_count(&world.strategic.missile_stock, receiver, model))),
        );
        if n == 0 {
            continue;
        }
        let _ = host.change_named_missile_stock(world, receiver, model, n as i64);
        if let Some(pool) = pools.iter().find(|p| p.model == model && p.owner == receiver.raw()) {
            add_missile_stock_origins(world, receiver, model, surviving_lots(&pool.lots, n));
        }
        *delivered.entry(kind).or_default() += n as u64;
        ic += n as f64 * cost as f64;
    }
    (delivered.into_iter().collect(), ic)
}

pub fn surviving_missile_origins(pools: &[MissileOriginPool], models: &EquipmentLots) -> Vec<MissileOriginPool> {
    pools
        .iter()
        .filter_map(|p| {
            let n = aoww_types::cast::to_u32(models.0.get(&p.model).copied().unwrap_or(0).clamp(0, i64::from(u32::MAX)));
            (n > 0).then(|| MissileOriginPool { owner: p.owner, model: p.model, lots: surviving_lots(&p.lots, n) })
        })
        .collect()
}

pub fn missile_cargo_kinds(world: &World, models: &EquipmentLots) -> BTreeMap<u32, usize> {
    models
        .0
        .keys()
        .filter_map(|&id| {
            crate::equipment_inventory::equipment_design_any(world, id).and_then(|d| d.kind).and_then(|kind| {
                let slot = match kind {
                    EquipmentType::GuidedMissile => 0,
                    EquipmentType::BallisticMissile => 1,
                    EquipmentType::NuclearMissile => 2,
                    EquipmentType::SamMissile => 3,
                    _ => return None,
                };
                Some((id, slot))
            })
        })
        .collect()
}

pub fn missile_cargo_valid(world: &World, s: &super::lend_lease::LendLeaseShipment) -> bool {
    // A market contract carries missiles only as its one exact model.
    if s.contract != 0
        && (!s.missile_models.0.is_empty() || !s.missile_origins.is_empty())
        && (s.market_model == 0 || s.missile_models.0.keys().any(|&id| id != s.market_model))
    {
        return false;
    }
    s.missile_models
        .0
        .iter()
        .all(|(&id, &n)| n > 0 && n <= u32::MAX as i64 && aoww_world::shared_reads::missile_model_valid_of(&world.st, &world.equipment, id))
        && s.missile_origins.windows(2).all(|p| matches!(p, [a, b] if a.model < b.model))
        && s.missile_origins.len() == s.missile_models.0.len()
        && s.missile_origins.iter().all(|p| {
            p.owner == s.receiver
                && s.missile_models.0.get(&p.model).is_some_and(|&n| {
                    n > 0
                        && lot_total(&p.lots) == aoww_types::cast::to_u64(n)
                        && lots_valid(&p.lots, s.receiver, aoww_types::cast::to_u64(n), world.st.n_countries)
                        && p.lots.iter().all(|l| l.chain.get(l.chain.len() - 2) == Some(&s.sender))
                })
        })
}
