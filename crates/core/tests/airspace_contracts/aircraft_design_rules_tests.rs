//! Actual aircraft creation, derived XP, physical range/loadouts and v138 saves.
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
use aoww_core::sim::World;
use aoww_core::sim::equipment_designs::equipment_designs_valid;
use aoww_core::sim::mio;
use aoww_core::sim::res;
use aoww_core::testkit::scenarios::air_owner_contacts;
use aoww_core::testkit::scenarios::aircraft_batch_mission_supported;
use aoww_core::testkit::scenarios::aircraft_batch_reaches;
use aoww_core::testkit::scenarios::aircraft_combat_group_role;
use aoww_core::testkit::scenarios::aircraft_coverage_fraction;
use aoww_core::testkit::scenarios::aircraft_design_profile;
use aoww_core::testkit::scenarios::aircraft_design_profiles_valid;
use aoww_core::testkit::scenarios::aircraft_ground_support_at;
use aoww_core::testkit::scenarios::aircraft_ground_support_daylight;
use aoww_core::testkit::scenarios::aircraft_model_stat_for;
#[cfg(test)]
use aoww_core::testkit::scenarios::aircraft_preview;
use aoww_core::testkit::scenarios::aircraft_sortie_batches;
#[cfg(test)]
use aoww_core::testkit::scenarios::cas_damage_reduction_for_division;
use aoww_core::testkit::scenarios::model_air_combat;
use aoww_core::testkit::scenarios::state_aa_strike_losses;
use aoww_core::testkit::scenarios::step_air;
use aoww_core::testkit::steps::assign_aircraft_models;
use aoww_core::testkit::steps::change_named_aircraft_stock;
use aoww_core::testkit::steps::new_wing;
use aoww_core::testkit::steps::service_source;
use aoww_sim_naval_air::air_operations;
use std::collections::BTreeMap;
use std::sync::Arc;

use aoww_core::testkit::aircraft::FRAME;
use aoww_core::testkit::aircraft::fixture;

fn gun() -> BTreeMap<String, String> {
    BTreeMap::from([("fixed_main_weapon_slot".into(), "gun".into())])
}
fn with_mios(mut w: World) -> World {
    use aoww_core::mio::MioData;
    use aoww_core::mio::MioDef;
    use aoww_core::mio::MioTrait;
    Arc::make_mut(&mut w.st).mio = Arc::new(MioData {
        organizations: vec![
            MioDef {
                token: "air_a".into(),
                equipment_type: vec![FRAME.into()],
                initial_trait: Some(MioTrait { equipment_bonus: vec![("air_ground_attack".into(), 0.5)], ..Default::default() }),
                ..Default::default()
            },
            MioDef {
                token: "air_b".into(),
                equipment_type: vec![FRAME.into()],
                initial_trait: Some(MioTrait { equipment_bonus: vec![("air_ground_attack".into(), 0.25)], ..Default::default() }),
                ..Default::default()
            },
        ],
        ..Default::default()
    });
    w.production.mio.mios = vec![
        mio::MioInstance { country: 0, org: 0, design_change_base: Some(5_500), ..Default::default() },
        mio::MioInstance { country: 0, org: 1, design_change_base: Some(7_000), ..Default::default() },
    ];
    w
}
fn stocked_wing(w: &mut World, id: u32, kind: EquipmentType, n: u32) -> u32 {
    change_named_aircraft_stock(w, CountryId(0), id, kind, n as i64).unwrap();
    let role = match kind {
        EquipmentType::Fighter => AirWingType::Fighter,
        EquipmentType::Cas => AirWingType::CAS,
        _ => AirWingType::StrategicBomber,
    };
    let mut wing = new_wing(w, CountryId(0), 0, role, n);
    wing.target_zone = Some(0);
    wing.days_in_zone = 90;
    wing.mission_efficiency = 100;
    let wid = wing.id;
    w.air.wings.push(wing);
    assign_aircraft_models(w, CountryId(0), wid, &[(Some(id), n)]).unwrap();
    wid
}
#[test]
fn aircraft_design_main_weapon_loadout_and_signed_resources_are_actual() {
    let mut w = fixture();
    let mut config = gun();
    config.insert("fixed_auxiliary_weapon_slot_1".into(), "bombs".into());
    let p = aircraft_preview(&w, CountryId(0), FRAME, &config).unwrap();
    assert!(p.committable, "{:?}", p.diagnostics);
    let (id, xp) = aoww_core::sim::aircraft_designs::create_aircraft_design(&mut w, CountryId(0), FRAME, "Multi role", &config).unwrap();
    assert_eq!(xp, 800); // gun1 + bombs2 + engine ADD5
    assert_eq!(
        aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(0), id).unwrap().kind,
        Some(EquipmentType::Fighter)
    );
    assert_eq!(
        aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(0), id).unwrap().plan.stats["air_agility"],
        22.5
    );
    assert_eq!(aoww_core::sim::aircraft_designs::aircraft_model_stat(&w, id, AirMission::CloseAirSupport, "air_agility"), Some(16.5));
    assert_eq!(aoww_core::sim::aircraft_designs::aircraft_model_stat(&w, id, AirMission::CloseAirSupport, "air_ground_attack"), Some(60.0));
    assert_eq!(
        aircraft_design_profile(&w, id).unwrap().allowed_missions,
        ["air_superiority", "attack_logistics", "cas", "interception", "naval_bomber", "training"]
    );
    let mut cheap = gun();
    cheap.insert("special_type_slot_1".into(), "materials".into());
    let (cheap, _) =
        aoww_core::sim::aircraft_designs::create_aircraft_design(&mut w, CountryId(0), FRAME, "Resource saving", &cheap).unwrap();
    assert_eq!(
        aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(0), cheap).unwrap().plan.resources[res::ALUMINIUM],
        0
    );
    assert!(aircraft_design_profiles_valid(&w) && equipment_designs_valid(&w));
}

