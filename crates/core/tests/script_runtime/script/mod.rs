pub use aoww_core::script::*;
pub mod army_rewards {
    mod tests;
}
mod array_runtime_tests;
mod audit_gap_tests;
pub mod conditions_extra {
    mod tests;
}
mod event_flow_tests;
pub mod event_sources {
    mod tests;
}
pub mod event_timing {
    mod tests;
}
pub mod loops {
    mod tests;
}
mod navy_leaders_native_tests;
pub mod occupation_thresholds {
    mod tests;
}
pub mod peace_context {
    mod country_scope_tests;
    mod state_scope_tests;
}
mod state_transfer_tests;
pub mod variables {
    pub mod raw_variables {
        mod tests;
    }
}

mod scorers;
