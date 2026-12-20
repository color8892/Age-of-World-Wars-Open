use aoww_core::map::ProvKind;
use aoww_core::naval_ship_runtime::ShipId;
use aoww_core::naval_ship_runtime::ShipRole;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::NONE;
use aoww_core::sim::NavalMission;
use aoww_core::sim::WarMode;
use aoww_core::sim::WeatherCondition;
use aoww_core::sim::World;
use aoww_core::sim::naval_refit_voyages::finish_naval_refit_voyage;
use aoww_core::sim::naval_ships::apply_naval_weather;
use aoww_core::sim::naval_ships::naval_weather_modifiers;
use aoww_core::testkit::fleet::*;
use aoww_core::testkit::observation::depart_real_naval_pair_by;
use aoww_core::testkit::scenarios::advance_naval_navigation;
use aoww_core::testkit::scenarios::advance_naval_refit_voyages;
use aoww_core::testkit::scenarios::begin_naval_refit_voyage;
use aoww_core::testkit::scenarios::fleet_combat;
use aoww_core::testkit::scenarios::named_naval_combat_hour;
use aoww_core::testkit::scenarios::naval_country_modifiers;
use aoww_core::testkit::scenarios::naval_recon_ship_zone;
use aoww_core::testkit::scenarios::naval_search_identity;
use aoww_core::testkit::scenarios::naval_search_ship_allowed;
use aoww_core::testkit::scenarios::naval_ship_fighter_sortie_experience;
use aoww_core::testkit::scenarios::process_named_naval_hours;
use aoww_core::testkit::scenarios::repair_named_ships;
use aoww_core::testkit::scenarios::tick_naval_search;
use aoww_core::testkit::scenarios::tick_training_missions;
use aoww_sim_naval_air::naval_ships::naval_ship_experience_gain;
use std::collections::BTreeMap;
use std::sync::Arc;
#[test]
fn naval_weather_only_averages_sea_provinces_in_the_current_zone() {
    let mut w = hourly_navy();
    w.state_grid.weather.fill(WeatherCondition::Clear);
    let sea: Vec<_> = w.st.map.defs.iter().enumerate().filter(|(_, d)| d.kind == ProvKind::Sea).map(|(p, _)| p).take(3).collect();
    assert_eq!(sea.len(), 3);
    let land = w.st.map.defs.iter().position(|d| d.kind == ProvKind::Land).unwrap();
    let st = Arc::get_mut(&mut w.st).unwrap();
    st.num_sea_zones = 2;
    st.prov_sea_zone.fill(u16::MAX);
    st.prov_sea_zone[sea[0]] = 0;
    st.prov_sea_zone[sea[1]] = 0;
    st.prov_sea_zone[sea[2]] = 1;
    st.prov_sea_zone[land] = 0;
    w.state_grid.weather[sea[0]] = WeatherCondition::MonsoonRain;
    w.state_grid.weather[sea[2]] = WeatherCondition::DeepSnow;
    w.state_grid.weather[land] = WeatherCondition::DeepSnow;
    let weather = naval_weather_modifiers(&w);
    let share = aoww_core::testkit::scenarios::province_weight(&w.st, sea[0]) as f32
        / (aoww_core::testkit::scenarios::province_weight(&w.st, sea[0]) + aoww_core::testkit::scenarios::province_weight(&w.st, sea[1]))
            as f32;
    assert!((weather[0].hit_chance - w.st.defines.naval_rain_weather.hit_chance * share).abs() < 1e-6);
    assert!((weather[0].speed - w.st.defines.naval_rain_weather.speed * share).abs() < 1e-6);
    assert!((weather[1].detection - w.st.defines.naval_blizzard_weather.detection).abs() < 1e-6);
    w.state_grid.weather[sea[0]] = WeatherCondition::Mud;
    assert_eq!(naval_weather_modifiers(&w)[0].hit_chance, 0.0, "mud is a land condition, not invented rain intensity");
}

