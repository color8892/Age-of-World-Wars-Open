//! `CoreEconomyHost` bridges `aoww-sim-economy` to `aoww-core`'s diplomacy, script, trade, air, naval, and land systems.
use crate::pdx::Script;
use crate::sim::command_error::{CommandError, RejectionKind};
use crate::sim::{CountryId, World};
use aoww_data::doctrines::DoctrineReward;
use aoww_diplomacy::requests::RequestKind;
use aoww_logistics::lots::EquipmentLots;
use aoww_sim_economy::{EconomyCommandError, EconomyHost};

#[path = "economy_host/equipment.rs"]
mod equipment;
#[path = "economy_host/production.rs"]
mod production;

pub(crate) struct CoreEconomyHost;

pub(crate) const CORE_ECONOMY_HOST: CoreEconomyHost = CoreEconomyHost;

pub(crate) fn economy_error_from_command(error: CommandError) -> EconomyCommandError {
    match error {
        CommandError::Forbidden(s) => EconomyCommandError::forbidden(s),
        CommandError::Insufficient(s) => EconomyCommandError::insufficient(s),
        CommandError::Conflict(s) => EconomyCommandError::conflict(s),
        CommandError::Invalid(s) => EconomyCommandError::invalid(s),
        CommandError::NotFound(s) => EconomyCommandError::not_found(s),
        CommandError::Stale(s) => EconomyCommandError::stale(s),
        CommandError::MissingTechnology { what, items } => EconomyCommandError::MissingTechnology { what, items },
        CommandError::Detailed { kind, reason } => match kind {
            RejectionKind::Forbidden => EconomyCommandError::forbidden(reason),
            RejectionKind::Insufficient => EconomyCommandError::insufficient(reason),
            RejectionKind::Conflict => EconomyCommandError::conflict(reason),
            RejectionKind::Invalid => EconomyCommandError::invalid(reason),
            RejectionKind::NotFound => EconomyCommandError::not_found(reason),
            RejectionKind::Stale => EconomyCommandError::stale(reason),
            _ => EconomyCommandError::Refusal(reason),
        },
        other => EconomyCommandError::Refusal(other.to_string()),
    }
}

impl EconomyHost for CoreEconomyHost {
    fn independent_modifier_reads(&self) -> bool {
        crate::script::independent_modifier_reads()
    }

    fn can_request(&self, w: &World, from: u16, to: u16, kind: RequestKind) -> bool {
        crate::diplomacy::can_request(w, from, to, kind)
    }

    fn send_diplomatic_request(&self, w: &mut World, from: u16, to: u16, kind: RequestKind) {
        crate::diplomacy::send_diplomatic_request(w, from, to, kind);
    }

    fn checked_script_opinion_milli(&self, w: &World, from: u16, to: u16, trade: bool) -> Option<i64> {
        crate::sim::opinion_modifiers::checked_script_opinion_milli(w, from, to, trade)
    }

    fn diplomatic_opinion_milli(&self, w: &World, from: u16, to: u16) -> Option<i64> {
        crate::sim::opinion_modifiers::diplomatic_opinion_milli(w, from, to)
    }

    fn relation_license_modifier_raw(&self, w: &World, owner: CountryId, target: CountryId, key: &str) -> Option<i64> {
        crate::sim::relation_modifiers::relation_license_modifier_raw(w, owner, target, key)
    }

    fn remember_leased_ic(&self, w: &mut World, sender: CountryId, receiver: CountryId, ic: f64) {
        crate::sim::relations::remember_leased_ic(w, sender, receiver, ic);
    }

    fn add_autonomy_score(&self, w: &mut World, country: CountryId, score: f64) {
        crate::sim::world_autonomy::add_autonomy_score(w, country, score);
    }

    fn has_usable_wargoal(&self, w: &World, country: CountryId, target: u16) -> bool {
        crate::sim::wargoals::has_usable_wargoal(w, country, target)
    }

    fn in_civil_war(&self, w: &World, c: u16) -> bool {
        crate::sim::civil_war::in_civil_war(w, c)
    }

    fn exile_host(&self, w: &World, c: u16) -> Option<u16> {
        crate::sim::exile::exile_host(w, c)
    }

    fn script_trigger(&self, w: &World, script: &Script, country: CountryId) -> Option<bool> {
        crate::script::conditions::trigger(w, script, country.raw())
    }

