use crate::sim::CountryId;
use crate::sim::equipment_designs::grant_equipment_design;
use crate::sim::equipment_refit::draw_template_equipment;
use aoww_core::sim::DivisionTemplate;
use aoww_core::sim::EquipmentType;
use aoww_core::sim::FULL;
use aoww_core::sim::KINDS;
use aoww_core::sim::WarMode;
use aoww_core::sim::equipment_designs;
use aoww_core::sim::equipment_inventory;
use aoww_core::sim::test_runtime::division_combat;
use aoww_sim_land::division_template::equipment_slot;
#[test]
fn native_support_extension_preserves_high_bits_and_legacy_identity() {
    let mut t = DivisionTemplate::default();
    t.set_extra_support_named("super_heavy_armor", true).unwrap();
    t.set_extra_support_named("winter_logistics_support", true).unwrap();
    t.set_extra_support_named("helicopter_recon", true).unwrap();
    assert_eq!(t.support_extra, 1 << 10);
    assert_eq!(t.support_extended, (1u64 << 53) | (1u64 << 17));
    let selected: Vec<_> = t.native_sub_units().into_iter().filter(|(_, n)| *n > 0).collect();
    assert_eq!(selected, [("super_heavy_armor", 1), ("helicopter_recon", 1), ("winter_logistics_support", 1)]);
    let before = t.clone();
    assert!(t.set_extra_support_named("imaginary_support", true).is_err());
    assert_eq!((t.support_extra, t.support_extended), (before.support_extra, before.support_extended));
    t.set_extra_support_named("winter_logistics_support", false).unwrap();
    assert_eq!(t.support_extended, 1u64 << 17);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn native_subunit_catalog_covers_every_identity_and_real_requirement() {
    let Some((w, _)) = crate::testkit::real_world(WarMode::None) else {
        return;
    };
    let units = &w.st.unit_data;
    let line: std::collections::BTreeSet<_> = DivisionTemplate::LINE_NAMES[1..].iter().copied().collect();
    let support: std::collections::BTreeSet<_> =
        ["artillery", "engineer", "recon"].into_iter().chain(DivisionTemplate::extra_support_names()).collect();
    assert_eq!((line.len(), support.len()), (56, 68));
    for unit in units.sub_units.values().filter(|unit| {
        matches!(
            unit.group.as_str(),
            "infantry" | "mobile" | "armor" | "combat_support" | "mobile_combat_support" | "armor_combat_support" | "support"
        )
    }) {
        assert!(
            if unit.is_support { support.contains(unit.name.as_str()) } else { line.contains(unit.name.as_str()) },
            "unrepresented native identity {}",
            unit.name
        );
        for (equipment, &quantity) in &unit.need {
            assert!(
                quantity >= 0 && (quantity == 0 || equipment_slot(equipment).is_some()),
                "{} has unmapped demand {}",
                unit.name,
                equipment
            );
        }
    }
    let t = DivisionTemplate::default();
    let names: Vec<_> = t.native_sub_units().into_iter().map(|(name, _)| name).collect();
    assert_eq!(names.len(), 124);
    assert_eq!(&names[58..70], &DivisionTemplate::LINE_NAMES[45..57]);
    assert_eq!(&names[70..], &DivisionTemplate::EXTENDED_SUPPORT);
    assert_eq!(
        &names[..16],
        &[
            "infantry",
            "cavalry",
            "motorized",
            "light_armor",
            "medium_armor",
            "heavy_armor",
            "light_sp_artillery_brigade",
            "medium_sp_artillery_brigade",
            "heavy_sp_artillery_brigade",
            "light_tank_destroyer_brigade",
            "medium_tank_destroyer_brigade",
            "heavy_tank_destroyer_brigade",
            "artillery_brigade",
            "artillery",
            "engineer",
            "recon"
        ]
    );
    let mut armoured = DivisionTemplate::default();
    for bit in 0..54 {
        armoured.support_extended = 1u64 << bit;
        let unit = units.get(DivisionTemplate::EXTENDED_SUPPORT[bit]).unwrap();
        let chassis = unit.need.iter().any(|(family, &count)| count > 0 && equipment_slot(family) == Some(3));
        assert_eq!(armoured.chassis_support_mask() != 0, chassis, "{}", unit.name);
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn native_support_needs_keep_helicopters_motorbikes_and_support_vehicles_separate() {
    let Some((w, _)) = crate::testkit::real_world(WarMode::None) else {
        return;
    };
    let mut t = DivisionTemplate { infantry_battalions: 1, ..Default::default() };
    for name in ["helicopter_recon", "motorized_military_police", "armored_engineer"] {
        t.set_extra_support_named(name, true).unwrap();
    }
    assert_eq!(t.support_slots_used(), 3);
    assert!(t.unit_requirements_error(&w.st.unit_data).is_none());
    let needs = t.equipment_costs_from(&w.st.unit_data);
    // Native exact fixture: 100+20+20 rifles, 10+5+15 support equipment,
    // 20 helicopters, 20 motorbikes and 30 armored support vehicles.
    let mut expected = [0; KINDS];
    expected[0] = 140;
    expected[1] = 30;
    expected[10] = 30;
    expected[11] = 20;
    expected[13] = 20;
    assert_eq!(needs, expected);
    assert_eq!(crate::sim::equipment_families::family_needs(&t, &w.st.unit_data), [0, 0, 0, 0, 0, 30, 20, 0, 20, 0, 0]);
    assert!(!t.mixed_armor(), "independent support vehicles are not generic tanks");
    t.set_extra_support_named("heavy_flame_tank", true).unwrap();
    assert!(t.mixed_armor());
    assert_eq!(t.armor_needs(&w.st.unit_data, FULL).get("heavy_tank_flame_chassis"), Some(&15));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn native_hq_and_inactive_units_remain_distinct_from_ordinary_recruitment() {
    let Some((w, _)) = crate::testkit::real_world(WarMode::None) else {
        return;
    };
    let all = vec![true; w.st.tech.techs.len()];
    let hq = w.st.unit_data.get("hq_air_liaison").unwrap();
    assert_eq!((hq.allow_in_army_hq, hq.allow_in_non_army_hq), (Some(true), Some(false)));
    assert_eq!(hq.affects_speed, Some(false));
    assert_eq!(hq.deployed_leader_modifiers.get("air_invasion_preparation"), Some(&-0.05));
    assert!(!hq.ordinary_template_available(&w.st.tech, &all, &w.st.installed_dlcs));
    let mut t = DivisionTemplate { infantry_battalions: 1, ..Default::default() };
    t.set_extra_support_named("hq_air_liaison", true).unwrap();
    assert!(t.unit_requirements_error(&w.st.unit_data).unwrap().contains("HQ"));
    let bus = w.st.unit_data.get("bus").unwrap();
    assert_eq!(bus.active, Some(false));
    assert!(!bus.ordinary_template_available(&w.st.tech, &vec![false; all.len()], &w.st.installed_dlcs));
    assert_eq!(hq.required_dlc, ["Thunder at Our Gates"]);
    // Isolate the DLC predicate from the independent HQ-only rejection.
    let mut probe = hq.clone();
    probe.allow_in_non_army_hq = Some(true);
    assert!(!probe.ordinary_template_available(&w.st.tech, &all, &Default::default()));
    let enabled = ["Thunder at Our Gates".to_owned()].into_iter().collect();
    assert!(probe.ordinary_template_available(&w.st.tech, &all, &enabled));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn native_new_equipment_is_issued_from_its_actual_separate_stock_and_model() {
    let Some((mut w, data)) = crate::testkit::real_world(WarMode::None) else {
        return;
    };
    let owner = data.tag("GER").unwrap();
    let c = owner as usize;
    let mut t = DivisionTemplate { id: w.training_state.next_template_id, infantry_battalions: 1, ..Default::default() };
    w.training_state.next_template_id += 1;
    for name in ["helicopter_recon", "motorized_military_police", "armored_engineer"] {
        t.set_extra_support_named(name, true).unwrap();
    }
    let template = w.training_state.templates[c].len() as u8;
    w.training_state.templates[c].push(t.clone());
    let specs = [("armored_support_vehicle_1", 10, 30), ("helicopter_equipment_1", 11, 20), ("motorbike_equipment_1", 13, 20)];
    w.equipment.stockpiles[c][9..].fill(0);
    w.equipment.captured[c][9..].fill(0);
    w.equipment.stockpiles[c][3] = w.equipment.stockpiles[c][3].max(1000);
    w.equipment.stockpiles[c][4] = w.equipment.stockpiles[c][4].max(1000);
    let old_stock = (w.equipment.stockpiles[c][3], w.equipment.stockpiles[c][4]);
    let mut issued = equipment_inventory::EquipmentLots::default();
    for (model, slot, quantity) in specs {
        let name = format!("Actual {model}");
        let mut design = equipment_designs::EquipmentDesign { name: name.clone(), allow_without_tech: true, ..Default::default() };
        design.plan.equipment = model.into();
        let id = grant_equipment_design(&mut w, CountryId(owner), design, &Default::default(), &Default::default(), 0).unwrap();
        assert_eq!(
            crate::sim::equipment_inventory::equipment_design_any(&w, id).unwrap().kind.and_then(EquipmentType::kit_slot),
            Some(slot)
        );
        assert!(crate::sim::equipment_refit::model_fits(&w, &t, id, slot));
        assert!(!crate::sim::equipment_refit::model_fits(&w, &t, id, 3));
        assert_eq!(draw_template_equipment(&mut w, c, template, slot, quantity, false).0, 0, "trucks/tanks cannot cover {model}");
        crate::sim::equipment_inventory::change_named_stock(&mut w, CountryId(owner), CountryId(owner), model, &name, quantity).unwrap();
        let (taken, lots) = draw_template_equipment(&mut w, c, template, slot, quantity, false);
        assert_eq!(taken, quantity);
        assert_eq!(lots.0.get(&id), Some(&quantity));
        assert_eq!(w.equipment.stockpiles[c][slot], 0);
        issued.merge(lots);
    }
    assert_eq!((w.equipment.stockpiles[c][3], w.equipment.stockpiles[c][4]), old_stock);
    let index = w.divisions.iter().position(|d| d.owner == owner).unwrap();
    w.divisions[index].template_id = template;
    w.divisions[index].strength = FULL;
    let id = w.divisions[index].id;
    w.equipment.named_inventory.divisions.remove(&id);
    crate::sim::equipment_inventory::assign_named_equipment(&mut w, id, FULL, issued);
    let holdings = w.equipment.named_inventory.divisions[&id].lots.0.clone();
    assert_eq!(holdings.values().sum::<i64>(), 70);
    assert!(crate::sim::equipment_inventory::named_inventory_valid(&w));
    assert!(division_combat(&w, &w.divisions[index]).is_some(), "actual issued models reach land combat");
}
