//! Special projects: breakthrough costs, prototype iterations and rewards, completion with its
//! hidden technology, basic research, capture, the facility AI, scripts and saves.
use aoww_core::sim::Army;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::sim::res;
use aoww_core::sim::special_projects::Facility;
use aoww_core::sim::special_projects::PERCENT;
use aoww_core::sim::special_projects::POINT;
use aoww_core::testkit::scenarios::add_breakthrough;
use aoww_core::testkit::scenarios::add_scientist_level;
use aoww_core::testkit::scenarios::add_scientist_record;
use aoww_core::testkit::scenarios::add_scientist_xp;
use aoww_core::testkit::scenarios::add_special_project_facility;
use aoww_core::testkit::scenarios::assign_scientist;
use aoww_core::testkit::scenarios::cancel_special_project;
use aoww_core::testkit::scenarios::complete_special_project;
use aoww_core::testkit::scenarios::generate_scientist;
use aoww_core::testkit::scenarios::grant_exile_army_leader;
use aoww_core::testkit::scenarios::project_state_mut;
use aoww_core::testkit::scenarios::queue_state_repairs;
use aoww_core::testkit::scenarios::refresh_nuclear_supply;
use aoww_core::testkit::scenarios::remove_special_project_facility;
use aoww_core::testkit::scenarios::reset_special_projects_of;
use aoww_core::testkit::scenarios::roll_prototype_reward;
use aoww_core::testkit::scenarios::scientist_of_character;
use aoww_core::testkit::scenarios::sp_weight;
use aoww_core::testkit::scenarios::special_project_resource_demand;
use aoww_core::testkit::scenarios::start_special_project;
use aoww_core::testkit::scenarios::state_special_projects;
use aoww_core::testkit::scenarios::state_supportive_scientists;
use aoww_core::testkit::scenarios::support_scientist;
use aoww_core::testkit::scenarios::tick_special_project_ai;
use aoww_core::testkit::steps::clear_dynamic_country_state;
use aoww_core::testkit::steps::tech_sharing_bonus;
use aoww_sim_politics::special_projects::basic_research_bonus;
use aoww_sim_politics::special_projects::scientist_speed;
use std::sync::Arc;

const GER: u16 = 0;
const POL: u16 = 1;

use aoww_core::testkit::scenarios::run_build_queue;
use aoww_core::testkit::script;

fn world() -> World {
    let data = aoww_core::testkit::grid_data(12, 4, &["GER", "POL"], 1, 2);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(12, 4, 0)), &data, WarMode::None, 1.0);
    let sources = aoww_core::special_projects::Sources {
        constants: vec!["sp_time = { schema = { any_key = yes } prototype = { short = 10 } }
            sp_complexity = { half = { min = 50 max = 50 } }
            sp_scientist_xp_gain = { low = 70 }".into()],
        specializations: vec!["specialization_land = { color = { 0 255 0 } } specialization_air = { }".into()],
        buildings: vec!["buildings = { land_facility = { specialization = { specialization_land } } }".into()],
        traits: vec!["scientist_trait_fast = { modifier = { special_project_speed_factor = 1.0 } }".into()],
        rewards: vec!["reward_pp = { fire_only_once = yes threshold = { min = 0 max = 100 } weight = { base = 5 }
            option = { token = take iteration_output = { country_effects = { add_political_power = 5 FROM = { set_project_flag = got_pp } } } } }".into()],
        projects: vec!["sp_test = { specialization = specialization_land breakthrough_cost = { specialization_land = 1 }
            prototype_time = sp_time.prototype.short complexity = sp_complexity.half project_tags = sp_tag_tank empty_reward_weight = { base = 0 }
            project_output = { country_effects = { set_country_flag = sp_done } enable_subunits = { test_unit } }
            generic_prototype_rewards = { reward_pp } }
            sp_child = { specialization = specialization_land special_project_parent = { sp_test } prototype_time = 5 complexity = 100 }".into()],
    };
    let st = Arc::make_mut(&mut w.st);
    let mut tech = (*st.tech).clone();
    st.special_projects = Arc::new(aoww_core::special_projects::from_texts(&sources, &Default::default(), &mut tech).unwrap());
    st.tech = Arc::new(tech);
    let n = w.st.tech.techs.len();
    for row in &mut w.research.researched {
        row.resize(n, false);
    }
    w.strategic.special_projects.sp_breakthrough = vec![vec![0; 2]; w.st.n_countries];
    let province = w.capital[GER as usize];
    w.supply[province.index()] = 300;
    w.strategic.special_projects.sp_facilities.push(Facility {
        province: province.raw(),
        specialization: 0,
        country: GER,
        ..Default::default()
    });
    w
}

fn scientist(w: &mut World, level: u8) -> u32 {
    let role = aoww_core::characters::ScientistRole { skills: vec![("specialization_land".into(), level)], traits: Vec::new() };
    generate_scientist(w, GER, &role) as u32
}

fn scientist_retirement_roundtrip(w: &mut World) -> World {
    let bytes = aoww_core::testkit::encode_world(w).unwrap();
    let mut restored = world();
    aoww_core::testkit::decode_world(&mut restored, bytes.clone()).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&restored), aoww_core::sim::world_day::checksum(w));
    assert_eq!(restored.strategic.special_projects.sp_scientists, w.strategic.special_projects.sp_scientists);
    assert_eq!(restored.strategic.special_projects.sp_facilities, w.strategic.special_projects.sp_facilities);
    assert_eq!(restored.strategic.special_projects.sp_projects, w.strategic.special_projects.sp_projects);
    assert_eq!(restored.strategic.special_projects.sp_support, w.strategic.special_projects.sp_support);
    assert_eq!(restored.people.characters, w.people.characters);
    let mut rewritten = aoww_core::save::Bin::writer();
    rewritten.header(&mut aoww_core::save::Header::default());
    aoww_core::testkit::steps::state_all(&mut restored, &mut rewritten);
    assert_eq!(rewritten.written().unwrap(), bytes);
    restored
}

