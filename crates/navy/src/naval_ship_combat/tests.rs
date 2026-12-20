use super::*;

#[test]
fn hourly_positioning_changes_actual_damage_and_report_screening() {
    let defaults = aoww_data::defines::Defines::default();
    let mut d = aoww_data::defines::Defines { naval_all_activate_hours: 0, naval_capital_activate_hours: 0, ..defaults };
    let rules = BattleRules { base_hit_chance: 1.0, min_hit_chance: 1.0, max_hit_chance: 1.0, damage_scale: 0.001, ..Default::default() };
    let left = [ship(1, 0, ShipRole::Screen, stats(5.0, 30.0, 0.0, 10.0, 0.0), 100.0)];
    let right = [
        ship(2, 1, ShipRole::Capital, stats(5.0, 30.0, 0.0, 0.0, 0.0), 100.0),
        ship(3, 1, ShipRole::Screen, stats(5.0, 30.0, 0.0, 0.0, 0.0), 100.0),
    ];
    let mut full = NavalEngagement::new(0, 24, [&left, &right]);
    let before = full.step(24, [&left, &right], &d, &rules, 123).unwrap();
    d.naval_position.base = 0.0;
    let mut poor = NavalEngagement::new(0, 24, [&left, &right]);
    let after = poor.step(24, [&left, &right], &d, &rules, 123).unwrap();
    assert!(!before.hits.is_empty());
    assert_eq!(before.hits.len(), after.hits.len());
    for (a, b) in before.hits.iter().zip(&after.hits) {
        assert_eq!((a.attacker, a.target, a.hits), (b.attacker, b.target, b.hits));
        assert!((a.damage * 0.5 - b.damage).abs() < 1e-6);
    }
    assert!((before.screening[1] * 0.5 - after.screening[1]).abs() < 1e-6);
}

#[test]
fn hourly_join_positioning_is_capped_persistent_and_retry_safe() {
    let mut d = aoww_data::defines::Defines::default();
    d.naval_position.join_factor = 0.1;
    d.naval_position.join_decay = 0.01;
    let rules = BattleRules::default();
    let left = [ship(1, 0, ShipRole::Screen, stats(5.0, 30.0, 0.0, 0.0, 0.0), 100.0)];
    let right = [ship(10, 1, ShipRole::Screen, stats(5.0, 30.0, 0.0, 0.0, 0.0), 100.0)];
    let mut live = NavalEngagement::new(0, 23, [&left, &right]);
    live.step(23, [&left, &right], &d, &rules, 1).unwrap();
    let mut joined = left.to_vec();
    for id in 2..=4 {
        joined.push(ship(id, 0, ShipRole::Screen, stats(5.0, 30.0, 0.0, 0.0, 0.0), 100.0));
    }
    joined.push(ship(5, 0, ShipRole::Screen, stats(5.0, 30.0, 0.0, 0.0, 0.0), 0.0));
    live.step(24, [&joined, &right], &d, &rules, 1).unwrap();
    assert_eq!(live.positioning_join_work, [250_000, 0]);
    assert!(!live.participants[0].contains(&5));
    let snapshot = live.clone();
    assert!(live.step(24, [&joined, &right], &d, &rules, 1).is_none());
    assert!(live.step(22, [&joined, &right], &d, &rules, 1).is_none());
    assert_eq!(live, snapshot);
    live.step(26, [&left, &right], &d, &rules, 1).unwrap();
    assert_eq!(live.positioning_join_work, [230_000, 0]);
    let mut reversed = joined.clone();
    reversed.reverse();
    let mut replay = live.clone();
    let original = live.step(27, [&joined, &right], &d, &rules, 1).unwrap();
    let replay_report = replay.step(27, [&reversed, &right], &d, &rules, 1).unwrap();
    assert_eq!(live.positioning_join_work, [220_000, 0]);
    assert_eq!(live, replay);
    assert_eq!(original, replay_report);
}

#[test]
fn positioning_reveal_penalty_changes_visibility_before_native_stealth_divisor() {
    let defaults = aoww_data::defines::Defines::default();
    let mut d = aoww_data::defines::Defines {
        submarine_revealed_timeout: 1,
        submarine_hide_timeout: 0,
        submarine_base_stealth: 100.0,
        submarine_reveal_detection_mult: 0.065,
        ..defaults
    };
    let mut sub_stats = stats(5.0, 30.0, 0.0, 0.0, 0.0);
    sub_stats.sub_visibility = 80.0;
    let mut hunter_stats = stats(5.0, 30.0, 0.0, 0.0, 0.0);
    hunter_stats.sub_detection = 100.0;
    let sub = [ship(1, 0, ShipRole::Submarine, sub_stats, 100.0)];
    let hunter = [ship(2, 1, ShipRole::Screen, hunter_stats, 100.0)];
    let rules = BattleRules::default();
    let empty = BTreeSet::new();
    let mut sometimes_hidden = false;
    for seed in 1..=32 {
        d.naval_position.base = 1.0;
        let mut full = NavalEngagement::new(0, 24, [&sub, &hunter]);
        full.step(24, [&sub, &hunter], &d, &rules, seed).unwrap();
        sometimes_hidden |= !full.detected_submarines(24, [&sub, &hunter], [&empty, &empty])[1].contains(&ShipId(1));
        d.naval_position.base = 0.0;
        let mut poor = NavalEngagement::new(0, 24, [&sub, &hunter]);
        poor.step(24, [&sub, &hunter], &d, &rules, seed).unwrap();
        assert!(
            poor.detected_submarines(24, [&sub, &hunter], [&empty, &empty])[1].contains(&ShipId(1)),
            "visibility 160 caps the native denominator at 0.1 and guarantees reveal here"
        );
    }
    assert!(sometimes_hidden, "visibility 80 gives 0.325 passive reveal, not guaranteed exposure");
}

