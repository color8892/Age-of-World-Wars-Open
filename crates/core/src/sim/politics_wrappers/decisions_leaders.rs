pub(crate) mod targeted_economy {
    use crate::sim::politics_host::CORE_POLITICS_HOST;
    use crate::sim::{CountryId, World};
    pub(crate) use aoww_sim_politics::targeted_economy::TradeTerms;

    pub(crate) fn trade_privilege(w: &World, seller: CountryId, buyer: CountryId) -> Option<(f64, f64)> {
        aoww_sim_politics::targeted_economy::trade_privilege(w, &CORE_POLITICS_HOST, seller, buyer)
    }

    pub(crate) fn trade_terms(w: &World) -> TradeTerms {
        aoww_sim_politics::targeted_economy::trade_terms(w, &CORE_POLITICS_HOST)
    }
}

pub mod targeted_runtime_state {
    #[cfg(feature = "test-support")]
    use crate::sim::politics_host::CORE_POLITICS_HOST;
    use crate::sim::{CountryId, World};
    use crate::targeted_decision_candidates::TargetId;
    pub use aoww_sim_politics::targeted_runtime_state::TargetedRuntimeInstance;

    pub fn targeted_runtime_instance<'a>(
        w: &'a World,
        owner: CountryId,
        category: &str,
        decision: &str,
        target: TargetId,
    ) -> Option<&'a TargetedRuntimeInstance> {
        aoww_sim_politics::targeted_runtime_state::targeted_runtime_instance(w, owner, category, decision, target)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn targeted_definition(
        w: &World,
        category: &str,
        decision: &str,
    ) -> Result<(u32, crate::targeted_decision_data::TargetedDecisionRecord), String> {
        aoww_sim_politics::targeted_runtime_state::targeted_definition(w, category, decision)
    }

    #[cfg(feature = "test-support")]
    pub(crate) fn targeted_runtime_failure(w: &mut World, owner: CountryId, definition: u32, target: TargetId, error: String) -> String {
        aoww_sim_politics::targeted_runtime_state::targeted_runtime_failure(w, &CORE_POLITICS_HOST, owner, definition, target, error)
    }

    pub(crate) fn reenable_targeted_instance(
        w: &mut World,
        owner: CountryId,
        category: &str,
        decision: &str,
        target: TargetId,
    ) -> Result<(), String> {
        aoww_sim_politics::targeted_runtime_state::reenable_targeted_instance(w, owner, category, decision, target)
    }

    pub(crate) fn sync_targeted_projection(w: &mut World, owner: CountryId) {
        aoww_sim_politics::targeted_runtime_state::sync_targeted_projection(w, owner);
    }

    pub(crate) fn sync_all_targeted_projections(w: &mut World) {
        aoww_sim_politics::targeted_runtime_state::sync_all_targeted_projections(w);
    }

    pub(crate) fn selected_targeted_instances(
        w: &World,
        owner: CountryId,
    ) -> Result<impl Iterator<Item = &TargetedRuntimeInstance>, String> {
        aoww_sim_politics::targeted_runtime_state::selected_targeted_instances(w, owner)
    }
}

#[cfg(feature = "test-support")]
pub mod targeted_runtime_step {
    use crate::sim::politics_host::CORE_POLITICS_HOST;
    use crate::sim::{CountryId, World};
    use crate::targeted_decision_candidates::TargetId;
    use crate::targeted_decision_data::TargetedDecisionRecord;

    pub fn advance_targeted_runtime(w: &mut World) {
        aoww_sim_politics::targeted_runtime_step::advance_targeted_runtime(w, &CORE_POLITICS_HOST);
    }

    pub fn select_targeted(
        w: &mut World,
        owner: CountryId,
        definition: u32,
        target: TargetId,
        record: &TargetedDecisionRecord,
    ) -> Result<i32, String> {
        aoww_sim_politics::targeted_runtime_step::select_targeted(w, &CORE_POLITICS_HOST, owner, definition, target, record)
    }

    pub fn targeted_available(
        w: &mut World,
        owner: CountryId,
        target: TargetId,
        record: &crate::targeted_decision_data::TargetedDecisionRecord,
    ) -> Result<bool, String> {
        aoww_sim_politics::targeted_runtime_step::targeted_available(w, &CORE_POLITICS_HOST, owner, target, record)
    }
}

