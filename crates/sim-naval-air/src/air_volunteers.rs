//! Air volunteers (engine rule, docs/air.md#air-volunteers): a country at peace lends whole air wings to
//! a country at war. A lent wing changes hands for as long as it is on loan, so it flies, fights and takes
//! losses as the borrower's own; the ledger below remembers who lent it and hands it back.
use crate::air_wing_names::reconcile_air_wing_names;
use crate::{Bin, NavalAirHost, state_holder};
use aoww_diplomacy::tension::TensionCause;
use aoww_types::CountryId;
use aoww_world::World;
pub use aoww_world::state::air_volunteers::AirVolunteer;
use aoww_world::types::{AirMission, AirWingType};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AirVolunteerError {
    Forbidden(&'static str),
    NotFound(&'static str),
}

/// Share of its planes a country may have on loan at once.
pub const AIR_VOLUNTEER_SHARE: f64 = 0.2;
/// Wings a country may have on loan at once before `air_volunteer_cap` adds to it.
pub const AIR_VOLUNTEER_BASE_WINGS: f32 = 1.0;

/// Planes of `sender`: its own wings and those it has lent out.
fn planes_of_lender(world: &World, sender: CountryId) -> u64 {
    let sender = sender.raw();
    world
        .air
        .wings
        .iter()
        .filter(|w| w.owner == sender || world.air.air_volunteers.iter().any(|r| r.wing == w.id && r.sender == sender))
        .map(|w| w.count as u64)
        .sum()
}

/// The borrower's largest air base it holds (lowest state first), where lent wings land.
fn volunteer_air_base(world: &World, holder: CountryId) -> Option<usize> {
    let holder = holder.raw();
    (0..world.st.states.len())
        .filter(|&s| state_holder(world, s) == holder && world.buildings.state_air_base.get(s).copied().unwrap_or(0) > 0)
        .max_by_key(|&s| (world.buildings.state_air_base.get(s).copied().unwrap_or(0), std::cmp::Reverse(s)))
}

/// A fallback state held by `holder` (preferring its capital) when it has no air base left.
fn fallback_volunteer_state(world: &World, holder: CountryId) -> Option<usize> {
    let holder_raw = holder.raw();
    let cap = world.capital.get(holder.index()).copied().filter(|&p| p != u32::MAX);
    if let Some(p) = cap
        && let Some(s) = (0..world.st.states.len())
            .find(|&s| state_holder(world, s) == holder_raw && world.st.states.get(s).is_some_and(|st| st.provinces.contains(&p.raw())))
    {
        return Some(s);
    }
    (0..world.st.states.len()).find(|&s| state_holder(world, s) == holder_raw)
}

/// Hands a wing to `to` and bases it at `base`: the named service records go with it and the
/// country plane totals follow (the same handover as a carrier changing hands).
fn hand_air_wing(world: &mut World, host: &dyn NavalAirHost, wing: u32, to: CountryId, base: Option<usize>) {
    let Some(w) = world.air.wings.iter_mut().find(|w| w.id == wing) else { return };
    let from = w.owner;
    if from == to.raw() {
        return;
    }
    w.owner = to.raw();
    w.mission = AirMission::None;
    w.target_zone = None;
    w.days_in_zone = 0;
    if let Some(base) = base {
        w.base_state = aoww_types::cast::to_u16(base);
    }
    let (count, kind) = (w.count, w.wing_type);
    crate::carrier_aircraft::land_carrier_air_wing(world, wing);
    let mut moved = crate::aircraft_service::transfers::move_service_wings_to(world, &[wing], to.raw());
    if moved.iter().all(|&n| n == 0) {
        let index = match kind {
            AirWingType::Fighter => 0,
            AirWingType::CAS => 1,
            AirWingType::StrategicBomber => 2,
            AirWingType::Scout => 3,
            AirWingType::Transport => 4,
        };
        if let Some(slot) = moved.get_mut(index) {
            *slot = count as i64;
        }
    }
    for (totals, &n) in world.pools.air_columns_mut().into_iter().zip(moved.iter()) {
        let n = aoww_types::cast::to_i32(n.min(i32::MAX as i64));
        if let Some(slot) = totals.get_mut(from as usize) {
            *slot = slot.saturating_sub(n).max(0);
        }
        if let Some(slot) = totals.get_mut(to.index()) {
            *slot = slot.saturating_add(n);
        }
    }
    crate::air_hour_runtime::reconcile_air_hour_identities(world);
    crate::air_operations::refresh_air_wing_efficiency(world, host, wing);
}

/// The wings `sender` has on loan.
pub fn air_volunteer_rows(w: &World, sender: CountryId) -> Vec<AirVolunteer> {
    w.air.air_volunteers.iter().copied().filter(|r| r.sender == sender).collect()
}

/// Whether `sender` may lend `wing` to `receiver`: the same conditions as land volunteers (two living
/// countries, the sender at peace and the receiver at war, ideology and world tension), a wing of the
/// sender's own that is not on a carrier and not already lent, room under the limits, and an air base
/// of the receiver to land on. Returns that base.
pub fn can_send_air_volunteers(w: &World, sender: CountryId, receiver: CountryId, wing: u32) -> Result<usize, AirVolunteerError> {
    if sender == receiver || w.alive.get(sender.index()) != Some(&true) || w.alive.get(receiver.index()) != Some(&true) {
        return Err(AirVolunteerError::Forbidden("volunteers require two living countries"));
    }
    if w.wars.any(sender.raw()) || !w.wars.any(receiver.raw()) {
        return Err(AirVolunteerError::Forbidden("sender must be at peace and recipient must be at war"));
    }
    let rules = &w.st.volunteer_rules;
    let ideology = w.politics.ideology.get(sender.index()).map_or(0, |&id| id as usize);
    let allowed = aoww_world::country_rule(w, sender.raw(), "can_send_volunteers")
        .unwrap_or_else(|| rules.ideology_allow.get(ideology).copied().unwrap_or(false));
    if !allowed || w.statecraft.world_tension.tension as f64 / 1000.0 < rules.ideology_tension.get(ideology).copied().unwrap_or(f64::MAX) {
        return Err(AirVolunteerError::Forbidden("volunteers are blocked by ideology, tension or country rules"));
    }
    let wing_row = w
        .air
        .wings
        .iter()
        .find(|wing_row| wing_row.id == wing && wing_row.owner == sender)
        .ok_or(AirVolunteerError::NotFound("unknown or foreign air wing"))?;
    if wing_row.count == 0 || crate::carrier_aircraft::is_carrier_air_wing(w, wing) || w.air.air_volunteers.iter().any(|r| r.wing == wing) {
        return Err(AirVolunteerError::Forbidden("air wing is unavailable for volunteer service"));
    }
    let (max_wings, max_planes) = air_volunteer_limits(w, sender);
    let lent = w.air.air_volunteers.iter().filter(|r| r.sender == sender);
    let (wings, planes) =
        lent.fold((0usize, 0u64), |(n, p), r| (n + 1, p + w.air.wings.iter().find(|w| w.id == r.wing).map_or(0, |w| w.count as u64)));
    if wings >= max_wings || planes + wing_row.count as u64 > max_planes {
        return Err(AirVolunteerError::Forbidden("air volunteer limit exceeded"));
    }
    volunteer_air_base(w, receiver).ok_or(AirVolunteerError::Forbidden("recipient has no air base"))
}

/// The wing `sender` would lend to `receiver` from the interface: the largest of its wings that
/// qualifies now (lowest id on a tie), with its plane count.
pub fn air_volunteer_candidate(w: &World, sender: CountryId, receiver: CountryId) -> Option<(u32, u32)> {
    w.air
        .wings
        .iter()
        .filter(|wing_row| wing_row.owner == sender && can_send_air_volunteers(w, sender, receiver, wing_row.id).is_ok())
        .max_by_key(|wing_row| (wing_row.count, std::cmp::Reverse(wing_row.id)))
        .map(|wing_row| (wing_row.id, wing_row.count))
}

pub fn air_volunteer_limits(w: &World, sender: CountryId) -> (usize, u64) {
    let cap = w.countries.country_mods.get(sender.index()).map_or(0.0, |m| m.air_volunteer_cap);
    let wings = aoww_types::cast::f32_to_usize((AIR_VOLUNTEER_BASE_WINGS + cap).floor().max(0.0));
    let planes = aoww_types::cast::f64_to_u64((planes_of_lender(w, sender) as f64 * AIR_VOLUNTEER_SHARE).floor());
    (wings, planes)
}

/// Whether `wing` is currently lent as air volunteers.
pub fn is_air_volunteer_wing(w: &World, wing: u32) -> bool {
    w.air.air_volunteers.iter().any(|r| r.wing == wing)
}

pub fn send_air_volunteers(
    w: &mut World,
    host: &dyn NavalAirHost,
    sender: CountryId,
    receiver: CountryId,
    wing: u32,
) -> Result<(), AirVolunteerError> {
    let base = can_send_air_volunteers(w, sender, receiver, wing)?;
    hand_air_wing(w, host, wing, receiver, Some(base));
    w.air.air_volunteers.push(AirVolunteer { wing, sender: sender.raw(), receiver: receiver.raw() });
    w.air.air_volunteers.sort();
    let tension = aoww_types::cast::f64_to_i32((w.st.volunteer_rules.tension * 10.0).round());
    host.add_tension(w, tension, TensionCause::Script, sender, receiver.raw());
    w.countries.add_tension_generated(sender.index(), tension);
    Ok(())
}

/// Hands a lent wing back to its lender, at the lender's largest air base (or any held state;
/// if the lender holds no state, the wing is disbanded back into the lender's reserves).
pub fn recall_air_volunteers(world: &mut World, host: &dyn NavalAirHost, sender: CountryId, wing: u32) -> Result<(), AirVolunteerError> {
    let index = world
        .air
        .air_volunteers
        .iter()
        .position(|r| r.wing == wing && r.sender == sender)
        .ok_or(AirVolunteerError::NotFound("no such air volunteers"))?;
    let row = world.air.air_volunteers.remove(index);
    if world.alive.get(row.sender as usize) == Some(&true) && world.air.wings.iter().any(|w| w.id == wing && w.owner == row.receiver) {
        if let Some(base) =
            volunteer_air_base(world, CountryId(row.sender)).or_else(|| fallback_volunteer_state(world, CountryId(row.sender)))
        {
            hand_air_wing(world, host, wing, CountryId(row.sender), Some(base));
        } else if let Some(pos) = world.air.wings.iter().position(|w| w.id == wing) {
            hand_air_wing(world, host, wing, CountryId(row.sender), None);
            world.air.wings.remove(pos);
            reconcile_air_wing_names(world);
            world.air.wing_flights.retain(|r| r.wing != wing);
            world.air.wing_experience.retain(|r| r.wing != wing);
            world.naval.carrier_air_wings.retain(|r| r.wing != wing);
        }
    }
    Ok(())
}

/// Daily: a wing comes home when its lender goes to war, its borrower makes peace or either is gone;
/// a wing that was destroyed leaves the ledger.
pub fn tick_air_volunteers(world: &mut World, host: &dyn NavalAirHost) {
    world.air.air_volunteers.retain(|r| {
        world.air.wings.iter().any(|w| w.id == r.wing && w.owner == r.receiver) && world.alive.get(r.sender as usize) == Some(&true)
    });
    let due: Vec<(u16, u32)> = world
        .air
        .air_volunteers
        .iter()
        .filter(|r| world.wars.any(r.sender) || !world.wars.any(r.receiver) || world.alive.get(r.receiver as usize) != Some(&true))
        .map(|r| (r.sender, r.wing))
        .collect();
    for (sender, wing) in due {
        let _ = recall_air_volunteers(world, host, CountryId(sender), wing);
    }
}

pub fn state_air_volunteers(world: &mut World, b: &mut Bin) {
    b.vec(&mut world.air.air_volunteers);
    if world.air.air_volunteers.windows(2).any(|w| matches!(w, [a, b] if a.wing >= b.wing))
        || world
            .air
            .air_volunteers
            .iter()
            .any(|r| r.sender == r.receiver || r.sender as usize >= world.st.n_countries || r.receiver as usize >= world.st.n_countries)
    {
        b.fail("invalid air volunteer state");
    }
}
