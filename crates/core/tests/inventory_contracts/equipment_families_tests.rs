use aoww_core::save::Bin;
use aoww_core::sim::CountryId;
use aoww_core::sim::equipment_readiness::lose_division_equipment;
use aoww_core::sim::equipment_refit::draw_template_equipment;
use aoww_core::sim::equipment_refit::template_equipment_available;
use aoww_core::sim::licenses::enabled_equipment;
use aoww_core::sim::{BASIC_KINDS, DivisionKind, DivisionTemplate, EquipmentType, FULL, ProductionLine, Training, WarMode, World};
use aoww_core::testkit::equipment::division_combat;
use aoww_core::testkit::equipment::num_equipment_in_armies_k;
use aoww_core::testkit::scenarios::refresh_template_combat;
use aoww_sim_economy::equipment_families::family_production_shares;
use aoww_sim_economy::equipment_families::{EquipmentFamily, kit_from_first_nine};
use aoww_sim_economy::equipment_slot;

#[test]
fn family_slots_do_not_collide_with_legacy_aircraft_or_train_ids() {
    assert_eq!(EquipmentType::Fighter as u8, 5);
    assert_eq!(EquipmentType::Train as u8, 7);
    assert_eq!(EquipmentType::Transport as u8, 9);
    for (slot, kind) in EquipmentType::LAND.into_iter().enumerate() {
        assert_eq!(kind.kit_slot(), Some(slot));
        assert_eq!(EquipmentType::from_u8(kind as u8), Some(kind));
    }
    assert_eq!(EquipmentType::Fighter.kit_slot(), None);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn specialist_guns_cannot_be_replaced_by_ordinary_artillery() {
    let Some(mut w) = world() else { return };
    let c = w.st.tags.iter().position(|tag| tag == "GER").unwrap();
    w.training_state.templates[c][0].support_extra |= 1;
    let costs = w.training_state.templates[c][0].equipment_costs_from(&w.st.unit_data);
    assert!(costs[5] > 0);
    w.equipment.stockpiles[c].fill(0);
    w.equipment.stockpiles[c][2] = 1_000_000;
    assert_eq!(template_equipment_available(&w, c, 0, 5, false), 0);
    let (taken, _) = draw_template_equipment(&mut w, c, 0, 5, costs[5], false);
    assert_eq!(taken, 0);
    assert_eq!(w.equipment.stockpiles[c][2], 1_000_000);
    refresh_template_combat(&mut w);
    let __cap = w.capital[c].raw();
    let d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(c as u16), __cap, DivisionKind::Infantry, 0);
    let id = d.id;
    w.divisions.push(d);
    let before = division_combat(&w, w.divisions.last().unwrap()).unwrap();
    let counted_before = num_equipment_in_armies_k(&w, c as u16, "anti_tank_equipment");
    assert!(counted_before > 0.0);
    lose_division_equipment(&mut w, id, 5, i64::MAX, None).unwrap();
    let counted_after = num_equipment_in_armies_k(&w, c as u16, "anti_tank_equipment");
    assert!((counted_before - counted_after - costs[5] as f64 / 1000.0).abs() < 1e-9);
    let after = division_combat(&w, w.divisions.last().unwrap()).unwrap();
    assert!(after.profile.hard_attack < before.profile.hard_attack, "missing anti-tank guns lower battle strength");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn production_and_script_rewards_use_each_family_stockpile() {
    let Some(mut w) = world() else { return };
    let c = w.st.tags.iter().position(|tag| tag == "GER").unwrap();
    w.equipment.stockpiles[c].fill(0);
    w.production.production_lines[c].clear();
    w.state_grid.state_eff.fill(FULL);
    w.research.researched[c].fill(true);
    for module in ["lc_heavy_naval_guns", "lc_medium_naval_guns"] {
        assert!(w.st.equipment.design_modules("lc_").iter().any(|(name, _)| name == module), "native LC module {module} is loaded");
    }
    let mut native_lines = Vec::new();
    for kind in EquipmentType::LAND.into_iter().skip(BASIC_KINDS) {
        let script = aoww_core::pdx::Script::from_block(
            &aoww_core::pdx::parse(&format!("add_equipment_to_stockpile = {{ type = {} amount = 20 }}", kind.id())).0,
            &Default::default(),
        );
        aoww_core::script::effect_dispatch::run_effects(&mut w, &script, c as u16);
        assert_eq!(w.equipment.stockpiles[c][kind.kit_slot().unwrap()], 20);
        let design_id = if kind.requires_native_land_model() {
            // The modular LC guns fit the numbered NSB chassis, rather
            // than its same-archetype fixed non-designer equipment variant.
            let model = if kind == EquipmentType::LandCruiser {
                "land_cruiser_chassis_1".to_owned()
            } else {
                w.st.equipment.best_enabled_model(kind.archetype(), &enabled_equipment(&w, c)).to_owned()
            };
            let modules = if kind == EquipmentType::LandCruiser {
                "modules = { lc_main_armament_slot = lc_heavy_naval_guns lc_secondary_armament_slot = lc_medium_naval_guns }"
            } else {
                ""
            };
            let changes = if kind == EquipmentType::LandCruiser {
                std::collections::BTreeMap::from([
                    ("lc_main_armament_slot".to_owned(), "lc_heavy_naval_guns".to_owned()),
                    ("lc_secondary_armament_slot".to_owned(), "lc_medium_naval_guns".to_owned()),
                ])
            } else {
                Default::default()
            };
            let plan =
                w.st.equipment
                    .resolve_design(&model, None, &changes, &Default::default())
                    .unwrap_or_else(|e| panic!("native {} model {model}: {e}", kind.id()));
            assert!(plan.complete && plan.ic_cost > 0, "native {} model {model} has a complete physical production plan", kind.id());
            let text = format!(
                "create_equipment_variant = {{ name = \"Family {}\" type = {model} allow_without_tech = yes {modules} }}",
                kind.id()
            );
            let script = aoww_core::pdx::Script::from_block(&aoww_core::pdx::parse(&text).0, &Default::default());
            aoww_core::script::effect_dispatch::run_effects(&mut w, &script, c as u16);
            let design = w.equipment.equipment_designs[c]
                .iter()
                .find(|d| d.name == format!("Family {}", kind.id()))
                .unwrap_or_else(|| panic!("native {} model {model} is granted", kind.id()));
            assert_eq!(design.kind, Some(kind));
            assert!(design.plan.complete && design.plan.ic_cost > 0);
            design.id
        } else {
            0
        };
        let line = ProductionLine {
            id: w.production.next_line_id,
            equipment_type: kind,
            design_id,
            factories: 1,
            efficiency: 1000,
            ..Default::default()
        };
        if design_id != 0 {
            assert!(aoww_core::sim::equipment_designs::production_line_technology_ready(&w, aoww_types::CountryId(c as u16), &line));
            native_lines.push((line.id, kind, design_id, aoww_core::sim::equipment_designs::line_profile(&w, c, &line).0));
            assert_eq!(line.progress, 0, "native output starts with no invested IC");
        }
        w.production.production_lines[c].push(line);
        w.production.next_line_id += 1;
    }
    aoww_core::testkit::scenarios::production(&mut w);
    let (lc_line, _, lc_model, lc_cost) = *native_lines.iter().find(|row| row.1 == EquipmentType::LandCruiser).unwrap();
    let progress = w.production.production_lines[c].iter().find(|line| line.id == lc_line).unwrap().progress;
    assert!(progress > 0 && progress < lc_cost, "one real factory accumulates partial native LC IC");
    assert_eq!(w.equipment.named_inventory.stock[c].count(lc_model), 0, "partial IC cannot create a land cruiser");
    // Actual off-map factories fund this bounded component witness. No
    // world-day or preinvested progress is injected to finish costly models.
    w.buildings.offsite_buildings[c][1] = 3000;
    for line in &mut w.production.production_lines[c] {
        if line.design_id != 0 {
            line.factories = 255;
        }
    }
    let mut invested = std::collections::BTreeMap::new();
    for _ in 0..79 {
        aoww_core::testkit::scenarios::production(&mut w);
        for &(id, kind, model, cost) in &native_lines {
            let line = w.production.production_lines[c].iter().find(|line| line.id == id).unwrap();
            assert!(line.progress >= 0 && line.progress < cost);
            let made = w.equipment.named_inventory.stock[c].count(model);
            assert_eq!(w.equipment.stockpiles[c][kind.kit_slot().unwrap()] - 20, made, "{} output is actual named pieces", kind.id());
            let spent = made * cost + line.progress;
            assert!(spent > *invested.get(&id).unwrap_or(&0), "{} accumulates actual factory IC", kind.id());
            invested.insert(id, spent);
        }
    }
    assert!(w.equipment.stockpiles[c][1..5].iter().all(|&n| n == 0)); // Idle factories produce rifles.
    for kind in EquipmentType::LAND.into_iter().skip(BASIC_KINDS) {
        assert!(w.equipment.stockpiles[c][kind.kit_slot().unwrap()] > 20, "{} must produce its own family", kind.id());
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn ai_allocates_researched_family_lines_without_creating_factories() {
    let Some(mut w) = world() else { return };
    let c = w.st.tags.iter().position(|tag| tag == "GER").unwrap();
    w.training_state.templates[c][0].support_extra |= 3;
    w.divisions.retain(|d| d.owner.index() != c);
    let __cap = w.capital[c].raw();
    let d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(c as u16), __cap, DivisionKind::Infantry, 0);
    w.divisions.push(d);
    w.research.researched[c].fill(true);
    w.equipment.stockpiles[c].fill(0);
    let shares = family_production_shares(&w, c, vec![(EquipmentType::InfantryWeapons, 8), (EquipmentType::Artillery, 4)]);
    assert_eq!(shares.iter().map(|(_, n)| n).sum::<u32>(), 12);
    assert!(shares.contains(&(EquipmentType::AntiTank, 1)));
    assert!(shares.contains(&(EquipmentType::AntiAir, 1)));
    w.research.researched[c].fill(false);
    assert_eq!(family_production_shares(&w, c, vec![(EquipmentType::InfantryWeapons, 12)]), vec![(EquipmentType::InfantryWeapons, 12)]);
}

#[test]
fn current_roundtrip_keeps_all_family_stock_and_training_values() {
    let _backdrop = aoww_core::testkit::synthetic_backdrop();
    let Some(mut w) = world() else { return };
    let c = w.st.tags.iter().position(|tag| tag == "GER").unwrap();
    w.equipment.stockpiles[c] = kit_from_first_nine([101, 102, 103, 104, 105, 106, 107, 108, 109]);
    w.equipment.captured[c] = kit_from_first_nine([11, 12, 13, 14, 15, 16, 17, 18, 19]);
    w.occupation.garrison_equipment[c] = kit_from_first_nine([1, 2, 3, 4, 5, 6, 7, 8, 9]);
    w.training_state.templates[c][0].support_extra |= 3;
    let equipment = w.training_state.templates[c][0].equipment_costs_from(&w.st.unit_data);
    w.training_state.training[c].push(Training { equipment, ..Default::default() });
    // Keep all independent family slots and training in a complete current-format round trip.
    let mut b = Bin::writer();
    let mut h = aoww_core::testkit::steps::save_header(&w);
    b.header(&mut h);
    aoww_core::testkit::steps::state_all(&mut w, &mut b);
    let mut reader = Bin::reader(b.written().unwrap());
    reader.header(&mut h);
    let Some(mut loaded) = world() else { return };
    aoww_core::testkit::steps::state_all(&mut loaded, &mut reader);
    reader.done().unwrap();
    assert_eq!(loaded.equipment.stockpiles[c], w.equipment.stockpiles[c]);
    assert_eq!(loaded.equipment.captured[c], w.equipment.captured[c]);
    assert_eq!(loaded.occupation.garrison_equipment[c], w.occupation.garrison_equipment[c]);
    assert_eq!(loaded.training_state.training[c].last().unwrap().equipment, equipment);
}

fn world() -> Option<World> {
    Some(aoww_core::testkit::real_world(WarMode::None)?.0)
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn the_families_are_the_archetypes_the_game_files_define() {
    let Some(w) = world() else { return };
    let units = &w.st.unit_data;
    // Every archetype of a family is needed by at least one unit, and nothing else is in the family.
    for family in EquipmentFamily::ALL {
        for archetype in family.archetypes() {
            assert!(units.sub_units.values().any(|u| u.need.contains_key(*archetype)), "{archetype} is needed by a unit in common/units");
            assert_eq!(EquipmentFamily::of(archetype), Some(family));
        }
    }
    for plain in ["infantry_equipment", "support_equipment", "artillery_equipment", "motorized_equipment", "medium_tank_chassis"] {
        assert_eq!(EquipmentFamily::of(plain), None, "{plain} is not split off");
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn families_use_independent_stock_slots() {
    let Some(w) = world() else { return };
    for family in EquipmentFamily::ALL {
        for archetype in family.archetypes() {
            let slot = EquipmentType::LAND[5 + family as usize];
            assert_eq!(
                EquipmentFamily::slot_today(archetype),
                slot.kit_slot(),
                "{archetype} shares its slot with another family: the stock of one stands in for the other"
            );
        }
    }
    // The slot's cost is the sum of what the plain archetype and its families need.
    let mut t = DivisionTemplate::standard_infantry();
    t.support_extra = 0b1_1011; // anti-tank, anti-air, logistics, maintenance
    let (costs, families) =
        (t.equipment_costs_from(&w.st.unit_data), aoww_core::sim::equipment_families::family_needs(&t, &w.st.unit_data));
    assert_eq!(families, [24, 24, 0, 0, 0, 0, 0, 0, 0, 0, 0], "anti-tank 24 guns, anti-air 24 from common/units; {families:?}");
    let plain = DivisionTemplate::standard_infantry();
    assert_eq!(
        costs[EquipmentType::Artillery as usize] - plain.equipment_costs_from(&w.st.unit_data)[EquipmentType::Artillery as usize],
        0,
        "specialist guns do not consume ordinary artillery"
    );
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn rocket_and_mechanized_needs_are_found_in_their_units() {
    let Some(w) = world() else { return };
    let mut rockets = DivisionTemplate::standard_infantry();
    rockets.support_extra = 1 << 7;
    assert_eq!(aoww_core::sim::equipment_families::family_needs(&rockets, &w.st.unit_data)[EquipmentFamily::RocketArtillery as usize], 12);
    let units = &w.st.unit_data;
    let mechanized = units.get("mechanized").unwrap();
    assert!(mechanized.need.contains_key("mechanized_equipment"));
    // Not every merged archetype has a slot at all: these units are free today.
    assert_eq!(equipment_slot("amphibious_mechanized_equipment"), EquipmentType::Mechanized.kit_slot());
}
