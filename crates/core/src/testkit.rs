//! A small synthetic world for unit tests: a grid of land provinces split
//! between two countries, built in memory so the simulation can be tested
//! without installed game data.

/// Exercise the intelligence crate with the same callbacks as the game.
#[cfg(feature = "test-support")]
pub fn intel_host() -> &'static dyn aoww_sim_intel::IntelHost {
    crate::sim::intel_rules()
}

#[cfg(feature = "test-support")]
pub fn complete_selectable_mission(w: &mut World, owner: CountryId, mission: u16) -> Result<(), crate::sim::MissionCompletionError> {
    crate::sim::decision_lifecycle::complete_selectable_mission(w, owner, mission)
}

#[cfg(feature = "test-support")]
pub fn tick_missions(w: &mut World) {
    crate::sim::world_decisions::tick_missions(w);
}

/// Operations for synthetic country and treaty scenarios.
#[cfg(feature = "test-support")]
pub mod diplomacy {
    pub use crate::sim::diplomacy_test_support::*;
}

/// Fixture operations for the standalone equipment contracts.
#[cfg(feature = "test-support")]
pub mod equipment {
    pub use crate::sim::equipment_test_support::*;
    pub use crate::sim::market_ai::tick_market_ai;
    use crate::sim::{CountryId, World};

    pub fn num_equipment_in_armies_k(w: &World, country: u16, archetype: &str) -> f64 {
        crate::sim::world_recruitment::num_equipment_in_armies_k(w, country, archetype)
    }

    pub fn grant_design_template_bonus(
        w: &mut World,
        country: CountryId,
        name: String,
        equipment: Vec<String>,
        uses: u32,
        cost_factor: f64,
    ) -> Result<u64, String> {
        crate::sim::design_template_bonuses::grant_design_template_bonus(w, country, name, equipment, uses, cost_factor)
    }

    pub fn add_train_stock(w: &mut World, owner: CountryId, model: Option<u32>, amount: i64) -> Result<i64, String> {
        crate::sim::train_inventory::add_train_stock(w, owner, model, amount)
    }

    pub fn train_inventory_valid(w: &World) -> bool {
        crate::sim::train_inventory::train_inventory_valid(w)
    }
}

use crate::game_data::{Country, CountryHistory, GameData, StateDef};
use crate::map::{KM_PER_PIXEL, MapData, ProvKind, ProvinceDef};
use crate::script::territory::transfer_state;
use crate::sim::CountryId;
use crate::sim::air_navy::new_wing;
use crate::sim::air_wing_names::set_air_wing_name;
use crate::sim::aircraft_service::operations::change_named_aircraft_stock;
use crate::sim::airport_fuel::prepare_airport_fuel_buffers;
use crate::sim::mio::init_mios;
use crate::sim::save_state::normalize_for_save;
use crate::sim::world_commands::try_apply_administration_command;
use crate::sim::world_commands::try_apply_intelligence_command;
use crate::sim::world_commands::try_apply_statecraft_command;
use crate::sim::{WarMode, World};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub use crate::sim::army_abilities::fixture::army_ability_world;
pub use crate::sim::captured_army_leaders::fixture::{captured_army_leader_test_world, leaders_world};
pub use crate::sim::carrier_raid_test_fixture::carrier_raid_world;
pub use crate::sim::carrier_raid_test_fixture::mega_carrier_world;
pub use crate::sim::carrier_raid_test_fixture::submarine_carrier_world;

