//! Air mission efficiency and region-change recovery (A2a).
//! Expected values are worked out by hand from the `NAir` rule
//! (start at 1 - 0.9 = 10%, then regain 0.888 / 0.888 / 0.072 per day for
//! fighters / CAS / strategic bombers, capped at 100%), not from the code.

use aoww_core::sim::AirMission;
use aoww_core::sim::AirWingType;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::testkit::scenarios::air_search_hour;
#[cfg(test)]
use aoww_core::testkit::scenarios::air_zone_in_range;
use aoww_core::testkit::scenarios::is_air_base_of;
use aoww_core::testkit::scenarios::step_air;
use aoww_core::testkit::steps::new_wing;
use std::sync::Arc;

const COLS: usize = 12;
const ROWS: usize = 6;

fn world2() -> (World, u16, u16) {
    let mut data = aoww_core::testkit::grid_data(COLS, ROWS, &["GER", "POL"], 2, 2);
    data.defines.air_zone_px = 30.0;
    // Recovery tests isolate region readiness from the seasonal weather model.
    data.defines.air_blizzard_efficiency = 1.0;
    data.defines.air_rain_efficiency = 1.0;
    let w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(COLS, ROWS, 0)), &data, WarMode::None, 1.0);
    (w, data.tag("GER").unwrap(), data.tag("POL").unwrap())
}

/// A wing of `count` planes at GER's state 0, flying `mission` over its own zone,
/// just after a region change (`days` = 0).
fn lone(w: &mut World, ger: u16, wing_type: AirWingType, count: u32, mission: AirMission) -> u32 {
    let mut wing = new_wing(w, CountryId(ger), 0, wing_type, count);
    wing.mission = mission;
    wing.days_in_zone = 0;
    let id = wing.id;
    w.air.wings = vec![wing];
    match wing_type {
        AirWingType::Fighter => w.pools.fighters[ger as usize] = count as i32,
        AirWingType::CAS => w.pools.cas[ger as usize] = count as i32,
        AirWingType::StrategicBomber => w.pools.bombers[ger as usize] = count as i32,
        AirWingType::Transport => w.pools.transports[ger as usize] = count as i32,
        AirWingType::Scout => w.pools.scouts[ger as usize] = count as i32,
    }
    w.buildings.state_air_base[0] = 10;
    w.pools.fuel[ger as usize] = 1_000_000;
    // Lift the supply-limited flow cap only. Filling the store here would spend the
    // day's single refill on the fresh-region demand, so a test that changes
    // `days_in_zone` afterwards would fly on a stale, too-small store instead of
    // the store the daily phase really builds for its own assessment.
    aoww_core::testkit::fuel_fixture_lift_flow_cap(w);
    id
}

fn eff(w: &World, id: u32) -> u8 {
    w.air.wings.iter().find(|x| x.id == id).unwrap().mission_efficiency
}

/// Efficiency shown on each of the next `n` daily steps.
fn track(w: &mut World, id: u32, n: usize) -> Vec<u8> {
    (0..n)
        .map(|_| {
            step_air(w);
            let value = eff(w, id);
            advance_air_day(w);
            value
        })
        .collect()
}

fn advance_air_day(w: &mut World) {
    let start = w.day as u64 * 24;
    for hour in start..start + 24 {
        w.event_queue.script_military_hour = Some(hour);
        air_search_hour(w, hour);
    }
    w.day += 1;
    w.event_queue.script_military_hour = Some(start + 24);
    air_search_hour(w, start + 24);
    w.event_queue.script_military_hour = None;
}

