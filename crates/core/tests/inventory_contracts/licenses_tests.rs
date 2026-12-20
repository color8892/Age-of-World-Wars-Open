//! Production licenses: the script effect, triggers, fielded models, line speed, civilian
//! factory cost, ending and saves (all on the game's equipment).
use aoww_core::sim::equipment_bonuses::equipment_reward_snapshot;
use aoww_core::sim::equipment_designs::freeze_produced_train_model;
use aoww_core::sim::equipment_designs::line_resource_cost;
use aoww_core::sim::lend_lease::game_rule;
use aoww_core::sim::lend_lease::set_game_rule;
use aoww_core::sim::licenses::enabled_equipment;
use aoww_core::sim::licenses::is_licensing_to;
use aoww_core::sim::{Command, ProductionLine, WarMode, equipment_inventory, mio};
use aoww_core::sim::{CountryId, EquipmentType, KINDS, World};
use aoww_core::testkit::scenarios::refresh_country_mods;
use aoww_core::testkit::scenarios::tick_licenses;
use aoww_core::testkit::steps::cancel_license;
use aoww_core::testkit::steps::license_line_speed;
use aoww_core::testkit::steps::license_train_line_speed;
use aoww_country::politics::Ideology;
use aoww_sim_economy::licenses::try_cancel_license;
use aoww_types::res;
use std::sync::Arc;

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native train model costs and resources")]
fn anonymous_train_profile_uses_selected_researched_or_licensed_model() {
    let (mut w, data) = aoww_core::testkit::real_world(WarMode::None).expect("installed game data required");
    let (seller, buyer) = (data.tag("GER").unwrap(), data.tag("HUN").unwrap());
    let c = buyer as usize;
    w.commerce.equipment_market.licenses.clear();
    let line = ProductionLine { equipment_type: EquipmentType::Train, ..Default::default() };
    for selected in ["train_equipment_1", "train_equipment_2", "train_equipment_3"] {
        for (tech, done) in w.st.tech.techs.iter().zip(&mut w.research.researched[c]) {
            if tech.enables.iter().any(|m| m.starts_with("train_equipment_")) {
                *done = tech.enables.iter().any(|m| m == selected);
            }
        }
        let native = w.st.equipment.resolve_design(selected, None, &Default::default(), &Default::default()).unwrap();
        assert_eq!(
            native.ic_cost,
            match selected {
                "train_equipment_1" => 7000,
                "train_equipment_2" => 5000,
                _ => 10500,
            }
        );
        assert_eq!(native.resources[res::STEEL], if selected == "train_equipment_3" { 2 } else { 1 });
        assert_eq!(w.st.equipment.best_enabled_model(EquipmentType::Train.archetype(), &enabled_equipment(&w, c)), selected);
        let reward = (1.0 + equipment_reward_snapshot(&w, CountryId(buyer), selected, &[], None, true).bonus("build_cost_ic")).max(0.0);
        assert_eq!(
            aoww_core::sim::equipment_designs::line_profile(&w, c, &line),
            ((native.ic_cost as f64 * reward).round().max(1.0) as i64, native.resources)
        );
        let resource_reward =
            (1.0 + equipment_reward_snapshot(&w, CountryId(buyer), selected, &[], None, true).bonus("resources")).max(0.0);
        assert_eq!(line_resource_cost(&w, c, &line, 0.0), native.resources.map(|n| n as f64 * resource_reward));
    }
    // Only the old model is researched; a license supplies the cheaper model.
    for (tech, done) in w.st.tech.techs.iter().zip(&mut w.research.researched[c]) {
        if tech.enables.iter().any(|m| m.starts_with("train_equipment_")) {
            *done = tech.enables.iter().any(|m| m == "train_equipment_1");
        }
    }
    assert!(aoww_core::testkit::steps::create_license(&mut w, seller, buyer, "train_equipment_2", 0.0));
    let native = w.st.equipment.resolve_design("train_equipment_2", None, &Default::default(), &Default::default()).unwrap();
    let reward =
        (1.0 + equipment_reward_snapshot(&w, CountryId(buyer), "train_equipment_2", &[], None, true).bonus("build_cost_ic")).max(0.0);
    assert_eq!(
        aoww_core::sim::equipment_designs::line_profile(&w, c, &line),
        ((native.ic_cost as f64 * reward).round().max(1.0) as i64, native.resources)
    );
    cancel_license(&mut w, seller, buyer, "train_equipment_2");
    assert_eq!(w.st.equipment.best_enabled_model(EquipmentType::Train.archetype(), &enabled_equipment(&w, c)), "train_equipment_1");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native train models and MIC license coefficients")]
fn license_train_category_speed_uses_native_mic_rules_without_land_slot_aliases() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else {
        return;
    };
    let (seller, buyer) = (data.tag("GER").unwrap(), data.tag("HUN").unwrap());
    let c = buyer as usize;
    w.commerce.equipment_market.licenses.clear();
    w.countries.country_mods[c] = Default::default();
    w.diplomacy.factions.leader[seller as usize] = None;
    w.diplomacy.factions.leader[c] = None;
    for (tech, done) in w.st.tech.techs.iter().zip(&mut w.research.researched[c]) {
        if tech.enables.iter().any(|model| model.starts_with("train_equipment_")) {
            *done = tech.enables.iter().any(|model| model == "train_equipment_1");
        }
    }
    assert_eq!(EquipmentType::Train.stock_slot(), None);
    assert_eq!(w.st.equipment.kind_of("train_equipment_2"), Some(EquipmentType::Train));
    assert_eq!(w.st.equipment.year_of("train_equipment_2"), Some(1940));
    assert_eq!(license_train_line_speed(&w, c), 1.0);
    assert!(aoww_core::testkit::steps::create_license(&mut w, seller, buyer, "train_equipment_2", 0.0));
    assert_eq!(
        aoww_core::sim::licenses::license_cost(&w, &w.commerce.equipment_market.licenses[0]),
        0,
        "free civilian-factory price is independent of MIC speed"
    );
    let d = &w.st.defines;
    let expected = 1.0 + d.license_base_speed as f64 + 4.0 * d.license_speed_per_year as f64 + d.license_speed_not_faction as f64;
    assert!((license_train_line_speed(&w, c) - expected).abs() < 1e-9);
    assert_eq!(license_line_speed(&w, c), [1.0; KINDS], "a train license cannot alter any division-equipment slot");
    w.countries.country_mods[c].license_production_speed = 0.1;
    assert!((license_train_line_speed(&w, c) - expected - 0.1).abs() < 1e-7);
    w.countries.country_mods[c].license_tech_difference_speed = 1.0;
    assert!(
        (license_train_line_speed(&w, c) - (1.0 + d.license_base_speed as f64 + d.license_speed_not_faction as f64 + 0.1)).abs() < 1e-7
    );
    w.diplomacy.factions.leader[c] = Some(seller);
    w.diplomacy.factions.leader[seller as usize] = Some(seller);
    assert!((license_train_line_speed(&w, c) - (1.0 + d.license_base_speed as f64 + 0.1)).abs() < 1e-7);
    for (tech, done) in w.st.tech.techs.iter().zip(&mut w.research.researched[c]) {
        if tech.enables.iter().any(|model| model == "train_equipment_2") {
            *done = true;
        }
    }
    assert_eq!(license_train_line_speed(&w, c), 1.0, "researching the selected base model restores domestic category production");
    cancel_license(&mut w, seller, buyer, "train_equipment_2");
    assert_eq!(license_train_line_speed(&w, c), 1.0);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires actual native train MIC production")]
fn license_train_category_speed_reaches_actual_inventory_and_progress() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else {
        return;
    };
    let (seller, buyer) = (data.tag("GER").unwrap(), data.tag("HUN").unwrap());
    let c = buyer as usize;
    w.commerce.equipment_market.licenses.clear();
    w.production.production_lines.iter_mut().for_each(Vec::clear);
    w.production.production_manual.fill(true);
    w.buildings.state_mil.fill(0);
    w.buildings.offsite_buildings.fill([0; 3]);
    w.buildings.offsite_buildings[c][1] = 1000;
    w.commerce.trade.res_shortage.fill([0.0; res::N]);
    // Full energy and resources isolate the license speed from shortages.
    for resources in &mut w.resources.state_resources {
        resources.fill(1_000_000);
    }
    for (tech, done) in w.st.tech.techs.iter().zip(&mut w.research.researched[c]) {
        if tech.enables.iter().any(|model| model.starts_with("train_equipment_")) {
            *done = tech.enables.iter().any(|model| model == "train_equipment_1");
        }
    }
    let line = w.production.next_line_id;
    w.production.next_line_id += 1;
    w.production.production_lines[c].push(ProductionLine {
        id: line,
        equipment_type: EquipmentType::Train,
        factories: 1000,
        efficiency: 800,
        ..Default::default()
    });
    assert!(aoww_core::testkit::steps::create_license(&mut w, seller, buyer, "train_equipment_2", 0.0));
    let factor = license_train_line_speed(&w, c);
    assert!(factor > 0.0 && factor < 1.0);
    let mut domestic = w.clone();
    cancel_license(&mut domestic, seller, buyer, "train_equipment_2");
    let before = w.equipment.train_stockpiles[c];
    let domestic_before = domestic.equipment.train_stockpiles[c];
    let licensed_cost = aoww_core::sim::equipment_designs::line_profile(&w, c, &w.production.production_lines[c][0]).0;
    let domestic_cost = aoww_core::sim::equipment_designs::line_profile(&domestic, c, &domestic.production.production_lines[c][0]).0;
    let land_before = w.equipment.stockpiles.clone();
    aoww_core::testkit::scenarios::production(&mut w);
    aoww_core::testkit::scenarios::production(&mut domestic);
    let made = w.equipment.train_stockpiles[c] - before;
    let ordinary = domestic.equipment.train_stockpiles[c] - domestic_before;
    assert!(made > 0 && ordinary > made, "license reduction must affect real completed trains");
    let licensed_ic = made * licensed_cost + w.production.production_lines[c][0].progress;
    let domestic_ic = ordinary * domestic_cost + domestic.production.production_lines[c][0].progress;
    assert!(
        (licensed_ic as f64 - domestic_ic as f64 * factor).abs() < 2.0,
        "actual MIC including retained partial work consumes the license factor once"
    );
    assert_eq!(w.equipment.stockpiles, land_before, "train output cannot occupy a land-equipment slot");
    let (&model, &count) = w.logistics.train_inventory[c].0.iter().next().unwrap();
    assert_eq!(count, made);
    assert_eq!(aoww_core::sim::equipment_inventory::equipment_design_any(&w, model).unwrap().plan.equipment, "train_equipment_2");
    let (&domestic_model, &count) = domestic.logistics.train_inventory[c].0.iter().next().unwrap();
    assert_eq!(count, ordinary);
    assert_eq!(
        aoww_core::sim::equipment_inventory::equipment_design_any(&domestic, domestic_model).unwrap().plan.equipment,
        "train_equipment_1"
    );
    assert_eq!(w.production.production_lines[c][0].design_id, 0);
    assert!(aoww_core::testkit::equipment::train_inventory_valid(&w));
}

