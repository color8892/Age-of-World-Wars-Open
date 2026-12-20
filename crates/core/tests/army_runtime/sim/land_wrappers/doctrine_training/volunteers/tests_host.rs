#[cfg(test)]
mod tests {
    use crate::sim::CountryId;
    use crate::sim::FULL;
    use crate::sim::KINDS;
    use crate::sim::WarMode;
    use crate::sim::World;
    use aoww_core::sim::test_runtime::clear_volunteers_country;
    use aoww_core::testkit::steps::send_volunteers;
    use aoww_sim_land::volunteers::volunteers_valid;
    use std::sync::Arc;
    fn fixture() -> (World, u32) {
        let data = crate::testkit::grid_data(12, 6, &["GER", "POL", "HUN"], 2, 2);
        let mut w = crate::sim::new_world(Arc::new(crate::testkit::grid_map(12, 6, 0)), &data, WarMode::None, 1.0);
        let id = w.divisions.iter().find(|d| d.owner == 0).unwrap().id;
        w.divisions.iter_mut().find(|d| d.id == id).unwrap().strength = FULL;
        let rules = Arc::make_mut(&mut Arc::make_mut(&mut w.st).volunteer_rules);
        rules.minimum_armies = 1;
        rules.army_per = 1.0;
        rules.province_per = 1.0;
        rules.transfer_days = 1;
        rules.ideology_allow = [true; 4];
        rules.ideology_tension = [0.0; 4];
        w.wars.declare(1, 2);
        w.equipment.equipment_deficits.insert(
            id,
            crate::sim::equipment_readiness::EquipmentDeficit {
                division: id,
                strength: FULL,
                missing: {
                    let mut m = [0; KINDS];
                    m[0] = 10;
                    m
                },
            },
        );
        w.logistics.unit_fuel_buffers.push(crate::sim::unit_fuel::UnitFuelBuffer {
            owner: 0,
            id,
            capacity_micro: 100,
            stored_micro: 80,
            transferred_micro: 80,
            ..Default::default()
        });
        (w, id)
    }
    #[test]
    fn lost_sender_settles_travelling_fuel_as_loss_without_refunding_stock() {
        let (mut w, id) = fixture();
        send_volunteers(&mut w, CountryId(0), CountryId(1), &[id]).unwrap();
        let stock = w.equipment.stockpiles[0];
        clear_volunteers_country(&mut w, 0);
        assert!(w.army_command.volunteer_deployments.is_empty());
        assert!(!w.equipment.equipment_deficits.contains_key(&id));
        assert_eq!(w.equipment.stockpiles[0], stock);
        assert_eq!(w.logistics.unit_fuel_buffers[0].stored_micro, 0);
        assert_eq!(w.logistics.unit_fuel_buffers[0].lost_micro, 80);
    }
    #[test]
    fn corrupted_travel_cannot_duplicate_a_live_division() {
        let (mut w, id) = fixture();
        send_volunteers(&mut w, CountryId(0), CountryId(1), &[id]).unwrap();
        w.divisions.push(w.army_command.volunteer_deployments[0].cargo[0]);
        assert!(!volunteers_valid(&w));
    }
}
