//! State deposits changed by scripts, separate from occupation sabotage.
use crate::EconomyHost;
use aoww_types::CountryId;
pub use aoww_world::state::resource_effects::{ResourceRight, TimedResourceChange};
use aoww_world::{Bin, World, res};

/// Deposits before occupation efficiency and resistance sabotage. Temporary
/// signed changes sum before clamping, so their order cannot change output.
pub fn state_resource_deposits(w: &World, host: &dyn EconomyHost, state: usize) -> [i32; res::N] {
    let mut values = w.resources.state_resources.get(state).copied().unwrap_or([0; res::N]).map(i64::from);
    for change in w.resources.timed_resource_changes.iter().filter(|c| c.state as usize == state && c.until > w.day) {
        if let Some(value) = values.get_mut(change.resource as usize) {
            *value += i64::from(change.amount);
        }
    }
    core::array::from_fn(|r| {
        let id = res::NAMES.get(r).copied().unwrap_or("");
        aoww_types::cast::f64_to_i32(
            (values.get(r).copied().unwrap_or(0) as f64
                + crate::catalog_buildings::geographic_state_modifier(w, host, state, &format!("state_resource_{id}"))
                + crate::catalog_buildings::geographic_state_modifier(w, host, state, &format!("temporary_state_resource_{id}")))
            .round()
            .clamp(0.0, f64::from(i32::MAX)),
        )
    })
}

pub fn grant_resource_rights(
    w: &mut World,
    host: &dyn EconomyHost,
    grantor: u16,
    receiver: CountryId,
    state: usize,
    resources: u8,
) -> Result<(), &'static str> {
    if grantor as usize >= w.st.n_countries
        || receiver.index() >= w.st.n_countries
        || state >= w.st.states.len()
        || resources == 0
        || resources >> res::N != 0
    {
        return Err("invalid resource concession");
    }
    // The latest grant replaces the same resource's prior concession.
    for right in w.resources.resource_rights.iter_mut().filter(|r| r.state as usize == state && r.grantor == grantor) {
        right.resources &= !resources;
    }
    w.resources.resource_rights.retain(|r| r.resources != 0);
    w.resources.resource_rights.push(ResourceRight {
        grantor,
        receiver: receiver.raw(),
        state: aoww_types::cast::to_u32(state),
        resources,
    });
    w.commerce.trade.res_production = crate::trade::resource_production(w, host);
    Ok(())
}

pub fn state_resource_rights(w: &mut World, b: &mut Bin) {
    let (mut econ, read) = crate::world_view::split(w);
    state_resource_rights_in(&mut econ, &read, b)
}

pub fn state_resource_rights_in(econ: &mut crate::world_view::EconomyMut<'_>, read: &crate::world_view::EconomyRead<'_>, b: &mut Bin) {
    b.vec(&mut econ.resources.resource_rights);
    if econ.resources.resource_rights.iter().enumerate().any(|(i, r)| {
        r.grantor as usize >= read.st.n_countries
            || r.receiver as usize >= read.st.n_countries
            || r.state as usize >= read.st.states.len()
            || r.resources == 0
            || r.resources >> res::N != 0
            || econ
                .resources
                .resource_rights
                .get(..i)
                .unwrap_or_default()
                .iter()
                .any(|p| p.state == r.state && p.grantor == r.grantor && p.resources & r.resources != 0)
    }) {
        b.fail("invalid resource rights");
    }
}

pub fn change_state_resource(
    w: &mut World,
    host: &dyn EconomyHost,
    state: usize,
    resource: usize,
    amount: i32,
    days: u32,
) -> Result<(), &'static str> {
    if state >= w.resources.state_resources.len() || resource >= res::N {
        return Err("invalid state or resource");
    }
    if amount == 0 {
        return Ok(());
    }
    if days == 0 {
        if let Some(value) = w.resources.state_resources.get_mut(state).and_then(|s| s.get_mut(resource)) {
            *value = aoww_types::cast::to_i32((i64::from(*value) + i64::from(amount)).clamp(0, i64::from(i32::MAX)));
        }
    } else {
        let until = w.day.checked_add(days).ok_or("resource expiration overflows game date")?;
        w.resources.timed_resource_changes.push(TimedResourceChange {
            state: aoww_types::cast::to_u32(state),
            resource: aoww_types::cast::to_u8(resource),
            amount,
            until,
        });
    }
    w.commerce.trade.res_production = crate::trade::resource_production(w, host);
    Ok(())
}

pub fn tick_resource_changes(w: &mut World) {
    let (mut econ, read) = crate::world_view::split(w);
    tick_resource_changes_in(&mut econ, &read)
}

pub fn tick_resource_changes_in(econ: &mut crate::world_view::EconomyMut<'_>, read: &crate::world_view::EconomyRead<'_>) {
    econ.resources.timed_resource_changes.retain(|c| c.until > read.day);
}
