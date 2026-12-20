//! Positive model-combat debits through real exile nationality and crew transactions.
//! The combat inputs match the existing named neutral-bomber calibration.
use super::{AirStats, COLS, ROWS, legal_bases};
use aoww_core::aircraft_service_runtime::ServiceRole;
use aoww_core::sim::equipment_designs::equipment_designs_valid;
use aoww_core::sim::{
    AirMission, AirWingType, Command, CountryId, EquipmentType, ExileAirCommand, WarMode, WeatherCondition, World, equipment_designs,
};
use aoww_core::testkit::scenarios::air_mission_base_assessment;
use aoww_core::testkit::scenarios::aircraft_batch_property;
use aoww_core::testkit::scenarios::aircraft_wing_batches;
use aoww_core::testkit::scenarios::is_air_base_of;
use aoww_core::testkit::scenarios::model_air_combat;
use aoww_core::testkit::steps::apply_command;
use aoww_core::testkit::steps::change_named_aircraft_stock;
use aoww_core::testkit::steps::new_wing;
use aoww_core::testkit::steps::service_source;
use aoww_sim_naval_air::aircraft_service::commit_aircraft_service_with_crew;
use aoww_sim_politics::exile_air::exile_air_valid;
use aoww_types::res;
use std::collections::BTreeMap;
use std::sync::Arc;