fn tempdir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("aoww_{}_air_eff_{name}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn air_efficiency_reads_the_installed_games_naval_air_keys() {
    let Some(dir) = aoww_core::testkit::game_dir() else { return };
    let sections = aoww_core::defines::read_sections(&dir.join("common/defines"));
    let air = sections.get("NAIR").expect("NAir section");
    for (k, v) in [
        ("EFFICIENCY_REGION_CHANGE_PENALTY_FACTOR", "0.9"),
        ("EFFICIENCY_REGION_CHANGE_DAILY_GAIN_DEFAULT", "1"),
        ("EFFICIENCY_REGION_CHANGE_DAILY_GAIN_FIGHTER", "0.888"),
        ("EFFICIENCY_REGION_CHANGE_DAILY_GAIN_CAS", "0.888"),
        ("EFFICIENCY_REGION_CHANGE_DAILY_GAIN_STRATEGIC_BOMBER", "0.072"),
        ("MISSION_EFFICIENCY_MULT_AT_LACK_OF_FUEL", "0.25"),
    ] {
        assert_eq!(air.get(k).map(String::as_str), Some(v), "{k}");
    }
    assert!(!air.contains_key("EFFICIENCY_REGION_CHANGE_BASE"), "the old key does not exist in the game");
    let d = aoww_core::defines::load(&dir.join("common/defines")).unwrap();
    assert_eq!(d.efficiency_region_change_penalty, 0.9);
    assert_eq!((d.efficiency_gain_fighter, d.efficiency_gain_cas, d.efficiency_gain_strategic_bomber), (0.888, 0.888, 0.072));
    assert_eq!(d.efficiency_gain_default, 1.0);
    assert_eq!(d.mission_efficiency_at_lack_of_fuel, 0.25);
}