#[test]
fn facility_construction_queue_pays_creates_caps_and_repairs_one_real_facility() {
    use aoww_core::country_ai::{BuildingKind, Project};

    let mut w = world();
    let province = w.capital[GER as usize];
    let state = aoww_core::sim::world_map_state::state_of_province(&w, province.raw()).expect("fixture capital has a state");
    let state_id = u32::try_from(state).unwrap();
    let kind = BuildingKind::LandFacility;
    let specialization =
        w.st.special_projects
            .facility_specialization(kind.vanilla_id())
            .expect("land facility specialization is parsed from the fixture Sources");
    assert_eq!(w.controller[province.index()], GER);
    let mut foreign_facility = w.strategic.special_projects.sp_facilities[0].clone();
    w.strategic.special_projects.sp_facilities.clear();
    w.production.build_queue[GER as usize].clear();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).buildings).defs.insert(
        kind.vanilla_id().into(),
        aoww_core::buildings::BuildingDef {
            name: kind.vanilla_id().into(),
            base_cost: 1_000_000,
            base_cost_known: true,
            state_max: 1,
            state_cap_known: true,
            shares_slots: false,
            is_buildable: true,
            per_controlled_building_extra_cost: 0,
            ..Default::default()
        },
    );
    // The other country's queued work is an independent identity/isolation oracle.
    let foreign_province = w.capital[POL as usize];
    let foreign_state = aoww_core::sim::world_map_state::state_of_province(&w, foreign_province.raw()).unwrap() as u32;
    assert_ne!(foreign_state, state_id, "foreign fixture must be in a different state");
    assert_eq!(w.controller[foreign_province.index()], POL);
    foreign_facility.province = foreign_province.raw();
    foreign_facility.country = POL;
    foreign_facility.damage = 250;
    foreign_facility.repair_speed_modifier = -200;
    foreign_facility.days = 23;
    w.strategic.special_projects.sp_facilities.push(foreign_facility.clone());
    w.production.build_queue[POL as usize] =
        vec![Project { state: foreign_state, kind: BuildingKind::CivilFactory, progress: 17, ..Default::default() }];
    let foreign_queue = w.production.build_queue[POL as usize].clone();
    let foreign_facilities: Vec<_> = w.strategic.special_projects.sp_facilities.iter().filter(|f| f.country == POL).cloned().collect();
    let civ = 10;
    assert!(aoww_core::testkit::scenarios::construction_free_factories(&w, GER, civ) > 0, "fixture must have paid construction capacity");
    assert_eq!(aoww_core::testkit::scenarios::queueable_levels(&w, GER, state_id, province.raw(), kind), 1);
    let command = Command::Economy(aoww_core::sim::EconomyCommand::Build {
        owner: CountryId(GER),
        state: state_id,
        province: province.raw(),
        kind,
        count: 1,
    });
    aoww_core::sim::world_commands::try_apply_command(&mut w, &command).expect("legal facility build command");
    assert_eq!(w.production.build_queue[GER as usize].len(), 1);
    assert_eq!(
        aoww_core::testkit::scenarios::queueable_levels(&w, GER, state_id, province.raw(), kind),
        0,
        "pending build consumes the cap"
    );
    // Build uses an accepted no-op when no queueable level remains.
    aoww_core::sim::world_commands::try_apply_command(&mut w, &command).expect("capped build command is an accepted no-op");
    assert_eq!(w.production.build_queue[GER as usize].len(), 1, "second admission must not add work");
    let cost = aoww_core::sim::special_projects::construction_project_cost(&w, GER, &w.production.build_queue[GER as usize][0]);
    assert!(cost > 1);
    run_build_queue(&mut w, GER, civ);
    let paid = w.production.build_queue[GER as usize][0].progress;
    assert!(paid > 0 && paid < cost, "one work step must make real paid progress without completing: {paid}/{cost}");
    assert_eq!(w.strategic.special_projects.sp_facilities, vec![foreign_facility.clone()], "paid work must not alter the foreign facility");

    w.production.build_queue[GER as usize][0].progress = cost - 1;
    run_build_queue(&mut w, GER, civ);
    assert!(w.production.build_queue[GER as usize].is_empty());
    assert_eq!(w.strategic.special_projects.sp_facilities.len(), 2);
    let index = w
        .strategic
        .special_projects
        .sp_facilities
        .iter()
        .position(|f| f.province == province && f.country == GER)
        .expect("GER completion must create the requested facility");
    let created = w.strategic.special_projects.sp_facilities[index].clone();
    assert_eq!(
        w.strategic.special_projects.sp_facilities.iter().filter(|f| f.country == POL).cloned().collect::<Vec<_>>(),
        foreign_facilities
    );
    assert_eq!((created.province, created.country, created.specialization), (province.raw(), GER, specialization));
    assert_eq!((created.scientist, created.project, created.damage, created.repair_speed_modifier), (None, None, 0, 0));
    assert_eq!(aoww_core::testkit::scenarios::queueable_levels(&w, GER, state_id, province.raw(), kind), 0);

    // A queued item may have become stale after admission; execution must drop it.
    let mut stale = Project { state: state_id, province: province.raw(), kind, ..Default::default() };
    stale.progress = aoww_core::sim::special_projects::construction_project_cost(&w, GER, &stale);
    w.production.build_queue[GER as usize].push(stale);
    run_build_queue(&mut w, GER, civ);
    assert!(w.production.build_queue[GER as usize].is_empty(), "capped stale project must be dropped");
    assert_eq!(
        w.strategic.special_projects.sp_facilities,
        vec![foreign_facility.clone(), created.clone()],
        "stale completion must preserve both facilities"
    );

    w.strategic.special_projects.sp_facilities[index].damage = 500;
    w.strategic.special_projects.sp_facilities[index].repair_speed_modifier = -500;
    assert_eq!(queue_state_repairs(&mut w, GER, state as u16), 1);
    assert_eq!(w.production.build_queue[GER as usize].len(), 1);
    let repair = w.production.build_queue[GER as usize][0];
    assert!(repair.repair && repair.kind == kind && repair.province == province);
    let repair_cost = aoww_core::sim::special_projects::construction_project_cost(&w, GER, &repair);
    assert!(repair_cost > 1);
    w.production.build_queue[GER as usize][0].progress = repair_cost - 1;
    let mut lost_control = w.clone();
    let damaged_before = lost_control.strategic.special_projects.sp_facilities.clone();
    lost_control.controller[province.index()] = aoww_types::CountryId(POL);
    run_build_queue(&mut lost_control, GER, civ);
    assert!(lost_control.production.build_queue[GER as usize].is_empty(), "foreign-controlled stale repair must be dropped");
    assert_eq!(lost_control.strategic.special_projects.sp_facilities, damaged_before, "stale repair must not heal either facility");
    assert_eq!(lost_control.production.build_queue[POL as usize], foreign_queue);
    run_build_queue(&mut w, GER, civ);
    assert!(w.production.build_queue[GER as usize].is_empty());
    assert_eq!(
        w.strategic.special_projects.sp_facilities,
        vec![foreign_facility, created],
        "repair restores the same facility and leaves foreign fields unchanged"
    );
    assert_eq!(w.production.build_queue[POL as usize], foreign_queue, "other country's queue must be unchanged");
    assert_eq!(
        w.strategic.special_projects.sp_facilities.iter().filter(|f| f.country == POL).cloned().collect::<Vec<_>>(),
        foreign_facilities
    );
}

#[test]
fn project_inline_equipment_reward_failure_keeps_completion_retryable() {
    let mut w = world();
    let s = scientist(&mut w, 2);
    assert!(assign_scientist(&mut w, GER, 0, Some(s)).is_ok());
    w.strategic.special_projects.sp_facilities[0].project = Some(0);
    project_state_mut(&mut w, GER, 0).progress = 100 * PERCENT;
    let scientist_xp = w.strategic.special_projects.sp_scientists[s as usize].clone();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).special_projects).projects[0].output.equipment_bonus =
        Some(script("armor={armor_value=unresolved_project_number}"));
    assert!(!complete_special_project(&mut w, GER, 0, Some(0), false));
    assert!(!aoww_core::sim::special_projects::special_project_completed(&w, GER, 0));
    assert_eq!(aoww_core::sim::special_projects::project_state(&w, GER, 0).unwrap().progress, 100 * PERCENT);
    assert_eq!(w.strategic.special_projects.sp_facilities[0].project, Some(0));
    assert_eq!(w.strategic.special_projects.sp_scientists[s as usize], scientist_xp);
    assert!(w.countries.equipment_rewards.is_empty());
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).special_projects).projects[0].output.equipment_bonus =
        Some(script("armor={armor_value=0.02}"));
    let iterations = aoww_core::sim::special_projects::project_state(&w, GER, 0).unwrap().iterations;
    aoww_core::testkit::scenarios::tick_special_projects(&mut w);
    assert!(aoww_core::sim::special_projects::special_project_completed(&w, GER, 0));
    assert_eq!(
        aoww_core::sim::special_projects::project_state(&w, GER, 0).unwrap().iterations,
        iterations,
        "retry does not perform another iteration"
    );
    assert_eq!(w.countries.equipment_rewards.len(), 1);
    assert_eq!(w.countries.equipment_rewards[0].project, Some(0));
    assert_eq!(w.countries.equipment_rewards[0].bonus["armor_value"], 0.02);
    assert!(!complete_special_project(&mut w, GER, 0, Some(0), false));
    assert_eq!(w.countries.equipment_rewards.len(), 1);
}

#[test]
fn retiring_a_scientist_ends_the_role_and_frees_the_facility_immediately() {
    let mut w = world();
    let role = aoww_core::characters::ScientistRole { skills: vec![("specialization_land".into(), 2)], traits: Vec::new() };
    let s = generate_scientist(&mut w, GER, &role) as usize;
    assert!(assign_scientist(&mut w, GER, 0, Some(s as u32)).is_ok());
    add_breakthrough(&mut w, GER, Some(0), 1.0);
    assert!(start_special_project(&mut w, GER, 0, 0).is_ok());
    project_state_mut(&mut w, GER, 0).progress = 25 * PERCENT;
    let project = aoww_core::sim::special_projects::project_state(&w, GER, 0).unwrap().clone();
    add_scientist_xp(&mut w, s, 0, 310.0);
    assert_eq!(w.strategic.special_projects.sp_scientists[s].levels[0], 3);
    assert_eq!(w.strategic.special_projects.sp_scientists[s].xp[0], 10_000);
    let scientist_before = w.strategic.special_projects.sp_scientists[s].clone();
    let id = w.strategic.special_projects.sp_scientists[s].id.clone();
    let ch = w.strategic.special_projects.sp_scientists[s].character;

    assert!(aoww_core::testkit::scenarios::retire_character_fully(&mut w, GER, &id));
    assert!(w.strategic.special_projects.sp_scientists[s].removed, "the record is removed, not deleted");
    assert_eq!(scientist_of_character(&w, ch), None);
    assert_eq!(w.strategic.special_projects.sp_facilities[0].scientist, None, "the facility frees at once");
    assert_eq!(w.strategic.special_projects.sp_facilities[0].project, None);
    assert!(!w.people.characters[GER as usize].contains(&id));
    assert_eq!(
        aoww_core::sim::special_projects::project_state(&w, GER, 0),
        Some(&project),
        "retirement keeps paid country project progress"
    );
    let mut retired = scientist_before.clone();
    retired.removed = true;
    assert_eq!(w.strategic.special_projects.sp_scientists[s], retired, "retirement preserves the scientist's earned levels and XP");
    w = scientist_retirement_roundtrip(&mut w);
    assert_eq!(scientist_of_character(&w, ch), None);
    assert_eq!(w.strategic.special_projects.sp_scientists[s], retired);

    // Re-recruiting the same character revives the record without a duplicate.
    let again = add_scientist_record(&mut w, ch, &role, 0, None);
    assert_eq!(again, s);
    assert!(!w.strategic.special_projects.sp_scientists[s].removed);
    assert_eq!(
        w.strategic.special_projects.sp_scientists[s], scientist_before,
        "revival does not reset earned levels or XP to the role defaults"
    );
    w.people.characters[GER as usize].insert(id.clone());
    assert!(assign_scientist(&mut w, GER, 0, Some(s as u32)).is_ok());
    assert!(start_special_project(&mut w, GER, 0, 0).is_ok(), "the paid project can resume without another breakthrough payment");
    assert_eq!(aoww_core::sim::special_projects::project_state(&w, GER, 0), Some(&project));
    w = scientist_retirement_roundtrip(&mut w);
    assert_eq!(scientist_of_character(&w, ch), Some(s));
    assert_eq!(w.strategic.special_projects.sp_scientists[s], scientist_before);
    // Retiring the character from another country leaves the record alone.
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(!aoww_core::testkit::scenarios::retire_character_fully(&mut w, POL, &id));
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "another country cannot change any role or project record");
    assert!(!w.strategic.special_projects.sp_scientists[s].removed);
    assert_eq!(w.strategic.special_projects.sp_facilities[0].scientist, Some(s as u32));
}

