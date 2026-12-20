//! Range/weather/night integration, command atomicity and visible feedback.
use aoww_core::sim::AirMission;
use aoww_core::sim::AirWingType;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::Division;
use aoww_core::sim::EquipmentType;
use aoww_core::sim::FULL;
use aoww_core::sim::NO_HOP;
use aoww_core::sim::NO_SLOT;
use aoww_core::sim::NONE;
use aoww_core::sim::WarMode;
use aoww_core::sim::WeatherCondition;
use aoww_core::sim::World;
use aoww_core::sim::air_operations::daily_night_fraction;
use aoww_core::sim::air_operations::is_night;
use aoww_core::sim::air_operations::reaches;
use aoww_core::testkit::scenarios::air_combat_hour;
#[cfg(test)]
use aoww_core::testkit::scenarios::air_detection_at;
use aoww_core::testkit::scenarios::air_mission_assessment_at;
use aoww_core::testkit::scenarios::air_mission_base_assessment_with_fuel_at;
use aoww_core::testkit::scenarios::air_owner_contacts;
use aoww_core::testkit::scenarios::air_search_hour;
use aoww_core::testkit::scenarios::air_strike_strength;
use aoww_core::testkit::scenarios::air_strikes_hour;
#[cfg(test)]
use aoww_core::testkit::scenarios::air_zone_coverage;
#[cfg(test)]
use aoww_core::testkit::scenarios::air_zone_in_range;
use aoww_core::testkit::scenarios::aircraft_base_location;
use aoww_core::testkit::scenarios::aircraft_batch_payload;
use aoww_core::testkit::scenarios::aircraft_batch_reaches;
use aoww_core::testkit::scenarios::aircraft_sorties_at;
#[cfg(test)]
use aoww_core::testkit::scenarios::cas_damage_reduction_for_division;
use aoww_core::testkit::scenarios::cas_sorties_at;
use aoww_core::testkit::scenarios::cas_window_sources;
use aoww_core::testkit::scenarios::daily_night_effect;
use aoww_core::testkit::scenarios::fighter_sorties_at;
use aoww_core::testkit::scenarios::is_air_base_of;
use aoww_core::testkit::scenarios::loss_hub_trucks;
use aoww_core::testkit::scenarios::province_weight;
use aoww_core::testkit::scenarios::set_hub_motorization;
use aoww_core::testkit::scenarios::step_air;
use aoww_core::testkit::steps::new_wing;
use aoww_sim_naval_air::AirMissionBlock;
use aoww_sim_naval_air::air_hour_runtime::air_combat_interval;
use aoww_world::DISRUPTION_SCALE;
use std::sync::Arc;

pub(super) fn fixture(range: f32, target: &[u32]) -> World {
    fixture_countries(range, target, &["GER", "POL"])
}
fn fixture_countries(range: f32, target: &[u32], countries: &[&str]) -> World {
    let mut data = aoww_core::testkit::grid_data(12, 6, countries, 2, 2);
    data.defines.naval_range_to_ingame_distance = range / 700.0;
    let mut map = aoww_core::testkit::grid_map(12, 6, 0);
    map.width *= 10;
    for p in &mut map.centroid {
        p.0 *= 10.0;
    }
    data.regions.regions =
        (0..2).map(|id| aoww_core::strategic_regions::Region { id: id + 1, has_land: true, ..Default::default() }).collect();
    data.regions.of_province = vec![0; map.num_provinces()];
    for &p in target {
        data.regions.of_province[p as usize] = 1;
    }
    for p in 1..map.num_provinces() {
        data.regions.regions[data.regions.of_province[p] as usize].provinces.push(p as u32);
    }
    let mut w = aoww_core::sim::new_world(Arc::new(map), &data, WarMode::None, 1.0);
    w.air.wings.clear();
    aoww_core::sim::air_wing_names::reconcile_air_wing_names(&mut w);
    w.state_grid.weather.fill(WeatherCondition::Clear);
    w.pools.fuel.fill(1_000_000);
    w
}

fn deploy(w: &mut World, owner: u16, base: u16, kind: AirWingType, count: u32) -> u32 {
    let mut wing = new_wing(w, CountryId(owner), base, kind, count);
    wing.target_zone = Some(1);
    let id = wing.id;
    w.air.wings.push(wing);
    match kind {
        AirWingType::Fighter => w.pools.fighters[owner as usize] = count as i32,
        AirWingType::CAS => w.pools.cas[owner as usize] = count as i32,
        AirWingType::StrategicBomber => w.pools.bombers[owner as usize] = count as i32,
        AirWingType::Transport => w.pools.transports[owner as usize] = count as i32,
        AirWingType::Scout => w.pools.scouts[owner as usize] = count as i32,
    }
    id
}

#[test]
fn air_zone_index_world_coverage_matches_forward_scan_after_live_mapping_changes() {
    let mut w = fixture(100.0, &[2, 3, 7]);
    fn checked(w: &World) {
        for zone in [0, 1, 2, NONE] {
            let expected = w.st.prov_air_zone.iter().enumerate().filter_map(|(p, &z)| (z == zone).then_some(p)).collect::<Vec<_>>();
            assert_eq!(w.st.prov_air_zone.provinces(zone), expected);
            for kind in [AirWingType::Fighter, AirWingType::CAS, AirWingType::StrategicBomber] {
                for base in 0..w.st.states.len() {
                    let (mut all, mut covered) = (0u64, 0u64);
                    if (zone as usize) < w.st.num_air_zones {
                        for (p, &z) in w.st.prov_air_zone.iter().enumerate() {
                            if z != zone {
                                continue;
                            }
                            let area = province_weight(&w.st, p);
                            all += area;
                            if reaches(&w.st, kind, base as u16, p) {
                                covered += area;
                            }
                        }
                    }
                    let old = if all == 0 { 0.0 } else { covered as f64 / all as f64 };
                    assert_eq!(air_zone_coverage(w, kind, base as u16, zone).to_bits(), old.to_bits());
                }
            }
        }
    }
    checked(&w);
    Arc::make_mut(&mut w.st).prov_air_zone[2] = 0;
    checked(&w);
    Arc::make_mut(&mut w.st).prov_air_zone[3] = NONE;
    checked(&w);
    Arc::make_mut(&mut w.st).num_air_zones = 1;
    checked(&w);
    Arc::make_mut(&mut w.st).num_air_zones = 3;
    checked(&w);
    assert_eq!(w.day, 0);
}

#[test]
fn air_zone_index_warm_current_save_load_is_payload_neutral_at_day_zero() {
    let w = fixture(100.0, &[2, 3, 7]);
    let cold = aoww_core::testkit::world_bytes(&w);
    let checksum = aoww_core::sim::world_day::checksum(&w);
    for zone in [0, 1, NONE] {
        let _ = w.st.prov_air_zone.provinces(zone);
    }
    assert_eq!(aoww_core::testkit::world_bytes(&w), cold);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum);
    let path = aoww_core::testkit::TempSave::new("air-zone-index");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    // A freshly built World supplies its own cold Static, not a clone of the
    // warmed index. Loading keeps the original region mapping from that source.
    let mut loaded = fixture(100.0, &[2, 3, 7]);
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    for zone in [0, 1, NONE] {
        let old = loaded.st.prov_air_zone.iter().enumerate().filter_map(|(p, &z)| (z == zone).then_some(p)).collect::<Vec<_>>();
        assert_eq!(loaded.st.prov_air_zone.provinces(zone), old);
        assert_eq!(
            air_zone_coverage(&loaded, AirWingType::CAS, 0, zone).to_bits(),
            air_zone_coverage(&w, AirWingType::CAS, 0, zone).to_bits()
        );
    }
    assert_eq!(aoww_core::testkit::world_bytes(&loaded), cold);
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), checksum);
    assert_eq!(loaded.day, 0);
}

/// A1/A4: step_air refreshes assessment only. Settle the first genuinely due
/// attack window through search, air combat and strikes, without land/day AI.
fn next_actual_strike(w: &mut World) {
    let start = w.air.hour_runtime.last_search_hour.unwrap_or(w.day as u64 * 24);
    w.event_queue.script_military_hour = Some(start);
    air_search_hour(w, start);
    let due = w
        .air
        .hour_runtime
        .wings
        .iter()
        .filter(|r| r.mission != AirMission::None)
        .map(|r| r.next_strike)
        .min()
        .expect("fixture has an active strike");
    assert!(due >= start && due - start <= 24, "bounded actual mission deadline");
    for hour in start + 1..=due {
        w.day = (hour / 24) as u32;
        w.event_queue.script_military_hour = Some(hour);
        air_search_hour(w, hour);
        air_combat_hour(w, hour);
        air_strikes_hour(w, hour);
    }
}

/// Preserve the old one-day integer damage oracle using three real eight-hour
/// windows. Fractional building HP from the first window is not a lost level.
fn actual_strike_day(w: &mut World) {
    let start = w.air.hour_runtime.last_search_hour.unwrap_or(w.day as u64 * 24);
    for _ in 0..3 {
        next_actual_strike(w);
    }
    assert_eq!(w.air.hour_runtime.last_strike_hour, Some(start + 24));
}

#[test]
fn air_operations_local_hour_boundaries_wrap_without_seasonal_claims() {
    let w = fixture(100.0, &[2, 3]);
    // Province 1 is x=50 on a 1200px map: local time is UTC + 1.
    for (utc, dark) in [(4, true), (5, false), (16, false), (17, true), (23, true), (24, true), (29, false)] {
        assert_eq!(is_night(&w.st.map, 1, utc), dark, "UTC {utc}");
    }
    for p in [1, 2, 3, 12] {
        assert_eq!(daily_night_fraction(&w.st.map, p), 0.5);
    }
    assert!((daily_night_effect(0.1, 0.5) - 0.55).abs() < 1e-6);
}

/// The selective batch shares one cache over the wings it assesses (base crowding totals and
/// zone reach) and must give each selected wing its single `air_mission_assessment` bit for bit:
/// shared and separate bases, a Transport, both sides, before and after today's flights.
#[test]
fn air_mission_batch_where_matches_each_single_assessment_bit_for_bit() {
    use aoww_core::sim::air_operations::AirMissionAssessment;
    use aoww_core::sim::air_operations::air_mission_assessment;
    use aoww_core::testkit::scenarios::air_mission_assessment_batch_where;
    let mut w = fixture(300.0, &[2, 3]);
    deploy(&mut w, 0, 0, AirWingType::CAS, 400);
    deploy(&mut w, 0, 0, AirWingType::Fighter, 600);
    deploy(&mut w, 0, 1, AirWingType::Transport, 50);
    deploy(&mut w, 1, 13, AirWingType::Fighter, 120);
    deploy(&mut w, 1, 13, AirWingType::StrategicBomber, 80);
    w.air.hour_runtime.hour = Some(u64::from(w.day) * 24 + 10);
    let bits = |a: &AirMissionAssessment| {
        (
            a.blocked,
            a.coverage.to_bits(),
            a.weather.to_bits(),
            a.night_fraction.to_bits(),
            a.night_effect.to_bits(),
            a.efficiency,
            a.sorties,
        )
    };
    let check = |w: &World| {
        for every in [1, 2] {
            let selected = |id: u32| every == 1 || id.is_multiple_of(2);
            let batch = air_mission_assessment_batch_where(w, |wing| selected(wing.id));
            assert_eq!(batch.len(), w.air.wings.len());
            for (wing, got) in w.air.wings.iter().zip(&batch) {
                let want = selected(wing.id).then(|| bits(&air_mission_assessment(w, wing)));
                assert_eq!(got.as_ref().map(bits), want, "wing {} ({:?}), every {every}", wing.id, wing.wing_type);
            }
        }
    };
    check(&w);
    step_air(&mut w);
    assert!(w.air.wing_flights.iter().any(|r| r.last_day == Some(w.day)), "today's flight records exist");
    check(&w);
}

