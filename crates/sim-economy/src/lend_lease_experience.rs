//! Delivered lend-lease provenance and donor experience from equipment actually fighting.
//! Country/category pools estimate mixed anonymous lots; no design identity is invented.
use super::{Bin, EquipmentType, HOURS_PER_DAY, KINDS, World};
use aoww_types::CountryId;
use aoww_types::Pairs;
use aoww_world::Commerce;
pub use aoww_world::state::lend_lease_experience::{LendLeaseOrigin, LendLeasePool, NamedLendLeaseXpCarry};

fn lend_lease_kind_index(kind: EquipmentType) -> Option<usize> {
    kind.stock_slot().or(match kind {
        EquipmentType::Fighter => Some(KINDS),
        EquipmentType::Cas => Some(KINDS + 1),
        EquipmentType::Bomber => Some(KINDS + 2),
        EquipmentType::Transport => Some(KINDS + 3),
        EquipmentType::Scout => Some(KINDS + 4),
        _ => None,
    })
}

/// Accepted pre-loss physical origin piece-hours, never a category ownership estimate.
pub fn award_named_lend_lease_land_combat(w: &mut World, exposure: &[(u16, u8, f64)]) {
    let scale = w.st.defines.lend_lease_field_experience_scale as f64 / 24.0;
    for &(sender, kind, piece_hours) in exposure {
        let Some(kind) = EquipmentType::from_u8(kind).filter(|k| k.stock_slot().is_some()) else {
            continue;
        };
        award_named_lend_lease_use(w, CountryId(sender), kind, piece_hours * scale);
    }
}

pub fn award_named_lend_lease_use(w: &mut World, sender: CountryId, kind: EquipmentType, base_xp: f64) {
    if w.alive.get(sender.index()) != Some(&true) || !base_xp.is_finite() || base_xp <= 0.0 {
        return;
    }
    let army = kind.stock_slot().is_some();
    let air = matches!(kind, EquipmentType::Fighter | EquipmentType::Cas | EquipmentType::Bomber | EquipmentType::Scout);
    if !army && !air {
        return;
    }
    let Some(c_mods) = w.countries.country_mods.get(sender.index()) else {
        return;
    };
    let factor = if army { c_mods.army_experience_factor } else { c_mods.air_experience_factor };
    if !factor.is_finite() {
        return;
    }
    let key = (sender, kind as u8);
    let index =
        w.commerce.lend_lease.named_lend_lease_xp_carry.binary_search_by_key(&key, |r| (CountryId(r.sender), r.kind)).unwrap_or_else(|i| {
            w.commerce
                .lend_lease
                .named_lend_lease_xp_carry
                .insert(i, NamedLendLeaseXpCarry { sender: sender.raw(), kind: kind as u8, carry: 0 });
            i
        });
    let Some(row) = w.commerce.lend_lease.named_lend_lease_xp_carry.get_mut(index) else {
        return;
    };
    let incoming =
        aoww_types::cast::f64_to_u64((base_xp * (1.0 + f64::from(factor)).max(0.0) * 1_000_000.0).round().clamp(0.0, u64::MAX as f64));
    let total = incoming.saturating_add(row.carry as u64);
    let pool = if army { w.experience.army_experience.get_mut(sender.index()) } else { w.air.experience.get_mut(sender.index()) };
    let Some(pool) = pool else { return };
    let cap = if army { 50_000 } else { w.st.defines.branch_experience_caps[1] };
    *pool = pool.saturating_add(aoww_types::cast::to_i32((total / 10_000).min(i32::MAX as u64))).min(cap);
    row.carry = if *pool == cap { 0 } else { (total % 10_000) as u32 };
    w.commerce.lend_lease.named_lend_lease_xp_carry.retain(|r| r.carry > 0);
}

pub fn named_lend_lease_xp_valid(w: &World) -> bool {
    named_lend_lease_xp_valid_of(&w.commerce, w.st.n_countries)
}

