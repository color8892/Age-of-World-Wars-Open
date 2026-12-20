pub mod raid_routes {
    use crate::sim::intel_host::CORE_INTEL_HOST;
    pub use aoww_sim_intel::raid_routes::RaidRoute;
    use aoww_world::World;

    pub fn raid_route_blocked(w: &World, route: &RaidRoute, actor: u16, victim: u16) -> bool {
        aoww_sim_intel::raid_routes::raid_route_blocked(w, &CORE_INTEL_HOST, route, actor, victim)
    }

    pub fn raid_route_remaining_km(w: &World, route: &RaidRoute) -> Option<f64> {
        aoww_sim_intel::raid_routes::raid_route_remaining_km(w, route)
    }

    #[cfg(feature = "test-support")]
    pub fn raid_land_route(w: &World, actor: u16, victim: u16, source: u32, target: u32) -> Result<Option<RaidRoute>, String> {
        aoww_sim_intel::raid_routes::raid_land_route(w, &CORE_INTEL_HOST, actor, victim, source, target)
    }

    #[cfg(feature = "test-support")]
    pub fn raid_route_hours(w: &World, route: &RaidRoute) -> Option<u32> {
        aoww_sim_intel::raid_routes::raid_route_hours(w, route)
    }

    #[cfg(feature = "test-support")]
    pub fn freeze_raid_route(w: &World, route: RaidRoute, travel: &mut super::raids::RaidTravel) -> Result<RaidRoute, String> {
        aoww_sim_intel::raid_routes::freeze_raid_route(w, route, travel)
    }

    #[cfg(feature = "test-support")]
    pub fn advance_raid_route(w: &World, route: &mut RaidRoute, actor: u16, victim: u16, hours: u64) -> u32 {
        aoww_sim_intel::raid_routes::advance_raid_route(w, &CORE_INTEL_HOST, route, actor, victim, hours)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn raid_path(
        w: &World,
        actor: u16,
        def: &aoww_data::raids::RaidType,
        source: u32,
        target: u32,
        unit: super::raids::RaidUnit,
        cargo: &[super::raids::RaidCargo],
    ) -> Result<Option<RaidRoute>, String> {
        aoww_sim_intel::raid_routes::raid_path(w, &CORE_INTEL_HOST, actor, def, source, target, unit, cargo)
    }
}

pub mod raid_origins {
    use crate::sim::CountryId;
    use crate::sim::intel_host::CORE_INTEL_HOST;
    use crate::sim::raids::RaidUnit;
    use aoww_world::World;

    pub(in crate::sim) use aoww_sim_intel::raid_origins::carrier_raid_airborne_count;
    pub use aoww_sim_intel::raid_origins::raid_ship_busy;

    pub fn raid_ship_origin(w: &World, owner: CountryId, raid_type: u16, ship: u64) -> Result<u32, String> {
        aoww_sim_intel::raid_origins::raid_ship_origin(w, &CORE_INTEL_HOST, owner, raid_type, ship)
    }

    pub fn create_ship_raid(
        w: &mut World,
        actor: u16,
        raid_type: u16,
        target: u32,
        ship: u64,
        unit: RaidUnit,
        risk: u8,
    ) -> Result<u32, String> {
        aoww_sim_intel::raid_origins::create_ship_raid(w, &CORE_INTEL_HOST, actor, raid_type, target, ship, unit, risk)
    }
}

pub(crate) mod raid_returns {
    pub(in crate::sim) use aoww_sim_intel::raid_returns::has_due_raid;
}

pub mod raids {
    pub use aoww_sim_intel::raids::{ActiveRaid, RaidCargo, RaidContext, RaidHistory, RaidTravel, RaidUnit, WingExperience};

    pub mod setup {
        use super::{RaidContext, RaidUnit};
        use crate::sim::intel_host::CORE_INTEL_HOST;
        use aoww_data::map::AirBaseLocation;
        use aoww_world::World;
        use aoww_world::state::division_template::DivProfile;
        use aoww_world::types::Division;

        pub use aoww_sim_intel::raids::setup::{
            raid_context, raid_division, raid_reserved_command_power, raid_unit_busy, raid_unit_profile, raid_unit_recon,
        };
        pub(in crate::sim) use aoww_sim_intel::raids::setup::{raid_convoys_in_zone, raid_reserved_convoys};

        pub fn air_base_location(world: &World, state: usize) -> Option<AirBaseLocation> {
            aoww_sim_intel::raids::setup::air_base_location(world, state)
        }

        pub(crate) fn add_air_wing_experience(world: &mut World, wing: u32, gain: i32) {
            aoww_sim_intel::raids::setup::add_air_wing_experience(world, &CORE_INTEL_HOST, wing, gain);
        }

        pub(in crate::sim) fn damage_raid_convoys(world: &mut World, id: u32, losses: u32) -> bool {
            aoww_sim_intel::raids::setup::damage_raid_convoys(world, &CORE_INTEL_HOST, id, losses)
        }

        pub(in crate::sim) fn finish_sunk_raids(world: &mut World, ids: &[u32]) {
            aoww_sim_intel::raids::setup::finish_sunk_raids(world, &CORE_INTEL_HOST, ids);
        }

        pub(crate) fn raid_building_level(world: &World, province: u32, building: &str) -> u32 {
            aoww_sim_intel::raids::setup::raid_building_level(world, province, building)
        }

        pub fn captured_leader_raid_context(
            world: &World,
            actor: u16,
            character: u32,
            capture_id: u64,
            source: u32,
            unit: RaidUnit,
        ) -> Result<RaidContext, String> {
            aoww_sim_intel::raids::setup::captured_leader_raid_context(world, actor, character, capture_id, source, unit)
        }

        pub fn raid_create_error(
            world: &World,
            actor: u16,
            raid_type: u16,
            target: u32,
            source: u32,
            unit: RaidUnit,
            risk: u8,
        ) -> Option<String> {
            aoww_sim_intel::raids::setup::raid_create_error(world, &CORE_INTEL_HOST, actor, raid_type, target, source, unit, risk)
        }

        pub fn create_raid(
            world: &mut World,
            actor: u16,
            raid_type: u16,
            target: u32,
            source: u32,
            unit: RaidUnit,
            risk: u8,
        ) -> Result<u32, String> {
            aoww_sim_intel::raids::setup::create_raid(world, &CORE_INTEL_HOST, actor, raid_type, target, source, unit, risk)
        }

        pub fn create_captured_leader_raid(
            world: &mut World,
            actor: u16,
            raid_type: u16,
            character: u32,
            capture_id: u64,
            source: u32,
            unit: RaidUnit,
            risk: u8,
        ) -> Result<u32, String> {
            aoww_sim_intel::raids::setup::create_captured_leader_raid(
                world,
                &CORE_INTEL_HOST,
                actor,
                raid_type,
                character,
                capture_id,
                source,
                unit,
                risk,
            )
        }

        #[allow(dead_code)]
        fn _keep_types(_: (DivProfile, Division)) {}
    }

    pub mod execution {
        use super::{ActiveRaid, RaidCargo, RaidTravel, RaidUnit};
        use crate::sim::intel_host::CORE_INTEL_HOST;
        use crate::sim::{CommandError, CountryId};
        use aoww_data::raids::RaidType;
        use aoww_world::World;

        pub use aoww_sim_intel::raids::execution::next_raid_arrival;

        #[cfg(all(feature = "test-support", feature = "real-data-tests"))]
        pub fn release_raid(world: &mut World, raid: ActiveRaid, destroy: f64) {
            aoww_sim_intel::raids::execution::release_raid(world, &CORE_INTEL_HOST, raid, destroy);
        }

        pub fn raid_assessment(
            world: &World,
            actor: u16,
            def: &RaidType,
            source: u32,
            target: u32,
            unit: RaidUnit,
            cargo: &[RaidCargo],
        ) -> Result<(RaidTravel, Option<crate::sim::raid_routes::RaidRoute>), String> {
            aoww_sim_intel::raids::execution::raid_assessment(world, &CORE_INTEL_HOST, actor, def, source, target, unit, cargo)
        }

        pub fn raid_travel(
            world: &World,
            actor: u16,
            def: &RaidType,
            source: u32,
            target: u32,
            unit: RaidUnit,
            cargo: &[RaidCargo],
        ) -> Result<RaidTravel, String> {
            aoww_sim_intel::raids::execution::raid_travel(world, &CORE_INTEL_HOST, actor, def, source, target, unit, cargo)
        }

        pub fn raid_launch_error(world: &World, actor: u16, id: u32) -> Option<String> {
            aoww_sim_intel::raids::execution::raid_launch_error(world, &CORE_INTEL_HOST, actor, id)
        }

        pub fn launch_raid(world: &mut World, actor: u16, id: u32) -> Result<(), String> {
            aoww_sim_intel::raids::execution::launch_raid(world, &CORE_INTEL_HOST, actor, id)
        }

        pub(crate) fn raid_damage_wing(world: &mut World, actor: u16, id: u32, losses: u32) {
            aoww_sim_intel::raids::execution::raid_damage_wing(world, &CORE_INTEL_HOST, actor, id, losses);
        }

        pub(in crate::sim) fn tick_raids(world: &mut World) {
            aoww_sim_intel::raids::execution::tick_raids(world, &CORE_INTEL_HOST);
        }

        pub(in crate::sim) fn tick_raid_travel(world: &mut World, hour: u64) {
            aoww_sim_intel::raids::execution::tick_raid_travel(world, &CORE_INTEL_HOST, hour);
        }

        pub(in crate::sim) fn reset_raids_of(world: &mut World, country: CountryId) {
            aoww_sim_intel::raids::execution::reset_raids_of(world, &CORE_INTEL_HOST, country);
        }

        pub(in crate::sim) fn raids_valid(world: &World) -> bool {
            aoww_sim_intel::raids::execution::raids_valid(world, &CORE_INTEL_HOST)
        }

        pub(crate) fn cancel_raid(w: &mut World, actor: u16, id: u32) -> Result<(), CommandError> {
            aoww_sim_intel::raids::execution::cancel_raid(w, &CORE_INTEL_HOST, actor, id).map_err(CommandError::from)
        }

        #[allow(dead_code)]
        fn _keep_active_raid(_: ActiveRaid) {}
    }
}
