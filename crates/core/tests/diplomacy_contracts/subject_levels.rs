//! Autonomy-level rules on a synthetic world (no game data): factory hand-over to the overlord,
//! trade terms, colonial recruitment and the save checks around it. The data-bound tests in
//! `subject_levels.rs` check the same rules against the real levels.
use aoww_core::sim::CountryId;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::testkit::diplomacy::economy_raw;
use aoww_core::testkit::diplomacy::factory_handovers;
use aoww_core::testkit::diplomacy::trade_privilege;
use aoww_core::testkit::diplomacy::trade_terms;
use std::sync::Arc;

/// Three countries (GER = 0, POL = 1, ITA = 2) with POL a subject of GER at `level`.
fn subject_world() -> World {
    let data = aoww_core::testkit::grid_data(12, 6, &["GER", "POL", "ITA"], 2, 2);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(12, 6, 0)), &data, WarMode::None, 1.0);
    w.diplomacy.subjects.overlord[1] = Some(0);
    w.diplomacy.subjects.autonomy_state[1] = "autonomy_puppet".into();
    w
}

/// Edits the definition of the autonomy level `id`.
fn edit_level(w: &mut World, id: &str, f: impl FnOnce(&mut aoww_core::game_data::AutonomyStateDef)) {
    f(Arc::make_mut(&mut w.st).autonomy_states.iter_mut().find(|t| t.id == id).expect("level exists"));
}

/// Gives `actor` an idea whose `targeted_modifier` block is `body`.
fn targeted_idea(w: &mut World, actor: u16, id: &str, body: &str) {
    let block = aoww_core::pdx::Script::from_block(&aoww_core::pdx::parse(body).0, &Default::default());
    let source = aoww_core::ideas_data::TargetedModifierSource { block, ..Default::default() };
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).idea_data)
        .ideas
        .insert(id.into(), aoww_core::ideas_data::IdeaDef { targeted_modifiers: vec![source], ..Default::default() });
    w.politics.ideas[actor as usize].push(id.into());
}

#[test]
fn a_levels_factory_shares_go_to_the_overlord_and_only_while_both_live() {
    let mut w = subject_world();
    // A level that hands nothing over adds no row.
    assert!(factory_handovers(&w).is_empty());
    edit_level(&mut w, "autonomy_puppet", |t| (t.civ_to_overlord, t.mil_to_overlord) = (0.25, 0.75));
    assert_eq!(factory_handovers(&w), [(1, 0, 0.25, 0.75)], "(subject, overlord, civilian share, military share)");
    // A military-only level still counts.
    edit_level(&mut w, "autonomy_puppet", |t| (t.civ_to_overlord, t.mil_to_overlord) = (0.0, 0.5));
    assert_eq!(factory_handovers(&w), [(1, 0, 0.0, 0.5)]);
    // A war does not suspend a level's hand-over (only a targeted arrangement stops in war).
    w.wars.declare(1, 0);
    assert_eq!(factory_handovers(&w), [(1, 0, 0.0, 0.5)]);
    // The level is looked up by the subject's own id: an unknown level hands nothing over.
    w.diplomacy.subjects.autonomy_state[1] = "unknown_level".into();
    assert!(factory_handovers(&w).is_empty());
    w.diplomacy.subjects.autonomy_state[1] = "autonomy_puppet".into();
    // A dead subject or a dead overlord hands nothing over.
    w.alive[1] = false;
    assert!(factory_handovers(&w).is_empty(), "dead subject");
    w.alive[1] = true;
    w.alive[0] = false;
    assert!(factory_handovers(&w).is_empty(), "dead overlord");
    w.alive[0] = true;
    // No overlord, no hand-over, whatever the level says.
    w.diplomacy.subjects.overlord[1] = None;
    assert!(factory_handovers(&w).is_empty());
}

