use super::*;
#[test]
fn navy_skill_rows_are_typed_total_values_and_never_borrow_module_or_army_rows() {
    let mut t = NavySkillTables::default();
    t.extend_script("leader_attack_skills = { 1 = { type = navy modifier = { naval_damage_factor = 0.13 } building_module_modifier = { naval_damage_factor = 9 } } 1 = { type = army modifier = { naval_damage_factor = 8 } } 2 = { type = navy modifier = { naval_damage_factor = 0.41 } } }");
    assert_eq!(t.modifier("attack", 1, "naval_damage_factor"), Some(0.13));
    assert_eq!(t.modifier("attack", 2, "naval_damage_factor"), Some(0.41));
    assert_eq!(t.modifier("attack", 0, "naval_damage_factor"), None);
    assert_eq!(t.modifier("attack", 10, "naval_damage_factor"), None);
    t.extend_script("leader_attack_skills = { 1 = { type = navy building_module_modifier = { naval_damage_factor = 7 } } }");
    assert_eq!(t.modifier("attack", 1, "naval_damage_factor"), None, "replacement cannot retain an obsolete normal modifier");
}
