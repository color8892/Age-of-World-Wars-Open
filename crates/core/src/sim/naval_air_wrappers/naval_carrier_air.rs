pub mod carrier_recovery {
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
    use crate::sim::{Bin, CountryId, World};
    pub use aoww_sim_naval_air::carrier_recovery::{
        CarrierRecovery, begin_carrier_sortie, carrier_recovery, carrier_recovery_busy, carrier_sorties_attack, carrier_sorties_outbound,
        tick_carrier_sortie_phases,
    };

    pub fn carrier_airborne_planes(w: &World, wing: u32) -> u32 {
        aoww_sim_naval_air::carrier_recovery::carrier_airborne_planes(w, &CORE_NAVAL_AIR_HOST, wing)
    }

    pub(crate) fn tick_carrier_recoveries(world: &mut World, hour: u64) {
        aoww_sim_naval_air::carrier_recovery::tick_carrier_recoveries(world, &CORE_NAVAL_AIR_HOST, hour);
    }

    pub(crate) fn takeoff_raid_wing(world: &mut World, owner: CountryId, wing: u32, origin: Option<u64>) -> Result<(), String> {
        aoww_sim_naval_air::carrier_recovery::takeoff_raid_wing(world, &CORE_NAVAL_AIR_HOST, owner, wing, origin)
    }

    #[cfg(feature = "test-support")]
    pub(crate) fn land_raid_wing(w: &mut World, owner: CountryId, wing: u32, province: u32, ship: Option<u64>) -> Result<(), String> {
        aoww_sim_naval_air::carrier_recovery::land_raid_wing(w, &CORE_NAVAL_AIR_HOST, owner, wing, province, ship)
    }

    pub(crate) fn land_raid_wing_from(
        world: &mut World,
        owner: CountryId,
        wing: u32,
        province: u32,
        ship: Option<u64>,
        origin_ship: Option<u64>,
    ) -> Result<(), String> {
        aoww_sim_naval_air::carrier_recovery::land_raid_wing_from(world, &CORE_NAVAL_AIR_HOST, owner, wing, province, ship, origin_ship)
    }

    pub(crate) fn state_carrier_recoveries(world: &mut World, b: &mut Bin) {
        aoww_sim_naval_air::carrier_recovery::state_carrier_recoveries(world, &CORE_NAVAL_AIR_HOST, b);
    }
}

pub mod sea_refuel {
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
    use crate::sim::{Bin, Command, CommandError, CountryId, SeaRefuelCommand, World};
    pub use aoww_sim_naval_air::sea_refuel::{
        SeaRefuelPanel, SeaRefuelPort, SeaRefuelQuote, SeaRefuelVoyage, clear_sea_refuel_country, inherit_sea_refuel_country,
        reconcile_sea_refuel_stock_loss, sea_refuel_convoys_in_zone, sea_refuel_hourly_work, sea_refuel_reservations_valid,
        sea_refuel_reserved_convoys, sea_refuel_voyages, sink_sea_refuel_convoys,
    };

    pub fn sea_refuel_panel(
        w: &World,
        owner: CountryId,
        fleet: u32,
        selected_port: Option<u32>,
        requested_fuel: u64,
    ) -> Result<SeaRefuelPanel, String> {
        aoww_sim_naval_air::sea_refuel::sea_refuel_panel(w, &CORE_NAVAL_AIR_HOST, owner, fleet, selected_port, requested_fuel)
    }

    #[cfg(feature = "test-support")]
    pub(crate) fn sea_refuel_quote(
        w: &World,
        owner: CountryId,
        fleet: u32,
        source_port: u32,
        fuel: u64,
    ) -> Result<SeaRefuelQuote, CommandError> {
        aoww_sim_naval_air::sea_refuel::sea_refuel_quote(w, &CORE_NAVAL_AIR_HOST, owner, fleet, source_port, fuel)
            .map_err(CommandError::from)
    }

    pub fn sea_refuel_check(w: &World, cmd: &Command) -> Result<(), CommandError> {
        match *cmd {
            Command::SeaRefuel(SeaRefuelCommand::LaunchSeaRefuel { owner, fleet, source_port, fuel, ref expected }) => {
                aoww_sim_naval_air::sea_refuel::check_launch_sea_refuel(
                    w,
                    &CORE_NAVAL_AIR_HOST,
                    owner,
                    fleet,
                    source_port,
                    fuel,
                    expected.as_ref(),
                )
                .map_err(CommandError::from)
            }
            Command::SeaRefuel(SeaRefuelCommand::CancelSeaRefuel { owner, id }) => {
                aoww_sim_naval_air::sea_refuel::check_cancel_sea_refuel(w, owner, id).map_err(CommandError::from)
            }
            _ => Err(CommandError::Invalid("not a sea-refuel command")),
        }
    }