#[test]
fn starting_costs_breakthrough_points_and_iterations_complete_the_project() {
    let mut w = world();
    let s = scientist(&mut w, 2);
    assert_eq!(
        aoww_core::sim::special_projects::special_project_start_check(&w, GER, 0, 0).map_err(|error| error.to_string()),
        Err("no scientist".to_string())
    );
    assert!(assign_scientist(&mut w, GER, 0, Some(s)).is_ok());
    assert_eq!(
        aoww_core::sim::special_projects::special_project_start_check(&w, GER, 0, 0).map_err(|error| error.to_string()),
        Err("not enough breakthrough points".to_string())
    );
    assert_eq!(
        aoww_core::sim::special_projects::special_project_start_check(&w, GER, 0, 1).map_err(|error| error.to_string()),
        Err("parent projects missing".to_string())
    );
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("add_breakthrough_progress = { specialization = specialization_land value = 1 }"),
        GER,
    );
    assert_eq!(
        aoww_core::script::conditions::trigger(
            &w,
            &script("has_breakthrough_points = { specialization = specialization_land value = 1 }"),
            GER
        ),
        Some(true)
    );
    assert!(start_special_project(&mut w, GER, 0, 0).is_ok());
    assert_eq!(w.strategic.special_projects.sp_breakthrough[GER as usize][0], 0, "the cost is paid");
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("is_special_project_being_researched = sp:sp_test"), GER), Some(true));
    let pp = w.politics.political_power[GER as usize];
    // Level 2: +5 %; full supply; 10-day iterations of 50 %.
    for _ in 0..9 {
        aoww_core::testkit::scenarios::tick_special_projects(&mut w);
    }
    assert_eq!(aoww_core::sim::special_projects::project_state(&w, GER, 0).unwrap().progress, 0);
    aoww_core::testkit::scenarios::tick_special_projects(&mut w);
    let state = aoww_core::sim::special_projects::project_state(&w, GER, 0).unwrap();
    assert_eq!((state.progress, state.iterations), (50 * PERCENT, 1));
    // The only reward (weight 5 against an empty weight of 0) fires once: +5 political power, a flag.
    assert_eq!(w.politics.political_power[GER as usize] - pp, 500);
    assert_eq!(state.fired, vec![0]);
    assert!(state.flags.iter().any(|f| f.name == "got_pp"));
    for _ in 0..10 {
        aoww_core::testkit::scenarios::tick_special_projects(&mut w);
    }
    assert!(aoww_core::sim::special_projects::special_project_completed(&w, GER, 0));
    assert_eq!(w.politics.political_power[GER as usize] - pp, 500, "fire_only_once");
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_country_flag = sp_done"), GER), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("is_special_project_completed = sp:sp_test"), GER), Some(true));
    assert!(w.st.tech.subunit_unlocked(&w.research.researched[GER as usize], "test_unit"), "the hidden technology unlocks the battalion");
    assert!(!w.st.tech.subunit_unlocked(&w.research.researched[POL as usize], "test_unit"));
    assert_eq!(w.strategic.special_projects.sp_facilities[0].project, None);
    assert_eq!(w.strategic.special_projects.sp_scientists[s as usize].xp[0], 192_000, "completion experience");
    // Basic research: 0.28 experience and 0.05 % breakthrough per level a day.
    aoww_core::testkit::scenarios::tick_special_projects(&mut w);
    assert_eq!(w.strategic.special_projects.sp_scientists[s as usize].xp[0], 192_280);
    assert_eq!(w.strategic.special_projects.sp_breakthrough[GER as usize][0], 10);
    assert!(basic_research_bonus(&w, GER, 0) >= 0.0);
}

#[test]
fn scientists_level_up_and_traits_speed_projects() {
    let mut w = world();
    let s = scientist(&mut w, 0) as usize;
    assert_eq!(scientist_speed(&w, s, 0), -1.0, "level 0 cannot research");
    add_scientist_xp(&mut w, s, 0, 250.0);
    assert_eq!((w.strategic.special_projects.sp_scientists[s].levels[0], w.strategic.special_projects.sp_scientists[s].xp[0]), (2, 50_000));
    w.strategic.special_projects.sp_scientists[s].traits.push(0);
    assert!((scientist_speed(&w, s, 0) - 1.05).abs() < 1e-9);
    add_scientist_level(&mut w, s, 0, 9);
    assert_eq!(w.strategic.special_projects.sp_scientists[s].levels[0], 5);
    let ch = w.strategic.special_projects.sp_scientists[s].character;
    let id = w.people.character_data.characters[ch as usize].id.clone();
    assert_eq!(
        aoww_core::script::conditions::trigger(
            &w,
            &script("any_scientist = { has_scientist_level = { level > 4 specialization = specialization_land } }"),
            GER
        ),
        Some(true)
    );
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!(
            "{id} = {{ add_scientist_xp = {{ experience = constant:sp_scientist_xp_gain.low specialization = specialization_air }} injure_scientist_for_days = 3 }}"
        )),
        GER,
    );
    assert_eq!(w.strategic.special_projects.sp_scientists[s].xp[1], 70_000);
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("any_scientist = { is_scientist_injured = yes }"), GER), Some(true));
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("generate_scientist_character = { skills = { specialization_air = 3 } traits = { scientist_trait_fast } }"),
        GER,
    );
    let new = w.strategic.special_projects.sp_scientists.len() - 1;
    assert_eq!(
        (w.strategic.special_projects.sp_scientists[new].levels.clone(), w.strategic.special_projects.sp_scientists[new].traits.clone()),
        (vec![1, 3], vec![0])
    );
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_scientist_specialization = specialization_air"), GER), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_facility_specialization = specialization_land"), GER), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_facility_specialization = specialization_air"), GER), Some(false));
}

#[test]
fn scripts_complete_projects_and_a_captured_facility_shares_its_progress() {
    let mut w = world();
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("complete_special_project = sp:sp_child"), GER);
    assert!(aoww_core::sim::special_projects::special_project_completed(&w, GER, 1));
    let s = scientist(&mut w, 2);
    assign_scientist(&mut w, GER, 0, Some(s)).unwrap();
    add_breakthrough(&mut w, GER, Some(0), 1.0);
    assert!(start_special_project(&mut w, GER, 0, 0).is_ok());
    project_state_mut(&mut w, GER, 0).progress = 50 * PERCENT;
    let province = w.strategic.special_projects.sp_facilities[0].province;
    w.controller[province as usize] = aoww_types::CountryId(POL);
    aoww_core::testkit::scenarios::tick_special_projects(&mut w);
    assert_eq!(aoww_core::sim::special_projects::project_state(&w, GER, 0).unwrap().progress, 40 * PERCENT, "20 % of the progress is lost");
    assert_eq!(
        aoww_core::sim::special_projects::project_state(&w, POL, 0).unwrap().progress,
        10 * PERCENT,
        "the captor gains 20 % of the lead"
    );
    assert_eq!(w.strategic.special_projects.sp_breakthrough[POL as usize][0], POINT / 10);
    let f = &w.strategic.special_projects.sp_facilities[0];
    assert_eq!((f.country, f.scientist, f.project), (POL, None, None));
}

#[test]
fn the_facility_ai_staffs_and_starts_and_recruits() {
    let mut w = world();
    w.politics.political_power[GER as usize] = 20_000;
    add_breakthrough(&mut w, GER, Some(0), 2.0);
    w.day = 3;
    tick_special_project_ai(&mut w);
    let f = &w.strategic.special_projects.sp_facilities[0];
    assert!(f.scientist.is_some(), "recruited");
    assert_eq!(f.project, Some(0));
    assert_eq!(w.politics.political_power[GER as usize], 20_000 - 2_500, "the first recruit costs 25");
}

