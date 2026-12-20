use super::CoreAiHost;
use crate::sim::{CountryId, World};
use aoww_ai_api::AiConstructionHost;
use aoww_country::ai::{BuildingKind, Project};

impl AiConstructionHost for CoreAiHost {
    fn queueable_levels(&self, w: &World, owner: CountryId, state: u32, province: u32, kind: aoww_country::ai::BuildingKind) -> i32 {
        crate::country_ai::queueable_levels(w, owner.raw(), state, province, kind)
    }

    fn building_dlc_allowed(&self, w: &World, country: CountryId, kind: BuildingKind) -> bool {
        w.st.buildings
            .defs
            .get(kind.vanilla_id())
            .and_then(|d| d.dlc_allowed.as_ref())
            .is_none_or(|t| crate::script::conditions::trigger(w, t, country.raw()) == Some(true))
    }

    fn free_civs_by_country(&self, w: &World, economies: &[(i64, i64, i64)]) -> Vec<i64> {
        aoww_sim_economy::trade::free_civs_by_country(w, crate::sim::economy_rules(), economies)
    }

    fn resource_project_gains(&self, w: &World, owner: CountryId, state: usize) -> [[i32; aoww_types::res::N]; 2] {
        aoww_sim_economy::trade::resource_project_gains(w, crate::sim::economy_rules(), owner, state)
    }

    fn free_civs(&self, w: &World, country: CountryId, civ: i64) -> i64 {
        crate::sim::trade::free_civs(w, country.raw(), civ)
    }

    fn economy(&self, w: &World) -> Vec<(i64, i64, i64)> {
        crate::sim::trade::economy(w)
    }

    fn civilian_construction_coverage_for(&self, w: &World, country: CountryId, total_civs: i64) -> f32 {
        let received = crate::sim::energy::civilian_handovers_received(w);
        crate::sim::energy::civilian_construction_coverage(
            w,
            crate::sim::energy::energy_report(w, country.index()).class_coverage[0],
            total_civs,
            received.get(country.index()).map_or(&[][..], Vec::as_slice),
            |s| crate::sim::energy::energy_report(w, s).class_coverage[0],
        )
    }

    fn civilian_construction_coverages(&self, w: &World, economy: &[(i64, i64, i64)]) -> Result<Vec<f32>, String> {
        let energy = crate::sim::energy::energy_reports_checked(w)?;
        let received = crate::sim::energy::civilian_handovers_received(w);
        Ok(energy
            .iter()
            .enumerate()
            .map(|(c, r)| {
                crate::sim::energy::civilian_construction_coverage(
                    w,
                    r.class_coverage[0],
                    economy.get(c).map_or(0, |e| e.1),
                    received.get(c).map_or(&[][..], Vec::as_slice),
                    |s| energy.get(s).map_or(0.0, |e| e.class_coverage[0]),
                )
            })
            .collect())
    }

    fn energy_class_coverage(&self, w: &World, country: CountryId) -> f32 {
        crate::sim::energy::energy_report(w, country.index()).class_coverage[0]
    }

    fn catalog_building_limit(&self, w: &World, state: usize, province: u32, id: &str, hard: i32) -> i32 {
        crate::sim::catalog_buildings::catalog_building_limit(w, state, province, id, hard)
    }

    fn catalog_existing_levels(&self, w: &World, state: usize, province: u32, id: &str) -> i32 {
        crate::sim::catalog_buildings::catalog_existing_levels(w, state, province, id)
    }

    fn catalog_exclusive_conflict(&self, w: &World, state: usize, _province: u32, id: &str) -> bool {
        crate::sim::catalog_buildings::catalog_exclusive_conflict(w, state, id, true)
    }

    fn catalog_reserved_slots(&self, w: &World, state: usize) -> i32 {
        crate::sim::catalog_buildings::catalog_reserved_slots(w, state)
    }

    fn catalog_used_slots(&self, w: &World, state: usize) -> i32 {
        crate::sim::catalog_buildings::catalog_used_slots(w, state)
    }

    fn catalog_repair_projects_count(&self, w: &World, owner: CountryId, selected: Option<u16>) -> usize {
        crate::sim::catalog_buildings::catalog_repair_projects(w, owner, selected).len()
    }

    fn queue_catalog_repairs(&self, w: &mut World, owner: CountryId, selected: Option<u16>) -> usize {
        crate::sim::catalog_buildings::queue_catalog_repairs(w, owner, selected)
    }

    fn run_catalog_build_queue(&self, w: &mut World, owner: CountryId, factories: i64, cp_per_factory: f64, construction_factor: f64) {
        crate::sim::catalog_buildings::run_catalog_build_queue(w, owner, factories, cp_per_factory, construction_factor);
    }

