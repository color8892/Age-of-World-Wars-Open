//! `condition_country_stats` keywords that no other test names: the experience pools, ideas, the
//! conscription law, manpower, stability, war support, controlled factories and states, and tension.
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::testkit::script;
use aoww_core::testkit::steps::state_building_slots;
use aoww_types::CountryId;
use std::sync::Arc;

fn world() -> World {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    w.countries.country_mods.fill(Default::default());
    w
}

fn holds(w: &World, text: &str, root: u16) -> Option<bool> {
    aoww_core::script::conditions::trigger(w, &script(text), root)
}

#[test]
fn experience_conditions_compare_the_pool_in_whole_points() {
    let mut w = world();
    w.experience.army_experience[0] = 1500;
    w.experience.navy_experience[0] = 250;
    w.air.experience[0] = 0;
    for (text, expected) in [
        ("has_army_experience > 14", true),
        ("has_army_experience > 15", false),
        ("has_army_experience < 16", true),
        ("has_navy_experience > 2", true),
        ("has_navy_experience > 3", false),
        ("has_air_experience > 0", false),
        ("has_air_experience < 1", true),
    ] {
        assert_eq!(holds(&w, text, 0), Some(expected), "{text}");
    }
    assert_eq!(holds(&w, "has_army_experience > 14", 1), Some(false), "another country's pool is separate");
    assert_eq!(holds(&w, "has_army_experience > no_such_variable", 0), None, "an unknown operand stays unknown");
}

#[test]
fn idea_conditions_read_the_countrys_ideas_and_their_traits() {
    let mut w = world();
    w.politics.ideas[0].push("test_idea".into());
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).idea_data)
        .ideas
        .insert("test_idea".into(), aoww_core::ideas_data::IdeaDef { traits: vec!["test_trait".into()], ..Default::default() });
    assert_eq!(holds(&w, "has_idea = test_idea", 0), Some(true));
    assert_eq!(holds(&w, "has_idea = other_idea", 0), Some(false));
    assert_eq!(holds(&w, "has_idea = test_idea", 1), Some(false), "ideas are per country");
    assert_eq!(holds(&w, "has_idea_with_trait = test_trait", 0), Some(true));
    assert_eq!(holds(&w, "has_idea_with_trait = other_trait", 0), Some(false));
    assert_eq!(holds(&w, "has_idea_with_trait = test_trait", 1), Some(false));
    w.politics.ideas[0].retain(|i| i != "test_idea");
    assert_eq!(holds(&w, "has_idea = test_idea", 0), Some(false));
    assert_eq!(holds(&w, "has_idea_with_trait = test_trait", 0), Some(false), "the trait goes with the idea");
}

#[test]
fn manpower_law_stability_war_support_and_tension_compare_the_live_values() {
    let mut w = world();
    // Distinct values in the neighbouring pools, so reading the wrong pool cannot give the same answer.
    w.pools.fuel[0] = 7;
    w.pools.convoys[0] = 7;
    w.pools.manpower[0] = 500;
    assert_eq!(holds(&w, "has_manpower > 499", 0), Some(true));
    assert_eq!(holds(&w, "has_manpower < 500", 0), Some(false));
    assert_eq!(holds(&w, "has_fuel < 8", 0), Some(true));
    assert_eq!(holds(&w, "has_convoys < 8", 0), Some(true));
    w.pools.conscription_law[0] = aoww_core::sim::ConscriptionLaw::ExtensiveConscription;
    assert_eq!(holds(&w, "has_conscription_law = extensive_conscription", 0), Some(true));
    assert_eq!(holds(&w, "has_conscription_law = volunteer_only", 0), Some(false));
    assert_eq!(holds(&w, "has_conscription_law = extensive_conscription", 1), Some(false));
    // Stability and war support are stored x1000 and read as 0..1.
    w.politics.stability[0] = 650;
    w.politics.war_support[0] = 300;
    assert_eq!(holds(&w, "has_stability > 0.64", 0), Some(true));
    assert_eq!(holds(&w, "has_stability > 0.65", 0), Some(false));
    assert_eq!(holds(&w, "has_war_support > 0.29", 0), Some(true));
    assert_eq!(holds(&w, "has_war_support > 0.30", 0), Some(false));
    // A modifier moves the effective value, not the stored base.
    w.countries.country_mods[0].war_support = 0.2;
    assert_eq!(holds(&w, "has_war_support > 0.49", 0), Some(true));
    assert_eq!(holds(&w, "has_war_support > 0.5", 0), Some(false));
    w.countries.tension_generated[0] = 2500;
    assert_eq!(holds(&w, "has_added_tension_amount > 2.4", 0), Some(true));
    assert_eq!(holds(&w, "has_added_tension_amount > 2.5", 0), Some(false));
}

