//! Unit mastery sources, attaché transfer, daily limits and v136 continuation.
use aoww_core::doctrines::DoctrineNode;
use aoww_core::doctrines::DoctrineReward;
use aoww_core::doctrines::DoctrineTrack;
use aoww_core::doctrines::MasteryRule;
use aoww_core::save::Bin;
use aoww_core::sim::FULL;
use aoww_core::sim::World;
#[cfg(test)]
use aoww_core::testkit::scenarios::add_unit_doctrine_mastery;
use aoww_core::testkit::scenarios::establish_attache;
use aoww_core::testkit::scenarios::gain_land_unit_mastery;
use aoww_core::testkit::scenarios::state_unit_mastery;
#[cfg(test)]
use aoww_core::testkit::scenarios::unit_mastery_month_days;
use aoww_core::testkit::steps::recall_attache;
use aoww_core::testkit::steps::set_sub_doctrine;
use aoww_sim_land::unit_doctrine_mastery::daily_mastery_milli;

use aoww_core::testkit::script;

fn world() -> World {
    let data = aoww_core::testkit::grid_data(24, 6, &["GER", "FRA", "ENG", "USA"], 2, 2);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(24, 6, 0)), &data, WarMode::None, 1.0);
    let st = Arc::get_mut(&mut w.st).unwrap();
    let defines = Arc::make_mut(&mut st.defines);
    defines.mastery_target_manpower = 1000.0;
    defines.mastery_max_monthly = 31.0;
    defines.mastery_training_factor = 0.1;
    defines.attache_mastery_transfer = 0.1;
    let units = Arc::make_mut(&mut st.unit_data);
    for (name, category, manpower) in [("infantry", "category_all_infantry", 1000), ("light_armor", "category_all_armor", 500)] {
        units.sub_units.insert(
            name.into(),
            aoww_core::units_data::SubUnit { name: name.into(), categories: vec![category.into()], manpower, ..Default::default() },
        );
    }
    let doctrine = Arc::make_mut(&mut st.doctrine_data);
    doctrine.nodes.insert(
        "test_grand".into(),
        DoctrineNode {
            id: "test_grand".into(),
            folder: "land".into(),
            tracks: vec!["infantry".into(), "armor".into()],
            ..Default::default()
        },
    );
    for (track, category) in [("infantry", "category_all_infantry"), ("armor", "category_all_armor")] {
        doctrine.tracks.insert(
            track.into(),
            DoctrineTrack {
                id: track.into(),
                mastery: Some(MasteryRule { categories: vec![category.into()], ..Default::default() }),
                ..Default::default()
            },
        );
        let id = format!("test_{track}");
        doctrine.nodes.insert(
            id.clone(),
            DoctrineNode {
                id,
                track: track.into(),
                xp_type: "army".into(),
                rewards: vec![DoctrineReward { mastery: 1_000_000, ..Default::default() }],
                ..Default::default()
            },
        );
    }
    for owner in 0..4 {
        w.training_state.templates[owner as usize] = vec![DivisionTemplate { id: 0, infantry_battalions: 1, ..Default::default() }];
        set_grand_doctrine(&mut w, CountryId(owner), "test_grand");
        set_sub_doctrine(&mut w, CountryId(owner), "infantry", "test_infantry", false).unwrap();
        set_sub_doctrine(&mut w, CountryId(owner), "armor", "test_armor", false).unwrap();
        w.politics.political_power[owner as usize] = 25_000;
        w.experience.command_power[owner as usize] = 8_000;
    }
    let __cap = w.capital[1].raw();
    let mut d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(1), __cap, DivisionKind::Infantry, 0);
    d.strength = FULL;
    d.org = FULL;
    d.manual = true;
    d.front = aoww_types::CountryId(NONE);
    d.next = NO_HOP;
    d.order = NO_HOP;
    w.divisions = vec![d];
    w.equipment.named_inventory.divisions.clear();
    w.equipment.equipment_deficits.clear();
    w
}

fn mastery(w: &World, country: u16, track: &str) -> u32 {
    w.research.doctrines.doctrine_progress[country as usize].iter().find(|p| p.track == track).unwrap().mastery
}

use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::DivisionKind;
use aoww_core::sim::DivisionTemplate;
use aoww_core::sim::NO_HOP;
use aoww_core::sim::NONE;
use aoww_core::sim::WarMode;
use aoww_core::testkit::encode_world as encode;
use aoww_core::testkit::scenarios::set_grand_doctrine;
use aoww_core::testkit::steps::declare_war;
use std::sync::Arc;

