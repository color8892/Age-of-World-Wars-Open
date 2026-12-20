#[path = "../dynamic_country_reset.rs"]
pub(crate) mod dynamic_country_reset;

pub(crate) mod opinion_amounts {
    #[allow(unused_imports)]
    pub use aoww_sim_politics::opinion_amounts::*;
}

pub(crate) mod opinion_modifiers {
    use crate::sim::World;
    use crate::sim::politics_host::CORE_POLITICS_HOST;
    #[allow(unused_imports)]
    pub use aoww_sim_politics::opinion_modifiers::{
        change_opinion_modifier, checked_script_opinion_milli, has_script_opinion_modifier, ruling_party_opinion_modifier, script_opinion,
        script_opinion_milli, script_opinion_modifier_milli, script_trade_opinion, state_opinion_modifiers, tick_opinion_expiry,
    };

    #[allow(dead_code)]
    pub(crate) fn diplomatic_opinion_milli(w: &World, from: u16, to: u16) -> Option<i64> {
        aoww_sim_politics::opinion_modifiers::diplomatic_opinion_milli(w, &CORE_POLITICS_HOST, from, to)
    }

    #[allow(dead_code)]
    pub(crate) fn trade_opinion_milli(w: &World, from: u16, to: u16) -> Option<i64> {
        aoww_sim_politics::opinion_modifiers::trade_opinion_milli(w, &CORE_POLITICS_HOST, from, to)
    }
}

pub(crate) mod relation_modifiers {
    use crate::sim::politics_host::CORE_POLITICS_HOST;
    use crate::sim::{CountryId, World};
    #[allow(unused_imports)]
    pub use aoww_sim_politics::relation_modifiers::{change_relation_modifier, state_relation_modifiers};

    #[allow(dead_code)]
    pub(crate) fn relation_license_modifier(w: &World, owner: CountryId, target: u16, key: &str) -> Option<f64> {
        aoww_sim_politics::relation_modifiers::relation_license_modifier(w, &CORE_POLITICS_HOST, owner, target, key)
    }

    #[allow(dead_code)]
    pub(crate) fn relation_license_modifier_raw(w: &World, owner: CountryId, target: CountryId, key: &str) -> Option<i64> {
        aoww_sim_politics::relation_modifiers::relation_license_modifier_raw(w, &CORE_POLITICS_HOST, owner, target, key)
    }

    #[allow(dead_code)]
    pub(crate) fn has_relation_modifier(w: &World, owner: CountryId, target: u16, id: &str) -> Option<bool> {
        aoww_sim_politics::relation_modifiers::has_relation_modifier(w, &CORE_POLITICS_HOST, owner, target, id)
    }
}

pub mod relations {
    use crate::sim::World;
    use crate::sim::politics_host::CORE_POLITICS_HOST;
    #[allow(unused_imports)]
    pub use aoww_sim_politics::relations::{
        RelationsError, can_start_improving_relations, improve_relations_daily_cost, is_improving_relations, relation_gain_milli,
        relations_opinion_milli, remember_leased_ic, reset_relations_of, start_improving_relations, state_relations,
        stop_improving_relations, tick_relations,
    };

    #[allow(dead_code)]
    pub(in crate::sim) fn tick_license_replies(w: &mut World) {
        aoww_sim_politics::relations::tick_license_replies(w, &CORE_POLITICS_HOST)
    }
}

pub mod non_aggression {
    use crate::sim::politics_host::CORE_POLITICS_HOST;
    use crate::sim::{CountryId, World};
    #[allow(unused_imports)]
    pub use aoww_sim_politics::non_aggression::{
        NapBreakRefusal, add_months, dissolve_non_aggression, months_between, non_aggression_signed,
    };

    #[allow(dead_code)]
    pub fn sign_non_aggression(w: &mut World, a: u16, b: u16) -> bool {
        aoww_sim_politics::non_aggression::sign_non_aggression(w, a, b)
    }

    #[allow(dead_code)]
    pub fn can_break_non_aggression(w: &World, a: u16, b: u16) -> Result<(), NapBreakRefusal> {
        aoww_sim_politics::non_aggression::can_break_non_aggression(w, &CORE_POLITICS_HOST, a, b)
    }

    #[allow(dead_code)]
    pub(crate) fn border_forces(w: &World, a: u16, b: u16) -> (i64, i64, bool) {
        aoww_sim_politics::non_aggression::border_forces(w, &CORE_POLITICS_HOST, a, b)
    }

    #[allow(dead_code)]
    pub(crate) fn break_non_aggression(w: &mut World, owner: CountryId, target: u16) {
        aoww_sim_politics::non_aggression::break_non_aggression(w, &CORE_POLITICS_HOST, owner, target)
    }

