use aoww_core::sim::CountryId;
use aoww_core::sim::Division;
use aoww_core::sim::DivisionKind;
use aoww_core::sim::DivisionTemplate;
use aoww_core::sim::EquipmentType;
use aoww_core::sim::FULL;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::sim::equipment_bonuses::equipment_reward_snapshot;
use aoww_core::sim::equipment_designs;
use aoww_core::sim::equipment_inventory;
use aoww_core::sim::equipment_readiness::division_equipment_missing_of;
use aoww_core::sim::equipment_slot;
use aoww_core::sim::licenses::enabled_equipment;
use aoww_core::sim::template_of;
use aoww_core::testkit::logistics::division_base_fuel_hour_with_representatives;
use aoww_core::testkit::steps::cancel_license;
use aoww_sim_land::support_companies::support_of;
use aoww_sim_land::unit_fuel::ratios::unit_fuel_ratio;
use aoww_sim_land::unit_fuel::{FuelModelKey, FuelRepresentatives, UnitFuelBuffer};
use std::collections::BTreeMap;
use std::sync::Arc;

const CATALOG: &str = r#"equipments = {
    motorized_equipment = { is_archetype = yes build_cost_ic = 1 fuel_consumption = 0.5 }
    motorized_equipment_1 = { archetype = motorized_equipment parent = motorized_equipment year = 1930 fuel_consumption = 1 }
    motorized_equipment_2 = { archetype = motorized_equipment parent = motorized_equipment year = 1935 fuel_consumption = 2 }
    motorized_equipment_3 = { archetype = motorized_equipment parent = motorized_equipment year = 1935 fuel_consumption = 3 }
    support_equipment = { is_archetype = yes build_cost_ic = 1 fuel_consumption = 0.25 }
    support_equipment_1 = { archetype = support_equipment parent = support_equipment year = 1930 }
    light_tank_chassis = { is_archetype = yes build_cost_ic = 1 fuel_consumption = 4 }
    light_tank_chassis_1 = { archetype = light_tank_chassis parent = light_tank_chassis year = 1930 }
    medium_tank_chassis = { is_archetype = yes build_cost_ic = 1 fuel_consumption = 10 }
    medium_tank_chassis_1 = { archetype = medium_tank_chassis parent = medium_tank_chassis year = 1930 }
}"#;

fn catalog(text: &str) -> aoww_core::equipment::EquipmentData {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = loop {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("aoww-representative-catalog-{}-{n}", std::process::id()));
        match std::fs::create_dir(&dir) {
            Ok(()) => break dir,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => panic!("create representative catalog: {error}"),
        }
    };
    let file = dir.join("equipment.txt");
    std::fs::write(&file, text).unwrap();
    let data = aoww_core::equipment::load(&dir).unwrap();
    std::fs::remove_file(file).unwrap();
    std::fs::remove_dir(dir).unwrap();
    data
}

