pub(crate) mod leader_role_expiry {
    use crate::sim::politics_host::CORE_POLITICS_HOST;
    use crate::sim::{Bin, World};

    pub(crate) fn init_leader_role_expiries(w: &mut World) {
        aoww_sim_politics::leader_role_expiry::init_leader_role_expiries(w, &CORE_POLITICS_HOST);
    }

    pub(crate) fn normalize_leader_role_expiries(w: &mut World) {
        aoww_sim_politics::leader_role_expiry::normalize_leader_role_expiries(w);
    }

    pub(crate) fn next_leader_role_expiry(w: &World, after: u64) -> Option<u64> {
        aoww_sim_politics::leader_role_expiry::next_leader_role_expiry(w, after)
    }

    pub(crate) fn has_due_leader_role_expiry(w: &World, hour: u64) -> bool {
        aoww_sim_politics::leader_role_expiry::has_due_leader_role_expiry(w, hour)
    }

    pub(crate) fn tick_leader_role_expiries(w: &mut World, hour: u64) {
        aoww_sim_politics::leader_role_expiry::tick_leader_role_expiries(w, &CORE_POLITICS_HOST, hour);
    }

    pub(crate) fn clear_leader_role_expiries_country(w: &mut World, c: u16) {
        aoww_sim_politics::leader_role_expiry::clear_leader_role_expiries_country(w, c);
    }

    #[cfg(feature = "test-support")]
    pub fn leader_role_expiries_valid(world: &World) -> bool {
        aoww_sim_politics::leader_role_expiry::leader_role_expiries_valid(world)
    }

    pub(crate) fn state_leader_role_expiries(w: &mut World, b: &mut Bin) {
        aoww_sim_politics::leader_role_expiry::state_leader_role_expiries(w, b);
    }
}

pub(crate) mod leaders {
    use crate::sim::politics_host::CORE_POLITICS_HOST;
    use crate::sim::{Bin, CountryId, World};

    pub(crate) fn add_leader_skill(w: &mut World, character: u32, stat: usize, points: i32) {
        aoww_sim_politics::leaders::add_leader_skill(w, character, stat, points);
    }

    pub fn add_leader_level(w: &mut World, character: u32, levels: i32) {
        aoww_sim_politics::leaders::add_leader_level(w, character, levels);
    }

    pub fn grant_leader_xp(w: &mut World, character: u32, owner: CountryId, xp: i32) {
        aoww_sim_politics::leaders::grant_leader_xp(w, character, owner, xp);
    }

    pub(crate) fn set_leader_role(w: &mut World, character: u32, role: u8) -> bool {
        aoww_sim_politics::leaders::set_leader_role(w, &CORE_POLITICS_HOST, character, role)
    }

    pub(crate) fn change_province_modifier(w: &mut World, p: u32, id: &str, add: bool) -> bool {
        aoww_sim_politics::leaders::change_province_modifier(w, p, id, add)
    }

    pub(crate) fn leader_stats(w: &World, character: u32) -> Option<[u8; 4]> {
        aoww_sim_politics::leaders::leader_stats(w, character)
    }

    pub(crate) fn leader_level(w: &World, character: u32) -> u8 {
        aoww_sim_politics::leaders::leader_level(w, character)
    }

    pub(crate) fn tick_leader_experience(w: &mut World) {
        aoww_sim_politics::leaders::tick_leader_experience(w, &CORE_POLITICS_HOST);
    }

    pub(crate) fn state_leader_roles(world: &mut World, b: &mut Bin) {
        aoww_sim_politics::leaders::state_leader_roles(world, b);
    }

    pub(crate) fn province_modifier_values(w: &World, key: &str) -> Vec<(u32, f32)> {
        aoww_sim_politics::leaders::province_modifier_values(w, key)
    }

    pub(crate) fn state_province_modifiers(world: &mut World, b: &mut Bin) {
        aoww_sim_politics::leaders::state_province_modifiers(world, b);
    }
}

pub(crate) mod subject_levels {
    use crate::sim::World;
    use crate::sim::politics_host::CORE_POLITICS_HOST;

    pub(crate) fn factory_handovers(w: &World) -> Vec<(u16, u16, f64, f64)> {
        aoww_sim_politics::subject_levels::factory_handovers(w, &CORE_POLITICS_HOST)
    }
}

