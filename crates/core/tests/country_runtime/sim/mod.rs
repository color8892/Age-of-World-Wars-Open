pub use aoww_core::sim::*;
mod cloud_desktop_tests;
pub mod combat_intel {
    mod tests;
}
pub mod cosmetic_tags {
    mod tests;
}
mod current_multisystem_tests;
mod historical_project_start_tests;
pub mod national_politics {
    mod selection_tests;
    mod tests;
}
mod native_tech_aggregate_tests;
mod native_technology_levels_tests;
mod non_aggression_tests;
pub mod occupation_threshold_refresh {
    mod guard_tests;
}
pub mod offsite_buildings {
    mod tests;
}
mod parallel_projects_tests;
pub mod peace {
    pub mod lifecycle {
        mod hook_tests;
    }
}
pub mod politics_wrappers {
    pub mod decisions_leaders {
        pub mod character_traits {
            mod tests;
        }
        pub mod decision_lifecycle {
            mod tests;
        }
        pub mod targeted_decision_frontend {
            mod offer_index_cache_tests;
        }
        pub mod targeted_decisions {
            mod allowed_cache_tests;
        }
    }
    pub mod diplomacy_civil {
        pub mod civil_war {
            mod aircraft;
            mod train_transition_tests;
        }
        pub mod relation_modifiers {
            mod flow_tests;
        }
    }
    pub mod factions_war {
        pub mod faction_doctrine_sharing {
            mod tests;
        }
        pub mod faction_membership {
            mod tests;
        }
        pub mod player_journal {
            mod tests;
        }
    }
    pub mod leaders_projects {
        pub mod doctrine_progress {
            mod ai_doctrine_tests;
        }
        pub mod leader_role_expiry {
            mod tests;
        }
        pub mod leader_traits {
            mod national_leaders_tests;
            mod tests;
        }
        pub mod leaders {
            mod tests;
        }
        pub mod subject_levels {
            mod tests;
        }
    }
    pub mod occupation_peace {
        pub mod occupation {
            mod named_garrison_tests;
            mod target_tests;
        }
        pub mod peace_contribution {
            mod contribution_tests;
        }
    }
}
mod production_need_tests;
mod reliability_tests;
pub mod rules {
    mod tests;
}
mod save_mutation_tests;
mod selectable_mission_tests;
mod special_forces_tests;
mod state_events_tests;
pub mod stress {
    mod stress_tests;
}
mod tech_country_mods_tests;
pub mod timed_leader_traits {
    mod tests;
}

pub mod world_country {
    pub use aoww_core::sim::world_country::*;
    mod weekly_manpower_cache_tests;
}
