use super::CoreNavalAirHost;
use crate::sim::{CountryId, World};
use aoww_sim_naval_air::NavalAirDesignHost;

impl NavalAirDesignHost for CoreNavalAirHost {
    fn equipment_reward_snapshot(
        &self,
        w: &World,
        owner: CountryId,
        equipment: &str,
        categories: &[String],
        inherited: Option<&aoww_economy::equipment_rewards::EquipmentRewardSnapshot>,
        instant_only: bool,
    ) -> aoww_economy::equipment_rewards::EquipmentRewardSnapshot {
        crate::sim::equipment_bonuses::equipment_reward_snapshot(w, owner, equipment, categories, inherited, instant_only)
    }

    fn country_equipment_design_xp(&self, w: &World, owner: CountryId, licensed_fee: f64, branch: u8) -> Result<i32, String> {
        crate::sim::equipment_designs::country_equipment_design_xp(w, owner, licensed_fee, branch).map_err(|e| e.to_string())
    }

    fn design_template_bonus_preview(
        &self,
        w: &World,
        owner: CountryId,
        equipment: &str,
        categories: &[String],
        base_xp: i32,
    ) -> Result<(i32, Option<u64>), String> {
        crate::sim::design_template_bonuses::design_template_bonus_preview(w, owner, equipment, categories, base_xp)
            .map_err(|e| e.to_string())
    }

    fn consume_design_template_bonus(&self, w: &mut World, owner: CountryId, id: Option<u64>) -> Result<(), String> {
        crate::sim::design_template_bonuses::consume_design_template_bonus(w, owner, id).map_err(|e| e.to_string())
    }

    fn licensed_naval_production_speed(&self, w: &World, owner: CountryId, design: u32) -> f64 {
        crate::sim::licenses::license_versions::licensed_naval_production_speed(w, owner, design)
    }

    fn has_licensed_naval_origin(&self, w: &World, owner: CountryId, design: u32) -> bool {
        crate::sim::licenses::license_versions::has_licensed_naval_origin(w, owner, design)
    }

    fn licensed_mio_change_xp(&self, w: &World, owner: CountryId, parent: u32, naval: bool, mio: Option<u32>) -> i32 {
        crate::sim::licenses::license_versions::licensed_mio_change_xp(w, owner, parent, naval, mio)
    }

    fn licensed_mio_is_buyer_bound(&self, w: &World, owner: CountryId, parent: u32, naval: bool) -> bool {
        crate::sim::licenses::license_versions::licensed_mio_is_buyer_bound(w, owner, parent, naval)
    }

    fn licensed_naval_mio_snapshot<'a>(
        &self,
        w: &'a World,
        owner: CountryId,
        parent: u32,
    ) -> Option<&'a aoww_economy::naval_designs::NavalEquipmentSnapshot> {
        crate::sim::licenses::license_versions::licensed_naval_mio_snapshot(w, owner, parent)
    }

    fn licensed_upgrade_xp_factor(&self, w: &World, owner: CountryId, parent: u32, naval: bool) -> f64 {
        crate::sim::licenses::license_versions::licensed_upgrade_xp_factor(w, owner, parent, naval)
    }

    fn record_licensed_derivative_with_mio(
        &self,
        w: &mut World,
        owner: CountryId,
        id: u32,
        parent: u32,
        naval: bool,
        buyer_mio_bound: bool,
    ) -> bool {
        crate::sim::licenses::license_versions::record_licensed_derivative_with_mio(w, owner, id, parent, naval, buyer_mio_bound).is_ok()
    }

    fn mio_manufacturer_callback(&self, w: &mut World, owner: CountryId, org: u16, assigned: bool) {
        crate::sim::mio::mio_manufacturer_callback(w, owner, org, assigned);
    }

    fn assigned_variant_mio(&self, w: &mut World, owner: CountryId, org: u16) {
        crate::sim::mio::assigned_variant_mio(w, owner, org);
    }

    fn mio_design_change_xp(&self, w: &World, mio: u32) -> i32 {
        crate::sim::mio::mio_design_change_xp(w, mio)
    }

    fn mio_model_equipment_bonus(
        &self,
        w: &World,
        mio: u32,
        equipment: &str,
        categories: &[String],
    ) -> std::collections::BTreeMap<String, f64> {
        crate::sim::mio::mio_model_equipment_bonus(w, mio, equipment, categories)
    }

    fn mio_model_production(
        &self,
        w: &World,
        mio: u32,
        equipment: &str,
        categories: &[String],
        has_equipment_snapshot: bool,
    ) -> aoww_economy::mio::MioProduction {
        crate::sim::mio::mio_model_production(w, mio, equipment, categories, has_equipment_snapshot)
    }

    fn mio_task_room(&self, w: &World, mio: u32, reuse_org: bool) -> bool {
        crate::sim::mio::mio_task_room(w, mio, reuse_org)
    }

    fn mio_can_design_model(&self, w: &World, owner: CountryId, equipment: &str, categories: &[String], mio: u32) -> bool {
        crate::sim::mio::mio_can_design_model(w, owner, equipment, categories, mio)
    }

    fn mio_country(&self, w: &World, mio: u32) -> CountryId {
        aoww_types::CountryId(crate::sim::mio::mio_country(w, mio))
    }

    fn resolve_history_mio(&self, w: &World, owner: CountryId, token: &str) -> Option<u32> {
        crate::script::resolve_history_mio(w, owner, token)
    }

    #[cfg(feature = "test-support")]
    fn record_dlc_naval_recipe_constructed(&self) {
        super::super::test_runtime::record_naval_recipe();
    }

    fn new_naval_design_stamp_memo(&self) -> Box<dyn std::any::Any> {
        Box::new(crate::sim::unit_fuel::types::NavalDesignStampMemo::for_fuel_pass())
    }
}