pub mod targeted_decision_ai {
    use crate::sim::World;
    use crate::sim::politics_host::CORE_POLITICS_HOST;
    use crate::targeted_decision_candidates::TargetId;
    pub use aoww_sim_politics::targeted_decision_ai::TargetedAiWeight;

    pub fn targeted_ai_weight(w: &mut World, actor: u16, category: &str, decision: &str, target: TargetId) -> TargetedAiWeight {
        aoww_sim_politics::targeted_decision_ai::targeted_ai_weight(w, &CORE_POLITICS_HOST, actor, category, decision, target)
    }

    pub(crate) fn ai_targeted_decisions(w: &mut World) {
        aoww_sim_politics::targeted_decision_ai::ai_targeted_decisions(w, &CORE_POLITICS_HOST);
    }
}

pub mod targeted_decision_frontend {
    use crate::sim::politics_host::CORE_POLITICS_HOST;
    use crate::sim::{Command, CountryId, World};
    pub use aoww_sim_politics::targeted_decision_frontend::{TargetedFeedback, TargetedOffer};
    #[cfg(any(test, feature = "test-support"))]
    use std::sync::Arc;

    pub fn targeted_offers(w: &mut World, actor: u16) -> Vec<TargetedOffer> {
        aoww_sim_politics::targeted_decision_frontend::targeted_offers(w, &CORE_POLITICS_HOST, actor)
    }

    pub fn apply_targeted_command(w: &mut World, command: &Command) -> Option<(u16, TargetedFeedback)> {
        match command {
            Command::Country(crate::sim::CountryCommand::TakeTargetedDecision { owner: CountryId(owner), category, decision, target }) => {
                Some((
                    *owner,
                    aoww_sim_politics::targeted_decision_frontend::apply_take_targeted_feedback(
                        w,
                        &CORE_POLITICS_HOST,
                        CountryId(*owner),
                        category,
                        decision,
                        *target,
                    ),
                ))
            }
            Command::Country(crate::sim::CountryCommand::CompleteTargetedMission {
                owner: CountryId(owner),
                category,
                decision,
                target,
            }) => Some((
                *owner,
                aoww_sim_politics::targeted_decision_frontend::apply_complete_targeted_feedback(
                    w,
                    &CORE_POLITICS_HOST,
                    CountryId(*owner),
                    category,
                    decision,
                    *target,
                ),
            )),
            _ => None,
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn targeted_offer_index(
        st: &Arc<crate::sim::Static>,
    ) -> Arc<aoww_sim_politics::targeted_decision_frontend::TargetedOfferIndexData> {
        aoww_sim_politics::targeted_decision_frontend::targeted_offer_index(st, &CORE_POLITICS_HOST)
    }
}

pub mod targeted_decisions {
    use crate::sim::politics_host::CORE_POLITICS_HOST;
    use crate::sim::{Bin, World};
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) use crate::targeted_decision_candidates::TargetId;
    #[cfg(feature = "test-support")]
    use crate::targeted_decision_runtime::{TargetScope, TargetedLookupError, TargetedPreview};
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) use crate::targeted_decision_runtime::{TargetedLaunchError, TargetedLaunchPlan};
    pub use aoww_sim_politics::TargetedMissionError;
    pub use aoww_sim_politics::targeted_decisions::{TargetedAdapter, TargetedUse};

    pub fn targeted_rows(w: &mut World, actor: u16) -> Vec<aoww_types::TargetedRow> {
        aoww_sim_politics::targeted_decisions::targeted_rows(w, &CORE_POLITICS_HOST, actor)
    }

    pub(crate) fn tick_targeted_decisions(w: &mut World) {
        aoww_sim_politics::targeted_decisions::tick_targeted_decisions(w, &CORE_POLITICS_HOST);
    }

    #[cfg(feature = "test-support")]
    pub fn with_from<R>(w: &mut World, target: Option<TargetScope>, f: impl FnOnce(&mut World) -> R) -> R {
        let previous = (w.event_queue.script_from, w.event_queue.script_from_state);
        (w.event_queue.script_from, w.event_queue.script_from_state) = match target {
            Some(TargetScope::Country(c)) => (c, usize::MAX),
            Some(TargetScope::State(i)) => (crate::sim::NONE, i),
            None => (crate::sim::NONE, usize::MAX),
        };
        let r = f(w);
        (w.event_queue.script_from, w.event_queue.script_from_state) = previous;
        r
    }

