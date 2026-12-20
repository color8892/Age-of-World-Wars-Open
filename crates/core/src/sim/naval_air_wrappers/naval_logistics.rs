pub mod naval_construction {
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;

    use crate::sim::{CountryId, World};

    pub use aoww_sim_naval_air::naval_construction::{
        NavalDesign, NavalEquipmentSnapshot, NavalHistoricalDesign, NavalNameReservation, NavalPortRepairPolicy, NavalWorkOrder,
    };

    pub fn naval_ship_repair_supplier(w: &World, ship: u64) -> Option<u16> {
        aoww_sim_naval_air::naval_construction::naval_ship_repair_supplier(w, &CORE_NAVAL_AIR_HOST, ship)
    }

    pub(in crate::sim) fn apply_instant_naval_equipment_rewards(world: &mut World, owner: CountryId) -> Result<(), String> {
        aoww_sim_naval_air::naval_construction::apply_instant_naval_equipment_rewards(world, &CORE_NAVAL_AIR_HOST, owner)
    }

    pub(in crate::sim) fn settle_naval_refit_port_captures(world: &mut World) {
        aoww_sim_naval_air::naval_construction::settle_naval_refit_port_captures(world, &CORE_NAVAL_AIR_HOST);
    }

    pub(in crate::sim) fn naval_resource_need(world: &World) -> Vec<[i32; crate::sim::res::N]> {
        aoww_sim_naval_air::naval_construction::naval_resource_need(world, &CORE_NAVAL_AIR_HOST)
    }

    #[cfg(feature = "test-support")]
    pub(in crate::sim) fn naval_work_day(w: &mut World, dockyards: &[i32]) -> Vec<(u32, i64)> {
        aoww_sim_naval_air::naval_construction::naval_work_day(w, &CORE_NAVAL_AIR_HOST, dockyards)
    }

    pub mod designs {
        #[cfg(feature = "test-support")]
        use crate::naval_ship_catalog::NavalDesignRecipe;
        use crate::naval_ship_catalog::ResolvedDesign;
        use crate::naval_ship_runtime::ShipInstance;
        use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
        use crate::sim::{Bin, CommandError, CountryId, World};
        use aoww_economy::naval_designs::{NavalDesign, NavalEquipmentSnapshot};
        use std::collections::BTreeMap;

        pub use aoww_sim_naval_air::naval_construction::designs::player_naval_design;

        pub fn set_naval_design_obsolete(w: &mut World, owner: CountryId, id: u32, obsolete: bool) -> Result<(), CommandError> {
            aoww_sim_naval_air::naval_construction::designs::set_naval_design_obsolete(w, owner, id, obsolete).map_err(CommandError::from)
        }

        pub fn resolve_naval_reference(w: &World, source: &str, hull: &str, variant: Option<&str>) -> Result<ResolvedDesign, CommandError> {
            aoww_sim_naval_air::naval_construction::designs::resolve_naval_reference(w, source, hull, variant).map_err(CommandError::from)
        }

        pub(in crate::sim) fn shared_service_design(
            w: &World,
            ship: &ShipInstance,
        ) -> Result<std::sync::Arc<ResolvedDesign>, CommandError> {
            aoww_sim_naval_air::naval_construction::designs::shared_service_design_with_host(w, Some(&CORE_NAVAL_AIR_HOST), ship)
                .map_err(CommandError::from)
        }

        pub fn resolve_naval_service_design(w: &World, ship: &ShipInstance) -> Result<ResolvedDesign, CommandError> {
            aoww_sim_naval_air::naval_construction::designs::resolve_naval_service_design_with_host(w, &CORE_NAVAL_AIR_HOST, ship)
                .map_err(CommandError::from)
        }

        pub fn preview_naval_design(
            w: &World,
            owner: CountryId,
            hull: &str,
            name: &str,
            source: Option<&str>,
            changes: &BTreeMap<String, String>,
            upgrade_changes: &BTreeMap<String, u32>,
            mio: Option<u32>,
        ) -> Result<(NavalDesign, ResolvedDesign, i32), CommandError> {
            aoww_sim_naval_air::naval_construction::designs::preview_naval_design(
                w,
                &CORE_NAVAL_AIR_HOST,
                owner,
                hull,
                name,
                source,
                changes,
                upgrade_changes,
                mio,
            )
            .map_err(CommandError::from)
        }

        pub fn create_naval_design(
            w: &mut World,
            owner: CountryId,
            hull: &str,
            name: &str,
            source: Option<&str>,
            changes: &BTreeMap<String, String>,
            upgrades: &BTreeMap<String, u32>,
            mio: Option<u32>,
        ) -> Result<(u32, i32), CommandError> {
            aoww_sim_naval_air::naval_construction::designs::create_naval_design(
                w,
                &CORE_NAVAL_AIR_HOST,
                owner,
                hull,
                name,
                source,
                changes,
                upgrades,
                mio,
            )
            .map_err(CommandError::from)
        }

        pub(in crate::sim) fn validate_naval_production_design(
            w: &World,
            owner: CountryId,
            hull: &str,
            variant: Option<&str>,
        ) -> Result<(), CommandError> {
            aoww_sim_naval_air::naval_construction::designs::validate_naval_production_design(w, &CORE_NAVAL_AIR_HOST, owner, hull, variant)
                .map_err(CommandError::from)
        }

        pub(in crate::sim) fn resolve_naval_license_version(
            w: &World,
            source: u16,
            hull: &str,
            version: Option<u32>,
            name: Option<&str>,
        ) -> Result<Option<String>, CommandError> {
            aoww_sim_naval_air::naval_construction::designs::resolve_naval_license_version(w, source, hull, version, name)
                .map_err(CommandError::from)
        }

        pub(in crate::sim) fn import_licensed_naval_design(
            w: &mut World,
            buyer: CountryId,
            name: &str,
            design: &ResolvedDesign,
            snapshot: &NavalEquipmentSnapshot,
        ) -> Result<u32, CommandError> {
            aoww_sim_naval_air::naval_construction::designs::import_licensed_naval_design(
                w,
                &CORE_NAVAL_AIR_HOST,
                buyer,
                name,
                design,
                snapshot,
            )
            .map_err(CommandError::from)
        }

        pub(in crate::sim) fn state_naval_designs(w: &mut World, b: &mut Bin) {
            aoww_sim_naval_air::naval_construction::designs::state_naval_designs(w, b);
        }

        #[cfg(feature = "test-support")]
        pub fn select_naval_reference_recipe(
            w: &World,
            source: &str,
            hull: &str,
            variant: Option<&str>,
        ) -> Result<NavalDesignRecipe, CommandError> {
            aoww_sim_naval_air::naval_construction::designs::select_naval_reference_recipe(
                w,
                Some(&CORE_NAVAL_AIR_HOST),
                source,
                hull,
                variant,
            )
            .map_err(CommandError::from)
        }
    }

    pub mod naming_history {
        use crate::naval_ship_catalog::ResolvedDesign;
        use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
        use crate::sim::{CountryId, World};
        use aoww_economy::naval_designs::NavalEquipmentSnapshot;

        pub use aoww_sim_naval_air::naval_construction::naming_history::{historical_naval_design, state_naval_history, state_naval_names};

        pub fn preview_naval_ship_name(w: &World, owner: CountryId, hull: &str, variant: Option<&str>) -> Result<String, String> {
            aoww_sim_naval_air::naval_construction::naming_history::preview_naval_ship_name(w, &CORE_NAVAL_AIR_HOST, owner, hull, variant)
        }

        pub fn frozen_naval_design_snapshot(
            w: &World,
            source: u16,
            hull: &str,
            variant: Option<&str>,
        ) -> Result<(ResolvedDesign, NavalEquipmentSnapshot), String> {
            aoww_sim_naval_air::naval_construction::naming_history::frozen_naval_design_snapshot(
                w,
                &CORE_NAVAL_AIR_HOST,
                source,
                hull,
                variant,
            )
        }

        pub(in crate::sim) fn initialize_naval_history(w: &mut World) {
            aoww_sim_naval_air::naval_construction::naming_history::initialize_naval_history(w, &CORE_NAVAL_AIR_HOST);
        }

        pub(crate) fn activate_pending_naval_history(w: &mut World, owner: CountryId) {
            aoww_sim_naval_air::naval_construction::naming_history::activate_pending_naval_history(w, &CORE_NAVAL_AIR_HOST, owner);
        }
    }

    pub mod work_orders {
        use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
        use crate::sim::{CommandError, CountryId, World};

        pub use aoww_sim_naval_air::naval_construction::work_orders::{
            NavalStrikeSync, naval_dockyard_counts, naval_mio_categories, naval_order_design, naval_order_resources, naval_repair_limit,
            state_naval_work,
        };

        pub fn set_naval_work_paused(w: &mut World, owner: CountryId, id: u64, paused: bool) -> Result<(), CommandError> {
            aoww_sim_naval_air::naval_construction::work_orders::set_naval_work_paused(w, owner, id, paused).map_err(CommandError::from)
        }

        pub fn set_naval_repair_limit(w: &mut World, owner: CountryId, limit: u32) -> Result<(), CommandError> {
            aoww_sim_naval_air::naval_construction::work_orders::set_naval_repair_limit(w, owner, limit).map_err(CommandError::from)
        }

        pub fn set_named_repair_paused(w: &mut World, owner: CountryId, ship: u64, paused: bool) -> Result<(), CommandError> {
            aoww_sim_naval_air::naval_construction::work_orders::set_named_repair_paused(w, owner, ship, paused).map_err(CommandError::from)
        }

        pub fn naval_port_capacity(w: &World, owner: CountryId, port: u32) -> u32 {
            aoww_sim_naval_air::naval_construction::work_orders::naval_port_capacity(w, &CORE_NAVAL_AIR_HOST, owner, port)
        }

        pub fn naval_design_choices(w: &World, owner: CountryId) -> Vec<(String, Option<String>, String, f32, u32)> {
            aoww_sim_naval_air::naval_construction::work_orders::naval_design_choices(w, &CORE_NAVAL_AIR_HOST, owner)
        }

        pub fn queue_named_ship(
            w: &mut World,
            owner: CountryId,
            hull: &str,
            variant: Option<&str>,
            name: &str,
            port: u32,
            dockyards: u32,
        ) -> Result<u64, CommandError> {
            aoww_sim_naval_air::naval_construction::work_orders::queue_named_ship(
                w,
                &CORE_NAVAL_AIR_HOST,
                owner,
                hull,
                variant,
                name,
                port,
                dockyards,
            )
            .map_err(CommandError::from)
        }

        pub fn queue_ship_refit(
            w: &mut World,
            owner: CountryId,
            ship: u64,
            hull: &str,
            variant: Option<&str>,
            dockyards: u32,
        ) -> Result<u64, CommandError> {
            aoww_sim_naval_air::naval_construction::work_orders::queue_ship_refit(
                w,
                &CORE_NAVAL_AIR_HOST,
                owner,
                ship,
                hull,
                variant,
                dockyards,
            )
            .map_err(CommandError::from)
        }

        pub fn cancel_naval_work(w: &mut World, owner: CountryId, id: u64) -> Result<(), CommandError> {
            aoww_sim_naval_air::naval_construction::work_orders::cancel_naval_work(w, &CORE_NAVAL_AIR_HOST, owner, id)
                .map_err(CommandError::from)
        }

        pub fn scuttle_naval_refit(w: &mut World, owner: CountryId, id: u64) -> Result<(), CommandError> {
            aoww_sim_naval_air::naval_construction::work_orders::scuttle_naval_refit(w, &CORE_NAVAL_AIR_HOST, owner, id)
                .map_err(CommandError::from)
        }

        pub fn set_naval_port_repair_policy(
            w: &mut World,
            owner: CountryId,
            port: u32,
            priority: u8,
            enabled: bool,
        ) -> Result<(), CommandError> {
            aoww_sim_naval_air::naval_construction::work_orders::set_naval_port_repair_policy(w, owner, port, priority, enabled)
                .map_err(CommandError::from)
        }

        #[cfg(feature = "test-support")]
        pub(crate) fn queue_named_ship_with_mio(
            world: &mut World,
            owner: CountryId,
            hull: &str,
            variant: Option<&str>,
            name: &str,
            port: u32,
            dockyards: u32,
            design_mio: Option<u32>,
            manufacturer: Option<u32>,
        ) -> Result<u64, CommandError> {
            aoww_sim_naval_air::naval_construction::work_orders::queue_named_ship_with_mio(
                world,
                &CORE_NAVAL_AIR_HOST,
                owner,
                hull,
                variant,
                name,
                port,
                dockyards,
                design_mio,
                manufacturer,
            )
            .map_err(CommandError::from)
        }

        #[cfg(feature = "test-support")]
        pub(crate) fn queue_ship_refit_with_mio(
            w: &mut World,
            owner: CountryId,
            ship: u64,
            hull: &str,
            variant: Option<&str>,
            dockyards: u32,
            design_mio: Option<u32>,
            manufacturer: Option<u32>,
        ) -> Result<u64, CommandError> {
            aoww_sim_naval_air::naval_construction::work_orders::queue_ship_refit_with_mio(
                w,
                &CORE_NAVAL_AIR_HOST,
                owner,
                ship,
                hull,
                variant,
                dockyards,
                design_mio,
                manufacturer,
            )
            .map_err(CommandError::from)
        }

        #[cfg(feature = "test-support")]
        pub(in crate::sim) fn resolve_naval_work_design(
            w: &World,
            owner: CountryId,
            hull: &str,
            variant: Option<&str>,
        ) -> Result<crate::naval_ship_catalog::ResolvedDesign, CommandError> {
            aoww_sim_naval_air::naval_construction::work_orders::resolve_naval_work_design(w, &CORE_NAVAL_AIR_HOST, owner, hull, variant)
                .map_err(CommandError::from)
        }
    }
}

