//! Strategic bombers shot down by enemy fighters in `air_combat` (A1), kept
//! after A2b replaced the count proxy by the attribute-driven settlement.
//! Every test builds a synthetic grid world, so none needs the game files.
//!
//! The synthetic data defines no aircraft, so every plane flies the neutral model
//! (attack = defence = agility = speed = 1). Old rule (A1): each enemy fighter
//! group cost `fb * 2 / 100 + 1` bombers (a loss on every engagement) and the
//! bombers never shot back. New rule (A2b, `docs/air.md#air-combat`): the loss is
//! the continuous damage / (defence * 60) of the settlement, dithered to whole
//! planes, and the bombers shoot back. Eligibility, conservation and ordering
//! assertions are unchanged; only the numbers below moved (95 -> 98 bombers,
//! 200 -> 199 fighters, ...) and each is hand-derived in its test.

use aoww_core::sim::AirMission;
use aoww_core::sim::AirWing;
use aoww_core::sim::AirWingType;
use aoww_core::sim::CountryId;
use aoww_core::sim::WarMode;
use aoww_core::sim::WeatherCondition;
use aoww_core::sim::World;
use aoww_core::testkit::scenarios::is_air_base_of;
use aoww_core::testkit::scenarios::reconcile_forces;
use aoww_core::testkit::scenarios::reinforce_wings_and_fleets;
use std::sync::Arc;

const COLS: usize = 12;
const ROWS: usize = 6;

/// Three countries (GER, POL, FRA) on a grid with several air zones.
/// No wars are declared; each test declares the ones it needs.
fn world3() -> (World, [u16; 3]) {
    let mut data = aoww_core::testkit::grid_data(COLS, ROWS, &["GER", "POL", "FRA"], 2, 2);
    data.defines.air_zone_px = 30.0;
    // These exact-loss tests isolate settlement from daily darkness.
    data.defines.air_attack_night_factor = 1.0;
    aoww_core::testkit::full_air_detection(&mut data.defines);
    // These fixtures check sortie, cap and allocation mechanics with hand values in 60s.
    data.defines.air_plane_hp_per_defence = 60.0;
    data.defines.air_wing_experience_min = Default::default();
    data.defines.air_wing_experience_max = Default::default();
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(COLS, ROWS, 0)), &data, WarMode::None, 1.0);
    w.state_grid.weather.fill(WeatherCondition::Clear);
    assert!(w.st.num_air_zones >= 3);
    let tags = [data.tag("GER").unwrap(), data.tag("POL").unwrap(), data.tag("FRA").unwrap()];
    (w, tags)
}

fn wing(id: u32, owner: u16, wing_type: AirWingType, count: u32, zone: Option<u16>, mission: AirMission) -> AirWing {
    AirWing { id, owner, base_state: 0, wing_type, count, target_zone: zone, mission, mission_efficiency: 100, days_in_zone: 90 }
}

fn bomber_sum(w: &World, owner: u16) -> u32 {
    w.air.wings.iter().filter(|x| x.owner == owner && x.wing_type == AirWingType::StrategicBomber).map(|x| x.count).sum()
}

/// GER bombers (`mission`) in zone 1 against POL fighters (`fighter_mission`).
fn duel(bomber_mission: AirMission, fighter_mission: AirMission, bombers: u32, fighters: u32) -> (World, u16, u16) {
    let (mut w, [ger, pol, _]) = world3();
    w.wars.declare(ger, pol);
    w.air.wings = vec![
        wing(1, ger, AirWingType::StrategicBomber, bombers, Some(1), bomber_mission),
        wing(2, pol, AirWingType::Fighter, fighters, Some(1), fighter_mission),
    ];
    w.pools.bombers[ger as usize] = bombers as i32;
    w.pools.fighters[pol as usize] = fighters as i32;
    legal_bases(&mut w);
    aoww_core::testkit::scenarios::air_combat(&mut w);
    (w, ger, pol)
}

