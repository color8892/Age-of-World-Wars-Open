//! World/native air-combat integration regressions.
use aoww_air_combat::{FIGHTER, Force, GroupRole, Losses, settle};
use aoww_core::aircraft_data::AirStats;
use aoww_core::sim::{
    AirMission, AirWing, AirWingType, Command, CountryId, EquipmentType, NONE, WarMode, WeatherCondition, World, ai_rules,
    equipment_designs,
};
use aoww_core::testkit::scenarios::air_combat_hour;
use aoww_core::testkit::scenarios::air_fuel_available_micro;
use aoww_core::testkit::scenarios::air_mission_base_assessment;
use aoww_core::testkit::scenarios::air_search_hour;
#[cfg(test)]
use aoww_core::testkit::scenarios::air_zone_in_range;
use aoww_core::testkit::scenarios::aircraft_wing_batches;
use aoww_core::testkit::scenarios::is_air_base_of;
use aoww_core::testkit::scenarios::model_air_combat;
use aoww_core::testkit::scenarios::step_air;
use aoww_core::testkit::steps::assign_aircraft_models;
use aoww_core::testkit::steps::change_named_aircraft_stock;
use aoww_core::testkit::steps::new_wing;
use aoww_core::testkit::steps::service_source;
use aoww_core::testkit::steps::synchronize_aircraft_service;
use aoww_sim_naval_air::air_combat::{group_role, take_sortie_planes};
use aoww_sim_naval_air::air_hour_runtime::air_hour_wing_combat_allowed;
use aoww_sim_naval_air::aircraft_designs::aircraft_coverage_inputs;
use aoww_sim_naval_air::aircraft_service::commit_aircraft_service_with_crew;
use aoww_sim_naval_air::aircraft_service::transfers::prepare_aircraft_role;
use std::collections::BTreeMap;
use std::sync::Arc;

const FIGHTER_36: AirStats = AirStats { attack: 18.0, defence: 10.0, agility: 50.0, speed: 500.0 };
const CAS_36: AirStats = AirStats { attack: 6.0, defence: 14.0, agility: 35.0, speed: 390.0 };
const BOMBER_36: AirStats = AirStats { attack: 50.0, defence: 25.0, agility: 5.0, speed: 400.0 };

fn force(owner: u16, fighters_as: u32, fighters_int: u32, cas: u32, bombers: u32) -> Force {
    Force { owner, fighters_as, fighters_int, cas, bombers, stats: [FIGHTER_36, CAS_36, BOMBER_36] }
}

fn d() -> aoww_core::defines::Defines {
    aoww_core::defines::Defines::default()
}

/// Average planes lost per day by `owner` over `days` days of the same fight
/// (the dither makes single days integers; the mean is the continuous value).
fn mean_losses(forces: &[Force], owner: u16, days: u32, pick: fn(&Losses) -> u32) -> f64 {
    let mut sum = 0u64;
    for day in 0..days {
        for l in settle(3, day, forces, |_, _| true, &aoww_sim_naval_air::air_combat::rules(&d())).iter().filter(|l| l.owner == owner) {
            sum += pick(l) as u64;
        }
    }
    sum as f64 / days as f64
}

// ----- the settlement in a world -----------------------------------------------------

const COLS: usize = 12;
const ROWS: usize = 6;

/// Three countries (GER, POL, FRA) on a grid with several air zones, no wars.
/// The data defines no aircraft, so every plane flies the neutral model.
fn world3() -> (World, [u16; 3]) {
    let mut data = aoww_core::testkit::grid_data(COLS, ROWS, &["GER", "POL", "FRA"], 2, 2);
    data.defines.air_zone_px = 30.0;
    // Settlement/count tests isolate weather and darkness; their effects are
    // covered by air_operations_tests.
    data.defines.air_blizzard_efficiency = 1.0;
    data.defines.air_rain_efficiency = 1.0;
    data.defines.air_attack_night_factor = 1.0;
    aoww_core::testkit::full_air_detection(&mut data.defines);
    // These fixtures check sortie, cap and allocation mechanics with hand values in 60s.
    data.defines.air_plane_hp_per_defence = 60.0;
    data.defines.air_wing_experience_min = Default::default();
    data.defines.air_wing_experience_max = Default::default();
    let w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(COLS, ROWS, 0)), &data, WarMode::None, 1.0);
    (w, [data.tag("GER").unwrap(), data.tag("POL").unwrap(), data.tag("FRA").unwrap()])
}

fn wing(id: u32, owner: u16, t: AirWingType, count: u32, mission: AirMission, efficiency: u8) -> AirWing {
    AirWing {
        id,
        owner,
        base_state: 0,
        wing_type: t,
        count,
        target_zone: Some(1),
        mission,
        mission_efficiency: efficiency,
        days_in_zone: if efficiency == 10 { 0 } else { 90 },
    }
}

