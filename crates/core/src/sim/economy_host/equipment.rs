use super::{CoreEconomyHost, economy_error_from_command};
use crate::sim::{CountryId, Division, DivisionTemplate, EquipmentType, KINDS, World};
use aoww_air_service::{AircraftServiceLedger, ServiceModelSource, ServiceRole};
use aoww_data::units_data::SubUnitModifier;
use aoww_economy::equipment_designs::EquipmentDesign;
use aoww_economy::naval_designs::NavalEquipmentSnapshot;
use aoww_logistics::lots::EquipmentLots;
use aoww_navy::naval_ship_catalog::ResolvedDesign;
use aoww_sim_economy::EconomyCommandError;
use aoww_sim_economy::EconomyEquipmentHost;
use std::collections::{BTreeMap, HashMap, HashSet};

impl EconomyEquipmentHost for CoreEconomyHost {
    fn aircraft_design_profiles_valid(&self, w: &World) -> bool {
        crate::sim::aircraft_designs::aircraft_design_profiles_valid(w)
    }

    fn catalog_design_valid(&self, w: &World, owner: CountryId, d: &EquipmentDesign) -> bool {
        crate::sim::aircraft_designs::catalog_design_valid(w, owner, d)
    }

    fn aircraft_inventory(&self, w: &World) -> Box<dyn ServiceModelSource> {
        Box::new(aoww_sim_naval_air::aircraft_service::ledger_source(w, crate::sim::naval_air_rules()))
    }

    fn commit_aircraft_service_with_crew(&self, w: &mut World, ledger: AircraftServiceLedger, return_removed: bool) -> Result<(), String> {
        crate::sim::aircraft_service::commit_aircraft_service_with_crew(w, ledger, return_removed)
    }

    fn change_named_aircraft_stock(
        &self,
        w: &mut World,
        owner: CountryId,
        id: u32,
        kind: EquipmentType,
        amount: i64,
    ) -> Result<(), String> {
        crate::sim::aircraft_service::operations::change_named_aircraft_stock(w, owner, id, kind, amount)
    }

    fn full_aircraft_batch_properties_valid(&self, w: &World) -> bool {
        crate::sim::aircraft_service::operations::full_aircraft_batch_properties_valid(w)
    }

    fn prepare_aircraft_role(
        &self,
        w: &World,
        ledger: &mut AircraftServiceLedger,
        c: u16,
        r: ServiceRole,
        src: &dyn ServiceModelSource,
    ) -> Result<(), String> {
        crate::sim::aircraft_service::transfers::prepare_aircraft_role(w, ledger, c, r, &src)
    }

    fn apply_instant_naval_equipment_rewards(&self, w: &mut World, owner: CountryId) -> Result<(), String> {
        crate::sim::naval_construction::apply_instant_naval_equipment_rewards(w, owner)
    }

    fn import_licensed_naval_design(
        &self,
        w: &mut World,
        buyer: CountryId,
        name: &str,
        design: &ResolvedDesign,
        snapshot: &NavalEquipmentSnapshot,
    ) -> Result<u32, EconomyCommandError> {
        crate::sim::naval_construction::designs::import_licensed_naval_design(w, buyer, name, design, snapshot)
            .map_err(economy_error_from_command)
    }

    fn frozen_naval_design_snapshot(
        &self,
        w: &World,
        source: u16,
        hull: &str,
        variant: Option<&str>,
    ) -> Result<(ResolvedDesign, NavalEquipmentSnapshot), String> {
        crate::sim::naval_construction::naming_history::frozen_naval_design_snapshot(w, source, hull, variant)
    }

    fn country_sub_unit_modifiers(&self, w: &World, c: u16) -> HashMap<String, SubUnitModifier> {
        crate::sim::world_country::country_sub_unit_modifiers(w, c)
    }

    fn refresh_template_combat_of(&self, w: &mut World, c: u16) {
        crate::sim::world_country::refresh_template_combat_of(w, c);
    }

    fn draw_families_in_order(
        &self,
        stock: &mut [i64; KINDS],
        captured: &mut [i64; KINDS],
        named: &mut EquipmentLots,
        foreign: &mut EquipmentLots,
        models: &BTreeMap<u32, String>,
        needs: &BTreeMap<String, i64>,
        foreign_ok: bool,
        order: &[u32],
    ) -> (i64, EquipmentLots) {
        crate::sim::armor_allocation::draw_families_in_order(stock, captured, named, foreign, models, needs, foreign_ok, order)
    }

    fn country_training_days(&self, w: &World, country: usize, template: &DivisionTemplate) -> u16 {
        crate::sim::division_template::country_training_days(w, country, template)
    }

    fn special_forces_change_allowed(&self, w: &World, owner: CountryId, sf: i64, other: i64) -> bool {
        crate::sim::special_forces::special_forces_change_allowed(w, owner, sf, other)
    }

    fn anonymous_reliability_for(&self, w: &World, owner: Option<u16>, t: &DivisionTemplate, enabled: &HashSet<&str>) -> [f64; KINDS] {
        crate::sim::exercise_attrition::anonymous_reliability_for(w, owner, t, enabled)
    }

    fn division_physical_reliability(&self, w: &World, d: &Division, upkeep: f32) -> f32 {
        crate::sim::exercise_attrition::division_physical_reliability(w, d, upkeep)
    }

    fn division_physical_reliability_from<'w>(
        &self,
        w: &'w World,
        d: &Division,
        upkeep: f32,
        enabled: &HashSet<&str>,
        kinds: &BTreeMap<u32, usize>,
        held_and_anon: (&[i64; KINDS], &[f64; KINDS]),
        design_of: &dyn Fn(u32) -> Option<&'w EquipmentDesign>,
    ) -> f32 {
        crate::sim::exercise_attrition::division_physical_reliability_from(w, d, upkeep, enabled, kinds, held_and_anon, design_of)
    }

    fn design_template_bonus_preview(
        &self,
        w: &World,
        owner: CountryId,
        equipment: &str,
        categories: &[String],
        base_xp: i32,
    ) -> Result<(i32, Option<u64>), EconomyCommandError> {
        crate::sim::design_template_bonuses::design_template_bonus_preview(w, owner, equipment, categories, base_xp)
            .map_err(economy_error_from_command)
    }

    fn consume_design_template_bonus(&self, w: &mut World, owner: CountryId, id: Option<u64>) -> Result<(), EconomyCommandError> {
        crate::sim::design_template_bonuses::consume_design_template_bonus(w, owner, id).map_err(economy_error_from_command)
    }

    fn change_named_missile_stock(&self, w: &mut World, owner: CountryId, design: u32, amount: i64) -> Result<(), String> {
        crate::sim::missiles::change_named_missile_stock(w, owner, design, amount)
    }

    fn missile_production_ready(&self, w: &World, owner: CountryId, id: u32) -> bool {
        crate::sim::missiles::missile_production_ready(w, owner, id)
    }

    fn intel_cost_equipment_lots_valid(&self, w: &World, id: &str, lots: &EquipmentLots, amount: u32) -> bool {
        crate::sim::intel_preparation::intel_cost_equipment_lots_valid(w, id, lots, amount)
    }
}
