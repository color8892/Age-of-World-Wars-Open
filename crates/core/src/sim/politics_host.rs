//! `CorePoliticsHost` bridges `aoww-sim-politics` to `aoww-core`'s script, military, naval, intel, and profiling systems.
use crate::pdx::{Script, ScriptValue};
use crate::sim::command_error::CommandError;
use crate::sim::{Command, CountryId, World};
use aoww_data::special_projects::SpOutput;
use aoww_sim_politics::special_projects::SpCtx;
use aoww_sim_politics::targeted_decision_runtime::TargetScope;
#[cfg(feature = "test-support")]
use aoww_sim_politics::targeted_decision_runtime::TargetedFinishKind;
use aoww_sim_politics::{PoliticsCommandError, PoliticsHost};
use aoww_world::state::army_abilities::{ActiveArmyAbility, ArmyAbilityScope};
use aoww_world::types::Division;
use std::any::Any;
use std::collections::HashSet;

#[path = "politics_host/military.rs"]
mod military;
#[path = "politics_host/occupation.rs"]
mod occupation;

pub(crate) struct CorePoliticsHost;

pub(crate) const CORE_POLITICS_HOST: CorePoliticsHost = CorePoliticsHost;

pub(crate) fn politics_command_error(error: CommandError) -> PoliticsCommandError {
    use std::borrow::Cow;
    match error {
        CommandError::Forbidden(s) => PoliticsCommandError::Forbidden(Cow::Borrowed(s)),
        CommandError::Insufficient(s) => PoliticsCommandError::Insufficient(Cow::Borrowed(s)),
        CommandError::Invalid(s) => PoliticsCommandError::Invalid(Cow::Borrowed(s)),
        other => PoliticsCommandError::Invalid(Cow::Owned(other.to_string())),
    }
}

impl PoliticsHost for CorePoliticsHost {
    fn script_trigger(&self, w: &World, script: &Script, country: CountryId) -> Option<bool> {
        crate::script::conditions::trigger(w, script, country.raw())
    }

    fn trigger_with_country_from(&self, w: &World, script: &Script, country: CountryId, from: u16) -> Option<bool> {
        crate::script::trigger_with_country_from(w, script, country.raw(), from)
    }

    fn eval_modifier_triggers(&self, w: &World, modifier: &Script, root: u16) -> Option<bool> {
        crate::script::event_dispatch::eval_modifier_triggers(w, modifier, root)
    }

    fn run_effects(&self, w: &mut World, script: &Script, country: CountryId) {
        crate::script::effect_dispatch::run_effects(w, script, country.raw());
    }

    fn fire_wargoal_expire_on_action(&self, w: &mut World, actor: u16, recipient: u16) {
        crate::script::fire_wargoal_expire_on_action(w, actor, recipient);
    }

    fn note_reward_failure(&self, w: &mut World, country: CountryId, key: &str) {
        crate::script::note_reward_failure(w, country, key);
    }

    fn character_country(&self, w: &World, ch: u32) -> u16 {
        crate::script::character_country(w, ch)
    }

    fn country_script_number(&self, w: &World, value: &ScriptValue, country: CountryId) -> Option<f64> {
        crate::script::country_script_number(w, value, country)
    }

    fn targeted_invocation_trigger(&self, w: &World, script: &Script, owner: CountryId, target: Option<TargetScope>) -> Option<bool> {
        crate::script::targeted_invocation::targeted_invocation_trigger(w, script, owner, target)
    }

    fn with_targeted_invocation(
        &self,
        w: &mut World,
        owner: CountryId,
        target: Option<TargetScope>,
        run: &mut dyn FnMut(&mut World),
    ) -> Result<(), String> {
        crate::script::targeted_invocation::with_targeted_invocation(w, owner, target, run)
    }

    fn refresh_country_mods_of(&self, w: &mut World, c: u16) {
        crate::sim::world_country::refresh_country_mods_of(w, c);
    }