pub mod doctrine_progress {
    use crate::doctrines::DoctrineReward;
    use crate::sim::politics_host::CORE_POLITICS_HOST;
    use crate::sim::{CommandError, CountryId, World};
    pub use aoww_sim_politics::doctrine_progress::DoctrineProgress;

    pub fn sub_doctrine_check(w: &World, owner: CountryId, track: &str, sub: &str, paid: bool) -> Result<(), String> {
        aoww_sim_politics::doctrine_progress::sub_doctrine_check(w, &CORE_POLITICS_HOST, owner, track, sub, paid)
    }

    pub fn add_doctrine_mastery(w: &mut World, owner: CountryId, track: &str, amount: f64) {
        aoww_sim_politics::doctrine_progress::add_doctrine_mastery(w, &CORE_POLITICS_HOST, owner, track, amount);
    }

    pub(crate) fn active_doctrine_rewards(w: &World, owner: CountryId) -> Vec<&DoctrineReward> {
        aoww_sim_politics::doctrine_progress::active_doctrine_rewards(w, owner)
    }

    pub(crate) fn set_sub_doctrine(w: &mut World, owner: CountryId, track: &str, sub: &str, paid: bool) -> Result<(), CommandError> {
        aoww_sim_politics::doctrine_progress::set_sub_doctrine(w, &CORE_POLITICS_HOST, owner, track, sub, paid).map_err(CommandError::from)
    }

    pub(crate) fn tick_doctrine_ai(w: &mut World) {
        aoww_sim_politics::doctrine_progress::tick_doctrine_ai(w, &CORE_POLITICS_HOST);
    }
}

pub mod leader_sickness {
    use crate::sim::politics_host::CORE_POLITICS_HOST;
    use crate::sim::{Bin, CountryId, World};
    pub use aoww_sim_politics::leader_sickness::{LeaderSicknessRules, LeaderSicknessState, SicknessEpisode};

    pub(crate) fn load_rules(game_dir: &std::path::Path) -> Result<Option<LeaderSicknessRules>, String> {
        aoww_sim_politics::leader_sickness::load_rules(game_dir)
    }

    pub fn leader_sickness_info(w: &World, character: u32) -> Option<aoww_types::LeaderHealthView> {
        aoww_sim_politics::leader_sickness::leader_sickness_info(w, &CORE_POLITICS_HOST, character)
    }

    pub(crate) fn leader_sickness_immune(w: &World, character: u32, hour: u64) -> bool {
        aoww_sim_politics::leader_sickness::leader_sickness_immune(w, character, hour)
    }

    pub(crate) fn tick_leader_sickness(w: &mut World) {
        aoww_sim_politics::leader_sickness::tick_leader_sickness(w, &CORE_POLITICS_HOST);
    }

    pub(crate) fn clear_country_leader_sickness(w: &mut World, owner: CountryId) {
        aoww_sim_politics::leader_sickness::clear_country_leader_sickness(w, &CORE_POLITICS_HOST, owner);
    }

    pub(crate) fn reconcile_leader_sickness(w: &mut World) {
        aoww_sim_politics::leader_sickness::reconcile_leader_sickness(w, &CORE_POLITICS_HOST);
    }

    pub(crate) fn clear_leader_sickness_immunity(w: &mut World, character: u32) {
        aoww_sim_politics::leader_sickness::clear_leader_sickness_immunity(w, character);
    }

    pub(crate) fn state_leader_sickness(world: &mut World, b: &mut Bin) {
        aoww_sim_politics::leader_sickness::state_leader_sickness(world, &CORE_POLITICS_HOST, b);
    }

    pub(crate) fn leader_sickness_identity_valid(w: &World) -> bool {
        aoww_sim_politics::leader_sickness::leader_sickness_identity_valid(w, &CORE_POLITICS_HOST)
    }

    #[cfg(all(feature = "test-support", feature = "real-data-tests"))]
    pub fn sickness_divisions(w: &World, character: u32) -> Vec<&crate::sim::Division> {
        aoww_sim_politics::leader_sickness::sickness_divisions(w, &CORE_POLITICS_HOST, character)
    }