#[test]
fn air_efficiency_synthetic_defines_override_each_key_and_default_falls_back() {
    let dir = tempdir("defines");
    let write = |body: &str| {
        std::fs::write(dir.join("00_air.lua"), body).unwrap();
        aoww_core::defines::load(&dir).unwrap()
    };
    let d = write(
        "NDefines.NAir.EFFICIENCY_REGION_CHANGE_PENALTY_FACTOR = 0.8\nNDefines.NAir.EFFICIENCY_REGION_CHANGE_DAILY_GAIN_DEFAULT = 0.5\nNDefines.NAir.EFFICIENCY_REGION_CHANGE_DAILY_GAIN_STRATEGIC_BOMBER = 0.1\nNDefines.NAir.MISSION_EFFICIENCY_MULT_AT_LACK_OF_FUEL = 0.4\n",
    );
    assert_eq!(d.efficiency_region_change_penalty, 0.8);
    assert_eq!((d.efficiency_gain_fighter, d.efficiency_gain_cas, d.efficiency_gain_strategic_bomber), (0.5, 0.5, 0.1));
    assert_eq!(d.mission_efficiency_at_lack_of_fuel, 0.4);
    // Nothing set: the documented defaults, which equal the game's values.
    let d = write("NDefines.NAir.SOMETHING_ELSE = 1\n");
    assert_eq!(d.efficiency_region_change_penalty, 0.9);
    assert_eq!((d.efficiency_gain_fighter, d.efficiency_gain_cas, d.efficiency_gain_strategic_bomber), (0.888, 0.888, 0.072));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn air_efficiency_each_type_recovers_at_its_own_rate() {
    for t in [AirWingType::Fighter, AirWingType::CAS] {
        let (mut w, ger, _) = world2();
        let id = lone(&mut w, ger, t, 100, t.default_mission());
        // Day 0: 10%. Day 1: 0.1 + 0.888 = 0.988. Day 2 and on: capped at 100%.
        assert_eq!(track(&mut w, id, 4), vec![10, 99, 100, 100], "{t:?}");
    }
    let (mut w, ger, _) = world2();
    let id = lone(&mut w, ger, AirWingType::StrategicBomber, 100, AirMission::StrategicBombing);
    // 0.1 + 0.072 * day: 10, 17.2, 24.4, ..., day 5 = 46, day 12 = 96.4, day 13 = 103.6 -> 100.
    let got = track(&mut w, id, 15);
    assert_eq!(got[..6], [10, 17, 24, 32, 39, 46]);
    assert_eq!(got[12], 96);
    assert_eq!(got[13..], [100, 100]);
    assert_eq!(w.air.wings[0].days_in_zone, 15);
}

#[test]
fn air_efficiency_fuel_and_crowding_are_separate_from_recovery() {
    let (mut w, ger, _) = world2();
    let id = lone(&mut w, ger, AirWingType::StrategicBomber, 100, AirMission::StrategicBombing);
    w.air.wings[0].days_in_zone = 12; // 96.4% recovered
    w.pools.fuel[ger as usize] = 0;
    w.day += 1;
    step_air(&mut w);
    assert_eq!(eff(&w, id), 24, "0.964 x 0.25 fuel multiplier, not a halt");
    // Mature, no fuel: exactly the fuel multiplier.
    w.air.wings[0].days_in_zone = 90;
    w.day += 1;
    step_air(&mut w);
    assert_eq!(eff(&w, id), 25);
    // Fuel back: full.
    w.pools.fuel[ger as usize] = 100_000;
    w.day += 1;
    step_air(&mut w);
    assert_eq!(eff(&w, id), 100);
    // Crowded base: 1100 planes on a 5-level base (capacity 1000): 10% over, −2% per 1% -> 80%.
    // `lone` leaves a generous base level so the other witnesses never see crowding;
    // this witness documents a 5-level base, so set the level it computes with.
    w.buildings.state_air_base[0] = 5;
    w.air.wings[0].count = 1100;
    w.day += 1;
    step_air(&mut w);
    assert_eq!(eff(&w, id), 80);
    // 50% over capacity is −100%: only the 5% floor flies.
    w.air.wings[0].count = 2500;
    w.day += 1;
    step_air(&mut w);
    assert_eq!(eff(&w, id), 5);
    // Crowding x fuel x fresh region: 0 x 0.25 x 0.1 -> the 5% floor.
    w.pools.fuel[ger as usize] = 0;
    w.air.wings[0].days_in_zone = 0;
    w.day += 1;
    step_air(&mut w);
    assert_eq!(eff(&w, id), 5);
    // Crowding x fuel, mature: 0 x 0.25 -> still the 5% floor.
    w.air.wings[0].days_in_zone = 90;
    w.day += 1;
    step_air(&mut w);
    assert_eq!(eff(&w, id), 5);
}

#[test]
fn air_efficiency_zero_count_wing_is_inert() {
    let (mut w, ger, _) = world2();
    let id = lone(&mut w, ger, AirWingType::Fighter, 100, AirMission::AirSuperiority);
    w.air.wings[0].count = 0;
    w.air.wings[0].days_in_zone = 3;
    step_air(&mut w);
    assert_eq!(eff(&w, id), 0);
    assert_eq!(w.air.wings[0].days_in_zone, 3, "an empty wing does not recover");
}

#[test]
fn air_efficiency_scales_the_mission_effect_but_not_the_planes() {
    let (mut w, ger, _) = world2();
    let id = lone(&mut w, ger, AirWingType::Fighter, 100, AirMission::AirSuperiority);
    let zone = w.air.wings[0].target_zone.unwrap() as usize;
    w.pools.fighters[ger as usize] = 100;
    w.day += 1;
    step_air(&mut w);
    // 100 planes at 10% = 10 effective: below the 50 needed for superiority.
    assert_eq!(w.war.zones.air_superiority[zone], None);
    assert_eq!(w.air.wings[0].count, 100);
    assert_eq!(w.pools.fighters[ger as usize], 100, "totals are not rewritten");
    advance_air_day(&mut w);
    step_air(&mut w); // one real day: 98.8% -> 98 effective
    assert_eq!(eff(&w, id), 99);
    assert!(matches!(w.war.zones.air_superiority[zone], Some((c, _)) if c == ger));
    assert_eq!((w.air.wings[0].count, w.pools.fighters[ger as usize]), (100, 100));
}

#[test]
fn air_efficiency_command_timing() {
    let (mut w, ger, _) = world2();
    let id = lone(&mut w, ger, AirWingType::Fighter, 100, AirMission::AirSuperiority);
    let home = w.air.wings[0].target_zone.unwrap();
    let other = (0..w.st.num_air_zones as u16)
        .find(|&z| z != home && air_zone_in_range(&w, AirWingType::Fighter, 0, z))
        .expect("another zone in range");
    let order = |w: &mut World, m: AirMission, z: Option<u16>| {
        let _ = aoww_core::sim::world_commands::apply_commands(
            w,
            &[Command::AirNavy(aoww_core::sim::AirNavyCommand::SetAirMission {
                owner: CountryId(ger),
                wing_id: id,
                mission: m,
                target_zone: z,
            })],
        );
    };
    let days = |w: &World| w.air.wings[0].days_in_zone;
    w.air.wings[0].days_in_zone = 40;
    // The same order again, or the same region with another mission: progress kept.
    order(&mut w, AirMission::AirSuperiority, Some(home));
    assert_eq!(days(&w), 40);
    order(&mut w, AirMission::Interception, Some(home));
    assert_eq!((days(&w), w.air.wings[0].mission), (40, AirMission::Interception));
    order(&mut w, AirMission::AirSuperiority, None);
    assert_eq!(days(&w), 40, "no target given: region unchanged");
    // Standby keeps progress and does not accrue days.
    order(&mut w, AirMission::None, None);
    for _ in 0..5 {
        step_air(&mut w);
    }
    assert_eq!(days(&w), 40, "on standby the clock stands still");
    order(&mut w, AirMission::AirSuperiority, Some(home));
    assert_eq!(days(&w), 40, "re-enabled in the same region: resumes");
    advance_air_day(&mut w);
    step_air(&mut w);
    assert_eq!(days(&w), 41);
    // A wing with no target at all accrues nothing either.
    w.air.wings[0].target_zone = None;
    step_air(&mut w);
    assert_eq!(days(&w), 41);
    // Re-enabled over a new region: the penalty restarts.
    order(&mut w, AirMission::AirSuperiority, Some(other));
    assert_eq!((days(&w), w.air.wings[0].target_zone), (0, Some(other)));
    step_air(&mut w);
    assert_eq!(eff(&w, id), 10);

    // A rejected order (zone out of range) changes nothing.
    w.air.wings[0].days_in_zone = 7;
    let far = (0..w.st.num_air_zones as u16).find(|&z| !air_zone_in_range(&w, AirWingType::Fighter, 0, z));
    if let Some(far) = far {
        order(&mut w, AirMission::Interception, Some(far));
        assert_eq!((days(&w), w.air.wings[0].mission), (7, AirMission::AirSuperiority));
    }
    // An order for a wing of another owner does nothing.
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::AirNavy(aoww_core::sim::AirNavyCommand::SetAirMission {
            owner: CountryId(ger ^ 1),
            wing_id: id,
            mission: AirMission::None,
            target_zone: Some(home),
        })],
    );
    assert_eq!((days(&w), w.air.wings[0].target_zone), (7, Some(other)));

    // Rebase: the same base is a no-op, an invalid base is rejected, a new owned base restarts.
    let other_base = (1..w.st.states.len()).find(|&s| is_air_base_of(&w, s, CountryId(ger))).expect("a second airbase") as u16;
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::AirNavy(aoww_core::sim::AirNavyCommand::RebaseAirWing { owner: CountryId(ger), wing_id: id, new_base_state: 0 })],
    );
    assert_eq!(days(&w), 7);
    let foreign = (0..w.st.states.len()).find(|&s| w.state_owner[s] != ger).unwrap() as u16;
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::AirNavy(aoww_core::sim::AirNavyCommand::RebaseAirWing { owner: CountryId(ger), wing_id: id, new_base_state: foreign })],
    );
    assert_eq!((days(&w), w.air.wings[0].base_state), (7, 0));
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::AirNavy(aoww_core::sim::AirNavyCommand::RebaseAirWing {
            owner: CountryId(ger),
            wing_id: id,
            new_base_state: other_base,
        })],
    );
    assert_eq!((days(&w), w.air.wings[0].base_state), (0, other_base));
}

