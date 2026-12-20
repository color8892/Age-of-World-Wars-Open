pub mod country_collaboration {
    use crate::sim::{Bin, CountryId, World};
    pub use aoww_sim_politics::country_collaboration::CountryCollaboration;

    pub(crate) fn set_country_collaboration_raw(w: &mut World, builder: u16, target: u16, raw: i64) -> Result<bool, String> {
        aoww_sim_politics::country_collaboration::set_country_collaboration_raw(w, builder, target, raw)
    }

    pub(crate) fn add_country_collaboration_raw(w: &mut World, builder: u16, target: u16, delta: i64) -> Result<bool, String> {
        aoww_sim_politics::country_collaboration::add_country_collaboration_raw(w, builder, target, delta)
    }

    pub(crate) fn country_collaboration_raw(w: &World, builder: u16, target: u16) -> Result<i64, String> {
        aoww_sim_politics::country_collaboration::country_collaboration_raw(w, builder, target)
    }

    pub(crate) fn clear_country_collaboration(w: &mut World, country: CountryId) {
        aoww_sim_politics::country_collaboration::clear_country_collaboration(w, country);
    }

    pub(crate) fn state_country_collaboration(w: &mut World, b: &mut Bin) {
        aoww_sim_politics::country_collaboration::state_country_collaboration(w, b);
    }
}

pub(crate) mod faction_doctrine_sharing {
    use crate::sim::{Bin, World};

    pub(crate) fn state_faction_mastery_sharing(w: &mut World, b: &mut Bin) {
        aoww_sim_politics::faction_doctrine_sharing::state_faction_mastery_sharing(w, b);
    }
}

pub mod faction_influence {
    use crate::sim::{CountryId, World};

    pub fn faction_influence_score(w: &World, country: CountryId) -> f64 {
        aoww_sim_politics::faction_influence::faction_influence_score(w, country)
    }

    pub fn faction_influence_ratio(w: &World, country: CountryId) -> f64 {
        aoww_sim_politics::faction_influence::faction_influence_ratio(w, country)
    }

    pub fn faction_influence_rank(w: &World, country: CountryId) -> u32 {
        aoww_sim_politics::faction_influence::faction_influence_rank(w, country)
    }

    pub(crate) fn add_faction_influence_score(w: &mut World, country: CountryId, points: f64) {
        aoww_sim_politics::faction_influence::add_faction_influence_score(w, country, points);
    }

    pub(crate) fn add_faction_influence_ratio(w: &mut World, country: CountryId, ratio: f64) {
        aoww_sim_politics::faction_influence::add_faction_influence_ratio(w, country, ratio);
    }
}

pub mod faction_membership {
    use crate::sim::politics_host::CORE_POLITICS_HOST;
    use crate::sim::{Bin, CommandError, CountryId, World};

    pub fn can_kick_faction(w: &World, leader: u16, member: u16) -> Result<(), String> {
        aoww_sim_politics::faction_membership::can_kick_faction(w, &CORE_POLITICS_HOST, leader, member)
    }

    pub(crate) fn change_faction_membership(w: &mut World, member: u16, next: Option<u16>) -> bool {
        aoww_sim_politics::faction_membership::change_faction_membership(w, &CORE_POLITICS_HOST, member, next)
    }

    pub(crate) fn init_faction_rules(w: &mut World, data: &crate::game_data::GameData) {
        aoww_sim_politics::faction_membership::init_faction_rules(w, data.history.iter().map(|h| h.faction.as_deref()));
    }

    pub(crate) fn load_faction_template_rules(w: &mut World, leader: u16, template: &str) -> bool {
        aoww_sim_politics::faction_membership::load_faction_template_rules(w, leader, template)
    }

    pub(crate) fn note_faction_join(w: &mut World, member: u16) {
        aoww_sim_politics::faction_membership::note_faction_join(w, member);
    }

