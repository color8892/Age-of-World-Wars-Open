pub mod naval_admiral_skills {
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
    use crate::sim::{CountryId, World};

    pub use aoww_sim_naval_air::naval_admiral_skills::NavalAdmiralSkillModifiers;

    pub fn naval_parent_skill_modifiers(w: &World, owner: CountryId, parent: u32) -> NavalAdmiralSkillModifiers {
        aoww_sim_naval_air::naval_admiral_skills::naval_parent_skill_modifiers(w, &CORE_NAVAL_AIR_HOST, owner, parent)
    }
}

pub mod naval_admiral_traits {
    #[cfg(feature = "test-support")]
    use crate::sim::World;
    #[cfg(feature = "test-support")]
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
    #[cfg(feature = "test-support")]
    use std::collections::BTreeMap;

    pub use aoww_sim_naval_air::naval_admiral_traits::{NavalAdmiralTraitModifiers, naval_parent_trait_modifiers};

    #[cfg(feature = "test-support")]
    pub(crate) fn naval_ship_trait_modifiers(w: &World, ship: u64) -> BTreeMap<String, f32> {
        aoww_sim_naval_air::naval_admiral_traits::naval_ship_trait_modifiers(w, &CORE_NAVAL_AIR_HOST, ship)
    }
}

pub mod carrier_sortie_modifiers {
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
    use crate::sim::{AirWingType, CountryId, World};

    pub use aoww_sim_naval_air::carrier_sortie_modifiers::CarrierSortieModifiers;

    pub fn carrier_sortie_modifiers(w: &World, owner: CountryId, ship: u64, kind: AirWingType) -> Option<CarrierSortieModifiers> {
        aoww_sim_naval_air::carrier_sortie_modifiers::carrier_sortie_modifiers(w, &CORE_NAVAL_AIR_HOST, owner, ship, kind)
    }
}

pub mod carrier_platforms {
    use crate::sim::World;
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;

    pub fn mega_carrier_platform(w: &World, ship: u64) -> bool {
        aoww_sim_naval_air::carrier_platforms::mega_carrier_platform(w, &CORE_NAVAL_AIR_HOST, ship)
    }

    pub(crate) fn carrier_model_allowed_on(world: &World, ship: u64, model: u32) -> bool {
        aoww_sim_naval_air::carrier_platforms::carrier_model_allowed_on(world, &CORE_NAVAL_AIR_HOST, ship, model)
    }
}

pub mod naval_physical_ports {
    use crate::sim::{Fleet, World};

    pub use aoww_sim_naval_air::naval_physical_ports::named_ship_physical_port;

    pub(crate) fn fleet_task_force_physical_port(w: &World, f: &Fleet) -> Option<u32> {
        aoww_sim_naval_air::naval_physical_ports::fleet_task_force_physical_port(w, f)
    }
}

pub(crate) mod naval_search_runtime {
    pub(crate) use aoww_sim_naval_air::naval_search_runtime::{ContactQuality, SearchHourInput};
}

pub mod naval_organization {
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
    use crate::sim::{Bin, CommandError, CountryId, World};
    pub use aoww_sim_naval_air::naval_organization::{NavalOrganization, NavalParentFleet, valid_name};

    pub fn naval_parent_fleets(w: &World, owner: CountryId) -> Vec<&NavalParentFleet> {
        aoww_sim_naval_air::naval_organization::naval_parent_fleets(w, owner)
    }

    pub fn naval_taskforce_parent(w: &World, taskforce: u32) -> Option<u32> {
        aoww_sim_naval_air::naval_organization::naval_taskforce_parent(w, taskforce)
    }

    pub fn naval_parent_hierarchy_known(w: &World, owner: CountryId) -> bool {
        aoww_sim_naval_air::naval_organization::naval_parent_hierarchy_known(w, owner)
    }

    pub fn naval_parent_admiral_candidates(w: &World, owner: CountryId) -> Vec<u32> {
        aoww_sim_naval_air::naval_organization::naval_parent_admiral_candidates(w, &CORE_NAVAL_AIR_HOST, owner)
    }

    pub fn check_create_parent_fleet(w: &World, owner: CountryId, name: &str, taskforces: &[u32]) -> Result<(), CommandError> {
        aoww_sim_naval_air::naval_organization::check_create_parent_fleet(w, owner, name, taskforces).map_err(CommandError::from)
    }

    pub fn create_parent_fleet(w: &mut World, owner: CountryId, name: &str, taskforces: &[u32]) -> Result<u32, CommandError> {
        aoww_sim_naval_air::naval_organization::create_parent_fleet(w, owner, name, taskforces).map_err(CommandError::from)
    }

