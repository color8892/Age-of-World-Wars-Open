use aoww_tactics::template_terrain::aggregate;
use std::collections::HashMap;

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed native infantry identity and training technology")]
fn native_infantry_identical_name_and_group_match_the_actual_training_source_once() {
    let root = crate::testkit::game_dir().expect("native data REQUIRED");
    let units = crate::units_data::load(&root.join("common/units"));
    let techs = crate::tech::load(&root).unwrap();
    let infantry = units.get("infantry").unwrap();
    assert_eq!(infantry.name, infantry.group);
    let jungle = techs.get(techs.index("jungle_training_tech").unwrap()).unwrap();
    let jungle_mods: HashMap<_, _> = jungle.sub_unit_modifiers.clone().into_iter().collect();
    let total = infantry.match_modifiers(&jungle_mods);
    assert_eq!(jungle.sub_unit_modifiers["infantry"].terrain_attack[5], 0.03);
    assert_eq!(total.terrain_attack[5], 0.03);
    assert_eq!(total.terrain_movement[5], 0.05);
    let (attack, _, movement) = aggregate(&[(infantry, 9)], &jungle_mods);
    let (base_attack, _, base_movement) = aggregate(&[(infantry, 9)], &HashMap::new());
    assert!(attack[5] > base_attack[5]);
    assert!((movement[5] - base_movement[5] - 0.05).abs() < 0.00001);
}