    pub(crate) fn faction_reinvite_allowed(w: &World, leader: u16, member: u16) -> bool {
        aoww_sim_politics::faction_membership::faction_reinvite_allowed(w, leader, member)
    }

    pub(crate) fn faction_join_rules_allowed(w: &World, leader: u16, member: u16) -> bool {
        aoww_sim_politics::faction_membership::faction_join_rules_allowed(w, &CORE_POLITICS_HOST, leader, member)
    }

    pub(crate) fn kick_faction(w: &mut World, leader: u16, member: u16) -> Result<(), CommandError> {
        aoww_sim_politics::faction_membership::kick_faction(w, &CORE_POLITICS_HOST, leader, member).map_err(CommandError::from)
    }

    pub(crate) fn set_faction_rule(w: &mut World, country: CountryId, id: &str) -> bool {
        aoww_sim_politics::faction_membership::set_faction_rule(w, country, id)
    }

    pub(crate) fn state_faction_rules(w: &mut World, b: &mut Bin) {
        aoww_sim_politics::faction_membership::state_faction_rules(w, b);
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn reset_faction_rule_fixture(w: &mut World) {
        aoww_sim_politics::faction_membership::reset_faction_rule_fixture(w);
    }
}

pub mod faction_theaters {
    use crate::sim::politics_host::CORE_POLITICS_HOST;
    use crate::sim::{Bin, CommandError, CountryId, World};
    pub use aoww_sim_politics::faction_theaters::{FactionDoctrineSharing, FactionTheater};

    pub fn set_faction_doctrine_sharing(w: &mut World, owner: CountryId, folder: &str, enabled: bool) -> Result<(), CommandError> {
        aoww_sim_politics::faction_theaters::set_faction_doctrine_sharing(w, owner, folder, enabled).map_err(CommandError::from)
    }

    pub fn faction_doctrine_sharing_enabled(w: &World, owner: CountryId, folder: &str) -> bool {
        aoww_sim_politics::faction_theaters::faction_doctrine_sharing_enabled(w, owner, folder)
    }

    pub fn set_faction_theater(
        w: &mut World,
        owner: CountryId,
        theater: u32,
        commander: u32,
        members: &[u16],
        regions: &[u16],
    ) -> Result<(), CommandError> {
        aoww_sim_politics::faction_theaters::set_faction_theater(w, &CORE_POLITICS_HOST, owner, theater, commander, members, regions)
            .map_err(CommandError::from)
    }

    pub fn remove_faction_theater(w: &mut World, owner: CountryId, theater: u32) -> Result<(), CommandError> {
        aoww_sim_politics::faction_theaters::remove_faction_theater(w, owner, theater).map_err(CommandError::from)
    }

    pub fn faction_theater_rows(w: &World, leader: u16) -> Vec<FactionTheater> {
        aoww_sim_politics::faction_theaters::faction_theater_rows(w, leader)
    }

    pub fn faction_initiative_balance(w: &World, owner: CountryId) -> Option<f64> {
        aoww_sim_politics::faction_theaters::faction_initiative_balance(w, owner)
    }

    pub(crate) fn add_faction_initiative(w: &mut World, owner: CountryId, amount: f64) -> Result<(), String> {
        aoww_sim_politics::faction_theaters::add_faction_initiative(w, owner, amount)
    }

    pub(crate) fn faction_theater_unit_mastery_recipient(w: &World, owner: CountryId, province: u32) -> Option<(u16, f64)> {
        aoww_sim_politics::faction_theaters::faction_theater_unit_mastery_recipient(w, &CORE_POLITICS_HOST, owner, province)
    }

    pub(crate) fn reconcile_faction_theaters(w: &mut World) {
        aoww_sim_politics::faction_theaters::reconcile_faction_theaters(w, &CORE_POLITICS_HOST);
    }

    pub(crate) fn clear_faction_theaters_country(w: &mut World, c: u16) {
        aoww_sim_politics::faction_theaters::clear_faction_theaters_country(w, &CORE_POLITICS_HOST, c);
    }