#[test]
fn aircraft_design_derived_changed_slots_xp_and_rejections_are_atomic() {
    let mut w = fixture();
    let (parent, _) = aoww_core::sim::aircraft_designs::create_aircraft_design(&mut w, CountryId(0), FRAME, "Parent", &gun()).unwrap();
    w.air.experience[0] = 0;
    let (same, cost) =
        aoww_core::sim::aircraft_designs::create_derived_aircraft_design(&mut w, CountryId(0), parent, "Unchanged", &BTreeMap::new(), None)
            .unwrap();
    assert_eq!(cost, 0);
    assert_eq!(aircraft_design_profile(&w, same).unwrap().parent, parent);
    let upgrade = BTreeMap::from([("engine_type_slot".into(), "engine_2".into())]);
    let p = aoww_core::sim::aircraft_designs::preview_derived_aircraft_design(&w, CountryId(0), parent, &upgrade, None).unwrap();
    assert_eq!(p.xp_cost_hundredths, Some(300));
    assert!(!p.committable);
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(
        aoww_core::sim::aircraft_designs::create_derived_aircraft_design(&mut w, CountryId(0), parent, "Too expensive", &upgrade, None)
            .is_err()
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    w.air.experience[0] = 300;
    let (upgraded, cost) =
        aoww_core::sim::aircraft_designs::create_derived_aircraft_design(&mut w, CountryId(0), parent, "Engine conversion", &upgrade, None)
            .unwrap();
    assert_eq!((cost, w.air.experience[0]), (300, 0));
    assert_eq!(
        aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(0), upgraded).unwrap().plan.stats["maximum_speed"],
        360.0
    );
    assert_eq!(
        aoww_core::sim::aircraft_designs::preview_derived_aircraft_design(
            &w,
            CountryId(0),
            parent,
            &BTreeMap::from([("engine_type_slot".into(), "engine_other".into())]),
            None
        )
        .unwrap()
        .xp_cost_hundredths,
        Some(600)
    );
    w.air.experience[0] = 200;
    let (armed, fee) = aoww_core::sim::aircraft_designs::create_derived_aircraft_design(
        &mut w,
        CountryId(0),
        parent,
        "Added payload",
        &BTreeMap::from([("fixed_auxiliary_weapon_slot_1".into(), "bombs".into())]),
        None,
    )
    .unwrap();
    assert_eq!((fee, w.air.experience[0]), (200, 0));
    w.air.experience[0] = 100;
    let (_, fee) = aoww_core::sim::aircraft_designs::create_derived_aircraft_design(
        &mut w,
        CountryId(0),
        armed,
        "Removed payload",
        &BTreeMap::from([("fixed_auxiliary_weapon_slot_1".into(), "empty".into())]),
        None,
    )
    .unwrap();
    assert_eq!((fee, w.air.experience[0]), (100, 0));
    for wrong in [0, u32::MAX] {
        let before = aoww_core::sim::world_day::checksum(&w);
        assert!(
            aoww_core::sim::aircraft_designs::create_derived_aircraft_design(&mut w, CountryId(0), wrong, "Bad parent", &gun(), None)
                .is_err()
        );
        assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    }
}

#[test]
fn aircraft_design_per_mission_weight_limits_and_category_conflicts() {
    let mut w = fixture();
    // Main bombs + auxiliary torpedo weighs 12 on the naval mission; both
    // payloads apply even though only the stronger armament fires.
    let config =
        BTreeMap::from([("fixed_main_weapon_slot".into(), "bombs".into()), ("fixed_auxiliary_weapon_slot_1".into(), "torpedo".into())]);
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(aoww_core::sim::aircraft_designs::create_aircraft_design(&mut w, CountryId(0), FRAME, "Overweight mission", &config).is_err());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    let mut config = config;
    config.insert("engine_type_slot".into(), "engine_2".into());
    let s = aoww_core::sim::aircraft_designs::aircraft_catalog(&w).unwrap().semantics(FRAME, &config, 0.5, true).unwrap();
    assert_eq!(s.missions["naval_bomber"]["weight"], 12.0);
    assert_eq!(s.missions["naval_bomber"]["naval_strike_attack"], 100.0);
    assert_eq!(s.missions["naval_bomber"]["naval_strike_targetting"], 10.0);
    config.insert("special_type_slot_1".into(), "brakes".into());
    assert!(
        aoww_core::sim::aircraft_designs::aircraft_catalog(&w)
            .unwrap()
            .semantics(FRAME, &config, 0.5, true)
            .unwrap_err()
            .contains("forbids category")
    );
}

#[test]
fn aircraft_design_real_model_range_does_not_leak_between_batches() {
    let mut w = fixture();
    let (short, _) = aoww_core::sim::aircraft_designs::create_aircraft_design(&mut w, CountryId(0), FRAME, "Short range", &gun()).unwrap();
    let (long, _) = aoww_core::sim::aircraft_designs::create_derived_aircraft_design(
        &mut w,
        CountryId(0),
        short,
        "Long range",
        &BTreeMap::from([("special_type_slot_1".into(), "fuel_tanks".into())]),
        None,
    )
    .unwrap();
    let wing = stocked_wing(&mut w, short, EquipmentType::Fighter, 100);
    change_named_aircraft_stock(&mut w, CountryId(0), long, EquipmentType::Fighter, 50).unwrap();
    assign_aircraft_models(&mut w, CountryId(0), wing, &[(Some(short), 50), (Some(long), 50)]).unwrap();
    let wing = *w.air.wings.iter().find(|w| w.id == wing).unwrap();
    assert_eq!(aircraft_coverage_fraction(&w, &wing, 4), 0.5, "30px is outside 200km/24px but inside 300km/36px");
    assert_eq!(aircraft_coverage_fraction(&w, &wing, 3), 1.0);
    assert_eq!(aircraft_coverage_fraction(&w, &wing, 5), 0.0);
    assert!(
        aoww_core::sim::air_operations::air_mission_assessment(&w, &wing).coverage < 1.0,
        "the actual sortie assessment uses model coverage"
    );
    let src = service_source(&w);
    w.air.air_service.aircraft_service.check_invariants(&src).unwrap();
    assert_eq!(w.air.air_service.aircraft_service.named_stock(0, short), 50);
}

