//! Air aces: `add_ace`, wing bonuses, aces made and lost in combat, and saves.
use aoww_core::sim::AirWingType;
use aoww_core::sim::World;
use aoww_core::testkit::scenarios::ace_bonus;
use aoww_core::testkit::steps::assign_aircraft_models;
use aoww_sim_naval_air::aces::AceBonus;

const TAGS: [&str; 4] = ["GER", "FRA", "ENG", "USA"];
const GER: u16 = 0;
const FRA: u16 = 1;

const KINDS_TEXT: &str = "modifiers = {
    fighter_good = { type = { fighter heavy_fighter interceptor } chance = 0.9 effect = { air_attack_factor = 0.03 air_maximum_speed_factor = 0.03 air_agility_factor = 0.05 } }
    fighter_genius = { type = { fighter heavy_fighter interceptor } chance = 0.05 effect = { air_attack_factor = 0.1 air_agility_factor = 0.15 } }
    bomber_good = { type = strategic_bomber chance = 0.9 effect = { air_range_factor = 0.03 } }
}";

fn world() -> World {
    let data = aoww_core::testkit::grid_data(24, 6, &TAGS, 2, 2);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(24, 6, 0)), &data, WarMode::None, 1.0);
    Arc::make_mut(&mut w.st).aces = Arc::new(aoww_core::aces::from_texts(&[KINDS_TEXT.into()]));
    w.air.wings.clear();
    aoww_core::sim::air_wing_names::reconcile_air_wing_names(&mut w);
    for (owner, count) in [(GER, 50), (GER, 200), (FRA, 100)] {
        let wing = new_wing(&mut w, CountryId(owner), 0, AirWingType::Fighter, count);
        w.air.wings.push(wing);
    }
    w
}

use aoww_core::sim::AirMission;
use aoww_core::sim::CountryId;
use aoww_core::sim::EquipmentType;
use aoww_core::sim::WarMode;
use aoww_core::testkit::scenarios::ace_combat_outcomes;
use aoww_core::testkit::scenarios::ace_sorties;
use aoww_core::testkit::scenarios::add_ace;
use aoww_core::testkit::scenarios::air_accidents;
use aoww_core::testkit::scenarios::air_wing_experience_bonus;
use aoww_core::testkit::scenarios::air_wing_weather_accidents;
use aoww_core::testkit::scenarios::tick_aces;
use aoww_core::testkit::script;
use aoww_core::testkit::steps::change_named_aircraft_stock;
use aoww_core::testkit::steps::declare_war;
use aoww_core::testkit::steps::new_wing;
use aoww_core::testkit::steps::service_source;
use aoww_core::testkit::steps::synchronize_aircraft_service;
use std::sync::Arc;

