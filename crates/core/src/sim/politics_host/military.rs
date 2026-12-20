use super::{CorePoliticsHost, politics_command_error};
use crate::sim::{AirWingType, Command, CountryId, World};
use aoww_sim_politics::PoliticsCommandError;
use aoww_sim_politics::PoliticsMilitaryHost;

impl PoliticsMilitaryHost for CorePoliticsHost {
    fn air_deploy_count_check(&self, w: &World, count: u32) -> Result<(), PoliticsCommandError> {
        crate::sim::air_wing_sizes::air_deploy_count_check(w, count).map_err(politics_command_error)
    }

    fn player_operation_validate_deploy_air_wing(
        &self,
        w: &World,
        owner: CountryId,
        base_state: u16,
        wing_type: AirWingType,
        count: u32,
    ) -> Result<(), PoliticsCommandError> {
        let command = Command::AirNavy(crate::sim::AirNavyCommand::DeployAirWing { owner, base_state, wing_type, count });
        crate::sim::player_operations::player_operation_validate(w, &command).map_err(politics_command_error)
    }

    fn apply_deploy_air_wing(
        &self,
        w: &mut World,
        owner: CountryId,
        base_state: u16,
        wing_type: AirWingType,
        count: u32,
    ) -> Result<(), PoliticsCommandError> {
        let command = Command::AirNavy(crate::sim::AirNavyCommand::DeployAirWing { owner, base_state, wing_type, count });
        crate::sim::world_commands::apply_command(w, &command).map_err(politics_command_error)
    }

    fn synchronize_aircraft_service(&self, w: &mut World) -> Result<(), String> {
        crate::sim::aircraft_service::transfers::synchronize_aircraft_service(w)
    }

    fn aircraft_wing_crew_batches(&self, w: &World, wing: u32) -> Result<Vec<(Option<u32>, u32, u32)>, PoliticsCommandError> {
        crate::sim::aircraft_designs::aircraft_wing_crew_batches(w, wing).map_err(politics_command_error)
    }
    fn is_air_base_of(&self, w: &World, state: usize, owner: CountryId) -> bool {
        crate::sim::air_navy::is_air_base_of(w, state, owner)
    }

    fn refresh_air_wing_efficiency(&self, w: &mut World, id: u32) {
        crate::sim::air_operations::refresh_air_wing_efficiency(w, id);
    }

    fn detach_from_plans(&self, w: &mut World, owner: CountryId, ids: &[u32]) {
        crate::sim::battle_plan::detach_from_plans(w, owner, ids);
    }