    fn refresh_template_combat_of(&self, w: &mut World, c: u16) {
        crate::sim::world_country::refresh_template_combat_of(w, c);
    }

    fn navy_leader_level(&self, w: &World, character: u32) -> Option<u8> {
        crate::sim::navy_leader_progress::navy_leader_level(w, character)
    }

    fn navy_leader_stats(&self, w: &World, character: u32) -> Option<[u8; 4]> {
        crate::sim::navy_leader_progress::navy_leader_stats(w, character)
    }

    fn supportive_tech_sharing(&self, w: &World, country: CountryId, tech: u16) -> f64 {
        crate::sim::supportive_scientists::supportive_tech_sharing(w, country, tech)
    }

    fn migrate_intelligence_coordination(&self, w: &mut World, old_leader: u16, new_leader: u16) {
        crate::sim::intelligence_coordination::migrate_intelligence_coordination(w, old_leader, new_leader);
    }

    fn reconcile_intelligence_coordination(&self, w: &mut World) {
        crate::sim::intelligence_coordination::reconcile_intelligence_coordination(w);
    }

    fn revoke_intelligence_faction_departure(&self, w: &mut World, country: CountryId) {
        crate::sim::intelligence_coordination::revoke_intelligence_faction_departure(w, country);
    }

    fn unit_medal_available(&self, w: &World, country: CountryId, index: usize) -> bool {
        crate::sim::unit_medals::unit_medal_available(w, country, index)
    }

    fn tick_unit_medals(&self, w: &mut World, engaged: &HashSet<u32>) {
        crate::sim::unit_medals::tick_unit_medals(w, engaged);
    }

    fn unlocked_tactics(&self, w: &World, country: CountryId) -> Vec<String> {
        crate::sim::land_tactics::unlocked_tactics(w, country.raw()).into_iter().collect()
    }

    fn is_preferable_tactic(&self, tactic: &str) -> bool {
        !crate::sim::land_tactics::UNPREFERABLE_TACTICS.contains(&tactic)
    }

    fn operation_tokens_targeted_combat(&self, w: &World, actor: CountryId, enemy: u16) -> Result<(f32, f32, f32), String> {
        crate::sim::intel_wrappers::intel_networks::operation_tokens_targeted_combat(w, actor, enemy)
    }

    fn report_reward_failure(&self, msg: &str) {
        crate::script::report_reward_failure(msg);
    }

    fn battles(&self, w: &World) -> Vec<(u32, u32)> {
        crate::sim::world_army::battles(w).into_iter().map(|b| (b.province, b.from)).collect()
    }

    fn release_captured_army_leader(&self, w: &mut World, character: u32) -> bool {
        crate::sim::captured_army_leaders::release_captured_army_leader(w, character)
    }

    fn add_timed_unit_leader_trait(&self, w: &mut World, character: u32, name: &str, days: u32, now: u64) -> bool {
        crate::sim::timed_leader_traits::add_timed_unit_leader_trait(w, character, name, days, now)
    }

    fn timed_unit_leader_trait_active(&self, w: &World, ch: u32, name: &str, hour: u64) -> bool {
        crate::sim::timed_leader_traits::timed_unit_leader_trait_active(w, ch, name, hour)
    }

    fn change_advisor_trait(&self, w: &mut World, ch: u32, slot: &str, name: &str, add: bool) -> bool {
        crate::sim::advisor_traits::change_advisor_trait(w, ch, slot, name, add)
    }

    fn change_navy_leader_trait(&self, w: &mut World, ch: u32, name: &str, add: bool) -> bool {
        crate::sim::navy_character_traits::change_navy_leader_trait(w, ch, name, add)
    }

    fn refresh_army_status_skill_bonuses(&self, w: &mut World) {
        crate::sim::world_army::refresh_army_status_skill_bonuses(w);
    }

    fn script_weight(&self, w: &World, script: &Script, country: CountryId) -> f64 {
        crate::script::event_dispatch::weight(w, script, country.raw())
    }