#[test]
fn add_ace_joins_the_largest_free_wing_and_lifts_it_by_wing_size() {
    let mut w = world();
    let (small, big) = (w.air.wings[0].id, w.air.wings[1].id);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("add_ace = { name = Walter surname = Nowotny callsign = Nowi type = fighter_genius }"),
        GER,
    );
    assert_eq!(w.air.air_service.aces.len(), 1);
    assert_eq!(
        (w.air.air_service.aces[0].name.as_str(), w.air.air_service.aces[0].callsign.as_str(), w.air.air_service.aces[0].wing),
        ("Walter", "Nowi", big)
    );
    // ACE_WING_SIZE 100 / 200 planes: half the kind's bonus.
    let b = ace_bonus(&w, big, 200);
    assert!((b.attack - (1.0 + 0.1 * 0.5)).abs() < 1e-6 && (b.agility - (1.0 + 0.15 * 0.5)).abs() < 1e-6 && b.speed == 1.0);
    // The next ace takes the 50-plane wing: 100 / 50 = 2, the ACE_WING_SIZE_MAX_BONUS.
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_ace = { name = A surname = B type = fighter_good }"), GER);
    assert_eq!(w.air.air_service.aces[1].wing, small);
    assert!((ace_bonus(&w, small, 50).attack - (1.0 + 0.03 * 2.0)).abs() < 1e-6);
    // ace_effectiveness_factor scales it.
    w.countries.country_mods[GER as usize].ace_effectiveness = 0.5;
    assert!((ace_bonus(&w, small, 50).attack - (1.0 + 0.03 * 2.0 * 1.5)).abs() < 1e-6);
    // A third has no free fighter wing and waits; an unknown kind is refused.
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_ace = { name = C surname = D type = fighter_good }"), GER);
    assert_eq!(w.air.air_service.aces[2].wing, 0);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_ace = { name = E surname = F type = no_such_kind }"), GER);
    assert_eq!(w.air.air_service.aces.len(), 3);
    // A wing gone: its ace moves to the free one... none here, so it waits.
    w.air.wings.retain(|x| x.id != big);
    aoww_core::sim::air_wing_names::reconcile_air_wing_names(&mut w);
    tick_aces(&mut w);
    assert_eq!(w.air.air_service.aces[0].wing, 0);
    // A new wing takes a waiting ace.
    let wing = new_wing(&mut w, CountryId(GER), 0, AirWingType::Fighter, 80);
    let id = wing.id;
    w.air.wings.push(wing);
    tick_aces(&mut w);
    assert!(w.air.air_service.aces.iter().any(|a| a.wing == id));
    assert!(!(ace_bonus(&w, id, 80) == AceBonus::default()));
}

#[test]
fn combat_makes_aces_from_wings_that_shoot_planes_down_and_kills_them_in_wings_that_lose_them() {
    let mut w = world();
    declare_war(&mut w, CountryId(GER), CountryId(FRA));
    let d = &mut Arc::make_mut(&mut w.st).defines;
    Arc::make_mut(d).ace_earn_chance_base = 100.0;
    let (ger, fra) = (w.air.wings[1].id, w.air.wings[2].id);
    for x in &mut w.air.wings {
        x.target_zone = Some(0);
        x.mission = AirMission::AirSuperiority;
    }
    let sorties = ace_sorties(&w);
    assert_eq!(sorties.len(), 3);
    // France loses ten planes to Germany: German wings may make an ace (here certainly).
    w.air.wings.iter_mut().find(|x| x.id == fra).unwrap().count -= 10;
    ace_combat_outcomes(&mut w, &sorties);
    assert!(w.air.air_service.aces.iter().all(|a| a.owner == GER));
    assert_eq!(w.air.air_service.aces.len(), 2, "both German wings scored");
    assert!(w.air.air_service.aces.iter().all(|a| a.kind.starts_with("fighter_")), "a fighter kind for a fighter wing");
    // Now France shoots down German planes in an ace's wing: certain death, by a French ace.
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).ace_earn_chance_base = 0.0;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).ace_death_chance_base = 100.0;
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_ace = { name = X surname = Y type = fighter_good }"), FRA);
    let sorties = ace_sorties(&w);
    w.air.wings.iter_mut().find(|x| x.id == ger).unwrap().count -= 5;
    ace_combat_outcomes(&mut w, &sorties);
    assert!(!w.air.air_service.aces.iter().any(|a| a.wing == ger), "the ace of the wing that lost planes died");
    assert!(w.air.air_service.aces.iter().any(|a| a.owner == FRA));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn real_aces_use_the_games_kinds_and_defines() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    let d = &w.st.defines;
    assert_eq!(
        (d.ace_earn_chance_base, d.ace_earn_chance_planes, d.ace_death_chance_base, d.ace_death_chance_planes),
        (0.01, 0.005, 0.005, 0.001)
    );
    assert_eq!((d.ace_death_by_other_ace, d.ace_wing_size, d.ace_wing_size_max_bonus), (1.0, 100.0, 2.0));
    let genius = w.st.aces.kind("fighter_genius").unwrap();
    assert_eq!(genius.types, ["fighter", "heavy_fighter", "interceptor"]);
    assert!((genius.chance - 0.05).abs() < 1e-6);
    assert!(genius.effect.iter().any(|(k, v)| k == "air_attack_factor" && (*v - 0.1).abs() < 1e-6));
    assert_eq!(w.st.aces.kinds.len(), 9);
    let ger = data.tag("GER").unwrap();
    // Germany's historic fighter wings: the focus's ace joins the largest.
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("add_ace = { name = Walter surname = Nowotny callsign = Nowi type = fighter_genius }"),
        ger,
    );
    let ace = w.air.air_service.aces.last().unwrap();
    assert!(ace.wing != 0, "Germany has fighter wings at the start");
    let wing = w.air.wings.iter().find(|x| x.id == ace.wing).unwrap();
    assert!(w.air.wings.iter().filter(|x| x.owner == ger && x.wing_type == AirWingType::Fighter).all(|x| x.count <= wing.count));
    assert!(ace_bonus(&w, wing.id, wing.count).attack > 1.0);
}

