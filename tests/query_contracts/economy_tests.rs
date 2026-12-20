//! Query/view-asserting tests extracted from `aoww-core` economy test files.

use crate::view::economy_ui::{Choice, ProductionCategory};
use aoww_commands::{Command, DiplomacyCommand};
use aoww_core::sim::equipment_designs::EquipmentDesign;
use aoww_core::sim::{EquipmentType, KINDS, LendLeaseLine, ProductionLine, Training, WarMode};
use aoww_core::testkit::{real_world, world};
use std::sync::Arc;

#[test]
fn allocated_production_snapshot_and_weekly_output_ignore_spare_factories() {
    let (mut w, _) = world(WarMode::None);
    w.production.production_lines.iter_mut().for_each(Vec::clear);
    w.buildings.offsite_buildings[0][1] = 100;
    let checksum = aoww_core::sim::world_day::checksum(&w);
    let snap = crate::query::take_snapshot_for(&aoww::query::RULES, &w, Some(0));
    assert_eq!(snap.land_production_weekly[0], [0.0; KINDS]);
    assert!(snap.production_lines[0].is_empty());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum, "query has no hidden allocation");

    w.production.production_lines[0].push(ProductionLine {
        id: 1,
        equipment_type: EquipmentType::InfantryWeapons,
        factories: 2,
        ..Default::default()
    });
    let mut spare = w.clone();
    w.buildings.offsite_buildings[0][1] = 2;
    spare.buildings.offsite_buildings[0][1] = 100;
    assert_eq!(
        crate::query::economy_ui::land_production_weekly(&aoww::query::RULES, &w),
        crate::query::economy_ui::land_production_weekly(&aoww::query::RULES, &spare)
    );
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; final combined verification")]
fn equipment_refit_designer_preview_matches_personnel_projection_without_mutation() {
    let Some((mut w, data)) = real_world(WarMode::None) else {
        return;
    };
    let c = data.tag("GER").unwrap();
    let id = w.divisions.iter().find(|d| d.owner == c).unwrap().id;
    w.divisions.retain(|d| d.id == id);
    let tid = w.divisions[0].template_id;
    w.training_state.training[c as usize].clear();
    w.training_state.training[c as usize].push(Training { template_id: tid, started: true, ..Default::default() });
    let old = w.training_state.templates[c as usize][tid as usize].clone();
    let mut new = old.clone();
    new.tank_battalions += 1;
    let (_, kept, returned) = aoww_core::sim::equipment_refit::division_refit_personnel(&w, &w.divisions[0], &old, &new).unwrap();
    let before = aoww_core::sim::world_day::checksum(&w);
    let p = crate::query::designers::DesignerQueries::new(&w, c).division_refit_preview(tid, &new).unwrap();
    assert_eq!(p.divisions, 1);
    assert_eq!(p.personnel_shortage, new.manpower_cost_from(&w.st.unit_data) - kept);
    assert_eq!(p.manpower_returned, returned);
    assert_eq!(p.experience_retention, 1.0);
    assert_eq!(p.training_reservations_reset, 1);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
}

