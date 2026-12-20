use crate::sim::CivilWar;
use crate::sim::CountryId;
use crate::sim::EquipmentType;
use crate::sim::WarMode;
use crate::sim::World;
use crate::sim::equipment_inventory::BatchModel;
use crate::sim::equipment_inventory::EquipmentBatchKey;
use crate::sim::equipment_inventory::EquipmentLots;
use aoww_core::testkit::scenarios::inherit_civil_war_loser;
use aoww_core::testkit::scenarios::start_civil_war;
use std::collections::BTreeMap;
fn world() -> World {
    let data = crate::testkit::grid_data(12, 6, &["GER", "POL", "D01"], 2, 2);
    let mut w = crate::sim::new_world(std::sync::Arc::new(crate::testkit::grid_map(12, 6, 0)), &data, WarMode::None, 1.0);
    w.equipment.train_stockpiles.fill(0);
    w.logistics.train_inventory = vec![EquipmentLots::default(); 3];
    w
}
fn trains(w: &mut World, owner: u16, n: i64) {
    w.equipment.equipment_designs[owner as usize].push(crate::sim::equipment_designs::EquipmentDesign {
        id: 91,
        kind: Some(EquipmentType::Train),
        ..Default::default()
    });
    aoww_core::testkit::scenarios::put_train_stock(
        w,
        CountryId(owner),
        n,
        EquipmentLots(
            BTreeMap::from([(91, n)]),
            BTreeMap::from([((91, 1), n)]),
            BTreeMap::from([(EquipmentBatchKey { model: BatchModel::Named(91), origin: Some(1), reliability_delta_ppm: -50_000 }, n)]),
        ),
    )
    .unwrap();
}
#[test]
fn civil_inheritance_transfers_trains_and_refuses_capacity_before_other_mutations() {
    let mut w = world();
    w.war.conflicts.civil_wars.push(CivilWar { parent: 0, revolter: 1, start_day: 0 });
    trains(&mut w, 1, 11);
    w.equipment.train_stockpiles[0] = i64::MAX;
    let before = crate::sim::world_day::checksum(&w);
    assert!(!inherit_civil_war_loser(&mut w, 0, 1));
    assert_eq!(crate::sim::world_day::checksum(&w), before);
    w.equipment.train_stockpiles[0] = 0;
    assert!(inherit_civil_war_loser(&mut w, 0, 1));
    assert_eq!((w.equipment.train_stockpiles[0], w.equipment.train_stockpiles[1]), (11, 0));
    assert_eq!(w.logistics.train_inventory[0].count(91), 11);
    assert_eq!(w.logistics.train_inventory[0].1[&(91, 1)], 11);
    assert_eq!(w.logistics.train_inventory[0].2.values().sum::<i64>(), 11);
    assert!(aoww_core::testkit::scenarios::train_inventory_valid(&w));
}
#[test]
fn civil_split_keeps_aggregate_round_and_actual_model_origin_property() {
    let mut w = world();
    trains(&mut w, 0, 11);
    // Match the original synthetic dynamic-tag fixture: D01 owns no land,
    // cores or live army, so it can be borrowed by start_civil_war.
    for p in 0..w.controller.len() {
        if w.controller[p] == 2 {
            w.controller[p] = aoww_types::CountryId(0);
        }
    }
    for i in 0..w.state_owner.len() {
        if w.state_owner[i] == 2 {
            w.state_owner[i] = aoww_types::CountryId(0);
        }
        if w.occupation.state_compliance_owner[i] == 2 {
            w.occupation.state_compliance_owner[i] = 0;
        }
        if crate::sim::world_map_state::state_has_core(&w, CountryId(2), i) {
            aoww_core::testkit::scenarios::set_state_core(&mut w, i, CountryId(2), false);
            aoww_core::testkit::scenarios::set_state_core(&mut w, i, CountryId(0), true);
        }
    }
    w.divisions.retain(|d| d.owner != 2);
    w.army_command.armies.retain(|a| a.owner != 2);
    w.alive[2] = false;
    let script = crate::pdx::Script::from_block(
        &crate::pdx::parse("ideology=communism size=0.5 army_ratio=0 navy_ratio=0 air_ratio=0").0,
        &Default::default(),
    );
    let rebel = start_civil_war(&mut w, 0, &script).unwrap();
    assert_eq!((w.equipment.train_stockpiles[0], w.equipment.train_stockpiles[rebel as usize]), (5, 6));
    assert_eq!((w.logistics.train_inventory[0].count(91), w.logistics.train_inventory[rebel as usize].count(91)), (5, 6));
    assert_eq!(w.logistics.train_inventory.iter().map(|l| l.1.values().sum::<i64>()).sum::<i64>(), 11);
    assert_eq!(w.logistics.train_inventory.iter().map(|l| l.2.values().sum::<i64>()).sum::<i64>(), 11);
    assert!(aoww_core::testkit::scenarios::train_inventory_valid(&w));
}