    pub fn check_rename_parent_fleet(w: &World, owner: CountryId, parent: u32, name: &str) -> Result<(), CommandError> {
        aoww_sim_naval_air::naval_organization::check_rename_parent_fleet(w, owner, parent, name).map_err(CommandError::from)
    }

    pub fn check_reassign_parent_fleet(w: &World, owner: CountryId, parent: u32, taskforces: &[u32]) -> Result<(), CommandError> {
        aoww_sim_naval_air::naval_organization::check_reassign_parent_fleet(w, owner, parent, taskforces).map_err(CommandError::from)
    }

    pub fn check_set_parent_fleet_admiral(w: &World, owner: CountryId, parent: u32, admiral: Option<u32>) -> Result<(), CommandError> {
        aoww_sim_naval_air::naval_organization::check_set_parent_fleet_admiral(w, &CORE_NAVAL_AIR_HOST, owner, parent, admiral)
            .map_err(CommandError::from)
    }

    pub fn set_parent_fleet_admiral(w: &mut World, owner: CountryId, parent: u32, admiral: Option<u32>) -> Result<(), CommandError> {
        aoww_sim_naval_air::naval_organization::set_parent_fleet_admiral(w, &CORE_NAVAL_AIR_HOST, owner, parent, admiral)
            .map_err(CommandError::from)
    }

    pub fn check_remove_parent_fleet(w: &World, owner: CountryId, parent: u32) -> Result<(), CommandError> {
        aoww_sim_naval_air::naval_organization::check_remove_parent_fleet(w, owner, parent).map_err(CommandError::from)
    }

    pub(crate) fn rename_parent_fleet(w: &mut World, owner: CountryId, parent: u32, name: &str) -> Result<(), CommandError> {
        aoww_sim_naval_air::naval_organization::rename_parent_fleet(w, owner, parent, name).map_err(CommandError::from)
    }

    pub(crate) fn reassign_parent_fleet(w: &mut World, owner: CountryId, parent: u32, taskforces: &[u32]) -> Result<(), CommandError> {
        aoww_sim_naval_air::naval_organization::reassign_parent_fleet(w, owner, parent, taskforces).map_err(CommandError::from)
    }

    pub(crate) fn remove_parent_fleet(w: &mut World, owner: CountryId, parent: u32) -> Result<(), CommandError> {
        aoww_sim_naval_air::naval_organization::remove_parent_fleet(w, owner, parent).map_err(CommandError::from)
    }

    pub(crate) fn reconcile_naval_organization(w: &mut World) {
        aoww_sim_naval_air::naval_organization::reconcile_naval_organization(w);
    }

    pub(crate) fn clear_naval_organization_country(w: &mut World, owner: CountryId) {
        aoww_sim_naval_air::naval_organization::clear_naval_organization_country(w, owner);
    }

    pub(crate) fn state_naval_organization(w: &mut World, b: &mut Bin) {
        let mut state = if b.writing() { w.naval.organization.clone() } else { NavalOrganization::default() };
        #[cfg(any(test, feature = "test-support"))]
        let start = b.schema_position();
        b.item(&mut state);
        #[cfg(any(test, feature = "test-support"))]
        b.record_schema_extension(start, "native parent fleet organization");
        aoww_sim_naval_air::naval_organization::validate_and_apply_naval_organization(w, b, state);
    }
}

pub mod naval_hold {
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
    use crate::sim::{Bin, CommandError, CountryId, World};

    pub fn fleet_hold_order_check(w: &World, owner: CountryId, id: u32, stay: bool) -> Result<(), CommandError> {
        aoww_sim_naval_air::naval_hold::fleet_hold_order_check(w, &CORE_NAVAL_AIR_HOST, owner, id, stay).map_err(CommandError::from)
    }

    pub(crate) fn set_fleet_hold(w: &mut World, owner: CountryId, id: u32, stay: bool) -> Result<(), CommandError> {
        aoww_sim_naval_air::naval_hold::set_fleet_hold(w, &CORE_NAVAL_AIR_HOST, owner, id, stay).map_err(CommandError::from)
    }

    pub(crate) fn cancel_fleet_hold_order(w: &mut World, id: u32) {
        aoww_sim_naval_air::naval_hold::cancel_fleet_hold_order(w, id);
    }

    pub(crate) fn validate_naval_hold_orders(w: &World) -> bool {
        aoww_sim_naval_air::naval_hold::validate_naval_hold_orders(w)
    }

