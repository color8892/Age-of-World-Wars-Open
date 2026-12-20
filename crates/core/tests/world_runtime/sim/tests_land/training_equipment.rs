use super::super::AirMission;
use super::super::AirWingType;
use super::super::Arc;
use super::super::BTreeMap;
use super::super::Bin;
use super::super::Command;
use super::super::CountryId;
use super::super::DISRUPTION_SCALE;
use super::super::DivisionKind;
use super::super::DivisionTemplate;
use super::super::EquipmentType;
use super::super::FULL;
use super::super::Header;
use super::super::NavalMission;
use super::super::Sailing;
use super::super::Training;
use super::super::WarMode;
use super::super::WeatherCondition;
use super::super::World;
use super::super::actual_convoy_defence_fleets;
use super::super::convoy_raid;
use super::super::kit_from_basic;
use super::super::logistics_train_disruption_factor;
use super::super::save_path;
use super::super::supply_disruption_throughput_factor;
use super::super::world;
use crate::sim::equipment_designs::freeze_script_train_model;
use crate::testkit::scenarios::air_search_hour;
use crate::testkit::scenarios::air_strikes_hour;
use crate::testkit::scenarios::naval_operations_hour;
use crate::testkit::scenarios::tick_naval_search;
use aoww_core::sim::test_runtime::air_operations;
use aoww_core::sim::test_runtime::air_strike_reaches_state;
use aoww_core::sim::test_runtime::supply_seeds;
use aoww_core::sim::test_runtime::tick_army_experience;
use aoww_core::testkit::scenarios::air_mission_assessment_at;
use aoww_core::testkit::scenarios::aircraft_model_stat_for;
use aoww_core::testkit::scenarios::capture_from_fallen;
use aoww_core::testkit::scenarios::cleanup_and_recruit;
#[cfg(test)]
use aoww_core::testkit::scenarios::clear_train_inventory_owner;
use aoww_core::testkit::scenarios::connect_railways;
use aoww_core::testkit::scenarios::deploy_aircraft_batches;
use aoww_core::testkit::scenarios::is_air_base_of;
use aoww_core::testkit::scenarios::tick_supply_disruption;
use aoww_core::testkit::steps::change_named_aircraft_stock;
use aoww_core::testkit::steps::declare_war;

#[test]
fn template_edits_require_army_xp_and_daily_advisor_gain_replenishes_it() {
    let _backdrop = crate::testkit::synthetic_backdrop();
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let c = ger as usize;
    let original = w.training_state.templates[c][0].clone();
    let mut changed = original.clone();
    changed.infantry_battalions += 1;
    let cost = changed.save_xp_cost(&w.training_state.templates[c], Some(0), &w.st.defines).unwrap();
    assert_eq!(cost, w.st.defines.division_change_cost_xp);
    w.experience.army_experience[c] = cost * 100 - 1;
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::UpdateTemplate { owner: CountryId(ger), index: 0, template: changed.clone() })],
    );
    assert_eq!(w.training_state.templates[c][0], original, "insufficient XP cannot change a template");
    assert_eq!(w.experience.army_experience[c], cost * 100 - 1);

    w.experience.army_experience[c] = cost * 100;
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::UpdateTemplate { owner: CountryId(ger), index: 0, template: changed.clone() })],
    );
    assert_eq!(w.training_state.templates[c][0], changed);
    assert_eq!(w.experience.army_experience[c], 0, "the command itself pays the quoted XP");

    let mut renamed = changed.clone();
    renamed.name = "新名称".into();
    assert_eq!(renamed.save_xp_cost(&w.training_state.templates[c], Some(0), &w.st.defines), Some(0));
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::UpdateTemplate { owner: CountryId(ger), index: 0, template: renamed.clone() })],
    );
    assert_eq!(w.training_state.templates[c][0].name, "新名称");
    let mut duplicate = renamed.clone();
    duplicate.name = "免费副本".into();
    let before = w.training_state.templates[c].len();
    assert_eq!(duplicate.save_xp_cost(&w.training_state.templates[c], None, &w.st.defines), Some(0));
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::CreateTemplate { owner: CountryId(ger), template: duplicate })],
    );
    assert_eq!(w.training_state.templates[c].len(), before + 1);

    let mut different = renamed;
    different.infantry_battalions += 1;
    different.name = "新营".into();
    let create_cost = different.save_xp_cost(&w.training_state.templates[c], None, &w.st.defines).unwrap();
    assert!(create_cost > 0);
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::CreateTemplate { owner: CountryId(ger), template: different.clone() })],
    );
    assert_eq!(w.training_state.templates[c].len(), before + 1, "creation also checks XP");
    w.experience.army_experience[c] = create_cost * 100;
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::CreateTemplate { owner: CountryId(ger), template: different })],
    );
    assert_eq!(w.training_state.templates[c].len(), before + 2);
    assert_eq!(w.experience.army_experience[c], 0);

    w.countries.country_mods[c].army_experience_daily = 0.2;
    w.countries.country_mods[c].army_experience_factor = 0.5;
    tick_army_experience(&mut w);
    assert_eq!(w.experience.army_experience[c], 30, "0.2 XP per day with +50% is 0.3 XP");
    w.experience.army_experience[c] = 49_990;
    tick_army_experience(&mut w);
    assert_eq!(w.experience.army_experience[c], 50_000, "the vanilla XP cap still applies");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn template_commands_enforce_technology_subunit_unlocks() {
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let c = ger as usize;
    let source = w.training_state.templates[c].iter().position(|t| t.tank_battalions == 0).unwrap();
    let original = w.training_state.templates[c][source].clone();
    let mut changed = original.clone();
    changed.tank_battalions = 1;
    let unlock = w.st.tech.techs.iter().position(|t| t.enables_subunits.iter().any(|u| u == "light_armor")).unwrap();
    w.research.researched[c].fill(false);
    w.experience.army_experience[c] = 50_000;
    assert_eq!(
        changed.newly_locked_subunit(&w.training_state.templates[c], Some(source), &w.st.tech, &w.research.researched[c]),
        Some("light_armor")
    );
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::UpdateTemplate { owner: CountryId(ger), index: source as u8, template: changed.clone() })],
    );
    assert_eq!(w.training_state.templates[c][source], original);
    assert_eq!(w.experience.army_experience[c], 50_000, "rejected edits must not spend XP");
    w.research.researched[c][unlock] = true;
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::UpdateTemplate { owner: CountryId(ger), index: source as u8, template: changed.clone() })],
    );
    assert_eq!(w.training_state.templates[c][source], changed);
    assert!(w.experience.army_experience[c] < 50_000);
}

