//! Core adapter callback order checked against the original implementation.
use aoww_air_combat::AirStats;
use aoww_core::sim::test_runtime::mission_disruption;
use aoww_core::sim::test_runtime::rules;
use aoww_core::sim::test_runtime::settle_groups_one_with_completion;
use aoww_data::defines::Defines;
use aoww_sim_naval_air::air_combat::GroupRole;
use aoww_sim_naval_air::air_combat::ModelGroup;
use aoww_sim_naval_air::air_combat::SideGroups;
use std::cell::Cell;
use std::cell::RefCell;

fn callback_fixture() -> (Vec<SideGroups>, Defines) {
    let defaults = Defines::default();
    let defines = Defines {
        air_combat_final_damage_planes: 80.0,
        air_combat_final_damage_scale: 0.035,
        air_combat_final_damage_planes_factor: 1.25,
        air_disruption_factor_carrier: 3.1,
        air_disruption_factor: 2.3,
        air_disruption_agility_factor: 0.007,
        air_disruption_attack_factor: 0.013,
        air_disruption_speed_factor: 0.015,
        air_disruption_detection_factor: 0.4,
        air_escort_factor: 2.0,
        air_escort_speed_factor: 0.2,
        air_escort_agility_factor: 0.3,
        air_escort_attack_factor: 0.4,
        air_disruption_defence_defence_factor: 0.6,
        air_disruption_defence_attack_factor: 0.5,
        air_disruption_defence_speed_factor: 0.7,
        air_multiplane_cap: 0.85,
        air_better_agility_damage_reduction: 0.45,
        air_biggest_agility_diff: 3.5,
        air_better_speed_damage_increase: 0.65,
        air_biggest_speed_diff: 2.75,
        air_top_speed_damage_bonus: 0.025,
        air_wing_max_stats_speed: 780.0,
        air_plane_hp_per_defence: 100.0,
        air_hours_delay_after_combat: 3.0,
        air_damage_stats_mult: 1.25,
        air_damage_scale: 2.0,
        ..defaults
    };
    // Deliberately not owner-sorted: mission traversal sorts, settlement retains input order.
    let sides = [2u16, 0, 1]
        .into_iter()
        .map(|owner| {
            let offset = owner as f32;
            let fighter = AirStats { attack: 65.0 + offset, defence: 14.0 + offset, agility: 73.0 - offset, speed: 510.0 + offset };
            let interceptor = AirStats { attack: 52.0 + offset, defence: 18.0, agility: 48.0, speed: 465.0 };
            let strike = AirStats { attack: 37.0, defence: 19.0 + offset, agility: 26.0, speed: 385.0 };
            SideGroups {
                owner,
                groups: vec![
                    ModelGroup { role: GroupRole::AirSuperiority, planes: 170 + owner as u32 * 37, stats: fighter },
                    ModelGroup { role: GroupRole::Interception, planes: 80, stats: interceptor },
                    ModelGroup { role: GroupRole::CloseAirSupport, planes: 90, stats: strike },
                    ModelGroup { role: GroupRole::Bomber, planes: 60, stats: AirStats { agility: 8.0, ..strike } },
                    ModelGroup { role: GroupRole::AirSuperiority, planes: 45, stats: AirStats { speed: 620.0, ..fighter } },
                    ModelGroup { role: GroupRole::AirSuperiority, planes: 0, stats: AirStats::NEUTRAL },
                ],
            }
        })
        .collect();
    (sides, defines)
}

