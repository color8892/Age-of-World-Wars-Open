pub(crate) mod missile_sites {
    use crate::sim::{Bin, World};

    pub(crate) fn state_missile_sites(w: &mut World, b: &mut Bin) {
        aoww_sim_naval_air::missile_sites::state_missile_sites(w, b);
    }
}

pub mod nuclear {
    use crate::country_ai::BuildingKind;
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
    use crate::sim::{Bin, CountryId, GameData, World};
    pub use aoww_sim_naval_air::nuclear::{NUCLEAR_PROGRESS_SCALE, NuclearProduction, Reactor};

    pub fn nuclear_daily_rate(w: &World, country: CountryId) -> [f64; 2] {
        aoww_sim_naval_air::nuclear::nuclear_daily_rate(w, country)
    }

    pub(crate) fn special_project_country_speed(w: &World, country: CountryId, project: u16) -> f64 {
        aoww_sim_naval_air::nuclear::special_project_country_speed(w, &CORE_NAVAL_AIR_HOST, country, project)
    }

    pub(crate) fn initialize_reactors(w: &mut World, data: &GameData) {
        aoww_sim_naval_air::nuclear::initialize_reactors(w, data.states.iter().enumerate().map(|(i, s)| (i, s.reactors.as_slice())));
    }

    pub(crate) fn reactor_state_modifier(w: &World, state: usize, key: &str) -> f64 {
        aoww_sim_naval_air::nuclear::reactor_state_modifier(w, state, key)
    }

    pub(crate) fn reactor_used_slots(w: &World, state: usize) -> i32 {
        aoww_sim_naval_air::nuclear::reactor_used_slots(w, state)
    }

    pub(crate) fn reactor_build_levels(w: &World, country: CountryId, state: usize, kind: BuildingKind, queued: bool) -> i32 {
        aoww_sim_naval_air::nuclear::reactor_build_levels(w, &CORE_NAVAL_AIR_HOST, country, state, kind, queued)
    }

    pub(crate) fn change_reactor_levels(w: &mut World, state: usize, kind: BuildingKind, change: i32) -> bool {
        aoww_sim_naval_air::nuclear::change_reactor_levels(w, state, kind, change)
    }

    pub(crate) fn damage_reactor(w: &mut World, state: usize, kind: BuildingKind, damage: f64) -> bool {
        aoww_sim_naval_air::nuclear::damage_reactor(w, state, kind, damage)
    }

    pub(crate) fn repair_reactor(w: &mut World, country: CountryId, state: usize, kind: BuildingKind) -> bool {
        aoww_sim_naval_air::nuclear::repair_reactor(w, country, state, kind)
    }

    pub(crate) fn tick_nuclear_production(w: &mut World) {
        aoww_sim_naval_air::nuclear::tick_nuclear_production(w);
    }

    pub(crate) fn state_nuclear(w: &mut World, b: &mut Bin) {
        aoww_sim_naval_air::nuclear::state_nuclear(w, b);
    }
}

pub(crate) mod bombing_budget {
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
    use crate::sim::{Bin, World};

    pub(crate) fn reconcile_bombing_damage(w: &mut World) {
        aoww_sim_naval_air::bombing_budget::reconcile_bombing_damage(w, &CORE_NAVAL_AIR_HOST);
    }

    pub(crate) fn state_bombing_runtime(w: &mut World, b: &mut Bin) {
        aoww_sim_naval_air::bombing_budget::state_bombing_runtime(w, &CORE_NAVAL_AIR_HOST, b);
    }
}

pub mod sam_defence {
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
    use crate::sim::{Bin, CommandError, CountryId, World};

    pub use aoww_sim_naval_air::sam_defence::{SamDefencePolicy, SamInterceptionAttempt, probability};

    pub fn set_sam_defence_policy(w: &mut World, owner: CountryId, mapping: u8, targets: &[u8]) -> Result<(), CommandError> {
        aoww_sim_naval_air::sam_defence::set_sam_defence_policy(w, owner, mapping, targets).map_err(CommandError::from)
    }

