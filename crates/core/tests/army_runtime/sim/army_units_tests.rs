//! Camelry and motorized reconnaissance: real costs, shortage paths and v118 compatibility.
use super::Command;
use super::CountryId;
use super::DivisionKind;
use super::DivisionTemplate;
use super::EquipmentType;
use super::FULL;
use super::KINDS;
use super::WarMode;
use super::World;
use super::equipment_slot;
use super::template_combat;
use crate::sim::equipment_readiness::lose_division_equipment;
use aoww_core::sim::test_planners::train_queued_divisions;
#[cfg(test)]
use aoww_core::sim::test_runtime::draw_training_armor;
use aoww_core::testkit::equipment::num_equipment_in_armies_k;
use aoww_sim_land::armor_allocation::mixed_armor_ready;
use std::sync::Arc;

const MOT_RECON: u16 = 1 << 8;
const SUPER_HEAVY_SUPPORT: u16 = 1 << 10;

#[test]
fn army_units_checksum_includes_new_support_bits_only_when_present() {
    let (mut world, _) = crate::testkit::world(WarMode::None);
    let original = crate::sim::world_day::checksum(&world);
    world.training_state.templates[0][0].support_extra |= MOT_RECON;
    assert_ne!(crate::sim::world_day::checksum(&world), original);
    world.training_state.templates[0][0].support_extra &= !MOT_RECON;
    assert_eq!(crate::sim::world_day::checksum(&world), original);
}

#[test]
fn army_units_equipment_mapping_keeps_known_armor_aliases_and_diagnoses_unknown_families() {
    for class in ["light", "medium", "heavy", "modern", "super_heavy", "amphibious"] {
        for suffix in [
            "chassis",
            "equipment",
            "artillery_chassis",
            "artillery_equipment",
            "destroyer_chassis",
            "destroyer_equipment",
            "aa_chassis",
            "aa_equipment",
            "amphibious_chassis",
            "flame_chassis",
        ] {
            assert_eq!(equipment_slot(&format!("{class}_tank_{suffix}")), Some(3));
        }
    }
    for kind in [EquipmentType::ArmoredCar, EquipmentType::ArmoredSupportVehicle, EquipmentType::Helicopter, EquipmentType::Motorbike] {
        assert_eq!(equipment_slot(kind.id()), kind.kit_slot(), "supported families keep distinct slots");
    }
    for name in ["future_tank_chassis", "tank_unknown", "future_vehicle_equipment"] {
        assert_eq!(equipment_slot(name), None, "{name} must not become an existing kit family");
    }
    let mut units = crate::units_data::UnitData::default();
    units.sub_units.insert(
        "infantry".into(),
        crate::units_data::SubUnit {
            name: "infantry".into(),
            need: [("future_vehicle_equipment".into(), 60)].into(),
            ..Default::default()
        },
    );
    let t = DivisionTemplate { infantry_battalions: 1, ..Default::default() };
    assert!(t.unit_requirements_error(&units).unwrap().contains("future_vehicle_equipment"));
    let (mut w, _) = crate::testkit::world(WarMode::None);
    Arc::get_mut(&mut w.st).unwrap().unit_data = units.into();
    let before = w.training_state.templates[0].clone();
    let xp = w.experience.army_experience[0];
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Army(crate::sim::ArmyCommand::CreateTemplate {
            owner: CountryId(0),
            template: DivisionTemplate { name: "No free cars".into(), ..t },
        }),
    );
    assert_eq!(w.training_state.templates[0], before);
    assert_eq!(w.experience.army_experience[0], xp);
}