#[test]
fn controlled_factories_and_states_follow_who_controls_each_states_capital() {
    let mut w = world();
    let capital = |w: &World, i: usize| w.st.states[i].capital as usize;
    let by = |w: &World, c: u16| (0..w.st.states.len()).filter(|&i| w.controller[capital(w, i)] == c).collect::<Vec<_>>();
    let (mine, theirs) = (by(&w, 0), by(&w, 1));
    assert!(!mine.is_empty() && !theirs.is_empty(), "the fixture has states controlled by each side");
    w.buildings.state_civ.fill(0);
    w.buildings.state_mil.fill(0);
    w.buildings.state_dock.fill(0);
    w.buildings.offsite_buildings.iter_mut().for_each(|o| o.fill(0));
    w.buildings.state_civ[mine[0]] = 4;
    w.buildings.state_mil[mine[0]] = 2;
    w.buildings.state_dock[mine[0]] = 1;
    w.buildings.state_civ[theirs[0]] = 100;
    assert_eq!(holds(&w, "num_of_controlled_factories > 6", 0), Some(true));
    assert_eq!(holds(&w, "num_of_controlled_factories > 7", 0), Some(false), "4 + 2 + 1, not the other side's 100");
    assert_eq!(holds(&w, "num_of_controlled_factories > 99", 1), Some(true));
    let n = mine.len();
    assert_eq!(holds(&w, &format!("num_of_controlled_states > {}", n - 1), 0), Some(true));
    assert_eq!(holds(&w, &format!("num_of_controlled_states > {n}"), 0), Some(false));
    // Control, not ownership: taking the capital province changes the count and the factories.
    let cap = capital(&w, mine[0]);
    w.controller[cap] = CountryId(1);
    assert_eq!(holds(&w, &format!("num_of_controlled_states > {}", n - 2), 0), Some(true));
    assert_eq!(holds(&w, &format!("num_of_controlled_states > {}", n - 1), 0), Some(false));
    assert_eq!(holds(&w, "num_of_controlled_factories > 0", 0), Some(false), "the factories went with the capital's controller");
}

fn in_state(w: &World, text: &str, state: usize) -> Option<bool> {
    aoww_core::script::conditions::test_state_conditions(w, &script(text), state)
}

/// A state owned and controlled by country 0 with at least two provinces, and one of its non-capital provinces.
fn own_state_with_spare_province(w: &World) -> (usize, u32, u32) {
    (0..w.st.states.len())
        .find_map(|i| {
            let st = &w.st.states[i];
            let spare = st.provinces.iter().copied().find(|&p| p != st.capital && w.st.is_land(p as usize))?;
            (w.state_owner[i] == 0 && w.controller[st.capital as usize] == 0).then_some((i, st.capital, spare))
        })
        .expect("the fixture has a state owned and controlled by country 0 with a spare land province")
}

#[test]
fn state_control_conditions_tell_owner_controller_and_each_province_apart() {
    let mut w = world();
    let (i, capital, spare) = own_state_with_spare_province(&w);
    assert_eq!(in_state(&w, "is_fully_controlled_by = GER", i), Some(true));
    assert_eq!(in_state(&w, "is_fully_controlled_by = POL", i), Some(false));
    assert_eq!(in_state(&w, "is_owned_and_controlled_by = GER", i), Some(true));
    assert_eq!(in_state(&w, "is_owned_and_controlled_by = POL", i), Some(false));
    assert_eq!(in_state(&w, &format!("controls_province = {spare}"), i), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script(&format!("controls_province = {spare}")), 0), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script(&format!("controls_province = {spare}")), 1), Some(false));
    // An enemy holds a province that is not the capital: the state is no longer fully held, but the
    // capital is, so it is still owned-and-controlled.
    w.controller[spare as usize] = CountryId(1);
    assert_eq!(in_state(&w, "is_fully_controlled_by = GER", i), Some(false));
    assert_eq!(in_state(&w, "is_owned_and_controlled_by = GER", i), Some(true));
    assert_eq!(in_state(&w, &format!("controls_province = {spare}"), i), Some(false));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script(&format!("controls_province = {spare}")), 1), Some(true));
    // Losing the capital ends owned-and-controlled too.
    w.controller[capital as usize] = CountryId(1);
    assert_eq!(in_state(&w, "is_owned_and_controlled_by = GER", i), Some(false));
}