#[test]
fn a_source_never_hands_over_more_than_all_its_factories_across_levels_and_arrangements() {
    let mut w = subject_world();
    edit_level(&mut w, "autonomy_puppet", |t| (t.civ_to_overlord, t.mil_to_overlord) = (0.75, 0.5));
    let third = w.st.tags[2].clone();
    // Together exactly all of the civilian factories (0.75 + 0.25) and 0.75 of the military ones: nothing scales.
    targeted_idea(&mut w, 1, "promise", &format!("tag = {third} cic_to_target_factor = 0.25 mic_to_target_factor = 0.25"));
    assert_eq!(factory_handovers(&w), [(1, 0, 0.75, 0.5), (1, 2, 0.25, 0.25)], "the level's row comes first");
    // One more promise pushes the civilian total to 1.5: every row scales to its share of the total.
    targeted_idea(&mut w, 1, "more", &format!("tag = {third} cic_to_target_factor = 0.5"));
    let rows = factory_handovers(&w);
    assert_eq!(rows.len(), 2);
    assert!((rows[0].2 - 0.75 / 1.5).abs() < 1e-12 && (rows[1].2 - 0.75 / 1.5).abs() < 1e-12, "{rows:?}");
    assert_eq!((rows[0].3, rows[1].3), (0.5, 0.25), "the military shares were under 1 and stay as they are");
    // Over 1 in the military count too: scaled by the military total, not the civilian one.
    targeted_idea(&mut w, 1, "mil", &format!("tag = {third} mic_to_target_factor = 1.25"));
    let rows = factory_handovers(&w);
    assert!((rows[0].3 - 0.5 / 2.0).abs() < 1e-12 && (rows[1].3 - 1.5 / 2.0).abs() < 1e-12, "{rows:?}");
    assert!((rows[0].2 - 0.5).abs() < 1e-12, "civilian scaling is independent: {rows:?}");
    // A different source is not mixed into this one's total.
    w.diplomacy.subjects.overlord[2] = Some(0);
    w.diplomacy.subjects.autonomy_state[2] = "autonomy_puppet".into();
    let rows = factory_handovers(&w);
    let ita = rows.iter().find(|r| r.0 == 2).unwrap();
    assert_eq!((ita.1, ita.2, ita.3), (0, 0.75, 0.5), "ITA's own level share, untouched by POL's promises");
}

#[test]
fn a_negative_targeted_share_is_ignored_and_an_all_negative_arrangement_adds_no_row() {
    let mut w = subject_world();
    let third = w.st.tags[2].clone();
    targeted_idea(&mut w, 1, "only_negative", &format!("tag = {third} cic_to_target_factor = -0.5 mic_to_target_factor = -0.1"));
    assert!(factory_handovers(&w).is_empty());
    targeted_idea(&mut w, 1, "mixed", &format!("tag = {third} cic_to_target_factor = -0.5 mic_to_target_factor = 0.25"));
    // The pair's sums are -1.0 and 0.15: the civilian part counts as nothing, the military part as it is.
    let rows = factory_handovers(&w);
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].0, rows[0].1, rows[0].2), (1, 2, 0.0));
    assert!((rows[0].3 - 0.15).abs() < 1e-12, "{rows:?}");
}

#[test]
fn a_targeted_arrangement_between_countries_stops_in_war_but_keeps_a_subjects_own_level() {
    let mut w = subject_world();
    edit_level(&mut w, "autonomy_puppet", |t| t.civ_to_overlord = 0.5);
    let third = w.st.tags[2].clone();
    targeted_idea(&mut w, 1, "promise", &format!("tag = {third} mic_to_target_factor = 0.5"));
    assert_eq!(factory_handovers(&w), [(1, 0, 0.5, 0.0), (1, 2, 0.0, 0.5)]);
    w.wars.declare(1, 2);
    assert_eq!(factory_handovers(&w), [(1, 0, 0.5, 0.0)], "only the arrangement with the enemy is suspended");
}

