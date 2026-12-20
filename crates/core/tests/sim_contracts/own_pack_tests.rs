//! The shipped minimal own pack (`content/own`, written by `scripts/make_min_pack.py`)
//! must validate, load and advance without any original data, and give the same
//! result on one thread and on eight.

use aoww_core::sim::WarMode;
use aoww_core::sim::world_day::{checksum, try_step_day};
use std::path::PathBuf;

fn pack_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../content/own")
}

fn run_days(threads: usize, days: u32) -> u64 {
    let dir = pack_dir();
    let map = std::sync::Arc::new(aoww_core::map::load(&dir).expect("own pack map loads"));
    let data = aoww_core::game_data::load(&dir).expect("own pack game data loads");
    let mut world = aoww_core::sim::new_world(map, &data, WarMode::Chaos, 1.0);
    let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap();
    pool.install(|| {
        for _ in 0..days {
            try_step_day(&mut world).unwrap_or_else(|error| panic!("day {} did not complete: {error}", world.day));
        }
        checksum(&world)
    })
}

#[test]
fn own_pack_validates_as_an_own_pack() {
    let report = aoww_core::pack::validate(&pack_dir());
    assert!(report.ok(), "pack errors: {:?}", report.errors);
    assert_eq!(report.manifest.source, aoww_core::pack::Source::Own);
    assert_eq!(report.parse_warnings, 0);
}

#[test]
fn own_pack_runs_forty_days_with_the_same_result_on_one_and_eight_threads() {
    let expected = run_days(1, 40);
    assert_eq!(run_days(4, 40), expected);
    assert_eq!(run_days(8, 40), expected);
}

#[test]
fn own_pack_saves_and_continues_on_a_different_worker_count() {
    use aoww_core::sim::save_state::{load_from, save_to};

    let dir = pack_dir();
    let map = std::sync::Arc::new(aoww_core::map::load(&dir).expect("own pack map loads"));
    let data = aoww_core::game_data::load(&dir).expect("own pack game data loads");
    let fresh = || aoww_core::sim::new_world(map.clone(), &data, WarMode::Chaos, 1.0);
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let eight = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    let mut continuous = fresh();
    for checkpoint in [0, 1, 40] {
        one.install(|| {
            while continuous.day < checkpoint {
                try_step_day(&mut continuous).unwrap();
            }
        });
        let mut resumed = aoww_core::testkit::reload_into(&continuous, fresh()).unwrap_or_else(|error| panic!("day {checkpoint}: {error}"));
        assert_eq!(checksum(&continuous), checksum(&resumed), "after loading day {checkpoint}");
        one.install(|| try_step_day(&mut continuous)).unwrap();
        eight.install(|| try_step_day(&mut resumed)).unwrap();
        assert_eq!(checksum(&continuous), checksum(&resumed), "after continuing day {checkpoint}");
    }

    let path = aoww_core::testkit::TempSave::new("own-pack-template-validation");
    save_to(&continuous, &path).unwrap();
    let mut invalid = continuous.clone();
    invalid.training_state.templates[0][0].artillery_battalions = 1;
    let error = save_to(&invalid, &path).unwrap_err();
    assert!(error.to_string().contains("AAA template 0: missing subunit definition: artillery_brigade"));
    let mut restored = fresh();
    load_from(&mut restored, &path).unwrap();
    assert_eq!(checksum(&continuous), checksum(&restored), "a refused overwrite must keep the previous save");
}

#[test]
fn own_army_data_is_what_the_engine_loads_and_the_countries_raise_divisions() {
    let dir = pack_dir();
    let map = std::sync::Arc::new(aoww_core::map::load(&dir).expect("own pack map loads"));
    let data = aoww_core::game_data::load(&dir).expect("own pack game data loads");
    let infantry = data.unit_data.sub_units.get("infantry").expect("the own infantry battalion is loaded");
    assert_eq!(infantry.manpower, 850, "manpower comes from the pack, not an engine default");
    assert!(data.buildings.defs.contains_key("arms_factory") && data.buildings.defs.contains_key("industrial_complex"));
    let mut world = aoww_core::sim::new_world(map, &data, WarMode::None, 1.0);
    let start: Vec<usize> =
        (0..world.st.n_countries).map(|c| world.divisions.iter().filter(|d| usize::from(d.owner.0) == c).count()).collect();
    assert_eq!(start, [2, 2, 2], "each country opens with the two divisions of its own order of battle");
    for _ in 0..60 {
        try_step_day(&mut world).unwrap_or_else(|error| panic!("day {} did not complete: {error}", world.day));
    }
    for c in 0..world.st.n_countries {
        let divisions = world.divisions.iter().filter(|d| usize::from(d.owner.0) == c).count();
        assert!(divisions > start[c], "country {c} raised no new division in 60 days ({divisions})");
        // Factories stand idle once the store holds twice the wanted stock (docs/ai.md).
        let used: i64 = world
            .divisions
            .iter()
            .filter(|d| usize::from(d.owner.0) == c)
            .map(|d| world.training_state.templates[c][usize::from(d.template_id)].equipment_costs_from(&world.st.unit_data)[0])
            .sum();
        let full = world.equipment.stockpiles[c][0] as f64 >= used as f64 * f64::from(world.st.defines.ai_production_surplus_factor) * 2.0;
        let lines = &world.production.production_lines[c];
        assert!(!lines.is_empty() && (full || lines.iter().any(|l| l.factories > 0)), "country {c} runs a production line");
    }
    let army: Vec<usize> = (0..3).map(|c| world.divisions.iter().filter(|d| usize::from(d.owner.0) == c).count()).collect();
    assert!(army[0] > army[1] && army[1] > army[2], "a larger population raises a larger army: {army:?}");
}