/// Synthetic modular-aircraft production/refit fixture shared by core and app
/// contract tests. Both catalog adapters read the same explicit source files.
pub fn aircraft_conversion_world() -> (World, u32, u32, u32) {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let root = std::env::temp_dir().join(format!(
        "aoww-air-conversion-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let equipment = root.join("common/units/equipment");
    std::fs::create_dir_all(equipment.join("modules")).unwrap();
    std::fs::write(
        equipment.join("plane_airframes.txt"),
        r#"equipments = {
        refit_frame = { is_archetype=yes type=fighter type_override=fixed_main_weapon_slot is_convertable=yes
            allowed_types={fighter cas} build_cost_ic=10 reliability=0.8 fuel_consumption=1 lend_lease_cost=1 resources={aluminium=2}
            module_slots={ fixed_main_weapon_slot={required=yes allowed_module_categories={fighter_weapon cas_weapon}}
                engine_type_slot={required=yes allowed_module_categories={plane_engine_type}} }
            default_modules={fixed_main_weapon_slot=empty engine_type_slot=refit_engine_1}
        }
        refit_plane_1 = { archetype=refit_frame module_slots=inherit weight=3 air_range=200
            air_defence=10 air_agility=20 maximum_speed=300 }
        refit_plane_2 = { archetype=refit_frame module_slots=inherit weight=3 air_range=200
            air_defence=12 air_agility=22 maximum_speed=320 }
    }"#,
    )
    .unwrap();
    std::fs::write(equipment.join("x_plane_airframes.txt"), "equipments={}").unwrap();
    std::fs::write(
        equipment.join("modules/00_plane_modules.txt"),
        r#"equipment_modules = {
        refit_engine_1={category=plane_engine_type add_stats={thrust=10 build_cost_ic=3} dismantle_cost_ic=0.5}
        refit_engine_2={category=plane_engine_type add_stats={thrust=20 build_cost_ic=5}}
        refit_gun={category=fighter_weapon add_equipment_type=fighter xp_cost=1 allow_mission_type={air_superiority interception}
            add_stats={weight=1 air_attack=4 build_cost_ic=2}}
        refit_bombs={category=cas_weapon add_equipment_type=cas xp_cost=1 allow_mission_type={cas attack_logistics}
            add_stats={weight=1 air_ground_attack=8 build_cost_ic=2}}
    }"#,
    )
    .unwrap();
    let mut data = grid_data(18, 6, &["GER", "POL"], 0, 0);
    data.equipment = crate::equipment::load(&equipment).unwrap();
    data.aircraft_catalog = Arc::new(Some(crate::aircraft_catalog::AircraftCatalog::load(&root).unwrap()));
    data.tech = crate::tech::TechData {
        techs: vec![crate::tech::Technology {
            id: "refit_tech".into(),
            enables: vec!["refit_plane_1".into(), "refit_plane_2".into()],
            ..Default::default()
        }],
        id_to_index: HashMap::from([("refit_tech".into(), 0)]),
    };
    for history in &mut data.history {
        history.technologies.push("refit_tech".into());
    }
    // Synthetic files only; each named leaf and empty directory is removed.
    for file in ["modules/00_plane_modules.txt", "plane_airframes.txt", "x_plane_airframes.txt"] {
        std::fs::remove_file(equipment.join(file)).unwrap();
    }
    for dir in [equipment.join("modules"), equipment.clone(), root.join("common/units"), root.join("common"), root.clone()] {
        std::fs::remove_dir(dir).unwrap();
    }
    let mut w = crate::sim::new_world(Arc::new(grid_map(18, 6, 0)), &data, WarMode::None, 1.0);
    w.alive.fill(true);
    w.session.human_country = Some(0);
    w.air.experience.fill(50_000);
    // World::new seeds anonymous aircraft and deployed wings even for the grid.
    // This fixture's complete physical population is the ten named planes below.
    w.air.wings.clear();
    crate::sim::air_wing_names::reconcile_air_wing_names(&mut w);
    w.air.air_service.aircraft_service = Default::default();
    w.pools.fighters.fill(0);
    w.pools.cas.fill(0);
    w.pools.bombers.fill(0);
    w.pools.scouts.fill(0);
    w.pools.transports.fill(0);
    w.focus.manual.fill(true);
    w.production.build_manual.fill(true);
    w.production.production_manual.fill(true);
    w.training_state.recruit_manual.fill(true);
    w.production.production_lines.iter_mut().for_each(Vec::clear);
    w.buildings.state_mil.fill(0);
    w.buildings.offsite_buildings.fill([0; 3]);
    let state = w.state_owner.iter().position(|&c| c == 0).unwrap();
    w.buildings.state_mil[state] = 10;
    w.resources.state_resources[state] = [100_000; crate::sim::res::N];
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).base_country_energy = 100_000.0;
    let old = BTreeMap::from([("fixed_main_weapon_slot".into(), "refit_gun".into()), ("engine_type_slot".into(), "refit_engine_1".into())]);
    let mut newer = old.clone();
    newer.insert("engine_type_slot".into(), "refit_engine_2".into());
    let mut cas = newer.clone();
    cas.insert("fixed_main_weapon_slot".into(), "refit_bombs".into());
    let (source, _) =
        crate::sim::aircraft_designs::create_aircraft_design(&mut w, CountryId(0), "refit_plane_1", "Refit source", &old).unwrap();
    let (target, _) =
        crate::sim::aircraft_designs::create_aircraft_design(&mut w, CountryId(0), "refit_plane_1", "Refit target", &newer).unwrap();
    let (cas, _) = crate::sim::aircraft_designs::create_aircraft_design(&mut w, CountryId(0), "refit_plane_1", "Refit CAS", &cas).unwrap();
    w.equipment.equipment_designs[0].iter_mut().find(|d| d.id == source).unwrap().obsolete = true;
    change_named_aircraft_stock(&mut w, CountryId(0), source, crate::sim::EquipmentType::Fighter, 10).unwrap();
    (w, source, target, cas)
}

/// Small shared MIO player fixture: explicit costs/cadences are synthetic, never native evidence.
pub fn mio_management_world() -> World {
    let (mut w, _) = world(WarMode::None);
    let text = r#"
        player_mio = { allowed = { original_tag = GER } equipment_type = { infantry_equipment }
            trait = { token = root equipment_bonus = { soft_attack = 0.2 } on_complete = { FROM = { set_country_flag = player_mio_root } } }
            trait = { token = child all_parents = { root } mutually_exclusive = { alternative } }
            trait = { token = alternative all_parents = { root } mutually_exclusive = { child } }
            trait = { token = hidden visible = { always = no } }
            trait = { token = gated available = { always = no } }
        }
        foreign_mio = { allowed = { original_tag = POL } equipment_type = { infantry_equipment } }
    "#;
    let mut data = crate::mio::from_texts(&[], &[text.into()]);
    data.load_policy_texts(&[r#"
        first = { cost = 10 cooldown = 3 allowed = { always = yes }
            equipment_bonus = { same_as_mio = { reliability = 0.1 } }
            on_add = { FROM = { set_country_flag = player_policy_added } }
            on_remove = { FROM = { set_country_flag = player_policy_removed } }
        }
        second = { cost = 15 cooldown = 4 allowed = { always = yes } }
        blocked = { allowed = { always = yes } available = { always = no } }
        hidden = { allowed = { always = yes } visible = { always = no } }
        forbidden = { allowed = { always = no } }
    "#
    .into()]);
    Arc::make_mut(&mut w.st).mio = Arc::new(data);
    init_mios(&mut w);
    let m = crate::sim::mio::mio_of(&w, aoww_types::CountryId(0), "player_mio").unwrap();
    w.production.mio.mios[m as usize].size = 2;
    w.production.mio.mios[m as usize].points = 3;
    w.politics.political_power[0] = 5_000;
    w.session.human_country = Some(0);
    w
}

mod profile;
mod save_roundtrip;
mod scripts;
pub use crate::assert_world_unchanged;
pub(crate) use profile::profile_day;
pub use profile::{TestProfile, per_thread_count, profile_active, profile_phase, profile_pool_install, profile_test};
pub use save_roundtrip::{TempSave, decode_world, encode_world, encode_world_with_header, reload, reload_into, save_file_bytes};
pub use scripts::{script, strict_script};