    #[allow(dead_code)]
    pub(crate) fn set_diplomatic_relation(w: &mut World, country: CountryId, target: u16, relation: &str, active: bool) -> bool {
        aoww_sim_politics::non_aggression::set_diplomatic_relation(w, country, target, relation, active)
    }
}

pub(crate) mod civil_war {
    use crate::pdx::Script;
    use crate::sim::World;
    use crate::sim::politics_host::CORE_POLITICS_HOST;
    #[allow(unused_imports)]
    pub use aoww_sim_politics::civil_war::{
        CivilWar, civil_war_between, clear_dynamic_reservation_country, dynamic_reservations_valid, end_subject_script_wars,
        free_dynamic_country, in_civil_war, is_dynamic_tag, original_tag_of, reserve_dynamic_country, set_civil_war_target,
        state_dynamic_reservations,
    };

    #[allow(dead_code)]
    pub(crate) fn make_dynamic_country(w: &mut World, c: u16, original: u16, like: Option<u16>) {
        aoww_sim_politics::civil_war::make_dynamic_country(w, &CORE_POLITICS_HOST, c, original, like)
    }

    #[allow(dead_code)]
    pub(crate) fn create_dynamic_country_effect(
        w: &mut World,
        block: &Script,
        original: Option<u16>,
        copy_tag: Option<u16>,
    ) -> Option<u16> {
        aoww_sim_politics::civil_war::create_dynamic_country_effect(w, &CORE_POLITICS_HOST, block, original, copy_tag)
    }

    #[allow(dead_code)]
    pub(crate) fn start_civil_war(w: &mut World, parent: u16, block: &Script) -> Option<u16> {
        aoww_sim_politics::civil_war::start_civil_war(w, &CORE_POLITICS_HOST, parent, block)
    }

    #[allow(dead_code)]
    pub(crate) fn tick_civil_wars(world: &mut World) {
        aoww_sim_politics::civil_war::tick_civil_wars(world, &CORE_POLITICS_HOST)
    }

    #[cfg(any(test, feature = "test-support"))]
    #[allow(dead_code)]
    pub(crate) fn declare_script_civil_war(w: &mut World, a: u16, b: u16) -> bool {
        aoww_sim_politics::civil_war::declare_script_civil_war(w, &CORE_POLITICS_HOST, a, b)
    }

    #[allow(dead_code)]
    pub(crate) fn declare_script_civil_war_with_generator(w: &mut World, a: u16, b: u16, generator: Option<Vec<u32>>) -> bool {
        aoww_sim_politics::civil_war::declare_script_civil_war_with_generator(w, &CORE_POLITICS_HOST, a, b, generator)
    }

    #[allow(dead_code)]
    pub(crate) fn inherit_civil_war_loser(w: &mut World, winner: u16, loser: u16) -> bool {
        aoww_sim_politics::civil_war::inherit_civil_war_loser(w, &CORE_POLITICS_HOST, winner, loser)
    }

    pub(crate) use super::dynamic_country_reset as reset;
}

pub(crate) mod branch_experience {
    #[allow(unused_imports)]
    pub use aoww_sim_politics::branch_experience::*;
}

pub mod branch_doctrine_mastery {
    use crate::pdx::Script;
    use crate::sim::politics_host::CORE_POLITICS_HOST;
    use crate::sim::{CountryId, World};
    #[allow(unused_imports)]
    pub use aoww_sim_politics::branch_doctrine_mastery::{
        BranchMasteryContribution, MasteryBank, MasteryTimedEffect, branch_doctrine_mastery_valid, clear_inactive_mastery_banks,
        naval_mission_mastery_factor, state_branch_doctrine_mastery, tick_daily_doctrine_mastery as _,
    };
    use std::collections::BTreeSet;

    #[allow(dead_code)]
    pub fn check_use_doctrine_mastery_bank(w: &World, owner: CountryId, track: &str, amount: f64) -> Result<u32, String> {
        aoww_sim_politics::branch_doctrine_mastery::check_use_doctrine_mastery_bank(w, &CORE_POLITICS_HOST, owner, track, amount)
    }

    #[allow(dead_code)]
    pub(crate) fn doctrine_mastery_gain_factor(w: &World, owner: CountryId, track: &str) -> Option<f64> {
        aoww_sim_politics::branch_doctrine_mastery::doctrine_mastery_gain_factor(w, &CORE_POLITICS_HOST, owner, track)
    }

