use crate::doctrines::DoctrineNode;
use crate::doctrines::DoctrineReward;
use crate::doctrines::DoctrineTrack;
use crate::sim::CountryId;
use crate::sim::WarMode;
use crate::testkit;
use aoww_core::sim::test_runtime::bank_doctrine_mastery;
use aoww_core::sim::test_runtime::tick_doctrine_ai;
use aoww_core::testkit::scenarios::doctrine_mastery_bank;
use aoww_core::testkit::scenarios::set_grand_doctrine;
use aoww_core::testkit::steps::set_sub_doctrine;
use std::sync::Arc;

#[test]
fn ai_adopts_highest_weight_grand_doctrine_in_empty_folders_without_replacing_held() {
    let (mut w, _) = testkit::world(WarMode::None);
    w.session.human_country = None;
    w.research.tech_manual.fill(false);
    let st = Arc::get_mut(&mut w.st).unwrap();
    let data = Arc::make_mut(&mut st.doctrine_data);
    data.nodes.insert(
        "zero_weight".into(),
        DoctrineNode {
            id: "zero_weight".into(),
            folder: "land".into(),
            xp_cost: 50,
            xp_type: "army".into(),
            ai_will_do: Some(testkit::script("base = 0")),
            ..Default::default()
        },
    );
    data.nodes.insert(
        "low_weight".into(),
        DoctrineNode {
            id: "low_weight".into(),
            folder: "land".into(),
            xp_cost: 50,
            xp_type: "army".into(),
            ai_will_do: Some(testkit::script("base = 1")),
            ..Default::default()
        },
    );
    data.nodes.insert(
        "high_weight".into(),
        DoctrineNode {
            id: "high_weight".into(),
            folder: "land".into(),
            xp_cost: 50,
            xp_type: "army".into(),
            ai_will_do: Some(testkit::script("base = 5")),
            ..Default::default()
        },
    );
    data.nodes.insert(
        "held_naval".into(),
        DoctrineNode {
            id: "held_naval".into(),
            folder: "naval".into(),
            xp_cost: 50,
            xp_type: "navy".into(),
            ai_will_do: Some(testkit::script("base = 1")),
            ..Default::default()
        },
    );
    data.nodes.insert(
        "alt_naval".into(),
        DoctrineNode {
            id: "alt_naval".into(),
            folder: "naval".into(),
            xp_cost: 50,
            xp_type: "navy".into(),
            ai_will_do: Some(testkit::script("base = 20")),
            ..Default::default()
        },
    );
    set_grand_doctrine(&mut w, CountryId(0), "held_naval");
    w.experience.army_experience[0] = 4_999;
    w.experience.navy_experience[0] = 20_000;
    tick_doctrine_ai(&mut w);
    assert_eq!(w.research.doctrines.grand_doctrines[0], vec!["held_naval".to_owned()]);
    assert_eq!(w.experience.navy_experience[0], 20_000, "existing grand doctrine is never replaced");

    w.experience.army_experience[0] = 5_000;
    tick_doctrine_ai(&mut w);
    assert_eq!(w.research.doctrines.grand_doctrines[0], vec!["held_naval".to_owned(), "high_weight".to_owned()]);
    assert_eq!(w.experience.army_experience[0], 0);
}

