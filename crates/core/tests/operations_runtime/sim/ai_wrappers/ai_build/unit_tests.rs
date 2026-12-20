use crate::country_ai::BuildingKind;
use crate::country_ai::Project;
use crate::sim::WarMode;
use crate::testkit::grid_data;
use crate::testkit::grid_map;
use aoww_core::sim::World;
use aoww_core::sim::test_runtime::ai_fort_heap;
use aoww_core::sim::test_runtime::ai_fort_project;
use aoww_core::sim::test_runtime::ai_infrastructure_project;
use aoww_core::sim::test_runtime::ai_infrastructure_project_in;
use aoww_core::testkit::scenarios::add_victory_points;
use aoww_sim_ai::ai_build::FORT_LEVEL_TENSE;
use aoww_sim_ai::ai_build::FORT_LEVEL_WAR;
use aoww_sim_ai::ai_build::INFRA_GAP;
use std::cmp::Reverse;
use std::sync::Arc;

fn synthetic_two_country_world() -> World {
    // 12x6 grid -> 2x2=4 columns of 3x3 states; cols 0..6 belong to GER (0), cols 6..12 to POL (1).
    let data = grid_data(12, 6, &["GER", "POL"], 2, 2);
    crate::sim::new_world(Arc::new(grid_map(12, 6, 0)), &data, WarMode::None, 1.0)
}

#[test]
fn fort_project_distinguishes_war_tense_and_ally_borders() {
    let mut w = synthetic_two_country_world();
    // At peace with a non-ally neighbor, `at_war = true` finds nothing because no war is active.
    assert!(ai_fort_project(&w, 0, true, &[]).is_none());

    // At peace with `at_war = false`, a non-ally border is fortified up to FORT_LEVEL_TENSE (3).
    let mut queue = Vec::new();
    for _ in 0..FORT_LEVEL_TENSE {
        let p = ai_fort_project(&w, 0, false, &queue).expect("tense border should be fortified");
        assert_eq!(p.kind, BuildingKind::LandFort);
        assert_eq!(w.controller[p.province as usize], 0);
        queue.push(p);
    }
    // Check that the first chosen border province hits FORT_LEVEL_TENSE and is no longer picked.
    let first_prov = queue[0].province;
    let first_count = queue.iter().filter(|p| p.province == first_prov).count();
    assert!(first_count <= FORT_LEVEL_TENSE as usize);

    // Fill all GER border provinces to FORT_LEVEL_TENSE; peace-time tense target is exhausted.
    let border_provs: Vec<u32> = (0..w.controller.len())
        .filter(|&p| {
            w.controller[p] == 0
                && w.st.is_land(p)
                && w.st.map.neighbors(p).iter().any(|&q| w.controller.get(q as usize).is_some_and(|&c| c == 1))
        })
        .map(|p| p as u32)
        .collect();
    assert!(!border_provs.is_empty());
    for &p in &border_provs {
        w.buildings.land_forts[p as usize] = FORT_LEVEL_TENSE as u8;
    }
    assert!(ai_fort_project(&w, 0, false, &[]).is_none(), "all border provinces reached tense target");

    // Declaring war raises the target to FORT_LEVEL_WAR (6).
    w.wars.declare(0, 1);
    let war_pick = ai_fort_project(&w, 0, true, &[]).expect("war raises fort target to 6");
    assert_eq!(war_pick.kind, BuildingKind::LandFort);
    assert!(border_provs.contains(&war_pick.province));

    // If GER and POL become allies (e.g., puppets under same master or faction) and are at peace,
    // no hostile border exists.
    let mut w_ally = synthetic_two_country_world();
    w_ally.diplomacy.subjects.overlord[1] = Some(0);
    w_ally.diplomacy.subjects.autonomy_state[1] = "autonomy_puppet".into();
    assert!(crate::sim::world_autonomy::is_ally(&w_ally, 0, 1));
    assert!(ai_fort_project(&w_ally, 0, false, &[]).is_none(), "allied border is not fortified");
}