#[test]
fn core_air_combat_callbacks_preserve_order_and_stateful_observers() {
    let (sides, defines) = callback_fixture();
    assert_eq!(sides.iter().map(|s| s.owner).collect::<Vec<_>>(), [2, 0, 1]);
    for side in &sides {
        assert_eq!(side.groups.len(), 6);
        assert!(
            side.groups
                .iter()
                .all(|g| [g.stats.attack, g.stats.defence, g.stats.agility, g.stats.speed].iter().all(|v| v.is_finite() && *v > 0.0))
        );
    }
    let mut regression = Vec::new();
    let mut completion_bits = Vec::new();
    for alternating in [false, true] {
        let calls = RefCell::new(Vec::<serde_json::Value>::new());
        let detection_calls = Cell::new(0usize);
        let shared_area_calls = Cell::new(0usize);
        let at_war = |a: u16, b: u16| {
            assert!(a < 3 && b < 3);
            calls.borrow_mut().push(serde_json::json!(["at_war", a, b]));
            (a == 1) != (b == 1)
        };
        let allied = |a: u16, b: u16| {
            assert!(a < 3 && b < 3);
            calls.borrow_mut().push(serde_json::json!(["allied", a, b]));
            a == b || (a != 1 && b != 1)
        };
        let detection = |owner: u16| {
            assert!(owner < 3);
            calls.borrow_mut().push(serde_json::json!(["detection", owner]));
            let index = detection_calls.get();
            detection_calls.set(index + 1);
            if alternating && index.is_multiple_of(2) { 0.55 } else { 0.95 }
        };
        // The existing final callback is reach(owner, enemy), NOT a group/index callback.
        // Keep one stateful observer across the entire settlement; never memoize it.
        let shared_area = |owner: u16, enemy: u16| {
            assert!(owner < 3 && enemy < 3);
            calls.borrow_mut().push(serde_json::json!(["shared_area", owner, enemy]));
            let index = shared_area_calls.get();
            shared_area_calls.set(index + 1);
            if alternating && index.is_multiple_of(2) { 0.4 } else { 0.9 }
        };
        calls.borrow_mut().push(serde_json::json!(["phase", "mission_disruption"]));
        let completion = mission_disruption(&sides, &defines, alternating, at_war, allied, detection);
        assert_eq!(completion.len(), 6, "each side has exactly two strike model groups");
        for (&(owner, group), &factor) in &completion {
            assert!(factor.is_finite() && (0.0..=1.0).contains(&factor));
            let side = sides.iter().find(|s| s.owner == owner).unwrap();
            assert!(matches!(side.groups[group].role, GroupRole::CloseAirSupport | GroupRole::Bomber));
        }
        calls.borrow_mut().push(serde_json::json!(["phase", "settle_groups_one_with_completion"]));
        let losses = settle_groups_one_with_completion(7, 0x1_0000_002b, &sides, at_war, &defines, detection, &completion, shared_area);
        assert_eq!(losses.len(), sides.len());
        for (loss, side) in losses.iter().zip(&sides) {
            assert_eq!(loss.owner, side.owner);
            assert_eq!(loss.losses.len(), side.groups.len());
            assert!(loss.losses.iter().zip(&side.groups).all(|(&lost, group)| lost <= group.planes));
            assert_eq!(loss.losses[5], 0, "the zero-plane group is untouched");
        }
        assert!(losses.iter().flat_map(|r| &r.losses).any(|&lost| lost > 0), "fixture must settle actual nonzero combat losses");
        assert!(detection_calls.get() > 1 && shared_area_calls.get() > 1, "stateful observers must be exercised repeatedly");
        let scenario = if alternating { "alternating" } else { "fixed" };
        completion_bits.push(serde_json::json!({"scenario": scenario, "factors": completion.iter()
            .map(|(&(owner, group), factor)| serde_json::json!([owner, group, format!("{:016x}", factor.to_bits())])).collect::<Vec<_>>()}));
        regression.push(serde_json::json!({"scenario": scenario, "calls": calls.into_inner(), "losses": losses.iter()
            .map(|loss| serde_json::json!({"owner": loss.owner, "groups": loss.losses})).collect::<Vec<_>>()}));
    }
    let audit = serde_json::json!({"schema": 1, "regression": regression, "completion_bits": completion_bits,
        "scope": "Three mixed-model sides, fixed and stateful observers; raw factor bits are diagnostic, not portable golden constants"});
    let golden: serde_json::Value =
        serde_json::from_str(include_str!("air_combat_callback_golden.json")).expect("captured baseline callback golden");
    assert_eq!(golden["schema"], 1);
    assert_eq!(
        audit["regression"], golden["regression"],
        "callback order/arguments and integer losses must match the original Core implementation"
    );
}