#[test]
fn the_player_trains_divisions() {
    let _backdrop = crate::testkit::synthetic_backdrop();
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let c = ger as usize;
    let days = w.training_state.templates[c][0].training_days(&w.st.unit_data);
    let before = w.divisions.iter().filter(|d| d.owner == ger).count();
    let mp = w.pools.manpower[c];
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(crate::sim::EconomyCommand::Recruit { owner: CountryId(ger), template: 0, count: 2 })],
    );
    assert!(w.training_state.recruit_manual[c]);
    assert_eq!(w.training_state.training[c].len(), 2);
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(crate::sim::EconomyCommand::CancelTraining { owner: CountryId(ger), index: 1 })],
    );
    w.equipment.stockpiles[c] = [1_000_000; crate::sim::KINDS];
    w.pools.manpower[c] = mp.max(1_000_000);
    for _ in 0..days {
        cleanup_and_recruit(&mut w);
    }
    assert!(w.training_state.training[c].is_empty(), "trained after {days} days");
    let after = w.divisions.iter().filter(|d| d.owner == ger).count();
    assert!(after > before, "the division deployed");
}

#[test]
fn training_run_resize_inherits_conveyor_settings_and_refunds_cancelled_entry() {
    let _backdrop = crate::testkit::synthetic_backdrop();
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let c = ger as usize;
    w.pools.manpower[c] = 100_000;
    w.equipment.stockpiles[c] = [500; crate::sim::KINDS];
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(crate::sim::EconomyCommand::Recruit { owner: CountryId(ger), template: 0, count: 2 })],
    );
    let chosen_state = w.state_owner.iter().position(|&owner| owner == ger).unwrap() as u32;
    for t in &mut w.training_state.training[c] {
        t.priority = DivisionTemplate::PRIORITY_HIGH;
        t.deploy_state = chosen_state;
    }
    w.training_state.training[c][1].started = true;
    w.training_state.training[c][1].equipment[0] = 8;

    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(crate::sim::EconomyCommand::ResizeTrainingRun { owner: CountryId(ger), index: 0, count: 2, increase: true })],
    );
    assert_eq!(w.training_state.training[c].len(), 3);
    let added = &w.training_state.training[c][2];
    assert_eq!(added.priority, DivisionTemplate::PRIORITY_HIGH);
    assert_eq!(added.deploy_state, chosen_state);
    assert!(!added.started);
    assert_eq!(added.equipment, [0; crate::sim::KINDS]);
    assert_eq!(added.days_left, w.training_state.templates[c][0].training_days(&w.st.unit_data));
    assert!(w.training_state.recruit_manual[c]);

    let refund = w.training_state.templates[c][0].manpower_cost_from(&w.st.unit_data);
    let manpower_before_cancel = w.pools.manpower[c];
    let rifles_before_cancel = w.equipment.stockpiles[c][0];
    w.training_state.training[c][2].started = true;
    w.training_state.training[c][2].equipment[0] = 8;
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(crate::sim::EconomyCommand::ResizeTrainingRun { owner: CountryId(ger), index: 0, count: 3, increase: false })],
    );
    assert_eq!(w.training_state.training[c].len(), 2);
    assert_eq!(w.pools.manpower[c], manpower_before_cancel + refund);
    assert_eq!(w.equipment.stockpiles[c][0], rifles_before_cancel + 8);

    let before_stale = w.training_state.training[c].clone();
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(crate::sim::EconomyCommand::ResizeTrainingRun { owner: CountryId(ger), index: 0, count: 3, increase: false })],
    );
    assert_eq!(w.training_state.training[c], before_stale, "stale run count is ignored");
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(crate::sim::EconomyCommand::ResizeTrainingRun { owner: CountryId(ger), index: 0, count: 2, increase: false })],
    );
    assert_eq!(w.training_state.training[c].len(), 1);
    let only_entry = w.training_state.training[c].clone();
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(crate::sim::EconomyCommand::ResizeTrainingRun { owner: CountryId(ger), index: 0, count: 1, increase: false })],
    );
    assert_eq!(w.training_state.training[c], only_entry, "a conveyor always keeps at least one entry");
}

