use super::super::Arc;
use super::super::ArmyPlan;
use super::super::BattleView;
use super::super::Command;
use super::super::CommandError;
use super::super::CountryId;
use super::super::DivisionKind;
use super::super::FULL;
use super::super::HashMap;
use super::super::LineKind;
use super::super::NO_HOP;
use super::super::NO_SLOT;
use super::super::NONE;
use super::super::PlanKind;
use super::super::WarMode;
use super::super::World;
use super::super::province_away;
use super::super::save_path;
use super::super::world;
use aoww_core::testkit::scenarios::division_upkeep;
use aoww_core::testkit::scenarios::refresh_country_mods;
use aoww_core::testkit::steps::declare_war;
use aoww_sim_land::combat::side::Side;

#[test]
fn drawn_plan_stop_and_chain_deletion_clear_orders_and_descendants() {
    let (mut w, _) = crate::testkit::world(WarMode::None);
    let owner = 0;
    let id = w.divisions.iter().find(|d| d.owner == owner).unwrap().id;
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::BattlePlan(crate::sim::BattlePlanCommand::CreateBattlePlan {
            owner: CountryId(owner),
            kind: LineKind::Front,
            points: vec![1, 13],
            divisions: vec![id],
            parent: None,
        })],
    );
    let root = w.army_command.battle_plans[0].id;
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::BattlePlan(crate::sim::BattlePlanCommand::CreateBattlePlan {
            owner: CountryId(owner),
            kind: LineKind::Offensive,
            points: vec![7],
            divisions: vec![],
            parent: Some(root),
        })],
    );
    let first = w.army_command.battle_plans[1].id;
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::BattlePlan(crate::sim::BattlePlanCommand::CreateBattlePlan {
            owner: CountryId(owner),
            kind: LineKind::Offensive,
            points: vec![8],
            divisions: vec![],
            parent: Some(first),
        })],
    );
    let second = w.army_command.battle_plans[2].id;
    // Removing the intermediate advance keeps and reconnects the later one.
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::BattlePlan(crate::sim::BattlePlanCommand::DeleteBattlePlan { owner: CountryId(owner), plan_id: first })],
    );
    assert_eq!(w.army_command.battle_plans.iter().find(|p| p.id == second).unwrap().parent, Some(root));
    w.wars.declare(owner, 1);
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::BattlePlan(crate::sim::BattlePlanCommand::ExecuteBattlePlans { owner: CountryId(owner), execute: true })],
    );
    assert_eq!(w.divisions.iter().find(|d| d.id == id).unwrap().order, 8);
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::BattlePlan(crate::sim::BattlePlanCommand::ExecuteBattlePlans { owner: CountryId(owner), execute: false })],
    );
    let d = w.divisions.iter().find(|d| d.id == id).unwrap();
    assert_eq!((d.order, d.next, d.order_slot, d.progress_m), (NO_HOP, NO_HOP, NO_SLOT, 0));
    let loc = d.loc;
    crate::sim::world_day::step_day(&mut w);
    assert_eq!(w.divisions.iter().find(|d| d.id == id).unwrap().loc, loc, "stopping actually holds the division");
    // Rebuild a two-deep chain to test recursive root removal.
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::BattlePlan(crate::sim::BattlePlanCommand::CreateBattlePlan {
            owner: CountryId(owner),
            kind: LineKind::Offensive,
            points: vec![9],
            divisions: vec![],
            parent: Some(second),
        })],
    );
    assert_eq!(w.army_command.battle_plans.len(), 3);
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::BattlePlan(crate::sim::BattlePlanCommand::DeleteBattlePlan { owner: CountryId(owner), plan_id: root })],
    );
    assert!(w.army_command.battle_plans.is_empty());
}