#[test]
fn core_projection_preserves_all_parameter_bits() {
    for bits in [0x3f80_1234u32, 0x8000_0000, 0x7fc1_2345, 0x7f80_0000] {
        let d = Defines {
            air_better_agility_damage_reduction: f32::from_bits(bits),
            air_better_speed_damage_increase: f32::from_bits(bits.rotate_left(1) ^ 1),
            air_biggest_agility_diff: f32::from_bits(bits.rotate_left(2) ^ 2),
            air_biggest_speed_diff: f32::from_bits(bits.rotate_left(3) ^ 3),
            air_combat_final_damage_planes: f32::from_bits(bits.rotate_left(4) ^ 4),
            air_combat_final_damage_planes_factor: f32::from_bits(bits.rotate_left(5) ^ 5),
            air_combat_final_damage_scale: f32::from_bits(bits.rotate_left(6) ^ 6),
            air_damage_scale: f32::from_bits(bits.rotate_left(7) ^ 7),
            air_damage_stats_mult: f32::from_bits(bits.rotate_left(8) ^ 8),
            air_disruption_agility_factor: f32::from_bits(bits.rotate_left(9) ^ 9),
            air_disruption_attack_factor: f32::from_bits(bits.rotate_left(10) ^ 10),
            air_disruption_defence_attack_factor: f32::from_bits(bits.rotate_left(11) ^ 11),
            air_disruption_defence_defence_factor: f32::from_bits(bits.rotate_left(12) ^ 12),
            air_disruption_defence_speed_factor: f32::from_bits(bits.rotate_left(13) ^ 13),
            air_disruption_detection_factor: f32::from_bits(bits.rotate_left(14) ^ 14),
            air_disruption_factor: f32::from_bits(bits.rotate_left(15) ^ 15),
            air_disruption_factor_carrier: f32::from_bits(bits.rotate_left(16) ^ 16),
            air_disruption_speed_factor: f32::from_bits(bits.rotate_left(17) ^ 17),
            air_escort_agility_factor: f32::from_bits(bits.rotate_left(18) ^ 18),
            air_escort_attack_factor: f32::from_bits(bits.rotate_left(19) ^ 19),
            air_escort_factor: f32::from_bits(bits.rotate_left(20) ^ 20),
            air_escort_speed_factor: f32::from_bits(bits.rotate_left(21) ^ 21),
            air_hours_delay_after_combat: f32::from_bits(bits.rotate_left(22) ^ 22),
            air_multiplane_cap: f32::from_bits(bits.rotate_left(23) ^ 23),
            air_plane_hp_per_defence: f32::from_bits(bits.rotate_left(24) ^ 24),
            air_top_speed_damage_bonus: f32::from_bits(bits.rotate_left(25) ^ 25),
            air_wing_max_stats_speed: f32::from_bits(bits.rotate_left(26) ^ 26),
            ..Defines::default()
        };
        let projected = rules(&d);
        assert_eq!(
            [
                projected.air_better_agility_damage_reduction.to_bits(),
                projected.air_better_speed_damage_increase.to_bits(),
                projected.air_biggest_agility_diff.to_bits(),
                projected.air_biggest_speed_diff.to_bits(),
                projected.air_combat_final_damage_planes.to_bits(),
                projected.air_combat_final_damage_planes_factor.to_bits(),
                projected.air_combat_final_damage_scale.to_bits(),
                projected.air_damage_scale.to_bits(),
                projected.air_damage_stats_mult.to_bits(),
                projected.air_disruption_agility_factor.to_bits(),
                projected.air_disruption_attack_factor.to_bits(),
                projected.air_disruption_defence_attack_factor.to_bits(),
                projected.air_disruption_defence_defence_factor.to_bits(),
                projected.air_disruption_defence_speed_factor.to_bits(),
                projected.air_disruption_detection_factor.to_bits(),
                projected.air_disruption_factor.to_bits(),
                projected.air_disruption_factor_carrier.to_bits(),
                projected.air_disruption_speed_factor.to_bits(),
                projected.air_escort_agility_factor.to_bits(),
                projected.air_escort_attack_factor.to_bits(),
                projected.air_escort_factor.to_bits(),
                projected.air_escort_speed_factor.to_bits(),
                projected.air_hours_delay_after_combat.to_bits(),
                projected.air_multiplane_cap.to_bits(),
                projected.air_plane_hp_per_defence.to_bits(),
                projected.air_top_speed_damage_bonus.to_bits(),
                projected.air_wing_max_stats_speed.to_bits()
            ],
            [
                d.air_better_agility_damage_reduction.to_bits(),
                d.air_better_speed_damage_increase.to_bits(),
                d.air_biggest_agility_diff.to_bits(),
                d.air_biggest_speed_diff.to_bits(),
                d.air_combat_final_damage_planes.to_bits(),
                d.air_combat_final_damage_planes_factor.to_bits(),
                d.air_combat_final_damage_scale.to_bits(),
                d.air_damage_scale.to_bits(),
                d.air_damage_stats_mult.to_bits(),
                d.air_disruption_agility_factor.to_bits(),
                d.air_disruption_attack_factor.to_bits(),
                d.air_disruption_defence_attack_factor.to_bits(),
                d.air_disruption_defence_defence_factor.to_bits(),
                d.air_disruption_defence_speed_factor.to_bits(),
                d.air_disruption_detection_factor.to_bits(),
                d.air_disruption_factor.to_bits(),
                d.air_disruption_factor_carrier.to_bits(),
                d.air_disruption_speed_factor.to_bits(),
                d.air_escort_agility_factor.to_bits(),
                d.air_escort_attack_factor.to_bits(),
                d.air_escort_factor.to_bits(),
                d.air_escort_speed_factor.to_bits(),
                d.air_hours_delay_after_combat.to_bits(),
                d.air_multiplane_cap.to_bits(),
                d.air_plane_hp_per_defence.to_bits(),
                d.air_top_speed_damage_bonus.to_bits(),
                d.air_wing_max_stats_speed.to_bits()
            ]
        );
    }
    let d = Defines::default();
    let projected = rules(&d);
    let expected = aoww_air_combat::test_support::default_rules();
    assert_eq!(
        [
            projected.air_better_agility_damage_reduction.to_bits(),
            projected.air_better_speed_damage_increase.to_bits(),
            projected.air_biggest_agility_diff.to_bits(),
            projected.air_biggest_speed_diff.to_bits(),
            projected.air_combat_final_damage_planes.to_bits(),
            projected.air_combat_final_damage_planes_factor.to_bits(),
            projected.air_combat_final_damage_scale.to_bits(),
            projected.air_damage_scale.to_bits(),
            projected.air_damage_stats_mult.to_bits(),
            projected.air_disruption_agility_factor.to_bits(),
            projected.air_disruption_attack_factor.to_bits(),
            projected.air_disruption_defence_attack_factor.to_bits(),
            projected.air_disruption_defence_defence_factor.to_bits(),
            projected.air_disruption_defence_speed_factor.to_bits(),
            projected.air_disruption_detection_factor.to_bits(),
            projected.air_disruption_factor.to_bits(),
            projected.air_disruption_factor_carrier.to_bits(),
            projected.air_disruption_speed_factor.to_bits(),
            projected.air_escort_agility_factor.to_bits(),
            projected.air_escort_attack_factor.to_bits(),
            projected.air_escort_factor.to_bits(),
            projected.air_escort_speed_factor.to_bits(),
            projected.air_hours_delay_after_combat.to_bits(),
            projected.air_multiplane_cap.to_bits(),
            projected.air_plane_hp_per_defence.to_bits(),
            projected.air_top_speed_damage_bonus.to_bits(),
            projected.air_wing_max_stats_speed.to_bits()
        ],
        [
            expected.air_better_agility_damage_reduction.to_bits(),
            expected.air_better_speed_damage_increase.to_bits(),
            expected.air_biggest_agility_diff.to_bits(),
            expected.air_biggest_speed_diff.to_bits(),
            expected.air_combat_final_damage_planes.to_bits(),
            expected.air_combat_final_damage_planes_factor.to_bits(),
            expected.air_combat_final_damage_scale.to_bits(),
            expected.air_damage_scale.to_bits(),
            expected.air_damage_stats_mult.to_bits(),
            expected.air_disruption_agility_factor.to_bits(),
            expected.air_disruption_attack_factor.to_bits(),
            expected.air_disruption_defence_attack_factor.to_bits(),
            expected.air_disruption_defence_defence_factor.to_bits(),
            expected.air_disruption_defence_speed_factor.to_bits(),
            expected.air_disruption_detection_factor.to_bits(),
            expected.air_disruption_factor.to_bits(),
            expected.air_disruption_factor_carrier.to_bits(),
            expected.air_disruption_speed_factor.to_bits(),
            expected.air_escort_agility_factor.to_bits(),
            expected.air_escort_attack_factor.to_bits(),
            expected.air_escort_factor.to_bits(),
            expected.air_escort_speed_factor.to_bits(),
            expected.air_hours_delay_after_combat.to_bits(),
            expected.air_multiplane_cap.to_bits(),
            expected.air_plane_hp_per_defence.to_bits(),
            expected.air_top_speed_damage_bonus.to_bits(),
            expected.air_wing_max_stats_speed.to_bits()
        ],
        "leaf test fixture must match the data-owned default policy"
    );
}

#[test]
fn core_air_stats_reexport_is_the_same_canonical_type() {
    let leaf: aoww_air_combat::AirStats = crate::aircraft_data::AirStats::NEUTRAL;
    let core: crate::aircraft_data::AirStats = leaf;
    assert_eq!([core.attack, core.defence, core.agility, core.speed], [1.0; 4]);
}