#[test]
fn missile_lend_lease_queries_project_rows_inventory_and_shipments() {
    let mut data = aoww_core::testkit::grid_data(24, 6, &["GER", "FRA", "ENG"], 2, 2);
    let temp = std::env::temp_dir();
    let root = temp.join(format!("aoww-query-missile-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("models.txt"),
        "equipments={
            guided_missile_equipment={is_archetype=yes is_buildable=yes type=missile build_cost_ic=36 lend_lease_cost=1.5 can_license=no allow_mission_type={strategic_bomber} can_be_produced={always=yes}}
            guided_missile_equipment_1={archetype=guided_missile_equipment one_use_only=yes air_range=4000 maximum_speed=640 air_bombing=450}
        }",
    )
    .unwrap();
    data.equipment = aoww_core::equipment::load(&root).unwrap();
    std::fs::remove_dir_all(root).unwrap();
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(24, 6, 0)), &data, WarMode::None, 1.0);
    let mut d = EquipmentDesign {
        id: 500,
        version: 1,
        name: "V1".into(),
        kind: Some(EquipmentType::GuidedMissile),
        ready: true,
        allow_without_tech: true,
        ..Default::default()
    };
    d.plan.equipment = "guided_missile_equipment_1".into();
    d.plan.complete = true;
    d.plan.ic_cost = 1000;
    d.plan.stats = std::collections::BTreeMap::from([("air_range".into(), 500.0), ("maximum_speed".into(), 600.0)]);
    w.equipment.next_design_id = 501;
    w.equipment.equipment_designs[0].push(d);
    w.strategic.missile_stock[0].insert(500, 10);
    w.statecraft.world_tension.tension = 1000;
    w.politics.ideology[1] = w.politics.ideology[0];
    let (t0, t1, t2) = (w.st.tags[0].clone(), w.st.tags[1].clone(), w.st.tags[2].clone());
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &aoww_core::testkit::script(&format!("{t1} = {{ declare_war_on = {{ target = {t2} type = annex_everything }} }}")),
        0,
    );
    w.commerce.lend_lease.lend_leases.resize_with(1, Default::default);
    w.commerce.lend_lease.lend_leases[0].sender = 0;
    w.commerce.lend_lease.lend_leases[0].receiver = 1;
    w.commerce.lend_lease.lend_leases[0].lines.push(LendLeaseLine {
        kind: EquipmentType::GuidedMissile as u8,
        model: 500,
        amount: 3,
        ..Default::default()
    });
    let rows = crate::query::government::missile_lend_lease_rows(&aoww::query::RULES, &w, 0, 1);
    let row = rows.iter().find(|r| r.model == 500).unwrap();
    assert_eq!((row.stock, row.pending, row.sailing), (10, 0, 0));
    assert_eq!(row.blocked.as_deref(), None);

    let command = crate::query::government::missile_lend_lease_command(&aoww::query::RULES, &w, 0, 1, 500, 1, false, false, false).unwrap();
    w.wars.declare(0, 1);
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[command]);
    assert_eq!(w.commerce.lend_lease.lend_leases[0].lines[0].amount, 3, "queued stale permission cannot add a line");

    w.strategic.missile_stock[1].insert(500, 3);
    w.strategic.missile_lend_lease_origins.resize_with(1, Default::default);
    w.strategic.missile_lend_lease_origins[0].owner = 1;
    w.strategic.missile_lend_lease_origins[0].model = 500;
    w.strategic.missile_lend_lease_origins[0].lots.resize_with(1, Default::default);
    w.strategic.missile_lend_lease_origins[0].lots[0].chain = vec![0, 1];
    w.strategic.missile_lend_lease_origins[0].lots[0].count = 3;
    let inv = crate::query::government::missile_lend_lease_inventory(&w, 1);
    let stock = inv.iter().find(|r| r.launcher.is_none()).unwrap();
    assert_eq!((stock.model, stock.count), (500, 3));
    assert_eq!(stock.origins[0].chain, [t0.as_str(), t1.as_str()]);
    assert!(crate::query::government::missile_lend_lease_inventory(&w, 2).is_empty());

    w.commerce.lend_lease.lend_lease_shipments.resize_with(1, Default::default);
    let s = &mut w.commerce.lend_lease.lend_lease_shipments[0];
    s.sender = 1;
    s.receiver = 2;
    s.missile_models.0.insert(500, 2);
    s.missile_origins.resize_with(1, Default::default);
    s.missile_origins[0].model = 500;
    s.missile_origins[0].lots.resize_with(1, Default::default);
    s.missile_origins[0].lots[0].chain = vec![0, 1, 2];
    s.missile_origins[0].lots[0].count = 2;
    for observer in [1, 2] {
        let rows = crate::query::government::missile_lend_lease_shipments(&w, observer);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].origins[0].chain, [t0.as_str(), t1.as_str(), t2.as_str()]);
    }
    assert!(crate::query::government::missile_lend_lease_shipments(&w, 0).is_empty());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn lend_lease_command_respects_tension_and_stockpile_fraction() {
    let Some((mut w, data)) = real_world(WarMode::None) else {
        return;
    };
    let (ger, pol, usa) = (data.tag("GER").unwrap(), data.tag("POL").unwrap(), data.tag("USA").unwrap());
    w.wars.declare(ger, pol);
    w.statecraft.world_tension.tension = 0;
    assert_eq!(crate::query::government::lend_lease_command(&w, usa, pol).map(|_| ()), None);
    w.statecraft.world_tension.tension = 500;
    let command = crate::query::government::lend_lease_command(&w, usa, pol).expect("the panel's lend-lease");
    let Command::Diplomacy(DiplomacyCommand::LendLease { lines, .. }) = &command else { unreachable!() };
    let slot = EquipmentType::InfantryWeapons.stock_slot().unwrap();
    let held = w.equipment.stockpiles[usa as usize][slot];
    let expected = (held as f64 * 0.25) as u32;
    assert!(lines.iter().any(|l| l.amount == expected && l.monthly));
}