#[test]
fn air_interception_both_fighter_missions_hit_both_bomber_missions() {
    for bm in [AirMission::StrategicBombing, AirMission::LogisticsStrike] {
        for fm in [AirMission::AirSuperiority, AirMission::Interception] {
            let (w, ger, pol) = duel(bm, fm, 100, 200);
            // Hand value: 200 fighters * 1 attack * 0.2 * 3 combats / (1 defence * 60) = 2.0 bombers
            // (old rule: 5). The bombers shoot back: 100 * 0.2 * 3 / 60 = 1.0 fighter (old: none).
            assert_eq!(w.pools.bombers[ger as usize], 98, "{bm:?} vs {fm:?}");
            assert_eq!(bomber_sum(&w, ger), 98, "{bm:?} vs {fm:?}");
            assert_eq!(w.pools.fighters[pol as usize], 199);
            assert_eq!(w.air.wings.iter().find(|x| x.owner == pol).unwrap().count, 199);
        }
    }
}

#[test]
fn air_interception_spares_bombers_without_an_effective_interceptor() {
    let m = AirMission::StrategicBombing;
    // Interceptors on a mission that does not fight, or that stand by.
    for fm in [AirMission::CloseAirSupport, AirMission::StrategicBombing, AirMission::None] {
        let (w, ger, _) = duel(m, fm, 100, 200);
        assert_eq!(w.pools.bombers[ger as usize], 100, "fighter mission {fm:?}");
        assert_eq!(bomber_sum(&w, ger), 100);
    }
    // Bombers on a mission that is not bombing.
    for bm in [AirMission::None, AirMission::AirSuperiority, AirMission::Interception, AirMission::CloseAirSupport] {
        let (w, ger, _) = duel(bm, AirMission::AirSuperiority, 100, 200);
        assert_eq!(w.pools.bombers[ger as usize], 100, "bomber mission {bm:?}");
    }
    // Peace, and a bystander at peace with the bombers.
    let (mut w, [ger, pol, fra]) = world3();
    w.air.wings = vec![
        wing(1, ger, AirWingType::StrategicBomber, 100, Some(1), m),
        wing(2, pol, AirWingType::Fighter, 200, Some(1), AirMission::Interception),
        wing(3, fra, AirWingType::Fighter, 200, Some(1), AirMission::AirSuperiority),
    ];
    w.pools.bombers[ger as usize] = 100;
    w.pools.fighters[pol as usize] = 200;
    w.pools.fighters[fra as usize] = 200;
    legal_bases(&mut w);
    aoww_core::testkit::scenarios::air_combat(&mut w);
    assert_eq!(w.pools.bombers[ger as usize], 100, "at peace with everybody");
    // Only POL is at war with GER: FRA, which is not, changes nothing and loses nothing.
    w.wars.declare(ger, pol);
    legal_bases(&mut w);
    aoww_core::testkit::scenarios::air_combat(&mut w);
    assert_eq!(w.pools.bombers[ger as usize], 98);
    assert_eq!(w.pools.fighters[fra as usize], 200);
    // Fighters in another zone or without a target do not intercept.
    for z in [Some(2), None] {
        let (mut w, [ger, pol, _]) = world3();
        w.wars.declare(ger, pol);
        w.air.wings = vec![
            wing(1, ger, AirWingType::StrategicBomber, 100, Some(1), m),
            wing(2, pol, AirWingType::Fighter, 200, z, AirMission::Interception),
        ];
        w.pools.bombers[ger as usize] = 100;
        legal_bases(&mut w);
        aoww_core::testkit::scenarios::air_combat(&mut w);
        assert_eq!(w.pools.bombers[ger as usize], 100, "fighters over {z:?}");
    }
    // Bombers with no target zone are not over anything.
    let (mut w, [ger, pol, _]) = world3();
    w.wars.declare(ger, pol);
    w.air.wings = vec![
        wing(1, ger, AirWingType::StrategicBomber, 100, None, m),
        wing(2, pol, AirWingType::Fighter, 200, Some(1), AirMission::Interception),
    ];
    w.pools.bombers[ger as usize] = 100;
    legal_bases(&mut w);
    aoww_core::testkit::scenarios::air_combat(&mut w);
    assert_eq!(w.pools.bombers[ger as usize], 100);
}