/// The airport fuel request projection shares one batch cache over every wing it assesses and
/// must give each its single `air_mission_base_assessment` bit for bit: shared and separate
/// bases, a Transport, both sides, with no current hour, at an hour, and after today's flights.
#[test]
fn air_mission_base_assessment_cached_matches_each_single_base_assessment_bit_for_bit() {
    use aoww_core::sim::air_operations::AirMissionAssessment;
    use aoww_core::testkit::scenarios::air_mission_base_assessment;
    use aoww_core::testkit::scenarios::air_mission_base_assessment_cached;
    use aoww_core::testkit::scenarios::air_mission_batch_cache;
    let mut w = fixture(300.0, &[2, 3]);
    deploy(&mut w, 0, 0, AirWingType::CAS, 400);
    deploy(&mut w, 0, 0, AirWingType::CAS, 200);
    deploy(&mut w, 0, 0, AirWingType::Fighter, 600);
    deploy(&mut w, 0, 1, AirWingType::Transport, 50);
    deploy(&mut w, 1, 13, AirWingType::Fighter, 120);
    deploy(&mut w, 1, 13, AirWingType::StrategicBomber, 80);
    // deploy() sets the pool to the last wing's count; both CAS wings are held.
    w.pools.cas[0] = 600;
    let bits = |a: &AirMissionAssessment| {
        (
            a.blocked,
            a.coverage.to_bits(),
            a.weather.to_bits(),
            a.night_fraction.to_bits(),
            a.night_effect.to_bits(),
            a.efficiency,
            a.sorties,
        )
    };
    let check = |w: &World| {
        let mut cache = air_mission_batch_cache(w);
        for wing in &w.air.wings {
            let got = bits(&air_mission_base_assessment_cached(w, wing, &mut cache));
            assert_eq!(got, bits(&air_mission_base_assessment(w, wing)), "wing {} ({:?})", wing.id, wing.wing_type);
        }
    };
    w.air.hour_runtime.hour = None;
    check(&w);
    w.air.hour_runtime.hour = Some(u64::from(w.day) * 24 + 10);
    check(&w);
    step_air(&mut w);
    check(&w);
}

/// Crowding from precomputed base totals (`Ready`, and `Lazy` built on first use)
/// equals the per-wing scan (`Scan`) to the bit for every wing: shared and
/// separate bases, a Transport, a training wing, both sides, before and after
/// today's flights. The cached assessments of training wings rely on it.
#[test]
fn base_plane_totals_give_each_wing_its_scanned_crowding_bit_for_bit() {
    use aoww_core::sim::air_operations::AirMissionAssessment;
    use aoww_core::sim::carrier_aircraft::BasePlaneTotals;
    use aoww_core::sim::carrier_aircraft::air_base_plane_totals;
    use aoww_core::testkit::scenarios::air_mission_assessment_cached_for_test;
    use aoww_core::testkit::scenarios::air_mission_batch_cache;
    use aoww_core::testkit::scenarios::aircraft_base_crowding_with_totals;
    let mut w = fixture(300.0, &[2, 3]);
    deploy(&mut w, 0, 0, AirWingType::CAS, 400);
    deploy(&mut w, 0, 0, AirWingType::CAS, 200);
    deploy(&mut w, 0, 0, AirWingType::Fighter, 600);
    deploy(&mut w, 0, 1, AirWingType::Transport, 50);
    deploy(&mut w, 1, 13, AirWingType::Fighter, 120);
    let training = deploy(&mut w, 1, 13, AirWingType::StrategicBomber, 80);
    w.pools.cas[0] = 600;
    if let Some(wing) = w.air.wings.iter_mut().find(|wing| wing.id == training) {
        wing.mission = AirMission::Training;
    }
    let bits = |a: &AirMissionAssessment| (a.blocked, a.coverage.to_bits(), a.weather.to_bits(), a.efficiency, a.sorties);
    let check = |w: &World| {
        let totals = air_base_plane_totals(w);
        let lazy = std::sync::OnceLock::new();
        for wing in &w.air.wings {
            let scan = aircraft_base_crowding_with_totals(w, wing, BasePlaneTotals::Scan).to_bits();
            assert_eq!(scan, aircraft_base_crowding_with_totals(w, wing, BasePlaneTotals::Ready(&totals)).to_bits(), "wing {}", wing.id);
            assert_eq!(scan, aircraft_base_crowding_with_totals(w, wing, BasePlaneTotals::Lazy(&lazy)).to_bits(), "wing {}", wing.id);
        }
        let mut cache = air_mission_batch_cache(w);
        for wing in &w.air.wings {
            let hour = w.air.hour_runtime.hour.unwrap_or(u64::from(w.day) * 24);
            assert_eq!(
                bits(&air_mission_assessment_cached_for_test(w, wing, hour, &mut cache)),
                bits(&air_mission_assessment_at(w, wing, hour)),
                "wing {} ({:?})",
                wing.id,
                wing.mission
            );
        }
    };
    w.air.hour_runtime.hour = Some(u64::from(w.day) * 24 + 10);
    check(&w);
    step_air(&mut w);
    check(&w);
}

#[test]
fn wing_slot_and_carrier_lookup_keep_identity_across_reorder_and_landing() {
    use aoww_sim_naval_air::air_operations::owned_wing_slot;
    use aoww_sim_naval_air::carrier_aircraft::{CarrierAirWing, carrier_air_wing_ship};
    let mut w = fixture(300.0, &[2, 3]);
    for i in 0..37 {
        let id = deploy(&mut w, i % 2, 0, AirWingType::Fighter, 12);
        if i % 3 != 0 {
            w.naval.carrier_air_wings.push(CarrierAirWing { wing: id, ship: (i % 2 == 0).then_some(u64::from(i)), ..Default::default() });
        }
    }
    for _ in 0..2 {
        for (index, wing) in w.air.wings.iter().enumerate() {
            assert_eq!(owned_wing_slot(&w, CountryId(wing.owner), wing.id), Some(index));
            assert_eq!(owned_wing_slot(&w, CountryId(1 - wing.owner), wing.id), None);
            let expected = w.naval.carrier_air_wings.iter().find(|row| row.wing == wing.id).and_then(|row| row.ship);
            assert_eq!(carrier_air_wing_ship(&w, wing.id), expected);
        }
        assert!(owned_wing_slot(&w, CountryId(0), u32::MAX).is_none());
        w.air.wings.reverse();
    }
}

#[test]
fn parallel_hourly_assessment_matches_individual_flights_after_funding_and_weather_changes() {
    use aoww_core::testkit::scenarios::air_mission_assessment_batch_at;
    use aoww_sim_naval_air::AirMissionAssessment;
    let mut w = fixture(300.0, &[2, 3, 7]);
    for i in 0..165 {
        let id = deploy(&mut w, 0, 0, AirWingType::Fighter, 3);
        let wing = w.air.wings.iter_mut().find(|r| r.id == id).unwrap();
        wing.mission = match i % 11 {
            0 => AirMission::Training,
            1 => AirMission::None,
            _ => AirMission::AirSuperiority,
        };
    }
    w.pools.fighters[0] = 495;
    w.pools.fuel[0] = 1;
    w.air.wings.rotate_left(33);
    let bits = |a: &AirMissionAssessment| {
        (
            a.blocked,
            a.coverage.to_bits(),
            a.weather.to_bits(),
            a.night_fraction.to_bits(),
            a.night_effect.to_bits(),
            a.efficiency,
            a.sorties,
        )
    };
    let run = |mut w: World, n| {
        rayon::ThreadPoolBuilder::new().num_threads(n).build().unwrap().install(|| {
            for hour in [1, 13] {
                w.state_grid.weather[2] = if hour == 1 { WeatherCondition::MonsoonRain } else { WeatherCondition::DeepSnow };
                air_search_hour(&mut w, hour);
                let batch = air_mission_assessment_batch_at(&w, hour);
                assert_eq!(batch.len(), w.air.wings.len());
                for (wing, got) in w.air.wings.iter().zip(&batch) {
                    assert_eq!(bits(got), bits(&air_mission_assessment_at(&w, wing, hour)), "hour {hour} wing {}", wing.id);
                }
            }
            assert!(w.air.wing_flights.len() >= 128);
            (w.air.wing_flights, w.pools.fuel, w.air.wings, w.air.hour_runtime.windows)
        })
    };
    assert_eq!(run(w.clone(), 1), run(w.clone(), 8));
    // Reuse the same model across multiple physical bases and counts.
    for (i, wing) in w.air.wings.iter_mut().enumerate() {
        if i % 3 == 1 {
            wing.base_state = 1;
        }
        if i % 5 == 0 {
            wing.count = 2;
        }
    }
    w.pools.fighters[0] = w.air.wings.iter().filter(|wing| wing.owner == 0).map(|wing| wing.count as i32).sum();
    assert_eq!(run(w.clone(), 1), run(w, 8));
}

#[test]
fn air_operations_partial_coverage_weather_and_fuel_scale_sorties_once() {
    let mut w = fixture(100.0, &[2, 3]);
    deploy(&mut w, 0, 0, AirWingType::CAS, 400);
    assert_eq!(air_zone_coverage(&w, AirWingType::CAS, 0, 1), 0.5);
    assert!(reaches(&w.st, AirWingType::CAS, 0, 2), "inclusive range boundary");
    assert!(!reaches(&w.st, AirWingType::CAS, 0, 3));
    w.state_grid.weather[2] = WeatherCondition::MonsoonRain;
    w.state_grid.weather[3] = WeatherCondition::DeepSnow; // uncovered weather does not count
    w.pools.fuel[0] = 0;
    let a = aoww_core::sim::air_operations::air_mission_assessment(&w, &w.air.wings[0]);
    assert_eq!(a.efficiency, 9, "100% x .25 fuel x .5 coverage x .7 rain = 8.75%");
    assert_eq!(a.sorties, 36);
    assert_eq!(a.blocked, None);
    step_air(&mut w);
    assert_eq!(w.war.zones.cas[1][0], 36);
    assert_eq!(cas_sorties_at(&w.st, &w.air.wings, 2, CountryId(0), 9), 36.0, "day: fuel/weather applied once");
    assert!((cas_sorties_at(&w.st, &w.air.wings, 2, CountryId(0), 17) - 3.6).abs() < 0.0001);
    assert_eq!(cas_sorties_at(&w.st, &w.air.wings, 3, CountryId(0), 9), 0.0, "same region, unreachable province");
    assert_eq!(w.air.wings[0].count, 400, "readiness does not destroy planes");
}