#[test]
fn air_combat_low_efficiency_wings_lose_planes_at_the_rate_of_their_sorties() {
    let (mut w, [ger, pol, _]) = world3();
    w.wars.declare(ger, pol);
    // GER: 1000 fighters at 10% efficiency = 100 sortie planes; POL: 1000 at full.
    w.air.wings = vec![
        wing(1, ger, AirWingType::Fighter, 1000, AirMission::AirSuperiority, 10),
        wing(2, pol, AirWingType::Fighter, 1000, AirMission::AirSuperiority, 100),
    ];
    aoww_core::sim::air_wing_names::reconcile_air_wing_names(&mut w);
    w.pools.fighters[ger as usize] = 1000;
    w.pools.fighters[pol as usize] = 1000;
    legal_bases(&mut w);
    aoww_core::testkit::scenarios::air_combat(&mut w);
    // Neutral stats (attack = defence = 1, 60 damage points per plane): GER shoots with 100 planes at POL's 1000:
    // 100 * 0.2 * 3 / 60 = 1.0; POL's 1000 are capped to 3 per GER plane: 300 * 0.2 * 3 / 60 = 3.0.
    // Physical counts keep the idle planes.
    assert_eq!(w.pools.fighters[pol as usize], 999);
    assert_eq!(w.pools.fighters[ger as usize], 997);
    assert_eq!(w.air.wings.iter().find(|x| x.id == 1).unwrap().count, 997);
    assert_eq!(w.air.wings.iter().find(|x| x.id == 2).unwrap().count, 999);
}

#[test]
fn air_combat_fuel_shortage_is_counted_once() {
    let (mut w, [ger, pol, _]) = world3();
    w.wars.declare(ger, pol);
    w.pools.fuel[ger as usize] = 0;
    w.pools.fuel[pol as usize] = 1000;
    let mut a = wing(1, ger, AirWingType::Fighter, 400, AirMission::AirSuperiority, 100);
    a.days_in_zone = 90;
    w.air.wings = vec![a, wing(2, pol, AirWingType::Fighter, 100, AirMission::AirSuperiority, 100)];
    aoww_core::sim::air_wing_names::reconcile_air_wing_names(&mut w);
    w.air.wings[1].base_state = (0..w.st.states.len()).find(|&s| is_air_base_of(&w, s, CountryId(pol))).unwrap() as u16;
    w.pools.fighters[ger as usize] = 400;
    w.pools.fighters[pol as usize] = 100;
    step_air(&mut w);
    let eff = w.air.wings[0].mission_efficiency;
    assert_eq!(eff, 25, "the fuel multiplier is in the efficiency");
    legal_bases(&mut w);
    aoww_core::testkit::scenarios::air_combat(&mut w);
    // 400 * 25% = 100 sortie planes against 100: 100 * 0.2 * 3 / 60 = 1.0 each way (not 25 sortie planes, which would be 0.25).
    assert_eq!(w.pools.fighters[ger as usize], 399);
    assert_eq!(w.pools.fighters[pol as usize], 99);
}

#[test]
fn air_combat_losses_come_off_the_wings_that_flew_and_the_reserve_is_untouched() {
    let (mut w, [ger, pol, _]) = world3();
    w.wars.declare(ger, pol);
    let mut other_zone = wing(3, ger, AirWingType::StrategicBomber, 50, AirMission::StrategicBombing, 100);
    other_zone.target_zone = Some(2);
    w.air.wings = vec![
        wing(1, ger, AirWingType::StrategicBomber, 100, AirMission::StrategicBombing, 100),
        wing(2, ger, AirWingType::Fighter, 60, AirMission::None, 100), // standby
        other_zone,
        wing(4, pol, AirWingType::Fighter, 400, AirMission::Interception, 100),
    ];
    aoww_core::sim::air_wing_names::reconcile_air_wing_names(&mut w);
    w.pools.bombers[ger as usize] = 250; // 150 deployed, 100 in the reserve
    w.pools.fighters[ger as usize] = 60;
    w.pools.fighters[pol as usize] = 400;
    legal_bases(&mut w);
    let world_key = &w as *const World as usize;
    let ((), observed) =
        aoww_air_combat::loss_witness::capture_bomber_losses(world_key, ger, || aoww_core::testkit::scenarios::air_combat(&mut w));
    assert_eq!(observed, 3, "bomber loss witness must observe the actual three-plane combat debit");
    // 400 interceptors, capped to 3 per bomber (300 shoot): 300 * 0.2 * 3 / 60 = 3 bombers lost, all from the zone-1 wing.
    assert_eq!(w.air.wings.iter().find(|x| x.id == 1).unwrap().count, 97);
    assert_eq!(w.air.wings.iter().find(|x| x.id == 3).unwrap().count, 50);
    assert_eq!(w.air.wings.iter().find(|x| x.id == 2).unwrap().count, 60);
    assert_eq!(w.pools.bombers[ger as usize], 247);
    assert_eq!(aoww_core::sim::air_navy::reserves(&w)[ger as usize].bombers, 100, "reserve planes are not in the fight");
    // The bombers fire back (neutral stats): 100 * 0.2 * 3 / 60 = 1 interceptor.
    assert_eq!(w.pools.fighters[pol as usize], 399);
    assert_eq!(w.pools.fighters[ger as usize], 60);
}

