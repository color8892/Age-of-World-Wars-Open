use super::CoreEconomyHost;
use crate::sim::{CountryId, EquipmentType, World};
use aoww_sim_economy::EconomyHost;
use aoww_sim_economy::EconomyProductionHost;

impl EconomyProductionHost for CoreEconomyHost {
    fn agency_factory_use(&self, w: &World, c: CountryId) -> i64 {
        crate::country_ai::agency_factory_use(w, c.raw())
    }

    fn gie_host_factories(&self, w: &World) -> Vec<(i32, i32)> {
        crate::sim::exile::gie_host_factories(w)
    }

    fn intel_preparation_factory_use(&self, w: &World, owner: CountryId) -> i64 {
        crate::sim::intel_preparation::intel_preparation_factory_use(w, owner)
    }

    fn license_civs_paid(&self, w: &World, c: CountryId) -> i64 {
        aoww_sim_economy::licenses::license_civs_paid(w, self, c.raw())
    }

    fn naval_resource_need(&self, w: &World) -> Vec<[i32; crate::sim::res::N]> {
        crate::sim::naval_construction::naval_resource_need(w)
    }

    fn refresh_sea_shipments(&self, w: &mut World) {
        crate::sim::naval_invasion::refresh_sea_shipments(w);
    }

    fn reactor_state_modifier(&self, w: &World, state: usize, key: &str) -> f64 {
        crate::sim::nuclear::reactor_state_modifier(w, state, key)
    }

    fn controlled_factory_cap(&self, w: &World, state: usize) -> i32 {
        crate::sim::occupation_threshold_schedule::controlled_factory_cap(w, state)
    }

    fn controlled_resource_bonus(&self, w: &World, state: usize) -> f32 {
        crate::sim::occupation_threshold_schedule::controlled_resource_bonus(w, state)
    }

    fn trade_opinion_milli(&self, w: &World, from: CountryId, to: CountryId) -> Option<i64> {
        crate::sim::opinion_modifiers::trade_opinion_milli(w, from.raw(), to.raw())
    }

    fn trade_convoy_route(
        &self,
        w: &World,
        owner: CountryId,
        from: Vec<u32>,
        to: Vec<u32>,
    ) -> aoww_world::state::sea_route::TradeRouteCache {
        let mut blocked = Vec::new();
        let route = crate::sea_route::find_with(&w.st.map, &from, &to, |a, b| {
            if self.sea_edge_allowed(w, owner, a, b, false) {
                return true;
            }
            blocked.push((a.min(b), a.max(b)));
            false
        });
        blocked.sort_unstable();
        blocked.dedup();
        aoww_world::state::sea_route::TradeRouteCache { from, to, route, blocked }
    }

    fn convoy_route_open(&self, w: &World, owner: CountryId, route: &aoww_logistics::shipments::SeaRoute, army: bool) -> bool {
        crate::sim::sea_access::convoy_route_open(w, owner, route, army)
    }

    fn special_project_resource_demand(&self, w: &World, country: CountryId) -> [f64; crate::sim::res::N] {
        crate::sim::special_projects::special_project_resource_demand(w, country)
    }

    fn factory_handovers(&self, w: &World) -> Vec<(u16, u16, f64, f64)> {
        crate::sim::subject_levels::factory_handovers(w)
    }

    fn trade_privilege(&self, w: &World, seller: CountryId, buyer: CountryId) -> Option<(f64, f64)> {
        crate::sim::targeted_economy::trade_privilege(w, seller, buyer)
    }

    fn trade_terms(&self, w: &World) -> Box<dyn aoww_sim_economy::trade::TradeTermsQuery> {
        struct CoreTradeTerms(crate::sim::targeted_economy::TradeTerms);
        impl aoww_sim_economy::trade::TradeTermsQuery for CoreTradeTerms {
            fn get(&self, seller: CountryId, buyer: CountryId) -> Option<(f64, f64)> {
                self.0.get(seller, buyer)
            }
            fn kept_back(&self, seller: CountryId) -> f64 {
                self.0.kept_back(seller)
            }
            fn kept_back_share(&self, seller: CountryId, buyer: CountryId) -> f64 {
                self.0.kept_back_share(seller, buyer)
            }
        }
        Box::new(CoreTradeTerms(crate::sim::targeted_economy::trade_terms(w)))
    }

    fn operative_trade_influence(&self, w: &World, owner: CountryId, target: u16) -> f64 {
        crate::sim::operative_missions::operative_trade_influence(w, owner, target)
    }

    fn diag(&self, msg: &str) {
        diag!("{msg}");
    }

    fn naval_work_day_with_energy_coverages(&self, w: &mut World, dockyards: &[i32], coverages: &[f32]) -> Vec<(u32, i64)> {
        aoww_sim_naval_air::naval_construction::naval_work_day_with_energy(
            w,
            &crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST,
            dockyards,
            coverages,
        )
    }

    fn train_inventory_valid(&self, w: &World) -> bool {
        crate::sim::train_inventory::train_inventory_valid(w)
    }

    fn reconcile_unit_fuel_buffers(&self, w: &mut World) {
        crate::sim::unit_fuel::buffers::reconcile_unit_fuel_buffers(w);
    }

    fn gie_host_dockyards(&self, w: &World) -> Vec<i32> {
        crate::sim::exile::gie_host_dockyards(w)
    }

    fn receive_service_production_batch_with_properties(
        &self,
        w: &mut World,
        deliveries: &[(u16, EquipmentType, u32, u32, i32)],
    ) -> Result<(), String> {
        crate::sim::aircraft_service::transfers::receive_service_production_batch_with_properties(w, deliveries)
    }

    fn add_produced_missiles(&self, w: &mut World, owner: CountryId, design: u32, made: u32) {
        crate::sim::missiles::add_produced_missiles(w, owner, design, made);
    }

    fn licensed_equipment_production_speed(&self, w: &World, owner: CountryId, id: u32) -> f64 {
        aoww_sim_economy::licenses::license_versions::licensed_equipment_production_speed(w, self, owner, id)
    }
}