fn battle_damage(mut w: World, province: usize, hour: u32) -> i64 {
    battle_damage_with_window(&mut w, province, hour, false).0
}

fn battle_damage_with_window(w: &mut World, province: usize, hour: u32, actual_window: bool) -> (i64, f64) {
    use aoww_core::testkit::scenarios::battle_one;
    use aoww_sim_land::combat::BattleView;
    use aoww_sim_land::combat::View;
    use aoww_sim_land::combat::index_divisions;
    w.wars.declare(0, 1);
    if actual_window {
        assert_eq!(hour, 8);
        for h in 0..=hour as u64 {
            w.event_queue.script_military_hour = Some(h);
            air_search_hour(w, h);
            air_combat_hour(w, h);
            air_strikes_hour(w, h);
        }
        assert_eq!(w.air.hour_runtime.last_combat_hour, Some(hour as u64));
    }
    w.controller[province] = aoww_types::CountryId(1);
    let q = w.st.map.neighbors(province).iter().copied().find(|&q| w.controller[q as usize] == 0).unwrap();
    w.divisions = vec![Division {
        id: 10,
        owner: aoww_types::CountryId(1),
        loc: province as u32,
        strength: FULL / 3,
        org: FULL,
        next: NO_HOP,
        order: NO_HOP,
        front: aoww_types::CountryId(NONE),
        army: NONE,
        ..Default::default()
    }];
    for id in 11..14 {
        w.divisions.push(Division {
            id,
            owner: aoww_types::CountryId(0),
            loc: q,
            strength: FULL,
            org: FULL,
            next: province as u32,
            order: NO_HOP,
            front: aoww_types::CountryId(NONE),
            army: NONE,
            ..Default::default()
        });
    }
    let n = w.st.map.num_provinces();
    let zero_n = vec![0; n];
    let view = View {
        st: &w.st,
        wars: &w.wars,
        controller: &w.controller,
        prov_def: &zero_n,
        soft_attack: &w.research.tech_soft_attack,
        defense: &w.research.tech_defense,

        cas: &w.pools.cas,

        weather: &w.state_grid.weather,
        land_forts: &w.buildings.land_forts,
        coastal_forts: &w.buildings.coastal_forts,
        prov_entrench: &w.combat.prov_entrench,
        zone_air_superiority: &[],

        air_wings: &w.air.wings,
    };
    let mut start = vec![0; n + 1];
    let mut list = vec![0; w.divisions.len()];
    let mut fill = vec![0; n + 1];
    index_divisions(&w.divisions, &mut start, &mut list, &mut fill);
    let mut org = vec![0; w.divisions.len()];
    let mut strength = vec![0; w.divisions.len()];
    let named = aoww_core::testkit::scenarios::named_division_combat(w);
    let cas_requests = std::cell::RefCell::new(Vec::new());
    let cas_sources = actual_window.then(|| cas_window_sources(w, &[province as u32], hour));
    let bt = BattleView {
        peace_credit: None,
        intel_credit: None,
        targeted_combat: &[],
        extras: aoww_sim_land::combat::CombatExtras { cas_requests: actual_window.then_some(&cas_requests), ..Default::default() },
        active_ciphers: &[],
        paradrops: &[],
        day: 0,
        landings: &[],
        hour,
        divisions: &w.divisions,
        div_start: &start,
        div_list: &list,
        tc: &w.countries.template_combat,
        named_combat: &named,
        orders: &w.combat.order_fields,
        dmg_org: aoww_core::testkit::scenarios::atomic_i32(&mut org),
        dmg_str: aoww_core::testkit::scenarios::atomic_i32(&mut strength),
        reserve: None,
    };
    battle_one(&view, &bt, province, 0);
    let mut allocated = 0.0;
    if let Some(sources) = cas_sources {
        let receipts =
            aoww_sim_land::combat::cas::settle_cas_requests(&sources, &mut cas_requests.into_inner(), &w.st.defines.bombing, hour);
        for receipt in receipts {
            org[receipt.target_index] += receipt.org_micro;
            allocated += receipt.allocated.iter().map(|a| a.planes).sum::<f64>();
        }
    }
    (org[0] as i64, allocated)
}

#[test]
fn air_operations_actual_land_damage_uses_reachable_cas_and_never_national_fallback() {
    let mut w = fixture(100.0, &[2, 3]);
    deploy(&mut w, 0, 0, AirWingType::CAS, 400);
    step_air(&mut w);
    let mut reserve_only = w.clone();
    reserve_only.air.wings.clear();
    let mut no_planes = reserve_only.clone();
    no_planes.pools.cas[0] = 0;
    assert_eq!(battle_damage(reserve_only.clone(), 2, 9), battle_damage(no_planes, 2, 9), "reserve planes cannot support combat");
    let day = battle_damage(w.clone(), 2, 9);
    let night = battle_damage(w.clone(), 2, 17);
    let idle = battle_damage(reserve_only.clone(), 2, 9);
    assert!(day > night && night > idle, "actual damage day={day}, night={night}, idle={idle}");
    assert_eq!(battle_damage(w.clone(), 3, 9), battle_damage(reserve_only, 3, 9), "unreachable province has no CAS benefit");
    w.air.wings[0].mission = AirMission::None;
    assert_eq!(battle_damage(w, 2, 9), idle, "cancelled CAS cannot damage despite cached efficiency");
}

#[test]
fn air_operations_unreachable_enemy_fighters_do_not_suppress_actual_cas_damage() {
    let mut w = fixture(120.0, &[2, 3]);
    w.wars.declare(0, 1);
    aoww_core::testkit::full_air_detection(Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines));
    deploy(&mut w, 0, 0, AirWingType::CAS, 400);
    // POL has a far base (x350,y5) and a near base (x50,y35).
    // Its far fighters reach province 3 in the assigned region, but not 2.
    for state in [1, 4] {
        for &p in &w.st.states[state].provinces {
            w.controller[p as usize] = aoww_types::CountryId(1);
        }
    }
    let fighter = deploy(&mut w, 1, 1, AirWingType::Fighter, 400);
    step_air(&mut w);
    assert!(aoww_core::sim::air_operations::air_mission_assessment(&w, &w.air.wings[1]).sorties > 0);
    assert_eq!(fighter_sorties_at(&w.st, &w.air.wings, 2, CountryId(1)), 0);
    assert!(fighter_sorties_at(&w.st, &w.air.wings, 3, CountryId(1)) > 0);
    let mut no_fighters = w.clone();
    no_fighters.air.wings.retain(|a| a.id != fighter);
    no_fighters.pools.fighters[1] = 0;
    step_air(&mut no_fighters);
    let (far_damage, far_planes) = battle_damage_with_window(&mut w.clone(), 2, 8, true);
    let (unopposed_damage, unopposed_planes) = battle_damage_with_window(&mut no_fighters, 2, 8, true);
    assert!(unopposed_planes > 0.0, "positive oracle: an actual CAS allocation reaches the battle");
    assert_eq!(far_planes, unopposed_planes, "disjoint same-region fighter footprint cannot interrupt accepted CAS sorties");
    assert_eq!(far_damage, unopposed_damage, "disjoint same-region fighter footprint cannot suppress actual CAS damage");
    let enemy = w.air.wings.iter_mut().find(|a| a.id == fighter).unwrap();
    enemy.base_state = 4;
    step_air(&mut w);
    assert!(fighter_sorties_at(&w.st, &w.air.wings, 2, CountryId(1)) > 0);
    let (near_damage, near_planes) = battle_damage_with_window(&mut w, 2, 8, true);
    assert!(near_planes < unopposed_planes, "reachable fighters interrupt the actual CAS allocation");
    assert!(near_damage < far_damage, "reachable enemy sorties must actually reduce CAS defender damage");
}

#[test]
fn air_operations_disjoint_third_owner_has_no_combat_loss_or_growth() {
    let mut w = fixture_countries(120.0, &[2, 3], &["GER", "POL", "FRA"]);
    for (state, owner) in [(1, 2), (4, 1)] {
        for &p in &w.st.states[state].provinces {
            w.controller[p as usize] = aoww_types::CountryId(owner);
        }
    }
    deploy(&mut w, 0, 0, AirWingType::CAS, 400);
    deploy(&mut w, 1, 4, AirWingType::Fighter, 400);
    let isolated = deploy(&mut w, 2, 1, AirWingType::Fighter, 400);
    for (a, b) in [(0, 1), (0, 2), (1, 2)] {
        w.wars.declare(a, b);
    }
    aoww_core::testkit::full_air_detection(Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines));
    step_air(&mut w);
    let contacts = air_owner_contacts(&w);
    assert!(contacts.allows(1, 0, 1));
    assert!(!contacts.allows(1, 0, 2) && !contacts.allows(1, 1, 2));
    let before = w.pools.fighters[2];
    for h in 0..=8 {
        w.event_queue.script_military_hour = Some(h);
        air_search_hour(&mut w, h);
        air_combat_hour(&mut w, h);
        air_strikes_hour(&mut w, h);
    }
    assert!(
        w.air.wings.iter().filter(|a| a.owner != 2).any(|a| aoww_core::sim::air_training::air_wing_xp(&w, a.id) > 0.0),
        "positive contact issues actual combat XP"
    );
    assert_eq!(w.pools.fighters[2], before);
    assert_eq!(aoww_core::sim::air_training::air_wing_xp(&w, isolated), 0.0);
    assert_eq!(w.air.wing_flights.iter().find(|r| r.wing == isolated).unwrap().combat_day, None);
}

