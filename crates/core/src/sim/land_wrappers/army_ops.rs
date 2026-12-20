#[path = "../land/border_war_traits.rs"]
mod border_war_traits;

#[cfg(any(test, feature = "test-support"))]
#[path = "../land/army_abilities_test_fixture.rs"]
pub mod army_abilities_fixture;

pub(crate) mod battle_capture {
    use crate::sim::World;
    use crate::sim::land_host::CORE_LAND_HOST;

    pub use aoww_sim_land::battle_capture::state_front_line;

    pub(in crate::sim) fn settle_battle_capture(w: &mut World, lost: &[i32], fought: &[u32]) {
        aoww_sim_land::battle_capture::settle_battle_capture(w, &CORE_LAND_HOST, lost, fought);
    }
}

pub(crate) mod light_tank_recon {
    use crate::sim::CountryId;
    use crate::sim::World;
    use crate::sim::land_host::CORE_LAND_HOST;

    pub(in crate::sim) fn initialize_light_tank_recon(w: &mut World, data: &crate::game_data::GameData) {
        let targets: Vec<(CountryId, bool)> = data
            .start_tables
            .iter()
            .filter(|(_, table)| table.light_recon)
            .filter_map(|(tag, table)| data.tag(tag).map(|id| (CountryId(id), table.grandfather_radio)))
            .collect();
        let has_no_step_back = data.installed_dlcs.contains("No Step Back");
        aoww_sim_land::light_tank_recon::initialize_light_tank_recon(
            w,
            &CORE_LAND_HOST,
            &targets,
            has_no_step_back,
            &mut |world, owner| {
                if let Some(history) = data.history.get(owner.index()) {
                    for script in &history.light_recon_designs {
                        crate::script::effect_dispatch::run_effects(world, script, owner.raw());
                    }
                }
            },
        );
    }
}

pub mod battle_plan {
    use crate::sim::land_host::CORE_LAND_HOST;
    use crate::sim::{BattlePlanCommand, CommandError, CountryId, World};
    pub use aoww_sim_land::battle_plan::{
        ForecastStep, LineKind, border_plan_path, nearest_line, plan_forecast, plan_path, plan_root, plans_through,
        preview_battle_plan_path,
    };

    pub(in crate::sim) fn apply_battle_plan(w: &mut World, cmd: &BattlePlanCommand) -> Result<(), CommandError> {
        let _ = &CORE_LAND_HOST;
        match cmd {
            BattlePlanCommand::CreateBattlePlan { owner, kind, points, divisions, parent } => {
                aoww_sim_land::battle_plan::create_battle_plan(w, *owner, *kind, points, divisions, *parent)
            }
            BattlePlanCommand::ExecuteBattlePlans { owner, execute } => {
                aoww_sim_land::battle_plan::execute_battle_plans(w, *owner, *execute)
            }
            BattlePlanCommand::DeleteBattlePlan { owner, plan_id } => aoww_sim_land::battle_plan::delete_battle_plan(w, *owner, *plan_id),
        }
        .map_err(CommandError::from)
    }

    pub(in crate::sim) fn detach_from_plans(w: &mut World, owner: CountryId, ids: &[u32]) {
        aoww_sim_land::battle_plan::detach_from_plans(w, owner, ids);
    }

    pub(in crate::sim) fn assign_battle_plans(w: &mut World) {
        aoww_sim_land::battle_plan::assign_battle_plans(w);
    }
}

pub(crate) mod land_tactics {
    pub use aoww_sim_land::land_tactics::{
        PREFERRED_TACTIC_COST, PreferredTactic, TacticEnvironment, UNPREFERABLE_TACTICS, state_land_tactics, unlocked_tactics,
    };
}

pub mod army_abilities {
    use crate::sim::land_host::CORE_LAND_HOST;
    use crate::sim::{BTreeMap, Bin, CommandError, CountryId, Division, HashMap, World};
    pub use aoww_sim_land::army_abilities::{
        AbilityCombatModifiers, ActiveArmyAbility, ArmyAbilityActivationPlan, ArmyAbilityScope, army_ability_battalions, army_ability_hour,
        army_ability_scope_divisions, has_due_army_ability_charge, next_army_ability_change,
    };

    pub fn army_ability_cancel_check(w: &World, owner: CountryId, scope: ArmyAbilityScope, ability: &str) -> Result<usize, CommandError> {
        aoww_sim_land::army_abilities::army_ability_cancel_check(w, owner, scope, ability).map_err(CommandError::from)
    }

