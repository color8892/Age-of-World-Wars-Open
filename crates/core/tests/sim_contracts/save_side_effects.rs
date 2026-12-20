//! Writing a save must not change the world it writes. `save_to` normalises a
//! copy (`normalize_for_save`: missile launchers, leader role expiries, timed
//! unit-leader traits, daily mastery rows) and writes that, so "save, then play
//! on" is "play on" by construction; the missile case is in `missiles_tests`.
use aoww_core::sim::WarMode;
use aoww_core::testkit::{TempSave, real_world, synthetic_backdrop};

#[test]
fn saving_mid_game_leaves_the_running_world_unchanged() {
    let _backdrop = synthetic_backdrop();
    let Some((mut w, _)) = real_world(WarMode::Historical) else { return };
    for _ in 0..3 {
        aoww_core::sim::world_day::step_day(&mut w);
    }
    let mut unsaved = w.clone();
    assert_eq!(aoww_core::sim::world_day::checksum(&w), aoww_core::sim::world_day::checksum(&unsaved));
    let path = TempSave::new("save-side-effects");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    assert_eq!(
        aoww_core::sim::world_day::checksum(&w),
        aoww_core::sim::world_day::checksum(&unsaved),
        "writing the save changed the live world"
    );
    for _ in 0..2 {
        aoww_core::sim::world_day::step_day(&mut w);
        aoww_core::sim::world_day::step_day(&mut unsaved);
    }
    assert_eq!(
        aoww_core::sim::world_day::checksum(&w),
        aoww_core::sim::world_day::checksum(&unsaved),
        "a saved world diverged from the unsaved one"
    );
}
