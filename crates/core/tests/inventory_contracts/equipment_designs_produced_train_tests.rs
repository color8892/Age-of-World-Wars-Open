use aoww_core::sim::equipment_designs::EquipmentDesign;
use aoww_core::sim::equipment_designs::equipment_designs_valid;
use aoww_core::sim::equipment_designs::freeze_produced_train_model;
use aoww_core::sim::equipment_designs::freeze_script_train_model;
use aoww_core::sim::equipment_designs::grant_equipment_design;
use aoww_core::sim::mio::mio_design_equipment_bonus;
use aoww_core::sim::mio::mio_line_index;
use aoww_core::sim::mio::mio_production_for_design;
use aoww_core::sim::{EquipmentType, ProductionLine, WarMode, World, mio};
use aoww_core::testkit::script;
use aoww_data::equipment::DesignPlan;
use aoww_types::CountryId;
use std::sync::Arc;
fn native_world() -> (World, u16, ProductionLine) {
    let (mut w, data) = aoww_core::testkit::real_world(WarMode::None).expect("installed game data required");
    let owner = data.tag("GER").unwrap();
    w.commerce.equipment_market.licenses.clear();
    for (tech, done) in w.st.tech.techs.iter().zip(&mut w.research.researched[owner as usize]) {
        if tech.enables.iter().any(|m| m.starts_with("train_equipment_")) {
            *done = tech.enables.iter().any(|m| m == "train_equipment_3");
        }
    }
    let line = ProductionLine { id: w.production.next_line_id, equipment_type: EquipmentType::Train, ..Default::default() };
    for mio in &mut w.production.mio.mios {
        mio.lines.retain(|&id| id != line.id);
    }
    (w, owner, line)
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native train snapshots")]
fn produced_train_snapshot_reuses_full_reward_identity_without_binding_or_replaying_variant() {
    let (mut w, owner, line) = native_world();
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("add_equipment_bonus={bonus={train_equipment={build_cost_ic=-0.8 instant=no}}}"),
        owner,
    );
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("add_equipment_bonus={bonus={train_equipment={armor_value=0.25 build_cost_ic=-0.1 instant=yes}}}"),
        owner,
    );
    let before_profile = aoww_core::sim::equipment_designs::line_profile(&w, owner as usize, &line);
    let old_count = w.equipment.equipment_designs[owner as usize].len();
    let id = freeze_produced_train_model(&mut w, CountryId(owner), &line).unwrap().unwrap();
    let frozen = aoww_core::sim::equipment_inventory::equipment_design_any(&w, id).unwrap().clone();
    assert_eq!(frozen.plan.equipment, "train_equipment_3");
    assert!(frozen.retired && frozen.obsolete);
    assert_eq!(frozen.effective_ic_cost(), before_profile.0);
    assert!((frozen.equipment_stat("armor_value").unwrap() - 312.5).abs() < 1e-6);
    let next = w.equipment.next_design_id;
    assert_eq!(freeze_produced_train_model(&mut w, CountryId(owner), &line).unwrap(), Some(id));
    assert_eq!(w.equipment.next_design_id, next);
    assert_eq!(w.equipment.equipment_designs[owner as usize].len(), old_count + 1);
    assert_eq!(line.design_id, 0);
    assert_eq!(aoww_core::sim::equipment_designs::line_profile(&w, owner as usize, &line), before_profile);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("add_equipment_bonus={bonus={train_equipment={armor_value=0.1 instant=yes}}}"),
        owner,
    );
    let changed = freeze_produced_train_model(&mut w, CountryId(owner), &line).unwrap().unwrap();
    assert_ne!(changed, id);
    assert_eq!(aoww_core::sim::equipment_inventory::equipment_design_any(&w, id).unwrap().equipment_rewards, frozen.equipment_rewards);
    assert_eq!(
        aoww_core::sim::equipment_inventory::equipment_design_any(&w, id).unwrap().equipment_stat("armor_value"),
        frozen.equipment_stat("armor_value")
    );
    assert!(equipment_designs_valid(&w));
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native train and MIO selectors")]
fn produced_train_snapshot_freezes_actual_manufacturer_and_changes_identity_on_trait_update() {
    let (mut w, owner, line) = native_world();
    let callback = script("add_political_power=100");
    let org = w.st.mio.organizations.len() as u16;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).mio).organizations.push(aoww_core::mio::MioDef {
        token: "fixture_train_maker".into(),
        equipment_type: vec!["train_equipment".into()],
        on_design_team_assigned_to_variant: Some(callback),
        initial_trait: Some(aoww_core::mio::MioTrait {
            equipment_bonus: vec![("armor_value".into(), 0.06), ("air_attack".into(), 0.1)],
            ..Default::default()
        }),
        ..Default::default()
    });
    w.production.mio.mios.push(mio::MioInstance { country: owner, org, lines: vec![line.id], ..Default::default() });
    w.production.mio.mios.sort_by_key(|m| (m.country, m.org));
    let m = mio_line_index(&w)[&(owner, line.id)];
    let expected = mio_design_equipment_bonus(&w, m, "train_equipment_3", EquipmentType::Train);
    let pp = w.politics.political_power[owner as usize];
    let profile = aoww_core::sim::equipment_designs::line_profile(&w, owner as usize, &line);
    let production = mio_production_for_design(&w, m, EquipmentType::Train, 0);
    let id = freeze_produced_train_model(&mut w, CountryId(owner), &line).unwrap().unwrap();
    let frozen = aoww_core::sim::equipment_inventory::equipment_design_any(&w, id).unwrap().clone();
    assert_eq!(frozen.design_team, Some(org));
    assert_eq!(frozen.mio_equipment_bonus, expected);
    assert_eq!(w.politics.political_power[owner as usize], pp, "physical output cannot replay variant callback");
    assert_eq!(aoww_core::sim::equipment_designs::line_profile(&w, owner as usize, &line), profile);
    assert_eq!(mio_production_for_design(&w, m, EquipmentType::Train, 0).cost, production.cost);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).mio).organizations[org as usize]
        .initial_trait
        .as_mut()
        .unwrap()
        .equipment_bonus
        .push(("armor_value".into(), 0.1));
    let changed = freeze_produced_train_model(&mut w, CountryId(owner), &line).unwrap().unwrap();
    assert_ne!(changed, id);
    assert_eq!(aoww_core::sim::equipment_inventory::equipment_design_any(&w, id).unwrap().mio_equipment_bonus, frozen.mio_equipment_bonus);
    assert_eq!(w.politics.political_power[owner as usize], pp);
    assert_eq!(line.design_id, 0);
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native train design validation")]
fn produced_train_existing_named_identity_and_rejections_are_atomic() {
    let (mut w, owner, mut line) = native_world();
    let id = grant_equipment_design(
        &mut w,
        CountryId(owner),
        EquipmentDesign {
            name: "Named train".into(),
            plan: DesignPlan { equipment: "train_equipment_3".into(), ..Default::default() },
            ..Default::default()
        },
        &Default::default(),
        &Default::default(),
        0,
    )
    .unwrap();
    line.design_id = id;
    let before = aoww_core::sim::world_day::checksum(&w);
    assert_eq!(freeze_produced_train_model(&mut w, CountryId(owner), &line).unwrap(), Some(id));
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    let mut wrong = line;
    wrong.equipment_type = EquipmentType::InfantryWeapons;
    assert!(freeze_produced_train_model(&mut w, CountryId(owner), &wrong).is_err());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    assert!(freeze_produced_train_model(&mut w, CountryId(u16::MAX), &line).is_err());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    line.design_id = 0;
    w.equipment.next_design_id = u32::MAX;
    // Ensure no previous named snapshot can mask the overflow case.
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("add_equipment_bonus={bonus={train_equipment={armor_value=0.2 instant=yes}}}"),
        owner,
    );
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(freeze_produced_train_model(&mut w, CountryId(owner), &line).is_err());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
}
#[test]
fn produced_train_without_native_model_rejects_new_output_and_keeps_old_unknown_inventory() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    Arc::make_mut(&mut w.st).equipment = Arc::new(aoww_world::equipment::EquipmentData::default());
    let line = ProductionLine { equipment_type: EquipmentType::Train, ..Default::default() };
    w.equipment.train_stockpiles[0] = 17;
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(freeze_produced_train_model(&mut w, CountryId(0), &line).is_err());
    assert!(!aoww_core::sim::equipment_designs::production_line_technology_ready(&w, aoww_types::CountryId(0), &line));
    assert_eq!(w.equipment.train_stockpiles[0], 17);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires exact native train reward identity")]
