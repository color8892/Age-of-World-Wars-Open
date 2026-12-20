use crate::Rules as Defines;
use crate::test_support::default_rules;
use crate::*;
fn group(role: GroupRole, planes: u32) -> ModelGroup {
    ModelGroup { role, planes, stats: AirStats { attack: 0.0, defence: 0.0, agility: 0.0, speed: 0.0 } }
}
fn sides(escorts: u32) -> Vec<SideGroups> {
    vec![
        SideGroups { owner: 0, groups: vec![group(GroupRole::Bomber, 100)] },
        SideGroups { owner: 1, groups: vec![group(GroupRole::Interception, 100)] },
        SideGroups { owner: 2, groups: vec![group(GroupRole::AirSuperiority, escorts)] },
    ]
}
#[test]
fn disruption_requires_detection_and_a_legal_enemy() {
    let d = default_rules();
    let s = sides(0);
    assert_eq!(mission_disruption(&s, &d, false, |_, _| false, |a, b| a == b, |_| 1.0)[&(0, 0)], 1.0);
    assert_eq!(mission_disruption(&s, &d, false, |a, b| a != b, |a, b| a == b, |_| 0.0)[&(0, 0)], 1.0);
    let actual = mission_disruption(&s, &d, false, |a, b| a != b, |a, b| a == b, |_| 1.0)[&(0, 0)];
    assert!((actual - (1.0 - 0.8f64.sqrt())).abs() < 1e-12);
}
#[test]
fn allied_escorts_need_the_same_war_and_never_rewrite_losses() {
    let d = default_rules();
    let s = sides(50);
    let before = settle_groups_one_with_detection(0, 12, &s, |a, b| a != b, &d, |_| 1.0);
    let legal =
        mission_disruption(&s, &d, false, |a, b| (a == 1 && b != 1) || (b == 1 && a != 1), |a, b| a == b || a == 0 && b == 2, |_| 1.0)
            [&(0, 0)];
    let neutral =
        mission_disruption(&s, &d, false, |a, b| (a == 0 && b == 1) || (a == 1 && b == 0), |a, b| a == b || a == 0 && b == 2, |_| 1.0)
            [&(0, 0)];
    assert!(legal > neutral);
    assert_eq!(before, settle_groups_one_with_detection(0, 12, &s, |a, b| a != b, &d, |_| 1.0));
}
#[test]
fn excess_actual_escort_can_remove_all_disruption() {
    let d = default_rules();
    let s = sides(500);
    let factor =
        mission_disruption(&s, &d, false, |a, b| (a == 1 && b != 1) || (b == 1 && a != 1), |a, b| a == b || a == 0 && b == 2, |_| 1.0)
            [&(0, 0)];
    assert_eq!(factor, 1.0);
    // Interception groups can shoot but cannot contribute escort power.
    let mut intercepted = s;
    intercepted[2].groups[0].role = GroupRole::Interception;
    assert!(
        mission_disruption(
            &intercepted,
            &d,
            false,
            |a, b| (a == 1 && b != 1) || (b == 1 && a != 1),
            |a, b| a == b || a == 0 && b == 2,
            |_| 1.0
        )[&(0, 0)]
            < 1.0
    );
}
#[test]
fn one_capped_window_is_independent_of_country_input_order() {
    let d = Defines { air_multiplane_cap: 0.1, ..default_rules() };
    let mut s = sides(0);
    s.push(SideGroups {
        owner: 3,
        groups: vec![ModelGroup { stats: AirStats { speed: 800.0, ..AirStats::NEUTRAL }, ..group(GroupRole::Interception, 100) }],
    });
    let expected = mission_disruption(&s, &d, false, |a, b| a != b, |a, b| a == b, |_| 1.0);
    s.reverse();
    assert_eq!(expected, mission_disruption(&s, &d, false, |a, b| a != b, |a, b| a == b, |_| 1.0));
    assert!((expected[&(0, 0)] - (1.0 - 0.08f64.sqrt())).abs() < 1e-8);
}
#[test]
fn resistance_uses_each_real_models_attributes() {
    let d = default_rules();
    let base = group(GroupRole::Bomber, 100).stats;
    let strong = AirStats { defence: 200.0, attack: 200.0, speed: 800.0, ..base };
    assert!(disruption_damage_factor(800.0, 100.0, &strong, &d) > disruption_damage_factor(800.0, 100.0, &base, &d));
    assert_eq!(disruption_damage_factor(0.0, 100.0, &base, &d), 1.0);
    assert_eq!(disruption_damage_factor(800.0, 0.0, &base, &d), 0.0);
}
