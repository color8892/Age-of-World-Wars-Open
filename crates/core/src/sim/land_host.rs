use crate::sim::World;
use aoww_sim_land::{LandCommandError, LandHost};
use aoww_types::CountryId;

pub struct CoreLandHost;
pub static CORE_LAND_HOST: CoreLandHost = CoreLandHost;

impl LandHost for CoreLandHost {
    fn diag(&self, msg: &str) {
        diag!("{msg}");
    }

    fn division_equipment_missing(&self, w: &World, d: &crate::sim::Division) -> [i64; crate::sim::KINDS] {
        crate::sim::equipment_readiness::division_equipment_missing(w, d)
    }

    fn reconcile_equipment_deficits(&self, w: &mut World) {
        crate::sim::equipment_readiness::reconcile_equipment_deficits(w);
    }

    fn reconcile_named_divisions(&self, w: &mut World) {
        crate::sim::equipment_inventory::reconcile_named_divisions(w);
    }

    fn trigger(&self, w: &World, script: &aoww_script::Script, owner: CountryId) -> Option<bool> {
        crate::script::conditions::trigger(w, script, owner.raw())
    }

    fn apply_delete_template(&self, w: &mut World, owner: CountryId, index: u8) -> Result<(), LandCommandError> {
        crate::sim::cmd_army::apply_army(w, &crate::sim::ArmyCommand::DeleteTemplate { owner, index })
            .map_err(|e| LandCommandError::refusal(e.to_string()))
    }

