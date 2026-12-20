//! Pure air-combat settlement regressions migrated without algorithm/assertion changes.
use crate::Rules as Defines;
use crate::test_support::default_rules;
use crate::*;

/// 1936 fixed fighter / CAS / strategic bomber of the game files
/// (`fighter_equipment_1`, `CAS_equipment_1`, `strat_bomber_equipment_1`).
const FIGHTER_36: AirStats = AirStats { attack: 18.0, defence: 10.0, agility: 50.0, speed: 500.0 };
const CAS_36: AirStats = AirStats { attack: 6.0, defence: 14.0, agility: 35.0, speed: 390.0 };
const BOMBER_36: AirStats = AirStats { attack: 50.0, defence: 25.0, agility: 5.0, speed: 400.0 };
/// `air_plane_hp_per_defence`: damage points that destroy a plane per point of defence (the wiki's
/// "damage · 0.01 / air defense").
const HP: f64 = 100.0;
/// A 500 km/h fighter on a 400 km/h bomber: 1 + relative 0.65 × (500/400 − 1) + absolute
/// 0.025 × 500/100 (the wiki's two speed bonuses, added).
const FIGHTER_ON_BOMBER: f64 = 1.0 + 0.65 * 0.25 + 0.025 * 5.0;

fn force(owner: u16, fighters_as: u32, fighters_int: u32, cas: u32, bombers: u32) -> Force {
    Force { owner, fighters_as, fighters_int, cas, bombers, stats: [FIGHTER_36, CAS_36, BOMBER_36] }
}

fn d() -> Defines {
    default_rules()
}

// The final-damage cap is an engine rule (docs/air.md#cas-loss-model); these tests lock the
// rule and its accounting.
#[test]
fn final_damage_boundary_expectations_keep_fractional_work() {
    let rules = d();
    for n in [0, 10, 49, 50, 51, 100] {
        let ratio = if n == 0 { 0.0 } else { (n as f64 / 50.0).min(1.0) };
        let expected =
            n as f64 * rules.air_combat_final_damage_scale as f64 * ratio.powf(rules.air_combat_final_damage_planes_factor as f64);
        near(final_damage_expected(1000.0, n, 0.0, 1.0, &rules), expected, 1e-10);
        assert_eq!(final_damage_expected(0.0, n, 0.0, 1.0, &rules), 0.0);
        if n > 0 {
            assert_eq!(final_damage_expected(2.0, n, 0.01, 1.0, &rules), 2.0);
            assert_eq!(final_damage_expected(2.0, n, 1.0, 1.0, &rules), 2.0);
        }
    }
    let mut custom = rules;
    custom.air_combat_final_damage_scale = 0.125;
    custom.air_combat_final_damage_planes_factor = 1.0;
    assert_eq!(final_damage_expected(5.0, 10, 0.0, 1.0, &custom), 0.25);
    custom.air_combat_final_damage_planes = 0.0;
    assert_eq!(final_damage_expected(5.0, 10, 0.0, 1.0, &custom), 1.25);
}

fn provisional_final_fixture(n: u32, attack: f32) -> (Vec<SideGroups>, Defines) {
    let mut rules = d();
    rules.air_disruption_factor = 100.0;
    rules.air_disruption_factor_carrier = 100.0;
    let target = AirStats { attack: 0.0, defence: 1.0, agility: 0.0, speed: 0.0 };
    (
        vec![
            side(0, vec![group(GroupRole::Bomber, n, target)]),
            side(1, vec![group(GroupRole::Interception, 1000, AirStats { attack, ..target })]),
        ],
        rules,
    )
}

#[test]
fn final_damage_caps_group_and_legacy_losses_before_stochastic_rounding() {
    for n in [0, 10, 49, 50, 51, 100] {
        let (sides, rules) = provisional_final_fixture(n, 10000.0);
        let completion = mission_disruption(&sides, &rules, false, |a, b| a != b, |a, b| a == b, |_| 1.0);
        if n > 0 {
            assert_eq!(completion[&(0, 0)], 0.0);
        }
        let cap = final_damage_expected(1e9, n, 0.0, 1.0, &rules);
        let hour = (0..1000).find(|&h| (cap + dither_hour(h, 3, 0, 3)).floor() > cap.floor()).unwrap_or(0);
        let expected = (cap + dither_hour(hour, 3, 0, 3)).floor().min(n as f64) as u32;
        let losses = settle_groups_one_with_completion(3, hour, &sides, |a, b| a != b, &rules, |_| 1.0, &completion, |_, _| 1.0);
        assert_eq!(losses.iter().find(|l| l.owner == 0).unwrap().losses[0], expected);
        if n == 10 {
            assert_eq!(expected, 1, "a sub-plane cap must sometimes round up rather than always vanish");
        }
        let forces = [
            Force { owner: 0, fighters_as: 0, fighters_int: 0, cas: 0, bombers: n, stats: [sides[0].groups[0].stats; 3] },
            Force { owner: 1, fighters_as: 0, fighters_int: 1000, cas: 0, bombers: 0, stats: [sides[1].groups[0].stats; 3] },
        ];
        let force_completion = std::collections::BTreeMap::from([((0, 3), 0.0)]);
        let old = settle_one_with_completion(3, hour, &forces, |a, b| a != b, &rules, |_| 1.0, &force_completion, |_, _| 1.0);
        assert_eq!(old.iter().find(|l| l.owner == 0).map_or(0, |l| l.bombers), expected);
        // An explicitly non-disrupted or missing completion does not enable the cap.
        let clear = std::collections::BTreeMap::from([((0, 0), 0.5)]);
        let ordinary = settle_groups_one_with_completion(3, hour, &sides, |a, b| a != b, &rules, |_| 1.0, &clear, |_, _| 1.0);
        assert_eq!(ordinary.iter().find(|l| l.owner == 0).unwrap().losses[0], n);
        assert_eq!(
            ordinary,
            settle_groups_one_with_completion(3, hour, &sides, |a, b| a != b, &rules, |_| 1.0, &Default::default(), |_, _| 1.0)
        );
    }
}

