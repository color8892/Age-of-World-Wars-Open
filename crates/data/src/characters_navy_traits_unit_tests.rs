use super::*;
#[test]
fn navy_trait_catalog_separates_scopes_replaces_rows_and_keeps_unresolved_values() {
    let mut c = NavyTraitCatalog::default();
    c.extend_script("leader_traits = { bold = { type = navy modifier = { naval_damage_factor = 0.05 naval_speed_factor = 0.10 odd = @unknown } building_module_modifier = { naval_damage_factor = 9 } } probe = { type = corps_commander modifier = { naval_damage_factor = 8 } } shared = { type = all modifier = { naval_damage_factor = 0.2 } } }");
    assert_eq!(c.traits["bold"].modifiers["naval_damage_factor"], 0.05);
    assert_eq!(c.traits["bold"].unresolved, vec!["odd"]);
    assert!(!c.traits.contains_key("probe"));
    assert_eq!(c.traits["shared"].modifiers["naval_damage_factor"], 0.2);
    c.extend_script("leader_traits = { bold = { type = navy modifier = { naval_speed_factor = 0.3 } } }");
    assert!(!c.traits["bold"].modifiers.contains_key("naval_damage_factor"));
    c.extend_script("leader_traits = { bold = { type = land modifier = { naval_damage_factor = 7 } } }");
    assert!(!c.traits.contains_key("bold"));
    c.extend_script("leader_traits = { overflow = { type = navy modifier = { naval_damage_factor = 3e38 naval_damage_factor = 3e38 } } }");
    assert!(!c.traits["overflow"].modifiers.contains_key("naval_damage_factor"));
    assert_eq!(c.traits["overflow"].unresolved, vec!["naval_damage_factor"]);
}