#[test]
fn maritime_observations_only_reveal_the_named_submarine_and_do_not_extend_native_clocks() {
    let defaults = aoww_data::defines::Defines::default();
    let d = aoww_data::defines::Defines {
        naval_all_activate_hours: 0,
        submarine_revealed_timeout: 0,
        submarine_hide_timeout: 0,
        naval_gun_cooldowns: [1.0; 3],
        ..defaults
    };
    let rules = BattleRules { min_hit_chance: 1.0, max_hit_chance: 1.0, base_hit_chance: 1.0, damage_scale: 0.001, ..Default::default() };
    let mut hunter_stats = stats(10.0, 30.0, 0.0, 0.0, 0.0);
    hunter_stats.sub_attack = 100.0;
    let hunter = [ship(1, 0, ShipRole::Screen, hunter_stats, 100.0)];
    let targets = [
        ship(2, 1, ShipRole::Submarine, stats(5.0, 15.0, 0.0, 0.0, 0.0), 100.0),
        ship(3, 1, ShipRole::Submarine, stats(5.0, 15.0, 0.0, 0.0, 0.0), 100.0),
    ];
    let mut live = NavalEngagement::new(3, 0, [&hunter, &targets]);
    let observed = BTreeSet::from([ShipId(2)]);
    let empty = BTreeSet::new();
    let report = live.step_with_observations(0, [&hunter, &targets], &d, &rules, 2, [&observed, &empty]).unwrap();
    assert!(!report.hits.is_empty());
    assert!(report.hits.iter().all(|h| h.target == ShipId(2) && h.weapon == WeaponKind::DepthCharge));
    let state = live.ships.iter().find(|s| s.ship == 2).unwrap();
    assert_eq!((state.visible_until, state.hidden_after), (0, 0));
    assert!(
        live.step(1, [&hunter, &targets], &d, &rules, 2).unwrap().hits.is_empty(),
        "expired external contact cannot prolong built-in reveal timers"
    );
}

#[test]
fn naval_combat_hourly_phases_cooldowns_and_duplicate_gate() {
    let d = aoww_data::defines::Defines::default();
    let rules = BattleRules { min_hit_chance: 1.0, max_hit_chance: 1.0, base_hit_chance: 1.0, damage_scale: 0.001, ..Default::default() };
    let mut carrier = ship(1, 0, ShipRole::Capital, stats(30.0, 20.0, 0.0, 1.0, 0.0), 100.0);
    carrier.is_carrier = true;
    let left = [
        carrier,
        ship(2, 0, ShipRole::Capital, stats(30.0, 20.0, 0.0, 1.0, 1.0), 100.0),
        ship(3, 0, ShipRole::Screen, stats(10.0, 30.0, 1.0, 0.0, 0.0), 100.0),
    ];
    let right = [ship(4, 1, ShipRole::Capital, stats(40.0, 20.0, 0.0, 0.0, 0.0), 100.0)];
    let mut live = NavalEngagement::new(7, 24, [&left, &right]);
    let first = live.step(24, [&left, &right], &d, &rules, 4).unwrap();
    assert_eq!(first.hour, Some(24));
    assert!(first.hits.iter().all(|h| h.attacker == ShipId(1)));
    let before = live.clone();
    assert!(live.step(24, [&left, &right], &d, &rules, 4).is_none());
    assert_eq!(live, before);
    for hour in 25..30 {
        assert!(live.step(hour, [&left, &right], &d, &rules, 4).unwrap().hits.iter().all(|h| h.attacker == ShipId(1)));
    }
    let six = live.step(30, [&left, &right], &d, &rules, 4).unwrap();
    assert!(six.hits.iter().any(|h| h.attacker == ShipId(2) && h.weapon == WeaponKind::Torpedo));
    assert!(six.hits.iter().all(|h| h.attacker != ShipId(3)));
    for hour in 31..34 {
        let report = live.step(hour, [&left, &right], &d, &rules, 4).unwrap();
        assert!(!report.hits.iter().any(|h| h.attacker == ShipId(2) && h.weapon == WeaponKind::Torpedo));
        if hour >= 32 {
            assert!(report.hits.iter().any(|h| h.attacker == ShipId(3)));
        }
    }
    assert!(live.step(34, [&left, &right], &d, &rules, 4).unwrap().hits.iter().any(|h| h.weapon == WeaponKind::Torpedo));
    assert!(live.continues([&left, &right], 48));
    assert!(!live.continues([&right, &left], 48));
}

