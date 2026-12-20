//! Goal 30 state defenses, detection integration and persistence boundaries.
use aoww_core::country_ai::BuildingKind;
use aoww_core::country_ai::Project;
use aoww_core::save::Bin;
use aoww_core::save::Header;
use aoww_core::sim::AirMission;
use aoww_core::sim::AirWing;
use aoww_core::sim::AirWingType;
use aoww_core::sim::CountryId;
use aoww_core::sim::NONE;
use aoww_core::sim::WarMode;
use aoww_core::sim::WeatherCondition;
use aoww_core::sim::World;
use aoww_core::sim::air_defense::radar_range;
use aoww_core::tech::TechData;
use aoww_core::tech::Technology;
use aoww_core::testkit::scenarios::air_accidents;
use aoww_core::testkit::scenarios::air_mission_base_assessment;
use aoww_core::testkit::scenarios::complete_project;
use aoww_core::testkit::scenarios::enemy_aa_superiority_reduction;
use aoww_core::testkit::scenarios::is_air_base_of;
use aoww_core::testkit::scenarios::state_aa_strike_losses;
use aoww_core::testkit::scenarios::state_air_defense;
use aoww_core::testkit::steps::new_wing;
use aoww_core::testkit::steps::service_source;
use std::sync::Arc;

fn fixture() -> World {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    w.air.wings.clear();
    aoww_core::sim::air_wing_names::reconcile_air_wing_names(&mut w);
    w.buildings.state_anti_air.fill(0);
    w.buildings.state_radar.fill(0);
    w.state_grid.weather.fill(WeatherCondition::Clear);
    w.pools.fuel.fill(100_000);
    let st = Arc::make_mut(&mut w.st);
    st.num_air_zones = 1;
    st.prov_air_zone.fill(0);
    st.state_air_zone.fill(0);
    w
}

fn encode(w: &mut World) -> Result<Vec<u8>, String> {
    let mut b = Bin::writer();
    b.header(&mut Header::default());
    state_air_defense(w, &mut b);
    b.written().map_err(String::from)
}
fn decode(w: &mut World, bytes: Vec<u8>) -> Result<(), String> {
    let mut b = Bin::reader(bytes);
    b.header(&mut Header::default());
    state_air_defense(w, &mut b);
    b.done().map_err(String::from)
}
fn wing(w: &mut World, kind: AirWingType, mission: AirMission, count: u32) -> u32 {
    let mut wing = new_wing(w, CountryId(0), 0, kind, count);
    wing.mission = mission;
    wing.target_zone = Some(0);
    wing.mission_efficiency = 100;
    wing.days_in_zone = 90;
    let id = wing.id;
    w.air.wings.push(wing);
    match kind {
        AirWingType::Fighter => w.pools.fighters[0] = count as i32,
        AirWingType::StrategicBomber => w.pools.bombers[0] = count as i32,
        _ => {}
    }
    id
}