#[test]
fn production_admission_picker_and_selection_commands_gate_locked_equipment() {
    let (mut w, _) = world(WarMode::None);
    let temp = std::env::temp_dir();
    let root = temp.join(format!("aoww-query-admission-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("models.txt"),
        "equipments={
            infantry_equipment={is_archetype=yes build_cost_ic=0.5}
            infantry_equipment_1={archetype=infantry_equipment year=1936}
            artillery_equipment={is_archetype=yes build_cost_ic=4}
            artillery_equipment_1={archetype=artillery_equipment year=1939}
        }",
    )
    .unwrap();
    let st = Arc::make_mut(&mut w.st);
    st.equipment = Arc::new(aoww_core::equipment::load(&root).unwrap());
    std::fs::remove_dir_all(root).unwrap();
    st.tech = Arc::new(aoww_core::tech::TechData {
        techs: ["infantry_equipment_1", "artillery_equipment_1"]
            .into_iter()
            .map(|id| aoww_core::tech::Technology { id: id.into(), enables: vec![id.into()], ..Default::default() })
            .collect(),
        ..Default::default()
    });
    w.research.researched.iter_mut().for_each(|r| *r = vec![true, false]);
    let chooser = crate::query::economy_ui::production_choices(&aoww::query::RULES, &w, 0, ProductionCategory::Infantry);
    assert!(chooser.contains(&Choice::Default(EquipmentType::InfantryWeapons)));
    assert!(!chooser.contains(&Choice::Default(EquipmentType::Artillery)));
    assert!(
        crate::query::economy_ui::production_selection_commands(
            &aoww::query::RULES,
            &w,
            0,
            Some(ProductionCategory::Infantry),
            None,
            Choice::Default(EquipmentType::Artillery),
        )
        .is_err()
    );
}

#[test]
fn licensing_checks_selected_seller_once_and_hides_ungranted_models() {
    use aoww_core::sim::licenses::{LicenseAccess, LicenseSource};
    use aoww_query::model::production_licenses::{Rules, assemble};
    use std::sync::atomic::{AtomicUsize, Ordering};
    static CHECKS: AtomicUsize = AtomicUsize::new(0);
    let (mut w, _) = world(WarMode::None);
    w.alive[1] = true;
    let seller = w.st.tags[1].clone();
    w.equipment.equipment_designs[1] =
        (1..=256).map(|id| EquipmentDesign { id, name: format!("model {id}"), ..Default::default() }).collect();
    let rules = Rules {
        request_error: |_, _, seller| {
            if seller.index() == 1 {
                CHECKS.fetch_add(1, Ordering::Relaxed);
            }
            Some("restricted".into())
        },
        freeze: |_, _, _| panic!("hidden designs must not be inspected"),
        named_cost: |_, _| 3,
        cost: |_, _| 1,
    };
    w.commerce.equipment_market.production_licensing.access.clear();
    assert!(assemble(&w, 0, Some(&seller), &rules).models.is_empty());
    w.commerce.equipment_market.production_licensing.access.push(LicenseAccess { seller: 1, buyer: 0 });
    let rules = Rules { freeze: |_, _, source| matches!(source, LicenseSource::Equipment { .. }).then(Default::default), ..rules };
    CHECKS.store(0, Ordering::Relaxed);
    let panel = assemble(&w, 0, Some(&seller), &rules);
    assert_eq!(CHECKS.load(Ordering::Relaxed), 1);
    assert_eq!(panel.models.len(), 256);
    assert!(panel.models.iter().all(|m| m.daily_factories == 3 && m.blocked.as_deref() == Some("restricted")));
}

#[test]
fn catalog_queue_only_skips_location_validation_and_keeps_revision() {
    let (mut w, _) = world(WarMode::None);
    w.session.player_command_journal.revision = 17;
    let queue = crate::query::catalog_construction::panel(&aoww::query::RULES, &w, 0, Some(u32::MAX), false);
    assert!(queue.choices.is_empty() && queue.location_error.is_none());
    assert_eq!(queue.revision, 17);
    let choices = crate::query::catalog_construction::panel(&aoww::query::RULES, &w, 0, Some(u32::MAX), true);
    assert!(choices.choices.is_empty() && choices.location_error.is_some());
}

#[test]
fn snapshot_totals_match_independent_population_and_trade_queries() {
    let (mut w, _) = world(WarMode::None);
    w.state_grid.state_population_growth[0] = 42;
    let rules = &aoww::query::RULES;
    let snap = aoww_query::query::take_snapshot_for(rules, &w, Some(0));
    for (id, &population) in snap.country_population.iter().enumerate() {
        assert_eq!(population, aoww_core::sim::country_overview::country_population(&w, aoww_types::CountryId(id as u16)));
    }
    assert_eq!(snap.trade_offers, aoww_query::query::trade_offers(rules, &w, 0));
    let direct = aoww_query::model::snapshot::assemble(&w, &rules.snapshot);
    assert_eq!(snap.state_resource_totals, direct.state_resource_totals);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires full state and modifier data")]
fn parallel_state_rows_preserve_map_order_and_population_totals() {
    let (w, _) = real_world(WarMode::None).expect("full map required");
    let rules = &aoww::query::RULES.snapshot;
    assert!(w.st.states.len() >= 128);
    let snapshot = |threads| {
        rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .unwrap()
            .install(|| aoww_query::model::snapshot::assemble_with_policy(&w, rules, true))
    };
    let serial = snapshot(1);
    let parallel = snapshot(8);
    assert_eq!(serial.state_resource_totals, parallel.state_resource_totals);
    assert_eq!(serial.country_population, parallel.country_population);
    for (id, &population) in parallel.country_population.iter().enumerate() {
        assert_eq!(population, aoww_core::sim::country_overview::country_population(&w, aoww_types::CountryId(id as u16)));
    }
}