#[test]
fn mastery_actual_battalions_hours_strength_and_selectors_contribute_once() {
    let mut w = world();
    let id = w.divisions[0].id;
    gain_land_unit_mastery(&mut w, &[(id, 12)], false);
    assert_eq!(mastery(&w, 1, "infantry"), 250, "500 effective men at half a month point per 1000, 31-day month");
    assert_eq!(mastery(&w, 1, "armor"), 0);
    let st = Arc::get_mut(&mut w.st).unwrap();
    let rule = Arc::make_mut(&mut st.doctrine_data).tracks.get_mut("infantry").unwrap().mastery.as_mut().unwrap();
    rule.sub_units.push("infantry".into());
    gain_land_unit_mastery(&mut w, &[(id, 12)], false);
    assert_eq!(mastery(&w, 1, "infantry"), 500, "matching category plus exact unit is a union, not double manpower");
    assert_eq!(
        w.experience.unit_mastery_daily.iter().find(|p| p.country == 1 && p.track == "infantry").unwrap().contribution_micro,
        1_000_000_000
    );
    let mut weak = world();
    weak.divisions[0].strength = FULL / 2;
    let weak_id = weak.divisions[0].id;
    gain_land_unit_mastery(&mut weak, &[(weak_id, 24)], false);
    assert_eq!(mastery(&weak, 1, "infantry"), 250);
}

#[test]
fn mastery_training_factor_and_subdoctrine_override_replace_track_rules() {
    let mut w = world();
    let id = w.divisions[0].id;
    gain_land_unit_mastery(&mut w, &[(id, 24)], true);
    assert_eq!(mastery(&w, 1, "infantry"), 50, "training contributes a tenth of combat manpower");
    w.day += 1;
    Arc::make_mut(&mut Arc::get_mut(&mut w.st).unwrap().doctrine_data).nodes.get_mut("test_infantry").unwrap().mastery =
        Some(MasteryRule { sub_units: vec!["light_armor".into()], multiplier: 6.0, ..Default::default() });
    gain_land_unit_mastery(&mut w, &[(id, 24)], false);
    assert_eq!(mastery(&w, 1, "infantry"), 50, "override replaces the track's infantry categories");
    w.training_state.templates[1][0].infantry_battalions = 0;
    w.training_state.templates[1][0].tank_battalions = 1;
    gain_land_unit_mastery(&mut w, &[(id, 24)], false);
    assert_eq!(mastery(&w, 1, "infantry"), 800, "500 tank crew times 6 yields the diminishing 3/(1+3) = .75 daily fraction");
    assert_eq!(mastery(&w, 1, "armor"), 250);
}

#[test]
fn mastery_inactive_unknown_invalid_and_removed_doctrines_do_not_gain() {
    let mut w = world();
    let id = w.divisions[0].id;
    Arc::make_mut(&mut Arc::get_mut(&mut w.st).unwrap().doctrine_data).tracks.get_mut("infantry").unwrap().active =
        Some(script("unsupported_mastery_condition = yes"));
    gain_land_unit_mastery(&mut w, &[(id, 24), (u32::MAX, 24)], false);
    assert_eq!(mastery(&w, 1, "infantry"), 0);
    assert!(set_sub_doctrine(&mut w, CountryId(0), "infantry", "test_infantry", false).is_err(), "inactive tracks also block selection");
    Arc::make_mut(&mut Arc::get_mut(&mut w.st).unwrap().doctrine_data).tracks.get_mut("infantry").unwrap().active = None;
    w.research.doctrines.grand_doctrines[1].clear();
    gain_land_unit_mastery(&mut w, &[(id, 24)], false);
    assert_eq!(mastery(&w, 1, "infantry"), 0);
    add_unit_doctrine_mastery(&mut w, CountryId(u16::MAX), "infantry", 10.0);
    add_unit_doctrine_mastery(&mut w, CountryId(1), "infantry", f64::NAN);
    assert!(w.experience.unit_mastery_daily.is_empty());
}

#[test]
fn mastery_attaches_receive_units_only_by_track_without_recursive_transfer() {
    let mut w = world();
    declare_war(&mut w, CountryId(1), CountryId(0));
    assert!(establish_attache(&mut w, CountryId(3), CountryId(1)));
    declare_war(&mut w, CountryId(3), CountryId(0));
    assert!(establish_attache(&mut w, CountryId(2), CountryId(3)));
    add_unit_doctrine_mastery(&mut w, CountryId(1), "infantry", 10.0);
    assert_eq!(mastery(&w, 1, "infantry"), 10_000);
    assert_eq!(mastery(&w, 3, "infantry"), 1000);
    assert_eq!(mastery(&w, 2, "infantry"), 0, "a received share is not a unit source");
    assert_eq!(mastery(&w, 3, "armor"), 0, "transfer names the source track");
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_mastery = { track = infantry amount = 20 }"), 1);
    assert_eq!(mastery(&w, 1, "infantry"), 30_000);
    assert_eq!(mastery(&w, 3, "infantry"), 1000, "script mastery does not share");
    recall_attache(&mut w, CountryId(3), CountryId(1));
    add_unit_doctrine_mastery(&mut w, CountryId(1), "infantry", 10.0);
    assert_eq!(mastery(&w, 3, "infantry"), 1000);
}