#[test]
fn final_damage_disruption_alone_never_creates_kills() {
    let (sides, rules) = provisional_final_fixture(100, 0.0);
    for carrier in [false, true] {
        let completion = mission_disruption(&sides, &rules, carrier, |a, b| a != b, |a, b| a == b, |_| 1.0);
        assert_eq!(completion[&(0, 0)], 0.0);
        let losses = settle_groups_one_with_completion(3, 12, &sides, |a, b| a != b, &rules, |_| 1.0, &completion, |_, _| 1.0);
        assert!(losses.iter().all(|l| l.losses.iter().all(|&n| n == 0)));
    }
}

#[test]
fn final_damage_group_reordering_preserves_snapshot_and_losses() {
    let (mut sides, rules) = provisional_final_fixture(49, 10000.0);
    let target_stats = sides[0].groups[0].stats;
    sides[0].groups.push(group(GroupRole::CloseAirSupport, 51, target_stats));
    let run = |s: &[SideGroups]| {
        let completion = mission_disruption(s, &rules, true, |a, b| a != b, |a, b| a == b, |_| 1.0);
        let losses = settle_groups_one_with_completion(3, 123, s, |a, b| a != b, &rules, |_| 1.0, &completion, |_, _| 1.0);
        losses
            .into_iter()
            .flat_map(|loss| {
                let side = s.iter().find(|side| side.owner == loss.owner).unwrap();
                side.groups.iter().zip(loss.losses).map(move |(g, n)| ((loss.owner, g.planes), n))
            })
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    let expected = run(&sides);
    sides.reverse();
    for s in &mut sides {
        s.groups.reverse();
    }
    assert_eq!(run(&sides), expected);
}

#[test]
fn final_damage_daily_window_scales_expectation_once() {
    let (sides, mut rules) = provisional_final_fixture(100, 10000.0);
    rules.air_combat_final_damage_scale = 0.02;
    rules.air_hours_delay_after_combat = 4.0;
    let completion = mission_disruption(&sides, &rules, false, |a, b| a != b, |a, b| a == b, |_| 1.0);
    let per = final_damage_expected(1e9, 100, 0.0, 1.0, &rules);
    let combats = 24.0 / (2.0f64 * rules.air_hours_delay_after_combat as f64).max(1.0);
    assert_eq!(final_damage_expected(1e9, 100, 0.0, combats, &rules), per * combats);
    let daily = settle_groups_with_completion(3, 17, &sides, |a, b| a != b, &rules, |_| 1.0, &completion, |_, _| 1.0);
    assert_eq!(daily.iter().find(|l| l.owner == 0).unwrap().losses[0], (per * combats + dither(17, 3, 0, 3)).floor() as u32);
    for hour in [0, 8, 16] {
        let hourly = settle_groups_one_with_completion(3, hour, &sides, |a, b| a != b, &rules, |_| 1.0, &completion, |_, _| 1.0);
        assert_eq!(hourly.iter().find(|l| l.owner == 0).unwrap().losses[0], (per + dither_hour(hour, 3, 0, 3)).floor() as u32);
    }
}

/// Average planes lost per day by `owner` over `days` days of the same fight
/// (the dither makes single days integers; the mean is the continuous value).
fn mean_losses(forces: &[Force], owner: u16, days: u32, pick: fn(&Losses) -> u32) -> f64 {
    let mut sum = 0u64;
    for day in 0..days {
        for l in settle(3, day, forces, |_, _| true, &d()).iter().filter(|l| l.owner == owner) {
            sum += pick(l) as u64;
        }
    }
    sum as f64 / days as f64
}

fn near(got: f64, want: f64, tolerance: f64) {
    assert!((got - want).abs() <= tolerance, "got {got}, expected {want} ± {tolerance}");
}

#[test]
fn air_combat_sortie_planes_scale_with_efficiency_and_round_down() {
    assert_eq!(sortie_planes(1000, 100), 1000);
    assert_eq!(sortie_planes(1000, 10), 100);
    assert_eq!(sortie_planes(100, 5), 5, "the 5% floor still flies a twentieth");
    assert_eq!(sortie_planes(1, 99), 0, "less than one plane does not sortie");
    assert_eq!(sortie_planes(0, 100), 0);
    assert_eq!(sortie_planes(u32::MAX, 100), u32::MAX, "no overflow");
}

#[test]
fn air_combat_equal_fighter_wings_lose_the_hand_computed_share() {
    // 200 v 200 fighters (18 attack, 10 defence, equal agility and speed):
    // damage 200 * 18 * 0.2 * 3 combats = 2160; a plane absorbs 10 * 100 = 1000; 2.16 planes lost.
    let forces = [force(0, 200, 0, 0, 0), force(1, 200, 0, 0, 0)];
    let one = settle(3, 5, &forces, |_, _| true, &d());
    assert_eq!(one.len(), 2);
    for l in &one {
        assert!(l.fighters == 2 || l.fighters == 3, "{l:?}");
        assert_eq!((l.cas, l.bombers), (0, 0));
    }
    // The dither is unbiased: the mean over many days is the continuous 2.16.
    near(mean_losses(&forces, 0, 4000, |l| l.fighters), 2160.0 / (10.0 * HP), 0.06);
    near(mean_losses(&forces, 1, 4000, |l| l.fighters), 2160.0 / (10.0 * HP), 0.06);
}

#[test]
fn air_combat_input_order_gives_no_first_mover_advantage() {
    let forward = [force(0, 150, 50, 40, 30), force(1, 100, 100, 0, 60), force(2, 10, 0, 0, 0)];
    let reversed = [forward[2], forward[1], forward[0]];
    let at_war = |a: u16, b: u16| a != b;
    for day in 0..50 {
        let mut a = settle(1, day, &forward, at_war, &d());
        let mut b = settle(1, day, &reversed, at_war, &d());
        a.sort_by_key(|l| l.owner);
        b.sort_by_key(|l| l.owner);
        assert_eq!(a, b, "day {day}");
    }
}

#[test]
fn air_combat_only_enemies_with_fighters_in_the_fight_take_losses() {
    // No war: nothing happens. Bombers against bombers: no fighters, no combat.
    let forces = [force(0, 100, 0, 0, 0), force(1, 100, 0, 0, 0)];
    assert!(settle(1, 0, &forces, |_, _| false, &d()).is_empty());
    let strike = [force(0, 0, 0, 50, 50), force(1, 0, 0, 50, 50)];
    assert!(settle(1, 0, &strike, |_, _| true, &d()).is_empty());
    // An ally (not at war with anybody) beside a fight is untouched.
    let three = [force(0, 100, 0, 0, 0), force(1, 100, 0, 0, 0), force(2, 100, 0, 0, 0)];
    let war = |a: u16, b: u16| (a, b) == (0, 1) || (a, b) == (1, 0);
    let out = settle(1, 4, &three, war, &d());
    assert!(out.iter().all(|l| l.owner != 2), "{out:?}");
    assert!(!out.is_empty());
    // No fighters on one side only: its strike planes shoot back at the enemy fighters.
    let one_sided = [force(0, 0, 0, 0, 100), force(1, 100, 0, 0, 0)];
    // The fighters' 0.56 bombers a day show within a few days of dither.
    assert!((0..10).any(|day| settle(1, day, &one_sided, |_, _| true, &d()).iter().any(|l| l.owner == 0 && l.bombers > 0)));
}

#[test]
fn air_combat_bomber_losses_match_the_hand_computation_without_escort() {
    // 200 interceptors (18/10/50/500) against 100 bombers (50/25/5/400), no escort:
    // attack 200 * 18 * 0.2 * 3 = 2160; speed 500 v 400 -> 1 + 0.25 * 0.65 + 0.025 * 5 = 1.2875;
    // agility of the bomber (5) is below the fighter's: no reduction; a bomber absorbs 25 * 100 = 2500.
    // 2160 * 1.2875 / 2500 = 1.112 bombers a day.
    let forces = [force(0, 0, 200, 0, 0), force(1, 0, 0, 0, 100)];
    near(mean_losses(&forces, 1, 4000, |l| l.bombers), 2160.0 * FIGHTER_ON_BOMBER / (25.0 * HP), 0.05);
    // The bombers' agility is so low against 50 that their guns do no damage at all
    // (reduction (min(10, 4) - 1) * 0.45 = 1.35 -> floored at zero).
    assert_eq!(mean_losses(&forces, 0, 200, |l| l.fighters), 0.0);
}

#[test]
fn air_combat_escorts_reduce_bomber_losses_and_take_the_risk_themselves() {
    let enemy = force(0, 0, 200, 0, 0);
    let bombers = |escorts: u32| [enemy, force(1, escorts, 0, 0, 100)];
    let days = 4000;
    let bomber_loss = |e: u32| mean_losses(&bombers(e), 1, days, |l| l.bombers);
    let escort_loss = |e: u32| mean_losses(&bombers(e), 1, days, |l| l.fighters);
    // One escort covers ESCORT_FACTOR (2) strike planes: 50 escorts cover 100 bombers fully.
    near(bomber_loss(0), 2160.0 * FIGHTER_ON_BOMBER / (25.0 * HP), 0.05);
    // 25 escorts: cover 0.5 -> weights [0, 25 + 50, 0, 50] of 125 total; the bomber share of fire is 50/125.
    // Hand value: 2160 * 1.2875 * (50/125) / 2500 = 0.445 (cap: 3 * 125 / 200 = 1.875 -> 1).
    near(bomber_loss(25), 2160.0 * FIGHTER_ON_BOMBER * (50.0 / 125.0) / (25.0 * HP), 0.04);
    near(bomber_loss(50), 0.0, 1e-9);
    assert_eq!(bomber_loss(200), 0.0, "more escorts than needed add no cover");
    // Full cover: every shot goes to the 50 escorts: 2160 / (10 * 100) = 2.16 lost.
    near(escort_loss(50), 2160.0 / (10.0 * HP), 0.06);
    assert!(escort_loss(25) > 0.0, "partial cover exposes the escorts too");
    // Monotone: more cover, fewer bomber losses; more exposure for the escorts.
    assert!(bomber_loss(0) > bomber_loss(10) && bomber_loss(10) > bomber_loss(25) && bomber_loss(25) > bomber_loss(50));
}

#[test]
fn air_combat_interceptors_do_not_escort_and_fire_is_not_counted_twice() {
    let enemy = force(0, 0, 200, 0, 0);
    // The same fighters on interception give the bombers no cover.
    let int = [enemy, force(1, 0, 50, 0, 100)];
    let asu = [enemy, force(1, 50, 0, 0, 100)];
    // 50 interceptors and 100 bombers share the enemy's fire: the bombers take 100/150 of it.
    near(mean_losses(&int, 1, 4000, |l| l.bombers), 2160.0 * FIGHTER_ON_BOMBER * (100.0 / 150.0) / (25.0 * HP), 0.05);
    near(mean_losses(&asu, 1, 3000, |l| l.bombers), 0.0, 1e-9);
    // Firepower of one side is spread over its targets, never multiplied: the escorted side's
    // 50 fighters (18 attack) can fire 50 * 18 * 0.2 * 3 = 540 damage in all, against a 10-defence
    // fighter (x100): at most 0.54 planes, whoever the escorts shoot at.
    near(mean_losses(&asu, 0, 4000, |l| l.fighters), 540.0 / (10.0 * HP), 0.04);
    // Fighters hit in proportion to every target group: free fighters and CAS share the same fire.
    let mixed = [enemy, force(1, 40, 40, 40, 40)];
    let total: f64 =
        [|l: &Losses| l.fighters, |l: &Losses| l.cas, |l: &Losses| l.bombers].iter().map(|p| mean_losses(&mixed, 1, 3000, *p)).sum();
    assert!(total > 0.0 && total < 20.0, "{total}");
}

#[test]
fn air_combat_each_attribute_moves_losses_in_the_defined_direction() {
    let base = |att: AirStats, tgt: AirStats| {
        let mut a = force(0, 100, 0, 0, 0);
        a.stats[FIGHTER] = att;
        let mut b = force(1, 100, 0, 0, 0);
        b.stats[FIGHTER] = tgt;
        mean_losses(&[a, b], 1, 2000, |l| l.fighters)
    };
    let f = FIGHTER_36;
    let reference = base(f, f);
    near(reference, 100.0 * 18.0 * 0.2 * 3.0 / (10.0 * HP), 0.05);
    // Attack: more attack, more losses for the target; none at zero.
    assert!(base(AirStats { attack: 36.0, ..f }, f) > reference * 1.9);
    assert_eq!(base(AirStats { attack: 0.0, ..f }, f), 0.0);
    // Defence: a tougher target loses less (inverse to its defence).
    near(base(f, AirStats { defence: 20.0, ..f }), reference / 2.0, 0.05);
    // Speed: a faster attacker deals more, linearly up to BIGGEST_SPEED_FACTOR_DIFF (3.5), then no further.
    let s2 = base(AirStats { speed: 1000.0, ..f }, f); // ratio 2 -> 1 + 1 * 0.65
    near(s2, reference * 1.85, 0.08); // + absolute 0.025 × 800 / 100
    let s_cap = base(AirStats { speed: 5000.0, ..f }, f); // ratio 10, capped at 2.5 over -> 1 + 2.5 * 0.65 = 2.625
    near(s_cap, reference * 2.825, 0.12); // + absolute 0.025 × 800 / 100
    assert_eq!(base(AirStats { speed: 5001.0, ..f }, f), s_cap, "the cap is a cap");
    // A slower attacker gets no penalty from speed alone.
    near(base(AirStats { speed: 100.0, ..f }, f), reference, 0.08);
    // Agility: a more agile target takes less: ratio 2 -> 1 - 1 * 0.45 = 0.55.
    near(base(f, AirStats { agility: 100.0, ..f }), reference * 0.55, 0.08);
    // At or beyond the cap (ratio >= 4) the reduction is 1.35: no damage.
    assert_eq!(base(f, AirStats { agility: 200.0, ..f }), 0.0);
    assert_eq!(base(f, AirStats { agility: 2000.0, ..f }), 0.0);
    // A more agile attacker is not rewarded by agility.
    near(base(AirStats { agility: 200.0, ..f }, f), reference, 0.08);
}

#[test]
fn air_combat_top_speed_bonus_uses_the_loaded_define_only_with_speed_advantage() {
    let mut d = default_rules();
    let target = AirStats { speed: 400.0, ..FIGHTER_36 };
    let fast = AirStats { speed: 800.0, ..FIGHTER_36 };
    let slow = AirStats { speed: 300.0, ..FIGHTER_36 };
    d.air_top_speed_damage_bonus = 0.0;
    let without = damage_factor(&fast, &target, &d);
    d.air_top_speed_damage_bonus = 0.025;
    let with = damage_factor(&fast, &target, &d);
    near(with - without, 0.025 * 8.0, 1e-6);
    d.air_wing_max_stats_speed = 560.0;
    near(with - damage_factor(&fast, &target, &d), 0.025 * (8.0 - 5.6), 1e-6);
    let slow_with = damage_factor(&slow, &target, &d);
    d.air_top_speed_damage_bonus = 0.0;
    near(damage_factor(&slow, &target, &d), slow_with, 1e-12);
}

#[test]
fn air_combat_overwhelming_attackers_are_capped_and_losses_never_exceed_planes() {
    // The cap of 3 attackers per detected enemy plane means 100000 attackers
    // against 10 count as 30, giving 30 * 18 * 0.2 * 3 / 1000 = 0.324 losses, not thousands.
    let huge = [force(0, 100_000, 0, 0, 0), force(1, 10, 0, 0, 0)];
    near(mean_losses(&huge, 1, 4000, |l| l.fighters), 324.0 / (10.0 * HP), 0.05);
    // One plane left can lose at most itself, and the extremes do not overflow.
    for day in 0..100 {
        let out = settle(2, day, &[force(0, u32::MAX / 2, 0, 0, 0), force(1, 1, 0, 0, 1)], |_, _| true, &d());
        for l in out.iter().filter(|l| l.owner == 1) {
            assert!(l.fighters <= 1 && l.bombers <= 1, "{l:?}");
        }
    }
    let extreme = settle(2, 0, &[force(0, u32::MAX, u32::MAX, 0, 0), force(1, u32::MAX, 0, u32::MAX, 0)], |_, _| true, &d());
    assert!(extreme.iter().all(|l| l.fighters < u32::MAX && l.cas < u32::MAX));
}

#[test]
fn air_combat_a_tiny_fight_does_not_force_a_loss_every_day() {
    // 3 v 3 fighters: 3 * 18 * 0.2 * 3 / 1000 = 0.0324 planes a day.
    let tiny = [force(0, 3, 0, 0, 0), force(1, 3, 0, 0, 0)];
    let days = 5000;
    let mut losing_days = 0;
    let mut planes = 0;
    for day in 0..days {
        let out = settle(0, day, &tiny, |_, _| true, &d());
        let lost: u32 = out.iter().filter(|l| l.owner == 1).map(|l| l.fighters).sum();
        losing_days += (lost > 0) as u32;
        planes += lost;
    }
    assert!(losing_days < days / 4, "{losing_days} losing days of {days}");
    near(planes as f64 / days as f64, 0.0324, 0.015);
}

#[test]
fn air_combat_a_force_facing_two_enemies_splits_its_fire_by_their_size() {
    // X (owner 0) has 300 fighters; Y (1) has 100 and Z (2) has 200; Y and Z are not at war with each other.
    // X aims 1/3 of its fire at Y and 2/3 at Z (their share of the 300 planes it faces); the cap of 3 shooters per
    // enemy plane does not bind. Each enemy shoots all its planes at X.
    // Y: 300 * (1/3) * 18 * 0.6 / 1000 = 1.08; Z: 300 * (2/3) * 18 * 0.6 / 1000 = 2.16; X: (100 + 200) * 18 * 0.6 / 1000 = 3.24.
    let forces = [force(0, 300, 0, 0, 0), force(1, 100, 0, 0, 0), force(2, 200, 0, 0, 0)];
    let war = |a: u16, b: u16| a != b && (a == 0 || b == 0);
    let mean = |owner: u16| {
        let days = 4000;
        let sum: u64 = (0..days)
            .map(|day| settle(0, day, &forces, war, &d()).iter().filter(|l| l.owner == owner).map(|l| l.fighters as u64).sum::<u64>())
            .sum();
        sum as f64 / days as f64
    };
    near(mean(1), 1.08, 0.06);
    near(mean(2), 2.16, 0.08);
    near(mean(0), 3.24, 0.1);
}

// ----- the generalized per-model settlement -------------------------------------------

fn group(role: GroupRole, planes: u32, stats: AirStats) -> ModelGroup {
    ModelGroup { role, planes, stats }
}

fn side(owner: u16, groups: Vec<ModelGroup>) -> SideGroups {
    SideGroups { owner, groups }
}

/// Mean planes lost per day by `owner` over `days` days, settled per model.
fn mean_group_losses(sides: &[SideGroups], owner: u16, days: u32) -> f64 {
    let mut sum = 0u64;
    for day in 0..days {
        for l in settle_groups(3, day, sides, |_, _| true, &d()) {
            if l.owner == owner {
                sum += l.losses.iter().map(|&x| x as u64).sum::<u64>();
            }
        }
    }
    sum as f64 / days as f64
}

/// The degenerate case of the generalized settlement — one group per role
/// with the representative stats — flies the same continuous battle as the
/// aggregate `settle` (flooring is per group, so single-day integers may
/// differ by a plane; the means over many days may not).
#[test]
fn air_combat_settle_groups_with_one_group_per_role_matches_settle() {
    for (as_p, int_p, cas_p, bom_p) in [(200u32, 0u32, 0u32, 0u32), (150, 50, 40, 30), (0, 200, 0, 100), (40, 40, 40, 40)] {
        let forces = [force(0, as_p, int_p, cas_p, bom_p), force(1, 100, 100, 50, 50)];
        let sides = [
            side(
                0,
                vec![
                    group(GroupRole::AirSuperiority, as_p, FIGHTER_36),
                    group(GroupRole::Interception, int_p, FIGHTER_36),
                    group(GroupRole::CloseAirSupport, cas_p, CAS_36),
                    group(GroupRole::Bomber, bom_p, BOMBER_36),
                ],
            ),
            side(
                1,
                vec![
                    group(GroupRole::AirSuperiority, 100, FIGHTER_36),
                    group(GroupRole::Interception, 100, FIGHTER_36),
                    group(GroupRole::CloseAirSupport, 50, CAS_36),
                    group(GroupRole::Bomber, 50, BOMBER_36),
                ],
            ),
        ];
        for owner in [0u16, 1u16] {
            let old = mean_losses(&forces, owner, 3000, |l| l.fighters + l.cas + l.bombers);
            let new = mean_group_losses(&sides, owner, 3000);
            near(new, old, 0.05f64.max(old * 0.02));
        }
    }
}

/// Two fighter models of different agility do not merge into one averaged
/// model: each group's damage is computed with its own attributes against
/// each target's, so the non-linear agility factor is applied per model.
#[test]
fn air_combat_settle_groups_keeps_each_models_attributes_instead_of_averaging() {
    // Side X: 100 agile-10 fighters + 100 agile-40 fighters; side Y: 200
    // agile-80 fighters. All attack 18, defence 10, speed 500.
    let weak = AirStats { attack: 18.0, defence: 10.0, agility: 10.0, speed: 500.0 };
    let strong = AirStats { attack: 18.0, defence: 10.0, agility: 40.0, speed: 500.0 };
    let target = AirStats { attack: 18.0, defence: 10.0, agility: 80.0, speed: 500.0 };
    let sides = [
        side(0, vec![group(GroupRole::AirSuperiority, 100, weak), group(GroupRole::AirSuperiority, 100, strong)]),
        side(1, vec![group(GroupRole::AirSuperiority, 200, target)]),
    ];
    // agility_factor against 80: agility 10 → capped reduction, no damage at
    // all; agility 40 → ratio 2, factor 0.55. Only the agile model shoots:
    // 100 × 18 × 0.2 × 3 × 0.55 / 1000 = 0.594 planes a day.
    near(mean_group_losses(&sides, 1, 4000), 1080.0 * 0.55 / (10.0 * HP), 0.03);
    // The averaged model of the same side (agility 25) would fight at factor
    // 1 − 2.2 × 0.45 = 0.01 — thirty times less. The per-model battle is far
    // from the averaged one, which is the point of settling per model.
    let averaged = [side(0, vec![group(GroupRole::AirSuperiority, 200, AirStats { agility: 25.0, ..weak })]), sides[1].clone()];
    let flat = mean_group_losses(&averaged, 1, 4000);
    assert!(flat < 0.594 / 10.0, "the averaged model loses {flat} a day, the per-model battle 0.594");

    // The target's fire is spread over the attacker's groups by size and hits
    // each group's own defence: 2160 damage split 50/50 over two 10-defence
    // groups of 100 → 1.08 planes a day per group, 2.16 together.
    let mut per_group = [0f64; 2];
    for day in 0..3000 {
        for l in settle_groups(3, day, &sides, |_, _| true, &d()) {
            if l.owner == 0 {
                for (i, &lost) in l.losses.iter().enumerate() {
                    per_group[i] += lost as f64;
                }
            }
        }
    }
    near(per_group[0] / 3000.0, 1.08, 0.04);
    near(per_group[1] / 3000.0, 1.08, 0.04);
}

/// Losses stay within the groups that flew, the input order changes nothing,
/// and extreme counts neither overflow nor invent planes.
#[test]
fn air_combat_settle_groups_is_order_independent_and_clamped_to_the_groups() {
    let forward = [
        side(
            0,
            vec![
                group(GroupRole::AirSuperiority, 150, FIGHTER_36),
                group(GroupRole::Interception, 50, FIGHTER_36),
                group(GroupRole::Bomber, 30, BOMBER_36),
            ],
        ),
        side(1, vec![group(GroupRole::AirSuperiority, 100, FIGHTER_36), group(GroupRole::Bomber, 60, BOMBER_36)]),
    ];
    let mut reversed = forward.clone();
    reversed.reverse();
    let at_war = |a: u16, b: u16| a != b;
    for day in 0..50 {
        let mut a = settle_groups(1, day, &forward, at_war, &d());
        let mut b = settle_groups(1, day, &reversed, at_war, &d());
        a.sort_by_key(|l| l.owner);
        b.sort_by_key(|l| l.owner);
        assert_eq!(a, b, "day {day}");
        for l in &a {
            let sent: u32 = forward.iter().find(|s| s.owner == l.owner).unwrap().groups.iter().map(|g| g.planes).sum();
            assert!(l.losses.iter().map(|&x| x as u64).sum::<u64>() <= sent as u64, "{l:?}");
        }
    }
    // Extremes clamp: a huge side against one plane loses at most that plane,
    // and nobody loses more planes than they sent.
    let huge = [
        side(0, vec![group(GroupRole::AirSuperiority, u32::MAX / 2, FIGHTER_36)]),
        side(1, vec![group(GroupRole::AirSuperiority, 1, FIGHTER_36)]),
    ];
    for day in 0..100 {
        for l in settle_groups(2, day, &huge, |_, _| true, &d()) {
            let cap = if l.owner == 1 { 1 } else { u32::MAX / 2 };
            assert!(l.losses.iter().all(|&x| x <= cap), "{l:?}");
        }
    }
}

/// Escort duty is drawn from the air-superiority groups in input order until
/// the requirement is filled; fully covered bombers take no fire at all.
#[test]
fn air_combat_settle_groups_escorts_are_drawn_from_air_superiority_groups_in_order() {
    let enemy = side(0, vec![group(GroupRole::AirSuperiority, 200, FIGHTER_36)]);
    // Two AS groups of 60 + 60 and 100 bombers: 50 escorts are needed and all
    // are drawn from the first group (60 available), covering all bombers.
    let raid = [
        enemy,
        side(
            1,
            vec![
                group(GroupRole::AirSuperiority, 60, FIGHTER_36),
                group(GroupRole::AirSuperiority, 60, FIGHTER_36),
                group(GroupRole::Bomber, 100, BOMBER_36),
            ],
        ),
    ];
    let losses = settle_groups(1, 3, &raid, |_, _| true, &d());
    let x = losses.iter().find(|l| l.owner == 1).unwrap();
    assert_eq!(x.losses[2], 0, "100 bombers under 50 escorts (cover 1.0) lose nothing");
    // The free weights are 70 (10 + 60) and the escort bucket is 150 (50
    // escorts carrying the covered 100 bombers' share) of 220 total, so the
    // side loses 2160 / 1000 = 2.16 planes a day in all, and the escorts' group
    // (which also carries the covered fire) loses more than the second one.
    let mut total = 0u64;
    let mut first = 0u64;
    let mut second = 0u64;
    for day in 0..3000 {
        let losses = settle_groups(1, day, &raid, |_, _| true, &d());
        let x = losses.iter().find(|l| l.owner == 1).unwrap();
        total += x.losses.iter().map(|&x| x as u64).sum::<u64>();
        first += x.losses[0] as u64;
        second += x.losses[1] as u64;
    }
    near(total as f64 / 3000.0, 2160.0 / (10.0 * HP), 0.06);
    assert!(first > second, "the escort-carrying group takes more fire: {first} v {second}");
}

/// A group with no stated air attack (the legal no-gun CAS) deals no damage
/// but still takes fire like any other group.
#[test]
fn air_combat_settle_groups_a_no_gun_group_deals_no_damage() {
    let gun = AirStats { attack: 18.0, defence: 10.0, agility: 50.0, speed: 500.0 };
    let no_gun = AirStats { attack: 0.0, defence: 14.0, agility: 35.0, speed: 390.0 };
    let sides = [side(0, vec![group(GroupRole::AirSuperiority, 100, gun)]), side(1, vec![group(GroupRole::CloseAirSupport, 100, no_gun)])];
    // The CAS planes cannot hurt the fighters.
    assert_eq!(mean_group_losses(&sides, 0, 2000), 0.0);
    // The fighters shoot the CAS: 100 × 18 × 0.2 × 3 = 1080 damage, × speed
    // factor (500 v 390 → 1 + 0.282 × 0.65 + 0.025 × 5) over a 14-defence target.
    let speed = 1.0 + (500.0 / 390.0 - 1.0) * 0.65 + 0.025 * 5.0;
    near(mean_group_losses(&sides, 1, 4000), 1080.0 * speed / (14.0 * HP), 0.05);
}

#[test]
fn proportional_split_uses_largest_remainder_and_never_exceeds_a_part() {
    assert_eq!(proportional_split(6, &[10, 20, 30], &[1, 2, 3]), vec![1, 2, 3]);
    // 7 over 1:1:1 — remainders tie, the lowest key takes the extra plane.
    assert_eq!(proportional_split(7, &[10, 10, 10], &[5, 2, 9]), vec![2, 3, 2]);
    // The largest remainder wins before the key does.
    assert_eq!(proportional_split(1, &[1, 3], &[1, 2]), vec![0, 1]);
    // More than the total clamps to the total; no part goes over its size.
    assert_eq!(proportional_split(100, &[2, 3], &[1, 2]), vec![2, 3]);
    assert_eq!(proportional_split(0, &[2, 3], &[1, 2]), vec![0, 0]);
    assert_eq!(proportional_split(5, &[0, 0], &[1, 2]), vec![0, 0]);
}

#[test]
fn a_side_outside_the_shared_area_does_not_fight() {
    let rules = d();
    let sides = vec![
        side(0, vec![group(GroupRole::AirSuperiority, 100, FIGHTER_36)]),
        side(1, vec![group(GroupRole::AirSuperiority, 100, FIGHTER_36)]),
    ];
    let completion = mission_disruption(&sides, &rules, false, |a, b| a != b, |a, b| a == b, |_| 1.0);
    let whole = settle_groups_one_with_completion(3, 12, &sides, |a, b| a != b, &rules, |_| 1.0, &completion, |_, _| 1.0);
    let none = settle_groups_one_with_completion(3, 12, &sides, |a, b| a != b, &rules, |_| 1.0, &completion, |_, _| 0.0);
    let half = settle_groups_one_with_completion(3, 12, &sides, |a, b| a != b, &rules, |_| 1.0, &completion, |_, _| 0.5);
    let lost = |l: &[GroupLosses]| l.iter().map(|x| x.losses.iter().sum::<u32>()).sum::<u32>();
    assert_eq!(lost(&none), 0);
    assert!(lost(&whole) > 0);
    assert!(lost(&half) <= lost(&whole));
}

#[test]
fn settle_logistics_strike_handles_node_trucks_no_trucks_and_zero_attack() {
    let base = LogisticsStrikeInputs {
        attack: 10.0,
        direct_disruption_factor: 0.5,
        disruption_scale: 1000,
        has_node: true,
        held_trucks: 100,
        truck_max: 0.1,
        truck_damage: 0.25,
        truck_infra_spill: 0.4,
        no_truck_disruption: 0.3,
        random_roll: 0.4,
        train_damage_factor: 0.5,
        air_logistics_train_damage_factor: 0.2,
    };

    // With node and held trucks: expected truck_losses = 2.5; random_roll 0.4 < 0.5 -> 3 trucks.
    let out = settle_logistics_strike(&base);
    assert_eq!(out.direct_disruption, 5000);
    assert_eq!(out.extra_disruption, 0);
    assert_eq!(out.truck_losses, 3);
    assert!((out.infra_spill - 1.0).abs() < 1e-12);
    assert_eq!(out.train_damage_added, 1_000_000);

    // random_roll >= fract -> floor(2.5) = 2 trucks.
    let out_floor = settle_logistics_strike(&LogisticsStrikeInputs { random_roll: 0.5, ..base });
    assert_eq!(out_floor.truck_losses, 2);

    // No trucks held -> extra_disruption instead of truck_losses/infra_spill.
    let no_trucks = settle_logistics_strike(&LogisticsStrikeInputs { held_trucks: 0, ..base });
    assert_eq!(no_trucks.direct_disruption, 5000);
    assert_eq!(no_trucks.extra_disruption, 3000);
    assert_eq!(no_trucks.truck_losses, 0);
    assert_eq!(no_trucks.infra_spill, 0.0);

    // No node -> only train_damage_added is non-zero.
    let no_node = settle_logistics_strike(&LogisticsStrikeInputs { has_node: false, ..base });
    assert_eq!(no_node.direct_disruption, 0);
    assert_eq!(no_node.extra_disruption, 0);
    assert_eq!(no_node.truck_losses, 0);
    assert_eq!(no_node.infra_spill, 0.0);
    assert_eq!(no_node.train_damage_added, 1_000_000);

    // Zero attack -> everything is 0.
    let zero = settle_logistics_strike(&LogisticsStrikeInputs { attack: 0.0, ..base });
    assert_eq!(
        zero,
        LogisticsStrikeOutcome { direct_disruption: 0, extra_disruption: 0, truck_losses: 0, infra_spill: 0.0, train_damage_added: 0 }
    );
}

#[test]
fn aircraft_batch_sortie_planes_and_stat_factor_handle_eligible_and_zero() {
    assert_eq!(aircraft_batch_sortie_planes(100, 75, 40, None), sortie_planes(40, 75));
    assert_eq!(aircraft_batch_sortie_planes(100, 75, 40, Some(0)), 0);
    assert_eq!(aircraft_batch_sortie_planes(100, 80, 50, Some(200)), 20);
    // Clamped to batch `count` when wing_count > eligible.
    assert_eq!(aircraft_batch_sortie_planes(200, 100, 40, Some(50)), 40);

    assert!((aircraft_sortie_stat_factor(100, 75, None) - 0.75).abs() < 1e-12);
    assert_eq!(aircraft_sortie_stat_factor(100, 75, Some(0)), 0.0);
    assert!((aircraft_sortie_stat_factor(100, 80, Some(200)) - 0.4).abs() < 1e-12);
    assert_eq!(aircraft_sortie_stat_factor(200, 100, Some(50)), 1.0);
}

#[test]
fn aircraft_payload_stat_clamps_non_finite_negative_and_bombing_cap() {
    assert_eq!(aircraft_payload_stat(f64::NAN, true, 50.0), 0.0);
    assert_eq!(aircraft_payload_stat(f64::INFINITY, false, 50.0), 0.0);
    assert_eq!(aircraft_payload_stat(-10.0, false, 50.0), 0.0);
    assert_eq!(aircraft_payload_stat(80.0, true, 50.0), 50.0);
    assert_eq!(aircraft_payload_stat(30.0, true, 50.0), 30.0);
    assert_eq!(aircraft_payload_stat(80.0, false, 50.0), 80.0);
}

#[test]
fn carrier_offensive_ratio_respects_duration_stance_and_bounds() {
    let ratios = [0.25, 0.5, 0.9];
    assert_eq!(carrier_offensive_ratio(10, 5, 12, Some(2), 1, &ratios), 0.9);
    assert_eq!(carrier_offensive_ratio(10, 5, 12, None, 1, &ratios), 0.5);
    // Boundary: hour - start == selected_stance_hours falls back to default_stance.
    assert_eq!(carrier_offensive_ratio(17, 5, 12, Some(2), 0, &ratios), 0.25);
    // Out-of-bounds index yields 0.0.
    assert_eq!(carrier_offensive_ratio(10, 5, 12, Some(9), 0, &ratios), 0.0);
}