fn world() -> World {
    let mut data = aoww_core::testkit::grid_data(9, 3, &["AAA", "BBB", "CCC"], 0, 0);
    data.equipment = catalog(CATALOG);
    data.defines.supply_routing.army_fuel_cost_mult = 1.0;
    data.defines.supply_routing.fuel_penalty_start_ratio = 1.0;
    data.unit_data = Default::default();
    for (name, needs, mult) in [
        ("motorized", vec![("motorized_equipment", 3)], 1.0),
        ("engineer", vec![("motorized_equipment", 1), ("motorized_ghost", 2), ("support_equipment", 2)], 0.5),
        ("light_armor", vec![("light_tank_chassis", 60)], 1.0),
        ("medium_armor", vec![("medium_tank_chassis", 50)], 1.0),
    ] {
        data.unit_data.sub_units.insert(
            name.into(),
            aoww_core::units_data::SubUnit {
                name: name.into(),
                group: "infantry".into(),
                need: needs.into_iter().map(|(n, q)| (n.into(), q)).collect(),
                own_equipment_fuel_consumption_mult: mult,
                ..Default::default()
            },
        );
    }
    // Install the complete catalog before World construction; indexed matrices
    // get their natural dimensions and no fixture manually resizes research.
    data.tech = aoww_core::tech::TechData {
        techs: vec![
            aoww_core::tech::Technology {
                id: "latest".into(),
                enables: vec!["motorized_equipment_2".into(), "motorized_equipment_3".into()],
                ..Default::default()
            },
            aoww_core::tech::Technology { id: "middle".into(), enables: vec!["motorized_equipment_2".into()], ..Default::default() },
        ],
        id_to_index: std::collections::HashMap::from([("latest".into(), 0), ("middle".into(), 1)]),
    };
    let map = Arc::new(aoww_core::testkit::grid_map(9, 3, 0));
    let mut w = aoww_core::sim::new_world(map, &data, WarMode::None, 1.0);
    assert!(w.alive.iter().take(3).all(|&alive| alive));
    w.divisions.clear();
    w.equipment.named_inventory.divisions.clear();
    w.equipment.equipment_deficits.clear();
    w.logistics.unit_fuel_buffers.clear();
    w.commerce.equipment_market.licenses.clear();
    w.research.researched[0][0] = true;
    w.research.researched[1][1] = true;
    for owner in 0..3u16 {
        aoww_core::testkit::refresh_fixture_technology_totals(&mut w, owner);
        w.training_state.templates[owner as usize] =
            vec![DivisionTemplate { motorized_battalions: 2, engineer: true, kind: DivisionKind::Motorized, ..Default::default() }];
        aoww_core::testkit::equipment::refresh_template_combat_of(&mut w, CountryId(owner));
        for _ in 0..3 {
            let __cap = w.capital[owner as usize].raw();
            let d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(owner), __cap, DivisionKind::Motorized, 0);
            w.divisions.push(d);
        }
    }
    w
}

fn assert_bases<'a>(w: &'a World) -> FuelRepresentatives<'a> {
    let mut representatives = FuelRepresentatives::new();
    let mut models = std::collections::HashMap::new();
    let mut enabled = BTreeMap::new();
    let mut old_models = BTreeMap::new();
    let mut old_enabled = BTreeMap::new();
    let before = (w.logistics.unit_fuel_buffers.clone(), w.pools.fuel.clone(), w.air.fuel_carry.clone());
    for d in &w.divisions {
        let expected = legacy_base(w, d, &mut old_models, &mut old_enabled);
        let actual = division_base_fuel_hour_with_representatives(w, d, &mut models, &mut enabled, Some(&mut representatives));
        assert_eq!(actual.to_bits(), expected.to_bits(), "division {} full fuel bits", d.id);
        assert_eq!(
            aoww_core::sim::unit_fuel::base_fuel::division_base_fuel_hour(w, d).to_bits(),
            expected.to_bits(),
            "original public facade remains uncached"
        );
    }
    assert_eq!(
        models.keys().copied().collect::<std::collections::BTreeSet<_>>(),
        old_models.keys().copied().collect::<std::collections::BTreeSet<_>>(),
        "raw model identity/order unchanged"
    );
    #[expect(clippy::iter_over_hash_type, reason = "compares every key; order does not matter")]
    for (key, value) in &models {
        assert_eq!(value.to_bits(), old_models[key].to_bits(), "raw model {key:?}");
    }
    assert_eq!(enabled, old_enabled);
    assert_eq!((w.logistics.unit_fuel_buffers.clone(), w.pools.fuel.clone(), w.air.fuel_carry.clone()), before);
    representatives
}

fn legacy_ratios(w: &World) -> Vec<(u32, u16)> {
    let mut models = BTreeMap::new();
    let mut enabled = BTreeMap::new();
    let mut rows: Vec<_> = w
        .divisions
        .iter()
        .filter(|d| d.strength > 0)
        .map(|d| {
            let key = (0, d.owner, d.id);
            let known =
                w.logistics.unit_fuel_buffers.binary_search_by_key(&key, |b| (b.branch, aoww_types::CountryId(b.owner), b.id)).is_ok();
            (
                d.id,
                if known {
                    unit_fuel_ratio(w, 0, d.owner, d.id)
                } else if legacy_base(w, d, &mut models, &mut enabled) > 0.0 {
                    0
                } else {
                    1000
                },
            )
        })
        .collect();
    rows.sort_unstable();
    rows
}

