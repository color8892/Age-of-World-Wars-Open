pub mod naval_ships {

    use crate::naval_ship_combat::CombatShip;
    use crate::naval_ship_runtime::ShipInstance;

    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
    #[cfg(feature = "test-support")]
    use crate::sim::repair_ship_fuel::NavalFuelRatioMemo;

    use crate::sim::{Bin, CommandError, CountryId, GameData, World};

    pub use aoww_sim_naval_air::naval_ships::naval_training_experience_cap;
    #[cfg(feature = "test-support")]
    use std::collections::BTreeSet;

    pub(in crate::sim) fn naval_country_modifiers_with_index<'a>(
        w: &'a World,
        index: &mut NavalLiveStatsIndex<'a>,
        instance: &ShipInstance,
        ship: &mut CombatShip,
        ratio: impl FnOnce(u64) -> Option<u16>,
    ) {
        aoww_sim_naval_air::naval_ships::naval_country_modifiers_with_index(w, &CORE_NAVAL_AIR_HOST, index, instance, ship, ratio);
    }

    pub(in crate::sim) fn tick_naval_accidents(w: &mut World) {
        aoww_sim_naval_air::naval_ships::tick_naval_accidents(w, &CORE_NAVAL_AIR_HOST);
    }

    pub(in crate::sim) fn initialize_naval_ships(w: &mut World, data: &GameData, copies: u32) {
        aoww_sim_naval_air::naval_ships::initialize_naval_ships(w, &CORE_NAVAL_AIR_HOST, &data.naval_oobs, copies);
    }

    pub use aoww_sim_naval_air::naval_ships::{
        NAVAL_ACCIDENT_DAMAGE, NavalCountryStatsInputs, NavalLiveStatsIndex, apply_naval_country_stats, apply_naval_fuel_stats,
        apply_naval_weather, named_counts, named_naval_zones, naval_ship_experience_level, naval_ship_experience_modifier_for_ship,
        naval_weather_modifiers, naval_zone_is_night, sink_named_fleet_ships, state_naval_engagements,
    };

    pub fn naval_supply_ratio(w: &World, owner: CountryId) -> f64 {
        aoww_sim_naval_air::naval_ships::naval_supply_ratio(w, &CORE_NAVAL_AIR_HOST, owner)
    }

    #[cfg(feature = "test-support")]
    pub(in crate::sim) fn process_named_naval_hours(w: &mut World, first_hour: u32, hours: u32) -> BTreeSet<u16> {
        let mut fuel_ratios = NavalFuelRatioMemo::new();
        let mut get_fuel = |world: &World, id: u64| fuel_ratios.ship(world, id);
        aoww_sim_naval_air::naval_ships::process_named_naval_hours(w, &CORE_NAVAL_AIR_HOST, first_hour, hours, Some(&mut get_fuel))
    }

    #[cfg(feature = "test-support")]
    pub(in crate::sim) fn named_naval_combat_hour(w: &mut World, hour: u32) -> BTreeSet<u16> {
        let mut fuel_ratios = NavalFuelRatioMemo::new();
        let mut get_fuel = |world: &World, id: u64| fuel_ratios.ship(world, id);
        aoww_sim_naval_air::naval_ships::named_naval_combat_hour(w, &CORE_NAVAL_AIR_HOST, hour, Some(&mut get_fuel))
    }

    pub(crate) fn state_naval_ships(w: &mut World, b: &mut Bin) {
        aoww_sim_naval_air::naval_ships::state_naval_ships(w, &CORE_NAVAL_AIR_HOST, b);
    }

    pub fn transfer_named_ships(w: &mut World, owner: CountryId, ships: &[u64], target: Option<u32>) -> Result<(), CommandError> {
        aoww_sim_naval_air::naval_ships::transfer_named_ships(w, &CORE_NAVAL_AIR_HOST, owner, ships, target).map_err(CommandError::from)
    }

    pub fn create_named_fleet(w: &mut World, owner: CountryId, base: u32, ships: &[u64]) -> Result<u32, CommandError> {
        aoww_sim_naval_air::naval_ships::create_named_fleet(w, &CORE_NAVAL_AIR_HOST, owner, base, ships).map_err(CommandError::from)
    }

    pub(in crate::sim) fn move_named_fleet_to(w: &mut World, engine: u32, to: u16) {
        aoww_sim_naval_air::naval_ships::move_named_fleet_to(w, &CORE_NAVAL_AIR_HOST, engine, to);
    }

    pub(in crate::sim) fn move_named_navy_to(w: &mut World, from: u16, to: u16) {
        aoww_sim_naval_air::naval_ships::move_named_navy_to(w, &CORE_NAVAL_AIR_HOST, from, to);
    }

    pub(in crate::sim) fn split_named_navy_to(w: &mut World, from: u16, to: u16, ratio: f64) -> u32 {
        aoww_sim_naval_air::naval_ships::split_named_navy_to(w, &CORE_NAVAL_AIR_HOST, from, to, ratio)
    }

    pub(crate) fn reconcile_naval_runtime(w: &mut World) {
        aoww_sim_naval_air::naval_ships::reconcile_naval_runtime(w, &CORE_NAVAL_AIR_HOST);
    }

    #[cfg(feature = "test-support")]
    pub(in crate::sim) fn repair_named_ships(w: &mut World) {
        // Compatibility helper for existing direct repair tests; daily gameplay
        // calls naval_work_day once from production with its exact live pool.
        let docks = crate::sim::naval_construction::work_orders::naval_dockyard_counts(w).into_iter().map(|n| n as i32).collect::<Vec<_>>();
        crate::sim::naval_construction::naval_work_day(w, &docks);
    }
}

