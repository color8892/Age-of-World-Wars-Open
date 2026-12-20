//! Read-only simulation views shared by queries, CLI and renderers.

pub mod airport_fuel;
pub mod app;
pub mod army;
pub mod army_abilities;
pub mod client;
pub mod designers;
pub mod economy_ui;
pub mod government;
pub mod logistics;
pub mod naval_designer;
pub mod naval_invasion;
pub mod navy;
pub mod operative_events;
pub mod operative_missions;
pub mod paradrop;
pub mod presentation;
pub mod production_licenses;
pub mod raids;
pub mod special_projects;
pub mod state_details;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MapMode {
    Political,
    Naval,
    Air,
    Supply,
    Terrain,
    Resistance,
    Compliance,
    Resources,
    Infrastructure,
    Factions,
    Radar,
}

impl MapMode {
    pub fn next(self) -> MapMode {
        match self {
            MapMode::Political => MapMode::Naval,
            MapMode::Naval => MapMode::Air,
            MapMode::Air => MapMode::Supply,
            MapMode::Supply => MapMode::Terrain,
            MapMode::Terrain => MapMode::Resistance,
            MapMode::Resistance => MapMode::Compliance,
            MapMode::Compliance => MapMode::Resources,
            MapMode::Resources => MapMode::Infrastructure,
            MapMode::Infrastructure => MapMode::Factions,
            MapMode::Factions => MapMode::Radar,
            MapMode::Radar => MapMode::Political,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            MapMode::Political => "political",
            MapMode::Naval => "naval",
            MapMode::Air => "air",
            MapMode::Supply => "supply",
            MapMode::Terrain => "terrain",
            MapMode::Resistance => "resistance",
            MapMode::Compliance => "compliance",
            MapMode::Resources => "resources",
            MapMode::Infrastructure => "infrastructure",
            MapMode::Factions => "factions",
            MapMode::Radar => "radar",
        }
    }
}

pub use aoww_types::TargetedRow;