    pub fn set_sam_defence_launcher(w: &mut World, owner: CountryId, launcher: u32, enabled: bool) -> Result<(), CommandError> {
        aoww_sim_naval_air::sam_defence::set_sam_defence_launcher(w, &CORE_NAVAL_AIR_HOST, owner, launcher, enabled)
            .map_err(CommandError::from)
    }

    pub(crate) fn sam_intercept_volley(
        w: &mut World,
        family: u8,
        strike: u64,
        attacker: CountryId,
        target: u32,
        model: u32,
        amount: u32,
        hour: u64,
    ) -> Result<u32, String> {
        aoww_sim_naval_air::sam_defence::sam_intercept_volley(
            w,
            &CORE_NAVAL_AIR_HOST,
            family,
            strike,
            attacker,
            target,
            model,
            amount,
            hour,
        )
    }

    #[cfg(feature = "test-support")]
    pub(crate) fn sam_committed_hits(w: &World, family: u8, strike: u64) -> u32 {
        aoww_sim_naval_air::sam_defence::sam_committed_hits(w, family, strike)
    }

    pub(crate) fn clear_sam_defence_country(w: &mut World, owner: CountryId) {
        aoww_sim_naval_air::sam_defence::clear_sam_defence_country(w, owner);
    }

    pub(crate) fn state_sam_defence(w: &mut World, b: &mut Bin) {
        #[cfg(any(test, feature = "test-support"))]
        let start = b.schema_position();
        b.vec(&mut w.strategic.sam_defence_launchers);
        b.vec(&mut w.strategic.sam_defence_policies);
        b.vec(&mut w.strategic.sam_interception_attempts);
        #[cfg(any(test, feature = "test-support"))]
        b.record_schema_extension(start, "explicit project SAM defence");
        aoww_sim_naval_air::sam_defence::validate_sam_defence(w, &CORE_NAVAL_AIR_HOST, b);
    }
}

pub mod missiles {
    use crate::map::AirBaseLocation;

    use crate::raids::RaidType;

    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
    use crate::sim::raids::{ActiveRaid, RaidUnit};
    use crate::sim::{Bin, CommandError, CountryId, World};
    pub use aoww_sim_naval_air::missiles::{MissileFlight, MissileLauncher, MissileResult, MissileStrike};

    pub(crate) fn rocket_site_build_levels(w: &World, owner: CountryId, state: usize, queued: bool) -> i32 {
        aoww_sim_naval_air::missiles::rocket_site_build_levels(w, &CORE_NAVAL_AIR_HOST, owner, state, queued)
    }

    pub fn missile_production_ready(w: &World, owner: CountryId, id: u32) -> bool {
        aoww_sim_naval_air::missiles::missile_production_ready(w, &CORE_NAVAL_AIR_HOST, owner, id)
    }

    pub fn missile_stock_count(w: &World, owner: CountryId, design: u32) -> u32 {
        aoww_sim_naval_air::missiles::missile_stock_count(w, owner, design)
    }

    pub fn missile_platform_slots(w: &World, owner: CountryId, state: Option<u32>, ship: Option<u64>) -> u32 {
        aoww_sim_naval_air::missiles::missile_platform_slots(w, &CORE_NAVAL_AIR_HOST, owner, state, ship)
    }

    pub fn missile_launcher_location(w: &World, launcher: u32) -> Option<AirBaseLocation> {
        aoww_sim_naval_air::missiles::missile_launcher_location(w, &CORE_NAVAL_AIR_HOST, launcher)
    }

    pub fn create_missile_launcher(
        w: &mut World,
        owner: CountryId,
        state: Option<u32>,
        ship: Option<u64>,
        slot: u32,
    ) -> Result<u32, CommandError> {
        aoww_sim_naval_air::missiles::create_missile_launcher(w, &CORE_NAVAL_AIR_HOST, owner, state, ship, slot).map_err(CommandError::from)
    }

