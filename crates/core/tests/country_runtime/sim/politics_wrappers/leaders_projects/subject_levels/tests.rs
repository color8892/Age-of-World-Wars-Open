use crate::sim::Command;
use crate::sim::CountryId;
use crate::sim::EquipmentType;
use crate::sim::ProductionLine;
use crate::sim::Training;
use crate::sim::WarMode;
use crate::sim::World;
use aoww_core::sim::test_runtime::may_generate_wargoals;
use aoww_core::sim::test_runtime::restricted_subject;
use aoww_core::testkit::scenarios::economy_raw;
use aoww_core::testkit::scenarios::factory_handovers;
use aoww_core::testkit::scenarios::trade;

/// A subject at the start that has some resource to trade, with its overlord.
fn subject_with_resource(w: &World) -> Option<(u16, u16, usize)> {
    let production = crate::sim::trade::resource_production(w);
    (0..w.st.n_countries as u16).find_map(|s| {
        let m = w.diplomacy.subjects.overlord[s as usize]?;
        (0..crate::sim::res::N).find(|&r| production[s as usize][r] >= 100).map(|r| (s, m, r))
    })
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_subjects_level_gives_its_rules_and_a_level_that_allows_war_frees_it() {
    let Some((mut w, _)) = crate::testkit::real_world(WarMode::None) else { return };
    let (s, _, _) = subject_with_resource(&w).expect("a subject with resources at the start");
    w.politics.ideas[s as usize].clear();
    w.diplomacy.subjects.autonomy_state[s as usize] = "autonomy_puppet".into();
    assert_eq!(aoww_core::sim::rules::country_rule(&w, s, "can_not_declare_war"), Some(true));
    assert!(restricted_subject(&w, s) && !may_generate_wargoals(&w, s));
    // A level whose rule says it may declare wars (from the local TAOG data): the subject is
    // no longer held back, and a script or an idea can still override either way.
    let level = w.st.autonomy_states.iter().find(|t| t.rules.contains(&("can_not_declare_war".to_owned(), false))).map(|t| t.id.clone());
    let Some(level) = level else { return };
    w.diplomacy.subjects.autonomy_state[s as usize] = level;
    assert_eq!(aoww_core::sim::rules::country_rule(&w, s, "can_not_declare_war"), Some(false));
    assert!(!restricted_subject(&w, s));
    w.script_vars.country_rules[s as usize].insert("can_not_declare_war".into(), true);
    assert!(restricted_subject(&w, s), "set_rule wins over the level");
    // Someone who is nobody's subject gets nothing from a level.
    let free = (0..w.st.n_countries as u16).find(|&c| w.diplomacy.subjects.overlord[c as usize].is_none()).unwrap();
    w.diplomacy.subjects.autonomy_state[free as usize] = "autonomy_puppet".into();
    assert_eq!(aoww_core::sim::rules::country_rule(&w, free, "can_not_declare_war"), None);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn an_overlord_buys_more_per_factory_from_its_subject_by_the_levels_trade_cost() {
    let Some((mut w, _)) = crate::testkit::real_world(WarMode::None) else { return };
    let (s, m, r) = subject_with_resource(&w).expect("a subject with resources at the start");
    let other = (0..w.st.n_countries as u16).find(|&c| c != s && c != m).unwrap();
    for (level, per_factory) in
        [("autonomy_puppet", 80), ("autonomy_colony", 16), ("autonomy_dominion", 10), ("autonomy_integrated_puppet", 80)]
    {
        w.diplomacy.subjects.autonomy_state[s as usize] = level.into();
        assert_eq!(crate::sim::trade::deal_units(&w, aoww_types::CountryId(m), aoww_types::CountryId(s), r), per_factory, "{level}");
        assert_eq!(
            crate::sim::trade::deal_units(&w, aoww_types::CountryId(other), aoww_types::CountryId(s), r),
            8,
            "anyone else pays the standard price"
        );
        assert_eq!(
            crate::sim::trade::deal_units(&w, aoww_types::CountryId(s), aoww_types::CountryId(m), r),
            8,
            "and so does the subject buying from its overlord"
        );
    }
}

/// A subject at the start with military and civilian factories, and its overlord.
fn subject_with_factories(w: &World) -> Option<(u16, u16)> {
    (0..w.st.n_countries as u16).find_map(|s| {
        let m = w.diplomacy.subjects.overlord[s as usize]?;
        let (mil, civ, _) = economy_raw(w)[s as usize];
        (mil >= 4 && civ >= 4).then_some((s, m))
    })
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_level_hands_a_share_of_its_factories_to_the_overlord_in_every_count() {
    let Some((mut w, _)) = crate::testkit::real_world(WarMode::None) else { return };
    let (s, m) = subject_with_factories(&w).expect("a subject with factories at the start");
    w.diplomacy.subjects.autonomy_state[s as usize] = "autonomy_puppet".into();
    let (before_s, before_m) = (crate::sim::trade::economy(&w)[s as usize], crate::sim::trade::economy(&w)[m as usize]);
    assert!(factory_handovers(&w).is_empty() || factory_handovers(&w).iter().all(|h| h.0 != s), "a puppet hands nothing over");
    // Integrated puppet: 25% of civilian and 75% of military factories.
    w.diplomacy.subjects.autonomy_state[s as usize] = "autonomy_integrated_puppet".into();
    assert_eq!(factory_handovers(&w).iter().find(|h| h.0 == s).map(|h| (h.1, h.2, h.3)), Some((m, 0.25, 0.75)));
    let (raw_mil, raw_civ, _) = economy_raw(&w)[s as usize];
    let (moved_mil, moved_civ) = ((raw_mil as f64 * 0.75) as i64, (raw_civ as f64 * 0.25) as i64);
    let (after_s, after_m) = (crate::sim::trade::economy(&w)[s as usize], crate::sim::trade::economy(&w)[m as usize]);
    assert_eq!((before_s.0 - after_s.0, before_s.1 - after_s.1), (moved_mil, moved_civ), "the subject loses them");
    assert_eq!((after_m.0 - before_m.0, after_m.1 - before_m.1), (moved_mil, moved_civ), "the overlord gains the same");
    let (budget, raw) = (aoww_core::testkit::scenarios::economy_for_imports(&w), economy_raw(&w));
    assert_eq!(budget[s as usize].0 + moved_mil, raw[s as usize].0);
    assert_eq!(budget[m as usize].1, raw[m as usize].1 + moved_civ, "the import budget hands over the same");
    // A level with only a civilian share (Reichsprotectorate) leaves the military factories.
    w.diplomacy.subjects.autonomy_state[s as usize] = "autonomy_reichsprotectorate".into();
    assert_eq!(factory_handovers(&w).iter().find(|h| h.0 == s).map(|h| (h.2, h.3)), Some((0.25, 0.0)));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn handed_over_military_factories_work_for_the_overlords_lines() {
    let Some((w, _)) = crate::testkit::real_world(WarMode::None) else { return };
    let (s, m) = subject_with_factories(&w).expect("a subject with factories at the start");
    let infantry = |w: &World, c: u16| w.equipment.stockpiles[c as usize][EquipmentType::InfantryWeapons as usize];
    let run = |level: &str| {
        let mut w = w.clone();
        w.diplomacy.subjects.autonomy_state[s as usize] = level.into();
        for c in [s, m] {
            w.production.production_lines[c as usize].clear();
            w.equipment.stockpiles[c as usize] = [0; crate::sim::KINDS];
            w.equipment.named_inventory.stock[c as usize] = Default::default();
            // Test the capacity handover with the same actual production
            // order, rather than assuming idle factories invent one.
            let model = crate::sim::equipment_designs::selected_anonymous_production_model(
                &w,
                aoww_types::CountryId(c),
                EquipmentType::InfantryWeapons,
            )
            .unwrap();
            assert!(model.complete && model.ic_cost > 0);
            let id = w.production.next_line_id;
            w.production.next_line_id += 1;
            w.production.production_lines[c as usize].push(ProductionLine {
                id,
                equipment_type: EquipmentType::InfantryWeapons,
                factories: 255,
                efficiency: 500,
                ..Default::default()
            });
        }
        for _ in 0..40 {
            aoww_core::testkit::scenarios::production(&mut w);
        }
        (infantry(&w, s), infantry(&w, m))
    };
    let (puppet_s, puppet_m) = run("autonomy_puppet");
    let (integrated_s, integrated_m) = run("autonomy_integrated_puppet");
    assert!(integrated_m > puppet_m, "the overlord's idle factories now include the subject's: {integrated_m} vs {puppet_m}");
    assert!(integrated_s < puppet_s, "and the subject has fewer: {integrated_s} vs {puppet_s}");
}

/// An overlord and a subject of it that has division templates.
fn overlord_and_subject(w: &World) -> Option<(u16, u16)> {
    (0..w.st.n_countries as u16).find_map(|s| {
        let m = w.diplomacy.subjects.overlord[s as usize]?;
        (!w.training_state.templates[s as usize].is_empty() && w.alive[m as usize]).then_some((m, s))
    })
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_colonial_division_takes_its_levels_share_of_manpower_from_the_subject() {
    let Some((mut w, _)) = crate::testkit::real_world(WarMode::None) else { return };
    let (m, s) = overlord_and_subject(&w).expect("a subject with templates at the start");
    let (mi, si) = (m as usize, s as usize);
    let cost = w.training_state.templates[si][0].manpower_cost_from(&w.st.unit_data);
    // A level with no manpower share (dominion) refuses it.
    w.diplomacy.subjects.autonomy_state[si] = "autonomy_dominion".into();
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Economy(crate::sim::EconomyCommand::RecruitColonial {
            owner: CountryId(m),
            subject: CountryId(s),
            template: 0,
            count: 1,
        }),
    );
    assert!(w.training_state.training[mi].iter().all(|t| t.colonial_from.is_none()), "a dominion pays no manpower share");
    // A colony pays 70%.
    w.diplomacy.subjects.autonomy_state[si] = "autonomy_colony".into();
    w.pools.manpower[mi] = 10_000_000;
    w.pools.manpower[si] = 10_000_000;
    let before = w.training_state.training[mi].len();
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Economy(crate::sim::EconomyCommand::RecruitColonial {
            owner: CountryId(m),
            subject: CountryId(s),
            template: 0,
            count: 2,
        }),
    );
    assert_eq!(w.training_state.training[mi].len(), before + 2);
    let name = format!("{} ({})", w.training_state.templates[si][0].name, w.st.tags[si]);
    let index = w.training_state.templates[mi].iter().position(|t| t.name == name).expect("the owner works from a copy of the template");
    assert_eq!(w.training_state.training[mi][before].template_id as usize, index);
    assert_eq!(w.training_state.training[mi][before].colonial_from, Some(s));
    // Another run reuses the copy.
    let templates = w.training_state.templates[mi].len();
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Economy(crate::sim::EconomyCommand::RecruitColonial {
            owner: CountryId(m),
            subject: CountryId(s),
            template: 0,
            count: 1,
        }),
    );
    assert_eq!(w.training_state.templates[mi].len(), templates);
    // Training starts: the subject pays 70% of each division, the overlord the rest.
    let (own_before, sub_before) = (w.pools.manpower[mi], w.pools.manpower[si]);
    crate::sim::world_day::step_day(&mut w);
    let started: Vec<&Training> = w.training_state.training[mi].iter().filter(|t| t.colonial_from.is_some() && t.started).collect();
    assert!(!started.is_empty());
    let share = (cost as f64 * 0.7).round() as i64;
    assert!(started.iter().all(|t| t.subject_manpower == share));
    let n = started.len() as i64;
    assert!(
        sub_before - w.pools.manpower[si] >= n * share,
        "the subject paid {} for {n} divisions of {share} each",
        sub_before - w.pools.manpower[si]
    );
    assert!(own_before - w.pools.manpower[mi] >= n * (cost - share));
    // Cancelling a started one gives each side its part back.
    let (sub_now, own_now) = (w.pools.manpower[si], w.pools.manpower[mi]);
    let at = w.training_state.training[mi].iter().position(|t| t.colonial_from.is_some() && t.started).unwrap();
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Economy(crate::sim::EconomyCommand::CancelTraining { owner: CountryId(m), index: at as u16 }),
    );
    assert_eq!(w.pools.manpower[si] - sub_now, share, "the subject's part goes back to the subject");
    assert_eq!(w.pools.manpower[mi] - own_now, cost - share);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_colonial_division_waits_for_the_subject_and_is_dropped_when_it_stops_being_one() {
    let Some((mut w, _)) = crate::testkit::real_world(WarMode::None) else { return };
    let (m, s) = overlord_and_subject(&w).expect("a subject with templates at the start");
    let (mi, si) = (m as usize, s as usize);
    w.diplomacy.subjects.autonomy_state[si] = "autonomy_puppet".into();
    w.pools.manpower[mi] = 10_000_000;
    w.pools.manpower[si] = 0;
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Economy(crate::sim::EconomyCommand::RecruitColonial {
            owner: CountryId(m),
            subject: CountryId(s),
            template: 0,
            count: 1,
        }),
    );
    crate::sim::world_day::step_day(&mut w);
    assert!(w.training_state.training[mi].iter().any(|t| t.colonial_from.is_some() && !t.started), "no manpower in the subject: it waits");
    // The subject leaves the overlord: the queued run is dropped.
    w.diplomacy.subjects.overlord[si] = None;
    crate::sim::world_day::step_day(&mut w);
    assert!(w.training_state.training[mi].iter().all(|t| t.colonial_from.is_none()));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn production_hands_over_the_same_whole_factories_the_economy_reports() {
    let Some((mut w, _)) = crate::testkit::real_world(WarMode::None) else { return };
    let (s, m) = (0..w.st.n_countries as u16)
        .find_map(|s| w.diplomacy.subjects.overlord[s as usize].filter(|&m| w.alive[s as usize] && w.alive[m as usize]).map(|m| (s, m)))
        .unwrap();
    w.buildings.state_mil.fill(0);
    w.buildings.offsite_buildings.fill([0; 3]);
    w.buildings.offsite_buildings[s as usize][1] = 1;
    for lines in &mut w.production.production_lines {
        lines.clear();
    }
    w.equipment.stockpiles.fill([0; crate::sim::KINDS]);
    w.diplomacy.subjects.autonomy_state[s as usize] = "autonomy_puppet".into();
    let mut control = w.clone();
    w.diplomacy.subjects.autonomy_state[s as usize] = "autonomy_integrated_puppet".into();
    // floor(1 x 0.75) = 0: the only factory stays with the subject, and so does its capacity.
    assert_eq!(
        (
            aoww_core::testkit::scenarios::economy_for_imports(&w)[s as usize].0,
            aoww_core::testkit::scenarios::economy_for_imports(&w)[m as usize].0
        ),
        (1, 0)
    );
    for _ in 0..40 {
        aoww_core::testkit::scenarios::production(&mut w);
        aoww_core::testkit::scenarios::production(&mut control);
    }
    assert_eq!(w.equipment.stockpiles[s as usize][0], control.equipment.stockpiles[s as usize][0], "the subject keeps using it");
    assert_eq!(w.equipment.stockpiles[m as usize][0], control.equipment.stockpiles[m as usize][0]);
}

#[test]
fn a_save_with_a_colonial_run_naming_no_country_is_refused() {
    let _backdrop = crate::testkit::synthetic_backdrop();
    let Some((mut w, data)) = crate::testkit::real_world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap() as usize;
    let run = |colonial_from, subject_manpower, started| crate::sim::Training {
        template_id: 0,
        days_left: 10,
        priority: 1,
        deploy_state: u32::MAX,
        started,
        veteran_manpower: false,
        equipment: [0; crate::sim::KINDS],
        named_equipment: Default::default(),
        colonial_from,
        subject_manpower,
    };
    let path = crate::testkit::TempSave::new("colonial");
    let check = |w: &World| {
        let saved = w.clone();
        crate::sim::save_state::save_to(&saved, &path).unwrap();
        let mut loaded = w.clone();

        crate::sim::save_state::load_from(&mut loaded, &path).is_ok()
    };
    let other = if ger == 0 { 1u16 } else { 0 };
    let good = w.clone();
    assert!(check(&good));
    for (from, paid, started) in
        [(Some(u16::MAX), 1, true), (Some(ger as u16), 1, true), (Some(other), -5, true), (None, 100, true), (Some(other), 100, false)]
    {
        w.training_state.training[ger] = vec![run(from, paid, started)];
        assert!(!check(&w), "{from:?} {paid} {started}");
    }
    w.training_state.training[ger] = vec![run(Some(other), 100, true)];
    assert!(check(&w));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn economy_adds_only_export_deals_to_the_import_budget_for_every_country() {
    let Some((mut w, _)) = crate::testkit::real_world(WarMode::None) else { return };
    let subject = (0..w.st.n_countries as u16).find(|&s| w.diplomacy.subjects.overlord[s as usize].is_some()).unwrap();
    w.diplomacy.subjects.autonomy_state[subject as usize] = "autonomy_integrated_puppet".into();
    w.buildings.offsite_buildings[3] = [2, 1, 0];
    assert!(!factory_handovers(&w).is_empty(), "a subject hands factories over");
    trade(&mut w);
    let mut earned = vec![0i64; w.st.n_countries];
    for t in w.commerce.trade.trades.iter().flatten() {
        earned[t.seller as usize] += t.factories as i64;
    }
    assert!(earned.iter().any(|&n| n > 0), "the market made export deals");
    let (all, budget) = (crate::sim::trade::economy(&w), aoww_core::testkit::scenarios::economy_for_imports(&w));
    for c in 0..w.st.n_countries {
        assert_eq!(all[c], (budget[c].0, budget[c].1 + earned[c], budget[c].2), "country {c}");
    }
}
