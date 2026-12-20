pub use aoww_core::sim::*;
mod ai_naval_tests;
pub mod ai_wrappers {
    pub mod ai_build {
        mod tests_host;
        mod unit_tests;
    }
    pub mod ai_naval {
        mod allied_presence_tests;
    }
}
mod air_invasion_tests;
mod air_supply_tests;
pub mod air_support_cache {
    mod tests;
}
pub mod aircraft_service {
    pub mod operations {
        mod integration_tests;
    }
}
pub mod naval_air_wrappers {
    pub mod air_core {
        pub mod air_combat {
            mod adapter_tests;
        }
        pub mod air_war_score {
            mod tests;
        }
        pub mod air_wing_names {
            mod tests;
        }
    }
    pub mod air_designs {
        pub mod aircraft_designs {
            mod tests;
        }
    }
    pub mod air_ops {
        pub mod training_missions {
            mod tests;
        }
    }
    pub mod naval_carrier_air {
        pub mod air_navy {
            mod search_submarine_war_score_tests;
        }
        pub mod navy_leader_progress {
            mod skill_cap_tests;
            mod tests;
        }
    }
    pub mod naval_fleets {
        pub mod naval_assessment {
            mod tests;
        }
    }
    pub mod naval_logistics {
        pub mod naval_construction {
            mod dlc_on_demand_tests;
        }
        pub mod port_strike {
            mod physical_target_tests_host;
        }
    }
    pub mod naval_ops {
        pub mod naval_physical_ports {
            mod tests;
        }
        pub mod naval_transfer_voyages {
            mod geometry_tests;
        }
    }
}
mod naval_shore_combat_tests;
mod navy_leader_integration_tests;
mod navy_role_grants_tests;
mod navy_role_legacy_tests;
mod navy_role_removals_tests;