    pub fn load_missile_launcher(w: &mut World, owner: CountryId, launcher: u32, design: u32, amount: u32) -> Result<(), CommandError> {
        aoww_sim_naval_air::missiles::load_missile_launcher(w, &CORE_NAVAL_AIR_HOST, owner, launcher, design, amount)
            .map_err(CommandError::from)
    }

    pub fn unload_missile_launcher(w: &mut World, owner: CountryId, launcher: u32, amount: u32) -> Result<(), CommandError> {
        aoww_sim_naval_air::missiles::unload_missile_launcher(w, &CORE_NAVAL_AIR_HOST, owner, launcher, amount).map_err(CommandError::from)
    }

    pub(crate) fn change_named_missile_stock(w: &mut World, owner: CountryId, design: u32, amount: i64) -> Result<(), String> {
        aoww_sim_naval_air::missiles::change_named_missile_stock(w, &CORE_NAVAL_AIR_HOST, owner, design, amount)
    }

    pub(crate) fn add_produced_missiles(w: &mut World, owner: CountryId, design: u32, made: u32) {
        aoww_sim_naval_air::missiles::add_produced_missiles(w, &CORE_NAVAL_AIR_HOST, owner, design, made);
    }

    pub(crate) fn missile_raid_unit_matches(
        w: &World,
        owner: CountryId,
        def: &RaidType,
        source: u32,
        unit: RaidUnit,
        ship: Option<u64>,
    ) -> bool {
        aoww_sim_naval_air::missiles::missile_raid_unit_matches(w, &CORE_NAVAL_AIR_HOST, owner, def, source, unit, ship)
    }

    pub(crate) fn missile_raid_profile(w: &World, owner: CountryId, launcher: u32) -> Result<(f64, f64), String> {
        aoww_sim_naval_air::missiles::missile_raid_profile(w, &CORE_NAVAL_AIR_HOST, owner, launcher)
    }

    pub(crate) fn missile_launch_distance(w: &World, launcher: u32, target: u32) -> Option<f64> {
        aoww_sim_naval_air::missiles::missile_launch_distance(w, &CORE_NAVAL_AIR_HOST, launcher, target)
    }

    pub(crate) fn launch_raid_missiles(w: &mut World, owner: CountryId, launcher: u32, def: &RaidType) -> Result<MissileFlight, String> {
        aoww_sim_naval_air::missiles::launch_raid_missiles(w, &CORE_NAVAL_AIR_HOST, owner, launcher, def)
    }

    pub(crate) fn missile_flight_valid(w: &World, r: &ActiveRaid) -> bool {
        aoww_sim_naval_air::missiles::missile_flight_valid(w, &CORE_NAVAL_AIR_HOST, r)
    }

    pub(crate) fn reconcile_missile_launchers(w: &mut World) {
        aoww_sim_naval_air::missiles::reconcile_missile_launchers(w, &CORE_NAVAL_AIR_HOST);
    }

    pub(crate) fn reset_missiles_of(w: &mut World, country: CountryId) {
        aoww_sim_naval_air::missiles::reset_missiles_of(w, &CORE_NAVAL_AIR_HOST, country);
    }

    pub(crate) fn state_missiles(w: &mut World, b: &mut Bin) {
        aoww_sim_naval_air::missiles::state_missiles(w, &CORE_NAVAL_AIR_HOST, b);
    }
}

pub mod missiles_strikes {
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
    #[cfg(feature = "test-support")]
    use crate::sim::raids::RaidTravel;
    use crate::sim::{CommandError, CountryId, World};
    pub use aoww_sim_naval_air::missiles_strikes::{MissileResult, MissileStrike};

    pub fn missile_production_start_error(w: &World, owner: CountryId, equipment: &str, factories: u32) -> Option<CommandError> {
        aoww_sim_naval_air::missiles_strikes::missile_production_start_error(w, &CORE_NAVAL_AIR_HOST, owner, equipment, factories)
            .map(CommandError::from)
    }

    pub fn start_missile_production(w: &mut World, owner: CountryId, equipment: &str, factories: u32) -> Result<(u32, u32), CommandError> {
        aoww_sim_naval_air::missiles_strikes::start_missile_production(w, &CORE_NAVAL_AIR_HOST, owner, equipment, factories)
            .map_err(CommandError::from)
    }