    fn set_grand_doctrine(&self, w: &mut World, owner: CountryId, grand: &str) {
        crate::sim::air_navy::set_grand_doctrine(w, owner, grand);
    }

    fn eval_tech_allow(&self, w: &World, script: &Script, root: u16, country: CountryId) -> Option<bool> {
        crate::script::conditions_extra::eval_tech_allow(w, script, root, country)
    }

    fn activate_equipment_designs(&self, w: &mut World, country: CountryId) {
        crate::sim::equipment_designs::activate_equipment_designs(w, country);
    }

    fn activate_pending_naval_history(&self, w: &mut World, country: CountryId) {
        crate::sim::naval_construction::naming_history::activate_pending_naval_history(w, country);
    }

    fn refresh_line_costs_of(&self, w: &mut World, country: CountryId) {
        crate::sim::world_country::refresh_line_costs_of(w, country.raw());
    }

    fn license_research_bonus(&self, w: &World, country: CountryId, tech: u16) -> f32 {
        crate::sim::licenses::license_research_bonus(w, country, tech)
    }

    fn mio_can_research(&self, w: &World, country: CountryId, tech: u16, mio: u32) -> bool {
        crate::sim::mio::mio_can_research(w, country, tech, mio)
    }

    fn mio_research_bonus(&self, w: &World, mio: u32) -> f32 {
        crate::sim::mio::mio_research_bonus(w, mio)
    }

    fn division_at_sea(&self, w: &World, division: u32) -> bool {
        crate::sim::naval_invasion::division_at_sea(w, division)
    }

    fn army_ability_strength(&self, w: &World, record: &ActiveArmyAbility, hour: u64) -> f32 {
        crate::sim::army_abilities::army_ability_strength(w, record, hour)
    }

    fn army_ability_scope_divisions(&self, w: &World, owner: CountryId, scope: ArmyAbilityScope) -> Vec<u32> {
        crate::sim::army_abilities::army_ability_scope_divisions(w, owner, scope)
    }

    fn deployed_hq_modifier(&self, w: &World, division: &Division, key: &str, hour: u64) -> f64 {
        crate::sim::army_hq::deployed_hq_modifier(w, division, key, hour)
    }

    fn reconcile_naval_organization(&self, w: &mut World) {
        crate::sim::naval_organization::reconcile_naval_organization(w);
    }

    fn reconcile_supportive_scientists(&self, w: &mut World) {
        crate::sim::supportive_scientists::reconcile_supportive_scientists(w);
    }

    fn has_scientist_support(&self, w: &World, scientist: usize) -> bool {
        crate::sim::supportive_scientists::scientist_support(w, scientist).is_some()
    }

    fn share_supportive_iteration(&self, w: &mut World, facility: u32, project: u16, gain: i64) {
        crate::sim::supportive_scientists::share_supportive_iteration(w, facility, project, gain);
    }

    fn supportive_completion_xp(&self, w: &World, facility: u32, project: u16) -> Vec<(usize, f64)> {
        crate::sim::supportive_scientists::supportive_completion_xp(w, facility, project)
    }

    fn special_project_country_speed(&self, w: &World, country: CountryId, project: u16) -> f64 {
        crate::sim::nuclear::special_project_country_speed(w, country, project)
    }

    fn mark_geographic_sources(&self, w: &World, keys: &[&str], states: &mut [bool]) {
        for (target, direct) in states.iter_mut().zip(&w.state_grid.direct_state_modifiers) {
            if !direct.0.is_empty() && keys.iter().any(|&k| direct.0.contains_key(k)) {
                *target = true;
            }
        }
        for row in &w.buildings.catalog_buildings {
            if let Some(target) = states.get_mut(row.state as usize)
                && !*target
                && let Some(def) = w.st.buildings.defs.get(&row.id)
                && keys.iter().any(|&k| def.state_modifiers.contains_key(k))
            {
                *target = true;
            }
        }
    }