#[test]
fn mastery_stale_host_war_and_observer_active_checks_stop_transfer() {
    let mut w = world();
    declare_war(&mut w, CountryId(1), CountryId(0));
    assert!(establish_attache(&mut w, CountryId(3), CountryId(1)));
    w.wars.end_all(1);
    add_unit_doctrine_mastery(&mut w, CountryId(1), "infantry", 10.0);
    assert_eq!(mastery(&w, 3, "infantry"), 0, "a still-stored pair at peace cannot share before cleanup");
    declare_war(&mut w, CountryId(1), CountryId(0));
    w.alive[3] = false;
    add_unit_doctrine_mastery(&mut w, CountryId(1), "infantry", 10.0);
    assert_eq!(mastery(&w, 3, "infantry"), 0);
    w.alive[3] = true;
    w.research.doctrines.grand_doctrines[3].clear();
    add_unit_doctrine_mastery(&mut w, CountryId(1), "infantry", 10.0);
    assert_eq!(mastery(&w, 3, "infantry"), 0, "the observer must have this active track");
}

#[test]
fn mastery_monthly_cap_and_diminishing_returns_follow_calendar() {
    let low = daily_mastery_milli(500_000_000, 1000.0, 31.0, 31);
    let target = daily_mastery_milli(1_000_000_000, 1000.0, 31.0, 31);
    let double = daily_mastery_milli(2_000_000_000, 1000.0, 31.0, 31);
    assert_eq!((low, target, double), (250, 500, 666));
    assert!(double - target < target - low, "gains beyond target have diminishing returns");
    let mut w = world();
    let id = w.divisions[0].id;
    for day in 0..31 {
        w.day = day;
        for _ in 0..5 {
            gain_land_unit_mastery(&mut w, &[(id, 24)], false);
        }
    }
    assert!(mastery(&w, 1, "infantry") <= 31_000, "repeated daily sources do not exceed a monthly cap");
    w.day = aoww_core::sim::world_day::day_of((1936, 2, 1));
    assert_eq!(unit_mastery_month_days(&w), 28);
    w.day = aoww_core::sim::world_day::day_of((1936, 12, 1));
    assert_eq!(unit_mastery_month_days(&w), 31);
}

#[test]
fn mastery_live_land_combat_and_exercise_reach_natural_sources() {
    let mut combat = world();
    declare_war(&mut combat, CountryId(1), CountryId(0));
    establish_attache(&mut combat, CountryId(3), CountryId(1));
    let (at, target) = combat
        .controller
        .iter()
        .enumerate()
        .filter(|(_, c)| **c == 1)
        .find_map(|(p, _)| combat.st.map.neighbors(p).iter().find(|&&q| combat.controller[q as usize] == 0).map(|&q| (p as u32, q)))
        .unwrap();
    let mut attack = aoww_core::testkit::equipment::new_division(&mut combat, CountryId(1), at, DivisionKind::Infantry, 0);
    attack.next = target;
    attack.manual = true;
    attack.org = FULL;
    let mut defense = aoww_core::testkit::equipment::new_division(&mut combat, CountryId(0), target, DivisionKind::Infantry, 0);
    defense.manual = true;
    defense.front = aoww_types::CountryId(NONE);
    defense.org = FULL;
    combat.divisions = vec![attack, defense];
    combat.supply.fill(100_000);
    combat.logistics.supply_ratio.fill(1000);
    aoww_core::testkit::steps::rebuild_front(&mut combat);
    aoww_core::testkit::steps::hours(&mut combat);
    assert!(mastery(&combat, 1, "infantry") > 0, "hourly fighting supplies actual natural mastery");
    assert!(mastery(&combat, 3, "infantry") > 0, "the actual combat source shares with its attaché");
    let mut training = world();
    let id = training.divisions[0].id;
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut training,
        &[Command::Army(aoww_core::sim::ArmyCommand::CreateArmy { owner: CountryId(1), name: "Mastery exercise".into() })],
    );
    let army = training.army_command.armies.last().unwrap().id;
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut training,
        &[
            Command::Army(aoww_core::sim::ArmyCommand::AddToArmy { owner: CountryId(1), army_id: army, divisions: vec![id] }),
            Command::Army(aoww_core::sim::ArmyCommand::SetArmyExercise { owner: CountryId(1), army_id: army, exercising: true }),
        ],
    );
    training.training_state.recruit_manual.fill(true);
    aoww_core::sim::world_day::step_day(&mut training);
    assert!(mastery(&training, 1, "infantry") > 0, "eligible daily exercise supplies natural mastery");
}