#[test]
fn drawn_offensive_plans_prepare_and_manual_moves_consume_planning_faster() {
    let (mut w, _) = crate::testkit::world(WarMode::None);
    let owner = 0;
    w.session.human_country = Some(owner);
    let i = w.divisions.iter().position(|d| d.owner == owner).unwrap();
    let id = w.divisions[i].id;
    w.divisions[i].loc = 1;
    w.divisions[i].next = NO_HOP;
    w.divisions[i].progress_m = 0;
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::BattlePlan(crate::sim::BattlePlanCommand::CreateBattlePlan {
            owner: CountryId(owner),
            kind: LineKind::Front,
            points: vec![1, 13],
            divisions: vec![id],
            parent: None,
        })],
    );
    let root = w.army_command.battle_plans[0].id;
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::BattlePlan(crate::sim::BattlePlanCommand::CreateBattlePlan {
            owner: CountryId(owner),
            kind: LineKind::Offensive,
            points: vec![7],
            divisions: vec![],
            parent: Some(root),
        })],
    );
    division_upkeep(&mut w);
    let gain = (w.st.defines.planning_gain * 1000.0).round() as i16;
    assert_eq!(w.divisions[i].planning, gain, "a drawn, unexecuted offensive plan prepares");
    for _ in 0..30 {
        division_upkeep(&mut w);
    }
    let cap = (w.st.defines.planning_max * 1000.0).round() as i16;
    assert_eq!(w.divisions[i].planning, cap);
    // A plan-managed advance decays at the normal rate.
    w.wars.declare(owner, 1);
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::BattlePlan(crate::sim::BattlePlanCommand::ExecuteBattlePlans { owner: CountryId(owner), execute: true })],
    );
    assert_ne!(w.divisions[i].next, NO_HOP);
    division_upkeep(&mut w);
    assert_eq!(w.divisions[i].planning, cap - (w.st.defines.planning_decay * 1000.0).round() as i16);
    // Direct human movement detaches from the plan and uses the original define.
    w.divisions[i].planning = cap;
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::Move { owner: CountryId(owner), divisions: vec![id], target: 2 })],
    );
    division_upkeep(&mut w);
    assert_eq!(w.divisions[i].planning, cap - (w.st.defines.player_order_planning_decay * 1000.0).round() as i16);
    w.session.human_country = None;
    w.divisions[i].planning = cap;
    division_upkeep(&mut w);
    assert_eq!(
        w.divisions[i].planning,
        cap - (w.st.defines.planning_decay * 1000.0).round() as i16,
        "AI-issued commands do not get the player penalty"
    );
}

