use super::super::Arc;
use super::super::ArmyPlan;
use super::super::Command;
use super::super::CountryId;
use super::super::DivisionKind;
use super::super::FULL;
use super::super::NO_HOP;
use super::super::NONE;
use super::super::PlanKind;
use super::super::WarMode;
use super::super::World;
use super::super::save_path;
use super::super::skill_file_value;
use super::super::world;
use aoww_core::testkit::scenarios::division_upkeep;
use aoww_core::testkit::scenarios::equipment_delivery_ratio;
use aoww_core::testkit::scenarios::leader_level;
use aoww_core::testkit::scenarios::leader_stats;
use aoww_core::testkit::steps::declare_war;
use aoww_core::testkit::steps::refresh_armies;

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn divisions_gain_experience_from_exercise_up_to_the_defined_level() {
    let Some(dir) = crate::testkit::game_dir() else { return };
    // The level table follows the game's defines.
    let defines = std::fs::read_to_string(dir.join("common/defines/00_defines.lua")).unwrap();
    let at = defines.find("UNIT_EXP_LEVELS").unwrap();
    let list: Vec<f32> =
        defines[at..].split('{').nth(1).unwrap().split('}').next().unwrap().split(',').filter_map(|x| x.trim().parse().ok()).collect();
    assert_eq!(list, crate::characters::UNIT_EXP_LEVELS.to_vec());
    assert_eq!(crate::characters::division_level(0), 0);
    assert_eq!(crate::characters::division_level(999), 0);
    assert_eq!(crate::characters::division_level(1000), 1);
    assert_eq!(crate::characters::division_level(3000), 2);
    assert_eq!(crate::characters::division_level(7500), 3);
    assert_eq!(crate::characters::division_level(9000), 4);
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let id = w.divisions.iter().find(|d| d.owner == ger && w.controller[d.loc as usize] == ger).unwrap().id;
    if let Some(d) = w.divisions.iter_mut().find(|d| d.id == id) {
        d.strength = FULL;
        d.front = aoww_types::CountryId(NONE);
        d.order = NO_HOP;
        d.next = NO_HOP;
    }
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::CreateArmy { owner: CountryId(ger), name: "Drill".into() })],
    );
    let army_id = w.army_command.armies.last().unwrap().id;
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::AddToArmy { owner: CountryId(ger), army_id, divisions: vec![id] })],
    );
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::SetArmyExercise { owner: CountryId(ger), army_id, exercising: true })],
    );
    let exp = |w: &World| w.divisions.iter().find(|d| d.id == id).unwrap().exp;
    let start = exp(&w);
    for _ in 0..30 {
        aoww_core::testkit::scenarios::tick_army_exercise(&mut w);
    }
    let per_day = (w.st.defines.unit_experience_per_training_day * 10_000.0).round() as u16;
    assert_eq!(exp(&w), start + 30 * per_day, "each exercise day teaches UNIT_EXPERIENCE_PER_TRAINING_DAY");
    for _ in 0..1000 {
        aoww_core::testkit::scenarios::tick_army_exercise(&mut w);
    }
    let cap = (crate::characters::UNIT_EXP_LEVELS[w.st.defines.training_max_level as usize] * 10_000.0) as u16 - 1;
    assert_eq!(exp(&w), cap, "exercise stops at the level TRAINING_MAX_LEVEL names");
    assert_eq!(crate::characters::division_level(exp(&w)), w.st.defines.training_max_level);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn leaders_gain_levels_and_stat_points_from_experience() {
    let Some(dir) = crate::testkit::game_dir() else { return };
    // The constants follow the game's tables.
    assert_eq!(skill_file_value(&dir, "00_attack_skills.txt", "offence") * 1000.0, crate::characters::SKILL_ATTACK_PER_MILLE as f32);
    assert_eq!(skill_file_value(&dir, "00_defense_skills.txt", "defence") * 1000.0, crate::characters::SKILL_DEFENSE_PER_MILLE as f32);
    assert_eq!(
        skill_file_value(&dir, "00_planning_skills.txt", "max_planning") * 1000.0,
        crate::characters::SKILL_MAX_PLANNING_PER_MILLE as f32
    );
    assert!(
        (skill_file_value(&dir, "00_planning_skills.txt", "planning_speed") * 100.0
            - crate::characters::SKILL_PLANNING_SPEED_PER_CENT as f32)
            .abs()
            < 1e-3
    );
    let costs = std::fs::read_to_string(dir.join("common/unit_leader/00_skills.txt")).unwrap();
    let from_file: Vec<i32> = costs
        .split("type = corps_commander")
        .take(9)
        .filter_map(|chunk| chunk.rsplit("cost = ").next().and_then(|t| t.split_whitespace().next()).and_then(|n| n.parse().ok()))
        .collect();
    assert_eq!(from_file.len(), 9, "nine levels of experience cost");
    assert_eq!(from_file, crate::characters::XP_TO_LEVEL.to_vec());

    let Some((mut w, data)) = world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let general = (0..w.people.character_data.characters.len() as u32)
        .find(|&i| {
            w.people.characters[ger as usize].contains(&w.people.character_data.characters[i as usize].id)
                && w.people.character_data.characters[i as usize]
                    .leader
                    .as_ref()
                    .is_some_and(|l| l.rank == "corps_commander" && l.skill < 6)
        })
        .expect("a recruited German general of low level");
    let level = leader_level(&w, general);
    let stats = leader_stats(&w, general).unwrap();
    // Not enough experience: nothing changes.
    aoww_core::sim::test_runtime::grant_leader_xp(
        &mut w,
        general,
        CountryId(ger),
        crate::characters::XP_TO_LEVEL[level as usize] * 100 - 1,
    );
    assert_eq!(leader_level(&w, general), level);
    // Exactly enough: one level and three stat points.
    aoww_core::sim::test_runtime::grant_leader_xp(&mut w, general, CountryId(ger), 1);
    assert_eq!(leader_level(&w, general), level + 1);
    let after = leader_stats(&w, general).unwrap();
    assert_eq!(
        after.iter().map(|&x| x as i32).sum::<i32>() - stats.iter().map(|&x| x as i32).sum::<i32>(),
        w.st.defines.commander_level_up_stat_count as i32,
        "the level up adds the defined number of stat points"
    );
    // More experience: several levels at once, never past the cap.
    aoww_core::sim::test_runtime::grant_leader_xp(&mut w, general, CountryId(ger), 2_000_000);
    assert!(leader_level(&w, general) > level + 1 && leader_level(&w, general) <= crate::characters::SKILL_MAX);
    assert!(leader_stats(&w, general).unwrap().iter().all(|&x| x <= crate::characters::SKILL_MAX));
    // The stats reach combat: an army under the general fights with the earned attack skill.
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::CreateArmy { owner: CountryId(ger), name: "Field".into() })],
    );
    let army_id = w.army_command.armies.last().unwrap().id;
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::SetArmyGeneral { owner: CountryId(ger), army_id, general: Some(general) })],
    );
    let army = w.army_command.armies.iter().find(|a| a.id == army_id).unwrap();
    let attack = leader_stats(&w, general).unwrap()[0];
    assert_eq!(army.attack_bonus(&w.people.character_data, &w.people.leader_progress), crate::characters::skill_attack_bonus(attack));
    // Progress is saved.
    let save = save_path("leaders");
    crate::sim::save_state::save_to(&w, &save).unwrap();
    let (mut loaded, _) = world(WarMode::None).unwrap();
    crate::sim::save_state::load_from(&mut loaded, &save).unwrap();
    std::fs::remove_file(&save).ok();
    assert_eq!(leader_level(&loaded, general), leader_level(&w, general));
    assert_eq!(leader_stats(&loaded, general), leader_stats(&w, general));
    assert_eq!(crate::sim::world_day::checksum(&loaded), crate::sim::world_day::checksum(&w));
    // A commander's planning skill raises the planning ceiling of the divisions under them.
    Arc::make_mut(&mut w.st).installed_dlcs.remove("Thunder at Our Gates");
    let planning = leader_stats(&w, general).unwrap()[2] as i16;
    let id = w.divisions.iter().find(|d| d.owner == ger).unwrap().id;
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::AddToArmy { owner: CountryId(ger), army_id, divisions: vec![id] })],
    );
    let i = w.divisions.iter().position(|d| d.id == id).unwrap();
    w.divisions[i].strength = FULL;
    w.divisions[i].manual = true;
    w.divisions[i].order = 42;
    w.divisions[i].front = aoww_types::CountryId(data.tag("POL").unwrap());
    w.divisions[i].next = NO_HOP;
    w.divisions[i].progress_m = 0;
    for _ in 0..200 {
        division_upkeep(&mut w);
    }
    let ceiling = ((w.st.defines.planning_max + w.countries.country_mods[ger as usize].max_planning) * 1000.0).round() as i16
        + planning * crate::characters::SKILL_MAX_PLANNING_PER_MILLE;
    assert_eq!(w.divisions[i].planning, ceiling, "planning tops out at the base ceiling plus 2 points per skill point");
}