    pub(crate) fn ability_combat_snapshot(w: &World, hour: u64) -> Vec<(u32, AbilityCombatModifiers)> {
        aoww_sim_land::army_abilities::ability_combat_snapshot(w, &CORE_LAND_HOST, hour)
    }

    pub(in crate::sim) fn ability_combat_snapshot_with_distances(
        w: &World,
        hour: u64,
        precomputed_distances: Option<&HashMap<u32, u32>>,
    ) -> Vec<(u32, AbilityCombatModifiers)> {
        aoww_sim_land::army_abilities::ability_combat_snapshot_with_distances(w, &CORE_LAND_HOST, hour, precomputed_distances)
    }

    pub fn army_ability_commander(w: &World, owner: CountryId, scope: ArmyAbilityScope) -> Option<u32> {
        aoww_sim_land::army_abilities::army_ability_commander(w, &CORE_LAND_HOST, owner, scope)
    }

    pub fn army_ability_cost(w: &World, owner: CountryId, scope: ArmyAbilityScope, ability: &str) -> Option<i32> {
        aoww_sim_land::army_abilities::army_ability_cost(w, &CORE_LAND_HOST, owner, scope, ability)
    }

    pub fn army_ability_activation_check(
        w: &World,
        owner: CountryId,
        scope: ArmyAbilityScope,
        ability: &str,
    ) -> Result<ArmyAbilityActivationPlan, CommandError> {
        aoww_sim_land::army_abilities::army_ability_activation_check(w, &CORE_LAND_HOST, owner, scope, ability).map_err(CommandError::from)
    }

    pub fn army_ability_strength(w: &World, r: &ActiveArmyAbility, hour: u64) -> f32 {
        aoww_sim_land::army_abilities::army_ability_strength(w, &CORE_LAND_HOST, r, hour)
    }

    pub(crate) fn unit_leader_has_ability(w: &World, commander: u32, ability: &str) -> bool {
        aoww_sim_land::army_abilities::unit_leader_has_ability(w, &CORE_LAND_HOST, commander, ability)
    }

    pub(crate) fn unit_leader_leading_army_group(w: &World, commander: u32) -> bool {
        aoww_sim_land::army_abilities::unit_leader_leading_army_group(w, &CORE_LAND_HOST, commander)
    }

    pub(crate) fn activate_army_ability(
        w: &mut World,
        owner: CountryId,
        scope: ArmyAbilityScope,
        ability: &str,
    ) -> Result<(), CommandError> {
        aoww_sim_land::army_abilities::activate_army_ability(w, &CORE_LAND_HOST, owner, scope, ability).map_err(CommandError::from)
    }

    pub(crate) fn cancel_army_ability(w: &mut World, owner: CountryId, scope: ArmyAbilityScope, ability: &str) -> Result<(), CommandError> {
        aoww_sim_land::army_abilities::cancel_army_ability(w, &CORE_LAND_HOST, owner, scope, ability).map_err(CommandError::from)
    }

    pub(crate) fn ability_values_by_division(w: &World, keys: &[&str], hour: u64) -> BTreeMap<u32, Vec<f32>> {
        aoww_sim_land::army_abilities::ability_values_by_division(w, &CORE_LAND_HOST, keys, hour)
    }

    pub(crate) fn ability_march_snapshot(w: &World, hour: u64) -> Vec<(u32, crate::sim::combat::AbilityMarch)> {
        aoww_sim_land::army_abilities::ability_march_snapshot(w, &CORE_LAND_HOST, hour)
    }

    pub(crate) fn settle_ability_war_support(w: &mut World, lost: &[i32], hour: u64) {
        aoww_sim_land::army_abilities::settle_ability_war_support(w, &CORE_LAND_HOST, lost, hour);
    }

    pub(in crate::sim) fn charge_toggle_army_abilities(w: &mut World, hour: u64) {
        aoww_sim_land::army_abilities::charge_toggle_army_abilities(w, &CORE_LAND_HOST, hour);
    }

    pub(in crate::sim) fn army_ability_planning_speed_for_day(w: &World, d: &Division, day: u32) -> f32 {
        aoww_sim_land::army_abilities::army_ability_planning_speed_for_day(w, &CORE_LAND_HOST, d, day)
    }

