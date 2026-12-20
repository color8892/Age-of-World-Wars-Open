use crate::air_zone_mapping::AirZoneMapping;
use crate::border_war_traits::BorderWarTraitCatalog;
use crate::types::State;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

/// Data that never changes during a game, shared between world copies.
#[derive(Clone)]
pub struct Static {
    pub map: Arc<aoww_data::map::MapData>,
    pub legacy_compatibility: bool,
    pub data_fingerprint: aoww_data::fingerprint::DataFingerprint,
    pub n_countries: usize,
    pub country_color: Vec<[u8; 3]>,
    pub land: Vec<bool>,
    pub terrain_defense: Vec<i32>,
    /// Each province's index in `LAND_TERRAINS`, or u8::MAX.
    pub prov_terrain: Vec<u8>,
    pub terrain_building_limits: BTreeMap<String, BTreeMap<String, i32>>,
    /// Each province's combat width and extra width per attack direction.
    pub prov_width: Vec<(u16, u16)>,
    pub terrain_speed: Vec<i32>,
    /// Native terrain fractions on hostile land air support; derived from game data.
    pub terrain_enemy_air_superiority: Vec<f32>,
    pub infra: Vec<i32>,
    /// Per province: multiplier (per mille) on the supply flow's drop when
    /// supply steps into it: terrain makes it steeper, infrastructure less
    /// steep (see docs/economy-supply.md#supply).
    pub prov_supply_penalty: Vec<i32>,
    /// Victory points per province, for the local-supply formula.
    pub prov_vp: Vec<i32>,
    pub states: Vec<State>,
    /// Province -> state index, or `StateId::NONE` when it is not in a state.
    pub state_for_province: Vec<aoww_types::StateId>,
    /// Countries whose AI runs without the rules added on 2026-10-01 (attack assessment, production
    /// shortage rule, naval invasions): for head-to-head evaluation. Configuration, not saved or hashed.
    pub ai_legacy: Vec<u8>,
    /// 1936 owner of each province (for deciding who annexes a capitulated country).
    pub orig_owner: Vec<aoww_types::CountryId>,
    /// Victory points per province and each country's 1936 total.
    pub vp: Vec<i32>,
    pub start_vp: Vec<i32>,
    /// The largest economies at the start (they guarantee others).
    pub major: Vec<bool>,
    /// Railway graph in CSR form (neighbours along a railway line).
    pub rail_start: Vec<u32>,
    pub rail_adj: Vec<u32>,
    pub rail_level: Vec<u8>,
    /// Neighboring state indices, derived from land province borders.
    pub state_neighbors: Vec<Vec<aoww_types::StateId>>,
    /// Provinces with a supply hub.
    pub hub: Vec<bool>,
    /// National focus trees, and the tree each country uses.
    pub focus: Arc<aoww_data::focus::FocusData>,
    pub opinion_data: Arc<HashMap<String, Option<i32>>>,
    pub opinion_duration: Arc<HashMap<String, u32>>,
    pub opinion_extra: Arc<HashMap<String, aoww_data::opinions::OpinionExtra>>,
    pub tag_aliases: Arc<HashMap<String, aoww_data::tag_aliases::TagAlias>>,
    pub leader_traits: Arc<HashMap<String, Vec<(String, f32)>>>,
    /// Unexpanded ordered targeted_modifier blocks for country-leader traits.
    pub leader_trait_targeted_modifiers: Arc<HashMap<String, Vec<aoww_data::ideas_data::TargetedModifierSource>>>,
    pub leader_acceptance: Arc<HashMap<String, aoww_data::modifiers::FixedModifiers>>,
    pub ideology_groups: Arc<HashMap<String, String>>,
    pub character_roles: Arc<HashMap<String, Vec<aoww_types::RosterLeader>>>,
    pub land_tactics: Arc<aoww_tactics::land_tactics_catalog::TacticCatalog>,
    /// Agencies, upgrades and operations (`common/intelligence_*`,
    /// `common/operations`).
    pub intel_data: Arc<aoww_intel::data::IntelData>,
    pub focus_tree: Vec<Option<usize>>,
    /// Unresolved initial country weights; immutable input diagnostics, not saved progress.
    pub focus_selection_errors: Vec<Option<String>>,
    /// Technologies and research data.
    pub tech: Arc<aoww_data::tech::TechData>,
    /// Technologies that unlock armour divisions (indices into `tech.techs`).
    pub armor_techs: Vec<u16>,
    /// Country tags, by index.
    pub tags: Vec<String>,
    pub initial_elections: Vec<Option<aoww_data::world_data::CountryElections>>,
    pub wargoal_types: Arc<Vec<aoww_data::world_data::WargoalType>>,
    pub cosmetic_colors: HashMap<String, [u8; 3]>,
    pub cosmetic_ui_colors: HashMap<String, [u8; 3]>,
    pub country_ui_color: Vec<[u8; 3]>,
    /// The index of each tag (the first country with it), for script lookups.
    pub tag_lookup: HashMap<String, u16>,
    pub events: Arc<aoww_data::events::EventData>,
    /// Separate IDs preserve the historical country/news catalog and Header.events.
    pub operative_events: Arc<aoww_data::events::OperativeEventData>,
    pub country_scorers: Arc<BTreeMap<String, aoww_script::Script>>,
    pub volunteer_rules: Arc<aoww_diplomacy::requests::VolunteerRules>,
    pub faction_rule_defs: Arc<aoww_data::faction_rules::FactionRulesData>,
    pub leader_expiry_data: Arc<aoww_data::leader_expiry_data::LeaderExpiryData>,
    pub unit_medals: Arc<aoww_data::unit_medals::UnitMedalData>,
    pub state_dam_energy_modifiers: Vec<Option<f64>>,
    pub land_forts: Vec<u8>,
    pub coastal_forts: Vec<u8>,
    pub naval_bases: Vec<u8>,
    pub naval_base_provinces: Vec<u32>,
    pub prov_air_zone: AirZoneMapping,
    pub state_air_zone: Vec<u16>,
    pub num_air_zones: usize,
    /// The strategic region id of each air zone (empty when the zones are the fallback grid).
    pub region_ids: Vec<u16>,
    pub prov_sea_zone: crate::ZoneMapping,
    pub coastal_sea_zone: Vec<u16>,
    /// The air zone above each sea zone.
    pub sea_zone_air_zone: Vec<u16>,
    pub num_sea_zones: usize,
    /// Game balance constants (from common/defines/*.lua).
    pub defines: Arc<aoww_data::defines::Defines>,
    /// Peace and contribution rules loaded from the installed game's files.
    pub peace_rules: aoww_data::peace_data::PeaceRules,
    /// Sub-unit definitions (from common/units/*.txt).
    pub unit_data: Arc<aoww_data::units_data::UnitData>,
    /// Idea definitions (from common/ideas/*.txt).
    pub idea_data: Arc<aoww_data::ideas_data::IdeaData>,
    pub occupation_laws: Arc<aoww_data::occupation_laws::OccupationLaws>,
    pub decision_data: Arc<aoww_data::decisions::DecisionData>,
    pub mio: Arc<aoww_data::mio::MioData>,
    pub game_rules: Arc<aoww_data::game_rules::GameRules>,
    pub aces: Arc<aoww_data::aces::AceData>,
    pub bop: Arc<aoww_data::bop::BopData>,
    pub special_projects: Arc<aoww_data::special_projects::SpecialProjectData>,
    pub raids: Arc<aoww_data::raids::RaidData>,
    pub targeted_decisions: Arc<aoww_data::targeted_decision_data::TargetedDecisionData>,
    /// Technology sharing groups (`common/technology_sharing`).
    pub tech_sharing: Arc<aoww_data::technology_sharing_groups::TechSharingData>,
    /// Per country: the groups the start-date history joins (`add_to_tech_sharing_group`).
    pub history_tech_sharing: Vec<Vec<String>>,
    /// The aircraft designer's airframes and modules (`None` when the game has none).
    pub aircraft_catalog: Arc<Option<aoww_data::aircraft_catalog::AircraftCatalog>>,
    pub naval_catalog: Arc<aoww_navy::naval_ship_catalog::ShipCatalog>,
    /// Doctrine node definitions (from common/doctrines/).
    pub doctrine_data: Arc<aoww_data::doctrines::DoctrineData>,
    /// Land equipment stats (from common/units/equipment/).
    pub equipment: Arc<crate::equipment::EquipmentData>,
    pub license_catalog: aoww_data::license_data::LicenseCatalog,
    pub border_war_traits: Arc<BorderWarTraitCatalog>,
    pub buildings: Arc<aoww_data::buildings::BuildingData>,
    /// The people appointable as advisors (the officer corps panel).
    pub character_data: Arc<aoww_data::characters::CharacterData>,
    /// Every character name a country can have recruited (the character files'
    /// ids and the histories' starting recruits), lowercase: lets `condition`
    /// skip its scan of the recruited sets for keys that are no name.
    pub character_names: std::collections::HashSet<String>,
    /// Each country's start-date `create_operative_leader` candidates (`CountryHistory`), for a
    /// new game and for saves from before v110, which kept no candidates.
    pub history_operatives: Vec<Vec<aoww_data::world_data::HistoryOperative>>,
    /// Market price (`cic`) and convoy need (`convoys`) per resource.
    pub resource_data: aoww_data::resources::ResourceData,
    pub on_actions: Arc<aoww_data::on_actions::OnActionsData>,
    /// Installed DLCs in game directory.
    pub installed_dlcs: std::collections::HashSet<String>,
    /// Subject tiers read from `common/autonomous_states`.
    pub autonomy_states: Vec<aoww_data::world_data::AutonomyStateDef>,
}

impl Static {
    pub fn is_land(&self, p: usize) -> bool {
        self.land.get(p).copied().unwrap_or(false)
    }
}