    #[cfg(all(feature = "test-support", feature = "real-data-tests"))]
    pub fn sickness_exposure(w: &World, character: u32, hour: u64) -> Option<f64> {
        aoww_sim_politics::leader_sickness::sickness_exposure(w, &CORE_POLITICS_HOST, character, hour)
    }

    #[cfg(all(feature = "test-support", feature = "real-data-tests"))]
    pub fn sickness_ability_modifier(w: &World, d: &crate::sim::Division, hour: u64) -> f64 {
        aoww_sim_politics::leader_sickness::sickness_ability_modifier(w, &CORE_POLITICS_HOST, d, hour)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn leader_sickness_test_world() -> (World, u32) {
        use std::collections::BTreeMap;
        use std::sync::Arc;
        let (mut w, scope, _, _) = crate::testkit::army_ability_world();
        let character = crate::sim::army_abilities::army_ability_commander(&w, CountryId(0), scope).unwrap();
        let mut terrain = BTreeMap::new();
        for d in &w.divisions {
            terrain.insert(w.st.map.defs[d.loc as usize].terrain.clone(), 1.0);
        }
        {
            let catalog = Arc::make_mut(&mut Arc::make_mut(&mut w.st).border_war_traits);
            catalog.sickness =
                Some(LeaderSicknessRules { daily_chance: 1.0, exposure_threshold: 0.75, sick_days: 2, immunity_days: 4, terrain });
            catalog.traits.entry("sick".into()).or_default().personal_modifiers =
                [("skill_bonus_factor".into(), -0.5), ("cannot_use_abilities".into(), 1.0)].into();
        }
        {
            let chars = Arc::make_mut(&mut w.people.character_data);
            for ch in &mut chars.characters {
                if let Some(role) = &mut ch.leader {
                    role.attack_skill = 4;
                    role.defense_skill = 4;
                    role.planning_skill = 4;
                    role.logistics_skill = 4;
                }
            }
        }
        Arc::make_mut(&mut w.st).character_data = w.people.character_data.clone();
        crate::sim::world_army::refresh_armies(&mut w);
        (w, character)
    }
}

pub(crate) mod leader_traits {
    use crate::game_data::LeaderInfo;
    use crate::sim::politics_host::CORE_POLITICS_HOST;
    use crate::sim::{Bin, CountryId, World};

    pub(crate) fn swap_current_leader_traits(w: &mut World, c: u16, removed: &str, added: &str) -> bool {
        aoww_sim_politics::leader_traits::swap_current_leader_traits(w, &CORE_POLITICS_HOST, c, removed, added)
    }

    pub(crate) fn swap_character_leader_traits(w: &mut World, ch: u32, ideology: Option<&str>, removed: &str, added: &str) -> bool {
        aoww_sim_politics::leader_traits::swap_character_leader_traits(w, &CORE_POLITICS_HOST, ch, ideology, removed, added)
    }

    pub(crate) fn change_character_political_trait(w: &mut World, ch: u32, ideology: Option<&str>, name: &str, add: bool) -> bool {
        aoww_sim_politics::leader_traits::change_character_political_trait(w, &CORE_POLITICS_HOST, ch, ideology, name, add)
    }

    pub(crate) fn recruit_existing_character(w: &mut World, country: CountryId, id: &str) -> Result<bool, String> {
        aoww_sim_politics::leader_traits::recruit_existing_character(w, country, id)
    }

    pub(crate) fn ideology_group_of(w: &World, name: &str) -> String {
        aoww_sim_politics::leader_traits::ideology_group_of(w, name)
    }

    pub fn sync_leader(w: &mut World, c: u16) {
        aoww_sim_politics::leader_traits::sync_leader(w, &CORE_POLITICS_HOST, c);
    }

    pub fn add_leader_role_timed(
        w: &mut World,
        c: u16,
        group: &str,
        ideology: &str,
        leader: LeaderInfo,
        promote: bool,
        expiry: Option<u64>,
    ) -> bool {
        aoww_sim_politics::leader_traits::add_leader_role_timed(w, &CORE_POLITICS_HOST, c, group, ideology, leader, promote, expiry)
    }