#[test]
fn naval_combat_submarine_clocks_expire_and_detection_refreshes() {
    let defaults = aoww_data::defines::Defines::default();
    let d = aoww_data::defines::Defines { naval_all_activate_hours: 0, ..defaults };
    let rules = BattleRules { min_hit_chance: 1.0, max_hit_chance: 1.0, base_hit_chance: 1.0, damage_scale: 0.001, ..Default::default() };
    let mut hunter_stats = stats(10.0, 30.0, 0.0, 0.0, 0.0);
    hunter_stats.sub_attack = 1.0;
    let mut hunter = [ship(1, 0, ShipRole::Screen, hunter_stats, 100.0)];
    let sub = [ship(2, 1, ShipRole::Submarine, stats(5.0, 15.0, 0.0, 0.0, 0.0), 100.0)];
    let mut live = NavalEngagement::new(3, 0, [&hunter, &sub]);
    for hour in 0..12 {
        assert!(live.step(hour, [&hunter, &sub], &d, &rules, 2).unwrap().hits.iter().any(|h| h.weapon == WeaponKind::DepthCharge));
    }
    assert!(live.step(12, [&hunter, &sub], &d, &rules, 2).unwrap().hits.is_empty());
    hunter[0].stats.sub_detection = 100_000.0;
    assert!(!live.step(13, [&hunter, &sub], &d, &rules, 2).unwrap().hits.is_empty());
    let state = live.ships.iter().find(|s| s.ship == 2).unwrap();
    assert_eq!((state.visible_until, state.hidden_after), (25, 21));
    hunter[0].stats.sub_detection = 0.0;
    for hour in 14..25 {
        assert!(!live.step(hour, [&hunter, &sub], &d, &rules, 2).unwrap().hits.is_empty());
    }
    assert!(live.step(25, [&hunter, &sub], &d, &rules, 2).unwrap().hits.is_empty());
}

#[test]
fn engagement_strength_follows_guns_hp_and_armor() {
    let a = aoww_data::defines::NavalAggression::default();
    let one = [ship(1, 0, ShipRole::Screen, stats(5.0, 30.0, 10.0, 0.0, 0.0), 100.0)];
    let two = [one[0].clone(), ship(2, 0, ShipRole::Screen, stats(5.0, 30.0, 10.0, 0.0, 0.0), 100.0)];
    let foe = [ship(9, 1, ShipRole::Screen, stats(5.0, 30.0, 10.0, 0.0, 0.0), 100.0)];
    let s1 = engagement_strength(&one, &foe, &a);
    let s2 = engagement_strength(&two, &foe, &a);
    assert!(s1 > 0.0);
    assert!((s2 - 4.0 * s1).abs() < 1e-3 * s2, "square law: {s1} {s2}");
    assert_eq!(engagement_strength(&[], &foe, &a), 0.0);
    let mut armored = one.clone();
    armored[0].stats.armor_value = 50.0;
    let mut piercing = foe.clone();
    piercing[0].stats.lg_armor_piercing = 10.0;
    assert!(engagement_strength(&armored, &piercing, &a) > engagement_strength(&one, &piercing, &a));
    // Light guns against capitals use the heavy-ship efficiency.
    let capital = [ship(9, 1, ShipRole::Capital, stats(5.0, 30.0, 0.0, 0.0, 0.0), 100.0)];
    assert!(engagement_strength(&one, &capital, &a) < engagement_strength(&one, &foe, &a));
}

fn ship(id: u64, owner: u16, role: ShipRole, stats: ShipStats, hp: f32) -> CombatShip {
    CombatShip {
        id: ShipId(id),
        owner,
        role,
        stats,
        hp,
        hit_profile_mult: 1.0,
        is_carrier: false,
        weather_hit_chance_factor: 0.0,
        damage_factor: 0.0,
        defense_factor: 0.0,
        carrier_planes: 0,
        critical_score_chance_factor: 0.0,
        screening_efficiency_factor: 0.0,
        positioning_bonus: 0.0,
        naval_coordination: 0.0,
        torpedo_screen_penetration: 0.0,
        screening_floor: 0.0,
        torpedo_cooldown_factor: 0.0,
        torpedo_reveal_factor: 0.0,
        fleet_ratio_penalty: 0.0,
        experience: 0.0,
        potf_attack: 0.0,
        potf_defense: 0.0,
        night_attack: 0.0,
        attack_vs_capital: 0.0,
        battle_start_share: 1.0,
    }
}

fn stats(vis: f32, speed: f32, lg: f32, hg: f32, torp: f32) -> ShipStats {
    ShipStats {
        surface_visibility: vis,
        naval_speed: speed,
        lg_attack: lg,
        hg_attack: hg,
        torpedo_attack: torp,
        max_strength: 100.0,
        ..Default::default()
    }
}

fn ctx(seed: u64) -> BattleContext {
    BattleContext { zone: 7, first_hour: false, day: 100, seed }
}

