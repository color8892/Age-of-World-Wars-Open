//! Loads countries (tags, map colours) and 1936 state history from the game files.

#[path = "game_data/catalog.rs"]
mod catalog;
#[path = "game_data/history.rs"]
mod history;
use crate::pdx;
use catalog::parse_mounted;
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};
use std::path::Path;

pub use aoww_data::world_data::*;

pub struct GameData {
    pub peace_rules: aoww_data::peace_data::PeaceRules,
    pub countries: Vec<Country>,
    pub tag_index: HashMap<String, u16>,
    /// Cosmetic map colours; `color_ui` is separate and not used as a map colour.
    pub cosmetic_colors: HashMap<String, [u8; 3]>,
    pub cosmetic_ui_colors: HashMap<String, [u8; 3]>,
    pub states: Vec<StateDef>,
    /// Indexed like `countries`.
    pub history: Vec<CountryHistory>,
    /// Vanilla autonomy tiers ordered by their minimum freedom threshold.
    pub autonomy_states: Vec<AutonomyStateDef>,
    /// National focus trees.
    pub focus: crate::focus::FocusData,
    pub opinion_data: std::sync::Arc<HashMap<String, Option<i32>>>,
    pub opinion_duration: std::sync::Arc<HashMap<String, u32>>,
    pub opinion_extra: std::sync::Arc<HashMap<String, crate::opinions::OpinionExtra>>,
    pub tag_aliases: std::sync::Arc<HashMap<String, crate::tag_aliases::TagAlias>>,
    /// Script-defined country scoring catalogs; evaluating them does not change AI policy.
    pub country_scorers: std::sync::Arc<std::collections::BTreeMap<String, pdx::Script>>,
    pub army_hq_history: Option<pdx::Script>,
    pub volunteer_rules: std::sync::Arc<crate::diplomacy::VolunteerRules>,
    pub faction_rule_defs: std::sync::Arc<crate::faction_rules::FactionRulesData>,
    pub leader_expiry_data: std::sync::Arc<crate::leader_expiry_data::LeaderExpiryData>,
    pub unit_medals: std::sync::Arc<crate::unit_medals::UnitMedalData>,
    /// Character trait modifiers by trait name (`common/country_leader`), for country leaders.
    pub leader_traits: std::sync::Arc<HashMap<String, Vec<(String, f32)>>>,
    /// Raw targeted_modifier blocks on country-leader traits, retained for
    /// the current leader and appointed-advisor bilateral source families.
    pub leader_trait_targeted_modifiers: std::sync::Arc<HashMap<String, Vec<crate::ideas_data::TargetedModifierSource>>>,
    pub leader_acceptance: std::sync::Arc<HashMap<String, crate::modifiers::FixedModifiers>>,
    /// Ideology or sub-ideology name -> its group (`common/ideologies`).
    pub ideology_groups: std::sync::Arc<HashMap<String, String>>,
    /// A character's own country leader role (`common/characters`).
    pub character_roles: std::sync::Arc<HashMap<String, Vec<RosterLeader>>>,
    /// Agencies, upgrades and operations.
    pub intel_data: std::sync::Arc<crate::intelligence::IntelData>,
    pub wargoal_types: std::sync::Arc<Vec<WargoalType>>,
    /// Technologies.
    pub tech: crate::tech::TechData,
    /// The game's strategic regions (`map/strategicregions`), the zones the
    /// air and naval systems work in. Empty for the synthetic test worlds,
    /// which keep the engine's own grid (see `Static`'s zone tables).
    pub regions: crate::strategic_regions::RegionData,
    /// Events.
    pub events: crate::events::EventData,
    pub operative_events: crate::events::OperativeEventData,
    /// Game balance constants from common/defines/*.lua.
    pub defines: crate::defines::Defines,
    /// Terrain combat/movement modifiers from common/terrain/*.txt.
    pub terrain: crate::terrain::TerrainData,
    /// Sub-unit definitions from common/units/*.txt.
    pub unit_data: crate::units_data::UnitData,
    /// Idea definitions from common/ideas/*.txt.
    pub idea_data: crate::ideas_data::IdeaData,
    /// The people who can be appointed as advisors (common/characters).
    pub characters: crate::characters::CharacterData,
    pub occupation_laws: crate::occupation_laws::OccupationLaws,
    /// Shared so every `World` built from this data (each test world, each
    /// new game) avoids copying the decision scripts.
    pub decision_data: std::sync::Arc<crate::decisions::DecisionData>,
    /// Military industrial organizations and the MIO equipment groups.
    pub mio: std::sync::Arc<crate::mio::MioData>,
    pub game_rules: std::sync::Arc<crate::game_rules::GameRules>,
    /// Starting estimates by country tag (`common/start_tables`, or the embedded default).
    pub start_tables: std::sync::Arc<crate::start_tables::StartTables>,
    pub aces: std::sync::Arc<crate::aces::AceData>,
    /// Balances of power and the static modifiers attached to them.
    pub bop: std::sync::Arc<crate::bop::BopData>,
    /// Special projects, prototype rewards, facilities and scientist traits.
    pub special_projects: std::sync::Arc<crate::special_projects::SpecialProjectData>,
    /// Raid categories, type requirements, probability formulas and scripted outcomes.
    pub raids: std::sync::Arc<crate::raids::RaidData>,
    /// Targeted decisions (`targets`, `target_array`, `state_target`, `target_trigger`), which
    /// `decision_data` leaves out.
    pub targeted_decisions: std::sync::Arc<crate::targeted_decision_data::TargetedDecisionData>,
    /// Technology sharing groups (`common/technology_sharing`); empty when the folder is absent.
    pub tech_sharing: std::sync::Arc<aoww_data::technology_sharing_groups::TechSharingData>,
    /// The aircraft designer's catalog (`None` when the data cannot be read).
    pub aircraft_catalog: std::sync::Arc<Option<crate::aircraft_catalog::AircraftCatalog>>,
    /// Doctrine node definitions from common/doctrines/.
    pub doctrine_data: crate::doctrines::DoctrineData,
    pub naval_catalog: std::sync::Arc<crate::naval_ship_catalog::ShipCatalog>,
    pub naval_oobs: Vec<Option<crate::naval_ship_catalog::NavalOob>>,
    pub land_tactics: std::sync::Arc<crate::land_tactics_catalog::TacticCatalog>,
    /// Land equipment stats from common/units/equipment/.
    pub equipment: crate::equipment::EquipmentData,
    pub license_catalog: aoww_data::license_data::LicenseCatalog,
    pub border_war_traits: std::sync::Arc<crate::sim::BorderWarTraitCatalog>,
    /// Building type definitions from common/buildings/*.txt (not used by the simulation yet).
    pub buildings: crate::buildings::BuildingData,
    /// Market price and convoy need per resource, from common/resources.
    pub resource_data: aoww_types::res::ResourceData,
    /// Real starting OOB from history/units/*.txt.
    pub oob: crate::history_oob::OobData,
    /// Action hooks from common/on_actions/*.txt.
    pub on_actions: crate::on_actions::OnActionsData,
    /// DLCs installed in the local game directory.
    pub installed_dlcs: std::collections::HashSet<String>,
    /// Actual resolved simulation/material bytes and final enabled DLC qualification names.
    pub legacy_compatibility: bool,
    pub data_fingerprint: crate::data_mount::DataFingerprint,
}

