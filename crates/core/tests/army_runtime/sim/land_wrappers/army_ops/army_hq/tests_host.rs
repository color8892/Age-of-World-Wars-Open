#[cfg(test)]
pub(crate) mod tests {
    use crate::sim::BattlePlan;
    use crate::sim::CountryId;
    use crate::sim::DivisionKind;
    use crate::sim::DivisionTemplate;
    use crate::sim::FULL;
    use crate::sim::KINDS;
    use crate::sim::LineKind;
    use crate::sim::NONE;
    use crate::sim::equipment_readiness::equipment_deficits_valid;
    use crate::sim::equipment_refit::draw_template_equipment;
    use crate::sim::template_of;
    pub(crate) use crate::testkit::hq::fixture;
    use aoww_core::sim::test_runtime::army_hq_communications_snapshot;
    use aoww_core::sim::test_runtime::reconcile_army_hq;
    use aoww_core::sim::test_runtime::set_army_hq_root;
    use aoww_core::testkit::scenarios::deploy_army_hq;
    use aoww_core::testkit::scenarios::redeploy_army_hq;
    use aoww_save::Bin;
    use aoww_save::Saveable;
    #[test]
    fn hq_root_is_explicit_for_ambiguous_army_and_invalid_binding_is_cleared() {
        let (mut w, scope, tid, id) = fixture();
        let at = w.capital[0];
        for root in [77, 78] {
            w.army_command.battle_plans.push(BattlePlan {
                id: root,
                owner: 0,
                kind: LineKind::Front,
                path: vec![at.raw()],
                divisions: vec![id],
                ..Default::default()
            });
        }
        deploy_army_hq(&mut w, CountryId(0), scope, tid, at.raw()).unwrap();
        assert_eq!(w.army_command.army_hq_deployments[0].root_order, u32::MAX);
        assert!(set_army_hq_root(&mut w, CountryId(0), scope, 999).is_err());
        set_army_hq_root(&mut w, CountryId(0), scope, 77).unwrap();
        w.army_command.battle_plans.retain(|p| p.id != 77);
        reconcile_army_hq(&mut w);
        assert_eq!(w.army_command.army_hq_deployments[0].root_order, u32::MAX);
    }
    #[test]
    fn hq_redeployment_preserves_old_real_unit_and_uses_fixed_native_fifteen_days() {
        let (mut w, scope, tid, ordinary) = fixture();
        let at = w.capital[0];
        w.army_command.battle_plans.push(BattlePlan {
            id: 77,
            owner: 0,
            kind: LineKind::Front,
            path: vec![at.raw()],
            divisions: vec![ordinary],
            ..Default::default()
        });
        let old = deploy_army_hq(&mut w, CountryId(0), scope, tid, at.raw()).unwrap();
        let mut target = aoww_core::testkit::equipment::new_division(&mut w, CountryId(0), at.raw(), DivisionKind::Infantry, tid);
        target.army = NONE;
        let id = target.id;
        let template = w.training_state.templates[0][tid as usize].clone();
        w.pools.manpower[0] -= template.hq_manpower(&w.st.unit_data);
        for (slot, count) in template.equipment_costs_from(&w.st.unit_data).into_iter().enumerate() {
            let (_, lots) = draw_template_equipment(&mut w, 0, tid, slot, count, true);
            crate::sim::equipment_inventory::assign_named_equipment(&mut w, id, target.strength, lots);
        }
        w.divisions.push(target);
        let mut old_unit = *w.divisions.iter().find(|d| d.id == old).unwrap();
        let mut old_bytes = Bin::writer();
        old_unit.state(&mut old_bytes);
        let old_bytes = old_bytes.written().unwrap();
        w.event_queue.script_military_hour = Some(72);
        let stock = w.equipment.stockpiles.clone();
        let manpower = w.pools.manpower.clone();
        let before = crate::sim::world_day::checksum(&w);
        crate::sim::army_hq::army_hq_redeployment_check(&w, CountryId(0), scope, id).unwrap();
        assert_eq!(crate::sim::world_day::checksum(&w), before);
        redeploy_army_hq(&mut w, CountryId(0), scope, id).unwrap();
        assert_eq!(w.army_command.army_hq_deployments[0].ready_hour, 432);
        assert_eq!(w.equipment.stockpiles, stock);
        assert_eq!(w.pools.manpower, manpower);
        let mut surviving = *w.divisions.iter().find(|d| d.id == old).unwrap();
        let mut new_bytes = Bin::writer();
        surviving.state(&mut new_bytes);
        assert_eq!(new_bytes.written().unwrap(), old_bytes);
        assert!(army_hq_communications_snapshot(&w, 431).is_empty());
        assert_eq!(army_hq_communications_snapshot(&w, 432).get(&ordinary), Some(&0));
    }
    #[test]
    fn hq_requisition_moves_actual_holdings_and_manpower_without_crossing_native_floor() {
        let (mut w, scope, tid, id) = fixture();
        let at = w.capital[0];
        let mut donor = DivisionTemplate { name: "Physical requisition donor".into(), ..Default::default() };
        donor
            .set_layout_cells(
                &[(0, 0, "infantry"), (0, 1, "infantry"), (0, 2, "infantry"), (0, 3, "infantry"), (0, 4, "infantry")],
                &w.st.unit_data,
            )
            .unwrap();
        let donor_tid = w.training_state.templates[0].len() as u8;
        w.training_state.templates[0].push(donor);
        let d = w.divisions.iter_mut().find(|d| d.id == id).unwrap();
        d.template_id = donor_tid;
        d.strength = FULL;
        w.pools.manpower[0] = 0;
        w.equipment.stockpiles[0] = [0; KINDS];
        let before = w.divisions.iter().find(|d| d.id == id).unwrap();
        let issued = crate::sim::equipment_readiness::division_equipment_held(&w, before);
        let total_men = template_of(&w.training_state.templates, before).unwrap().manpower_cost_from(&w.st.unit_data);
        let hq = deploy_army_hq(&mut w, CountryId(0), scope, tid, at.raw()).unwrap();
        let donor = w.divisions.iter().find(|d| d.id == id).unwrap();
        let hq = w.divisions.iter().find(|d| d.id == hq).unwrap();
        let held = crate::sim::equipment_readiness::division_equipment_held(&w, donor);
        let hq_held = crate::sim::equipment_readiness::division_equipment_held(&w, hq);
        for k in 0..KINDS {
            assert_eq!(held[k] + hq_held[k] + w.equipment.stockpiles[0][k], issued[k]);
            assert!(held[k] >= (issued[k] as f64 * 0.1).ceil() as i64);
        }
        let donor_men = template_of(&w.training_state.templates, donor).unwrap().manpower_cost_from(&w.st.unit_data)
            * donor.strength as i64
            / FULL as i64;
        let hq_men = template_of(&w.training_state.templates, hq).unwrap().hq_manpower(&w.st.unit_data);
        assert_eq!(donor_men + hq_men + w.pools.manpower[0], total_men);
        assert!(donor_men >= (total_men as f64 * 0.1).ceil() as i64);
        assert!(equipment_deficits_valid(&w) && crate::sim::equipment_inventory::named_inventory_valid(&w));
        let (mut denied, scope, tid, id) = fixture();
        denied.pools.manpower[0] = 0;
        denied.equipment.stockpiles[0] = [0; KINDS];
        denied.divisions.iter_mut().find(|d| d.id == id).unwrap().strength = FULL / 10;
        let checksum = crate::sim::world_day::checksum(&denied);
        let hoisted = denied.capital[0].raw();
        assert!(deploy_army_hq(&mut denied, CountryId(0), scope, tid, hoisted).is_err());
        assert_eq!(crate::sim::world_day::checksum(&denied), checksum);
    }
}
