//! Fresh history completion executes existing project outputs once, with no facility rewards.
use super::WarMode;
use std::sync::Arc;

use crate::testkit::script;

fn data() -> crate::game_data::GameData {
    let mut data = crate::testkit::grid_data(12, 4, &["GER", "POL"], 1, 2);
    data.special_projects = Arc::new(
        crate::special_projects::from_texts(
            &crate::special_projects::Sources {
                specializations: vec!["specialization_naval = { }".into()],
                buildings: vec!["buildings = { naval_facility = { specialization = { specialization_naval } } }".into()],
                projects: vec![
                    r#"
            sp_first = { specialization = specialization_naval
                project_output = {
                    country_effects = { add_political_power = 5 set_country_flag = first }
                    facility_state_effects = { set_state_flag = not_a_facility_completion }
                    scientist_effects = { add_scientist_xp = { specialization = specialization_naval experience = 500 } }
                    enable_equipments = { history_hull }
                }
            }
            sp_second = { specialization = specialization_naval
                project_output = { country_effects = {
                    if = { limit = { has_country_flag = first } set_country_flag = ordered }
                    else = { set_country_flag = wrong_order }
                } }
            }
        "#
                    .into(),
                ],
                ..Default::default()
            },
            &Default::default(),
            &mut data.tech,
        )
        .unwrap(),
    );
    let id = "GER_history_scientist".to_owned();
    data.characters.by_id.insert(id.clone(), 0);
    data.characters.characters.push(crate::characters::Character {
        id: id.clone(),
        scientist: Some(crate::characters::ScientistRole { skills: vec![("specialization_naval".into(), 2)], ..Default::default() }),
        ..Default::default()
    });
    data.history[0].recruited_characters.push(id);
    let province = data.states[0].provinces[0];
    data.states[0].facilities.push((province, "naval_facility".into()));
    data.history[0].historical_special_projects = vec![
        script("complete_special_project = { project = sp:sp_first scientist = GER_history_scientist }"),
        script("complete_special_project = sp:sp_second"),
        script("complete_special_project = sp:sp_first"),
    ];
    data
}

#[test]
fn fresh_history_project_outputs_keep_country_order_and_skip_scientist_facility_rewards() {
    let mut baseline = data();
    let data = data();
    baseline.history[0].historical_special_projects.clear();
    let map = Arc::new(crate::testkit::grid_map(12, 4, 0));
    let base = crate::sim::new_world(map.clone(), &baseline, WarMode::None, 1.0);
    let w = crate::sim::new_world(map, &data, WarMode::None, 1.0);
    let first = w.st.special_projects.project("sp:sp_first").unwrap();
    let second = w.st.special_projects.project("sp:sp_second").unwrap();
    assert!(
        crate::sim::special_projects::special_project_completed(&w, 0, first)
            && crate::sim::special_projects::special_project_completed(&w, 0, second)
    );
    assert!(!crate::sim::special_projects::special_project_completed(&w, 1, first), "country history cannot reward another country");
    assert_eq!(w.politics.political_power[0], base.politics.political_power[0] + 500, "a duplicate completion cannot repeat output");
    assert!(w.script_vars.flags[0].contains("ordered") && !w.script_vars.flags[0].contains("wrong_order"));
    assert_eq!(
        w.strategic.special_projects.sp_scientists, base.strategic.special_projects.sp_scientists,
        "historical scientist token does not award completion XP"
    );
    assert_eq!(
        w.strategic.special_projects.sp_facilities, base.strategic.special_projects.sp_facilities,
        "script completion creates/assigns no facility"
    );
    assert!(!w.script_vars.state_flags.iter().any(|f| f.contains("not_a_facility_completion")));
    assert!(crate::sim::equipment_designs::design_type_unlocked(&w, aoww_types::CountryId(0), "history_hull"));
    assert!(!crate::sim::equipment_designs::design_type_unlocked(&base, aoww_types::CountryId(0), "history_hull"));
}
