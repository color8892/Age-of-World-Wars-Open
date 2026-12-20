#[cfg(test)]
mod tests {
    use aoww_core::sim::CountryId;
    use aoww_core::sim::EquipmentType;
    use aoww_core::sim::NONE;
    use aoww_core::sim::WarMode;
    use aoww_core::sim::equipment_designs;
    use aoww_core::sim::hub_motorization_truck_cost;
    use aoww_core::testkit::scenarios::loss_hub_trucks;
    use aoww_core::testkit::scenarios::set_hub_motorization;
    use aoww_sim_economy::hub_trucks::hub_trucks_valid;
    use aoww_sim_economy::hub_trucks::materialize_hub_trucks_at;
    use aoww_sim_economy::hub_trucks::settle_captured_hub_trucks;
    use aoww_world::HUB_MOTORIZATION_LEVELS;
    use std::sync::Arc;
    #[test]
    fn captured_hub_keeps_its_physical_trucks_pending_disposal_and_recapture_settles() {
        let (mut w, _) = aoww_core::testkit::coastal_world(WarMode::None);
        let p = w.capital[0];
        let kind = EquipmentType::Motorized as usize;
        Arc::make_mut(&mut w.st).hub[p.index()] = true;
        w.equipment.stockpiles[0][kind] = 100;
        set_hub_motorization(&mut w, CountryId(0), p.raw(), 2);
        let reserved = hub_motorization_truck_cost(2, &w.st.defines);
        assert_eq!(loss_hub_trucks(&mut w, p.raw(), 7), 7);
        w.controller[p.index()] = aoww_types::CountryId(1);
        w.logistics.hub_motorization[p.index()] = 0;
        w.logistics.hub_motorization_owner[p.index()] = NONE;
        assert!(hub_trucks_valid(&w));
        assert_eq!(aoww_core::sim::hub_trucks::live_hub_trucks_at(&w, p.raw()), 0);
        assert_eq!(w.equipment.stockpiles[0][kind], 100 - reserved);
        let before = aoww_core::testkit::world_bytes(&w);
        let path = aoww_core::testkit::TempSave::new("hub-capture");
        aoww_core::sim::save_state::save_to(&w, &path).unwrap();
        let mut resumed = w.clone();
        resumed.logistics.hub_supply.fill(-1.0);
        resumed.logistics.train_need.fill(-1.0);
        aoww_core::sim::save_state::load_from(&mut resumed, &path).unwrap();
        assert_eq!(aoww_core::sim::world_day::checksum(&resumed), aoww_core::sim::world_day::checksum(&w));
        assert_eq!(aoww_core::testkit::world_bytes(&resumed), before);
        for world in [&mut w, &mut resumed] {
            assert!(aoww_core::sim::hub_trucks::hub_motorization_check(world, CountryId(1), p.raw(), 1).is_err());
            assert!(aoww_core::sim::hub_trucks::hub_motorization_check(world, CountryId(0), p.raw(), 0).is_err());
            world.controller[p.index()] = aoww_types::CountryId(0);
            assert!(hub_trucks_valid(world), "recapture keeps the pending goods until settlement");
            // A rejected refund must preserve both the inventory and the claim.
            let stock = world.equipment.stockpiles[0][kind];
            world.equipment.stockpiles[0][kind] = i64::MAX;
            let bytes = aoww_core::testkit::world_bytes(world);
            assert!(aoww_core::sim::hub_trucks::hub_motorization_check(world, CountryId(0), p.raw(), 0).is_err());
            set_hub_motorization(world, CountryId(0), p.raw(), 0);
            assert_eq!(aoww_core::testkit::world_bytes(world), bytes);
            world.equipment.stockpiles[0][kind] = stock;
            set_hub_motorization(world, CountryId(0), p.raw(), 0);
            assert_eq!(world.equipment.stockpiles[0][kind], 93, "only survivors can return");
            assert!(world.logistics.hub_truck_allocations.is_empty());
            assert!(hub_trucks_valid(world));
        }
        assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&resumed));
    }
    #[test]
    fn a_captured_hub_hands_a_fifth_of_its_trucks_to_the_captor_and_loses_the_rest() {
        let (mut w, _) = aoww_core::testkit::coastal_world(WarMode::None);
        let p = w.capital[0];
        let kind = EquipmentType::Motorized as usize;
        Arc::make_mut(&mut w.st).hub[p.index()] = true;
        w.equipment.stockpiles[0][kind] = 100;
        set_hub_motorization(&mut w, CountryId(0), p.raw(), 2);
        let reserved = hub_motorization_truck_cost(2, &w.st.defines);
        assert!(reserved > 0);
        let (stock, captured) = (w.equipment.stockpiles[0][kind], w.equipment.captured[1][kind]);
        w.controller[p.index()] = aoww_types::CountryId(1);
        materialize_hub_trucks_at(&mut w, p.raw());
        w.logistics.hub_motorization[p.index()] = 0;
        w.logistics.hub_motorization_owner[p.index()] = NONE;
        settle_captured_hub_trucks(&mut w, &[p.raw()]);
        let seized = (reserved as f64 * w.st.defines.hub_truck_capture_share as f64).floor() as i64;
        assert_eq!(w.equipment.captured[1][kind], captured + seized);
        assert_eq!(w.equipment.stockpiles[0][kind], stock, "the former owner gets nothing back");
        assert!(w.logistics.hub_truck_allocations.is_empty());
        assert!(hub_trucks_valid(&w));
        // Settling again, or a hub still held by its owner, changes nothing.
        let bytes = aoww_core::testkit::world_bytes(&w);
        settle_captured_hub_trucks(&mut w, &[p.raw()]);
        assert_eq!(aoww_core::testkit::world_bytes(&w), bytes);
    }
    #[test]
    fn captured_hub_pending_shape_and_quantity_reject_corruption_atomically() {
        let (mut w, _) = aoww_core::testkit::coastal_world(WarMode::None);
        let p = w.capital[0];
        Arc::make_mut(&mut w.st).hub[p.index()] = true;
        w.equipment.stockpiles[0][EquipmentType::Motorized as usize] = 100;
        set_hub_motorization(&mut w, CountryId(0), p.raw(), 2);
        w.controller[p.index()] = aoww_types::CountryId(1);
        w.logistics.hub_motorization[p.index()] = 0;
        w.logistics.hub_motorization_owner[p.index()] = NONE;
        assert!(hub_trucks_valid(&w));
        let bound = hub_motorization_truck_cost(HUB_MOTORIZATION_LEVELS, &w.st.defines);
        let mut bad = w.clone();
        bad.logistics.hub_truck_allocations[0].held = bound + 1;
        assert!(!hub_trucks_valid(&bad));
        bad = w.clone();
        bad.logistics.hub_motorization[p.index()] = 1;
        bad.logistics.hub_motorization_owner[p.index()] = 1;
        assert!(!hub_trucks_valid(&bad), "a mismatched payer is not pending capture");
        bad = w.clone();
        Arc::make_mut(&mut bad.st).hub[p.index()] = false;
        assert!(!hub_trucks_valid(&bad), "a record without a built hub is not a capture");
        let path = aoww_core::testkit::TempSave::new("bad-hub-capture");
        aoww_core::sim::save_state::save_to(&w, &path).unwrap();
        let mut bytes = aoww_core::save::read(&path).unwrap();
        let mut needle = p.raw().to_le_bytes().to_vec();
        needle.extend_from_slice(&0u16.to_le_bytes());
        needle.extend_from_slice(&w.logistics.hub_truck_allocations[0].held.to_le_bytes());
        // Empty named/origin/property maps make this complete allocation prefix unique.
        needle.extend_from_slice(&[0; 12]);
        let offsets: Vec<_> = bytes.windows(needle.len()).enumerate().filter(|(_, b)| *b == needle).map(|(i, _)| i).collect();
        assert_eq!(offsets.len(), 1);
        bytes[offsets[0] + 6..offsets[0] + 14].copy_from_slice(&(bound + 1).to_le_bytes());
        aoww_core::save::write(&path, bytes).unwrap();
        aoww_core::testkit::assert_world_unchanged!(w, assert!(aoww_core::sim::save_state::load_from(&mut w, &path).is_err()));
    }
    #[test]
    fn named_hub_trucks_keep_original_sender_through_dispatch_loss_and_return() {
        let (mut w, _) = aoww_core::testkit::coastal_world(WarMode::None);
        let p = w.capital[0];
        Arc::make_mut(&mut w.st).hub[p.index()] = true;
        let kind = EquipmentType::Motorized as usize;
        w.equipment.equipment_designs[0].push(equipment_designs::EquipmentDesign {
            id: 910,
            kind: Some(EquipmentType::Motorized),
            ..Default::default()
        });
        w.equipment.stockpiles[0][kind] = 100;
        w.equipment.named_inventory.stock[0] = Default::default();
        w.equipment.named_inventory.stock[0].0.insert(910, 100);
        w.equipment.named_inventory.stock[0].1.insert((910, 1), 100);
        set_hub_motorization(&mut w, CountryId(0), p.raw(), 2);
        let reserved = hub_motorization_truck_cost(2, &w.st.defines);
        let allocation = &w.logistics.hub_truck_allocations[0];
        assert_eq!(allocation.lots.count(910), reserved);
        assert_eq!(allocation.lots.1[&(910, 1)], reserved);
        loss_hub_trucks(&mut w, p.raw(), 7);
        set_hub_motorization(&mut w, CountryId(0), p.raw(), 0);
        assert_eq!(w.equipment.stockpiles[0][kind], 93);
        assert_eq!(w.equipment.named_inventory.stock[0].count(910), 93);
        assert_eq!(w.equipment.named_inventory.stock[0].1[&(910, 1)], 93);
        assert!(w.logistics.hub_truck_allocations.is_empty());
    }
}