fn real_fixture() -> Option<(World, u16, DivisionTemplate)> {
    let (mut w, data) = crate::testkit::real_world(WarMode::None)?;
    let owner = data.tag("GER").unwrap();
    w.research.researched[owner as usize].fill(true);
    w.experience.army_experience[owner as usize] = 50_000;
    let mut t = DivisionTemplate { name: "Camelry with motorized recon".into(), support_extra: MOT_RECON, ..Default::default() };
    t.set_layout_cells(&[(0, 0, "camelry"), (0, 1, "cavalry")], &w.st.unit_data).unwrap();
    Some((w, owner, t))
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn super_heavy_support_real_unlock_stats_and_named_chassis_supply() {
    let Some((mut w, data)) = crate::testkit::real_world(WarMode::None) else { return };
    let unit = w.st.unit_data.get("super_heavy_armor").unwrap();
    assert!(unit.is_support && !unit.special_forces && !unit.can_be_parachuted);
    assert_eq!(unit.group, "support");
    assert_eq!(unit.need.len(), 1);
    assert_eq!(unit.need["super_heavy_tank_chassis"], 20);
    assert_eq!((unit.manpower, unit.training_time, unit.max_organisation, unit.max_strength), (500, 180, 10.0, 2.0));
    assert!((unit.supply_consumption - 0.4).abs() < 1e-6);
    assert!((unit.suppression - 2.5).abs() < 1e-6);
    assert!((unit.terrain_attack["forest"] + 0.25).abs() < 1e-6);
    assert!((unit.terrain_movement["forest"] + 0.30).abs() < 1e-6);
    assert!((unit.terrain_attack["amphibious"] + 0.60).abs() < 1e-6);
    assert_eq!(equipment_slot("super_heavy_tank_chassis"), Some(3));
    assert_eq!(w.st.equipment.archetype_of("super_heavy_tank_chassis_1"), Some("super_heavy_tank_chassis"));

    let owner = data.tag("GER").unwrap();
    let c = owner as usize;
    let unlock = w.st.tech.index("super_heavy_tank_chassis").or_else(|| w.st.tech.index("super_heavy_tank")).unwrap() as usize;
    assert!(w.st.tech.techs[unlock].enables_subunits.contains(&"super_heavy_armor".to_string()));
    let mut t =
        DivisionTemplate { name: "Heavy support".into(), infantry_battalions: 1, support_extra: SUPER_HEAVY_SUPPORT, ..Default::default() };
    let mut plain = t.clone();
    plain.support_extra = 0;
    let units = &w.st.unit_data;
    assert_eq!(t.equipment_costs_from(units)[3], plain.equipment_costs_from(units)[3] + 20);
    assert_eq!(t.manpower_cost_from(units), plain.manpower_cost_from(units) + 500);
    assert_eq!(t.training_days(units), 180);
    assert_eq!(t.armor_needs(units, FULL)["super_heavy_tank_chassis"], 20);
    assert!(t.unit_requirements_error(units).is_none());
    let equipment = |name: &str| {
        if name == "super_heavy_tank_chassis" {
            crate::equipment::Stats { hard_attack: 20.0, armor: 100.0, ..Default::default() }
        } else {
            Default::default()
        }
    };
    let heavy = template_combat(&t, &Default::default(), units, equipment).unwrap();
    let ordinary = template_combat(&plain, &Default::default(), units, equipment).unwrap();
    assert!((heavy.profile.supply - ordinary.profile.supply - 0.4).abs() < 1e-6);
    assert!((heavy.profile.hp - ordinary.profile.hp - 2.0).abs() < 1e-6);
    assert_eq!(heavy.profile.width, ordinary.profile.width);
    assert!(heavy.profile.armor > ordinary.profile.armor);
    assert!((heavy.terrain_movement[1] + 0.3).abs() < 1e-6);
    assert_eq!(heavy.terrain_attack[1], ordinary.terrain_attack[1] - 25);
    assert!((heavy.amphibious_attack - ordinary.amphibious_attack + 0.6).abs() < 1e-6);

    // Keep ordinary infantry unlocked so the new support is the only missing
    // component. The catalog may have more than one superheavy unlock path.
    w.research.researched[c].fill(true);
    for (i, tech) in w.st.tech.techs.iter().enumerate() {
        if tech.enables_subunits.iter().any(|name| name == "super_heavy_armor") {
            w.research.researched[c][i] = false;
        }
    }
    assert!(!w.st.tech.subunit_unlocked(&w.research.researched[c], "super_heavy_armor"));
    assert_eq!(t.newly_locked_subunit(&[], None, &w.st.tech, &w.research.researched[c]), Some("super_heavy_armor"));
    w.research.researched[c][unlock] = true;
    assert!(w.st.tech.subunit_unlocked(&w.research.researched[c], "super_heavy_armor"));
    w.research.researched[c].fill(true);
    // Direct fixture edits bypass the normal research-completion refreshes.
    // Load rebuilds these derived values, so establish the same state before
    // advancing the uninterrupted world and comparing its saved continuation.
    aoww_core::testkit::scenarios::refresh_technology_effects(&mut w, CountryId(owner));
    w.experience.army_experience[c] = 50_000;
    w.pools.manpower[c] = 10_000_000;
    w.training_state.recruit_manual[c] = true;
    let index = w.training_state.templates[c].len() as u8;
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Army(crate::sim::ArmyCommand::CreateTemplate { owner: CountryId(owner), template: t.clone() }),
    );
    assert_eq!(w.training_state.templates[c].len(), index as usize + 1);
    t = w.training_state.templates[c][index as usize].clone();
    assert_eq!(t.support_extra, SUPER_HEAVY_SUPPORT);
    let create = |w: &mut World, kind: &str, name: &str, gun: &str| {
        let text = format!(
            "create_equipment_variant = {{ name = \"{name}\" type = {kind} allow_without_tech = yes modules = {{ main_armament_slot = {gun} }} }}"
        );
        let script = crate::pdx::Script::from_block(&crate::pdx::parse(&text).0, &Default::default());
        crate::script::effect_dispatch::run_effects(w, &script, owner);
        assert!(w.equipment.equipment_designs[c].last().unwrap().plan.complete);
    };
    create(&mut w, "heavy_tank_chassis_1", "Wrong heavy", "tank_small_cannon");
    create(&mut w, "super_heavy_tank_chassis_1", "Support Maus", "tank_super_heavy_cannon");
    crate::sim::equipment_inventory::change_named_stock(
        &mut w,
        CountryId(owner),
        CountryId(owner),
        "heavy_tank_chassis_1",
        "Wrong heavy",
        50,
    )
    .unwrap();
    w.equipment.stockpiles[c][3] += 50; // Anonymous tanks have no chassis family either.
    assert_eq!(draw_training_armor(&mut w, c, index, &Default::default()).0, 0);
    crate::sim::equipment_inventory::change_named_stock(
        &mut w,
        CountryId(owner),
        CountryId(owner),
        "super_heavy_tank_chassis_1",
        "Support Maus",
        20,
    )
    .unwrap();
    let (taken, lots) = draw_training_armor(&mut w, c, index, &Default::default());
    assert_eq!(taken, 20);
    assert!(mixed_armor_ready(&w, &t, &lots));
    let model = *lots.0.keys().next().unwrap();
    assert_eq!(crate::sim::equipment_inventory::equipment_design_any(&w, model).unwrap().plan.equipment, "super_heavy_tank_chassis_1");
    let __cap = w.capital[c].raw();
    let d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(owner), __cap, DivisionKind::Infantry, index);
    w.divisions.push(d);
    crate::sim::equipment_inventory::assign_named_equipment(&mut w, d.id, FULL, lots);
    assert!(crate::sim::unit_fuel::base_fuel::division_base_fuel_hour(&w, &d) > 0.0, "issued superheavy chassis consumes fuel");
    let queued = w.training_state.training[c].len();
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Economy(crate::sim::EconomyCommand::Recruit { owner: CountryId(owner), template: index, count: 1 }),
    );
    assert_eq!(w.training_state.training[c].len(), queued + 1, "the new support identity reaches recruitment");
    assert_eq!(w.equipment.named_inventory.divisions[&d.id].lots.count(model), 20);
    assert!(w.divisions.iter().any(|unit| unit.id == d.id && unit.owner == owner && unit.template_id == index));

    let mut eight = w.clone();
    rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap().install(|| {
        crate::sim::world_day::step_day(&mut w);
    });
    rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap().install(|| {
        crate::sim::world_day::step_day(&mut eight);
    });
    assert!(
        crate::testkit::world_bytes(&w) == crate::testkit::world_bytes(&eight),
        "issued superheavy support must advance identically on 1 and 8 threads"
    );
    assert!(w.divisions.iter().any(|unit| unit.id == d.id && unit.owner == owner && unit.template_id == index));
    assert!(w.equipment.named_inventory.divisions.get(&d.id).is_some_and(|assigned| assigned.lots.count(model) > 0));

    let path = crate::testkit::TempSave::new("superheavy-day");
    crate::sim::save_state::save_to(&w, &path).unwrap();
    let mut resumed = eight.clone();
    resumed.training_state.templates[c][index as usize].support_extra = 0;
    resumed.equipment.named_inventory.divisions.remove(&d.id);
    crate::sim::save_state::load_from(&mut resumed, &path).unwrap();
    assert!(
        crate::testkit::world_bytes(&w) == crate::testkit::world_bytes(&resumed),
        "the saved support template and issued model must be restored"
    );
    rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap().install(|| {
        crate::sim::world_day::step_day(&mut w);
    });
    rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap().install(|| {
        crate::sim::world_day::step_day(&mut resumed);
    });
    assert!(
        crate::testkit::world_bytes(&w) == crate::testkit::world_bytes(&resumed),
        "saved continuation must match two uninterrupted days"
    );
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn army_units_support_limits_conflicts_and_technology_are_atomic() {
    let Some((mut w, owner, mut t)) = real_fixture() else {
        return;
    };
    let c = owner as usize;
    let count = w.training_state.templates[c].len();
    let xp = w.experience.army_experience[c];
    t.recon = true;
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Army(crate::sim::ArmyCommand::CreateTemplate { owner: CountryId(owner), template: t.clone() }),
    );
    assert_eq!(w.training_state.templates[c].len(), count);
    assert_eq!(w.experience.army_experience[c], xp);
    t.recon = false;
    t.support_extra |= 0b1_1111; // six companies
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Army(crate::sim::ArmyCommand::CreateTemplate { owner: CountryId(owner), template: t.clone() }),
    );
    assert_eq!(w.training_state.templates[c].len(), count);
    assert_eq!(w.experience.army_experience[c], xp);
    t.support_extra = MOT_RECON | 0b1111; // five companies
    w.research.researched[c].fill(false);
    assert!(t.newly_locked_subunit(&[], None, &w.st.tech, &w.research.researched[c]).is_some());
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Army(crate::sim::ArmyCommand::CreateTemplate { owner: CountryId(owner), template: t.clone() }),
    );
    assert_eq!(w.training_state.templates[c].len(), count);
    assert_eq!(w.experience.army_experience[c], xp);
    w.research.researched[c].fill(true);
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Army(crate::sim::ArmyCommand::CreateTemplate { owner: CountryId(owner), template: t.clone() }),
    );
    assert_eq!(w.training_state.templates[c].len(), count + 1);
    let before = w.training_state.templates[c][count].clone();
    let after_xp = w.experience.army_experience[c];
    t.recon = true;
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Army(crate::sim::ArmyCommand::UpdateTemplate { owner: CountryId(owner), index: count as u8, template: t }),
    );
    assert_eq!(w.training_state.templates[c][count], before);
    assert_eq!(w.experience.army_experience[c], after_xp);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn army_units_equipment_queries_match_existing_templates_and_new_identities() {
    let Some((mut w, owner, new_units)) = real_fixture() else {
        return;
    };
    let c = owner as usize;
    // Armour gaps are filled only from a real fitting tank model, never anonymous stock.
    let block = crate::pdx::parse(r#"create_equipment_variant = { name = "Fixture light" type = light_tank_chassis_1 allow_without_tech = yes modules = { main_armament_slot = tank_small_cannon } }"#).0;
    crate::script::effect_dispatch::run_effects(&mut w, &crate::pdx::Script::from_block(&block, &Default::default()), owner);
    let units = w.st.unit_data.clone();
    let mut samples = vec![DivisionTemplate::standard_infantry(), new_units];
    for name in
        ["infantry", "cavalry", "light_armor", "mechanized", "mot_anti_tank_brigade", "mot_anti_air_brigade", "motorized_rocket_brigade"]
    {
        let mut t = DivisionTemplate { name: name.into(), ..Default::default() };
        t.set_layout_cells(&[(0, 0, name)], &units).unwrap();
        samples.push(t);
    }
    let archetypes = [
        "infantry_equipment",
        "support_equipment",
        "artillery_equipment",
        "light_tank_chassis",
        "motorized_equipment",
        "anti_tank_equipment",
        "anti_air_equipment",
        "rocket_artillery_equipment",
        "mechanized_equipment",
    ];
    for t in samples {
        let costs = t.equipment_costs_from(&units);
        let kind = t.kind;
        w.training_state.templates[c] = vec![t];
        let __cap = w.capital[c].raw();
        let mut division = aoww_core::testkit::equipment::new_division(&mut w, CountryId(owner), __cap, kind, 0);
        w.divisions = vec![division];
        w.equipment.equipment_deficits.clear();
        w.equipment.named_inventory.divisions.clear();
        w.equipment.stockpiles[c] = [0; KINDS];
        w.equipment.captured[c] = [0; KINDS];
        w.equipment.named_inventory.stock[c].0.clear();
        w.equipment.named_inventory.captured[c].0.clear();
        for (slot, archetype) in archetypes.iter().enumerate() {
            assert!(
                (num_equipment_in_armies_k(&w, owner, archetype) - costs[slot] as f64 / 1000.0).abs() < 1e-9,
                "{}: {archetype}",
                w.training_state.templates[c][0].name
            );
        }
        // Exercise the public loss/reinforcement path with the real definitions
        // for every equipment family, including the original selectable units.
        let losses: [i64; KINDS] = core::array::from_fn(|slot| costs[slot].min(7));
        for (slot, &lost) in losses.iter().enumerate() {
            assert_eq!(lose_division_equipment(&mut w, division.id, slot, lost, None).unwrap(), lost);
        }
        assert_eq!(crate::sim::equipment_readiness::division_equipment_missing(&w, &division), losses);
        for (slot, archetype) in archetypes.iter().enumerate() {
            let expected = (costs[slot] - losses[slot]) as f64 / 1000.0;
            assert!((num_equipment_in_armies_k(&w, owner, archetype) - expected).abs() < 1e-9);
        }
        crate::sim::equipment_readiness::reinforce_equipment_deficits(&mut w);
        assert_eq!(crate::sim::equipment_readiness::division_equipment_missing(&w, &division), losses);
        for (slot, archetype) in archetypes.iter().enumerate() {
            let expected = (costs[slot] - losses[slot]) as f64 / 1000.0;
            assert!((num_equipment_in_armies_k(&w, owner, archetype) - expected).abs() < 1e-9);
        }
        w.equipment.stockpiles[c] = losses;
        if losses[3] > 0 {
            let model = w.equipment.equipment_designs[c].iter().find(|d| d.name == "Fixture light").unwrap().id;
            assert!(
                crate::sim::equipment_refit::model_fits(&w, &w.training_state.templates[c][0], model, 3),
                "{}",
                w.training_state.templates[c][0].name
            );
            w.equipment.stockpiles[c][3] = 0;
            crate::sim::equipment_inventory::change_named_stock(
                &mut w,
                CountryId(owner),
                CountryId(owner),
                "light_tank_chassis_1",
                "Fixture light",
                losses[3],
            )
            .unwrap();
        }
        for _ in 0..100 {
            crate::sim::equipment_readiness::reinforce_equipment_deficits(&mut w);
        }
        assert_eq!(crate::sim::equipment_readiness::division_equipment_missing(&w, &division), [0; KINDS]);
        assert_eq!(w.equipment.stockpiles[c], [0; KINDS]);
        for (slot, archetype) in archetypes.iter().enumerate() {
            assert!((num_equipment_in_armies_k(&w, owner, archetype) - costs[slot] as f64 / 1000.0).abs() < 1e-9);
        }
        division.strength = FULL / 2;
        w.divisions[0] = division;
        for (slot, archetype) in archetypes.iter().enumerate() {
            assert!((num_equipment_in_armies_k(&w, owner, archetype) - costs[slot] as f64 / 2000.0).abs() < 1e-9);
        }
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn army_units_equipment_queries_real_oob_keep_other_countries_unchanged_on_loss() {
    let Some((mut w, data)) = crate::testkit::real_world(WarMode::None) else {
        return;
    };
    let owner = data.tag("GER").unwrap();
    let other = data.tag("FRA").unwrap();
    let c = owner as usize;
    // Preserve an actual imported GER division and the entire imported FRA army.
    let d =
        *w.divisions.iter().find(|d| d.owner == owner && crate::sim::equipment_readiness::division_equipment_held(&w, d)[0] >= 10).unwrap();
    w.divisions.retain(|candidate| candidate.id == d.id || candidate.owner == other);
    assert!(w.divisions.iter().any(|candidate| candidate.owner == other));
    assert_eq!(crate::sim::equipment_readiness::division_equipment_missing(&w, &d), [0; KINDS]);
    assert!(w.equipment.equipment_deficits.is_empty(), "initial OOB must have no equipment deficit to replenish in either country");
    let before = num_equipment_in_armies_k(&w, owner, "infantry_equipment");
    let other_before = num_equipment_in_armies_k(&w, other, "infantry_equipment");
    assert!(before >= 0.010);
    assert!(other_before > 0.0);
    w.equipment.stockpiles[c] = [0; KINDS];
    w.equipment.captured[c] = [0; KINDS];
    w.equipment.named_inventory.stock[c].0.clear();
    w.equipment.named_inventory.captured[c].0.clear();
    assert_eq!(lose_division_equipment(&mut w, d.id, 0, 10, None).unwrap(), 10);
    assert!((num_equipment_in_armies_k(&w, owner, "infantry_equipment") - (before - 0.010)).abs() < 1e-9);
    assert_eq!(num_equipment_in_armies_k(&w, other, "infantry_equipment"), other_before);
    crate::sim::equipment_readiness::reinforce_equipment_deficits(&mut w);
    assert_eq!(crate::sim::equipment_readiness::division_equipment_missing(&w, &d)[0], 10);
    assert!((num_equipment_in_armies_k(&w, owner, "infantry_equipment") - (before - 0.010)).abs() < 1e-9);
    w.equipment.stockpiles[c][0] = 10;
    for _ in 0..100 {
        crate::sim::equipment_readiness::reinforce_equipment_deficits(&mut w);
    }
    assert_eq!(crate::sim::equipment_readiness::division_equipment_missing(&w, &d)[0], 0);
    assert_eq!(w.equipment.stockpiles[c][0], 0);
    assert!((num_equipment_in_armies_k(&w, owner, "infantry_equipment") - before).abs() < 1e-9);
    assert_eq!(num_equipment_in_armies_k(&w, other, "infantry_equipment"), other_before);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn army_units_recruitment_shortage_replenishment_and_world_save_preserve_costs() {
    let Some((mut w, owner, t)) = real_fixture() else {
        return;
    };
    let c = owner as usize;
    let needs = t.equipment_costs_from(&w.st.unit_data);
    let manpower_cost = t.manpower_cost_from(&w.st.unit_data);
    let template = w.training_state.templates[c].len() as u8;
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Army(crate::sim::ArmyCommand::CreateTemplate { owner: CountryId(owner), template: t }),
    );
    w.pools.manpower[c] = 1_000_000;
    w.equipment.stockpiles[c] = needs;
    w.equipment.stockpiles[c][4] = 0;
    w.equipment.captured[c] = [0; KINDS];
    w.equipment.named_inventory.stock[c].0.clear();
    w.equipment.named_inventory.captured[c].0.clear();
    let before_stock = w.equipment.stockpiles[c];
    let before_men = w.pools.manpower[c];
    let guns_before = num_equipment_in_armies_k(&w, owner, "infantry_equipment");
    let trucks_before = num_equipment_in_armies_k(&w, owner, "motorized_equipment");
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Economy(crate::sim::EconomyCommand::Recruit { owner: CountryId(owner), template, count: 1 }),
    );
    let st = w.st.clone();
    let mut spare = vec![100_000; w.controller.len()];
    w.pools.manpower[c] = manpower_cost - 1;
    train_queued_divisions(&mut w, &st, &mut spare);
    assert!(!w.training_state.training[c].last().unwrap().started, "insufficient manpower cannot allocate a run");
    assert_eq!(w.equipment.stockpiles[c], before_stock);
    assert_eq!(w.pools.manpower[c], manpower_cost - 1);
    w.pools.manpower[c] = before_men;
    w.training_state.training[c].last_mut().unwrap().days_left = 1;
    train_queued_divisions(&mut w, &st, &mut spare);
    assert!(w.training_state.training[c].last().unwrap().started);
    assert_eq!(w.training_state.training[c].last().unwrap().equipment[4], 0);
    assert!(
        !w.divisions.iter().any(|d| d.owner == owner && d.template_id == template),
        "missing trucks prevent deployment even after training finishes"
    );
    assert_eq!(w.equipment.stockpiles[c], [0; KINDS]);
    assert_eq!(w.pools.manpower[c], before_men - manpower_cost);
    w.equipment.stockpiles[c][4] = needs[4];
    train_queued_divisions(&mut w, &st, &mut spare);
    assert_eq!(w.equipment.stockpiles[c], [0; KINDS]);
    assert_eq!(w.pools.manpower[c], before_men - manpower_cost);
    let d = *w.divisions.iter().find(|d| d.owner == owner && d.template_id == template).unwrap();
    assert_eq!(d.kind, DivisionKind::Cavalry);
    assert_eq!(crate::sim::equipment_readiness::division_equipment_required(&w, &d), needs);
    assert!((num_equipment_in_armies_k(&w, owner, "infantry_equipment") - guns_before - 0.310).abs() < 1e-8);
    assert!((num_equipment_in_armies_k(&w, owner, "motorized_equipment") - trucks_before - 0.020).abs() < 1e-8);
    assert_eq!(lose_division_equipment(&mut w, d.id, 4, 20, None).unwrap(), 20);
    crate::sim::equipment_readiness::reinforce_equipment_deficits(&mut w);
    assert_eq!(crate::sim::equipment_readiness::division_equipment_missing(&w, &d)[4], 20);
    assert!((num_equipment_in_armies_k(&w, owner, "motorized_equipment") - trucks_before).abs() < 1e-8);
    assert!((num_equipment_in_armies_k(&w, owner, "infantry_equipment") - guns_before - 0.310).abs() < 1e-8);
    w.equipment.stockpiles[c][4] = 20;
    for _ in 0..100 {
        crate::sim::equipment_readiness::reinforce_equipment_deficits(&mut w);
    }
    assert_eq!(crate::sim::equipment_readiness::division_equipment_missing(&w, &d)[4], 0);
    assert_eq!(w.equipment.stockpiles[c][4], 0);
    assert!((num_equipment_in_armies_k(&w, owner, "motorized_equipment") - trucks_before - 0.020).abs() < 1e-8);
    assert!((num_equipment_in_armies_k(&w, owner, "infantry_equipment") - guns_before - 0.310).abs() < 1e-8);
    assert_eq!(w.pools.manpower[c], before_men - manpower_cost);
    let path = crate::testkit::TempSave::new("army");
    crate::sim::save_state::save_to(&w, &path).unwrap();
    let saved_bytes = std::fs::read(&path).unwrap();
    let mut broken = w.clone();
    broken.training_state.templates[c][template as usize].support_extra |= 1 << 15;
    let before_broken = crate::sim::world_day::checksum(&broken);
    assert!(crate::sim::save_state::save_to(&broken, &path).is_err());
    assert_eq!(crate::sim::world_day::checksum(&broken), before_broken);
    assert_eq!(std::fs::read(&path).unwrap(), saved_bytes, "failed save must preserve the existing file");
    let name = w.training_state.templates[c][template as usize].name.as_bytes();
    let offset = saved_bytes.windows(name.len()).position(|bytes| bytes == name).unwrap() + name.len() + 1 + 5 + 3 + 2;
    let mut corrupt = saved_bytes;
    corrupt[offset + 1] |= 0x80;
    std::fs::write(&path, crate::save::reseal(corrupt)).unwrap();
    let before_load = crate::sim::world_day::checksum(&w);
    assert!(crate::sim::save_state::load_from(&mut w, &path).is_err());
    assert_eq!(crate::sim::world_day::checksum(&w), before_load, "failed load must preserve the live world");
    crate::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = w.clone();
    loaded.training_state.templates[c][template as usize].support_extra = 0;
    crate::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(loaded.training_state.templates[c][template as usize], w.training_state.templates[c][template as usize]);
    assert_eq!(crate::sim::equipment_readiness::division_equipment_required(&loaded, &d), needs);
    assert_eq!(crate::sim::world_day::checksum(&loaded), crate::sim::world_day::checksum(&w));
}