    fn geographic_state_modifier(&self, w: &World, state: usize, key: &str) -> f64 {
        crate::sim::catalog_buildings::geographic_state_modifier(w, state, key)
    }

    fn direct_state_construction_factor(&self, w: &World, state: usize, kind: BuildingKind, repair: bool) -> f64 {
        crate::sim::direct_state_modifiers::direct_state_construction_factor(w, state, kind, repair)
    }

    fn reactor_state_modifier(&self, w: &World, state: usize, key: &str) -> f64 {
        crate::sim::nuclear::reactor_state_modifier(w, state, key)
    }

    fn reactor_used_slots(&self, w: &World, state: usize) -> i32 {
        crate::sim::nuclear::reactor_used_slots(w, state)
    }

    fn reactor_build_levels(&self, w: &World, country: CountryId, state: usize, kind: BuildingKind, ignore_queue: bool) -> i32 {
        crate::sim::nuclear::reactor_build_levels(w, country, state, kind, ignore_queue)
    }

    fn change_reactor_levels(&self, w: &mut World, state: usize, kind: BuildingKind, delta: i32) -> bool {
        crate::sim::nuclear::change_reactor_levels(w, state, kind, delta)
    }

    fn repair_reactor(&self, w: &mut World, country: CountryId, state: usize, kind: BuildingKind) -> bool {
        crate::sim::nuclear::repair_reactor(w, country, state, kind)
    }

    fn nuclear_damage_is_provincial(&self, kind: BuildingKind) -> bool {
        crate::sim::nuclear_strikes::nuclear_damage_is_provincial(kind)
    }

    fn nuclear_damage_kind(&self, kind: BuildingKind) -> bool {
        crate::sim::nuclear_strikes::nuclear_damage_kind(kind)
    }

    fn consume_nuclear_damage_level(&self, w: &mut World, state: u32, province: u32, kind: BuildingKind) {
        crate::sim::nuclear_strikes::consume_nuclear_damage_level(w, state, province, kind);
    }

    fn repair_nuclear_building(&self, w: &mut World, country: CountryId, state: u32, province: u32, kind: BuildingKind) -> bool {
        crate::sim::nuclear_strikes::repair_nuclear_building(w, country, state, province, kind)
    }

    fn rocket_site_build_levels(&self, w: &World, country: CountryId, state: usize, ignore_queue: bool) -> i32 {
        crate::sim::missiles::rocket_site_build_levels(w, country, state, ignore_queue)
    }

    fn queueable_air_defense_level(&self, w: &World, country: CountryId, state: usize, kind: BuildingKind) -> i32 {
        crate::sim::air_defense::queueable_air_defense_level(w, country.raw(), state, kind)
    }

    fn complete_logistics_building(&self, w: &mut World, country: CountryId, project: Project) -> bool {
        crate::sim::logistics_runtime::complete_logistics_building(w, country.raw(), project)
    }

    fn repairable_railway_segments(&self, w: &World, country: CountryId) -> Vec<(u32, u32, u32, u8)> {
        crate::sim::supply::railway::repairable_railway_segments(w, country)
    }

    fn railway_edge_level(&self, w: &World, a: u32, b: u32) -> u8 {
        crate::sim::supply::railway::railway_edge_level(w, a, b)
    }

    fn railway_edge_damage(&self, w: &World, a: u32, b: u32) -> u8 {
        crate::sim::supply::railway::railway_edge_damage(w, a, b)
    }

    fn railway_build_allowed(&self, w: &World, builder: CountryId, province: u32, owner: CountryId) -> bool {
        crate::sim::supply::railway::railway_build_allowed(w, builder.raw(), province, owner.raw())
    }

    fn repair_railway_edge(&self, w: &mut World, a: u32, b: u32) -> bool {
        crate::sim::supply::railway::repair_railway_edge(w, a, b)
    }

    fn raise_railway_path(&self, w: &mut World, path: &[u32], delta: u8) -> bool {
        crate::sim::supply::railway::raise_railway_path(w, path, delta)
    }

    fn facility_build_location_allowed(&self, w: &World, province: u32, kind: BuildingKind) -> bool {
        crate::sim::special_projects::facility_build_location_allowed(w, province, kind)
    }

    fn add_special_project_facility(&self, w: &mut World, province: u32, kind: BuildingKind) -> bool {
        crate::sim::special_projects::add_special_project_facility(w, province, kind)
    }

    fn construction_project_cost(&self, w: &World, country: CountryId, project: &Project) -> i64 {
        crate::sim::special_projects::construction_project_cost(w, country.raw(), project)
    }
}
