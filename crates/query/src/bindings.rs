//! The application supplies these validators once at its composition boundary.
//! A query cannot start a simulation, dispatch a command or capture mutable world state.
use aoww_commands::CommandError;
use aoww_script::Script;
use aoww_types::CountryId;
use aoww_world::World;

/// The five domain hosts support projections on snapshots and disposable command drafts.
/// The remaining callbacks take shared references and cannot mutate the live world.
pub struct Bindings {
    pub economy: &'static dyn aoww_sim_economy::EconomyHost,
    pub land: &'static dyn aoww_sim_land::LandHost,
    pub intel: &'static (dyn aoww_sim_intel::IntelHost + Sync),
    pub naval_air: &'static dyn aoww_sim_naval_air::NavalAirHost,
    pub politics: &'static (dyn aoww_sim_politics::PoliticsHost + Sync),
    pub airport_fuel: crate::model::airport_fuel::Rules,
    pub army: crate::model::army::Rules,
    pub catalog_construction: crate::model::catalog_construction::Rules,
    pub industry: crate::model::economy_ui::Rules,
    pub naval_organization: crate::model::naval_organization::Rules,
    pub naval_policy: crate::model::naval_policy::Rules,
    pub production_licenses: crate::model::production_licenses::Rules,
    pub snapshot: crate::model::snapshot::SnapshotRules,
    pub build_allocation: fn(&World, u16, i64) -> Vec<i64>,
    pub construction_free_factories: fn(&World, u16, i64) -> i64,
    pub call_ally_check: fn(&World, CountryId, u16, u16) -> Result<(), &'static str>,
    pub diplo_status: fn(&World, CountryId, u16) -> u8,
    pub war_declaration_check: fn(&World, CountryId, u16) -> Result<(), &'static str>,
    pub war_justification_check: fn(&World, CountryId, u16) -> Result<(), &'static str>,
    pub master_build_allowed: fn(&World, u16, u32) -> bool,
    pub queue_state_repairs_check: fn(&World, u16, u16) -> Result<(), String>,
    pub queueable_levels: fn(&World, u16, u32, u32, aoww_country::ai::BuildingKind) -> i32,
    pub unqueued_repair_levels: fn(&World, u16) -> usize,
    pub can_request: fn(&World, u16, u16, aoww_diplomacy::requests::RequestKind) -> bool,
    pub can_bypass_focus: fn(&World, CountryId, u16) -> Result<(), String>,
    pub trigger: fn(&World, &Script, u16) -> Option<bool>,
    pub raid_chances: fn(&World, &aoww_world::state::raids::ActiveRaid) -> Option<[f64; 3]>,
    pub raid_trigger: fn(&World, &Script, aoww_sim_intel::raids::RaidContext) -> Option<bool>,
    pub sp_trigger: fn(&World, &Script, aoww_world::state::special_projects::SpCtx) -> Option<bool>,
    pub trigger_with_operation_countries: fn(&World, &Script, u16, u16) -> Option<bool>,
    pub sea_zone_in_range: fn(&World, &aoww_world::types::Fleet, u16) -> bool,
    pub can_create_agency: fn(&World, CountryId) -> Result<(), CommandError>,
    pub can_prepare_operation: fn(&World, CountryId, usize, u16, &[u8]) -> Result<(), CommandError>,
    pub can_recruit_candidate: fn(&World, CountryId, u64) -> Result<(), CommandError>,
    pub peace_validate_command: fn(&World, &aoww_commands::Command) -> Result<(), CommandError>,
    pub player_operation_validate: fn(&World, &aoww_commands::Command) -> Result<(), CommandError>,
    pub sea_refuel_check: fn(&World, &aoww_commands::Command) -> Result<(), CommandError>,
    pub state_recruitment_report:
        fn(&World, u16, usize) -> Result<Option<aoww_world::state::state_recruitment::StateRecruitmentReport>, String>,
    pub check_subject_autonomy_change: fn(&World, CountryId, CountryId, bool) -> Result<(String, i32), aoww_commands::AutonomyChangeError>,
    pub advisor_cost: fn(&World, CountryId, &aoww_data::characters::Advisor) -> i32,
    pub advisor_error: fn(&World, CountryId, u32, u32, u32) -> Option<&'static str>,
    pub advisor_slots: fn(&World, CountryId) -> Vec<(&'static str, Vec<u32>, Vec<(u32, u32)>)>,
    pub law_options: fn(&World, CountryId) -> Vec<(String, Vec<(String, i32, bool)>)>,
    pub preferred_tactic_cost: fn(&World, CountryId) -> i32,
    pub checksum: fn(&World) -> u64,
    pub decision_state: fn(&World, CountryId, u16) -> Option<(u8, u32)>,
}
