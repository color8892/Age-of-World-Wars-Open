//! Thin core wrappers over `aoww_sim_ai::country_ai` using `CORE_AI_HOST`.

use crate::sim::World;
use crate::sim::ai_host::CORE_AI_HOST;
pub use aoww_country::ai::train_spoils_shares;
pub use aoww_country::ai::{
    BuildingKind, CONSUMER_GOODS, CONVERSION_COST_SHARE, CONVERT_PROVINCE, Construction, Event, MAX_FACTORIES_PER_PROJECT, Project,
    WarRecord,
};
pub use aoww_country::politics::Ideology;
mod cabinet;
pub(crate) use cabinet::fill_advisor_vacancy;

pub fn construction_free_factories(w: &World, c: u16, civ: i64) -> i64 {
    let Ok(ai) = crate::ai_runtime::try_runtime() else { return Default::default() };
    (ai.construction_free_factories)(w, &CORE_AI_HOST, c, civ)
}

pub fn build_allocation(w: &World, c: u16, civ: i64) -> Vec<i64> {
    let Ok(ai) = crate::ai_runtime::try_runtime() else { return Default::default() };
    (ai.build_allocation)(w, &CORE_AI_HOST, c, civ)
}

pub fn master_build_allowed(w: &World, builder: u16, state: u32) -> bool {
    let Ok(ai) = crate::ai_runtime::try_runtime() else { return Default::default() };
    (ai.master_build_allowed)(w, builder, state)
}

pub fn free_slots(w: &World, c: u16, state: u32, kind: BuildingKind) -> i32 {
    let Ok(ai) = crate::ai_runtime::try_runtime() else { return Default::default() };
    (ai.free_slots)(w, &CORE_AI_HOST, c, state, kind)
}

pub fn queueable_levels(w: &World, c: u16, state: u32, province: u32, kind: BuildingKind) -> i32 {
    let Ok(ai) = crate::ai_runtime::try_runtime() else { return Default::default() };
    (ai.queueable_levels)(w, &CORE_AI_HOST, c, state, province, kind)
}

pub fn unqueued_repair_levels(w: &World, c: u16) -> usize {
    let Ok(ai) = crate::ai_runtime::try_runtime() else { return Default::default() };
    (ai.unqueued_repair_levels)(w, &CORE_AI_HOST, c)
}

pub fn queue_state_repairs_check(w: &World, c: u16, state: u16) -> Result<(), String> {
    (crate::ai_runtime::try_runtime()?.queue_state_repairs_check)(w, &CORE_AI_HOST, c, state)
}

#[cfg(feature = "test-support")]
pub(crate) fn construction_budget(w: &World, c: u16, civ: i64) -> (i64, f64) {
    let Ok(ai) = crate::ai_runtime::try_runtime() else { return Default::default() };
    (ai.construction_budget)(w, &CORE_AI_HOST, c, civ)
}

#[cfg(any(test, feature = "test-support"))]
pub fn damaged_building_levels(w: &World, c: u16) -> usize {
    let Ok(ai) = crate::ai_runtime::try_runtime() else { return Default::default() };
    (ai.damaged_building_levels)(w, &CORE_AI_HOST, c)
}

pub(crate) fn queue_repairs(w: &mut World, c: u16) -> usize {
    let Ok(ai) = crate::ai_runtime::try_runtime() else { return Default::default() };
    (ai.queue_repairs)(w, &CORE_AI_HOST, c)
}

pub(crate) fn queue_state_repairs(w: &mut World, c: u16, state: u16) -> usize {
    let Ok(ai) = crate::ai_runtime::try_runtime() else { return Default::default() };
    (ai.queue_state_repairs)(w, &CORE_AI_HOST, c, state)
}

#[cfg(feature = "test-support")]
pub(crate) fn run_build_queue(w: &mut World, c: u16, civ: i64) {
    let Ok(ai) = crate::ai_runtime::try_runtime() else { return };
    (ai.run_build_queue)(w, &CORE_AI_HOST, c, civ);
}

pub(crate) fn complete_project(w: &mut World, c: u16, p: Project) -> bool {
    let Ok(ai) = crate::ai_runtime::try_runtime() else { return Default::default() };
    (ai.complete_project)(w, &CORE_AI_HOST, c, p)
}

#[cfg(feature = "test-support")]
pub(crate) fn country_ai(w: &mut World) {
    let Ok(ai) = crate::ai_runtime::try_runtime() else { return };
    (ai.country_ai)(w, &CORE_AI_HOST);
}

pub(crate) fn try_country_ai(w: &mut World) -> Result<(), String> {
    (crate::ai_runtime::try_runtime()?.try_country_ai)(w, &CORE_AI_HOST)
}

pub(crate) fn land_neighbours(w: &World) -> Vec<Vec<u16>> {
    let Ok(ai) = crate::ai_runtime::try_runtime() else { return Default::default() };
    (ai.land_neighbours)(w)
}

pub(crate) fn agency_factory_use(w: &World, c: u16) -> i64 {
    let Ok(ai) = crate::ai_runtime::try_runtime() else { return Default::default() };
    (ai.agency_factory_use)(w, &CORE_AI_HOST, c)
}

pub(crate) fn state_used_slots(w: &World, s: usize) -> i32 {
    let Ok(ai) = crate::ai_runtime::try_runtime() else { return Default::default() };
    (ai.state_used_slots)(w, &CORE_AI_HOST, s)
}

pub(crate) fn state_building_slots(w: &World, s: usize) -> i32 {
    let Ok(ai) = crate::ai_runtime::try_runtime() else { return Default::default() };
    (ai.state_building_slots)(w, &CORE_AI_HOST, s)
}