/// [`named_lend_lease_xp_valid`] over the economy's own commerce state.
pub fn named_lend_lease_xp_valid_of(commerce: &Commerce, n_countries: usize) -> bool {
    commerce.lend_lease.named_lend_lease_xp_carry.pairs().all(|p| (p[0].sender, p[0].kind) < (p[1].sender, p[1].kind))
        && commerce.lend_lease.named_lend_lease_xp_carry.iter().all(|r| {
            (r.sender as usize) < n_countries
                && r.carry > 0
                && r.carry < 10_000
                && EquipmentType::from_u8(r.kind).is_some_and(|k| {
                    k.stock_slot().is_some()
                        || matches!(k, EquipmentType::Fighter | EquipmentType::Cas | EquipmentType::Bomber | EquipmentType::Scout)
                })
        })
}

pub fn state_named_lend_lease_xp(w: &mut World, b: &mut Bin) {
    let (mut econ, read) = crate::world_view::split(w);
    state_named_lend_lease_xp_in(&mut econ, &read, b)
}

pub fn state_named_lend_lease_xp_in(econ: &mut crate::world_view::EconomyMut<'_>, read: &crate::world_view::EconomyRead<'_>, b: &mut Bin) {
    b.vec(&mut econ.commerce.lend_lease.named_lend_lease_xp_carry);
    if !b.is_err() && !named_lend_lease_xp_valid_of(econ.commerce, read.st.n_countries) {
        b.fail("invalid named lend-lease XP carry");
    }
}

/// Only the personnel ledger stays constant over a batch of deliveries.
/// Warehouses, in-transit cargo and origin shares are still read per shipment.
/// The batch is stack-local to a single tick or standalone dispatch.
#[derive(Default)]
pub(super) struct Issued {
    by_owner: Vec<Option<[i64; KINDS]>>,
}

fn holdings_view<'a>(econ: &'a crate::world_view::EconomyMut<'_>) -> HoldingsView<'a> {
    HoldingsView { equipment: &*econ.equipment, pools: &*econ.pools, logistics: &*econ.logistics }
}

/// The economy state [`lend_lease_holdings_in`] reads.
struct HoldingsView<'a> {
    equipment: &'a aoww_world::EquipmentState,
    pools: &'a aoww_country::pools::PoolState,
    logistics: &'a aoww_world::LogisticsState,
}