#[test]
fn planning_uses_country_modifiers_and_restores_them_from_saved_sources() {
    let (mut w, _) = crate::testkit::world(WarMode::None);
    let st = std::sync::Arc::get_mut(&mut w.st).unwrap();
    std::sync::Arc::make_mut(&mut st.idea_data).ideas.insert(
        "planning_spirit".into(),
        crate::ideas_data::IdeaDef {
            modifiers: [("planning_speed".into(), -0.25), ("max_planning".into(), 0.25)].into(),
            ..Default::default()
        },
    );
    std::sync::Arc::make_mut(&mut st.doctrine_data).nodes.insert(
        "planning_doctrine".into(),
        crate::doctrines::DoctrineNode {
            id: "planning_doctrine".into(),
            folder: "land".into(),
            modifiers: [("planning_speed".into(), 0.20), ("max_planning".into(), 0.10)].into(),
            ..Default::default()
        },
    );
    w.politics.ideas[0].push("planning_spirit".into());
    crate::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Country(crate::sim::CountryCommand::SetGrandDoctrine { owner: CountryId(0), doctrine: "planning_doctrine".into() }),
    );
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(crate::sim::CountryCommand::SetGrandDoctrine { owner: CountryId(0), doctrine: "planning_doctrine".into() })],
    );
    let i = w.divisions.iter().position(|d| d.owner == 0).unwrap();
    w.divisions[i].front = aoww_types::CountryId(1);
    w.divisions[i].next = NO_HOP;
    w.divisions[i].progress_m = 0;
    division_upkeep(&mut w);
    assert_eq!(w.divisions[i].planning, 19, "2% base speed with -25% spirit and +20% doctrine");
    for _ in 0..50 {
        division_upkeep(&mut w);
    }
    assert_eq!(w.divisions[i].planning, 650, "30% base +25 and +10 percentage points");
    let path = save_path("planning-modifiers");
    crate::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = w.clone();
    loaded.politics.ideas[0].clear();
    refresh_country_mods(&mut loaded);
    crate::sim::save_state::load_from(&mut loaded, &path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(loaded.countries.country_mods[0], w.countries.country_mods[0]);
    assert_eq!(crate::sim::world_day::checksum(&loaded), crate::sim::world_day::checksum(&w));
    loaded.divisions[i].planning = 0;
    division_upkeep(&mut loaded);
    assert_eq!(loaded.divisions[i].planning, 19);
    loaded.countries.country_mods[0].planning_speed = -2.0;
    division_upkeep(&mut loaded);
    assert_eq!(loaded.divisions[i].planning, 19, "negative speed cannot reverse preparation");
    loaded.countries.country_mods[0].max_planning = -2.0;
    division_upkeep(&mut loaded);
    assert_eq!(loaded.divisions[i].planning, 0, "negative maximum cannot panic the clamp");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn installed_planning_spirit_and_mobile_warfare_affect_daily_preparation() {
    let Some((mut w, data)) = world(WarMode::None) else { return };
    // Isolate the planning modifiers from the independent HQ communications rule.
    Arc::make_mut(&mut w.st).installed_dlcs.remove("Thunder at Our Gates");
    let fra = data.tag("FRA").unwrap();
    let ger = data.tag("GER").unwrap();
    w.politics.ideas[fra as usize] = vec!["FRA_protected_by_the_maginot_line".into()];
    w.research.doctrines.grand_doctrines[fra as usize].clear();
    aoww_core::testkit::steps::refresh_country_mods_of(&mut w, fra);
    assert_eq!(w.countries.country_mods[fra as usize].planning_speed, -0.25);
    assert_eq!(w.countries.country_mods[fra as usize].max_planning, 0.25);
    // Isolate the doctrine from Germany's existing national spirits.
    w.politics.ideas[ger as usize].clear();
    crate::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Country(crate::sim::CountryCommand::SetGrandDoctrine { owner: CountryId(ger), doctrine: "new_mobile_warfare".into() }),
    );
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(crate::sim::CountryCommand::SetGrandDoctrine { owner: CountryId(ger), doctrine: "new_mobile_warfare".into() })],
    );
    assert!((w.countries.country_mods[ger as usize].planning_speed - 0.20).abs() < 1e-6);
    for (owner, gain, cap) in [(fra, 15, 550), (ger, 24, 300)] {
        let i = w.divisions.iter().position(|d| d.owner == owner && d.army == NONE).unwrap();
        w.divisions[i].front = if owner == ger { aoww_types::CountryId(fra) } else { aoww_types::CountryId(ger) };
        w.divisions[i].next = NO_HOP;
        w.divisions[i].progress_m = 0;
        division_upkeep(&mut w);
        assert_eq!(w.divisions[i].planning, gain);
        for _ in 0..50 {
            division_upkeep(&mut w);
        }
        assert_eq!(w.divisions[i].planning, cap);
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn starting_armies_come_from_history_units() {
    let Some((w, data)) = world(WarMode::None) else { return };
    for tag in ["GER", "FRA", "SOV", "JAP"] {
        let c = data.tag(tag).unwrap();
        let oob = data.oob.get(tag).unwrap_or_else(|| panic!("{tag} has no starting army file"));
        let n = w.divisions.iter().filter(|d| d.owner == c).count();
        assert_eq!(n, oob.divisions.len(), "{tag}: every historical division spawns");
        assert!(w.divisions.iter().filter(|d| d.owner == c).all(|d| w.controller[d.loc as usize] == c));
    }
    let ger = data.tag("GER").unwrap();
    assert!(w.divisions.iter().any(|d| d.owner == ger && d.kind == DivisionKind::Armor), "GER fields its Panzer divisions");
}

#[test]
#[cfg_attr(
    any(not(feature = "real-data-tests"), not(feature = "slow-tests")),
    ignore = "long real-data simulation; run with --features real-data-tests,slow-tests (final acceptance)"
)]
fn move_order_reaches_target_and_holds() {
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let d = *w.divisions.iter().find(|d| d.owner == ger).unwrap();
    let target = province_away(&w, d.loc, ger, 6);
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::Move { owner: CountryId(ger), divisions: vec![d.id], target })],
    );
    for _ in 0..30 {
        crate::sim::world_day::step_day(&mut w);
    }
    let now = w.divisions.iter().find(|x| x.id == d.id).unwrap();
    assert_eq!(now.loc, target, "division did not arrive");
    assert!(now.manual && now.order == NO_HOP, "arrived division should hold under player command");
    // Holding: a few more days and it stays put (the AI leaves it alone).
    for _ in 0..10 {
        crate::sim::world_day::step_day(&mut w);
    }
    assert_eq!(w.divisions.iter().find(|x| x.id == d.id).unwrap().loc, target);
}