#[test]
fn equipment_weapon_hit_bonus_does_not_raise_other_weapon_chances() {
    let mut attacker = ship(1, 0, ShipRole::Screen, stats(10.0, 30.0, 3.0, 2.0, 1.0), 100.0);
    let target = ship(2, 1, ShipRole::Capital, stats(100.0, 0.0, 0.0, 0.0, 0.0), 100.0);
    let rules = BattleRules { light_vs_capital_penalty: 1.0, ..Default::default() };
    let baseline: [f32; 4] = [WeaponKind::LightGun, WeaponKind::HeavyGun, WeaponKind::Torpedo, WeaponKind::DepthCharge]
        .map(|weapon| hit_chance(weapon, &attacker, &target, &rules));
    attacker.stats.apply_equipment_bonus(&BTreeMap::from([("naval_light_gun_hit_chance_factor".into(), 0.5)]));
    assert_eq!((attacker.stats.lg_attack, attacker.stats.hg_attack, attacker.stats.torpedo_attack), (3.0, 2.0, 1.0));
    for (i, weapon) in [WeaponKind::LightGun, WeaponKind::HeavyGun, WeaponKind::Torpedo, WeaponKind::DepthCharge].into_iter().enumerate() {
        let expected = if i == 0 { baseline[i] * 1.5 } else { baseline[i] };
        assert!((hit_chance(weapon, &attacker, &target, &rules) - expected).abs() < 1e-6);
    }
    attacker.weather_hit_chance_factor = -0.2;
    assert!((hit_chance(WeaponKind::LightGun, &attacker, &target, &rules) - baseline[0] * 1.5 * 0.8).abs() < 1e-6);
}

#[test]
fn equipment_torpedo_protection_reduces_damage_and_critical_without_changing_guns() {
    let attacker = [ship(1, 0, ShipRole::Capital, stats(30.0, 20.0, 0.0, 1.0, 1.0), 100.0)];
    let target = [ship(2, 1, ShipRole::Capital, stats(30.0, 20.0, 0.0, 0.0, 0.0), 100.0)];
    let rules = BattleRules {
        base_hit_chance: 1.0,
        min_hit_chance: 1.0,
        max_hit_chance: 1.0,
        torpedo_crit_chance: 1.0,
        torpedo_crit_mult: 3.0,
        damage_randomness: 0.0,
        ..Default::default()
    };
    let before = resolve_naval_battle(&ctx(7), &attacker, &target, &rules, [false, false]);
    let mut protected = target.clone();
    protected[0].stats.apply_equipment_bonus(&BTreeMap::from([
        ("naval_torpedo_damage_reduction_factor".into(), 0.5),
        ("naval_torpedo_enemy_critical_chance_factor".into(), 1.0),
    ]));
    let after = resolve_naval_battle(&ctx(7), &attacker, &protected, &rules, [false, false]);
    for weapon in [WeaponKind::HeavyGun, WeaponKind::Torpedo] {
        let old = before.hits.iter().find(|h| h.weapon == weapon).unwrap();
        let new = after.hits.iter().find(|h| h.weapon == weapon).unwrap();
        assert_eq!(old.hits, new.hits);
        let expected = if weapon == WeaponKind::Torpedo { old.damage / 6.0 } else { old.damage };
        assert!((new.damage - expected).abs() < 1e-6);
    }
}

#[test]
fn naval_ship_experience_damage_and_defense_apply_once_without_minting_shots_or_hit_bonus() {
    let attackers = [ship(1, 0, ShipRole::Capital, stats(30.0, 20.0, 2.0, 2.0, 2.0), 1_000.0)];
    let targets = [ship(2, 1, ShipRole::Capital, stats(30.0, 20.0, 0.0, 0.0, 0.0), 1_000.0)];
    let rules = BattleRules {
        base_hit_chance: 1.0,
        min_hit_chance: 1.0,
        max_hit_chance: 1.0,
        damage_randomness: 0.0,
        damage_scale: 0.01,
        ..Default::default()
    };
    let before = resolve_naval_battle(&ctx(7), &attackers, &targets, &rules, [false, false]);
    let mut trained = attackers.clone();
    trained[0].damage_factor = 0.3;
    let mut defended = targets.clone();
    defended[0].defense_factor = 0.2;
    let after = resolve_naval_battle(&ctx(7), &trained, &defended, &rules, [false, false]);
    assert!(!before.hits.is_empty());
    assert_eq!(before.hits.len(), after.hits.len());
    for (old, new) in before.hits.iter().zip(&after.hits) {
        assert_eq!((old.attacker, old.target, old.weapon, old.hits), (new.attacker, new.target, new.weapon, new.hits));
        assert!((new.damage - old.damage * 1.3 * 0.8).abs() < 1e-6);
    }
    for weapon in [WeaponKind::LightGun, WeaponKind::HeavyGun, WeaponKind::Torpedo, WeaponKind::DepthCharge] {
        assert_eq!(hit_chance(weapon, &attackers[0], &targets[0], &rules), hit_chance(weapon, &trained[0], &defended[0], &rules));
    }
    assert_eq!((trained[0].stats.lg_attack, trained[0].stats.hg_attack, trained[0].stats.torpedo_attack), (2.0, 2.0, 2.0));
    assert_eq!(defended[0].stats.armor_value, targets[0].stats.armor_value);
}

