//! Deferred real battle-hour reserve receipts and deterministic daily reduction.
use super::super::Division;
use super::super::DivisionKind;
use super::super::FULL;
use super::super::NO_HOP;
use super::super::NONE;
use super::super::WarMode;
use super::super::WeatherCondition;
use super::super::World;
use aoww_core::sim::test_runtime::settle_land_combat_intel;
use aoww_core::testkit::scenarios::battle_one;
use aoww_core::testkit::steps::tick_intel_source_pools;
use aoww_sim_intel::intel_sources::source_intel_levels;
use aoww_sim_land::combat::BattleView;
use aoww_sim_land::combat::CombatExtras;
use aoww_sim_land::combat::LandCombatIntelReceipt;
use aoww_sim_land::combat::ReserveView;
use aoww_sim_land::combat::View;
use aoww_sim_land::combat::index_divisions;
use std::collections::HashMap;
use std::sync::Arc;

fn fixture() -> (World, usize) {
    fixture_with_tags(&["GER", "POL"])
}
fn fixture_with_tags(tags: &[&str]) -> (World, usize) {
    let data = crate::testkit::grid_data(12, 6, tags, 2, 2);
    let mut w = crate::sim::new_world(Arc::new(crate::testkit::grid_map(12, 6, 0)), &data, WarMode::None, 1.0);
    for ideas in &mut w.politics.ideas {
        ideas.clear();
    }
    w.people.country_leaders.fill(None);
    w.divisions.clear();
    w.wars.declare(0, 1);
    let target = (1..w.controller.len())
        .find(|&p| w.controller[p] == 1 && w.st.map.neighbors(p).iter().any(|&q| w.controller[q as usize] == 0))
        .unwrap();
    let from = *w.st.map.neighbors(target).iter().find(|&&q| w.controller[q as usize] == 0).unwrap();
    for id in 100..103 {
        w.divisions.push(Division {
            id,
            owner: aoww_types::CountryId(0),
            loc: from,
            next: target as u32,
            strength: FULL,
            org: FULL,
            kind: DivisionKind::Infantry,
            manual: true,
            front: aoww_types::CountryId(1),
            army: NONE,
            order: NO_HOP,
            ..Default::default()
        });
    }
    for id in 200..204 {
        w.divisions.push(Division {
            id,
            owner: aoww_types::CountryId(1),
            loc: target as u32,
            next: NO_HOP,
            strength: FULL,
            org: FULL,
            kind: DivisionKind::Infantry,
            manual: true,
            front: aoww_types::CountryId(NONE),
            army: NONE,
            order: NO_HOP,
            ..Default::default()
        });
    }
    // Both sides retain one actual preceding-hour front-line division. The
    // remaining organized candidates are waiting reserves, not width overflow:
    // admission chance is zero, although there is still room on the line.
    let df = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
    df.reinforce_chance = 0.0;
    df.speed_reinforcement_bonus = 0.0;
    df.army_initiative_reinforce_factor = 0.0;
    (w, target)
}

fn battle_receipts(w: &World, province: usize, hour: u32) -> (Vec<LandCombatIntelReceipt>, Vec<i32>) {
    let (receipts, org, _) = battle_damage(w, province, hour, &[]);
    (receipts, org)
}

fn battle_damage(
    w: &World,
    province: usize,
    hour: u32,
    abilities: &[(u32, crate::sim::army_abilities::AbilityCombatModifiers)],
) -> (Vec<LandCombatIntelReceipt>, Vec<i32>, Vec<i32>) {
    battle_damage_with_proxies(w, province, hour, abilities, &[])
}