#[test]
fn the_economy_moves_whole_factories_from_subject_to_overlord_by_the_levels_shares() {
    let mut w = subject_world();
    // Off-map buildings are [civilian, military, docks]; leave the states out of it.
    w.buildings.state_mil.fill(0);
    w.buildings.state_civ.fill(0);
    w.buildings.offsite_buildings.fill([0; 3]);
    w.buildings.offsite_buildings[1] = [10, 20, 0];
    w.buildings.offsite_buildings[0] = [3, 5, 0];
    edit_level(&mut w, "autonomy_puppet", |t| (t.civ_to_overlord, t.mil_to_overlord) = (0.25, 0.75));
    let raw = economy_raw(&w);
    assert_eq!((raw[1].0, raw[1].1, raw[0].0, raw[0].1), (20, 10, 5, 3));
    let (all, budget) = (aoww_core::sim::trade::economy(&w), aoww_core::testkit::economy_for_imports(&w));
    // military: 20 * 0.75 = 15 moves; civilian: 10 * 0.25 = 2.5, only the whole 2 move.
    assert_eq!((all[1].0, all[1].1), (5, 8), "the subject loses them");
    assert_eq!((all[0].0, all[0].1), (20, 5), "the overlord gains the same");
    assert_eq!(all, budget, "no export deals yet: the budget is the same");
    assert_eq!(all[2], raw[2], "a third country is untouched");
    let capacity = aoww_core::sim::cmd_economy::military_factory_counts(&w);
    assert_eq!(&capacity[..3], &[20, 5, 0]);
    // Without a level share nothing moves.
    edit_level(&mut w, "autonomy_puppet", |t| (t.civ_to_overlord, t.mil_to_overlord) = (0.0, 0.0));
    assert_eq!(aoww_core::sim::trade::economy(&w), economy_raw(&w));
}

#[test]
fn an_overlord_buys_more_units_per_factory_by_its_levels_trade_cost_and_nobody_else_does() {
    let mut w = subject_world();
    let base = aoww_core::sim::trade::units_per_deal(&w, 0);
    assert!(base > 0);
    // (level cost, units one factory buys): base / (1 + cost), rounded down.
    for (cost, expected) in [(-0.9, base * 10), (-0.5, base * 2), (-0.25, (base as f64 / 0.75) as i32), (0.0, base)] {
        edit_level(&mut w, "autonomy_puppet", |t| t.overlord_trade_cost = cost);
        assert_eq!(
            aoww_core::sim::trade::deal_units(&w, aoww_types::CountryId(0), aoww_types::CountryId(1), 0),
            expected,
            "overlord buying from its subject at cost {cost}"
        );
        assert_eq!(
            aoww_core::sim::trade::deal_units(&w, aoww_types::CountryId(2), aoww_types::CountryId(1), 0),
            base,
            "a third country pays the standard price"
        );
        assert_eq!(
            aoww_core::sim::trade::deal_units(&w, aoww_types::CountryId(1), aoww_types::CountryId(0), 0),
            base,
            "the subject buying from its overlord pays the standard price"
        );
    }
    // The terms belong to the subject's level and its overlord only.
    edit_level(&mut w, "autonomy_puppet", |t| t.overlord_trade_cost = -0.5);
    w.diplomacy.subjects.overlord[1] = None;
    assert_eq!(
        aoww_core::sim::trade::deal_units(&w, aoww_types::CountryId(0), aoww_types::CountryId(1), 0),
        base,
        "a country nobody rules grants no terms"
    );
}

