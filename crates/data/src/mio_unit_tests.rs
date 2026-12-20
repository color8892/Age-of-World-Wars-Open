use super::*;

#[test]
fn mio_numeric_file_constants_reach_bonuses_positions_callbacks_and_policies() {
    let mut data=from_texts(&[],&[
            "@bonus = 0.1 @alias = @bonus @x = 9 base = { research_bonus = @alias trait = { token = shared position = { x = @x y = 4 } equipment_bonus = { soft_attack = @alias } organization_modifier = { military_industrial_organization_research_bonus = @bonus } on_complete = { add_mio_funds = @x } } }".into(),
            "@bonus = 0.3 child = { include = base add_trait = { token = own equipment_bonus = { hard_attack = @bonus } } }".into()]);
    let base = &data.organizations[data.by_token["base"] as usize];
    assert_eq!(base.research_bonus, Some(0.1));
    assert_eq!(base.traits[0].position, (9.0, 4.0));
    assert_eq!(base.traits[0].equipment_bonus, vec![("soft_attack".into(), 0.1)]);
    assert_eq!(base.traits[0].organization_modifier[0].1, 0.1);
    assert_eq!(base.traits[0].on_complete.as_ref().unwrap().get("add_mio_funds").and_then(pdx::ScriptValue::as_f64), Some(9.0));
    let child = &data.organizations[data.by_token["child"] as usize];
    assert_eq!(child.traits[0].equipment_bonus, base.traits[0].equipment_bonus);
    assert_eq!(child.traits[1].equipment_bonus, vec![("hard_attack".into(), 0.3)]);
    data.load_policy_texts(&["@cost = 25 @bonus = -0.1 policy = { cost = @cost equipment_bonus = { same_as_mio = { reliability = @bonus } } on_add = { add_mio_funds = @cost } }".into()]);
    let policy = &data.policies[0];
    assert_eq!(policy.cost, Some(25.0));
    assert_eq!(policy.equipment_bonus[0].1, vec![("reliability".into(), -0.1)]);
    assert_eq!(policy.on_add.as_ref().unwrap().get("add_mio_funds").and_then(pdx::ScriptValue::as_f64), Some(25.0));
}

#[test]
fn mio_policy_loader_and_task_capacity_inheritance() {
    let mut data = from_texts(
        &[],
        &["base = { task_capacity = 3 } child = { include = base } reset = { include = base delete_included_values = { task_capacity } }"
            .into()],
    );
    data.load_policy_texts(&[r#"policy = {
            cost = 12.5 cooldown = 23 allowed = { always = yes }
            equipment_bonus = { same_as_mio = { reliability = 0.1 } light_tank_chassis = { soft_attack = 0.2 } }
            production_bonus = { armor = { production_resource_need_factor = -0.1 production_conversion_speed_factor = 0.2 } }
            on_add = { add_mio_funds = 1 } on_remove = { add_mio_funds = 2 }
        }"#
    .into()]);
    assert_eq!(data.organizations[data.by_token["child"] as usize].task_capacity, Some(3));
    assert_eq!(data.organizations[data.by_token["reset"] as usize].task_capacity, None);
    let p = &data.policies[data.policy_by_token["policy"] as usize];
    assert_eq!((p.cost, p.cooldown), (Some(12.5), Some(23)));
    assert_eq!(p.equipment_bonus.len(), 2);
    assert_eq!(p.production_bonus[0].1[1], ("production_conversion_speed_factor".into(), 0.2));
    assert_eq!(p.on_remove.as_ref().unwrap().get_str("add_mio_funds"), Some("2"));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn mio_real_policies_and_defaults() {
    let Some(dir) = crate::pdx::test_game_dir() else { return };
    let data = load(&dir);
    assert!(data.policies.len() >= 20);
    let p = &data.policies[data.policy_by_token["mio_policy_general_vertical_integration"] as usize];
    assert_eq!(p.production_bonus[0].0, "same_as_mio");
    assert!(p.production_bonus[0].1.contains(&("production_resource_need_factor".into(), -0.1)));
    assert!(p.available.as_ref().unwrap().items.iter().any(|i| i.key.as_deref() == Some("has_mio_size")));
    let defs = crate::defines::load(&dir.join("common/defines")).unwrap();
    assert!(!defs.mio_enable_task_capacity);
    assert_eq!((defs.mio_initial_task_capacity, defs.mio_policy_attach_cost, defs.mio_policy_cooldown), (0, 25.0, 180));
}