#[test]
#[cfg_attr(
    any(not(feature = "real-data-tests"), not(feature = "slow-tests")),
    ignore = "long real-data simulation; run with --features real-data-tests,slow-tests (final acceptance)"
)]
fn orders_are_deterministic_across_thread_counts() {
    let Some((base, data)) = world(WarMode::Chaos) else { return };
    let ger = data.tag("GER").unwrap();
    let ids: Vec<u32> = base.divisions.iter().filter(|d| d.owner == ger).map(|d| d.id).take(20).collect();
    let target = province_away(&base, base.capital[ger as usize].raw(), ger, 4);
    let run = |threads: usize| {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap();
        pool.install(|| {
            let mut w = base.clone();
            let _ = crate::sim::world_commands::apply_commands(
                &mut w,
                &[Command::Army(crate::sim::ArmyCommand::Move { owner: CountryId(ger), divisions: ids.clone(), target })],
            );
            for _ in 0..20 {
                crate::sim::world_day::step_day(&mut w);
            }
            crate::sim::world_day::checksum(&w)
        })
    };
    // Both thread counts run side by side (testkit::per_thread_count).
    let [one, eight] = crate::testkit::per_thread_count([1, 8], run);
    assert_eq!(one, eight);
}

#[test]
fn plans_are_found_by_province_and_a_spearhead_forecasts_its_advance() {
    let _backdrop = crate::testkit::synthetic_backdrop();
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let pol = data.tag("POL").unwrap();
    let border: Vec<u32> = (0..w.controller.len() as u32)
        .filter(|&p| {
            w.controller[p as usize] == ger
                && w.st.land[p as usize]
                && w.st.map.neighbors(p as usize).iter().any(|&q| w.controller[q as usize] == pol && w.st.land[q as usize])
        })
        .collect();
    let (a, b) = (border[0], *border.last().unwrap());
    let ids: Vec<u32> = w.divisions.iter().filter(|d| d.owner == ger).take(4).map(|d| d.id).collect();
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::BattlePlan(crate::sim::BattlePlanCommand::CreateBattlePlan {
            owner: CountryId(ger),
            kind: LineKind::Front,
            points: vec![a, b],
            divisions: ids,
            parent: None,
        })],
    );
    let front = w.army_command.battle_plans[0].id;
    assert_eq!(crate::sim::battle_plan::plans_through(&w, CountryId(ger), a), vec![front]);
    assert!(crate::sim::battle_plan::plans_through(&w, CountryId(pol), a).is_empty(), "another country's plans do not count");
    // A spearhead: a route from beside the front into Poland, deep enough for several layers.
    let deep = w.st.map.neighbors(a as usize).iter().copied().find(|&q| w.controller[q as usize] == pol && w.st.land[q as usize]).unwrap();
    let far = {
        let mut seen = std::collections::HashSet::from([deep]);
        let mut layer = vec![deep];
        for _ in 0..4 {
            let mut next = Vec::new();
            for &x in &layer {
                for &q in w.st.map.neighbors(x as usize) {
                    if w.controller[q as usize] == pol && w.st.land[q as usize] && seen.insert(q) {
                        next.push(q);
                    }
                }
            }
            if next.is_empty() {
                break;
            }
            layer = next;
        }
        *layer.first().unwrap()
    };
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::BattlePlan(crate::sim::BattlePlanCommand::CreateBattlePlan {
            owner: CountryId(ger),
            kind: LineKind::Spearhead,
            points: vec![deep, far],
            divisions: Vec::new(),
            parent: None,
        })],
    );
    let spear = w.army_command.battle_plans[1].id;
    assert_eq!(w.army_command.battle_plans[1].parent, Some(front), "hangs off the nearest front line");
    assert_eq!(crate::sim::battle_plan::plans_through(&w, CountryId(ger), far), vec![spear]);
    assert!(crate::sim::battle_plan::plan_forecast(&w, CountryId(ger), spear).is_empty(), "no forecast in peace");
    w.wars.declare(ger, pol);
    let steps = crate::sim::battle_plan::plan_forecast(&w, CountryId(ger), spear);
    assert!(steps.len() >= 2, "the wavefront spreads over several layers");
    assert!(steps.windows(2).all(|p| p[0].day < p[1].day), "later layers come later");
    assert!(steps.iter().flat_map(|s| &s.provinces).all(|&q| w.controller[q as usize] == pol), "only enemy land is forecast");
    let mut all: Vec<u32> = steps.iter().flat_map(|s| s.provinces.clone()).collect();
    let n = all.len();
    all.sort_unstable();
    all.dedup();
    assert_eq!(all.len(), n, "no province appears twice");
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::BattlePlan(crate::sim::BattlePlanCommand::DeleteBattlePlan { owner: CountryId(ger), plan_id: spear })],
    );
    assert!(crate::sim::battle_plan::plans_through(&w, CountryId(ger), far).is_empty());
    assert_eq!(w.army_command.battle_plans.len(), 1, "deleting the spearhead leaves the front line");
}

