use aoww_core::sim::{CountryId, WarMode};
use aoww_core::testkit::script;
use aoww_core::testkit::steps::set_sub_doctrine;
use aoww_sim_politics::branch_experience::tick_daily_branch_experience;
use std::sync::Arc;
#[test]
fn branch_rewards_are_scoped_fractional_capped_and_visible_as_operands() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            "set_variable = { grant = 12.34 } navy_experience = grant POL = { air_experience = { value = ROOT.navy_experience divide = 2 } }",
        ),
        0,
    );
    assert_eq!(w.experience.navy_experience, vec![1234, 0]);
    assert_eq!(w.air.experience, vec![0, 617]);
    assert_eq!(
        aoww_core::script::conditions::trigger(
            &w,
            &script("has_navy_experience > 12 POL = { has_air_experience < 7 } has_army_experience = 0"),
            0
        ),
        Some(true)
    );
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_air_experience > 1"), 0), Some(false));
    assert_eq!(
        aoww_core::script::conditions::trigger(&w, &script("check_variable = { POL.air_experience = 6.17 navy_experience = 12.34 }"), 0),
        Some(true)
    );
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("navy_experience = -100 air_experience = 1e300"), 0);
    assert_eq!(w.experience.navy_experience[0], 0);
    assert_eq!(w.air.experience[0], 50_000);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("air_experience = NaN air_experience = unknown"), 0);
    assert_eq!(w.air.experience[0], 50_000);
    assert_eq!(w.experience.army_experience, vec![0, 0]);
    let old = aoww_core::sim::world_day::checksum(&w);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("navy_experience = 1"), 0);
    assert_ne!(aoww_core::sim::world_day::checksum(&w), old, "script audit includes the new XP pools");
}

#[test]
fn daily_branch_xp_accumulates_small_gains_and_applies_each_factor() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    w.countries.country_mods[0].navy_experience_daily = 0.002;
    w.countries.country_mods[0].navy_experience_factor = 0.5;
    w.countries.country_mods[0].air_experience_daily = 0.005;
    w.countries.country_mods[0].air_experience_factor = 1.0;
    for _ in 0..10 {
        tick_daily_branch_experience(&mut w);
    }
    assert_eq!((w.experience.navy_experience[0], w.air.experience[0]), (3, 10));
    assert_eq!(w.experience.branch_experience_carry[0], [0, 0]);
    assert_eq!((w.experience.navy_experience[1], w.air.experience[1]), (0, 0));
    assert_eq!(w.experience.army_experience, vec![0, 0]);
    // Natural-gain factors must not multiply scripted rewards.
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("navy_experience = 1 air_experience = 1"), 0);
    assert_eq!((w.experience.navy_experience[0], w.air.experience[0]), (103, 110));
}

#[test]
fn daily_gains_skip_dead_and_invalid_sources_and_do_not_bank_at_cap() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    w.countries.country_mods[0].navy_experience_daily = 100.0;
    w.countries.country_mods[0].air_experience_daily = f32::NAN;
    w.countries.country_mods[1].navy_experience_daily = 100.0;
    w.alive[1] = false;
    w.experience.navy_experience[0] = 49_999;
    w.experience.branch_experience_carry[0][0] = 9999;
    tick_daily_branch_experience(&mut w);
    assert_eq!(w.experience.navy_experience, vec![50_000, 0]);
    assert_eq!(w.air.experience, vec![0, 0]);
    assert_eq!(w.experience.branch_experience_carry[0], [0, 0]);
    w.countries.country_mods[0].navy_experience_daily = 0.005;
    tick_daily_branch_experience(&mut w);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("navy_experience = -1"), 0);
    tick_daily_branch_experience(&mut w);
    assert_eq!(w.experience.navy_experience[0], 49_900);
    assert_eq!(w.experience.branch_experience_carry[0][0], 5000);
    w.countries.country_mods[0].navy_experience_factor = -2.0;
    w.countries.country_mods[0].air_experience_daily = -10.0;
    tick_daily_branch_experience(&mut w);
    assert_eq!(w.experience.branch_experience_carry[0], [5000, 0]);
}

#[test]
fn natural_idea_gains_are_deterministic_and_removing_the_idea_stops_them() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let st = Arc::get_mut(&mut w.st).unwrap();
    Arc::make_mut(&mut st.idea_data).ideas.insert(
        "natural_xp_probe".into(),
        aoww_core::ideas_data::IdeaDef {
            modifiers: std::collections::BTreeMap::from([
                ("experience_gain_navy".into(), 0.003),
                ("experience_gain_air".into(), 0.004),
                ("experience_gain_air_factor".into(), 0.5),
            ]),
            ..Default::default()
        },
    );
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_ideas = natural_xp_probe"), 0);
    let mut results = Vec::new();
    for threads in [1, 8] {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap();
        let mut branch = w.clone();
        pool.install(|| {
            for _ in 0..10 {
                aoww_core::sim::world_day::step_day(&mut branch);
            }
        });
        results.push((
            aoww_core::sim::world_day::checksum(&branch),
            branch.experience.navy_experience.clone(),
            branch.air.experience.clone(),
            branch.experience.branch_experience_carry.clone(),
        ));
    }
    assert!(results.windows(2).all(|r| r[0] == r[1]));
    assert_eq!((results[0].1[0], results[0].2[0]), (3, 6));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("remove_ideas = natural_xp_probe"), 0);
    aoww_core::sim::world_day::step_day(&mut w);
    assert_eq!((w.experience.navy_experience[0], w.air.experience[0]), (0, 0));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn original_national_spirit_provides_its_daily_air_experience() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else {
        return;
    };
    let ger = data.tag("GER").unwrap();
    let (id, daily) =
        w.st.idea_data
            .ideas
            .iter()
            .find_map(|(id, def)| {
                let daily = *def.modifiers.get("experience_gain_air")?;
                (daily == 0.1 && !def.modifiers.contains_key("experience_gain_air_factor")).then_some((id.clone(), daily))
            })
            .unwrap();
    w.politics.ideas[ger as usize].clear();
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("add_ideas = {id}")), ger);
    assert!((w.countries.country_mods[ger as usize].air_experience_daily - daily).abs() < 1e-6);
    tick_daily_branch_experience(&mut w);
    assert_eq!(w.air.experience[ger as usize], 10, "the original 0.1 daily modifier becomes ten hundredths");
}