#[test]
fn air_interception_conserves_totals_across_wings_zones_and_reserve() {
    let (mut w, [ger, pol, fra]) = world3();
    w.wars.declare(ger, pol);
    w.wars.declare(ger, fra);
    // GER: 3 bomber wings over zone 1 (3 + 4 + 5), one over zone 2 (50), one
    // CAS wing over zone 1, and 40 bombers in the reserve (total 102).
    w.air.wings = vec![
        wing(1, ger, AirWingType::StrategicBomber, 3, Some(1), AirMission::StrategicBombing),
        wing(2, ger, AirWingType::StrategicBomber, 4, Some(1), AirMission::LogisticsStrike),
        wing(3, ger, AirWingType::StrategicBomber, 5, Some(1), AirMission::StrategicBombing),
        wing(4, ger, AirWingType::StrategicBomber, 50, Some(2), AirMission::StrategicBombing),
        wing(5, ger, AirWingType::CAS, 30, Some(1), AirMission::CloseAirSupport),
        wing(6, pol, AirWingType::Fighter, 400, Some(1), AirMission::AirSuperiority),
        wing(7, fra, AirWingType::Fighter, 400, Some(1), AirMission::Interception),
    ];
    w.pools.bombers[ger as usize] = 102;
    w.pools.cas[ger as usize] = 30;
    w.pools.fighters[pol as usize] = 400;
    w.pools.fighters[fra as usize] = 400;
    legal_bases(&mut w);
    aoww_core::testkit::scenarios::air_combat(&mut w);
    // Each enemy's 400 fighters are capped to 3 per GER plane in the zone (42): 126 shoot, aimed at the
    // 12 bombers and 30 CAS in proportion: per enemy 126 * 0.6 = 75.6 damage -> 0.36 bombers, 0.9 CAS (60 per plane);
    // two enemies: 0.72 bombers (0 or 1 after dithering) and 1.8 CAS (1 or 2).
    let bombers_lost = 102 - w.pools.bombers[ger as usize];
    let cas_lost = 30 - w.pools.cas[ger as usize];
    assert!((0..=1).contains(&bombers_lost), "{bombers_lost}");
    assert!((1..=2).contains(&cas_lost), "{cas_lost}");
    // Totals and wings agree: the zone-1 bomber wings lost exactly what the total lost, in wing order.
    let zone1: u32 = w.air.wings.iter().filter(|x| matches!(x.id, 1..=3)).map(|x| x.count).sum();
    assert_eq!(zone1, 12 - bombers_lost as u32);
    assert_eq!(w.air.wings.iter().find(|x| x.id == 4).unwrap().count, 50, "other zone untouched");
    assert_eq!(aoww_core::sim::air_navy::reserves(&w)[ger as usize].bombers, 40, "the reserve is untouched");
    assert_eq!(w.air.wings.iter().find(|x| x.id == 5).map_or(0, |x| x.count) as i32, w.pools.cas[ger as usize]);
    assert!(w.air.wings.iter().all(|x| x.count > 0), "empty wings are cleared");
    assert!(w.pools.fighters[pol as usize] <= 400 && w.pools.fighters[fra as usize] <= 400);
}

#[test]
fn air_interception_splits_a_loss_over_wings_in_proportion() {
    let (mut w, [ger, pol, _]) = world3();
    w.wars.declare(ger, pol);
    w.air.wings = vec![
        wing(1, ger, AirWingType::StrategicBomber, 1, Some(1), AirMission::StrategicBombing),
        wing(2, ger, AirWingType::StrategicBomber, 200, Some(1), AirMission::LogisticsStrike),
        wing(3, pol, AirWingType::Fighter, 2000, Some(1), AirMission::Interception),
    ];
    w.pools.bombers[ger as usize] = 201;
    legal_bases(&mut w);
    // The hand-derived cap assumes all 2000 fighters can take off.
    for wing in &w.air.wings {
        w.buildings.state_air_base[wing.base_state as usize] = 20;
    }
    aoww_core::testkit::scenarios::air_combat(&mut w);
    // 2000 fighters capped to 3 per bomber (603) fire 603 * 0.6 = 361.8 damage: 6.03 bombers, so 6 or 7 are lost.
    let lost = 201 - w.pools.bombers[ger as usize];
    assert!((6..=7).contains(&lost), "{lost}");
    // Engine rule docs/air.md#air-loss-allocation: the one-plane wing's share
    // (lost/201) rounds to nothing, so the 200-plane wing pays the whole loss.
    assert_eq!(w.air.wings.iter().find(|x| x.id == 1).unwrap().count, 1);
    assert_eq!(w.air.wings.iter().find(|x| x.id == 2).unwrap().count as i32, 200 - lost);
}

