pub mod resource_effects {
    use crate::sim::CountryId;
    use crate::sim::economy_host::CORE_ECONOMY_HOST;
    use crate::sim::{Bin, World, res};
    pub use aoww_sim_economy::resource_effects::{ResourceRight, TimedResourceChange};

    pub fn state_resource_deposits(w: &World, state: usize) -> [i32; res::N] {
        aoww_sim_economy::resource_effects::state_resource_deposits(w, &CORE_ECONOMY_HOST, state)
    }

    pub(crate) fn grant_resource_rights(
        w: &mut World,
        grantor: u16,
        receiver: CountryId,
        state: usize,
        resources: u8,
    ) -> Result<(), &'static str> {
        aoww_sim_economy::resource_effects::grant_resource_rights(w, &CORE_ECONOMY_HOST, grantor, receiver, state, resources)
    }

    pub(in crate::sim) fn state_resource_rights(w: &mut World, b: &mut Bin) {
        aoww_sim_economy::resource_effects::state_resource_rights(w, b);
    }

    pub(crate) fn change_state_resource(w: &mut World, state: usize, resource: usize, amount: i32, days: u32) -> Result<(), &'static str> {
        aoww_sim_economy::resource_effects::change_state_resource(w, &CORE_ECONOMY_HOST, state, resource, amount, days)
    }

    pub(in crate::sim) fn tick_resource_changes(w: &mut World) {
        aoww_sim_economy::resource_effects::tick_resource_changes(w);
    }
}

pub(crate) mod supply_fairness {
    use crate::sim::{Bin, World};

    pub(crate) fn state_supply_fairness(w: &mut World, b: &mut Bin) {
        aoww_sim_economy::supply_fairness::state_supply_fairness(w, b);
    }

    pub(crate) fn clear_supply_fairness_country(w: &mut World, c: u16) {
        aoww_sim_economy::supply_fairness::clear_supply_fairness_country(w, c);
    }
}

pub mod hub_trucks {
    use crate::sim::economy_host::CORE_ECONOMY_HOST;
    use crate::sim::{Bin, CommandError, CountryId, World};
    pub use aoww_sim_economy::hub_trucks::{
        HubTruckAllocation, hub_motorization_actual_bonus, hub_trucks_valid, live_hub_trucks_at, materialize_hub_trucks_at,
        settle_captured_hub_trucks,
    };

    pub fn hub_motorization_check(w: &World, owner: CountryId, province: u32, level: u8) -> Result<(), CommandError> {
        aoww_sim_economy::hub_trucks::hub_motorization_check(w, &CORE_ECONOMY_HOST, owner, province, level).map_err(CommandError::from)
    }

    pub(crate) fn loss_hub_trucks(w: &mut World, province: u32, count: i64) -> i64 {
        aoww_sim_economy::hub_trucks::loss_hub_trucks(w, province, count)
    }

    pub(crate) fn state_hub_trucks(w: &mut World, b: &mut Bin) {
        aoww_sim_economy::hub_trucks::state_hub_trucks(w, b);
    }
}

pub mod trade {
    use crate::sim::economy_host::CORE_ECONOMY_HOST;
    use crate::sim::{CountryId, Trade, World, res};
    pub use aoww_sim_economy::trade::{equipment_need_breakdown, land_connected_cached, subject_tier, trade_civs, units_per_deal};

    pub fn resource_production(w: &World) -> Vec<[i32; res::N]> {
        aoww_sim_economy::trade::resource_production(w, &CORE_ECONOMY_HOST)
    }

    pub fn deal_units(w: &World, buyer: CountryId, seller: CountryId, r: usize) -> i32 {
        aoww_sim_economy::trade::deal_units(w, &CORE_ECONOMY_HOST, buyer, seller, r)
    }

    pub fn deal_convoy_need(w: &World, buyer: CountryId, t: &Trade) -> f32 {
        aoww_sim_economy::trade::deal_convoy_need(w, &CORE_ECONOMY_HOST, buyer, t)
    }

    pub fn market_offers(w: &World, production: &[[i32; res::N]]) -> (Vec<[i32; res::N]>, Vec<[i32; res::N]>) {
        aoww_sim_economy::trade::market_offers(w, &CORE_ECONOMY_HOST, production)
    }