#[test]
fn doctrine_payment_uses_its_branch_and_rejects_without_mutation() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let st = Arc::get_mut(&mut w.st).unwrap();
    let data = Arc::make_mut(&mut st.doctrine_data);
    data.nodes.insert(
        "grand".into(),
        aoww_core::doctrines::DoctrineNode { id: "grand".into(), tracks: vec!["sea".into(), "sky".into()], ..Default::default() },
    );
    for (id, track, branch) in [("sea_sub", "sea", "navy"), ("sky_sub", "sky", "air")] {
        data.nodes.insert(
            id.into(),
            aoww_core::doctrines::DoctrineNode {
                id: id.into(),
                track: track.into(),
                xp_type: branch.into(),
                xp_cost: 10,
                ..Default::default()
            },
        );
    }
    w.research.doctrines.grand_doctrines[0].push("grand".into());
    w.experience.army_experience[0] = 20_000;
    w.experience.navy_experience[0] = 999;
    assert!(set_sub_doctrine(&mut w, CountryId(0), "sea", "sea_sub", true).is_err());
    assert!(w.research.doctrines.doctrine_progress[0].is_empty());
    assert_eq!(w.experience.navy_experience[0], 999);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("navy_experience = 0.01 air_experience = 12"), 0);
    set_sub_doctrine(&mut w, CountryId(0), "sea", "sea_sub", true).unwrap();
    set_sub_doctrine(&mut w, CountryId(0), "sky", "sky_sub", true).unwrap();
    assert_eq!((w.experience.army_experience[0], w.experience.navy_experience[0], w.air.experience[0]), (20_000, 0, 200));
    assert!(set_sub_doctrine(&mut w, CountryId(0), "sky", "sky_sub", true).is_err());
    assert_eq!(w.air.experience[0], 200, "same selection cannot be paid twice");
}

#[test]
fn doctrine_cost_factors_scale_the_experience_by_branch() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let st = Arc::get_mut(&mut w.st).unwrap();
    let data = Arc::make_mut(&mut st.doctrine_data);
    data.nodes.insert(
        "grand".into(),
        aoww_core::doctrines::DoctrineNode {
            id: "grand".into(),
            tracks: vec!["land".into(), "sea".into(), "sky".into()],
            ..Default::default()
        },
    );
    for (id, track, branch) in [("land_sub", "land", "army"), ("sea_sub", "sea", "navy"), ("sky_sub", "sky", "air")] {
        data.nodes.insert(
            id.into(),
            aoww_core::doctrines::DoctrineNode {
                id: id.into(),
                track: track.into(),
                xp_type: branch.into(),
                xp_cost: 10,
                ..Default::default()
            },
        );
    }
    w.research.doctrines.grand_doctrines[0].push("grand".into());
    w.experience.army_experience[0] = 1_000;
    w.experience.navy_experience[0] = 2_000;
    w.air.experience[0] = 1_000;
    // Choosing a sub-doctrine recomputes the country modifiers, so each one is set just before.
    for (track, sub) in [("land", "land_sub"), ("sea", "sea_sub"), ("sky", "sky_sub")] {
        w.countries.country_mods[0].land_doctrine_cost = -0.5;
        w.countries.country_mods[0].naval_doctrine_cost = 0.5;
        w.countries.country_mods[0].air_doctrine_cost = -5.0;
        set_sub_doctrine(&mut w, CountryId(0), track, sub, true).unwrap();
    }
    // 10 XP is 1,000 hundredths: half price on land, +50% at sea, free in the air.
    assert_eq!((w.experience.army_experience[0], w.experience.navy_experience[0], w.air.experience[0]), (500, 500, 1_000));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn original_caps_and_branch_reward_scripts_match_current_data() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else {
        return;
    };
    assert_eq!(w.st.defines.branch_experience_caps, [50_000, 50_000]);
    let ger = data.tag("GER").unwrap();
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("navy_experience = 25 air_experience = 25"), ger);
    for branch in ["navy", "air"] {
        let node = w.st.doctrine_data.nodes.values().find(|n| n.xp_type == branch && !n.track.is_empty()).unwrap();
        assert!(node.xp_cost >= 0);
    }
    assert_eq!((w.experience.navy_experience[ger as usize], w.air.experience[ger as usize]), (2500, 2500));
}