    fn trigger_in_country(&self, w: &World, script: &Script, root: CountryId, scope: CountryId) -> bool {
        crate::script::conditions::trigger_in_country(w, script, root.raw(), scope.raw()) == Some(true)
    }

    fn trigger_with_country_from(&self, w: &World, script: &Script, country: CountryId, from: u16) -> Option<bool> {
        crate::script::trigger_with_country_from(w, script, country.raw(), from)
    }

    fn held_advisor_role(&self, w: &World, owner: CountryId, token: &str) -> Result<Option<(u32, u32)>, String> {
        crate::sim::advisor_traits::held_advisor_role(w, owner, token)
    }

    fn advisor_trait_changes(&self, w: &World, character: &str, role: u32) -> Result<Vec<(String, i64)>, String> {
        crate::sim::advisor_traits::advisor_trait_changes(w, character, role)
    }

    fn active_doctrine_rewards<'a>(&self, w: &'a World, owner: CountryId) -> Vec<&'a DoctrineReward> {
        crate::sim::doctrine_progress::active_doctrine_rewards(w, owner)
    }

    fn leader_group(&self, w: &World, c: u16) -> &'static str {
        crate::sim::leader_traits::leader_group(w, c)
    }

    fn selected_targeted_decision_ids(&self, w: &World, owner: CountryId) -> Result<Vec<(String, String)>, String> {
        crate::sim::targeted_runtime_state::selected_targeted_instances(w, owner)
            .map(|iter| iter.map(|inst| (inst.category_id.clone(), inst.decision_id.clone())).collect())
    }

    fn free_convoys(&self, w: &World, owner: CountryId) -> i64 {
        crate::sim::naval_invasion::free_convoys(w, owner)
    }

    fn take_train_model_stock(&self, w: &mut World, owner: CountryId, model: u32, want: i64) -> Result<(i64, EquipmentLots), String> {
        crate::sim::train_inventory::take_train_model_stock(w, owner, model, want)
    }

    fn put_train_stock(&self, w: &mut World, owner: CountryId, amount: i64, lots: EquipmentLots) -> Result<(), String> {
        crate::sim::train_inventory::put_train_stock(w, owner, amount, lots)
    }

    fn add_train_stock(&self, w: &mut World, owner: CountryId, model: Option<u32>, amount: i64) -> Result<i64, String> {
        crate::sim::train_inventory::add_train_stock(w, owner, model, amount)
    }

    fn hot_profile_named(&self, name: &'static str) -> Option<Box<dyn std::any::Any>> {
        crate::sim::hot_profile::runtime_enabled().then(|| Box::new(crate::sim::hot_profile::named(name)) as Box<dyn std::any::Any>)
    }

    fn prospective_hub_truck_sources_checked(
        &self,
        w: &World,
        owner: CountryId,
        province: u32,
        level: u8,
    ) -> Result<(), EconomyCommandError> {
        crate::sim::truck_wear::prospective_hub_truck_sources_checked(w, owner, province, level)
            .map_err(|msg| EconomyCommandError::Refusal(crate::sim::command_error_intel::intel_refusal(msg).to_string()))
    }

    fn hot_profile_timed(&self, slot: aoww_sim_economy::SupplyHotSlot) -> Option<Box<dyn std::any::Any>> {
        let hot = match slot {
            aoww_sim_economy::SupplyHotSlot::Graph => crate::sim::hot_profile::Hot::Graph,
            aoww_sim_economy::SupplyHotSlot::GroundSupply => crate::sim::hot_profile::Hot::GroundSupply,
            aoww_sim_economy::SupplyHotSlot::RailCapacity => crate::sim::hot_profile::Hot::RailCapacity,
            aoww_sim_economy::SupplyHotSlot::NetSame => crate::sim::hot_profile::Hot::NetSame,
            aoww_sim_economy::SupplyHotSlot::NetNew => crate::sim::hot_profile::Hot::NetNew,
        };
        Some(Box::new(crate::sim::hot_profile::timed(hot)))
    }

    fn hot_profile_count(&self, slot: aoww_sim_economy::SupplyHotSlot) {
        let hot = match slot {
            aoww_sim_economy::SupplyHotSlot::Graph => crate::sim::hot_profile::Hot::Graph,
            aoww_sim_economy::SupplyHotSlot::GroundSupply => crate::sim::hot_profile::Hot::GroundSupply,
            aoww_sim_economy::SupplyHotSlot::RailCapacity => crate::sim::hot_profile::Hot::RailCapacity,
            aoww_sim_economy::SupplyHotSlot::NetSame => crate::sim::hot_profile::Hot::NetSame,
            aoww_sim_economy::SupplyHotSlot::NetNew => crate::sim::hot_profile::Hot::NetNew,
        };
        crate::sim::hot_profile::count(hot);
    }

    fn master_build_allowed(&self, w: &World, country: CountryId, state: u32) -> bool {
        crate::country_ai::master_build_allowed(w, country.raw(), state)
    }

    fn civil_war_between(&self, w: &World, a: u16, b: u16) -> Option<usize> {
        crate::sim::civil_war::civil_war_between(w, a, b).map(|_| 0)
    }

    fn deliver_persistent_air_supply(&self, w: &mut World) {
        crate::sim::air_transport::deliver_persistent_air_supply(w);
    }

    fn reapply_air_supply_drops(&self, w: &mut World, hour: u32) {
        crate::sim::air_transport::reapply_air_supply_drops(w, hour);
    }

    fn reconcile_airport_fuel_buffers(&self, w: &mut World) {
        crate::sim::airport_fuel::reconcile_airport_fuel_buffers(w);
    }

    fn deliver_sea_supply_to_hubs(&self, w: &mut World) {
        crate::sim::sea_supply::deliver_sea_supply_to_hubs(w);
    }

    fn deliver_sea_supply_projection(&self, w: &mut World, deliveries: &[(u16, u32, u32)]) {
        crate::sim::sea_supply::deliver_sea_supply_projection(w, deliveries);
    }

    fn funded_sea_supply(&self, w: &World, domestic: &aoww_sim_economy::supply::GroundSupplyPlan) -> (Vec<(u16, u32, u32)>, Vec<u32>) {
        aoww_sim_naval_air::sea_supply::funding::delivery_allocation(w, &crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST, domestic)
    }

    fn allied_port_allowances(&self, w: &World) -> std::collections::BTreeMap<(u16, u32), u32> {
        crate::sim::sea_supply::allied_port_allowances(w)
    }

    fn sea_supply_blockades(&self, w: &World, pairs: &[(u16, u16)]) -> Vec<bool> {
        aoww_sim_naval_air::sea_access::supply_blockades(w, &crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST, pairs)
    }

    fn sea_edge_allowed(&self, w: &World, owner: CountryId, a: u32, b: u32, army: bool) -> bool {
        crate::sim::sea_access::sea_edge_allowed(w, owner, a, b, army)
    }

    fn division_supply_need(&self, w: &World, division: &aoww_world::types::Division, consumption: &[(u32, f32)], hour: u64) -> i32 {
        crate::sim::army_hq::division_supply_need(w, division, consumption, hour)
    }

    fn army_ability_hour(&self, w: &World) -> u64 {
        crate::sim::army_abilities::army_ability_hour(w)
    }

    fn province_modifier_values(&self, w: &World, key: &str) -> Vec<(u32, f32)> {
        crate::sim::leaders::province_modifier_values(w, key)
    }

    fn effective_local_supply<'w>(&self, w: &'w World) -> std::borrow::Cow<'w, [i32]> {
        crate::sim::occupation_threshold_schedule::effective_local_supply(w)
    }

    fn border_war_participant_ids(&self, w: &World) -> std::collections::BTreeSet<u32> {
        crate::sim::border_war::border_war_participant_ids(w)
    }

    fn border_war_dig_in_modifiers(&self, w: &World, division: u32) -> (f64, f64, f64) {
        crate::sim::border_war::border_war_dig_in_modifiers(w, division)
    }

    fn leader_stats(&self, w: &World, character: u32) -> Option<[u8; 4]> {
        crate::sim::leaders::leader_stats(w, character)
    }

    fn unit_leader_skill_bonus_factor(&self, w: &World, ch: u32) -> f64 {
        crate::sim::character_traits::unit_leader_skill_bonus_factor(w, ch)
    }

    fn unit_leader_has_trait(&self, w: &World, ch: u32, name: &str) -> bool {
        crate::sim::character_traits::unit_leader_has_trait(w, ch, name)
    }

    fn army_hq_communications_snapshot(&self, w: &World, hour: u64) -> std::collections::HashMap<u32, u32> {
        crate::sim::army_hq::army_hq_communications_snapshot(w, hour)
    }

    fn add_deployed_hq_modifiers(
        &self,
        w: &World,
        mods: &mut aoww_data::modifiers::CountryMods,
        d: &crate::sim::Division,
        keys: &[&str],
        hour: u64,
    ) {
        crate::sim::army_hq::add_deployed_hq_modifiers(w, mods, d, keys, hour);
    }

    fn intel_network_strength_in(&self, w: &World, owner: CountryId, target: u16, state: u16) -> f64 {
        crate::sim::intel_networks::intel_network_strength_in(w, owner, target, state)
    }

    fn intel_network_state_modifier_value(&self, w: &World, actor: u16, state: usize, key: &str) -> Option<f64> {
        crate::sim::intel_networks::intel_network_state_modifier_value(w, actor, state, key)
    }

    fn volunteer_belligerent(&self, w: &World, d: &crate::sim::Division) -> u16 {
        crate::sim::volunteers::volunteer_belligerent(w, d)
    }

    fn army_ability_planning_speed_for_day(&self, w: &World, d: &crate::sim::Division, day: u32) -> f32 {
        crate::sim::army_abilities::army_ability_planning_speed_for_day(w, d, day)
    }

    fn ability_values_by_division(&self, w: &World, keys: &[&str], hour: u64) -> std::collections::BTreeMap<u32, Vec<f32>> {
        crate::sim::army_abilities::ability_values_by_division(w, keys, hour)
    }

    fn naval_plan_target_planning_bonus(&self, w: &World, division: &crate::sim::Division) -> Option<f64> {
        crate::sim::naval_invasion::naval_plan_target_planning_bonus(w, division)
    }

    fn advance_plan_planned_divisions(&self, w: &World) -> std::collections::HashSet<u32> {
        let mut planned = std::collections::HashSet::new();
        if w.army_command.battle_plans.iter().any(|p| p.kind.is_advance()) {
            let locations: std::collections::HashMap<u32, u32> = w.divisions.iter().map(|d| (d.id, d.loc)).collect();
            for advance in w.army_command.battle_plans.iter().filter(|p| p.kind.is_advance()) {
                if let Some(root) = crate::sim::battle_plan::plan_root(w, advance.id) {
                    for &id in &root.divisions {
                        if locations.get(&id).is_some_and(|loc| root.path.contains(loc)) {
                            planned.insert(id);
                        }
                    }
                }
            }
        }
        planned
    }

    fn battle_engaged_provinces(&self, w: &World) -> std::collections::HashSet<u32> {
        crate::sim::world_army::battles(w).iter().flat_map(|b| [b.province, b.from]).collect()
    }

    fn refresh_nuclear_supply(&self, w: &mut World) {
        crate::sim::supply::refresh_nuclear_supply(w);
    }

    fn funded_sea_supply_routes(&self, w: &World) -> Vec<(CountryId, u32, u32, u32, u64, u32)> {
        if w.naval.sea_supply_shipments.is_empty() {
            return Vec::new();
        }
        crate::sim::sea_supply::funded_sea_supply(w, &crate::sim::supply::domestic_plan::current_domestic_supply_plan(w))
            .routes
            .into_iter()
            .map(|r| (CountryId(r.owner), r.source, r.target, r.sea_zones, r.distance_m, r.capacity100))
            .collect()
    }

    fn supply_edge_capacity100(&self, w: &World, a: u32, b: u32) -> u32 {
        crate::sim::sea_supply::supply_edge_capacity100(w, a, b)
    }

    fn airport_fuel_reach(&self, w: &World) -> Vec<bool> {
        crate::sim::airport_fuel::airport_fuel_reach(w)
    }

    fn state_scope_modifier_value(&self, w: &World, owner: CountryId, state: usize, key: &str) -> Option<f64> {
        crate::script::variables::world::state_scope_modifier_value(w, owner, state, key)
    }

    fn note_reward_failure(&self, w: &mut World, country: CountryId, msg: &str) {
        crate::script::note_reward_failure(w, country, msg);
    }

    fn country_intel_modifier(&self, w: &World, country: CountryId, key: &str) -> Option<f64> {
        crate::sim::intel_visibility::country_intel_modifier(w, country, key)
    }

    fn add_direct_state_recruitment(&self, w: &mut World, state: usize, delta: f64) -> Result<(), String> {
        crate::sim::state_recruitment::add_direct_state_recruitment(w, state, delta)
    }

    fn try_refresh_ground_supply_at(&self, w: &mut World, hour: u64) -> Result<(), String> {
        crate::sim::supply::ground_refresh::try_refresh_ground_supply_at(w, hour)
    }

    fn complete_project(&self, w: &mut World, owner: CountryId, p: aoww_country::ai::Project) -> bool {
        crate::country_ai::complete_project(w, owner.raw(), p)
    }

    fn state_building_slots(&self, w: &World, state: usize) -> i32 {
        crate::country_ai::state_building_slots(w, state)
    }

    fn state_used_slots(&self, w: &World, state: usize) -> i32 {
        crate::country_ai::state_used_slots(w, state)
    }

    fn direct_state_modifier(&self, w: &World, state: usize, key: &str) -> f64 {
        crate::sim::direct_state_modifiers::direct_state_modifier(w, state, key)
    }

    fn build_allocation(&self, w: &World, owner: CountryId, civ: i64) -> Vec<i64> {
        crate::country_ai::build_allocation(w, owner.raw(), civ)
    }

    fn construction_free_factories(&self, w: &World, owner: CountryId, civ: i64) -> i64 {
        crate::country_ai::construction_free_factories(w, owner.raw(), civ)
    }

    fn queueable_levels(&self, w: &World, owner: CountryId, state: u32, province: u32, kind: aoww_country::ai::BuildingKind) -> i32 {
        crate::country_ai::queueable_levels(w, owner.raw(), state, province, kind)
    }

    fn refresh_country_mods_of(&self, w: &mut World, country: CountryId) {
        crate::sim::world_country::refresh_country_mods_of(w, country.raw());
    }

    fn trigger_allowed(&self, w: &World, script: &aoww_script::Script, country: CountryId) -> Option<bool> {
        crate::script::conditions::trigger(w, script, country.raw())
    }

    fn relation_license_modifier(&self, w: &World, licensee: CountryId, licensor: CountryId, key: &str) -> Option<f64> {
        crate::sim::relation_modifiers::relation_license_modifier(w, licensee, licensor.raw(), key)
    }

    fn validate_naval_production_design(
        &self,
        w: &World,
        owner: CountryId,
        hull: &str,
        variant: Option<&str>,
    ) -> Result<(), EconomyCommandError> {
        crate::sim::naval_construction::designs::validate_naval_production_design(w, owner, hull, variant)
            .map_err(economy_error_from_command)
    }

    fn resolve_naval_license_version(
        &self,
        w: &World,
        source: CountryId,
        hull: &str,
        version: Option<u32>,
        name: Option<&str>,
    ) -> Result<Option<String>, EconomyCommandError> {
        crate::sim::naval_construction::designs::resolve_naval_license_version(w, source.raw(), hull, version, name)
            .map_err(economy_error_from_command)
    }

    fn mio_trigger(&self, w: &World, script: &aoww_script::Script, m: u32) -> Option<bool> {
        crate::script::mio_trigger(w, script, m)
    }

    fn mio_effects(&self, w: &mut World, script: &aoww_script::Script, m: u32) {
        crate::script::mio_effects(w, script, m);
    }

    fn research_allowed(&self, w: &World, country: CountryId, tech: u16) -> bool {
        crate::sim::research_eligibility::research_eligibility(w, country, tech)
            == crate::sim::research_eligibility::ResearchEligibility::Allowed
    }

    fn matching_research_bonus_index(&self, w: &World, country: CountryId, tech: u16) -> Option<usize> {
        crate::sim::research_eligibility::matching_research_bonus(w, country.index(), tech).map(|(i, _)| i)
    }

    fn preview_research_days_with_mio(&self, w: &World, country: CountryId, tech: u16, mio: Option<u32>) -> Option<u32> {
        crate::sim::research_eligibility::preview_research_days_with_mio(w, country, tech, mio)
    }

    fn research_base_speed_bonus(&self, w: &World, country: CountryId, tech: u16) -> f32 {
        crate::sim::research_eligibility::research_base_speed_bonus(w, country, tech)
    }
}