pub mod naval_invasion {
    use crate::modifiers::CountryMods;
    use crate::sea_route::SeaRoute;
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
    use crate::sim::world_commands::apply_statecraft_reporting;
    use crate::sim::{Bin, Command, CommandError, CountryId, Division, NavalInvasionCommand, World};
    use aoww_types::{NavalInvasionError, RouteView};

    pub use aoww_sim_naval_air::naval_invasion::{
        CONVOY_KM_PER_DAY, Landing, LandingClock, NavalInvasion, Sailing, SeaShipment, convoys_for_template, division_at_sea,
        naval_invasion_capacity, naval_invasion_convoys_for_template, naval_invasion_division_cap, naval_invasion_division_eligibility,
        naval_invasion_plan_cap, naval_invasion_prepare_days, state_naval_invasions,
    };

    pub fn naval_invasion_prepare_days_for(w: &World, owner: CountryId, divisions: &[u32]) -> u16 {
        aoww_sim_naval_air::naval_invasion::naval_invasion_prepare_days_for(w, &CORE_NAVAL_AIR_HOST, owner, divisions)
    }

    pub fn naval_invasion_prepare_days_at_target(w: &World, owner: CountryId, divisions: &[u32], target: u32) -> u16 {
        aoww_sim_naval_air::naval_invasion::naval_invasion_prepare_days_at_target(w, &CORE_NAVAL_AIR_HOST, owner, divisions, target)
    }

    pub fn naval_invasion_plan_days_left(w: &World, plan: &NavalInvasion) -> u16 {
        aoww_sim_naval_air::naval_invasion::naval_invasion_plan_days_left(w, &CORE_NAVAL_AIR_HOST, plan)
    }

    pub fn naval_landing_modifiers(w: &World, division: &Division) -> CountryMods {
        aoww_sim_naval_air::naval_invasion::naval_landing_modifiers(w, &CORE_NAVAL_AIR_HOST, division)
    }

    pub fn free_convoys(w: &World, owner: CountryId) -> i64 {
        aoww_sim_naval_air::naval_invasion::free_convoys(w, &CORE_NAVAL_AIR_HOST, owner)
    }

    pub fn naval_invasion_target_eligibility(w: &World, owner: CountryId, target: u32) -> Result<(), NavalInvasionError> {
        aoww_sim_naval_air::naval_invasion::naval_invasion_target_eligibility(w, &CORE_NAVAL_AIR_HOST, owner, target)
    }

    pub fn validate_naval_invasion_creation(
        w: &World,
        owner: CountryId,
        target: u32,
        divisions: &[u32],
    ) -> Result<Vec<u32>, NavalInvasionError> {
        aoww_sim_naval_air::naval_invasion::validate_naval_invasion_creation(w, &CORE_NAVAL_AIR_HOST, owner, target, divisions)
    }

    pub fn naval_invasion_free_convoys(w: &World, owner: CountryId) -> i64 {
        aoww_sim_naval_air::naval_invasion::naval_invasion_free_convoys(w, &CORE_NAVAL_AIR_HOST, owner)
    }

    pub fn naval_invasion_assess_launch(
        w: &World,
        owner: CountryId,
        target: u32,
        divisions: &[u32],
        days_left: u16,
    ) -> (Option<NavalInvasionError>, Vec<RouteView>, Option<u32>) {
        aoww_sim_naval_air::naval_invasion::naval_invasion_assess_launch(w, &CORE_NAVAL_AIR_HOST, owner, target, divisions, days_left)
    }

    pub(crate) fn create_naval_invasion(w: &mut World, owner: CountryId, target: u32, divisions: &[u32]) -> Result<u32, CommandError> {
        aoww_sim_naval_air::naval_invasion::create_naval_invasion(w, &CORE_NAVAL_AIR_HOST, owner, target, divisions)
            .map_err(CommandError::from)
    }