#[test]
fn air_operations_strike_overlap_cannot_borrow_a_disjoint_interceptor() {
    let mut w = fixture(120.0, &[2, 3]);
    for (state, owner) in [(1, 0), (4, 1)] {
        for &p in &w.st.states[state].provinces {
            w.controller[p as usize] = aoww_types::CountryId(owner);
        }
    }
    deploy(&mut w, 0, 0, AirWingType::CAS, 100);
    let interceptor = deploy(&mut w, 0, 1, AirWingType::Fighter, 100);
    deploy(&mut w, 1, 4, AirWingType::CAS, 100);
    w.air.wings.iter_mut().find(|a| a.id == interceptor).unwrap().mission = AirMission::Interception;
    w.wars.declare(0, 1);
    step_air(&mut w);
    assert!(aircraft_sorties_at(&w, &w.air.wings[0], 2) > 0);
    assert!(aircraft_sorties_at(&w, &w.air.wings[2], 2) > 0);
    assert_eq!(aircraft_sorties_at(&w, &w.air.wings[1], 2), 0);
    assert!(aircraft_sorties_at(&w, &w.air.wings[1], 3) > 0);
    let isolated = air_owner_contacts(&w);
    assert!(!isolated.allows(1, 0, 1));
    assert!(!isolated.participates(1, CountryId(0)) && !isolated.participates(1, CountryId(1)));
    let before = (w.pools.fighters.clone(), w.pools.cas.clone());
    aoww_core::testkit::scenarios::air_combat(&mut w);
    assert_eq!((w.pools.fighters.clone(), w.pools.cas.clone()), before);
    assert_eq!(aoww_core::sim::air_training::air_wing_xp(&w, interceptor), 0.0);
    // Moving the actual interceptor into the strike footprint restores contact.
    w.air.wings[1].base_state = 0;
    w.air.wings[1].days_in_zone = 90;
    step_air(&mut w);
    assert!(aircraft_sorties_at(&w, &w.air.wings[1], 2) > 0);
    assert!(air_owner_contacts(&w).allows(1, 0, 1));
}

#[test]
fn parallel_air_contacts_and_settlement_preserve_split_fighter_coverage() {
    let mut world = fixture(120.0, &[2, 3]);
    for (state, owner) in [(1, 0), (4, 1)] {
        for &p in &world.st.states[state].provinces {
            world.controller[p as usize] = CountryId(owner);
        }
    }
    world.wars.declare(0, 1);
    for base in [0, 1, 4] {
        world.buildings.state_air_base[base] = 10;
    }
    // Place separate roles in separate chunks. An allied strike footprint
    // alone cannot make its owner's out-of-range fighters participate.
    for (owner, base, kind) in [(0, 0, AirWingType::CAS), (1, 4, AirWingType::CAS), (0, 1, AirWingType::Fighter)] {
        for _ in 0..64 {
            let id = deploy(&mut world, owner, base, kind, 20);
            if kind == AirWingType::Fighter {
                world.air.wings.iter_mut().find(|w| w.id == id).unwrap().mission = AirMission::Interception;
            }
        }
    }
    world.pools.cas[0] = 1280;
    world.pools.cas[1] = 1280;
    world.pools.fighters[0] = 1280;
    let run = |threads| {
        rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
            let mut w = world.clone();
            step_air(&mut w);
            assert!(aircraft_sorties_at(&w, &w.air.wings[0], 2) > 0);
            assert!(aircraft_sorties_at(&w, &w.air.wings[64], 2) > 0);
            assert!(aircraft_sorties_at(&w, &w.air.wings[191], 3) > 0);
            assert!(!air_owner_contacts(&w).allows(1, 0, 1));
            // Only the last chunk supplies the missing fighter overlap.
            let wing = w.air.wings.last_mut().unwrap();
            wing.base_state = 0;
            wing.days_in_zone = 90;
            step_air(&mut w);
            assert!(aircraft_sorties_at(&w, &w.air.wings[191], 2) > 0);
            let contacts = air_owner_contacts(&w);
            assert!(contacts.allows(1, 0, 1));
            let reach = [contacts.reach(1, CountryId(0), 1).to_bits(), contacts.reach(1, CountryId(1), 0).to_bits()];
            aoww_core::testkit::scenarios::air_combat(&mut w);
            (reach, aoww_core::testkit::world_bytes(&w))
        })
    };
    assert_eq!(run(1), run(8));
}

#[test]
fn air_operations_coverage_uses_area_and_wraps_the_map() {
    let mut w = fixture(100.0, &[2, 3]);
    // Build another fixture with unequal areas before World owns the map.
    let mut data = aoww_core::testkit::grid_data(12, 6, &["GER", "POL"], 2, 2);
    data.defines.naval_range_to_ingame_distance = 100.0 / 700.0;
    let mut map = aoww_core::testkit::grid_map(12, 6, 0);
    map.width *= 10;
    for p in &mut map.centroid {
        p.0 *= 10.0;
    }
    map.pixel_count[2] = 100;
    map.pixel_count[3] = 300;
    data.regions = aoww_core::strategic_regions::RegionData {
        regions: vec![Default::default(), Default::default()],
        of_province: (0..map.num_provinces()).map(|p| if p == 2 || p == 3 { 1 } else { 0 }).collect(),
        ..Default::default()
    };
    let weighted = aoww_core::sim::new_world(Arc::new(map), &data, WarMode::None, 1.0);
    assert_eq!(air_zone_coverage(&weighted, AirWingType::Fighter, 0, 1), 0.25);
    assert!(reaches(&w.st, AirWingType::Fighter, 0, 12), "x=1150 is 100px across the seam from x=50");
    assert!(!air_zone_in_range(&w, AirWingType::Fighter, u16::MAX, 1));
    assert!(!air_zone_in_range(&w, AirWingType::Fighter, 0, u16::MAX));
    deploy(&mut w, 0, 0, AirWingType::Fighter, 100);
}

#[test]
fn air_operations_rejected_repeated_cancelled_and_rebased_orders_are_consistent() {
    let mut w = fixture(100.0, &[2, 3]);
    let id = deploy(&mut w, 0, 0, AirWingType::CAS, 400);
    step_air(&mut w);
    let order = Command::AirNavy(aoww_core::sim::AirNavyCommand::SetAirMission {
        owner: CountryId(0),
        wing_id: id,
        mission: AirMission::CloseAirSupport,
        target_zone: Some(1),
    });
    let before = aoww_core::sim::world_day::checksum(&w);
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[order.clone(), order.clone()]);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "duplicate mission orders preserve recovery and state");
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::AirNavy(aoww_core::sim::AirNavyCommand::SetAirMission {
            owner: CountryId(0),
            wing_id: id,
            mission: AirMission::StrategicBombing,
            target_zone: Some(1),
        })],
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "wrong role rejected atomically");
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::AirNavy(aoww_core::sim::AirNavyCommand::SetAirMission {
            owner: CountryId(0),
            wing_id: id,
            mission: AirMission::None,
            target_zone: None,
        })],
    );
    assert_eq!(w.air.wings[0].mission_efficiency, 0);
    assert_eq!(cas_sorties_at(&w.st, &w.air.wings, 2, CountryId(0), 9), 0.0);
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[order]);
    assert!(w.air.wings[0].mission_efficiency > 0);
    // GER's state 5 capital is x350,y35, beyond the assigned target region.
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::AirNavy(aoww_core::sim::AirNavyCommand::RebaseAirWing { owner: CountryId(0), wing_id: id, new_base_state: 5 })],
    );
    assert_eq!(w.air.wings[0].base_state, 5);
    assert_eq!(aoww_core::sim::air_operations::air_mission_assessment(&w, &w.air.wings[0]).blocked, Some(AirMissionBlock::OutOfRange));
    assert_eq!(w.air.wings[0].mission_efficiency, 0);
    let before = aoww_core::sim::world_day::checksum(&w);
    // An old assigned target is revalidated, including implicit target reuse.
    for target in [Some(1), None] {
        let _ = aoww_core::sim::world_commands::apply_commands(
            &mut w,
            &[Command::AirNavy(aoww_core::sim::AirNavyCommand::SetAirMission {
                owner: CountryId(0),
                wing_id: id,
                mission: AirMission::CloseAirSupport,
                target_zone: target,
            })],
        );
        assert_eq!(before, aoww_core::sim::world_day::checksum(&w));
    }
    let days = w.air.wings[0].days_in_zone;
    step_air(&mut w);
    assert_eq!(w.air.wings[0].days_in_zone, days, "blocked mission does not recover");
    assert_eq!(w.war.zones.cas[1][0], 0);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::AirNavy(aoww_core::sim::AirNavyCommand::RebaseAirWing { owner: CountryId(0), wing_id: id, new_base_state: 0 })],
    );
    step_air(&mut w);
    assert!(w.war.zones.cas[1][0] > 0, "return to a valid base resumes the mission");
}

#[test]
fn air_operations_legacy_out_of_range_assignment_is_visible_and_inert() {
    let mut w = fixture(100.0, &[7]);
    deploy(&mut w, 0, 0, AirWingType::Fighter, 400);
    assert_eq!(aoww_core::sim::air_operations::air_mission_assessment(&w, &w.air.wings[0]).blocked, Some(AirMissionBlock::OutOfRange));
    step_air(&mut w);
    assert_eq!(w.air.wings[0].mission_efficiency, 0);
    assert_eq!(w.war.zones.air_superiority[1], None);
    assert_eq!(aoww_core::sim::air_operations::air_mission_assessment(&w, &w.air.wings[0]).sorties, 0);
    w.buildings.state_air_base[0] = 0;
    assert_eq!(aoww_core::sim::air_operations::air_mission_assessment(&w, &w.air.wings[0]).blocked, Some(AirMissionBlock::InvalidBase));
}

#[test]
fn air_operations_night_reduces_real_daily_air_combat_damage() {
    let mut w = fixture(1000.0, &[2]);
    deploy(&mut w, 0, 0, AirWingType::Fighter, 1000);
    deploy(&mut w, 1, 2, AirWingType::Fighter, 1000);
    w.wars.declare(0, 1);
    // This measures night in combat, not detection: every plane is detected.
    aoww_core::testkit::full_air_detection(Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines));
    step_air(&mut w);
    // Expected daily losses of each side: damage · 0.01 / defence over the day's combats. The fresh wings fly
    // with green pilots, whose attack malus cuts their attack and whose night penalty deepens the night cut.
    // With the default defines (attack 1, defence 1, damage stats ×0.2, 24 / (2 · 4) = 3 combats, half the day
    // dark at night factor 0.5, green −15 % attack and +15 % night penalty) that is
    // 1000 · 0.85 · (1 − 0.5 · 0.5 · 1.15) · 0.2 · 3 / 100 = 3.634 a side, 7.27 in all.
    let d = &w.st.defines;
    let green = d.air_wing_experience_min;
    let night = 1.0 - 0.5 * (1.0 - f64::from(d.air_attack_night_factor)) * (1.0 + f64::from(green.night_penalty));
    let combats = 24.0 / (2.0 * f64::from(d.air_hours_delay_after_combat));
    let per_side =
        1000.0 * (1.0 + f64::from(green.attack)) * night * f64::from(d.air_damage_stats_mult) * f64::from(d.air_damage_scale) * combats
            / f64::from(d.air_plane_hp_per_defence);
    assert!((per_side - 3.634).abs() < 0.001, "default defines give 3.634 losses a side, got {per_side}");
    // Each side rounds its fractional loss with that day's draw, to 3 or 4, so the rate shows over several days.
    let days = 20;
    let mut total = 0;
    for day in 0..days {
        let mut w = w.clone();
        w.day += day;
        let before = w.pools.fighters.clone();
        aoww_core::testkit::scenarios::air_combat(&mut w);
        let losses: i32 = before.iter().zip(&w.pools.fighters).map(|(a, b)| a - b).sum();
        assert!((6..=8).contains(&losses), "each side loses 3 or 4 planes a day, got {losses} in all on day {day}");
        assert_eq!(w.air.wings.iter().map(|w| w.count as i32).sum::<i32>(), w.pools.fighters.iter().sum::<i32>());
        total += losses;
    }
    let mean = f64::from(total) / f64::from(days);
    assert!((mean - 2.0 * per_side).abs() <= 0.5, "1000 green fighters a side: {:.3} daily losses in all, mean {mean}", 2.0 * per_side);
}

