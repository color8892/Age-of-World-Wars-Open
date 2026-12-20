//! Divisions in reserve joining a battle hour by hour, and the signal company's initiative
//! helping them. See docs/land.md#battle-capture-reserves.
use super::DivisionKind;
use super::DivisionTemplate;
use super::FULL;
use super::WarMode;
use super::World;
use crate::sim::CountryId;
use aoww_core::testkit::steps::declare_war;
use aoww_sim_land::combat;

fn world() -> Option<(World, u16, u16)> {
    let (w, data) = crate::testkit::real_world(WarMode::None)?;
    Some((w, data.tag("GER").unwrap(), data.tag("POL").unwrap()))
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn the_reinforce_chance_is_the_defines_base_plus_speed_and_initiative() {
    let Some((w, _, _)) = world() else { return };
    let df = &w.st.defines;
    assert_eq!(
        (df.reinforce_chance, df.speed_reinforcement_bonus, df.army_initiative_reinforce_factor),
        (0.02, 0.01, 0.25),
        "from 00_defines.lua"
    );
    let chance = |kind, initiative| combat::reinforce_chance(df, kind, initiative);
    assert!((chance(DivisionKind::Infantry, 0.0) - 0.02).abs() < 1e-6);
    // 10% initiative: 0.1 x 0.25 on top.
    assert!((chance(DivisionKind::Infantry, 0.10) - 0.045).abs() < 1e-6);
    // Speed: +1% for each 100% above infantry's 4 km/h, at most 200%: armour is at 250%, motorized 300%.
    assert!((chance(DivisionKind::Armor, 0.0) - 0.035).abs() < 1e-6);
    assert!((chance(DivisionKind::Motorized, 0.0) - 0.04).abs() < 1e-6);
    assert!((chance(DivisionKind::Cavalry, 0.0) - 0.026).abs() < 1e-6);
    assert_eq!(chance(DivisionKind::Infantry, 10.0), 1.0, "a chance is at most certain");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_signal_company_and_its_technologies_raise_a_divisions_initiative_and_so_its_chance() {
    let Some((mut w, ger, _)) = world() else { return };
    w.research.researched[ger as usize].fill(false);
    let plain = DivisionTemplate::standard_infantry();
    let mut signal = plain.clone();
    signal.support_extra = 1 << 5;
    w.training_state.templates[ger as usize].extend([plain, signal]);
    let (plain, signal) =
        ((w.training_state.templates[ger as usize].len() - 2) as u8, (w.training_state.templates[ger as usize].len() - 1) as u8);
    aoww_core::sim::test_runtime::refresh_template_combat_of(&mut w, ger);
    let initiative = |w: &World, t: u8| w.countries.template_combat[ger as usize][t as usize].unwrap().initiative;
    assert_eq!(initiative(&w, plain), 0.0);
    assert!((initiative(&w, signal) - 0.10).abs() < 1e-6, "initiative = 0.1 in common/units/signal.txt");
    for (id, total) in [("tech_signal_company2", 0.22), ("tech_signal_company3", 0.34), ("tech_signal_company4", 0.46)] {
        let idx = w.st.tech.index(id).unwrap();
        w.research.researched[ger as usize][idx as usize] = true;
        aoww_core::sim::test_runtime::refresh_template_combat_of(&mut w, ger);
        assert!((initiative(&w, signal) - total).abs() < 1e-5, "{id}: {}", initiative(&w, signal));
        assert_eq!(initiative(&w, plain), 0.0, "a template without the company gets nothing");
    }
    let df = &w.st.defines;
    let chance = combat::reinforce_chance(df, DivisionKind::Infantry, initiative(&w, signal));
    assert!((chance - (0.02 + 0.46 * 0.25)).abs() < 1e-5, "{chance}");
}

#[test]
fn reserves_join_only_by_chance_and_only_while_the_frontage_has_room() {
    // Six divisions of width 20 for a frontage of 70; (index, attack, defence).
    let candidates: Vec<(usize, f32, f32)> = (0..6).map(|i| (i, 1.0, 1.0)).collect();
    let pick = |held: &[usize], roll: f32| {
        combat::pick_front(candidates.clone(), 70.0, |i| held.contains(&i), |_| 20.0, |_| 0.05, |_| roll)
            .into_iter()
            .map(|c| c.0)
            .collect::<Vec<_>>()
    };
    // A new battle: nobody held the line, so every candidate is offered and the frontage fills in order.
    assert_eq!(pick(&[], 0.9), vec![0, 1, 2, 3, 4, 5]);
    // Two held it; the roll is above the 5% chance: nobody joins.
    assert_eq!(pick(&[0, 1], 0.9), vec![0, 1]);
    // The roll is under it: reserves join until the 70 are used (two held = 40, +20, +20 = 80).
    assert_eq!(pick(&[0, 1], 0.01), vec![0, 1, 2, 3]);
    // A full front line lets nobody in, however lucky.
    assert_eq!(pick(&[0, 1, 2, 3], 0.0), vec![0, 1, 2, 3]);
    // The line is kept in order even if a later candidate is the one that held it.
    assert_eq!(pick(&[3, 1], 0.9), vec![1, 3]);
}

#[test]
fn the_front_line_of_a_big_battle_is_kept_hour_to_hour_and_is_the_same_on_any_thread_count() {
    let _backdrop = crate::testkit::synthetic_backdrop();
    let Some((mut one, ger, pol)) = world() else { return };
    declare_war(&mut one, CountryId(ger), CountryId(pol));
    let (at, to) = one
        .controller
        .iter()
        .enumerate()
        .filter(|&(_, &c)| c == ger)
        .find_map(|(p, _)| {
            one.st.map.neighbors(p).iter().find(|&&q| one.controller[q as usize] == pol && one.st.land[q as usize]).map(|&q| (p as u32, q))
        })
        .unwrap();
    let ids: Vec<usize> =
        (0..one.divisions.len()).filter(|&i| one.divisions[i].owner == ger && one.divisions[i].strength > 0).take(10).collect();
    assert_eq!(ids.len(), 10);
    for &i in &ids {
        one.divisions[i].loc = at;
        one.divisions[i].next = to;
        one.divisions[i].manual = true;
        one.divisions[i].org = FULL;
    }
    // Several defenders too, so that the Polish side has a reserve of its own.
    for _ in 0..6 {
        let d = aoww_core::testkit::equipment::new_division(&mut one, CountryId(pol), to, DivisionKind::Infantry, 0);
        one.divisions.push(d);
    }
    aoww_core::testkit::steps::rebuild_front(&mut one);
    let mut eight = one.clone();
    assert!(one.army_command.front_line.is_empty());
    for (threads, w) in [(1usize, &mut one), (8, &mut eight)] {
        rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
            aoww_core::testkit::steps::hours(w);
            let after_one_day = w.army_command.front_line.clone();
            assert!(!after_one_day.is_empty(), "somebody fought");
            assert!(after_one_day.len() < 16, "the sixteen divisions do not all fit the frontage at once: {}", after_one_day.len());
            aoww_core::testkit::steps::hours(w);
        });
    }
    assert_eq!(one.army_command.front_line, eight.army_command.front_line);
    assert_eq!(crate::sim::world_day::checksum(&one), crate::sim::world_day::checksum(&eight));
    // What it holds is saved and read back.
    let bytes = crate::testkit::encode_world(&one).unwrap();
    let mut loaded = eight.clone();
    loaded.army_command.front_line.clear();
    crate::testkit::decode_world(&mut loaded, bytes).unwrap();
    assert_eq!(loaded.army_command.front_line, one.army_command.front_line);
}