    pub(crate) fn state_naval_hold_orders(world: &mut World, b: &mut Bin) {
        aoww_sim_naval_air::naval_hold::state_naval_hold_orders(world, b);
    }
}

pub mod naval_engagement_policy {
    #[cfg(feature = "test-support")]
    use crate::naval_ship_runtime::ShipId;

    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
    use crate::sim::{Bin, CommandError, CountryId, World};
    pub use aoww_sim_naval_air::naval_engagement_policy::FleetEngagementPolicy;

    pub fn fleet_aggression_check(w: &World, owner: CountryId, fleet: u32, level: u8) -> Result<(), CommandError> {
        aoww_sim_naval_air::naval_engagement_policy::fleet_aggression_check(w, &CORE_NAVAL_AIR_HOST, owner, fleet, level)
            .map_err(CommandError::from)
    }

    pub fn fleet_aggression(w: &World, fleet: u32) -> Option<u8> {
        aoww_sim_naval_air::naval_engagement_policy::fleet_aggression(w, fleet)
    }

    pub fn fleet_combat_readiness(w: &World, fleet: u32) -> Result<(), String> {
        aoww_sim_naval_air::naval_engagement_policy::fleet_combat_readiness(w, &CORE_NAVAL_AIR_HOST, fleet)
    }

    pub(crate) fn set_fleet_aggression(w: &mut World, owner: CountryId, fleet: u32, level: u8) -> Result<(), CommandError> {
        aoww_sim_naval_air::naval_engagement_policy::set_fleet_aggression(w, &CORE_NAVAL_AIR_HOST, owner, fleet, level)
            .map_err(CommandError::from)
    }

    #[cfg(feature = "test-support")]
    pub(crate) fn naval_submarine_escape_trigger(
        w: &World,
        ship: ShipId,
        own: &[crate::naval_ship_combat::CombatShip],
        _enemy: &[crate::naval_ship_combat::CombatShip],
    ) -> bool {
        let zone = crate::sim::naval_air_recon::naval_recon_ship_zone(w, ship.0).unwrap_or(0);
        let hour = w.event_queue.script_military_hour.or(w.naval.search_runtime.last_hour).unwrap_or(w.day as u64 * 24);
        naval_submarine_escape_trigger_at(w, ship, own, zone, hour)
    }

    #[cfg(feature = "test-support")]
    pub(crate) fn naval_submarine_escape_trigger_at(
        w: &World,
        ship: ShipId,
        own: &[crate::naval_ship_combat::CombatShip],
        zone: u16,
        hour: u64,
    ) -> bool {
        aoww_sim_naval_air::naval_engagement_policy::naval_submarine_escape_trigger_at(w, &CORE_NAVAL_AIR_HOST, ship, own, zone, hour)
    }

    pub(crate) fn state_naval_engagement_policies(w: &mut World, b: &mut Bin) {
        aoww_sim_naval_air::naval_engagement_policy::state_naval_engagement_policies(w, b);
    }
}

pub mod naval_shore {
    use crate::sim::World;
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
    pub use aoww_sim_naval_air::naval_shore::{NavalShoreSnapshot, NavalShoreSource};

    pub fn naval_shore_snapshot(w: &World, hour: u64) -> NavalShoreSnapshot {
        aoww_sim_naval_air::naval_shore::naval_shore_snapshot(w, &CORE_NAVAL_AIR_HOST, hour)
    }

    pub(crate) fn naval_shore_snapshot_coastal(w: &World, hour: u64) -> NavalShoreSnapshot {
        aoww_sim_naval_air::naval_shore::naval_shore_snapshot_coastal(w, &CORE_NAVAL_AIR_HOST, hour)
    }

    pub(crate) fn naval_shore_hourly_work(w: &World) -> bool {
        aoww_sim_naval_air::naval_shore::naval_shore_hourly_work(w)
    }
}

pub mod naval_air_recon {
    #[cfg(any(test, feature = "test-support"))]
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
    use crate::sim::{Bin, World};

    pub use aoww_sim_naval_air::naval_air_recon::NavalReconSpot;

    pub fn naval_recon_quality(w: &World, r: &NavalReconSpot, hour: u64) -> f64 {
        aoww_sim_naval_air::naval_air_recon::naval_recon_quality(w, r, hour)
    }

    #[cfg(feature = "test-support")]
    pub(crate) fn naval_recon_ship_zone(w: &World, id: u64) -> Option<u16> {
        aoww_sim_naval_air::naval_air_recon::naval_recon_ship_zone(w, &CORE_NAVAL_AIR_HOST, id)
    }

    pub(crate) fn naval_hourly_work(world: &World) -> bool {
        aoww_sim_naval_air::naval_air_recon::naval_hourly_work(world)
    }

