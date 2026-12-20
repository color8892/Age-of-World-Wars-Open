use super::{SpecialTerrain, aggregate, aggregate_special};
use aoww_data::units_data::{SubUnit, SubUnitModifier, parse_sub_unit_modifier};
use std::collections::HashMap;

fn modifier(text: &str) -> SubUnitModifier {
    let (tree, warnings) = crate::pdx::parse(text);
    assert!(warnings.is_empty());
    parse_sub_unit_modifier(&tree).unwrap()
}

#[test]
fn terrain_recipient_name_group_and_duplicate_categories_consume_each_scalar_and_terrain_source_once() {
    let unit = SubUnit {
        name: "infantry".into(),
        group: "infantry".into(),
        categories: vec!["infantry".into(), "category_all_infantry".into(), "category_all_infantry".into()],
        ..Default::default()
    };
    let mods = HashMap::from([
        ("infantry".into(), modifier("soft_attack = .1 forest = { attack = .1 defence = .2 movement = .3 }")),
        ("category_all_infantry".into(), modifier("soft_attack = .2 forest = { attack = .2 defense = .3 movement = .4 }")),
        ("other".into(), modifier("soft_attack = 99 forest = { attack = 99 movement = 99 }")),
    ]);
    let total = unit.match_modifiers(&mods);
    assert!((total.soft_attack - 0.3).abs() < 0.00001);
    assert!((total.terrain_attack[1] - 0.3).abs() < 0.00001);
    assert!((total.terrain_defense[1] - 0.5).abs() < 0.00001);
    assert!((total.terrain_movement[1] - 0.7).abs() < 0.00001);
    assert_eq!(SubUnit::default().match_modifiers(&mods), SubUnitModifier::default());
    let single = SubUnit { categories: vec!["category_all_infantry".into()], ..Default::default() };
    assert_eq!(single.match_modifiers(&mods), mods["category_all_infantry"]);
}

#[test]
fn terrain_mixed_line_average_support_addition_and_legacy_clamp_are_shared_by_all_sources() {
    let infantry = SubUnit {
        name: "infantry".into(),
        group: "infantry".into(),
        terrain_attack: [("forest".into(), -0.2)].into_iter().collect(),
        ..Default::default()
    };
    let artillery = SubUnit { name: "artillery".into(), ..Default::default() };
    let support = SubUnit { name: "engineer".into(), is_support: true, ..Default::default() };
    let mods = HashMap::from([
        ("infantry".into(), modifier("forest = { attack = .3 movement = .2 defense = .1 }")),
        ("engineer".into(), modifier("forest = { attack = .05 movement = .1 defense = .2 }")),
    ]);
    let (attack, defense, movement) = aggregate(&[(&infantry, 3), (&artillery, 1), (&support, 1)], &mods);
    assert_eq!(attack[1], 12); // ((-.2+.3)*3/4+.05)*100 truncates.
    assert_eq!(defense[1], 27);
    assert!((movement[1] - 0.25).abs() < 0.00001);
    assert!(attack.iter().enumerate().all(|(i, &v)| i == 1 || v == 0));
    let caps = HashMap::from([("infantry".into(), modifier("forest = { attack = 9 defense = -9 movement = -9 }"))]);
    let (attack, defense, movement) = aggregate(&[(&infantry, 1)], &caps);
    assert_eq!((attack[1], defense[1], movement[1]), (100, -90, -0.9));
    assert_eq!(aggregate(&[], &mods), ([0; 8], [0; 8], [0.0; 8]));
}

#[test]
fn special_terrain_sources_keep_negative_stacking_dedup_and_recipient_boundaries() {
    let infantry =
        SubUnit { name: "infantry".into(), group: "infantry".into(), categories: vec!["all".into(), "all".into()], ..Default::default() };
    let other = SubUnit { name: "other".into(), ..Default::default() };
    let engineer = SubUnit { name: "engineer".into(), is_support: true, ..Default::default() };
    let mods = HashMap::from([
        ("infantry".into(), modifier("river = { attack = 0.2 defence = -0.1 movement = 0.1 } fort = { attack = -0.1 }")),
        ("all".into(), modifier("river = { attack = -0.1 } amphibious = { movement = -0.2 }")),
        (
            "engineer".into(),
            modifier("fort = { attack = 0.3 defense = 0.2 } amphibious = { attack = 0.15 defence = 0.15 movement = 0.15 }"),
        ),
        ("illegal".into(), modifier("river = { attack = 99 } fort = { attack = 99 }")),
    ]);
    let (special, attack, defense) = aggregate_special(&[(&infantry, 3), (&other, 1), (&engineer, 1)], &mods);
    assert!((special.river_attack - 0.075).abs() < 1e-6);
    assert!((special.river_defense + 0.075).abs() < 1e-6);
    assert!((special.river_movement - 0.075).abs() < 1e-6);
    assert!((special.fort_attack - 0.225).abs() < 1e-6);
    assert!((special.fort_defense - 0.2).abs() < 1e-6);
    assert!(special.amphibious_movement.abs() < 1e-6);
    assert_eq!((attack, defense), (0.15, 0.15));
    assert_eq!(aggregate(&[(&infantry, 3), (&engineer, 1)], &mods), ([0; 8], [0; 8], [0.0; 8]));
    assert_eq!(aggregate_special(&[(&other, 1)], &mods), (SpecialTerrain::default(), 0.0, 0.0));
    assert!(parse_sub_unit_modifier(&crate::pdx::parse("river = { attack = unknown } arbitrary = { attack = 99 }").0).is_none());
    assert_eq!(aggregate_special(&[(&infantry, 3), (&engineer, 1)], &HashMap::new()), (SpecialTerrain::default(), 0.0, 0.0));
}