#[test]
fn special_projects_round_trip_in_v144_and_older_formats_refuse_them() {
    let mut w = world();
    let s = scientist(&mut w, 2);
    assign_scientist(&mut w, GER, 0, Some(s)).unwrap();
    add_breakthrough(&mut w, GER, Some(0), 1.5);
    assert!(start_special_project(&mut w, GER, 0, 0).is_ok());
    project_state_mut(&mut w, GER, 0).progress = 25 * PERCENT;
    let mut b = aoww_core::save::Bin::writer();
    b.header(&mut aoww_core::save::Header::default());
    aoww_core::testkit::steps::state_all(&mut w, &mut b);
    let mut back = world();
    back.strategic.special_projects.sp_facilities.clear();
    let mut r = aoww_core::save::Bin::reader(b.written().unwrap());
    r.header(&mut aoww_core::save::Header::default());
    aoww_core::testkit::steps::state_all(&mut back, &mut r);
    assert!(!r.is_err());
    assert_eq!(
        (
            &back.strategic.special_projects.sp_breakthrough,
            &back.strategic.special_projects.sp_facilities,
            &back.strategic.special_projects.sp_projects
        ),
        (
            &w.strategic.special_projects.sp_breakthrough,
            &w.strategic.special_projects.sp_facilities,
            &w.strategic.special_projects.sp_projects
        )
    );
    assert_eq!(
        back.strategic.special_projects.sp_scientists, w.strategic.special_projects.sp_scientists,
        "the generated scientist's character comes back"
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&back), aoww_core::sim::world_day::checksum(&w));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires AOWW_DATA_DIR game data")]
#[cfg_attr(all(feature = "real-data-tests", not(feature = "slow-tests")), ignore = "long real-data simulation: final acceptance only")]
fn vanilla_scientists_and_facilities_start_and_the_ai_researches() {
    let Some((mut w, _)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    let ger = w.st.tag_lookup["GER"];
    assert!(!w.strategic.special_projects.sp_facilities.is_empty());
    let scientists: Vec<usize> = (0..w.strategic.special_projects.sp_scientists.len())
        .filter(|&s| aoww_core::sim::special_projects::scientist_country(&w, s) == ger)
        .collect();
    assert!(!scientists.is_empty(), "Germany starts with its recruited scientists");
    let nuclear = w.st.special_projects.specialization("specialization_nuclear").unwrap();
    assert!(scientists.iter().any(|&s| aoww_core::sim::special_projects::scientist_level(&w, s, nuclear) >= 1));
    let before: Vec<i64> = w.strategic.special_projects.sp_breakthrough[ger as usize].clone();
    for _ in 0..30 {
        aoww_core::sim::world_day::step_day(&mut w);
    }
    assert!(
        w.strategic.special_projects.sp_breakthrough[ger as usize].iter().zip(&before).any(|(a, b)| a > b),
        "research advances breakthroughs"
    );
}

#[test]
fn reward_roll_keeps_the_empty_interval_and_the_two_reward_intervals() {
    let mut w = world();
    let sp = Arc::make_mut(&mut Arc::make_mut(&mut w.st).special_projects);
    sp.projects[0].empty_reward_weight = Some(script("base = 1"));
    sp.rewards[0].fire_only_once = false;
    sp.rewards[0].weight = Some(script("base = 1"));
    let mut second = sp.rewards[0].clone();
    second.id = "second".into();
    second.options[0].output.country_effects = Some(script("add_political_power = 10"));
    sp.rewards.push(second);
    sp.projects[0].rewards.push(1);
    let mut counts = [0; 3];
    for day in 0..9_000 {
        w.day = day;
        w.politics.political_power[GER as usize] = 0;
        let pp = w.politics.political_power[GER as usize];
        roll_prototype_reward(&mut w, 0, GER, 0, 0);
        let slot = match w.politics.political_power[GER as usize] - pp {
            0 => 0,
            500 => 1,
            1_000 => 2,
            x => panic!("unexpected reward: {x}"),
        };
        counts[slot] += 1;
    }
    assert!(counts.iter().all(|&n| (2_700..3_300).contains(&n)), "each equal interval must retain about a third: {counts:?}");
}

#[test]
fn reward_weights_bind_from_and_scientist_traits_and_project_scopes_are_visible() {
    let mut w = world();
    let s = scientist(&mut w, 2);
    w.strategic.special_projects.sp_scientists[s as usize].traits.push(0);
    assign_scientist(&mut w, GER, 0, Some(s)).unwrap();
    w.script_vars.flags[GER as usize].insert("blocks_reward".into());
    let weighted = script("base = 1 modifier = { FROM = { has_country_flag = blocks_reward } factor = 0 }");
    let ctx = aoww_core::sim::special_projects::sp_context(&w, GER, 0, Some(0));
    assert_eq!(sp_weight(&w, &weighted, ctx), 0.0);
    assert_eq!(
        aoww_core::script::special_projects::sp_trigger(&w, &script("var:scientist = { has_trait = scientist_trait_fast }"), ctx),
        Some(true)
    );
    assert_eq!(w.strategic.special_projects.sp_ctx, None, "read-only evaluations restore their scope");
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("every_other_country = { sp:sp_test = { add_project_progress_ratio = 0.1 set_project_flag = foreign_progress } }"),
        GER,
    );
    assert_eq!(aoww_core::sim::special_projects::project_state(&w, POL, 0).unwrap().progress, 10 * PERCENT);
    assert_eq!(
        aoww_core::script::conditions::trigger(&w, &script("POL = { sp:sp_test = { has_project_flag = foreign_progress } }"), GER),
        Some(true)
    );
    assert!(aoww_core::sim::special_projects::project_state(&w, GER, 0).is_none(), "each country's project scope is independent");
}

#[test]
fn scripted_completion_skips_facility_and_scientist_effects_and_cannot_repeat_rewards() {
    let mut w = world();
    let s = scientist(&mut w, 2);
    assign_scientist(&mut w, GER, 0, Some(s)).unwrap();
    add_breakthrough(&mut w, GER, Some(0), 1.0);
    assert!(start_special_project(&mut w, GER, 0, 0).is_ok());
    let sp = Arc::make_mut(&mut Arc::make_mut(&mut w.st).special_projects);
    sp.projects[0].output.facility_state_effects = Some(script("set_state_flag = facility_reward"));
    sp.projects[0].output.scientist_effects = Some(script("add_scientist_xp = { specialization = specialization_land experience = 50 }"));
    let pp = w.politics.political_power[GER as usize];
    let finish = script("complete_special_project = { project = sp:sp_test iteration_output = { reward_pp reward_pp } }");
    aoww_core::script::effect_dispatch::run_effects(&mut w, &finish, GER);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &finish, GER);
    assert!(aoww_core::sim::special_projects::special_project_completed(&w, GER, 0));
    assert_eq!(w.strategic.special_projects.sp_scientists[s as usize].xp[0], 0);
    assert!(!w.script_vars.state_flags.iter().any(|flags| flags.contains("facility_reward")));
    assert_eq!(w.politics.political_power[GER as usize] - pp, 500);
    assert_eq!(aoww_core::sim::special_projects::project_state(&w, GER, 0).unwrap().fired, vec![0]);
    assert_eq!((w.strategic.special_projects.sp_facilities[0].project, w.strategic.special_projects.sp_facilities[0].days), (None, 0));
}

#[test]
fn explicitly_completed_rewards_obey_allowed_and_once_only() {
    let mut w = world();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).special_projects).rewards[0].allowed =
        Some(script("FROM = { has_country_flag = reward_allowed }"));
    let reward =
        script("sp:sp_test = { complete_prototype_reward_option = { prototype_reward = reward_pp prototype_reward_option = take } }");
    let pp = w.politics.political_power[GER as usize];
    aoww_core::script::effect_dispatch::run_effects(&mut w, &reward, GER);
    assert_eq!(w.politics.political_power[GER as usize], pp);
    w.script_vars.flags[GER as usize].insert("reward_allowed".into());
    aoww_core::script::effect_dispatch::run_effects(&mut w, &reward, GER);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &reward, GER);
    assert_eq!(w.politics.political_power[GER as usize] - pp, 500);
    assert_eq!(aoww_core::sim::special_projects::project_state(&w, GER, 0).unwrap().fired, vec![0]);
}

#[test]
fn an_unqualified_idle_scientist_does_not_prevent_recruitment_or_start_a_project() {
    let mut w = world();
    let s = scientist(&mut w, 0);
    assign_scientist(&mut w, GER, 0, Some(s)).unwrap();
    add_breakthrough(&mut w, GER, Some(0), 1.0);
    assert_eq!(
        aoww_core::sim::special_projects::special_project_start_check(&w, GER, 0, 0).map_err(|error| error.to_string()),
        Err("scientist lacks specialization".to_string())
    );
    assign_scientist(&mut w, GER, 0, None).unwrap();
    w.politics.political_power[GER as usize] = 20_000;
    w.day = 3;
    tick_special_project_ai(&mut w);
    let assigned = w.strategic.special_projects.sp_facilities[0].scientist.unwrap();
    assert_ne!(assigned, s);
    assert!(aoww_core::sim::special_projects::scientist_level(&w, assigned as usize, 0) > 0);
    assert_eq!(w.strategic.special_projects.sp_facilities[0].project, Some(0));
}

#[test]
fn simultaneous_projects_share_resources_left_after_production() {
    let mut w = world();
    let sp = Arc::make_mut(&mut Arc::make_mut(&mut w.st).special_projects);
    for p in &mut sp.projects {
        p.resources = vec![(0, 4.0)];
        p.parents.clear();
        p.prototype_time = 10;
    }
    let province =
        w.st.states
            .iter()
            .flat_map(|s| &s.provinces)
            .copied()
            .find(|&p| w.controller[p as usize] == GER && p != w.strategic.special_projects.sp_facilities[0].province)
            .unwrap();
    w.supply[province as usize] = 300;
    w.strategic.special_projects.sp_facilities.push(Facility { province, specialization: 0, country: GER, ..Default::default() });
    for f in 0..2 {
        let s = scientist(&mut w, 2);
        assign_scientist(&mut w, GER, f, Some(s)).unwrap();
    }
    add_breakthrough(&mut w, GER, Some(0), 1.0);
    assert!(start_special_project(&mut w, GER, 0, 0).is_ok() && start_special_project(&mut w, GER, 1, 1).is_ok());
    w.commerce.trade.res_production[GER as usize][0] = 6;
    w.commerce.trade.res_need[GER as usize][0] = 2;
    aoww_core::testkit::scenarios::tick_special_projects(&mut w);
    assert_eq!(w.strategic.special_projects.sp_facilities[0].days, 525, "four spare units divided over eight required, at +5% speed");
    assert_eq!(w.strategic.special_projects.sp_facilities[1].days, 525);
}