/// The installed game data, for tests that need the real game files.
/// Data-dependent tests are explicitly ignored unless real-data-tests is enabled.
/// Enabling that feature or AOWW_REQUIRE_DATA makes a missing install a hard
/// failure. Legacy optional callers may still request None without either gate.
pub fn game_dir() -> Option<PathBuf> {
    if !original_loader_enabled() {
        assert!(std::env::var_os("AOWW_REQUIRE_DATA").is_none(), "AOWW_REQUIRE_DATA requires original-data or real-data-tests");
        return None;
    }
    let dir = crate::default_game_dir();
    if dir.join("map/definition.csv").is_file() {
        return Some(dir);
    }
    eprintln!("skipped: no game data at {} (set AOWW_DATA_DIR)", dir.display());
    if cfg!(feature = "real-data-tests") || std::env::var_os("AOWW_REQUIRE_DATA").is_some() {
        panic!("real-data-tests or AOWW_REQUIRE_DATA requires an install, missing at {}", dir.display());
    }
    None
}

/// The real 1936 world, if the game is installed. The map and the game data
/// are parsed once and shared: dozens of tests each re-parsing them costs
/// minutes.
pub fn real_world(mode: WarMode) -> Option<(World, &'static GameData)> {
    let _profile = profile_phase("real_world");
    if SYNTHETIC_BACKDROP.with(|on| on.get()) && !has_game_data() {
        return Some(synthetic_world(mode));
    }
    static CACHE: std::sync::OnceLock<Option<(Arc<MapData>, GameData)>> = std::sync::OnceLock::new();
    let (map, data) = CACHE
        .get_or_init(|| {
            let dir = game_dir()?;
            Some(load_real_data(&dir))
        })
        .as_ref()?;
    // Keep the current constructor available for comparative measurements.
    if std::env::var("AOWW_TEST_WORLD_CACHE").as_deref() == Ok("off") {
        return Some((crate::sim::new_world(map.clone(), data, mode, 1.0), data));
    }
    // World contains per-world RefCell caches, so protect the immutable seed
    // with a Mutex rather than requiring World: Sync. The lock covers cloning
    // only; a returned world never shares mutable state with the seed.
    static STARTS: [std::sync::OnceLock<std::sync::Mutex<World>>; 3] = [const { std::sync::OnceLock::new() }; 3];
    let index = match mode {
        WarMode::None => 0,
        WarMode::Historical => 1,
        WarMode::Chaos => 2,
    };
    let start = STARTS[index].get_or_init(|| std::sync::Mutex::new(crate::sim::new_world(map.clone(), data, mode, 1.0)));
    let seed = start.lock().expect("initial-world clone lock poisoned");
    Some((independent_world_copy(&seed), data))
}

/// Every test owns its Static wrapper (Arc::get_mut remains valid), while
/// expensive read-only catalogs stay shared until a test uses Arc::make_mut.
fn independent_world_copy(seed: &World) -> World {
    let _profile = profile_phase("world_copy");
    let mut world = seed.clone();
    world.st = Arc::new((*seed.st).clone());
    world
}

pub(crate) fn record_initialization_phase(name: &'static str, started: std::time::Instant) -> std::time::Instant {
    profile::profile_initialization(name, started.elapsed());
    std::time::Instant::now()
}

pub fn load_real_data(dir: &Path) -> (Arc<MapData>, GameData) {
    let map = {
        let _profile = profile_phase("parse.map");
        Arc::new(crate::map::load(dir).expect("installed game map failed to load"))
    };
    let data = {
        let _profile = profile_phase("parse.data");
        crate::game_data::load(dir).expect("installed game data failed to load")
    };
    (map, data)
}

/// Map pixels per grid cell.
const CELL: usize = 10;
/// Provinces per state along each axis.
const STATE_SIZE: usize = 3;

/// A `cols` × `rows` grid of provinces, the last `sea_rows` rows sea and the
/// rest land (land next to the sea is coastal). Province ids are
/// `1 + y * cols + x` (id 0 is the "no province" placeholder, as in the
/// game's map). Each province touches its four orthogonal neighbours.
pub fn grid_map(cols: usize, rows: usize, sea_rows: usize) -> MapData {
    let land_rows = rows - sea_rows;
    let n = cols * rows + 1;
    let id = |x: usize, y: usize| (1 + y * cols + x) as u32;
    let mut defs = vec![ProvinceDef { rgb: [0; 3], kind: ProvKind::Unknown, coastal: false, terrain: "unknown".into(), continent: 0 }];
    let mut centroid = vec![(0.0, 0.0)];
    let mut adj_start = vec![0u32, 0];
    let mut adj = Vec::new();
    for y in 0..rows {
        for x in 0..cols {
            let sea = y >= land_rows;
            defs.push(ProvinceDef {
                rgb: [x as u8, y as u8, 1],
                kind: if sea { ProvKind::Sea } else { ProvKind::Land },
                coastal: !sea && y + 1 == land_rows && sea_rows > 0,
                terrain: if sea { "ocean" } else { "plains" }.into(),
                continent: if sea { 0 } else { 1 },
            });
            centroid.push(((x * CELL + CELL / 2) as f32, (y * CELL + CELL / 2) as f32));
            let mut nb = Vec::new();
            if y > 0 {
                nb.push(id(x, y - 1));
            }
            if x > 0 {
                nb.push(id(x - 1, y));
            }
            if x + 1 < cols {
                nb.push(id(x + 1, y));
            }
            if y + 1 < rows {
                nb.push(id(x, y + 1));
            }
            // Edge lookups binary-search the neighbour list.
            nb.sort_unstable();
            adj.extend(nb);
            adj_start.push(adj.len() as u32);
        }
    }
    let edge_m = (CELL as f64 * KM_PER_PIXEL * 1000.0) as u32;
    let (width, height) = (cols * CELL, rows * CELL);
    let mut pixels = vec![0u16; width * height];
    for (i, px) in pixels.iter_mut().enumerate() {
        let (x, y) = (i % width / CELL, i / width / CELL);
        *px = id(x, y) as u16;
    }
    MapData {
        sea_passages: Default::default(),
        width,
        height,
        pixels,
        adj_len_m: vec![edge_m; adj.len()],
        adj_start,
        adj,
        centroid: centroid.clone(),
        pixel_count: (0..n).map(|p| if p == 0 { 0 } else { (CELL * CELL) as u32 }).collect(),
        railways: Vec::new(),
        supply_nodes: Vec::new(),
        node_pos: centroid,
        air_bases: Default::default(),
        rocket_sites: Default::default(),
        building_spawn_points: Default::default(),
        rail_start: vec![0u32; n + 1],
        rail_adj: Vec::new(),
        rail_level: Vec::new(),
        river_edges: Default::default(),
        defs,
    }
}