#[test]
fn air_combat_named_bomber_loss_witness_matches_committed_physical_debit() {
    let (mut w, [ger, pol, _]) = world3();
    // Explicit synthetic inventory: only this named bomber batch and its opponent fly.
    w.air.wings.clear();
    aoww_core::sim::air_wing_names::reconcile_air_wing_names(&mut w);
    w.pools.fighters.fill(0);
    w.pools.cas.fill(0);
    w.pools.bombers.fill(0);
    w.pools.scouts.fill(0);
    w.pools.transports.fill(0);
    w.air.air_service.aircraft_service = Default::default();
    w.state_grid.weather.fill(WeatherCondition::Clear);
    w.pools.fuel.fill(1_000_000);
    w.wars.declare(ger, pol);

    let model = w.equipment.next_design_id;
    w.equipment.next_design_id += 1;
    w.equipment.equipment_designs[ger as usize].push(equipment_designs::EquipmentDesign {
        id: model,
        version: 1,
        name: "Neutral bomber loss calibration".into(),
        kind: Some(EquipmentType::Bomber),
        ready: true,
        plan: aoww_core::equipment::DesignPlan {
            equipment: "synthetic_bomber_equipment".into(),
            complete: true,
            ic_cost: 1000,
            stats: BTreeMap::from([
                ("air_attack".into(), 1.0),
                ("air_defence".into(), 1.0),
                ("air_agility".into(), 1.0),
                ("maximum_speed".into(), 1.0),
                ("air_range".into(), 10_000.0),
                ("fuel_consumption".into(), 1.0),
                ("reliability".into(), 1.0),
            ]),
            ..Default::default()
        },
        ..Default::default()
    });
    change_named_aircraft_stock(&mut w, CountryId(ger), model, EquipmentType::Bomber, 150).unwrap();
    let mut bomber = new_wing(&mut w, CountryId(ger), 0, AirWingType::StrategicBomber, 100);
    bomber.mission = AirMission::StrategicBombing;
    bomber.target_zone = Some(1);
    bomber.days_in_zone = 90;
    let bomber_id = bomber.id;
    let mut interceptor = new_wing(&mut w, CountryId(pol), 0, AirWingType::Fighter, 400);
    interceptor.mission = AirMission::Interception;
    interceptor.target_zone = Some(1);
    interceptor.days_in_zone = 90;
    w.air.wings = vec![bomber, interceptor];
    aoww_core::sim::air_wing_names::reconcile_air_wing_names(&mut w);
    w.pools.fighters[pol as usize] = 400;
    legal_bases(&mut w);
    assign_aircraft_models(&mut w, CountryId(ger), bomber_id, &[(Some(model), 100)]).unwrap();
    assert_eq!(w.air.air_service.aircraft_service.named_stock(ger, model), 50);
    aoww_core::testkit::fuel_fixture_airports(&mut w);
    for wing in &w.air.wings {
        let assessment = aoww_core::sim::air_operations::air_mission_assessment(&w, wing);
        assert_eq!(assessment, air_mission_base_assessment(&w, wing), "calibration wing must be fully fuelled");
        assert!(assessment.blocked.is_none());
        assert_eq!(assessment.sorties, wing.count, "calibration requires every physical plane to fly");
        assert_eq!(wing.mission_efficiency, 100);
    }

    let world_key = &w as *const World as usize;
    let ((handled, accepted), observed) = aoww_air_combat::loss_witness::capture_bomber_losses(world_key, ger, || model_air_combat(&mut w));
    assert!(handled.contains(&1) && accepted.contains(&1), "the named-model backend must accept the calibration zone");
    // Neutral stats and 300 capped attackers: 300 * 0.2 * 3 / 60 = 3 actual bomber debits.
    assert_eq!(observed, 3);
    assert_eq!(w.air.wings.iter().find(|wing| wing.id == bomber_id).unwrap().count, 97);
    assert_eq!(w.pools.bombers[ger as usize], 147);
    assert_eq!(w.air.air_service.aircraft_service.wing_assignment(bomber_id).unwrap().batch_of(Some(model)), Some(97));
    assert_eq!(w.air.air_service.aircraft_service.named_stock(ger, model), 50, "reserve aircraft must remain untouched");
    assert_eq!(w.pools.fighters[pol as usize], 399);
    w.air.air_service.aircraft_service.check_invariants(&service_source(&w)).unwrap();
}

// ----- real game data ------------------------------------------------------------------

fn set_techs(w: &mut World, c: u16, ids: &[&str], value: bool) {
    for id in ids {
        let i = w.st.tech.index(id).unwrap_or_else(|| panic!("technology {id}")) as usize;
        w.research.researched[c as usize][i] = value;
    }
}

fn model(w: &World, c: u16, role: AirWingType) -> (String, AirStats) {
    w.st.equipment.aircraft.representative_model(&w.st.tech, &w.research.researched[c as usize], role).unwrap()
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn air_combat_representative_model_follows_the_countrys_research() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    assert_eq!(w.st.defines.air_wing_max_stats_speed, 800.0);
    let ger = data.tag("GER").unwrap();
    let (name, full) = model(&w, ger, AirWingType::Fighter);
    assert_eq!(name, "small_plane_airframe_1", "Germany starts with the 1936 modular airframe");
    assert!(full.attack > 0.0);
    // Without the cannon technology the best researched gun is weaker.
    set_techs(&mut w, ger, &["aa_cannon_1"], false);
    let (_, weaker) = model(&w, ger, AirWingType::Fighter);
    assert!(weaker.attack < full.attack, "{weaker:?} vs {full:?}");
    // Without the improved engine the speed drops (the engine multiplies it).
    set_techs(&mut w, ger, &["engines_2"], false);
    let (_, slower) = model(&w, ger, AirWingType::Fighter);
    assert!(slower.speed < weaker.speed, "{slower:?} vs {weaker:?}");
    // Without the 1936 airframe the older one is flown, and its defence is lower.
    set_techs(&mut w, ger, &["basic_small_airframe", "early_fighter", "fighter1"], false);
    let (old_name, old) = model(&w, ger, AirWingType::Fighter);
    assert_ne!(old_name, "small_plane_airframe_1");
    assert!(old.defence < full.defence, "{old:?}");
    // A tougher target takes less damage: the same attackers lose fewer planes against the 1936 airframe.
    let fight = |defender: AirStats| {
        // The stats carry AIR_ATTACK_FACTOR; undo it so a 200-plane fight does not wipe both sides out.
        let mut x = force(0, 200, 0, 0, 0);
        x.stats[FIGHTER] = AirStats { attack: full.attack / aoww_data::defines::AIR_ATTACK_FACTOR as f32, ..full };
        let mut y = force(1, 200, 0, 0, 0);
        y.stats[FIGHTER] = AirStats { attack: defender.attack / aoww_data::defines::AIR_ATTACK_FACTOR as f32, ..defender };
        mean_losses(&[x, y], 1, 2000, |l| l.fighters)
    };
    assert!(fight(old) > fight(full));
    // Fixed legacy models are used when that is what the country researched (a start without the DLC).
    let pol = data.tag("POL").unwrap();
    set_techs(&mut w, pol, &["early_fighter", "fighter1"], true);
    set_techs(&mut w, pol, &["basic_small_airframe", "iw_small_airframe"], false);
    assert_eq!(model(&w, pol, AirWingType::Fighter).0, "fighter_equipment_1");
}