#[test]
fn naval_weather_equipment_rewards_mio_and_country_mitigate_penalties_together() {
    let mut w = hourly_navy();
    let script = aoww_core::pdx::Script::from_block(
        &aoww_core::pdx::parse("add_equipment_bonus = { bonus = { clock_hull = { naval_weather_penalty_factor = -0.1 instant = yes } } }")
            .0,
        &Default::default(),
    );
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script, 0);
    w.countries.country_mods[0].naval_weather_penalty_factor = -0.25;
    let ship = w.naval.runtime.active_ships().find(|s| s.owner == 0).unwrap();
    let design = aoww_core::sim::naval_construction::designs::resolve_naval_service_design(&w, ship).unwrap();
    let mut combat = aoww_core::naval_ship_combat::CombatShip::from_design(ship, &w.st.naval_catalog, design);
    combat.stats.surface_detection = 40.0;
    combat.stats.sub_detection = 20.0;
    combat.stats.apply_equipment_bonus(&BTreeMap::from([("naval_weather_penalty_factor".into(), -0.5)]));
    combat.stats.apply_equipment_bonus(&w.naval.equipment_snapshots[&ship.id.0].combined_bonus());
    naval_country_modifiers(&w, &mut combat);
    apply_naval_weather(&mut combat, w.st.defines.naval_rain_weather);
    assert!((combat.weather_hit_chance_factor + 0.03).abs() < 1e-6);
    assert!((combat.stats.naval_speed - 29.55).abs() < 1e-5);
    assert!((combat.stats.surface_detection - 38.8).abs() < 1e-5);
    assert!((combat.stats.sub_detection - 19.4).abs() < 1e-5);
    assert_eq!(combat.stats.lg_attack, 0.25, "weather changes per-shot chance, not weapon damage or shot work");
    let mut clear = combat.clone();
    clear.stats.naval_weather_penalty_factor = -2.0;
    let speed = clear.stats.naval_speed;
    apply_naval_weather(&mut clear, w.st.defines.naval_rain_weather);
    assert_eq!(clear.weather_hit_chance_factor, 0.0);
    assert_eq!(clear.stats.naval_speed, speed);
}

#[test]
fn refit_transit_is_an_observable_passive_battle_target_and_pauses_without_replay_movement() {
    use aoww_core::sim::naval_construction::NavalWorkOrder;
    use aoww_navy::naval_search::NavalSearchRuntime;
    use aoww_navy::naval_search::SearchAccess;
    use aoww_navy::naval_search::SearchTarget;
    for returning in [false, true] {
        let mut w = hourly_navy();
        // Controlled combat fixture: certainty isolates the consumer from
        // probabilistic weapon rolls, without changing production rules.
        let st = Arc::make_mut(&mut w.st);
        Arc::make_mut(&mut st.naval_catalog).hulls.get_mut("clock_hull").unwrap().stats.insert("lg_attack".into(), 4.0);
        let d = Arc::make_mut(&mut st.defines);
        d.naval_base_hit = 1.0;
        d.naval_min_hit = 1.0;
        d.naval_all_activate_hours = 0;
        w.air.wings.clear();
        aoww_core::sim::air_wing_names::reconcile_air_wing_names(&mut w);
        w.buildings.state_radar.fill(0);
        w.naval.search_runtime = NavalSearchRuntime::default();
        w.event_queue.script_military_hour = Some(25);
        let ship = w.naval.runtime.active_ships().find(|s| s.owner == 0).unwrap().clone();
        let port = ship.home_port.unwrap();
        let original = ship.fleet.unwrap();
        let physical = w.naval.navigation_runtime.fleets.iter().find(|r| r.fleet == original.0).unwrap().clone();
        begin_naval_refit_voyage(&mut w, CountryId(0), ship.id.0, 99, port).unwrap();
        w.naval.work.push(NavalWorkOrder {
            id: 99,
            owner: 0,
            ship: Some(ship.id.0),
            hull: "clock_hull".into(),
            port,
            dockyards: 1,
            cost: 100.0,
            status: if returning { "completed" } else { "queued" }.into(),
            ..Default::default()
        });
        w.naval.fleet_registry.next_naval_work_id = 100;
        if returning {
            finish_naval_refit_voyage(&mut w, ship.id.0, false);
        }
        let temp = w.naval.refit_voyages[&ship.id.0].fleet;
        assert_eq!(w.naval.fleet_registry.fleets.iter().find(|f| f.id == temp).unwrap().mission, NavalMission::Hold);
        assert_eq!(naval_recon_ship_zone(&w, ship.id.0), Some(0));
        tick_naval_search(&mut w, 25);
        assert!(naval_search_identity(&w, SearchTarget::SurfaceFleet(temp)).is_some());
        assert!(naval_search_ship_allowed(&w, 1, ship.id.0, 25, SearchAccess::NewNavalBattle));
        assert!(
            !w.naval.search_runtime.contacts.iter().any(|r| r.observer == 0),
            "empty original and Hold detachment supply no proactive search"
        );
        let path = aoww_core::testkit::TempSave::new("refit-observed");
        aoww_core::sim::save_state::save_to(&w, &path).unwrap();
        let mut fresh = hourly_navy();
        fresh.st = Arc::clone(&w.st);
        fresh.naval.navigation_runtime.fleets.clear();
        aoww_core::sim::save_state::load_from(&mut fresh, &path).unwrap();
        assert_eq!(
            aoww_core::testkit::world_bytes(&fresh),
            aoww_core::testkit::world_bytes(&w),
            "fresh readers validate observed refit identities only after their navigation rows are decoded"
        );
        assert!(named_naval_combat_hour(&mut w, 25).contains(&0));
        assert!(
            w.naval.battles.iter().flat_map(|r| &r.hits).any(|hit| hit.target == ship.id && hit.damage > 0.0),
            "enemy actual gun phase must damage the travelling hull"
        );
        let hp = w.naval.runtime.ship(ship.id).unwrap().hp;
        assert!(hp < ship.hp);
        assert!(!w.naval.repair_returns.contains_key(&ship.id.0), "no nested repair detachment");
        w.event_queue.script_military_hour = Some(26);
        advance_naval_navigation(&mut w, 26);
        advance_naval_refit_voyages(&mut w, 26);
        let row = w.naval.navigation_runtime.fleets.iter().find(|r| r.fleet == w.naval.fleets[&temp].0).unwrap().clone();
        assert_eq!((row.province(), row.progress_mm), (physical.province(), physical.progress_mm));
        assert_eq!(row.last_hour, 26, "battle pause spends the hour, preventing catch-up movement");
        assert!(w.naval.refit_voyages.contains_key(&ship.id.0), "same-position origin does not bypass an active battle");
        let checksum = aoww_core::sim::world_day::checksum(&w);
        advance_naval_refit_voyages(&mut w, 26);
        named_naval_combat_hour(&mut w, 25);
        assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum, "old-hour combat and same-hour movement retries are inert");
        assert_eq!(w.naval.runtime.ship(ship.id).unwrap().hp, hp);
        assert_eq!(w.naval.runtime.active_ships().count(), 2, "physical hull identities are conserved");
    }
}

