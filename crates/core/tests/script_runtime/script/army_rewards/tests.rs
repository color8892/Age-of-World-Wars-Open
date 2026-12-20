use crate::sim::CountryId;
use crate::sim::WarMode;
use aoww_core::pdx::Script;
use aoww_core::testkit::scenarios::completed_focus;
use aoww_sim_land::scripted_army::script_deployment_allowed;

use crate::testkit::script;
fn template() -> Script {
    script(
        "division_template = { name = \"Reward Infantry\" priority = 2 regiments = { infantry = { x = 0 y = 0 } infantry = { x = 0 y = 1 } } support = { engineer = { x = 0 y = 0 } } }",
    )
}
fn spawn(count: u32) -> Script {
    script(&format!(
        r#"create_unit = {{ owner = ROOT count = {count} division = "division_template = \"Reward Infantry\" start_equipment_factor = 0.5 start_experience_factor = 0.3" }}"#
    ))
}

#[test]
fn guarded_template_reward_is_free_and_idempotent() {
    let (mut w, _) = crate::testkit::world(WarMode::None);
    let xp = w.experience.army_experience[0];
    let before = w.training_state.templates[0].len();
    assert_eq!(crate::script::conditions::trigger(&w, &script("has_template = \"Reward Infantry\""), 0), Some(false));
    crate::script::effect_dispatch::run_effects(&mut w, &template(), 0);
    crate::script::effect_dispatch::run_effects(&mut w, &template(), 0);
    assert_eq!(w.training_state.templates[0].len(), before + 1);
    assert_eq!(w.experience.army_experience[0], xp);
    let t = w.training_state.templates[0].last().unwrap();
    assert_eq!(t.infantry_battalions, 2);
    assert!(t.engineer);
    assert_eq!(t.priority, 2);
    assert_eq!(w.countries.template_combat[0].len(), w.training_state.templates[0].len());
    assert_eq!(crate::script::conditions::trigger(&w, &script("NOT = { has_template = \"Reward Infantry\" }"), 0), Some(false));
}

#[test]
fn quoted_create_unit_uses_template_count_strength_and_experience() {
    let (mut w, _) = crate::testkit::world(WarMode::None);
    crate::script::effect_dispatch::run_effects(&mut w, &template(), 0);
    let before = w.divisions.len();
    let next = w.divisions.iter().map(|d| d.id).max().unwrap() + 1;
    let manpower = w.pools.manpower[0];
    let stock = w.equipment.stockpiles[0];
    crate::script::effect_dispatch::run_effects(&mut w, &spawn(3), 0);
    let new = &w.divisions[before..];
    assert_eq!(new.len(), 3);
    for (i, d) in new.iter().enumerate() {
        assert_eq!(d.id, next + i as u32);
        assert_eq!(d.owner, 0);
        assert_eq!(d.loc, w.capital[0]);
        assert_eq!(d.strength, 500);
        assert_eq!(d.exp, 3000);
        assert_eq!(w.training_state.templates[0][d.template_id as usize].name, "Reward Infantry");
    }
    assert_eq!(w.pools.manpower[0], manpower);
    assert_eq!(w.equipment.stockpiles[0], stock);
}