    pub(crate) fn apply_sea_refuel(w: &mut World, cmd: &SeaRefuelCommand) -> Result<(), CommandError> {
        sea_refuel_check(w, &Command::SeaRefuel(cmd.clone()))?;
        match *cmd {
            SeaRefuelCommand::LaunchSeaRefuel { owner, fleet, source_port, fuel, .. } => {
                aoww_sim_naval_air::sea_refuel::apply_launch_sea_refuel(w, &CORE_NAVAL_AIR_HOST, owner, fleet, source_port, fuel)
                    .map_err(CommandError::from)
            }
            SeaRefuelCommand::CancelSeaRefuel { owner, id } => {
                aoww_sim_naval_air::sea_refuel::apply_cancel_sea_refuel(w, owner, id).map_err(CommandError::from)
            }
        }
    }

    pub(crate) fn settle_sea_refuel_deliveries(w: &mut World, hour: u64) {
        aoww_sim_naval_air::sea_refuel::settle_sea_refuel_deliveries(w, &CORE_NAVAL_AIR_HOST, hour);
    }

    pub(crate) fn state_sea_refuel(w: &mut World, b: &mut Bin) {
        aoww_sim_naval_air::sea_refuel::state_sea_refuel(w, b);
    }
}

pub mod carrier_aircraft {
    use crate::map::AirBaseLocation;

    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;

    use crate::sim::{AirWing, Bin, CommandError, CountryId, World};
    pub use aoww_sim_naval_air::carrier_aircraft::{
        BasePlaneTotals, CarrierAirWing, CarrierTargetBatch, air_base_plane_totals, aircraft_base_key, carrier_air_wing_ship,
        carrier_deck_planes, carrier_reinforcement_blocked, is_carrier_air_wing, land_carrier_air_wing, submarine_aircraft_platform,
    };

    pub fn carrier_deck_capacity(w: &World, ship: u64) -> u32 {
        aoww_sim_naval_air::carrier_aircraft::carrier_deck_capacity(w, &CORE_NAVAL_AIR_HOST, ship)
    }

    pub fn carrier_location(w: &World, ship: u64) -> Option<AirBaseLocation> {
        aoww_sim_naval_air::carrier_aircraft::carrier_location(w, &CORE_NAVAL_AIR_HOST, ship)
    }

    pub fn carrier_embark_check(w: &World, owner: CountryId, wing: u32, ship: u64) -> Result<(), CommandError> {
        aoww_sim_naval_air::carrier_aircraft::carrier_embark_check(w, &CORE_NAVAL_AIR_HOST, owner, wing, ship).map_err(CommandError::from)
    }

    pub fn embark_air_wing(w: &mut World, owner: CountryId, wing: u32, ship: u64) -> Result<(), CommandError> {
        aoww_sim_naval_air::carrier_aircraft::embark_air_wing(w, &CORE_NAVAL_AIR_HOST, owner, wing, ship).map_err(CommandError::from)
    }

    pub(crate) fn aircraft_base_available(w: &World, wing: &AirWing) -> bool {
        aoww_sim_naval_air::carrier_aircraft::aircraft_base_available(w, &CORE_NAVAL_AIR_HOST, wing)
    }

    pub(crate) fn reconcile_carrier_air_wings(world: &mut World) {
        aoww_sim_naval_air::carrier_aircraft::reconcile_carrier_air_wings(world, &CORE_NAVAL_AIR_HOST);
    }

    pub(crate) fn state_carrier_air_wings(w: &mut World, b: &mut Bin) {
        aoww_sim_naval_air::carrier_aircraft::state_carrier_air_wings(w, &CORE_NAVAL_AIR_HOST, b);
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn carrier_test_world() -> (World, u32, u32, u64) {
        crate::testkit::carrier::fixture()
    }
}

pub mod air_navy {
    use crate::sim::branch_doctrine_mastery::clear_inactive_mastery_banks;
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
    use crate::sim::{AirWing, AirWingType, CountryId, NONE, TensionCause, TensionEntry, World};
    pub use aoww_sim_naval_air::air_navy::{
        AirOperationStrikeInputs, air_region_recovery_hours, air_wing_region_recovery_gain, force_balance, known_air_region_recovery_gain,
        region_recovery, region_recovery_hours, reserves,
    };
    use std::sync::Arc;

