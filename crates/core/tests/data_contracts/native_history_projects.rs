//! Installed-source initialization witnesses. Bounded grids below retain native
//! effects, equipment and fits; only their geography and country roster are synthetic.
use aoww_core::game_data::GameData;
use aoww_core::naval_ship_runtime::ShipStatus;
use aoww_core::sim::{WarMode, World};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const TAGS: &[&str] = &["FRA", "SPR", "ENG", "MAL", "JAP"];

fn native_root() -> PathBuf {
    aoww_core::testkit::game_dir().expect("installed native game data REQUIRED")
}

fn history_projects(root: &Path, tag: &str, dlcs: &std::collections::HashSet<String>) -> Vec<aoww_core::pdx::Script> {
    let directory = root.join("history/countries");
    let path = std::fs::read_dir(&directory)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.file_name().unwrap().to_string_lossy().starts_with(&format!("{tag} -")))
        .unwrap_or_else(|| panic!("native history REQUIRED for {tag}"));
    let text = aoww_core::pdx::read_text(&path).unwrap();
    let (tree, warnings) = aoww_core::pdx::parse(&text);
    assert!(warnings.is_empty(), "{}: {warnings:?}", path.display());
    aoww_core::game_data::initial_special_projects(&tree, dlcs, (1936, 1, 1))
}

fn bounded_data(native: &GameData, root: &Path, mtg: bool, gotterdammerung: bool, ship: bool) -> GameData {
    let mut data = aoww_core::testkit::grid_data(30, 2, TAGS, 0, 0);
    data.installed_dlcs = native.installed_dlcs.clone();
    for (name, enabled) in [("Man the Guns", mtg), ("Gotterdammerung", gotterdammerung)] {
        if enabled {
            data.installed_dlcs.insert(name.into());
        } else {
            data.installed_dlcs.remove(name);
        }
    }
    // Reload the real output catalog for this explicit DLC slice: cloning the
    // already-qualified hidden technologies would mask opposite-hull leakage.
    data.tech = aoww_core::tech::load(root).unwrap();
    data.special_projects = Arc::new(aoww_core::special_projects::load(root, &data.installed_dlcs, &mut data.tech).unwrap());
    data.naval_catalog = native.naval_catalog.clone();
    data.equipment = native.equipment.clone();
    data.characters = native.characters.clone();
    data.mio = native.mio.clone();
    data.naval_oobs = vec![None; TAGS.len()];
    // Match the aggregate stock to this deliberately bounded OOB; an empty
    // map would select the unrelated legacy fleet-estimation fallback.
    data.oob.navy.insert("FRA".into(), (0, 0));
    for (c, tag) in TAGS.iter().enumerate() {
        let source = native.tag(tag).unwrap() as usize;
        data.history[c].technologies = native.history[source].technologies.clone();
        // Force the native radar output to prove its nested set_technology,
        // rather than passing because some other history scanner found it.
        data.history[c].technologies.retain(|t| t != "radio_detection");
        data.history[c].recruited_characters = native.history[source].recruited_characters.clone();
        data.history[c].historical_special_projects = history_projects(root, tag, &data.installed_dlcs);
    }
    if ship {
        let suffix = if mtg { "mtg" } else { "legacy" };
        let mut oob = aoww_core::naval_ship_catalog::load_naval_oob_file(&root.join(format!("history/units/FRA_1936_naval_{suffix}.txt")))
            .unwrap()
            .oob;
        let state = data.states.iter_mut().find(|s| s.owner == Some(0) && s.provinces.iter().any(|&p| p > 30)).unwrap();
        let port = *state.provinces.iter().find(|&&p| p > 30).unwrap();
        state.naval_bases.push((port, 1));
        // Keep the original Surcouf ship/equipment payload, in its native fleet
        // and task force. Remap only their ports into the bounded coastal grid.
        for fleet in &mut oob.fleets {
            fleet.naval_base = Some(port);
            for task in &mut fleet.task_forces {
                task.location = Some(port);
                task.ships.retain(|s| s.name == "Surcouf");
            }
            fleet.task_forces.retain(|t| !t.ships.is_empty());
        }
        oob.fleets.retain(|f| !f.task_forces.is_empty());
        assert_eq!(oob.fleets.iter().flat_map(|f| &f.task_forces).flat_map(|t| &t.ships).count(), 1);
        data.oob.navy.insert("FRA".into(), (0, 1));
        data.naval_oobs[0] = Some(oob);
    }
    data
}

fn bounded_world(data: &GameData) -> World {
    aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(30, 3, 1)), data, WarMode::None, 1.0)
}

fn completed(w: &World, country: u16, project: &str) -> bool {
    let p = w.st.special_projects.project(project).expect("native project REQUIRED");
    aoww_core::sim::special_projects::special_project_completed(w, country, p)
}

