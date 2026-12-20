pub(crate) mod license_ideology {
    #[allow(unused_imports)]
    use crate::sim::CountryId;
    #[allow(unused_imports)]
    use crate::sim::World;
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn license_ideological_acceptance_points(w: &World, seller: CountryId, buyer: CountryId) -> Option<i32> {
        aoww_sim_economy::license_ideology::license_ideological_acceptance_points(
            w,
            &crate::sim::economy_host::CORE_ECONOMY_HOST,
            seller,
            buyer,
        )
    }
}

pub(crate) mod license_acceptance {
    #[allow(unused_imports)]
    use crate::sim::CountryId;
    #[allow(unused_imports)]
    use crate::sim::World;
    #[allow(unused_imports)]
    pub use aoww_sim_economy::license_acceptance::{
        LICENCE_ACCEPTANCE_IDEOLOGY_DIVISOR, LICENCE_ACCEPTANCE_OVERLORD_REQUEST, LicenceAcceptance, LicenceAcceptanceTerm,
        holds_model_only_by_licence, licence_acceptance_threshold, license_subject_acceptance_points, license_years_ahead,
    };
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn licence_acceptance(w: &World, seller: CountryId, buyer: CountryId, equipment: Option<&str>) -> LicenceAcceptance {
        aoww_sim_economy::license_acceptance::licence_acceptance(w, &crate::sim::economy_host::CORE_ECONOMY_HOST, seller, buyer, equipment)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn ai_accepts_licence(w: &World, seller: CountryId, buyer: CountryId, equipment: Option<&str>) -> bool {
        aoww_sim_economy::license_acceptance::ai_accepts_licence(w, &crate::sim::economy_host::CORE_ECONOMY_HOST, seller, buyer, equipment)
    }
    #[cfg(any(test, feature = "test-support"))]
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn ai_license_acceptance(w: &World, seller: CountryId, buyer: CountryId, equipment: Option<&str>) -> f64 {
        aoww_sim_economy::license_acceptance::ai_license_acceptance(
            w,
            &crate::sim::economy_host::CORE_ECONOMY_HOST,
            seller,
            buyer,
            equipment,
        )
    }
}

pub mod license_imports {
    #[allow(unused_imports)]
    use crate::sim::CountryId;
    #[allow(unused_imports)]
    use crate::sim::World;
    #[allow(unused_imports)]
    pub use aoww_sim_economy::license_imports::reset_production_licensing;
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn reply_named_production_license(
        w: &mut World,
        seller: CountryId,
        request: u64,
        accept: bool,
    ) -> Result<Option<(u64, u32)>, crate::sim::CommandError> {
        aoww_sim_economy::license_imports::reply_named_production_license(
            w,
            &crate::sim::economy_host::CORE_ECONOMY_HOST,
            seller,
            request,
            accept,
        )
        .map_err(crate::sim::CommandError::from)
    }
}

pub mod licenses {
    #[allow(unused_imports)]
    use crate::sim::CountryId;
    #[allow(unused_imports)]
    use crate::sim::KINDS;
    #[allow(unused_imports)]
    use crate::sim::World;
    pub use aoww_sim_economy::licenses::{
        LicenseAccess, LicenseCatalog, LicenseImportSnapshot, LicenseRequest, LicenseSource, LicensedDerivative, NamedProductionLicense,
        PreparedProductionLicense, ProductionLicense, ProductionLicensingState, enabled_equipment, is_licensing_any_to, is_licensing_to,
        license_cancellation_remaining, license_research_bonus, state_licenses,
    };
    #[allow(dead_code)]
    pub(crate) fn create_license(w: &mut World, licensor: u16, licensee: u16, equipment: &str, cost_factor: f64) -> bool {
        aoww_sim_economy::licenses::create_license(
            w,
            &crate::sim::economy_host::CORE_ECONOMY_HOST,
            licensor,
            licensee,
            equipment,
            cost_factor,
        )
    }
    #[allow(dead_code)]
    pub fn license_cost(w: &World, l: &ProductionLicense) -> i64 {
        aoww_sim_economy::licenses::license_cost(w, &crate::sim::economy_host::CORE_ECONOMY_HOST, l)
    }
    #[allow(dead_code)]
    pub(crate) fn try_cancel_license(
        w: &mut World,
        owner: CountryId,
        licensor: u16,
        licensee: u16,
        equipment: &str,
    ) -> Result<(), crate::sim::CommandError> {
        aoww_sim_economy::licenses::try_cancel_license(
            w,
            &crate::sim::economy_host::CORE_ECONOMY_HOST,
            owner,
            licensor,
            licensee,
            equipment,
        )
        .map_err(crate::sim::CommandError::from)
    }
    #[allow(dead_code)]
    pub(crate) fn license_civs_paid(w: &World, c: u16) -> i64 {
        aoww_sim_economy::licenses::license_civs_paid(w, &crate::sim::economy_host::CORE_ECONOMY_HOST, c)
    }
    #[allow(dead_code)]
    pub(crate) fn cancel_license(w: &mut World, licensor: u16, licensee: u16, equipment: &str) -> bool {
        aoww_sim_economy::licenses::cancel_license(w, &crate::sim::economy_host::CORE_ECONOMY_HOST, licensor, licensee, equipment)
    }
    #[allow(dead_code)]
    pub(in crate::sim) fn tick_licenses(w: &mut World) {
        aoww_sim_economy::licenses::tick_licenses(w, &crate::sim::economy_host::CORE_ECONOMY_HOST)
    }
    #[allow(dead_code)]
    pub(crate) fn license_train_line_speed(w: &World, c: usize) -> f64 {
        aoww_sim_economy::licenses::license_train_line_speed(w, &crate::sim::economy_host::CORE_ECONOMY_HOST, c)
    }
    #[allow(dead_code)]
    pub(crate) fn license_line_speed(w: &World, c: usize) -> [f64; KINDS] {
        aoww_sim_economy::licenses::license_line_speed(w, &crate::sim::economy_host::CORE_ECONOMY_HOST, c)
    }