    pub(crate) fn faction_theaters_valid(w: &World) -> bool {
        aoww_sim_politics::faction_theaters::faction_theaters_valid(w, &CORE_POLITICS_HOST)
    }

    pub(crate) fn state_faction_theaters(w: &mut World, b: &mut Bin) {
        aoww_sim_politics::faction_theaters::state_faction_theaters(w, &CORE_POLITICS_HOST, b);
    }
}

pub(crate) mod player_journal {
    use crate::sim::{Bin, World};
    pub use aoww_sim_politics::player_journal::{PLAYER_COMMAND_LIMIT, PlayerCommandJournal, PlayerCommandReceipt};

    pub(in crate::sim) fn state_player_journal(w: &mut World, b: &mut Bin) {
        aoww_sim_politics::player_journal::state_player_journal(w, b);
    }
}

pub mod special_forces {
    use crate::sim::{CountryId, World};

    pub fn special_forces_use(w: &World, owner: CountryId) -> (u32, u32) {
        aoww_sim_politics::special_forces::special_forces_use(w, owner)
    }

    pub fn special_forces_cap(w: &World, other: u32) -> u32 {
        aoww_sim_politics::special_forces::special_forces_cap(w, other)
    }

    pub fn special_forces_cap_for(w: &World, owner: CountryId, other: u32) -> u32 {
        aoww_sim_politics::special_forces::special_forces_cap_for(w, owner, other)
    }

    pub fn special_forces_change_allowed(w: &World, owner: CountryId, sf: i64, other: i64) -> bool {
        aoww_sim_politics::special_forces::special_forces_change_allowed(w, owner, sf, other)
    }
}

pub(crate) mod tech_sharing {
    use crate::sim::politics_host::CORE_POLITICS_HOST;
    use crate::sim::{Bin, World};
    pub use aoww_sim_politics::tech_sharing::{TechSharingData, TechSharingGroup};
    use std::collections::BTreeSet;

    pub(crate) fn join_tech_sharing_group(w: &mut World, c: u16, id: &str) -> bool {
        aoww_sim_politics::tech_sharing::join_tech_sharing_group(w, c, id)
    }

    pub(crate) fn leave_tech_sharing_group(w: &mut World, c: u16, id: &str) -> bool {
        aoww_sim_politics::tech_sharing::leave_tech_sharing_group(w, c, id)
    }

    pub(crate) fn modify_tech_sharing_bonus(w: &mut World, c: u16, id: &str, bonus: f64) -> bool {
        aoww_sim_politics::tech_sharing::modify_tech_sharing_bonus(w, c, id, bonus)
    }

    pub(crate) fn in_tech_sharing_group(w: &World, c: u16, id: &str) -> bool {
        aoww_sim_politics::tech_sharing::in_tech_sharing_group(w, c, id)
    }

    pub(crate) fn tech_sharing_bonus(w: &World, c: u16, tech: u16) -> f64 {
        aoww_sim_politics::tech_sharing::tech_sharing_bonus(w, &CORE_POLITICS_HOST, c, tech)
    }

    pub(in crate::sim) fn state_tech_sharing(w: &mut World, b: &mut Bin) {
        aoww_sim_politics::tech_sharing::state_tech_sharing(w, b);
    }

    pub(in crate::sim) fn tech_sharing_start(w: &World) -> Vec<BTreeSet<String>> {
        aoww_sim_politics::tech_sharing::tech_sharing_start(w)
    }
}

pub(crate) mod war_goal_origins {
    use crate::sim::{Bin, CountryId, World};
    pub use aoww_sim_politics::war_goal_origins::{WarGoalOrigin, WarGoalSelection};

    pub(crate) fn has_war_with_wargoal_origin(w: &World, owner: CountryId, target: u16, kind: Option<&str>) -> Option<bool> {
        aoww_sim_politics::war_goal_origins::has_war_with_wargoal_origin(w, owner, target, kind)
    }