#[test]
fn no_enemy_means_no_fire() {
    let a = [ship(1, 1, ShipRole::Capital, stats(30.0, 20.0, 5.0, 10.0, 0.0), 100.0)];
    let b: [CombatShip; 0] = [];
    let r = resolve_naval_battle(&ctx(1), &a, &b, &BattleRules::default(), [false, false]);
    assert!(r.hits.is_empty() && r.sunk.is_empty());
    assert_eq!(r.sides[0].ships[0].hp_after, 100.0);
}

#[test]
fn zero_attack_ships_never_fire() {
    let a = [ship(1, 1, ShipRole::Capital, stats(30.0, 20.0, 0.0, 0.0, 0.0), 100.0)];
    let b = [ship(2, 2, ShipRole::Capital, stats(30.0, 20.0, 0.0, 0.0, 0.0), 100.0)];
    for seed in 0..20u64 {
        let r = resolve_naval_battle(&ctx(seed), &a, &b, &BattleRules::default(), [false, false]);
        assert!(r.hits.is_empty(), "seed {seed}");
        assert!(r.sunk.is_empty());
    }
}

#[test]
fn input_order_and_repeats_do_not_change_the_result() {
    let mk = |ids: &[u64]| -> Vec<CombatShip> {
        ids.iter()
            .map(|&i| ship(i, 1, if i % 2 == 0 { ShipRole::Screen } else { ShipRole::Capital }, stats(30.0, 21.0, 4.0, 6.0, 1.0), 80.0))
            .collect()
    };
    let enemy: Vec<CombatShip> = (100..=110).map(|i| ship(i, 2, ShipRole::Screen, stats(10.0, 36.0, 3.0, 0.0, 2.0), 40.0)).collect();
    let a1 = mk(&[1, 2, 3, 4, 5, 6, 7, 8]);
    let mut a2 = mk(&[8, 3, 1, 6, 2, 7, 4, 5]);
    a2.reverse();
    let r1 = resolve_naval_battle(&ctx(42), &a1, &enemy, &BattleRules::default(), [false, false]);
    let r2 = resolve_naval_battle(&ctx(42), &a2, &enemy, &BattleRules::default(), [false, false]);
    assert_eq!(r1.hits, r2.hits, "same seed and ships must give the same fire");
    assert_eq!(r1.sides, r2.sides);
    let r3 = resolve_naval_battle(&ctx(42), &a1, &enemy, &BattleRules::default(), [false, false]);
    assert_eq!(r1.hits, r3.hits, "re-running the same inputs is identical");
}

#[test]
fn damage_is_bounded_and_sinking_records_its_source() {
    let rules = BattleRules { base_hit_chance: 0.9, profile_chance_scale: 100.0, shots_per_attack_point: 5.0, ..Default::default() };
    let a = [ship(1, 1, ShipRole::Capital, stats(30.0, 20.0, 2.0, 12.0, 0.0), 100.0)];
    let b = [ship(2, 2, ShipRole::Capital, stats(60.0, 15.0, 2.0, 4.0, 0.0), 60.0)];
    let r = resolve_naval_battle(&ctx(9), &a, &b, &rules, [false, false]);
    let out_b = &r.sides[1].ships[0];
    assert!(out_b.damage_taken <= out_b.hp_before + f32::EPSILON, "damage may not exceed HP");
    assert_eq!(out_b.hp_before - out_b.hp_after, out_b.damage_taken);
    assert_eq!(out_b.hp_after, (out_b.hp_before - out_b.damage_taken).max(0.0));
    if out_b.sunk {
        assert_eq!(out_b.hp_after, 0.0);
        assert_eq!(r.sunk.len(), 1);
        assert_eq!(r.sunk[0].ship, ShipId(2));
        assert_eq!(r.sunk[0].by, Some(ShipId(1)), "the sinking records its source");
        assert_eq!(r.sunk[0].weapon, Some(WeaponKind::HeavyGun));
    }
}

#[test]
fn screens_protect_capitals_from_torpedoes() {
    let rules = BattleRules::default();
    let capital = |id: u64, owner: u16| ship(id, owner, ShipRole::Capital, stats(50.0, 20.0, 0.0, 0.0, 0.0), 100.0);
    let screen = |id: u64, owner: u16| ship(id, owner, ShipRole::Screen, stats(10.0, 36.0, 0.0, 0.0, 0.0), 40.0);
    let attacker = [ship(1, 1, ShipRole::Submarine, stats(5.0, 14.0, 0.0, 0.0, 10.0), 60.0)];
    // Fully screened: 4 screens for the capital (`screens_per_capital`).
    let screened = [capital(2, 2), screen(10, 2), screen(11, 2), screen(12, 2), screen(13, 2)];
    // Unscreened: the capital alone.
    let bare = [capital(2, 2)];
    assert_eq!(screening_efficiency(&screened, &rules), 1.0);
    assert_eq!(screening_efficiency(&bare, &rules), 0.0);
    let mut cap_hits_screened = 0u32;
    let mut cap_hits_bare = 0u32;
    for seed in 0..200u64 {
        let r = resolve_naval_battle(&ctx(seed), &attacker, &screened, &rules, [false, false]);
        cap_hits_screened += r.hits.iter().filter(|h| h.target == ShipId(2)).map(|h| h.hits).sum::<u32>();
        let r = resolve_naval_battle(&ctx(seed), &attacker, &bare, &rules, [false, false]);
        cap_hits_bare += r.hits.iter().filter(|h| h.target == ShipId(2)).map(|h| h.hits).sum::<u32>();
    }
    assert!(cap_hits_screened < cap_hits_bare, "screening must reduce capital torpedo hits ({cap_hits_screened} vs {cap_hits_bare})");
    assert!(cap_hits_bare > 0, "unscreened capitals do take torpedoes");
}

