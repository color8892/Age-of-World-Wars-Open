//! Borrowed views of the World for the naval and air rules (World split plan, step 6).
//!
//! A naval rule takes the state it changes as a `Naval*Mut` and the state it reads as a
//! [`NavalRead`], and an air rule the same with `Air*Mut` and [`AirRead`], so the compiler holds it
//! to those fields. The `split_*` functions here are the only places in those rules that borrow
//! another domain's `World` fields mutably,
//! and the architecture check counts each such borrow.
//!
//! The naming follows the other domains (see `aoww_sim_personnel::world_view`):
//! - `<Domain>Mut` and `<Domain>Read` hold the borrowed fields; `split` makes both at once.
//! - A rule that only needs the views is `<rule>_in(&mut <Domain>Mut, &<Domain>Read, ..)`.
//! - `<rule>(w: &mut World, ..)` stays as a short adapter for callers that hold the whole World.
//!
//! The fields are not moved: `World`, its saves and the order of every write stay as they were.
use aoww_logistics::fuel::{AirportFuelBuffer, UnitFuelBuffer};
use aoww_world::state::air_transport::AirSupplyDrop;
use aoww_world::state::nuclear_strikes::NuclearBuildingDamage;
use aoww_world::state::repair_ship_fuel::NavalShipFuelBuffer;
use aoww_world::types::Division;
use aoww_world::{BuildingState, FactionState, NavalState, PeopleState, Static, World};

/// The oil that ships carry, in the economy's logistics ledgers.
pub struct NavalFuelMut<'a> {
    /// `logistics.repair_ship_fuel`: the oil each ship outside a fleet carries.
    pub repair_ship_fuel: &'a mut Vec<NavalShipFuelBuffer>,
    /// `logistics.unit_fuel_buffers`: the oil each fleet (branch 1) and division carries.
    pub unit_fuel_buffers: &'a mut Vec<UnitFuelBuffer>,
}

/// What the naval fuel rules read.
#[derive(Clone, Copy)]
pub struct NavalRead<'a> {
    pub st: &'a Static,
    /// `naval`: ships, fleets and the fleet registry (naval-air's own).
    pub naval: &'a NavalState,
    pub alive: &'a [bool],
}

/// Borrow the naval fuel views out of the World. The two never overlap.
pub fn split_fuel(w: &mut World) -> (NavalFuelMut<'_>, NavalRead<'_>) {
    (
        NavalFuelMut { repair_ship_fuel: &mut w.logistics.repair_ship_fuel, unit_fuel_buffers: &mut w.logistics.unit_fuel_buffers },
        NavalRead { st: &w.st, naval: &w.naval, alive: &w.alive },
    )
}

/// The divisions that a landing puts aboard, sinks, lands or turns back, and that an airborne flight
/// lifts, sets down or thins out by its cargo losses.
pub struct LandingMut<'a> {
    /// `divisions`: every division (land's).
    pub divisions: &'a mut Vec<Division>,
}

/// Borrow the divisions for a sea or air landing. The landing rules read everything else they need
/// before they write, so the view holds nothing to read.
pub fn split_landing(w: &mut World) -> LandingMut<'_> {
    LandingMut { divisions: &mut w.divisions }
}

/// What the navy leader rules change: the navy's own leader books and the characters, political power
/// and faction theatres that an admiral's recruitment or loss of office edits.
pub struct NavyLeaderMut<'a> {
    /// `naval`: generated admirals, granted and removed offices, their timers and progress (naval-air's own).
    pub naval: &'a mut NavalState,
    /// `people`: the characters, recruited rosters, trait changes and timed traits (politics).
    pub people: &'a mut PeopleState,
    /// `politics.political_power`: each country's political power in hundredths (politics).
    pub political_power: &'a mut Vec<i32>,
    /// `diplomacy.factions`: the faction theatres and their commanders (politics).
    pub factions: &'a mut FactionState,
}

/// What the navy leader rules read while they write.
#[derive(Clone, Copy)]
pub struct NavyLeaderRead<'a> {
    pub st: &'a Static,
}

/// Borrow the navy leader views out of the World. The two never overlap.
pub fn split_leaders(w: &mut World) -> (NavyLeaderMut<'_>, NavyLeaderRead<'_>) {
    (
        NavyLeaderMut {
            naval: &mut w.naval,
            people: &mut w.people,
            political_power: &mut w.politics.political_power,
            factions: &mut w.diplomacy.factions,
        },
        NavyLeaderRead { st: &w.st },
    )
}

/// The oil stored at airports for land-based wings, in the economy's logistics ledger.
pub struct AirportFuelMut<'a> {
    /// `logistics.airport_fuel_buffers`: one row per owner and airport province, sorted by both.
    pub airport_fuel_buffers: &'a mut Vec<AirportFuelBuffer>,
}

/// What the air rules read while they hold an air view.
#[derive(Clone, Copy)]
pub struct AirRead<'a> {
    pub st: &'a Static,
    pub day: u32,
}

/// Borrow the airport fuel view out of the World.
pub fn split_airport_fuel(w: &mut World) -> (AirportFuelMut<'_>, AirRead<'_>) {
    (AirportFuelMut { airport_fuel_buffers: &mut w.logistics.airport_fuel_buffers }, AirRead { st: &w.st, day: w.day })
}

/// The ground supply that air supply drops add to, and the drops themselves.
pub struct AirSupplyMut<'a> {
    /// `supply`: the supply each province can give, in hundredths, rebuilt daily (economy's).
    pub supply: &'a mut Vec<i32>,
    /// `air.supply_drops`: the drops delivered and still active (naval-air's own).
    pub supply_drops: &'a mut Vec<AirSupplyDrop>,
}

/// Borrow the air supply view out of the World. The air supply rules read the capacities, caps and
/// targets they need before they write, so the view holds nothing to read.
pub fn split_air_supply(w: &mut World) -> AirSupplyMut<'_> {
    AirSupplyMut { supply: &mut w.supply, supply_drops: &mut w.air.supply_drops }
}

/// The building levels that bombing, missiles and nuclear strikes take out or that repairs put back,
/// and the record of the nuclear damage still to repair.
pub struct StrikeDamageMut<'a> {
    /// `buildings`: every building level and the damage carried on it (economy's).
    pub buildings: &'a mut BuildingState,
    /// `strategic.nuclear_building_damage`: the levels nuclear strikes took out, by state, province and
    /// kind (naval-air's own).
    pub nuclear_building_damage: &'a mut Vec<NuclearBuildingDamage>,
}

/// Borrow the strike damage view out of the World. The strike rules read the levels, holders and
/// targets they need before they write, and call the host only after the view is dropped, so the view
/// holds nothing to read.
pub fn split_strike_damage(w: &mut World) -> StrikeDamageMut<'_> {
    StrikeDamageMut { buildings: &mut w.buildings, nuclear_building_damage: &mut w.strategic.nuclear_building_damage }
}