#[test]
fn damaged_unstaffed_injured_and_captured_projects_do_not_take_usable_resources() {
    for inactive in 0..4 {
        let mut w = world();
        let sp = Arc::make_mut(&mut Arc::make_mut(&mut w.st).special_projects);
        for p in &mut sp.projects {
            p.resources = vec![(res::STEEL, 4.0)];
            p.parents.clear();
        }
        let province =
            w.st.states
                .iter()
                .flat_map(|s| &s.provinces)
                .copied()
                .find(|&p| w.controller[p as usize] == GER && p != w.strategic.special_projects.sp_facilities[0].province)
                .unwrap();
        w.supply[province as usize] = 300;
        w.strategic.special_projects.sp_facilities.push(Facility { province, specialization: 0, country: GER, ..Default::default() });
        for f in 0..2 {
            let s = scientist(&mut w, 2);
            assert!(assign_scientist(&mut w, GER, f, Some(s)).is_ok());
        }
        add_breakthrough(&mut w, GER, Some(0), 1.0);
        assert!(start_special_project(&mut w, GER, 0, 0).is_ok() && start_special_project(&mut w, GER, 1, 1).is_ok());
        match inactive {
            0 => w.strategic.special_projects.sp_facilities[1].damage = 1,
            1 => w.strategic.special_projects.sp_facilities[1].scientist = None,
            2 => {
                let s = w.strategic.special_projects.sp_facilities[1].scientist.unwrap() as usize;
                w.strategic.special_projects.sp_scientists[s].injured_until = w.day + 5;
            }
            _ => w.controller[province as usize] = aoww_types::CountryId(POL),
        }
        w.commerce.trade.res_production[GER as usize][res::STEEL] = 4;
        assert_eq!(special_project_resource_demand(&w, CountryId(GER))[res::STEEL], 4.0);
        aoww_core::testkit::scenarios::tick_special_projects(&mut w);
        assert_eq!(
            w.strategic.special_projects.sp_facilities[0].days, 1_050,
            "inactive case {inactive} cannot halve a working project's resources"
        );
        assert_eq!(w.strategic.special_projects.sp_facilities[1].days, 0);
    }
}

#[test]
fn project_resources_share_net_imports_and_obey_the_scarcest_resource_and_native_floor() {
    let mut w = world();
    let sp = Arc::make_mut(&mut Arc::make_mut(&mut w.st).special_projects);
    for p in &mut sp.projects {
        p.resources = vec![(res::STEEL, 4.0), (res::CHROMIUM, 2.0)];
        p.parents.clear();
    }
    let province =
        w.st.states
            .iter()
            .flat_map(|s| &s.provinces)
            .copied()
            .find(|&p| w.controller[p as usize] == GER && p != w.strategic.special_projects.sp_facilities[0].province)
            .unwrap();
    w.supply[province as usize] = 300;
    w.strategic.special_projects.sp_facilities.push(Facility { province, specialization: 0, country: GER, ..Default::default() });
    for f in 0..2 {
        let s = scientist(&mut w, 2);
        assert!(assign_scientist(&mut w, GER, f, Some(s)).is_ok());
    }
    add_breakthrough(&mut w, GER, Some(0), 1.0);
    assert!(start_special_project(&mut w, GER, 0, 0).is_ok() && start_special_project(&mut w, GER, 1, 1).is_ok());
    w.commerce.trade.res_production[GER as usize][res::STEEL] = 6;
    w.commerce.trade.res_imported[GER as usize][res::STEEL] = 2;
    w.commerce.trade.res_exported[GER as usize][res::STEEL] = 2;
    w.commerce.trade.res_need[GER as usize][res::STEEL] = 2;
    w.commerce.trade.res_production[GER as usize][res::CHROMIUM] = 2;
    w.commerce.trade.res_imported[GER as usize][res::CHROMIUM] = 1;
    aoww_core::testkit::scenarios::tick_special_projects(&mut w);
    assert_eq!(
        w.strategic.special_projects.sp_facilities[0].days, 525,
        "steel has 4/8 after production; chromium's 3/4 cannot remove that bottleneck"
    );
    assert_eq!(w.strategic.special_projects.sp_facilities[1].days, 525);
    w.commerce.trade.res_production[GER as usize] = [0; res::N];
    w.commerce.trade.res_imported[GER as usize] = [0; res::N];
    aoww_core::testkit::scenarios::tick_special_projects(&mut w);
    assert_eq!(w.strategic.special_projects.sp_facilities[0].days, 735, "no resources still uses native 0.2 speed floor");
    assert_eq!(w.strategic.special_projects.sp_facilities[1].days, 735);
}

#[test]
fn checksum_covers_scientist_traits_and_project_flag_dates() {
    let mut w = world();
    let s = scientist(&mut w, 2);
    let checksum = aoww_core::sim::world_day::checksum(&w);
    w.strategic.special_projects.sp_scientists[s as usize].traits.push(0);
    assert_ne!(aoww_core::sim::world_day::checksum(&w), checksum);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("sp:sp_test = { set_project_flag = watched }"), GER);
    let checksum = aoww_core::sim::world_day::checksum(&w);
    project_state_mut(&mut w, GER, 0).flags[0].day += 1;
    assert_ne!(aoww_core::sim::world_day::checksum(&w), checksum);
}

#[test]
fn retiring_a_country_clears_its_special_project_progress_and_scientist_assignments() {
    let mut w = world();
    let s = scientist(&mut w, 2);
    assign_scientist(&mut w, GER, 0, Some(s)).unwrap();
    add_breakthrough(&mut w, GER, Some(0), 3.0);
    start_special_project(&mut w, GER, 0, 0).unwrap();
    clear_dynamic_country_state(&mut w, GER);
    assert_eq!(w.strategic.special_projects.sp_breakthrough[GER as usize], vec![0, 0]);
    assert!(w.strategic.special_projects.sp_projects.is_empty());
    assert!(w.strategic.special_projects.sp_scientists[s as usize].removed);
    assert_eq!(
        (w.strategic.special_projects.sp_facilities[0].scientist, w.strategic.special_projects.sp_facilities[0].project),
        (None, None)
    );
}

#[test]
fn v144_preserves_interleaved_generated_character_references() {
    let mut w = world();
    let s = scientist(&mut w, 2);
    let scientist_ch = w.strategic.special_projects.sp_scientists[s as usize].character;
    let leader = grant_exile_army_leader(&mut w, POL, GER);
    let second = scientist(&mut w, 3);
    w.army_command.armies.push(Army { id: 1, owner: GER, general: Some(leader), ..Default::default() });
    w.army_command.next_army_id = 2;
    w.people.character_flags[scientist_ch as usize].insert("scientist_flag".into());
    w.people.character_flags[leader as usize].insert("leader_flag".into());
    let id = w.strategic.special_projects.sp_scientists[s as usize].id.clone();
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("{id} = {{ save_global_event_target_as = saved_scientist }}")),
        GER,
    );
    let path = aoww_core::testkit::TempSave::new("sp-interleaved");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = world();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(loaded.army_command.armies[0].general, Some(leader));
    assert!(loaded.people.character_data.characters[leader as usize].leader.is_some());
    assert_eq!(
        loaded.strategic.special_projects.sp_scientists[second as usize].character,
        w.strategic.special_projects.sp_scientists[second as usize].character
    );
    assert_eq!(loaded.strategic.special_projects.sp_scientists[s as usize].character, scientist_ch);
    assert_eq!(loaded.people.character_flags, w.people.character_flags);
    assert_eq!(loaded.script_vars.event_targets, w.script_vars.event_targets);
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
}

fn support_world() -> (World, u32, u32) {
    let mut w = world();
    w.diplomacy.factions.leader = vec![Some(GER), Some(GER)];
    let primary = scientist(&mut w, 2);
    assert!(assign_scientist(&mut w, GER, 0, Some(primary)).is_ok());
    add_breakthrough(&mut w, GER, Some(0), 1.0);
    assert!(start_special_project(&mut w, GER, 0, 0).is_ok());
    let role = aoww_core::characters::ScientistRole { skills: vec![("specialization_land".into(), 2)], traits: Vec::new() };
    let supporter = generate_scientist(&mut w, POL, &role) as u32;
    let province = w.strategic.special_projects.sp_facilities[0].province;
    (w, supporter, province)
}