#[test]
fn a_levels_extra_trade_share_is_scaled_by_the_subjects_resource_factor_and_is_the_overlords_alone() {
    let mut w = subject_world();
    edit_level(&mut w, "autonomy_puppet", |t| (t.extra_trade_to_overlord, t.overlord_trade_cost) = (0.5, -0.25));
    assert_eq!(trade_privilege(&w, CountryId(1), CountryId(0)), Some((0.5, -0.25)), "the overlord has the level's terms");
    assert_eq!(trade_privilege(&w, CountryId(1), CountryId(2)), None, "others do not");
    assert_eq!(trade_privilege(&w, CountryId(0), CountryId(1)), None, "and the subject has no terms with its overlord");
    // `resources_to_overlord_factor` scales the extra share, never the cost; below -1 it cannot go negative.
    w.countries.country_mods[1].resources_to_overlord_factor = 0.5;
    assert_eq!(trade_privilege(&w, CountryId(1), CountryId(0)), Some((0.75, -0.25)));
    w.countries.country_mods[1].resources_to_overlord_factor = -3.0;
    assert_eq!(trade_privilege(&w, CountryId(1), CountryId(0)), Some((0.0, -0.25)));
    let terms = trade_terms(&w);
    assert_eq!(terms.get(CountryId(1), CountryId(0)), trade_privilege(&w, CountryId(1), CountryId(0)));
}

#[test]
fn a_subject_level_names_its_own_tier_and_a_free_country_has_none() {
    let mut w = subject_world();
    edit_level(&mut w, "autonomy_puppet", |t| t.civ_to_overlord = 0.3);
    edit_level(&mut w, "autonomy_colony", |t| t.civ_to_overlord = 0.6);
    assert_eq!(aoww_core::sim::trade::subject_tier(&w, 1).map(|t| (t.id.as_str(), t.civ_to_overlord)), Some(("autonomy_puppet", 0.3)));
    w.diplomacy.subjects.autonomy_state[1] = "autonomy_colony".into();
    assert_eq!(aoww_core::sim::trade::subject_tier(&w, 1).map(|t| t.civ_to_overlord), Some(0.6));
    assert!(aoww_core::sim::trade::subject_tier(&w, 0).is_none(), "an overlord is nobody's subject");
    // A level recorded for a country that has no overlord is ignored.
    w.diplomacy.subjects.autonomy_state[2] = "autonomy_colony".into();
    assert!(aoww_core::sim::trade::subject_tier(&w, 2).is_none());
    assert!(aoww_core::sim::trade::subject_tier(&w, 99).is_none());
}

fn recruit_colonial(w: &mut World, owner: u16, subject: u16, template: u8, count: u16) -> Result<(), aoww_core::sim::CommandError> {
    aoww_core::sim::world_commands::try_apply_command(
        w,
        &aoww_core::sim::Command::Economy(aoww_core::sim::EconomyCommand::RecruitColonial {
            owner: aoww_core::sim::CountryId(owner),
            subject: aoww_core::sim::CountryId(subject),
            template,
            count,
        }),
    )
}