fn accident_world() -> World {
    let mut w = world();
    w.air.wings.clear();
    aoww_core::sim::air_wing_names::reconcile_air_wing_names(&mut w);
    w.pools.fighters.fill(0);
    w.pools.cas.fill(0);
    w.pools.bombers.fill(0);
    w.air.air_service.aircraft_service = Default::default();
    let design = aoww_core::sim::equipment_designs::EquipmentDesign {
        id: 998,
        name: "Accident fixture".into(),
        kind: Some(EquipmentType::Fighter),
        ready: true,
        plan: aoww_core::equipment::DesignPlan {
            stats: [
                ("air_attack", 10.0),
                ("air_defence", 10.0),
                ("air_agility", 50.0),
                ("maximum_speed", 500.0),
                ("reliability", 0.8),
                ("fuel_consumption", 0.0),
            ]
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v))
            .collect(),
            ..Default::default()
        },
        ..Default::default()
    };
    w.equipment.equipment_designs[GER as usize].push(design);
    change_named_aircraft_stock(&mut w, CountryId(GER), 998, EquipmentType::Fighter, 100).unwrap();
    w.buildings.state_air_base[0] = 10;
    w.pools.fuel[GER as usize] = 1_000_000;
    let mut wing = new_wing(&mut w, CountryId(GER), 0, AirWingType::Fighter, 100);
    wing.target_zone = Some(0);
    wing.mission = AirMission::AirSuperiority;
    wing.days_in_zone = 30;
    let id = wing.id;
    w.air.wings.push(wing);
    synchronize_aircraft_service(&mut w).unwrap();
    assign_aircraft_models(&mut w, CountryId(GER), id, &[(Some(998), 100)]).unwrap();
    assert!(aoww_core::sim::air_operations::air_mission_assessment(&w, &w.air.wings[0]).sorties > 0, "fixture really flies");
    let d = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
    d.air_accident_chance_base = 100.0;
    d.air_accident_balance = 1.0;
    d.air_accident_effect = 1.0;
    d.ace_death_chance_base = 100.0;
    w
}