pub mod sea_supply {
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
    use crate::sim::{Bin, World};
    use std::collections::BTreeMap;

    #[cfg(feature = "test-support")]
    pub use aoww_sim_naval_air::sea_supply::FundedSeaSupplyRoute;
    pub(in crate::sim) use aoww_sim_naval_air::sea_supply::retire_inactive_shipments;
    pub use aoww_sim_naval_air::sea_supply::{SeaSupplyFunding, supply_edge_capacity100};

    pub(in crate::sim) fn allied_port_allowances(w: &World) -> BTreeMap<(u16, u32), u32> {
        aoww_sim_naval_air::sea_supply::allied_port_allowances(w, &CORE_NAVAL_AIR_HOST)
    }

    pub(in crate::sim) fn prepare_sea_supply(world: &mut World) {
        aoww_sim_naval_air::sea_supply::prepare_sea_supply(world, &CORE_NAVAL_AIR_HOST);
    }

    pub(in crate::sim) fn funded_sea_supply(w: &World, domestic: &crate::sim::supply::GroundSupplyPlan) -> SeaSupplyFunding {
        aoww_sim_naval_air::sea_supply::funded_sea_supply(w, &CORE_NAVAL_AIR_HOST, domestic)
    }

    pub(in crate::sim) fn sea_supply_deliveries(w: &World) -> Vec<(u16, u32, u32)> {
        aoww_sim_naval_air::sea_supply::sea_supply_deliveries(w, &CORE_NAVAL_AIR_HOST)
    }