    pub(crate) fn record_war_goal_origin_with_selections(
        w: &mut World,
        owner: CountryId,
        target: u16,
        kinds: Vec<String>,
        untyped: bool,
        selections: Vec<WarGoalSelection>,
    ) -> Result<(), String> {
        aoww_sim_politics::war_goal_origins::record_war_goal_origin_with_selections(w, owner, target, kinds, untyped, selections)
    }

    pub(crate) fn prune_war_goal_origins(w: &mut World) {
        aoww_sim_politics::war_goal_origins::prune_war_goal_origins(w);
    }

    pub(crate) fn clear_war_goal_origins_of(w: &mut World, country: CountryId) {
        aoww_sim_politics::war_goal_origins::clear_war_goal_origins_of(w, country);
    }

    pub(in crate::sim) fn state_war_goal_origins(w: &mut World, b: &mut Bin) {
        aoww_sim_politics::war_goal_origins::state_war_goal_origins(w, b);
    }
}

pub mod wargoals {
    use crate::sim::politics_host::CORE_POLITICS_HOST;
    use crate::sim::{Bin, CountryId, World};

    pub(crate) fn wargoal_generator_states_valid(w: &World, states: &[u32]) -> bool {
        aoww_sim_politics::wargoals::wargoal_generator_states_valid(w, states)
    }

    pub(crate) fn usable_wargoal_kind_answer(w: &World, country: CountryId, target: u16, kind: Option<&str>) -> Option<bool> {
        aoww_sim_politics::wargoals::usable_wargoal_kind_answer(w, country, target, kind)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn grant_wargoal_with_duration(
        w: &mut World,
        country: CountryId,
        target: u16,
        kind: Option<&str>,
        days: u32,
    ) -> Result<(), String> {
        aoww_sim_politics::wargoals::grant_wargoal_with_duration(w, &CORE_POLITICS_HOST, country, target, kind, days)
    }

    pub fn has_usable_wargoal(w: &World, country: CountryId, target: u16) -> bool {
        aoww_sim_politics::wargoals::has_usable_wargoal(w, country, target)
    }

    pub(crate) fn wargoal_book_valid(w: &World) -> bool {
        aoww_sim_politics::wargoals::wargoal_book_valid(w)
    }

    pub(crate) fn grant_wargoal(w: &mut World, country: CountryId, target: u16, kind: Option<&str>) -> Result<(), String> {
        aoww_sim_politics::wargoals::grant_wargoal(w, &CORE_POLITICS_HOST, country, target, kind)
    }

    pub(crate) fn grant_wargoal_with_generator_duration(
        w: &mut World,
        country: CountryId,
        target: u16,
        kind: Option<&str>,
        days: u32,
        generator: Option<Vec<u32>>,
    ) -> Result<(), String> {
        aoww_sim_politics::wargoals::grant_wargoal_with_generator_duration(w, &CORE_POLITICS_HOST, country, target, kind, days, generator)
    }

    pub(crate) fn remove_wargoal_kind(w: &mut World, country: CountryId, target: u16, kind: Option<&str>) -> bool {
        aoww_sim_politics::wargoals::remove_wargoal_kind(w, country, target, kind)
    }

    pub(crate) fn consume_wargoal_target(w: &mut World, country: CountryId, target: u16) -> bool {
        aoww_sim_politics::wargoals::consume_wargoal_target(w, country, target)
    }

    pub(crate) fn expire_wargoals(w: &mut World) -> Vec<(u16, u16, String)> {
        aoww_sim_politics::wargoals::expire_wargoals(w, &CORE_POLITICS_HOST)
    }

    pub(crate) fn state_wargoal_book(w: &mut World, b: &mut Bin) {
        aoww_sim_politics::wargoals::state_wargoal_book(w, b);
    }
}