#[test]
fn recruiting_with_a_subjects_template_needs_its_overlord_and_a_level_that_pays_manpower() {
    let mut w = subject_world();
    assert!(!w.training_state.templates[1].is_empty(), "the subject has a division template");
    // A level with no manpower share refuses, leaving everything as it was.
    edit_level(&mut w, "autonomy_puppet", |t| t.manpower_share = 0.0);
    let before = aoww_core::testkit::world_bytes(&w);
    assert!(matches!(recruit_colonial(&mut w, 0, 1, 0, 1), Err(aoww_core::sim::CommandError::Forbidden(_))));
    assert_eq!(aoww_core::testkit::world_bytes(&w), before, "a refused command changes nothing");
    edit_level(&mut w, "autonomy_puppet", |t| t.manpower_share = 0.7);
    // Not the overlord of that subject / not a subject at all.
    assert!(matches!(recruit_colonial(&mut w, 2, 1, 0, 1), Err(aoww_core::sim::CommandError::Forbidden(_))));
    assert!(matches!(recruit_colonial(&mut w, 0, 2, 0, 1), Err(aoww_core::sim::CommandError::Forbidden(_))));
    assert!(matches!(recruit_colonial(&mut w, 0, 99, 0, 1), Err(aoww_core::sim::CommandError::Forbidden(_))));
    // A level the data does not define pays nothing.
    w.diplomacy.subjects.autonomy_state[1] = "unknown_level".into();
    assert!(matches!(recruit_colonial(&mut w, 0, 1, 0, 1), Err(aoww_core::sim::CommandError::Forbidden(_))));
    w.diplomacy.subjects.autonomy_state[1] = "autonomy_puppet".into();
    // A zero count, a template the subject lacks.
    assert!(matches!(recruit_colonial(&mut w, 0, 1, 0, 0), Err(aoww_core::sim::CommandError::Invalid(_))));
    let missing = w.training_state.templates[1].len() as u8;
    assert!(matches!(recruit_colonial(&mut w, 0, 1, missing, 1), Err(aoww_core::sim::CommandError::NotFound(_))));
    assert!(w.training_state.training[0].is_empty());
    // A full queue (100) accepts only what fits, then refuses.
    recruit_colonial(&mut w, 0, 1, 0, 150).unwrap();
    assert_eq!(w.training_state.training[0].len(), 100, "capped at the queue limit");
    assert!(matches!(recruit_colonial(&mut w, 0, 1, 0, 1), Err(aoww_core::sim::CommandError::Invalid(_))));
}

#[test]
fn a_colonial_run_uses_one_copy_of_the_template_and_the_subject_pays_its_share_when_training_starts() {
    let mut w = subject_world();
    edit_level(&mut w, "autonomy_puppet", |t| t.manpower_share = 0.7);
    let cost = w.training_state.templates[1][0].manpower_cost_from(&w.st.unit_data);
    let share = (cost as f64 * 0.7).round() as i64;
    assert!(share > 0 && share < cost);
    let source_name = w.training_state.templates[1][0].name.clone();
    let owner_templates = w.training_state.templates[0].len();
    recruit_colonial(&mut w, 0, 1, 0, 2).unwrap();
    // The owner works from a named copy; the subject's own list is untouched.
    let copy = format!("{source_name} ({})", w.st.tags[1]);
    assert_eq!(w.training_state.templates[0].len(), owner_templates + 1);
    let index = w.training_state.templates[0].iter().position(|t| t.name == copy).expect("the copy exists");
    assert_eq!(index, owner_templates);
    assert_eq!(w.training_state.templates[1][0].name, source_name);
    let queue = &w.training_state.training[0];
    assert_eq!(queue.len(), 2);
    assert!(queue.iter().all(|t| t.template_id as usize == index && t.colonial_from == Some(1) && !t.started && t.subject_manpower == 0));
    assert!(w.training_state.recruit_manual[0], "the player now does the recruiting");
    // A second run reuses the copy.
    recruit_colonial(&mut w, 0, 1, 0, 1).unwrap();
    assert_eq!(w.training_state.templates[0].len(), owner_templates + 1);
    assert_eq!(w.training_state.training[0].len(), 3);
    // Both pools can pay: each started division takes `share` from the subject and the rest from the
    // owner. A control run without the queue gives the pools' natural change over the same day.
    w.pools.manpower[0] = 10_000_000;
    w.pools.manpower[1] = 10_000_000;
    let mut control = w.clone();
    control.training_state.training[0].clear();
    aoww_core::sim::world_day::step_day(&mut w);
    aoww_core::sim::world_day::step_day(&mut control);
    let started: Vec<_> = w.training_state.training[0].iter().filter(|t| t.started).collect();
    assert_eq!(started.len(), 3, "all three began");
    assert!(started.iter().all(|t| t.subject_manpower == share));
    assert_eq!(control.pools.manpower[1] - w.pools.manpower[1], 3 * share, "the subject paid its share of each division");
    assert_eq!(control.pools.manpower[0] - w.pools.manpower[0], 3 * (cost - share), "the owner paid the rest");
}