#[test]
fn division_representatives_preserve_owner_selection_ties_and_new_invocations() {
    let mut w = world();
    {
        let representatives = assert_bases(&w);
        for (owner, selected, expected) in
            [(0, "motorized_equipment_3", 7.625f64), (1, "motorized_equipment_2", 5.125), (2, "motorized_equipment_1", 2.625)]
        {
            assert_eq!(representatives[&(owner, "motorized_equipment")], selected, "enabled max(year,name), else oldest");
            assert_eq!(
                representatives[&(owner, "motorized_ghost")],
                "motorized_ghost",
                "same-slot fallback cannot alias the truck representative"
            );
            assert_eq!(representatives[&(owner, "support_equipment")], "support_equipment_1", "support selects a real costed variant");
            let d = w.divisions.iter().find(|d| d.owner == owner).unwrap();
            assert_eq!(aoww_core::sim::unit_fuel::base_fuel::division_base_fuel_hour(&w, d).to_bits(), expected.to_bits());
        }
        assert_eq!(representatives.len(), 9, "only three reached archetypes for each of three owners are retained");
    }
    assert!(aoww_core::testkit::steps::create_license(&mut w, 0, 2, "motorized_equipment_2", 0.0));
    {
        let representatives = assert_bases(&w);
        assert_eq!(representatives[&(2, "motorized_equipment")], "motorized_equipment_2");
    }
    assert!(cancel_license(&mut w, 0, 2, "motorized_equipment_2"));
    w.research.researched[0][0] = false;
    w.research.researched[0][1] = true;
    aoww_core::testkit::refresh_fixture_technology_totals(&mut w, 0);
    {
        let representatives = assert_bases(&w);
        assert_eq!(representatives[&(0, "motorized_equipment")], "motorized_equipment_2");
        assert_eq!(representatives[&(2, "motorized_equipment")], "motorized_equipment_1");
    }
    let before = aoww_core::sim::unit_fuel::base_fuel::division_base_fuel_hour(&w, &w.divisions[0]);
    *Arc::make_mut(&mut Arc::make_mut(&mut w.st).equipment) =
        catalog(&CATALOG.replace("year = 1935 fuel_consumption = 2", "year = 1935 fuel_consumption = 7"));
    assert_bases(&w);
    assert_ne!(
        aoww_core::sim::unit_fuel::base_fuel::division_base_fuel_hour(&w, &w.divisions[0]).to_bits(),
        before.to_bits(),
        "next invocation reads the current catalog allocation/content"
    );
}

#[test]
fn division_representatives_preserve_mixed_named_fuel_and_nonfinite_bits() {
    let mut w = world();
    let mut t = DivisionTemplate::default();
    t.replace_layout_cells(&[(0, 0, "light_armor"), (0, 1, "medium_armor")], &w.st.unit_data).unwrap();
    assert!(t.mixed_armor());
    w.training_state.templates[0] = vec![t];
    aoww_core::testkit::equipment::refresh_template_combat_of(&mut w, CountryId(0));
    let __cap = w.capital[0].raw();
    let mut d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(0), __cap, DivisionKind::Armor, 0);
    d.strength = FULL;
    w.divisions.clear();
    let id = d.id;
    w.divisions.push(d);
    let mut ids = Vec::new();
    for (model, bonus) in [("light_tank_chassis_1", -0.5), ("medium_tank_chassis_1", 0.0)] {
        let id = w.equipment.next_design_id;
        w.equipment.next_design_id += 1;
        ids.push(id);
        let plan = w.st.equipment.resolve_design(model, None, &BTreeMap::new(), &BTreeMap::new()).unwrap();
        w.equipment.equipment_designs[0].push(equipment_designs::EquipmentDesign {
            id,
            version: 1,
            ready: true,
            kind: Some(EquipmentType::Tanks),
            plan,
            mio_equipment_bonus: BTreeMap::from([("fuel_consumption".into(), bonus)]),
            ..Default::default()
        });
    }
    w.equipment.named_inventory.divisions.insert(
        id,
        equipment_inventory::AssignedEquipment {
            division: id,
            strength: FULL,
            lots: equipment_inventory::EquipmentLots(BTreeMap::from([(ids[0], 60), (ids[1], 50)]), Default::default(), Default::default()),
        },
    );
    for (medium, keep_light, expected) in [(50, true, 12.0f64), (25, true, 7.0), (25, false, 5.0)] {
        let lots = &mut w.equipment.named_inventory.divisions.get_mut(&id).unwrap().lots.0;
        lots.insert(ids[1], medium);
        if !keep_light {
            lots.remove(&ids[0]);
        }
        assert_bases(&w);
        assert_eq!(
            aoww_core::sim::unit_fuel::base_fuel::division_base_fuel_hour(&w, &w.divisions[0]).to_bits(),
            expected.to_bits(),
            "each physical chassis keeps its frozen fuel share"
        );
    }
    for value in [-0.0, f32::INFINITY, f32::NEG_INFINITY, f32::from_bits(0x7fc0_1234)] {
        Arc::make_mut(&mut Arc::make_mut(&mut w.st).unit_data)
            .sub_units
            .get_mut("light_armor")
            .unwrap()
            .own_equipment_fuel_consumption_mult = value;
        assert_bases(&w); // Robustness only: these nonfinite catalogs are not claimed valid save inputs.
    }
}

