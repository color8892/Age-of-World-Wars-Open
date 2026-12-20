//! Typed errors at the exported World load boundary, and resuming a game from a save.
use aoww_core::save::{SaveError, SaveOperation};
use std::error::Error;

#[test]
fn load_distinguishes_missing_file_from_invalid_content_without_changing_world() {
    let (mut world, _) = aoww_core::testkit::world(aoww_core::sim::WarMode::None);
    let before = aoww_core::sim::save_state::saved_state_hash(&world);
    let directory = std::env::temp_dir().join(format!("aoww-typed-save-errors-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let missing = directory.join("missing.aoww");
    let invalid = directory.join("invalid.aoww");
    let _ = std::fs::remove_file(&missing);
    let error = aoww_core::sim::save_state::load_from(&mut world, &missing).unwrap_err();
    assert!(
        matches!(&error, SaveError::Io { operation: SaveOperation::Read, path, source } if path == &missing && source.kind() == std::io::ErrorKind::NotFound)
    );
    assert!(error.source().is_some());
    assert_eq!(aoww_core::sim::save_state::saved_state_hash(&world), before);
    std::fs::write(&invalid, b"not a save").unwrap();
    let error = aoww_core::sim::save_state::load_from(&mut world, &invalid).unwrap_err();
    assert!(matches!(error, SaveError::Invalid(_)));
    assert_eq!(aoww_core::sim::save_state::saved_state_hash(&world), before);

    // Keep a valid current Header/container and corrupt an actual persisted
    // string, so header rejection cannot mask a lossy payload decoder.
    let marker = "__contract_invalid_utf8_payload__";
    world.script_vars.global_flags.insert(marker.into(), aoww_core::sim::GlobalFlag { set_day: 0, expires: None, value: 1.0 });
    let before_bytes = aoww_core::testkit::world_bytes(&world);
    aoww_core::sim::save_state::save_to(&world, &invalid).unwrap();
    aoww_core::sim::save_state::load_from(&mut world.clone(), &invalid).expect("the uncorrupted fixture must load with its current Header");
    let mut corrupt = aoww_core::save::read(&invalid).unwrap();
    let offsets: Vec<_> =
        corrupt.windows(marker.len()).enumerate().filter_map(|(index, bytes)| (bytes == marker.as_bytes()).then_some(index)).collect();
    assert_eq!(offsets.len(), 1, "the fixture must corrupt only its intended flag key");
    corrupt[offsets[0]] = 0xff;
    aoww_core::save::write(&invalid, corrupt).unwrap();
    let error = aoww_core::sim::save_state::load_from(&mut world, &invalid).unwrap_err();
    assert!(matches!(&error, SaveError::Invalid(message) if message.contains("UTF-8")), "{error:?}");
    assert_eq!(aoww_core::testkit::world_bytes(&world), before_bytes);
    std::fs::remove_file(invalid).unwrap();
    std::fs::remove_dir(directory).unwrap();
}

type Fixture = (&'static str, fn() -> aoww_core::sim::World, u32);

/// Synthetic worlds that between them reach land war, peace, naval movement, MIOs,
/// intelligence, leader sickness and aircraft conversion, with the day each is saved on.
const RESUME_FIXTURES: [Fixture; 8] = [
    ("historical", || aoww_core::testkit::world(aoww_core::sim::WarMode::Historical).0, 20),
    ("chaos", || aoww_core::testkit::world(aoww_core::sim::WarMode::Chaos).0, 20),
    ("peace", || aoww_core::testkit::world(aoww_core::sim::WarMode::None).0, 10),
    ("coastal", || aoww_core::testkit::coastal_world(aoww_core::sim::WarMode::Historical).0, 15),
    ("mio", aoww_core::testkit::mio_management_world, 8),
    ("intel", aoww_core::testkit::intelligence_coordination_world, 8),
    ("leader", || aoww_core::testkit::leader_sickness_world().0, 8),
    ("aircraft", || aoww_core::testkit::aircraft_conversion_world().0, 8),
];

/// A save resumes the same game whatever world it is loaded over. Each fixture plays to
/// its save day and keeps going; the save is loaded over a fresh world and over a copy
/// that has already played ten days past it, with every cache warm. Both copies must
/// match the game that never stopped on every following day, and in the end in every
/// saved byte. These small worlds keep most derived values steady, so a single
/// forgotten reset may not split them; the exhaustive field list in `load_rebuild.rs`
/// is what makes every new field choose how a load treats it.
#[test]
fn a_save_continues_the_same_game_over_a_fresh_or_an_already_played_world() {
    use aoww_core::sim::save_state::{load_from_file_bytes, save_file_bytes};
    use aoww_core::sim::world_day::{checksum, step_day};
    use aoww_core::testkit::world_bytes;
    const PLAYED_PAST_THE_SAVE: u32 = 10;
    const DAYS_AFTER_LOADING: u32 = 10;
    for (label, build, save_day) in RESUME_FIXTURES {
        let mut game = build();
        for _ in 0..save_day {
            step_day(&mut game);
        }
        let save = save_file_bytes(&game).unwrap_or_else(|error| panic!("{label}: save on day {save_day}: {error}"));
        let mut over_played = game.clone();
        for _ in 0..PLAYED_PAST_THE_SAVE {
            step_day(&mut over_played);
        }
        let mut over_fresh = build();
        load_from_file_bytes(&mut over_fresh, save.clone()).unwrap_or_else(|error| panic!("{label}: load over a fresh world: {error}"));
        load_from_file_bytes(&mut over_played, save).unwrap_or_else(|error| panic!("{label}: load over a played world: {error}"));
        assert_eq!(checksum(&over_fresh), checksum(&game), "{label}: loaded over a fresh world");
        assert_eq!(checksum(&over_played), checksum(&game), "{label}: loaded over a played world");
        for day in 1..=DAYS_AFTER_LOADING {
            for w in [&mut game, &mut over_fresh, &mut over_played] {
                step_day(w);
            }
            assert_eq!(checksum(&over_fresh), checksum(&game), "{label}: loaded over a fresh world, day {day} after loading");
            assert_eq!(checksum(&over_played), checksum(&game), "{label}: loaded over a played world, day {day} after loading");
        }
        let expected = world_bytes(&game);
        assert!(world_bytes(&over_fresh) == expected, "{label}: loaded over a fresh world, saved state after {DAYS_AFTER_LOADING} days");
        assert!(world_bytes(&over_played) == expected, "{label}: loaded over a played world, saved state after {DAYS_AFTER_LOADING} days");
    }
}