#[test]
fn coastal_fort_and_naval_base_levels_are_read_per_state_and_summed_per_country() {
    let mut w = world();
    let (i, capital, spare) = own_state_with_spare_province(&w);
    let other = (0..w.st.states.len()).find(|&j| j != i && w.state_owner[j] == 0).expect("a second state of country 0");
    let other_province = w.st.states[other].provinces[0];
    w.buildings.coastal_forts.fill(0);
    w.buildings.coastal_forts[spare as usize] = 2;
    assert_eq!(in_state(&w, "has_coastal_fort = yes", i), Some(true));
    assert_eq!(in_state(&w, "has_coastal_fort = no", i), Some(false));
    assert_eq!(in_state(&w, "has_coastal_fort > 1", i), Some(true));
    assert_eq!(in_state(&w, "has_coastal_fort > 2", i), Some(false), "the state's highest fort counts");
    assert_eq!(in_state(&w, "has_coastal_fort = yes", other), Some(false));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_coastal_fort = yes"), 0), Some(true), "any owned province");
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_coastal_fort = yes"), 1), Some(false));
    {
        let st = Arc::make_mut(&mut w.st);
        st.naval_bases.iter_mut().for_each(|b| *b = 0);
        st.naval_bases[capital as usize] = 3;
        st.naval_bases[other_province as usize] = 1;
    }
    assert_eq!(in_state(&w, "has_naval_base > 2", i), Some(true));
    assert_eq!(in_state(&w, "has_naval_base > 3", i), Some(false), "a state shows its highest base");
    assert_eq!(in_state(&w, "has_naval_base = yes", other), Some(true));
    assert_eq!(
        aoww_core::script::conditions::trigger(&w, &script("has_naval_base > 3"), 0),
        Some(true),
        "a country sums its states' bases (3 + 1)"
    );
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_naval_base > 4"), 0), Some(false));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_naval_base = no"), 1), Some(true));
}

#[test]
fn volunteers_from_counts_only_active_deployments_of_living_divisions() {
    let mut w = world();
    let living = w.divisions.iter().find(|d| d.strength > 0).expect("a living division").id;
    let from_pol = |w: &World, text: &str| {
        aoww_core::script::conditions::trigger(w, &script(&format!("has_volunteers_amount_from = {{ tag = POL {text} }}")), 0)
    };
    assert_eq!(from_pol(&w, "count > 0"), Some(false), "no deployment yet");
    w.army_command.volunteer_deployments.push(aoww_core::sim::volunteers::VolunteerDeployment {
        sender: 1,
        receiver: 0,
        phase: 0,
        ids: vec![living],
        ..Default::default()
    });
    assert_eq!(from_pol(&w, "count > 0"), Some(false), "still travelling, not active");
    w.army_command.volunteer_deployments[0].phase = 1;
    assert_eq!(from_pol(&w, "count > 0"), Some(true));
    assert_eq!(from_pol(&w, "count > 1"), Some(false));
    let other_way = aoww_core::script::conditions::trigger(&w, &script("has_volunteers_amount_from = { tag = GER count > 0 }"), 1);
    assert_eq!(other_way, Some(false), "volunteers go one way");
    w.divisions.iter_mut().find(|d| d.id == living).unwrap().strength = 0;
    assert_eq!(from_pol(&w, "count > 0"), Some(false), "a destroyed division no longer counts");
}