#[test]
fn naval_ship_experience_combat_uses_native_class_gain_and_excludes_passive_double_credit() {
    for (carrier, expected) in [(false, 0.004), (true, 0.008)] {
        let mut w = hourly_navy();
        if carrier {
            let st = Arc::get_mut(&mut w.st).unwrap();
            Arc::make_mut(&mut st.naval_catalog).hulls.get_mut("clock_hull").unwrap().ship_kind = Some("carrier".into());
        }
        let ids: Vec<_> = w.naval.runtime.active_ships().map(|s| s.id).collect();
        assert!(named_naval_combat_hour(&mut w, 24).contains(&0));
        for &id in &ids {
            assert!((w.naval.runtime.ship(id).unwrap().experience - expected).abs() < 1e-7);
        }
        let bytes = aoww_core::testkit::world_bytes(&w);
        named_naval_combat_hour(&mut w, 24);
        assert_eq!(bytes, aoww_core::testkit::world_bytes(&w), "a replay cannot grant passive or combat XP");
        named_naval_combat_hour(&mut w, 25);
        for &id in &ids {
            assert!((w.naval.runtime.ship(id).unwrap().experience - expected * 2.0).abs() < 1e-7);
        }
        assert_eq!(w.naval.mastery_last_hour, Some(25));
    }
}