    pub fn serve_manual_contracts(w: &World, offers: &mut [[i32; res::N]], extra_offers: &mut [[i32; res::N]]) -> Vec<Vec<i32>> {
        aoww_sim_economy::trade::serve_manual_contracts(w, &CORE_ECONOMY_HOST, offers, extra_offers)
    }

    pub fn add_trade(w: &mut World, owner: CountryId, seller: CountryId, res: u8) {
        aoww_sim_economy::trade::add_trade(w, &CORE_ECONOMY_HOST, owner, seller, res);
    }

    pub fn economy(w: &World) -> Vec<(i64, i64, i64)> {
        aoww_sim_economy::trade::economy(w, &CORE_ECONOMY_HOST)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn economy_for_imports(w: &World) -> Vec<(i64, i64, i64)> {
        aoww_sim_economy::trade::economy_for_imports(w, &CORE_ECONOMY_HOST)
    }

    pub fn free_civs(w: &World, c: u16, civ: i64) -> i64 {
        aoww_sim_economy::trade::free_civs(w, &CORE_ECONOMY_HOST, c, civ)
    }

    pub fn free_civ_factories(w: &World, c: u16) -> i64 {
        aoww_sim_economy::trade::free_civ_factories(w, &CORE_ECONOMY_HOST, c)
    }

    pub(in crate::sim) fn sea_trade_ports(w: &World, owner: CountryId) -> Vec<u32> {
        aoww_sim_economy::trade::sea_trade_ports(w, owner)
    }

    pub(in crate::sim) fn sea_trade_route(w: &World, buyer: CountryId, seller: CountryId) -> Option<crate::sea_route::SeaRoute> {
        aoww_sim_economy::trade::sea_trade_route(w, &CORE_ECONOMY_HOST, buyer, seller)
    }

    #[cfg(feature = "test-support")]
    pub(crate) fn trade(w: &mut World) {
        aoww_sim_economy::trade::trade(w, &CORE_ECONOMY_HOST);
    }

    #[cfg(feature = "test-support")]
    pub(in crate::sim) fn economy_raw(w: &World) -> Vec<(i64, i64, i64)> {
        aoww_sim_economy::trade::economy_raw(w, &CORE_ECONOMY_HOST)
    }

    pub(in crate::sim) fn free_civs_without_intel(w: &World, c: u16, civ: i64) -> i64 {
        aoww_sim_economy::trade::free_civs_without_intel(w, &CORE_ECONOMY_HOST, c, civ)
    }
}

pub(crate) mod production {
    use crate::sim::economy_host::CORE_ECONOMY_HOST;
    use crate::sim::{EquipmentType, World};

    pub use aoww_sim_economy::production::{draw_equipment, send_named_model_stock, send_stock_equipment};
    use std::collections::BTreeSet;

    pub(in crate::sim) fn try_daily_production(
        w: &mut World,
        on_market: &mut dyn FnMut(&World, &[aoww_sim_economy::trade::MarketAccount]),
    ) -> Result<(), String> {
        aoww_sim_economy::production::try_daily_production_observed(w, &CORE_ECONOMY_HOST, on_market)
    }

    #[cfg(feature = "test-support")]
    pub(in crate::sim) fn try_production(w: &mut World) -> Result<(), String> {
        aoww_sim_economy::production::try_production(w, &CORE_ECONOMY_HOST)
    }

    pub(crate) fn send_planes(w: &mut World, source: u16, target: u16, kind: EquipmentType, amount: i64) -> Result<(), &'static str> {
        aoww_sim_economy::production::send_planes(w, &CORE_ECONOMY_HOST, source, target, kind, amount)
    }

    pub(in crate::sim) fn burn_fuel(w: &mut World) {
        aoww_sim_economy::production::burn_fuel(w, &CORE_ECONOMY_HOST);
    }

    pub(in crate::sim) fn division_upkeep_with_border_skip(w: &mut World, border: &BTreeSet<u32>) {
        aoww_sim_economy::production::division_upkeep_with_border_skip(w, &CORE_ECONOMY_HOST, border);
    }
}

pub mod logistics_runtime {
    #[cfg(feature = "test-support")]
    use crate::sim::CountryId;
    use crate::sim::economy_host::CORE_ECONOMY_HOST;
    use crate::sim::{Bin, HashMap, World};

    pub use aoww_sim_economy::logistics_runtime::{
        LogisticsBuilding, built_naval_base_level, built_supply_hub_level, naval_base_provinces,
    };

