pub mod equipment_bonuses {
    #[allow(unused_imports)]
    use crate::sim::CountryId;
    #[allow(unused_imports)]
    use crate::sim::EquipmentType;
    #[allow(unused_imports)]
    use crate::sim::MioEquipmentBonus;
    #[allow(unused_imports)]
    use crate::sim::MioProduction;
    #[allow(unused_imports)]
    use crate::sim::World;
    #[allow(unused_imports)]
    use crate::sim::equipment_designs;
    #[allow(unused_imports)]
    pub use aoww_sim_economy::equipment_bonuses::{
        EquipmentReward, EquipmentRewardSnapshot, equipment_reward_matches, equipment_reward_snapshot_valid, state_equipment_rewards,
    };
    #[allow(unused_imports)]
    use std::collections::HashSet;
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn equipment_model_stat(w: &World, owner: CountryId, design: &equipment_designs::EquipmentDesign, key: &str) -> Option<f64> {
        aoww_sim_economy::equipment_bonuses::equipment_model_stat(w, &crate::sim::economy_host::CORE_ECONOMY_HOST, owner, design, key)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn equipment_reward_snapshot(
        w: &World,
        owner: CountryId,
        equipment: &str,
        categories: &[String],
        inherited: Option<&EquipmentRewardSnapshot>,
        instant_only: bool,
    ) -> EquipmentRewardSnapshot {
        aoww_sim_economy::equipment_bonuses::equipment_reward_snapshot(
            w,
            &crate::sim::economy_host::CORE_ECONOMY_HOST,
            owner,
            equipment,
            categories,
            inherited,
            instant_only,
        )
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn effective_equipment_rewards(
        w: &World,
        owner: CountryId,
        design: &equipment_designs::EquipmentDesign,
    ) -> EquipmentRewardSnapshot {
        aoww_sim_economy::equipment_bonuses::effective_equipment_rewards(w, &crate::sim::economy_host::CORE_ECONOMY_HOST, owner, design)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn equipment_batch_reliability(w: &World, owner: CountryId, design: &equipment_designs::EquipmentDesign, delta_ppm: i32) -> f64 {
        aoww_sim_economy::equipment_bonuses::equipment_batch_reliability(
            w,
            &crate::sim::economy_host::CORE_ECONOMY_HOST,
            owner,
            design,
            delta_ppm,
        )
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn production_batch_reliability_delta(
        w: &World,
        owner: CountryId,
        kind: EquipmentType,
        model: u32,
        maker: Option<u32>,
        production: MioProduction,
    ) -> i32 {
        aoww_sim_economy::equipment_bonuses::production_batch_reliability_delta(
            w,
            &crate::sim::economy_host::CORE_ECONOMY_HOST,
            owner,
            kind,
            model,
            maker,
            production,
        )
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn equipment_model_combat(w: &World, owner: CountryId, design: &equipment_designs::EquipmentDesign) -> aoww_data::equipment::Stats {
        aoww_sim_economy::equipment_bonuses::equipment_model_combat(w, &crate::sim::economy_host::CORE_ECONOMY_HOST, owner, design)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn anonymous_equipment_combat(
        w: &World,
        owner: CountryId,
        archetype: &str,
        enabled: &HashSet<&str>,
        mio: Option<&MioEquipmentBonus>,
    ) -> aoww_data::equipment::Stats {
        aoww_sim_economy::equipment_bonuses::anonymous_equipment_combat(
            w,
            &crate::sim::economy_host::CORE_ECONOMY_HOST,
            owner,
            archetype,
            enabled,
            mio,
        )
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn grant_equipment_rewards(w: &mut World, owner: CountryId, rewards: Vec<EquipmentReward>) -> Result<(), String> {
        aoww_sim_economy::equipment_bonuses::grant_equipment_rewards(w, &crate::sim::economy_host::CORE_ECONOMY_HOST, owner, rewards)
    }
}

pub(crate) mod equipment_combat {
    #[allow(unused_imports)]
    use crate::sim::Division;
    #[allow(unused_imports)]
    use crate::sim::TemplateCombat;
    #[allow(unused_imports)]
    use crate::sim::World;
    #[allow(unused_imports)]
    use std::collections::HashMap;
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn named_division_combat_rows(w: &World, rows: &[&Division]) -> HashMap<u32, TemplateCombat> {
        aoww_sim_economy::equipment_combat::named_division_combat_rows(w, &crate::sim::economy_host::CORE_ECONOMY_HOST, rows)
    }
    pub fn named_division_combat(w: &World) -> HashMap<u32, TemplateCombat> {
        aoww_sim_economy::equipment_combat::named_division_combat(w, &crate::sim::economy_host::CORE_ECONOMY_HOST)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn division_combat(w: &World, d: &Division) -> Option<TemplateCombat> {
        aoww_sim_economy::equipment_combat::division_combat(w, &crate::sim::economy_host::CORE_ECONOMY_HOST, d)
    }
}

pub mod equipment_conversion {
    #[allow(unused_imports)]
    use crate::sim::CountryId;
    #[allow(unused_imports)]
    use crate::sim::World;
    #[allow(unused_imports)]
    use crate::sim::res;
    #[allow(unused_imports)]
    pub use aoww_sim_economy::equipment_conversion::{
        EquipmentConversion, air_index, conversion_inputs, conversion_line_ready, conversion_source_pools, conversion_speed,
        equipment_conversion, remove_equipment_conversion, state_equipment_conversions,
    };
    #[allow(unused_imports)]
    use std::collections::BTreeMap;
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn equipment_conversion_preview(
        w: &World,
        owner: CountryId,
        line: u32,
        source: Option<u32>,
    ) -> Result<Option<(i64, [f64; res::N])>, crate::sim::CommandError> {
        aoww_sim_economy::equipment_conversion::equipment_conversion_preview(
            w,
            &crate::sim::economy_host::CORE_ECONOMY_HOST,
            owner,
            line,
            source,
        )
        .map_err(crate::sim::CommandError::from)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn set_equipment_conversion(
        w: &mut World,
        owner: CountryId,
        line: u32,
        source: Option<u32>,
    ) -> Result<(), crate::sim::CommandError> {
        aoww_sim_economy::equipment_conversion::set_equipment_conversion(
            w,
            &crate::sim::economy_host::CORE_ECONOMY_HOST,
            owner,
            line,
            source,
        )
        .map_err(crate::sim::CommandError::from)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn settle_equipment_conversions(w: &mut World, made: &[(u16, u32, i64)]) -> Result<BTreeMap<(u16, u32, u32, u16), i64>, String> {
        aoww_sim_economy::equipment_conversion::settle_equipment_conversions(w, &crate::sim::economy_host::CORE_ECONOMY_HOST, made)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn equipment_conversions_valid(w: &World) -> bool {
        aoww_sim_economy::equipment_conversion::equipment_conversions_valid(w, &crate::sim::economy_host::CORE_ECONOMY_HOST)
    }
}

pub mod equipment_designs {
    #[allow(unused_imports)]
    use crate::sim::CountryId;
    #[allow(unused_imports)]
    use crate::sim::EquipmentType;
    #[allow(unused_imports)]
    use crate::sim::ProductionLine;
    #[allow(unused_imports)]
    use crate::sim::World;
    #[allow(unused_imports)]
    use crate::sim::equipment_designs;
    #[allow(unused_imports)]
    use crate::sim::res;
    #[allow(unused_imports)]
    use aoww_data::equipment::DesignPlan;
    #[allow(unused_imports)]
    pub use aoww_sim_economy::equipment_designs::{EquipmentDesign, design_creation_state_valid, design_type_unlocked, equipment_design};
    #[allow(unused_imports)]
    use std::collections::BTreeMap;
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn design_technology_ready(w: &World, owner: CountryId, design: &EquipmentDesign) -> bool {
        aoww_sim_economy::equipment_designs::design_technology_ready(w, &crate::sim::economy_host::CORE_ECONOMY_HOST, owner, design)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn production_line_technology_ready(w: &World, owner: CountryId, line: &ProductionLine) -> bool {
        aoww_sim_economy::equipment_designs::production_line_technology_ready(w, &crate::sim::economy_host::CORE_ECONOMY_HOST, owner, line)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn selected_anonymous_production_model(
        w: &World,
        owner: CountryId,
        kind: EquipmentType,
    ) -> Result<DesignPlan, crate::sim::CommandError> {
        aoww_sim_economy::equipment_designs::selected_anonymous_production_model(
            w,
            &crate::sim::economy_host::CORE_ECONOMY_HOST,
            owner,
            kind,
        )
        .map_err(crate::sim::CommandError::from)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn preview_player_design_with_upgrades(
        w: &World,
        owner: CountryId,
        equipment: &str,
        name: &str,
        parent_id: Option<u32>,
        changes: &BTreeMap<String, String>,
        upgrades: &BTreeMap<String, u32>,
    ) -> Result<(DesignPlan, i32, u32), crate::sim::CommandError> {
        aoww_sim_economy::equipment_designs::preview_player_design_with_upgrades(
            w,
            &crate::sim::economy_host::CORE_ECONOMY_HOST,
            owner,
            equipment,
            name,
            parent_id,
            changes,
            upgrades,
        )
        .map_err(crate::sim::CommandError::from)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn preview_player_design_with_upgrades_and_mio(
        w: &World,
        owner: CountryId,
        equipment: &str,
        name: &str,
        parent_id: Option<u32>,
        changes: &BTreeMap<String, String>,
        upgrades: &BTreeMap<String, u32>,
        mio: Option<u32>,
    ) -> Result<(DesignPlan, i32, u32), crate::sim::CommandError> {
        aoww_sim_economy::equipment_designs::preview_player_design_with_upgrades_and_mio(
            w,
            &crate::sim::economy_host::CORE_ECONOMY_HOST,
            owner,
            equipment,
            name,
            parent_id,
            changes,
            upgrades,
            mio,
        )
        .map_err(crate::sim::CommandError::from)
    }
    #[cfg(any(test, feature = "test-support"))]
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn create_player_design(
        w: &mut World,
        owner: CountryId,
        equipment: &str,
        name: &str,
        parent_id: Option<u32>,
        changes: &BTreeMap<String, String>,
    ) -> Result<(u32, i32), crate::sim::CommandError> {
        aoww_sim_economy::equipment_designs::create_player_design(
            w,
            &crate::sim::economy_host::CORE_ECONOMY_HOST,
            owner,
            equipment,
            name,
            parent_id,
            changes,
        )
        .map_err(crate::sim::CommandError::from)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn create_player_design_with_upgrades(
        w: &mut World,
        owner: CountryId,
        equipment: &str,
        name: &str,
        parent_id: Option<u32>,
        changes: &BTreeMap<String, String>,
        upgrades: &BTreeMap<String, u32>,
    ) -> Result<(u32, i32), crate::sim::CommandError> {
        aoww_sim_economy::equipment_designs::create_player_design_with_upgrades(
            w,
            &crate::sim::economy_host::CORE_ECONOMY_HOST,
            owner,
            equipment,
            name,
            parent_id,
            changes,
            upgrades,
        )
        .map_err(crate::sim::CommandError::from)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn create_player_design_with_upgrades_and_mio(
        w: &mut World,
        owner: CountryId,
        equipment: &str,
        name: &str,
        parent_id: Option<u32>,
        changes: &BTreeMap<String, String>,
        upgrades: &BTreeMap<String, u32>,
        mio: Option<u32>,
    ) -> Result<(u32, i32), crate::sim::CommandError> {
        aoww_sim_economy::equipment_designs::create_player_design_with_upgrades_and_mio(
            w,
            &crate::sim::economy_host::CORE_ECONOMY_HOST,
            owner,
            equipment,
            name,
            parent_id,
            changes,
            upgrades,
            mio,
        )
        .map_err(crate::sim::CommandError::from)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn design_production_kind(w: &World, owner: CountryId, id: u32) -> Result<EquipmentType, crate::sim::CommandError> {
        aoww_sim_economy::equipment_designs::design_production_kind(w, &crate::sim::economy_host::CORE_ECONOMY_HOST, owner, id)
            .map_err(crate::sim::CommandError::from)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn check_set_production_design(w: &World, owner: CountryId, line_id: u32, design_id: u32) -> Result<(), crate::sim::CommandError> {
        aoww_sim_economy::equipment_designs::check_set_production_design(
            w,
            &crate::sim::economy_host::CORE_ECONOMY_HOST,
            owner,
            line_id,
            design_id,
        )
        .map_err(crate::sim::CommandError::from)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn check_add_design_production(w: &World, owner: CountryId, id: u32, progress: f64) -> Result<(), crate::sim::CommandError> {
        aoww_sim_economy::equipment_designs::check_add_design_production(
            w,
            &crate::sim::economy_host::CORE_ECONOMY_HOST,
            owner,
            id,
            progress,
        )
        .map_err(crate::sim::CommandError::from)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn add_design_production(
        w: &mut World,
        owner: CountryId,
        id: u32,
        factories: u32,
        progress: f64,
        amount: Option<u32>,
        manual: bool,
    ) -> Result<u32, crate::sim::CommandError> {
        aoww_sim_economy::equipment_designs::add_design_production(
            w,
            &crate::sim::economy_host::CORE_ECONOMY_HOST,
            owner,
            id,
            factories,
            progress,
            amount,
            manual,
        )
        .map_err(crate::sim::CommandError::from)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn line_profile(w: &World, c: usize, line: &ProductionLine) -> (i64, [i32; res::N]) {
        aoww_sim_economy::equipment_designs::line_profile(w, &crate::sim::economy_host::CORE_ECONOMY_HOST, c, line)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn design_missing_modules(w: &World, owner: CountryId, design: &EquipmentDesign) -> Vec<String> {
        aoww_sim_economy::equipment_designs::design_missing_modules(w, &crate::sim::economy_host::CORE_ECONOMY_HOST, owner, design)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn design_missing_upgrades(w: &World, owner: CountryId, design: &EquipmentDesign) -> Vec<String> {
        aoww_sim_economy::equipment_designs::design_missing_upgrades(w, &crate::sim::economy_host::CORE_ECONOMY_HOST, owner, design)
    }
    #[cfg(any(test, feature = "test-support"))]
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn preview_player_design(
        w: &World,
        owner: CountryId,
        equipment: &str,
        name: &str,
        parent_id: Option<u32>,
        changes: &BTreeMap<String, String>,
    ) -> Result<(DesignPlan, i32, u32), crate::sim::CommandError> {
        aoww_sim_economy::equipment_designs::preview_player_design(
            w,
            &crate::sim::economy_host::CORE_ECONOMY_HOST,
            owner,
            equipment,
            name,
            parent_id,
            changes,
        )
        .map_err(crate::sim::CommandError::from)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn set_production_design(w: &mut World, owner: CountryId, line_id: u32, design_id: u32) -> Result<(), crate::sim::CommandError> {
        aoww_sim_economy::equipment_designs::set_production_design(
            w,
            &crate::sim::economy_host::CORE_ECONOMY_HOST,
            owner,
            line_id,
            design_id,
        )
        .map_err(crate::sim::CommandError::from)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn freeze_produced_train_model(
        w: &mut World,
        owner: CountryId,
        line: &ProductionLine,
    ) -> Result<Option<u32>, crate::sim::CommandError> {
        aoww_sim_economy::equipment_designs::freeze_produced_train_model(w, &crate::sim::economy_host::CORE_ECONOMY_HOST, owner, line)
            .map_err(crate::sim::CommandError::from)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn freeze_script_train_model(w: &mut World, owner: CountryId, native_model: &str) -> Result<Option<u32>, crate::sim::CommandError> {
        aoww_sim_economy::equipment_designs::freeze_script_train_model(w, &crate::sim::economy_host::CORE_ECONOMY_HOST, owner, native_model)
            .map_err(crate::sim::CommandError::from)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn country_equipment_design_xp(
        w: &World,
        owner: CountryId,
        licensed_fee: f64,
        branch: u8,
    ) -> Result<i32, crate::sim::CommandError> {
        aoww_sim_economy::equipment_designs::country_equipment_design_xp(w, owner, licensed_fee, branch)
            .map_err(crate::sim::CommandError::from)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn grant_equipment_design(
        w: &mut World,
        owner: CountryId,
        design: EquipmentDesign,
        modules: &BTreeMap<String, String>,
        upgrades: &BTreeMap<String, u32>,
        parent_version: u32,
    ) -> Result<u32, crate::sim::CommandError> {
        aoww_sim_economy::equipment_designs::grant_equipment_design(
            w,
            &crate::sim::economy_host::CORE_ECONOMY_HOST,
            owner,
            design,
            modules,
            upgrades,
            parent_version,
        )
        .map_err(crate::sim::CommandError::from)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn activate_equipment_designs(w: &mut World, owner: CountryId) {
        aoww_sim_economy::equipment_designs::activate_equipment_designs(w, &crate::sim::economy_host::CORE_ECONOMY_HOST, owner)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn line_resource_cost(w: &World, c: usize, line: &ProductionLine, manufacturer_factor: f32) -> [f64; res::N] {
        aoww_sim_economy::equipment_designs::line_resource_cost(
            w,
            &crate::sim::economy_host::CORE_ECONOMY_HOST,
            c,
            line,
            manufacturer_factor,
        )
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn equipment_designs_valid(w: &World) -> bool {
        aoww_sim_economy::equipment_designs::equipment_designs_valid(w, &crate::sim::economy_host::CORE_ECONOMY_HOST)
    }
}

pub mod equipment_families {
    #[allow(unused_imports)]
    #[cfg(any(test, feature = "test-support"))]
    pub use aoww_sim_economy::equipment_families::kit_from_first_nine;
    #[allow(unused_imports)]
    pub use aoww_sim_economy::equipment_families::{EquipmentFamily, family_needs, family_production_shares};
}

pub mod equipment_inventory {
    #[allow(unused_imports)]
    use crate::sim::CountryId;
    #[allow(unused_imports)]
    use crate::sim::World;
    #[allow(unused_imports)]
    use crate::sim::equipment_inventory;
    #[allow(unused_imports)]
    #[cfg(any(test, feature = "test-support"))]
    pub use aoww_sim_economy::equipment_inventory::named_inventory_valid;
    #[allow(unused_imports)]
    pub use aoww_sim_economy::equipment_inventory::{
        AssignedEquipment, BatchModel, EquipmentBatchKey, EquipmentLots, NamedInventory, assign_named_equipment,
        clear_equipment_lot_origins_country, clear_named_garrison_country, draw_equipment_named, draw_from, draw_tracked,
        equipment_design_any, equipment_design_index, equipment_lot_origins_valid, inherit_named_equipment_from, named_equipment_kinds,
        reconcile_named_divisions, split_named_equipment_to, split_named_lots, take_lots,
    };
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn change_named_stock(
        w: &mut World,
        owner: CountryId,
        creator: CountryId,
        equipment: &str,
        name: &str,
        amount: i64,
    ) -> Result<(), String> {
        aoww_sim_economy::equipment_inventory::change_named_stock(
            w,
            &crate::sim::economy_host::CORE_ECONOMY_HOST,
            owner,
            creator,
            equipment,
            name,
            amount,
        )
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn full_world_batch_properties_valid(w: &World) -> bool {
        aoww_sim_economy::equipment_inventory::full_world_batch_properties_valid(w, &crate::sim::economy_host::CORE_ECONOMY_HOST)
    }
}

pub mod equipment_movement {
    #[allow(unused_imports)]
    use crate::sim::Division;
    #[allow(unused_imports)]
    use crate::sim::World;
    #[allow(unused_imports)]
    #[cfg(any(test, feature = "test-support"))]
    pub use aoww_sim_economy::equipment_movement::minimum_issued_model_speed;
    #[allow(unused_imports)]
    pub use aoww_sim_economy::equipment_movement::{DivisionMovementInputs, IssuedMovementInput, SubUnitMovementInput};
    #[cfg(any(test, feature = "test-support"))]
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn division_movement_inputs(w: &World, id: u32) -> Option<DivisionMovementInputs> {
        aoww_sim_economy::equipment_movement::division_movement_inputs(w, &crate::sim::economy_host::CORE_ECONOMY_HOST, id)
    }
}

pub mod equipment_readiness {
    #[allow(unused_imports)]
    use crate::sim::World;
    #[allow(unused_imports)]
    #[cfg(any(test, feature = "test-support"))]
    pub use aoww_sim_economy::equipment_readiness::lose_division_equipment;
    #[allow(unused_imports)]
    pub use aoww_sim_economy::equipment_readiness::{
        EquipmentDeficit, division_equipment_held, division_equipment_missing, division_equipment_missing_of, division_equipment_required,
        equipment_deficits_valid, equipment_live_divisions, lose_division_equipment_reconciled, reconcile_equipment_deficits,
        settle_volunteer_return_equipment, state_equipment_deficits,
    };
    #[allow(unused_imports)]
    use std::collections::HashMap;
    #[cfg(any(test, feature = "test-support"))]
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn reinforce_equipment_deficits(w: &mut World) {
        aoww_sim_economy::equipment_readiness::reinforce_equipment_deficits(w, &crate::sim::economy_host::CORE_ECONOMY_HOST)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn reinforce_equipment_deficits_with(w: &mut World, delivery: &HashMap<u32, u16>) {
        aoww_sim_economy::equipment_readiness::reinforce_equipment_deficits_with(w, &crate::sim::economy_host::CORE_ECONOMY_HOST, delivery)
    }
}

pub mod equipment_refit {
    #[allow(unused_imports)]
    use crate::sim::CountryId;
    #[allow(unused_imports)]
    use crate::sim::DivisionTemplate;
    #[allow(unused_imports)]
    use crate::sim::Training;
    #[allow(unused_imports)]
    use crate::sim::World;
    #[allow(unused_imports)]
    use aoww_logistics::lots::EquipmentLots;
    #[allow(unused_imports)]
    pub use aoww_sim_economy::equipment_refit::{
        EquipmentPolicy, available, clear_incompatible_equipment_policies, dilute_reinforcement_experience,
        division_refit_experience_retention, division_refit_personnel, draw_eligible, draw_in_order, draw_model, draw_preferred,
        eligible_models, model_fits, policy_allowed, preferred_equipment, refit_experience_retention, refit_requirements, refund,
        subtract_refit_lots, upgrade_training_equipment,
    };
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn set_equipment_priority(
        w: &mut World,
        owner: CountryId,
        template: u8,
        kind: usize,
        order: &[u32],
        blocked: &[u32],
        automatic: bool,
        strict: bool,
    ) -> Result<(), crate::sim::CommandError> {
        aoww_sim_economy::equipment_refit::set_equipment_priority(w, owner, template, kind, order, blocked, automatic, strict)
            .map_err(crate::sim::CommandError::from)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn set_equipment_policy_mode(
        w: &mut World,
        owner: CountryId,
        template: u8,
        kind: usize,
        design: u32,
        automatic: bool,
        strict: bool,
    ) -> Result<(), crate::sim::CommandError> {
        aoww_sim_economy::equipment_refit::set_equipment_policy_mode(w, owner, template, kind, design, automatic, strict)
            .map_err(crate::sim::CommandError::from)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn convert_divisions(w: &mut World, owner: CountryId, template: u8, ids: &[u32]) -> Result<(), crate::sim::CommandError> {
        aoww_sim_economy::equipment_refit::convert_divisions(w, &crate::sim::economy_host::CORE_ECONOMY_HOST, owner, template, ids)
            .map_err(crate::sim::CommandError::from)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn set_equipment_policy(
        w: &mut World,
        owner: CountryId,
        template: u8,
        kind: usize,
        design: u32,
        automatic: bool,
    ) -> Result<(), crate::sim::CommandError> {
        aoww_sim_economy::equipment_refit::set_equipment_policy(w, owner, template, kind, design, automatic)
            .map_err(crate::sim::CommandError::from)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn template_equipment_available(w: &World, owner: usize, template: u8, kind: usize, foreign_ok: bool) -> i64 {
        aoww_sim_economy::equipment_refit::template_equipment_available(w, owner, template, kind, foreign_ok)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn draw_template_equipment(
        w: &mut World,
        owner: usize,
        template: u8,
        kind: usize,
        want: i64,
        foreign_ok: bool,
    ) -> (i64, EquipmentLots) {
        aoww_sim_economy::equipment_refit::draw_template_equipment(
            w,
            &crate::sim::economy_host::CORE_ECONOMY_HOST,
            owner,
            template,
            kind,
            want,
            foreign_ok,
        )
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn replenish_training_armor(w: &mut World, owner: usize, entry: &mut Training) -> Result<(), String> {
        aoww_sim_economy::equipment_refit::replenish_training_armor(w, &crate::sim::economy_host::CORE_ECONOMY_HOST, owner, entry)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn retool(
        w: &mut World,
        owner: CountryId,
        changes: &[(u32, DivisionTemplate, DivisionTemplate)],
        training: Option<(u8, &DivisionTemplate, &DivisionTemplate)>,
    ) -> Result<(), crate::sim::CommandError> {
        aoww_sim_economy::equipment_refit::retool(w, &crate::sim::economy_host::CORE_ECONOMY_HOST, owner, changes, training)
            .map_err(crate::sim::CommandError::from)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn upgrade_equipment(w: &mut World) {
        aoww_sim_economy::equipment_refit::upgrade_equipment(w)
    }
}

pub(crate) mod equipment_types {
    #[allow(unused_imports)]
    pub use aoww_sim_economy::equipment_types::{BASIC_KINDS, EquipmentType, KINDS, TankClass, kit_from_basic, resource_cost};
}