#[test]
fn planning_grows_at_a_stationary_front_decays_without_and_strengthens_attack() {
    let _backdrop = crate::testkit::synthetic_backdrop();
    let Some((mut w, data)) = world(WarMode::None) else { return };
    // Isolate the planning modifiers from the independent HQ communications rule.
    Arc::make_mut(&mut w.st).installed_dlcs.remove("Thunder at Our Gates");
    let ger = data.tag("GER").unwrap();
    let id = w.divisions.iter().find(|d| d.owner == ger).unwrap().id;
    let mods = w.countries.country_mods[ger as usize];
    let cap = ((w.st.defines.planning_max + mods.max_planning) * 1000.0).round() as i16;
    let gain = (w.st.defines.planning_gain * 1000.0 * (1.0 + mods.planning_speed)).round() as i16;
    let idx = |w: &World| w.divisions.iter().position(|d| d.id == id).unwrap();
    let i = idx(&w);
    w.divisions[i].strength = FULL;
    w.divisions[i].front = aoww_types::CountryId(NONE);
    w.divisions[i].manual = true;
    w.divisions[i].order = 42;
    w.divisions[i].front = aoww_types::CountryId(data.tag("POL").unwrap());
    w.divisions[i].next = NO_HOP;
    w.divisions[i].progress_m = 0;
    division_upkeep(&mut w);
    assert_eq!(w.divisions[i].planning, gain, "one day under an order");
    for _ in 0..100 {
        division_upkeep(&mut w);
    }
    assert_eq!(w.divisions[i].planning, cap, "capped at PLANNING_MAX");
    w.divisions[i].order = NO_HOP;
    w.divisions[i].front = aoww_types::CountryId(NONE);
    division_upkeep(&mut w);
    assert_eq!(w.divisions[i].planning, cap - (w.st.defines.planning_decay * 1000.0).round() as i16, "decays without an order");
    for _ in 0..100 {
        division_upkeep(&mut w);
    }
    assert_eq!(w.divisions[i].planning, 0);
    // The bonus reaches the attack numbers.
    let df = w.st.defines.clone();
    let soft_attack = |w: &World| {
        let (mut a, mut b) = (vec![0i32; w.divisions.len()], vec![0i32; w.divisions.len()]);
        let bt = BattleView {
            peace_credit: None,
            intel_credit: None,
            targeted_combat: &[],
            extras: Default::default(),
            active_ciphers: &[],
            paradrops: &[],
            day: 0,
            landings: &[],
            hour: 0,
            divisions: &w.divisions,
            div_start: &[],
            div_list: &[],
            tc: &w.countries.template_combat,
            named_combat: &aoww_core::sim::test_runtime::named_division_combat(w),
            orders: &w.combat.order_fields,
            dmg_org: aoww_core::testkit::atomic_slices::atomic_i32(&mut a),
            dmg_str: aoww_core::testkit::atomic_slices::atomic_i32(&mut b),
            reserve: None,
        };
        Side::new(&bt, &df, &[(idx(w), 1.0, 1.0)], 100.0, &[], &HashMap::new()).front[0].1.soft_attack
    };
    let plain = soft_attack(&w);
    w.divisions[i].planning = 300;
    let planned = soft_attack(&w);
    assert!((planned / plain - 1.3).abs() < 0.01, "30% planning is +30% attack: {plain} -> {planned}");
}

