use aoww_core::sim::test_runtime::commit_day;
pub use aoww_core::sim::world_day::*;
#[test]
fn failed_day_discards_mutations_even_after_the_date_changes() {
    let (mut w, _) = crate::testkit::synthetic_world(crate::sim::WarMode::None);
    let before = (w.day, checksum(&w), w.politics.political_power.clone());
    let result = commit_day(&mut w, |trial| {
        trial.day += 1;
        trial.politics.political_power.fill(123);
        trial.event_queue.script_military_hour = Some(1);
        Err("injected late failure".into())
    });
    assert!(matches!(result, Err(reason) if reason == "injected late failure"));
    assert_eq!((w.day, checksum(&w), w.politics.political_power.clone()), before);
    assert!(w.event_queue.script_military_hour.is_none());
}

#[test]
fn digest_separates_symmetric_sign_changes_and_uses_sha256_prefix() {
    use aoww_core::sim::test_runtime::state_digest;
    let positive = [1.0f64.to_le_bytes(), 2.0f64.to_le_bytes()].concat();
    let negative = [(-1.0f64).to_le_bytes(), (-2.0f64).to_le_bytes()].concat();
    assert_ne!(state_digest(&positive), state_digest(&negative));
    assert_eq!(state_digest(b"abc"), 0xba78_16bf_8f01_cfea);
    for len in [0, 55, 56, 63, 64, 65, 4096] {
        let bytes = vec![0xab; len];
        assert_eq!(format!("{:016x}", state_digest(&bytes)), &aoww_core::sha256_hex(&bytes)[..16]);
    }
}

#[test]
fn deadlines_allow_same_hour_chains_and_roll_back_a_cycle() {
    use aoww_core::sim::test_runtime::drain_deadlines;
    let mut passes = 0;
    drain_deadlines(12, || {
        passes += 1;
        Ok((passes < 3).then_some("raid"))
    })
    .unwrap();
    assert_eq!(passes, 3);
    let (mut w, _) = crate::testkit::synthetic_world(crate::sim::WarMode::None);
    let before = checksum(&w);
    let mut rounds = 0;
    let result = commit_day(&mut w, |trial| {
        trial.day += 1;
        drain_deadlines(24, || {
            rounds += 1;
            assert!(rounds <= 1024);
            Ok(Some("raid"))
        })?;
        Ok(Default::default())
    });
    assert_eq!(rounds, 1024);
    assert!(matches!(result, Err(reason) if reason.contains("hour 24") && reason.contains("raid")));
    assert_eq!(checksum(&w), before);
}

#[test]
fn malformed_hourly_buffers_fail_before_mutation_or_silent_empty_slices() {
    use aoww_core::sim::test_runtime::hours_batch;
    let (mut w, _) = crate::testkit::synthetic_world(crate::sim::WarMode::None);
    let day = w.day;
    let controller = w.controller.clone();
    w.combat.controller_alt.pop();
    assert!(matches!(try_step_day(&mut w), Err(reason) if reason.contains("controller_alt")));
    assert_eq!(w.day, day);
    assert_eq!(w.controller, controller);
    w.combat.controller_alt.clone_from(&controller);
    let run = |world: &mut aoww_core::sim::World, start, count| {
        hours_batch(world, start, count, &mut Default::default(), &mut Default::default())
    };
    assert!(run(&mut w, 0, 0).is_err());
    assert!(run(&mut w, u32::MAX, 1).is_err());
    w.combat.front_len = controller.len() + 1;
    assert!(run(&mut w, 0, 1).unwrap_err().contains("front_len"));
    w.combat.front_len = 0;
    w.buildings.land_fort_damage.pop();
    assert!(run(&mut w, 0, 1).unwrap_err().contains("land_fort_damage"));
    assert_eq!(w.controller, controller);
}

#[test]
#[should_panic(expected = "controller_alt")]
fn fixture_day_cannot_continue_after_a_failed_transaction() {
    let (mut w, _) = crate::testkit::synthetic_world(crate::sim::WarMode::None);
    w.combat.controller_alt.pop();
    step_day(&mut w);
}

#[test]
fn skipping_idle_hours_matches_a_strict_clock() {
    use crate::sim::WarMode;
    use aoww_core::sim::test_runtime::force_hourly;
    for mode in [WarMode::None, WarMode::Chaos] {
        let (mut batched, _) = crate::testkit::synthetic_world(mode);
        let mut strict = batched.clone();
        for day in 1..=3 {
            try_step_day(&mut batched).unwrap();
            force_hourly(|| try_step_day(&mut strict)).unwrap();
            assert_eq!(checksum(&batched), checksum(&strict), "day {day} {mode:?}");
            assert!(crate::testkit::world_bytes(&batched) == crate::testkit::world_bytes(&strict));
        }
    }
}

#[test]
fn skipping_idle_hours_matches_a_strict_clock_for_two_weeks_on_every_worker_count() {
    use crate::sim::WarMode;
    use aoww_core::sim::test_runtime::force_hourly;
    const DAYS: usize = 14;
    for mode in [WarMode::None, WarMode::Chaos] {
        let (seed, _) = crate::testkit::synthetic_world(mode);
        let mut serial: Option<Vec<u64>> = None;
        // Odd and non-power-of-two counts change how rayon splits work, so they catch merge-order bugs
        // that 1 and 8 workers alone can miss.
        for threads in [1, 2, 3, 5, 7, 8] {
            let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap();
            let days = pool.install(|| {
                let mut batched = seed.clone();
                let mut strict = seed.clone();
                let mut days = Vec::with_capacity(DAYS);
                for day in 1..=DAYS {
                    try_step_day(&mut batched).unwrap();
                    force_hourly(|| try_step_day(&mut strict)).unwrap();
                    let digest = checksum(&batched);
                    assert_eq!(digest, checksum(&strict), "day {day} {mode:?} {threads} workers: skipped hours diverged");
                    assert!(
                        crate::testkit::world_bytes(&batched) == crate::testkit::world_bytes(&strict),
                        "day {day} {mode:?} {threads} workers: saved bytes diverged"
                    );
                    days.push(digest);
                }
                days
            });
            match &serial {
                None => serial = Some(days),
                Some(expected) => {
                    if let Some(day) = expected.iter().zip(&days).position(|(a, b)| a != b) {
                        panic!("{mode:?}: {threads} workers first differ from 1 worker on day {}", day + 1);
                    }
                }
            }
        }
    }
}