#[test]
fn air_interception_leaves_fighter_and_cas_losses_as_before() {
    let (mut w, [ger, pol, _]) = world3();
    w.wars.declare(ger, pol);
    w.air.wings = vec![
        wing(1, ger, AirWingType::Fighter, 200, Some(1), AirMission::AirSuperiority),
        wing(2, pol, AirWingType::Fighter, 200, Some(1), AirMission::AirSuperiority),
    ];
    w.pools.fighters[ger as usize] = 200;
    w.pools.fighters[pol as usize] = 200;
    w.pools.bombers[ger as usize] = 77;
    legal_bases(&mut w);
    aoww_core::testkit::scenarios::air_combat(&mut w);
    // Old: 3% + 1 = 7 each (193). New: 200 * 0.2 * 3 / 60 = 2 each (198).
    assert_eq!((w.pools.fighters[ger as usize], w.pools.fighters[pol as usize]), (198, 198));
    assert_eq!(w.pools.bombers[ger as usize], 77, "no bombers flown, none lost");
}

#[test]
fn air_interception_few_bombers_never_go_negative_and_the_last_one_leaves_its_wing() {
    // One bomber against 1000 fighters: capped to 3 shooters, 0.03 bombers lost a day on average.
    let (mut w, ger, _) = duel(AirMission::StrategicBombing, AirMission::AirSuperiority, 1, 1000);
    let mut days = 0;
    while w.pools.bombers[ger as usize] > 0 && days < 20_000 {
        assert!(w.pools.bombers[ger as usize] >= 0 && bomber_sum(&w, ger) == w.pools.bombers[ger as usize] as u32);
        w.day += 1;
        legal_bases(&mut w);
        aoww_core::testkit::scenarios::air_combat(&mut w);
        days += 1;
    }
    assert_eq!(w.pools.bombers[ger as usize], 0, "the bomber is eventually lost ({days} days)");
    assert!(w.air.wings.iter().all(|x| x.owner != ger), "the emptied wing is removed");
}

#[test]
fn air_interception_losses_stay_down_after_resupply_and_reload() {
    let (mut w, ger, _pol) = duel(AirMission::StrategicBombing, AirMission::Interception, 100, 200);
    assert_eq!((w.pools.bombers[ger as usize], bomber_sum(&w, ger)), (98, 98));
    reinforce_wings_and_fleets(&mut w);
    reconcile_forces(&mut w);
    // Wing size tops up only from the reserve, which is empty: nothing returns.
    assert_eq!((w.pools.bombers[ger as usize], bomber_sum(&w, ger)), (98, 98));
    assert_eq!(aoww_core::sim::air_navy::reserves(&w)[ger as usize].bombers, 0);
    let path = aoww_core::testkit::TempSave::new("save");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let (mut loaded, _) = world3();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(loaded.pools.bombers[ger as usize], 98);
    assert_eq!(bomber_sum(&loaded, ger), 98);
    reconcile_forces(&mut loaded);
    assert_eq!(bomber_sum(&loaded, ger), 98, "nothing destroyed comes back, nothing extra is removed");
}