#[test]
fn aircraft_design_named_fighter_cas_consumes_loadout_and_mio_snapshot() {
    let mut w = with_mios(fixture());
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).naval_range_to_ingame_distance = 1.0;
    let mut config = gun();
    config.insert("fixed_auxiliary_weapon_slot_1".into(), "bombs".into());
    let (id, _) = aoww_core::sim::aircraft_designs::create_aircraft_design(&mut w, CountryId(0), FRAME, "Fighter CAS", &config).unwrap();
    let wid = stocked_wing(&mut w, id, EquipmentType::Fighter, 100);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::AirNavy(aoww_core::sim::AirNavyCommand::SetAirMission {
            owner: CountryId(0),
            wing_id: wid,
            mission: AirMission::CloseAirSupport,
            target_zone: Some(0),
        })],
    );
    // Refill the actual airport store for this final model/mission, as the daily phase does first.
    aoww_core::testkit::fuel_fixture_airports(&mut w);
    let wing = w.air.wings.iter().find(|w| w.id == wid).unwrap();
    assert_eq!(wing.mission, AirMission::CloseAirSupport, "the actual core order accepts a module-enabled mission");
    assert_eq!(w.pools.cas[0], 0, "these are still physical fighters");
    let (planes, attack) = aircraft_ground_support_at(&w, CountryId(0), 1, 12);
    assert_eq!((planes, attack), (100.0, 6000.0));
    // A snapshot is evaluated at the consumer, not baked into raw modules.
    let (enhanced, _) =
        aoww_core::sim::aircraft_designs::create_derived_aircraft_design(&mut w, CountryId(0), id, "CAS MIO", &BTreeMap::new(), Some(0))
            .unwrap();
    change_named_aircraft_stock(&mut w, CountryId(0), enhanced, EquipmentType::Fighter, 100).unwrap();
    assign_aircraft_models(&mut w, CountryId(0), wid, &[(Some(enhanced), 100)]).unwrap();
    assert_eq!(aircraft_ground_support_at(&w, CountryId(0), 1, 12).1, 9000.0);
    assert_eq!(aoww_core::sim::aircraft_designs::aircraft_model_stat(&w, id, AirMission::CloseAirSupport, "air_agility"), Some(16.5));
    assert!(equipment_designs_valid(&w));
}

#[test]
fn aircraft_design_parent_mio_fee_changes_only_team_and_freezes_attributes() {
    let mut w = with_mios(fixture());
    let mut config = gun();
    config.insert("fixed_auxiliary_weapon_slot_1".into(), "bombs".into());
    let (parent, fee) =
        aoww_core::sim::aircraft_designs::create_aircraft_design_with_mio(&mut w, CountryId(0), FRAME, "MIO Parent", &config, Some(0))
            .unwrap();
    assert_eq!(fee, 800 + 500, "5.5 team XP floors to five whole XP");
    let before = aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(0), parent).unwrap().clone();
    let (same, fee) =
        aoww_core::sim::aircraft_designs::create_derived_aircraft_design(&mut w, CountryId(0), parent, "Same team", &BTreeMap::new(), None)
            .unwrap();
    assert_eq!(fee, 0);
    assert_eq!(
        aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(0), same).unwrap().design_team,
        before.design_team
    );
    assert_eq!(
        aoww_core::sim::aircraft_designs::aircraft_model_stat(&w, same, AirMission::CloseAirSupport, "air_ground_attack"),
        Some(90.0)
    );
    w.air.experience[0] = 699;
    let sum = aoww_core::sim::world_day::checksum(&w);
    assert!(
        aoww_core::sim::aircraft_designs::create_derived_aircraft_design(
            &mut w,
            CountryId(0),
            parent,
            "Can't change team",
            &BTreeMap::new(),
            Some(1)
        )
        .is_err()
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&w), sum);
    w.air.experience[0] = 700;
    let (other, fee) = aoww_core::sim::aircraft_designs::create_derived_aircraft_design(
        &mut w,
        CountryId(0),
        parent,
        "Changed team",
        &BTreeMap::new(),
        Some(1),
    )
    .unwrap();
    assert_eq!((fee, w.air.experience[0]), (700, 0));
    assert_eq!(
        aoww_core::sim::aircraft_designs::aircraft_model_stat(&w, other, AirMission::CloseAirSupport, "air_ground_attack"),
        Some(75.0)
    );
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).mio).organizations[0].initial_trait.as_mut().unwrap().equipment_bonus[0].1 = 1.0;
    assert_eq!(
        aoww_core::sim::aircraft_designs::aircraft_model_stat(&w, parent, AirMission::CloseAirSupport, "air_ground_attack"),
        Some(90.0)
    );
    assert_eq!(
        aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(0), parent).unwrap().mio_equipment_bonus,
        before.mio_equipment_bonus
    );
    assert!(aircraft_design_profiles_valid(&w) && equipment_designs_valid(&w));
}