#[test]
fn air_defense_research_source_caps_queue_and_demilitarization() {
    let mut w = fixture();
    let st = Arc::make_mut(&mut w.st);
    let defs = &mut Arc::make_mut(&mut st.buildings).defs;
    defs.insert("radar_station".into(), aoww_core::buildings::BuildingDef { state_max: 3, is_radar: true, ..Default::default() });
    st.tech = Arc::new(TechData {
        techs: vec![
            Technology { id: "radar1".into(), enables_buildings: vec![("radar_station".into(), 1)], ..Default::default() },
            Technology { id: "radar4".into(), enables_buildings: vec![("radar_station".into(), 4)], ..Default::default() },
        ],
        ..Default::default()
    });
    w.research.researched[0] = vec![false, false];
    assert_eq!(aoww_core::country_ai::queueable_levels(&w, 0, 0, 0, BuildingKind::Radar), 0);
    w.research.researched[0][0] = true;
    assert_eq!(aoww_core::country_ai::queueable_levels(&w, 0, 0, 0, BuildingKind::Radar), 1);
    let project = Project { state: 0, kind: BuildingKind::Radar, ..Default::default() };
    assert!(complete_project(&mut w, 0, project));
    assert!(!complete_project(&mut w, 0, project));
    w.research.researched[0][1] = true;
    assert_eq!(
        aoww_core::country_ai::queueable_levels(&w, 0, 0, 0, BuildingKind::Radar),
        2,
        "building cap remains 3 despite technology cap 4"
    );
    w.production.build_queue[0].push(project);
    assert_eq!(aoww_core::country_ai::queueable_levels(&w, 0, 0, 0, BuildingKind::Radar), 1);
    assert!(!BuildingKind::Radar.takes_slot());
    assert!(!BuildingKind::AntiAir.takes_slot());
    w.state_grid.state_demilitarized[0] = true;
    assert_eq!(aoww_core::country_ai::queueable_levels(&w, 0, 0, 0, BuildingKind::AntiAir), 0);
    assert!(!complete_project(&mut w, 0, Project { state: 0, kind: BuildingKind::AntiAir, ..Default::default() }));
}

#[test]
fn air_defense_radar_range_and_weather_live_control_allied_coverage() {
    let mut w = fixture();
    assert_eq!(radar_range(0, &w.st.defines), 0.0);
    assert_eq!(radar_range(1, &w.st.defines), 40.0);
    assert_eq!(radar_range(15, &w.st.defines), 220.0);
    wing(&mut w, AirWingType::Fighter, AirMission::AirSuperiority, 3000);
    let base = aoww_core::sim::air_defense::air_detection(&w, CountryId(0), 0);
    w.buildings.state_radar[0] = 1;
    let radar = aoww_core::sim::air_defense::air_detection(&w, CountryId(0), 0);
    assert!(radar.radar_coverage > base.radar_coverage && radar.engaged_fraction > base.engaged_fraction);
    w.state_grid.weather.fill(WeatherCondition::MonsoonRain);
    let rain = aoww_core::sim::air_defense::air_detection(&w, CountryId(0), 0);
    assert!((rain.chance - radar.chance * 0.8).abs() < 1e-7);
    w.state_grid.weather.fill(WeatherCondition::Clear);
    w.controller.fill(aoww_types::CountryId(1));
    assert_eq!(
        aoww_core::sim::air_defense::air_detection(&w, CountryId(0), 0).radar_coverage,
        0.0,
        "captured station serves its live holder"
    );
    w.diplomacy.factions.leader = vec![Some(0), Some(0)];
    assert!(aoww_core::sim::air_defense::air_detection(&w, CountryId(0), 0).radar_coverage > 0.0);
    w.diplomacy.factions.leader = vec![None, None];
    assert_eq!(aoww_core::sim::air_defense::air_detection(&w, CountryId(0), 0).radar_coverage, 0.0);
}

#[test]
fn air_defense_small_daytime_search_survives_night_clamp() {
    let mut w = fixture();
    wing(&mut w, AirWingType::Fighter, AirMission::AirSuperiority, 10);
    let a = aoww_core::sim::air_defense::air_detection(&w, CountryId(0), 0);
    let day = a.occupation * 0.1 + 10.0 / 3000.0 * 0.8;
    assert!(day < 0.2);
    assert!((a.chance - day / 2.0).abs() < 1e-7, "night may detect nothing, but the twelve daytime hours still search");
    assert!(a.engaged_fraction > 0.0);
}