    pub fn missile_conventional_mission(w: &World, design: u32) -> Option<u8> {
        aoww_sim_naval_air::missiles_strikes::missile_conventional_mission(w, &CORE_NAVAL_AIR_HOST, design)
    }

    pub fn launch_missiles(w: &mut World, owner: CountryId, launcher: u32, target: u32, amount: u32) -> Result<u32, CommandError> {
        aoww_sim_naval_air::missiles_strikes::launch_missiles(w, &CORE_NAVAL_AIR_HOST, owner, launcher, target, amount)
            .map_err(CommandError::from)
    }

    #[cfg(feature = "test-support")]
    pub(crate) fn missile_launch_assessment(
        w: &World,
        owner: CountryId,
        launcher: u32,
        target: u32,
        amount: u32,
    ) -> Result<(RaidTravel, u8, u64), CommandError> {
        aoww_sim_naval_air::missiles_strikes::missile_launch_assessment(w, &CORE_NAVAL_AIR_HOST, owner, launcher, target, amount)
            .map_err(CommandError::from)
    }

    pub(crate) fn next_missile_arrival(w: &World, hour: u64) -> Option<u64> {
        aoww_sim_naval_air::missiles_strikes::next_missile_arrival(w, hour)
    }

    pub(crate) fn has_due_missile(w: &World, hour: u64) -> bool {
        aoww_sim_naval_air::missiles_strikes::has_due_missile(w, hour)
    }

    pub(crate) fn tick_missile_strikes(w: &mut World, hour: u64) {
        aoww_sim_naval_air::missiles_strikes::tick_missile_strikes(w, &CORE_NAVAL_AIR_HOST, hour);
    }
}

pub mod nuclear_strikes {
    use crate::country_ai::BuildingKind;
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
    use crate::sim::{CountryId, World};
    pub use aoww_sim_naval_air::nuclear_strikes::{
        NuclearBuildingDamage, NuclearResult, NuclearStrike, military_hour, naval_base_level, supply_hub_level,
    };

    pub fn damage_nuclear_building(w: &mut World, state: usize, province: u32, kind: BuildingKind, requested: u32) {
        aoww_sim_naval_air::nuclear_strikes::damage_nuclear_building(w, &CORE_NAVAL_AIR_HOST, state, province, kind, requested);
    }

    pub(crate) fn schedule_nuclear_strike(w: &mut World, actor: u16, target: u32, kind: u8, consume: bool) -> Result<u32, String> {
        aoww_sim_naval_air::nuclear_strikes::schedule_nuclear_strike(w, CountryId(actor), target, kind, consume)
    }

    pub(crate) fn tick_nuclear_strikes(w: &mut World, hour: u64) -> Vec<u32> {
        aoww_sim_naval_air::nuclear_strikes::tick_nuclear_strikes(w, &CORE_NAVAL_AIR_HOST, hour)
    }

    pub(crate) fn nuclear_damage_kind(kind: BuildingKind) -> bool {
        aoww_sim_naval_air::nuclear_strikes::nuclear_damage_kind(kind)
    }

    pub(crate) fn nuclear_damage_is_provincial(kind: BuildingKind) -> bool {
        aoww_sim_naval_air::nuclear_strikes::nuclear_damage_is_provincial(kind)
    }

    pub(crate) fn repair_nuclear_building(w: &mut World, country: CountryId, state: u32, province: u32, kind: BuildingKind) -> bool {
        aoww_sim_naval_air::nuclear_strikes::repair_nuclear_building(w, &CORE_NAVAL_AIR_HOST, country, state, province, kind)
    }

    pub(crate) fn consume_nuclear_damage_level(w: &mut World, state: u32, province: u32, kind: BuildingKind) {
        aoww_sim_naval_air::nuclear_strikes::consume_nuclear_damage_level(w, state, province, kind);
    }

    pub(crate) use aoww_sim_naval_air::nuclear_strikes::state_nuclear_strikes;
}