#[test]
fn heavy_guns_prefer_capitals_light_guns_prefer_screens() {
    // min = max chance: every shot hits, so the target choice is exact.
    let rules = BattleRules {
        base_hit_chance: 1.0,
        min_hit_chance: 1.0,
        max_hit_chance: 1.0,
        profile_chance_scale: f32::MAX,
        shots_per_attack_point: 3.0,
        ..Default::default()
    };
    let battleship = [ship(1, 1, ShipRole::Capital, stats(30.0, 20.0, 0.0, 10.0, 0.0), 100.0)];
    let destroyer = [ship(2, 2, ShipRole::Screen, stats(10.0, 36.0, 10.0, 0.0, 0.0), 100.0)];
    let both = [
        ship(2, 2, ShipRole::Screen, stats(10.0, 36.0, 0.0, 0.0, 0.0), 100.0),
        ship(3, 2, ShipRole::Capital, stats(50.0, 20.0, 0.0, 0.0, 0.0), 100.0),
    ];
    let r = resolve_naval_battle(&ctx(1), &battleship, &both, &rules, [false, false]);
    assert!(r.hits.iter().all(|h| h.target == ShipId(3)), "heavy guns target capitals only");
    let r = resolve_naval_battle(&ctx(1), &destroyer, &both, &rules, [false, false]);
    assert!(r.hits.iter().all(|h| h.target == ShipId(2)), "light guns target screens first");
}

#[test]
fn simultaneous_sinking_can_hit_both_sides() {
    // Mirror force, both with heavy guns: some seeds sink both sides in
    // the same engagement.
    let mk = |id: u64, owner: u16| ship(id, owner, ShipRole::Capital, stats(40.0, 20.0, 0.0, 8.0, 0.0), 15.0);
    let rules = BattleRules { base_hit_chance: 0.8, profile_chance_scale: 50.0, shots_per_attack_point: 20.0, ..Default::default() };
    let mut both = 0;
    for seed in 0..300u64 {
        let a = [mk(1, 1)];
        let b = [mk(2, 2)];
        let r = resolve_naval_battle(&ctx(seed), &a, &b, &rules, [false, false]);
        if r.sides[0].ships[0].sunk && r.sides[1].ships[0].sunk {
            both += 1;
            assert_eq!(r.sunk.len(), 2);
            // A ship that sank still fired this engagement (snapshot
            // semantics): the report keeps its fire.
            assert!(!r.hits.is_empty());
        }
    }
    assert!(both > 0, "mirror fights must sometimes sink both (got none in 300 seeds)");
}

#[test]
fn depth_charges_need_detection() {
    // Generous hit chance so the assertion is about the detection gate,
    // not about dice.
    let rules = BattleRules { base_hit_chance: 0.9, profile_chance_scale: 200.0, shots_per_attack_point: 4.0, ..Default::default() };
    let mut hunter_stats = stats(10.0, 36.0, 0.0, 0.0, 0.0);
    hunter_stats.sub_attack = 3.0;
    let hunter = [ship(1, 1, ShipRole::Screen, hunter_stats, 60.0)];
    let sub = [ship(2, 2, ShipRole::Submarine, stats(5.0, 14.0, 0.0, 0.0, 2.0), 40.0)];
    let mut charged = 0;
    for seed in 0..20 {
        let r = resolve_naval_battle(&ctx(seed), &hunter, &sub, &rules, [false, false]);
        // The submarine may still torpedo the hunter; nothing may fire back at it.
        assert!(r.hits.iter().all(|h| h.target != sub[0].id), "undetected submarines are never engaged");
        let r = resolve_naval_battle(&ctx(seed), &hunter, &sub, &rules, [true, false]);
        charged += usize::from(r.hits.iter().any(|h| h.weapon == WeaponKind::DepthCharge));
    }
    assert!(charged >= 10, "detected submarines get depth-charged (in {charged} of 20 seeds)");
}