#[test]
fn training_conveyor_priority_controls_scarce_equipment_and_survives_saves() {
    let _backdrop = crate::testkit::synthetic_backdrop();
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let c = ger as usize;
    w.divisions.retain(|d| d.owner != ger);
    w.equipment.stockpiles[c] = [0; crate::sim::KINDS];
    w.pools.manpower[c] = 1_000_000;
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(crate::sim::EconomyCommand::Recruit { owner: CountryId(ger), template: 0, count: 2 })],
    );
    assert_eq!(w.training_state.training[c].len(), 2);
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(crate::sim::EconomyCommand::SetTrainingPriority {
            owner: CountryId(ger),
            index: 1,
            count: 1,
            priority: DivisionTemplate::PRIORITY_HIGH,
        })],
    );
    assert_eq!(w.training_state.training[c][0].priority, DivisionTemplate::PRIORITY_NORMAL);
    assert_eq!(w.training_state.training[c][1].priority, DivisionTemplate::PRIORITY_HIGH);
    let before = w.training_state.training[c].clone();
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(crate::sim::EconomyCommand::SetTrainingPriority { owner: CountryId(ger), index: 0, count: 2, priority: 99 })],
    );
    assert_eq!(w.training_state.training[c], before, "invalid priority changes nothing");
    let path = std::path::Path::new("target/test_saves").join(format!("training_priority_{}.aoww", std::process::id()));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    crate::sim::save_state::save_to(&w, &path).unwrap();
    let (mut loaded, _) = world(WarMode::None).unwrap();
    crate::sim::save_state::load_from(&mut loaded, &path).unwrap();
    std::fs::remove_file(&path).ok();
    assert_eq!(loaded.training_state.training[c], before);
    let need = loaded.training_state.templates[c][0].equipment_costs_from(&loaded.st.unit_data);
    loaded.equipment.stockpiles[c] = need;
    cleanup_and_recruit(&mut loaded);
    assert_eq!(loaded.training_state.training[c][0].equipment, [0; crate::sim::KINDS], "normal queue waits");
    assert_eq!(loaded.training_state.training[c][1].equipment, need, "high priority takes the stock first");
}

#[test]
fn training_deploys_in_chosen_state_and_rejects_foreign_location() {
    let _backdrop = crate::testkit::synthetic_backdrop();
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    let c = ger as usize;
    let chosen =
        w.st.states
            .iter()
            .enumerate()
            .find(|(i, state)| {
                w.state_owner[*i] == ger
                    && !state.provinces.contains(&w.capital[c].raw())
                    && state.provinces.iter().any(|&p| w.st.land[p as usize])
            })
            .map(|(i, _)| i as u32)
            .unwrap();
    let foreign = w.state_owner.iter().position(|&owner| owner == pol).unwrap() as u32;
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(crate::sim::EconomyCommand::Recruit { owner: CountryId(ger), template: 0, count: 1 })],
    );
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(crate::sim::EconomyCommand::SetTrainingLocation { owner: CountryId(ger), index: 0, count: 1, state: foreign })],
    );
    assert_eq!(w.training_state.training[c][0].deploy_state, u32::MAX, "foreign state rejected");
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(crate::sim::EconomyCommand::SetTrainingLocation { owner: CountryId(ger), index: 0, count: 1, state: chosen })],
    );
    assert_eq!(w.training_state.training[c][0].deploy_state, chosen);
    let path = std::path::Path::new("target/test_saves").join(format!("training_location_{}.aoww", std::process::id()));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    crate::sim::save_state::save_to(&w, &path).unwrap();
    let (mut loaded, _) = world(WarMode::None).unwrap();
    crate::sim::save_state::load_from(&mut loaded, &path).unwrap();
    std::fs::remove_file(&path).ok();
    assert_eq!(loaded.training_state.training[c][0].deploy_state, chosen);
    let old_ids: std::collections::HashSet<u32> = loaded.divisions.iter().map(|d| d.id).collect();
    loaded.equipment.stockpiles[c] = [1_000_000; crate::sim::KINDS];
    loaded.pools.manpower[c] = 1_000_000;
    let days = loaded.training_state.templates[c][0].training_days(&loaded.st.unit_data);
    for _ in 0..days {
        cleanup_and_recruit(&mut loaded);
    }
    let division = loaded.divisions.iter().find(|d| d.owner == ger && !old_ids.contains(&d.id)).expect("trained division deployed");
    assert!(loaded.st.states[chosen as usize].provinces.contains(&division.loc), "deployed in selected state");
}

/// T05 acceptance: captured equipment is only drawn by templates that
/// allow foreign equipment.
#[test]
fn foreign_equipment_flag_gates_the_captured_pool() {
    let run = |foreign: bool, pool: i64| {
        let (mut w, data) = crate::testkit::world(WarMode::None);
        let ger = data.tag("GER").unwrap();
        let c = ger as usize;
        for t in w.training_state.templates[c].iter_mut() {
            t.foreign_equipment = foreign;
        }
        for d in w.divisions.iter_mut().filter(|d| d.owner == ger) {
            d.strength = FULL / 2;
        }
        // Nothing domestic and no new production today: only the captured
        // pool can reinforce.
        for k in 0..crate::sim::KINDS {
            w.equipment.stockpiles[c][k] = 0;
            w.equipment.captured[c][k] = pool;
        }
        w.production.production_lines[c].clear();
        for m in w.buildings.state_mil.iter_mut() {
            *m = 0;
        }
        w.pools.manpower[c] = 10_000_000;
        let before: Vec<i32> = w.divisions.iter().filter(|d| d.owner == ger).map(|d| d.strength).collect();
        crate::sim::world_day::step_day(&mut w);
        let after: Vec<i32> = w.divisions.iter().filter(|d| d.owner == ger).map(|d| d.strength).collect();
        let gain: i32 = after.iter().zip(&before).map(|(a, b)| a - b).sum();
        (gain, w.equipment.captured[c][0])
    };
    // Integer equipment platforms let a few men rejoin without new equipment; that
    // personnel-only gain is the baseline every flag must at least match.
    let (baseline, _) = run(false, 0);
    let (blocked, kept) = run(false, 10_000);
    assert_eq!(blocked, baseline, "a template without foreign equipment cannot draw the captured pool");
    assert_eq!(kept, 10_000, "and the pool is untouched");
    let (allowed, left) = run(true, 10_000);
    assert!(allowed > baseline, "with the flag on, captured equipment reinforces");
    assert!(left < 10_000, "and the pool is drawn down");
}