/// What the renderer needs from the simulation, copied out once per day.
#[derive(Clone, Default)]
pub struct Snapshot {
    /// Runtime appearance palette; older/manual snapshots fall back to Static.
    pub country_colors: Vec<[u8; 3]>,
    pub country_ui_colors: Vec<[u8; 3]>,
    /// Per-country live-state used by diplomacy and intelligence panels.
    pub country_alive: Vec<bool>,
    /// The player's intelligence agency, if created.
    pub agencies: Vec<Option<aoww_world::types::Agency>>,
    pub controller: Vec<u16>,
    /// Per province: the rightful owner while it is under enemy occupation
    /// (its 1936 owner, still alive and at war with the controller), else NONE.
    pub occupied_from: Vec<u16>,
    /// Per province: supply it can give and what its divisions need
    /// (hundredths of supply points), and the share covered (per mille).
    pub supply: Vec<i32>,
    pub supply_demand: Vec<i32>,
    pub supply_ratio: Vec<u16>,
    /// Per province: railway connection, `sim::RAIL_NONE` / `RAIL_LAND` / `RAIL_NAVAL`.
    pub rail_connected: Vec<u8>,
    pub railway_start: Vec<u32>,
    pub railway_adj: Vec<u32>,
    /// Per directed railway edge, the current level (0 means unusable).
    pub railway_levels: Vec<u8>,
    /// Per directed railway edge, levels disabled by bombing or other damage.
    pub railway_damage: Vec<u8>,
    /// Days left before rail through each province is usable after capture.
    pub railway_conversion_cooldown: Vec<u16>,
    /// Fully motorized supply hubs and the country that paid their truck cost.
    pub hub_motorization: Vec<u8>,
    pub hub_motorization_owner: Vec<u16>,
    /// Occupation compliance in hundredths of a percent, indexed by state.
    pub state_compliance: Vec<u16>,
    /// Actual resistance, in hundredths of a percent, indexed by state.
    pub state_resistance: Vec<u16>,
    /// Per country: faction leader, if any.
    pub faction_leader: Vec<Option<u16>>,
    pub divisions: Vec<u32>,
    /// Average strength and organisation (0..=1000) of the divisions in each province.
    pub div_strength: Vec<u16>,
    pub div_org: Vec<u16>,
    /// Per country: (civilian, military) factories in the states it holds.
    pub factories: Vec<(i32, i32)>,
    /// Capital province per country.
    pub capital: Vec<u32>,
    /// Per country: wars it is in, equipment stockpile, divisions and their
    /// average strength (0..=1000).
    pub wars: Vec<u16>,
    pub equipment: Vec<i64>,
    /// Per country: the factory output multiplier (technology and ideas),
    /// for the production panel.
    pub output_mult: Vec<f32>,
    /// Per country: technologies researched, research slots, research under
    /// way per slot (technology, days done, days needed), and research
    /// speed bonus, for the research panel.
    pub researched: Vec<Vec<bool>>,
    pub research_slots: Vec<u8>,
    pub current_research: Vec<Vec<Option<(u16, u32, u32)>>>,
    pub research_speed: Vec<f32>,
    /// Transient live research data for the current player view
    pub research_player: Option<u16>,
    pub research_eligibility: Vec<aoww_types::outcomes::ResearchEligibility>,
    pub research_preview_days: Vec<Option<u32>>,
    pub research_bonus_desc: Vec<Option<String>>,
    pub special_projects: Option<special_projects::SpecialProjectPanel>,
    pub raids: Option<raids::RaidPanel>,
    /// Per country: ideas (national spirits and laws), party popularity
    /// (`game_data::PARTIES` order) and ruling ideology, for the politics
    /// panel; and the player's law options (see `World::law_options`).
    pub ideas: Vec<Vec<String>>,
    pub popularity: Vec<[f64; 4]>,
    pub country_population: Vec<i64>,
    pub ideology: Vec<aoww_country::politics::Ideology>,
    pub laws: Vec<(String, Vec<(String, i32, bool)>)>,
    /// The player's training queue: (template, days left, training days,
    /// share of the equipment drawn 0..=1, started, conveyor priority, deployment state).
    pub training: Vec<(u8, u16, u16, f32, bool, u8, u32)>,
    /// The player's construction queue: (state, military, share done 0..=1,
    /// factories on it today); and civilian factories free for construction.
    pub build_queue: Vec<(u32, aoww_country::ai::BuildingKind, f32, i64, bool, u32, u32)>,
    pub building_icon_frames: Vec<(aoww_country::ai::BuildingKind, u32)>,
    pub build_repairable: usize,
    pub build_free: i64,
    /// The player's equipment shortfall per stockpile slot, and dockyards.
    pub equipment_need: [i64; aoww_world::KINDS],
    /// Demand from field reinforcement and training, before stock is applied.
    pub equipment_need_field: [i64; aoww_world::KINDS],
    pub equipment_need_training: [i64; aoww_world::KINDS],
    /// Weekly line-rate estimates projected using live frozen model costs/readiness.
    pub land_production_weekly: Vec<[f64; aoww_world::KINDS]>,
    /// The player's decisions shown: (decision, `decision_state`, days left).
    pub decisions: Vec<(u16, u8, u32)>,
    pub decision_costs: std::collections::HashMap<u16, i32>,
    /// Active selectable missions: index, days left, and the shared completion check.
    pub selectable_missions: Vec<(u16, u32, Result<(), aoww_types::outcomes::MissionCompletionError>)>,
    /// The player's active targeted decisions and missions, for the decision panel.
    pub targeted_active: Vec<TargetedRow>,
    /// Confirmed visible targeted-decision choices, including their live launch verdicts.
    pub targeted_offers: Vec<aoww_types::outcomes::TargetedOffer>,
    /// The player's officer corps: per slot (army_chief, …), the characters
    /// holding it and those who could fill it, as indexes into
    /// `GameData::characters`.
    pub advisor_costs: std::collections::BTreeMap<(u32, u32), i32>,
    pub advisor_slots: Vec<(String, Vec<u32>, Vec<(u32, u32)>)>,
    /// The player's first pending event (event index, FROM country), and the
    /// option indices whose triggers currently allow a choice.
    pub player_event: Option<(u32, u16)>,
    pub player_event_choices: Vec<u16>,
    pub operative_event: Option<operative_events::OperativeEventView>,
    /// Dynamic texts for the player: name -> localisation key.
    pub defined_texts: std::collections::HashMap<String, String>,
    /// The player's trade, per resource (`sim::res`): produced, imported,
    /// exported, what the production lines would consume, and the shortfall
    /// ratio 0..=1.
    pub resources: [(i32, i32, i32, i32, f32); aoww_world::res::N],
    /// Current deposits by state, including scripted temporary changes.
    pub state_resource_totals: Vec<i32>,
    /// Units of each resource still on the market, per seller country: its
    /// export share minus what other countries already buy.
    pub trade_offers: Vec<[i32; aoww_world::res::N]>,
    /// The player's active import deals: (seller, resource, factories).
    pub trades: Vec<(u16, u8, i32)>,
    /// Units one trade deal of each resource buys (`cic`), and the convoys
    /// shipping one unit over sea needs (`convoys`).
    pub res_units: [i32; aoww_world::res::N],
    pub res_convoys: [f32; aoww_world::res::N],
    /// Whether the route from the player to each country runs over sea.
    pub trade_sea: Vec<bool>,
    /// Convoys the player has left for one more sea deal.
    pub trade_convoy_free: f32,
    /// Civilian factories, after consumer goods and the player's own import
    /// deals, and the total.
    pub civs: (i64, i64),
    pub dockyards: i32,
    /// The player's standing with each country (`sim::diplo` flags), and
    /// the days left of its justification.
    pub diplo: Vec<u8>,
    pub justify_ready: Option<(u16, u32)>,
    pub army: Vec<(u32, u32)>,
    /// Ongoing battles, and per province whether it is on a front line.
    pub battles: Vec<aoww_world::types::Battle>,
    pub front: Vec<bool>,
    /// Every division, for selecting and commanding them.
    pub units: Vec<Unit>,
    /// Per country: political power (hundredths), stability and war support
    /// (thousandths), the focus under way (index, days done), focuses completed.
    pub political_power: Vec<i32>,
    /// Army experience, hundredths of XP, one value per country.
    pub army_experience: Vec<i32>,
    pub command_power: Vec<i32>,
    pub stability: Vec<i32>,
    pub war_support: Vec<i32>,
    pub fighters: Vec<i32>,
    pub cas: Vec<i32>,
    pub ships: Vec<i32>,
    pub submarines: Vec<i32>,
    pub convoys: Vec<i32>,
    pub manpower: Vec<i64>,
    pub fuel: Vec<i64>,
    pub max_fuel: Vec<i64>,
    pub conscription_law: Vec<aoww_country::pools::ConscriptionLaw>,
    pub focus_current: Vec<Option<(u16, u32)>>,
    pub focus_done: Vec<Vec<bool>>,
    /// For countries whose player picks focuses: which can be started now.
    pub focus_allowed: Vec<Vec<bool>>,
    /// World tension, 0..=1000.
    pub tension: i32,
    pub weather: Vec<aoww_types::WeatherCondition>,
    pub land_forts: Vec<u8>,
    pub coastal_forts: Vec<u8>,
    pub stockpiles: Vec<[i64; aoww_world::KINDS]>,
    pub train_stockpiles: Vec<i64>,
    pub train_need: Vec<f32>,
    pub production_lines: Vec<Vec<aoww_world::types::ProductionLine>>,
    pub templates: Vec<Vec<aoww_world::state::division_template::DivisionTemplate>>,
    pub air_wings: Vec<aoww_world::types::AirWing>,
    pub state_air_base: Vec<u8>,
    pub zone_air_superiority: Vec<Option<(u16, u16)>>,
    pub fleets: Vec<aoww_world::types::Fleet>,
    pub zone_naval_supremacy: Vec<Option<(u16, u16)>>,
}

/// One division as the front end sees it.
#[derive(Debug, Clone, Copy)]
pub struct Unit {
    pub id: u32,
    pub owner: u16,
    pub loc: u32,
    pub kind: aoww_world::types::DivisionKind,
    pub directive: aoww_world::types::TacticalDirective,
    pub template_id: u8,
    /// Player move order target (`u32::MAX` if none) and whether the player commands it.
    pub order: u32,
    pub manual: bool,
    /// On a front line against this country (`NONE` if not).
    pub front: u16,
    /// 0..=1000
    pub strength: u16,
    pub org: u16,
}

pub mod lend_lease_ui;