#[test]
fn air_accidents_match_serial_settlement_for_large_mixed_batches() {
    use aoww_air_service::ServiceRole;
    use aoww_core::testkit::encode_world;
    let run = |source: &World, workers| {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(workers).build().unwrap();
        let mut w = source.clone();
        pool.install(|| air_accidents(&mut w));
        w.air.air_service.aircraft_service.check_invariants(&service_source(&w)).unwrap();
        assert!(w.pools.fighters[0] < source.pools.fighters[0]);
        assert!(w.pools.fighters[0] > 0);
        encode_world(&w).unwrap()
    };
    for count in [63u32, 64, 65] {
        use aoww_core::testkit::aircraft::{FRAME, fixture};
        let mut w = fixture();
        w.buildings.state_air_base[0] = 10;
        let config = std::collections::BTreeMap::from([
            ("fixed_main_weapon_slot".into(), "gun".into()),
            ("special_type_slot_1".into(), "fuel_tanks".into()),
        ]);
        let (model, _) =
            aoww_core::sim::aircraft_designs::create_aircraft_design(&mut w, CountryId(GER), FRAME, "Accident test", &config).unwrap();
        let d = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
        d.air_accident_chance_base = 100.0;
        d.air_accident_balance = 1.0;
        d.air_accident_effect = 1.0;
        let total = count * 20;
        change_named_aircraft_stock(&mut w, CountryId(GER), model, EquipmentType::Fighter, i64::from(total)).unwrap();
        w.air
            .air_service
            .aircraft_service
            .note_stock_production_property(GER, ServiceRole::Fighter, Some(model), total / 2, -200_000)
            .unwrap();
        for _ in 0..count {
            let mut wing = new_wing(&mut w, CountryId(GER), 0, AirWingType::Fighter, 20);
            wing.target_zone = Some(0);
            wing.mission = AirMission::AirSuperiority;
            wing.days_in_zone = 30;
            w.air.wings.push(wing);
        }
        synchronize_aircraft_service(&mut w).unwrap();
        assert!(w.air.wings.iter().all(|wing| aoww_core::sim::air_operations::air_mission_assessment(&w, wing).sorties > 0));
        assert!(w.air.wings.iter().any(|wing| w.air.air_service.aircraft_service.has_wing_reliability_delta(wing.id, Some(model))));
        encode_world(&w).expect("valid accident test world before flight");
        let serial = run(&w, 1);
        assert!(serial == run(&w, 8), "{count} wings and 8 workers");
    }
}

#[test]
fn air_accident_balance_define_scales_actual_flying_batch_losses() {
    let mut base = accident_world();
    base.equipment.equipment_designs[GER as usize][0].plan.stats.insert("reliability".into(), 0.0);
    let d = Arc::make_mut(&mut Arc::make_mut(&mut base.st).defines);
    // ACCIDENT_CHANCE_BASE is a percentage (docs/air.md#air-engine-rules).
    d.air_accident_chance_base = 100.0;
    d.air_accident_effect = 0.1;
    let mut none = base.clone();
    let mut native = base.clone();
    let mut full = base;
    Arc::make_mut(&mut Arc::make_mut(&mut none.st).defines).air_accident_balance = 0.0;
    Arc::make_mut(&mut Arc::make_mut(&mut native.st).defines).air_accident_balance = 0.1;
    Arc::make_mut(&mut Arc::make_mut(&mut full.st).defines).air_accident_balance = 1.0;
    for w in [&mut none, &mut native, &mut full] {
        air_accidents(w);
    }
    assert_eq!(none.pools.fighters[GER as usize], 100);
    assert!(none.pools.fighters[GER as usize] > native.pools.fighters[GER as usize]);
    assert!(native.pools.fighters[GER as usize] > full.pools.fighters[GER as usize]);
    for w in [&none, &native, &full] {
        w.air.air_service.aircraft_service.check_invariants(&service_source(w)).unwrap();
    }
}

