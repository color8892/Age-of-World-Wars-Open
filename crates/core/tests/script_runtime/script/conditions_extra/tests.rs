use crate::pdx::Script;
use crate::sim::WarMode;
use crate::tech::Technology;
use std::collections::HashMap;
use std::sync::Arc;

use crate::testkit::script;

fn make_test_tech(id: &str, allow: Option<Script>) -> Technology {
    Technology {
        tactics: Vec::new(),
        id: id.to_owned(),
        folder: String::new(),
        source_file: String::new(),
        sub_technology_parents: Vec::new(),
        x: 0,
        y: 0,
        start_year: 1936,
        research_cost: 1.0,
        prerequisites: Vec::new(),
        leads_to: Vec::new(),
        xor: Vec::new(),
        ai_weight: 1.0,
        categories: Vec::new(),
        ai_will_do: None,
        allow,
        research_speed: 0.0,
        factory_output: 0.0,
        civ_speed: 0.0,
        soft_attack: 0.0,
        hard_attack: 0.0,
        defense: 0.0,
        enables: Vec::new(),
        enables_subunits: Vec::new(),
        enables_modules: Vec::new(),
        enables_buildings: Vec::new(),
        refinery_rubber: 0,
        sub_unit_modifiers: Default::default(),
        country_modifiers: Default::default(),
        ideology_acceptance: Default::default(),
        special_project_speed_modifiers: Default::default(),
        special_project_specialization: Vec::new(),
    }
}

#[test]
fn tech_allow_can_research_evaluates_allow_conditions() {
    let (mut w, _) = crate::testkit::world(WarMode::None);

    let mut techs = vec![
        make_test_tech("tech_no_allow", None),
        make_test_tech("tech_empty_allow", Some(script(""))),
        make_test_tech("tech_always_no", Some(script("always = no"))),
        make_test_tech("tech_unknown_cond", Some(script("non_existent_engine_cond = yes"))),
        make_test_tech("tech_tag_ger", Some(script("tag = GER"))),
        make_test_tech("tech_already_done", Some(script("non_existent_engine_cond = yes"))),
        make_test_tech("tech_with_prereq", Some(script("non_existent_engine_cond = yes"))),
        make_test_tech("tech_xor_blocked", Some(script("non_existent_engine_cond = yes"))),
        make_test_tech("tech_xor_peer", None),
    ];

    // tech_with_prereq (6) requires tech_no_allow (0)
    techs[6].prerequisites.push(0);
    // tech_xor_blocked (7) is XOR with tech_xor_peer (8)
    techs[7].xor.push(8);

    let mut id_to_index = HashMap::new();
    for (i, t) in techs.iter().enumerate() {
        id_to_index.insert(t.id.clone(), i as u16);
    }

    let num_techs = techs.len();
    let st = Arc::get_mut(&mut w.st).expect("test world owns its static data");
    st.tech = Arc::new(crate::tech::TechData { techs, id_to_index });

    // Keep researched list matching the custom techs length
    for r in &mut w.research.researched {
        r.clear();
        r.resize(num_techs, false);
    }

    // Country 0 (GER) has researched tech_already_done (5) and tech_xor_peer (8)
    w.research.researched[0][5] = true;
    w.research.researched[0][8] = true;
    // tech_no_allow (0) is NOT researched, so tech_with_prereq (6) is blocked by prerequisite

    // 1. Available, no allow or empty allow -> Some(true)
    assert_eq!(crate::script::conditions::trigger(&w, &script("can_research = tech_no_allow"), 0), Some(true));
    assert_eq!(crate::script::conditions::trigger(&w, &script("can_research = tech_empty_allow"), 0), Some(true));

    // 2. Available, allow = { always = no } -> Some(false)
    assert_eq!(crate::script::conditions::trigger(&w, &script("can_research = tech_always_no"), 0), Some(false));

    // 3. Available, allow contains non-existent condition -> None
    assert_eq!(crate::script::conditions::trigger(&w, &script("can_research = tech_unknown_cond"), 0), None);

    // 4. allow uses tag, evaluated per country c (GER = 0, POL = 1)
    assert_eq!(crate::script::conditions::trigger(&w, &script("can_research = tech_tag_ger"), 0), Some(true));
    assert_eq!(crate::script::conditions::trigger(&w, &script("can_research = tech_tag_ger"), 1), Some(false));

    // 5. Already researched / missing prereq / XOR researched with unknown allow -> Some(false)
    assert_eq!(crate::script::conditions::trigger(&w, &script("can_research = tech_already_done"), 0), Some(false));
    assert_eq!(crate::script::conditions::trigger(&w, &script("can_research = tech_with_prereq"), 0), Some(false));
    assert_eq!(crate::script::conditions::trigger(&w, &script("can_research = tech_xor_blocked"), 0), Some(false));

    // 6. Non-existent tech ID -> None
    assert_eq!(crate::script::conditions::trigger(&w, &script("can_research = non_existent_tech_xyz"), 0), None);
}