    pub(crate) fn promote_leader(w: &mut World, c: u16, character: &str, group: Option<&str>) -> bool {
        aoww_sim_politics::leader_traits::promote_leader(w, &CORE_POLITICS_HOST, c, character, group)
    }

    pub(crate) fn retire_current_leader(w: &mut World, c: u16) -> bool {
        aoww_sim_politics::leader_traits::retire_current_leader(w, &CORE_POLITICS_HOST, c)
    }

    pub(crate) fn retire_character_fully(w: &mut World, c: u16, character: &str) -> bool {
        aoww_sim_politics::leader_traits::retire_character_fully(w, &CORE_POLITICS_HOST, c, character)
    }

    pub(crate) fn change_leader_trait(w: &mut World, c: u16, name: &str, add: bool) -> bool {
        aoww_sim_politics::leader_traits::change_leader_trait(w, &CORE_POLITICS_HOST, c, name, add)
    }

    pub(crate) fn leader_group(w: &World, c: u16) -> &'static str {
        aoww_sim_politics::leader_traits::leader_group(w, c)
    }

    #[cfg(feature = "test-support")]
    pub fn add_leader_role(w: &mut World, c: u16, group: &str, ideology: &str, leader: LeaderInfo, promote: bool) -> bool {
        aoww_sim_politics::leader_traits::add_leader_role(w, &CORE_POLITICS_HOST, c, group, ideology, leader, promote)
    }

    pub(crate) fn state_leader_roster(w: &mut World, b: &mut Bin) {
        aoww_sim_politics::leader_traits::state_leader_roster(w, b);
    }
}

pub mod research_eligibility {
    use crate::sim::politics_host::CORE_POLITICS_HOST;
    use crate::sim::{CountryId, ResearchBonus, World};
    pub use aoww_sim_politics::research_eligibility::ResearchEligibility;

    pub(crate) fn refresh_technology_aggregates(w: &mut World, country: CountryId) {
        aoww_sim_politics::research_eligibility::refresh_technology_aggregates(w, country);
    }

    pub(crate) fn refresh_technology_effects(w: &mut World, country: CountryId) {
        aoww_sim_politics::research_eligibility::refresh_technology_effects(w, &CORE_POLITICS_HOST, country);
    }

    pub fn research_eligibility(w: &World, country: CountryId, tech: u16) -> ResearchEligibility {
        aoww_sim_politics::research_eligibility::research_eligibility(w, &CORE_POLITICS_HOST, country, tech)
    }

    pub(crate) fn research_eligibility_in_scope(w: &World, root: u16, country: CountryId, tech: u16) -> ResearchEligibility {
        aoww_sim_politics::research_eligibility::research_eligibility_in_scope(w, &CORE_POLITICS_HOST, root, country, tech)
    }

    pub(crate) fn apply_research_bonus_days(days: u32, bonus: f64) -> u32 {
        aoww_sim_politics::research_eligibility::apply_research_bonus_days(days, bonus)
    }

    pub fn preview_research_days(w: &World, country: CountryId, tech: u16) -> Option<u32> {
        aoww_sim_politics::research_eligibility::preview_research_days(w, &CORE_POLITICS_HOST, country, tech)
    }

    pub fn preview_research_bonus_desc(w: &World, country: CountryId, tech: u16) -> Option<String> {
        aoww_sim_politics::research_eligibility::preview_research_bonus_desc(w, &CORE_POLITICS_HOST, country, tech)
    }

    pub(crate) fn matching_research_bonus(w: &World, c: usize, tech: u16) -> Option<(usize, &ResearchBonus)> {
        aoww_sim_politics::research_eligibility::matching_research_bonus(w, c, tech)
    }

    pub(crate) fn preview_research_days_with_mio(w: &World, country: CountryId, tech: u16, mio: Option<u32>) -> Option<u32> {
        aoww_sim_politics::research_eligibility::preview_research_days_with_mio(w, &CORE_POLITICS_HOST, country, tech, mio)
    }

    pub(crate) fn research_base_speed_bonus(w: &World, country: CountryId, tech: u16) -> f32 {
        aoww_sim_politics::research_eligibility::research_base_speed_bonus(w, &CORE_POLITICS_HOST, country, tech)
    }
}