/// Germany bombing Poland over one air zone with escorts, interceptors and CAS, mature wings.
fn raid_world() -> Option<(World, u16, u16)> {
    // 40 escorts cover only about a third of the strike planes, so the raid is exposed to interception.
    raid_world_with_escorts(40)
}

fn raid_world_with_escorts(escorts: u32) -> Option<(World, u16, u16)> {
    let (mut w, data) = aoww_core::testkit::real_world(WarMode::None)?;
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    // Keep the explicit raid orders: NAVAL also disables these countries' naval AI.
    // Preserve every other legacy rule, including those of other countries.
    let legacy_before = w.st.ai_legacy.clone();
    let mut legacy_expected = legacy_before.clone();
    for owner in [ger, pol] {
        legacy_expected[owner as usize] |= ai_rules::NAVAL;
    }
    Arc::make_mut(&mut w.st).ai_legacy = legacy_expected.clone();
    assert_eq!(w.st.ai_legacy, legacy_expected, "raid AI legacy flags must preserve all other rules");
    w.wars.declare(ger, pol);
    // An air-only fixture: without German ground forces no airfield changes hands during
    // the 20-day run (the border-state Polish base was otherwise captured around day 12).
    w.divisions.retain(|d| d.owner != ger);
    w.army_command.armies.retain(|a| a.owner != ger);
    // This fixture isolates escort allocation from detection, fuel and crowding.
    aoww_core::testkit::full_air_detection(Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines));
    w.state_grid.weather.fill(WeatherCondition::Clear);
    w.pools.fuel[ger as usize] = 1_000_000;
    w.pools.fuel[pol as usize] = 1_000_000;
    let bases = |owner| (0..w.st.states.len()).filter(|&s| is_air_base_of(&w, s, owner)).map(|s| s as u16).collect::<Vec<_>>();
    let (own_bases, enemy_bases) = (bases(CountryId(ger)), bases(CountryId(pol)));
    // Materialize the actual wings before selecting a region so coverage uses
    // their physical model batches and each wing's own mission.
    let mut wings = Vec::new();
    let mut add = |w: &mut World, owner: u16, base: u16, t: AirWingType, count: u32, mission: AirMission| {
        let mut x = new_wing(w, CountryId(owner), base, t, count);
        x.mission = mission;
        x.days_in_zone = 90;
        wings.push(x);
    };
    add(&mut w, ger, own_bases[0], AirWingType::StrategicBomber, 100, AirMission::StrategicBombing);
    add(&mut w, ger, own_bases[0], AirWingType::StrategicBomber, 60, AirMission::LogisticsStrike);
    if escorts > 0 {
        add(&mut w, ger, own_bases[0], AirWingType::Fighter, escorts, AirMission::AirSuperiority);
    }
    add(&mut w, ger, own_bases[0], AirWingType::CAS, 80, AirMission::CloseAirSupport);
    add(&mut w, pol, enemy_bases[0], AirWingType::Fighter, 100, AirMission::Interception);
    add(&mut w, pol, enemy_bases[0], AirWingType::Fighter, 100, AirMission::AirSuperiority);
    w.air.wings = wings;
    // Native carrier assignments refer to the wings we just replaced. The CLI
    // saves on day zero, before the first daily reconciliation.
    aoww_core::testkit::scenarios::reconcile_carrier_air_wings(&mut w);
    aoww_core::sim::air_wing_names::reconcile_air_wing_names(&mut w);
    for (c, f, cas, b) in [(ger, escorts as i32, 80, 160), (pol, 200, 0, 0)] {
        w.pools.fighters[c as usize] = f;
        w.pools.cas[c as usize] = cas;
        w.pools.bombers[c as usize] = b;
    }
    // This native-data fixture replaces every wing and explicitly sets its own
    // synthetic aircraft totals; the old native inventory belongs to the
    // displaced formation and must not be assigned to these planes.
    w.air.air_service.aircraft_service = Default::default();
    let roles: std::collections::BTreeSet<_> = w
        .air
        .wings
        .iter()
        .map(|wing| (wing.owner, aoww_sim_naval_air::aircraft_service::service_role(wing.wing_type).expect("raid wing has a service role")))
        .collect();
    let source = service_source(&w);
    let mut ledger = w.air.air_service.aircraft_service.clone();
    for (owner, role) in roles {
        prepare_aircraft_role(&w, &mut ledger, owner, role, &source)
            .unwrap_or_else(|error| panic!("raid aircraft materialization failed for owner {owner} role {role:?}: {error}"));
    }
    commit_aircraft_service_with_crew(&mut w, aoww_core::sim::naval_air_rules(), ledger, true)
        .unwrap_or_else(|error| panic!("raid aircraft materialization commit failed: {error}"));

    let mut choice = None;
    for gb in own_bases {
        for &pb in &enemy_bases {
            let candidates: Vec<_> = w
                .air
                .wings
                .iter()
                .map(|wing| {
                    let mut candidate = *wing;
                    candidate.base_state = if wing.owner == ger { gb } else { pb };
                    (candidate, aircraft_coverage_inputs(&w, aoww_core::sim::naval_air_rules(), &candidate))
                })
                .collect();
            let mut areas = std::collections::BTreeMap::<u16, (Vec<f64>, u64, bool)>::new();
            for (p, &zone) in w.st.prov_air_zone.iter().enumerate() {
                let weight = aoww_core::testkit::scenarios::province_weight(&w.st, p);
                if zone == NONE || weight == 0 {
                    continue;
                }
                let coverage: Vec<_> = candidates
                    .iter()
                    .map(|(wing, inputs)| aoww_sim_naval_air::aircraft_designs::coverage_fraction_with(&w.st, wing, inputs, p))
                    .collect();
                let area = areas.entry(zone).or_insert_with(|| (vec![0.0; candidates.len()], 0, false));
                area.1 += weight;
                for (total, fraction) in area.0.iter_mut().zip(&coverage) {
                    *total += *fraction * weight as f64;
                }
                area.2 |= coverage.iter().all(|fraction| *fraction > 0.0);
            }
            // Require an actual shared province for all roles, and sufficient
            // escort coverage for every strike wing when escorts are present.
            for (zone, (coverage, total_weight, shared)) in areas {
                let escort = candidates.iter().position(|(wing, _)| wing.owner == ger && wing.wing_type == AirWingType::Fighter);
                let covered = escort.is_none_or(|i| {
                    candidates
                        .iter()
                        .enumerate()
                        .all(|(j, (wing, _))| wing.owner != ger || wing.wing_type == AirWingType::Fighter || coverage[i] >= coverage[j])
                });
                if shared && covered {
                    let minimum = coverage.iter().copied().fold(f64::INFINITY, f64::min) / total_weight as f64;
                    if choice.as_ref().is_none_or(|&(_, _, _, previous)| minimum > previous) {
                        choice = Some((gb, pb, zone, minimum));
                    }
                }
            }
        }
    }
    let (gb, pb, zone, minimum_coverage) = choice.expect("all actual raid wings can fly in the same native airspace");
    println!("AIR_RAID_SELECTED ger_base={gb} pol_base={pb} zone={zone} min_coverage={minimum_coverage}");
    w.buildings.state_air_base[gb as usize] = u8::MAX;
    w.buildings.state_air_base[pb as usize] = u8::MAX;
    for wing in &mut w.air.wings {
        wing.base_state = if wing.owner == ger { gb } else { pb };
        wing.target_zone = Some(zone);
    }
    let fuel_before = [ger, pol].map(|owner| {
        let i = owner as usize;
        aoww_logistics::fuel::national_available(w.pools.fuel[i], w.air.fuel_carry[i])
    });
    let transferred = |w: &World, owner| -> u128 {
        w.logistics.airport_fuel_buffers.iter().filter(|row| row.owner == owner).map(|row| row.transferred_micro as u128).sum()
    };
    let transferred_before = [ger, pol].map(|owner| transferred(&w, owner));
    aoww_core::testkit::fuel_fixture_airports(&mut w);
    for (index, owner) in [ger, pol].into_iter().enumerate() {
        let i = owner as usize;
        let after = aoww_logistics::fuel::national_available(w.pools.fuel[i], w.air.fuel_carry[i]);
        let debit = fuel_before[index].checked_sub(after).expect("raid airport refill increased national fuel");
        let airport_delta = transferred(&w, owner).checked_sub(transferred_before[index]).expect("raid airport transfer ledger decreased");
        assert_eq!(debit as u128, airport_delta, "raid airport refill conservation for owner {owner}");
    }
    for wing in &w.air.wings {
        let assessment = aoww_core::sim::air_operations::air_mission_assessment(&w, wing);
        let fuel_free = air_mission_base_assessment(&w, wing);
        assert_eq!(
            assessment,
            fuel_free,
            "raid wing {} owner {} base {} is not fully fuelled: assessment={assessment:?} base_assessment={fuel_free:?} airport_available_micro={}",
            wing.id,
            wing.owner,
            wing.base_state,
            air_fuel_available_micro(&w, wing)
        );
        assert!(
            assessment.blocked.is_none() && assessment.sorties > 0,
            "raid wing {} owner {} must fly after airport refill: {assessment:?}",
            wing.id,
            wing.owner
        );
    }
    Some((w, ger, pol))
}