#[test]
fn division_representative_ratios_preserve_known_buffers_and_lazy_gates() {
    let mut w = world();
    let known = w.divisions[0];
    w.logistics.unit_fuel_buffers = vec![UnitFuelBuffer {
        branch: 0,
        owner: known.owner.raw(),
        id: known.id,
        capacity_micro: 1000,
        stored_micro: 250,
        transferred_micro: 250,
        ..Default::default()
    }];
    w.divisions[1].template_id = u8::MAX;
    w.divisions[2].strength = 0;
    w.divisions[3].strength = -1;
    w.divisions[4].strength = FULL / 2;
    w.divisions.reverse();
    assert_eq!(aoww_core::testkit::logistics::division_fuel_ratios(&w), legacy_ratios(&w));
    assert_eq!(aoww_core::testkit::logistics::division_fuel_ratios(&w).iter().find(|(id, _)| *id == known.id).unwrap().1, 250);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).unit_data).sub_units.get_mut("motorized").unwrap().own_equipment_fuel_consumption_mult =
        f32::NAN;
    assert_eq!(
        aoww_core::testkit::logistics::division_fuel_ratios(&w),
        legacy_ratios(&w),
        "known buffers stay before base evaluation, unknown NaN keeps >0 predicate"
    );
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).unit_data).sub_units.clear();
    assert!(assert_bases(&w).is_empty(), "empty-unit fallback does not prepare representatives");
    assert_eq!(aoww_core::testkit::logistics::division_fuel_ratios(&w), legacy_ratios(&w));
    *Arc::make_mut(&mut Arc::make_mut(&mut w.st).equipment) = Default::default();
    assert!(assert_bases(&w).is_empty());
    assert_eq!(aoww_core::testkit::logistics::division_fuel_ratios(&w), legacy_ratios(&w));
}