/// Game data for `tags.len()` countries sharing the land rows of `grid_map(cols, _, _)` in
/// vertical bands of equal width, cut into 3×3-province states. Every state
/// has `mil` military and `civ` civilian factories and 1M manpower.
pub fn grid_data(cols: usize, rows: usize, tags: &[&str], mil: i32, civ: i32) -> GameData {
    let band = cols.div_ceil(tags.len());
    let mut states = Vec::new();
    for sy in (0..rows).step_by(STATE_SIZE) {
        for sx in (0..cols).step_by(STATE_SIZE) {
            let provinces: Vec<u32> = (sy..(sy + STATE_SIZE).min(rows))
                .flat_map(|y| (sx..(sx + STATE_SIZE).min(cols)).map(move |x| (1 + y * cols + x) as u32))
                .collect();
            states.push(StateDef {
                catalog_buildings: Vec::new(),
                id: states.len() as u32 + 1,
                owner: Some((sx / band).min(tags.len() - 1) as u16),
                cores: vec![(sx / band).min(tags.len() - 1) as u16],
                // Synthetic history has exactly one direct, undated core entry.
                undated_core_order: Some(vec![(sx / band).min(tags.len() - 1) as u16]),
                category: "city".to_owned(),
                impassable: false,
                demilitarized: false,
                // The state's first province is its capital (most victory points).
                victory_points: vec![(provinces[0], 5)],
                provinces,
                manpower: 1_000_000,
                civ_factories: civ,
                mil_factories: mil,
                dockyards: 0,
                extra_slots: 0,
                infrastructure: 3,
                resources: [0; crate::sim::res::N],
                coal: 0,
                synthetic_refinery: 0,
                land_forts: Vec::new(),
                coastal_forts: Vec::new(),
                naval_bases: Vec::new(),
                facilities: Vec::new(),
                reactors: Vec::new(),
                air_base: 5,
                anti_air: 0,
                radar: 0,
                rocket_site: 0,
                energy_infrastructure: 0,
                industrial_infrastructure: 0,
                dams: Vec::new(),
            });
        }
    }
    GameData {
        legacy_compatibility: false,
        data_fingerprint: Default::default(),
        country_scorers: Default::default(),
        army_hq_history: None,
        volunteer_rules: std::sync::Arc::new(Default::default()),
        faction_rule_defs: std::sync::Arc::new(Default::default()),
        leader_expiry_data: std::sync::Arc::new(Default::default()),
        unit_medals: std::sync::Arc::new(Default::default()),
        peace_rules: Default::default(),
        // No region data: the synthetic world keeps the engine's own zone grid
        // (see the zone tables in `Static`).
        regions: Default::default(),
        intel_data: Default::default(),
        wargoal_types: Default::default(),
        countries: tags
            .iter()
            .enumerate()
            .map(|(i, t)| Country { tag: t.to_string(), color: [(i as u8).wrapping_mul(40), 90, 160], ui_color: None })
            .collect(),
        tag_index: tags.iter().enumerate().map(|(i, t)| (t.to_string(), i as u16)).collect::<HashMap<_, _>>(),
        cosmetic_colors: Default::default(),
        cosmetic_ui_colors: Default::default(),
        states,
        history: vec![CountryHistory { research_slots: 2, ..Default::default() }; tags.len()],
        autonomy_states: [
            ("autonomy_free", 1.0),
            ("autonomy_integrated_puppet", 0.2),
            ("autonomy_puppet", 0.4),
            ("autonomy_reichsprotectorate", 0.5),
            ("autonomy_colony", 0.6),
            ("autonomy_dominion", 0.8),
            ("autonomy_satellite", 0.8),
        ]
        .into_iter()
        .map(|(id, min_freedom_level)| crate::game_data::AutonomyStateDef {
            id: id.to_owned(),
            min_freedom_level,
            is_puppet: id != "autonomy_free",
            is_default: id == "autonomy_puppet",
            ..Default::default()
        })
        .collect(),
        focus: Default::default(),
        opinion_data: Default::default(),
        opinion_duration: Default::default(),
        opinion_extra: Default::default(),
        tag_aliases: Default::default(),
        leader_traits: Default::default(),
        leader_trait_targeted_modifiers: Default::default(),
        leader_acceptance: Default::default(),
        ideology_groups: Default::default(),
        character_roles: Default::default(),
        tech: Default::default(),
        events: Default::default(),
        operative_events: Default::default(),
        // Explicit synthetic rule inputs; production loaders never invent missing defines.
        defines: crate::defines::Defines {
            base_mobilization_speed: Some(0.01),
            truck_natural_attrition: Some(0.003),
            truck_natural_attrition_factor: Some(0.65),
            ..Default::default()
        },
        terrain: Default::default(),
        unit_data: Default::default(),
        idea_data: Default::default(),
        characters: Default::default(),
        occupation_laws: Default::default(),
        decision_data: {
            // The grid models ordinary vanilla resistance eligibility explicitly;
            // an empty trigger database now correctly disables resistance.
            let mut data = crate::decisions::DecisionData::default();
            let (block, _) = crate::pdx::parse("impassable = no check_variable = { core_countries^num > 0 } NOT = { is_core_of = FROM }");
            data.register_scripted_trigger("should_initiate_resistance", crate::pdx::Script::from_block(&block, &Default::default()));
            Arc::new(data)
        },
        mio: Default::default(),
        game_rules: Default::default(),
        start_tables: std::sync::Arc::new(crate::start_tables::StartTables::builtin()),
        aces: Default::default(),
        bop: Default::default(),
        special_projects: Default::default(),
        raids: Default::default(),
        targeted_decisions: Default::default(),
        tech_sharing: Default::default(),
        aircraft_catalog: Default::default(),
        doctrine_data: Default::default(),
        land_tactics: Default::default(),
        naval_catalog: Default::default(),
        naval_oobs: Default::default(),
        equipment: Default::default(),
        license_catalog: Default::default(),
        border_war_traits: Default::default(),
        buildings: Default::default(),
        resource_data: Default::default(),
        oob: Default::default(),
        on_actions: Default::default(),
        installed_dlcs: Default::default(),
    }
}