    pub fn is_port_of(w: &World, p: usize, owner: CountryId) -> bool {
        aoww_sim_naval_air::air_navy::is_port_of(w, &CORE_NAVAL_AIR_HOST, p, owner)
    }

    pub(in crate::sim) fn is_air_base_of(w: &World, s: usize, owner: CountryId) -> bool {
        aoww_sim_naval_air::air_navy::is_air_base_of(w, &CORE_NAVAL_AIR_HOST, s, owner)
    }

    pub(crate) fn new_wing(w: &mut World, owner: CountryId, base_state: u16, wing_type: AirWingType, count: u32) -> AirWing {
        aoww_sim_naval_air::air_navy::new_wing(w, &CORE_NAVAL_AIR_HOST, owner, base_state, wing_type, count)
    }

    pub(in crate::sim) fn reinforce_wings_and_fleets(world: &mut World) {
        aoww_sim_naval_air::air_navy::reinforce_wings_and_fleets(world, &CORE_NAVAL_AIR_HOST);
    }

    pub(in crate::sim) fn reconcile_forces(world: &mut World) {
        aoww_sim_naval_air::air_navy::reconcile_forces(world, &CORE_NAVAL_AIR_HOST);
    }

    pub(crate) fn cancel_focus(w: &mut World, owner: CountryId) {
        if let Some(slot) = w.focus.current.get_mut(owner.index()) {
            *slot = None;
        }
    }

    pub(crate) fn set_grand_doctrine(w: &mut World, owner: CountryId, doctrine: &str) {
        let Some(node) = w.st.doctrine_data.nodes.get(doctrine) else { return };
        let folder = node.folder.clone();
        if folder.is_empty() {
            return;
        }
        let Some(list) = w.research.doctrines.grand_doctrines.get_mut(owner.index()) else { return };
        if list.iter().any(|held| held == doctrine) {
            return;
        }
        list.retain(|held| w.st.doctrine_data.nodes.get(held).is_none_or(|n| n.folder != folder));
        list.push(doctrine.to_owned());
        let grand = w.research.doctrines.grand_doctrines.get(owner.index()).cloned().unwrap_or_default();
        if let Some(progress) = w.research.doctrines.doctrine_progress.get_mut(owner.index()) {
            progress.retain(|p| grand.contains(&p.grand));
        }
        clear_inactive_mastery_banks(w, owner);
        if (owner.index()) < w.st.n_countries {
            crate::sim::world_country::refresh_country_mods_of(w, owner.raw());
        }
        crate::sim::world_country::refresh_template_combat_of(w, owner.raw());
    }

    pub(crate) fn add_tension(w: &mut World, delta: i32, cause: TensionCause, a: u16, b: u16) {
        add_tension_named(w, delta, cause, a, b, "");
    }

    pub(crate) fn add_tension_named(w: &mut World, delta: i32, cause: TensionCause, a: u16, b: u16, label: &str) {
        let before = w.statecraft.world_tension.tension;
        w.statecraft.world_tension.tension = (w.statecraft.world_tension.tension + delta).clamp(0, 1000);
        let applied = w.statecraft.world_tension.tension - before;
        if applied == 0 {
            return;
        }
        w.statecraft.world_tension.tension_log.push(TensionEntry { day: w.day, delta: applied, cause, a, b, label: label.to_owned() });
        const KEPT: usize = 400;
        if w.statecraft.world_tension.tension_log.len() > KEPT {
            let drop = w.statecraft.world_tension.tension_log.len() - KEPT;
            w.statecraft.world_tension.tension_log.drain(..drop);
        }
    }

    pub(in crate::sim) fn apply_scorched_earth(w: &mut World) {
        let st = Arc::clone(&w.st);
        for (s, st_def) in st.states.iter().enumerate() {
            if !w.state_grid.state_scorched.get(s).copied().unwrap_or(false) {
                continue;
            }
            let Some(&owner) = w.state_owner.get(s) else { continue };
            let holder = w.controller.get(st_def.capital as usize).copied().unwrap_or(aoww_types::CountryId(NONE));
            if holder == NONE || holder == owner {
                continue;
            }
            if let Some(civ) = w.buildings.state_civ.get_mut(s) {
                *civ = (*civ / 2).max(0);
            }
            if let Some(mil) = w.buildings.state_mil.get_mut(s) {
                *mil = (*mil / 2).max(0);
            }
            if let Some(scorched) = w.state_grid.state_scorched.get_mut(s) {
                *scorched = false;
            }
        }
    }

    pub(crate) mod air_ops {
        use super::CORE_NAVAL_AIR_HOST;

        use super::World;