impl ScenarioCatalog for GameData {
    fn tag(&self, tag: &str) -> Option<u16> {
        GameData::tag(self, tag)
    }
    fn countries(&self) -> &[Country] {
        &self.countries
    }
    fn states(&self) -> &[StateDef] {
        &self.states
    }
    fn history(&self) -> &[CountryHistory] {
        &self.history
    }
    fn installed_dlcs(&self) -> &HashSet<String> {
        &self.installed_dlcs
    }
    fn regions(&self) -> &crate::strategic_regions::RegionData {
        &self.regions
    }
    fn tech(&self) -> &crate::tech::TechData {
        &self.tech
    }
    fn defines(&self) -> &crate::defines::Defines {
        &self.defines
    }
}

impl GameData {
    pub fn tag(&self, tag: &str) -> Option<u16> {
        self.tag_index.get(tag).copied()
    }
}

fn load_countries(game_dir: &Path) -> (Vec<Country>, HashMap<String, u16>) {
    aoww_data::country_declaration::load_countries(
        game_dir,
        |tag, file, first| {
            diag!("country tag {tag}: ignoring duplicate in {}; keeping first declaration in {}", file.display(), first.display());
        },
        |entries, common| entries.par_iter().map(|entry| entry.load(common)).collect(),
    )
}

/// The stage at which loading game data failed. Inner loaders currently report
/// their detailed diagnostics as strings, preserved verbatim for display.
#[derive(Debug)]
pub enum LoadingError {
    Mount(String),
    InvalidMount(String),
    Parse(String),
}

impl std::fmt::Display for LoadingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Mount(message) | Self::InvalidMount(message) | Self::Parse(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for LoadingError {}

impl From<LoadingError> for String {
    fn from(error: LoadingError) -> Self {
        error.to_string()
    }
}

pub fn load(game_dir: &Path) -> Result<GameData, LoadingError> {
    let mounted = crate::data_mount::mount(game_dir).map_err(LoadingError::Mount)?;
    load_mounted(&mounted)
}

/// Parse an explicitly mounted snapshot without consulting process-global DLC selection.
pub fn load_mounted(mounted: &crate::data_mount::MountedData) -> Result<GameData, LoadingError> {
    mounted.fingerprint.validate().map_err(LoadingError::InvalidMount)?;
    if mounted.enabled != mounted.fingerprint.enabled_dlcs.iter().cloned().collect() {
        return Err(LoadingError::InvalidMount("mounted DLC names disagree with the data fingerprint".into()));
    }
    // Keep catch_unwind as a defensive fallback for any inner assertion in loaders not yet returning Result.
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| parse_mounted(mounted))) {
        Ok(parsed) => parsed.map_err(LoadingError::Parse),
        Err(payload) => Err(LoadingError::Parse(format!("game data is invalid: {}", panic_text(payload.as_ref())))),
    }
}

fn panic_text(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(text) = payload.downcast_ref::<&str>() {
        (*text).to_owned()
    } else if let Some(text) = payload.downcast_ref::<String>() {
        text.clone()
    } else {
        "loader panicked without a message".to_owned()
    }
}

#[cfg(feature = "test-support")]
#[path = "testkit/game_data_runtime.rs"]
pub mod test_runtime;