    fn active_doctrine_rewards<'a>(&self, w: &'a World, owner: CountryId) -> Vec<&'a aoww_data::doctrines::DoctrineReward> {
        crate::sim::doctrine_progress::active_doctrine_rewards(w, owner)
    }

    fn held_advisor_role(&self, w: &World, owner: CountryId, token: &str) -> Result<Option<(u32, u32)>, String> {
        crate::sim::advisor_traits::held_advisor_role(w, owner, token)
    }

    fn advisor_trait_changes(&self, w: &World, character: &str, role: u32) -> Result<Vec<(String, i64)>, String> {
        crate::sim::advisor_traits::advisor_trait_changes(w, character, role)
    }

    fn selected_targeted_instances<'a>(
        &self,
        w: &'a World,
        owner: CountryId,
    ) -> Result<Vec<&'a aoww_world::state::targeted_runtime_state::TargetedRuntimeInstance>, String> {
        crate::sim::targeted_runtime_state::selected_targeted_instances(w, owner).map(|iter| iter.collect())
    }

    fn revoke_idea(&self, w: &mut World, owner: CountryId, id: &str) -> bool {
        crate::sim::idea_lifecycle::revoke_idea(w, owner.raw(), id)
    }

    fn grant_idea(&self, w: &mut World, owner: CountryId, id: &str) -> bool {
        crate::sim::idea_lifecycle::grant_idea(w, owner.raw(), id)
    }

    fn grant_leader_xp(&self, w: &mut World, character: u32, owner: CountryId, xp: i32) {
        crate::sim::leaders::grant_leader_xp(w, character, owner, xp);
    }

    fn equipment_design_any<'a>(&self, w: &'a World, id: u32) -> Option<&'a aoww_economy::equipment_designs::EquipmentDesign> {
        crate::sim::equipment_inventory::equipment_design_any(w, id)
    }

    fn scientist_country(&self, w: &World, scientist: usize) -> u16 {
        crate::sim::special_projects::scientist_country(w, scientist)
    }

    fn scientist_facility(&self, w: &World, scientist: usize) -> Option<u32> {
        crate::sim::special_projects::scientist_facility(w, scientist).map(aoww_types::cast::to_u32)
    }

    fn scientist_level(&self, w: &World, scientist: usize, spec: u8) -> u8 {
        crate::sim::special_projects::scientist_level(w, scientist, spec)
    }

    fn scientist_project_speed(&self, w: &World, scientist: usize, project: u16) -> f64 {
        crate::sim::special_projects::scientist_project_speed(w, scientist, project)
    }

    fn special_project_completed(&self, w: &World, country: CountryId, project: u16) -> bool {
        crate::sim::special_projects::special_project_completed(w, country.raw(), project)
    }

    fn add_special_project_progress(&self, w: &mut World, country: CountryId, project: u16, gain: i64) {
        let state = crate::sim::special_projects::project_state_mut(w, country.raw(), project);
        state.progress = state.progress.saturating_add(gain).max(0);
    }

    fn is_in_faction(&self, w: &World, country: CountryId) -> bool {
        crate::sim::world_autonomy::is_in_faction(w, country.raw())
    }

    fn same_faction(&self, w: &World, a: CountryId, b: CountryId) -> bool {
        crate::sim::world_autonomy::same_faction(w, a.raw(), b.raw())
    }

    fn draw_eligible(
        &self,
        stock: &mut [i64; crate::sim::KINDS],
        captured: &mut [i64; crate::sim::KINDS],
        named: &mut crate::sim::equipment_inventory::EquipmentLots,
        foreign: &mut crate::sim::equipment_inventory::EquipmentLots,
        kinds: &std::collections::BTreeMap<u32, usize>,
        kind: usize,
        want: i64,
        foreign_ok: bool,
        order: &[u32],
        strict: bool,
        allowed: &std::collections::BTreeSet<u32>,
    ) -> (i64, crate::sim::equipment_inventory::EquipmentLots) {
        crate::sim::equipment_refit::draw_eligible(stock, captured, named, foreign, kinds, kind, want, foreign_ok, order, strict, allowed)
    }

    fn equipment_reward_reliability(&self, w: &World, owner: CountryId, model: &str) -> f64 {
        crate::sim::equipment_bonuses::equipment_reward_snapshot(w, owner, model, &[], None, true).bonus("reliability")
    }

    fn equipment_batch_reliability(
        &self,
        w: &World,
        owner: CountryId,
        design: &aoww_economy::equipment_designs::EquipmentDesign,
        delta_ppm: i32,
    ) -> f64 {
        crate::sim::equipment_bonuses::equipment_batch_reliability(w, owner, design, delta_ppm)
    }

    fn named_equipment_kinds(&self, w: &World) -> std::collections::BTreeMap<u32, usize> {
        crate::sim::equipment_inventory::named_equipment_kinds(w)
    }

    fn lose_division_equipment_reconciled(
        &self,
        w: &mut World,
        id: u32,
        kind: usize,
        count: i64,
        model: Option<u32>,
    ) -> Result<i64, String> {
        crate::sim::equipment_readiness::lose_division_equipment_reconciled(w, id, kind, count, model)
    }

    fn enabled_equipment<'a>(&self, w: &'a World, c: usize) -> std::collections::HashSet<&'a str> {
        crate::sim::licenses::enabled_equipment(w, c)
    }

    fn division_equipment_held(&self, w: &World, d: &crate::sim::Division) -> [i64; crate::sim::KINDS] {
        crate::sim::equipment_readiness::division_equipment_held(w, d)
    }

    fn military_hour(&self, w: &World) -> u64 {
        crate::sim::nuclear_strikes::military_hour(w)
    }

    fn check_aircraft_service_invariants(&self, w: &World, ledger: &aoww_air_service::AircraftServiceLedger) -> Result<(), String> {
        let source = aoww_sim_naval_air::aircraft_service::SortieSource::new(w, crate::sim::naval_air_rules());
        ledger.check_invariants(&source)
    }

    fn service_role(&self, wing_type: crate::sim::AirWingType) -> Option<aoww_air_service::ServiceRole> {
        crate::sim::aircraft_service::service_role(wing_type)
    }

    fn prepare_aircraft_role(
        &self,
        w: &World,
        ledger: &mut aoww_air_service::AircraftServiceLedger,
        owner: CountryId,
        role: aoww_air_service::ServiceRole,
    ) -> Result<(), String> {
        let source = aoww_sim_naval_air::aircraft_service::SortieSource::new(w, crate::sim::naval_air_rules());
        crate::sim::aircraft_service::transfers::prepare_aircraft_role(w, ledger, owner.raw(), role, &source)
    }

    fn commit_aircraft_service_with_crew(
        &self,
        w: &mut World,
        ledger: aoww_air_service::AircraftServiceLedger,
        return_removed: bool,
    ) -> Result<(), String> {
        crate::sim::aircraft_service::commit_aircraft_service_with_crew(w, ledger, return_removed)
    }

    fn finish_physical_air_losses(&self, w: &mut World, by_wing: std::collections::BTreeMap<(u16, u32), Vec<(Option<u32>, u32)>>) -> bool {
        crate::sim::carrier_battle::finish_physical_air_losses(w, by_wing)
    }

    fn record_air_kill_score(&self, w: &mut World, victim: u16, ic: f64, shooters: &[(u16, f64)]) {
        crate::sim::air_war_score::record_air_kill_score(w, victim, ic, shooters);
    }

    fn month_days(&self, day: u32) -> u32 {
        let (year, month, _) = crate::sim::world_day::date_of(day);
        let next = if month == 12 { (year + 1, 1, 1) } else { (year, month + 1, 1) };
        crate::sim::world_day::day_of(next) - crate::sim::world_day::day_of((year, month, 1))
    }

    fn mastery_track_grand<'a>(&self, w: &'a World, owner: CountryId, track: &str) -> Option<&'a aoww_data::doctrines::DoctrineNode> {
        crate::sim::branch_doctrine_mastery::mastery_track_grand(w, owner, track)
    }

    fn unit_mastery_tracks(&self, w: &World, owner: CountryId, folders: &[&str]) -> Vec<String> {
        crate::sim::branch_doctrine_mastery::unit_mastery_tracks(w, owner, folders)
    }

    fn doctrine_mastery_gain_factor(&self, w: &World, owner: CountryId, track: &str) -> Option<f64> {
        crate::sim::branch_doctrine_mastery::doctrine_mastery_gain_factor(w, owner, track)
    }

    fn add_doctrine_mastery(&self, w: &mut World, owner: CountryId, track: &str, amount: f64) {
        crate::sim::doctrine_progress::add_doctrine_mastery(w, owner, track, amount);
    }

    fn share_attache_unit_mastery(&self, w: &mut World, host: u16, track: &str, previous: u32, current: u32) {
        crate::sim::attache::share_attache_unit_mastery(w, host, track, previous, current);
    }

    fn faction_theater_unit_mastery_recipient(&self, w: &World, owner: CountryId, province: u32) -> Option<(u16, f64)> {
        crate::sim::faction_theaters::faction_theater_unit_mastery_recipient(w, owner, province)
    }

    fn country_rule(&self, w: &World, country: CountryId, key: &str) -> Option<bool> {
        crate::sim::rules::country_rule(w, country.raw(), key)
    }

    fn division_at_sea(&self, w: &World, id: u32) -> bool {
        crate::sim::naval_invasion::division_at_sea(w, id)
    }

    fn division_in_airborne_transit(&self, w: &World, id: u32) -> bool {
        crate::sim::airborne_flight::division_in_airborne_transit(w, id)
    }

    fn add_tension(&self, w: &mut World, delta: i32, cause: aoww_diplomacy::tension::TensionCause, from: CountryId, to: CountryId) {
        crate::sim::air_navy::add_tension(w, delta, cause, from.raw(), to.raw());
    }

    fn settle_volunteer_return_equipment(&self, w: &mut World, d: &crate::sim::Division, ratio: f64) {
        crate::sim::equipment_readiness::settle_volunteer_return_equipment(w, d, ratio);
    }

    fn reconcile_unit_fuel_buffers(&self, w: &mut World) {
        crate::sim::unit_fuel::buffers::reconcile_unit_fuel_buffers(w);
    }

    fn direct_state_capture_share(&self, w: &World, province: u32, winner: CountryId, base: f64) -> f64 {
        crate::sim::direct_state_modifiers::direct_state_capture_share(w, province, winner.raw(), base)
    }

    fn design_type_unlocked(&self, w: &World, country: CountryId, equipment: &str) -> bool {
        crate::sim::equipment_designs::design_type_unlocked(w, country, equipment)
    }

    fn design_missing_modules(
        &self,
        w: &World,
        country: CountryId,
        design: &crate::sim::equipment_designs::EquipmentDesign,
    ) -> Vec<String> {
        crate::sim::equipment_designs::design_missing_modules(w, country, design)
    }

    fn design_missing_upgrades(
        &self,
        w: &World,
        country: CountryId,
        design: &crate::sim::equipment_designs::EquipmentDesign,
    ) -> Vec<String> {
        crate::sim::equipment_designs::design_missing_upgrades(w, country, design)
    }

    fn grant_equipment_design_ok(
        &self,
        w: &mut World,
        country: CountryId,
        design: crate::sim::equipment_designs::EquipmentDesign,
    ) -> Option<u32> {
        crate::sim::equipment_designs::grant_equipment_design(w, country, design, &Default::default(), &Default::default(), 0).ok()
    }

    fn design_production_kind_ok(&self, w: &World, country: CountryId, id: u32) -> bool {
        crate::sim::equipment_designs::design_production_kind(w, country, id).is_ok()
    }

    fn assign_named_equipment(&self, w: &mut World, division: u32, strength: i32, lots: crate::sim::equipment_inventory::EquipmentLots) {
        crate::sim::equipment_inventory::assign_named_equipment(w, division, strength, lots);
    }

    fn unit_leader_has_trait(&self, w: &World, commander: u32, name: &str) -> bool {
        crate::sim::character_traits::unit_leader_has_trait(w, commander, name)
    }
    fn note_reward_failure(&self, w: &mut World, country: CountryId, key: &str) {
        crate::script::note_reward_failure(w, country, key);
    }
    fn army_leader_available(&self, w: &World, owner: CountryId, commander: u32) -> bool {
        crate::sim::captured_army_leaders::army_leader_available(w, owner, commander)
    }

    fn unit_leader_active_trait_names<'a>(&self, w: &'a World, commander: u32) -> std::collections::BTreeSet<&'a str> {
        crate::sim::character_traits::unit_leader_active_trait_names(w, commander)
    }

    fn character_scope_trigger(&self, w: &World, script: &crate::pdx::Script, owner: CountryId, commander: u32) -> Option<bool> {
        crate::script::character_scope_trigger(w, script, owner.raw(), commander)
    }

    fn character_country(&self, w: &World, commander: u32) -> CountryId {
        CountryId(crate::script::character_country(w, commander))
    }

    fn advance_air_invasion_preparation(&self, w: &mut World, hour: u64) {
        crate::sim::paradrop::advance_air_invasion_preparation(w, hour);
    }

    fn leader_level(&self, w: &World, leader: u32) -> u8 {
        crate::sim::leaders::leader_level(w, leader)
    }

    fn leader_stats(&self, w: &World, leader: u32) -> Option<[u8; 4]> {
        crate::sim::leaders::leader_stats(w, leader)
    }

    fn new_division(
        &self,
        w: &mut World,
        owner: CountryId,
        province: u32,
        kind: crate::sim::DivisionKind,
        template: u8,
    ) -> crate::sim::Division {
        crate::sim::world_recruitment::new_division(w, owner, province, kind, template)
    }

    fn refresh_template_combat_of(&self, w: &mut World, owner: CountryId) {
        crate::sim::world_country::refresh_template_combat_of(w, owner.raw());
    }

    fn state_of_province(&self, w: &World, province: u32) -> Option<usize> {
        crate::sim::world_map_state::state_of_province(w, province)
    }

    fn direct_state_supply_need_factor(&self, w: &World, state: usize, owner: CountryId) -> f64 {
        crate::sim::direct_state_modifiers::direct_state_supply_need_factor(w, state, owner)
    }

    fn direct_enemy_supply_grant(&self, w: &World, d: &crate::sim::Division) -> i64 {
        crate::sim::direct_state_modifiers::direct_enemy_supply_grant(w, d)
    }

    fn supply_need_with_province_modifier(&self, w: &World, d: &crate::sim::Division, province: &[(u32, f32)]) -> i32 {
        crate::sim::combat::supply_need_with_province_modifier(&w.countries.template_combat, d, province)
    }

    fn army_hq_requisition_allowed(
        &self,
        w: &World,
        owner: CountryId,
        template: u8,
        kind: usize,
    ) -> (std::collections::BTreeSet<u32>, bool) {
        let mut allowed = crate::sim::equipment_refit::policy_allowed(w, owner, template, kind);
        let strict = crate::sim::equipment_refit::preferred_equipment(w, owner, template, kind).is_some_and(|p| p.strict);
        if let Some(policy) = crate::sim::equipment_refit::preferred_equipment(w, owner, template, kind).filter(|p| p.strict) {
            let listed: std::collections::BTreeSet<_> = policy.order().into_iter().collect();
            allowed.retain(|m| listed.contains(m));
        }
        (allowed, !strict)
    }

    fn draw_template_equipment(
        &self,
        w: &mut World,
        country: usize,
        template: u8,
        kind: usize,
        need: i64,
        reserve_only: bool,
    ) -> (i64, crate::sim::equipment_inventory::EquipmentLots) {
        crate::sim::equipment_refit::draw_template_equipment(w, country, template, kind, need, reserve_only)
    }

    fn template_equipment_available(&self, w: &World, country: usize, template: u8, kind: usize, reserve_only: bool) -> i64 {
        crate::sim::equipment_refit::template_equipment_available(w, country, template, kind, reserve_only)
    }

    fn division_equipment_required(&self, w: &World, d: &crate::sim::Division) -> [i64; crate::sim::KINDS] {
        crate::sim::equipment_readiness::division_equipment_required(w, d)
    }

    fn refund_equipment(
        &self,
        w: &mut World,
        country: usize,
        lots: &mut crate::sim::equipment_inventory::EquipmentLots,
        held: &[i64; crate::sim::KINDS],
        excess: &[i64; crate::sim::KINDS],
    ) -> Result<(), String> {
        let kinds = crate::sim::equipment_inventory::named_equipment_kinds(w);
        if let (Some(stock_c), Some(cap_c), Some(named_c), Some(foreign_c)) = (
            w.equipment.stockpiles.get_mut(country),
            w.equipment.captured.get_mut(country),
            w.equipment.named_inventory.stock.get_mut(country),
            w.equipment.named_inventory.captured.get_mut(country),
        ) {
            let designs = w.equipment.equipment_designs.get(country).map_or(&[][..], Vec::as_slice);
            crate::sim::equipment_refit::refund(stock_c, cap_c, named_c, foreign_c, &kinds, designs, lots, held, excess)?;
        }
        Ok(())
    }

    fn division_combat(&self, w: &World, d: &crate::sim::Division) -> Option<aoww_world::state::division_template::TemplateCombat> {
        crate::sim::equipment_combat::division_combat(w, d)
    }

    fn equipment_live_division_ids_and_owners(&self, w: &World) -> Vec<(u32, u16)> {
        crate::sim::equipment_readiness::equipment_live_divisions(w).filter(|d| d.strength > 0).map(|d| (d.id, d.owner.raw())).collect()
    }

    fn country_sub_unit_modifiers(
        &self,
        w: &World,
        country: CountryId,
    ) -> std::collections::HashMap<String, crate::units_data::SubUnitModifier> {
        crate::sim::world_country::country_sub_unit_modifiers(w, country.raw())
    }

    fn vp_of(&self, w: &World, province: usize) -> i32 {
        crate::sim::value_flags::vp_of(w, province)
    }

    fn transfer_state(&self, w: &mut World, state: usize, winner: CountryId) {
        crate::script::territory::transfer_state(w, state, winner.raw());
    }

    fn reconcile_lend_lease_origins(&self, w: &mut World) {
        crate::sim::lend_lease_experience::reconcile_lend_lease_origins(w);
    }

    fn award_lend_lease_land_combat(&self, w: &mut World, exposure: &[(u16, [f64; crate::sim::KINDS])]) {
        crate::sim::lend_lease_experience::award_lend_lease_land_combat(w, exposure);
    }

    fn award_named_lend_lease_land_combat(&self, w: &mut World, exposure: &[(u16, u8, f64)]) {
        crate::sim::lend_lease_experience::award_named_lend_lease_land_combat(w, exposure);
    }

    fn player_managed(&self, w: &World, country: CountryId) -> bool {
        crate::sim::ai_naval::player_managed(w, country.index())
    }

    fn add_railway_gun_production_line(&self, w: &mut World, owner: CountryId) {
        let _ = crate::sim::cmd_economy::apply_economy(
            w,
            &crate::sim::EconomyCommand::AddProductionLine { owner, equipment_type: crate::sim::EquipmentType::RailwayGun, factories: 1 },
        );
    }

    fn railway_gun_draft_available(&self, w: &World, country: usize, draft: &crate::sim::DivisionTemplate, slot: usize) -> bool {
        let kinds = crate::sim::equipment_inventory::named_equipment_kinds(w);
        let (Some(stock), Some(captured), Some(named_stock), Some(named_captured)) = (
            w.equipment.stockpiles.get(country),
            w.equipment.captured.get(country),
            w.equipment.named_inventory.stock.get(country),
            w.equipment.named_inventory.captured.get(country),
        ) else {
            return false;
        };
        crate::sim::equipment_refit::available(
            stock,
            captured,
            named_stock,
            named_captured,
            &kinds,
            slot,
            false,
            &crate::sim::equipment_refit::eligible_models(w, draft, slot),
            None,
        ) >= 1
    }

    fn create_division_template(&self, w: &mut World, owner: CountryId, template: crate::sim::DivisionTemplate) -> Result<(), String> {
        crate::sim::cmd_army::apply_army(w, &crate::sim::ArmyCommand::CreateTemplate { owner, template }).map_err(|e| e.to_string())
    }

    fn recruit_division(&self, w: &mut World, owner: CountryId, template: u8, count: u16) {
        let _ = crate::sim::cmd_economy::apply_economy(w, &crate::sim::EconomyCommand::Recruit { owner, template, count });
    }

    fn is_port_of(&self, w: &World, province: usize, owner: CountryId) -> bool {
        crate::sim::air_navy::is_port_of(w, province, owner)
    }

    fn naval_ship_in_chase(&self, w: &World, ship: u64) -> bool {
        crate::sim::naval_condition::naval_ship_in_chase(w, ship)
    }

    fn naval_effective_ship_speed(&self, w: &World, ship: u64, from: u32) -> f64 {
        crate::sim::naval_navigation::naval_effective_ship_speed(w, ship, from)
    }

    fn naval_order_zone(&self, w: &World, f: &aoww_world::types::Fleet) -> Option<u16> {
        crate::sim::naval_navigation::naval_order_zone(w, f)
    }

    fn naval_refit_movement_intent(&self, w: &World, fleet_id: u32) -> bool {
        crate::sim::naval_refit_voyages::naval_refit_movement_intent(w, fleet_id)
    }

    fn sea_edge_allowed(&self, w: &World, owner: CountryId, from: u32, to: u32, check_canals: bool) -> bool {
        crate::sim::sea_access::sea_edge_allowed(w, owner, from, to, check_canals)
    }

    fn resolve_naval_service_design_fuel(&self, w: &World, ship: &aoww_navy::naval_ship_runtime::ShipInstance) -> Option<f64> {
        crate::sim::naval_construction::designs::shared_service_design(w, ship).ok().map(|d| d.stats.fuel_consumption.max(0.0) as f64)
    }

    fn reconcile_repair_ship_fuel(&self, w: &mut World) {
        crate::sim::repair_ship_fuel::reconcile_repair_ship_fuel(w);
    }

    fn repair_ship_fuel_requests(&self, w: &mut World, reachable: &[bool]) -> Vec<(usize, u64)> {
        crate::sim::repair_ship_fuel::repair_ship_fuel_requests(w, reachable)
    }

    fn named_ship_physical_port(&self, w: &World, ship: u64) -> Option<u32> {
        crate::sim::naval_physical_ports::named_ship_physical_port(w, ship)
    }

    fn fleet_task_force_physical_port(&self, w: &World, f: &aoww_world::types::Fleet) -> Option<u32> {
        crate::sim::naval_physical_ports::fleet_task_force_physical_port(w, f)
    }

    fn naval_port_capacity(&self, w: &World, owner: CountryId, province: u32) -> u32 {
        crate::sim::naval_construction::work_orders::naval_port_capacity(w, owner, province)
    }

    fn airport_fuel_reach(&self, w: &World) -> Vec<bool> {
        crate::sim::airport_fuel::airport_fuel_reach(w)
    }

    fn airport_fuel_national_available(&self, fuel: i64, carry: u32) -> u64 {
        crate::sim::airport_fuel::national_available(fuel, carry)
    }

    fn airport_fuel_debit_national(&self, w: &mut World, owner: usize, amount: u64) -> u64 {
        let (Some(fuel), Some(carry)) = (w.pools.fuel.get_mut(owner), w.air.fuel_carry.get_mut(owner)) else {
            return 0;
        };
        crate::sim::airport_fuel::debit_national(fuel, carry, amount)
    }

    fn equipment_reward_fuel_bonus(&self, w: &World, owner: CountryId, representative: &str) -> f64 {
        crate::sim::equipment_bonuses::equipment_reward_snapshot(w, owner, representative, &[], None, true).bonus("fuel_consumption")
    }

    fn equipment_model_fuel_consumption(
        &self,
        w: &World,
        owner: CountryId,
        design: &aoww_economy::equipment_designs::EquipmentDesign,
    ) -> f64 {
        crate::sim::equipment_bonuses::equipment_model_stat(w, owner, design, "fuel_consumption").unwrap_or(0.0).max(0.0)
    }

    fn equipment_design_index<'a>(
        &self,
        w: &'a World,
    ) -> std::collections::HashMap<u32, &'a aoww_economy::equipment_designs::EquipmentDesign> {
        crate::sim::equipment_inventory::equipment_design_index(w)
    }

    fn is_ally(&self, w: &World, a: CountryId, b: CountryId) -> bool {
        crate::sim::world_autonomy::is_ally(w, a.raw(), b.raw())
    }

    fn cache_mode_bypassed(&self) -> bool {
        crate::cache_mode::bypassed()
    }

    fn hot_profile_unit_fuel(&self, kind: &'static str) -> Option<Box<dyn std::any::Any>> {
        use crate::sim::hot_profile::{Hot, timed};
        let hot = match kind {
            "UnitFuel" => Hot::UnitFuel,
            "FuelReconcile" => Hot::FuelReconcile,
            "FuelRepairShips" => Hot::FuelRepairShips,
            "FuelDivisions" => Hot::FuelDivisions,
            "FuelFleets" => Hot::FuelFleets,
            _ => return None,
        };
        Some(Box::new(timed(hot)))
    }

    fn independent_modifier_reads(&self) -> bool {
        crate::script::independent_modifier_reads()
    }

    fn country_intel_modifier(&self, w: &World, country: CountryId, key: &str) -> Option<f64> {
        crate::sim::intel_visibility::country_intel_modifier(w, country, key)
    }

    fn air_hour_wing_combat_allowed(&self, w: &World, wing_id: u32) -> bool {
        crate::sim::air_hour_runtime::air_hour_wing_combat_allowed(w, wing_id)
    }

    fn air_cas_attack_allowed(&self, w: &World, wing_id: u32) -> bool {
        crate::sim::air_hour_runtime::air_cas_attack_allowed(w, wing_id)
    }

    fn aircraft_wing_batches(&self, w: &World, wing: &aoww_world::types::AirWing) -> Vec<(Option<u32>, u32)> {
        crate::sim::aircraft_designs::aircraft_wing_batches(w, wing)
    }

    fn aircraft_batch_mission_supported(&self, w: &World, wing: &aoww_world::types::AirWing, model: Option<u32>) -> bool {
        crate::sim::aircraft_designs::aircraft_batch_mission_supported(w, wing, model)
    }

    fn aircraft_batch_sortie_planes(&self, w: &World, wing: &aoww_world::types::AirWing, count: u32) -> u32 {
        crate::sim::aircraft_designs::aircraft_batch_sortie_planes(w, wing, count)
    }

    fn air_batch_mission_completion(&self, w: &World, wing_id: u32, model: Option<u32>) -> f64 {
        crate::sim::air_hour_runtime::air_batch_mission_completion(w, wing_id, model)
    }

    fn aircraft_batch_payload(&self, w: &World, wing: &aoww_world::types::AirWing, model: Option<u32>, key: &str) -> f64 {
        crate::sim::aircraft_designs::aircraft_batch_payload(w, wing, model, key)
    }

    fn aircraft_sortie_stat_factor(&self, w: &World, wing: &aoww_world::types::AirWing) -> f64 {
        crate::sim::aircraft_designs::aircraft_sortie_stat_factor(w, wing)
    }

    fn aircraft_batch_reaches(&self, w: &World, wing: &aoww_world::types::AirWing, model: Option<u32>, province: usize) -> bool {
        crate::sim::aircraft_designs::aircraft_batch_reaches(w, wing, model, province)
    }

    fn air_operations_is_night(&self, map: &aoww_data::map::MapData, province: usize, hour: u32) -> bool {
        crate::sim::air_operations::is_night(map, province, hour)
    }

    fn air_hour_now(&self, w: &World) -> Option<u64> {
        crate::sim::air_hour_runtime::air_hour_now(w)
    }

    fn aircraft_cas_night_effect(&self, w: &World, wing: &aoww_world::types::AirWing) -> f64 {
        crate::sim::aircraft_designs::aircraft_cas_night_effect(w, wing)
    }

    fn aircraft_origin_flight(&self, w: &World, wing_id: u32, batches: &[(Option<u32>, u32)]) -> (f64, Vec<(u16, f64)>) {
        crate::sim::aircraft_service::aircraft_origin_flight(w, wing_id, batches)
    }

    fn cas_sorties_at(
        &self,
        st: &aoww_world::Static,
        wings: &[aoww_world::types::AirWing],
        province: usize,
        owner: CountryId,
        hour: u32,
    ) -> f32 {
        crate::sim::air_operations::cas_sorties_at(st, wings, province, owner, hour)
    }
}

pub struct CoreNavalShorePenalty<'a>(pub &'a crate::sim::naval_shore::NavalShoreSnapshot);

impl aoww_sim_land::combat::NavalShorePenalty for CoreNavalShorePenalty<'_> {
    fn penalty(
        &self,
        map: &aoww_data::map::MapData,
        wars: &aoww_world::wars::Wars,
        province: u32,
        victim: CountryId,
        opponents: &[u16],
        rules: &aoww_data::defines::ShoreBombardmentRules,
    ) -> f32 {
        self.0.penalty(map, wars, province, victim.raw(), opponents, rules)
    }
}