    #[cfg(feature = "test-support")]
    pub fn targeted_preview(w: &mut World, actor: u16, category: &str, decision: &str) -> Result<TargetedPreview, TargetedLookupError> {
        aoww_sim_politics::targeted_decisions::targeted_preview(w, &CORE_POLITICS_HOST, actor, category, decision)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn launch_targeted(
        w: &mut World,
        actor: u16,
        category: &str,
        decision: &str,
        target: TargetId,
    ) -> Result<TargetedLaunchPlan, TargetedLaunchError> {
        aoww_sim_politics::targeted_decisions::launch_targeted(w, &CORE_POLITICS_HOST, actor, category, decision, target)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn targeted_mission_eligibility(
        w: &mut World,
        actor: u16,
        category: &str,
        decision: &str,
        target: TargetId,
    ) -> Result<(), TargetedMissionError> {
        aoww_sim_politics::targeted_decisions::targeted_mission_eligibility(w, &CORE_POLITICS_HOST, actor, category, decision, target)
    }

    #[cfg(feature = "test-support")]
    pub fn complete_targeted_mission(
        w: &mut World,
        actor: u16,
        category: &str,
        decision: &str,
        target: TargetId,
    ) -> Result<(), TargetedMissionError> {
        aoww_sim_politics::targeted_decisions::complete_targeted_mission(w, &CORE_POLITICS_HOST, actor, category, decision, target)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn targeted_category_allowed_at_ro(w: &World, actor: u16, cat_idx: usize) -> Option<bool> {
        aoww_sim_politics::targeted_decisions::targeted_category_allowed_at_ro(w, &CORE_POLITICS_HOST, actor, cat_idx)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn targeted_record_allowed_at_ro(w: &World, actor: u16, rec_idx: usize) -> Option<bool> {
        aoww_sim_politics::targeted_decisions::targeted_record_allowed_at_ro(w, &CORE_POLITICS_HOST, actor, rec_idx)
    }

    pub(crate) fn state_targeted_decisions(w: &mut World, b: &mut Bin) {
        aoww_sim_politics::targeted_decisions::state_targeted_decisions(w, b);
    }
}

pub(crate) mod character_traits {
    use crate::sim::politics_host::CORE_POLITICS_HOST;
    use crate::sim::{Bin, World};
    use std::collections::BTreeSet;

    pub(crate) fn unit_leader_has_trait(w: &World, ch: u32, name: &str) -> bool {
        aoww_sim_politics::character_traits::unit_leader_has_trait(w, &CORE_POLITICS_HOST, ch, name)
    }

    pub(crate) fn change_character_trait(
        w: &mut World,
        ch: u32,
        name: &str,
        add: bool,
        slot: Option<&str>,
        ideology: Option<&str>,
    ) -> bool {
        aoww_sim_politics::character_traits::change_character_trait(w, &CORE_POLITICS_HOST, ch, name, add, slot, ideology)
    }

    pub(crate) fn unit_leader_skill_bonus_factor(w: &World, ch: u32) -> f64 {
        aoww_sim_politics::character_traits::unit_leader_skill_bonus_factor(w, &CORE_POLITICS_HOST, ch)
    }

    pub(crate) fn unit_leader_active_trait_names(w: &World, ch: u32) -> BTreeSet<&str> {
        aoww_sim_politics::character_traits::unit_leader_active_trait_names(w, &CORE_POLITICS_HOST, ch)
    }

    pub(crate) fn advisor_trait_modifiers(w: &World, c: usize) -> Vec<(String, f32)> {
        aoww_sim_politics::character_traits::advisor_trait_modifiers(w, c)
    }

    pub(crate) fn state_character_traits(w: &mut World, b: &mut Bin) {
        aoww_sim_politics::character_traits::state_character_traits(w, b);
    }
}

pub mod country_overview {
    use crate::sim::politics_host::CORE_POLITICS_HOST;
    use crate::sim::{CountryId, World};

    pub fn country_population(w: &World, country: CountryId) -> i64 {
        aoww_sim_politics::country_overview::country_population(w, country)
    }

    pub fn party_popularity(w: &World, country: CountryId) -> [f64; 4] {
        aoww_sim_politics::country_overview::party_popularity(w, country)
    }

    pub fn command_power(w: &World, country: CountryId) -> i32 {
        aoww_sim_politics::country_overview::command_power(w, country)
    }

    pub fn preferred_tactic(w: &World, country: CountryId) -> Option<&str> {
        aoww_sim_politics::country_overview::preferred_tactic(w, country)
    }

    pub fn available_medals(w: &World, country: CountryId) -> Vec<(u16, String)> {
        aoww_sim_politics::country_overview::available_medals(w, &CORE_POLITICS_HOST, country)
    }
}

pub mod decision_lifecycle {
    use crate::sim::politics_host::CORE_POLITICS_HOST;
    use crate::sim::{Bin, CountryId, World};
    pub use aoww_sim_politics::decision_lifecycle::MissionCompletionError;

    pub fn decision_numbers(w: &World, owner: CountryId, d: u16) -> Option<(i32, u32, u32)> {
        aoww_sim_politics::decision_lifecycle::decision_numbers(w, &CORE_POLITICS_HOST, owner, d)
    }

    pub fn mission_completion_eligibility(w: &World, owner: CountryId, mission: u16) -> Result<(), MissionCompletionError> {
        aoww_sim_politics::decision_lifecycle::mission_completion_eligibility(w, &CORE_POLITICS_HOST, owner, mission)
    }

    pub(crate) fn try_active_targeted_combat_modifiers(w: &World, actor: u16, enemy: u16) -> Result<(f32, f32, f32), String> {
        aoww_sim_politics::decision_lifecycle::try_active_targeted_combat_modifiers(w, &CORE_POLITICS_HOST, actor, enemy)
    }

    pub(crate) fn complete_selectable_mission(w: &mut World, owner: CountryId, mission: u16) -> Result<(), MissionCompletionError> {
        aoww_sim_politics::decision_lifecycle::complete_selectable_mission(w, &CORE_POLITICS_HOST, owner, mission)
    }

    pub(crate) fn refresh_decision_modifiers_at_day_boundary(w: &mut World) {
        aoww_sim_politics::decision_lifecycle::refresh_decision_modifiers_at_day_boundary(w, &CORE_POLITICS_HOST);
    }

    pub(crate) fn add_active_decision_modifiers(w: &mut World, owner: CountryId) {
        aoww_sim_politics::decision_lifecycle::add_active_decision_modifiers(w, &CORE_POLITICS_HOST, owner);
    }

    pub(crate) fn start_decision_cooldown(w: &mut World, c: u16, d: u16) {
        aoww_sim_politics::decision_lifecycle::start_decision_cooldown(w, &CORE_POLITICS_HOST, c, d);
    }

    pub(crate) fn mission_timeout(w: &World, owner: CountryId, m: u16) -> Option<u32> {
        aoww_sim_politics::decision_lifecycle::mission_timeout(w, &CORE_POLITICS_HOST, owner, m)
    }

    pub(crate) fn state_decision_cooldowns(w: &mut World, b: &mut Bin) {
        aoww_sim_politics::decision_lifecycle::state_decision_cooldowns(w, b);
    }

    pub(crate) fn execute_mission_completion(w: &mut World, owner: CountryId, mission: u16, pos: usize) {
        aoww_sim_politics::decision_lifecycle::execute_mission_completion(w, &CORE_POLITICS_HOST, owner, mission, pos);
    }
}

pub(crate) mod idea_lifecycle {
    use crate::sim::politics_host::CORE_POLITICS_HOST;
    use crate::sim::{Bin, World};

    pub(crate) fn grant_idea(w: &mut World, c: u16, id: &str) -> bool {
        aoww_sim_politics::idea_lifecycle::grant_idea(w, &CORE_POLITICS_HOST, c, id)
    }

    pub(crate) fn revoke_idea(w: &mut World, c: u16, id: &str) -> bool {
        aoww_sim_politics::idea_lifecycle::revoke_idea(w, &CORE_POLITICS_HOST, c, id)
    }

    pub(crate) fn add_timed_idea_for(w: &mut World, c: u16, id: &str, days: u32) {
        aoww_sim_politics::idea_lifecycle::add_timed_idea_for(w, &CORE_POLITICS_HOST, c, id, days);
    }

    pub(crate) fn tick_ideas(w: &mut World) {
        aoww_sim_politics::idea_lifecycle::tick_ideas(w, &CORE_POLITICS_HOST);
    }

    pub(crate) fn state_timed_ideas(w: &mut World, b: &mut Bin) {
        aoww_sim_politics::idea_lifecycle::state_timed_ideas(w, b);
    }
}