#[test]
fn state_scope_and_explicit_province_deploy_inside_controlled_land() {
    let (mut w, _) = crate::testkit::world(WarMode::None);
    crate::script::effect_dispatch::run_effects(&mut w, &template(), 0);
    let state = w.st.states.iter().position(|s| s.provinces.iter().any(|&p| script_deployment_allowed(&w, CountryId(0), p))).unwrap();
    let id = w.st.states[state].id;
    let province = w.st.states[state].provinces.iter().copied().filter(|&p| script_deployment_allowed(&w, CountryId(0), p)).min().unwrap();
    let reward = script(&format!(r#"{id} = {{ create_unit = {{ owner = ROOT division = "division_template = \"Reward Infantry\"" }} }}"#));
    crate::script::effect_dispatch::run_effects(&mut w, &reward, 0);
    assert_eq!(w.divisions.last().unwrap().loc, province);
    let preferred = script(&format!(
        r#"create_unit = {{ owner = ROOT prioritize_location = {province} division = "division_template = \"Reward Infantry\"" }}"#
    ));
    crate::script::effect_dispatch::run_effects(&mut w, &preferred, 0);
    assert_eq!(w.divisions.last().unwrap().loc, province);
}

#[test]
fn invalid_rewards_leave_ids_templates_and_divisions_unchanged() {
    let (mut w, _) = crate::testkit::world(WarMode::None);
    crate::script::effect_dispatch::run_effects(&mut w, &template(), 0);
    for text in [
        "division_template = { name = bad regiments = { invented_infantry = {} } }",
        "division_template = { name = bad priority = -1 regiments = { infantry = {} } }",
        r#"create_unit = { owner = ROOT division = "division_template = \"Missing\"" }"#,
        r#"create_unit = { owner = ROOT count = 1.5 division = "division_template = \"Reward Infantry\"" }"#,
        r#"create_unit = { owner = ROOT prioritize_location = 4294967295 division = "division_template = \"Reward Infantry\"" }"#,
        r#"create_unit = { owner = ROOT division = "division_template = \"Reward Infantry\" start_equipment_factor = -0.5" }"#,
    ] {
        let checksum = crate::sim::world_day::checksum(&w);
        let template_id = w.training_state.next_template_id;
        crate::script::effect_dispatch::run_effects(&mut w, &script(text), 0);
        assert_eq!(crate::sim::world_day::checksum(&w), checksum, "{text}");
        assert_eq!(w.training_state.next_template_id, template_id);
    }
}

#[test]
fn rewards_round_trip_existing_save_format() {
    let (mut w, _) = crate::testkit::world(WarMode::None);
    crate::script::effect_dispatch::run_effects(&mut w, &template(), 0);
    crate::script::effect_dispatch::run_effects(&mut w, &spawn(2), 0);
    let file = crate::testkit::TempSave::new("army-reward");
    crate::sim::save_state::save_to(&w, &file).unwrap();
    let (mut loaded, _) = crate::testkit::world(WarMode::None);
    crate::sim::save_state::load_from(&mut loaded, &file).unwrap();
    assert_eq!(crate::sim::world_day::checksum(&loaded), crate::sim::world_day::checksum(&w));
    assert_eq!(loaded.training_state.next_template_id, w.training_state.next_template_id);
    let before = loaded.divisions.len();
    crate::script::effect_dispatch::run_effects(&mut loaded, &spawn(1), 0);
    assert_eq!(loaded.divisions.len(), before + 1);
    crate::sim::world_day::step_day(&mut loaded);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn original_ascari_focus_completes_with_templates_and_deployed_units() {
    let Some((mut w, data)) = crate::testkit::real_world(WarMode::None) else {
        return;
    };
    let ita = data.tag("ITA").unwrap();
    let c = ita as usize;
    let tree = w.st.focus_tree[c].unwrap();
    let index = data.focus.trees[tree].focuses.iter().position(|f| f.id == "ITA_strengthen_ascari_corps").unwrap();
    let days = data.focus.trees[tree].focuses[index].days;
    let last_starting_id = w.divisions.iter().map(|d| d.id).max().unwrap();
    w.focus.manual[c] = true;
    w.focus.current[c] = Some((index as u16, days - 1));
    crate::sim::world_day::step_day(&mut w);
    assert!(completed_focus(&w, ita, "ITA_strengthen_ascari_corps"));
    for name in [
        "Cavalleria Coloniale",
        "Reggimento Meharista",
        "Divisione Coloniale",
        "Divisione Ascari Eritrea",
        "Divisione Ascari Libica",
        "Divisione Ascari Somala",
    ] {
        assert!(w.training_state.templates[c].iter().any(|t| t.name == name), "missing {name}");
    }
    let deployed: Vec<_> = w
        .divisions
        .iter()
        .filter(|d| {
            d.owner == ita
                && d.id > last_starting_id
                && matches!(
                    w.training_state.templates[c][d.template_id as usize].name.as_str(),
                    "Cavalleria Coloniale"
                        | "Divisione Ascari Eritrea"
                        | "Divisione Ascari Libica"
                        | "Divisione Ascari Somala"
                        | "Reggimento Meharista"
                )
        })
        .collect();
    assert_eq!(deployed.len(), 9, "six cavalry/infantry and three camelry reward divisions");
    for (name, count) in [
        ("Cavalleria Coloniale", 2),
        ("Divisione Ascari Eritrea", 1),
        ("Divisione Ascari Libica", 1),
        ("Divisione Ascari Somala", 2),
        ("Reggimento Meharista", 3),
    ] {
        assert_eq!(deployed.iter().filter(|d| w.training_state.templates[c][d.template_id as usize].name == name).count(), count, "{name}");
    }
    assert!(deployed.iter().all(|d| script_deployment_allowed(&w, CountryId(ita), d.loc)));
}