        pub(crate) fn step_air(w: &mut World) {
            aoww_sim_naval_air::air_navy::air_ops::step_air(w, &CORE_NAVAL_AIR_HOST);
        }
    }

    pub(crate) mod navy_ops {
        use super::CORE_NAVAL_AIR_HOST;
        #[cfg(feature = "test-support")]
        use super::CountryId;
        use super::World;
        pub use aoww_sim_naval_air::air_navy::navy_ops::naval_raiding;

        pub(crate) fn step_navy(w: &mut World) {
            aoww_sim_naval_air::air_navy::navy_ops::step_navy(w, &CORE_NAVAL_AIR_HOST);
        }

        #[cfg(feature = "test-support")]
        pub fn sink_search_visible_submarines(w: &mut World, owner: CountryId, observer: u16, zone: u16, hour: u64, amount: u32) {
            aoww_sim_naval_air::air_navy::navy_ops::sink_search_visible_submarines(
                w,
                &CORE_NAVAL_AIR_HOST,
                owner,
                observer,
                zone,
                hour,
                amount,
            );
        }
    }
}

pub(crate) mod sea_access {
    use crate::sea_route::SeaRoute;

    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
    use crate::sim::{CountryId, World};

    pub(crate) fn sea_edge_allowed(w: &World, owner: CountryId, a: u32, b: u32, army: bool) -> bool {
        aoww_sim_naval_air::sea_access::sea_edge_allowed(w, &CORE_NAVAL_AIR_HOST, owner, a, b, army)
    }

    pub(crate) fn convoy_route(w: &World, owner: CountryId, from: &[u32], to: &[u32], army: bool) -> Option<SeaRoute> {
        crate::sea_route::find_with(&w.st.map, from, to, |a, b| sea_edge_allowed(w, owner, a, b, army))
    }

    pub(crate) fn convoy_route_open(w: &World, owner: CountryId, route: &SeaRoute, army: bool) -> bool {
        aoww_sim_naval_air::sea_access::convoy_route_open(w, &CORE_NAVAL_AIR_HOST, owner, route, army)
    }

    pub(crate) fn invasion_sea_control(w: &World, owner: CountryId, route: &SeaRoute) -> bool {
        aoww_sim_naval_air::sea_access::invasion_sea_control(w, &CORE_NAVAL_AIR_HOST, owner, route)
    }
}

pub(crate) mod navy_character_traits {
    pub use aoww_sim_naval_air::navy_character_traits::{change_navy_leader_trait, navy_character_traits_valid, navy_leader_has_trait};
}

pub(crate) mod navy_leader_progress {
    pub use aoww_sim_naval_air::navy_leader_progress::{
        add_navy_leader_level, add_navy_leader_skill, navy_leader_level, navy_leader_progress_valid, navy_leader_stats,
        state_navy_leader_progress,
    };
}

pub(crate) mod navy_leader_recruit {
    use crate::sim::{CommandError, CountryId, World};
    use aoww_sim_naval_air::navy_leader_recruit::RecruitNavyLeaderError;

    pub(crate) fn recruit_navy_leader(w: &mut World, owner: CountryId) -> Result<u32, CommandError> {
        aoww_sim_naval_air::navy_leader_recruit::recruit_navy_leader(w, owner).map_err(|e| match e {
            RecruitNavyLeaderError::InvalidOwner(c) => CommandError::InvalidOwner(c),
            RecruitNavyLeaderError::Insufficient(m) => CommandError::Insufficient(m),
            RecruitNavyLeaderError::Invalid(m) => CommandError::Invalid(m),
        })
    }
}

pub(crate) mod navy_role_grants {
    pub use aoww_sim_naval_air::navy_role_grants::{
        add_explicit_navy_role, add_granted_navy_timed_trait, clear_navy_role_grants_for_characters, has_granted_navy_role,
        navy_role_grant_timers_valid, navy_role_grants_valid, next_granted_navy_timed_trait_hour, remove_granted_navy_timed_trait,
        state_navy_role_grant_timers, state_navy_role_grants, tick_granted_navy_timed_traits,
    };
}

pub(crate) mod navy_role_removals {
    use crate::sim::World;
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
    pub use aoww_sim_naval_air::navy_role_removals::{
        navy_role_removals_valid, reconcile_navy_removal_after_source_reset, state_navy_role_removals,
    };

    pub(crate) fn remove_only_navy_role(w: &mut World, character: u32) -> bool {
        aoww_sim_naval_air::navy_role_removals::remove_only_navy_role(w, &CORE_NAVAL_AIR_HOST, character)
    }
}