fn train_lot_production_fixture() -> (World, u16, u16) {
    let (mut w, data) = aoww_core::testkit::real_world(WarMode::None).expect("installed game data required");
    let (seller, buyer) = (data.tag("GER").unwrap(), data.tag("HUN").unwrap());
    let c = buyer as usize;
    w.commerce.equipment_market.licenses.clear();
    w.production.production_lines.iter_mut().for_each(Vec::clear);
    w.production.production_manual.fill(true);
    w.buildings.state_mil.fill(0);
    w.buildings.offsite_buildings.fill([0; 3]);
    w.buildings.offsite_buildings[c][1] = 1000;
    w.commerce.trade.res_shortage.fill([0.0; res::N]);
    for resources in &mut w.resources.state_resources {
        resources.fill(1_000_000);
    }
    set_train_lot_research(&mut w, buyer, "train_equipment_1");
    let id = w.production.next_line_id;
    w.production.next_line_id += 1;
    for m in &mut w.production.mio.mios {
        m.lines.retain(|&line| line != id);
    }
    w.production.production_lines[c].push(ProductionLine {
        id,
        equipment_type: EquipmentType::Train,
        factories: 1000,
        efficiency: 800,
        ..Default::default()
    });
    (w, seller, buyer)
}
fn set_train_lot_research(w: &mut World, owner: u16, selected: &str) {
    for (tech, done) in w.st.tech.techs.iter().zip(&mut w.research.researched[owner as usize]) {
        if tech.enables.iter().any(|model| model.starts_with("train_equipment_")) {
            *done = tech.enables.iter().any(|model| model == selected);
        }
    }
}
fn produced_train_id(w: &World, owner: u16, equipment: &str) -> u32 {
    *w.logistics.train_inventory[owner as usize]
        .0
        .keys()
        .find(|&&id| aoww_core::sim::equipment_inventory::equipment_design_any(w, id).unwrap().plan.equipment == equipment)
        .unwrap()
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires actual native licensed train lot production")]
fn train_lot_production_reuses_snapshot_then_license_cancellation_and_research_keep_old_batches() {
    let (mut w, seller, buyer) = train_lot_production_fixture();
    let c = buyer as usize;
    let unknown = w.equipment.train_stockpiles[c] - w.logistics.train_inventory[c].0.values().sum::<i64>();
    assert!(aoww_core::testkit::steps::create_license(&mut w, seller, buyer, "train_equipment_2", 0.0));
    aoww_core::testkit::scenarios::try_production(&mut w).unwrap();
    let licensed = produced_train_id(&w, buyer, "train_equipment_2");
    let initial = w.logistics.train_inventory[c].count(licensed);
    assert!(initial > 0);
    let next = w.equipment.next_design_id;
    aoww_core::testkit::scenarios::try_production(&mut w).unwrap();
    assert_eq!(w.equipment.next_design_id, next);
    assert!(w.logistics.train_inventory[c].count(licensed) > initial);
    let old_count = w.logistics.train_inventory[c].count(licensed);
    let old_snapshot = aoww_core::sim::equipment_inventory::equipment_design_any(&w, licensed).unwrap().clone();
    cancel_license(&mut w, seller, buyer, "train_equipment_2");
    aoww_core::testkit::scenarios::try_production(&mut w).unwrap();
    let regular = produced_train_id(&w, buyer, "train_equipment_1");
    assert_ne!(regular, licensed);
    assert_eq!(w.logistics.train_inventory[c].count(licensed), old_count);
    set_train_lot_research(&mut w, buyer, "train_equipment_3");
    aoww_core::testkit::scenarios::try_production(&mut w).unwrap();
    let armored = produced_train_id(&w, buyer, "train_equipment_3");
    assert_ne!(armored, regular);
    assert_eq!(w.logistics.train_inventory[c].count(licensed), old_count);
    assert_eq!(aoww_core::sim::equipment_inventory::equipment_design_any(&w, licensed).unwrap().plan, old_snapshot.plan);
    assert_eq!(w.equipment.train_stockpiles[c] - w.logistics.train_inventory[c].0.values().sum::<i64>(), unknown);
    assert_eq!(w.production.production_lines[c][0].design_id, 0);
    assert!(aoww_core::testkit::equipment::train_inventory_valid(&w));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native train reward snapshots and production")]
fn train_lot_new_instant_reward_changes_only_new_output_snapshot() {
    let (mut w, _, buyer) = train_lot_production_fixture();
    let c = buyer as usize;
    set_train_lot_research(&mut w, buyer, "train_equipment_3");
    aoww_core::testkit::scenarios::try_production(&mut w).unwrap();
    let old = produced_train_id(&w, buyer, "train_equipment_3");
    let old_count = w.logistics.train_inventory[c].count(old);
    let old_snapshot = aoww_core::sim::equipment_inventory::equipment_design_any(&w, old).unwrap().clone();
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("add_equipment_bonus={bonus={train_equipment={armor_value=0.2 instant=yes}}}"),
        buyer,
    );
    aoww_core::testkit::scenarios::try_production(&mut w).unwrap();
    let new = *w.logistics.train_inventory[c].0.keys().find(|&&id| id != old).unwrap();
    assert!(w.logistics.train_inventory[c].count(new) > 0);
    assert_eq!(w.logistics.train_inventory[c].count(old), old_count);
    assert_eq!(
        aoww_core::sim::equipment_inventory::equipment_design_any(&w, old).unwrap().equipment_rewards,
        old_snapshot.equipment_rewards
    );
    assert_eq!(
        aoww_core::sim::equipment_inventory::equipment_design_any(&w, old).unwrap().equipment_stat("armor_value"),
        old_snapshot.equipment_stat("armor_value")
    );
    assert!(
        aoww_core::sim::equipment_inventory::equipment_design_any(&w, new).unwrap().equipment_stat("armor_value")
            > old_snapshot.equipment_stat("armor_value")
    );
    let next = w.equipment.next_design_id;
    aoww_core::testkit::scenarios::try_production(&mut w).unwrap();
    assert_eq!(w.equipment.next_design_id, next);
    assert_eq!(w.production.production_lines[c][0].design_id, 0);
    assert!(aoww_core::testkit::equipment::train_inventory_valid(&w));
}

#[test]
fn train_lot_manufacturer_reliability_is_frozen_equipment_baseline_plus_production_residual() {
    // Synthetic reliability .8 makes double equipment application observable;
    // vanilla trains omit reliability, so this is an accounting boundary test.
    let dir = std::env::temp_dir().join(format!("aoww-train-lot-reliability-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("trains.txt"),"equipments={train_equipment={is_archetype=yes type=train build_cost_ic=70 reliability=0.8} train_equipment_1={archetype=train_equipment year=1910 build_cost_ic=70 reliability=0.8}}").unwrap();
    let equipment = aoww_core::equipment::load(&dir).unwrap();
    std::fs::remove_file(dir.join("trains.txt")).unwrap();
    std::fs::remove_dir(&dir).unwrap();
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let c = 0;
    Arc::make_mut(&mut w.st).equipment = Arc::new(equipment);
    w.production.production_lines.iter_mut().for_each(Vec::clear);
    w.production.production_manual.fill(true);
    w.buildings.state_mil.fill(0);
    w.buildings.offsite_buildings.fill([0; 3]);
    w.buildings.offsite_buildings[c][1] = 1000;
    w.commerce.trade.res_shortage.fill([0.0; res::N]);
    for resources in &mut w.resources.state_resources {
        resources.fill(1_000_000);
    }
    let line = w.production.next_line_id;
    w.production.next_line_id += 1;
    w.production.production_lines[c].push(ProductionLine {
        id: line,
        equipment_type: EquipmentType::Train,
        factories: 1000,
        efficiency: 800,
        ..Default::default()
    });
    assert!(
        !aoww_core::sim::equipment_designs::production_line_technology_ready(
            &w,
            aoww_types::CountryId(c as u16),
            &w.production.production_lines[c][0]
        ),
        "a loaded train definition alone does not authorize production"
    );
    let tech = Arc::make_mut(&mut Arc::make_mut(&mut w.st).tech);
    let unlock = tech.techs.len();
    tech.techs.push(aoww_core::tech::Technology {
        id: "fixture_train_reliability_unlock".into(),
        enables: vec!["train_equipment_1".into()],
        ..Default::default()
    });
    assert!(tech.id_to_index.insert("fixture_train_reliability_unlock".into(), unlock as u16).is_none());
    for row in &mut w.research.researched {
        assert_eq!(row.len(), unlock);
        row.push(false);
    }
    w.research.researched[c][unlock] = true;
    assert_eq!(
        aoww_core::sim::equipment_designs::selected_anonymous_production_model(&w, aoww_types::CountryId(c as u16), EquipmentType::Train)
            .unwrap()
            .equipment,
        "train_equipment_1"
    );
    assert!(aoww_core::sim::equipment_designs::production_line_technology_ready(
        &w,
        aoww_types::CountryId(c as u16),
        &w.production.production_lines[c][0]
    ));
    let org = w.st.mio.organizations.len() as u16;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).mio).organizations.push(aoww_core::mio::MioDef {
        token: "fixture_train_reliability".into(),
        equipment_type: vec!["train_equipment".into()],
        initial_trait: Some(aoww_core::mio::MioTrait {
            equipment_bonus: vec![("reliability".into(), 0.25)],
            production_bonus: vec![("reliability".into(), 0.1)],
            ..Default::default()
        }),
        ..Default::default()
    });
    w.production.mio.mios.push(mio::MioInstance { country: 0, org, lines: vec![line], ..Default::default() });
    w.production.mio.mios.sort_by_key(|m| (m.country, m.org));
    let stock_before = w.equipment.train_stockpiles[c];
    let land_before = w.equipment.stockpiles.clone();
    aoww_core::testkit::scenarios::try_production(&mut w).unwrap();
    let made = w.equipment.train_stockpiles[c] - stock_before;
    assert!(made > 0, "the researched train must produce a physical reliability lot");
    let model = produced_train_id(&w, 0, "train_equipment_1");
    let base = aoww_core::sim::equipment_inventory::equipment_design_any(&w, model).unwrap().equipment_stat("reliability").unwrap();
    assert!((base - 1.0).abs() < 1e-5);
    let key = equipment_inventory::EquipmentBatchKey {
        model: equipment_inventory::BatchModel::Named(model),
        origin: None,
        reliability_delta_ppm: 100_000,
    };
    assert_eq!(w.logistics.train_inventory[c].2[&key], made);
    let observed = base + key.reliability_delta_ppm as f64 / 1_000_000.0;
    assert!((observed - 1.1).abs() < 1e-5, "MIO equipment .25 is already in base, not added again as residual");
    assert_eq!(w.equipment.stockpiles, land_before);
    assert_eq!(w.production.production_lines[c][0].design_id, 0);
    assert!(aoww_core::testkit::equipment::train_inventory_valid(&w));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native train multi-line snapshot preparation")]
fn train_lot_later_snapshot_overflow_rolls_back_entire_production_preflight() {
    let (mut w, _, buyer) = train_lot_production_fixture();
    let c = buyer as usize;
    let first = w.production.production_lines[c][0];
    let mut second = first;
    second.id = w.production.next_line_id;
    w.production.next_line_id += 1;
    w.production.production_lines[c].push(second);
    let org = w.st.mio.organizations.len() as u16;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).mio).organizations.push(aoww_core::mio::MioDef {
        token: "fixture_second_train_snapshot".into(),
        equipment_type: vec!["train_equipment".into()],
        initial_trait: Some(aoww_core::mio::MioTrait { equipment_bonus: vec![("air_attack".into(), 0.1)], ..Default::default() }),
        ..Default::default()
    });
    w.production.mio.mios.push(mio::MioInstance { country: buyer, org, lines: vec![second.id], ..Default::default() });
    w.production.mio.mios.sort_by_key(|m| (m.country, m.org));
    w.equipment.next_design_id = u32::MAX - 1;
    let mut probe = w.clone();
    assert_eq!(freeze_produced_train_model(&mut probe, CountryId(buyer), &first).unwrap(), Some(u32::MAX - 1));
    assert!(
        freeze_produced_train_model(&mut probe, CountryId(buyer), &second).is_err(),
        "second maker requires a different snapshot, whose ID overflows"
    );
    let checksum = aoww_core::sim::world_day::checksum(&w);
    let catalogs = w.equipment.equipment_designs.iter().map(Vec::len).collect::<Vec<_>>();
    let lines = w.production.production_lines.clone();
    let stock = w.equipment.train_stockpiles.clone();
    let inventory = w.logistics.train_inventory.clone();
    assert!(aoww_core::testkit::scenarios::try_production(&mut w).is_err());
    assert_eq!(w.equipment.equipment_designs.iter().map(Vec::len).collect::<Vec<_>>(), catalogs);
    assert_eq!(w.equipment.next_design_id, u32::MAX - 1);
    assert_eq!(w.production.production_lines, lines);
    assert_eq!(w.equipment.train_stockpiles, stock);
    assert_eq!(w.logistics.train_inventory, inventory);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn license_native_game_rule_blocks_new_access_and_rechecks_pending_reply() {
    let (mut w, data) = aoww_core::testkit::real_world(WarMode::None).expect("installed game data required");
    let (buyer, seller) = (data.tag("HUN").unwrap(), data.tag("GER").unwrap());
    w.commerce.equipment_market.production_licensing.requests.clear();
    w.commerce.equipment_market.production_licensing.access.clear();
    assert!(set_game_rule(&mut w, "allow_licensing", "FREE"));
    let request = aoww_core::sim::licenses::license_versions::request_license_access(
        &mut w,
        aoww_types::CountryId(buyer),
        aoww_types::CountryId(seller),
    )
    .unwrap();
    assert!(set_game_rule(&mut w, "allow_licensing", "BLOCKED"));
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(
        aoww_core::sim::licenses::license_versions::reply_license_access(&mut w, aoww_types::CountryId(seller), request, true).is_err()
    );
    assert!(!aoww_core::sim::licenses::license_versions::has_license_access(
        &w,
        aoww_types::CountryId(buyer),
        aoww_types::CountryId(seller)
    ));
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    assert!(
        aoww_core::sim::licenses::license_versions::request_license_access(
            &mut w,
            aoww_types::CountryId(buyer),
            aoww_types::CountryId(seller)
        )
        .is_err()
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    aoww_core::sim::licenses::license_versions::reply_license_access(&mut w, aoww_types::CountryId(seller), request, false).unwrap();
    assert!(w.commerce.equipment_market.production_licensing.requests.is_empty());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn license_native_game_rule_compares_actual_ideology_and_faction_membership() {
    let (mut w, data) = aoww_core::testkit::real_world(WarMode::None).expect("installed game data required");
    let (buyer, seller) = (data.tag("HUN").unwrap(), data.tag("GER").unwrap());
    assert!(set_game_rule(&mut w, "allow_licensing", "SAME_IDEOLOGY"));
    w.politics.ideology[buyer as usize] = Ideology::Democratic;
    w.politics.ideology[seller as usize] = Ideology::Fascism;
    assert!(
        aoww_core::sim::licenses::license_versions::can_request_production_license(
            &w,
            aoww_types::CountryId(buyer),
            aoww_types::CountryId(seller)
        )
        .is_err()
    );
    w.politics.ideology[buyer as usize] = Ideology::Fascism;
    assert!(
        aoww_core::sim::licenses::license_versions::can_request_production_license(
            &w,
            aoww_types::CountryId(buyer),
            aoww_types::CountryId(seller)
        )
        .is_ok()
    );
    assert!(set_game_rule(&mut w, "allow_licensing", "SAME_FACTION"));
    w.diplomacy.factions.leader[buyer as usize] = None;
    w.diplomacy.factions.leader[seller as usize] = None;
    assert!(
        aoww_core::sim::licenses::license_versions::can_request_production_license(
            &w,
            aoww_types::CountryId(buyer),
            aoww_types::CountryId(seller)
        )
        .is_err()
    );
    w.diplomacy.factions.leader[buyer as usize] = Some(seller);
    w.diplomacy.factions.leader[seller as usize] = Some(seller);
    assert!(
        aoww_core::sim::licenses::license_versions::can_request_production_license(
            &w,
            aoww_types::CountryId(buyer),
            aoww_types::CountryId(seller)
        )
        .is_ok()
    );
    w.wars.declare(buyer, seller);
    assert!(
        aoww_core::sim::licenses::license_versions::can_request_production_license(
            &w,
            aoww_types::CountryId(buyer),
            aoww_types::CountryId(seller)
        )
        .is_err()
    );
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn license_native_game_rule_override_survives_current_save_without_blocking_explicit_script_grant() {
    let (mut w, data) = aoww_core::testkit::real_world(WarMode::None).expect("installed game data required");
    let (buyer, seller) = (data.tag("HUN").unwrap(), data.tag("GER").unwrap());
    assert!(set_game_rule(&mut w, "allow_licensing", "BLOCKED"));
    assert!(
        aoww_core::sim::licenses::license_versions::can_request_production_license(
            &w,
            aoww_types::CountryId(buyer),
            aoww_types::CountryId(seller)
        )
        .is_err()
    );
    assert!(aoww_core::testkit::steps::create_license(&mut w, seller, buyer, "infantry_equipment_1", 1.0));
    let bytes = encode(&w).unwrap();
    let mut restored = w.clone();
    assert!(set_game_rule(&mut restored, "allow_licensing", "FREE"));
    decode(&mut restored, bytes).unwrap();
    assert_eq!(game_rule(&restored, "allow_licensing"), Some("BLOCKED"));
    assert!(
        aoww_core::sim::licenses::license_versions::can_request_production_license(
            &restored,
            aoww_types::CountryId(buyer),
            aoww_types::CountryId(seller)
        )
        .is_err()
    );
    assert!(is_licensing_to(&restored, seller, buyer, None, Some("infantry_equipment_1")));
    assert_eq!(aoww_core::sim::world_day::checksum(&restored), aoww_core::sim::world_day::checksum(&w));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn license_minimum_duration_owner_renewal_and_cleanup() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    let (ger, hun, fra) = (data.tag("GER").unwrap(), data.tag("HUN").unwrap(), data.tag("FRA").unwrap());
    w.commerce.equipment_market.licenses.clear();
    let model = "artillery_equipment_2";
    assert_eq!(w.st.defines.license_min_active_days, 30);
    assert!(aoww_core::testkit::steps::create_license(&mut w, ger, hun, model, 1.0));
    let since = w.day;
    w.day += 29;
    let checksum = aoww_core::sim::world_day::checksum(&w);
    assert!(try_cancel_license(&mut w, aoww_core::sim::economy_rules(), CountryId(fra), ger, hun, model).is_err());
    assert!(try_cancel_license(&mut w, aoww_core::sim::economy_rules(), CountryId(hun), ger, hun, model).is_err());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum);
    assert!(aoww_core::testkit::steps::create_license(&mut w, ger, hun, model, 2.0));
    assert_eq!(w.commerce.equipment_market.licenses[0].since, since);
    assert_eq!(aoww_core::sim::licenses::license_cancellation_remaining(&w, CountryId(ger), ger, hun, model).unwrap(), 1);
    w.day += 1;
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(aoww_core::sim::DiplomacyCommand::CancelProductionLicense {
            owner: CountryId(hun),
            licensor: ger,
            licensee: hun,
            equipment: model.into(),
        })],
    );
    assert!(w.commerce.equipment_market.licenses.is_empty());
    assert!(aoww_core::testkit::steps::create_license(&mut w, ger, hun, model, 0.0));
    aoww_core::testkit::declare_fixture_war(&mut w, ger, hun);
    tick_licenses(&mut w);
    assert!(w.commerce.equipment_market.licenses.is_empty(), "war cleanup bypasses player minimum");
}

use aoww_core::testkit::script;

use aoww_core::testkit::encode_world as encode;

fn decode(w: &mut World, bytes: Vec<u8>) -> Result<(), String> {
    aoww_core::testkit::decode_world(w, bytes)?;
    // Country modifiers are derived; the public load_from path rebuilds them too.
    refresh_country_mods(w);
    Ok(())
}

#[test]
fn backend_rules_batch_license_modifier_keys_are_supported_without_aliasing_categories() {
    let mut m = aoww_core::modifiers::CountryMods::default();
    for category in ["anti_tank_eq", "artillery_eq", "infantry_eq", "light_tank_eq"] {
        for suffix in ["cost_factor", "production_speed_factor", "tech_difference_speed_factor"] {
            let key = format!("license_{category}_{suffix}");
            assert!(aoww_core::modifiers::CountryMods::supports(&key));
            m.add(&key, 0.25);
        }
    }
    assert!(
        m.license_equipment
            .iter()
            .all(|m| *m == aoww_core::modifiers::LicenseEquipmentMods { cost: 0.25, speed: 0.25, tech_difference: 0.25 })
    );
    assert!(!aoww_core::modifiers::CountryMods::supports("license_medium_tank_eq_cost_factor"));
    m.add("license_tech_difference_speed", 0.5);
    assert_eq!(m.license_tech_difference_speed, 0.5);
    assert!(aoww_core::modifiers::CountryMods::supports("license_subject_master_purchase_cost"));
    m.add("license_subject_master_purchase_cost", -0.5);
    assert_eq!(m.license_subject_master_purchase_cost, -0.5);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn backend_rules_batch_real_license_cost_speed_and_subject_relations() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    let (ger, hun, fra) = (data.tag("GER").unwrap(), data.tag("HUN").unwrap(), data.tag("FRA").unwrap());
    let c = hun as usize;
    w.countries.country_mods[c] = Default::default();
    assert!(aoww_core::testkit::steps::create_license(&mut w, ger, hun, "artillery_equipment_2", 1.0));
    let slot = EquipmentType::Artillery.stock_slot().unwrap();
    let plain_speed = license_line_speed(&w, c)[slot];
    w.countries.country_mods[c].add("license_artillery_eq_cost_factor", -1.0);
    w.countries.country_mods[c].add("license_artillery_eq_production_speed_factor", 0.25);
    w.countries.country_mods[c].add("license_artillery_eq_tech_difference_speed_factor", 0.5);
    assert_eq!(aoww_core::sim::licenses::license_cost(&w, &w.commerce.equipment_market.licenses[0]), 0, "equipment-specific exemption");
    assert!((license_line_speed(&w, c)[slot] - plain_speed - 0.325).abs() < 1e-6, "+25% output and half of the three-year penalty removed");
    w.countries.country_mods[c].add("license_tech_difference_speed", 0.5);
    assert!(
        (license_line_speed(&w, c)[slot] - plain_speed - 0.4).abs() < 1e-6,
        "technology penalty eliminated, base and faction penalties remain"
    );
    assert!(aoww_core::testkit::steps::create_license(&mut w, ger, hun, "infantry_equipment_2", 1.0));
    let infantry = w.commerce.equipment_market.licenses.iter().find(|l| l.equipment == "infantry_equipment_2").unwrap();
    assert!(aoww_core::sim::licenses::license_cost(&w, infantry) > 0, "artillery exemption cannot leak to infantry");
    w.countries.country_mods[c] = Default::default();
    w.diplomacy.subjects.overlord[c] = Some(ger);
    w.diplomacy.subjects.autonomy_state[c] = "autonomy_puppet".into();
    let full_cost = aoww_core::sim::licenses::license_cost(
        &w,
        w.commerce.equipment_market.licenses.iter().find(|l| l.equipment == "artillery_equipment_2").unwrap(),
    );
    assert!(full_cost > 0);
    w.countries.country_mods[c].add("license_subject_master_purchase_cost", -0.5);
    assert_eq!(
        aoww_core::sim::licenses::license_cost(
            &w,
            w.commerce.equipment_market.licenses.iter().find(|l| l.equipment == "artillery_equipment_2").unwrap()
        ),
        (full_cost as f64 * 0.5).round() as i64
    );
    assert!(aoww_core::testkit::scenarios::grant_idea(&mut w, hun, "idea_CHI_sympathetic_judges"));
    assert_eq!(w.countries.country_mods[c].license_subject_master_purchase_cost, -1.0, "original country-idea source is accumulated");
    assert_eq!(
        aoww_core::sim::licenses::license_cost(
            &w,
            w.commerce.equipment_market.licenses.iter().find(|l| l.equipment == "artillery_equipment_2").unwrap()
        ),
        0
    );
    aoww_core::testkit::scenarios::revoke_idea(&mut w, hun, "idea_CHI_sympathetic_judges");
    w.countries.country_mods[c] = Default::default();
    w.diplomacy.subjects.autonomy_state[c] = "autonomy_satellite".into();
    assert_eq!(aoww_core::sim::trade::subject_tier(&w, hun).unwrap().license_subject_master_purchase_cost, -1.0);
    assert!(w.commerce.equipment_market.licenses.iter().all(|l| aoww_core::sim::licenses::license_cost(&w, l) == 0));
    // GER licenses to a third country before it holds the model by licence itself (below).
    assert!(aoww_core::testkit::steps::create_license(&mut w, ger, fra, "artillery_equipment_2", 1.0));
    assert!(
        aoww_core::sim::licenses::license_cost(&w, w.commerce.equipment_market.licenses.iter().find(|l| l.licensee == fra).unwrap()) > 0
    );
    // No sub-licensing (docs/equipment.md#licence-acceptance-rule): HUN holds the model only by
    // licence, so it can license it onward only after researching it.
    assert!(
        !aoww_core::testkit::steps::create_license(&mut w, hun, ger, "artillery_equipment_2", 1.0),
        "a model held only by licence is not licensed onward"
    );
    for (tech, done) in w.st.tech.techs.iter().zip(&mut w.research.researched[c]) {
        if tech.enables.iter().any(|equipment| equipment == "artillery_equipment_2") {
            *done = true;
        }
    }
    assert!(aoww_core::testkit::steps::create_license(&mut w, hun, ger, "artillery_equipment_2", 1.0));
    assert_eq!(
        aoww_core::sim::licenses::license_cost(&w, w.commerce.equipment_market.licenses.iter().find(|l| l.licensee == ger).unwrap()),
        0,
        "master buying from subject is also exempt"
    );
    // While GER holds the model from HUN by licence it cannot license it onward either, so the
    // reverse licence ends here and GER licenses as the original licensor again below.
    assert!(
        !aoww_core::testkit::steps::create_license(&mut w, ger, data.tag("HOL").unwrap(), "artillery_equipment_2", 1.0),
        "GER now holds the model only by licence"
    );
    w.commerce.equipment_market.licenses.retain(|l| !(l.licensor == hun && l.licensee == ger));
    // Researching the licensed equipment removes the automatic category line's license penalty.
    for (t, done) in w.st.tech.techs.iter().zip(&mut w.research.researched[c]) {
        if t.enables.iter().any(|e| e == "artillery_equipment_2") {
            *done = true;
        }
    }
    assert_eq!(license_line_speed(&w, c)[slot], 1.0);
    let bytes = encode(&w).unwrap();
    let Some((mut loaded, _)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    decode(&mut loaded, bytes).unwrap();
    assert_eq!(loaded.commerce.equipment_market.licenses, w.commerce.equipment_market.licenses);
    assert_eq!(
        aoww_core::sim::licenses::license_cost(
            &loaded,
            loaded.commerce.equipment_market.licenses.iter().find(|l| l.licensee == hun).unwrap()
        ),
        0
    );
    assert_eq!(license_line_speed(&loaded, c)[slot], 1.0);

    // Original equipment-category ideas remain the source of derived modifiers after load.
    let hol = data.tag("HOL").unwrap();
    assert!(aoww_core::testkit::steps::create_license(&mut w, ger, hol, "artillery_equipment_2", 1.0));
    let before = license_line_speed(&w, hol as usize)[slot];
    assert!(aoww_core::testkit::scenarios::grant_idea(&mut w, hol, "HOL_production_under_license"));
    let expected = aoww_core::modifiers::LicenseEquipmentMods { cost: -1.0, speed: 0.25, tech_difference: 0.5 };
    assert_eq!(w.countries.country_mods[hol as usize].license_equipment[1], expected);
    assert_eq!(w.countries.country_mods[hol as usize].license_equipment[2], expected);
    assert!(license_line_speed(&w, hol as usize)[slot] > before);
    assert_eq!(
        aoww_core::sim::licenses::license_cost(&w, w.commerce.equipment_market.licenses.iter().find(|l| l.licensee == hol).unwrap()),
        0
    );
    let speed = license_line_speed(&w, hol as usize)[slot];
    let bytes = encode(&w).unwrap();
    decode(&mut loaded, bytes).unwrap();
    assert_eq!(loaded.countries.country_mods[hol as usize].license_equipment[1], expected);
    assert_eq!(license_line_speed(&loaded, hol as usize)[slot], speed);
}