pub mod special_projects {
    use crate::sim::politics_host::CORE_POLITICS_HOST;
    use crate::sim::{Bin, CommandError, CountryId, World, res};
    pub use aoww_sim_politics::special_projects::{Facility, MILLI, PERCENT, POINT, ProjectFlag, ProjectState, Scientist, SpCtx};

    pub fn breakthrough_points(w: &World, c: u16, spec: u8) -> f64 {
        aoww_sim_politics::special_projects::breakthrough_points(w, c, spec)
    }

    pub fn project_state(w: &World, c: u16, p: u16) -> Option<&ProjectState> {
        aoww_sim_politics::special_projects::project_state(w, c, p)
    }

    pub fn special_project_completed(w: &World, c: u16, p: u16) -> bool {
        aoww_sim_politics::special_projects::special_project_completed(w, c, p)
    }

    pub fn scientist_country(w: &World, s: usize) -> u16 {
        aoww_sim_politics::special_projects::scientist_country(w, &CORE_POLITICS_HOST, s)
    }

    pub fn scientist_facility(w: &World, s: usize) -> Option<usize> {
        aoww_sim_politics::special_projects::scientist_facility(w, s)
    }

    pub fn scientist_level(w: &World, s: usize, spec: u8) -> u8 {
        aoww_sim_politics::special_projects::scientist_level(w, s, spec)
    }

    pub fn construction_project_cost(w: &World, c: u16, project: &crate::country_ai::Project) -> i64 {
        aoww_sim_politics::special_projects::construction_project_cost(w, c, project)
    }

    pub fn special_project_start_check(w: &World, c: u16, f: usize, p: u16) -> Result<Vec<(u8, i64)>, CommandError> {
        aoww_sim_politics::special_projects::special_project_start_check(w, &CORE_POLITICS_HOST, c, f, p).map_err(CommandError::from)
    }

    pub fn scientist_recruit_cost(w: &World, c: u16) -> f64 {
        aoww_sim_politics::special_projects::scientist_recruit_cost(w, &CORE_POLITICS_HOST, c)
    }

    pub fn sp_context(w: &World, c: u16, p: u16, facility: Option<usize>) -> SpCtx {
        aoww_sim_politics::special_projects::sp_context(w, c, p, facility)
    }

    pub(crate) fn tick_special_projects(w: &mut World) {
        aoww_sim_politics::special_projects::tick_special_projects(w, &CORE_POLITICS_HOST);
    }

    pub(crate) fn special_project_active(w: &World, c: u16, p: u16) -> bool {
        aoww_sim_politics::special_projects::special_project_active(w, c, p)
    }

    pub(crate) fn scientist_of_character(w: &World, ch: u32) -> Option<usize> {
        aoww_sim_politics::special_projects::scientist_of_character(w, ch)
    }

    pub(crate) fn add_breakthrough(w: &mut World, c: u16, spec: Option<u8>, points: f64) {
        aoww_sim_politics::special_projects::add_breakthrough(w, c, spec, points);
    }

    pub(crate) fn project_state_mut(w: &mut World, c: u16, p: u16) -> &mut ProjectState {
        aoww_sim_politics::special_projects::project_state_mut(w, c, p)
    }

    pub(crate) fn add_scientist_xp(w: &mut World, s: usize, spec: u8, xp: f64) {
        aoww_sim_politics::special_projects::add_scientist_xp(w, s, spec, xp);
    }

    pub(crate) fn add_scientist_level(w: &mut World, s: usize, spec: u8, levels: i64) {
        aoww_sim_politics::special_projects::add_scientist_level(w, s, spec, levels);
    }

    pub(crate) fn scientist_project_speed(w: &World, s: usize, project: u16) -> f64 {
        aoww_sim_politics::special_projects::scientist_project_speed(w, s, project)
    }

    pub(crate) fn add_scientist_record(
        w: &mut World,
        ch: u32,
        role: &crate::characters::ScientistRole,
        default_level: u8,
        generated: Option<String>,
    ) -> usize {
        aoww_sim_politics::special_projects::add_scientist_record(w, ch, role, default_level, generated)
    }