#[test]
fn naval_ship_experience_training_caps_without_demoting_veterans_or_crediting_unavailable_crews() {
    let mut w = hourly_navy();
    for f in &mut w.naval.fleet_registry.fleets {
        f.mission = NavalMission::Training;
        f.target_zone = None;
    }
    let ids: Vec<_> = w.naval.runtime.active_ships().map(|s| s.id).collect();
    process_named_naval_hours(&mut w, 24, 24);
    for &id in &ids {
        assert!((w.naval.runtime.ship(id).unwrap().experience - 0.003).abs() < 1e-7);
    }
    assert_eq!(aoww_core::sim::naval_ships::naval_training_experience_cap(&w), 0.3);
    w.naval.runtime.gain_ship_experience(ids[0], 0.29699, 1.0).unwrap();
    w.naval.runtime.gain_ship_experience(ids[1], 0.547, 1.0).unwrap();
    w.day = 2;
    named_naval_combat_hour(&mut w, 48);
    assert_eq!(w.naval.runtime.ship(ids[0]).unwrap().experience, 0.3);
    let veteran = w.naval.runtime.ship(ids[1]).unwrap().experience;
    for hour in 49..73 {
        w.day = hour / 24;
        named_naval_combat_hour(&mut w, hour);
    }
    assert_eq!(w.naval.runtime.ship(ids[0]).unwrap().experience, 0.3);
    assert_eq!(w.naval.runtime.ship(ids[1]).unwrap().experience, veteran);

    let mut weak = hourly_navy();
    for f in &mut weak.naval.fleet_registry.fleets {
        f.mission = NavalMission::Training;
        f.target_zone = None;
    }
    let ids: Vec<_> = weak.naval.runtime.active_ships().map(|s| s.id).collect();
    weak.naval.runtime.apply_combat_outcomes(&[(ids[0], 50.0)], weak.day).unwrap();
    weak.naval.runtime.set_dockyard_unavailable(1, ids[1], true).unwrap();
    process_named_naval_hours(&mut weak, 24, 24);
    assert!(weak.naval.runtime.active_ships().all(|s| s.experience == 0.0));
    weak.experience.navy_experience.fill(0);
    tick_training_missions(&mut weak);
    assert!(
        weak.experience.navy_experience.iter().all(|&xp| xp == 0),
        "crews below TRAINING_MIN_STRENGTH and dockyard work give no training XP"
    );
}

#[test]
fn naval_ship_experience_passive_missions_follow_native_order_and_training_efficiency() {
    for (mission, daily) in [
        (NavalMission::Hold, 0.0),
        (NavalMission::Patrol, 0.0006),
        (NavalMission::StrikeForce, 0.00015),
        (NavalMission::ConvoyRaiding, 0.0006),
        (NavalMission::ConvoyEscort, 0.0006),
        (NavalMission::NavalInvasionSupport, 0.000015),
        (NavalMission::Training, 0.003),
    ] {
        let mut w = hourly_navy();
        w.wars.end(0, 1);
        for f in &mut w.naval.fleet_registry.fleets {
            f.mission = mission;
            f.mission_efficiency = 50;
        }
        process_named_naval_hours(&mut w, 24, 24);
        assert!(w.naval.battles.is_empty(), "peacetime missions earn no combat XP");
        for ship in w.naval.runtime.active_ships() {
            assert!((ship.experience - daily * 0.5).abs() < 1e-7, "{mission:?}: {}", ship.experience);
        }
        for f in &mut w.naval.fleet_registry.fleets {
            f.mission_efficiency = 0;
        }
        let xp: Vec<_> = w.naval.runtime.active_ships().map(|s| s.experience).collect();
        w.day = 2;
        process_named_naval_hours(&mut w, 48, 24);
        assert_eq!(xp, w.naval.runtime.active_ships().map(|s| s.experience).collect::<Vec<_>>());
    }
}

#[test]
fn naval_ship_experience_country_unit_gains_and_native_pride_are_distinct_from_national_xp() {
    let mut w = hourly_navy();
    for f in &mut w.naval.fleet_registry.fleets {
        f.mission = NavalMission::Training;
        f.target_zone = None;
    }
    w.countries.country_mods[0].navy_unit_experience = 0.24;
    w.countries.country_mods[0].navy_unit_experience_factor = 0.5;
    w.countries.country_mods[0].navy_experience_factor = 100.0;
    process_named_naval_hours(&mut w, 24, 24);
    let ship = w.naval.runtime.active_ships().find(|s| s.owner == 0).unwrap();
    assert!((ship.experience - 0.0081).abs() < 1e-7);
    let mut pride = ship.clone();
    pride.pride = true;
    let gain = naval_ship_experience_gain(w.st.defines.navy_ship_experience, &w.countries.country_mods, &pride, 0.3 / 24.0, 1.0);
    assert!((gain.gain - 0.54 / 24.0 * 1.75 / 100.0).abs() < 1e-8);
    assert_eq!(w.experience.navy_experience[0], 0, "hourly ship gains do not mint national navy XP");
}