/// T05 acceptance: equipment taken from a destroyed division goes to the
/// conqueror, and what leaves the destroyed unit is accounted for.
#[test]
fn captured_equipment_comes_from_destroyed_divisions() {
    let (mut w, data) = crate::testkit::world(WarMode::Historical);
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    let (gc, pc) = (ger as usize, pol as usize);
    declare_war(&mut w, CountryId(ger), CountryId(pol));
    // One Polish division at half strength sits on a German-held province.
    let loc = w.divisions.iter().find(|d| d.owner == ger).unwrap().loc;
    w.controller[loc as usize] = aoww_types::CountryId(ger);
    // No other divisions: nothing shoots the wrecks to zero strength, so
    // the removal path itself is what the test observes.
    w.divisions.clear();
    let mut d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(pol), loc, DivisionKind::Infantry, 0);
    // The removal boundary (docs/land.md): a division at 50 strength or less is
    // a wreck. What little kit it still carries is partly taken.
    d.strength = 50;
    let full = w.training_state.templates[pc][0].equipment_costs_from(&w.st.unit_data);
    let wreck_id = d.id;
    w.divisions.push(d);
    let before: [i64; crate::sim::KINDS] = w.equipment.captured[gc];
    let st = w.st.clone();
    capture_from_fallen(&mut w, &st);
    let after: [i64; crate::sim::KINDS] = w.equipment.captured[gc];
    for k in 0..crate::sim::KINDS {
        let share = (w.st.defines.base_capture_equipment_ratio * 1000.0).round() as i64;
        let expected = full[k] * 50 * share / (FULL as i64 * 1000);
        assert_eq!(after[k] - before[k], expected, "slot {k}: only the configured capture share is taken");
    }
    assert!(w.divisions.iter().all(|d| d.id != wreck_id), "the destroyed division is gone");
}

/// T05 acceptance: deleting a template keeps every reference valid, and a
/// template in use cannot be deleted.
#[test]
fn template_delete_refuses_while_in_use_and_keeps_references() {
    let (mut w, data) = crate::testkit::world(WarMode::None);
    let ger = data.tag("GER").unwrap();
    let c = ger as usize;
    w.experience.army_experience[c] = 50_000;
    let mut extra = DivisionTemplate::standard_infantry();
    extra.name = "Extra".into();
    w.training_state.templates[c].push(extra);
    let n = w.training_state.templates[c].len();
    let (last_idx, mid_idx) = ((n - 1) as u8, 1u8);
    // One division holds the first template, one the last.
    let loc = w.divisions.iter().find(|d| d.owner == ger).unwrap().loc;
    w.divisions.retain(|d| d.owner != ger);
    let mut holder = aoww_core::testkit::equipment::new_division(&mut w, CountryId(ger), loc, DivisionKind::Infantry, last_idx);
    holder.id = 910;
    let mut first = aoww_core::testkit::equipment::new_division(&mut w, CountryId(ger), loc, DivisionKind::Infantry, 0);
    first.id = 911;
    w.divisions.push(holder);
    w.divisions.push(first);
    // Both the last template and the first are in use: deleting either is
    // refused, since divisions refer to templates by their place.
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::DeleteTemplate { owner: CountryId(ger), index: last_idx })],
    );
    assert_eq!(w.training_state.templates[c].len(), n, "the last template is in use");
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::DeleteTemplate { owner: CountryId(ger), index: 0 })],
    );
    assert_eq!(w.training_state.templates[c].len(), n, "the first template is in use");
    // A training entry also counts as in use.
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::CreateTemplate {
            owner: CountryId(ger),
            template: {
                let mut t = DivisionTemplate::standard_infantry();
                t.name = "Queued".into();
                t
            },
        })],
    );
    let queued = (w.training_state.templates[c].len() - 1) as u8;
    w.training_state.training[c].push(Training {
        template_id: queued,
        days_left: 30,
        priority: DivisionTemplate::PRIORITY_NORMAL,
        deploy_state: u32::MAX,
        started: false,
        veteran_manpower: false,
        equipment: [0; crate::sim::KINDS],
        named_equipment: Default::default(),
        colonial_from: None,
        subject_manpower: 0,
    });
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::DeleteTemplate { owner: CountryId(ger), index: queued })],
    );
    assert_eq!(w.training_state.templates[c].len(), n + 1, "a queued template is in use");
    // Free the last template and delete a middle one: the swap-remove
    // moves the last template into the freed slot and repoints its users,
    // so every index stays valid and dense.
    w.divisions.retain(|d| d.id != 910);
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::DeleteTemplate { owner: CountryId(ger), index: mid_idx })],
    );
    assert_eq!(w.training_state.templates[c].len(), n, "the free middle template is gone");
    assert_eq!(w.training_state.templates[c][mid_idx as usize].name, "Queued", "the last template moved into the freed slot");
    assert_eq!(w.training_state.training[c][0].template_id, mid_idx, "its queue entry was repointed");
    assert!(
        w.divisions.iter().all(|d| (d.template_id as usize) < w.training_state.templates[c].len()),
        "division references stay in range"
    );
    assert_eq!(w.divisions.iter().find(|d| d.id == 911).unwrap().template_id, 0, "untouched references stay put");
}