    #[allow(dead_code)]
    pub(crate) fn doctrine_mastery_bank(w: &World, owner: CountryId, track: &str) -> u32 {
        aoww_sim_politics::branch_doctrine_mastery::doctrine_mastery_bank(w, &CORE_POLITICS_HOST, owner, track)
    }

    #[allow(dead_code)]
    pub(crate) fn use_doctrine_mastery_bank(
        w: &mut World,
        owner: CountryId,
        track: &str,
        amount: f64,
    ) -> Result<(), crate::sim::CommandError> {
        aoww_sim_politics::branch_doctrine_mastery::use_doctrine_mastery_bank(w, &CORE_POLITICS_HOST, owner, track, amount)
            .map_err(crate::sim::CommandError::from)
    }

    #[allow(dead_code)]
    pub(in crate::sim) fn prepare_active_air_unit_mastery(world: &World, hours: u32) -> Vec<BranchMasteryContribution> {
        aoww_sim_politics::branch_doctrine_mastery::prepare_active_air_unit_mastery(world, &CORE_POLITICS_HOST, hours)
    }

    pub(in crate::sim) fn prepare_active_air_unit_mastery_assessed(
        world: &World,
        hours: u32,
        unblocked: &[Option<(u32, u8)>],
    ) -> Vec<BranchMasteryContribution> {
        aoww_sim_politics::branch_doctrine_mastery::prepare_active_air_unit_mastery_assessed(world, &CORE_POLITICS_HOST, hours, unblocked)
    }

    #[allow(dead_code)]
    pub(in crate::sim) fn prepare_active_naval_mission_mastery(w: &World, hours: u32) -> Vec<BranchMasteryContribution> {
        aoww_sim_politics::branch_doctrine_mastery::prepare_active_naval_mission_mastery(w, &CORE_POLITICS_HOST, hours)
    }

    #[allow(dead_code)]
    pub(in crate::sim) fn prepare_naval_unit_mastery(
        w: &World,
        exposure: &[(u64, u32, bool)],
        training: bool,
    ) -> Vec<BranchMasteryContribution> {
        aoww_sim_politics::branch_doctrine_mastery::prepare_naval_unit_mastery(w, &CORE_POLITICS_HOST, exposure, training)
    }

    #[allow(dead_code)]
    pub(in crate::sim) fn mastery_track_grand<'a>(
        w: &'a World,
        owner: CountryId,
        track: &str,
    ) -> Option<&'a crate::doctrines::DoctrineNode> {
        aoww_sim_politics::branch_doctrine_mastery::mastery_track_grand(w, &CORE_POLITICS_HOST, owner, track)
    }

    #[allow(dead_code)]
    pub(in crate::sim) fn unit_mastery_tracks(w: &World, owner: CountryId, folders: &[&str]) -> Vec<String> {
        aoww_sim_politics::branch_doctrine_mastery::unit_mastery_tracks(w, &CORE_POLITICS_HOST, owner, folders)
    }

    #[allow(dead_code)]
    pub(in crate::sim) fn settle_branch_unit_mastery(
        w: &mut World,
        prepared: &[BranchMasteryContribution],
        accepted_zones: &BTreeSet<u16>,
    ) {
        aoww_sim_politics::branch_doctrine_mastery::settle_branch_unit_mastery(w, &CORE_POLITICS_HOST, prepared, accepted_zones)
    }

    #[allow(dead_code)]
    pub(in crate::sim) fn bank_doctrine_mastery(w: &mut World, owner: CountryId, track: &str, milli: u32) {
        aoww_sim_politics::branch_doctrine_mastery::bank_doctrine_mastery(w, &CORE_POLITICS_HOST, owner, track, milli)
    }

    #[allow(dead_code)]
    pub(crate) fn grant_script_doctrine_mastery(w: &mut World, owner: CountryId, block: &Script) -> Result<(), String> {
        aoww_sim_politics::branch_doctrine_mastery::grant_script_doctrine_mastery(w, &CORE_POLITICS_HOST, owner, block)
    }

    #[allow(dead_code)]
    pub(crate) fn add_timed_doctrine_mastery(w: &mut World, owner: CountryId, block: &Script, bonus: bool) -> Result<(), String> {
        aoww_sim_politics::branch_doctrine_mastery::add_timed_doctrine_mastery(w, &CORE_POLITICS_HOST, owner, block, bonus)
    }

    #[allow(dead_code)]
    pub(in crate::sim) fn tick_daily_doctrine_mastery(w: &mut World) {
        aoww_sim_politics::branch_doctrine_mastery::tick_daily_doctrine_mastery(w, &CORE_POLITICS_HOST)
    }
}
