//! End-to-end daily simulation and public save/load with a cold world.

#[test]
#[ignore = "installed data and explicit 96 or 1100 day Chaos continuation audit"]
fn chaos_daily_cold_reload_matches_uninterrupted_parallel_run() {
    let days = match std::env::var("AOWW_CHAOS_DAYS").as_deref() {
        Err(std::env::VarError::NotPresent) | Ok("96") => 96,
        Ok("1100") => 1100,
        _ => panic!("AOWW_CHAOS_DAYS must be 96 or 1100"),
    };
    run_chaos_reload(true, days);
}

#[test]
#[ignore = "unmounted Core scenario, including the day 75 shipping transition"]
fn chaos_core_daily_cold_reload_without_startup() {
    run_chaos_reload(false, 96);
}

fn run_chaos_reload(use_cli_startup: bool, days: u32) {
    use aoww_core::sim::save_state::{load_from, save_to};
    use aoww_core::sim::world_day::{checksum, try_step_day_in_transaction};
    use aoww_core::sim::{NONE, WarMode, World, new_world};
    use aoww_core::testkit::{TempSave, game_dir};
    use std::sync::Arc;

    let parallel = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    let serial = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    // Use the CLI mount and startup hook. Ordinary testkit worlds load the
    // source directory directly and do not fire on_startup.
    let initial = if use_cli_startup {
        let game = game_dir().expect("Chaos requires installed game data");
        let mounted = aoww_core::data_mount::mount(&game).unwrap();
        parallel.install(|| {
            let map = Arc::new(aoww_core::map::load(&mounted.root).unwrap());
            let data = aoww_core::game_data::load(&mounted.root).unwrap();
            new_world(map, &data, WarMode::Chaos, 1.0)
        })
    } else {
        parallel.install(|| aoww_core::testkit::real_world(WarMode::Chaos).expect("Chaos requires installed game data").0)
    };
    let mut control = initial.clone();
    if use_cli_startup {
        parallel.install(|| aoww_core::sim::world_decisions::fire_on_action(&mut control, "on_startup", 0, NONE));
    }
    let daily = TempSave::new("chaos-control");
    let cold = TempSave::new("chaos-reload");
    let advance = |w: &mut World| {
        try_step_day_in_transaction(w).unwrap_or_else(|e| panic!("Chaos step after day {} failed with {e}", w.day));
        // Match the event drain of the chronicle command before checkpointing.
        w.event_queue.events.clear();
    };
    save_to(&control, &daily).expect("initial Chaos save");
    for completed in 1..=days {
        // Use a clean world every day. Loading over a control clone may carry
        // over exactly the derived state the test is intended to exercise.
        serial.install(|| {
            let mut resumed = initial.clone();
            load_from(&mut resumed, &daily).unwrap_or_else(|e| panic!("Chaos load before day {completed} failed with {e}"));
            advance(&mut resumed);
            save_to(&resumed, &cold).unwrap_or_else(|e| panic!("Chaos cold save on day {completed} failed with {e}"));
        });
        parallel.install(|| advance(&mut control));
        save_to(&control, &daily).unwrap_or_else(|e| panic!("Chaos direct save on day {completed} failed with {e}"));
        let expected = std::fs::read(&daily).unwrap();
        let actual = std::fs::read(&cold).unwrap();
        if expected != actual {
            let first = expected.iter().zip(&actual).position(|(a, b)| a != b).unwrap_or(expected.len().min(actual.len()));
            panic!("Chaos day {completed} diverged at byte {first}, direct length {}, resumed length {}", expected.len(), actual.len());
        }
        if completed % 30 == 0
            || matches!(completed, 1 | 12 | 32 | 33 | 40 | 64 | 75 | 307 | 365 | 519 | 730 | 932..=934)
            || completed == days
        {
            println!("CHAOS_RELOAD day={completed} checksum={:016x} bytes_match=true", checksum(&control));
        }
    }
    let mut last = initial;
    load_from(&mut last, &daily).expect("load final Chaos checkpoint");
    assert_eq!(checksum(&control), checksum(&last));
}