#[test]
fn air_operations_bombing_and_logistics_never_hit_unreachable_state_capitals() {
    for mission in [AirMission::StrategicBombing, AirMission::LogisticsStrike] {
        let mut w = fixture(300.0, &[4, 7]);
        deploy(&mut w, 0, 0, AirWingType::StrategicBomber, 800);
        w.air.wings[0].mission = mission;
        w.wars.declare(0, 1);
        // State 1's capital x350 is reachable; state's holder is POL.
        for &p in &w.st.states[1].provinces {
            w.controller[p as usize] = aoww_types::CountryId(1);
        }
        // An integer train loss needs real stock to be observable. Give both
        // state capitals a hub so the unreachable one is also a negative oracle.
        w.equipment.train_stockpiles[1] = 100;
        Arc::get_mut(&mut w.st).unwrap().hub[4] = true;
        Arc::get_mut(&mut w.st).unwrap().hub[7] = true;
        let far = (w.buildings.state_mil[2], w.buildings.state_civ[2], w.equipment.train_stockpiles[1]);
        actual_strike_day(&mut w);
        if mission == AirMission::StrategicBombing {
            assert_eq!((w.buildings.state_mil[2], w.buildings.state_civ[2]), (far.0, far.1));
            assert!(
                w.air
                    .bombing_runtime
                    .fractions
                    .iter()
                    .any(|r| r.state == 1 && r.kind == aoww_core::country_ai::BuildingKind::MilitaryFactory && r.hp_micro > 0),
                "first actual day damages reachable factory HP"
            );
            actual_strike_day(&mut w);
            assert_eq!((w.buildings.state_mil[2], w.buildings.state_civ[2]), (far.0, far.1));
            assert_eq!(
                w.buildings.state_mil[1], 1,
                "reachable target was actually bombed; damage coefficient={}; partial HP={:?}; wing={:?}",
                w.st.defines.bombing.damage, w.air.bombing_runtime.fractions, w.air.wings
            );
        } else {
            assert!(w.logistics.train_loss_carry[1] > 0 || w.equipment.train_stockpiles[1] < far.2, "reachable logistics target affected");
            assert!(w.logistics.supply_disruption[4] > 0, "reachable hub affected");
            assert_eq!(w.logistics.supply_disruption[7], 0, "unreachable hub untouched");
        }
    }
}

#[test]
fn logistics_strikes_destroy_only_dispatched_hub_trucks_and_never_regenerate_them() {
    let mut w = fixture(300.0, &[4, 7]);
    deploy(&mut w, 0, 0, AirWingType::StrategicBomber, 800);
    w.air.wings[0].mission = AirMission::LogisticsStrike;
    w.wars.declare(0, 1);
    for &p in &w.st.states[1].provinces {
        w.controller[p as usize] = aoww_types::CountryId(1);
    }
    Arc::get_mut(&mut w.st).unwrap().hub[4] = true;
    w.equipment.stockpiles[1][EquipmentType::Motorized as usize] = 1000;
    set_hub_motorization(&mut w, CountryId(1), 4, 2);
    let held = aoww_core::sim::hub_trucks::live_hub_trucks_at(&w, 4);
    assert!(held > 0);
    let reserve = w.equipment.stockpiles[1][EquipmentType::Motorized as usize];
    next_actual_strike(&mut w);
    let survivors = aoww_core::sim::hub_trucks::live_hub_trucks_at(&w, 4);
    assert!(survivors < held, "actual deployed trucks take logistics damage");
    assert!(held - survivors <= (held as f64 * w.st.defines.bombing.truck_max).floor() as i64);
    assert_eq!(w.equipment.stockpiles[1][EquipmentType::Motorized as usize], reserve, "national reserve is not the deployed target");
    loss_hub_trucks(&mut w, 4, i64::MAX);
    assert_eq!(aoww_core::sim::hub_trucks::live_hub_trucks_at(&w, 4), 0);
    let before = w.logistics.supply_disruption[4];
    next_actual_strike(&mut w);
    assert_eq!(aoww_core::sim::hub_trucks::live_hub_trucks_at(&w, 4), 0, "motorization level cannot revive lost physical lots");
    assert!(w.logistics.supply_disruption[4] > before, "no-truck attacks still disrupt the actual node");
}

#[test]
fn a5_explicitly_immune_factory_rejects_an_actual_strategic_bombing_hit() {
    let mut immune = fixture(300.0, &[4, 7]);
    deploy(&mut immune, 0, 0, AirWingType::StrategicBomber, 800);
    immune.air.wings[0].mission = AirMission::StrategicBombing;
    immune.wars.declare(0, 1);
    for &p in &immune.st.states[1].provinces {
        immune.controller[p as usize] = aoww_types::CountryId(1);
    }
    let mut control = immune.clone();
    let buildings = Arc::make_mut(&mut Arc::make_mut(&mut immune.st).buildings);
    buildings
        .defs
        .entry("arms_factory".into())
        .or_insert_with(|| aoww_core::buildings::BuildingDef { name: "arms_factory".into(), ..Default::default() })
        .damage_factor = aoww_core::buildings::BuildingDamageFactor::Explicit(0.0);
    let before = immune.buildings.state_mil[1];
    actual_strike_day(&mut control);
    actual_strike_day(&mut immune);
    assert!(
        control
            .air
            .bombing_runtime
            .fractions
            .iter()
            .any(|r| r.state == 1 && r.kind == aoww_core::country_ai::BuildingKind::MilitaryFactory && r.hp_micro > 0),
        "first actual day damages unguarded factory HP"
    );
    assert!(
        !immune
            .air
            .bombing_runtime
            .fractions
            .iter()
            .any(|r| r.state == 1 && r.kind == aoww_core::country_ai::BuildingKind::MilitaryFactory),
        "immune factory cannot receive even fractional HP damage"
    );
    actual_strike_day(&mut control);
    actual_strike_day(&mut immune);
    assert!(
        control.buildings.state_mil[1] < before,
        "positive oracle: the same real sortie damages the unguarded factory; damage coefficient={}; partial HP={:?}; wing={:?}",
        control.st.defines.bombing.damage,
        control.air.bombing_runtime.fractions,
        control.air.wings
    );
    assert_eq!(immune.buildings.state_mil[1], before);
    assert_eq!(immune.buildings.state_mil_damage[1], 0);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed original building and aircraft data")]
fn a5_real_building_factors_and_reachable_bomber_cap_are_consumed() {
    use aoww_core::buildings::BuildingDamageFactor as Factor;
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    assert_eq!(w.st.defines.air_wing_max_stats_bombing, 100.0 * aoww_data::defines::AIR_STRIKE_STAT_FACTOR as f32);
    for (name, factor) in [("air_base", 0.5), ("radar_station", 0.5), ("supply_node", 0.1), ("anti_air_building", 0.1)] {
        let def = &data.buildings.defs[name];
        assert_eq!(def.damage_factor, Factor::Explicit(factor), "{name}");
        assert_eq!(def.source_file.as_deref(), Some("00_buildings.txt"));
    }
    assert_eq!(data.buildings.defs["arms_factory"].damage_factor, Factor::Unspecified);
    for name in ["naval_facility", "mega_gun_emplacement", "nuclear_facility", "air_facility", "land_facility"] {
        assert_eq!(data.buildings.defs[name].damage_factor, Factor::Explicit(0.0), "{name}");
    }
    assert_eq!(data.buildings.defs["dam"].damage_factor, Factor::Ambiguous(vec![0.0, -1.0]));
    assert!(!data.buildings.defs["dam"].damage_factor.permits_regular_strategic_bombing());
    assert_eq!(data.buildings.defs["canal_panama"].damage_factor, Factor::Ambiguous(vec![0.0, -1.0]));
    let landmarks: Vec<_> = data.buildings.defs.values().filter(|def| def.name.starts_with("landmark_")).collect();
    assert_eq!(landmarks.len(), 22);
    assert!(
        landmarks
            .iter()
            .all(|def| def.damage_factor == Factor::Explicit(0.0) && def.source_file.as_deref() == Some("01_landmark_buildings.txt"))
    );

    let ger = data.tag("GER").unwrap();
    let pol = data.tag("POL").unwrap();
    w.state_grid.weather.fill(WeatherCondition::Clear);
    w.pools.fuel[ger as usize] = 1_000_000;
    w.air.wings.clear();
    aoww_core::sim::air_wing_names::reconcile_air_wing_names(&mut w);
    let mut chosen = None;
    for base in 0..w.st.states.len() {
        if !is_air_base_of(&w, base, CountryId(ger)) {
            continue;
        }
        let mut wing = new_wing(&mut w, CountryId(ger), base as u16, AirWingType::StrategicBomber, 10);
        wing.mission = AirMission::StrategicBombing;
        wing.days_in_zone = 90;
        wing.mission_efficiency = 100;
        for state in 0..w.st.states.len() {
            if aoww_core::sim::world_map_state::state_holder(&w, state) != pol {
                continue;
            }
            let province = w.st.states[state].capital as usize;
            wing.target_zone = Some(w.st.state_air_zone[state]);
            if aircraft_batch_reaches(&w, &wing, None, province) && aircraft_batch_payload(&w, &wing, None, "air_bombing") > 0.0 {
                chosen = Some((wing, state));
                break;
            }
        }
        if chosen.is_some() {
            break;
        }
    }
    let (wing, state) = chosen.expect("original German bomber can reach a Polish state");
    let per_plane = aircraft_batch_payload(&w, &wing, None, "air_bombing");
    assert!(per_plane > 0.0 && per_plane < 100.0, "actual original model payload {per_plane}");
    w.air.wings.push(wing);
    let full = air_strike_strength(&w, CountryId(ger), wing.target_zone.unwrap(), AirMission::StrategicBombing, state);
    assert!(full > 0.0);
    let reduced = (per_plane / 2.0) as f32;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).air_wing_max_stats_bombing = reduced;
    let capped = air_strike_strength(&w, CountryId(ger), wing.target_zone.unwrap(), AirMission::StrategicBombing, state);
    assert!(capped > 0.0 && capped < full);
    assert!((capped / full - reduced as f64 / per_plane).abs() < 1e-5);
}

