pub use aoww_core::sim::*;
mod army_units_tests;
pub mod land_wrappers {
    pub mod army_ops {
        pub mod army_hq {
            mod tests_host;
        }
        pub mod land_tactics {
            mod tests_host;
        }
    }
    pub mod doctrine_training {
        pub mod armor_allocation {
            mod tests_host;
        }
        pub mod volunteers {
            mod tests_host;
        }
    }
    pub mod fuel_combat {
        pub mod combat {
            mod peace_damage_regression_host;
        }
        pub mod unit_fuel {
            mod unit_fuel_requests_parallel_tests;
        }
    }
    pub mod templates_spirits {
        pub mod division_template {
            mod tests_host;
        }
        pub mod support_companies {
            mod tests_host;
        }
        pub mod template_locks {
            mod tests;
        }
        pub mod theatres {
            mod tests_host;
        }
    }
}
mod light_tank_recon_tests;
mod military_acceptance_tests;
mod reserves_tests;
mod tank_role_integration_tests;
mod tank_role_save_tests;
pub mod template_layout {
    mod tests;
}
pub mod template_support {
    mod tests;
}
pub mod template_terrain {
    mod tests;
}
mod transport_planes_tests;
pub mod world_recruitment {
    mod role_tests;
}