pub(crate) mod capitulation {
    use crate::sim::ai_host::CORE_AI_HOST;
    use crate::sim::{KINDS, World};

    pub(crate) fn hand_over_capitulation_spoils(
        w: &mut World,
        c: u16,
        enemies: &[u16],
        taken: &[u32],
        winner: u16,
        keep: f64,
        escaped: &std::collections::BTreeSet<u32>,
        abandoned: [i64; KINDS],
    ) {
        let Ok(ai) = crate::ai_runtime::try_runtime() else { return };
        (ai.hand_over_capitulation_spoils)(w, &CORE_AI_HOST, c, enemies, taken, winner, keep, escaped, abandoned);
    }
}

pub mod diplomacy_war {
    pub use crate::ai_runtime::{ai_calls_ally, declare_war_tension, guarantee_join_tension, justify_days, justify_tension, set_guarantee};
    use crate::sim::ai_host::CORE_AI_HOST;
    use crate::sim::{CountryId, WarGoalOrigin, World};

    pub fn diplo_status(w: &World, owner: CountryId, target: u16) -> u8 {
        let Ok(ai) = crate::ai_runtime::try_runtime() else { return Default::default() };
        (ai.diplo_status)(w, &CORE_AI_HOST, owner, target)
    }

    pub fn war_justification_check(w: &World, owner: CountryId, target: u16) -> Result<(), &'static str> {
        (crate::ai_runtime::try_runtime()?.war_justification_check)(w, &CORE_AI_HOST, owner, target)
    }

    pub fn war_declaration_check(w: &World, owner: CountryId, target: u16) -> Result<(), &'static str> {
        (crate::ai_runtime::try_runtime()?.war_declaration_check)(w, &CORE_AI_HOST, owner, target)
    }

    pub fn call_ally_check(w: &World, owner: CountryId, ally: u16, enemy: u16) -> Result<(), &'static str> {
        (crate::ai_runtime::try_runtime()?.call_ally_check)(w, &CORE_AI_HOST, owner, ally, enemy)
    }

    #[cfg(feature = "test-support")]
    pub(crate) fn finish_justifications(w: &mut World) {
        let Ok(ai) = crate::ai_runtime::try_runtime() else { return };
        (ai.finish_justifications)(w, &CORE_AI_HOST);
    }

    pub(crate) fn player_justify(w: &mut World, owner: CountryId, target: u16) {
        let Ok(ai) = crate::ai_runtime::try_runtime() else { return };
        (ai.player_justify)(w, &CORE_AI_HOST, owner, target);
    }

    pub(crate) fn player_declare(w: &mut World, owner: CountryId, target: u16) {
        let Ok(ai) = crate::ai_runtime::try_runtime() else { return };
        (ai.player_declare)(w, &CORE_AI_HOST, owner, target);
    }

    pub(crate) fn leave_faction(w: &mut World, owner: CountryId) {
        let Ok(ai) = crate::ai_runtime::try_runtime() else { return };
        (ai.leave_faction)(w, &CORE_AI_HOST, owner);
    }

    pub(crate) fn call_ally(w: &mut World, owner: CountryId, ally: u16, enemy: u16) {
        let Ok(ai) = crate::ai_runtime::try_runtime() else { return };
        (ai.call_ally)(w, &CORE_AI_HOST, owner, ally, enemy);
    }

    #[cfg(feature = "test-support")]
    pub(crate) fn declare_war_relation(w: &mut World, attacker: CountryId, defender: CountryId) {
        let Ok(ai) = crate::ai_runtime::try_runtime() else { return };
        (ai.declare_war_relation)(w, &CORE_AI_HOST, attacker, defender);
    }

    pub(crate) fn declare_war_relation_with_origin(w: &mut World, attacker: CountryId, defender: CountryId, origin: Option<WarGoalOrigin>) {
        let Ok(ai) = crate::ai_runtime::try_runtime() else { return };
        (ai.declare_war_relation_with_origin)(w, &CORE_AI_HOST, attacker, defender, origin);
    }

    pub(crate) fn declare_war(w: &mut World, attacker: CountryId, defender: CountryId) {
        let Ok(ai) = crate::ai_runtime::try_runtime() else { return };
        (ai.declare_war)(w, &CORE_AI_HOST, attacker, defender);
    }

    #[cfg(feature = "test-support")]
    pub(crate) fn declare_war_using_wargoal(w: &mut World, attacker: CountryId, defender: CountryId) {
        let Ok(ai) = crate::ai_runtime::try_runtime() else { return };
        (ai.declare_war_using_wargoal)(w, &CORE_AI_HOST, attacker, defender);
    }

    #[cfg(feature = "test-support")]
    pub(crate) fn declare_war_with_type(w: &mut World, attacker: CountryId, defender: CountryId, kind: Option<&str>) {
        let Ok(ai) = crate::ai_runtime::try_runtime() else { return };
        (ai.declare_war_with_type)(w, &CORE_AI_HOST, attacker, defender, kind);
    }

    pub(crate) fn declare_war_with_generator(
        w: &mut World,
        attacker: CountryId,
        defender: CountryId,
        kind: Option<&str>,
        generator: Option<Vec<u32>>,
    ) -> Result<(), String> {
        (crate::ai_runtime::try_runtime()?.declare_war_with_generator)(w, &CORE_AI_HOST, attacker, defender, kind, generator)
    }

    #[cfg(feature = "test-support")]
    pub(crate) fn check_capitulations(w: &mut World) {
        let Ok(ai) = crate::ai_runtime::try_runtime() else { return };
        (ai.check_capitulations)(w, &CORE_AI_HOST);
    }
}

#[cfg(feature = "test-support")]
#[path = "testkit/country_ai_runtime.rs"]
pub mod test_runtime;
