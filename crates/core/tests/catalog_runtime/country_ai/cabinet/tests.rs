use crate::characters::Advisor;
use crate::characters::Character;
use crate::characters::TraitData;
use crate::sim::WarMode;
use crate::sim::World;
use aoww_core::testkit::steps::try_country_ai;
use std::sync::Arc;

fn cabinet_world() -> World {
    let mut data = crate::testkit::grid_data(12, 3, &["AAA", "BBB", "D01"], 1, 1);
    let mut traits = TraitData::default();
    for (index, (id, key, value)) in [
        ("engineer", "production_speed_buildings_factor", 0.1),
        ("commander", "army_defence_factor", 0.1),
        ("locked", "research_speed_factor", 1.0),
        ("recovery", "army_morale_factor", 0.25),
    ]
    .into_iter()
    .enumerate()
    {
        let token = format!("{id}_office");
        let advisor = Advisor {
            token: token.clone(),
            slot: "army_chief".into(),
            traits: vec![id.into()],
            cost: 100,
            available: (id == "locked").then(|| crate::testkit::script("always = no")),
            ..Default::default()
        };
        data.characters.characters.push(Character { id: id.into(), advisors: vec![advisor], ..Default::default() });
        data.characters.by_id.insert(id.into(), index as u32);
        data.characters.by_token.insert(token, (index as u32, 0));
        data.history[0].recruited_characters.push(id.into());
        traits.traits.insert(id.into(), vec![(key.into(), value)]);
    }
    data.leader_traits = Arc::new(traits.traits.clone());
    crate::characters::register_ideas(&data.characters, &traits, &mut data.idea_data);
    let mut w = crate::sim::new_world(Arc::new(crate::testkit::grid_map(12, 3, 0)), &data, WarMode::None, 1.0);
    w.session.human_country = Some(1);
    w.day = aoww_country::ai::WAR_EVAL_DAYS;
    w.pools.manpower.fill(500_000);
    w.politics.political_power[0] = 30_000;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).conscription_upgrade_cost_pp = 15_000;
    w
}

#[test]
fn capped_cabinet_uses_only_eligible_paid_decisions_with_a_real_gain() {
    use crate::sim::CountryId;
    use aoww_core::sim::test_runtime::POLITICAL_POWER_CAP;
    let mut w = cabinet_world();
    w.people.characters[0].clear();
    w.politics.stability[0] = 500;
    w.politics.political_power[0] = POLITICAL_POWER_CAP;
    let data = Arc::make_mut(&mut Arc::make_mut(&mut w.st).decision_data);
    data.categories = vec![crate::decisions::Category::default()];
    data.decisions.clear();
    for (id, weight, effect, cost) in [
        ("forbidden", "factor = 30", "add_stability = 0.2", 5),
        ("unknown", "factor = 20 modifier = { missing_gate = yes factor = 0 }", "add_stability = 0.2", 5),
        ("side_effect", "factor = 12", "add_stability = 0.2 add_war_support = -0.2", 5),
        ("zero", "factor = 10 modifier = { always = yes factor = 0 }", "add_stability = 0.2", 5),
        ("expensive", "factor = 1", "add_stability = 0.1", 51),
        ("selected", "factor = 1", "add_stability = 0.1", 50),
    ] {
        data.decisions.push(crate::decisions::Decision {
            id: id.into(),
            cost,
            fire_only_once: true,
            available: (id == "forbidden").then(|| crate::testkit::script("always = no")),
            ai_will_do: Some(crate::testkit::script(weight)),
            complete_effect: Some(crate::testkit::script(effect)),
            ..Default::default()
        });
    }
    let owner = CountryId(0);
    aoww_core::country_ai::test_runtime::fill_advisor_vacancy(&mut w, owner, 4999);
    assert_eq!(w.politics.political_power[0], POLITICAL_POWER_CAP);
    w.session.human_country = Some(0);
    aoww_core::country_ai::test_runtime::fill_advisor_vacancy(&mut w, owner, 6000);
    assert_eq!(w.politics.political_power[0], POLITICAL_POWER_CAP);
    w.session.human_country = None;
    aoww_core::country_ai::test_runtime::fill_advisor_vacancy(&mut w, owner, 6000);
    assert_eq!(w.politics.political_power[0], POLITICAL_POWER_CAP - 5000);
    assert_eq!(w.politics.stability[0], 600);
    assert_eq!(w.statecraft.decisions.decisions_taken[0], [(5, w.day)]);
    w.politics.stability[0] = 1000;
    assert_eq!(aoww_core::country_ai::test_runtime::surplus_decision(&w, owner, 6000), None);
}

