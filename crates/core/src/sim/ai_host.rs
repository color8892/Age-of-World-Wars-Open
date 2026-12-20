use crate::sim::{CountryId, World};
use aoww_ai_api::AiHost;
use aoww_country::ai::BuildingKind;
use aoww_country::pools::ConscriptionLaw;
use aoww_diplomacy::tension::TensionCause;
use aoww_logistics::lots::KINDS;
use aoww_world::state::war_goal_origins::WarGoalOrigin;
use aoww_world::types::Division;

#[path = "ai_host/construction.rs"]
mod construction;
#[path = "ai_host/operations.rs"]
mod operations;

pub(crate) struct CoreAiHost;
pub(crate) static CORE_AI_HOST: CoreAiHost = CoreAiHost;

impl AiHost for CoreAiHost {
    fn independent_modifier_reads(&self) -> bool {
        crate::script::independent_modifier_reads()
    }

    fn is_ally(&self, w: &World, a: CountryId, b: CountryId) -> bool {
        crate::sim::world_autonomy::is_ally(w, a.raw(), b.raw())
    }

    fn exile_host(&self, w: &World, country: CountryId) -> Option<CountryId> {
        crate::sim::exile::exile_host(w, country.raw()).map(CountryId)
    }

    fn hot_profile_named(&self, label: &'static str) -> Option<Box<dyn std::any::Any>> {
        crate::sim::hot_profile::runtime_enabled().then(|| Box::new(crate::sim::hot_profile::named(label)) as Box<dyn std::any::Any>)
    }

    fn profile_phase(&self, _label: &'static str) -> Option<Box<dyn std::any::Any>> {
        #[cfg(any(test, feature = "test-support"))]
        {
            Some(Box::new(crate::testkit::profile_phase(_label)))
        }
        #[cfg(not(any(test, feature = "test-support")))]
        {
            None
        }
    }

    fn refresh_infra_at(&self, w: &mut World, province: usize) {
        crate::sim::world_map_state::refresh_infra_at(w, province);
    }

    fn add_tension(&self, w: &mut World, amount: i32, cause: TensionCause, source: CountryId, target: u16) {
        crate::sim::air_navy::add_tension(w, amount, cause, source.raw(), target);
    }

    fn fire_on_action(&self, w: &mut World, name: &str, root: CountryId, from: u16) {
        crate::sim::world_decisions::fire_on_action(w, name, root.raw(), from);
    }

    fn expire_decisions(&self, w: &mut World) {
        crate::sim::world_decisions::expire_decisions(w);
    }

    fn ai_targeted_decisions(&self, w: &mut World) {
        crate::sim::targeted_decision_ai::ai_targeted_decisions(w);
    }

    fn ai_railway_guns(&self, w: &mut World) {
        crate::sim::railway_guns::ai_railway_guns(w);
    }