fn battle_damage_with_proxies(
    w: &World,
    province: usize,
    hour: u32,
    abilities: &[(u32, crate::sim::army_abilities::AbilityCombatModifiers)],
    proxies: &[(u32, u16)],
) -> (Vec<LandCombatIntelReceipt>, Vec<i32>, Vec<i32>) {
    let n = w.st.map.num_provinces();
    let nc = w.st.n_countries;
    let zero_n = vec![0i32; n];
    let zero_u8 = vec![0u8; n];
    let zero_c = vec![0i32; nc];
    let weather = vec![WeatherCondition::Clear; n];
    let view = View {
        st: &w.st,
        wars: &w.wars,
        controller: &w.controller,
        prov_def: &zero_n,
        soft_attack: &w.research.tech_soft_attack,
        defense: &w.research.tech_defense,
        cas: &zero_c,
        weather: &weather,
        land_forts: &zero_u8,
        coastal_forts: &zero_u8,
        prov_entrench: &zero_u8,
        zone_air_superiority: &[],
        air_wings: &[],
    };
    let mut start = vec![0; n + 1];
    let mut list = vec![0; w.divisions.len()];
    let mut fill = vec![0; n + 1];
    index_divisions(&w.divisions, &mut start, &mut list, &mut fill);
    let engaged = w.divisions.iter().map(|d| u8::from(d.id == 100 || d.id == 200)).collect::<Vec<_>>();
    let previous_front = w.divisions.iter().map(|d| if d.id == 100 || d.id == 200 { province as u32 } else { NO_HOP }).collect::<Vec<_>>();
    let mut active_battles = vec![0u8; n];
    active_battles[province] = 1;
    let mut fought = vec![u32::MAX; w.divisions.len()];
    let mut org = vec![0; w.divisions.len()];
    let mut strength = vec![0; w.divisions.len()];
    let ledger = std::cell::RefCell::new(Vec::new());
    let named = HashMap::new();
    {
        let bt = BattleView {
            targeted_combat: &[],
            extras: CombatExtras {
                country_mods: &w.countries.country_mods,
                ability_combat: abilities,
                volunteer_belligerents: proxies,
                ..Default::default()
            },
            peace_credit: None,
            intel_credit: Some(&ledger),
            active_ciphers: &[],
            paradrops: &[],
            day: w.day,
            landings: &[],
            hour,
            divisions: &w.divisions,
            div_start: &start,
            div_list: &list,
            tc: &[],
            named_combat: &named,
            orders: &w.combat.order_fields,
            dmg_org: aoww_core::testkit::atomic_slices::atomic_i32(&mut org),
            dmg_str: aoww_core::testkit::atomic_slices::atomic_i32(&mut strength),
            reserve: Some(ReserveView {
                engaged: &engaged,
                previous_front: &previous_front,
                active_battles: &active_battles,
                fought: aoww_core::testkit::atomic_slices::atomic_u32(&mut fought),
            }),
        };
        let _ = battle_one(&view, &bt, province, 0);
    }
    (ledger.into_inner(), org, strength)
}

#[test]
fn actual_battle_hour_intel_keeps_volunteer_sender_as_target_and_receiver_as_war_proxy() {
    let (mut w, p) = fixture_with_tags(&["GER", "POL", "FRA"]);
    assert!(w.st.n_countries > 2);
    let mut proxies = Vec::new();
    for d in &mut w.divisions {
        if d.owner == 1 {
            d.owner = aoww_types::CountryId(2);
            proxies.push((d.id, 1));
        }
    }
    assert!(!w.wars.at_war(0, 2));
    let (rows, org, _) = battle_damage_with_proxies(&w, p, 7, &[], &proxies);
    let row = rows.iter().find(|r| r.observer == 0 && r.target == 2).unwrap();
    assert_eq!((row.observer_belligerent, row.target_belligerent, row.committed, row.reserve), (0, 1, 1, 3));
    assert!(org[0] > 0 && org[3] > 0, "real volunteer frontage exchanged fire");
    settle_land_combat_intel(&mut w, rows);
    assert!(w.intel.source_pools.iter().any(|r| r.observer == 0 && r.target == 2 && r.pending_micro[1] > 0));
    assert!(w.intel.source_pools.iter().any(|r| r.observer == 2 && r.target == 0 && r.pending_micro[1] > 0));
    assert!(
        !w.intel.source_pools.iter().any(|r| r.target == 1 || r.observer == 1),
        "receiver identity must not replace the real equipment owner"
    );
}

#[test]
fn actual_combat_applies_ability_org_immunity_and_extra_physical_losses_to_its_division_only() {
    let (w, p) = fixture();
    let before = crate::testkit::world_bytes(&w);
    let (plain_receipts, plain_org, plain_str) = battle_damage(&w, p, 7, &[]);
    assert!(plain_org[0] > 0 && plain_str[0] > 0, "real opposing fire must cause both damage types");
    let abilities = [(100, crate::sim::army_abilities::AbilityCombatModifiers { org_damage: -1.0, str_damage: 0.6, ..Default::default() })];
    let (active_receipts, active_org, active_str) = battle_damage(&w, p, 7, &abilities);
    assert_eq!(active_org[0], 0);
    assert!(active_str[0] > plain_str[0]);
    assert_eq!(&active_org[1..], &plain_org[1..]);
    assert_eq!(&active_str[1..], &plain_str[1..]);
    assert_eq!(active_receipts.len(), plain_receipts.len(), "damage modifiers do not create duplicate fighting receipts");
    assert_eq!(crate::testkit::world_bytes(&w), before, "parallel combat inputs remain read-only");
}

