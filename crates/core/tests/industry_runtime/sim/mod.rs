pub use aoww_core::sim::*;
mod coal_trade_tests;
pub mod world_hourly_prep {
    mod tests;
}
pub mod economy_wrappers {
    pub mod equipment {
        mod equipment_conversion;
        pub mod equipment_combat {
            mod tests;
        }
        pub mod equipment_movement {
            mod tests;
        }
    }
    pub mod market_lend_lease {
        pub mod market {
            mod tests;
        }
        pub mod market_models {
            mod tests;
        }
    }
    pub mod runtime_buildings {
        pub mod catalog_buildings {
            mod tests;
        }
        pub mod production {
            mod tests_host;
        }
        pub mod supply_fairness {
            mod tests_host;
        }
    }
}
mod lend_lease_experience_integration_tests;
mod production_admission_tests;
pub mod supply {
    mod hourly_demand_tests_host;
}