    fn historical_focus_plan<'a>(&self, w: &'a World, country: CountryId) -> Option<&'a [String]> {
        crate::script::historical_focus_plan(w, country.raw())
    }

    fn build_strategy(&self, w: &World, country: CountryId) -> aoww_ai_api::BuildStrategy {
        let holds = |s: &Option<crate::pdx::Script>| {
            s.as_ref().is_none_or(|s| crate::script::conditions::trigger(w, s, country.raw()) == Some(true))
        };
        let mut out = aoww_ai_api::BuildStrategy::default();
        for plan in &w.st.game_rules.build_strategies {
            if !holds(&plan.allowed) || !holds(&plan.enable) {
                continue;
            }
            for e in &plan.builds {
                if let Some(kind) = BuildingKind::from_vanilla_id(&e.id) {
                    out.builds.push((kind, e.target, e.value));
                }
            }
            for (id, n) in &plan.targets {
                if let Some(kind) = BuildingKind::from_vanilla_id(id) {
                    out.targets.push((kind, aoww_types::cast::to_u32((*n).max(0))));
                }
            }
        }
        out
    }

    fn note_reward_failure(&self, w: &mut World, country: CountryId, key: &str) {
        crate::script::note_reward_failure(w, country, key);
    }

    fn add_autonomy_score(&self, w: &mut World, country: CountryId, amount: f64) {
        crate::sim::world_autonomy::add_autonomy_score(w, country, amount);
    }

    fn is_puppet(&self, w: &World, country: CountryId) -> bool {
        crate::sim::world_autonomy::is_puppet(w, country.raw())
    }

    fn is_puppet_of(&self, w: &World, subject: CountryId, master: u16) -> bool {
        crate::sim::world_autonomy::is_puppet_of(w, subject.raw(), master)
    }

    fn master(&self, w: &World, country: CountryId) -> Option<CountryId> {
        crate::sim::world_autonomy::master(w, country.raw()).map(CountryId)
    }

    fn is_faction_leader(&self, w: &World, country: CountryId) -> bool {
        crate::sim::world_autonomy::is_faction_leader(w, country.raw())
    }

    fn same_faction(&self, w: &World, a: CountryId, b: u16) -> bool {
        crate::sim::world_autonomy::same_faction(w, a.raw(), b)
    }

    fn change_faction_membership(&self, w: &mut World, member: CountryId, next: Option<u16>) -> bool {
        crate::sim::faction_membership::change_faction_membership(w, member.raw(), next)
    }

    fn non_aggression_until(&self, w: &World, a: CountryId, b: u16) -> Option<u32> {
        crate::diplomacy::non_aggression_until(w, a.raw(), b)
    }

    fn has_truce(&self, w: &World, a: CountryId, b: u16) -> bool {
        crate::sim::peace::lifecycle::has_truce(w, a.raw(), b)
    }

    fn truce_break_cost(&self, w: &World, a: CountryId, b: u16) -> Option<i32> {
        crate::sim::peace::lifecycle::truce_break_cost(w, a.raw(), b)
    }

    fn settle_war_join(&self, w: &mut World, ally: CountryId, enemy: u16) -> bool {
        crate::sim::peace::lifecycle::settle_war_join(w, ally.raw(), enemy)
    }

    fn has_usable_wargoal(&self, w: &World, owner: CountryId, target: u16) -> bool {
        crate::sim::wargoals::has_usable_wargoal(w, owner, target)
    }

    fn consume_wargoal_target(&self, w: &mut World, owner: CountryId, target: u16) -> bool {
        crate::sim::wargoals::consume_wargoal_target(w, owner, target)
    }

    fn grant_wargoal(&self, w: &mut World, country: CountryId, target: u16, kind: Option<&str>) -> Result<(), String> {
        crate::sim::wargoals::grant_wargoal(w, country, target, kind)
    }

    fn expire_wargoals(&self, w: &mut World) {
        crate::sim::wargoals::expire_wargoals(w);
    }

    fn wargoal_book_valid(&self, w: &World) -> bool {
        crate::sim::wargoals::wargoal_book_valid(w)
    }

    fn wargoal_generator_states_valid(&self, w: &World, states: &[u32]) -> bool {
        crate::sim::wargoals::wargoal_generator_states_valid(w, states)
    }

    fn check_war_coalition_relation(
        &self,
        w: &World,
        attacker: CountryId,
        defender: CountryId,
        parent: Option<(u16, u16)>,
    ) -> Result<(), String> {
        crate::sim::peace::war_coalitions::check_war_coalition_relation(w, attacker, defender, parent)
    }

    fn prune_war_coalitions(&self, w: &mut World) {
        crate::sim::peace::war_coalitions::prune_war_coalitions(w);
    }

    fn record_war_coalition_relation(&self, w: &mut World, attacker: CountryId, defender: CountryId, parent: Option<(u16, u16)>) -> bool {
        crate::sim::peace::war_coalitions::record_war_coalition_relation(w, attacker, defender, parent).is_ok()
    }

    fn record_war_goal_origin_with_selections(&self, w: &mut World, origin: WarGoalOrigin) -> bool {
        crate::sim::war_goal_origins::record_war_goal_origin_with_selections(
            w,
            CountryId(origin.owner),
            origin.target,
            origin.kinds,
            origin.untyped,
            origin.selections,
        )
        .is_ok()
    }

    fn prune_war_goal_origins(&self, w: &mut World) {
        crate::sim::war_goal_origins::prune_war_goal_origins(w);
    }

    fn clear_war_goal_origins_of(&self, w: &mut World, country: CountryId) {
        crate::sim::war_goal_origins::clear_war_goal_origins_of(w, country);
    }

    fn tick_peace_conferences(&self, w: &mut World) {
        crate::sim::peace::tick_peace_conferences(w);
    }

    fn hold_peace_conference(&self, w: &mut World, loser: CountryId) -> bool {
        crate::sim::peace::hold_peace_conference(w, loser.raw())
    }

    fn may_generate_wargoals(&self, w: &World, country: CountryId) -> bool {
        crate::sim::rules::may_generate_wargoals(w, country.raw())
    }

    fn restricted_subject(&self, w: &World, country: CountryId) -> bool {
        crate::sim::rules::restricted_subject(w, country.raw())
    }

    fn operative_holding_agency(&self, w: &World, country: CountryId) -> bool {
        crate::sim::operative_events::operative_holding_agency(w, country)
    }

    fn retire_country_intelligence(&self, w: &mut World, country: CountryId) {
        crate::sim::intel_preparation::retire_country_intelligence(w, country);
    }

    fn enact_conscription(&self, w: &mut World, country: CountryId, law: ConscriptionLaw) -> bool {
        crate::sim::cmd_country::enact_conscription(w, country, law)
    }

    fn fill_advisor_vacancy(&self, w: &mut World, country: CountryId, budget: i32) {
        crate::country_ai::fill_advisor_vacancy(w, country, budget);
    }

    fn civil_war_between(&self, w: &World, a: CountryId, b: u16) -> bool {
        crate::sim::civil_war::civil_war_between(w, a.raw(), b).is_some()
    }

    fn in_civil_war(&self, w: &World, country: CountryId) -> bool {
        crate::sim::civil_war::in_civil_war(w, country.raw())
    }

    fn inherit_civil_war_loser(&self, w: &mut World, winner: CountryId, loser: u16) -> bool {
        crate::sim::civil_war::inherit_civil_war_loser(w, winner.raw(), loser)
    }

    fn country_collaboration_raw(&self, w: &World, owner: CountryId, target: u16) -> Result<i64, String> {
        crate::sim::country_collaboration::country_collaboration_raw(w, owner.raw(), target)
    }

    fn release_country_garrison(&self, w: &mut World, country: CountryId) -> Result<(), String> {
        crate::sim::occupation::release_country_garrison(w, country)
    }

    fn gie_host_for(&self, w: &World, country: CountryId, enemies: &[u16]) -> Option<CountryId> {
        crate::sim::exile::gie_host_for(w, country.raw(), enemies).map(CountryId)
    }

    fn capitulate_into_exile(&self, w: &mut World, country: CountryId, host: CountryId, enemies: &[u16], taken: &[u32], winner: u16) {
        crate::sim::exile::capitulate_into_exile(w, country.raw(), host.raw(), enemies, taken, winner);
    }

    fn inherit_recruitment_country(&self, w: &mut World, loser: CountryId, winner: u16) -> Result<(), String> {
        crate::sim::state_recruitment::inherit_recruitment_country(w, loser.raw(), winner)
    }

    fn reconcile_land_reserves(&self, w: &mut World) {
        crate::sim::land_reserves::reconcile_land_reserves(w);
    }

    fn reconcile_naval_organization(&self, w: &mut World) {
        crate::sim::naval_organization::reconcile_naval_organization(w);
    }

    fn reconcile_naval_runtime(&self, w: &mut World) {
        crate::sim::naval_ships::reconcile_naval_runtime(w);
    }

    fn reconcile_unit_fuel_buffers(&self, w: &mut World) {
        crate::sim::unit_fuel::buffers::reconcile_unit_fuel_buffers(w);
    }

    fn reconcile_captured_army_leaders(&self, w: &mut World) {
        crate::sim::captured_army_leaders::reconcile_captured_army_leaders(w);
    }

    fn train_inventory_valid(&self, w: &World) -> bool {
        crate::sim::train_inventory::train_inventory_valid(w)
    }

    fn take_train_stock(&self, w: &mut World, owner: CountryId, want: i64) -> Result<i64, String> {
        crate::sim::train_inventory::take_train_stock(w, owner, want).map(|(taken, _)| taken)
    }

    fn transfer_train_stock(&self, w: &mut World, from: CountryId, to: u16, want: i64) -> Result<i64, String> {
        crate::sim::train_inventory::transfer_train_stock(w, from.raw(), to, want)
    }

    fn division_equipment_held(&self, w: &World, div: &Division) -> [i64; KINDS] {
        crate::sim::equipment_readiness::division_equipment_held(w, div)
    }
}