#[test]
fn armoured_exercise_earns_no_xp_without_fuel() {
    let _backdrop = crate::testkit::synthetic_backdrop();
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let c = ger as usize;
    // Fuel is derived from the actual issued template, so select a real tank
    // division rather than relabelling the first infantry division's kind.
    let mut d =
        *w.divisions.iter().find(|d| d.owner == ger && d.kind == DivisionKind::Armor && w.controller[d.loc as usize] == ger).unwrap();
    d.loc = w.capital[c].raw();
    d.strength = FULL;
    d.front = aoww_types::CountryId(NONE);
    d.order = NO_HOP;
    d.next = NO_HOP;
    d.progress_m = 0;
    let id = d.id;
    w.divisions = vec![d];
    aoww_core::testkit::scenarios::supply(&mut w);
    assert!(crate::sim::unit_fuel::base_fuel::division_base_fuel_hour(&w, &w.divisions[0]) > 0.0);
    assert_eq!(equipment_delivery_ratio(&w, &w.divisions[0]), 1000);
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::CreateArmy { owner: CountryId(ger), name: "Fuel test".into() })],
    );
    let army_id = w.army_command.armies.last().unwrap().id;
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::AddToArmy { owner: CountryId(ger), army_id, divisions: vec![id] })],
    );
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::SetArmyExercise { owner: CountryId(ger), army_id, exercising: true })],
    );
    w.pools.fuel[c] = 0;
    for _ in 0..30 {
        aoww_core::testkit::scenarios::tick_army_exercise(&mut w);
    }
    assert_eq!(w.experience.army_experience[c], 0, "no fuel: an armoured exercise earns nothing");
    w.pools.fuel[c] = 100_000;
    for _ in 0..96 {
        if crate::sim::unit_fuel::ratios::division_fuel_ratio(&w, id) == 1000 {
            break;
        }
        let hour = w.logistics.unit_fuel_last_hour.map_or(0, |h| h + 1);
        w.day = (hour / 24) as u32;
        aoww_core::testkit::scenarios::prepare_unit_fuel_hour(&mut w, hour);
    }
    assert_eq!(crate::sim::unit_fuel::ratios::division_fuel_ratio(&w, id), 1000, "delivered fuel reaches the actual unit store");
    for _ in 0..30 {
        aoww_core::testkit::scenarios::tick_army_exercise(&mut w);
    }
    assert!(w.experience.army_experience[c] > 0, "with fuel it earns again");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn army_exercise_earns_fractional_xp_and_survives_save() {
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let c = ger as usize;
    let id = w.divisions.iter().find(|d| d.owner == ger && w.controller[d.loc as usize] == ger).unwrap().id;
    if let Some(d) = w.divisions.iter_mut().find(|d| d.id == id) {
        d.strength = FULL;
        d.front = aoww_types::CountryId(NONE);
        d.order = NO_HOP;
        d.next = NO_HOP;
    }
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::CreateArmy { owner: CountryId(ger), name: "Exercise test".into() })],
    );
    let army_id = w.army_command.armies.last().unwrap().id;
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::AddToArmy { owner: CountryId(ger), army_id, divisions: vec![id] })],
    );
    if let Some(d) = w.divisions.iter_mut().find(|d| d.id == id) {
        d.order = 42;
        d.next = 42;
        d.progress_m = 100;
    }
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::SetArmyExercise { owner: CountryId(ger), army_id, exercising: true })],
    );
    let division = w.divisions.iter().find(|d| d.id == id).unwrap();
    assert_eq!(
        (division.order, division.next, division.progress_m),
        (NO_HOP, NO_HOP, 0),
        "starting exercise cancels the army's old move order"
    );
    for _ in 0..30 {
        aoww_core::testkit::scenarios::tick_army_exercise(&mut w);
    }
    assert!(w.experience.army_experience[c] > 0, "one division eventually earns national XP");
    assert!(w.experience.army_experience[c] <= 240, "exercise is bounded by 0.08 XP per day");
    assert_eq!(
        w.divisions.iter().find(|d| d.id == id).unwrap().org,
        (FULL as f32 * w.st.defines.training_org).round() as i32,
        "an exercising division obeys the vanilla organisation ceiling"
    );
    w.experience.army_experience[c] = 0;
    w.experience.army_training_xp_carry[c] = 0;
    w.countries.country_mods[c].army_experience_factor = 1_000.0;
    aoww_core::testkit::scenarios::tick_army_exercise(&mut w);
    assert_eq!(w.experience.army_experience[c], 8, "country modifiers cannot exceed the exercise daily cap");
    let path = save_path("army_exercise");
    crate::sim::save_state::save_to(&w, &path).unwrap();
    let (mut loaded, _) = world(WarMode::None).unwrap();
    crate::sim::save_state::load_from(&mut loaded, &path).unwrap();
    std::fs::remove_file(&path).ok();
    assert!(loaded.army_command.armies[0].exercising);
    assert_eq!(loaded.experience.army_training_xp_carry, w.experience.army_training_xp_carry);
    assert_eq!(crate::sim::world_day::checksum(&loaded), crate::sim::world_day::checksum(&w));
    let _ = crate::sim::world_commands::apply_commands(
        &mut loaded,
        &[Command::Army(crate::sim::ArmyCommand::SetArmyExercise { owner: CountryId(ger), army_id, exercising: false })],
    );
    let before = loaded.experience.army_experience[c];
    loaded.divisions.iter_mut().find(|d| d.id == id).unwrap().org = FULL;
    aoww_core::testkit::scenarios::tick_army_exercise(&mut loaded);
    assert_eq!(loaded.experience.army_experience[c], before);
    assert_eq!(loaded.divisions.iter().find(|d| d.id == id).unwrap().org, FULL, "stopping exercise removes the organisation ceiling");
    let _ = crate::sim::world_commands::apply_commands(
        &mut loaded,
        &[Command::Army(crate::sim::ArmyCommand::SetArmyExercise { owner: CountryId(ger), army_id, exercising: true })],
    );
    let _ = crate::sim::world_commands::apply_commands(
        &mut loaded,
        &[Command::Army(crate::sim::ArmyCommand::SetArmyPlan {
            owner: CountryId(ger),
            army_id,
            plan: ArmyPlan { kind: PlanKind::Move, enemy: NONE, target: 42, executing: true },
        })],
    );
    assert!(!loaded.army_command.armies[0].exercising, "starting a combat plan ends exercise");
}