#[test]
fn mio_variant_manufacturer_callbacks_inherit_override_delete() {
    let data = from_texts(
        &[],
        &[r#"
            parent = {
                on_design_team_assigned_to_variant = { add_mio_funds = 1 }
                on_industrial_manufacturer_assigned = { add_mio_funds = 2 }
                on_industrial_manufacturer_unassigned = { add_mio_funds = 3 }
            }
            child = { include = parent on_industrial_manufacturer_assigned = { add_mio_funds = 4 } }
            removed = { include = child delete_included_values = {
                on_design_team_assigned_to_variant on_industrial_manufacturer_assigned on_industrial_manufacturer_unassigned
            } }
        "#
        .into()],
    );
    let child = &data.organizations[data.by_token["child"] as usize];
    assert_eq!(child.on_design_team_assigned_to_variant.as_ref().unwrap().get_str("add_mio_funds"), Some("1"));
    assert_eq!(child.on_industrial_manufacturer_assigned.as_ref().unwrap().get_str("add_mio_funds"), Some("4"));
    assert_eq!(child.on_industrial_manufacturer_unassigned.as_ref().unwrap().get_str("add_mio_funds"), Some("3"));
    let removed = &data.organizations[data.by_token["removed"] as usize];
    assert!(removed.on_design_team_assigned_to_variant.is_none());
    assert!(removed.on_industrial_manufacturer_assigned.is_none());
    assert!(removed.on_industrial_manufacturer_unassigned.is_none());
}

#[test]
fn backend_batch_789_mio_callbacks_include_override_and_delete() {
    let data = from_texts(
        &[],
        &[r#"
            parent = {
                on_design_team_assigned_to_tech = { add_mio_funds = 1 }
                on_tech_research_cancelled = { add_mio_funds = 2 }
                on_tech_research_completed = { add_mio_funds = 3 }
            }
            child = { include = parent on_tech_research_completed = { add_mio_funds = 4 } }
            removed = { include = child delete_included_values = {
                on_design_team_assigned_to_tech on_tech_research_cancelled on_tech_research_completed
            } }
        "#
        .into()],
    );
    let parent = &data.organizations[data.by_token["parent"] as usize];
    let child = &data.organizations[data.by_token["child"] as usize];
    let removed = &data.organizations[data.by_token["removed"] as usize];
    let funds = |s: &Option<Script>| s.as_ref().unwrap().get_str("add_mio_funds").unwrap().to_owned();
    assert_eq!(funds(&parent.on_design_team_assigned_to_tech), "1");
    assert_eq!(funds(&child.on_design_team_assigned_to_tech), "1");
    assert_eq!(funds(&child.on_tech_research_cancelled), "2");
    assert_eq!(funds(&parent.on_tech_research_completed), "3");
    assert_eq!(funds(&child.on_tech_research_completed), "4");
    assert!(removed.on_design_team_assigned_to_tech.is_none());
    assert!(removed.on_tech_research_cancelled.is_none());
    assert!(removed.on_tech_research_completed.is_none());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn vanilla_organizations_resolve_their_includes_and_trait_trees() {
    let Some(dir) = crate::pdx::test_game_dir() else { return };
    let data = load(&dir);
    assert!(data.organizations.len() > 300, "{} organizations", data.organizations.len());
    let tank = &data.organizations[data.by_token["generic_tank_organization"] as usize];
    assert_eq!(tank.equipment_type, vec!["mio_cat_eq_all_light_tank".to_owned(), "mio_cat_eq_all_medium_tank".to_owned()]);
    let initial = tank.initial_trait.as_ref().unwrap();
    assert!(initial.equipment_bonus.contains(&("build_cost_ic".to_owned(), -0.05)));
    let suspension = &tank.traits[tank.trait_index("generic_mio_trait_simplified_suspension").unwrap()];
    assert_eq!((suspension.position, suspension.parents_needed), ((1.0, 0.0), 0));
    // An included organization takes the tree it includes and its overrides.
    let included = data
        .organizations
        .iter()
        .find(|d| d.token != "generic_tank_organization" && d.traits.iter().any(|t| t.token == "generic_mio_trait_simplified_suspension"))
        .unwrap();
    assert!(!included.traits.is_empty() && included.allowed.is_some());
    // Groups expand to archetypes.
    assert!(data.expand(&["mio_cat_eq_all_light_tank".to_owned()]).contains(&"light_tank_chassis".to_owned()));
    // Every trait's parents exist in its organization.
    for d in &data.organizations {
        for t in &d.traits {
            assert!(t.parents.iter().all(|p| d.trait_index(p).is_some()), "{}: {} has unknown parents {:?}", d.token, t.token, t.parents);
        }
    }
}