std::thread_local! {
    static SYNTHETIC_BACKDROP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Lets `real_world` fall back to `synthetic_world` on this test's thread when
/// no game data is installed, so a test whose rule only needs some country,
/// state and division runs in CI instead of being skipped. With game data (or
/// under `real-data-tests`) the same test still runs on the real 1936 world.
/// Each such test was checked to pass on both worlds.
pub fn synthetic_backdrop() -> SyntheticBackdrop {
    SYNTHETIC_BACKDROP.with(|on| on.set(true));
    SyntheticBackdrop(())
}

/// Turns the fallback off again when the test ends.
pub struct SyntheticBackdrop(());

impl Drop for SyntheticBackdrop {
    fn drop(&mut self) {
        SYNTHETIC_BACKDROP.with(|on| on.set(false));
    }
}

fn original_loader_enabled() -> bool {
    cfg!(any(feature = "original-data", feature = "real-data-tests"))
}

fn has_game_data() -> bool {
    cfg!(feature = "real-data-tests")
        || std::env::var_os("AOWW_REQUIRE_DATA").is_some()
        || (original_loader_enabled() && crate::default_game_dir().join("map/definition.csv").is_file())
}

/// The synthetic `world` with its data shared for the whole test run, in the
/// shape `real_world` returns. Tests that only need a backdrop country use it.
pub fn synthetic_world(mode: WarMode) -> (World, &'static GameData) {
    static DATA: std::sync::OnceLock<(Arc<MapData>, GameData)> = std::sync::OnceLock::new();
    let (map, data) = DATA.get_or_init(|| (Arc::new(grid_map(12, 6, 0)), grid_data(12, 6, &["GER", "POL"], 2, 2)));
    (crate::sim::new_world(map.clone(), data, mode, 1.0), data)
}

/// GER (west half) and POL (east half) on a 12×6 grid. No country history
/// declares a war here, so only `WarMode::Chaos` starts them at war.
pub fn world(mode: WarMode) -> (World, GameData) {
    let (cols, rows) = (12, 6);
    let data = grid_data(cols, rows, &["GER", "POL"], 2, 2);
    let world = crate::sim::new_world(Arc::new(grid_map(cols, rows, 0)), &data, mode, 1.0);
    (world, data)
}

/// Explicit production fixture with an actually loaded, unlocked rifle model.
/// Generic `world` deliberately has no equipment catalog; it cannot authorize
/// an anonymous production line by category alone.
#[cfg(any(test, feature = "test-support"))]
pub fn production_world(mode: WarMode) -> (World, GameData) {
    production_world_with_tank_model(mode, false)
}

/// Optional concrete tank model for tests whose production line uses `Tanks`.
#[cfg(any(test, feature = "test-support"))]
pub fn production_world_with_tank_model(mode: WarMode, tank_model: bool) -> (World, GameData) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let mut data = grid_data(12, 6, &["GER", "POL"], 2, 2);
    let temp = std::env::temp_dir().canonicalize().unwrap();
    let root = temp.join(format!("aoww-production-fixture-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir(&root).unwrap();
    let mut models = "equipments = {\n        infantry_equipment = { is_archetype = yes build_cost_ic = 0.5".to_owned();
    if tank_model {
        models.push_str(" reliability = 0.5");
    }
    models.push_str(" resources = { steel = 1 } }\n        infantry_equipment_1 = { archetype = infantry_equipment year = 1936 }\n");
    if tank_model {
        models.push_str(
            r#"
        light_tank_chassis = { is_archetype = yes type = armor build_cost_ic = 1.0 }
        light_tank_chassis_1 = { archetype = light_tank_chassis year = 1936 }
    "#,
        );
    }
    models.push('}');
    std::fs::write(root.join("models.txt"), models).unwrap();
    data.equipment = crate::equipment::load(&root).unwrap();
    assert!(!data.equipment.is_empty());
    assert_eq!(root.canonicalize().unwrap().parent(), Some(temp.as_path()));
    std::fs::remove_dir_all(&root).unwrap();
    let mut enables = vec!["infantry_equipment_1".into()];
    if tank_model {
        enables.push("light_tank_chassis_1".into());
    }
    data.tech.techs.push(crate::tech::Technology { id: "fixture_production_model".into(), enables, ..Default::default() });
    data.tech.id_to_index.insert("fixture_production_model".into(), 0);
    for history in &mut data.history {
        history.technologies.push("fixture_production_model".into());
    }
    for state in &mut data.states {
        state.coal = 100_000;
        state.resources[crate::sim::res::COAL] = 100_000;
    }
    let world = crate::sim::new_world(Arc::new(grid_map(12, 6, 0)), &data, mode, 1.0);
    (world, data)
}

/// Deliberately unresolved live input for front-end rejection/atomicity tests.
pub fn inject_fixture_unresolved_energy_modifier(world: &mut World) {
    world.state_grid.state_dynamic_mods[0].insert("fixture_missing_energy_definition".into());
    world.buildings.state_civ[0] = 1;
}

/// `world` with a row of sea along the south coast, so both countries have ports.
pub fn coastal_world(mode: WarMode) -> (World, GameData) {
    let (cols, rows) = (12, 6);
    let data = grid_data(cols, rows, &["GER", "POL"], 2, 2);
    let world = crate::sim::new_world(Arc::new(grid_map(cols, rows + 1, 1)), &data, mode, 1.0);
    (world, data)
}

/// Defines under which every plane in a zone is detected: settlement tests that predate air
/// detection (v137) isolate the combat itself this way.
pub fn full_air_detection(d: &mut crate::defines::Defines) {
    d.air_detect_occupation = 2.0;
    d.air_detect_aircrafts = 2.0;
    d.air_detect_effective_count = 1;
    d.air_detect_night = 0.0;
    d.air_detect_efficiency_base = 1.0;
    d.air_detect_efficiency_radar = 0.0;
    d.air_detect_efficiency_random = 0.0;
    d.air_rain_detection = 0.0;
    d.air_blizzard_detection = 0.0;
}

/// Lift the daily fuel-flow cap so a supply-limited fixture base cannot turn a
/// mission-accounting witness into a fuel-shortage one. This does not fill any
/// store and does not consume the day's once-per-day refill, so a fixture that
/// changes a wing's assessed demand afterwards still gets that day's real fill
/// from the production path (`prepare_air_flights_day`).
pub fn fuel_fixture_lift_flow_cap(w: &mut World) {
    std::sync::Arc::make_mut(&mut std::sync::Arc::make_mut(&mut w.st).defines).supply_routing.air_max_fuel_flow_mult = 1_000.0;
}

/// Fill each active wing's actual airport store before a pre-step assessment, as the daily
/// phase does first. The fuel-flow cap is lifted so supply-limited fixture bases cannot
/// turn a mission-accounting witness into a fuel-shortage one.
pub fn fuel_fixture_airports(w: &mut World) {
    fuel_fixture_lift_flow_cap(w);
    let hour = crate::sim::nuclear_strikes::military_hour(w);
    prepare_airport_fuel_buffers(w, hour);
    // An order placed before the refill stored the empty-store shortage efficiency;
    // publish the fuelled assessment as the daily phase would.
    let efficiency: Vec<_> =
        w.air.wings.iter().map(|wing| crate::sim::air_operations::air_mission_assessment(w, wing).efficiency).collect();
    for (wing, e) in w.air.wings.iter_mut().zip(efficiency) {
        wing.mission_efficiency = e;
    }
}

/// Load encoded bytes through the complete file reader, including the
/// derived-state rebuilds and complete validation that a bare `state_all`
/// section decode skips.
pub fn load_complete(w: &mut World, bytes: Vec<u8>) -> Result<(), String> {
    let path = crate::testkit::TempSave::new("load-complete");
    crate::save::write(&path, bytes)?;
    let result = crate::sim::save_state::load_from(w, &path);
    result.map_err(String::from)
}

/// Refresh serialized technology totals after directly editing a fixture's research row.
pub fn refresh_fixture_technology_totals(world: &mut World, country: u16) {
    crate::sim::research_eligibility::refresh_technology_aggregates(world, CountryId(country));
}

/// Serialize a test world's payload for exact before/after atomicity assertions.
/// Keeps the internal state walker private to the simulation crate.
/// Checks a fallible `try_apply` against the player layer's former preview rule
/// (copy the world, apply, accept only if the saved state changed): both must agree,
/// an accepted command must leave the same world, and a refused one must change
/// nothing. Returns whether the command was accepted.
pub fn assert_try_apply_matches_preview<E: std::fmt::Debug>(
    world: &World,
    command: &crate::sim::Command,
    try_apply: impl FnOnce(&mut World, &crate::sim::Command) -> Result<(), E>,
) -> bool {
    let mut preview = world.clone();
    let _ = crate::sim::world_commands::apply_commands(&mut preview, std::slice::from_ref(command));
    let accepted = world_bytes(&preview) != world_bytes(world);
    let mut tried = world.clone();
    let result = try_apply(&mut tried, command);
    assert_eq!(result.is_ok(), accepted, "{command:?}: try_apply returned {result:?}, the preview accepted={accepted}");
    let expected = if accepted { &preview } else { world };
    assert!(world_bytes(&tried) == world_bytes(expected), "{command:?}: try_apply left a different world than the preview");
    accepted
}

/// `assert_try_apply_matches_preview` for `World::try_apply_administration_command`.
pub fn assert_administration_matches_preview(world: &World, command: &crate::sim::Command) -> bool {
    assert_try_apply_matches_preview(world, command, try_apply_administration_command)
}

/// `assert_try_apply_matches_preview` for `World::try_apply_intelligence_command`.
pub fn assert_intelligence_matches_preview(world: &World, command: &crate::sim::Command) -> bool {
    assert_try_apply_matches_preview(world, command, try_apply_intelligence_command)
}

/// `assert_try_apply_matches_preview` for `World::try_apply_statecraft_command`.
pub fn assert_statecraft_matches_preview(world: &World, command: &crate::sim::Command) -> bool {
    assert_try_apply_matches_preview(world, command, try_apply_statecraft_command)
}

pub fn world_bytes(world: &World) -> Vec<u8> {
    let mut bin = crate::save::Bin::writer();
    let mut copy = world.clone();
    normalize_for_save(&mut copy);
    crate::sim::save_state::sections::state_all(&mut copy, &mut bin);
    bin.written().expect("test world serializes")
}

/// Install an explicit targeted instance (docs/country.md#targeted-lifecycle-rule). State and
/// timer are supplied by the test; never infer them from an active/end_day projection.
pub fn seed_targeted_runtime(
    world: &mut World,
    owner: u16,
    category: &str,
    decision: &str,
    target: crate::targeted_decision_candidates::TargetId,
    state: u8,
    timer: i32,
) {
    let (definition, record) =
        crate::sim::targeted_runtime_state::targeted_definition(world, category, decision).expect("unique targeted fixture definition");
    world.statecraft.targeted.runtime[owner as usize].push(crate::sim::TargetedRuntimeInstance {
        definition,
        source_file: record.source_file,
        category_id: category.into(),
        decision_id: decision.into(),
        target,
        timed: record.native_timerful,
        state,
        timer: Some(timer),
        unresolved: None,
        started_day: world.day,
    });
    crate::sim::targeted_runtime_state::sync_all_targeted_projections(world);
}

/// Give a country dockyards outside its states (offsite buildings) for an app test's fixture.
pub fn set_offsite_dockyards(world: &mut World, owner: u16, dockyards: i32) {
    world.buildings.offsite_buildings[owner as usize][2] = dockyards as _;
}

/// Set the legal owner directly while constructing an app test fixture.
pub fn set_state_owner(world: &mut World, state: usize, owner: u16) {
    world.state_owner[state] = aoww_types::CountryId(owner);
}

/// Inspect the legal owner for an app test's fixture assertions.
pub fn state_owner(world: &World, state: usize) -> u16 {
    world.state_owner[state].raw()
}

/// Set the claims directly while constructing an app test fixture.
pub fn set_state_claims(world: &mut World, state: usize, claims: Vec<u16>) {
    world.state_grid.state_claims[state] = claims;
}

/// Set the scorched-earth order directly while constructing an app test fixture.
pub fn set_state_scorched(world: &mut World, state: usize, value: bool) {
    world.state_grid.state_scorched[state] = value;
}

/// Legal owners for exact before/after app fixture assertions.
pub fn state_owners(world: &World) -> Vec<u16> {
    world.state_owner.iter().map(|o| o.raw()).collect()
}

/// Scorched-earth orders for exact before/after app fixture assertions.
pub fn state_scorched_orders(world: &World) -> &[bool] {
    &world.state_grid.state_scorched
}

pub fn state_scorched(world: &World, state: usize) -> bool {
    world.state_grid.state_scorched[state]
}

pub fn state_id(world: &World, state: usize) -> u32 {
    world.st.states[state].id
}

pub fn state_capital(world: &World, state: usize) -> u32 {
    world.st.states[state].capital
}

pub fn state_provinces(world: &World, state: usize) -> &[u32] {
    &world.st.states[state].provinces
}

pub fn state_count(world: &World) -> usize {
    world.st.states.len()
}

/// Set exact industry counts while constructing an app visibility fixture.
pub fn set_state_factories(world: &mut World, state: usize, civ: i32, mil: i32, dock: i32) {
    world.buildings.state_civ[state] = civ;
    world.buildings.state_mil[state] = mil;
    world.buildings.state_dock[state] = dock;
}

pub fn state_factories(world: &World, state: usize) -> [i32; 3] {
    [world.buildings.state_civ[state], world.buildings.state_mil[state], world.buildings.state_dock[state]]
}

/// Preserve direct war-bit fixture setup without command side effects.
pub fn declare_fixture_war(world: &mut World, attacker: u16, defender: u16) {
    world.wars.declare(attacker, defender);
}

/// Preserve cosmetic fixture setup through the simulation's validation.
pub fn set_cosmetic_tag(world: &mut World, country: u16, tag: Option<&str>) -> bool {
    crate::sim::cosmetic_tags::set_cosmetic_tag(world, CountryId(country), tag)
}

/// Create a wing with the original fixture ID allocation and initialization.
pub fn new_fixture_wing(
    world: &mut World,
    owner: u16,
    base_state: u16,
    wing_type: crate::sim::AirWingType,
    count: u32,
) -> crate::sim::AirWing {
    new_wing(world, CountryId(owner), base_state, wing_type, count)
}

pub fn refresh_fixture_template_combat(world: &mut World, owner: u16) {
    crate::sim::world_country::refresh_template_combat_of(world, owner);
}

/// Keep the exact import-economy tuple used by the original test setup.
pub fn economy_for_imports(world: &World) -> Vec<(i64, i64, i64)> {
    crate::sim::trade::economy_for_imports(world)
}

/// Evaluate against the caller's captured civilian-factory count.
pub fn free_civs(world: &World, owner: u16, civ: i64) -> i64 {
    crate::sim::trade::free_civs(world, owner, civ)
}

pub fn original_province_owner(world: &World, province: usize) -> u16 {
    world.st.orig_owner.get(province).copied().unwrap_or(aoww_types::CountryId::NONE).raw()
}

pub fn transfer_fixture_state(world: &mut World, state: usize, owner: u16) {
    transfer_state(world, state, owner);
}

pub fn factory_day_equipment() -> i64 {
    crate::sim::EQUIPMENT_PER_FACTORY_DAY
}

/// Install explicit wing identity for semantic-query and app fixtures.
pub fn set_fixture_air_wing_name(world: &mut World, wing: u32, name: &str) -> Result<(), String> {
    set_air_wing_name(world, wing, name)
}

/// Physical cooperative strike fixture shared by core and App through test-support.
pub fn intel_operation_physical_fixture() -> (World, usize, u32, u64, u16) {
    crate::sim::intel_operation_fixture::intel_operation_physical_fixture()
}

/// Recruited, actually assigned synthetic army leaders with explicit sickness source.
pub fn leader_sickness_world() -> (World, u32) {
    crate::sim::leader_sickness::leader_sickness_test_world()
}

#[cfg(feature = "real-data-tests")]
pub use crate::sim::sea_refuel_fixture::sea_refuel_world;

/// Real synthetic agency/plan objects for intelligence coordination contract tests.
pub fn intelligence_coordination_world() -> World {
    crate::sim::intelligence_coordination::coordination_test_world()
}

/// Execute the actual native faction effects as one script for App regressions.
/// This is test-support infrastructure, not a gameplay membership setter.
pub fn intelligence_coordination_same_script_rejoin(w: &mut World, member: u16) {
    let leader = w.diplomacy.factions.leader[member as usize].expect("fixture faction membership");
    let tag = w.st.tags[member as usize].clone();
    let source = format!("remove_from_faction = {tag} add_to_faction = {tag}");
    let (block, warnings) = crate::pdx::parse(&source);
    assert!(warnings.is_empty());
    crate::script::effect_dispatch::run_effects(w, &crate::pdx::Script::from_block(&block, &Default::default()), leader);
}

// Established-network midcampaign fixture; this entire module is test-support only.
pub use crate::sim::intel_networks::completed_network_fixture;

/// Select a bounded successful completion date for an explicit midcampaign
/// fixture, using the operation's real risk and existing stateless roll.
/// This does not mutate the world or replace the outcome/risk definition.
pub fn fixture_successful_operation_day(world: &World, owner: u16, operation: &crate::sim::RunningOperation, bound: u32) -> Option<u32> {
    let definition = world.st.intel_data.operations.get(operation.def as usize)?;
    let risk = crate::sim::operative_recruitment::operative_operation_chances(world, CountryId(owner), operation, definition).0;
    (0..bound).filter_map(|offset| world.day.checked_add(offset)).find(|&day| {
        let kind = crate::sim::world_intelligence::OperationRoll::Risk;
        crate::sim::world_intelligence::operation_roll(day, kind, operation.def, operation.target, CountryId(owner)) >= f64::from(risk)
    })
}

/// Exercise the game dispatcher and ledger hooks on synthetic refuel voyages.
#[cfg(any(feature = "test-support", all(test, feature = "real-data-tests")))]
pub mod refuel {
    use crate::sim::{CommandError, CountryId, SeaRefuelCommand, SeaRefuelQuote, World, sea_refuel};
    use aoww_save::Bin;
    pub fn sea_refuel_quote(w: &World, owner: CountryId, fleet: u32, source_port: u32, fuel: u64) -> Result<SeaRefuelQuote, CommandError> {
        sea_refuel::sea_refuel_quote(w, owner, fleet, source_port, fuel)
    }
    pub fn apply_sea_refuel(w: &mut World, cmd: &SeaRefuelCommand) -> Result<(), CommandError> {
        sea_refuel::apply_sea_refuel(w, cmd)
    }
    pub fn advance_sea_refuel_navigation(w: &mut World, hour: u64) {
        aoww_sim_naval_air::sea_refuel::advance_sea_refuel_navigation(w, crate::sim::naval_air_rules(), hour);
    }
    pub fn settle_sea_refuel_deliveries(w: &mut World, hour: u64) {
        sea_refuel::settle_sea_refuel_deliveries(w, hour)
    }
    pub fn state_sea_refuel(w: &mut World, b: &mut Bin) {
        sea_refuel::state_sea_refuel(w, b)
    }
}

/// Single simulation steps for integration tests. No hooks are enabled in gameplay builds.
#[cfg(feature = "test-support")]
pub mod steps {
    pub use crate::sim::test_steps::*;
}

pub mod scenarios {
    pub use crate::sim::test_hourly::*;
    #[cfg(feature = "test-support")]
    pub use crate::sim::test_scenarios::*;
}

pub mod aircraft;
pub mod border;
pub mod market;
pub mod ports;

pub use crate::sim::test_fleet_fuel as fleet_fuel;

pub use crate::sim::test_carrier as carrier;

pub use crate::sim::test_fleet as fleet;

pub use crate::sim::test_raid as raid;

pub use crate::sim::test_observation as observation;

pub use crate::sim::test_deck as deck;

#[cfg(feature = "test-support")]
pub use crate::sim::test_spotting as spotting;

pub mod hq;
pub use crate::sim::test_regional as regional;

#[cfg(feature = "test-support")]
pub mod decision_trace;

#[cfg(any(test, feature = "test-support"))]
pub mod evacuation;

#[cfg(feature = "test-support")]
pub mod licenses {
    pub use crate::sim::license_acceptance::{ai_accepts_licence, licence_acceptance};
    pub use crate::sim::license_ideology::license_ideological_acceptance_points;
    pub use aoww_sim_economy::license_acceptance::{
        LICENCE_ACCEPTANCE_OVERLORD_REQUEST, LicenceAcceptance, LicenceAcceptanceTerm, holds_model_only_by_licence,
        licence_acceptance_threshold, license_subject_acceptance_points, license_years_ahead,
    };
}

#[cfg(feature = "test-support")]
pub mod contracts;

pub mod visibility;

#[cfg(feature = "test-support")]
pub mod logistics;

pub mod route;

#[cfg(feature = "test-support")]
pub mod cache_mode {
    pub use crate::cache_mode::{with_caches, without_caches};
}

#[cfg(feature = "test-support")]
pub mod atomic_slices {
    pub use crate::atomic_slices::{atomic_i32, atomic_u32};
}

#[cfg(feature = "test-support")]
pub mod combat_fixture;