#[test]
fn a_colonial_run_waits_for_the_subjects_manpower_and_is_dropped_when_the_level_stops_paying() {
    let mut w = subject_world();
    edit_level(&mut w, "autonomy_puppet", |t| t.manpower_share = 0.7);
    recruit_colonial(&mut w, 0, 1, 0, 1).unwrap();
    w.pools.manpower[0] = 10_000_000;
    w.pools.manpower[1] = 0;
    let mut dropped = w.clone();
    let mut freed = w.clone();
    aoww_core::sim::world_day::step_day(&mut w);
    assert!(matches!(w.training_state.training[0].as_slice(), [t] if !t.started), "no manpower in the subject: it waits");
    // The level stops paying: the queued run is dropped.
    edit_level(&mut dropped, "autonomy_puppet", |t| t.manpower_share = 0.0);
    aoww_core::sim::world_day::step_day(&mut dropped);
    assert!(dropped.training_state.training[0].is_empty());
    // The subject leaves its overlord: dropped as well.
    freed.diplomacy.subjects.overlord[1] = None;
    aoww_core::sim::world_day::step_day(&mut freed);
    assert!(freed.training_state.training[0].is_empty());
}

#[test]
fn cancelling_a_started_colonial_division_gives_each_side_its_part_back() {
    let mut w = subject_world();
    edit_level(&mut w, "autonomy_puppet", |t| t.manpower_share = 0.7);
    let cost = w.training_state.templates[1][0].manpower_cost_from(&w.st.unit_data);
    let share = (cost as f64 * 0.7).round() as i64;
    recruit_colonial(&mut w, 0, 1, 0, 1).unwrap();
    w.pools.manpower[0] = 10_000_000;
    w.pools.manpower[1] = 10_000_000;
    aoww_core::sim::world_day::step_day(&mut w);
    assert!(w.training_state.training[0][0].started);
    let (own, sub) = (w.pools.manpower[0], w.pools.manpower[1]);
    aoww_core::testkit::diplomacy::apply(
        &mut w,
        &aoww_core::sim::Command::Economy(aoww_core::sim::EconomyCommand::CancelTraining { owner: aoww_core::sim::CountryId(0), index: 0 }),
    );
    assert!(w.training_state.training[0].is_empty());
    assert_eq!(w.pools.manpower[1] - sub, share, "the subject's part goes back to the subject");
    assert_eq!(w.pools.manpower[0] - own, cost - share, "the owner's part goes back to the owner");
}

#[test]
fn a_save_with_a_colonial_run_naming_no_country_is_refused_on_synthetic_data() {
    let mut w = subject_world();
    let run = |colonial_from, subject_manpower, started| aoww_core::sim::Training {
        template_id: 0,
        days_left: 10,
        priority: 1,
        deploy_state: u32::MAX,
        started,
        veteran_manpower: false,
        equipment: [0; aoww_core::sim::KINDS],
        named_equipment: Default::default(),
        colonial_from,
        subject_manpower,
    };
    let path = aoww_core::testkit::TempSave::new("colonial_synthetic");
    let loads = |w: &World| {
        aoww_core::sim::save_state::save_to(w, &path).unwrap();
        aoww_core::sim::save_state::load_from(&mut w.clone(), &path).is_ok()
    };
    assert!(loads(&w));
    // (source, paid, started): an unknown country, itself, a negative payment, a payment with no source,
    // a payment before the training started.
    for (from, paid, started) in
        [(Some(u16::MAX), 1, true), (Some(0), 1, true), (Some(1), -5, true), (None, 100, true), (Some(1), 100, false)]
    {
        w.training_state.training[0] = vec![run(from, paid, started)];
        assert!(!loads(&w), "{from:?} {paid} {started}");
    }
    w.training_state.training[0] = vec![run(Some(1), 100, true)];
    assert!(loads(&w));
}