#[test]
fn retiring_a_supporter_or_project_lead_clears_aid_immediately_and_preserves_progress() {
    for retire_lead in [false, true] {
        let (mut w, supporter, province) = support_world();
        support_scientist(&mut w, CountryId(POL), supporter, Some(province)).unwrap();
        assert_eq!(w.strategic.special_projects.sp_support.len(), 1);
        let lead = w.strategic.special_projects.sp_facilities[0].scientist.unwrap();
        project_state_mut(&mut w, GER, 0).progress = 25 * PERCENT;
        let project = aoww_core::sim::special_projects::project_state(&w, GER, 0).unwrap().clone();
        let (owner, retiring) = if retire_lead { (GER, lead) } else { (POL, supporter) };
        let id = w.strategic.special_projects.sp_scientists[retiring as usize].id.clone();
        aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("retire_character = {id}")), owner);
        assert!(w.strategic.special_projects.sp_scientists[retiring as usize].removed);
        assert!(!w.people.characters[owner as usize].contains(&id));
        assert!(
            w.strategic.special_projects.sp_support.is_empty(),
            "retiring either the donor or lead releases its aid binding immediately"
        );
        assert_eq!(
            aoww_core::sim::special_projects::project_state(&w, GER, 0),
            Some(&project),
            "retirement retains country progress and payment"
        );
        if retire_lead {
            assert_eq!(w.strategic.special_projects.sp_facilities[0].scientist, None);
            assert_eq!(w.strategic.special_projects.sp_facilities[0].project, None);
            assert!(!w.strategic.special_projects.sp_scientists[supporter as usize].removed);
            assert_eq!(aoww_core::sim::special_projects::scientist_country(&w, supporter as usize), POL);
        } else {
            assert_eq!(w.strategic.special_projects.sp_facilities[0].scientist, Some(lead));
            assert_eq!(w.strategic.special_projects.sp_facilities[0].project, Some(0));
            assert!(!w.strategic.special_projects.sp_scientists[lead as usize].removed);
        }
        let restored = scientist_retirement_roundtrip(&mut w);
        assert!(restored.strategic.special_projects.sp_support.is_empty());
        assert!(restored.strategic.special_projects.sp_scientists[retiring as usize].removed);
    }
}

#[test]
fn supportive_scientist_keeps_ownership_cannot_staff_two_places_and_can_be_recalled() {
    let (mut w, s, province) = support_world();
    let command = Command::Operations(aoww_core::sim::OperationsCommand::SupportScientist {
        owner: CountryId(POL),
        scientist: s,
        facility: Some(province),
    });
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[command]);
    assert_eq!(w.strategic.special_projects.sp_support.len(), 1);
    assert_eq!(aoww_core::sim::special_projects::scientist_country(&w, s as usize), POL);
    w.strategic.special_projects.sp_facilities.push(Facility {
        province: w.capital[POL as usize].raw(),
        specialization: 0,
        country: POL,
        ..Default::default()
    });
    assert!(assign_scientist(&mut w, POL, 1, Some(s)).is_err());
    let hash = aoww_core::sim::world_day::checksum(&w);
    assert!(support_scientist(&mut w, CountryId(GER), s, None).is_err());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), hash);
    let ch = &w.strategic.special_projects.sp_scientists[s as usize].id;
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script(&format!("{ch} = {{ is_active_scientist = yes }}")), POL), Some(true));
    let command =
        Command::Operations(aoww_core::sim::OperationsCommand::SupportScientist { owner: CountryId(POL), scientist: s, facility: None });
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[command]);
    assert!(w.strategic.special_projects.sp_support.is_empty());
    assert!(assign_scientist(&mut w, POL, 1, Some(s)).is_ok());
}

#[test]
fn supportive_slots_follow_faction_membership_and_reject_a_fourth_scientist_atomically() {
    let (mut w, s, province) = support_world();
    let trigger = script("can_assign_supportive_scientist_to_faction = specialization_land");
    assert_eq!(aoww_core::script::conditions::trigger(&w, &trigger, POL), Some(true));
    let role = aoww_core::characters::ScientistRole { skills: vec![("specialization_land".into(), 2)], traits: Vec::new() };
    let mut scientists = vec![s];
    for _ in 0..3 {
        scientists.push(generate_scientist(&mut w, POL, &role) as u32);
    }
    for &s in &scientists[..3] {
        support_scientist(&mut w, CountryId(POL), s, Some(province)).unwrap();
    }
    assert_eq!(aoww_core::script::conditions::trigger(&w, &trigger, POL), Some(false));
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(support_scientist(&mut w, CountryId(POL), scientists[3], Some(province)).is_err());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    w.diplomacy.factions.leader[POL as usize] = None;
    assert_eq!(aoww_core::sim::supportive_scientists::supportive_project_speed(&w, province, 0), 0.0);
    assert_eq!(aoww_core::script::conditions::trigger(&w, &trigger, POL), Some(false));
    aoww_core::testkit::scenarios::tick_special_projects(&mut w);
    assert!(w.strategic.special_projects.sp_support.is_empty());
}

#[test]
fn supportive_research_adds_work_and_copies_each_donor_countrys_iteration_once() {
    let (mut w, s, province) = support_world();
    let mut baseline = w.clone();
    aoww_core::testkit::scenarios::tick_special_projects(&mut baseline);
    let solo_days = baseline.strategic.special_projects.sp_facilities[0].days;
    let role = aoww_core::characters::ScientistRole { skills: vec![("specialization_land".into(), 2)], traits: Vec::new() };
    let second = generate_scientist(&mut w, POL, &role) as u32;
    support_scientist(&mut w, CountryId(POL), s, Some(province)).unwrap();
    support_scientist(&mut w, CountryId(POL), second, Some(province)).unwrap();
    aoww_core::testkit::scenarios::tick_special_projects(&mut w);
    assert!(w.strategic.special_projects.sp_facilities[0].days > solo_days);
    w.strategic.special_projects.sp_facilities[0].days = 10_000;
    aoww_core::testkit::scenarios::tick_special_projects(&mut w);
    assert_eq!(aoww_core::sim::special_projects::project_state(&w, GER, 0).unwrap().progress, 50 * PERCENT);
    assert!((aoww_core::sim::special_projects::project_state(&w, POL, 0).unwrap().progress - 5 * PERCENT).abs() <= 1);
    assert!(
        !aoww_core::sim::special_projects::project_state(&w, POL, 0).unwrap().paid,
        "support progress does not charge donor breakthrough points"
    );
    assert!(!aoww_core::sim::special_projects::special_project_completed(&w, POL, 0), "5% assistance does not unlock the project");
}

#[test]
fn supportive_completion_awards_each_scientist_once_with_personal_xp_traits_and_save_roundtrip() {
    let (mut w, s, province) = support_world();
    let sp = Arc::make_mut(&mut Arc::make_mut(&mut w.st).special_projects);
    sp.projects[0].prototype_time = 1;
    sp.projects[0].complexity = (100.0, 100.0);
    sp.traits[0].scientist_xp_gain_factor = 0.5;
    w.strategic.special_projects.sp_scientists[s as usize].traits.push(0);
    let role = aoww_core::characters::ScientistRole { skills: vec![("specialization_land".into(), 1)], traits: Vec::new() };
    let second = generate_scientist(&mut w, POL, &role) as u32;
    w.strategic.special_projects.sp_scientists[second as usize].xp[0] = 90_000;
    support_scientist(&mut w, CountryId(POL), s, Some(province)).unwrap();
    support_scientist(&mut w, CountryId(POL), second, Some(province)).unwrap();
    let primary = w.strategic.special_projects.sp_facilities[0].scientist.unwrap() as usize;
    aoww_core::testkit::scenarios::tick_special_projects(&mut w);
    assert!(aoww_core::sim::special_projects::special_project_completed(&w, GER, 0));
    assert!(w.strategic.special_projects.sp_support.is_empty());
    assert_eq!(w.strategic.special_projects.sp_scientists[primary].xp[0], 192_000);
    assert_eq!(w.strategic.special_projects.sp_scientists[s as usize].xp[0], 72_000, "192 XP × 0.25 support × 1.5 XP trait");
    assert_eq!(
        (
            w.strategic.special_projects.sp_scientists[second as usize].levels[0],
            w.strategic.special_projects.sp_scientists[second as usize].xp[0]
        ),
        (2, 38_000)
    );
    assert!(!complete_special_project(&mut w, GER, 0, Some(0), false));
    assert_eq!(w.strategic.special_projects.sp_scientists[s as usize].xp[0], 72_000, "completion is not paid twice");
    let mut writer = aoww_core::save::Bin::writer();
    writer.header(&mut aoww_core::save::Header::default());
    state_special_projects(&mut w, &mut writer);
    state_supportive_scientists(&mut w, &mut writer);
    let mut restored = w.clone();
    restored.strategic.special_projects.sp_scientists[s as usize].xp[0] = 0;
    let mut reader = aoww_core::save::Bin::reader(writer.written().unwrap());
    reader.header(&mut aoww_core::save::Header::default());
    state_special_projects(&mut restored, &mut reader);
    state_supportive_scientists(&mut restored, &mut reader);
    assert!(!reader.is_err());
    assert_eq!(restored.strategic.special_projects.sp_scientists, w.strategic.special_projects.sp_scientists);
    assert_eq!(aoww_core::sim::world_day::checksum(&restored), aoww_core::sim::world_day::checksum(&w));
}

#[test]
fn scripted_completion_injury_recall_and_faction_exit_do_not_grant_support_experience() {
    for inactive in 0..4 {
        let (mut w, s, province) = support_world();
        let sp = Arc::make_mut(&mut Arc::make_mut(&mut w.st).special_projects);
        sp.projects[0].prototype_time = 1;
        sp.projects[0].complexity = (100.0, 100.0);
        support_scientist(&mut w, CountryId(POL), s, Some(province)).unwrap();
        match inactive {
            0 => w.strategic.special_projects.sp_scientists[s as usize].injured_until = w.day + 5,
            1 => support_scientist(&mut w, CountryId(POL), s, None).unwrap(),
            2 => {
                assert!(complete_special_project(&mut w, GER, 0, Some(0), true));
            }
            _ => w.diplomacy.factions.leader[POL as usize] = None,
        }
        if inactive != 2 {
            aoww_core::testkit::scenarios::tick_special_projects(&mut w);
        }
        assert!(aoww_core::sim::special_projects::special_project_completed(&w, GER, 0));
        assert_eq!(w.strategic.special_projects.sp_scientists[s as usize].xp[0], 0, "inactive case {inactive}");
        assert!(w.strategic.special_projects.sp_support.is_empty());
    }
}