#[test]
fn air_interception_low_efficiency_wings_are_intercepted_by_their_sortie_planes() {
    // Mission efficiency sets how many planes fly (A2b): 100 bombers at 10% = 10 sortie planes
    // against 200 fighters at 10% = 20. 20 shooters, capped at 3 per bomber (30) so all fire: 12 damage
    // -> 0.4 bombers a day (old rule: a flat 5). The 10 bombers fire back: 0.2 fighters.
    let (mut w, [ger, pol, _]) = world3();
    w.wars.declare(ger, pol);
    let mut b = wing(1, ger, AirWingType::StrategicBomber, 100, Some(1), AirMission::StrategicBombing);
    b.mission_efficiency = 10;
    b.days_in_zone = 0;
    let mut f = wing(2, pol, AirWingType::Fighter, 200, Some(1), AirMission::Interception);
    f.mission_efficiency = 10;
    f.days_in_zone = 0;
    w.air.wings = vec![b, f];
    w.pools.bombers[ger as usize] = 100;
    w.pools.fighters[pol as usize] = 200;
    legal_bases(&mut w);
    aoww_core::testkit::scenarios::air_combat(&mut w);
    assert!((99..=100).contains(&w.pools.bombers[ger as usize]), "{}", w.pools.bombers[ger as usize]);
    assert!((199..=200).contains(&w.pools.fighters[pol as usize]));
    assert_eq!(bomber_sum(&w, ger), w.pools.bombers[ger as usize] as u32, "physical wing and total agree");
}

/// A fixed raid: 3 countries' wings fighting for a week of days via the real
/// daily step, so bombers are shot down by the actual `step_day` ordering.
fn week_of_raids(threads: usize) -> (u64, i32, u32) {
    rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
        let (mut w, [ger, pol, fra]) = world3();
        w.wars.declare(ger, pol);
        w.wars.declare(ger, fra);
        w.air.wings = vec![
            wing(1, ger, AirWingType::StrategicBomber, 120, Some(1), AirMission::StrategicBombing),
            wing(2, ger, AirWingType::StrategicBomber, 60, Some(1), AirMission::LogisticsStrike),
            wing(3, pol, AirWingType::Fighter, 300, Some(1), AirMission::Interception),
            wing(4, fra, AirWingType::Fighter, 150, Some(1), AirMission::AirSuperiority),
        ];
        let bases: Vec<_> = [ger, pol, fra]
            .into_iter()
            .map(|owner| (owner, (0..w.st.states.len()).find(|&s| is_air_base_of(&w, s, CountryId(owner))).unwrap() as u16))
            .collect();
        for wing in &mut w.air.wings {
            wing.base_state = bases.iter().find(|(owner, _)| *owner == wing.owner).unwrap().1;
        }
        assert!(
            w.air.wings.iter().all(|wing| aoww_core::sim::air_operations::air_mission_assessment(&w, wing).sorties > 0),
            "every raid participant must have a legal base and effective sorties"
        );
        w.pools.bombers[ger as usize] = 200;
        w.pools.fighters[pol as usize] = 300;
        w.pools.fighters[fra as usize] = 150;
        for _ in 0..7 {
            aoww_core::sim::world_day::step_day(&mut w);
        }
        (aoww_core::sim::world_day::checksum(&w), w.pools.bombers[ger as usize], bomber_sum(&w, ger))
    })
}

#[test]
fn air_interception_one_and_eight_threads_agree_in_a_real_raid() {
    let one = week_of_raids(1);
    let eight = week_of_raids(8);
    assert_eq!(one, eight);
    assert!(one.1 < 200, "the scenario really lost bombers: {one:?}");
}

/// Moves every wing to an air base of its owner (these fixtures predate base checks in air
/// detection); the planes that fly still come from each wing's own mission efficiency.
fn legal_bases(w: &mut World) {
    let bases: Vec<Option<u16>> = (0..w.st.n_countries as u16)
        .map(|owner| (0..w.st.states.len()).find(|&s| is_air_base_of(w, s, CountryId(owner))).map(|s| s as u16))
        .collect();
    let moves: Vec<(usize, u16)> = w
        .air
        .wings
        .iter()
        .enumerate()
        .filter(|(_, wing)| !is_air_base_of(w, wing.base_state as usize, CountryId(wing.owner)))
        .filter_map(|(i, wing)| Some((i, (*bases.get(wing.owner as usize)?)?)))
        .collect();
    for (i, base) in moves {
        w.air.wings[i].base_state = base;
    }
}