fn surcouf(w: &World, owner: u16) -> &aoww_core::naval_ship_runtime::ShipInstance {
    let ships: Vec<_> = w.naval.runtime.active_ships().filter(|s| s.owner == owner && s.name == "Surcouf").collect();
    assert_eq!(ships.len(), 1, "the original OOB must register Surcouf exactly once");
    assert_eq!(ships[0].status, ShipStatus::Available);
    assert!(ships[0].hp > 0.0);
    ships[0]
}

fn external_roundtrip(w: &World) -> World {
    let path = aoww_core::testkit::TempSave::new("native-history-projects");
    let before = aoww_core::testkit::world_bytes(w);
    let source = w.clone();
    aoww_core::sim::save_state::save_to(&source, &path).unwrap(); // Real Header and external load validation.
    let mut loaded = w.clone();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(w));
    assert_eq!(aoww_core::testkit::world_bytes(&loaded), before);
    loaded
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed full native history, map and naval OOB")]
fn native_history_projects_full_world_surcouf_current_completions_and_external_save_are_once_only() {
    let (mut w, data) = aoww_core::testkit::real_world(WarMode::None).expect("full native World REQUIRED");
    assert!(data.installed_dlcs.contains("Man the Guns"), "native MTG mount REQUIRED");
    let fra = data.tag("FRA").unwrap();
    let ship = surcouf(&w, fra);
    assert_eq!(ship.hull, "ship_hull_cruiser_submarine");
    assert_eq!(ship.variant.as_ref(), Some(&("FRA".to_owned(), "Surcouf Class".to_owned())));
    let fit = aoww_core::sim::naval_construction::designs::resolve_naval_service_design(&w, ship).unwrap();
    for (slot, module) in [
        ("fixed_ship_torpedo_slot", "ship_torpedo_sub_2"),
        ("fixed_ship_engine_slot", "sub_ship_engine_2"),
        ("front_1_custom_slot", "ship_light_battery_sub"),
        ("rear_1_custom_slot", "ship_airplane_launcher_1"),
    ] {
        assert_eq!(fit.modules.get(slot).map(String::as_str), Some(module));
    }
    assert!(completed(&w, fra, "sp_naval_cruiser_submarine"));
    assert!(!completed(&w, fra, "sp_land_stronghold_network"), "1939 completion is not a 1936 grant");
    for tag in ["GER", "ITA"] {
        assert!(!completed(&w, data.tag(tag).unwrap(), "sp_naval_midget_submarine"));
    }
    let jap = data.tag("JAP").unwrap();
    assert!(completed(&w, jap, "sp_naval_cruiser_submarine"));
    assert!(!completed(&w, jap, "sp_naval_torpedo_cruiser"));
    assert!(!completed(&w, jap, "sp_naval_super_heavy_battleship"));
    assert_eq!(
        w.buildings.state_radar,
        data.states.iter().map(|s| s.radar).collect::<Vec<_>>(),
        "script completion cannot run the radar facility-state output"
    );
    for tag in ["ENG", "MAL"] {
        let c = data.tag(tag).unwrap();
        assert!(completed(&w, c, "sp_air_radar"));
        let radar = w.st.tech.index("radio_detection").unwrap();
        assert!(w.research.researched[c as usize][radar as usize]);
        assert!(
            w.strategic
                .special_projects
                .sp_scientists
                .iter()
                .enumerate()
                .filter(|(i, _)| aoww_core::sim::special_projects::scientist_country(&w, *i) == c)
                .all(|(_, s)| s.xp.iter().all(|&xp| xp == 0)),
            "script completion grants no scientist XP"
        );
    }
    let before = aoww_core::testkit::world_bytes(&w);
    for (c, h) in data.history.iter().enumerate() {
        for effect in &h.historical_special_projects {
            aoww_core::script::effect_dispatch::run_effects(&mut w, effect, c as u16);
        }
    }
    assert_eq!(aoww_core::testkit::world_bytes(&w), before, "duplicate completion cannot issue another design bonus or ship");
    let loaded = external_roundtrip(&w);
    assert_eq!(surcouf(&loaded, fra).id, surcouf(&w, fra).id);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native history AST, DLC-qualified project outputs and both French OOBs")]
fn native_history_projects_dlc_slices_use_original_surcouf_hulls_and_spanish_gate() {
    let (_, native) = aoww_core::testkit::real_world(WarMode::None).expect("native data REQUIRED");
    let root = native_root();
    for mtg in [false, true] {
        for gotterdammerung in [false, true] {
            let data = bounded_data(native, &root, mtg, gotterdammerung, true);
            let w = bounded_world(&data);
            assert!(completed(&w, 0, "sp_naval_cruiser_submarine"));
            assert_eq!(
                aoww_core::sim::equipment_designs::design_type_unlocked(&w, aoww_types::CountryId(0), "ship_hull_cruiser_submarine"),
                mtg
            );
            assert_eq!(aoww_core::sim::equipment_designs::design_type_unlocked(&w, aoww_types::CountryId(0), "cruiser_submarine"), !mtg);
            assert_eq!(completed(&w, 1, "sp_air_helicopter"), gotterdammerung);
            let ship = surcouf(&w, 0);
            assert_eq!(ship.hull, if mtg { "ship_hull_cruiser_submarine" } else { "submarine_1" });
            assert_eq!(ship.variant.as_ref().unwrap().1, if mtg { "Surcouf Class" } else { "Redoutable Class" });
            external_roundtrip(&w);
        }
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires real radar project payload and historical scientist definitions")]
fn native_history_projects_radar_output_executes_wrapped_technology_without_facility_or_scientist_rewards() {
    let (_, native) = aoww_core::testkit::real_world(WarMode::None).expect("native data REQUIRED");
    let root = native_root();
    let mut data = bounded_data(native, &root, true, false, false);
    let effects: Vec<_> = data.history.iter().map(|h| h.historical_special_projects.clone()).collect();
    for h in &mut data.history {
        h.historical_special_projects.clear();
    }
    let baseline = bounded_world(&data);
    let radar = baseline.st.tech.index("radio_detection").unwrap();
    for c in [2, 3] {
        assert!(!baseline.research.researched[c][radar as usize]);
    }
    for (h, effects) in data.history.iter_mut().zip(effects) {
        h.historical_special_projects = effects;
    }
    let mut w = bounded_world(&data);
    assert_eq!(w.buildings.state_radar, baseline.buildings.state_radar);
    assert_eq!(w.strategic.special_projects.sp_facilities, baseline.strategic.special_projects.sp_facilities);
    let scientists = |w: &World| {
        w.strategic.special_projects.sp_scientists.iter().map(|s| (s.id.clone(), s.levels.clone(), s.xp.clone())).collect::<Vec<_>>()
    };
    assert_eq!(scientists(&w), scientists(&baseline));
    for c in [2u16, 3] {
        assert!(completed(&w, c, "sp_air_radar"));
        assert!(w.research.researched[c as usize][radar as usize]);
    }
    let before = aoww_core::testkit::world_bytes(&w);
    for c in [2usize, 3] {
        for effect in &data.history[c].historical_special_projects {
            aoww_core::script::effect_dispatch::run_effects(&mut w, effect, c as u16);
        }
    }
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    external_roundtrip(&w);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native cruiser-submarine project and original French variant history")]
fn native_history_projects_runtime_project_unlock_activates_pending_native_fit_without_spawning_an_oob_ship() {
    let (_, native) = aoww_core::testkit::real_world(WarMode::None).expect("native data REQUIRED");
    let root = native_root();
    let mut data = bounded_data(native, &root, true, false, false);
    let effects = std::mem::take(&mut data.history[0].historical_special_projects);
    assert_eq!(effects.len(), 1, "France has exactly the original undated cruiser completion");
    let mut w = bounded_world(&data);
    assert!(w.naval.historical_designs[0].iter().any(|d| d.name == "Surcouf Class" && d.pending));
    assert!(
        aoww_core::sim::naval_construction::designs::resolve_naval_reference(
            &w,
            "FRA",
            "ship_hull_cruiser_submarine",
            Some("Surcouf Class")
        )
        .is_err()
    );
    let hulls = w.naval.runtime.ships().count();
    let scientist_xp = w.strategic.special_projects.sp_scientists.iter().map(|s| s.xp.clone()).collect::<Vec<_>>();
    for effect in &effects {
        aoww_core::script::effect_dispatch::run_effects(&mut w, effect, 0);
    }
    assert!(completed(&w, 0, "sp_naval_cruiser_submarine"));
    assert!(w.naval.historical_designs[0].iter().any(|d| d.name == "Surcouf Class" && !d.pending));
    let fit = aoww_core::sim::naval_construction::designs::resolve_naval_reference(
        &w,
        "FRA",
        "ship_hull_cruiser_submarine",
        Some("Surcouf Class"),
    )
    .unwrap();
    assert_eq!(fit.modules.get("front_1_custom_slot").map(String::as_str), Some("ship_light_battery_sub"));
    assert_eq!(w.naval.runtime.ships().count(), hulls, "runtime activation cannot replay a starting OOB");
    assert_eq!(w.strategic.special_projects.sp_scientists.iter().map(|s| s.xp.clone()).collect::<Vec<_>>(), scientist_xp);
    let mut loaded = external_roundtrip(&w);
    let before = aoww_core::testkit::world_bytes(&loaded);
    for effect in &effects {
        aoww_core::script::effect_dispatch::run_effects(&mut loaded, effect, 0);
    }
    assert_eq!(aoww_core::testkit::world_bytes(&loaded), before);
}