#[test]
fn healthy_supporters_keep_an_injured_leads_project_working_and_using_resources() {
    let (mut w, s, province) = support_world();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).special_projects).projects[0].resources = vec![(res::STEEL, 4.0)];
    let primary = w.strategic.special_projects.sp_facilities[0].scientist.unwrap() as usize;
    w.strategic.special_projects.sp_scientists[primary].injured_until = w.day + 5;
    support_scientist(&mut w, CountryId(POL), s, Some(province)).unwrap();
    w.commerce.trade.res_production[GER as usize][res::STEEL] = 4;
    assert_eq!(special_project_resource_demand(&w, CountryId(GER))[res::STEEL], 4.0);
    aoww_core::testkit::scenarios::tick_special_projects(&mut w);
    assert_eq!(w.strategic.special_projects.sp_facilities[0].days, 263, "only the healthy level-2 supporter's 0.2625 daily work proceeds");
    w.strategic.special_projects.sp_scientists[s as usize].injured_until = w.day + 5;
    assert_eq!(special_project_resource_demand(&w, CountryId(GER))[res::STEEL], 0.0);
    aoww_core::testkit::scenarios::tick_special_projects(&mut w);
    assert_eq!(w.strategic.special_projects.sp_facilities[0].days, 263);
}

#[test]
fn native_project_tag_syntax_applies_specialist_traits_to_lead_and_support_work() {
    let (mut w, s, province) = support_world();
    let sp = Arc::make_mut(&mut Arc::make_mut(&mut w.st).special_projects);
    assert_eq!(sp.projects[0].tags, vec!["sp_tag_tank"]);
    sp.traits[0].special_project_speed_factor = 0.0;
    sp.traits[0].speed_modifiers.insert("sp_tag_tank_speed_factor".into(), 0.25);
    let primary = w.strategic.special_projects.sp_facilities[0].scientist.unwrap() as usize;
    w.strategic.special_projects.sp_scientists[primary].traits.push(0);
    w.strategic.special_projects.sp_scientists[s as usize].traits.push(0);
    support_scientist(&mut w, CountryId(POL), s, Some(province)).unwrap();
    aoww_core::testkit::scenarios::tick_special_projects(&mut w);
    assert_eq!(w.strategic.special_projects.sp_facilities[0].days, 1_625, "1.30 lead + 1.30 × 0.25 supporter work");
}

#[test]
fn a_supporter_at_one_specialization_does_not_aid_another_project_in_the_same_province() {
    let (mut w, s, province) = support_world();
    support_scientist(&mut w, CountryId(POL), s, Some(province)).unwrap();
    let sp = Arc::make_mut(&mut Arc::make_mut(&mut w.st).special_projects);
    sp.projects[1].specialization = 1;
    sp.projects[1].parents.clear();
    sp.projects[1].prototype_time = 1;
    w.strategic.special_projects.sp_facilities.push(Facility { province, specialization: 1, country: GER, ..Default::default() });
    let role = aoww_core::characters::ScientistRole { skills: vec![("specialization_air".into(), 2)], traits: Vec::new() };
    let air = generate_scientist(&mut w, GER, &role) as u32;
    assert!(assign_scientist(&mut w, GER, 1, Some(air)).is_ok());
    assert!(start_special_project(&mut w, GER, 1, 1).is_ok());
    assert_eq!(aoww_core::sim::supportive_scientists::supportive_scientists_for_project(&w, province, 0).len(), 1);
    assert!(aoww_core::sim::supportive_scientists::supportive_scientists_for_project(&w, province, 1).is_empty());
    assert_eq!(aoww_core::sim::supportive_scientists::supportive_project_speed(&w, province, 1), 0.0);
    aoww_core::testkit::scenarios::tick_special_projects(&mut w);
    assert!(aoww_core::sim::special_projects::special_project_completed(&w, GER, 1));
    assert!(!aoww_core::sim::special_projects::special_project_completed(&w, POL, 1));
    assert!(
        aoww_core::sim::special_projects::project_state(&w, POL, 1).is_none(),
        "the unrelated donor does not receive iteration progress"
    );
    assert_eq!(w.strategic.special_projects.sp_scientists[s as usize].xp[0], 0);
    assert_eq!(w.strategic.special_projects.sp_scientists[s as usize].xp[1], 0);
    assert_eq!(
        aoww_core::sim::supportive_scientists::supportive_scientists_for_project(&w, province, 0).len(),
        1,
        "the land project retains its own aide"
    );
}

#[test]
fn supportive_sharing_requires_known_technology_and_obeys_the_global_cap() {
    let (mut w, s, province) = support_world();
    support_scientist(&mut w, CountryId(POL), s, Some(province)).unwrap();
    assert!(!w.st.tech.techs.is_empty());
    assert_eq!(tech_sharing_bonus(&w, POL, 0), 0.0);
    w.research.researched[GER as usize][0] = true;
    assert!((tech_sharing_bonus(&w, POL, 0) - 0.05).abs() < 0.000001);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).max_tech_sharing_bonus = 0.02;
    assert!((tech_sharing_bonus(&w, POL, 0) - 0.02).abs() < 0.000001);
    w.diplomacy.factions.leader[POL as usize] = None;
    assert_eq!(tech_sharing_bonus(&w, POL, 0), 0.0);
}

#[test]
fn stopping_capturing_removing_or_resetting_a_project_releases_support_bindings() {
    for change in 0..4 {
        let (mut w, s, province) = support_world();
        support_scientist(&mut w, CountryId(POL), s, Some(province)).unwrap();
        match change {
            0 => {
                assert!(cancel_special_project(&mut w, GER, 0).is_ok());
            }
            1 => {
                w.controller[province as usize] = aoww_types::CountryId(POL);
                aoww_core::testkit::scenarios::tick_special_projects(&mut w);
            }
            2 => remove_special_project_facility(&mut w, province, aoww_core::country_ai::BuildingKind::LandFacility),
            _ => reset_special_projects_of(&mut w, POL),
        }
        assert!(w.strategic.special_projects.sp_support.is_empty());
    }
    let (mut w, s, province) = support_world();
    support_scientist(&mut w, CountryId(POL), s, Some(province)).unwrap();
    assert!(complete_special_project(&mut w, GER, 0, Some(0), false));
    assert!(w.strategic.special_projects.sp_support.is_empty());
}

#[test]
fn supportive_scientist_role_removal_and_injury_do_not_leave_duplicate_staffing() {
    let (mut w, s, province) = support_world();
    support_scientist(&mut w, CountryId(POL), s, Some(province)).unwrap();
    let healthy = aoww_core::sim::supportive_scientists::supportive_project_speed(&w, province, 0);
    let id = w.strategic.special_projects.sp_scientists[s as usize].id.clone();
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("{id} = {{ injure_scientist_for_days = 30 }}")), POL);
    assert!(aoww_core::sim::supportive_scientists::supportive_project_speed(&w, province, 0) < healthy);
    assert_eq!(w.strategic.special_projects.sp_support.len(), 1);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("{id} = {{ remove_scientist_role = yes }}")), POL);
    assert!(w.strategic.special_projects.sp_support.is_empty());
    assert!(w.strategic.special_projects.sp_scientists[s as usize].removed);
}

fn direct_project_modifier(w: &mut World, province: u32, key: &str, value: f64) {
    let state = aoww_core::sim::world_map_state::state_of_province(w, province).unwrap();
    let id = w.st.states[state].id;
    aoww_core::script::effect_dispatch::run_effects(
        w,
        &script(&format!("{id} = {{ add_state_modifier = {{ modifier = {{ {key} = {value} }} }} }}")),
        GER,
    );
}