    pub(crate) fn state_naval_air_recon(w: &mut World, b: &mut Bin) {
        aoww_sim_naval_air::naval_air_recon::state_naval_air_recon(w, b);
    }
}

pub mod naval_transfer_commands {
    use crate::sim::CommandError;
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
    use crate::sim::{CountryId, World};

    pub fn named_ship_manual_transfer_available(w: &World, owner: CountryId, ship: u64) -> Result<(), CommandError> {
        aoww_sim_naval_air::naval_transfer_commands::named_ship_manual_transfer_available(w, &CORE_NAVAL_AIR_HOST, owner, ship)
            .map_err(CommandError::from)
    }
}

pub mod naval_refit_voyages {
    use crate::sim::World;
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
    pub use aoww_sim_naval_air::naval_refit_voyages::{
        NavalRefitVoyage, finish_naval_refit_voyage, refit_fleet_locked, state_naval_refit_voyages, validate_naval_refit_voyages,
    };

    pub(crate) fn naval_refit_movement_intent(w: &World, engine: u32) -> bool {
        aoww_sim_naval_air::naval_refit_voyages::naval_refit_movement_intent(w, &CORE_NAVAL_AIR_HOST, engine)
    }

    pub(crate) fn prune_naval_refit_voyages(world: &mut World) {
        aoww_sim_naval_air::naval_refit_voyages::prune_naval_refit_voyages(world);
    }
}

pub mod naval_transfer_voyages {
    #[cfg(any(test, feature = "test-support"))]
    use crate::sim::CountryId;
    #[cfg(any(test, feature = "test-support"))]
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
    use crate::sim::{Bin, World};
    pub use aoww_sim_naval_air::naval_transfer_voyages::{
        NavalTransferPosition, NavalTransferVoyage, naval_transfer_positions_equal, naval_transfer_transit_zone,
        prune_naval_transfer_voyages,
    };

    pub use aoww_sim_naval_air::naval_transfer_voyages::naval_transfer_position;

    #[cfg(any(test, feature = "test-support"))]
    pub fn transfer_route_to(w: &World, owner: CountryId, from: u32, target: &NavalTransferPosition) -> Option<Vec<u32>> {
        aoww_sim_naval_air::naval_transfer_voyages::transfer_route_to(w, &CORE_NAVAL_AIR_HOST, owner, from, target)
    }

    pub(crate) fn validate_naval_transfer_voyages(w: &World) -> bool {
        aoww_sim_naval_air::naval_transfer_voyages::validate_naval_transfer_voyages(w)
    }

    pub(crate) fn state_naval_transfer_voyages(w: &mut World, b: &mut Bin) {
        aoww_sim_naval_air::naval_transfer_voyages::state_naval_transfer_voyages(w, b);
    }
}

pub mod naval_repair_return {
    use crate::sim::CommandError;
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
    use crate::sim::{Bin, CountryId, World};

    pub use aoww_sim_naval_air::naval_repair_return::{
        FleetRepairPolicy, NavalRepairReturn, naval_repair_transit_zone, prune_naval_repair_returns,
    };

    pub fn set_fleet_repair_policy(w: &mut World, owner: CountryId, fleet: u32, priority: u8, split: bool) -> Result<(), CommandError> {
        aoww_sim_naval_air::naval_repair_return::set_fleet_repair_policy(w, owner, fleet, priority, split).map_err(CommandError::from)
    }

    pub fn naval_support_recovery_refusal(w: &World, id: u64) -> Option<&'static str> {
        aoww_sim_naval_air::naval_repair_return::naval_support_recovery_refusal(w, &CORE_NAVAL_AIR_HOST, id)
    }

    pub(crate) fn state_naval_repair_returns(w: &mut World, b: &mut Bin) {
        aoww_sim_naval_air::naval_repair_return::state_naval_repair_returns(w, b);
    }
}

pub(crate) mod naval_navigation {
    use crate::sim::World;
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
    pub use aoww_sim_naval_air::naval_navigation::{naval_fleet_province, naval_order_zone, reconcile_naval_navigation};

    pub(crate) fn naval_effective_ship_speed(w: &World, id: u64, province: u32) -> f64 {
        aoww_sim_naval_air::naval_navigation::naval_effective_ship_speed(w, &CORE_NAVAL_AIR_HOST, id, province)
    }

    pub(crate) fn validate_naval_navigation_runtime(w: &World) -> bool {
        aoww_sim_naval_air::naval_navigation::validate_naval_navigation_runtime(w)
    }
}