#[test]
fn naval_ship_experience_levels_apply_native_damage_defense_and_carrier_fighter_endpoints() {
    for (experience, level, damage, defense, fighter) in [
        (0.0, 0, -0.1, -0.1, -0.1),
        (0.1, 1, -0.05, -0.05, -0.05),
        (0.3, 2, 0.0, 0.0, 0.0),
        (0.75, 3, 0.15, 0.1, 0.1),
        (0.9, 4, 0.3, 0.2, 0.2),
    ] {
        let mut w = hourly_navy();
        let id = w.naval.runtime.active_ships().find(|s| s.owner == 0).unwrap().id;
        w.naval.runtime.gain_ship_experience(id, experience, 1.0).unwrap();
        assert_eq!(aoww_core::sim::naval_ships::naval_ship_experience_level(&w, id.0), Some(level));
        let instance = w.naval.runtime.ship(id).unwrap();
        let mut ship = aoww_core::naval_ship_combat::CombatShip::from_design(
            instance,
            &w.st.naval_catalog,
            aoww_core::sim::naval_construction::designs::resolve_naval_service_design(&w, instance).unwrap(),
        );
        w.countries.country_mods[0].naval_damage_factor = 0.1;
        w.countries.country_mods[0].naval_defense_factor = 0.05;
        naval_country_modifiers(&w, &mut ship);
        assert!((ship.damage_factor - (damage + 0.1)).abs() < 1e-7);
        assert!((ship.defense_factor - (defense + 0.05)).abs() < 1e-7);
        assert_eq!((ship.stats.lg_attack, ship.stats.max_strength), (0.25, 1_000.0));
        assert_eq!(naval_ship_fighter_sortie_experience(&w, id.0), 0.0, "a screen cannot lend carrier experience to aircraft");
        let st = Arc::get_mut(&mut w.st).unwrap();
        Arc::make_mut(&mut st.naval_catalog).hulls.get_mut("clock_hull").unwrap().ship_kind = Some("carrier".into());
        assert!((naval_ship_fighter_sortie_experience(&w, id.0) - fighter).abs() < 1e-7);
    }
    assert_eq!(aoww_core::sim::naval_ships::naval_ship_experience_level(&hourly_navy(), u64::MAX), None);
}

#[test]
fn naval_ship_experience_hour_clock_save_continuation_and_threads_are_identical() {
    let mut w = hourly_navy();
    for f in &mut w.naval.fleet_registry.fleets {
        f.mission = NavalMission::Training;
        f.target_zone = None;
    }
    process_named_naval_hours(&mut w, 24, 13);
    let dir = std::env::temp_dir().join(format!("aoww-ship-experience-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("training.aoww");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = w.clone();
    let ids: Vec<_> = loaded.naval.runtime.active_ships().map(|s| s.id).collect();
    for id in ids {
        loaded.naval.runtime.gain_ship_experience(id, 0.1, 1.0).unwrap();
    }
    loaded.naval.mastery_last_hour = None;
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(dir).unwrap();
    assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&loaded));
    named_naval_combat_hour(&mut loaded, 36);
    assert_eq!(
        aoww_core::testkit::world_bytes(&w),
        aoww_core::testkit::world_bytes(&loaded),
        "loaded last_hour protects experience from replay"
    );
    let run = |mut world: World, threads| {
        rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
            for hour in 37..72 {
                world.day = hour / 24;
                named_naval_combat_hour(&mut world, hour);
            }
            world
        })
    };
    let one = run(w, 1);
    let eight = run(loaded, 8);
    assert_eq!(aoww_core::testkit::world_bytes(&one), aoww_core::testkit::world_bytes(&eight));
    assert!(one.naval.runtime.active_ships().all(|s| (s.experience - 0.006).abs() < 1e-7));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; consolidated acceptance runs this test")]