#[test]
fn capped_cabinet_values_recovery_only_for_its_own_fielded_army() {
    use crate::sim::CountryId;
    use crate::sim::Division;
    use aoww_core::sim::test_runtime::POLITICAL_POWER_CAP;
    let mut w = cabinet_world();
    w.people.characters[0].retain(|id| id == "recovery");
    w.divisions = vec![Division { owner: CountryId(1), strength: 1000, ..Default::default() }];
    w.politics.political_power[0] = POLITICAL_POWER_CAP;
    let choose = |w: &mut World| aoww_core::country_ai::test_runtime::fill_advisor_vacancy(w, CountryId(0), 10_000);
    choose(&mut w);
    assert_eq!(w.politics.political_power[0], POLITICAL_POWER_CAP);
    w.divisions[0].owner = CountryId(0);
    w.politics.political_power[0] -= 1;
    choose(&mut w);
    assert_eq!(w.politics.political_power[0], POLITICAL_POWER_CAP - 1);
    w.politics.political_power[0] += 1;
    choose(&mut w);
    assert!(w.politics.ideas[0].iter().any(|id| id == "recovery_office"));
    assert_eq!(w.politics.political_power[0], POLITICAL_POWER_CAP - 10_000);
}

#[test]
fn ai_cabinet_fills_one_vacancy_by_need_without_replacing_the_holder() {
    let mut peace = cabinet_world();
    let mut war = peace.clone();
    war.wars.declare(0, 1);
    for (mut w, expected) in [(peace.clone(), "engineer_office"), (war, "commander_office")] {
        try_country_ai(&mut w).unwrap();
        assert!(w.politics.ideas[0].iter().any(|id| id == expected));
        assert_eq!(w.politics.political_power[0], 20_000);
        w.politics.political_power[0] = 50_000;
        w.day += aoww_country::ai::WAR_EVAL_DAYS;
        try_country_ai(&mut w).unwrap();
        assert!(w.politics.ideas[0].iter().any(|id| id == expected));
        assert_eq!(w.politics.political_power[0], 50_000);
    }
    peace.politics.political_power[0] -= 1;
    try_country_ai(&mut peace).unwrap();
    assert_eq!(peace.politics.political_power[0], 29_999, "keep the full strategic reserve");
}

#[test]
fn dynamic_country_inherits_national_ideas_without_copying_advisor_appointments() {
    let mut w = cabinet_world();
    try_country_ai(&mut w).unwrap();
    w.politics.ideas[0].push("national_spirit".into());
    aoww_core::testkit::steps::make_dynamic_country(&mut w, 2, 0, Some(0));
    assert!(w.politics.ideas[2].iter().any(|id| id == "national_spirit"));
    assert!(!w.politics.ideas[2].iter().any(|id| id == "engineer_office"));
    assert!(aoww_core::testkit::scenarios::held_advisor_role(&w, crate::sim::CountryId(0), "engineer_office").unwrap().is_some());
    assert_eq!(aoww_core::testkit::scenarios::held_advisor_role(&w, crate::sim::CountryId(2), "engineer_office"), Ok(None));
}

#[test]
fn ai_cabinet_preserves_manual_control_and_pays_the_modified_cost() {
    let mut w = cabinet_world();
    w.session.human_country = Some(0);
    try_country_ai(&mut w).unwrap();
    w.session.human_country = None;
    w.focus.manual[0] = true;
    try_country_ai(&mut w).unwrap();
    w.focus.manual[0] = false;
    w.countries.country_mods[0].disabled_ideas = 1.0;
    try_country_ai(&mut w).unwrap();
    w.countries.country_mods[0].disabled_ideas = 0.0;
    w.countries.country_mods[0].army_advisor_cost_factor = 0.5;
    try_country_ai(&mut w).unwrap();
    assert_eq!(w.politics.political_power[0], 30_000);
    w.politics.political_power[0] = 35_000;
    try_country_ai(&mut w).unwrap();
    assert_eq!(w.politics.political_power[0], 20_000);
}