/// T05 acceptance: a save taken mid-training restores equipment, manpower
/// and the captured pool unchanged.
#[test]
fn training_and_captured_equipment_survive_a_save() {
    let (mut w, data) = crate::testkit::world(WarMode::None);
    let ger = data.tag("GER").unwrap();
    let c = ger as usize;
    w.training_state.training[c].push(Training {
        template_id: 0,
        days_left: 42,
        priority: DivisionTemplate::PRIORITY_NORMAL,
        deploy_state: u32::MAX,
        started: true,
        veteran_manpower: false,
        equipment: kit_from_basic([10, 2, 1, 0, 0]),
        named_equipment: Default::default(),
        colonial_from: None,
        subject_manpower: 0,
    });
    w.equipment.captured[c] = kit_from_basic([321, 12, 7, 3, 1]);
    w.pools.manpower[c] = 123_456;
    let path = save_path("training_captured");
    crate::sim::save_state::save_to(&w, &path).unwrap();
    let saved_bytes = std::fs::read(&path).unwrap();
    assert_eq!(u32::from_le_bytes(saved_bytes[5..9].try_into().unwrap()), crate::save::version(), "the file carries the current version");
    let mut b = Bin::reader(saved_bytes);
    let mut h = Header::default();
    b.header(&mut h);
    assert!(!b.is_err(), "the current complete header is accepted");
    let (mut loaded, _) = crate::testkit::world(WarMode::None);
    crate::sim::save_state::load_from(&mut loaded, &path).unwrap();
    std::fs::remove_file(&path).ok();
    assert_eq!(loaded.equipment.captured[c], w.equipment.captured[c], "the captured pool comes back");
    assert_eq!(loaded.training_state.training[c].len(), 1);
    assert_eq!(loaded.training_state.training[c][0].equipment, kit_from_basic([10, 2, 1, 0, 0]));
    assert_eq!(loaded.training_state.training[c][0].days_left, 42);
    assert_eq!(loaded.pools.manpower[c], 123_456);
    assert_eq!(crate::sim::world_day::checksum(&loaded), crate::sim::world_day::checksum(&w));
}