fn a5_bombing_cap_save_fixture() -> World {
    let mut w = fixture(300.0, &[4, 7]);
    deploy(&mut w, 0, 0, AirWingType::StrategicBomber, 800);
    w.air.wings[0].mission = AirMission::StrategicBombing;
    w.wars.declare(0, 1);
    for &p in &w.st.states[1].provinces {
        w.controller[p as usize] = aoww_types::CountryId(1);
    }
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).air_wing_max_stats_bombing = 0.5;
    w
}

#[test]
fn air_operations_target_weather_limits_surviving_payload_once_and_preserves_sorties() {
    for mission in [AirMission::StrategicBombing, AirMission::LogisticsStrike] {
        let mut w = fixture(300.0, &[4, 7]);
        deploy(&mut w, 0, 0, AirWingType::StrategicBomber, 100);
        w.air.wings[0].mission = mission;
        step_air(&mut w);
        let state = 1;
        let target = w.st.states[state].capital as usize;
        let clear = air_strike_strength(&w, CountryId(0), 1, mission, state);
        assert!(clear > 0.0);
        let physical = w.air.wings[0].count;
        let sorties = aircraft_sorties_at(&w, &w.air.wings[0], target);
        for (weather, factor) in [
            (WeatherCondition::MonsoonRain, 0.5_f32),
            (WeatherCondition::DeepSnow, 0.3_f32),
            // Engine rule docs/air.md#air-weather: mud is light rain (no
            // targeting key), desert heat a sandstorm (all payload lost).
            (WeatherCondition::Mud, 1.0_f32),
            (WeatherCondition::DesertHeat, 0.0_f32),
        ] {
            w.state_grid.weather[target] = weather;
            let payload = air_strike_strength(&w, CountryId(0), 1, mission, state);
            assert!((payload - clear * factor as f64).abs() < 1e-7, "{mission:?} / {weather:?}");
            assert_eq!(w.air.wings[0].count, physical);
            assert_eq!(
                aircraft_sorties_at(&w, &w.air.wings[0], target),
                sorties,
                "targeting cannot destroy or ground already accepted aircraft"
            );
        }
        let rules = &mut Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).bombing;
        rules.rain_targetting = 0.25;
        rules.blizzard_targetting = 1.25;
        for (weather, factor) in [(WeatherCondition::MonsoonRain, 0.25_f32), (WeatherCondition::DeepSnow, 1.25_f32)] {
            w.state_grid.weather[target] = weather;
            assert!((air_strike_strength(&w, CountryId(0), 1, mission, state) - clear * factor as f64).abs() < 1e-7);
        }
        w.state_grid.weather.clear();
        assert!(
            (air_strike_strength(&w, CountryId(0), 1, mission, state) - clear).abs() < 1e-7,
            "absent weather is the existing clear-weather fallback"
        );
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native static weather bombing targeting")]
fn air_operations_real_data_weather_targetting_coefficients() {
    let Some((w, _)) = aoww_core::testkit::real_world(WarMode::None) else {
        return;
    };
    assert_eq!(w.st.defines.bombing.rain_targetting, 0.5);
    assert!((w.st.defines.bombing.blizzard_targetting - 0.3).abs() < f32::EPSILON);
}

#[test]
fn air_operations_hourly_detection_uses_current_flights_not_stale_wing_efficiency() {
    let mut w = fixture(1000.0, &[2]);
    deploy(&mut w, 0, 0, AirWingType::Fighter, 100);
    let effective_count = 1000;
    let defines = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
    defines.air_detect_occupation = 0.0;
    defines.air_detect_radar = 0.0;
    defines.air_detect_night = 0.0;
    defines.air_detect_aircrafts = 1.0;
    defines.air_detect_effective_count = effective_count;
    // Make this a weather-only sortie test. Land-based wings draw from their
    // local airport buffer. Seed that ledger directly so the test isolates
    // weather instead of the synthetic world's airport refill reachability.
    defines.air_rain_efficiency = 0.2;
    defines.air_rain_detection = 0.0;
    let wing = w.air.wings[0];
    let clear = air_mission_base_assessment_with_fuel_at(&w, &wing, 1.0, Some(12));
    assert_eq!(clear.blocked, None);
    assert_eq!(clear.coverage, 1.0);
    assert_eq!(clear.weather, 1.0);
    assert_eq!(clear.sorties, 100);
    let base = aircraft_base_location(&w, &wing).unwrap().province;
    let needed = (aoww_core::sim::air_training::air_mission_fuel(&w, &wing, clear.sorties).unwrap() * 1_000_000.0).ceil() as u64;
    w.logistics.airport_fuel_buffers.push(aoww_logistics::fuel::AirportFuelBuffer {
        owner: wing.owner,
        province: base,
        capacity_micro: needed,
        stored_micro: needed,
        ..Default::default()
    });
    w.state_grid.weather.fill(WeatherCondition::MonsoonRain);
    assert_eq!(w.air.wings[0].mission_efficiency, 100);
    let rainy = air_mission_assessment_at(&w, &w.air.wings[0], 12);
    assert_eq!(rainy.blocked, None);
    assert_eq!(rainy.coverage, clear.coverage);
    assert!((rainy.weather - 0.2).abs() < 1e-7);
    assert_eq!(rainy.sorties, 20);
    assert!(rainy.sorties > 0 && rainy.sorties < clear.sorties, "weather must reduce a valid, fully funded flight");
    let expected = rainy.sorties as f64 / effective_count as f64;
    assert!((air_detection_at(&w, CountryId(0), 1, 12).chance - expected).abs() < 1e-9);
    // A live stored zero is equally stale; current accepted assessment owns
    // the query, so changing that cache cannot fabricate or hide aircraft.
    w.air.wings[0].mission_efficiency = 0;
    assert!((air_detection_at(&w, CountryId(0), 1, 12).chance - expected).abs() < 1e-9);
}

#[test]
fn a5_bombing_cap_save_continuation_is_byte_identical_on_one_and_eight_threads() {
    // Concurrent diagnostic invocations must never share their save files.
    // This only separates test artifacts; the world and all checks are unchanged.
    fn byte_difference(left: &[u8], right: &[u8]) -> String {
        let first =
            left.iter().zip(right).position(|(a, b)| a != b).or_else(|| (left.len() != right.len()).then_some(left.len().min(right.len())));
        match first {
            Some(at) => format!(
                "first differing byte {at}: left={:?}, right={:?}; lengths {}/{}",
                left.get(at),
                right.get(at),
                left.len(),
                right.len()
            ),
            None => format!("all {} bytes equal", left.len()),
        }
    }
    fn compare_worlds(stage: &str, threads: usize, left: &World, right: &World) {
        let left_bytes = aoww_core::testkit::world_bytes(left);
        let right_bytes = aoww_core::testkit::world_bytes(right);
        let diagnostic = format!(
            "{}; {}",
            byte_difference(&left_bytes, &right_bytes),
            a5_front_difference(&left.combat.front, left.combat.front_len, &right.combat.front, right.combat.front_len)
        );
        assert_eq!(
            aoww_core::sim::world_day::checksum(left),
            aoww_core::sim::world_day::checksum(right),
            "A5 {stage}, {threads} threads: {diagnostic}"
        );
        assert!(left_bytes == right_bytes, "A5 {stage}, {threads} threads: {diagnostic}");
    }
    let run = |threads| {
        rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
            let mut w = a5_bombing_cap_save_fixture();
            let day0_bytes = aoww_core::testkit::world_bytes(&w);
            aoww_core::sim::world_day::step_day(&mut w);
            let path = aoww_core::testkit::TempSave::new("a5-bombing");
            aoww_core::sim::save_state::save_to(&w, &path).unwrap();
            let mut resumed = w.clone();
            aoww_core::sim::save_state::load_from(&mut resumed, &path).unwrap();
            compare_worlds("immediate day1 load", threads, &resumed, &w);
            aoww_core::sim::world_day::step_day(&mut w);
            aoww_core::sim::world_day::step_day(&mut resumed);
            compare_worlds("day2 saved versus uninterrupted continuation", threads, &resumed, &w);
            aoww_core::sim::save_state::save_to(&w, &path).unwrap();
            let bytes = std::fs::read(&path).unwrap();
            (day0_bytes, aoww_core::sim::world_day::checksum(&w), bytes, (w.combat.front.clone(), w.combat.front_len))
        })
    };
    let one = run(1);
    let eight = run(8);
    assert!(one.0 == eight.0, "A5 day0 initialization, 1 versus 8 threads: {}", byte_difference(&one.0, &eight.0));
    let diagnostic = format!("{}; {}", byte_difference(&one.2, &eight.2), a5_front_difference(&one.3.0, one.3.1, &eight.3.0, eight.3.1));
    assert_eq!(one.1, eight.1, "A5 day2 checksum, 1 versus 8 threads: {diagnostic}");
    assert!(one.2 == eight.2, "A5 day2 saved bytes, 1 versus 8 threads: {diagnostic}");
}

fn a5_front_difference(left: &[u32], left_len: usize, right: &[u32], right_len: usize) -> String {
    let first =
        |a: &[u32], b: &[u32]| a.iter().zip(b).position(|(a, b)| a != b).or_else(|| (a.len() != b.len()).then_some(a.len().min(b.len())));
    format!(
        "front active lengths {left_len}/{right_len}, prefix first difference {:?}, tail first difference {:?}, capacities {}/{}",
        first(&left[..left_len], &right[..right_len]),
        first(&left[left_len..], &right[right_len..]),
        left.len(),
        right.len()
    )
}