    pub(in crate::sim) fn add_active_army_ability_modifiers(
        w: &World,
        mods: &mut crate::modifiers::CountryMods,
        division: &Division,
        keys: &[&str],
    ) {
        aoww_sim_land::army_abilities::add_active_army_ability_modifiers(w, &CORE_LAND_HOST, mods, division, keys);
    }

    pub(crate) fn reconcile_army_abilities(w: &mut World) {
        aoww_sim_land::army_abilities::reconcile_army_abilities(w, &CORE_LAND_HOST);
    }

    pub(in crate::sim) fn state_army_abilities(w: &mut World, b: &mut Bin) {
        aoww_sim_land::army_abilities::state_army_abilities(w, &CORE_LAND_HOST, b);
    }

    pub(crate) fn army_abilities_valid(w: &World) -> bool {
        aoww_sim_land::army_abilities::army_abilities_valid(w, &CORE_LAND_HOST)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub use super::army_abilities_fixture as fixture;
}

pub mod army_hq {
    use crate::sim::land_host::CORE_LAND_HOST;
    use crate::sim::{ArmyAbilityScope, CommandError, CountryId, Division, HashMap, World};
    pub use aoww_sim_land::army_hq::{
        ArmyHqDeployment, DeployedHqIndex, DeployedHqStats, army_hq_hourly_work, army_hq_movement_modifiers_with_index, army_hq_roots,
        state_army_hq,
    };

    pub fn army_hq_redeployment_check(w: &World, owner: CountryId, scope: ArmyAbilityScope, division: u32) -> Result<(), CommandError> {
        aoww_sim_land::army_hq::army_hq_redeployment_check(w, &CORE_LAND_HOST, owner, scope, division).map_err(CommandError::from)
    }

    pub(crate) fn set_army_hq_root(w: &mut World, owner: CountryId, scope: ArmyAbilityScope, root: u32) -> Result<(), CommandError> {
        aoww_sim_land::army_hq::set_army_hq_root(w, owner, scope, root).map_err(CommandError::from)
    }

    pub(crate) fn deploy_army_hq(
        w: &mut World,
        owner: CountryId,
        scope: ArmyAbilityScope,
        template: u8,
        province: u32,
    ) -> Result<u32, CommandError> {
        aoww_sim_land::army_hq::deploy_army_hq(w, &CORE_LAND_HOST, owner, scope, template, province).map_err(CommandError::from)
    }

    pub(crate) fn withdraw_army_hq(w: &mut World, owner: CountryId, scope: ArmyAbilityScope) -> Result<(), CommandError> {
        aoww_sim_land::army_hq::withdraw_army_hq(w, &CORE_LAND_HOST, owner, scope).map_err(CommandError::from)
    }

    pub(crate) fn set_army_hq_proximity(
        w: &mut World,
        owner: CountryId,
        scope: ArmyAbilityScope,
        proximity: u8,
    ) -> Result<(), CommandError> {
        aoww_sim_land::army_hq::set_army_hq_proximity(w, owner, scope, proximity).map_err(CommandError::from)
    }

    pub(crate) fn redeploy_army_hq(w: &mut World, owner: CountryId, scope: ArmyAbilityScope, division: u32) -> Result<(), CommandError> {
        aoww_sim_land::army_hq::redeploy_army_hq(w, &CORE_LAND_HOST, owner, scope, division).map_err(CommandError::from)
    }

    pub(crate) fn army_hq_defeat_receipt(w: &World, d: &Division, captor: u16, hour: u64) -> Option<(u16, u32, u16, u32, u64)> {
        aoww_sim_land::army_hq::army_hq_defeat_receipt(w, d, captor, hour)
    }

    pub(in crate::sim) fn army_hq_communications_snapshot(w: &World, hour: u64) -> HashMap<u32, u32> {
        aoww_sim_land::army_hq::army_hq_communications_snapshot(w, &CORE_LAND_HOST, hour)
    }

    #[cfg(feature = "test-support")]
    pub(crate) fn army_hq_modifier_scalings(w: &World, hour: u64) -> Vec<(u32, f32, f32)> {
        aoww_sim_land::army_hq::army_hq_modifier_scalings(w, &CORE_LAND_HOST, hour)
    }

    pub(in crate::sim) fn add_deployed_hq_modifiers(
        w: &World,
        mods: &mut crate::modifiers::CountryMods,
        d: &Division,
        keys: &[&str],
        hour: u64,
    ) {
        aoww_sim_land::army_hq::add_deployed_hq_modifiers(w, &CORE_LAND_HOST, mods, d, keys, hour);
    }