    pub(crate) fn generate_scientist(w: &mut World, c: u16, role: &crate::characters::ScientistRole) -> usize {
        aoww_sim_politics::special_projects::generate_scientist(w, c, role)
    }

    pub(crate) fn initialize_special_projects(w: &mut World, data: &crate::game_data::GameData) {
        aoww_sim_politics::special_projects::initialize_special_projects(w, &data.states);
    }

    pub(crate) fn initialize_historical_special_projects(w: &mut World, data: &crate::game_data::GameData) {
        for (c, history) in data.history.iter().enumerate().take(w.st.n_countries) {
            for script in &history.historical_special_projects {
                crate::script::effect_dispatch::run_effects(w, script, aoww_types::cast::to_u16(c));
            }
        }
    }

    pub(crate) fn facility_build_location_allowed(w: &World, province: u32, kind: crate::country_ai::BuildingKind) -> bool {
        aoww_sim_politics::special_projects::facility_build_location_allowed(w, province, kind)
    }

    pub(crate) fn add_special_project_facility(w: &mut World, province: u32, kind: crate::country_ai::BuildingKind) -> bool {
        aoww_sim_politics::special_projects::add_special_project_facility(w, province, kind)
    }

    pub(crate) fn remove_special_project_facility(w: &mut World, province: u32, kind: crate::country_ai::BuildingKind) {
        aoww_sim_politics::special_projects::remove_special_project_facility(w, province, kind);
    }

    pub(crate) fn special_project_resource_demand(w: &World, country: CountryId) -> [f64; res::N] {
        aoww_sim_politics::special_projects::special_project_resource_demand(w, &CORE_POLITICS_HOST, country)
    }

    pub(crate) fn start_special_project(w: &mut World, c: u16, f: usize, p: u16) -> Result<(), CommandError> {
        aoww_sim_politics::special_projects::start_special_project(w, &CORE_POLITICS_HOST, c, f, p).map_err(CommandError::from)
    }

    pub(crate) fn cancel_special_project(w: &mut World, c: u16, f: usize) -> Result<(), CommandError> {
        aoww_sim_politics::special_projects::cancel_special_project(w, &CORE_POLITICS_HOST, c, f).map_err(CommandError::from)
    }

    pub(crate) fn assign_scientist(w: &mut World, c: u16, f: usize, s: Option<u32>) -> Result<(), CommandError> {
        aoww_sim_politics::special_projects::assign_scientist(w, &CORE_POLITICS_HOST, c, f, s).map_err(CommandError::from)
    }

    pub(crate) fn recruit_scientist(w: &mut World, c: u16, spec: u8) -> Result<usize, CommandError> {
        aoww_sim_politics::special_projects::recruit_scientist(w, &CORE_POLITICS_HOST, c, spec).map_err(CommandError::from)
    }

    pub(crate) fn grant_special_project_tech(w: &mut World, c: u16, t: u16) {
        aoww_sim_politics::special_projects::grant_special_project_tech(w, &CORE_POLITICS_HOST, c, t);
    }

    pub(crate) fn complete_special_project(w: &mut World, c: u16, p: u16, facility: Option<usize>, scripted: bool) -> bool {
        aoww_sim_politics::special_projects::complete_special_project(w, &CORE_POLITICS_HOST, c, p, facility, scripted)
    }

    pub(crate) fn apply_prototype_reward(w: &mut World, ctx: SpCtx, r: u16, option: usize) -> bool {
        aoww_sim_politics::special_projects::apply_prototype_reward(w, &CORE_POLITICS_HOST, ctx, r, option)
    }

    pub(crate) fn tick_special_project_ai(world: &mut World) {
        aoww_sim_politics::special_projects::tick_special_project_ai(world, &CORE_POLITICS_HOST);
    }

    pub(crate) fn state_special_projects(w: &mut World, b: &mut Bin) {
        aoww_sim_politics::special_projects::state_special_projects(w, b);
    }

    pub(crate) fn pending_project_outputs_valid(w: &World) -> bool {
        aoww_sim_politics::special_projects::pending_project_outputs_valid(w)
    }

    pub(crate) fn reset_special_projects_of(w: &mut World, c: u16) {
        aoww_sim_politics::special_projects::reset_special_projects_of(w, &CORE_POLITICS_HOST, c);
    }
}