    pub(in crate::sim) fn deliver_sea_supply_to_hubs(w: &mut World) {
        aoww_sim_naval_air::sea_supply::deliver_sea_supply_to_hubs(w, &CORE_NAVAL_AIR_HOST);
    }

    pub(in crate::sim) fn deliver_sea_supply_projection(w: &mut World, deliveries: &[(u16, u32, u32)]) {
        aoww_sim_naval_air::sea_supply::deliver_sea_supply_projection(w, &CORE_NAVAL_AIR_HOST, deliveries);
    }

    pub(in crate::sim) fn state_sea_supply(w: &mut World, b: &mut Bin) {
        aoww_sim_naval_air::sea_supply::state_sea_supply(w, b);
    }
}

pub(crate) mod port_strike {
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
    use crate::sim::{CountryId, World};

    #[cfg(any(test, feature = "test-support"))]
    pub(in crate::sim) fn ship_strike_profile(w: &World, ship: &crate::naval_ship_runtime::ShipInstance) -> (f64, f64) {
        aoww_sim_naval_air::port_strike::ship_strike_profile(w, &CORE_NAVAL_AIR_HOST, ship)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(in crate::sim) fn ship_air_damage_reduction(w: &World, own: f64, fleet: f64) -> f64 {
        aoww_sim_naval_air::port_strike::ship_air_damage_reduction(w, own, fleet)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(in crate::sim) fn ships_at_sea_in(w: &World, owner: CountryId, zone: usize) -> (Vec<(u64, f32)>, Option<usize>) {
        aoww_sim_naval_air::port_strike::ships_at_sea_in(w, &CORE_NAVAL_AIR_HOST, owner, zone)
    }

    pub(in crate::sim) fn naval_strike(world: &mut World, zone: usize, owner: CountryId, attackers: i32) {
        aoww_sim_naval_air::port_strike::naval_strike(world, &CORE_NAVAL_AIR_HOST, zone, owner, attackers);
    }

    pub(in crate::sim) fn port_strike(w: &mut World, zone: usize, owner: CountryId, attackers: i32, zone_states: &[usize]) {
        aoww_sim_naval_air::port_strike::port_strike(w, &CORE_NAVAL_AIR_HOST, zone, owner, attackers, zone_states);
    }
}