#[test]
fn mastery_saved_budget_validation_and_payload_are_pinned() {
    let mut w = world();
    let first_id = w.divisions[0].id;
    gain_land_unit_mastery(&mut w, &[(first_id, 24)], false);
    let valid = w.experience.unit_mastery_daily.clone();
    for variant in 0..3 {
        w.experience.unit_mastery_daily = valid.clone();
        match variant {
            0 => w.experience.unit_mastery_daily[0].contribution_micro = 0,
            1 => w.experience.unit_mastery_daily[0].country = u16::MAX,
            _ => w.experience.unit_mastery_daily.push(valid[0].clone()),
        }
        assert!(encode(&w).unwrap_err().contains("unit mastery"), "a bad budget cannot be written");
        // Write a forged section directly to retain independent reader checks;
        // the valid World writer now refuses these corrupt states itself.
        let mut rows = w.experience.unit_mastery_daily.clone();
        let mut b = Bin::writer();
        b.header(&mut aoww_core::save::Header::default());
        b.vec(&mut rows);
        let mut target = world();
        let mut b = Bin::reader(b.written().unwrap());
        b.header(&mut aoww_core::save::Header::default());
        state_unit_mastery(&mut target, &mut b);
        assert!(b.done().unwrap_err().to_string().contains("unit mastery"));
    }
    let mut forged = valid;
    forged[0].day = 1;
    let mut b = Bin::writer();
    b.header(&mut aoww_core::save::Header::default());
    b.vec(&mut forged);
    let mut target = world();
    let mut b = Bin::reader(b.written().unwrap());
    b.header(&mut aoww_core::save::Header::default());
    state_unit_mastery(&mut target, &mut b);
    assert!(b.done().unwrap_err().to_string().contains("unit mastery"), "a future-day source cache is invalid");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn mastery_real_tracks_overrides_defines_and_equipment_types() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    let d = &w.st.defines;
    assert_eq!(
        (d.attache_mastery_transfer, d.mastery_target_manpower, d.mastery_training_factor, d.mastery_max_monthly),
        (0.1, 100_000.0, 0.1, 40.0)
    );
    let tracks = &w.st.doctrine_data.tracks;
    assert_eq!(tracks["armor"].mastery.as_ref().unwrap().multiplier, 10.0);
    assert!(tracks["infantry"].mastery.as_ref().unwrap().categories.contains(&"category_all_infantry".into()));
    assert!(tracks["special_forces_second"].active.is_some());
    let mountaineers = &w.st.doctrine_data.nodes["mountaineers_1"];
    assert!(mountaineers.supports_track("special_forces_first") && mountaineers.supports_track("special_forces_second"));
    assert_eq!(mountaineers.mastery.as_ref().unwrap().categories, vec!["category_mountaineers"]);
    assert!(w.st.equipment.equipment_types("infantry_equipment_1").contains("infantry"));
    let ger = data.tag("GER").unwrap();
    let grand = w.research.doctrines.grand_doctrines[ger as usize]
        .iter()
        .find(|id| w.st.doctrine_data.nodes.get(*id).is_some_and(|n| n.folder == "land"))
        .unwrap()
        .clone();
    assert!(w.st.doctrine_data.nodes[&grand].tracks.contains(&"infantry".into()));
    let mut subs: Vec<_> =
        w.st.doctrine_data
            .nodes
            .values()
            .filter(|n| {
                n.supports_track("infantry")
                    && n.available.as_ref().is_none_or(|a| aoww_core::script::conditions::trigger(&w, a, ger) == Some(true))
            })
            .map(|n| n.id.clone())
            .collect();
    subs.sort();
    set_sub_doctrine(&mut w, CountryId(ger), "infantry", &subs[0], false).unwrap();
    let ids: Vec<_> = w.divisions.iter().filter(|d| d.owner == ger && d.strength > 0).map(|d| (d.id, 24)).collect();
    gain_land_unit_mastery(&mut w, &ids, false);
    assert!(mastery(&w, ger, "infantry") > 0, "real German infantry contributes through installed track categories");
}