#[test]
fn air_defense_ground_guns_reduce_bombing_and_destroy_real_batches() {
    let mut w = fixture();
    w.wars.declare(0, 1);
    let target = w.st.states.iter().enumerate().find(|(s, _)| aoww_core::sim::world_map_state::state_holder(&w, *s) == 1).unwrap().0;
    w.buildings.state_anti_air[target] = 5;
    assert!((aoww_core::sim::air_defense::state_bombing_damage_multiplier(&w, target) - 0.4).abs() < 1e-7);
    assert_eq!(enemy_aa_superiority_reduction(&w, CountryId(0), 0), 25);
    let id = wing(&mut w, AirWingType::StrategicBomber, AirMission::StrategicBombing, 1000);
    assert!(w.air.air_service.aircraft_service.wing_assignment(id).is_none(), "old anonymous wings start outside the lazy model ledger");
    let lost = state_aa_strike_losses(&mut w, CountryId(0), 0, AirMission::StrategicBombing, target);
    assert!(lost > 0 && lost <= 1000);
    assert_eq!(w.pools.bombers[0], 1000 - lost as i32);
    assert_eq!(w.air.wings.iter().find(|w| w.id == id).unwrap().count, 1000 - lost);
    assert_eq!(w.air.air_service.aircraft_service.wing_assignment(id).unwrap().total(), 1000 - lost);
    assert!(
        w.air.air_service.aircraft_service.wing_assignment(id).unwrap().named.is_empty(),
        "materialization preserves anonymous provenance"
    );
    let before = aoww_core::sim::world_day::checksum(&w);
    assert_eq!(state_aa_strike_losses(&mut w, CountryId(1), 0, AirMission::StrategicBombing, target), 0);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "same side does not shoot its aircraft");
}

#[test]
fn air_defense_detection_controls_fire_while_escorts_still_shoot() {
    use aoww_air_combat::Force;
    use aoww_air_combat::Losses;
    use aoww_core::testkit::scenarios::escorts_assigned;
    use aoww_core::testkit::scenarios::settle_with_detection;
    let stats = aoww_core::aircraft_data::AirStats { attack: 40.0, defence: 10.0, agility: 1.0, speed: 1.0 };
    let unarmed = aoww_core::aircraft_data::AirStats { attack: 0.0, ..stats };
    let sides = [
        Force { owner: 0, fighters_as: 500, fighters_int: 0, cas: 1000, bombers: 0, stats: [stats, unarmed, unarmed] },
        Force { owner: 1, fighters_as: 0, fighters_int: 1000, cas: 0, bombers: 0, stats: [stats; 3] },
    ];
    let d = aoww_core::defines::Defines::default();
    assert_eq!(escorts_assigned(&sides[0], &d), 500, "every armed plane is an assigned escort");
    let no_fire = settle_with_detection(0, 0, &sides, |_, _| true, &d, |_| 0.0);
    assert!(no_fire.is_empty());
    let full = settle_with_detection(0, 0, &sides, |_, _| true, &d, |_| 1.0);
    // At most 3 attackers per visible enemy plane: with a tenth of 1500 planes seen, 450 of the
    // 1000 interceptors can fire.
    let low = settle_with_detection(0, 0, &sides, |_, _| true, &d, |_| 0.1);
    let losses = |l: &[Losses]| l.iter().map(|l| l.fighters + l.cas + l.bombers).sum::<u32>();
    assert!(losses(&full) > losses(&low) && losses(&low) > 0);
    assert!(full.iter().any(|l| l.owner == 1 && l.fighters > 0), "assigned escorts still return fire");
}

#[test]
fn air_defense_threads_and_saved_daily_detection_are_deterministic() {
    let run = |threads| {
        rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
            let mut w = fixture();
            w.buildings.state_radar[0] = 3;
            w.buildings.state_anti_air[2] = 2;
            wing(&mut w, AirWingType::Fighter, AirMission::AirSuperiority, 500);
            w.day = 7;
            let detection = aoww_core::sim::air_defense::air_detection(&w, CountryId(0), 0);
            let mut loaded = fixture();
            loaded.air.wings = w.air.wings.clone();
            loaded.pools.fighters = w.pools.fighters.clone();
            loaded.air.air_service.next_wing_id = w.air.air_service.next_wing_id;
            loaded.day = w.day;
            let bytes = encode(&mut w).unwrap();
            decode(&mut loaded, bytes).unwrap();
            assert_eq!(detection, aoww_core::sim::air_defense::air_detection(&loaded, CountryId(0), 0));
            (detection.chance.to_bits(), detection.efficiency.to_bits(), aoww_core::sim::world_day::checksum(&w))
        })
    };
    assert_eq!(run(1), run(8));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires original radar/AA building, history and technology data")]