    pub(crate) fn execute_naval_invasion(w: &mut World, owner: CountryId, plan: u32) -> Result<u32, CommandError> {
        aoww_sim_naval_air::naval_invasion::execute_naval_invasion(w, &CORE_NAVAL_AIR_HOST, owner, plan).map_err(CommandError::from)
    }

    pub(crate) fn naval_plan_target_planning_bonus(w: &World, division: &Division) -> Option<f64> {
        aoww_sim_naval_air::naval_invasion::naval_plan_target_planning_bonus(w, &CORE_NAVAL_AIR_HOST, division)
    }

    #[cfg(feature = "test-support")]
    pub(in crate::sim) fn add_assigned_army_modifiers_scaled(
        w: &World,
        mods: &mut CountryMods,
        division: &Division,
        keys: &[&str],
        factor: f32,
    ) {
        aoww_sim_naval_air::naval_invasion::add_assigned_army_modifiers_scaled(w, &CORE_NAVAL_AIR_HOST, mods, division, keys, factor);
    }

    pub(in crate::sim) fn sailing_route(w: &World, sailing: &Sailing) -> Option<SeaRoute> {
        aoww_sim_naval_air::naval_invasion::sailing_route(w, sailing)
    }

    pub(in crate::sim) fn refresh_sea_shipments(w: &mut World) {
        aoww_sim_naval_air::naval_invasion::refresh_sea_shipments(w, &CORE_NAVAL_AIR_HOST);
    }

    pub(in crate::sim) fn naval_km(w: &World, from: usize, to: usize) -> f32 {
        aoww_sim_naval_air::naval_invasion::naval_km(w, from, to)
    }

    pub(in crate::sim) fn apply_naval_invasion(w: &mut World, cmd: &NavalInvasionCommand) -> Result<(), CommandError> {
        match cmd {
            NavalInvasionCommand::CreateNavalInvasion { .. }
            | NavalInvasionCommand::ExecuteNavalInvasion { .. }
            | NavalInvasionCommand::CancelNavalInvasion { .. } => apply_statecraft_reporting(w, &Command::NavalInvasion(cmd.clone())),
        }
    }

    pub(in crate::sim) fn tick_naval_invasions(w: &mut World) {
        aoww_sim_naval_air::naval_invasion::tick_naval_invasions(w, &CORE_NAVAL_AIR_HOST);
    }

    pub(in crate::sim) fn state_sea_routes(w: &mut World, b: &mut Bin) {
        aoww_sim_naval_air::naval_invasion::state_sea_routes(w, b);
    }
}

pub mod repair_ship_fuel {
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
    use crate::sim::{Bin, World};
    pub use aoww_sim_naval_air::repair_ship_fuel::NavalShipFuelBuffer;

    pub(in crate::sim) struct NavalFuelRatioMemo(pub(in crate::sim) aoww_sim_naval_air::repair_ship_fuel::NavalFuelRatioMemo);

    impl NavalFuelRatioMemo {
        pub(in crate::sim) fn new() -> Self {
            Self(aoww_sim_naval_air::repair_ship_fuel::NavalFuelRatioMemo::new(&CORE_NAVAL_AIR_HOST))
        }

        pub(in crate::sim) fn ship(&mut self, w: &World, ship: u64) -> Option<u16> {
            self.0.ship(w, &CORE_NAVAL_AIR_HOST, ship)
        }
    }

    pub fn naval_ship_fuel_ratio(w: &World, ship: u64) -> Option<u16> {
        aoww_sim_naval_air::repair_ship_fuel::naval_ship_fuel_ratio(w, &CORE_NAVAL_AIR_HOST, ship)
    }

    pub(crate) fn reconcile_repair_ship_fuel(w: &mut World) {
        aoww_sim_naval_air::repair_ship_fuel::reconcile_repair_ship_fuel(w, &CORE_NAVAL_AIR_HOST);
    }

    pub(in crate::sim) fn repair_ship_fuel_requests(w: &mut World, reachable: &[bool]) -> Vec<(usize, u64)> {
        aoww_sim_naval_air::repair_ship_fuel::repair_ship_fuel_requests(w, &CORE_NAVAL_AIR_HOST, reachable)
    }

    pub(in crate::sim) fn repair_ship_fuel_valid(w: &World) -> bool {
        aoww_sim_naval_air::repair_ship_fuel::repair_ship_fuel_valid(w)
    }

    pub(in crate::sim) fn state_repair_ship_fuel(w: &mut World, b: &mut Bin) {
        aoww_sim_naval_air::repair_ship_fuel::state_repair_ship_fuel(w, b);
    }
}