#[test]
#[ignore = "one-day synthetic A5 save/load diagnostic; run this exact test explicitly"]
fn a5_bombing_cap_one_day_save_is_byte_identical_on_one_and_eight_threads() {
    let run = |threads| {
        rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
            let mut w = a5_bombing_cap_save_fixture();
            let initial_day = w.day;
            let initial = (aoww_core::sim::world_day::checksum(&w), aoww_core::testkit::world_bytes(&w));
            // Each invocation creates a new world and advances it exactly once.
            // The restored world is checked at day1, without any continuation step.
            aoww_core::sim::world_day::step_day(&mut w);
            assert_eq!(w.day, initial_day + 1);
            let path = aoww_core::testkit::TempSave::new("a5-one-day");
            aoww_core::sim::save_state::save_to(&w, &path).unwrap();
            let saved = std::fs::read(&path).unwrap();
            let mut restored = w.clone();
            aoww_core::sim::save_state::load_from(&mut restored, &path).unwrap();
            let diagnostic = a5_front_difference(&w.combat.front, w.combat.front_len, &restored.combat.front, restored.combat.front_len);
            assert_eq!(restored.day, initial_day + 1);
            assert_eq!(
                aoww_core::sim::world_day::checksum(&w),
                aoww_core::sim::world_day::checksum(&restored),
                "A5 day1 immediate load, {threads} threads: {diagnostic}"
            );
            assert_eq!(
                aoww_core::testkit::world_bytes(&w),
                aoww_core::testkit::world_bytes(&restored),
                "A5 day1 immediate load payload, {threads} threads: {diagnostic}"
            );
            aoww_core::sim::save_state::save_to(&restored, &path).unwrap();
            assert_eq!(saved, std::fs::read(&path).unwrap(), "A5 day1 complete save/load bytes, {threads} threads: {diagnostic}");
            (initial, aoww_core::sim::world_day::checksum(&w), saved, (w.combat.front.clone(), w.combat.front_len))
        })
    };
    let one = run(1);
    let eight = run(8);
    assert_eq!(one.0.0, eight.0.0, "A5 day0 checksum, 1 versus 8 threads");
    assert_eq!(one.0.1, eight.0.1, "A5 day0 complete payload, 1 versus 8 threads");
    let diagnostic = a5_front_difference(&one.3.0, one.3.1, &eight.3.0, eight.3.1);
    assert_eq!(one.1, eight.1, "A5 day1 checksum, 1 versus 8 threads: {diagnostic}");
    assert_eq!(one.2, eight.2, "A5 day1 complete save bytes, 1 versus 8 threads: {diagnostic}");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed game data")]
fn air_operations_installed_weather_and_night_coefficients() {
    let dir = aoww_core::testkit::game_dir().unwrap();
    let text = std::fs::read_to_string(dir.join("common/modifiers/00_static_modifiers.txt")).unwrap();
    let (root, warnings) = aoww_core::pdx::parse(&text);
    assert!(warnings.is_empty());
    for (block, key, expected) in [
        ("weather_rain_heavy", "air_mission_efficiency", -0.3),
        ("weather_blizzard", "air_mission_efficiency", -0.3),
        ("night", "air_attack_factor", -0.5),
        ("night", "air_bombing_targetting", -0.5),
        ("weather_rain_heavy", "naval_hit_chance", -0.2),
        ("weather_rain_heavy", "naval_speed_factor", -0.1),
        ("weather_rain_heavy", "naval_detection", -0.2),
        ("weather_blizzard", "naval_hit_chance", -0.1),
        ("weather_blizzard", "naval_speed_factor", -0.1),
        ("weather_blizzard", "naval_detection", -0.3),
    ] {
        let b = root.items.iter().find(|i| i.key == Some(block)).unwrap().value.as_block().unwrap();
        let n: f32 = b.items.iter().find(|i| i.key == Some(key)).unwrap().value.as_str().unwrap().parse().unwrap();
        assert_eq!(n, expected);
    }
    let d = aoww_core::defines::load(&dir.join("common/defines")).unwrap();
    assert_eq!((d.naval_rain_weather.hit_chance, d.naval_rain_weather.speed, d.naval_rain_weather.detection), (-0.2, -0.1, -0.2));
    assert_eq!(
        (d.naval_blizzard_weather.hit_chance, d.naval_blizzard_weather.speed, d.naval_blizzard_weather.detection),
        (-0.1, -0.1, -0.3)
    );
    assert_eq!((d.air_rain_efficiency, d.air_blizzard_efficiency), (0.7, 0.7));
    assert_eq!((d.air_attack_night_factor, d.air_bombing_night_factor, d.air_cas_night_factor), (0.5, 0.5, 0.1));
}

fn replay(threads: usize) -> u64 {
    rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
        let mut w = fixture(100.0, &[2, 3]);
        let id = deploy(&mut w, 0, 0, AirWingType::CAS, 400);
        let path = aoww_core::testkit::TempSave::new("air-replay");
        for day in 0..4 {
            if day == 1 {
                let _ = aoww_core::sim::world_commands::apply_commands(
                    &mut w,
                    &[Command::AirNavy(aoww_core::sim::AirNavyCommand::SetAirMission {
                        owner: CountryId(0),
                        wing_id: id,
                        mission: AirMission::None,
                        target_zone: None,
                    })],
                );
            }
            if day == 2 {
                let _ = aoww_core::sim::world_commands::apply_commands(
                    &mut w,
                    &[Command::AirNavy(aoww_core::sim::AirNavyCommand::SetAirMission {
                        owner: CountryId(0),
                        wing_id: id,
                        mission: AirMission::CloseAirSupport,
                        target_zone: Some(1),
                    })],
                );
                aoww_core::sim::save_state::save_to(&w, &path).unwrap();
                let mut restored = fixture(100.0, &[2, 3]);
                aoww_core::sim::save_state::load_from(&mut restored, &path).unwrap();
                assert_eq!(aoww_core::sim::world_day::checksum(&restored), aoww_core::sim::world_day::checksum(&w));
                assert_eq!(
                    aoww_core::sim::air_operations::air_mission_assessment(&restored, &restored.air.wings[0]),
                    aoww_core::sim::air_operations::air_mission_assessment(&w, &w.air.wings[0])
                );
                w = restored;
            }
            aoww_core::sim::world_day::step_day(&mut w);
        }
        aoww_core::sim::world_day::checksum(&w)
    })
}

#[test]
fn air_operations_save_replay_and_thread_counts_are_identical() {
    assert_eq!(replay(1), replay(2));
}

/// Sustained combat through the production hourly team: forty defenders leave
/// reserves to keep this small battle active across the mid-battle save.
fn combat_fixture(with_cas: bool) -> World {
    let mut w = fixture(700.0, &[7, 8]);
    // Native CAS cannot attack at night. Keep all pairwise wrapped distances
    // unchanged, but place the battle at UTC+1 so both h8/h16 windows are day.
    let map = Arc::make_mut(&mut Arc::make_mut(&mut w.st).map);
    let shift = map.centroid[7].0 - map.width as f32 / 24.0;
    for position in &mut map.centroid {
        position.0 = (position.0 - shift).rem_euclid(map.width as f32);
    }
    assert!(!is_night(&w.st.map, 7, 8) && !is_night(&w.st.map, 7, 16));
    w.wars.declare(0, 1);
    w.army_command.armies.clear();
    w.army_command.army_groups.clear();
    w.army_command.front_line.clear();
    w.divisions.clear();
    for id in 1..=40 {
        w.divisions.push(Division {
            id,
            owner: aoww_types::CountryId(1),
            loc: 7,
            strength: FULL,
            org: FULL,
            manual: true,
            next: NO_HOP,
            order: NO_HOP,
            order_slot: NO_SLOT,
            front: aoww_types::CountryId(NONE),
            army: NONE,
            ..Default::default()
        });
    }
    let mut attackers = Vec::new();
    for id in 41..=48 {
        w.divisions.push(Division {
            id,
            owner: aoww_types::CountryId(0),
            loc: 6,
            strength: FULL,
            org: FULL,
            manual: true,
            next: NO_HOP,
            order: NO_HOP,
            order_slot: NO_SLOT,
            front: aoww_types::CountryId(NONE),
            army: NONE,
            ..Default::default()
        });
        attackers.push(id);
    }
    if with_cas {
        deploy(&mut w, 0, 0, AirWingType::CAS, 800);
    } else {
        w.pools.cas[0] = 0;
    }
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(aoww_core::sim::ArmyCommand::Move { owner: CountryId(0), divisions: attackers, target: 7 })],
    );
    w.air.hour_runtime.support_probe = Some((0, 7));
    w
}

fn combat_phase(w: &mut World) {
    step_air(w);
    aoww_core::testkit::steps::rebuild_front(w);
    aoww_core::testkit::steps::hours(w);
    w.day += 1;
}

fn defender_org(w: &World) -> i64 {
    w.divisions.iter().filter(|d| d.owner == 1).map(|d| d.org as i64).sum()
}

fn combat_replay(threads: usize, reload: bool) -> Vec<(u64, i64, u32)> {
    rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
        assert_eq!(rayon::current_num_threads(), threads);
        let mut w = combat_fixture(true);
        let mut unsupported = combat_fixture(false);
        combat_phase(&mut w);
        combat_phase(&mut unsupported);
        assert!(
            defender_org(&w) < defender_org(&unsupported),
            "actual hourly CAS combat must damage defenders beyond the no-CAS run; support={:?}; clocks={:?}; defender reductions={:?}",
            w.air.hour_runtime.support_samples,
            w.air.hour_runtime.wings.iter().map(|r| (r.wing, r.combat_ready, r.next_strike, r.region_hours, r.active)).collect::<Vec<_>>(),
            w.divisions.iter().filter(|d| d.owner == 1).map(|d| cas_damage_reduction_for_division(&w, d)).collect::<Vec<_>>()
        );
        let mut log = Vec::new();
        let mut continued_damage = false;
        for day in 1..4 {
            if reload && day == 1 {
                let path = aoww_core::testkit::TempSave::new("air-combat-replay");
                aoww_core::sim::save_state::save_to(&w, &path).unwrap();
                let mut restored = combat_fixture(true);
                aoww_core::sim::save_state::load_from(&mut restored, &path).unwrap();
                assert_eq!(aoww_core::sim::world_day::checksum(&restored), aoww_core::sim::world_day::checksum(&w));
                let damage_state = |world: &World| world.divisions.iter().map(|d| (d.id, d.loc, d.strength, d.org)).collect::<Vec<_>>();
                assert_eq!(damage_state(&restored), damage_state(&w), "battle damage survives load");
                w = restored;
            }
            w.state_grid.weather[7] = if day == 2 { WeatherCondition::DeepSnow } else { WeatherCondition::Clear };
            w.state_grid.weather[8] = w.state_grid.weather[7];
            let before = defender_org(&w);
            combat_phase(&mut w);
            continued_damage |= defender_org(&w) < before;
            let sorties = w
                .air
                .wings
                .iter()
                .filter(|a| a.wing_type == AirWingType::CAS)
                .map(|a| aoww_air_combat::sortie_planes(a.count, a.mission_efficiency))
                .sum();
            assert!(sorties > 0, "CAS continues flying during the real battle");
            log.push((aoww_core::sim::world_day::checksum(&w), defender_org(&w), sorties));
        }
        assert!(continued_damage, "real battle must continue inflicting damage after the save point");
        log
    })
}

#[test]
fn air_operations_real_cas_battle_save_resume_is_identical_on_one_and_eight_threads() {
    let uninterrupted = combat_replay(1, false);
    assert_eq!(combat_replay(1, true), uninterrupted);
    assert_eq!(combat_replay(8, false), uninterrupted);
    assert_eq!(combat_replay(8, true), uninterrupted);
}