#[test]
fn fort_project_counts_built_damaged_and_non_repair_queued_and_breaks_ties_by_vp_then_id() {
    let mut w = synthetic_two_country_world();
    w.wars.declare(0, 1);

    // Find all GER border provinces (x = 5, y = 0..6 -> provinces 6, 18, 30, 42, 54, 66).
    let mut border_provs: Vec<u32> = (0..w.controller.len())
        .filter(|&p| {
            w.controller[p] == 0
                && w.st.is_land(p)
                && w.st.map.neighbors(p).iter().any(|&q| w.controller.get(q as usize).is_some_and(|&c| c == 1))
        })
        .map(|p| p as u32)
        .collect();
    border_provs.sort_unstable();
    assert!(border_provs.len() >= 4);

    // Raise all other border provinces to FORT_LEVEL_WAR so only the first 4 compete.
    for &p in &border_provs[4..] {
        w.buildings.land_forts[p as usize] = FORT_LEVEL_WAR as u8;
    }

    // Province 0: built 4 + damage 2 = 6 -> at war target, must be skipped.
    let p0 = border_provs[0];
    w.buildings.land_forts[p0 as usize] = 4;
    w.buildings.land_fort_damage[p0 as usize] = 2;

    // Province 1: built 1, plus 1 non-repair queued = effective 2.
    let p1 = border_provs[1];
    w.buildings.land_forts[p1 as usize] = 1;
    let queue = vec![
        Project {
            state: w.st.state_for_province[p1 as usize].raw(),
            province: p1,
            target_province: 0,
            rail_level: 0,
            kind: BuildingKind::LandFort,
            repair: false,
            progress: 0,
        },
        // Repair project on p2 must NOT count toward level.
        Project {
            state: w.st.state_for_province[border_provs[2] as usize].raw(),
            province: border_provs[2],
            target_province: 0,
            rail_level: 0,
            kind: BuildingKind::LandFort,
            repair: true,
            progress: 0,
        },
    ];

    // Province 2 & 3: built 1, no non-repair queued -> effective level 1 (< 2 on p1).
    let p2 = border_provs[2];
    let p3 = border_provs[3];
    w.buildings.land_forts[p2 as usize] = 1;
    w.buildings.land_forts[p3 as usize] = 1;

    // Give p3 higher VP than p2 (clamp at 100 means 150 ties with 100, so test 50 vs 10).
    add_victory_points(&mut w, p2, 10);
    add_victory_points(&mut w, p3, 50);
    let pick = ai_fort_project(&w, 0, true, &queue).expect("p3 should win on higher VP at level 1");
    assert_eq!(pick.province, p3);

    // Now clamp VP at 100 on both p2 and p3: p2 has lower province id so p2 must win tie-break.
    add_victory_points(&mut w, p2, 140); // total 150 -> clamped 100
    add_victory_points(&mut w, p3, 60); // total 110 -> clamped 100
    let pick_clamped = ai_fort_project(&w, 0, true, &queue).expect("p2 should win on lower id when VP clamped at 100");
    assert_eq!(pick_clamped.province, p2);
}

#[test]
fn fort_heap_matches_repeated_fort_project_sequence() {
    let mut w = synthetic_two_country_world();
    w.wars.declare(0, 1);

    let land_provinces: Vec<u32> = (0..w.controller.len()).filter(|&p| w.controller[p] == 0 && w.st.is_land(p)).map(|p| p as u32).collect();

    // Seed some existing forts and VPs to exercise varied priorities.
    if let Some(&p) = land_provinces
        .iter()
        .find(|&&p| w.st.map.neighbors(p as usize).iter().any(|&q| w.controller.get(q as usize).is_some_and(|&c| c == 1)))
    {
        w.buildings.land_forts[p as usize] = 2;
        add_victory_points(&mut w, p, 25);
    }

    let mut heap = ai_fort_heap(&w, 0, true, &[], &land_provinces);
    let mut heap_seq = Vec::new();
    while let Some(Reverse(((level, neg_vp, p), rem))) = heap.pop() {
        heap_seq.push(p);
        if rem > 1 {
            heap.push(Reverse(((level + 1, neg_vp, p), rem - 1)));
        }
    }

    let mut queue = Vec::new();
    let mut direct_seq = Vec::new();
    while let Some(proj) = ai_fort_project(&w, 0, true, &queue) {
        direct_seq.push(proj.province);
        queue.push(proj);
    }

    assert!(!direct_seq.is_empty());
    assert_eq!(heap_seq, direct_seq);
}