    fn geographic_state_modifier(&self, w: &World, state: usize, key: &str) -> f64 {
        crate::sim::catalog_buildings::geographic_state_modifier(w, state, key)
    }

    fn sp_trigger(&self, w: &World, script: &Script, ctx: SpCtx) -> Option<bool> {
        crate::script::special_projects::sp_trigger(w, script, ctx)
    }

    fn sp_weight(&self, w: &World, script: &Script, ctx: SpCtx) -> f64 {
        crate::script::special_projects::sp_weight(w, script, ctx)
    }

    fn sp_apply_output(&self, w: &mut World, out: &SpOutput, ctx: SpCtx) -> Result<(), String> {
        crate::script::special_projects::sp_apply_output(w, out, ctx)
    }

    fn supportive_project_speed(&self, w: &World, facility: u32, project: u16) -> f64 {
        crate::sim::supportive_scientists::supportive_project_speed(w, facility, project)
    }

    fn diag_msg(&self, msg: &str) {
        diag!("{msg}");
    }

    fn fire_on_action(&self, w: &mut World, name: &str, root: CountryId, from: u16) {
        crate::sim::world_decisions::fire_on_action(w, name, root.raw(), from);
    }

    fn reconcile_land_reserves(&self, w: &mut World) {
        crate::sim::land_reserves::reconcile_land_reserves(w);
    }

    fn peace_cost_modifier_answer(
        &self,
        w: &World,
        defeated: u16,
        bidder: CountryId,
        state: u32,
        recipient: u16,
        action: aoww_sim_politics::peace::PeaceAction,
        script: &Script,
    ) -> Option<bool> {
        crate::script::peace_context::peace_cost_modifier_answer(w, defeated, bidder.raw(), state, recipient, action, script)
    }

    fn autonomy_rank(&self, w: &World, tier: &str) -> Option<f64> {
        crate::sim::world_autonomy::autonomy_rank(w, tier)
    }

    fn is_faction_leader(&self, w: &World, c: CountryId) -> bool {
        crate::sim::world_autonomy::is_faction_leader(w, c.raw())
    }

    fn set_subject_autonomy(&self, w: &mut World, subject: CountryId, master: CountryId, state: &str, freedom: f64) {
        crate::sim::world_autonomy::set_subject_autonomy(w, subject, master, state, freedom);
    }

    fn volunteer_belligerent(&self, w: &World, d: &crate::sim::Division) -> u16 {
        crate::sim::volunteers::volunteer_belligerent(w, d)
    }

    fn transfer_state_ending_wars(&self, w: &mut World, state: usize, to: CountryId, limited_pairs: Option<&[(u16, u16)]>) {
        crate::script::territory::transfer_state_ending_wars(w, state, to.raw(), limited_pairs);
    }

    fn clear_air_hour_country(&self, w: &mut World, c: CountryId) {
        crate::sim::air_hour_runtime::clear_air_hour_country(w, c.raw());
    }

    fn reconcile_border_hour_units(&self, w: &mut World) {
        crate::sim::border_war::reconcile_border_hour_units(w);
    }

    fn retire_country_intelligence(&self, w: &mut World, c: CountryId) {
        crate::sim::intel_preparation::retire_country_intelligence(w, c);
    }

    fn inherit_recruitment_country(&self, w: &mut World, from: CountryId, to: u16) -> Result<(), String> {
        crate::sim::state_recruitment::inherit_recruitment_country(w, from.raw(), to)
    }

    fn reconcile_unit_fuel_buffers(&self, w: &mut World) {
        crate::sim::unit_fuel::buffers::reconcile_unit_fuel_buffers(w);
    }

    fn volunteer_opinion_milli(&self, w: &World, from: CountryId, to: CountryId) -> i64 {
        crate::sim::volunteers::volunteer_opinion_milli(w, from, to)
    }

