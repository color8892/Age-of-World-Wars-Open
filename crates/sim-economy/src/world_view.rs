//! Borrowed views of the World for the economy rules (World split plan, step 5).
//!
//! An economy rule takes the economy's own state as an [`EconomyMut`] and the Core state it
//! reads as an [`EconomyRead`], so the compiler holds it to those fields. A rule that also
//! touches another domain's state takes that state as its own parameter, so the adapter that
//! lends it is the one place the architecture check counts. Naming follows
//! `crates/sim-personnel/src/world_view.rs`: `<rule>_in(&mut EconomyMut, &EconomyRead, ..)`, and
//! `<rule>(w: &mut World, ..)` stays as a short adapter for callers that still hold the World.
//!
//! The fields are not moved: `World`, its saves and the order of every write stay as they were.
use aoww_country::politics::Ideology;
use aoww_country::pools::PoolState;
use aoww_data::modifiers::CountryMods;
use aoww_economy::equipment_designs::AircraftDesignProfile;
use aoww_economy::naval_designs::NavalDesign;
use aoww_types::{CountryId, ProvinceId};
use aoww_world::state::airborne_flight::AirborneFlight;
use aoww_world::state::division_template::DivisionTemplate;
use aoww_world::state::volunteers::VolunteerDeployment;
use aoww_world::types::{Division, Training};
use aoww_world::{BuildingState, Commerce, EquipmentState, LogisticsState, ProductionState, ResourceState, Static, Wars, World};

/// The economy's own state: every `World` field the architecture check gives to sim-economy.
pub struct EconomyMut<'a> {
    pub logistics: &'a mut LogisticsState,
    /// Supply delivered to each province this hour.
    pub supply: &'a mut Vec<i32>,
    pub resources: &'a mut ResourceState,
    pub buildings: &'a mut BuildingState,
    pub production: &'a mut ProductionState,
    pub commerce: &'a mut Commerce,
    pub equipment: &'a mut EquipmentState,
    pub pools: &'a mut PoolState,
}

/// The Core state economy rules read.
#[derive(Clone, Copy)]
pub struct EconomyRead<'a> {
    pub st: &'a Static,
    pub day: u32,
    pub controller: &'a [CountryId],
    pub state_owner: &'a [CountryId],
    pub alive: &'a [bool],
    pub capital: &'a [ProvinceId],
    /// `countries.country_mods`: the modifiers personnel rebuilds; economy rules only read them.
    pub country_mods: &'a [CountryMods],
    /// `training_state.templates`: personnel's division templates, which equipment policies follow.
    pub templates: &'a [Vec<DivisionTemplate>],
    /// `divisions`: land's divisions, whose issued equipment the economy keeps.
    pub divisions: &'a [Division],
    /// `army_command.volunteer_deployments`: divisions travelling off-map, which keep their equipment.
    pub volunteer_deployments: &'a [VolunteerDeployment],
    /// `training_state.training`: personnel's training queues, which hold issued equipment.
    pub training: &'a [Vec<Training>],
    /// `occupation.garrison_equipment`: equipment reserved for occupation duty.
    pub garrison_equipment: &'a [[i64; aoww_logistics::lots::KINDS]],
    /// `air.air_service.aircraft_service`: the air force's aircraft stock and wings.
    pub aircraft_service: &'a aoww_air_service::AircraftServiceLedger,
    /// `air.air_service.aircraft_design_profiles`: the air force's design profiles, which licences copy.
    pub aircraft_design_profiles: &'a [AircraftDesignProfile],
    /// `air.airborne_runtime.flights`: paratroopers in the air, whose equipment is not refitted.
    pub airborne_flights: &'a [AirborneFlight],
    /// `naval.designs`: the navy's ship designs, which licences copy.
    pub naval_designs: &'a [Vec<NavalDesign>],
    /// `politics.ideology`: each country's ideology, for the licensing game rule.
    pub ideology: &'a [Ideology],
    /// `diplomacy.factions.leader`: each country's faction leader, for the licensing game rule.
    pub faction_leader: &'a [Option<u16>],
    /// `wars`: who is at war, since enemies cannot license.
    pub wars: &'a Wars,
    /// `session.game_rules`: the game-rule options chosen for this game.
    pub game_rules: &'a [(String, String)],
    /// `event_queue.script_military_hour`: the hour a script effect runs at, if one is running.
    pub script_military_hour: Option<u64>,
}