/// Rows are independent per country; only those `wanted` are filled (others stay zero).
fn lend_lease_holdings_in(
    econ: &HoldingsView<'_>,
    read: &crate::world_view::EconomyRead<'_>,
    wanted: &[bool],
    issued: &mut Issued,
) -> Vec<[i64; KINDS + 5]> {
    let mut total = vec![[0i64; KINDS + 5]; read.st.n_countries];
    let kinds = crate::equipment_inventory::named_equipment_kinds_of(econ.equipment);
    let want = |c: usize| wanted.get(c).copied().unwrap_or(false);
    for (c, row) in total.iter_mut().enumerate() {
        if !want(c) {
            continue;
        }
        if let (Some(stock_c), Some(cap_c)) = (econ.equipment.stockpiles.get(c), econ.equipment.captured.get(c)) {
            for (r_k, (&s_k, &c_k)) in row.iter_mut().zip(stock_c.iter().zip(cap_c.iter())) {
                *r_k = s_k.max(0).saturating_add(c_k.max(0));
            }
        }
        for (j, pool) in
            [&econ.pools.fighters, &econ.pools.cas, &econ.pools.bombers, &econ.pools.transports, &econ.pools.scouts].into_iter().enumerate()
        {
            if let Some(slot) = row.get_mut(KINDS + j) {
                *slot = pool.get(c).copied().unwrap_or(0).max(0) as i64;
            }
        }
        // Named pieces have a separate physical ledger, including domestic
        // and captured models without a donor. They cannot dilute the
        // anonymous pool or subsequently earn anonymous donor experience.
        let stock_iter = econ.equipment.named_inventory.stock.get(c).into_iter().flat_map(|s| s.0.iter());
        let cap_iter = econ.equipment.named_inventory.captured.get(c).into_iter().flat_map(|s| s.0.iter());
        for (&model, &count) in stock_iter.chain(cap_iter) {
            if let Some(&kind) = kinds.get(&model)
                && let Some(slot) = row.get_mut(kind)
            {
                *slot = slot.saturating_sub(count).max(0);
            }
        }
        if let Some(stock) = read.aircraft_service.country_stock(aoww_types::cast::to_u16(c)) {
            for (&model, &count) in &stock.named {
                if let Some(kind) = crate::equipment_inventory::equipment_design_any_of(econ.equipment, model)
                    .and_then(|d| d.kind)
                    .and_then(lend_lease_kind_index)
                    && let Some(slot) = row.get_mut(kind)
                {
                    *slot = slot.saturating_sub(count as i64).max(0);
                }
            }
        }
        let gar_pair = read.garrison_equipment.get(c).zip(econ.equipment.named_inventory.garrisons.get(c));
        for (held, lots) in read.training.get(c).into_iter().flatten().map(|t| (&t.equipment, &t.named_equipment)).chain(gar_pair) {
            let mut anonymous = held.map(|n| n.max(0));
            for (&model, &count) in &lots.0 {
                if let Some(&kind) = kinds.get(&model)
                    && let Some(slot) = anonymous.get_mut(kind)
                {
                    *slot = slot.saturating_sub(count).max(0);
                }
            }
            for (r_k, &a_k) in row.iter_mut().zip(anonymous.iter()) {
                *r_k = r_k.saturating_add(a_k);
            }
        }
        for hub in econ.logistics.hub_truck_allocations.iter().filter(|r| r.owner as usize == c) {
            let named = hub.lots.0.values().copied().sum::<i64>();
            if let Some(slot) = row.get_mut(EquipmentType::Motorized as usize) {
                *slot = slot.saturating_add(hub.held.saturating_sub(named).max(0));
            }
        }
    }
    for wing in read.aircraft_service.wings() {
        let kind = match wing.role {
            aoww_air_service::ServiceRole::Fighter => KINDS,
            aoww_air_service::ServiceRole::Cas => KINDS + 1,
            aoww_air_service::ServiceRole::Bomber => KINDS + 2,
            aoww_air_service::ServiceRole::Transport => KINDS + 3,
            aoww_air_service::ServiceRole::Scout => KINDS + 4,
        };
        if !want(wing.owner as usize) {
            continue;
        }
        if let Some(slot) = total.get_mut(wing.owner as usize).and_then(|row| row.get_mut(kind)) {
            for &count in wing.named.values() {
                *slot = slot.saturating_sub(count as i64).max(0);
            }
        }
    }
    issued.by_owner.resize(read.st.n_countries, None);
    let missing = |c: usize| want(c) && issued.by_owner.get(c).is_some_and(Option::is_none);
    if (0..read.st.n_countries).any(missing) {
        let mut additions = vec![[0i64; KINDS]; read.st.n_countries];
        for d in read.equipment_live_divisions() {
            if !missing(d.owner.index()) {
                continue;
            }
            if let Some(row) = additions.get_mut(d.owner.index()) {
                let mut held = crate::equipment_readiness::division_equipment_held_of(econ.equipment, read.st, read.templates, d);
                if let Some(assigned) = econ.equipment.named_inventory.divisions.get(&d.id) {
                    for (&model, &count) in &assigned.lots.0 {
                        if let Some(&kind) = kinds.get(&model)
                            && let Some(slot) = held.get_mut(kind)
                        {
                            *slot = slot.saturating_sub(count).max(0);
                        }
                    }
                }
                for (v, n) in row.iter_mut().zip(held) {
                    *v = v.saturating_add(n.max(0));
                }
            }
        }
        for (c, (row, new)) in issued.by_owner.iter_mut().zip(additions).enumerate() {
            if row.is_none() && want(c) {
                *row = Some(new);
            }
        }
    }
    for (c, (row, saved)) in total.iter_mut().zip(&issued.by_owner).enumerate() {
        if want(c)
            && let Some(carried) = saved
        {
            for (v, &n) in row.iter_mut().zip(carried) {
                *v = v.saturating_add(n);
            }
        }
    }
    total
}

/// Losses reduce each donor proportionally; additional domestic/captured stock dilutes shares.
/// This is a pooled estimate, not identification of the origin of each physical piece.
pub fn reconcile_lend_lease_origins(world: &mut World) {
    reconcile_in_batch(world, &mut Issued::default());
}

pub(super) fn reconcile_in_batch(world: &mut World, issued: &mut Issued) {
    let (mut econ, read) = crate::world_view::split(world);
    reconcile_in_batch_in(&mut econ, &read, issued);
}