#[test]
fn own_pack_chaos_war_moves_province_control_and_destroys_divisions() {
    let dir = pack_dir();
    let map = std::sync::Arc::new(aoww_core::map::load(&dir).expect("own pack map loads"));
    let data = aoww_core::game_data::load(&dir).expect("own pack game data loads");
    let mut world = aoww_core::sim::new_world(map, &data, WarMode::Chaos, 1.0);
    let start = world.controller.clone();
    let mut peak = 0;
    for _ in 0..80 {
        try_step_day(&mut world).unwrap_or_else(|error| panic!("day {} did not complete: {error}", world.day));
        peak = peak.max(world.divisions.len());
    }
    let changed = start.iter().zip(&world.controller).filter(|(a, b)| a != b).count();
    assert!(changed > 0, "no province changed hands in 80 days of war");
    assert!(world.divisions.len() < peak, "the war destroyed no division: {} left of a peak of {peak}", world.divisions.len());
}

#[test]
fn own_pack_countries_research_the_next_technology() {
    let dir = pack_dir();
    let map = std::sync::Arc::new(aoww_core::map::load(&dir).expect("own pack map loads"));
    let data = aoww_core::game_data::load(&dir).expect("own pack game data loads");
    assert_eq!(data.tech.techs.len(), 3, "the pack defines three technologies");
    let mut world = aoww_core::sim::new_world(map, &data, WarMode::None, 1.0);
    let count = |world: &aoww_core::sim::World| world.research.researched[0].iter().filter(|&&known| known).count();
    assert_eq!(count(&world), 2, "the country starts with the two technologies of its history");
    for _ in 0..500 {
        try_step_day(&mut world).unwrap_or_else(|error| panic!("day {} did not complete: {error}", world.day));
    }
    assert_eq!(count(&world), 3, "the research slots finish the third technology within 500 days");
}

#[test]
fn own_pack_supply_follows_the_armies() {
    let dir = pack_dir();
    let map = std::sync::Arc::new(aoww_core::map::load(&dir).expect("own pack map loads"));
    let data = aoww_core::game_data::load(&dir).expect("own pack game data loads");
    let mut world = aoww_core::sim::new_world(map, &data, WarMode::None, 1.0);
    for _ in 0..30 {
        try_step_day(&mut world).unwrap_or_else(|error| panic!("day {} did not complete: {error}", world.day));
    }
    assert!(world.supply.iter().any(|&s| s > 0), "no province gives supply");
    let demand: i32 = world.logistics.supply_demand.iter().sum();
    assert!(demand > 0, "the divisions ask for no supply");
    assert!(world.logistics.supply_ratio.iter().all(|&r| r <= 1000), "a province is covered above 100%");
    assert!(world.logistics.supply_ratio.iter().any(|&r| r < 1000), "the larger armies are never short of supply");
}

#[test]
fn own_pack_railways_and_supply_hubs_are_loaded_and_feed_the_network() {
    let dir = pack_dir();
    let map = std::sync::Arc::new(aoww_core::map::load(&dir).expect("own pack map loads"));
    assert_eq!(map.railways.len(), 5, "the pack's five railways load");
    assert_eq!(map.supply_nodes.len(), 3, "the pack's three supply hubs load");
    let data = aoww_core::game_data::load(&dir).expect("own pack game data loads");
    let mut world = aoww_core::sim::new_world(map, &data, WarMode::None, 1.0);
    for _ in 0..30 {
        try_step_day(&mut world).unwrap_or_else(|error| panic!("day {} did not complete: {error}", world.day));
    }
    assert!(world.logistics.hub_supply.iter().any(|&flow| flow > 0.0), "no supply hub receives flow");
}

#[test]
fn own_pack_history_sets_the_starting_conscription_law() {
    use aoww_core::sim::ConscriptionLaw;
    let dir = pack_dir();
    let map = std::sync::Arc::new(aoww_core::map::load(&dir).expect("own pack map loads"));
    let data = aoww_core::game_data::load(&dir).expect("own pack game data loads");
    let mut world = aoww_core::sim::new_world(map, &data, WarMode::None, 1.0);
    assert_eq!(
        world.pools.conscription_law,
        [ConscriptionLaw::ExtensiveConscription, ConscriptionLaw::LimitedConscription, ConscriptionLaw::VolunteerOnly]
    );
    for _ in 0..120 {
        try_step_day(&mut world).unwrap_or_else(|error| panic!("day {} did not complete: {error}", world.day));
    }
    let army: Vec<usize> = (0..3).map(|c| world.divisions.iter().filter(|d| usize::from(d.owner.0) == c).count()).collect();
    println!("army after 120 days {army:?}");
    assert!(army[0] > army[1] && army[1] > army[2], "a higher law and a larger population give a larger army: {army:?}");
}