type RaidLog = (u64, Vec<(i32, i32, i32, i32, i32)>, u64);

fn raid_log(threads: usize, days: usize) -> Option<RaidLog> {
    let (mut w, ger, pol) = raid_world()?;
    Some(rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
        let original = w.air.wings.clone();
        let coverage: Vec<_> = original.iter().map(|wing| {
            let a = aoww_core::sim::air_operations::air_mission_assessment(&w, wing);
            (wing.id, wing.owner, wing.wing_type, wing.mission, a.coverage, a.sorties)
        }).collect();
        let min_coverage = coverage.iter().map(|row| row.4).fold(f64::INFINITY, f64::min);
        println!("AIR_RAID_FIXTURE threads={threads} min_coverage={min_coverage} wings={coverage:?}");
        let original_reach: Vec<_> = original.iter().map(|wing| (aircraft_wing_batches(&w, wing), aircraft_coverage_inputs(&w, aoww_core::sim::naval_air_rules(), wing))).collect();
        let world_key = &w as *const World as usize;
        let ((checksum, log), bomber_losses) = aoww_air_combat::loss_witness::capture_bomber_losses(world_key, ger, || {
            let mut log = Vec::new();
            for day in 0..days {
                let flight_day = w.day;
                assert!(w.wars.at_war(ger, pol) && w.alive[ger as usize] && w.alive[pol as usize],
                    "raid war/alive before step: day={flight_day} ger={ger} pol={pol}");
                // This world belongs only to this run. Keep the address observed by the
                // loss witness stable and fail immediately if any day is rejected.
                aoww_core::sim::world_day::try_step_day_in_transaction(&mut w).unwrap();
                if day < 2 {
                    let wings: Vec<_> = w.air.wings.iter().filter(|wing| wing.owner == ger || wing.owner == pol).map(|wing| {
                        let a = air_mission_base_assessment(&w, wing);
                        (wing.id, wing.owner, wing.mission, wing.count, a.coverage, a.weather, a.efficiency, a.sorties, a.blocked)
                    }).collect();
                    println!("AIR_RAID_DAY day={flight_day} war={} alive=({},{}) last_search_hour={:?} last_combat_hour={:?} flights={:?} combat_receipts={:?} wings={wings:?}",
                        w.wars.at_war(ger, pol), w.alive[ger as usize], w.alive[pol as usize],
                        w.air.hour_runtime.last_search_hour, w.air.hour_runtime.last_combat_hour,
                        w.air.wing_flights, w.air.hour_runtime.combat_receipts);
                }
                assert!(w.wars.at_war(ger, pol) && w.alive[ger as usize] && w.alive[pol as usize],
                    "raid war/alive after step: day={flight_day} ger={ger} pol={pol}");
                for (expected, initial_reach) in original.iter().zip(&original_reach) {
                    if let Some(actual) = w.air.wings.iter().find(|wing| wing.id == expected.id) {
                        let flight = w.air.wing_flights.iter().find(|flight| {
                            flight.wing == expected.id && flight.owner == expected.owner && flight.last_day == Some(flight_day)
                        });
                        assert!(
                            flight.is_some_and(|record| !record.fuel_shortfall && record.sorties > 0),
                            "raid fuel flight missing, short or zero sorties: day={flight_day} wing={} base={} holder={} threads={threads} flight={flight:?} actual={actual:?} prior_flight={:?} assessment={:?} base_assessment={:?} alive={:?} legal_base={} initial_reach={initial_reach:?} current_batches={:?} current_reach={:?}",
                            expected.id,
                            expected.base_state,
                            aoww_core::sim::world_map_state::state_holder(&w, actual.base_state as usize),
                            w.air.wing_flights.iter().find(|record| record.wing == expected.id),
                            aoww_core::sim::air_operations::air_mission_assessment(&w, actual),
                            air_mission_base_assessment(&w, actual),
                            w.alive.get(actual.owner as usize),
                            is_air_base_of(&w, actual.base_state as usize, CountryId(actual.owner)),
                            aircraft_wing_batches(&w, actual),
                            aircraft_coverage_inputs(&w, aoww_core::sim::naval_air_rules(), actual)
                        );
                        assert_eq!(
                            (actual.owner, actual.base_state, actual.wing_type, actual.mission, actual.target_zone),
                            (expected.owner, expected.base_state, expected.wing_type, expected.mission, expected.target_zone),
                            "raid order changed: day={day} wing={} threads={threads}",
                            expected.id
                        );
                    }
                }
                for expected in &original {
                    if w.air.wings.iter().any(|wing| wing.id == expected.id) {
                        // This receipt proves accepted combat exposure, not an actual loss.
                        assert!(w.air.hour_runtime.combat_receipts.iter().any(|receipt| receipt.wing == expected.id
                            && receipt.owner == expected.owner && receipt.day == flight_day && receipt.lease_planes > 0),
                            "raid combat admission missing: day={flight_day} wing={} owner={} last_search={:?} last_combat={:?} receipts={:?}",
                            expected.id, expected.owner, w.air.hour_runtime.last_search_hour,
                            w.air.hour_runtime.last_combat_hour, w.air.hour_runtime.combat_receipts);
                    }
                }
                let (g, p) = (ger as usize, pol as usize);
                log.push((
                    w.pools.bombers[g],
                    w.pools.fighters[g],
                    w.pools.cas[g],
                    w.pools.fighters[p],
                    w.air.wings.iter().map(|x| x.mission_efficiency as i32).sum(),
                ));
            }
            (aoww_core::sim::world_day::checksum(&w), log)
        });
        (checksum, log, bomber_losses)
    }))
}