pub(super) fn reconcile_in_batch_in(
    econ: &mut crate::world_view::EconomyMut<'_>,
    read: &crate::world_view::EconomyRead<'_>,
    issued: &mut Issued,
) {
    if econ.commerce.lend_lease.lend_lease_origins.is_empty() {
        return;
    }
    let mut wanted = vec![false; read.st.n_countries];
    for p in &econ.commerce.lend_lease.lend_lease_origins {
        if let Some(w) = wanted.get_mut(p.receiver as usize) {
            *w = true;
        }
    }
    let totals = lend_lease_holdings_in(&holdings_view(econ), read, &wanted, issued);
    #[cfg(any(test, feature = "test-support"))]
    assert_eq!(totals, lend_lease_holdings_in(&holdings_view(econ), read, &wanted, &mut Issued::default()));
    for p in &mut econ.commerce.lend_lease.lend_lease_origins {
        let Some(k) = EquipmentType::from_u8(p.kind).and_then(lend_lease_kind_index) else { continue };
        let now = totals.get(p.receiver as usize).and_then(|r| r.get(k).copied()).unwrap_or(0);
        for origin in &mut p.origins {
            if now == 0 {
                origin.ppm = 0;
            } else if now > p.held {
                origin.ppm = aoww_types::cast::to_u32(i128::from(origin.ppm) * i128::from(p.held) / i128::from(now));
            }
        }
        p.held = now;
    }
}

/// Called only after a lend-lease shipment lands, using accepted (post-loss) quantities.
/// Market deliveries bypass this; renewing/cancelling a contract does not erase delivered origin.
pub fn note_lend_lease_origins(world: &mut World, sender: CountryId, receiver: CountryId, delivered: &[(u8, u64)]) {
    note_in_batch(world, sender, receiver, delivered, &mut Issued::default());
}

pub(super) fn note_in_batch(world: &mut World, sender: CountryId, receiver: CountryId, delivered: &[(u8, u64)], issued: &mut Issued) {
    let (mut econ, read) = crate::world_view::split(world);
    note_in_batch_in(&mut econ, &read, sender, receiver, delivered, issued);
}

pub(super) fn note_in_batch_in(
    econ: &mut crate::world_view::EconomyMut<'_>,
    read: &crate::world_view::EconomyRead<'_>,
    sender: CountryId,
    receiver: CountryId,
    delivered: &[(u8, u64)],
    issued: &mut Issued,
) {
    let mut wanted = vec![false; read.st.n_countries];
    if let Some(w) = wanted.get_mut(receiver.index()) {
        *w = true;
    }
    let totals = lend_lease_holdings_in(&holdings_view(econ), read, &wanted, issued);
    #[cfg(any(test, feature = "test-support"))]
    assert_eq!(totals, lend_lease_holdings_in(&holdings_view(econ), read, &wanted, &mut Issued::default()));
    for &(kind, quantity) in delivered {
        let Some(k) = EquipmentType::from_u8(kind).and_then(lend_lease_kind_index) else { continue };
        let now = totals.get(receiver.index()).and_then(|r| r.get(k).copied()).unwrap_or(0);
        let quantity = aoww_types::cast::to_i64(i128::from(quantity).min(i128::from(now)).max(0));
        if quantity == 0 || sender == receiver {
            continue;
        }
        let key = (receiver, kind);
        let pos = match econ.commerce.lend_lease.lend_lease_origins.binary_search_by_key(&key, |p| (CountryId(p.receiver), p.kind)) {
            Ok(i) => i,
            Err(i) => {
                econ.commerce
                    .lend_lease
                    .lend_lease_origins
                    .insert(i, LendLeasePool { receiver: receiver.raw(), kind, held: now - quantity, origins: Vec::new() });
                i
            }
        };
        let Some(p) = econ.commerce.lend_lease.lend_lease_origins.get_mut(pos) else {
            continue;
        };
        let before = (now - quantity).max(0);
        for origin in &mut p.origins {
            origin.ppm = aoww_types::cast::to_u32(i128::from(origin.ppm) * i128::from(before) / i128::from(now));
        }
        let gain = aoww_types::cast::to_u32(i128::from(quantity) * 1_000_000 / i128::from(now));
        match p.origins.binary_search_by_key(&sender, |o| CountryId(o.sender)) {
            Ok(i) => {
                if let Some(slot) = p.origins.get_mut(i) {
                    slot.ppm = slot.ppm.saturating_add(gain).min(1_000_000);
                }
            }
            Err(i) => p.origins.insert(i, LendLeaseOrigin { sender: sender.raw(), ppm: gain, carry: 0 }),
        }
        p.held = now;
    }
}