#[test]
fn air_combat_named_exile_crew_losses_commit_without_refund_and_reject_unfunded_growth() {
    // Register the same explicit model in the immutable equipment catalog so
    // save validation can independently reconstruct its canonical plan.
    let temp = std::env::temp_dir().join(format!(
        "aoww-positive-exile-crew-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    std::fs::create_dir(&temp).unwrap();
    let equipment_file = temp.join("equipment.txt");
    std::fs::write(
        &equipment_file,
        r#"equipments = {
        synthetic_bomber_archetype = {
            is_archetype = yes type = strategic_bomber build_cost_ic = 10
        }
        synthetic_bomber_equipment = {
            archetype = synthetic_bomber_archetype
            air_attack = 1 air_defence = 1 air_agility = 1 maximum_speed = 1
            air_range = 10000 fuel_consumption = 1 reliability = 1 manpower = 2
        }
        synthetic_fighter_archetype = {
            is_archetype = yes type = fighter build_cost_ic = 10
        }
        synthetic_fighter_equipment = {
            archetype = synthetic_fighter_archetype
            air_attack = 1 air_defence = 1 air_agility = 1 maximum_speed = 1
            air_range = 700 fuel_consumption = 1 reliability = 1 manpower = 2
        }
    }"#,
    )
    .unwrap();
    let equipment = aoww_core::equipment::load(&temp).unwrap();
    assert_eq!(equipment.kind_of("synthetic_bomber_equipment"), Some(EquipmentType::Bomber));
    let plan = equipment.resolve_design("synthetic_bomber_equipment", None, &BTreeMap::new(), &BTreeMap::new()).unwrap();
    for (key, value) in [
        ("air_attack", 1.0),
        ("air_defence", 1.0),
        ("air_agility", 1.0),
        ("maximum_speed", 1.0),
        ("air_range", 10_000.0),
        ("fuel_consumption", 1.0),
        ("reliability", 1.0),
        ("manpower", 2.0),
    ] {
        assert_eq!(plan.stats.get(key), Some(&value), "canonical fixture must preserve {key}");
    }
    assert_eq!(plan.ic_cost, 1000);
    assert!(plan.complete);
    assert_eq!(plan.resources, [0; res::N]);
    assert!(plan.modules.is_empty() && plan.upgrades.is_empty());
    // Build all static inputs before World::new, so every technology-indexed
    // matrix and the complete save Header have their proper dimensions.
    let mut data = aoww_core::testkit::grid_data(COLS, ROWS, &["GER", "POL", "FRA"], 2, 2);
    data.defines.air_zone_px = 30.0;
    // The aircraft attack stats carry AIR_ATTACK_FACTOR; take it off the damage scale so the hand-computed losses hold.
    data.defines.air_damage_scale /= aoww_data::defines::AIR_ATTACK_FACTOR as f32;
    data.defines.air_blizzard_efficiency = 1.0;
    data.defines.air_rain_efficiency = 1.0;
    data.defines.air_attack_night_factor = 1.0;
    aoww_core::testkit::full_air_detection(&mut data.defines);
    data.defines.air_plane_hp_per_defence = 60.0;
    data.defines.air_wing_experience_min = Default::default();
    data.defines.air_wing_experience_max = Default::default();
    assert_eq!(
        data.defines.transport_plane_fuel.to_bits(),
        1.0f32.to_bits(),
        "explicit fighter fuel preserves the original empty-catalog fallback"
    );
    data.equipment = equipment;
    data.tech = aoww_core::tech::TechData {
        techs: vec![aoww_core::tech::Technology {
            id: "synthetic_neutral_fighter".into(),
            research_cost: 1.0,
            enables: vec!["synthetic_fighter_equipment".into()],
            ..Default::default()
        }],
        id_to_index: std::collections::HashMap::from([("synthetic_neutral_fighter".into(), 0)]),
    };
    let [ger, pol, fra] = [data.tag("GER").unwrap(), data.tag("POL").unwrap(), data.tag("FRA").unwrap()];
    let map = Arc::new(aoww_core::testkit::grid_map(COLS, ROWS, 0));
    let mut w = aoww_core::sim::new_world(map.clone(), &data, WarMode::None, 1.0);
    assert!(w.research.researched.iter().all(|row| row.len() == 1 && !row[0]));
    w.research.researched[pol as usize][0] = true;
    aoww_core::testkit::refresh_fixture_technology_totals(&mut w, pol);
    for (country, row) in w.research.researched.iter().enumerate() {
        assert_eq!(row.len(), 1);
        assert_eq!(row[0], country == pol as usize);
    }
    let (representative, fighter_stats) =
        w.st.equipment.aircraft.representative_model(&w.st.tech, &w.research.researched[pol as usize], AirWingType::Fighter).unwrap();
    assert_eq!(representative, "synthetic_fighter_equipment");
    assert_eq!(
        fighter_stats,
        AirStats { attack: AirStats::NEUTRAL.attack * aoww_data::defines::AIR_ATTACK_FACTOR as f32, ..AirStats::NEUTRAL }
    );
    assert_eq!(
        [fighter_stats.attack.to_bits(), fighter_stats.defence.to_bits(), fighter_stats.agility.to_bits(), fighter_stats.speed.to_bits()],
        [(1.0f32 * aoww_data::defines::AIR_ATTACK_FACTOR as f32).to_bits(), 1.0f32.to_bits(), 1.0f32.to_bits(), 1.0f32.to_bits()]
    );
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
        plan,
        ..Default::default()
    });
    assert!(equipment_designs_valid(&w));
    change_named_aircraft_stock(&mut w, CountryId(ger), model, EquipmentType::Bomber, 150).unwrap();
    // A scripted government can legally be exiled while still owning land.
    // Only the existing unused third nationality supplies crew; GER still owns
    // the aircraft and fights POL in the unchanged fixed calibration.
    assert!(aoww_core::testkit::contracts::become_exiled_in(&mut w, fra, ger, Some(100.0)));
    assert_eq!(aoww_core::sim::exile::exile_host(&w, fra), Some(ger));
    assert!(w.alive[ger as usize] && w.alive[fra as usize]);
    assert!(aoww_core::sim::exile::legitimacy(&w, fra) >= w.st.defines.gie_air_recruitment_legitimacy as f64);
    w.people.exile.veteran_manpower[fra as usize] = 200;
    let base = (0..w.st.states.len()).find(|&s| is_air_base_of(&w, s, CountryId(ger))).expect("calibration has a legal host base") as u16;
    let bomber_id = w.air.air_service.next_wing_id;
    apply_command(
        &mut w,
        &Command::ExileAir(ExileAirCommand::DeployExileAirWing {
            owner: CountryId(ger),
            exile: CountryId(fra),
            base_state: base,
            wing_type: AirWingType::StrategicBomber,
            count: 100,
        }),
    )
    .unwrap();
    assert_eq!(w.people.exile.air_wings.len(), 1);
    assert_eq!(w.air.air_service.aircraft_service.wing_assignment(bomber_id).unwrap().batch_of(Some(model)), Some(100));
    assert_eq!(w.air.air_service.aircraft_service.named_stock(ger, model), 50);
    assert_eq!(w.pools.bombers[ger as usize], 150);
    assert_eq!(w.people.exile.veteran_manpower[fra as usize], 0, "actual 100-plane deployment pays 200 veterans");
    let row = &w.people.exile.air_wings[0];
    assert_eq!(row.wing, bomber_id);
    let nationality = (row.owner, row.nationality, row.nationality_retired, row.nationality_tag.clone(), row.created_hour);
    assert_eq!(nationality, (ger, fra, false, w.st.tags[fra as usize].clone(), aoww_core::sim::nuclear_strikes::military_hour(&w)));
    assert_eq!(row.crew.iter().map(|c| (c.model, c.planes, c.manpower_per_plane)).collect::<Vec<_>>(), vec![(Some(model), 100, 2)]);
    assert!(exile_air_valid(&w, aoww_core::sim::politics_rules()));

    let bomber = w.air.wings.iter_mut().find(|wing| wing.id == bomber_id).unwrap();
    bomber.mission = AirMission::StrategicBombing;
    bomber.target_zone = Some(1);
    bomber.days_in_zone = 90;
    let mut interceptor = new_wing(&mut w, CountryId(pol), 0, AirWingType::Fighter, 400);
    interceptor.mission = AirMission::Interception;
    interceptor.target_zone = Some(1);
    interceptor.days_in_zone = 90;
    w.air.wings.push(interceptor);
    aoww_core::sim::air_wing_names::reconcile_air_wing_names(&mut w);
    w.pools.fighters[pol as usize] = 400;
    legal_bases(&mut w);
    // The opponent remains the same anonymous 400-plane Fighter wing. Its
    // explicit representative supplies the same fuel1 and four neutral stats;
    // anonymous non-scout reach still uses the original legacy range branch.
    let fighter = w.air.wings.iter().find(|wing| wing.owner == pol).unwrap();
    assert_eq!(fighter.count, 400);
    assert_eq!(aircraft_wing_batches(&w, fighter), vec![(None, 400)]);
    let effective_fighter =
        aoww_core::aircraft_service_runtime::ServiceModelSource::anonymous_stats(&service_source(&w), pol, ServiceRole::Fighter).unwrap();
    assert_eq!(
        [
            effective_fighter.attack.to_bits(),
            effective_fighter.defence.to_bits(),
            effective_fighter.agility.to_bits(),
            effective_fighter.speed.to_bits()
        ],
        [(1.0f32 * aoww_data::defines::AIR_ATTACK_FACTOR as f32).to_bits(), 1.0f32.to_bits(), 1.0f32.to_bits(), 1.0f32.to_bits()]
    );
    assert_eq!(aircraft_batch_property(&w, fighter, None, "fuel_consumption"), Some(1.0));
    let fighter_fuel =
        aoww_core::sim::air_training::air_mission_fuel(&w, fighter, 400).expect("anonymous fighter has a known physical fuel source");
    assert!(fighter_fuel.is_finite() && fighter_fuel > 0.0);
    aoww_core::testkit::fuel_fixture_airports(&mut w);
    for wing in &w.air.wings {
        let assessment = aoww_core::sim::air_operations::air_mission_assessment(&w, wing);
        assert_eq!(assessment, air_mission_base_assessment(&w, wing));
        assert!(assessment.blocked.is_none());
        assert_eq!(assessment.sorties, wing.count);
        assert_eq!(wing.mission_efficiency, 100);
    }
    w.air.air_service.aircraft_service.check_invariants(&service_source(&w)).unwrap();
    let manpower = w.pools.manpower.clone();
    let veterans = w.people.exile.veteran_manpower.clone();
    let world_key = &w as *const World as usize;
    let ((handled, accepted), observed) = aoww_air_combat::loss_witness::capture_bomber_losses(world_key, ger, || model_air_combat(&mut w));
    assert!(handled.contains(&1) && accepted.contains(&1));
    assert_eq!(observed, 3, "observe the actual post-ledger, post-crew combat debit");
    assert_eq!(w.air.wings.iter().find(|wing| wing.id == bomber_id).unwrap().count, 97);
    assert_eq!(w.pools.bombers[ger as usize], 147);
    assert_eq!(w.air.air_service.aircraft_service.wing_assignment(bomber_id).unwrap().batch_of(Some(model)), Some(97));
    assert_eq!(w.air.air_service.aircraft_service.named_stock(ger, model), 50, "combat never draws replacements from reserve");
    assert_eq!(aoww_core::sim::air_navy::reserves(&w)[ger as usize].bombers, 50);
    // The scale split (stats x AIR_ATTACK_FACTOR, scale / AIR_ATTACK_FACTOR) moves the owed fractional loss across a rounding boundary.
    assert_eq!(w.pools.fighters[pol as usize], 400);
    let row = &w.people.exile.air_wings[0];
    assert_eq!((row.owner, row.nationality, row.nationality_retired, row.nationality_tag.clone(), row.created_hour), nationality);
    assert_eq!(row.crew.iter().map(|c| (c.model, c.planes, c.manpower_per_plane)).collect::<Vec<_>>(), vec![(Some(model), 97, 2)]);
    assert_eq!(row.crew.iter().map(|c| u64::from(c.planes) * u64::from(c.manpower_per_plane)).sum::<u64>(), 194);
    assert_eq!(w.people.exile.veteran_manpower, veterans, "six destroyed veterans must not return to any available pool");
    assert_eq!(w.pools.manpower, manpower, "host manpower must not acquire the foreign nationality's refund");
    assert!(exile_air_valid(&w, aoww_core::sim::politics_rules()));
    w.air.air_service.aircraft_service.check_invariants(&service_source(&w)).unwrap();

    // A valid candidate ledger can propose one real reserved replacement, but
    // publishing that growth requires two additional FRA veterans. The live
    // world stays valid and untouched when the crew transaction refuses it.
    let before_ledger = w.air.air_service.aircraft_service.snapshot();
    let before_crew = serde_json::to_value(&w.people.exile.air_wings).unwrap();
    let before_wings = w.air.wings.clone();
    let before_totals =
        (w.pools.fighters.clone(), w.pools.cas.clone(), w.pools.bombers.clone(), w.pools.scouts.clone(), w.pools.transports.clone());
    let before_ids = (w.air.air_service.next_wing_id, w.equipment.next_design_id);
    let saved = temp.join("positive.aoww");
    let after_refusal = temp.join("after-refusal.aoww");
    let replay = temp.join("reloaded.aoww");
    assert!(equipment_designs_valid(&w));
    aoww_core::sim::save_state::save_to(&w, &saved).unwrap();
    let mut proposed = w.air.air_service.aircraft_service.clone();
    proposed.assign(&service_source(&w), ger, bomber_id, ServiceRole::Bomber, &[(Some(model), 1)]).unwrap();
    assert_eq!(proposed.wing_assignment(bomber_id).unwrap().batch_of(Some(model)), Some(98));
    assert_eq!(proposed.named_stock(ger, model), 49);
    proposed.check_invariants(&service_source(&w)).unwrap();
    let error = commit_aircraft_service_with_crew(&mut w, aoww_core::sim::naval_air_rules(), proposed, true).unwrap_err();
    assert_eq!(error, "insufficient exile replacement manpower");
    assert_eq!(w.air.air_service.aircraft_service.snapshot(), before_ledger);
    assert_eq!(serde_json::to_value(&w.people.exile.air_wings).unwrap(), before_crew);
    assert_eq!(w.air.wings, before_wings);
    assert_eq!(
        (w.pools.fighters.clone(), w.pools.cas.clone(), w.pools.bombers.clone(), w.pools.scouts.clone(), w.pools.transports.clone()),
        before_totals
    );
    assert_eq!((w.air.air_service.next_wing_id, w.equipment.next_design_id), before_ids);
    assert_eq!(w.pools.manpower, manpower);
    assert_eq!(w.people.exile.veteran_manpower, veterans);
    assert!(exile_air_valid(&w, aoww_core::sim::politics_rules()));
    aoww_core::sim::save_state::save_to(&w, &after_refusal).unwrap();
    assert_eq!(
        std::fs::read(&after_refusal).unwrap(),
        std::fs::read(&saved).unwrap(),
        "refused candidate does not change the complete saved world"
    );

    // Use the real current Header/save/load path, not component-only state_all
    // or testkit::world_bytes. The receiver has no crew until the file is read.
    let mut loaded = aoww_core::sim::new_world(map, &data, WarMode::None, 1.0);
    assert!(loaded.people.exile.air_wings.is_empty());
    assert_eq!(loaded.air.air_service.aircraft_service.snapshot(), aoww_core::aircraft_service_runtime::ServiceSnapshot::default());
    aoww_core::sim::save_state::load_from(&mut loaded, &saved).unwrap();
    assert_eq!(serde_json::to_value(&loaded.people.exile.air_wings).unwrap(), before_crew);
    assert_eq!(loaded.air.air_service.aircraft_service.snapshot(), before_ledger);
    assert_eq!(loaded.air.wings, before_wings);
    assert_eq!(
        (
            loaded.pools.fighters.clone(),
            loaded.pools.cas.clone(),
            loaded.pools.bombers.clone(),
            loaded.pools.scouts.clone(),
            loaded.pools.transports.clone()
        ),
        before_totals
    );
    assert_eq!(loaded.people.exile.veteran_manpower, veterans);
    assert_eq!(loaded.pools.manpower, manpower);
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
    assert!(exile_air_valid(&loaded, aoww_core::sim::politics_rules()));
    loaded.air.air_service.aircraft_service.check_invariants(&service_source(&loaded)).unwrap();
    aoww_core::sim::save_state::save_to(&loaded, &replay).unwrap();
    assert_eq!(std::fs::read(&replay).unwrap(), std::fs::read(&saved).unwrap(), "complete Header write/read/write is stable");
    // Keep failed fixture files for diagnosis; only the successful path retires them.
    for path in [equipment_file, saved, after_refusal, replay] {
        std::fs::remove_file(path).unwrap();
    }
    std::fs::remove_dir(temp).unwrap();
}