#[test]
fn exact_project_state_speed_changes_real_staffed_facility_work_and_rejects_unloaded_ids() {
    let mut w = world();
    let s = scientist(&mut w, 2);
    assert!(assign_scientist(&mut w, GER, 0, Some(s)).is_ok());
    add_breakthrough(&mut w, GER, Some(0), 1.0);
    assert!(start_special_project(&mut w, GER, 0, 0).is_ok());
    let province = w.strategic.special_projects.sp_facilities[0].province;
    // add_state_modifier legitimately rebuilds geographic supply/resources.
    // Compare actual graph-derived premises on both sides, not world()'s
    // manually seeded supply300 against the rebuilt graph after the effect.
    refresh_nuclear_supply(&mut w);
    w.commerce.trade.res_production = aoww_core::sim::trade::resource_production(&w);
    let mut baseline = w.clone();
    aoww_core::testkit::scenarios::tick_special_projects(&mut baseline);
    let base = baseline.strategic.special_projects.sp_facilities[0].days;
    assert!(base > 0);
    direct_project_modifier(&mut w, province, "sp_child_speed_factor", 0.75);
    let mut other = w.clone();
    aoww_core::testkit::scenarios::tick_special_projects(&mut other);
    assert_eq!(other.strategic.special_projects.sp_facilities[0].days, base, "a loaded other project's key cannot affect this project");
    let before = aoww_core::testkit::world_bytes(&w);
    direct_project_modifier(&mut w, province, "sp_unloaded_project_speed_factor", 1.0);
    assert_eq!(aoww_core::testkit::world_bytes(&w), before, "unknown dynamic project id is rejected atomically");
    direct_project_modifier(&mut w, province, "sp_test_speed_factor", 0.5);
    let mut boosted = w.clone();
    aoww_core::testkit::scenarios::tick_special_projects(&mut boosted);
    assert!(boosted.strategic.special_projects.sp_facilities[0].days > base);
    direct_project_modifier(&mut w, province, "sp_test_speed_factor", -0.5);
    let mut removed = w.clone();
    aoww_core::testkit::scenarios::tick_special_projects(&mut removed);
    assert_eq!(removed.strategic.special_projects.sp_facilities[0].days, base);
    direct_project_modifier(&mut w, province, "sp_test_speed_factor", -2.0);
    let mut stopped = w.clone();
    aoww_core::testkit::scenarios::tick_special_projects(&mut stopped);
    assert_eq!(stopped.strategic.special_projects.sp_facilities[0].days, 0);
    assert_eq!(special_project_resource_demand(&stopped, CountryId(GER)), [0.0; res::N]);
    for disabled in 0..3 {
        let mut blocked = baseline.clone();
        let days = blocked.strategic.special_projects.sp_facilities[0].days;
        direct_project_modifier(&mut blocked, province, "sp_test_speed_factor", 1.0);
        match disabled {
            0 => blocked.strategic.special_projects.sp_facilities[0].damage = 1,
            1 => blocked.strategic.special_projects.sp_facilities[0].scientist = None,
            _ => blocked.controller[province as usize] = aoww_types::CountryId(POL),
        }
        aoww_core::testkit::scenarios::tick_special_projects(&mut blocked);
        assert_eq!(
            blocked.strategic.special_projects.sp_facilities[0].days,
            if disabled == 2 { 0 } else { days },
            "damaged/unassigned/captured facility cannot earn boosted work"
        );
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "native project, facility, scientist definitions required")]
fn native_specific_project_state_speed_uses_real_coastal_facility_scientist_and_current_header_continuation() {
    let (_, native) = aoww_core::testkit::real_world(WarMode::None).expect("native catalogs required");
    assert!(native.installed_dlcs.contains("No Compromise, No Surrender"));
    let mut data = aoww_core::testkit::grid_data(12, 4, &["GER", "POL"], 0, 0);
    data.tech = native.tech.clone();
    data.special_projects = native.special_projects.clone();
    data.defines = native.defines.clone();
    data.buildings = native.buildings.clone();
    data.installed_dlcs = native.installed_dlcs.clone();
    // Resource extraction comes from official state history inputs and is
    // stable under the real modifier effect's resource/supply refresh.
    for state in &mut data.states {
        state.resources[res::STEEL] = 100;
    }
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(12, 5, 1)), &data, WarMode::None, 1.0);
    let province = (0..w.controller.len()).find(|&p| w.controller[p] == GER && w.st.is_land(p) && w.st.map.defs[p].coastal).unwrap() as u32;
    assert!(add_special_project_facility(&mut w, province, aoww_core::country_ai::BuildingKind::NavalFacility));
    let facility = w.strategic.special_projects.sp_facilities.iter().position(|f| f.province == province).unwrap();
    let spec = w.st.special_projects.specialization("specialization_naval").unwrap();
    let project = w.st.special_projects.project("sp_naval_support_ships").unwrap();
    let scientist = generate_scientist(
        &mut w,
        GER,
        &aoww_core::characters::ScientistRole { skills: vec![("specialization_naval".into(), 2)], traits: vec![] },
    ) as u32;
    assert!(assign_scientist(&mut w, GER, facility, Some(scientist)).is_ok());
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_technology = { mtg_transport = 1 transport = 1 }"), GER);
    add_breakthrough(&mut w, GER, Some(spec), 1.0);
    assert!(start_special_project(&mut w, GER, facility, project).is_ok());
    refresh_nuclear_supply(&mut w);
    w.commerce.trade.res_production = aoww_core::sim::trade::resource_production(&w);
    let mut baseline = w.clone();
    aoww_core::testkit::scenarios::tick_special_projects(&mut baseline);
    let base = baseline.strategic.special_projects.sp_facilities[facility].days;
    assert!(base > 0);
    direct_project_modifier(&mut w, province, "sp_naval_support_ships_speed_factor", 0.5);
    let mut boosted = w.clone();
    aoww_core::testkit::scenarios::tick_special_projects(&mut boosted);
    assert!(boosted.strategic.special_projects.sp_facilities[facility].days > base);
    let state = aoww_core::sim::world_map_state::state_of_province(&w, province).unwrap();
    let foreign = (0..w.st.states.len()).find(|&s| s != state).unwrap();
    let foreign_id = w.st.states[foreign].id;
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("{foreign_id} = {{ add_state_modifier = {{ modifier = {{ sp_naval_support_ships_speed_factor = 99 }} }} }}")),
        GER,
    );
    let mut foreign_control = w.clone();
    aoww_core::testkit::scenarios::tick_special_projects(&mut foreign_control);
    assert_eq!(
        foreign_control.strategic.special_projects.sp_facilities[facility].days,
        boosted.strategic.special_projects.sp_facilities[facility].days,
        "other geographic state cannot boost the real facility"
    );
    let path = aoww_core::testkit::TempSave::new("native-project-state");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let saved = std::fs::read(&path).unwrap();
    let mut resumed = w.clone();
    aoww_core::sim::save_state::load_from(&mut resumed, &path).unwrap();
    aoww_core::sim::save_state::save_to(&resumed, &path).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), saved);
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let eight = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    one.install(|| aoww_core::sim::world_day::step_day(&mut w));
    eight.install(|| aoww_core::sim::world_day::step_day(&mut resumed));
    assert_eq!(aoww_core::sim::world_day::checksum(&w), aoww_core::sim::world_day::checksum(&resumed));
    assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&resumed));
}

#[test]
fn special_project_commands_report_refusals_and_preserve_state() {
    use aoww_core::sim::OperationsCommand as Op;
    let mut w = world();
    let facility = w.strategic.special_projects.sp_facilities[0].province;
    let command = |op| Command::Operations(op);
    let start = command(Op::StartSpecialProject { owner: CountryId(GER), facility, project: 0 });
    let before = aoww_core::sim::world_day::checksum(&w);
    let error = aoww_core::sim::world_commands::try_apply_command(&mut w, &start).unwrap_err().to_string();
    assert!(error.contains("no scientist"), "{error}");
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);

    let missing = command(Op::AssignScientist { owner: CountryId(GER), facility, scientist: Some(u32::MAX) });
    assert!(aoww_core::sim::world_commands::try_apply_command(&mut w, &missing).unwrap_err().to_string().contains("scientist"));
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    let recruit = command(Op::RecruitScientist { owner: CountryId(GER), specialization: u8::MAX });
    assert!(aoww_core::sim::world_commands::try_apply_command(&mut w, &recruit).unwrap_err().to_string().contains("specialization"));
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    let invalid_owner = command(Op::RecruitScientist { owner: CountryId(u16::MAX), specialization: 0 });
    assert!(aoww_core::sim::world_commands::try_apply_command(&mut w, &invalid_owner).is_err());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);

    let s = scientist(&mut w, 2);
    let assign = command(Op::AssignScientist { owner: CountryId(GER), facility, scientist: Some(s) });
    aoww_core::sim::world_commands::try_apply_command(&mut w, &assign).unwrap();
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(aoww_core::sim::world_commands::try_apply_command(&mut w, &start).unwrap_err().to_string().contains("breakthrough"));
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    add_breakthrough(&mut w, GER, Some(0), 1.0);
    aoww_core::sim::world_commands::try_apply_command(&mut w, &start).unwrap();
    assert_eq!(w.strategic.special_projects.sp_facilities[0].project, Some(0));
    let cancel = command(Op::CancelSpecialProject { owner: CountryId(GER), facility });
    aoww_core::sim::world_commands::try_apply_command(&mut w, &cancel).unwrap();
    assert_eq!(w.strategic.special_projects.sp_facilities[0].project, None);
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(aoww_core::sim::world_commands::try_apply_command(&mut w, &cancel).unwrap_err().to_string().contains("no active project"));
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
}

#[test]
fn recruitment_command_charges_only_successful_recruitment() {
    use aoww_core::sim::OperationsCommand as Op;
    let mut w = world();
    w.politics.political_power[GER as usize] = 100_000;
    let cost = (aoww_core::sim::special_projects::scientist_recruit_cost(&w, GER) * 100.0).round() as i32;
    let before = w.politics.political_power[GER as usize];
    let invalid = Command::Operations(Op::RecruitScientist { owner: CountryId(GER), specialization: u8::MAX });
    assert!(aoww_core::sim::world_commands::try_apply_command(&mut w, &invalid).is_err());
    assert_eq!(w.politics.political_power[GER as usize], before);
    assert!(w.strategic.special_projects.sp_scientists.is_empty());
    let valid = Command::Operations(Op::RecruitScientist { owner: CountryId(GER), specialization: 0 });
    aoww_core::sim::world_commands::try_apply_command(&mut w, &valid).unwrap();
    assert_eq!(w.politics.political_power[GER as usize], before - cost);
    assert_eq!(w.strategic.special_projects.sp_scientists.len(), 1);
    assert_eq!(aoww_core::sim::special_projects::scientist_level(&w, 0, 0), 1);
}