    pub mod license_versions {
        #[allow(unused_imports)]
        pub use aoww_sim_economy::licenses::license_versions::{
            LicenseAccess, LicenseImportSnapshot, LicenseRequest, LicenseSource, LicensedDerivative, NamedProductionLicense,
            ONWARD_LICENSING, PreparedProductionLicense, ProductionLicensingState, has_license_access, has_licensed_design_origin,
            has_licensed_naval_origin, licensed_design_mio_valid, licensed_foreign_equipment_snapshot, licensed_land_upgrade_xp,
            licensed_land_upgrade_xp_raw, licensed_mio_is_buyer_bound, licensed_naval_mio_snapshot, licensed_upgrade_xp_factor,
            record_licensed_derivative_with_mio, tick_production_licensing,
        };
        #[allow(dead_code)]
        pub fn revoke_license_access(w: &mut World, seller: CountryId, buyer: CountryId) -> Result<(), crate::sim::CommandError> {
            aoww_sim_economy::licenses::license_versions::revoke_license_access(w, seller, buyer).map_err(crate::sim::CommandError::from)
        }
        #[allow(dead_code)]
        pub fn cancel_named_production_license(w: &mut World, owner: CountryId, id: u64) -> Result<(), crate::sim::CommandError> {
            aoww_sim_economy::licenses::license_versions::cancel_named_production_license(w, owner, id)
                .map_err(crate::sim::CommandError::from)
        }
        #[allow(dead_code)]
        pub(crate) fn prepare_named_license_reply(
            w: &mut World,
            seller: CountryId,
            request: u64,
            accept: bool,
        ) -> Result<Option<PreparedProductionLicense>, crate::sim::CommandError> {
            aoww_sim_economy::licenses::license_versions::prepare_named_license_reply(
                w,
                &crate::sim::economy_host::CORE_ECONOMY_HOST,
                seller,
                request,
                accept,
            )
            .map_err(crate::sim::CommandError::from)
        }
        #[allow(dead_code)]
        pub(crate) fn commit_named_license_import(
            w: &mut World,
            prepared: PreparedProductionLicense,
            local_id: u32,
        ) -> Result<u64, crate::sim::CommandError> {
            aoww_sim_economy::licenses::license_versions::commit_named_license_import(
                w,
                &crate::sim::economy_host::CORE_ECONOMY_HOST,
                prepared,
                local_id,
            )
            .map_err(crate::sim::CommandError::from)
        }
        #[allow(unused_imports)]
        use crate::sim::{Bin, CountryId, World};
        #[allow(dead_code)]
        pub fn can_request_production_license(w: &World, buyer: CountryId, seller: CountryId) -> Result<(), crate::sim::CommandError> {
            aoww_sim_economy::licenses::license_versions::can_request_production_license(w, buyer, seller)
                .map_err(crate::sim::CommandError::from)
        }
        #[allow(dead_code)]
        pub fn request_license_access(w: &mut World, buyer: CountryId, seller: CountryId) -> Result<u64, crate::sim::CommandError> {
            aoww_sim_economy::licenses::license_versions::request_license_access(w, buyer, seller).map_err(crate::sim::CommandError::from)
        }
        #[allow(dead_code)]
        pub fn reply_license_access(w: &mut World, seller: CountryId, request: u64, accept: bool) -> Result<(), crate::sim::CommandError> {
            aoww_sim_economy::licenses::license_versions::reply_license_access(w, seller, request, accept)
                .map_err(crate::sim::CommandError::from)
        }
        #[allow(dead_code)]
        pub fn freeze_license_source(
            w: &World,
            seller: CountryId,
            source: &LicenseSource,
        ) -> Result<LicenseImportSnapshot, crate::sim::CommandError> {
            aoww_sim_economy::licenses::license_versions::freeze_license_source(
                w,
                &crate::sim::economy_host::CORE_ECONOMY_HOST,
                seller,
                source,
            )
            .map_err(crate::sim::CommandError::from)
        }
        #[allow(dead_code)]
        pub fn request_named_production_license(
            w: &mut World,
            buyer: CountryId,
            seller: CountryId,
            source: LicenseSource,
            cost_factor: f64,
        ) -> Result<u64, crate::sim::CommandError> {
            aoww_sim_economy::licenses::license_versions::request_named_production_license(
                w,
                &crate::sim::economy_host::CORE_ECONOMY_HOST,
                buyer,
                seller,
                source,
                cost_factor,
            )
            .map_err(crate::sim::CommandError::from)
        }
        #[allow(dead_code)]
        pub fn named_license_cost(w: &World, l: &NamedProductionLicense) -> i64 {
            aoww_sim_economy::licenses::license_versions::named_license_cost(w, &crate::sim::economy_host::CORE_ECONOMY_HOST, l)
        }
        #[allow(dead_code)]
        pub(crate) fn resolve_license_equipment_selector(
            w: &World,
            seller: CountryId,
            equipment: &str,
            version: Option<u32>,
            name: Option<&str>,
        ) -> Result<LicenseSource, crate::sim::CommandError> {
            aoww_sim_economy::licenses::license_versions::resolve_license_equipment_selector(
                w,
                &crate::sim::economy_host::CORE_ECONOMY_HOST,
                seller,
                equipment,
                version,
                name,
            )
            .map_err(crate::sim::CommandError::from)
        }
        #[allow(dead_code)]
        pub(crate) fn resolve_script_license_equipment_selector(
            w: &World,
            seller: CountryId,
            equipment: &str,
            version: Option<u32>,
            name: Option<&str>,
            new_prioritised: bool,
        ) -> Result<LicenseSource, crate::sim::CommandError> {
            aoww_sim_economy::licenses::license_versions::resolve_script_license_equipment_selector(
                w,
                &crate::sim::economy_host::CORE_ECONOMY_HOST,
                seller,
                equipment,
                version,
                name,
                new_prioritised,
            )
            .map_err(crate::sim::CommandError::from)
        }
        #[allow(dead_code)]
        pub(crate) fn licensed_mio_change_xp(w: &World, owner: CountryId, parent: u32, naval: bool, mio: Option<u32>) -> i32 {
            aoww_sim_economy::licenses::license_versions::licensed_mio_change_xp(w, owner, parent, naval, mio)
        }
        #[allow(dead_code)]
        pub(crate) fn licensed_equipment_production_speed(w: &World, owner: CountryId, id: u32) -> f64 {
            aoww_sim_economy::licenses::license_versions::licensed_equipment_production_speed(
                w,
                &crate::sim::economy_host::CORE_ECONOMY_HOST,
                owner,
                id,
            )
        }
        #[allow(dead_code)]
        pub(crate) fn licensed_naval_production_speed(w: &World, owner: CountryId, id: u32) -> f64 {
            aoww_sim_economy::licenses::license_versions::licensed_naval_production_speed(
                w,
                &crate::sim::economy_host::CORE_ECONOMY_HOST,
                owner,
                id,
            )
        }
        #[allow(dead_code)]
        pub(crate) fn named_license_civs_received(w: &World, seller: CountryId) -> i64 {
            aoww_sim_economy::licenses::license_versions::named_license_civs_received(
                w,
                &crate::sim::economy_host::CORE_ECONOMY_HOST,
                seller,
            )
        }
        #[allow(dead_code)]
        pub(crate) fn named_license_civs_paid(w: &World, buyer: CountryId) -> i64 {
            aoww_sim_economy::licenses::license_versions::named_license_civs_paid(w, &crate::sim::economy_host::CORE_ECONOMY_HOST, buyer)
        }
        #[allow(dead_code)]
        pub(crate) fn request_script_named_production_license(
            w: &mut World,
            buyer: CountryId,
            seller: CountryId,
            source: LicenseSource,
            cost_factor: f64,
        ) -> Result<u64, crate::sim::CommandError> {
            aoww_sim_economy::licenses::license_versions::request_script_named_production_license(
                w,
                &crate::sim::economy_host::CORE_ECONOMY_HOST,
                buyer,
                seller,
                source,
                cost_factor,
            )
            .map_err(crate::sim::CommandError::from)
        }
        #[allow(dead_code)]
        pub(in crate::sim) fn state_production_licensing(w: &mut World, b: &mut Bin) {
            aoww_sim_economy::licenses::license_versions::state_production_licensing(w, b)
        }
        #[allow(dead_code)]
        pub(in crate::sim) fn production_licensing_valid(world: &World) -> bool {
            aoww_sim_economy::licenses::license_versions::production_licensing_valid(world)
        }
    }
}

pub mod mio {
    use crate::sim::economy_host::CORE_ECONOMY_HOST;
    #[allow(unused_imports)]
    use crate::sim::{CountryId, EquipmentType, KINDS, World};
    #[allow(unused_imports)]
    pub use aoww_sim_economy::mio::{
        MioEquipmentBonus, MioInstance, MioPolicyAdjustment, MioProduction, MioResearchWork, MioVariableReference, RESEARCH_WORK_SCALE,
        ResearchTeamChange, add_mio_funds, add_mio_size, adjust_mio_policy, advance_mio_research_work, clear_mio_research_team,
        clear_mio_research_work, earn_mio_funds, mio_country, mio_def, mio_design_change_xp, mio_design_equipment_bonus,
        mio_equipment_bonus, mio_line_index, mio_manufacturer_pp_cost, mio_model_equipment_bonus, mio_model_production, mio_of,
        mio_policy_terms, mio_production, mio_production_for_design, mio_reference_number, mio_reference_state_valid, mio_research_bonus,
        mio_research_pp_cost, mio_research_team, mio_size_up_cost, mio_task_capacity, mio_task_room, mio_tasks, mio_type_kind, state_mios,
        types_cover,
    };
    #[allow(dead_code)]
    pub fn mio_enabled(w: &World, m: u32) -> bool {
        aoww_sim_economy::mio::mio_enabled(w, &CORE_ECONOMY_HOST, m)
    }
    #[allow(dead_code)]
    pub fn mio_can_research(w: &World, country: CountryId, tech: u16, m: u32) -> bool {
        aoww_sim_economy::mio::mio_can_research(w, &CORE_ECONOMY_HOST, country, tech, m)
    }
    #[allow(dead_code)]
    pub fn preview_research_team_change(
        world: &World,
        country: CountryId,
        slot: u8,
        tech: u16,
        mio: Option<u32>,
    ) -> Option<ResearchTeamChange> {
        aoww_sim_economy::mio::preview_research_team_change(world, &CORE_ECONOMY_HOST, country, slot, tech, mio)
    }
    #[allow(dead_code)]
    pub fn research_team_start_check(w: &World, country: CountryId, slot: u8, tech: u16, mio: u32) -> Result<(), String> {
        aoww_sim_economy::mio::research_team_start_check(w, &CORE_ECONOMY_HOST, country, slot, tech, mio)
    }
    #[allow(dead_code)]
    pub fn can_assign_mio(w: &World, country: CountryId, line: u32, m: Option<u32>) -> Result<(), String> {
        aoww_sim_economy::mio::can_assign_mio(w, &CORE_ECONOMY_HOST, country, line, m)
    }
    #[allow(dead_code)]
    pub fn mio_can_design_equipment(w: &World, country: CountryId, equipment: &str, kind: EquipmentType, m: u32) -> bool {
        aoww_sim_economy::mio::mio_can_design_equipment(w, &CORE_ECONOMY_HOST, country, equipment, kind, m)
    }
    #[allow(dead_code)]
    pub fn mio_can_design_model(w: &World, owner: CountryId, equipment: &str, categories: &[String], m: u32) -> bool {
        aoww_sim_economy::mio::mio_can_design_model(w, &CORE_ECONOMY_HOST, owner, equipment, categories, m)
    }
    #[allow(dead_code)]
    pub(crate) fn attach_mio_policy(w: &mut World, owner: CountryId, m: u32, policy: Option<u16>) -> bool {
        aoww_sim_economy::mio::attach_mio_policy(w, &CORE_ECONOMY_HOST, owner, m, policy)
    }
    #[cfg(any(test, feature = "test-support"))]
    #[allow(dead_code)]
    pub(crate) fn initialize_fixture_mio_policies(w: &mut World) {
        aoww_sim_economy::mio::initialize_fixture_mio_policies(w, &CORE_ECONOMY_HOST)
    }
    #[allow(dead_code)]
    pub(crate) fn init_mios(w: &mut World) {
        aoww_sim_economy::mio::init_mios(w, &CORE_ECONOMY_HOST)
    }
    #[allow(dead_code)]
    pub(crate) fn reset_mios_of(w: &mut World, country: CountryId) {
        aoww_sim_economy::mio::reset_mios_of(w, &CORE_ECONOMY_HOST, country)
    }
    #[allow(dead_code)]
    pub(in crate::sim) fn change_research_mio(world: &mut World, country: CountryId, slot: u8, tech: u16, mio: Option<u32>) -> bool {
        aoww_sim_economy::mio::change_research_mio(world, &CORE_ECONOMY_HOST, country, slot, tech, mio)
    }
    #[allow(dead_code)]
    pub(in crate::sim) fn cancel_research_with_mio(w: &mut World, country: CountryId, slot: u8) {
        aoww_sim_economy::mio::cancel_research_with_mio(w, &CORE_ECONOMY_HOST, country, slot)
    }
    #[allow(dead_code)]
    pub(in crate::sim) fn start_research_with_mio(w: &mut World, country: CountryId, slot: u8, tech: u16, mio: Option<u32>) -> bool {
        aoww_sim_economy::mio::start_research_with_mio(w, &CORE_ECONOMY_HOST, country, slot, tech, mio)
    }
    #[allow(dead_code)]
    pub(in crate::sim) fn complete_mio_research(w: &mut World, country: CountryId, slot: u8, tech: u16) {
        aoww_sim_economy::mio::complete_mio_research(w, &CORE_ECONOMY_HOST, country, slot, tech)
    }
    #[allow(dead_code)]
    pub(in crate::sim) fn mix_mio_shares(w: &mut World, made: &[(u32, usize, i64)], all_made: &[[i64; KINDS]]) {
        aoww_sim_economy::mio::mix_mio_shares(w, &CORE_ECONOMY_HOST, made, all_made)
    }
    #[allow(dead_code)]
    pub(crate) fn unlock_mio_trait(w: &mut World, m: u32, t: usize, complete: bool) -> bool {
        aoww_sim_economy::mio::unlock_mio_trait(w, &CORE_ECONOMY_HOST, m, t, complete)
    }
    #[allow(dead_code)]
    pub(crate) fn assign_mio(w: &mut World, country: CountryId, line: u32, m: Option<u32>) -> bool {
        aoww_sim_economy::mio::assign_mio(w, &CORE_ECONOMY_HOST, country, line, m)
    }
    #[allow(dead_code)]
    pub(in crate::sim) fn mio_manufacturer_callback(w: &mut World, owner: CountryId, org: u16, assigned: bool) {
        aoww_sim_economy::mio::mio_manufacturer_callback(w, &CORE_ECONOMY_HOST, owner, org, assigned)
    }
    #[allow(dead_code)]
    pub(in crate::sim) fn assigned_variant_mio(w: &mut World, country: CountryId, org: u16) {
        aoww_sim_economy::mio::assigned_variant_mio(w, &CORE_ECONOMY_HOST, country, org)
    }
    #[allow(dead_code)]
    pub(in crate::sim) fn tick_mios(w: &mut World) {
        aoww_sim_economy::mio::tick_mios(w, &CORE_ECONOMY_HOST)
    }
}