#[test]
fn aircraft_design_new_mission_permission_never_leaks_to_other_batches() {
    let mut w = fixture();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).naval_range_to_ingame_distance = 1.0;
    let (fighter, _) = aoww_core::sim::aircraft_designs::create_aircraft_design(&mut w, CountryId(0), FRAME, "Gun only", &gun()).unwrap();
    let mut config = gun();
    config.insert("fixed_auxiliary_weapon_slot_1".into(), "bombs".into());
    let (multirole, _) =
        aoww_core::sim::aircraft_designs::create_aircraft_design(&mut w, CountryId(0), FRAME, "Auxiliary CAS", &config).unwrap();
    let wid = stocked_wing(&mut w, multirole, EquipmentType::Fighter, 100);
    change_named_aircraft_stock(&mut w, CountryId(0), fighter, EquipmentType::Fighter, 50).unwrap();
    assign_aircraft_models(&mut w, CountryId(0), wid, &[(Some(multirole), 50), (Some(fighter), 50)]).unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::AirNavy(aoww_core::sim::AirNavyCommand::SetAirMission {
            owner: CountryId(0),
            wing_id: wid,
            mission: AirMission::CloseAirSupport,
            target_zone: Some(0),
        })],
    );
    // Refill the actual airport store for this final model/mission, as the daily phase does first.
    aoww_core::testkit::fuel_fixture_airports(&mut w);
    let wing = w.air.wings.iter().find(|w| w.id == wid).unwrap();
    let a = aoww_core::sim::air_operations::air_mission_assessment(&w, wing);
    assert_eq!((a.coverage, a.efficiency, a.sorties), (0.5, 50, 50));
    let source = service_source(&w);
    let batches = aircraft_sortie_batches(&w, &w.air.air_service.aircraft_service, &source, wing, a.sorties, a.efficiency).unwrap();
    assert_eq!(batches.iter().map(|b| (b.model, b.planes)).collect::<Vec<_>>(), [(Some(multirole), 50)]);
    assert_eq!(aircraft_ground_support_daylight(&w, CountryId(0), 1), (50.0, 3000.0));
    let wing = w.air.wings.iter().find(|w| w.id == wid).unwrap();
    assert!(!aircraft_batch_mission_supported(&w, wing, Some(fighter)));
    assert!(!aircraft_batch_mission_supported(&w, wing, None));
    // Anonymous planes retain their unknown legacy identity when delivered.
    w.pools.fighters[0] += 50;
    assign_aircraft_models(&mut w, CountryId(0), wid, &[(Some(multirole), 50), (None, 50)]).unwrap();
    assert_eq!(aircraft_ground_support_daylight(&w, CountryId(0), 1), (50.0, 3000.0));
    let src = service_source(&w);
    w.air.air_service.aircraft_service.check_invariants(&src).unwrap();
}

#[test]
fn aircraft_design_actual_interception_uses_mission_group_and_physical_losses() {
    let mut w = fixture();
    {
        let d = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
        d.naval_range_to_ingame_distance = 1.0; // the small synthetic map is fully covered
        d.air_damage_scale = 1_000.0; // force observable losses in one simultaneous settlement
    }
    w.wars.declare(0, 1);
    let (gun_only, _) = aoww_core::sim::aircraft_designs::create_aircraft_design(&mut w, CountryId(0), FRAME, "Not CAS", &gun()).unwrap();
    let mut config = gun();
    config.insert("fixed_auxiliary_weapon_slot_1".into(), "bombs".into());
    let (multirole, _) =
        aoww_core::sim::aircraft_designs::create_aircraft_design(&mut w, CountryId(0), FRAME, "Actual intercepted CAS", &config).unwrap();
    let wid = stocked_wing(&mut w, multirole, EquipmentType::Fighter, 100);
    change_named_aircraft_stock(&mut w, CountryId(0), gun_only, EquipmentType::Fighter, 50).unwrap();
    assign_aircraft_models(&mut w, CountryId(0), wid, &[(Some(multirole), 50), (Some(gun_only), 50)]).unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::AirNavy(aoww_core::sim::AirNavyCommand::SetAirMission {
            owner: CountryId(0),
            wing_id: wid,
            mission: AirMission::CloseAirSupport,
            target_zone: Some(0),
        })],
    );
    let wing = w.air.wings.iter().find(|w| w.id == wid).unwrap();
    assert_eq!(aircraft_combat_group_role(&w, wing), Some(aoww_air_combat::GroupRole::CloseAirSupport));
    let active = aoww_core::sim::aircraft_designs::aircraft_model_stat(&w, multirole, AirMission::CloseAirSupport, "air_agility").unwrap();
    assert!(
        active
            < aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(0), multirole).unwrap().plan.stats["air_agility"]
    );
    let (enemy, _) = aoww_core::sim::aircraft_designs::create_aircraft_design(&mut w, CountryId(1), FRAME, "Interceptor", &gun()).unwrap();
    change_named_aircraft_stock(&mut w, CountryId(1), enemy, EquipmentType::Fighter, 500).unwrap();
    let mut defender = new_wing(&mut w, CountryId(1), 2, AirWingType::Fighter, 500);
    defender.target_zone = Some(0);
    defender.days_in_zone = 90;
    let enemy_wing = defender.id;
    w.air.wings.push(defender);
    assign_aircraft_models(&mut w, CountryId(1), enemy_wing, &[(Some(enemy), 500)]).unwrap();
    step_air(&mut w);
    let before = w.pools.fighters[0];
    let (_, accepted) = model_air_combat(&mut w);
    assert!(accepted.contains(&0));
    let assigned = w.air.air_service.aircraft_service.wing_assignment(wid).unwrap();
    assert_eq!(assigned.named.get(&gun_only), Some(&50), "gun-only batch never flew the new CAS mission");
    assert!(assigned.named.get(&multirole).copied().unwrap_or(0) < 50, "module-enabled Fighter CAS is actually intercepted");
    assert!(w.pools.fighters[0] < before);
    assert_eq!(w.pools.cas[0], 0);
    let src = service_source(&w);
    w.air.air_service.aircraft_service.check_invariants(&src).unwrap();
}