#[test]
#[cfg_attr(
    any(not(feature = "real-data-tests"), not(feature = "slow-tests")),
    ignore = "long real-data simulation; run with --features real-data-tests,slow-tests (final acceptance)"
)]
fn air_combat_real_data_raid_is_identical_on_one_and_eight_threads_for_20_days() {
    let Some(one) = raid_log(1, 20) else { return };
    let eight = raid_log(8, 20).unwrap();
    println!("AIR_RAID_ACCEPTANCE threads=1 days=20 checksum={} gross_bomber_losses={}", one.0, one.2);
    println!("AIR_RAID_ACCEPTANCE threads=8 days=20 checksum={} gross_bomber_losses={}", eight.0, eight.2);
    assert_eq!(one, eight);
    assert!(one.2 > 0, "raid had no actual air-to-air bomber debit: {}", one.2);
    // Keep the original end-of-day stock witness as well as the actual combat debit.
    let log = &one.1;
    assert!(log.iter().any(|&(b, ..)| b < 160), "no bomber was ever lost: {log:?}");
    assert!(log.iter().all(|&(b, f, c, p, _)| b >= 0 && f >= 0 && c >= 0 && p >= 0));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn air_combat_real_data_escorts_change_the_outcome_of_the_same_raid() {
    let Some((full_base, ger, _)) = raid_world_with_escorts(120) else { return };
    let mut unescorted_base = full_base.clone();
    let original: Vec<_> = full_base
        .air
        .wings
        .iter()
        .filter(|wing| !(wing.owner == ger && wing.wing_type == AirWingType::Fighter))
        .map(|wing| (*wing, aircraft_wing_batches(&full_base, wing)))
        .collect();
    let removed: u32 = unescorted_base
        .air
        .wings
        .iter()
        .filter(|wing| wing.owner == ger && wing.wing_type == AirWingType::Fighter)
        .map(|wing| wing.count)
        .sum();
    assert_eq!(removed, 120, "raid must remove exactly the original escort formation");
    unescorted_base.air.wings.retain(|wing| !(wing.owner == ger && wing.wing_type == AirWingType::Fighter));
    unescorted_base.pools.fighters[ger as usize] =
        unescorted_base.pools.fighters[ger as usize].checked_sub(removed as i32).expect("raid escort removal underflow");
    synchronize_aircraft_service(&mut unescorted_base).expect("raid escort removal must synchronize aircraft inventory");
    aoww_core::sim::air_wing_names::reconcile_air_wing_names(&mut unescorted_base);
    let remaining: Vec<_> = unescorted_base.air.wings.iter().map(|wing| (*wing, aircraft_wing_batches(&unescorted_base, wing))).collect();
    assert_eq!(remaining, original, "removing escorts must preserve every other wing, order and batch");
    for wing in &unescorted_base.air.wings {
        let actual = aoww_core::sim::air_operations::air_mission_assessment(&unescorted_base, wing);
        let base = air_mission_base_assessment(&unescorted_base, wing);
        assert_eq!(actual, base, "unescorted raid wing {} must remain fully funded", wing.id);
        assert!(actual.blocked.is_none() && actual.sorties > 0, "unescorted raid wing {} must remain able to fly: {actual:?}", wing.id);
    }
    let fight = || {
        let mut w = full_base.clone();
        legal_bases(&mut w);
        for hour in 0..=8 {
            w.event_queue.script_military_hour = Some(hour);
            air_search_hour(&mut w, hour);
            if hour == 8 {
                let rows = w
                    .air
                    .wings
                    .iter()
                    .map(|wing| {
                        let a = aoww_core::sim::air_operations::air_mission_assessment(&w, wing);
                        (
                            wing.owner,
                            wing.wing_type,
                            wing.mission,
                            wing.count,
                            a.coverage,
                            a.efficiency,
                            a.sorties,
                            air_hour_wing_combat_allowed(&w, wing.id),
                        )
                    })
                    .collect::<Vec<_>>();
                let escort_sorties = rows
                    .iter()
                    .filter(|r| r.0 == ger && r.1 == AirWingType::Fighter && r.2 == AirMission::AirSuperiority)
                    .map(|r| r.6 as u64)
                    .sum::<u64>();
                let strike_sorties = rows
                    .iter()
                    .filter(|r| r.0 == ger && matches!(r.1, AirWingType::CAS | AirWingType::StrategicBomber))
                    .map(|r| r.6 as u64)
                    .sum::<u64>();
                assert!(rows.iter().all(|r| r.7), "all raid roles must be eligible at the mature window: {rows:?}");
                assert!(
                    strike_sorties > 0 && escort_sorties as f64 * w.st.defines.air_escort_factor as f64 >= strike_sorties as f64,
                    "actual escort budget must cover the actual strike sorties: factor={} roles={rows:?}",
                    w.st.defines.air_escort_factor
                );
            }
            air_combat_hour(&mut w, hour);
        }
        (160 - w.pools.bombers[ger as usize], 80 - w.pools.cas[ger as usize], 120 - w.pools.fighters[ger as usize])
    };
    // 120 escorts cover all 240 strike planes (one escort covers two): nothing is aimed at the bombers or the CAS.
    let (bomber_full, cas_full, escort_full) = fight();
    assert_eq!((bomber_full, cas_full), (0, 0));
    assert!(escort_full >= 0);
    // With no escorts the strike planes take the fire: over many seeds of the same raid they lose planes.
    let mut lost = 0;
    for day in 0..60 {
        let mut w = unescorted_base.clone();
        w.day = day;
        legal_bases(&mut w);
        for hour in 0..=8 {
            w.event_queue.script_military_hour = Some(day as u64 * 24 + hour);
            air_search_hour(&mut w, day as u64 * 24 + hour);
            air_combat_hour(&mut w, day as u64 * 24 + hour);
        }
        lost += (160 - w.pools.bombers[ger as usize]) + (80 - w.pools.cas[ger as usize]);
    }
    assert!(lost > 0, "an unescorted raid loses nothing in 60 days");
}

#[test]
#[cfg_attr(
    any(not(feature = "real-data-tests"), not(feature = "slow-tests")),
    ignore = "long real-data simulation; run with --features real-data-tests,slow-tests (final acceptance)"
)]
fn air_combat_real_data_mid_recovery_save_and_reload_continue_identically() {
    let Some((mut w, ger, _)) = raid_world() else { return };
    let path = aoww_core::testkit::TempSave::new("save");
    aoww_core::sim::save_state::save_to(&w, &path).expect("the day-zero CLI fixture must be savable");
    for _ in 0..3 {
        aoww_core::sim::world_day::step_day(&mut w);
    }
    // Move the German fighters to another zone: the region penalty restarts and recovers over the next days.
    let id = w.air.wings.iter().find(|x| x.owner == ger && x.wing_type == AirWingType::Fighter).map(|x| x.id).unwrap();
    let (home, base) = {
        let x = w.air.wings.iter().find(|x| x.id == id).unwrap();
        (x.target_zone.unwrap(), x.base_state)
    };
    let other = (0..w.st.num_air_zones as u16).find(|&z| z != home && air_zone_in_range(&w, AirWingType::Fighter, base, z)).unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::AirNavy(aoww_core::sim::AirNavyCommand::SetAirMission {
            owner: CountryId(ger),
            wing_id: id,
            mission: AirMission::AirSuperiority,
            target_zone: Some(other),
        })],
    );
    aoww_core::sim::world_day::step_day(&mut w);
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let (mut loaded, _, _) = raid_world().unwrap();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&w), aoww_core::sim::world_day::checksum(&loaded));
    let track = |w: &mut World| -> Vec<(i32, u8, u32)> {
        (0..8)
            .map(|_| {
                aoww_core::sim::world_day::step_day(w);
                let x = w.air.wings.iter().find(|x| x.id == id);
                (w.pools.bombers[ger as usize], x.map_or(0, |x| x.mission_efficiency), x.map_or(0, |x| x.count))
            })
            .collect()
    };
    assert_eq!(track(&mut w), track(&mut loaded));
    assert_eq!(aoww_core::sim::world_day::checksum(&w), aoww_core::sim::world_day::checksum(&loaded));
}