/// T07 acceptance: pausing a plan stops new orders, and the divisions
/// hold where they are ??still under the player's command.
#[test]
#[cfg_attr(all(feature = "real-data-tests", not(feature = "slow-tests")), ignore = "long real-data simulation: final acceptance only")]
fn pausing_a_plan_stops_new_orders() {
    let _backdrop = crate::testkit::synthetic_backdrop();
    let Some((mut w, data)) = crate::testkit::real_world(WarMode::Historical) else { return };
    let ger = data.tag("GER").unwrap();
    let pol = data.tag("POL").unwrap();
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::CreateArmy { owner: CountryId(ger), name: "Army".into() })],
    );
    let army_id = w.army_command.armies.last().unwrap().id;
    let ids: Vec<u32> = w.divisions.iter().filter(|d| d.owner == ger).take(4).map(|d| d.id).collect();
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::AddToArmy { owner: CountryId(ger), army_id, divisions: ids.clone() })],
    );
    declare_war(&mut w, CountryId(ger), CountryId(pol));
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::SetArmyPlan {
            owner: CountryId(ger),
            army_id,
            plan: ArmyPlan { kind: PlanKind::Front, enemy: pol, target: 0, executing: true },
        })],
    );
    crate::sim::world_day::step_day(&mut w);
    // Executing the plan marches the army towards the Polish border: the
    // divisions leave where they stood (a division already on a border
    // province simply holds there).
    let at = |w: &World| -> Vec<u32> { w.divisions.iter().filter(|d| ids.contains(&d.id)).map(|d| d.loc).collect() };
    let start = at(&w);
    for _ in 0..8 {
        crate::sim::world_day::step_day(&mut w);
    }
    let after = at(&w);
    let moved = start.iter().zip(&after).filter(|(a, b)| a != b).count();
    assert!(moved > 0, "the executing plan sets the army marching: {start:?} -> {after:?}");
    assert!(w.divisions.iter().filter(|d| ids.contains(&d.id)).all(|d| d.front == pol), "and the army holds the Polish front");

    // Pause: no new orders, and the divisions stay the player's.
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::SetArmyPlanExecuting { owner: CountryId(ger), army_id, executing: false })],
    );
    crate::sim::world_day::step_day(&mut w);
    for d in w.divisions.iter().filter(|d| ids.contains(&d.id)) {
        assert!(d.manual, "a paused army is still the player's");
        assert_eq!(d.order, NO_HOP, "and holds in place");
        assert_eq!(d.front, NONE, "with no front assignment");
    }
    // Resume: orders come back.
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::SetArmyPlanExecuting { owner: CountryId(ger), army_id, executing: true })],
    );
    crate::sim::world_day::step_day(&mut w);
    assert!(
        w.divisions.iter().filter(|d| ids.contains(&d.id)).any(|d| d.front == pol || d.order != NO_HOP),
        "resuming issues orders again"
    );
}

