#[cfg(test)]
mod tests {
    use aoww_core::sim::CountryId;
    use aoww_core::sim::WarMode;
    use aoww_core::sim::World;
    use aoww_core::sim::equipment_designs;
    use aoww_core::sim::equipment_designs::freeze_script_train_model;
    use aoww_core::sim::equipment_designs::grant_equipment_design;
    use aoww_core::sim::equipment_inventory::EquipmentBatchKey;
    use aoww_core::testkit::scenarios::clear_train_inventory_owner;
    use aoww_core::testkit::steps::clear_dynamic_country_state;
    use aoww_logistics::equipment_types::EquipmentType;
    use aoww_logistics::lots::BatchModel;
    use aoww_logistics::lots::EquipmentLots;
    use aoww_sim_land::train_inventory::{lots_empty, merge_checked};
    use std::collections::BTreeMap;
    use std::sync::Arc;
    fn world() -> World {
        let data = aoww_core::testkit::grid_data(4, 4, &["GER", "POL"], 2, 2);
        let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(4, 4, 0)), &data, WarMode::None, 1.0);
        w.equipment.train_stockpiles.fill(0);
        w.logistics.train_inventory = vec![EquipmentLots::default(); 2];
        for (owner, id, kind, retired) in
            [(0, 11, EquipmentType::Train, true), (1, 12, EquipmentType::Train, false), (0, 13, EquipmentType::Cas, false)]
        {
            w.equipment.equipment_designs[owner].push(equipment_designs::EquipmentDesign {
                id,
                kind: Some(kind),
                retired,
                ..Default::default()
            });
        }
        w
    }
    fn lots() -> EquipmentLots {
        EquipmentLots(
            BTreeMap::from([(11, 10)]),
            BTreeMap::from([((11, 1), 6)]),
            BTreeMap::from([(EquipmentBatchKey { model: BatchModel::Named(11), origin: Some(1), reliability_delta_ppm: -100_000 }, 4)]),
        )
    }
    #[test]
    fn train_unknown_first_draw_and_foreign_retransfer_preserve_model_origin_and_property() {
        let mut w = world();
        aoww_core::testkit::scenarios::put_train_stock(&mut w, CountryId(0), 15, lots()).unwrap();
        let (taken, first) = aoww_core::testkit::scenarios::take_train_stock(&mut w, CountryId(0), 7).unwrap();
        assert_eq!(taken, 7);
        assert_eq!(first.count(11), 2);
        assert!(first.1.is_empty());
        assert!(first.2.is_empty());
        assert_eq!(w.equipment.train_stockpiles[0], 8);
        assert_eq!(w.logistics.train_inventory[0].count(11), 8);
        assert_eq!(aoww_core::testkit::scenarios::transfer_train_stock(&mut w, 0, 1, 8).unwrap(), 8);
        assert_eq!(w.equipment.train_stockpiles, [0, 8]);
        assert_eq!(w.logistics.train_inventory[1].1[&(11, 1)], 6);
        assert_eq!(w.logistics.train_inventory[1].2.values().copied().sum::<i64>(), 4);
        assert_eq!(aoww_core::testkit::scenarios::transfer_train_stock(&mut w, 1, 0, 8).unwrap(), 8);
        aoww_core::testkit::scenarios::put_train_stock(&mut w, CountryId(0), 7, first).unwrap();
        assert_eq!(w.equipment.train_stockpiles[0], 15);
        assert_eq!(w.logistics.train_inventory[0], lots());
        assert!(aoww_core::testkit::scenarios::train_inventory_valid(&w), "retired foreign-held global train design remains usable");
        assert_eq!(
            aoww_core::testkit::scenarios::add_train_stock(&mut w, CountryId(0), Some(12), -20).unwrap(),
            0,
            "specific model never borrows another model or unknown stock"
        );
        assert_eq!(aoww_core::testkit::scenarios::add_train_stock(&mut w, CountryId(0), Some(11), -20).unwrap(), -10);
        assert_eq!(w.equipment.train_stockpiles[0], 5);
        assert!(lots_empty(&w.logistics.train_inventory[0]));
        assert_eq!(aoww_core::testkit::scenarios::add_train_stock(&mut w, CountryId(0), None, i64::MIN).unwrap(), -5);
        assert_eq!(w.equipment.train_stockpiles[0], 0);
    }
    #[test]
    fn train_model_stock_changes_never_borrow_unknown_units_and_total_includes_both() {
        let mut w = world();
        // The legacy scalar remains the total. A model-less script grant is
        // its unknown remainder; a named grant adds to the total and records
        // only the selected global design.
        assert_eq!(aoww_core::testkit::scenarios::add_train_stock(&mut w, CountryId(0), None, 7).unwrap(), 7);
        assert_eq!(aoww_core::testkit::scenarios::add_train_stock(&mut w, CountryId(0), Some(11), 5).unwrap(), 5);
        assert_eq!(w.equipment.train_stockpiles[0], 12);
        assert_eq!(w.logistics.train_inventory[0].count(11), 5);
        assert_eq!(w.equipment.train_stockpiles[0] - w.logistics.train_inventory[0].0.values().sum::<i64>(), 7);

        // A model-specific removal is limited to that design, even when the
        // country still has unknown scalar units available.
        assert_eq!(aoww_core::testkit::scenarios::add_train_stock(&mut w, CountryId(0), Some(12), -1).unwrap(), 0);
        assert_eq!(w.equipment.train_stockpiles[0], 12);
        assert_eq!(aoww_core::testkit::scenarios::add_train_stock(&mut w, CountryId(0), Some(11), -8).unwrap(), -5);
        assert_eq!(w.equipment.train_stockpiles[0], 7);
        assert!(w.logistics.train_inventory[0].0.is_empty());

        // A category-only debit consumes the unknown remainder first and
        // cannot turn the named count into a negative or phantom remainder.
        aoww_core::testkit::scenarios::add_train_stock(&mut w, CountryId(0), Some(11), 3).unwrap();
        assert_eq!(aoww_core::testkit::scenarios::add_train_stock(&mut w, CountryId(0), None, -2).unwrap(), -2);
        assert_eq!(w.equipment.train_stockpiles[0], 8);
        assert_eq!(w.logistics.train_inventory[0].count(11), 3);
        assert_eq!(w.equipment.train_stockpiles[0] - w.logistics.train_inventory[0].0.values().sum::<i64>(), 5);
        assert!(aoww_core::testkit::scenarios::train_inventory_valid(&w));
    }
    #[test]
    fn train_capacity_caps_new_intake_and_transfer_but_refuses_partial_return() {
        let mut w = world();
        w.equipment.train_stockpiles[0] = i64::MAX - 2;
        assert_eq!(aoww_core::testkit::scenarios::add_train_stock(&mut w, CountryId(0), Some(11), 10).unwrap(), 2);
        assert_eq!(w.equipment.train_stockpiles[0], i64::MAX);
        assert_eq!(w.logistics.train_inventory[0].count(11), 2);
        assert_eq!(aoww_core::testkit::scenarios::add_train_stock(&mut w, CountryId(0), None, 1).unwrap(), 0);
        let before = (w.equipment.train_stockpiles.clone(), w.logistics.train_inventory.clone());
        assert!(aoww_core::testkit::scenarios::put_train_stock(&mut w, CountryId(0), 1, EquipmentLots::default()).is_err());
        assert_eq!((w.equipment.train_stockpiles.clone(), w.logistics.train_inventory.clone()), before);
        aoww_core::testkit::scenarios::add_train_stock(&mut w, CountryId(1), Some(12), 4).unwrap();
        assert_eq!(aoww_core::testkit::scenarios::transfer_train_stock(&mut w, 1, 0, 4).unwrap(), 0);
        aoww_core::testkit::scenarios::add_train_stock(&mut w, CountryId(0), None, -1).unwrap();
        assert_eq!(aoww_core::testkit::scenarios::transfer_train_stock(&mut w, 1, 0, 4).unwrap(), 1);
        assert_eq!(w.logistics.train_inventory[0].count(12), 1);
        assert_eq!(w.equipment.train_stockpiles[1], 3);
        assert!(aoww_core::testkit::scenarios::train_inventory_valid(&w));
    }
    #[test]
    fn train_invalid_models_origins_properties_and_overflow_refuse_without_normalization() {
        let mut w = world();
        let original = (w.equipment.train_stockpiles.clone(), w.logistics.train_inventory.clone());
        for id in [0, 13, u32::MAX] {
            assert!(aoww_core::testkit::scenarios::add_train_stock(&mut w, CountryId(0), Some(id), 1).is_err());
        }
        let mut bad = lots();
        bad.1.insert((11, 0), i64::MAX);
        assert!(aoww_core::testkit::scenarios::put_train_stock(&mut w, CountryId(0), 10, bad).is_err());
        let mut bad = lots();
        bad.2.insert(EquipmentBatchKey { model: BatchModel::Anonymous(0), origin: None, reliability_delta_ppm: 1 }, 1);
        assert!(aoww_core::testkit::scenarios::put_train_stock(&mut w, CountryId(0), 10, bad).is_err());
        assert_eq!((w.equipment.train_stockpiles.clone(), w.logistics.train_inventory.clone()), original);
        w.logistics.train_inventory[1].0.insert(11, 1);
        let invalid = (w.equipment.train_stockpiles.clone(), w.logistics.train_inventory.clone());
        assert!(aoww_core::testkit::scenarios::add_train_stock(&mut w, CountryId(0), None, 10).is_err());
        assert!(aoww_core::testkit::scenarios::take_train_stock(&mut w, CountryId(0), 1).is_err());
        assert!(aoww_core::testkit::scenarios::put_train_stock(&mut w, CountryId(0), 1, EquipmentLots::default()).is_err());
        assert!(aoww_core::testkit::scenarios::transfer_train_stock(&mut w, 0, 1, 1).is_err());
        assert!(clear_train_inventory_owner(&mut w, CountryId(0)).is_err());
        assert_eq!((w.equipment.train_stockpiles.clone(), w.logistics.train_inventory.clone()), invalid);
        let mut map = BTreeMap::from([(1, i64::MAX)]);
        assert!(merge_checked(&mut map, BTreeMap::from([(1, 1)])).is_err());
    }
    #[test]
    #[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native train definitions")]
    fn train_named_inventory_survives_complete_world_v174_save_and_load() {
        let (mut w, data) = aoww_core::testkit::real_world(WarMode::None).expect("installed game data required");
        let owner = data.tag("GER").expect("native fixture has Germany");
        let sender = data.tag("POL").expect("native fixture has Poland");
        let model = freeze_script_train_model(&mut w, CountryId(owner), "train_equipment_3").unwrap().expect("native train model");
        let held = EquipmentLots(
            BTreeMap::from([(model, 10)]),
            BTreeMap::from([((model, sender), 6)]),
            BTreeMap::from([(
                EquipmentBatchKey { model: BatchModel::Named(model), origin: Some(sender), reliability_delta_ppm: -100_000 },
                4,
            )]),
        );
        aoww_core::testkit::scenarios::put_train_stock(&mut w, CountryId(owner), 15, held).unwrap();
        aoww_core::testkit::scenarios::add_train_stock(&mut w, CountryId(owner), None, 7).unwrap();
        let checksum = aoww_core::sim::world_day::checksum(&w);
        let path = aoww_core::testkit::TempSave::new("train-inventory");
        aoww_core::sim::save_state::save_to(&w, &path).unwrap();

        let (mut loaded, _) = aoww_core::testkit::real_world(WarMode::None).unwrap();
        aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
        assert_eq!(loaded.equipment.train_stockpiles, w.equipment.train_stockpiles);
        assert_eq!(loaded.logistics.train_inventory, w.logistics.train_inventory);
        assert!(aoww_core::testkit::scenarios::train_inventory_valid(&loaded), "restored design IDs still resolve to global Train designs");
        assert_eq!(aoww_core::sim::world_day::checksum(&loaded), checksum, "the full v174 world checksum includes named train lots");
    }
    #[test]
    #[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native train definitions")]
    fn scripted_named_and_unknown_train_grants_share_total_without_cross_model_debits() {
        let (mut w, data) = aoww_core::testkit::real_world(WarMode::None).expect("installed game data required");
        let owner = data.tag("GER").expect("native fixture has Germany");
        let c = owner as usize;
        clear_train_inventory_owner(&mut w, CountryId(owner)).unwrap();
        let design_name = "Train inventory script fixture";
        let named_version_id = grant_equipment_design(
            &mut w,
            CountryId(owner),
            equipment_designs::EquipmentDesign {
                name: design_name.into(),
                plan: aoww_core::equipment::DesignPlan { equipment: "train_equipment_3".into(), ..Default::default() },
                kind: Some(EquipmentType::Train),
                ready: true,
                ..Default::default()
            },
            &Default::default(),
            &Default::default(),
            0,
        )
        .unwrap();
        let exact_snapshot_id = freeze_script_train_model(&mut w, CountryId(owner), "train_equipment_3").unwrap().unwrap();
        assert_ne!(exact_snapshot_id, named_version_id, "a physical grant snapshot stays separate from the active named design");
        let script = |text: &str| aoww_core::pdx::Script::from_block(&aoww_core::pdx::parse(text).0, &Default::default());

        // Exact native equipment IDs freeze a physical snapshot; the archetype-only
        // form remains Unknown, matching the legacy category grant contract.
        aoww_core::script::effect_dispatch::run_effects(
            &mut w,
            &script("add_equipment_to_stockpile = { type = train_equipment_3 amount = 5 }"),
            owner,
        );
        aoww_core::script::effect_dispatch::run_effects(
            &mut w,
            &script("add_equipment_to_stockpile = { type = train_equipment amount = 7 }"),
            owner,
        );
        // The version_name path addresses the active named design independently
        // of the physical snapshot created for the exact native reward.
        aoww_core::script::effect_dispatch::run_effects(
            &mut w,
            &script(&format!(
                "add_equipment_to_stockpile = {{ type = train_equipment_3 amount = 4 producer = GER version_name = \"{design_name}\" }}"
            )),
            owner,
        );
        assert_eq!(w.logistics.train_inventory[c].count(exact_snapshot_id), 5);
        assert_eq!(w.logistics.train_inventory[c].count(named_version_id), 4);
        assert_eq!(w.equipment.train_stockpiles[c], 16);
        assert_eq!(
            aoww_core::script::conditions::trigger(&w, &script("has_equipment = { type = train_equipment amount = 16 }"), owner),
            Some(true)
        );
        assert_eq!(
            aoww_core::script::conditions::trigger(&w, &script("has_equipment = { type = train_equipment amount = 17 }"), owner),
            Some(false)
        );

        // The version_name route removes only its four active-design units;
        // its shortfall must not borrow from Unknown or the exact native snapshot.
        aoww_core::script::effect_dispatch::run_effects(
            &mut w,
            &script(&format!(
                "add_equipment_to_stockpile = {{ type = train_equipment_3 amount = -9 producer = GER version_name = \"{design_name}\" }}"
            )),
            owner,
        );
        assert_eq!(w.logistics.train_inventory[c].count(named_version_id), 0);
        assert_eq!(w.logistics.train_inventory[c].count(exact_snapshot_id), 5);
        assert_eq!(w.equipment.train_stockpiles[c], 12);
        assert_eq!(w.equipment.train_stockpiles[c] - w.logistics.train_inventory[c].0.values().sum::<i64>(), 7);
        for alias in ["train", "trains"] {
            aoww_core::script::effect_dispatch::run_effects(
                &mut w,
                &script(&format!("add_equipment_to_stockpile = {{ type = {alias} amount = 3 }}")),
                owner,
            );
            assert_eq!(w.equipment.train_stockpiles[c], 15, "positive category aliases grant Unknown trains");
            assert_eq!(w.logistics.train_inventory[c].count(exact_snapshot_id), 5);
            aoww_core::script::effect_dispatch::run_effects(
                &mut w,
                &script(&format!("add_equipment_to_stockpile = {{ type = {alias} amount = -3 }}")),
                owner,
            );
            assert_eq!(w.equipment.train_stockpiles[c], 12);
        }

        // Unversioned negative amounts draw from the category total (Unknown
        // first); restoring them model-less returns them to the same remainder.
        aoww_core::script::effect_dispatch::run_effects(
            &mut w,
            &script("add_equipment_to_stockpile = { type = train_equipment amount = -3 }"),
            owner,
        );
        assert_eq!(w.equipment.train_stockpiles[c], 9);
        assert_eq!(w.logistics.train_inventory[c].count(exact_snapshot_id), 5);
        aoww_core::script::effect_dispatch::run_effects(
            &mut w,
            &script("add_equipment_to_stockpile = { type = train_equipment amount = 3 }"),
            owner,
        );
        assert_eq!(w.equipment.train_stockpiles[c], 12);
        assert_eq!(w.equipment.train_stockpiles[c] - w.logistics.train_inventory[c].0.values().sum::<i64>(), 7);
        assert!(aoww_core::testkit::scenarios::train_inventory_valid(&w));
    }
    #[test]
    fn dynamic_country_reset_clears_train_owner_and_preserves_foreign_model_batches() {
        let data = aoww_core::testkit::grid_data(4, 4, &["GER", "POL", "D01"], 2, 2);
        let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(4, 4, 0)), &data, WarMode::None, 1.0);
        w.equipment.train_stockpiles.fill(0);
        w.logistics.train_inventory = vec![EquipmentLots::default(); 3];
        let retired_owner = data.tag("D01").unwrap();
        let foreign = data.tag("GER").unwrap();
        let recipient = data.tag("POL").unwrap();
        let model = 31;
        w.equipment.equipment_designs[retired_owner as usize].push(equipment_designs::EquipmentDesign {
            id: model,
            kind: Some(EquipmentType::Train),
            ..Default::default()
        });
        let own = EquipmentLots(
            BTreeMap::from([(model, 8)]),
            BTreeMap::from([((model, retired_owner), 4)]),
            BTreeMap::from([(
                EquipmentBatchKey { model: BatchModel::Named(model), origin: Some(retired_owner), reliability_delta_ppm: -100_000 },
                3,
            )]),
        );
        aoww_core::testkit::scenarios::put_train_stock(&mut w, CountryId(retired_owner), 8, own).unwrap();
        let held_abroad = EquipmentLots(
            BTreeMap::from([(model, 5)]),
            BTreeMap::from([((model, retired_owner), 2), ((model, recipient), 1)]),
            BTreeMap::from([
                (EquipmentBatchKey { model: BatchModel::Named(model), origin: Some(retired_owner), reliability_delta_ppm: -50_000 }, 1),
                (EquipmentBatchKey { model: BatchModel::Named(model), origin: Some(recipient), reliability_delta_ppm: 25_000 }, 1),
            ]),
        );
        aoww_core::testkit::scenarios::put_train_stock(&mut w, CountryId(foreign), 5, held_abroad).unwrap();
        assert!(aoww_core::testkit::scenarios::train_inventory_valid(&w));

        clear_dynamic_country_state(&mut w, retired_owner);

        assert_eq!(w.equipment.train_stockpiles[retired_owner as usize], 0);
        assert!(lots_empty(&w.logistics.train_inventory[retired_owner as usize]));
        let retired =
            aoww_core::sim::equipment_inventory::equipment_design_any(&w, model).expect("foreign physical trains keep the global design");
        assert_eq!(retired.kind, Some(EquipmentType::Train));
        assert!(retired.retired);
        let abroad = &w.logistics.train_inventory[foreign as usize];
        assert_eq!(w.equipment.train_stockpiles[foreign as usize], 5);
        assert_eq!(abroad.count(model), 5);
        assert_eq!(abroad.1.get(&(model, recipient)), Some(&1));
        assert!(!abroad.1.keys().any(|&(_, origin)| origin == retired_owner));
        assert!(!abroad.2.keys().any(|key| key.origin == Some(retired_owner)));
        assert!(
            !abroad.2.contains_key(&EquipmentBatchKey { model: BatchModel::Named(model), origin: None, reliability_delta_ppm: 0 }),
            "clearing the sender cannot leave an empty zero-delta property row"
        );
        assert_eq!(
            abroad.2.get(&EquipmentBatchKey { model: BatchModel::Named(model), origin: None, reliability_delta_ppm: -50_000 }),
            Some(&1),
            "a sender-derived reliability delta survives loss of its country origin"
        );
        assert_eq!(
            abroad.2.get(&EquipmentBatchKey { model: BatchModel::Named(model), origin: Some(recipient), reliability_delta_ppm: 25_000 }),
            Some(&1)
        );
        assert!(aoww_core::testkit::scenarios::train_inventory_valid(&w));

        assert_eq!(
            aoww_core::testkit::scenarios::transfer_train_stock(&mut w, foreign, recipient, 5).unwrap(),
            5,
            "the retired global Train design remains transferable"
        );
        assert_eq!(w.equipment.train_stockpiles[foreign as usize], 0);
        assert_eq!(w.equipment.train_stockpiles[recipient as usize], 5);
        assert_eq!(w.logistics.train_inventory[recipient as usize].count(model), 5);
        assert_eq!(
            w.logistics.train_inventory[recipient as usize].2.get(&EquipmentBatchKey {
                model: BatchModel::Named(model),
                origin: None,
                reliability_delta_ppm: -50_000
            }),
            Some(&1)
        );
        assert!(aoww_core::testkit::scenarios::train_inventory_valid(&w));
    }
}