fn naval_ship_experience_real_data_uses_navy_namespace_and_static_modifier_endpoints() {
    let (w, _, _) = navy();
    let rules = w.st.defines.navy_ship_experience;
    assert_eq!((rules.training_daily, rules.mission_daily, rules.combat_hour, rules.scale), (0.3, 0.3, 10.0, 1.0));
    assert_eq!((rules.combat_non_carrier, rules.combat_carrier, rules.min_strength, rules.pride_gain), (0.04, 0.08, 0.1, 0.25));
    assert_eq!(rules.mission_ratios, [0.0, 0.2, 0.05, 0.2, 0.2, 0.2, 0.2, 1.0, 0.0, 0.005]);
    assert_eq!((rules.damage, rules.defense, rules.fighter_sortie), ([-0.1, 0.3], [-0.1, 0.2], [-0.1, 0.2]));
    assert_eq!((w.st.defines.unit_exp_levels, w.st.defines.training_max_level), ([0.1, 0.3, 0.75, 0.9], 2));
    for key in ["experience_gain_navy_unit", "experience_gain_navy_unit_factor", "naval_damage_factor", "naval_defense_factor"] {
        assert!(aoww_core::modifiers::CountryMods::supports(key), "{key}");
    }
    let instance = w.naval.runtime.active_ships().find(|s| s.experience > 0.0).expect("historical OOB experience survives instantiation");
    assert_eq!(
        aoww_core::sim::naval_ships::naval_ship_experience_level(&w, instance.id.0),
        Some(w.st.defines.unit_exp_levels.iter().filter(|&&threshold| instance.experience >= threshold).count() as u8)
    );
}