/// T07 acceptance: a save taken with armies and plans restores them, and
/// disbanding an army hands its divisions back.
#[test]
fn armies_and_plans_survive_a_save() {
    let _backdrop = crate::testkit::synthetic_backdrop();
    let Some((mut w, data)) = crate::testkit::real_world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let recruited = w.people.characters[ger as usize].clone();
    let general = w.people.character_data.characters.iter().position(|c| recruited.contains(&c.id) && c.leader.is_some()).map(|i| i as u32);
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::CreateArmy { owner: CountryId(ger), name: "Panzerarmee".into() })],
    );
    let army_id = w.army_command.armies.last().unwrap().id;
    let ids: Vec<u32> = w.divisions.iter().filter(|d| d.owner == ger).take(2).map(|d| d.id).collect();
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[
            Command::Army(crate::sim::ArmyCommand::AddToArmy { owner: CountryId(ger), army_id, divisions: ids.clone() }),
            Command::Army(crate::sim::ArmyCommand::SetArmyGeneral { owner: CountryId(ger), army_id, general }),
            Command::Army(crate::sim::ArmyCommand::SetArmyPlan {
                owner: CountryId(ger),
                army_id,
                plan: ArmyPlan { kind: PlanKind::Move, enemy: NONE, target: 42, executing: true },
            }),
        ],
    );
    crate::sim::world_day::step_day(&mut w);
    let path = save_path("armies");
    crate::sim::save_state::save_to(&w, &path).unwrap();
    let (mut loaded, _) = crate::testkit::real_world(WarMode::None).unwrap();
    crate::sim::save_state::load_from(&mut loaded, &path).unwrap();
    std::fs::remove_file(&path).ok();
    // The AI countries exercise in armies of their own; the player-made one is found by id.
    let mine = |w: &crate::sim::World| w.army_command.armies.iter().find(|a| a.id == army_id).cloned().unwrap();
    assert_eq!(loaded.army_command.armies.iter().filter(|a| a.name == "Panzerarmee").count(), 1);
    assert_eq!(mine(&loaded).name, "Panzerarmee");
    assert_eq!(mine(&loaded).general, mine(&w).general, "the commander comes back");
    assert_eq!(mine(&loaded).divisions, ids);
    let plan = mine(&loaded).plan.unwrap();
    assert_eq!((plan.kind, plan.target, plan.executing), (PlanKind::Move, 42, true));
    assert_eq!(loaded.army_command.next_army_id, w.army_command.next_army_id);
    assert_eq!(crate::sim::world_day::checksum(&loaded), crate::sim::world_day::checksum(&w));

    // Disbanding hands the divisions back to the AI.
    let _ = crate::sim::world_commands::apply_commands(
        &mut loaded,
        &[Command::Army(crate::sim::ArmyCommand::DeleteArmy { owner: CountryId(ger), army_id })],
    );
    assert!(loaded.army_command.armies.iter().all(|a| a.id != army_id));
    assert!(
        loaded.divisions.iter().filter(|d| ids.contains(&d.id)).all(|d| d.army == NONE && !d.manual),
        "its divisions go back to the AI"
    );
}

#[test]
fn invalid_battle_plan_commands_return_structured_errors() {
    use crate::sim::BattlePlanCommand;

    let (mut w, _) = crate::testkit::world(WarMode::None);
    let empty_area = Command::BattlePlan(BattlePlanCommand::CreateBattlePlan {
        owner: CountryId(0),
        kind: LineKind::AreaDefense,
        points: Vec::new(),
        divisions: Vec::new(),
        parent: None,
    });
    assert_eq!(
        crate::sim::world_commands::try_apply_command(&mut w, &empty_area),
        Err(CommandError::Invalid("invalid area defense provinces"))
    );
    let outcome = crate::sim::world_commands::apply_commands(&mut w, &[empty_area]);
    assert_eq!(outcome.rejected.len(), 1);
    assert_eq!(outcome.rejected[0], (0, CommandError::Invalid("invalid area defense provinces")));

    let missing_parent = Command::BattlePlan(BattlePlanCommand::CreateBattlePlan {
        owner: CountryId(0),
        kind: LineKind::Offensive,
        points: vec![7],
        divisions: Vec::new(),
        parent: Some(999_999),
    });
    assert_eq!(crate::sim::world_commands::try_apply_command(&mut w, &missing_parent), Err(CommandError::NotFound("parent battle plan")));

    let missing_divs = Command::BattlePlan(BattlePlanCommand::CreateBattlePlan {
        owner: CountryId(0),
        kind: LineKind::Front,
        points: vec![1, 13],
        divisions: vec![999_999],
        parent: None,
    });
    assert_eq!(
        crate::sim::world_commands::try_apply_command(&mut w, &missing_divs),
        Err(CommandError::Invalid("battle plan has no owned divisions"))
    );

    let missing_delete = Command::BattlePlan(BattlePlanCommand::DeleteBattlePlan { owner: CountryId(0), plan_id: 999_999 });
    assert_eq!(crate::sim::world_commands::try_apply_command(&mut w, &missing_delete), Err(CommandError::NotFound("battle plan")));

    let bad_owner = Command::BattlePlan(BattlePlanCommand::ExecuteBattlePlans { owner: CountryId(u16::MAX), execute: true });
    assert_eq!(crate::sim::world_commands::try_apply_command(&mut w, &bad_owner), Err(CommandError::InvalidOwner(CountryId(u16::MAX))));
}