fn scripted_train_exact_model_does_not_substitute_researched_representative() {
    let (mut w, owner, line) = native_world();
    for (tech, done) in w.st.tech.techs.iter().zip(&mut w.research.researched[owner as usize]) {
        if tech.enables.iter().any(|m| m == "train_equipment_2") {
            *done = true;
        }
    }
    let produced = freeze_produced_train_model(&mut w, CountryId(owner), &line).unwrap().unwrap();
    assert_eq!(aoww_core::sim::equipment_inventory::equipment_design_any(&w, produced).unwrap().plan.equipment, "train_equipment_2");
    let scripted = freeze_script_train_model(&mut w, CountryId(owner), "train_equipment_3").unwrap().unwrap();
    assert_eq!(aoww_core::sim::equipment_inventory::equipment_design_any(&w, scripted).unwrap().plan.equipment, "train_equipment_3");
    assert_ne!(scripted, produced);
    let next = w.equipment.next_design_id;
    assert_eq!(freeze_script_train_model(&mut w, CountryId(owner), "train_equipment_3").unwrap(), Some(scripted));
    assert_eq!(w.equipment.next_design_id, next);
    let before = aoww_core::sim::world_day::checksum(&w);
    assert_eq!(freeze_script_train_model(&mut w, CountryId(owner), "train_equipment").unwrap(), None);
    assert!(freeze_script_train_model(&mut w, CountryId(owner), "missing_train_model").is_err());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
}