/// T07 acceptance: the player groups divisions into an army, appoints a
/// commander from the country's own leaders, and the army's orders follow
/// its plan.
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn army_groups_divisions_under_a_general() {
    let Some((mut w, data)) = crate::testkit::real_world(WarMode::Historical) else { return };
    let ger = data.tag("GER").unwrap();
    let (gc, pol) = (ger as usize, data.tag("POL").unwrap());
    // A general: one of Germany's own recruited commanders.
    let recruited = w.people.characters[gc].clone();
    let general =
        w.st.character_data
            .characters
            .iter()
            .position(|c| recruited.contains(&c.id) && c.leader.as_ref().is_some_and(|l| !l.is_field_marshal()))
            .expect("Germany has recruited corps commanders") as u32;
    // A recruited character who is no commander at all is refused.
    let advisor_only =
        w.people.character_data.characters.iter().position(|c| recruited.contains(&c.id) && c.leader.is_none()).map(|i| i as u32);
    // And a commander of another country is refused.
    let foreign =
        w.people.character_data.characters.iter().position(|c| !recruited.contains(&c.id) && c.leader.is_some()).map(|i| i as u32);

    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::CreateArmy { owner: CountryId(ger), name: "第一军团".into() })],
    );
    let army_id = w.army_command.armies.last().unwrap().id;
    assert_eq!(w.army_command.armies.len(), 1);
    assert_eq!(w.army_command.armies[0].owner, ger);

    // Group three divisions.
    let ids: Vec<u32> = w.divisions.iter().filter(|d| d.owner == ger).take(3).map(|d| d.id).collect();
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::AddToArmy { owner: CountryId(ger), army_id, divisions: ids.clone() })],
    );
    assert_eq!(w.army_command.armies[0].divisions, ids, "the army holds the divisions given");
    assert!(w.divisions.iter().filter(|d| ids.contains(&d.id)).all(|d| d.army == army_id as u16 && d.manual));

    // Appointing the general.
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::SetArmyGeneral { owner: CountryId(ger), army_id, general: Some(general) })],
    );
    assert_eq!(w.army_command.armies[0].general, Some(general));
    let leader = w.people.character_data.characters[general as usize].leader.clone().unwrap();
    assert!(w.army_command.armies[0].attack_bonus(&w.people.character_data, &w.people.leader_progress) == leader.attack_bonus_per_mille());
    if let Some(a) = advisor_only {
        let _ = crate::sim::world_commands::apply_commands(
            &mut w,
            &[Command::Army(crate::sim::ArmyCommand::SetArmyGeneral { owner: CountryId(ger), army_id, general: Some(a) })],
        );
        assert_eq!(w.army_command.armies[0].general, Some(general), "a character who is no commander cannot take command");
    }
    if let Some(f) = foreign {
        let _ = crate::sim::world_commands::apply_commands(
            &mut w,
            &[Command::Army(crate::sim::ArmyCommand::SetArmyGeneral { owner: CountryId(ger), army_id, general: Some(f) })],
        );
        assert_eq!(w.army_command.armies[0].general, Some(general), "another country's commander cannot take command");
    }

    // The orders follow the plan: a front against Poland, executing.
    declare_war(&mut w, CountryId(ger), CountryId(pol));
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::SetArmyPlan {
            owner: CountryId(ger),
            army_id,
            plan: ArmyPlan { kind: PlanKind::Front, enemy: pol, target: 0, executing: true },
        })],
    );
    crate::sim::world_day::step_day(&mut w);
    assert!(
        w.divisions.iter().filter(|d| ids.contains(&d.id)).all(|d| d.front == pol),
        "an executing front plan puts the army on the Polish border"
    );
    assert!(
        w.divisions.iter().filter(|d| ids.contains(&d.id)).all(|d| d.leader_attack > 0 || d.leader_defense > 0),
        "the commander's skill reaches the divisions"
    );
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn commander_division_caps_reject_overflow_without_moving_divisions() {
    let Some((mut w, data)) = crate::testkit::real_world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let country = ger as usize;
    let corps_capacity = w.st.defines.corps_commander_divisions_cap as usize;
    let field_marshal_capacity = w.st.defines.field_marshal_divisions_cap as usize;
    assert_eq!(corps_capacity, 24, "the project data carries the vanilla corps command cap");
    assert_eq!(field_marshal_capacity, 24, "the project data carries the vanilla field marshal cap");
    assert_eq!(w.st.defines.field_marshal_armies_cap, 5, "the vanilla group army limit is parsed");

    let recruited = &w.people.characters[country];
    let find_commander = |field_marshal: bool| {
        w.people
            .character_data
            .characters
            .iter()
            .enumerate()
            .find(|(_, c)| recruited.contains(&c.id) && c.leader.as_ref().is_some_and(|leader| leader.is_field_marshal() == field_marshal))
            .map(|(index, _)| index as u32)
            .expect("Germany has both commander ranks")
    };
    let general = find_commander(false);
    let field_marshal = find_commander(true);
    let ids: Vec<u32> = w.divisions.iter().filter(|d| d.owner == ger).take(corps_capacity + 1).map(|d| d.id).collect();
    assert_eq!(ids.len(), corps_capacity + 1, "Germany has enough divisions to exercise the vanilla limit");

    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::CreateArmy { owner: CountryId(ger), name: "Corps cap".into() })],
    );
    let corps_army = w.army_command.armies.last().unwrap().id;
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::AddToArmy {
            owner: CountryId(ger),
            army_id: corps_army,
            divisions: ids[..corps_capacity].to_vec(),
        })],
    );
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::SetArmyGeneral { owner: CountryId(ger), army_id: corps_army, general: Some(general) })],
    );
    assert_eq!(w.army_command.armies.last().unwrap().divisions.len(), corps_capacity);
    assert_eq!(w.army_command.armies.last().unwrap().general, Some(general));
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::AddToArmy {
            owner: CountryId(ger),
            army_id: corps_army,
            divisions: vec![ids[corps_capacity]],
        })],
    );
    assert_eq!(w.army_command.armies.last().unwrap().divisions.len(), corps_capacity, "an over-capacity join is rejected");
    assert_eq!(w.divisions.iter().find(|d| d.id == ids[corps_capacity]).unwrap().army, NONE, "the rejected division stays unassigned");

    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::CreateArmy { owner: CountryId(ger), name: "Over cap".into() })],
    );
    let overfull_army = w.army_command.armies.last().unwrap().id;
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::AddToArmy { owner: CountryId(ger), army_id: overfull_army, divisions: ids.clone() })],
    );
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::SetArmyGeneral { owner: CountryId(ger), army_id: overfull_army, general: Some(general) })],
    );
    assert_eq!(
        w.army_command.armies.iter().find(|army| army.id == overfull_army).unwrap().general,
        None,
        "an over-capacity army cannot receive a corps commander"
    );
    assert_eq!(
        w.army_command.armies.iter().find(|army| army.id == corps_army).unwrap().general,
        Some(general),
        "a rejected reassignment leaves the commander's current appointment intact"
    );

    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::CreateArmy { owner: CountryId(ger), name: "Field marshal cap".into() })],
    );
    let marshal_army = w.army_command.armies.last().unwrap().id;
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::AddToArmy {
            owner: CountryId(ger),
            army_id: marshal_army,
            divisions: ids[..field_marshal_capacity].to_vec(),
        })],
    );
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::SetArmyGeneral {
            owner: CountryId(ger),
            army_id: marshal_army,
            general: Some(field_marshal),
        })],
    );
    assert_eq!(w.army_command.armies.iter().find(|army| army.id == marshal_army).unwrap().general, Some(field_marshal));
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::AddToArmy {
            owner: CountryId(ger),
            army_id: marshal_army,
            divisions: vec![ids[field_marshal_capacity]],
        })],
    );
    assert_eq!(
        w.army_command.armies.iter().find(|army| army.id == marshal_army).unwrap().divisions.len(),
        field_marshal_capacity,
        "a field marshal's army also rejects divisions above its define cap"
    );
    assert_eq!(
        w.army_command.armies.iter().find(|army| army.id == overfull_army).unwrap().divisions,
        vec![ids[field_marshal_capacity]],
        "the rejected transfer leaves its source army intact"
    );
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_commander_transfers_between_armies_and_can_be_dismissed() {
    let Some((mut w, data)) = crate::testkit::real_world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let general = w
        .people
        .character_data
        .characters
        .iter()
        .enumerate()
        .find(|(_, c)| c.leader.is_some() && w.people.characters[ger as usize].contains(&c.id))
        .map(|(i, _)| i as u32)
        .expect("Germany has a commander");
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[
            Command::Army(crate::sim::ArmyCommand::CreateArmy { owner: CountryId(ger), name: "First".into() }),
            Command::Army(crate::sim::ArmyCommand::CreateArmy { owner: CountryId(ger), name: "Second".into() }),
        ],
    );
    let first = w.army_command.armies[0].id;
    let second = w.army_command.armies[1].id;
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::SetArmyGeneral { owner: CountryId(ger), army_id: first, general: Some(general) })],
    );
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::SetArmyGeneral { owner: CountryId(ger), army_id: second, general: Some(general) })],
    );
    assert_eq!(w.army_command.armies[0].general, None, "the former army releases the commander");
    assert_eq!(w.army_command.armies[1].general, Some(general));
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::SetArmyGeneral { owner: CountryId(ger), army_id: u32::MAX, general: Some(general) })],
    );
    assert_eq!(w.army_command.armies[1].general, Some(general), "an invalid destination changes nothing");
    let path = save_path("commander_transfer");
    crate::sim::save_state::save_to(&w, &path).unwrap();
    let (mut loaded, _) = crate::testkit::real_world(WarMode::None).unwrap();
    crate::sim::save_state::load_from(&mut loaded, &path).unwrap();
    std::fs::remove_file(&path).ok();
    assert_eq!(loaded.army_command.armies[0].general, None);
    assert_eq!(loaded.army_command.armies[1].general, Some(general));
    let _ = crate::sim::world_commands::apply_commands(
        &mut loaded,
        &[Command::Army(crate::sim::ArmyCommand::SetArmyGeneral { owner: CountryId(ger), army_id: second, general: None })],
    );
    assert_eq!(loaded.army_command.armies[1].general, None);
}