fn combat_fixture(armament: Option<&str>) -> World {
    combat_fixture_count(armament, 800)
}

#[test]
fn named_aircraft_disjoint_owner_pair_requires_real_overlap() {
    let catalog_world = fixture();
    let mut w = crate::air_operations_tests::fixture(120.0, &[2, 3]);
    {
        let st = Arc::make_mut(&mut w.st);
        st.aircraft_catalog = catalog_world.st.aircraft_catalog.clone();
        st.tech = catalog_world.st.tech.clone();
        // Province 2 remains reachable by the anonymous CAS from its own base.
        Arc::make_mut(&mut st.map).centroid[2].0 = 149.0;
    }
    w.research.researched.iter_mut().for_each(|r| *r = vec![true]);
    w.air.experience.fill(50_000);
    for state in [1, 4] {
        for &p in &w.st.states[state].provinces {
            w.controller[p as usize] = aoww_types::CountryId(1);
        }
    }
    let (model, _) =
        aoww_core::sim::aircraft_designs::create_aircraft_design(&mut w, CountryId(1), FRAME, "Named actual fighter", &gun()).unwrap();
    // Named range uses the installed distance conversion too: 200 native km
    // are about 34 map units here, not 200. Place the actual far/near airports
    // within that physical radius of only province 3/2 respectively.
    let range = aircraft_model_stat_for(&w, CountryId(1), model, AirMission::AirSuperiority, "air_range").unwrap()
        * (1.0 + w.countries.country_mods[1].air_range_factor as f64).max(0.0)
        * w.st.defines.naval_range_to_ingame_distance as f64;
    assert!(range > 0.0 && range < 50.0);
    let far_base = aoww_core::sim::raids::setup::air_base_location(&w, 1).unwrap().province as usize;
    let near_base = aoww_core::sim::raids::setup::air_base_location(&w, 4).unwrap().province as usize;
    let map = Arc::make_mut(&mut Arc::make_mut(&mut w.st).map);
    map.centroid[far_base] = (map.centroid[3].0 + range as f32 * 0.75, map.centroid[3].1);
    map.centroid[near_base] = (map.centroid[2].0 + range as f32 * 0.5, map.centroid[2].1);
    change_named_aircraft_stock(&mut w, CountryId(1), model, EquipmentType::Fighter, 400).unwrap();
    let mut enemy = new_wing(&mut w, CountryId(1), 1, AirWingType::Fighter, 400);
    enemy.target_zone = Some(1);
    let id = enemy.id;
    w.air.wings.push(enemy);
    assign_aircraft_models(&mut w, CountryId(1), id, &[(Some(model), 400)]).unwrap();
    let mut cas = new_wing(&mut w, CountryId(0), 0, AirWingType::CAS, 400);
    cas.target_zone = Some(1);
    w.air.wings.push(cas);
    w.pools.cas[0] = 400;
    w.wars.declare(0, 1);
    step_air(&mut w);
    let enemy = w.air.wings.iter().find(|a| a.id == id).unwrap();
    assert!(aircraft_batch_reaches(&w, enemy, Some(model), 3));
    assert!(!aircraft_batch_reaches(&w, enemy, Some(model), 2));
    assert!(!air_owner_contacts(&w).allows(1, 0, 1));
    let before = w.pools.fighters.clone();
    let (_, accepted) = model_air_combat(&mut w);
    assert!(accepted.is_empty());
    assert_eq!(w.pools.fighters, before);
    w.air.wings.iter_mut().find(|a| a.id == id).unwrap().base_state = 4;
    step_air(&mut w);
    let enemy = w.air.wings.iter().find(|a| a.id == id).unwrap();
    assert!(aircraft_batch_reaches(&w, enemy, Some(model), 2));
    assert!(!aircraft_batch_reaches(&w, enemy, Some(model), 3));
    assert!(air_owner_contacts(&w).allows(1, 0, 1));
    let (_, accepted) = model_air_combat(&mut w);
    assert!(accepted.contains(&1), "positive named-model contact is accepted");
}

fn combat_fixture_count(armament: Option<&str>, planes: u32) -> World {
    let mut w = fixture();
    // Preserve actual model reach while selecting daylight for both due CAS
    // windows; native night damage is zero, so midnight phase is not an oracle.
    let map = Arc::make_mut(&mut Arc::make_mut(&mut w.st).map);
    let shift = map.centroid[7].0 - map.width as f32 / 24.0;
    for position in &mut map.centroid {
        position.0 = (position.0 - shift).rem_euclid(map.width as f32);
    }
    assert!(!air_operations::is_night(&w.st.map, 7, 8) && !air_operations::is_night(&w.st.map, 7, 16));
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
    if let Some(armament) = armament {
        let mut config = gun();
        config.insert("fixed_auxiliary_weapon_slot_1".into(), armament.into());
        config.insert("special_type_slot_1".into(), "fuel_tanks".into());
        let (id, _) =
            aoww_core::sim::aircraft_designs::create_aircraft_design(&mut w, CountryId(0), FRAME, "Actual fighter CAS", &config).unwrap();
        let wid = stocked_wing(&mut w, id, EquipmentType::Fighter, planes);
        let wing = w.air.wings.iter_mut().find(|w| w.id == wid).unwrap();
        wing.base_state = 1;
        let _ = aoww_core::sim::world_commands::apply_commands(
            &mut w,
            &[Command::AirNavy(aoww_core::sim::AirNavyCommand::SetAirMission {
                owner: CountryId(0),
                wing_id: wid,
                mission: AirMission::CloseAirSupport,
                target_zone: Some(0),
            })],
        );
        assert_eq!(w.air.wings.iter().find(|w| w.id == wid).unwrap().mission, AirMission::CloseAirSupport);
    }
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(aoww_core::sim::ArmyCommand::Move { owner: CountryId(0), divisions: attackers, target: 7 })],
    );
    step_air(&mut w);
    aoww_core::testkit::steps::rebuild_front(&mut w);
    w.air.hour_runtime.support_probe = Some((0, 7));
    assert_eq!(w.pools.cas[0], 0);
    w
}