fn air_defense_real_data_source_buildings_history_caps_and_defines() {
    let Some((w, data)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    let aa = &data.buildings.defs["anti_air_building"];
    let radar = &data.buildings.defs["radar_station"];
    assert_eq!((aa.base_cost, aa.state_max, aa.air_defence), (2500, 5, 1.0));
    assert_eq!((radar.base_cost, radar.state_max), (3375, 6));
    assert!(data.states.iter().any(|s| s.anti_air > 0));
    assert!(data.states.iter().any(|s| s.radar > 0));
    assert_eq!(w.buildings.state_anti_air, data.states.iter().map(|s| s.anti_air).collect::<Vec<_>>());
    assert_eq!(w.buildings.state_radar, data.states.iter().map(|s| s.radar).collect::<Vec<_>>());
    let d = &data.defines;
    assert_eq!((d.radar_range_base, d.radar_range_min, d.radar_range_max), (20.0, 20.0, 200.0));
    assert_eq!((d.air_detect_occupation, d.air_detect_radar, d.air_detect_aircrafts, d.air_detect_effective_count), (0.1, 0.5, 0.8, 3000));
    assert_eq!((d.air_aa_bombing_damage_factor, d.air_aa_plane_damage_factor, d.air_aa_plane_damage_chance), (-0.12, 0.8, 0.1));
    let pulse = data.tech.index("radio_detection").expect("original radio_detection tech");
    assert_eq!(data.tech.techs[pulse as usize].enables_buildings, vec![("radar_station".into(), 1)]);
    assert_eq!(data.tech.building_level_cap(&vec![false; data.tech.techs.len()], "radar_station", 6), 0);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires original anonymous aircraft and reliability data")]
fn air_defense_real_data_anonymous_accidents_activate_the_existing_ledger() {
    let Some((mut w, _)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    let reachable = aoww_core::sim::airport_fuel::airport_fuel_reach(&w);
    let original = w
        .air
        .wings
        .iter()
        .copied()
        .find(|wing| {
            wing.wing_type == AirWingType::Fighter
                && wing.count > 0
                && is_air_base_of(&w, wing.base_state as usize, CountryId(wing.owner))
                && aoww_core::sim::raids::setup::air_base_location(&w, wing.base_state as usize)
                    .is_some_and(|b| reachable[b.province as usize] && w.logistics.supply_ratio[b.province as usize] > 0)
                && w.st
                    .equipment
                    .aircraft
                    .representative_model(&w.st.tech, &w.research.researched[wing.owner as usize], wing.wing_type)
                    .is_some()
                && air_mission_base_assessment(
                    &w,
                    &AirWing {
                        id: w.air.air_service.next_wing_id,
                        count: 100,
                        mission: AirMission::AirSuperiority,
                        days_in_zone: 90,
                        target_zone: Some(w.st.state_air_zone[wing.base_state as usize]),
                        ..*wing
                    },
                )
                .sorties
                    > 0
        })
        .expect("operational original fighter base with a researched reliability source and positive anonymous coverage");
    for wing in &mut w.air.wings {
        wing.mission = AirMission::None;
    }
    // Current OOB wings have named physical assignments. Introduce a distinct
    // anonymous residual batch instead of deleting those existing identities.
    let mut anonymous = new_wing(&mut w, CountryId(original.owner), original.base_state, AirWingType::Fighter, 100);
    anonymous.mission = AirMission::AirSuperiority;
    anonymous.days_in_zone = 90;
    anonymous.target_zone = Some(w.st.state_air_zone[original.base_state as usize]);
    let id = anonymous.id;
    w.pools.fighters[original.owner as usize] += anonymous.count as i32;
    w.air.wings.push(anonymous);
    w.buildings.state_air_base[original.base_state as usize] = 10;
    w.state_grid.weather.fill(WeatherCondition::Clear);
    w.pools.fuel[original.owner as usize] = 100_000;
    w.day += 1;
    assert!(w.air.air_service.aircraft_service.wing_assignment(id).is_none());
    aoww_core::testkit::fuel_fixture_airports(&mut w);
    let assessment = aoww_core::sim::air_operations::air_mission_assessment(&w, &anonymous);
    assert!(assessment.blocked.is_none() && assessment.sorties > 0, "anonymous wing actually flies: {assessment:?}");
    let d = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
    d.air_accident_chance_base = 100.0;
    d.air_accident_balance = 1.0;
    d.air_accident_effect = 0.1;
    let before = w.pools.fighters[original.owner as usize];
    air_accidents(&mut w);
    let remaining = w.air.wings.iter().find(|wing| wing.id == id).map_or(0, |wing| wing.count);
    assert!(remaining < anonymous.count, "an unmaterialized anonymous wing must not silently skip real accidents");
    assert_eq!(before - w.pools.fighters[original.owner as usize], (anonymous.count - remaining) as i32);
    if remaining > 0 {
        let assignment = w.air.air_service.aircraft_service.wing_assignment(id).unwrap();
        assert_eq!(assignment.anonymous, remaining);
        assert!(assignment.named.is_empty());
    }
    w.air.air_service.aircraft_service.check_invariants(&service_source(&w)).unwrap();
}

#[test]
fn radar_overlay_coverage_matches_detection_and_guards_observer() {
    let mut w = fixture();
    w.buildings.state_radar[0] = 1;
    let before = aoww_core::sim::world_day::checksum(&w);
    let own = aoww_core::sim::air_defense::radar_coverage(&w, CountryId(0), 0);
    assert!(own > 0.0);
    assert_eq!(own.to_bits(), aoww_core::sim::air_defense::air_detection(&w, CountryId(0), 0).radar_coverage.to_bits());
    assert_eq!(before, aoww_core::sim::world_day::checksum(&w));
    assert_eq!(aoww_core::sim::air_defense::radar_coverage(&w, CountryId(NONE), 0), 0.0);
    assert_eq!(aoww_core::sim::air_defense::radar_coverage(&w, CountryId(u16::MAX - 1), 0), 0.0);
    assert_eq!(aoww_core::sim::air_defense::radar_coverage(&w, CountryId(0), u16::MAX), 0.0);
    w.alive[0] = false;
    assert_eq!(aoww_core::sim::air_defense::radar_coverage(&w, CountryId(0), 0), 0.0);
    w.alive[0] = true;
    w.controller.fill(aoww_types::CountryId(1));
    assert_eq!(aoww_core::sim::air_defense::radar_coverage(&w, CountryId(0), 0), 0.0);
    w.diplomacy.factions.leader = vec![Some(0), Some(0)];
    assert!(aoww_core::sim::air_defense::radar_coverage(&w, CountryId(0), 0) > 0.0);
    assert_eq!(
        aoww_core::sim::air_defense::radar_coverage(&w, CountryId(0), 0).to_bits(),
        aoww_core::sim::air_defense::air_detection(&w, CountryId(0), 0).radar_coverage.to_bits()
    );
    w.diplomacy.factions.leader = vec![None, None];
    assert_eq!(aoww_core::sim::air_defense::radar_coverage(&w, CountryId(0), 0), 0.0);
    Arc::make_mut(&mut w.st).num_air_zones = 2;
    assert_eq!(aoww_core::sim::air_defense::radar_coverage(&w, CountryId(0), 1), 0.0);
}