#[test]
fn ai_unlocks_sub_doctrines_uses_banked_mastery_and_respects_manual_and_human_gates() {
    let (mut w, _) = testkit::world(WarMode::None);
    w.session.human_country = Some(1);
    let st = Arc::get_mut(&mut w.st).unwrap();
    let data = Arc::make_mut(&mut st.doctrine_data);
    data.tracks.insert("infantry".into(), DoctrineTrack { id: "infantry".into(), ..Default::default() });
    data.tracks.insert(
        "inactive_track".into(),
        DoctrineTrack { id: "inactive_track".into(), active: Some(testkit::script("always = no")), ..Default::default() },
    );
    data.nodes.insert(
        "land_grand".into(),
        DoctrineNode {
            id: "land_grand".into(),
            folder: "land".into(),
            tracks: vec!["infantry".into(), "inactive_track".into()],
            ..Default::default()
        },
    );
    data.nodes.insert(
        "blocked_sub".into(),
        DoctrineNode {
            id: "blocked_sub".into(),
            track: "infantry".into(),
            xp_cost: 20,
            xp_type: "army".into(),
            available: Some(testkit::script("always = no")),
            ai_will_do: Some(testkit::script("base = 100")),
            ..Default::default()
        },
    );
    data.nodes.insert(
        "chosen_sub".into(),
        DoctrineNode {
            id: "chosen_sub".into(),
            track: "infantry".into(),
            xp_cost: 20,
            xp_type: "army".into(),
            ai_will_do: Some(testkit::script("base = 5")),
            rewards: vec![DoctrineReward { mastery: 1_000, ..Default::default() }],
            ..Default::default()
        },
    );
    data.nodes.insert(
        "inactive_sub".into(),
        DoctrineNode {
            id: "inactive_sub".into(),
            track: "inactive_track".into(),
            xp_cost: 20,
            xp_type: "army".into(),
            ..Default::default()
        },
    );

    for c in [0u16, 1] {
        set_grand_doctrine(&mut w, CountryId(c), "land_grand");
        w.experience.army_experience[c as usize] = 5_000;
    }
    bank_doctrine_mastery(&mut w, CountryId(0), "infantry", 20_000);
    w.research.tech_manual[0] = true;
    tick_doctrine_ai(&mut w);
    assert!(w.research.doctrines.doctrine_progress[0].is_empty(), "tech_manual country skipped");
    assert!(w.research.doctrines.doctrine_progress[1].is_empty(), "human country skipped");

    w.research.tech_manual[0] = false;
    tick_doctrine_ai(&mut w);

    assert_eq!(w.research.doctrines.doctrine_progress[0].len(), 1);
    assert_eq!(w.research.doctrines.doctrine_progress[0][0].sub, "chosen_sub");
    assert_eq!(w.research.doctrines.doctrine_progress[0][0].unlocked, 1, "banked mastery unlocks reward immediately");
    assert!(doctrine_mastery_bank(&w, CountryId(0), "infantry") < 20_000);
    assert_eq!(w.experience.army_experience[0], 3_000);
    assert!(w.research.doctrines.doctrine_progress[1].is_empty(), "human country skipped");

    let path = testkit::TempSave::new("ai-doctrine");
    crate::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = w.clone();
    loaded.research.doctrines.doctrine_progress[0].clear();
    crate::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(crate::sim::world_day::checksum(&w), crate::sim::world_day::checksum(&loaded));
    set_sub_doctrine(&mut loaded, CountryId(1), "infantry", "chosen_sub", true).unwrap();
    assert_ne!(crate::sim::world_day::checksum(&w), crate::sim::world_day::checksum(&loaded));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn real_data_ai_selects_ger_doctrine_and_matches_across_threads() {
    let Some((mut w, data)) = testkit::real_world(WarMode::None) else {
        return;
    };
    let ger = data.tag("GER").expect("GER exists");
    w.session.human_country = None;
    w.research.tech_manual.fill(false);
    w.experience.army_experience[ger as usize] = 50_000;
    w.experience.navy_experience[ger as usize] = 50_000;
    w.air.experience[ger as usize] = 50_000;

    let mut w8 = w.clone();
    rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap().install(|| crate::sim::world_day::step_day(&mut w));
    rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap().install(|| crate::sim::world_day::step_day(&mut w8));
    assert_eq!(
        crate::sim::world_day::checksum(&w),
        crate::sim::world_day::checksum(&w8),
        "AI doctrine progression must be thread-count invariant"
    );

    let c = ger as usize;
    assert!(
        w.research.doctrines.doctrine_progress[c].iter().any(|p| p.track == "infantry" && p.sub == "mobile_infantry"),
        "GER ai_will_do factor 95 selects mobile_infantry: {:?}",
        w.research.doctrines.doctrine_progress[c]
    );
    assert!(
        w.research.doctrines.grand_doctrines[c].iter().any(|id| w
            .st
            .doctrine_data
            .nodes
            .get(id)
            .is_some_and(|n| n.folder == "special_forces")),
        "GER adopts a special_forces grand doctrine when XP and tech allow"
    );
    w.experience.army_experience[c] = 50_000;
    w8.experience.army_experience[c] = 50_000;
    rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap().install(|| crate::sim::world_day::step_day(&mut w));
    rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap().install(|| crate::sim::world_day::step_day(&mut w8));
    assert_eq!(
        crate::sim::world_day::checksum(&w),
        crate::sim::world_day::checksum(&w8),
        "day 2 AI doctrine progression must remain thread-count invariant"
    );
    assert!(
        w.research.doctrines.doctrine_progress[c].iter().any(|p| p.track == "special_forces_first"),
        "GER unlocks first special_forces track once XP suffices"
    );
    assert!(
        !w.research.doctrines.doctrine_progress[c].iter().any(|p| p.track == "special_forces_second"),
        "second special_forces track remains gated"
    );
}