pub fn award_lend_lease_use(w: &mut World, receiver: CountryId, kind: EquipmentType, base_xp: f64) {
    if !base_xp.is_finite() || base_xp <= 0.0 {
        return;
    }
    let Ok(i) = w.commerce.lend_lease.lend_lease_origins.binary_search_by_key(&(receiver, kind as u8), |p| (CountryId(p.receiver), p.kind))
    else {
        return;
    };
    let Some(pool_entry) = w.commerce.lend_lease.lend_lease_origins.get_mut(i) else {
        return;
    };
    let army = kind.stock_slot().is_some();
    for origin in &mut pool_entry.origins {
        let c = origin.sender as usize;
        if w.alive.get(c) != Some(&true) || origin.ppm == 0 {
            continue;
        }
        let Some(c_mods) = w.countries.country_mods.get(c) else { continue };
        let factor = if army { c_mods.army_experience_factor } else { c_mods.air_experience_factor };
        if !factor.is_finite() {
            continue;
        }
        let micros = aoww_types::cast::f64_to_u64(
            (base_xp * f64::from(origin.ppm) * (1.0 + f64::from(factor)).max(0.0)).round().clamp(0.0, u64::MAX as f64),
        );
        let total = micros.saturating_add(origin.carry as u64);
        origin.carry = (total % 10_000) as u32;
        let xp = if army { w.experience.army_experience.get_mut(c) } else { w.air.experience.get_mut(c) };
        let Some(xp) = xp else { continue };
        let cap = if army { 50_000 } else { w.st.defines.branch_experience_caps[1] };
        *xp = xp.saturating_add(aoww_types::cast::to_i32((total / 10_000).min(i32::MAX as u64))).clamp(0, cap);
    }
}

/// Exposure is actual issued piece-hours from hourly battles. A full day's use earns
/// pieces × LEND_LEASE_FIELD_EXPERIENCE_SCALE before donor ownership/XP modifiers.
pub fn award_lend_lease_land_combat(w: &mut World, exposure: &[(u16, [f64; KINDS])]) {
    let scale = w.st.defines.lend_lease_field_experience_scale as f64 / HOURS_PER_DAY as f64;
    for &(receiver, row) in exposure {
        for (&eq_type, amount) in EquipmentType::LAND.iter().zip(row) {
            award_lend_lease_use(w, CountryId(receiver), eq_type, amount * scale);
        }
    }
    reconcile_lend_lease_origins(w);
}

pub fn state_lend_lease_origins(w: &mut World, b: &mut Bin) {
    let (mut econ, read) = crate::world_view::split(w);
    state_lend_lease_origins_in(&mut econ, &read, b)
}

pub fn state_lend_lease_origins_in(econ: &mut crate::world_view::EconomyMut<'_>, read: &crate::world_view::EconomyRead<'_>, b: &mut Bin) {
    b.vec(&mut econ.commerce.lend_lease.lend_lease_origins);
    if !b.writing() && !b.is_err() {
        let n = read.st.n_countries;
        let valid = econ
            .commerce
            .lend_lease
            .lend_lease_origins
            .windows(2)
            .all(|p| matches!(p, [a, b] if (a.receiver, a.kind) < (b.receiver, b.kind)))
            && econ.commerce.lend_lease.lend_lease_origins.iter().all(|p| {
                (p.receiver as usize) < n
                    && p.held >= 0
                    && EquipmentType::from_u8(p.kind).and_then(lend_lease_kind_index).is_some()
                    && p.origins.windows(2).all(|o| matches!(o, [a, b] if a.sender < b.sender))
                    && p.origins.iter().map(|o| o.ppm as u64).sum::<u64>() <= 1_000_000
                    && p.origins.iter().all(|o| (o.sender as usize) < n && o.sender != p.receiver && o.carry < 10_000)
            });
        if !valid {
            b.fail("invalid lend-lease equipment provenance");
        }
    }
}