#[test]
fn home_area_compares_the_states_continent_with_the_roots_capital() {
    let mut w = world();
    // A state that does not hold the capital, so moving its continent cannot move the capital's.
    let home = w.capital[0].raw();
    let i = (0..w.st.states.len()).find(|&j| !w.st.states[j].provinces.contains(&home)).expect("a state without the capital");
    assert_eq!(in_state(&w, "is_in_home_area = yes", i), Some(true));
    assert_eq!(in_state(&w, "is_in_home_area = no", i), Some(false));
    let provinces = w.st.states[i].provinces.clone();
    let map = Arc::get_mut(&mut Arc::make_mut(&mut w.st).map).expect("a fresh synthetic map");
    for p in provinces {
        map.defs[p as usize].continent = 7;
    }
    assert_eq!(in_state(&w, "is_in_home_area = yes", i), Some(false));
    assert_eq!(in_state(&w, "is_in_home_area = no", i), Some(true));
}

#[test]
fn any_province_building_level_reads_bunkers_and_naval_bases() {
    let mut w = world();
    let prov = w.st.states[0].provinces[0] as usize;
    assert_eq!(
        in_state(&w, "any_province_building_level = { province = { all_provinces = yes } building = bunker level > 0 }", 0),
        Some(false)
    );
    w.buildings.land_forts[prov] = 2;
    assert_eq!(
        in_state(&w, "any_province_building_level = { province = { all_provinces = yes } building = bunker level > 1 }", 0),
        Some(true)
    );
    assert_eq!(
        in_state(&w, "any_province_building_level = { province = { all_provinces = yes } building = bunker level > 2 }", 0),
        Some(false)
    );
    assert_eq!(
        in_state(&w, &format!("any_province_building_level = {{ province = {{ id = {prov} }} building = bunker level > 1 }}"), 0),
        Some(true)
    );
}

#[test]
fn can_construct_building_checks_slots_coastal_access_and_building_caps() {
    let mut w = world();
    let state = (0..w.st.states.len()).find(|&i| w.state_owner[i] == 0).expect("a state owned by GER");
    let slots = state_building_slots(&w, state);
    assert!(slots >= 2, "fixture state needs at least 2 building slots");

    // State scope: scalar and block forms for shared-slot buildings.
    assert_eq!(in_state(&w, "can_construct_building = industrial_complex", state), Some(true));
    assert_eq!(in_state(&w, "can_construct_building = { building = arms_factory level = 1 }", state), Some(true));
    assert_eq!(
        in_state(&w, &format!("can_construct_building = {{ building = industrial_complex level = {} }}", slots + 1), state),
        Some(false),
        "cannot exceed available shared building slots"
    );
    assert_eq!(in_state(&w, "can_construct_building = nonexistent_building", state), Some(false));

    // Exhaust shared slots in the state: industrial_complex becomes unconstructible, while non-slot bunker remains constructible.
    w.buildings.state_civ[state] = slots;
    assert_eq!(in_state(&w, "can_construct_building = industrial_complex", state), Some(false));
    let prov = w.st.states[state].provinces[0];
    assert_eq!(in_state(&w, &format!("can_construct_building = {{ building = bunker province = {prov} level = 1 }}"), state), Some(true));
    w.buildings.land_forts[prov as usize] = 10;
    assert_eq!(
        in_state(&w, &format!("can_construct_building = {{ building = bunker province = {prov} level = 1 }}"), state),
        Some(false),
        "cannot construct bunker above level 10 cap"
    );

    // Landlocked state cannot construct naval_base; coastal state can.
    let inland = (0..w.st.states.len())
        .find(|&i| w.state_owner[i] == 0 && !w.st.states[i].provinces.iter().any(|&p| w.st.map.defs[p as usize].coastal))
        .expect("an inland state owned by GER");
    assert_eq!(in_state(&w, "can_construct_building = naval_base", inland), Some(false));
    let coastal = (0..w.st.states.len()).find(|&i| i != inland && w.state_owner[i] == 0).unwrap_or(inland);
    let coastal_prov = w.st.states[coastal].provinces[0] as usize;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).map).defs[coastal_prov].coastal = true;
    assert_eq!(in_state(&w, "can_construct_building = naval_base", coastal), Some(true));

    // Country scope: true if any held state can construct it, false if none can.
    assert_eq!(holds(&w, "can_construct_building = naval_base", 0), Some(true));
    assert_eq!(holds(&w, "can_construct_building = { building = industrial_complex level = 99 }", 0), Some(false));
}
