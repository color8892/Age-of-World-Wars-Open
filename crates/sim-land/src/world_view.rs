//! Borrowed views of the World for the hourly land batch (World split plan, step 4).
//!
//! The hourly batch takes what it changes as a [`LandMut`] and what it reads as a
//! [`LandRead`]. [`split_hourly`] lends both at once and is the only place in this module
//! that borrows another domain's `World` fields mutably: the controller buffer (Core) and
//! the land forts and their damage (economy). The architecture check counts each borrow.
//!
//! The unit fuel rules take the fuel ledgers they change as a [`LandFuelMut`] through
//! [`split_fuel`], which borrows the economy's logistics ledgers and naval-air's fuel activity
//! and fractional fuel carry.
//!
//! The naming follows `aoww_sim_personnel::world_view`: `<Domain>Mut`, `<Domain>Read` and a
//! `split` function. The fields are not moved: `World`, its saves and the order of every
//! write stay as they were.
use crate::land_tactics::TacticWorldView;
use aoww_country::doctrines::DoctrineState;
use aoww_country::research::ResearchState;
use aoww_data::modifiers::CountryMods;
use aoww_logistics::fuel::{NavalFuelActivity, UnitFuelBuffer};
use aoww_tactics::land_tactics_runtime::BattleTacticState;
use aoww_types::{CountryId, WeatherCondition};
use aoww_world::state::division_template::{DivisionTemplate, TemplateCombat};
use aoww_world::state::land_tactics::PreferredTactic;
use aoww_world::state::repair_ship_fuel::NavalShipFuelBuffer;
use aoww_world::types::{AirWing, Division};
use aoww_world::wars::Wars;
use aoww_world::{ArmyCommandState, PeopleState, Static, World};

/// What the hourly land batch changes.
pub struct LandMut<'a> {
    pub divisions: &'a mut Vec<Division>,
    /// `controller`: one of the two controller buffers the batch alternates between (Core).
    pub controller: &'a mut Vec<CountryId>,
    /// `combat.controller_alt`: the other controller buffer.
    pub controller_alt: &'a mut Vec<CountryId>,
    /// `combat.tactics.land_tactics`: each battle's tactic state.
    pub tactic_states: &'a mut Vec<Option<BattleTacticState>>,
    /// `buildings.land_forts`: land fort levels, lowered by sieges (economy).
    pub land_forts: &'a mut Vec<u8>,
    /// `buildings.land_fort_damage`: siege damage carried between hours (economy).
    pub land_fort_damage: &'a mut Vec<u8>,
    pub div_start: &'a mut Vec<u32>,
    pub div_list: &'a mut Vec<u32>,
    pub div_fill: &'a mut Vec<u32>,
    pub dmg_org: &'a mut Vec<i32>,
    pub dmg_str: &'a mut Vec<i32>,
    pub dmg_carry: &'a mut Vec<(i32, i32)>,
    pub prov_divs: &'a mut Vec<u32>,
    pub prov_str: &'a mut Vec<i32>,
    pub prov_def: &'a mut Vec<i32>,
    pub pressure: &'a mut Vec<i32>,
    pub incoming: &'a mut Vec<i32>,
    pub in_front: &'a mut Vec<bool>,
    pub front: &'a mut Vec<u32>,
    /// `combat.advance`: the two advance-order buffers.
    pub advance: &'a mut [Vec<u32>; 2],
}

/// What the hourly land batch reads.
#[derive(Clone, Copy)]
pub struct LandRead<'a> {
    pub st: &'a Static,
    pub day: u32,
    /// `event_queue.script_military_hour`.
    pub script_military_hour: Option<u64>,
    /// `countries.vp_extra`.
    pub vp_extra: &'a [(u32, i32)],
    /// `countries.country_mods`.
    pub country_mods: &'a [CountryMods],
    /// `combat.tactics.enabled_tactics`.
    pub enabled_tactics: &'a [std::collections::BTreeSet<String>],
    /// `research.doctrines`.
    pub doctrines: &'a DoctrineState,
    pub research: &'a ResearchState,
    /// `training_state.templates`.
    pub templates: &'a [Vec<DivisionTemplate>],
    pub army_command: &'a ArmyCommandState,
    pub people: &'a PeopleState,
    /// `buildings.infra_eff`.
    pub infra: &'a [i32],
    /// `state_grid.state_cores` and `state_grid.state_claims`.
    pub state_cores: &'a [Vec<u16>],
    pub state_claims: &'a [Vec<u16>],
    pub supply: &'a [i32],
    /// `logistics.supply_ratio` and `logistics.rail_connected`.
    pub supply_ratio: &'a [u16],
    pub rail: &'a [u8],
    /// `combat.field` and `combat.order_fields`.
    pub field: &'a [u16],
    pub orders: &'a [Vec<u16>],
    pub wars: &'a Wars,
    /// `pools.cas`: each country's CAS aircraft.
    pub cas: &'a [i32],
    /// `state_grid.weather`.
    pub weather: &'a [WeatherCondition],
    /// `buildings.coastal_forts`.
    pub coastal_forts: &'a [u8],
    /// `combat.prov_entrench`.
    pub prov_entrench: &'a [u8],
    /// `countries.template_combat`.
    pub template_combat: &'a [Vec<Option<TemplateCombat>>],
    /// `war.zones.air_superiority`.
    pub zone_air_superiority: &'a [Option<(u16, u16)>],
    /// `air.wings`: assessed before the batch and only changed after it.
    pub air_wings: &'a [AirWing],
}