#[test]
fn reinforcement_costs_manpower() {
    let run = |manpower: i64| {
        let (mut w, data) = crate::testkit::world(WarMode::None);
        let ger = data.tag("GER").unwrap();
        w.pools.manpower[ger as usize] = manpower;
        for d in w.divisions.iter_mut().filter(|d| d.owner == ger) {
            d.strength = FULL / 2;
        }
        crate::sim::world_day::step_day(&mut w);
        let max = w.divisions.iter().filter(|d| d.owner == ger).map(|d| d.strength).max().unwrap();
        (max, w.pools.manpower[ger as usize])
    };
    let (strength, _) = run(0);
    assert!(strength <= FULL / 2, "no manpower, no reinforcement (strength {strength})");
    let (strength, left) = run(10_000_000);
    assert!(strength > FULL / 2, "divisions are reinforced when men are available");
    assert!(left < 10_000_000, "reinforcement draws on the manpower pool");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn logistics_strikes_damage_and_save_fractional_train_losses() {
    let Some((mut w, data)) = world(WarMode::None) else { return };
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).air_wing_experience_min = Default::default();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).air_wing_experience_max = Default::default();
    assert_eq!(supply_disruption_throughput_factor(0), 1.0);
    assert_eq!(supply_disruption_throughput_factor(5_000), 0.5);
    assert_eq!(supply_disruption_throughput_factor(10_000), 0.0);
    assert_eq!(logistics_train_disruption_factor(0, &w.st.defines), 1.0);
    // Isolate train accounting from independently covered aircraft accident/AA losses.
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).air_accident_chance_base = 0.0;
    w.buildings.state_anti_air.fill(0);
    let ger = data.tag("GER").unwrap();
    let fra = data.tag("FRA").unwrap();
    declare_war(&mut w, CountryId(ger), CountryId(fra));
    connect_railways(&mut w);
    let (zone, target_state, target_hub, base_state) = (0..w.st.states.len())
        .filter(|&s| is_air_base_of(&w, s, CountryId(ger)))
        .find_map(|base| {
            (0..w.st.num_air_zones).find_map(|zone| {
                let enemy_states: Vec<usize> = (0..w.st.states.len())
                    .filter(|&s| {
                        w.st.state_air_zone.get(s).copied() == Some(zone as u16)
                            && crate::sim::world_map_state::state_holder(&w, s) == fra
                            && air_operations::reaches(&w.st, AirWingType::CAS, base as u16, w.st.states[s].capital as usize)
                    })
                    .collect();
                if enemy_states.is_empty() {
                    return None;
                }
                let target = enemy_states[(w.day as usize + zone) % enemy_states.len()];
                let has_active_rail = w.st.states[target].provinces.iter().any(|&a| {
                    let ai = a as usize;
                    w.controller.get(ai).copied() == Some(aoww_types::CountryId(fra))
                        && w.logistics.railway_start.get(ai).zip(w.logistics.railway_start.get(ai + 1)).is_some_and(|(&start, &end)| {
                            (start as usize..end as usize).any(|i| {
                                let b = w.logistics.railway_adj[i];
                                a < b
                                    && w.logistics.railway_levels[i] > 0
                                    && w.controller.get(b as usize).copied() == Some(aoww_types::CountryId(fra))
                            })
                        })
                });
                if !has_active_rail {
                    return None;
                }
                let nodes: Vec<usize> = w.st.states[target]
                    .provinces
                    .iter()
                    .map(|&p| p as usize)
                    .filter(|&p| {
                        w.st.hub.get(p).copied().unwrap_or(false) && w.controller.get(p).copied() == Some(aoww_types::CountryId(fra))
                    })
                    .collect();
                if nodes.is_empty() {
                    return None;
                }
                let hub = nodes[(w.day as usize + zone) % nodes.len()];
                if hub == w.capital[fra as usize].index() || w.logistics.hub_supply[hub] <= 0.0 {
                    return None;
                }
                Some((zone as u16, target, hub, base))
            })
        })
        .expect("a reachable French target with a connected hub and active railway");
    let cap_before = supply_seeds(&w)
        .into_iter()
        .find(|(p, _)| *p == target_hub as u32)
        .map(|(_, flow)| flow.cap)
        .expect("target hub contributes supply");
    w.logistics.supply_disruption[target_hub] = 5_000;
    let cap_after = supply_seeds(&w)
        .into_iter()
        .find(|(p, _)| *p == target_hub as u32)
        .map(|(_, flow)| flow.cap)
        .expect("partially disrupted target still contributes supply");
    assert!(cap_after < cap_before, "direct disruption reduces hub throughput");
    w.logistics.supply_disruption[target_hub] = 0;
    w.buildings.state_air_base[base_state] = 10;
    w.pools.fuel[ger as usize] = 1_000_000;
    // Use a native modular tactical bomber with a verified fitted unit role.
    // Germany's initial research already unlocks this frame, bomb bay and engine.
    w.air.experience[ger as usize] = w.st.defines.branch_experience_caps[1];
    let modules =
        BTreeMap::from([("fixed_main_weapon_slot".into(), "medium_bomb_bay".into()), ("engine_type_slot".into(), "engine_1_2x".into())]);
    let (model, _) = crate::sim::aircraft_designs::create_aircraft_design(
        &mut w,
        CountryId(ger),
        "medium_plane_airframe_0",
        "Logistics accounting bomber",
        &modules,
    )
    .unwrap();
    assert_eq!(crate::sim::equipment_inventory::equipment_design_any(&w, model).unwrap().kind, Some(EquipmentType::Cas));
    // Tactical bombers now use the CAS role; deploy their actual named batch
    // into a separate wing instead of editing an existing historical assignment.
    change_named_aircraft_stock(&mut w, CountryId(ger), model, EquipmentType::Cas, 4).unwrap();
    let wing_id = deploy_aircraft_batches(&mut w, CountryId(ger), base_state as u16, AirWingType::CAS, &[(Some(model), 4)], None).unwrap();
    let wing = w.air.wings.last_mut().unwrap();
    wing.target_zone = Some(zone);
    wing.mission = AirMission::LogisticsStrike;
    wing.days_in_zone = 90;
    clear_train_inventory_owner(&mut w, CountryId(fra)).unwrap();
    let train_model = freeze_script_train_model(&mut w, CountryId(fra), "train_equipment_1").unwrap().unwrap();
    assert_eq!(aoww_core::testkit::scenarios::add_train_stock(&mut w, CountryId(fra), Some(train_model), 10).unwrap(), 10);
    w.logistics.railway_spill_carry[target_state] = 999_000;
    let mut state_segments = Vec::new();
    for &a in &w.st.states[target_state].provinces {
        let ai = a as usize;
        for i in w.logistics.railway_start[ai] as usize..w.logistics.railway_start[ai + 1] as usize {
            let b = w.logistics.railway_adj[i];
            if a < b && w.logistics.railway_levels[i] > 0 && w.controller.get(b as usize).copied() == Some(aoww_types::CountryId(fra)) {
                state_segments.push((a, b));
            }
        }
    }
    let target_rail = state_segments[(w.day as usize + zone as usize) % state_segments.len()];
    let rail_levels_before = (
        crate::sim::supply::railway::railway_edge_level(&w, target_rail.0, target_rail.1),
        crate::sim::supply::railway::railway_edge_level(&w, target_rail.1, target_rail.0),
    );
    let rail_damage_before = (
        crate::sim::supply::railway::railway_edge_damage(&w, target_rail.0, target_rail.1),
        crate::sim::supply::railway::railway_edge_damage(&w, target_rail.1, target_rail.0),
    );

    w.state_grid.weather.fill(WeatherCondition::Clear);
    // Fuel the actual airport store for the final model/mission, unlimited by the
    // base's supply-scaled fuel flow, as this test isolates the strike accounting.
    crate::testkit::fuel_fixture_airports(&mut w);
    let strike_offset = (8..24)
        .find(|&hour| w.st.states[target_state].provinces.iter().all(|&p| !air_operations::is_night(&w.st.map, p as usize, hour)))
        .expect("target state has a daylight strike after the real mission delay");
    let prepare_window = |world: &mut World| {
        assert_eq!(world.air.wings.iter().find(|wing| wing.id == wing_id).unwrap().count, 4);
        assert_eq!(world.air.air_service.aircraft_service.wing_assignment(wing_id).unwrap().batch_of(Some(model)), Some(4));
        for offset in 0..=strike_offset {
            let hour = world.day as u64 * 24 + offset as u64;
            world.event_queue.script_military_hour = Some(hour);
            air_search_hour(world, hour);
        }
    };
    prepare_window(&mut w);
    let strike_hour = w.day as u64 * 24 + strike_offset as u64;
    let assessment = air_mission_assessment_at(
        &w,
        w.air.wings.iter().find(|wing| wing.owner == ger && wing.mission == AirMission::LogisticsStrike).unwrap(),
        strike_hour,
    );
    assert!(assessment.coverage > 0.0);
    assert_eq!(assessment.night_effect, 1.0, "the fixture's actual strike is in daylight");
    assert!((w.st.defines.air_logistics_train_damage_factor - 0.04).abs() < 1e-6);
    assert!((w.st.defines.air_logistics_railway_damage_spill_factor - 0.006).abs() < 1e-6);
    // The strike stats carry AIR_STRIKE_STAT_FACTOR; take it off the strike factors so one sortie still costs a fraction of a
    // train and its disruption drains in a day.
    {
        let d = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
        let factor = aoww_data::defines::AIR_STRIKE_STAT_FACTOR;
        d.air_logistics_train_damage_factor /= factor as f32;
        d.air_logistics_direct_disruption_damage_factor /= factor as f32;
        d.bombing.no_truck_disruption /= factor;
        d.bombing.truck_damage /= factor;
    }
    // Settled, fuelled, uncrowded sorties use the measured regional coverage.
    let efficiency = (100.0 * assessment.coverage).round() as u32;
    let sorties = 4 * efficiency / 100;
    assert_eq!(assessment.sorties, sorties);
    let ground = aircraft_model_stat_for(&w, CountryId(ger), model, AirMission::LogisticsStrike, "air_ground_attack").unwrap();
    // Mission efficiency admits whole physical sorties before payload is applied.
    let attack = sorties as f64 * ground * assessment.night_effect;
    let attackers = attack.round() as u32;
    assert_eq!(
        crate::sim::hub_trucks::live_hub_trucks_at(&w, target_hub as u32),
        0,
        "this fixture exercises the explicit unmotorized-hub disruption branch"
    );
    let disruption_damage = (attack * w.st.defines.air_logistics_direct_disruption_damage_factor as f64 * DISRUPTION_SCALE as f64).round()
        as u32
        + (attack * w.st.defines.bombing.no_truck_disruption * DISRUPTION_SCALE as f64).round() as u32;
    let train_damage = (attack * w.st.defines.air_logistics_train_damage_factor as f64 * 1_000_000.0).round() as u64;
    assert!((166_667..1_000_000).contains(&train_damage), "observable fractional train and rail loss");
    let rail_carry =
        999_000 + (train_damage as f64 * w.st.defines.air_logistics_railway_damage_spill_factor as f64).round() as u64 - 1_000_000;
    eprintln!(
        "LOGISTICS_ACCOUNTING base={base_state} zone={zone} coverage={} sorties={sorties} attackers={attackers} train_micro={train_damage}",
        assessment.coverage
    );
    air_strikes_hour(&mut w, strike_hour);
    assert_eq!(w.equipment.train_stockpiles[fra as usize], 10, "a partial train loss is carried rather than rounded away");
    assert_eq!(w.logistics.train_inventory[fra as usize].count(train_model), 10, "fractional damage does not prematurely debit model lots");
    assert_eq!(w.logistics.train_loss_carry[fra as usize], train_damage);
    assert_eq!(w.logistics.supply_disruption[target_hub], disruption_damage);
    assert_eq!(crate::sim::supply::railway::railway_edge_level(&w, target_rail.0, target_rail.1), rail_levels_before.0 - 1);
    assert_eq!(
        crate::sim::supply::railway::railway_edge_level(&w, target_rail.1, target_rail.0),
        rail_levels_before.1 - 1,
        "one spilled damage level updates both directed edge copies"
    );
    assert_eq!(crate::sim::supply::railway::railway_edge_damage(&w, target_rail.0, target_rail.1), rail_damage_before.0 + 1);
    assert_eq!(crate::sim::supply::railway::railway_edge_damage(&w, target_rail.1, target_rail.0), rail_damage_before.1 + 1);
    assert_eq!(w.logistics.railway_spill_carry[target_state], rail_carry);
    let path = save_path("train_loss_carry");
    crate::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = w.clone();
    crate::sim::save_state::load_from(&mut loaded, &path).unwrap();
    std::fs::remove_file(&path).ok();
    assert_eq!(loaded.logistics.train_loss_carry[fra as usize], train_damage);
    assert_eq!(loaded.logistics.train_inventory, w.logistics.train_inventory, "fractional-loss reload preserves actual train models");
    assert_eq!(loaded.logistics.supply_disruption[target_hub], disruption_damage);
    assert_eq!(loaded.logistics.railway_spill_carry[target_state], rail_carry);
    // Both the state and hub selectors rotate with the day. Their LCM
    // returns to this same physical hub on each separately funded flight.
    let state_rotation = (0..loaded.st.states.len())
        .filter(|&s| {
            loaded.st.state_air_zone.get(s).copied() == Some(zone)
                && crate::sim::world_map_state::state_holder(&loaded, s) == fra
                && air_strike_reaches_state(&loaded, CountryId(ger), zone, AirMission::LogisticsStrike, s)
        })
        .count() as u32;
    let hub_rotation = loaded.st.states[target_state]
        .provinces
        .iter()
        .filter(|&&p| crate::sim::nuclear_strikes::supply_hub_level(&loaded, p) > 0 && loaded.controller[p as usize] == fra)
        .count() as u32;
    assert!(state_rotation > 0 && hub_rotation > 0);
    let (mut divisor, mut remainder) = (state_rotation, hub_rotation);
    while remainder != 0 {
        (divisor, remainder) = (remainder, divisor % remainder);
    }
    let strike_day_step = (state_rotation / divisor).checked_mul(hub_rotation).unwrap();

    // Existing local disruption reduces the next strike's train damage.
    loaded.logistics.train_loss_carry[fra as usize] = 0;
    loaded.equipment.train_stockpiles[fra as usize] = 10;
    loaded.logistics.supply_disruption[target_hub] = 500;
    loaded.day += strike_day_step;
    prepare_window(&mut loaded);
    let hoisted = loaded.day as u64 * 24 + strike_offset as u64;
    air_strikes_hour(&mut loaded, hoisted);
    assert!(
        (1..train_damage).contains(&loaded.logistics.train_loss_carry[fra as usize]),
        "a real nonzero strike is reduced by existing hub disruption"
    );

    // Daily recovery applies the vanilla amount before recalculating supply.
    loaded.logistics.train_loss_carry[fra as usize] = train_damage;
    loaded.equipment.train_stockpiles[fra as usize] = 10;
    loaded.logistics.supply_disruption[target_hub] = 250;
    tick_supply_disruption(&mut loaded);
    assert_eq!(loaded.logistics.supply_disruption[target_hub], 100);
    loaded.logistics.supply_disruption[target_hub] = disruption_damage;
    tick_supply_disruption(&mut loaded);
    assert_eq!(loaded.logistics.supply_disruption[target_hub], 0);

    let days_to_loss = 1_000_000u64.div_ceil(train_damage);
    for strike in 2..=days_to_loss {
        tick_supply_disruption(&mut loaded);
        loaded.day += strike_day_step;
        prepare_window(&mut loaded);
        let hoisted = loaded.day as u64 * 24 + strike_offset as u64;
        air_strikes_hour(&mut loaded, hoisted);
        assert_eq!(
            loaded.equipment.train_stockpiles[fra as usize],
            10 - (strike * train_damage / 1_000_000) as i64,
            "fractional damage accumulates until exactly one train is lost"
        );
        assert_eq!(loaded.logistics.train_loss_carry[fra as usize], strike * train_damage % 1_000_000);
        assert_eq!(
            loaded.logistics.train_inventory[fra as usize].count(train_model),
            loaded.equipment.train_stockpiles[fra as usize],
            "each settled whole loss debits the same physical model once"
        );
    }
    assert_eq!(loaded.equipment.train_stockpiles[fra as usize], 9);
    assert_eq!(loaded.logistics.train_inventory[fra as usize].count(train_model), 9);
    assert!(aoww_core::testkit::scenarios::train_inventory_valid(&loaded));
}

