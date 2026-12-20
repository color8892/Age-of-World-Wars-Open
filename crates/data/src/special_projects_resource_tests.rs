use std::collections::HashSet;

fn try_load_project(cost: &str) -> Result<super::SpecialProjectData, String> {
    let sources = super::Sources {
        constants: vec!["sp_material = { amounts = { steel = 6 } }".into()],
        specializations: vec!["specialization_land = { }".into()],
        projects: vec![format!(
            "@chromium_cost = 3 sp_test = {{ specialization = specialization_land
                project_tags = {{ sp_tag_tank sp_tag_artillery sp_tag_tank }} {cost} }}"
        )],
        ..Default::default()
    };
    super::from_texts(&sources, &Default::default(), &mut Default::default())
}

fn load_project(cost: &str) -> super::SpecialProjectData {
    try_load_project(cost).unwrap()
}

#[test]
fn project_resources_resolve_constants_and_have_stable_unique_resource_order() {
    let sp = load_project(
        "resource_cost = { resources = { steel = constant:sp_material.amounts.steel chromium = @chromium_cost tungsten = 2 } }",
    );
    assert_eq!(
        sp.projects[0].resources,
        vec![(aoww_types::res::TUNGSTEN, 2.0), (aoww_types::res::STEEL, 6.0), (aoww_types::res::CHROMIUM, 3.0)]
    );
    assert_eq!(sp.projects[0].tags, vec!["sp_tag_artillery", "sp_tag_tank"]);
    assert!(load_project("").projects[0].resources.is_empty());
    assert!(load_project("resource_cost = { resources = { } }").projects[0].resources.is_empty());
}

#[test]
fn malformed_present_project_resource_cost_is_never_silently_dropped() {
    for malformed in [
        "resource_cost = 5",
        "resource_cost = { steel = 5 }",
        "resource_cost = { resources = { uranium = 5 } }",
        "resource_cost = { resources = { steel = -1 } }",
        "resource_cost = { resources = { steel = NaN } }",
        "resource_cost = { resources = { steel = inf } }",
        "resource_cost = { resources = { steel = absent_constant } }",
        "resource_cost = { resources = { steel = 1 steel = 2 } }",
        "resource_cost = { resources = { steel = { amount = 2 } } }",
    ] {
        assert!(try_load_project(malformed).is_err(), "must reject {malformed}");
    }
}

#[test]
fn unlock_dlc_limits_are_case_insensitive_nested_and_fail_closed() {
    let allowed = |source: &str, dlcs: &HashSet<String>| {
        let (root, warnings) = crate::pdx::parse(source);
        assert!(warnings.is_empty());
        super::dlc_limit(root.get_block("limit").expect("limit block"), dlcs)
    };
    assert!(allowed(r#"limit = { nOt = { HaS_DlC = "Man the Guns" } }"#, &HashSet::new()));
    assert!(!allowed(r#"limit = { nOt = { HaS_DlC = "Man the Guns" } }"#, &HashSet::from(["Man the Guns".to_owned()])));

    let nested = r#"limit = { AND = { has_dlc = "Pack A" OR = { has_dlc = "Pack B" has_dlc = "Pack C" } } }"#;
    assert!(allowed(nested, &HashSet::from(["Pack A".to_owned(), "Pack B".to_owned()])));
    assert!(!allowed(nested, &HashSet::from(["Pack A".to_owned()])));

    assert!(!allowed("limit = { unknown_gate = yes }", &HashSet::new()), "an unknown condition must not admit an unlock");
}