#[test]
fn aircraft_design_mixed_half_permission_preserves_actual_sorties_and_ground_damage() {
    let mut mixed = combat_fixture_count(Some("bombs"), 100);
    let mut pure = combat_fixture_count(Some("bombs"), 50);
    let mut idle = combat_fixture(None);
    for w in [&mut mixed, &mut pure] {
        Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).naval_range_to_ingame_distance = 1.0;
    }
    let multirole = mixed.air.air_service.aircraft_design_profiles[0].design;
    let wid = mixed.air.wings[0].id;
    let (gun_only, _) =
        aoww_core::sim::aircraft_designs::create_aircraft_design(&mut mixed, CountryId(0), FRAME, "Half wing not CAS", &gun()).unwrap();
    change_named_aircraft_stock(&mut mixed, CountryId(0), gun_only, EquipmentType::Fighter, 50).unwrap();
    assign_aircraft_models(&mut mixed, CountryId(0), wid, &[(Some(multirole), 50), (Some(gun_only), 50)]).unwrap();
    mixed.day += 1;
    pure.day += 1;
    step_air(&mut mixed);
    step_air(&mut pure);
    let wing = &mixed.air.wings[0];
    let a = aoww_core::sim::air_operations::air_mission_assessment(&mixed, wing);
    assert_eq!((a.efficiency, a.sorties), (50, 50));
    let source = service_source(&mixed);
    let actual = aircraft_sortie_batches(&mixed, &mixed.air.air_service.aircraft_service, &source, wing, a.sorties, a.efficiency).unwrap();
    assert_eq!(actual.iter().map(|b| (b.model, b.planes)).collect::<Vec<_>>(), [(Some(multirole), 50)]);
    assert_eq!(aircraft_ground_support_daylight(&mixed, CountryId(0), 7), (50.0, 3000.0));
    assert_eq!(aircraft_ground_support_daylight(&pure, CountryId(0), 7), (50.0, 3000.0));
    aoww_core::testkit::steps::hours(&mut mixed);
    aoww_core::testkit::steps::hours(&mut pure);
    aoww_core::testkit::steps::hours(&mut idle);
    let org = |w: &World| w.divisions.iter().filter(|d| d.owner == 1).map(|d| d.org as i64).sum::<i64>();
    assert_eq!(
        org(&mixed),
        org(&pure),
        "50 eligible planes in a mixed 100-plane wing produce the same real hourly damage as a pure 50-plane wing"
    );
    assert!(
        org(&mixed) < org(&idle),
        "mixed/idle org={}/{}; actual hourly support={:?}; clocks={:?}",
        org(&mixed),
        org(&idle),
        mixed.air.hour_runtime.support_samples,
        mixed.air.hour_runtime.wings.iter().map(|r| (r.wing, r.combat_ready, r.next_strike, r.region_hours, r.active)).collect::<Vec<_>>()
    );
    assert_eq!(mixed.pools.cas[0], 0);
}

#[test]
fn aircraft_design_actual_hourly_ground_damage_uses_fighter_cas_attributes() {
    let run = |threads| {
        rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
        let mut idle = combat_fixture(None);
        // 800 planes saturate the actual enemy-width admission and destroy the
        // selected target with either loadout. Compare equal unsaturated batches.
        let mut light = combat_fixture_count(Some("bombs"),5);
        let mut heavy = combat_fixture_count(Some("bombs_big"),5);
        assert_eq!(aircraft_ground_support_daylight(&light, CountryId(0), 7).0, aircraft_ground_support_daylight(&heavy, CountryId(0), 7).0);
        assert!(aircraft_ground_support_daylight(&light, CountryId(0), 7).0 > 0.0);
        assert_eq!(aircraft_ground_support_daylight(&heavy, CountryId(0), 7).1, aircraft_ground_support_daylight(&light, CountryId(0), 7).1 * 2.0);
        aoww_core::testkit::steps::hours(&mut idle); aoww_core::testkit::steps::hours(&mut light); aoww_core::testkit::steps::hours(&mut heavy);
        let org = |w: &World| w.divisions.iter().filter(|d| d.owner == 1).map(|d| d.org as i64).sum::<i64>();
        let result = (org(&idle), org(&light), org(&heavy));
        assert!(result.2 < result.1 && result.1 < result.0,
            "real hourly defender org must respond to ground attack: idle/light/heavy={result:?}; support={:?}; clocks={:?}; defender CAS reductions={:?}",
            light.air.hour_runtime.support_samples,
            light.air.hour_runtime.wings.iter().map(|r|(r.wing,r.combat_ready,r.next_strike,r.region_hours,r.active)).collect::<Vec<_>>(),
            light.divisions.iter().filter(|d|d.owner==1).map(|d|cas_damage_reduction_for_division(&light, d)).collect::<Vec<_>>());
        (result, aoww_core::sim::world_day::checksum(&idle), aoww_core::sim::world_day::checksum(&light), aoww_core::sim::world_day::checksum(&heavy))
    })
    };
    assert_eq!(run(1), run(8));
}