/// T10: escorts defend the sea zone they are in. Two raiding zones, an
/// escort in only one of them: the escorted zone follows the escorted
/// formula, the other one the open-sea one.
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn escorts_blunt_raids_only_in_their_own_zone() {
    // The real map: 98 sea regions, so two raiding zones and an escort in
    // only one of them are three different places.
    let Some((mut w, data)) = crate::testkit::real_world(WarMode::Historical) else { return };
    let (ger, eng) = (data.tag("GER").unwrap(), data.tag("ENG").unwrap());
    declare_war(&mut w, CountryId(ger), CountryId(eng));
    let coasts: Vec<_> =
        (0..w.controller.len()).filter(|&p| w.controller[p] == eng && w.st.map.defs[p].coastal).map(|p| p as u32).collect();
    let source = coasts[0];
    let (route, zones) = coasts
        .iter()
        .skip(1)
        .filter_map(|&target| {
            let route = crate::sea_route::find(&w.st.map, &[source], &[target])?;
            let zones: std::collections::BTreeSet<_> = route
                .provinces
                .iter()
                .filter_map(|&p| w.st.prov_sea_zone.get(p as usize).copied())
                .filter(|&z| (z as usize) < w.st.num_sea_zones)
                .collect();
            (zones.len() >= 2).then_some((route, zones))
        })
        .next()
        .unwrap();
    let zones: Vec<_> = zones.into_iter().collect();
    let (z0, z1) = (zones[0], zones[1]);
    let d = w.divisions.iter_mut().find(|d| d.owner == eng).unwrap();
    d.loc = source;
    d.strength = FULL;
    d.org = FULL;
    let id = d.id;
    w.logistics.transit.sailings =
        vec![Sailing { division: id, owner: eng, target: *route.provinces.last().unwrap(), arrive_day: w.day + 100, convoys: 800 }];
    w.naval.sailing_routes.insert(id, route);
    let (fleets, start) = actual_convoy_defence_fleets(
        &mut w,
        &[
            (ger, z0, NavalMission::ConvoyRaiding, 40),
            (ger, z1, NavalMission::ConvoyRaiding, 40),
            (eng, z0, NavalMission::ConvoyEscort, 40),
        ],
    );
    w.logistics.transit.sailings[0].arrive_day = w.day + 100;
    w.pools.convoys[eng as usize] = 2000;
    // Equal raiders and escorts: the two countries' convoy war modifiers are set aside here.
    w.countries.country_mods[ger as usize].convoy_raiding_efficiency_factor = 0.0;
    w.countries.country_mods[eng as usize].convoy_escort_efficiency = 0.0;
    let escorted = convoy_raid(40, 800, 40).0;
    let open = convoy_raid(40, 800 - escorted, 0).0;
    for hour in start..start + 24 {
        w.day = (hour / 24) as u32;
        aoww_core::testkit::scenarios::prepare_navy_fuel_buffers(&mut w, hour);
        tick_naval_search(&mut w, hour);
        naval_operations_hour(&mut w, hour);
    }
    assert!(escorted < open, "escorts cut the losses ({} < {})", escorted, open);
    assert_eq!(2000 - w.pools.convoys[eng as usize], open + escorted, "zone {z0} ran escorted, zone {z1} ran open");
    // The submarines lost came from the escorted zone's raiders.
    let sub_losses: u32 = w.naval.fleet_registry.fleets.iter().filter(|f| fleets[..2].contains(&f.id)).map(|f| 40 - f.submarines).sum();
    assert!(sub_losses > 0, "the escorted zone cost the raiders submarines");
    assert!(
        w.naval.runtime.ships().any(|s| s.owner == ger && s.status == crate::naval_ship_runtime::ShipStatus::Sunk),
        "escort casualties have actual named submarine identities"
    );
}