#[test]
fn air_efficiency_old_saves_count_as_settled_for_every_type() {
    // Saves from before the region rules load every wing with 90 days, which
    // is past full recovery even for the slowest type (13 days), so the
    // existing state expresses the new rule: no migration is needed.
    for t in [AirWingType::Fighter, AirWingType::CAS, AirWingType::StrategicBomber] {
        // A fresh world per type: an airport store is refilled once per day,
        // so a same-day replacement wing would only find the previous wing's remainder.
        let (mut w, ger, _) = world2();
        let id = lone(&mut w, ger, t, 100, t.default_mission());
        w.air.wings[0].days_in_zone = 90;
        step_air(&mut w);
        assert_eq!(eff(&w, id), 100, "{t:?}");
    }
}

#[test]
fn air_efficiency_recovery_resumes_identically_after_save_and_load() {
    let (mut w, ger, _) = world2();
    let id = lone(&mut w, ger, AirWingType::StrategicBomber, 100, AirMission::StrategicBombing);
    track(&mut w, id, 3);
    let path = aoww_core::testkit::TempSave::new("save");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let (mut loaded, _, _) = world2();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(loaded.air.wings[0].days_in_zone, 3);
    let a = track(&mut w, id, 12);
    let b = track(&mut loaded, id, 12);
    assert_eq!(a, b);
    assert_eq!(a[..3], [32, 39, 46], "days 3, 4, 5 of the bomber curve");
    assert_eq!(aoww_core::sim::world_day::checksum(&w), aoww_core::sim::world_day::checksum(&loaded));
}