#[test]
fn combat_intel_real_hour_counts_waiting_enemy_reserves_and_requires_two_fighting_sides() {
    let (mut w, p) = fixture();
    let (rows, damage) = battle_receipts(&w, p, 7);
    assert_eq!(rows.len(), 2);
    let attacking = rows.iter().find(|r| r.observer == 0 && r.target == 1).unwrap();
    assert_eq!((attacking.committed, attacking.reserve, attacking.hour), (1, 3, 7));
    let defending = rows.iter().find(|r| r.observer == 1 && r.target == 0).unwrap();
    assert_eq!((defending.committed, defending.reserve), (1, 2));
    assert!(damage[0] > 0 && damage[3] > 0, "actual admitted front lines exchanged fire");
    assert!(
        damage.iter().enumerate().all(|(i, &d)| i == 0 || i == 3 || d == 0),
        "waiting divisions were not mistaken for committed frontage"
    );
    settle_land_combat_intel(&mut w, rows);
    let df = &w.st.intel_data.visibility.sources.coefficients;
    let yield_of = |reserve: f64| {
        (df["LAND_COMBAT_ARMY_INTEL_OVER_OPPONENT_PER_INSTANCE"]
            + df["LAND_COMBAT_ARMY_INTEL_OVER_OPPONENT_PER_COMITTED_DIVISIONS"]
            + reserve * df["LAND_COMBAT_ARMY_INTEL_OVER_OPPONENT_PER_RESERVE_DIVISIONS"])
            * df["LAND_COMBAT_ARMY_INTEL_FACTOR"]
    };
    for (observer, target, reserve) in [(0, 1, 3.0), (1, 0, 2.0)] {
        let pool = w.intel.source_pools.iter().find(|r| r.observer == observer && r.target == target && r.source == 0).unwrap();
        assert_eq!(pool.pending_micro[1], (yield_of(reserve) * 1_000_000.0).round() as u64);
        assert_eq!([pool.pending_micro[0], pool.pending_micro[2], pool.pending_micro[3]], [0; 3]);
    }
    let (mut peaceful, p) = fixture();
    peaceful.wars.end(0, 1);
    let (rows, _) = battle_receipts(&peaceful, p, 7);
    assert!(rows.is_empty());
    settle_land_combat_intel(&mut peaceful, rows);
    assert!(peaceful.intel.source_pools.is_empty());
    let (mut unopposed, p) = fixture();
    unopposed.divisions.retain(|d| d.owner == 0);
    let (rows, _) = battle_receipts(&unopposed, p, 7);
    assert!(rows.is_empty(), "an unopposed advance is not a two-sided battle");
    settle_land_combat_intel(&mut unopposed, rows);
    assert!(unopposed.intel.source_pools.is_empty());
}

#[test]
fn combat_intel_actual_hour_receipts_ignore_reordering_and_duplicates_in_daily_pool() {
    let (w, p) = fixture();
    let mut actual = Vec::new();
    for hour in [4, 5, 6, 7] {
        actual.extend(battle_receipts(&w, p, hour).0);
    }
    assert_eq!(actual.len(), 8, "both real sides generated each hour's receipt");
    let mut reversed = actual.clone();
    reversed.reverse();
    let duplicate = reversed.clone();
    reversed.extend(duplicate);
    let mut ordered = w.clone();
    let mut reordered = w.clone();
    settle_land_combat_intel(&mut ordered, actual);
    settle_land_combat_intel(&mut reordered, reversed);
    assert_eq!(
        ordered.intel.source_pools, reordered.intel.source_pools,
        "daily raw gain is independent of worker arrival order and duplicate receipts"
    );
    assert_eq!(ordered.intel.source_pools.len(), 2);
    let one_hour = 18_000u64;
    let observer = ordered.intel.source_pools.iter().find(|r| r.observer == 0 && r.target == 1).unwrap();
    assert_eq!(observer.pending_micro[1], 4 * one_hour, "four actual hourly contributions, not eight duplicate contributions");
    tick_intel_source_pools(&mut ordered);
    tick_intel_source_pools(&mut reordered);
    assert_eq!(ordered.intel.source_pools, reordered.intel.source_pools);
    assert_eq!(crate::sim::world_day::checksum(&ordered), crate::sim::world_day::checksum(&reordered));
    let expected = 0.25 * 0.072_f64.ln_1p() + 0.072 / 10.0;
    assert!(
        (source_intel_levels(&ordered, 0, 1, 0)[1] - expected).abs() < 2e-6,
        "native daily aggregation sees the total real hourly yield exactly once"
    );
}