impl<'a> EconomyRead<'a> {
    /// Physical owners of issued equipment: the divisions on the map and those travelling with volunteers.
    pub fn equipment_live_divisions(self) -> impl Iterator<Item = &'a Division> + 'a {
        self.divisions.iter().chain(self.volunteer_deployments.iter().flat_map(|r| r.cargo.iter()))
    }

    /// [`aoww_world::military_hour`]: the script's hour while a script effect runs, else the start of the day.
    pub fn military_hour(self) -> u64 {
        aoww_world::military_hour_of(self.script_military_hour, self.day)
    }

    /// [`aoww_world::shared_reads::game_rule`]: the chosen option of a game rule, or the rule's default.
    pub fn game_rule(self, rule: &str) -> Option<&'a str> {
        aoww_world::shared_reads::game_rule_of(self.game_rules, self.st, rule)
    }

    /// [`aoww_world::same_faction`]: whether two countries share a faction.
    pub fn same_faction(self, a: u16, b: u16) -> bool {
        aoww_world::same_faction_of(self.faction_leader, a, b)
    }
}

/// Lend the economy's state and the Core state it reads, without overlap.
pub fn split(w: &mut World) -> (EconomyMut<'_>, EconomyRead<'_>) {
    (
        EconomyMut {
            logistics: &mut w.logistics,
            supply: &mut w.supply,
            resources: &mut w.resources,
            buildings: &mut w.buildings,
            production: &mut w.production,
            commerce: &mut w.commerce,
            equipment: &mut w.equipment,
            pools: &mut w.pools,
        },
        EconomyRead {
            st: &w.st,
            day: w.day,
            controller: &w.controller,
            state_owner: &w.state_owner,
            alive: &w.alive,
            capital: &w.capital,
            country_mods: &w.countries.country_mods,
            templates: &w.training_state.templates,
            divisions: &w.divisions,
            volunteer_deployments: &w.army_command.volunteer_deployments,
            training: &w.training_state.training,
            garrison_equipment: &w.occupation.garrison_equipment,
            aircraft_service: &w.air.air_service.aircraft_service,
            aircraft_design_profiles: &w.air.air_service.aircraft_design_profiles,
            airborne_flights: &w.air.airborne_runtime.flights,
            naval_designs: &w.naval.designs,
            ideology: &w.politics.ideology,
            faction_leader: &w.diplomacy.factions.leader,
            wars: &w.wars,
            game_rules: &w.session.game_rules,
            script_military_hour: w.event_queue.script_military_hour,
        },
    )
}

/// The Core state economy rules read, for a caller that holds the World only to read it.
pub fn read(w: &World) -> EconomyRead<'_> {
    EconomyRead {
        st: &w.st,
        day: w.day,
        controller: &w.controller,
        state_owner: &w.state_owner,
        alive: &w.alive,
        capital: &w.capital,
        country_mods: &w.countries.country_mods,
        templates: &w.training_state.templates,
        divisions: &w.divisions,
        volunteer_deployments: &w.army_command.volunteer_deployments,
        training: &w.training_state.training,
        garrison_equipment: &w.occupation.garrison_equipment,
        aircraft_service: &w.air.air_service.aircraft_service,
        aircraft_design_profiles: &w.air.air_service.aircraft_design_profiles,
        airborne_flights: &w.air.airborne_runtime.flights,
        naval_designs: &w.naval.designs,
        ideology: &w.politics.ideology,
        faction_leader: &w.diplomacy.factions.leader,
        wars: &w.wars,
        game_rules: &w.session.game_rules,
        script_military_hour: w.event_queue.script_military_hour,
    }
}