#[test]
fn group_into_sides_separates_enemies_and_joins_allies() {
    let at_war = |a: u16, b: u16| (a == 1 && b == 2) || (a == 2 && b == 1);
    let ships = vec![
        ship(1, 1, ShipRole::Screen, ShipStats::default(), 10.0),
        ship(2, 3, ShipRole::Screen, ShipStats::default(), 10.0), // ally of 1
        ship(3, 2, ShipRole::Screen, ShipStats::default(), 10.0), // enemy of 1
        ship(4, 1, ShipRole::Screen, ShipStats::default(), 10.0),
    ];
    let sides = group_into_sides(ships, at_war);
    assert_eq!(sides.len(), 2);
    assert!(sides[0].iter().all(|s| s.owner == 1 || s.owner == 3));
    assert!(sides[1].iter().all(|s| s.owner == 2));
}
#[test]
fn passive_asw_uses_detection_visibility_and_stable_target_identity() {
    let defines = aoww_data::defines::Defines::default();
    let mut hunter = ship(1, 1, ShipRole::Screen, ShipStats::default(), 100.0);
    hunter.stats.sub_attack = 100.0;
    let mut hidden = ship(2, 2, ShipRole::Submarine, ShipStats::default(), 100.0);
    hidden.stats.sub_visibility = 1.0;
    let mut visible = hidden.clone();
    visible.id = ShipId(3);
    visible.stats.sub_visibility = 99.0;
    assert!(detect_submarines(&ctx(5), &[hunter.clone()], &[hidden.clone(), visible.clone()], &defines).is_empty());
    hunter.stats.sub_detection = 10.0;
    let mut counts = [0, 0];
    for day in 0..512 {
        let context = BattleContext { day, ..ctx(5) };
        let a = detect_submarines(&context, &[hunter.clone()], &[hidden.clone(), visible.clone()], &defines);
        let b = detect_submarines(&context, &[hunter.clone()], &[visible.clone(), hidden.clone()], &defines);
        assert_eq!(a, b);
        counts[0] += usize::from(a.contains(&hidden.id));
        counts[1] += usize::from(a.contains(&visible.id));
    }
    assert!(counts[0] > 0 && counts[1] > counts[0]);
    let disclosed = BTreeSet::from([visible.id]);
    let empty = BTreeSet::new();
    let rules = BattleRules { base_hit_chance: 1.0, min_hit_chance: 1.0, max_hit_chance: 1.0, ..Default::default() };
    let report =
        resolve_naval_battle_with_detection(&ctx(5), &[hunter.clone()], &[hidden.clone(), visible.clone()], &rules, [&disclosed, &empty]);
    assert!(report.hits.iter().any(|h| h.target == visible.id && h.weapon == WeaponKind::DepthCharge));
    assert!(report.hits.iter().all(|h| h.target != hidden.id));
    assert!(report.sides[1].ships.iter().all(|s| s.damage_taken <= s.hp_before));
    hunter.stats.sub_attack = 0.0;
    assert!(resolve_naval_battle_with_detection(&ctx(5), &[hunter], &[visible], &rules, [&disclosed, &empty]).hits.is_empty());
}

#[test]
fn screening_efficiency_factor_scales_fleet_screening() {
    let rules = BattleRules { screens_per_capital: 4.0, ..Default::default() };
    let mut capital = ship(1, 0, ShipRole::Capital, stats(10.0, 30.0, 0.0, 10.0, 0.0), 100.0);
    let mut screen = ship(2, 0, ShipRole::Screen, stats(5.0, 35.0, 5.0, 0.0, 0.0), 100.0);
    // 1 screen / (1 capital * 4 screens_per_capital) = 0.25
    assert!((screening_efficiency(&[capital.clone(), screen.clone()], &rules) - 0.25).abs() < 1e-5);

    screen.screening_efficiency_factor = 0.40;
    capital.screening_efficiency_factor = 0.40;
    // With +40% bonus: 0.25 * 1.40 = 0.35
    assert!((screening_efficiency(&[capital, screen], &rules) - 0.35).abs() < 1e-5);
}

#[test]
fn screening_without_screens_sets_a_floor_and_penetration_is_the_mean_of_the_side() {
    let rules = BattleRules { screens_per_capital: 4.0, ..Default::default() };
    let mut capital = ship(1, 0, ShipRole::Capital, stats(10.0, 30.0, 0.0, 10.0, 0.0), 100.0);
    assert_eq!(screening_efficiency(&[capital.clone()], &rules), 0.0, "no screens, no screening");
    capital.screening_floor = 0.3;
    assert!((screening_efficiency(&[capital.clone()], &rules) - 0.3).abs() < 1e-5);
    let mut screen = ship(2, 0, ShipRole::Screen, stats(5.0, 35.0, 5.0, 0.0, 0.0), 100.0);
    screen.screening_floor = 0.3;
    // One screen gives 0.25, below the floor of 0.3.
    assert!((screening_efficiency(&[capital.clone(), screen.clone()], &rules) - 0.3).abs() < 1e-5);
    assert_eq!(torpedo_penetration(&[]), 0.0);
    capital.torpedo_screen_penetration = 0.5;
    assert!((torpedo_penetration(&[capital.clone(), screen.clone()]) - 0.25).abs() < 1e-6);
    capital.torpedo_screen_penetration = 4.0;
    assert_eq!(torpedo_penetration(&[capital]), 1.0, "at most all of it");
}