#[test]
fn infrastructure_project_respects_ownership_control_core_industry_gap_and_queue() {
    let mut w = synthetic_two_country_world();
    // GER owns states 0, 1 (top-left) and 4, 5 (bottom-left) in 12x6 grid.
    let ger_states: Vec<u32> = (0..w.st.states.len()).filter(|&s| w.state_owner[s] == 0).map(|s| s as u32).collect();
    assert!(ger_states.len() >= 3);
    let s0 = ger_states[0] as usize;
    let s1 = ger_states[1] as usize;
    let s2 = ger_states[2] as usize;

    // Default grid_data has infra=3, bonus=0, damage=0 -> gap = 5 - 3 = 2 (== INFRA_GAP).
    // Set all GER states to no gap first (bonus = 1 -> gap = 1 < INFRA_GAP).
    for &s in &ger_states {
        for &p in &w.st.states[s as usize].provinces {
            w.buildings.infra_bonus[p as usize] = 1;
            w.buildings.infra_damage[p as usize] = 0;
        }
    }
    assert!(ai_infrastructure_project(&w, 0, &[]).is_none(), "gap < INFRA_GAP yields None");

    // s0: gap = 2 (via damage=1 on one province), industry = 4 (2 civ + 2 mil) -> score = 8.
    let p_s0 = w.st.states[s0].provinces[0] as usize;
    w.buildings.infra_damage[p_s0] = 1; // 5 - 3 - 1 + 1 = 2 >= INFRA_GAP
    assert_eq!(INFRA_GAP, 2);

    // s1: gap = 4 (bonus=0, damage=2 -> 5 - 3 - 0 + 2 = 4), industry = 3 -> score = 12 (wins over s0).
    let p_s1 = w.st.states[s1].provinces[0] as usize;
    w.buildings.infra_bonus[p_s1] = 0;
    w.buildings.infra_damage[p_s1] = 2;
    w.buildings.state_civ[s1] = 2;
    w.buildings.state_mil[s1] = 1;

    // s2: huge gap = 5, huge industry = 20, but non-core -> must be excluded.
    w.state_grid.state_cores[s2].clear();
    w.buildings.infra_bonus[w.st.states[s2].provinces[0] as usize] = 0;
    w.buildings.infra_damage[w.st.states[s2].provinces[0] as usize] = 3;
    w.buildings.state_civ[s2] = 10;
    w.buildings.state_mil[s2] = 10;

    let best = ai_infrastructure_project(&w, 0, &[]).expect("s1 should be selected");
    assert_eq!(best.state, s1 as u32);
    assert_eq!(best.kind, BuildingKind::Infrastructure);

    // Restricting via `ai_infrastructure_project_in` to `[s0]` picks s0.
    let restricted = ai_infrastructure_project_in(&w, 0, &[s0 as u32], &[]).expect("s0 in subset");
    assert_eq!(restricted.state, s0 as u32);

    // Queueing an Infrastructure project for s1 skips s1 and falls back to s0.
    let queued = vec![best];
    let fallback = ai_infrastructure_project(&w, 0, &queued).expect("falls back to s0 when s1 queued");
    assert_eq!(fallback.state, s0 as u32);

    // Zero industry on s0 excludes s0 too.
    w.buildings.state_civ[s0] = 0;
    w.buildings.state_mil[s0] = 0;
    assert!(ai_infrastructure_project(&w, 0, &queued).is_none());

    // Restore s0 industry, but lose control of one of its provinces (foreign holder) -> excluded.
    w.buildings.state_civ[s0] = 2;
    w.controller[p_s0] = crate::sim::CountryId(1);
    assert!(ai_infrastructure_project(&w, 0, &queued).is_none());
}