impl<'a> LandRead<'a> {
    /// The parts of the World that land tactics read.
    pub fn tactic_world_view(&self) -> TacticWorldView<'a> {
        TacticWorldView {
            st: self.st,
            day: self.day,
            script_military_hour: self.script_military_hour,
            vp_extra: self.vp_extra,
            country_mods: self.country_mods,
            enabled_tactics: self.enabled_tactics,
            doctrines: self.doctrines,
            research: self.research,
            templates: self.templates,
            army_command: self.army_command,
            people: self.people,
            character_data: &self.people.character_data,
            timed_unit_leader_traits: &self.people.timed_unit_leader_traits,
        }
    }

    /// `army_command.preferred_tactics`.
    pub fn preferred_tactics(&self) -> &'a [PreferredTactic] {
        &self.army_command.preferred_tactics
    }
}

/// Borrow the hourly land views out of the World. The two never overlap.
pub fn split_hourly(w: &mut World) -> (LandMut<'_>, LandRead<'_>) {
    (
        LandMut {
            divisions: &mut w.divisions,
            controller: &mut w.controller,
            controller_alt: &mut w.combat.controller_alt,
            tactic_states: &mut w.combat.tactics.land_tactics,
            land_forts: &mut w.buildings.land_forts,
            land_fort_damage: &mut w.buildings.land_fort_damage,
            div_start: &mut w.combat.div_start,
            div_list: &mut w.combat.div_list,
            div_fill: &mut w.combat.div_fill,
            dmg_org: &mut w.combat.dmg_org,
            dmg_str: &mut w.combat.dmg_str,
            dmg_carry: &mut w.combat.dmg_carry,
            prov_divs: &mut w.combat.prov_divs,
            prov_str: &mut w.combat.prov_str,
            prov_def: &mut w.combat.prov_def,
            pressure: &mut w.combat.pressure,
            incoming: &mut w.combat.incoming,
            in_front: &mut w.combat.in_front,
            front: &mut w.combat.front,
            advance: &mut w.combat.advance,
        },
        LandRead {
            st: &w.st,
            day: w.day,
            script_military_hour: w.event_queue.script_military_hour,
            vp_extra: &w.countries.vp_extra,
            country_mods: &w.countries.country_mods,
            enabled_tactics: &w.combat.tactics.enabled_tactics,
            doctrines: &w.research.doctrines,
            research: &w.research,
            templates: &w.training_state.templates,
            army_command: &w.army_command,
            people: &w.people,
            infra: &w.buildings.infra_eff,
            state_cores: &w.state_grid.state_cores,
            state_claims: &w.state_grid.state_claims,
            supply: &w.supply,
            supply_ratio: &w.logistics.supply_ratio,
            rail: &w.logistics.rail_connected,
            field: &w.combat.field,
            orders: &w.combat.order_fields,
            wars: &w.wars,
            cas: &w.pools.cas,
            weather: &w.state_grid.weather,
            coastal_forts: &w.buildings.coastal_forts,
            prov_entrench: &w.combat.prov_entrench,
            template_combat: &w.countries.template_combat,
            zone_air_superiority: &w.war.zones.air_superiority,
            air_wings: &w.air.wings,
        },
    )
}

/// The fuel that divisions, fleets and ships outside a fleet carry, and the records of what they
/// burned this hour.
pub struct LandFuelMut<'a> {
    /// `logistics.unit_fuel_buffers`: the oil each division (branch 0) and fleet (branch 1) carries,
    /// sorted by branch, owner and id (economy's).
    pub unit_fuel_buffers: &'a mut Vec<UnitFuelBuffer>,
    /// `logistics.unit_fuel_last_hour`: the last hour the unit fuel was settled (economy's).
    pub unit_fuel_last_hour: &'a mut Option<u64>,
    /// `logistics.repair_ship_fuel`: the oil each ship outside a fleet carries (economy's).
    pub repair_ship_fuel: &'a mut Vec<NavalShipFuelBuffer>,
    /// `naval.fuel_activity`: what each ship and fleet was charged this hour (naval-air's).
    pub fuel_activity: &'a mut Vec<NavalFuelActivity>,
    /// `air.fuel_carry`: each country's fractional fuel, in millionths (naval-air's).
    pub fuel_carry: &'a mut Vec<u32>,
}

/// What the unit fuel rules read while they hold a [`LandFuelMut`].
#[derive(Clone, Copy)]
pub struct LandFuelRead<'a> {
    pub st: &'a Static,
}

/// Borrow the unit fuel views out of the World. The two never overlap. The fuel rules call the
/// host and read the rest of the World before or after they hold the view, in the same order as
/// before, so every write lands where it did.
pub fn split_fuel(w: &mut World) -> (LandFuelMut<'_>, LandFuelRead<'_>) {
    (
        LandFuelMut {
            unit_fuel_buffers: &mut w.logistics.unit_fuel_buffers,
            unit_fuel_last_hour: &mut w.logistics.unit_fuel_last_hour,
            repair_ship_fuel: &mut w.logistics.repair_ship_fuel,
            fuel_activity: &mut w.naval.fuel_activity,
            fuel_carry: &mut w.air.fuel_carry,
        },
        LandFuelRead { st: &w.st },
    )
}