    pub(in crate::sim) fn deployed_hq_modifier(w: &World, d: &Division, key: &str, hour: u64) -> f64 {
        aoww_sim_land::army_hq::deployed_hq_modifier(w, &CORE_LAND_HOST, d, key, hour)
    }

    pub(in crate::sim) fn deployed_hq_index(w: &World, hour: u64) -> DeployedHqIndex {
        aoww_sim_land::army_hq::deployed_hq_index(w, &CORE_LAND_HOST, hour)
    }

    pub(in crate::sim) fn division_supply_need(w: &World, d: &Division, province: &[(u32, f32)], hour: u64) -> i32 {
        aoww_sim_land::army_hq::division_supply_need(w, &CORE_LAND_HOST, d, province, hour)
    }

    pub(crate) fn advance_army_hq(w: &mut World, hour: u64) {
        aoww_sim_land::army_hq::advance_army_hq(w, &CORE_LAND_HOST, hour);
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn reconcile_army_hq(w: &mut World) {
        aoww_sim_land::army_hq::reconcile_army_hq(w, &CORE_LAND_HOST);
    }

    pub(crate) fn army_hq_valid(w: &World) -> bool {
        aoww_sim_land::army_hq::army_hq_valid(w, &CORE_LAND_HOST)
    }
}

pub(crate) mod border_war {
    use crate::sim::land_host::CORE_LAND_HOST;
    use crate::sim::{Bin, CountryId, World};

    pub use super::border_war_traits::{BorderWarTraitCatalog, load as load_border_war_traits};
    pub use aoww_sim_land::border_war::{
        BorderWar, BorderWarEnd, BorderWarSide, border_war_between, country_has_border_war, has_border_war_with, set_border_war_data,
        state_has_border_war,
    };

    pub(crate) fn select_border_war_leader(w: &World, country: CountryId, score: Option<&crate::pdx::Script>, root: u16) -> Option<u32> {
        aoww_sim_land::border_war::select_border_war_leader(w, &CORE_LAND_HOST, country, score, CountryId(root))
    }

    pub(crate) fn character_in_border_war(w: &World, character: u32) -> bool {
        aoww_sim_land::border_war::character_in_border_war(w, &CORE_LAND_HOST, character)
    }

    pub(crate) fn start_border_war(w: &mut World, war: BorderWar) -> bool {
        aoww_sim_land::border_war::start_border_war(w, &CORE_LAND_HOST, war)
    }

    pub(crate) fn end_border_war(world: &mut World, a: u32, d: u32, end: BorderWarEnd) -> bool {
        aoww_sim_land::border_war::end_border_war(world, &CORE_LAND_HOST, a, d, end)
    }

    pub(in crate::sim) fn border_war_dig_in_modifiers(w: &World, division: u32) -> (f64, f64, f64) {
        aoww_sim_land::border_war::border_war_dig_in_modifiers(w, &CORE_LAND_HOST, division)
    }

    pub(in crate::sim) fn border_war_participant_ids(w: &World) -> std::collections::BTreeSet<u32> {
        aoww_sim_land::border_war::border_war_participant_ids(w, &CORE_LAND_HOST)
    }

    pub(crate) fn reconcile_border_hour_units(w: &mut World) {
        aoww_sim_land::border_war::reconcile_border_hour_units(w, &CORE_LAND_HOST);
    }

    pub(crate) fn border_hour_state_valid(w: &World) -> bool {
        aoww_sim_land::border_war::border_hour_state_valid(w, &CORE_LAND_HOST)
    }

    pub(crate) fn tick_border_wars_hour(world: &mut World, hour: u64) {
        aoww_sim_land::border_war::tick_border_wars_hour(world, &CORE_LAND_HOST, hour);
    }

    pub(in crate::sim) fn state_border_wars(world: &mut World, b: &mut Bin) {
        aoww_sim_land::border_war::state_border_wars(world, &CORE_LAND_HOST, b);
    }
}

pub(crate) mod land_reserves {
    pub use aoww_sim_land::land_reserves::{reconcile_land_reserves, state_land_reserves};
}

pub(crate) mod railway_guns {
    use crate::sim::World;
    use crate::sim::land_host::CORE_LAND_HOST;

    pub(crate) fn ai_railway_guns(w: &mut World) {
        aoww_sim_land::railway_guns::ai_railway_guns(w, &CORE_LAND_HOST);
    }
}
