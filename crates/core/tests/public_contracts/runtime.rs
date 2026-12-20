//! Synthetic determinism and current-format restart through exported APIs.
use aoww_core::sim::WarMode;

#[test]
fn synthetic_war_is_deterministic_across_thread_counts() {
    let run = |threads: usize| {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap();
        pool.install(|| {
            let (mut w, _) = aoww_core::testkit::world(WarMode::Historical);
            for _ in 0..40 {
                aoww_core::sim::world_day::step_day(&mut w);
            }
            aoww_core::sim::world_day::checksum(&w)
        })
    };
    assert_eq!(run(1), run(8));
}

/// Every synthetic world, every day: the daily checksum and the final save
/// bytes must not depend on the worker count. Covers land war, peace, naval,
/// MIO, intelligence, leader sickness and aircraft conversion paths.
#[test]
fn synthetic_worlds_match_one_and_eight_threads_every_day() {
    use aoww_core::testkit;
    type WorldFixture = (&'static str, fn() -> aoww_core::sim::World, u32);
    let worlds: [WorldFixture; 7] = [
        ("historical", || testkit::world(WarMode::Historical).0, 40),
        ("peace", || testkit::world(WarMode::None).0, 20),
        ("coastal", || testkit::coastal_world(WarMode::Historical).0, 30),
        ("mio", testkit::mio_management_world, 15),
        ("intel", testkit::intelligence_coordination_world, 15),
        ("leader", || testkit::leader_sickness_world().0, 15),
        ("aircraft", || testkit::aircraft_conversion_world().0, 15),
    ];
    for (label, build, days) in worlds {
        let run = |threads: usize| {
            rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
                let mut w = build();
                let daily: Vec<u64> = (0..days)
                    .map(|_| {
                        aoww_core::sim::world_day::step_day(&mut w);
                        aoww_core::sim::world_day::checksum(&w)
                    })
                    .collect();
                (daily, testkit::world_bytes(&w))
            })
        };
        let (one, one_bytes) = run(1);
        let (eight, eight_bytes) = run(8);
        if let Some(day) = one.iter().zip(&eight).position(|(a, b)| a != b) {
            panic!("{label}: 1 and 8 worker checksums diverge on day {day}");
        }
        assert!(one_bytes == eight_bytes, "{label}: 1 and 8 worker saves differ after {days} days");
    }
}

#[test]
fn a_world_saved_mid_war_simulates_identically_after_loading() {
    let (mut w, _) = aoww_core::testkit::coastal_world(WarMode::Historical);
    for _ in 0..15 {
        aoww_core::sim::world_day::step_day(&mut w);
    }
    let path = super::temporary_file("mid-war");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let (mut loaded, _) = aoww_core::testkit::coastal_world(WarMode::Historical);
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    std::fs::remove_file(&path).unwrap();
    for day in 0..15 {
        aoww_core::sim::world_day::step_day(&mut w);
        aoww_core::sim::world_day::step_day(&mut loaded);
        assert_eq!(
            aoww_core::sim::world_day::checksum(&w),
            aoww_core::sim::world_day::checksum(&loaded),
            "diverged {day} days after loading"
        );
    }
}