// Independent pre-change body: no representative cache or new helper call.
fn legacy_base<'a>(
    w: &'a World,
    d: &Division,
    models: &mut BTreeMap<FuelModelKey<'a>, f64>,
    enabled_by_owner: &mut BTreeMap<u16, std::collections::HashSet<&'a str>>,
) -> f64 {
    let rules = &w.st.defines.supply_routing;
    let support = (1.0 + (support_of(w, d).fuel as f64 * 1e6).round() / 1e6).max(0.0);
    if w.st.unit_data.sub_units.is_empty() || w.st.equipment.is_empty() {
        let daily = match d.kind {
            DivisionKind::Armor => w.st.defines.fuel_armor_war,
            DivisionKind::Motorized => w.st.defines.fuel_motorized_war,
            _ => 0,
        };
        return daily.max(0) as f64 / 24.0 * support * d.strength.max(0) as f64 / FULL as f64;
    }
    let Some(template) = template_of(&w.training_state.templates, d) else {
        return 0.0;
    };
    // Research/licenses are immutable throughout one evaluation batch.
    // Build the enabled model set once per owner, not once per division.
    let enabled = enabled_by_owner.entry(d.owner.raw()).or_insert_with(|| enabled_equipment(w, d.owner.index()));
    let required = aoww_core::sim::equipment_readiness::division_equipment_required(w, d);
    let missing = division_equipment_missing_of(w, d, &required);
    let armor = template.armor_needs(&w.st.unit_data, d.strength);
    let mut archetype_need = BTreeMap::<&str, i64>::new();
    for (name, n) in template.sub_units().into_iter().filter(|&(_, n)| n > 0) {
        if let Some(unit) = w.st.unit_data.get(name) {
            for (kind, &quantity) in &unit.need {
                *archetype_need.entry(kind.as_str()).or_default() += quantity.max(0) as i64 * n as i64;
            }
        }
    }
    for need in archetype_need.values_mut() {
        *need = *need * d.strength.max(0) as i64 / FULL as i64;
    }
    for (family, &need) in &armor {
        archetype_need.insert(family.as_str(), need);
    }
    let mut hourly = 0.0;
    for (name, n) in template.sub_units().into_iter().filter(|&(_, n)| n > 0) {
        let Some(unit) = w.st.unit_data.get(name) else {
            continue;
        };
        for (archetype, &quantity) in &unit.need {
            if quantity <= 0 {
                continue;
            }
            let Some(slot) = equipment_slot(archetype) else {
                continue;
            };
            if required[slot] <= 0 {
                continue;
            }
            let representative = w.st.equipment.best_enabled_model(archetype, enabled);
            let base = *models.entry(FuelModelKey::Anonymous(d.owner.raw(), representative)).or_insert_with(|| {
                let raw =
                    w.st.equipment
                        .resolve_design(representative, None, &Default::default(), &Default::default())
                        .ok()
                        .and_then(|p| p.stats.get("fuel_consumption").copied())
                        .unwrap_or(0.0)
                        .max(0.0);
                raw * (1.0 + equipment_reward_snapshot(w, d.owner, representative, &[], None, true).bonus("fuel_consumption")).max(0.0)
            });
            let family_need = archetype_need.get(archetype.as_str()).copied().unwrap_or(0);
            if family_need <= 0 {
                continue;
            }
            let readiness = if slot == 3 && template.mixed_armor() {
                let held = w.equipment.named_inventory.divisions.get(&d.id).map_or(0, |issued| {
                    issued
                        .lots
                        .0
                        .iter()
                        .filter(|(id, _)| {
                            aoww_core::sim::equipment_inventory::equipment_design_any(w, **id)
                                .is_some_and(|v| w.st.equipment.archetype_of(&v.plan.equipment) == Some(archetype.as_str()))
                        })
                        .map(|(_, n)| *n)
                        .sum::<i64>()
                });
                (held.max(0) as f64 / family_need as f64).min(1.0)
            } else {
                (required[slot] - missing[slot]).max(0) as f64 / required[slot] as f64
            };
            let mut named = 0.0;
            let mut named_share = 0.0;
            if let Some(issued) = w.equipment.named_inventory.divisions.get(&d.id) {
                for (&id, &count) in &issued.lots.0 {
                    let Some(design) = aoww_core::sim::equipment_inventory::equipment_design_any(w, id)
                        .filter(|v| w.st.equipment.archetype_of(&v.plan.equipment) == Some(archetype.as_str()))
                    else {
                        continue;
                    };
                    let share = (count.max(0) as f64 / family_need as f64).min((readiness - named_share).max(0.0));
                    let fuel = *models.entry(FuelModelKey::Named(d.owner.raw(), id)).or_insert_with(|| {
                        aoww_core::sim::equipment_bonuses::equipment_model_stat(w, d.owner, design, "fuel_consumption")
                            .unwrap_or(0.0)
                            .max(0.0)
                    });
                    named += fuel * share;
                    named_share += share;
                }
            }
            hourly += (base * (readiness - named_share).max(0.0) + named) * n as f64 * unit.own_equipment_fuel_consumption_mult as f64;
        }
    }
    hourly * rules.army_fuel_cost_mult as f64 * support * d.strength.max(0) as f64 / FULL as f64
}