// A single physical sortie must not disappear when a payload-only darkness
// modifier is fractional. These witnesses use the formal hourly scheduler.
fn fractional_night_strike_fixture(mission: AirMission, factor: f32, penalty: f32) -> (World, u32, u64) {
    let mut w = fixture(1000.0, &[4]);
    let wing = deploy(&mut w, 0, 0, AirWingType::StrategicBomber, 1);
    w.air.wings[0].mission = mission;
    w.air.wings[0].days_in_zone = 90;
    w.wars.declare(0, 1);
    for &p in &w.st.states[1].provinces {
        w.controller[p as usize] = aoww_types::CountryId(1);
    }
    w.buildings.state_anti_air.fill(0);
    w.buildings.state_mil[1] = 10;
    let st = Arc::make_mut(&mut w.st);
    st.hub[4] = true;
    // The synthetic catalog is sparse: a missing definition defaults to
    // damageable. Install explicit immunity for every possible target kind,
    // including the logistics hub, rather than only editing existing rows.
    for kind in aoww_core::country_ai::BuildingKind::ALL.into_iter().chain([
        aoww_core::country_ai::BuildingKind::AntiAir,
        aoww_core::country_ai::BuildingKind::Radar,
        aoww_core::country_ai::BuildingKind::SupplyHub,
        aoww_core::country_ai::BuildingKind::NavalBase,
        aoww_core::country_ai::BuildingKind::Railway,
        aoww_core::country_ai::BuildingKind::RocketSite,
        aoww_core::country_ai::BuildingKind::NuclearReactor,
        aoww_core::country_ai::BuildingKind::HeavyWaterReactor,
        aoww_core::country_ai::BuildingKind::CommercialReactor,
        aoww_core::country_ai::BuildingKind::EnergyInfrastructure,
        aoww_core::country_ai::BuildingKind::IndustrialInfrastructure,
    ]) {
        Arc::make_mut(&mut st.buildings).defs.insert(
            kind.vanilla_id().into(),
            aoww_core::buildings::BuildingDef {
                name: kind.vanilla_id().into(),
                damage_factor: aoww_core::buildings::BuildingDamageFactor::Explicit(0.0),
                ..Default::default()
            },
        );
    }
    Arc::make_mut(&mut st.buildings).defs.insert(
        "arms_factory".into(),
        aoww_core::buildings::BuildingDef {
            name: "arms_factory".into(),
            value: 8.0,
            damage_factor: aoww_core::buildings::BuildingDamageFactor::Explicit(1.0),
            ..Default::default()
        },
    );
    let d = Arc::make_mut(&mut st.defines);
    d.air_bombing_night_factor = factor;
    d.air_accident_chance_base = 0.0;
    d.air_wing_experience_min.night_penalty = 0.0;
    d.air_wing_experience_max.night_penalty = 0.0;
    w.countries.country_mods[0].air_night_penalty = penalty;
    let target = w.st.states[1].capital as usize;
    assert_eq!(target, 4);
    let hour = (24..48).find(|&hour| is_night(&w.st.map, target, hour)).unwrap() as u64;
    let start = hour - air_combat_interval(&w, mission);
    w.day = (start / 24) as u32;
    w.event_queue.script_military_hour = Some(start);
    aoww_core::testkit::fuel_fixture_lift_flow_cap(&mut w);
    air_search_hour(&mut w, start);
    assert_eq!(w.air.hour_runtime.wings.iter().find(|r| r.wing == wing).unwrap().next_strike, hour);
    (w, wing, hour)
}

fn settle_fractional_night_strike(w: &mut World, wing: u32, hour: u64) -> f64 {
    w.day = (hour / 24) as u32;
    w.event_queue.script_military_hour = Some(hour);
    air_search_hour(w, hour);
    air_combat_hour(w, hour);
    let plane = *w.air.wings.iter().find(|p| p.id == wing).unwrap();
    let assessment = air_mission_assessment_at(w, &plane, hour);
    assert_eq!(assessment.blocked, None);
    assert_eq!(assessment.sorties, 1);
    assert_eq!(assessment.night_fraction, 1.0);
    let payload = air_strike_strength(w, CountryId(0), 1, plane.mission, 1);
    air_strikes_hour(w, hour);
    assert_eq!(w.air.wings.iter().find(|p| p.id == wing).unwrap().count, 1);
    assert_eq!(w.air.hour_runtime.last_strike_hour, Some(hour));
    payload
}

#[test]
fn air_operations_one_sortie_fractional_night_payload_reaches_actual_bombing_and_logistics_once() {
    for mission in [AirMission::StrategicBombing, AirMission::LogisticsStrike] {
        for (factor, penalty) in [(1.0, 0.0), (0.5, 0.0), (0.25, -0.2), (0.0, 0.0)] {
            let (mut w, wing, hour) = fractional_night_strike_fixture(mission, factor, penalty);
            let payload = settle_fractional_night_strike(&mut w, wing, hour);
            let expected_factor = (1.0 - (1.0 - factor as f64) * (1.0 + penalty as f64)).clamp(0.0, 1.0);
            assert!((payload - expected_factor).abs() < 1e-7, "one anonymous fixture plane has base payload 1, night must apply once");
            if mission == AirMission::StrategicBombing {
                let expected =
                    (payload * w.st.defines.bombing.damage * air_combat_interval(&w, mission) as f64 / 24.0 * 1_000_000.0).floor() as u64;
                let actual = w
                    .air
                    .bombing_runtime
                    .fractions
                    .iter()
                    .filter(|r| r.state == 1 && r.kind == aoww_core::country_ai::BuildingKind::MilitaryFactory)
                    .map(|r| r.hp_micro)
                    .sum::<u64>();
                assert_eq!(actual, expected, "fractional night payload must survive the integer presence gate");
                assert_eq!(w.buildings.state_mil[1], 10);
            } else {
                let direct =
                    (payload * w.st.defines.air_logistics_direct_disruption_damage_factor as f64 * DISRUPTION_SCALE as f64).round() as u32;
                let extra = (payload * w.st.defines.bombing.no_truck_disruption * DISRUPTION_SCALE as f64).round() as u32;
                assert_eq!(
                    w.logistics.supply_disruption[4],
                    direct + extra,
                    "preserve actual logistics rounding after the fractional payload reaches its consumer"
                );
            }
            let after = aoww_core::testkit::world_bytes(&w);
            let checksum = aoww_core::sim::world_day::checksum(&w);
            air_strikes_hour(&mut w, hour);
            assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum);
            assert_eq!(aoww_core::testkit::world_bytes(&w), after, "hour retry cannot double debit or damage");
        }
    }
}

#[test]
fn air_operations_fractional_night_bombing_full_save_resumes_next_real_window() {
    let (mut w, wing, hour) = fractional_night_strike_fixture(AirMission::StrategicBombing, 0.5, 0.0);
    assert!(settle_fractional_night_strike(&mut w, wing, hour) > 0.0);
    assert!(w.air.bombing_runtime.fractions.iter().any(|r| r.state == 1 && r.hp_micro > 0));
    let bytes = aoww_core::testkit::encode_world_with_header(&w).unwrap();
    let mut restored = w.clone();
    restored.air.hour_runtime = Default::default();
    restored.air.bombing_runtime = Default::default();
    aoww_core::testkit::decode_world(&mut restored, bytes).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&restored), aoww_core::sim::world_day::checksum(&w));
    for world in [&mut w, &mut restored] {
        aoww_core::assert_world_unchanged!(*world, {
            air_strikes_hour(world, hour);
        });
        next_actual_strike(world);
        assert_eq!(world.air.wings.iter().find(|p| p.id == wing).unwrap().count, 1);
    }
    assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&restored));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native province night targeting and building sources")]
fn native_air_operations_night_targetting_and_building_factor_reach_actual_single_plane_strike() {
    let root = aoww_core::testkit::game_dir().expect("native data REQUIRED");
    let source = aoww_core::pdx::read_text(&root.join("common/modifiers/00_static_modifiers.txt")).unwrap();
    let (tree, warnings) = aoww_core::pdx::parse(&source);
    assert!(warnings.is_empty());
    let penalty = tree.get_block("night").unwrap().get_f64("air_bombing_targetting").unwrap();
    assert_eq!(penalty, -0.5);
    let buildings = aoww_core::buildings::load(&root.join("common/buildings")).unwrap();
    let factor = match &buildings.defs["air_base"].damage_factor {
        aoww_core::buildings::BuildingDamageFactor::Explicit(n) => *n,
        _ => panic!("native air base damage factor REQUIRED"),
    };
    assert_eq!(factor, 0.5);
    let (mut w, wing, hour) = fractional_night_strike_fixture(AirMission::StrategicBombing, (1.0 + penalty) as f32, 0.0);
    w.buildings.state_mil[1] = 0;
    w.buildings.state_air_base[1] = 1;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).buildings).defs.insert("air_base".into(), buildings.defs["air_base"].clone());
    let payload = settle_fractional_night_strike(&mut w, wing, hour);
    let expected = (payload * w.st.defines.bombing.damage * air_combat_interval(&w, AirMission::StrategicBombing) as f64 / 24.0
        * factor as f64
        * 1_000_000.0)
        .floor() as u64;
    assert!(expected > 0);
    assert_eq!(
        w.air
            .bombing_runtime
            .fractions
            .iter()
            .find(|r| r.state == 1 && r.kind == aoww_core::country_ai::BuildingKind::AirBase)
            .unwrap()
            .hp_micro,
        expected
    );
    // This proves installed coefficients reaching the existing engine's HP
    // adapter, not the unverified native target allocation or HP convention.
}

/// A wing that reaches only part of its zone flies at no less than half the rate of a wing that
/// reaches all of it; a wing that reaches none of it is still blocked (docs/air.md#air-coverage-floor).
#[test]
fn a_wing_reaching_part_of_its_zone_flies_at_the_coverage_floor_not_at_its_area_share() {
    use aoww_core::sim::air_operations::air_mission_assessment;
    use aoww_sim_naval_air::air_operations::AIR_COVERAGE_FLOOR;
    let eff_at = |range: f32| {
        let mut w = fixture(range, &[2, 3, 7]);
        let id = deploy(&mut w, 0, 0, AirWingType::CAS, 100);
        let wing = *w.air.wings.iter().find(|a| a.id == id).unwrap();
        let mut wing = wing;
        wing.mission = aoww_core::sim::AirMission::CloseAirSupport;
        air_mission_assessment(&w, &wing)
    };
    let full = eff_at(10_000.0);
    assert_eq!(full.coverage, 1.0);
    assert!(full.efficiency > 0);
    let mut partial = None;
    for range in (10..2_000).step_by(10) {
        let a = eff_at(range as f32);
        if a.blocked.is_none() && a.coverage > 0.0 && a.coverage < AIR_COVERAGE_FLOOR {
            partial = Some(a);
            break;
        }
    }
    let a = partial.expect("some range reaches under half of the zone");
    let expected = (f64::from(full.efficiency) * AIR_COVERAGE_FLOOR).round();
    assert!((f64::from(a.efficiency) - expected).abs() <= 1.0, "partial {} vs floor {}", a.efficiency, expected);
}
