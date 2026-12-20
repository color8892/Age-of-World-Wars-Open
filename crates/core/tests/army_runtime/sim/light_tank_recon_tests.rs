//! Focused coverage of the independently represented light tank recon company.
use super::DivisionKind;
use super::DivisionTemplate;
use super::EquipmentType;
use super::FULL;
use super::WarMode;
use super::template_of;
use crate::sim::CountryId;
#[cfg(test)]
use crate::sim::equipment_designs::preview_player_design;
use crate::sim::equipment_readiness::lose_division_equipment;
#[cfg(test)]
use aoww_core::sim::test_runtime::draw_training_armor;
use aoww_core::testkit::scenarios::equipment_delivery_ratios;
use aoww_core::testkit::scenarios::rebalance_production;
use aoww_sim_land::armor_allocation::mixed_armor_ready;

fn recon_template() -> DivisionTemplate {
    let mut t = DivisionTemplate::standard_infantry();
    t.recon = false;
    t.support_extra = 1 << 9;
    t
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn light_tank_recon_real_requirements_combat_and_family_supply() {
    let Some((mut w, data)) = crate::testkit::real_world(WarMode::None) else { return };
    let t = recon_template();
    let units = &w.st.unit_data;
    let unit = units.get("light_tank_recon").unwrap();
    assert_eq!(unit.need["light_tank_chassis"], 24);
    assert_eq!(unit.manpower, 500);
    assert_eq!(unit.recon, 1.0);
    assert_eq!(unit.stat_mult.armor, -0.6);
    assert!(!unit.can_be_parachuted);
    let mut plain = t.clone();
    plain.support_extra = 0;
    let base = plain.equipment_costs_from(units);
    let need = t.equipment_costs_from(units);
    assert_eq!(need[3], base[3] + 24);
    assert_eq!(need[0], base[0]);
    assert_eq!(need[1], base[1]);
    let equipment = |name: &str| {
        if name == "light_tank_chassis" {
            crate::equipment::Stats { armor: 100.0, hard_attack: 10.0, ..Default::default() }
        } else {
            Default::default()
        }
    };
    let stats = t.stats(units, equipment).unwrap();
    assert!(stats.armor > 0.0 && stats.armor < 40.0);
    assert!((stats.hard_attack - 4.4).abs() < 0.001, "40% equipment HA, then category armor +10%");
    for tag in ["USA", "JAP"] {
        let c = data.tag(tag).unwrap() as usize;
        assert!(w.training_state.templates[c].iter().any(|t| t.has_extra_support("light_tank_recon") && !t.recon));
    }
    let owner = data.tag("USA").unwrap();
    let c = owner as usize;
    let index = w.training_state.templates[c].len() as u8;
    let mut field_template = t.clone();
    field_template.id = index as u32;
    w.training_state.templates[c].push(field_template);
    for (kind, name) in [("light_tank_chassis_1", "Recon light"), ("medium_tank_chassis_1", "Recon medium")] {
        let text = format!(
            "create_equipment_variant = {{ name = \"{name}\" type = {kind} allow_without_tech = yes modules = {{ main_armament_slot = tank_small_cannon }} }}"
        );
        let script = crate::pdx::Script::from_block(&crate::pdx::parse(&text).0, &Default::default());
        crate::script::effect_dispatch::run_effects(&mut w, &script, owner);
    }
    w.equipment.stockpiles[c][3] = 0;
    w.equipment.named_inventory.stock[c]
        .0
        .retain(|id, _| w.equipment.equipment_designs[c].iter().all(|d| d.id != *id || d.kind != Some(EquipmentType::Tanks)));
    crate::sim::equipment_inventory::change_named_stock(
        &mut w,
        CountryId(owner),
        CountryId(owner),
        "medium_tank_chassis_1",
        "Recon medium",
        100,
    )
    .unwrap();
    let (taken, _) = draw_training_armor(&mut w, c, index, &Default::default());
    assert_eq!(taken, 0, "medium tanks cannot fill the light reconnaissance slot");
    crate::sim::equipment_inventory::change_named_stock(
        &mut w,
        CountryId(owner),
        CountryId(owner),
        "light_tank_chassis_1",
        "Recon light",
        24,
    )
    .unwrap();
    let before = w.equipment.stockpiles[c][3];
    let (taken, lots) = draw_training_armor(&mut w, c, index, &Default::default());
    assert_eq!(taken, 24);
    assert_eq!(w.equipment.stockpiles[c][3], before - 24);
    assert!(mixed_armor_ready(&w, &t, &lots));
    let __cap = w.capital[c].raw();
    let d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(owner), __cap, DivisionKind::Infantry, index);
    w.divisions.push(d);
    crate::sim::equipment_inventory::assign_named_equipment(&mut w, d.id, FULL, lots);
    lose_division_equipment(&mut w, d.id, 3, 24, None).unwrap();
    assert_eq!(crate::sim::equipment_readiness::division_equipment_missing(&w, &d)[3], 24);
    crate::sim::equipment_inventory::change_named_stock(
        &mut w,
        CountryId(owner),
        CountryId(owner),
        "light_tank_chassis_1",
        "Recon light",
        24,
    )
    .unwrap();
    let before = w.equipment.stockpiles[c][3];
    for _ in 0..24 {
        crate::sim::equipment_readiness::reinforce_equipment_deficits(&mut w);
    }
    assert_eq!(crate::sim::equipment_readiness::division_equipment_missing(&w, &d)[3], 0);
    assert_eq!(w.equipment.stockpiles[c][3], before - 24, "field replacement consumes production stock");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn light_tank_recon_historical_production_replaces_starting_company_losses() {
    let Some((mut w, data)) = crate::testkit::real_world(WarMode::None) else { return };
    for tag in ["USA", "JAP"] {
        let owner = data.tag(tag).unwrap();
        let c = owner as usize;
        let d = *w
            .divisions
            .iter()
            .find(|d| {
                d.owner == owner && template_of(&w.training_state.templates, d).is_some_and(|t| t.has_extra_support("light_tank_recon"))
            })
            .unwrap();
        let assigned = w.equipment.named_inventory.divisions.get(&d.id).unwrap_or_else(|| {
            let candidates: Vec<_> = ["gw_tank_equipment", "light_tank_equipment_1", "light_tank_equipment_2", "light_tank_equipment_3"].iter().map(|&name| {
                let plan = w.st.equipment.resolve_design(name, None, &Default::default(), &Default::default());
                (name, crate::sim::equipment_designs::design_type_unlocked(&w, aoww_types::CountryId(owner), name), w.st.equipment.archetype_of(name), plan.map(|p| (p.complete, p.modules, p.ic_cost)))
            }).collect();
            let designs: Vec<_> = w.equipment.equipment_designs[c].iter().map(|m| (&m.name, &m.plan.equipment, m.ready, m.plan.complete, crate::sim::equipment_designs::design_production_kind(&w, aoww_types::CountryId(owner), m.id))).collect();
            panic!("{tag}: starting light recon lacks named source; DLCs={:?}; history_variants={}; candidates={candidates:?}; imported={designs:?}", data.installed_dlcs, data.history[c].light_recon_designs.len());
        });
        let model = *assigned
            .lots
            .0
            .keys()
            .find(|id| {
                crate::sim::equipment_inventory::equipment_design_any(&w, **id)
                    .is_some_and(|m| w.st.equipment.archetype_of(&m.plan.equipment) == Some("light_tank_chassis"))
            })
            .unwrap();
        let design = crate::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(owner), model).unwrap();
        assert!(design.ready && design.plan.complete);
        if tag == "USA" && data.installed_dlcs.contains("No Step Back") {
            let radio = w.st.tech.index("radio").unwrap();
            assert!(!w.research.researched[c][radio as usize], "historical source exemption grants no radio research");
            assert!(design.allow_without_tech, "the existing historical radio-equipped model can continue production");
            let error =
                preview_player_design(&w, CountryId(owner), &design.plan.equipment, "New radio draft", Some(model), &Default::default())
                    .unwrap_err();
            assert!(error.to_string().contains("tank_radio_1"), "new player designs still require radio technology: {error}");
        }
        if !data.installed_dlcs.contains("No Step Back") {
            assert!(design.name.ends_with("(base model)"));
            assert!(matches!(
                design.plan.equipment.as_str(),
                "gw_tank_equipment" | "light_tank_equipment_1" | "light_tank_equipment_2" | "light_tank_equipment_3"
            ));
            assert!(crate::sim::equipment_designs::design_type_unlocked(&w, aoww_types::CountryId(owner), &design.plan.equipment));
            assert!(design.plan.modules.is_empty(), "legacy fixed models need no invented modules");
        }
        let cost = design.plan.ic_cost;
        assert!(
            w.production.production_lines[c]
                .iter()
                .any(|l| l.equipment_type == EquipmentType::Tanks && l.design_id == model && l.factories > 0)
        );
        rebalance_production(&mut w);
        assert!(w.production.production_lines[c].iter().any(|l| l.design_id == model && l.factories > 0));
        lose_division_equipment(&mut w, d.id, 3, 1, Some(model)).unwrap();
        assert_eq!(crate::sim::equipment_readiness::division_equipment_missing(&w, &d)[3], 1);
        let line = w.production.production_lines[c].iter_mut().find(|l| l.design_id == model).unwrap();
        // Place this real historical line just before a completion; production
        // still checks its technology/resources/factory path and delivers stock.
        line.progress = cost;
        let before = w.equipment.named_inventory.stock[c].count(model);
        aoww_core::testkit::scenarios::production(&mut w);
        let made = w.equipment.named_inventory.stock[c].count(model) - before;
        assert!(made > 0, "{tag}: ordinary named light production delivers replacement stock");
        // Replacement requires an actual friendly route and delivered supply.
        w.divisions.iter_mut().find(|x| x.id == d.id).unwrap().loc = w.capital[c].raw();
        aoww_core::testkit::scenarios::supply(&mut w);
        assert!(equipment_delivery_ratios(&w)[&d.id] > 0, "the replacement witness has a live capital supply route");
        crate::sim::equipment_readiness::reinforce_equipment_deficits(&mut w);
        assert_eq!(crate::sim::equipment_readiness::division_equipment_missing(&w, &d)[3], 0);
        assert_eq!(w.equipment.named_inventory.stock[c].count(model), before + made - 1);
    }
    let bytes = crate::testkit::encode_world(&w).unwrap();
    let expected = crate::sim::world_day::checksum(&w);
    let mut loaded = w.clone();
    crate::testkit::decode_world(&mut loaded, bytes).unwrap();
    assert_eq!(crate::sim::world_day::checksum(&loaded), expected, "historical issued light tanks and named production survive save/load");
}