    fn transfer_equipment_named_to_stock(
        &self,
        w: &mut World,
        from: CountryId,
        to: CountryId,
        kind: usize,
        want: i64,
        foreign_ok: bool,
    ) -> i64 {
        let (taken, lots) = crate::sim::equipment_inventory::draw_equipment_named(w, from.index(), kind, want, foreign_ok);
        if let Some(inventory) = w.equipment.named_inventory.stock.get_mut(to.index()) {
            inventory.merge(lots);
        }
        taken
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

    fn reconcile_equipment_deficits(&self, w: &mut World) {
        crate::sim::equipment_readiness::reconcile_equipment_deficits(w);
    }

    fn reconcile_named_divisions(&self, w: &mut World) {
        crate::sim::equipment_inventory::reconcile_named_divisions(w);
    }

    fn division_equipment_missing(&self, w: &World, d: &crate::sim::Division) -> [i64; crate::sim::KINDS] {
        crate::sim::equipment_readiness::division_equipment_missing(w, d)
    }

    fn division_equipment_required(&self, w: &World, d: &crate::sim::Division) -> [i64; crate::sim::KINDS] {
        crate::sim::equipment_readiness::division_equipment_required(w, d)
    }

    fn division_equipment_held(&self, w: &World, d: &crate::sim::Division) -> [i64; crate::sim::KINDS] {
        crate::sim::equipment_readiness::division_equipment_held(w, d)
    }

    fn push_generated_navy_character(&self, w: &mut World, record: &aoww_world::state::generated_navy_leaders::GeneratedNavyLeader) -> u32 {
        crate::sim::generated_navy_leaders::push_generated_navy_character(w, record)
    }

    fn generated_navy_leaders_valid(&self, w: &World) -> bool {
        crate::sim::generated_navy_leaders::generated_navy_leaders_valid(w)
    }

    fn state_generated_navy_leaders(&self, w: &mut World, b: &mut crate::sim::Bin) {
        crate::sim::generated_navy_leaders::state_generated_navy_leaders(w, b);
    }

    fn reconcile_air_hour_identities(&self, w: &mut World) {
        crate::sim::air_hour_runtime::reconcile_air_hour_identities(w);
    }

    fn move_service_wings_to(&self, w: &mut World, wings: &[u32], to: CountryId) -> [i64; 5] {
        crate::sim::aircraft_service::transfers::move_service_wings_to(w, wings, to.raw())
    }

    fn reconcile_carrier_air_wings(&self, w: &mut World) {
        crate::sim::carrier_aircraft::reconcile_carrier_air_wings(w);
    }

    fn inherit_named_equipment_from(&self, w: &mut World, winner: CountryId, loser: CountryId) {
        crate::sim::equipment_inventory::inherit_named_equipment_from(w, winner.raw(), loser.raw());
    }

    fn split_named_equipment_to(
        &self,
        w: &mut World,
        parent: CountryId,
        rebel: CountryId,
        share: f64,
        moved_stock: &[i64; crate::sim::KINDS],
        moved_captured: &[i64; crate::sim::KINDS],
    ) {
        crate::sim::equipment_inventory::split_named_equipment_to(w, parent.raw(), rebel.raw(), share, moved_stock, moved_captured);
    }

    fn lend_lease_convoys_at_sea(&self, w: &World, owner: CountryId) -> i64 {
        crate::sim::lend_lease::lend_lease_convoys_at_sea(w, owner)
    }

    fn raid_reserved_convoys(&self, w: &World, owner: CountryId) -> i64 {
        crate::sim::raids::setup::raid_reserved_convoys(w, owner)
    }

    fn move_named_fleet_to(&self, w: &mut World, engine: u32, to: CountryId) {
        crate::sim::naval_ships::move_named_fleet_to(w, engine, to.raw());
    }

    fn move_named_navy_to(&self, w: &mut World, from: CountryId, to: CountryId) {
        crate::sim::naval_ships::move_named_navy_to(w, from.raw(), to.raw());
    }

    fn split_named_navy_to(&self, w: &mut World, from: CountryId, to: CountryId, ratio: f64) -> u32 {
        crate::sim::naval_ships::split_named_navy_to(w, from.raw(), to.raw(), ratio)
    }

    fn inherit_sea_refuel_country(&self, w: &mut World, from: CountryId, to: CountryId) {
        crate::sim::sea_refuel::inherit_sea_refuel_country(w, from.raw(), to.raw());
    }

    fn reconcile_sea_refuel_stock_loss(&self, w: &mut World, owner: CountryId, reason: &str) {
        crate::sim::sea_refuel::reconcile_sea_refuel_stock_loss(w, owner, reason);
    }

    fn split_recruitment_claims(&self, w: &mut World, parent: CountryId, revolter: CountryId, size: f64) {
        crate::sim::state_recruitment::split_recruitment_claims(w, parent.raw(), revolter.raw(), size);
    }

    fn prepare_civil_aircraft(&self, w: &mut World, country: CountryId) -> Result<(), String> {
        aoww_sim_naval_air::civil_war_aircraft::prepare_civil_aircraft(w, &crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST, country.raw())
            .map_err(|e| e.to_string())
    }

    fn split_civil_aircraft_reserves(&self, w: &mut World, from: CountryId, to: CountryId, reserve: [u32; 5]) -> Result<(), String> {
        aoww_sim_naval_air::civil_war_aircraft::split_civil_aircraft_reserves(
            w,
            &crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST,
            from.raw(),
            to.raw(),
            reserve,
        )
        .map_err(|e| e.to_string())
    }

    fn transfer_train_stock(&self, w: &mut World, from: CountryId, to: CountryId, amount: i64) -> Result<i64, String> {
        crate::sim::train_inventory::transfer_train_stock(w, from.raw(), to.raw(), amount).map_err(|e| format!("{e:?}"))
    }

    fn set_state_core(&self, w: &mut World, state: usize, country: CountryId, core: bool) {
        crate::sim::world_map_state::set_state_core(w, state, country, core);
    }

    fn train_inventory_valid(&self, w: &World) -> bool {
        crate::sim::train_inventory::train_inventory_valid(w)
    }

    fn unit_mastery_rule<'a>(&self, w: &'a World, owner: CountryId, track: &str) -> Option<&'a aoww_data::doctrines::MasteryRule> {
        crate::sim::unit_doctrine_mastery::unit_mastery_rule(w, owner, track)
    }

    fn unit_mastery_contribution_scale(&self) -> f64 {
        crate::sim::unit_doctrine_mastery::CONTRIBUTION_SCALE
    }

    fn gain_unit_mastery_contributions_with_theater_recipients(
        &self,
        w: &mut World,
        contribution: std::collections::BTreeMap<(u16, String), u64>,
        shares: std::collections::BTreeMap<(u16, String), Vec<(u16, f64)>>,
    ) {
        crate::sim::unit_doctrine_mastery::gain_unit_mastery_contributions_with_theater_recipients(w, contribution, shares);
    }

    fn air_hour_wing_combat_allowed(&self, w: &World, wing_id: u32) -> bool {
        crate::sim::air_hour_runtime::air_hour_wing_combat_allowed(w, wing_id)
    }

    fn air_hour_zone_allowed(&self, w: &World, zone: u16) -> bool {
        crate::sim::air_hour_runtime::air_hour_zone_allowed(w, zone)
    }

    fn air_wing_combat_group_is_fighter_sweep_or_intercept(&self, w: &World, wing: &aoww_world::types::AirWing) -> Option<bool> {
        crate::sim::aircraft_service::aircraft_combat_group_role(w, wing)
            .map(|role| matches!(role, crate::sim::air_combat::GroupRole::AirSuperiority | crate::sim::air_combat::GroupRole::Interception))
    }

    fn air_mission_sorties_and_efficiency_if_unblocked(&self, w: &World, wing: &aoww_world::types::AirWing) -> Option<(u32, u8)> {
        let assessment = crate::sim::air_operations::air_mission_assessment(w, wing);
        (assessment.blocked.is_none()).then_some((assessment.sorties, assessment.efficiency))
    }

    fn air_mission_blocked(&self, w: &World, wing: &aoww_world::types::AirWing) -> bool {
        crate::sim::air_operations::air_mission_assessment(w, wing).blocked.is_some()
    }

    fn aircraft_sortie_batcher<'a>(&self, w: &'a World) -> aoww_sim_politics::SortieBatcher<'a> {
        let mut source = None;
        Box::new(move |wing, planes, efficiency| {
            let source =
                source.get_or_insert_with(|| aoww_sim_naval_air::aircraft_service::SortieSource::new(w, crate::sim::naval_air_rules()));
            crate::sim::aircraft_service::aircraft_sortie_batches(w, &w.air.air_service.aircraft_service, source, wing, planes, efficiency)
                .map(|batches| batches.into_iter().map(|b| (b.model, b.planes)).collect())
                .map_err(|e| e.to_string())
        })
    }

    fn aircraft_batch_mission_supported(&self, w: &World, wing: &aoww_world::types::AirWing, model: Option<u32>) -> bool {
        crate::sim::aircraft_designs::aircraft_batch_mission_supported(w, wing, model)
    }

    fn first_reachable_air_province(&self, w: &World, wing: &aoww_world::types::AirWing, model: Option<u32>, zone: u16) -> Option<usize> {
        let provinces = w.st.prov_air_zone.provinces(zone);
        let scan = || provinces.iter().copied().find(|&p| crate::sim::aircraft_designs::aircraft_batch_reaches(w, wing, model, p));
        if provinces.is_empty() || !crate::script::independent_modifier_reads() || crate::cache_mode::bypassed() {
            return scan();
        }
        let input = aoww_sim_naval_air::aircraft_designs::aircraft_batch_reach_input(w, crate::sim::naval_air_rules(), wing, model);
        let first = provinces.iter().copied().find(|&p| input.reaches(&w.st, wing, p));
        #[cfg(feature = "test-support")]
        assert_eq!(first, scan());
        first
    }

    fn aircraft_model_manpower_and_types(
        &self,
        w: &World,
        wing: &aoww_world::types::AirWing,
        model: Option<u32>,
    ) -> Option<(String, f64, std::collections::BTreeSet<String>)> {
        let catalog = crate::sim::aircraft_designs::aircraft_catalog(w)?;
        let (airframe, modules) = if let Some(model) = model {
            let design = crate::sim::equipment_inventory::equipment_design_any(w, model).filter(|d| {
                matches!(
                    d.kind,
                    Some(
                        crate::sim::EquipmentType::Fighter
                            | crate::sim::EquipmentType::Cas
                            | crate::sim::EquipmentType::Bomber
                            | crate::sim::EquipmentType::Scout
                    )
                )
            })?;
            (design.plan.equipment.clone(), design.plan.modules.clone())
        } else {
            let researched = w.research.researched.get(wing.owner as usize)?;
            let (name, _) = w.st.equipment.aircraft.representative_model_shared(&w.st.tech, researched, wing.wing_type)?;
            let airframe = catalog.resolve_airframe(&name).ok()?;
            let modules = match airframe.default_modules {
                crate::aircraft_catalog::DefaultsSpec::Block(m) => m,
                _ => std::collections::BTreeMap::new(),
            };
            (name, modules)
        };
        let stats = catalog
            .semantics(
                &airframe,
                &modules,
                w.st.defines.aircraft_thrust_weight_agility_factor,
                w.st.defines.aircraft_single_naval_armament_category,
            )
            .ok()?;
        let manpower = stats.base.totals.get("manpower").copied()?;
        Some((airframe, manpower, stats.types.into_iter().collect()))
    }

    fn naval_repair_transit_zone(&self, w: &World, ship_id: u64) -> Option<u16> {
        crate::sim::naval_repair_return::naval_repair_transit_zone(w, ship_id)
    }

    fn naval_ship_mastery_metadata(&self, w: &World, ship_id: u64) -> Option<(f64, std::collections::BTreeSet<String>)> {
        let ship = w.naval.runtime.ship(crate::naval_ship_runtime::ShipId(ship_id))?;
        let design = crate::sim::naval_construction::designs::shared_service_design(w, ship).ok()?;
        let manpower = design.stats.manpower as f64;
        if !manpower.is_finite() || manpower <= 0.0 {
            return None;
        }
        let mut types: std::collections::BTreeSet<String> =
            w.st.naval_catalog.classes.get(&ship.class).into_iter().flat_map(|c| c.categories.iter().cloned()).collect();
        if let Some(kind) = &design.ship_kind {
            types.insert(kind.clone());
        }
        for module in design.modules.values() {
            if let Some(kind) = w.st.naval_catalog.modules.get(module).and_then(|m| m.add_equipment_type.as_ref()) {
                types.insert(kind.clone());
            }
        }
        Some((manpower, types))
    }

    fn naval_fleet_province(&self, w: &World, fleet: u64) -> Option<u32> {
        crate::sim::naval_navigation::naval_fleet_province(w, crate::naval_ship_runtime::FleetId(fleet))
    }

    fn naval_transfer_position_province(&self, w: &World, ship_id: u64) -> Option<u32> {
        crate::sim::naval_transfer_voyages::naval_transfer_position(w, ship_id).and_then(|r| r.province())
    }
}