/// `GroupRole::of` is the wing-to-group eligibility the collector applies.
#[test]
fn air_combat_group_role_follows_the_wing_mission_rule() {
    assert_eq!(group_role(AirWingType::Fighter, AirMission::AirSuperiority), Some(GroupRole::AirSuperiority));
    assert_eq!(group_role(AirWingType::Fighter, AirMission::Interception), Some(GroupRole::Interception));
    assert_eq!(group_role(AirWingType::CAS, AirMission::CloseAirSupport), Some(GroupRole::CloseAirSupport));
    assert_eq!(group_role(AirWingType::StrategicBomber, AirMission::StrategicBombing), Some(GroupRole::Bomber));
    assert_eq!(group_role(AirWingType::StrategicBomber, AirMission::LogisticsStrike), Some(GroupRole::Bomber));
    // Standby fighters, mis-missioned CAS and transports do not fight.
    assert_eq!(group_role(AirWingType::Fighter, AirMission::None), None);
    assert_eq!(group_role(AirWingType::CAS, AirMission::AirSuperiority), None);
    assert_eq!(group_role(AirWingType::Transport, AirMission::CloseAirSupport), None);
}

/// Writes the CLI scenario: real data, GER and POL at war with the raid of `raid_world` in the air, saved to the
/// path in `AOWW_SCENARIO_OUT`. Not a test of anything; run with `-- --ignored` to regenerate the CLI evidence.
#[test]
#[ignore]
fn air_combat_write_cli_scenario() {
    let Some(path) = std::env::var_os("AOWW_SCENARIO_OUT") else { return };
    let Some((w, _, _)) = raid_world() else { return };
    aoww_core::sim::save_state::save_to(&w, std::path::Path::new(&path)).unwrap();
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

#[test]
fn losses_are_taken_from_the_wings_in_proportion_not_in_list_order() {
    let wing = |id: u32, count: u32| AirWing { id, count, mission_efficiency: 100, ..AirWing::default() };
    let mut wings = [wing(1, 10), wing(2, 30)];
    take_sortie_planes(wings.iter_mut(), 8);
    assert_eq!((wings[0].count, wings[1].count), (8, 24));
}

#[test]
fn coarse_weather_maps_to_the_four_air_weather_modifiers() {
    use aoww_core::sim::WeatherCondition as W;
    let rules = d();
    assert_eq!(rules.air_weather(W::Clear), aoww_core::defines::AirWeatherEffect::CLEAR);
    assert_eq!(rules.air_weather(W::MonsoonRain).efficiency, rules.air_rain_efficiency);
    assert_eq!(rules.air_weather(W::DeepSnow).accidents, rules.air_blizzard_accidents);
    assert_eq!(rules.air_weather(W::Mud), rules.air_light_rain);
    assert_eq!(rules.air_weather(W::DesertHeat), rules.air_sandstorm);
}

#[path = "air_combat_exile_crew_tests.rs"]
mod exile_crew_tests;
