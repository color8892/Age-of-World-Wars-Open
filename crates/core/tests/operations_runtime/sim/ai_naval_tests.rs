//! The country AI's naval invasions (docs/ai.md#ai-naval-invasion).

use super::FULL;
use super::Landing;
use super::NO_HOP;
use super::NONE;
use super::WarMode;
use super::World;
use crate::sim::CountryId;
use aoww_core::sim::test_planners::ai_naval_invasions;
use aoww_core::sim::test_runtime::ai_naval_fixture_port;
use aoww_sim_ai::ai_naval::ai_naval_land_component;
use aoww_sim_ai::ai_naval::ai_naval_lease;
use aoww_sim_ai::ai_naval::land_contact_for_test;
use aoww_sim_naval_air::sea_supply::port_capacity100;

/// Germany with healthy divisions on its coast, at war with the USA (no land contact).
fn fixture() -> Option<(World, u16, u16, Vec<u32>)> {
    let (mut w, data) = crate::testkit::real_world(WarMode::None)?;
    let (ger, usa) = (data.tag("GER").unwrap(), data.tag("USA").unwrap());
    let home = ai_naval_land_component(&w, ger, w.capital[ger as usize].raw());
    let port = crate::sim::logistics_runtime::naval_base_provinces(&w)
        .into_iter()
        .find(|&p| w.controller[p as usize] == ger && home[p as usize] && port_capacity100(&w, p) > 0)
        .unwrap();
    let mut ids = Vec::new();
    for d in w.divisions.iter_mut().filter(|d| d.owner == ger) {
        d.loc = port;
        d.next = NO_HOP;
        d.progress_m = 0;
        d.strength = FULL;
        d.org = FULL;
        d.manual = false;
        d.army = NONE;
        ids.push(d.id);
    }
    assert!(ids.len() >= 8);
    w.pools.convoys[ger as usize] = 1000;
    w.wars.declare(ger, usa);
    w.day = 5;
    // Put the positive fixture at the port selected by the actual physical
    // route scorer, rather than assuming the first historical port is optimal.
    let embark = ai_naval_fixture_port(&w, ger).expect("a reachable American objective from a German port");
    for d in w.divisions.iter_mut().filter(|d| d.owner == ger) {
        d.loc = embark;
    }
    Some((w, ger, usa, ids))
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn an_enemy_reachable_only_by_sea_gets_a_plan_aimed_at_its_coast() {
    let Some((mut w, ger, usa, _)) = fixture() else { return };
    w.day = 5;
    ai_naval_invasions(&mut w);
    let plan = w.naval.invasions.iter().find(|p| p.owner == ger).expect("an invasion is planned");
    assert_eq!(w.controller[plan.target as usize], usa, "the target is held by the enemy");
    assert!(w.st.map.defs[plan.target as usize].coastal);
    assert!(
        !plan.divisions.is_empty()
            && plan.divisions.len() <= crate::sim::naval_invasion::naval_invasion_division_cap(&w, CountryId(ger)) as usize
    );
    for &id in &plan.divisions {
        let d = w.divisions.iter().find(|d| d.id == id).unwrap();
        assert!(d.manual, "the chosen divisions wait on the coast");
    }
    // One plan at a time.
    let n = w.naval.invasions.len();
    w.day = 10;
    ai_naval_invasions(&mut w);
    assert_eq!(w.naval.invasions.len(), n);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn no_convoys_and_player_control_block_plans_but_a_land_front_only_limits_the_spare_wave() {
    let Some((mut w, ger, _, _)) = fixture() else { return };
    w.day = 5;
    w.pools.convoys[ger as usize] = 0;
    ai_naval_invasions(&mut w);
    assert!(w.naval.invasions.iter().all(|p| p.owner != ger), "no ships, no plan");
    w.pools.convoys[ger as usize] = 1000;
    w.training_state.recruit_manual[ger as usize] = true;
    ai_naval_invasions(&mut w);
    assert!(w.naval.invasions.iter().all(|p| p.owner != ger), "a country someone plays is left alone");
    w.training_state.recruit_manual[ger as usize] = false;
    // A land war now permits a limited flanking operation with spare divisions.
    let pol = (0..w.st.n_countries as u16).find(|&c| land_contact_for_test(&w, ger, c)).unwrap();
    w.wars.declare(ger, pol);
    ai_naval_invasions(&mut w);
    let plan = w.naval.invasions.iter().find(|p| p.owner == ger).expect("spare divisions may open another front");
    let field = w.divisions.iter().filter(|d| d.owner == ger && d.strength > 0).count();
    assert!(plan.divisions.len() <= field - field * 3 / 4, "the existing land front keeps its reserves");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_ready_plan_sails_and_a_plan_that_cannot_sail_gives_its_divisions_back() {
    let Some((mut w, ger, _, _)) = fixture() else { return };
    w.day = 5;
    ai_naval_invasions(&mut w);
    let plan = w.naval.invasions.iter().find(|p| p.owner == ger).unwrap().clone();
    let origins: Vec<_> = w.divisions.iter().filter(|d| plan.divisions.contains(&d.id)).map(|d| d.loc).collect();
    crate::testkit::route::seed_route_control(&mut w, ger, &origins, plan.target);
    // Preparation done: it sails.
    w.naval.invasions.iter_mut().for_each(|p| p.days_left = 0);
    w.day = 10;
    ai_naval_invasions(&mut w);
    assert!(w.logistics.transit.sailings.iter().any(|s| s.owner == ger && plan.divisions.contains(&s.division)), "the plan sails");
    assert!(
        plan.divisions.iter().all(|id| w.logistics.transit.sailings.iter().any(|s| s.owner == ger && s.division == *id)),
        "the accepted operation leaves preparation; a disjoint next wave may already prepare"
    );
    assert!(w.naval.invasions.iter().filter(|p| p.owner == ger).all(|p| p.divisions.iter().all(|id| !plan.divisions.contains(id))));

    // Another world: the convoys are gone when it is ready.
    let (mut w, ger, _, _) = fixture().unwrap();
    w.day = 5;
    ai_naval_invasions(&mut w);
    let plan = w.naval.invasions.iter().find(|p| p.owner == ger).unwrap().clone();
    w.naval.invasions.iter_mut().for_each(|p| p.days_left = 0);
    w.pools.convoys[ger as usize] = 0;
    w.day = 10;
    ai_naval_invasions(&mut w);
    assert!(w.naval.invasions.is_empty(), "the stuck plan is dropped");
    for &id in &plan.divisions {
        assert!(!w.divisions.iter().find(|d| d.id == id).unwrap().manual, "its divisions are free again");
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn landed_divisions_go_back_to_the_front_ai() {
    let Some((mut w, ger, usa, ids)) = fixture() else { return };
    let source = w.divisions.iter().find(|d| d.id == ids[0]).unwrap().loc;
    let target = crate::sim::logistics_runtime::naval_base_provinces(&w).into_iter().find(|&p| w.controller[p as usize] == usa).unwrap();
    let id = ids[0];
    // Physical landing fixture, still legally foreign territory.
    w.controller[target as usize] = aoww_types::CountryId(ger);
    let d = w.divisions.iter_mut().find(|d| d.id == id).unwrap();
    d.loc = target;
    d.manual = true;
    d.order = NO_HOP;
    ai_naval_lease(&mut w, CountryId(ger), id, source, target);
    w.logistics.transit.landings.push(Landing::new(id, 0, false));
    w.day = 3;
    ai_naval_invasions(&mut w);
    assert!(!w.divisions.iter().find(|d| d.id == id).unwrap().manual);
    let id2 = ids[1];
    let d = w.divisions.iter_mut().find(|d| d.id == id2).unwrap();
    d.loc = target;
    d.manual = true;
    d.order = NO_HOP;
    ai_naval_lease(&mut w, CountryId(ger), id2, source, target);
    w.training_state.recruit_manual[ger as usize] = true;
    ai_naval_invasions(&mut w);
    assert!(w.divisions.iter().find(|d| d.id == id2).unwrap().manual);
}

#[test]
#[cfg_attr(
    any(not(feature = "real-data-tests"), not(feature = "slow-tests")),
    ignore = "long real-data simulation; run with --features real-data-tests,slow-tests (final acceptance)"
)]
fn ai_invasions_are_the_same_for_any_thread_count() {
    let _profile = crate::testkit::profile_test("sim::ai_naval_tests::ai_invasions_are_the_same_for_any_thread_count");
    let Some(_) = fixture() else { return };
    let run = |threads: usize| {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap();
        crate::testkit::profile_pool_install(&pool, || {
            let _profile = crate::testkit::profile_phase(match threads {
                1 => "threads.1",
                _ => "threads.8",
            });
            let (mut w, _, _, _) = fixture().unwrap();
            for _ in 0..70 {
                crate::sim::world_day::step_day(&mut w);
            }
            (crate::sim::world_day::checksum(&w), w.logistics.transit.sailings.len(), w.logistics.transit.landings.len())
        })
    };
    // The one-worker and eight-worker runs each use their own pool.
    let [one, eight] = crate::testkit::per_thread_count([1, 8], run);
    assert_eq!(one, eight);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn with_no_division_on_the_coast_the_nearest_ones_are_marched_to_a_port_and_idle_staged_ones_are_released() {
    let Some((mut w, ger, _, ids)) = fixture() else { return };
    let inland: Vec<u32> = (0..w.controller.len())
        .filter(|&p| w.st.is_land(p) && !w.st.map.defs[p].coastal && w.controller[p] == ger)
        .map(|p| p as u32)
        .collect();
    for (i, id) in ids.iter().enumerate() {
        w.divisions.iter_mut().find(|d| d.id == *id).unwrap().loc = inland[i % inland.len()];
    }
    w.day = 5;
    ai_naval_invasions(&mut w);
    assert!(w.naval.invasions.iter().all(|p| p.owner != ger), "nobody is on the coast yet");
    let cap = crate::sim::naval_invasion::naval_invasion_division_cap(&w, CountryId(ger)) as usize;
    let staged: Vec<(u32, u32)> = w.divisions.iter().filter(|d| d.owner == ger && d.manual).map(|d| (d.id, d.order)).collect();
    assert!(!staged.is_empty() && staged.len() <= cap, "up to the plan cap are sent: {staged:?}");
    let port = staged[0].1;
    assert!(staged.iter().all(|&(_, o)| o == port), "all to the same port");
    assert!(w.st.map.defs[port as usize].coastal && w.controller[port as usize] == ger);
    // Looking again while they march does not send more.
    w.day = 10;
    ai_naval_invasions(&mut w);
    assert_eq!(w.divisions.iter().filter(|d| d.owner == ger && d.manual).count(), staged.len());
    // They arrive, and the next look turns them into a plan.
    for &(id, _) in &staged {
        let d = w.divisions.iter_mut().find(|d| d.id == id).unwrap();
        d.loc = port;
    }
    w.day = 15;
    ai_naval_invasions(&mut w);
    assert!(w.naval.invasions.iter().any(|p| p.owner == ger), "the staged divisions are planned for");
    // Staged divisions left with nothing to do (the ships are gone) go back to the front AI.
    let (mut w2, ger2, _, ids2) = fixture().unwrap();
    for &id in &ids2 {
        let d = w2.divisions.iter_mut().find(|d| d.id == id).unwrap();
        d.manual = true;
        d.order = d.loc;
    }
    let target = crate::sim::logistics_runtime::naval_base_provinces(&w2)
        .into_iter()
        .find(|&p| w2.controller[p as usize] != ger2 && w2.st.map.defs[p as usize].coastal)
        .unwrap();
    for id in ids2 {
        let port = w2.divisions.iter().find(|d| d.id == id).unwrap().loc;
        ai_naval_lease(&mut w2, CountryId(ger2), id, port, target);
    }
    w2.pools.convoys[ger2 as usize] = 0;
    w2.day = 5;
    ai_naval_invasions(&mut w2);
    assert!(w2.divisions.iter().filter(|d| d.owner == ger2).all(|d| !d.manual), "idle manual divisions are released");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn manual_divisions_that_were_not_staged_by_the_ai_are_left_alone() {
    let Some((mut w, ger, _, ids)) = fixture() else { return };
    w.pools.convoys[ger as usize] = 0;
    // Under manual control with no order at all (e.g. a garrison placed by a script): not ours.
    w.divisions.iter_mut().find(|d| d.id == ids[0]).unwrap().manual = true;
    w.day = 5;
    ai_naval_invasions(&mut w);
    assert!(w.divisions.iter().find(|d| d.id == ids[0]).unwrap().manual);
}