/// T07 acceptance: army groups hold up to the vanilla armies cap under one
/// field marshal, whose skill reaches member divisions at the define ratio.
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn army_groups_hold_armies_under_one_field_marshal() {
    let Some((mut w, data)) = crate::testkit::real_world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let armies_cap = w.st.defines.field_marshal_armies_cap;
    assert_eq!(armies_cap, 5, "the vanilla army-group membership cap");
    assert!((w.st.defines.field_marshal_army_bonus_ratio - 0.5).abs() < 1e-6, "the vanilla field marshal bonus ratio");

    let recruited = &w.people.characters[ger as usize];
    let find_commander = |field_marshal: bool| {
        w.people
            .character_data
            .characters
            .iter()
            .enumerate()
            .find(|(_, c)| recruited.contains(&c.id) && c.leader.as_ref().is_some_and(|leader| leader.is_field_marshal() == field_marshal))
            .map(|(index, _)| index as u32)
            .expect("Germany has both commander ranks")
    };
    let general = find_commander(false);
    let field_marshal = find_commander(true);

    for i in 0..armies_cap + 1 {
        let _ = crate::sim::world_commands::apply_commands(
            &mut w,
            &[Command::Army(crate::sim::ArmyCommand::CreateArmy { owner: CountryId(ger), name: format!("Armee {i}") })],
        );
    }
    let ids: Vec<u32> = w.army_command.armies.iter().map(|a| a.id).collect();
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::CreateArmyGroup { owner: CountryId(ger), name: "Heeresgruppe B".into() })],
    );
    let group = w.army_command.army_groups.last().unwrap().id;
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::AddArmiesToGroup {
            owner: CountryId(ger),
            group_id: group,
            armies: ids[..armies_cap as usize].to_vec(),
        })],
    );
    assert_eq!(w.army_command.army_groups[0].armies.len(), armies_cap as usize, "the first five armies joined");
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::AddArmiesToGroup {
            owner: CountryId(ger),
            group_id: group,
            armies: vec![*ids.last().unwrap()],
        })],
    );
    assert_eq!(w.army_command.army_groups[0].armies.len(), armies_cap as usize, "the vanilla armies cap rejects another member");

    // An army leaves its previous group when it joins another one.
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::CreateArmyGroup { owner: CountryId(ger), name: "Heeresgruppe A".into() })],
    );
    let group2 = w.army_command.army_groups.last().unwrap().id;
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::AddArmiesToGroup { owner: CountryId(ger), group_id: group2, armies: vec![ids[0]] })],
    );
    assert!(w.army_command.army_groups.iter().find(|g| g.id == group2).unwrap().armies.contains(&ids[0]));
    assert!(
        !w.army_command.army_groups.iter().find(|g| g.id == group).unwrap().armies.contains(&ids[0]),
        "the army left its previous group"
    );

    // One command per character, in both directions, and only a field
    // marshal may command an army group.
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::SetGroupMarshal {
            owner: CountryId(ger),
            group_id: group2,
            marshal: Some(field_marshal),
        })],
    );
    assert_eq!(w.army_command.army_groups.iter().find(|g| g.id == group2).unwrap().marshal, Some(field_marshal));
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::SetArmyGeneral { owner: CountryId(ger), army_id: ids[1], general: Some(field_marshal) })],
    );
    assert_eq!(
        w.army_command.army_groups.iter().find(|g| g.id == group2).unwrap().marshal,
        None,
        "an army command releases the group command"
    );
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::SetGroupMarshal {
            owner: CountryId(ger),
            group_id: group2,
            marshal: Some(field_marshal),
        })],
    );
    assert_eq!(w.army_command.armies.iter().find(|a| a.id == ids[1]).unwrap().general, None, "a group command releases the army command");
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::SetGroupMarshal { owner: CountryId(ger), group_id: group2, marshal: Some(general) })],
    );
    assert_eq!(
        w.army_command.army_groups.iter().find(|g| g.id == group2).unwrap().marshal,
        Some(field_marshal),
        "a corps commander cannot take an army group; the marshal keeps command"
    );

    // The marshal's skill reaches member divisions at the define ratio.
    let member_ids: Vec<u32> = w.divisions.iter().filter(|d| d.owner == ger).take(2).map(|d| d.id).collect();
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::AddToArmy { owner: CountryId(ger), army_id: ids[0], divisions: member_ids.clone() })],
    );
    // No marshal yet: the baseline bonuses.
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::SetGroupMarshal { owner: CountryId(ger), group_id: group2, marshal: None })],
    );
    refresh_armies(&mut w);
    let before = w.divisions.iter().find(|d| d.id == member_ids[0]).map(|d| (d.leader_attack, d.leader_defense)).unwrap();
    let outside_before =
        w.divisions.iter().find(|d| d.owner == ger && !member_ids.contains(&d.id)).map(|d| (d.leader_attack, d.leader_defense)).unwrap();
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::SetGroupMarshal {
            owner: CountryId(ger),
            group_id: group2,
            marshal: Some(field_marshal),
        })],
    );
    refresh_armies(&mut w);
    let leader = w.people.character_data.characters[field_marshal as usize].leader.as_ref().unwrap();
    let expect = |bonus: i16| (bonus as f32 * w.st.defines.field_marshal_army_bonus_ratio).round() as i16;
    let after = w.divisions.iter().find(|d| d.id == member_ids[0]).map(|d| (d.leader_attack, d.leader_defense)).unwrap();
    assert_eq!(after.0, before.0 + expect(leader.attack_bonus_per_mille()), "the marshal's attack skill reaches the division");
    assert_eq!(after.1, before.1 + expect(leader.defense_bonus_per_mille()), "so does the defence skill");
    // A non-member division sees no change.
    let outside_after =
        w.divisions.iter().find(|d| d.owner == ger && !member_ids.contains(&d.id)).map(|d| (d.leader_attack, d.leader_defense)).unwrap();
    assert_eq!(outside_after, outside_before, "divisions outside the group are unaffected");

    // Deleting a member army drops it from the group; disbanding the group
    // leaves its armies in place.
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::DeleteArmy { owner: CountryId(ger), army_id: ids[0] })],
    );
    assert!(
        !w.army_command.army_groups.iter().find(|g| g.id == group2).unwrap().armies.contains(&ids[0]),
        "the deleted army left the group"
    );
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::DeleteArmyGroup { owner: CountryId(ger), group_id: group2 })],
    );
    assert!(w.army_command.army_groups.iter().find(|g| g.id == group2).is_none());
    assert!(w.army_command.armies.iter().any(|a| a.id == ids[1]), "the armies survive the group");

    // A group with its marshal survives a save.
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::CreateArmyGroup { owner: CountryId(ger), name: "Heeresgruppe C".into() })],
    );
    let group3 = w.army_command.army_groups.last().unwrap().id;
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::SetGroupMarshal {
            owner: CountryId(ger),
            group_id: group3,
            marshal: Some(field_marshal),
        })],
    );
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::AddArmiesToGroup {
            owner: CountryId(ger),
            group_id: group3,
            armies: vec![ids[1], ids[2]],
        })],
    );
    let path = save_path("army_groups");
    crate::sim::save_state::save_to(&w, &path).unwrap();
    let (mut loaded, _) = crate::testkit::real_world(WarMode::None).unwrap();
    crate::sim::save_state::load_from(&mut loaded, &path).unwrap();
    std::fs::remove_file(&path).ok();
    let restored = loaded.army_command.army_groups.iter().find(|g| g.id == group3).unwrap();
    assert_eq!(restored.name, "Heeresgruppe C");
    assert_eq!(restored.marshal, Some(field_marshal));
    assert_eq!(restored.armies, vec![ids[1], ids[2]]);
    assert_eq!(crate::sim::world_day::checksum(&loaded), crate::sim::world_day::checksum(&w));
}

#[test]
fn creating_an_army_with_selected_divisions_uses_monotonic_id() {
    let _backdrop = crate::testkit::synthetic_backdrop();
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let division = w.divisions.iter().find(|d| d.owner == ger).unwrap().id;
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::CreateArmy { owner: CountryId(ger), name: "Old".into() })],
    );
    let old = w.army_command.armies.last().unwrap().id;
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::DeleteArmy { owner: CountryId(ger), army_id: old })],
    );
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::CreateArmyWithDivisions {
            owner: CountryId(ger),
            name: "New".into(),
            divisions: vec![division],
        })],
    );
    let current = w.army_command.armies.last().unwrap();
    assert_ne!(current.id, old, "deleted IDs are not reused");
    assert_eq!(current.divisions, vec![division], "selection attaches to the new ID atomically");
    assert_eq!(w.divisions.iter().find(|d| d.id == division).unwrap().army, current.id as u16);
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::RemoveFromArmy { owner: CountryId(ger), divisions: vec![division] })],
    );
    assert!(w.army_command.armies.last().unwrap().divisions.is_empty());
}