#[test]
fn actual_cas_completion_xp_needs_battle_and_is_thread_deterministic() {
    let run = |threads| {
        rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
            let mut active = combat_fixture(Some("bombs"));
            let id = active.air.wings[0].id;
            let mut quiet = active.clone();
            quiet.wars.end(0, 1);
            aoww_core::testkit::steps::rebuild_front(&mut quiet);
            aoww_core::testkit::steps::hours(&mut quiet);
            assert_eq!(
                aoww_core::sim::air_training::air_wing_xp(&quiet, id),
                0.0,
                "flying over a quiet region is not a completed CAS mission"
            );
            aoww_core::testkit::steps::hours(&mut active);
            assert!(
                aoww_core::sim::air_training::air_wing_xp(&active, id) > 0.0,
                "actual support={:?}; clocks={:?}; front={:?}",
                active.air.hour_runtime.support_samples,
                active
                    .air
                    .hour_runtime
                    .wings
                    .iter()
                    .map(|r| (r.wing, r.combat_ready, r.next_strike, r.region_hours, r.active))
                    .collect::<Vec<_>>(),
                &active.combat.front[..active.combat.front_len]
            );
            let r = active.air.wing_flights.iter().find(|r| r.wing == id).unwrap();
            assert_eq!(r.completion_day, Some(active.day));
            assert!(r.completion_sorties_micro > 0);
            let before = aoww_core::sim::air_training::air_wing_xp(&active, id);
            aoww_core::testkit::steps::hours(&mut active);
            assert_eq!(
                aoww_core::sim::air_training::air_wing_xp(&active, id),
                before,
                "same-day hourly replay cannot issue a second daily reward"
            );
            (
                aoww_core::sim::air_training::air_wing_xp(&active, id),
                aoww_core::sim::world_day::checksum(&active),
                aoww_core::testkit::world_bytes(&active),
            )
        })
    };
    assert_eq!(run(1), run(8));
}

#[test]
fn aircraft_design_full_save_restores_profiles_and_real_cas_continuation() {
    let mut continuous = combat_fixture(Some("bombs"));
    aoww_core::testkit::steps::hours(&mut continuous);
    continuous.day += 1;
    let path = aoww_core::testkit::TempSave::new("aircraft-cas-continue");
    aoww_core::sim::save_state::save_to(&continuous, &path).unwrap();
    let mut loaded = combat_fixture(Some("bombs"));
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(loaded.air.air_service.aircraft_design_profiles, continuous.air.air_service.aircraft_design_profiles);
    assert_eq!(loaded.air.air_service.aircraft_service, continuous.air.air_service.aircraft_service);
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&continuous));
    for _ in 0..2 {
        for w in [&mut continuous, &mut loaded] {
            step_air(w);
            aoww_core::testkit::steps::rebuild_front(w);
            aoww_core::testkit::steps::hours(w);
            w.day += 1;
        }
        assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&continuous));
        assert!(loaded.divisions.iter().any(|d| d.owner == 1 && d.org < FULL), "restored CAS continues actual damage");
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn aircraft_design_original_bomb_locks_loadout_thrust_range_and_sources() {
    let (mut w, data) = aoww_core::testkit::real_world(WarMode::None).unwrap();
    let ger = data.tag("GER").unwrap();
    w.research.researched[ger as usize].fill(true);
    w.air.experience[ger as usize] = 50_000;
    let config = BTreeMap::from([
        ("fixed_main_weapon_slot".into(), "light_mg_2x".into()),
        ("fixed_auxiliary_weapon_slot_1".into(), "bomb_locks".into()),
        ("engine_type_slot".into(), "engine_2_1x".into()),
    ]);
    let (id, _) = aoww_core::sim::aircraft_designs::create_aircraft_design(
        &mut w,
        CountryId(ger),
        "small_plane_airframe_1",
        "Source loadout",
        &config,
    )
    .unwrap();
    assert_eq!(
        aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(ger), id).unwrap().kind,
        Some(EquipmentType::Fighter)
    );
    assert_eq!(aoww_core::sim::aircraft_designs::aircraft_model_stat(&w, id, AirMission::CloseAirSupport, "air_ground_attack"), Some(60.0));
    assert_eq!(aoww_core::sim::aircraft_designs::aircraft_model_stat(&w, id, AirMission::AirSuperiority, "air_range"), Some(550.0));
    let p = aircraft_design_profile(&w, id).unwrap();
    assert_eq!(p.thrust_factor, 0.5);
    assert_eq!(p.missions["cas"]["weight"] - p.missions["air_superiority"]["weight"], 4.0);
    assert_eq!(p.missions["air_superiority"]["air_agility"] - p.missions["cas"]["air_agility"], 17.0);
    assert!(aircraft_design_profiles_valid(&w) && equipment_designs_valid(&w));
    let dir = aoww_core::testkit::game_dir().unwrap();
    let defs = std::fs::read_to_string(dir.join("common/defines/00_defines.lua")).unwrap();
    assert!(defs.contains("THRUST_WEIGHT_AGILITY_FACTOR = 0.5") && defs.contains("USE_SINGLE_NAVAL_ARMAMENT_CATEGORY = true"));
}