    fn ai_accepts_licence(&self, w: &World, seller: CountryId, buyer: CountryId, equipment: Option<&str>) -> bool {
        crate::sim::license_acceptance::ai_accepts_licence(w, seller, buyer, equipment)
    }

    fn freeze_license_source_equipment(
        &self,
        w: &World,
        seller: CountryId,
        source: &aoww_economy::equipment_market::LicenseSource,
    ) -> Option<String> {
        crate::sim::licenses::license_versions::freeze_license_source(w, seller, source).ok().map(|s| s.equipment().to_string())
    }

    fn reply_named_production_license(&self, w: &mut World, seller: CountryId, request: u64, accept: bool) -> Result<(), String> {
        crate::sim::license_imports::reply_named_production_license(w, seller, request, accept).map(|_| ()).map_err(|e| e.to_string())
    }

    fn reply_license_access(&self, w: &mut World, seller: CountryId, request: u64, accept: bool) -> Result<(), String> {
        crate::sim::licenses::license_versions::reply_license_access(w, seller, request, accept).map_err(|e| e.to_string())
    }

    fn trigger_with_operation_countries(&self, w: &World, script: &aoww_script::Script, root: CountryId, target: u16) -> Option<bool> {
        crate::script::trigger_with_operation_countries(w, script, root.raw(), target)
    }

    fn declare_war_relation_with_origin(
        &self,
        w: &mut World,
        attacker: CountryId,
        defender: CountryId,
        origin: Option<aoww_sim_politics::war_goal_origins::WarGoalOrigin>,
    ) {
        crate::country_ai::diplomacy_war::declare_war_relation_with_origin(w, attacker, defender, origin);
    }

    fn character_scope_trigger(&self, w: &World, script: &aoww_script::Script, root: CountryId, character: u32) -> Option<bool> {
        crate::script::character_scope_trigger(w, script, root.raw(), character)
    }

    fn state_scope_trigger(&self, w: &World, script: &aoww_script::Script, root: CountryId, state: usize) -> Option<bool> {
        crate::script::state_scope_trigger(w, script, root.raw(), state)
    }

    fn transfer_state(&self, w: &mut World, state: usize, to: CountryId) {
        crate::script::territory::transfer_state(w, state, to.raw());
    }

    fn clear_dynamic_country_state(&self, w: &mut World, c: CountryId) {
        crate::sim::civil_war::reset::clear_dynamic_country_state(w, c.raw());
    }

    fn apply_take_targeted_decision(
        &self,
        w: &mut World,
        owner: CountryId,
        category: String,
        decision: String,
        target: crate::targeted_decision_candidates::TargetId,
    ) {
        let _ = crate::sim::world_commands::apply_commands(
            w,
            &[Command::Country(crate::sim::CountryCommand::TakeTargetedDecision { owner, category, decision, target })],
        );
    }

    fn cache_bypassed(&self) -> bool {
        crate::cache_mode::bypassed()
    }

    fn profile_scope(&self, name: &'static str) -> Option<Box<dyn Any>> {
        #[cfg(any(test, feature = "test-support"))]
        {
            let test_guard = crate::testkit::profile_phase(name);
            let runtime_guard = crate::sim::hot_profile::runtime_enabled().then(|| crate::sim::hot_profile::named(name));
            Some(Box::new((test_guard, runtime_guard)))
        }
        #[cfg(not(any(test, feature = "test-support")))]
        {
            crate::sim::hot_profile::runtime_enabled().then(|| Box::new(crate::sim::hot_profile::named(name)) as Box<dyn Any>)
        }
    }

    #[cfg(feature = "test-support")]
    fn observe_targeted_callback(
        &self,
        w: &World,
        owner: CountryId,
        target: crate::targeted_decision_candidates::TargetId,
        record: &crate::targeted_decision_data::TargetedDecisionRecord,
        kind: TargetedFinishKind,
    ) {
        crate::testkit::decision_trace::observe_callback(w, owner.raw(), target, record, kind);
    }
}