/// A synthetic-map scenario through the real daily loop: a bomber wing and a
/// fighter wing change region on day 2.
fn region_change_run(threads: usize) -> (u64, Vec<u8>) {
    rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
        let (mut w, ger, _) = world2();
        // Only the two wings below are under test: the AI would form wings from this reserve.
        w.session.human_country = Some(ger);
        let b = lone(&mut w, ger, AirWingType::StrategicBomber, 100, AirMission::StrategicBombing);
        let mut f = new_wing(&mut w, CountryId(ger), 0, AirWingType::Fighter, 100);
        f.days_in_zone = 0;
        let fid = f.id;
        w.air.wings.push(f);
        w.pools.bombers[ger as usize] = 100;
        w.pools.fighters[ger as usize] = 100;
        let home = w.air.wings[0].target_zone.unwrap();
        let other = (0..w.st.num_air_zones as u16)
            .find(|&z| {
                z != home && air_zone_in_range(&w, AirWingType::Fighter, 0, z) && air_zone_in_range(&w, AirWingType::StrategicBomber, 0, z)
            })
            .unwrap();
        let mut log = Vec::new();
        for day in 0..20 {
            if day == 2 {
                let _ = aoww_core::sim::world_commands::apply_commands(
                    &mut w,
                    &[
                        Command::AirNavy(aoww_core::sim::AirNavyCommand::SetAirMission {
                            owner: CountryId(ger),
                            wing_id: b,
                            mission: AirMission::LogisticsStrike,
                            target_zone: Some(other),
                        }),
                        Command::AirNavy(aoww_core::sim::AirNavyCommand::SetAirMission {
                            owner: CountryId(ger),
                            wing_id: fid,
                            mission: AirMission::Interception,
                            target_zone: Some(other),
                        }),
                    ],
                );
            }
            aoww_core::sim::world_day::step_day(&mut w);
            log.extend(w.air.wings.iter().map(|x| x.mission_efficiency));
        }
        (aoww_core::sim::world_day::checksum(&w), log)
    })
}

#[test]
fn air_efficiency_region_change_run_is_identical_on_one_and_eight_threads() {
    let one = region_change_run(1);
    let eight = region_change_run(8);
    assert_eq!(one, eight);
    // Not a vacuous run: the efficiency really dipped on day 2 and recovered.
    let log = &one.1;
    assert!(log.iter().any(|&e| e <= 20) && log.last() == Some(&100), "{log:?}");
}