#[test]
fn naval_combat_mixed_fleet_cannot_double_settle_named_ships() {
    let mut w = hourly_navy();
    assert!(named_naval_combat_hour(&mut w, 24).contains(&0));
    assert!(w.naval.engagements.contains_key(&0));
    let mut anonymous = w.naval.fleet_registry.fleets[0].clone();
    anonymous.id = w.naval.fleet_registry.next_fleet_id;
    w.naval.fleet_registry.next_fleet_id += 1;
    w.naval.fleet_registry.fleets.push(anonymous);
    let hp: Vec<_> = w.naval.runtime.active_ships().map(|s| (s.id, s.hp)).collect();
    assert!(named_naval_combat_hour(&mut w, 25).is_empty(), "mixed forces remain in the aggregate adapter");
    assert!(w.naval.engagements.is_empty(), "ineligible battle state cannot later replay its shots");
    assert_eq!(w.naval.runtime.active_ships().map(|s| (s.id, s.hp)).collect::<Vec<_>>(), hp);
}
fn navy() -> (World, u16, u16) {
    let (w, data) = aoww_core::testkit::real_world(WarMode::None).expect("real data required");
    (w, data.tag("GER").unwrap(), data.tag("ENG").unwrap())
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn military_navy_real_oob_and_atomic_fleet_split_disband_preserve_identities() {
    let (mut w, c, _) = navy();
    let counts = w.naval.runtime.country_counts(c);
    let expected = if w.st.installed_dlcs.contains("Man the Guns") { (24, 14) } else { (22, 14) };
    assert_eq!((counts.capitals + counts.screens, counts.submarines), expected);
    assert!(
        w.naval
            .runtime
            .ships()
            .any(|s| { s.owner == c && s.name == "Admiral Scheer" && s.variant.as_ref().is_some_and(|(_, name)| name == "Deutschland") })
    );
    let fleet = w.naval.fleet_registry.fleets.iter().find(|f| f.owner == c && f.capitals + f.screens > 2).unwrap().clone();
    let fid = w.naval.fleets[&fleet.id];
    let ids: Vec<_> = w.naval.runtime.fleet(fid).unwrap().members.iter().copied().take(2).collect();
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(c), fleet.base_prov, &[u64::MAX]).is_err());
    assert_eq!(before, aoww_core::sim::world_day::checksum(&w));
    assert!(aoww_core::sim::naval_ships::transfer_named_ships(&mut w, CountryId(c + 1), &ids, None).is_err());
    assert_eq!(before, aoww_core::sim::world_day::checksum(&w));
    let created = aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(c), fleet.base_prov, &ids).unwrap();
    let same = w.naval.runtime.country_counts(c);
    assert_eq!(same, counts);
    assert_eq!(w.naval.runtime.fleet(w.naval.fleets[&created]).unwrap().members.len(), 2);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::AirNavy(aoww_core::sim::AirNavyCommand::DisbandFleet { owner: CountryId(c), fleet_id: created })],
    );
    for id in ids {
        assert!(w.naval.runtime.ship(ShipId(id)).unwrap().fleet.is_none());
    }
    assert_eq!(w.naval.runtime.country_counts(c), counts);
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn military_navy_actual_world_combat_saves_hp_and_continues_identically() {
    let (mut w, a, b) = navy();
    w.wars.declare(a, b);
    let start = aoww_core::testkit::observation::depart_real_naval_pair(&mut w, a, b);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).naval_search.base = 10_000.0;
    tick_naval_search(&mut w, start as u64);
    let totals = (w.pools.ships[a as usize], w.pools.ships[b as usize]);
    fleet_combat(&mut w);
    assert!(!w.naval.battles.is_empty());
    assert!(w.naval.battles.iter().any(|r| r.hits.iter().any(|h| h.damage > 0.0)));
    for c in [a, b] {
        let n = w.naval.runtime.country_counts(c);
        assert_eq!(w.pools.ships[c as usize], (n.capitals + n.screens) as i32);
        assert_eq!(w.pools.submarines[c as usize], n.submarines as i32);
    }
    assert!(w.pools.ships[a as usize] <= totals.0 && w.pools.ships[b as usize] <= totals.1);
    let path = aoww_core::testkit::TempSave::new("navy-integration");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = w.clone();
    loaded.naval.runtime = Default::default();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
    w.day += 1;
    loaded.day += 1;
    fleet_combat(&mut w);
    fleet_combat(&mut loaded);
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn military_navy_repairs_use_the_actual_port_capacity_and_reject_unknown_or_hostile_ports() {
    let (mut w, c, _) = navy();
    let ship = w
        .naval
        .runtime
        .active_ships()
        .find(|s| s.owner == c && s.home_port.is_some_and(|p| w.st.naval_bases[p as usize] > 0) && s.fleet.is_some())
        .unwrap()
        .clone();
    let port = ship.home_port.unwrap();
    w.naval.runtime.apply_combat_outcomes(&[(ship.id, ship.hp / 2.0)], 0).unwrap();
    let before = w.naval.runtime.ship(ship.id).unwrap().hp;
    repair_named_ships(&mut w);
    assert!(w.naval.runtime.ship(ship.id).unwrap().hp > before);
    w.controller[port as usize] = aoww_types::CountryId(NONE);
    let before = w.naval.runtime.ship(ship.id).unwrap().hp;
    repair_named_ships(&mut w);
    assert_eq!(w.naval.runtime.ship(ship.id).unwrap().hp, before);
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
#[cfg_attr(
    all(feature = "real-data-tests", not(feature = "slow-tests")),
    ignore = "long real-data simulation; run with --features real-data-tests,slow-tests (final acceptance)"
)]
fn military_navy_passive_asw_world_save_and_threads_preserve_outcomes() {
    let (mut w, a, b) = navy();
    // A British screen fleet and a German submarine fleet physically sail into one shared
    // zone; DepthCharge reports then show that passive detection reaches submarines
    // through their actual design stats.
    let start = depart_real_naval_pair_by(&mut w, b, a, |_, screens, _| screens > 0, |_, _, submarines| submarines > 0);
    w.wars.declare(a, b);
    let before: Vec<_> = w
        .naval
        .runtime
        .active_ships()
        .filter(|s| s.role == ShipRole::Submarine && (s.owner == a || s.owner == b))
        .map(|s| (s.id, s.hp))
        .collect();
    assert!(!before.is_empty());
    let path = aoww_core::testkit::TempSave::new("asw");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = w.clone();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    let run = |mut world: World, threads| {
        rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
            let mut depth_hits = 0;
            for hour in start..start + 96 {
                tick_naval_search(&mut world, hour as u64);
                named_naval_combat_hour(&mut world, hour);
                depth_hits += world
                    .naval
                    .battles
                    .iter()
                    .filter(|r| r.hour == Some(hour))
                    .flat_map(|r| &r.hits)
                    .filter(|h| h.weapon == aoww_core::naval_ship_combat::WeaponKind::DepthCharge)
                    .count();
            }
            (world, depth_hits)
        })
    };
    let (one, hits_one) = run(w, 1);
    let (eight, hits_eight) = run(loaded, 8);
    assert!(hits_one > 0, "actual ship detection and depth-charge stats must reach submarines");
    assert_eq!(hits_one, hits_eight);
    assert_eq!(aoww_core::sim::world_day::checksum(&one), aoww_core::sim::world_day::checksum(&eight));
    assert!(before.iter().any(|&(id, hp)| one.naval.runtime.ship(id).is_some_and(|s| s.hp < hp)));
    for c in [a, b] {
        let n = one.naval.runtime.country_counts(c);
        assert_eq!(one.pools.submarines[c as usize], n.submarines as i32);
    }
}