#[test]
fn the_larger_fleet_loses_attack_by_the_smaller_ones_ratio_penalty() {
    let mk = |id, owner| ship(id, owner, ShipRole::Screen, stats(5.0, 35.0, 5.0, 0.0, 0.0), 100.0);
    let mut small = vec![mk(1, 0)];
    small[0].fleet_ratio_penalty = 0.2;
    let big = vec![mk(2, 1), mk(3, 1), mk(4, 1)];
    let mut sides = [small, big];
    apply_fleet_ratio_penalty(&mut sides);
    // Three ships against one: surplus ratio 3 - 1 = 2, 20% each = 40% less attack.
    assert!((sides[1][0].damage_factor + 0.4).abs() < 1e-6);
    assert_eq!(sides[0][0].damage_factor, 0.0, "the smaller fleet is untouched");
    let mut even = [vec![mk(5, 0)], vec![mk(6, 1)]];
    even[0][0].fleet_ratio_penalty = 0.5;
    apply_fleet_ratio_penalty(&mut even);
    assert_eq!(even[1][0].damage_factor, 0.0, "equal fleets have no surplus");
    let mut huge = [sides[0].clone(), (0..30).map(|i| mk(100 + i, 1)).collect()];
    huge[0][0].fleet_ratio_penalty = 0.5;
    apply_fleet_ratio_penalty(&mut huge);
    assert!((huge[1][0].damage_factor + 0.9).abs() < 1e-6, "at most 90% is lost");
}

#[test]
fn naval_coordination_scales_hit_chance() {
    let rules = BattleRules { base_hit_chance: 0.1, min_hit_chance: 0.005, max_hit_chance: 1.0, ..Default::default() };
    let mut attacker = ship(1, 0, ShipRole::Screen, stats(10.0, 30.0, 3.0, 2.0, 1.0), 100.0);
    let target = ship(2, 1, ShipRole::Screen, stats(10.0, 30.0, 3.0, 2.0, 1.0), 100.0);
    let base = hit_chance(WeaponKind::LightGun, &attacker, &target, &rules);
    attacker.naval_coordination = 0.50; // +50% coordination
    let boosted = hit_chance(WeaponKind::LightGun, &attacker, &target, &rules);
    assert!((boosted - base * 1.50).abs() < 1e-5);
}

#[test]
fn positioning_bonus_increases_positioning_effects() {
    let d = aoww_data::defines::Defines::default();
    let s1 = ship(1, 0, ShipRole::Screen, stats(10.0, 30.0, 3.0, 0.0, 0.0), 100.0);
    let s2 = ship(2, 1, ShipRole::Screen, stats(10.0, 30.0, 3.0, 0.0, 0.0), 100.0);
    let live = NavalEngagement::new(7, 0, [std::slice::from_ref(&s1), std::slice::from_ref(&s2)]);
    let base_pos = live.positioning([std::slice::from_ref(&s1), std::slice::from_ref(&s2)], &d)[0].positioning;

    let mut s1_boosted = s1;
    s1_boosted.positioning_bonus = 0.15;
    let boosted_pos = live.positioning([&[s1_boosted], &[s2]], &d)[0].positioning;
    assert!((boosted_pos - (base_pos + 0.15).min(1.0)).abs() < 1e-5);
}

#[test]
fn naval_critical_score_chance_factor_increases_critical_damage() {
    let rules = BattleRules {
        base_hit_chance: 1.0,
        min_hit_chance: 1.0,
        max_hit_chance: 1.0,
        damage_scale: 1.0,
        damage_randomness: 0.0,
        crit_chance: 0.5,
        crit_mult: 2.0,
        piercing_critical: [1.0; 6],
        night: false,
        ..Default::default()
    };
    let normal_attacker = ship(1, 0, ShipRole::Capital, stats(10.0, 30.0, 0.0, 10.0, 0.0), 100.0);
    let mut boosted_attacker = ship(1, 0, ShipRole::Capital, stats(10.0, 30.0, 0.0, 10.0, 0.0), 100.0);
    boosted_attacker.critical_score_chance_factor = 1.0;
    let target = ship(2, 1, ShipRole::Capital, stats(10.0, 30.0, 0.0, 0.0, 0.0), 1000.0);

    let empty = BTreeSet::new();
    let mut total_normal = 0.0;
    let mut total_boosted = 0.0;
    for seed in 0..50 {
        let r_norm = resolve_naval_battle_with_detection(
            &ctx(seed),
            std::slice::from_ref(&normal_attacker),
            std::slice::from_ref(&target),
            &rules,
            [&empty, &empty],
        );
        let r_boost = resolve_naval_battle_with_detection(
            &ctx(seed),
            std::slice::from_ref(&boosted_attacker),
            std::slice::from_ref(&target),
            &rules,
            [&empty, &empty],
        );
        total_normal += r_norm.sides[1].ships[0].damage_taken;
        total_boosted += r_boost.sides[1].ships[0].damage_taken;
    }
    assert!(total_boosted > total_normal * 1.1, "critical_score_chance_factor deals significantly more damage through criticals");
}