    pub(crate) fn complete_logistics_building(w: &mut World, c: u16, p: crate::country_ai::Project) -> bool {
        aoww_sim_economy::logistics_runtime::complete_logistics_building(w, &CORE_ECONOMY_HOST, c, p)
    }

    pub(crate) fn equipment_delivery_ratios(w: &World) -> HashMap<u32, u16> {
        aoww_sim_economy::logistics_runtime::equipment_delivery_ratios(w, &CORE_ECONOMY_HOST)
    }

    #[cfg(feature = "test-support")]
    pub(crate) fn reinforcement_sea_routes(w: &World) -> Vec<crate::sim::sea_supply::FundedSeaSupplyRoute> {
        if w.naval.sea_supply_shipments.is_empty() {
            return Vec::new();
        }
        crate::sim::sea_supply::funded_sea_supply(w, &crate::sim::supply::domestic_plan::current_domestic_supply_plan(w)).routes
    }

    #[cfg(feature = "test-support")]
    pub(crate) fn reinforcement_route_days_with_sea(
        w: &World,
        owner: CountryId,
        sea: &[crate::sim::sea_supply::FundedSeaSupplyRoute],
    ) -> Vec<f32> {
        let sea_tuples: Vec<_> =
            sea.iter().map(|r| (CountryId(r.owner), r.source, r.target, r.sea_zones, r.distance_m, r.capacity100)).collect();
        aoww_sim_economy::logistics_runtime::reinforcement_route_days_with_sea(w, &CORE_ECONOMY_HOST, owner, &sea_tuples)
    }

    pub(in crate::sim) fn state_logistics_buildings(w: &mut World, b: &mut Bin) {
        aoww_sim_economy::logistics_runtime::state_logistics_buildings(w, b);
    }
}

pub mod energy {
    use crate::sim::economy_host::CORE_ECONOMY_HOST;
    use crate::sim::{Bin, CommandError, CountryId, World};
    pub use aoww_sim_economy::energy::EnergyReport;

    pub fn energy_report_checked(w: &World, c: usize) -> Result<EnergyReport, String> {
        aoww_sim_economy::energy::energy_report_checked(w, &CORE_ECONOMY_HOST, c)
    }

    pub(crate) fn energy_report(w: &World, c: usize) -> EnergyReport {
        aoww_sim_economy::energy::energy_report(w, &CORE_ECONOMY_HOST, c)
    }

    pub(crate) fn civilian_handovers_received(w: &World) -> Vec<Vec<(u16, i64)>> {
        aoww_sim_economy::energy::civilian_handovers_received(w, &CORE_ECONOMY_HOST)
    }

    pub(crate) fn civilian_construction_coverage(
        w: &World,
        own: f32,
        total_civ: i64,
        received: &[(u16, i64)],
        coverage: impl Fn(usize) -> f32,
    ) -> f32 {
        aoww_sim_economy::energy::civilian_construction_coverage(w, own, total_civ, received, coverage)
    }

    pub(crate) fn energy_inputs_checked(w: &World) -> Result<(), String> {
        aoww_sim_economy::energy::energy_inputs_checked(w, &CORE_ECONOMY_HOST)
    }

    pub(crate) fn set_energy_priorities(w: &mut World, owner: CountryId, priorities: Option<[u8; 3]>) -> Result<(), CommandError> {
        aoww_sim_economy::energy::set_energy_priorities(w, owner, priorities).map_err(Into::into)
    }