#[test]
fn backend_batch_1011_air_accidents_kill_aces_with_only_the_accident_hook() {
    let mut w = accident_world();
    let hooks = Arc::make_mut(&mut Arc::make_mut(&mut w.st).on_actions);
    for (key, variable) in [
        ("on_ace_killed_on_accident", "accidents"),
        ("on_ace_killed", "combat"),
        ("on_ace_killed_by_ace", "enemy_ace"),
        ("on_ace_promoted", "promoted"),
    ] {
        hooks.actions.insert(
            key.into(),
            aoww_core::on_actions::OnActionDef {
                effects: vec![script(&format!("add_to_variable = {{ var = {variable} value = 1 }}"))],
                ..Default::default()
            },
        );
    }
    add_ace(&mut w, CountryId(GER), "A", "Pilot", "Ace", "fighter_good");
    let wing = w.air.wings[0].id;
    let flown = aoww_core::sim::air_operations::air_mission_assessment(&w, &w.air.wings[0]).sorties;
    air_accidents(&mut w);
    assert!(w.air.air_service.aces.is_empty());
    assert_eq!(w.pools.fighters[GER as usize], 100 - flown as i32);
    assert_eq!(w.air.air_service.aircraft_service.wing_assignment(wing).map_or(0, |a| a.total()), 100 - flown);
    assert_eq!(w.air.air_service.aircraft_service.named_stock(GER, 998), 0, "destroyed aircraft never return to reserve");
    assert_eq!(w.script_vars.country_vars[GER as usize].get("accidents"), Some(&1.0));
    for key in ["combat", "enemy_ace", "promoted"] {
        assert!(!w.script_vars.country_vars[GER as usize].contains_key(key));
    }
    w.air.air_service.aircraft_service.check_invariants(&service_source(&w)).unwrap();
}

#[test]
fn backend_batch_1011_air_accidents_require_actual_flight_and_known_reliability() {
    for mode in 0..6 {
        let mut w = accident_world();
        add_ace(&mut w, CountryId(GER), "A", "Pilot", "Ace", "fighter_good");
        match mode {
            0 => w.air.wings[0].mission = AirMission::None,
            1 => w.air.wings[0].base_state = u16::MAX,
            2 => w.air.wings[0].target_zone = Some(u16::MAX),
            // Cancel the pilot level's accident modifier as well as the base rate.
            3 => {
                w.countries.country_mods[GER as usize].air_accidents = -1.0
                    - air_wing_experience_bonus(&w, w.air.wings[0].id).accidents
                    - air_wing_weather_accidents(&w, &w.air.wings[0]) as f32
            }
            4 => {
                w.equipment.equipment_designs[GER as usize][0].plan.stats.remove("reliability");
            }
            _ => {
                let st = Arc::make_mut(&mut w.st);
                st.num_air_zones = 2;
                st.prov_air_zone.fill(0);
                st.prov_air_zone[st.states[0].capital as usize] = 1;
                Arc::make_mut(&mut st.defines).naval_range_to_ingame_distance = 0.0;
                assert_eq!(aoww_core::sim::air_operations::air_mission_assessment(&w, &w.air.wings[0]).sorties, 0);
            }
        }
        let before = aoww_core::sim::world_day::checksum(&w);
        air_accidents(&mut w);
        assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "blocked or unknown flight mode {mode}");
        assert_eq!(w.air.air_service.aces.len(), 1);
    }
}

#[test]
fn backend_batch_1011_air_accidents_reliability_and_modifiers_reduce_real_losses() {
    let mut high = accident_world();
    Arc::make_mut(&mut Arc::make_mut(&mut high.st).defines).air_accident_effect = 0.1;
    high.equipment.equipment_designs[GER as usize][0].plan.stats.insert("reliability".into(), 1.0);
    let mut low = high.clone();
    low.equipment.equipment_designs[GER as usize][0].plan.stats.insert("reliability".into(), 0.0);
    air_accidents(&mut high);
    air_accidents(&mut low);
    assert!(high.pools.fighters[GER as usize] > low.pools.fighters[GER as usize]);
    let mut again = accident_world();
    Arc::make_mut(&mut Arc::make_mut(&mut again.st).defines).air_accident_effect = 0.1;
    again.equipment.equipment_designs[GER as usize][0].plan.stats.insert("reliability".into(), 0.0);
    air_accidents(&mut again);
    assert_eq!(
        aoww_core::sim::world_day::checksum(&again),
        aoww_core::sim::world_day::checksum(&low),
        "identical day and model draw is deterministic"
    );
    let mut mods = aoww_core::modifiers::CountryMods::default();
    mods.add("air_accidents_factor", -0.25);
    assert_eq!(mods.air_accidents, -0.25);
}