#[test]
fn aircraft_design_state_aa_only_hits_actual_fighter_logistics_batches() {
    let mut w = fixture();
    let mut modules = gun();
    modules.insert("fixed_auxiliary_weapon_slot_1".into(), "bombs".into());
    let (strike, _) =
        aoww_core::sim::aircraft_designs::create_aircraft_design(&mut w, CountryId(0), FRAME, "Fighter logistics", &modules).unwrap();
    let (plain, _) = aoww_core::sim::aircraft_designs::create_aircraft_design(&mut w, CountryId(0), FRAME, "Fighter only", &gun()).unwrap();
    let wing = stocked_wing(&mut w, strike, EquipmentType::Fighter, 100);
    change_named_aircraft_stock(&mut w, CountryId(0), plain, EquipmentType::Fighter, 50).unwrap();
    assign_aircraft_models(&mut w, CountryId(0), wing, &[(Some(strike), 50), (Some(plain), 50)]).unwrap();
    let target = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == 1).unwrap();
    let zone = w.st.state_air_zone[target];
    let defines = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
    defines.naval_range_to_ingame_distance = 100.0;
    defines.air_aa_plane_damage_chance = 1000.0;
    defines.air_aa_plane_damage_factor = 1.0;
    w.wars.declare(0, 1);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::AirNavy(aoww_core::sim::AirNavyCommand::SetAirMission {
            owner: CountryId(0),
            wing_id: wing,
            mission: AirMission::LogisticsStrike,
            target_zone: Some(zone),
        })],
    );
    // Refill the actual airport store for this final model/mission, as the daily phase does first.
    aoww_core::testkit::fuel_fixture_airports(&mut w);
    let index = w.air.wings.iter().position(|v| v.id == wing).unwrap();
    let assessment = aoww_core::sim::air_operations::air_mission_assessment(&w, &w.air.wings[index]);
    assert!(assessment.blocked.is_none());
    assert_eq!(assessment.sorties, 50);
    w.air.wings[index].mission_efficiency = assessment.efficiency;
    w.buildings.state_anti_air[target] = 5;
    let stock = w.pools.fighters[0];
    assert_eq!(state_aa_strike_losses(&mut w, CountryId(0), zone, AirMission::LogisticsStrike, target), 50);
    assert_eq!(w.pools.fighters[0], stock - 50);
    assert_eq!(w.pools.cas[0], 0);
    assert_eq!(w.pools.bombers[0], 0);
    let remaining = w.air.air_service.aircraft_service.wing_assignment(wing).unwrap();
    assert_eq!(remaining.named.get(&plain), Some(&50));
    assert!(!remaining.named.contains_key(&strike));
    assert_eq!(w.air.wings.iter().find(|v| v.id == wing).unwrap().count, 50);
    w.air.air_service.aircraft_service.check_invariants(&service_source(&w)).unwrap();
}

#[test]
fn prepared_coverage_preserves_wrapping_sea_filters_and_partial_counts() {
    use aoww_data::map::ProvKind;
    use aoww_sim_naval_air::aircraft_designs::{AircraftBatchReach, coverage_fraction_with, coverage_scan};

    let mut w = fixture();
    let wing = new_wing(&mut w, CountryId(0), 0, AirWingType::Fighter, 100);
    let st = Arc::make_mut(&mut w.st);
    let map = Arc::make_mut(&mut st.map);
    map.width = 512;
    map.centroid[2] = (511.0, 0.0);
    map.centroid[3] = (-1025.0, 0.0);
    map.centroid[4] = (1024.0, 0.0);
    map.centroid[5] = (30.0, 0.0);
    map.defs[2].kind = ProvKind::Sea;
    map.defs[3].kind = ProvKind::Land;
    let model = AircraftBatchReach {
        base: Some((1, [0, 0])),
        range: Some(200.0f64.to_bits()),
        range_factor: 1.0f64.to_bits(),
        allowed: true,
        ..Default::default()
    };
    let legacy = AircraftBatchReach { legacy_factor: Some(0.5f32.to_bits()), ..model };
    let sea = AircraftBatchReach { sea_only: true, ..model };
    for inputs in [
        vec![],
        vec![(model, 100)],
        vec![(legacy, 100)],
        vec![(sea, 100)],
        vec![(AircraftBatchReach { sea_only: true, ..legacy }, 100)],
        vec![(AircraftBatchReach { allowed: false, ..model }, 100)],
        vec![(AircraftBatchReach { base: None, ..legacy }, 100)],
        vec![(AircraftBatchReach { range: None, ..model }, 100)],
        vec![(AircraftBatchReach { range: Some(f64::NAN.to_bits()), ..model }, 100)],
        vec![(AircraftBatchReach { range: Some((-1.0f64).to_bits()), ..model }, 100)],
        vec![(AircraftBatchReach { range: Some(0.0f64.to_bits()), ..model }, 100)],
        vec![(model, 17)],
        vec![(model, 17), (legacy, 54), (sea, 29)],
    ] {
        for unit in [wing, aoww_core::sim::AirWing { count: 0, ..wing }, aoww_core::sim::AirWing { base_state: u16::MAX, ..wing }] {
            let scan = coverage_scan(st, &unit, &inputs);
            for p in 0..=st.map.centroid.len() {
                assert_eq!(scan(p).to_bits(), coverage_fraction_with(st, &unit, &inputs, p).to_bits(), "{p} {inputs:?}");
            }
        }
    }
    let inputs = [(sea, 100)];
    let scan = coverage_scan(st, &wing, &inputs);
    assert_eq!([scan(2), scan(3)], [1.0, 0.0]);
    let inputs = [(model, 100)];
    let scan = coverage_scan(st, &wing, &inputs);
    assert_eq!([scan(2), scan(3), scan(4), scan(5)], [1.0, 1.0, 1.0, 0.0]);
}

#[test]
fn daily_air_night_share_matches_every_hour_at_all_longitudes() {
    let mut w = fixture();
    let map = Arc::make_mut(&mut Arc::make_mut(&mut w.st).map);
    map.width = 240;
    for x in (0..=240).step_by(5) {
        map.centroid[1].0 = x as f32;
        for p in [1, map.centroid.len()] {
            let dark = (0..24).filter(|&h| air_operations::is_night(map, p, h)).count();
            assert_eq!(air_operations::daily_night_fraction(map, p), dark as f64 / 24.0);
        }
    }
}