    pub(crate) fn state_energy_priorities(w: &mut World, b: &mut Bin) {
        aoww_sim_economy::energy::state_energy_priorities(w, b);
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn energy_factories(w: &World) -> Vec<i32> {
        aoww_sim_economy::energy::energy_factories(w, &CORE_ECONOMY_HOST)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn coal_need(w: &World, c: usize, factories: i32) -> i32 {
        aoww_sim_economy::energy::coal_need(w, &CORE_ECONOMY_HOST, c, factories)
    }

    pub(crate) fn energy_reports_checked(world: &World) -> Result<Vec<EnergyReport>, String> {
        aoww_sim_economy::energy::energy_reports_checked(world, &CORE_ECONOMY_HOST)
    }
}

pub(crate) mod truck_wear {
    use crate::sim::economy_host::CORE_ECONOMY_HOST;

    use crate::sim::{CountryId, World};

    pub use aoww_sim_economy::truck_wear::HubTruckWearReport;
    pub use aoww_sim_economy::truck_wear::{
        settle_truck_natural_wear_before_capture_at, state_truck_natural_wear, truck_wear_identities_valid,
    };

    pub(crate) fn truck_wear_state_sources_checked(w: &World, state: usize, ncc_delta: f64) -> Result<(), String> {
        aoww_sim_economy::truck_wear::truck_wear_state_sources_checked(w, &CORE_ECONOMY_HOST, state, ncc_delta)
    }

    pub(crate) fn prospective_hub_truck_sources_checked(w: &World, owner: CountryId, hub: u32, level: u8) -> Result<(), String> {
        aoww_sim_economy::truck_wear::prospective_hub_truck_sources_checked(w, &CORE_ECONOMY_HOST, owner, hub, level)
    }

    pub(crate) fn truck_wear_live_inputs_checked(w: &World) -> Result<(), String> {
        aoww_sim_economy::truck_wear::truck_wear_live_inputs_checked(w, &CORE_ECONOMY_HOST)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn refresh_truck_wear_rate_snapshot_at(w: &mut World, hour: u64) -> Result<bool, String> {
        aoww_sim_economy::truck_wear::refresh_truck_wear_rate_snapshot_at(w, &CORE_ECONOMY_HOST, hour)
    }
}

pub mod catalog_buildings {
    use crate::sim::economy_host::CORE_ECONOMY_HOST;
    use crate::sim::{CommandError, CountryId, World};
    pub use aoww_sim_economy::catalog_buildings::{
        CatalogBuilding, CatalogProject, add_catalog_country_modifiers, catalog_exclusive_conflict, catalog_existing_levels,
        catalog_modifier_control, catalog_modifier_key, catalog_project_cost, catalog_reserved_slots, catalog_state_modifier,
        catalog_used_slots, state_catalog_buildings, typed_catalog_kind,
    };

    pub(crate) fn cancel_catalog_construction(w: &mut World, owner: CountryId, index: u16) -> Result<(), CommandError> {
        aoww_sim_economy::catalog_buildings::cancel_catalog_construction(w, owner, index).map_err(Into::into)
    }

    pub(crate) fn move_catalog_construction(w: &mut World, owner: CountryId, index: u16, up: bool) -> Result<(), CommandError> {
        aoww_sim_economy::catalog_buildings::move_catalog_construction(w, owner, index, up).map_err(Into::into)
    }

    pub(crate) fn geographic_state_modifier(w: &World, state: usize, key: &str) -> f64 {
        aoww_sim_economy::catalog_buildings::geographic_state_modifier(w, &CORE_ECONOMY_HOST, state, key)
    }

    pub fn catalog_building_limit(w: &World, state: usize, province: u32, id: &str, hard: i32) -> i32 {
        aoww_sim_economy::catalog_buildings::catalog_building_limit(w, &CORE_ECONOMY_HOST, state, province, id, hard)
    }

    pub fn catalog_source_cap(w: &World, state: usize, def: &crate::buildings::BuildingDef) -> Result<i32, CommandError> {
        aoww_sim_economy::catalog_buildings::catalog_source_cap(w, &CORE_ECONOMY_HOST, state, def).map_err(Into::into)
    }

    pub fn catalog_construction_check(
        w: &World,
        owner: CountryId,
        state: usize,
        province: u32,
        id: &str,
        repair: bool,
    ) -> Result<(), CommandError> {
        aoww_sim_economy::catalog_buildings::catalog_construction_check(w, &CORE_ECONOMY_HOST, owner, state, province, id, repair)
            .map_err(Into::into)
    }

    pub fn check_queue_catalog_constructions(
        w: &World,
        owner: CountryId,
        state: usize,
        province: u32,
        id: &str,
        repair: bool,
        count: u16,
    ) -> Result<(), CommandError> {
        aoww_sim_economy::catalog_buildings::check_queue_catalog_constructions(
            w,
            &CORE_ECONOMY_HOST,
            owner,
            state,
            province,
            id,
            repair,
            count,
        )
        .map_err(Into::into)
    }

    pub fn catalog_build_allocation(w: &World, owner: CountryId, civ: i64) -> Vec<i64> {
        aoww_sim_economy::catalog_buildings::catalog_build_allocation(w, &CORE_ECONOMY_HOST, owner, civ)
    }

    pub fn catalog_building_rows(w: &World, observer: u16) -> Vec<serde_json::Value> {
        let mut rows = Vec::new();
        for stock in &w.buildings.catalog_buildings {
            if crate::sim::world_map_state::state_holder(w, stock.state as usize) != observer
                || stock.province != 0 && w.controller.get(stock.province as usize).copied() != Some(CountryId(observer))
            {
                continue;
            }
            let Some(st) = w.st.states.get(stock.state as usize) else {
                continue;
            };
            rows.push(serde_json::json!({"kind":"catalog_building","state":st.id,"province":stock.province,"building":stock.id,"completed_levels":stock.levels,"damage_milli":stock.damage_milli,"repair_speed_millionths":stock.repair_speed_millionths}));
        }
        let assigned = if w.buildings.catalog_construction.iter().any(|p| p.owner == observer) {
            let civ = crate::sim::trade::economy(w).get(observer as usize).map_or(0, |e| e.1);
            catalog_build_allocation(w, CountryId(observer), civ)
        } else {
            Vec::new()
        };
        for (index, project) in w.buildings.catalog_construction.iter().filter(|p| p.owner == observer).enumerate() {
            let Some(st) = w.st.states.get(project.state as usize) else {
                continue;
            };
            rows.push(serde_json::json!({"kind":"catalog_project","index":index,"state":st.id,"province":project.province,"building":project.id,"repair":project.repair,"progress":project.progress,"cost":catalog_project_cost(w, project),"assigned_factories":assigned.get(index).copied().unwrap_or(0)}));
        }
        rows
    }

    pub(crate) fn queue_catalog_constructions(
        w: &mut World,
        owner: CountryId,
        state: usize,
        province: u32,
        id: &str,
        repair: bool,
        count: u16,
    ) -> Result<(), CommandError> {
        aoww_sim_economy::catalog_buildings::queue_catalog_constructions(w, &CORE_ECONOMY_HOST, owner, state, province, id, repair, count)
            .map_err(Into::into)
    }

    pub(crate) fn initialize_catalog_buildings(w: &mut World, data: &crate::game_data::GameData) {
        for (state, source) in data.states.iter().enumerate() {
            for (province, id, levels, allowed) in &source.catalog_buildings {
                aoww_sim_economy::catalog_buildings::initialize_catalog_building_entry(
                    w,
                    &CORE_ECONOMY_HOST,
                    state,
                    *province,
                    id,
                    *levels,
                    allowed.as_ref(),
                );
            }
        }
        aoww_sim_economy::catalog_buildings::finalize_catalog_buildings(w);
    }

    pub(crate) fn catalog_repair_projects(w: &World, owner: CountryId, selected: Option<u16>) -> Vec<CatalogProject> {
        aoww_sim_economy::catalog_buildings::catalog_repair_projects(w, &CORE_ECONOMY_HOST, owner, selected)
    }

    pub(crate) fn queue_catalog_repairs(w: &mut World, owner: CountryId, selected: Option<u16>) -> usize {
        aoww_sim_economy::catalog_buildings::queue_catalog_repairs(w, &CORE_ECONOMY_HOST, owner, selected)
    }

    pub(crate) fn run_catalog_build_queue(w: &mut World, owner: CountryId, factories: i64, cp: f64, country_speed: f64) {
        aoww_sim_economy::catalog_buildings::run_catalog_build_queue(w, &CORE_ECONOMY_HOST, owner, factories, cp, country_speed);
    }

    pub(crate) fn scripted_catalog_construction(
        w: &mut World,
        owner: CountryId,
        state: usize,
        province: u32,
        id: &str,
        amount: i32,
        instant: bool,
    ) -> Result<(), String> {
        aoww_sim_economy::catalog_buildings::scripted_catalog_construction(
            w,
            &CORE_ECONOMY_HOST,
            owner,
            state,
            province,
            id,
            amount,
            instant,
        )
    }

    pub(crate) fn damage_catalog_stock(
        w: &mut World,
        state: usize,
        province: Option<u32>,
        id: &str,
        damage: u32,
        repair_speed_millionths: i32,
    ) -> Result<(), String> {
        aoww_sim_economy::catalog_buildings::damage_catalog_stock(
            w,
            &CORE_ECONOMY_HOST,
            state,
            province,
            id,
            damage,
            repair_speed_millionths,
        )
    }
}
