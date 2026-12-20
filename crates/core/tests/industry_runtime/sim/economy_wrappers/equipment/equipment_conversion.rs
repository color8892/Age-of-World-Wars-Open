use aoww_core::sim::equipment_conversion::*;
use aoww_core::sim::{CountryId, EquipmentType, ProductionLine, WarMode, res};
#[cfg(test)]
mod tests {
    use super::equipment_conversion;
    use super::equipment_conversions_valid;
    use super::set_equipment_conversion;
    use super::settle_equipment_conversions;
    use crate::sim::{Command, CountryId, WarMode, World, res};
    use crate::testkit::decode_world as load;
    use crate::testkit::encode_world as save;
    use crate::testkit::scenarios::trade;
    use crate::testkit::script;
    use std::sync::Arc;
    fn eligibility_fixture() -> (World, u32, u32, u32) {
        static SERIAL: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "aoww-conversion-eligibility-{}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::create_dir_all(dir.join("modules")).unwrap();
        std::fs::write(
            dir.join("models.txt"),
            r#"equipments={
            light_tank_chassis={is_archetype=yes type=armor build_cost_ic=2
                module_slots={gun={required=yes allowed_module_categories={gun}}}}
            light_tank_chassis_1={archetype=light_tank_chassis year=1936}}
        "#,
        )
        .unwrap();
        std::fs::write(
            dir.join("modules/modules.txt"),
            r#"equipment_modules={
            fixture_old={category=gun add_stats={build_cost_ic=1}}
            fixture_new={category=gun add_stats={build_cost_ic=2}
                can_convert_from={module=fixture_old convert_cost_ic=1}}}
        "#,
        )
        .unwrap();
        let equipment = crate::equipment::load(&dir).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        let (mut w, _) = crate::testkit::world(WarMode::None);
        Arc::make_mut(&mut w.st).equipment = Arc::new(equipment);
        for lines in &mut w.production.production_lines {
            lines.clear();
        }
        w.production.production_manual.fill(true);
        w.buildings.state_mil.fill(0);
        w.buildings.offsite_buildings.fill([0; 3]);
        w.buildings.offsite_buildings[0][1] = 1000;
        w.resources.state_resources.fill([1_000_000; res::N]);
        w.commerce.trade.res_shortage.fill([0.0; res::N]);
        w.equipment.stockpiles[0][3] = 0;
        w.equipment.captured[0][3] = 0;
        crate::script::effect_dispatch::run_effects(
            &mut w,
            &script(
                r#"create_equipment_variant={name="Eligibility source" type=light_tank_chassis_1
            allow_without_tech=yes modules={gun=fixture_old}}
            create_equipment_variant={name="Eligibility target" type=light_tank_chassis_1
            allow_without_tech=yes modules={gun=fixture_new}}"#,
            ),
            0,
        );
        let source = w.equipment.equipment_designs[0].iter().find(|d| d.name == "Eligibility source").unwrap().id;
        let target = w.equipment.equipment_designs[0].iter().find(|d| d.name == "Eligibility target").unwrap().id;
        let line = crate::sim::equipment_designs::add_design_production(&mut w, CountryId(0), target, 1000, 0.0, None, true).unwrap();
        w.production.production_lines[0].iter_mut().find(|l| l.id == line).unwrap().efficiency = 1000;
        (w, source, target, line)
    }
    fn source_obsolete(w: &mut World, source: u32, value: bool) {
        w.equipment.equipment_designs[0].iter_mut().find(|d| d.id == source).unwrap().obsolete = value;
    }
    #[test]
    fn conversion_active_own_stock_is_excluded_but_captured_stock_and_later_obsolete_stock_produce() {
        let (mut w, source, target, line) = eligibility_fixture();
        w.equipment.stockpiles[0][3] = 3;
        w.equipment.named_inventory.stock[0].0.insert(source, 3);
        w.equipment.named_inventory.stock[0].1.insert((source, 1), 3);
        let before = crate::sim::world_day::checksum(&w);
        assert!(crate::sim::equipment_conversion::equipment_conversion_preview(&w, CountryId(0), line, Some(source)).is_err());
        assert!(set_equipment_conversion(&mut w, CountryId(0), line, Some(source)).is_err());
        assert_eq!(crate::sim::world_day::checksum(&w), before, "failed new binding is atomic");
        w.equipment.captured[0][3] = 2;
        w.equipment.named_inventory.captured[0].0.insert(source, 2);
        w.equipment.named_inventory.captured[0].1.insert((source, 1), 2);
        set_equipment_conversion(&mut w, CountryId(0), line, Some(source)).unwrap();
        assert_eq!(crate::sim::equipment_conversion::conversion_source_pools(&w, CountryId(0), source), (0, 2));
        crate::testkit::scenarios::try_production(&mut w).unwrap();
        assert_eq!(w.equipment.named_inventory.stock[0].count(source), 3, "active own pieces cannot pay for captured conversions");
        assert_eq!(w.equipment.named_inventory.stock[0].count(target), 2);
        assert_eq!(w.equipment.named_inventory.captured[0].count(source), 0);
        assert_eq!((w.equipment.stockpiles[0][3], w.equipment.captured[0][3]), (5, 0));
        assert_eq!(w.equipment.named_inventory.stock[0].1.get(&(target, 1)), Some(&2));
        assert_eq!(w.equipment.named_inventory.stock[0].1.get(&(source, 1)), Some(&3));
        let progress = w.production.production_lines[0][0].progress;
        crate::testkit::scenarios::try_production(&mut w).unwrap();
        assert_eq!(w.equipment.named_inventory.stock[0].count(target), 2, "existing binding pauses when only active own stock remains");
        assert_eq!(w.production.production_lines[0][0].progress, progress);
        assert!(equipment_conversions_valid(&w), "saved validation is independent of live source eligibility");
        let rejected = crate::sim::world_day::checksum(&w);
        assert!(settle_equipment_conversions(&mut w, &[(0, line, 1)]).is_err(), "settlement cannot bypass the active-source budget");
        assert_eq!(crate::sim::world_day::checksum(&w), rejected, "rejected physical source draw is atomic");
        let bytes = save(&w).unwrap();
        let mut resumed = w.clone();
        load(&mut resumed, bytes).unwrap();
        let unchanged = crate::sim::world_day::checksum(&resumed);
        set_equipment_conversion(&mut resumed, CountryId(0), line, Some(source)).unwrap();
        assert_eq!(
            crate::sim::world_day::checksum(&resumed),
            unchanged,
            "reaffirmation remains an identity no-op after captured stock runs out"
        );
        for world in [&mut w, &mut resumed] {
            source_obsolete(world, source, true);
            crate::testkit::scenarios::try_production(world).unwrap();
            assert_eq!(world.equipment.named_inventory.stock[0].count(source), 0);
            assert_eq!(world.equipment.named_inventory.stock[0].count(target), 5);
            assert_eq!(world.equipment.stockpiles[0][3], 5);
            assert_eq!(world.equipment.named_inventory.stock[0].1.get(&(target, 1)), Some(&5));
            assert!(crate::sim::equipment_inventory::named_inventory_valid(world));
            assert_eq!(equipment_conversion(world, CountryId(0), line).unwrap().converted, 5);
        }
        assert_eq!(crate::sim::world_day::checksum(&w), crate::sim::world_day::checksum(&resumed));
    }
    #[test]
    fn conversion_capture_only_at_full_domestic_capacity_preserves_source_and_partial_ic() {
        let (mut w, source, target, line) = eligibility_fixture();
        w.equipment.stockpiles[0][3] = i64::MAX;
        w.equipment.named_inventory.stock[0].0.insert(source, 4);
        w.equipment.captured[0][3] = 2;
        w.equipment.named_inventory.captured[0].0.insert(source, 2);
        set_equipment_conversion(&mut w, CountryId(0), line, Some(source)).unwrap();
        w.production.production_lines[0][0].progress = 123;
        crate::testkit::scenarios::try_production(&mut w).unwrap();
        assert_eq!(w.production.production_lines[0][0].progress, 123);
        assert_eq!((w.equipment.named_inventory.stock[0].count(source), w.equipment.named_inventory.captured[0].count(source)), (4, 2));
        assert_eq!(w.equipment.named_inventory.stock[0].count(target), 0);
        assert_eq!((w.equipment.stockpiles[0][3], w.equipment.captured[0][3]), (i64::MAX, 2));
        source_obsolete(&mut w, source, true);
        crate::testkit::scenarios::try_production(&mut w).unwrap();
        assert_eq!(w.equipment.named_inventory.stock[0].count(source), 0);
        assert_eq!(w.equipment.named_inventory.stock[0].count(target), 4, "only own replacement frees domestic capacity");
        assert_eq!(w.equipment.named_inventory.captured[0].count(source), 2);
        assert_eq!((w.equipment.stockpiles[0][3], w.equipment.captured[0][3]), (i64::MAX, 2));
        assert!(crate::sim::equipment_inventory::named_inventory_valid(&w));
    }
    #[test]
    fn conversion_shared_source_budget_and_empty_obsolete_binding_survive_rebind_and_save() {
        let (mut w, source, target, line) = eligibility_fixture();
        source_obsolete(&mut w, source, true);
        set_equipment_conversion(&mut w, CountryId(0), line, Some(source)).unwrap();
        crate::testkit::scenarios::try_production(&mut w).unwrap();
        assert_eq!(w.equipment.named_inventory.stock[0].count(target), 0);
        let bytes = save(&w).unwrap();
        load(&mut w, bytes).unwrap();
        set_equipment_conversion(&mut w, CountryId(0), line, None).unwrap();
        set_equipment_conversion(&mut w, CountryId(0), line, Some(source)).unwrap();
        w.production.production_lines[0].iter_mut().find(|l| l.id == line).unwrap().remaining = Some(3);
        let second = crate::sim::equipment_designs::add_design_production(&mut w, CountryId(0), target, 1000, 0.0, None, true).unwrap();
        w.production.production_lines[0].iter_mut().find(|l| l.id == second).unwrap().efficiency = 1000;
        set_equipment_conversion(&mut w, CountryId(0), second, Some(source)).unwrap();
        w.equipment.stockpiles[0][3] = 3;
        w.equipment.named_inventory.stock[0].0.insert(source, 3);
        w.equipment.captured[0][3] = 2;
        w.equipment.named_inventory.captured[0].0.insert(source, 2);
        w.equipment.named_inventory.stock[0].1.insert((source, 1), 3);
        w.equipment.named_inventory.captured[0].1.insert((source, 1), 2);
        crate::testkit::scenarios::try_production(&mut w).unwrap();
        assert_eq!(equipment_conversion(&w, CountryId(0), line).unwrap().converted, 3);
        assert_eq!(equipment_conversion(&w, CountryId(0), second).unwrap().converted, 2);
        assert_eq!(w.equipment.named_inventory.stock[0].count(source), 0);
        assert_eq!(w.equipment.named_inventory.captured[0].count(source), 0);
        assert_eq!(w.equipment.named_inventory.stock[0].count(target), 5);
        assert_eq!(w.equipment.named_inventory.stock[0].1.get(&(target, 1)), Some(&5));
        assert_eq!((w.equipment.stockpiles[0][3], w.equipment.captured[0][3]), (5, 0));
        assert!(crate::sim::equipment_inventory::named_inventory_valid(&w));
    }
    #[test]
    #[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
    fn conversion_shared_source_daily_budget_splits_and_preserves_sender_origins() {
        let Some((mut w, data)) = crate::testkit::real_world(WarMode::None) else { return };
        let owner = data.tag("GER").unwrap();
        let c = owner as usize;
        let modules = "modules = { turret_type_slot = tank_light_two_man_tank_turret main_armament_slot = tank_small_cannon suspension_type_slot = tank_bogie_suspension armor_type_slot = tank_riveted_armor engine_type_slot = tank_gasoline_engine special_type_slot_1 = tank_radio_1 }";
        let target_modules = modules.replace("tank_radio_1", "tank_radio_2");
        crate::script::effect_dispatch::run_effects(
            &mut w,
            &script(&format!(
                r#"create_equipment_variant = {{ name = "Shared source" type = light_tank_chassis_1 allow_without_tech = yes {modules} }}
            create_equipment_variant = {{ name = "Shared target A" type = light_tank_chassis_1 allow_without_tech = yes {target_modules} }}
            create_equipment_variant = {{ name = "Shared target B" type = light_tank_chassis_1 allow_without_tech = yes {target_modules} }}"#
            )),
            owner,
        );
        let source = w.equipment.equipment_designs[c].iter().find(|d| d.name == "Shared source").unwrap().id;
        w.equipment.equipment_designs[c].iter_mut().find(|d| d.id == source).unwrap().obsolete = true;
        let target_a = w.equipment.equipment_designs[c].iter().find(|d| d.name == "Shared target A").unwrap().id;
        let target_b = w.equipment.equipment_designs[c].iter().find(|d| d.name == "Shared target B").unwrap().id;
        for lines in &mut w.production.production_lines {
            lines.clear();
        }
        // Three domestic pieces from a sender and two captured pieces: the whole
        // shared daily source budget. Both conversion lines draw from it.
        crate::sim::equipment_inventory::change_named_stock(
            &mut w,
            CountryId(owner),
            CountryId(owner),
            "light_tank_chassis_1",
            "Shared source",
            3,
        )
        .unwrap();
        let sov = data.tag("SOV").unwrap();
        *w.equipment.named_inventory.stock[c].1.entry((source, sov)).or_default() += 3;
        let domestic_total = w.equipment.stockpiles[c][3];
        w.equipment.captured[c][3] += 2;
        *w.equipment.named_inventory.captured[c].0.entry(source).or_default() += 2;
        *w.equipment.named_inventory.captured[c].1.entry((source, sov)).or_default() += 2;
        let captured_total = w.equipment.captured[c][3];
        let line_a =
            crate::sim::equipment_designs::add_design_production(&mut w, CountryId(owner), target_a, 10, 0.0, Some(3), true).unwrap();
        let line_b = crate::sim::equipment_designs::add_design_production(&mut w, CountryId(owner), target_b, 10, 0.0, None, true).unwrap();
        for line in [line_a, line_b] {
            w.production.production_lines[c].iter_mut().find(|l| l.id == line).unwrap().efficiency = 1000;
        }
        assert!(set_equipment_conversion(&mut w, CountryId(owner), line_a, Some(source)).is_ok());
        assert!(set_equipment_conversion(&mut w, CountryId(owner), line_b, Some(source)).is_ok());
        trade(&mut w);
        crate::testkit::steps::production(&mut w);
        let made_a = equipment_conversion(&w, CountryId(owner), line_a).unwrap().converted;
        let made_b = equipment_conversion(&w, CountryId(owner), line_b).unwrap().converted;
        assert_eq!(made_a + made_b, 5, "the shared daily source budget binds both lines together");
        assert_eq!(made_a, 3, "the first line consumes its finite three-piece order");
        assert_eq!(made_b, 2, "the second line consumes only the remaining shared budget");
        assert!(equipment_conversions_valid(&w));
        assert_eq!(w.equipment.named_inventory.stock[c].count(source), 0);
        assert_eq!(w.equipment.named_inventory.captured[c].count(source), 0);
        // Converting captured pieces moves them into the domestic aggregate:
        // total material is constant, the domestic aggregate gains exactly the
        // captured share, and the captured aggregate loses it.
        let converted_captured = (made_a + made_b) as i64 - 3;
        assert_eq!(w.equipment.captured[c][3], captured_total - converted_captured);
        assert_eq!(w.equipment.stockpiles[c][3], domestic_total + converted_captured);
        // Each converted piece keeps the sender identity of its physical source.
        assert_eq!(w.equipment.named_inventory.stock[c].1.get(&(target_a, sov)).copied().unwrap_or(0), made_a as i64);
        assert_eq!(w.equipment.named_inventory.stock[c].1.get(&(target_b, sov)).copied().unwrap_or(0), made_b as i64);
        assert_eq!(w.equipment.named_inventory.stock[c].count(target_a), made_a as i64);
        assert_eq!(w.equipment.named_inventory.stock[c].count(target_b), made_b as i64);
        assert!(crate::sim::equipment_inventory::named_inventory_valid(&w));
        // Replenish before saving so continuation must consume real input, not
        // merely leave an exhausted binding unchanged. Only line B remains active.
        crate::sim::equipment_inventory::change_named_stock(
            &mut w,
            CountryId(owner),
            CountryId(owner),
            "light_tank_chassis_1",
            "Shared source",
            3,
        )
        .unwrap();
        *w.equipment.named_inventory.stock[c].1.entry((source, sov)).or_default() += 3;
        assert!(crate::sim::equipment_inventory::named_inventory_valid(&w));
        let checksum = crate::sim::world_day::checksum(&w);
        let bytes = save(&w).unwrap();
        let mut loaded = w.clone();
        load(&mut loaded, bytes).unwrap();
        assert_eq!(crate::sim::world_day::checksum(&loaded), checksum);
        for state in [&mut w, &mut loaded] {
            state.day += 1;
            trade(state);
            crate::testkit::steps::production(state);
        }
        assert_eq!(crate::sim::world_day::checksum(&loaded), crate::sim::world_day::checksum(&w));
        for state in [&mut w, &mut loaded] {
            assert_eq!(state.equipment.named_inventory.stock[c].count(source), 0);
            assert_eq!(state.equipment.named_inventory.captured[c].count(source), 0);
            assert_eq!(equipment_conversion(state, CountryId(owner), line_a).unwrap().converted, made_a);
            assert_eq!(equipment_conversion(state, CountryId(owner), line_b).unwrap().converted, made_b + 3);
            assert_eq!(state.equipment.named_inventory.stock[c].count(target_b), (made_b + 3) as i64);
            assert_eq!(state.equipment.named_inventory.stock[c].1.get(&(target_b, sov)).copied().unwrap_or(0), (made_b + 3) as i64);
            assert!(crate::sim::equipment_inventory::named_inventory_valid(state));
        }
        assert_eq!(save(&loaded).unwrap(), save(&w).unwrap());
    }
    #[test]
    #[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
    fn conversion_partial_resource_shortage_and_cancel_retry_stay_atomic() {
        let Some((mut w, data)) = crate::testkit::real_world(WarMode::None) else { return };
        let owner = data.tag("GER").unwrap();
        let c = owner as usize;
        let modules = "modules = { turret_type_slot = tank_light_two_man_tank_turret main_armament_slot = tank_small_cannon suspension_type_slot = tank_bogie_suspension armor_type_slot = tank_riveted_armor engine_type_slot = tank_gasoline_engine special_type_slot_1 = tank_radio_1 }";
        let target_modules = modules.replace("tank_radio_1", "tank_radio_2");
        crate::script::effect_dispatch::run_effects(
            &mut w,
            &script(&format!(
                r#"create_equipment_variant = {{ name = "Short source" type = light_tank_chassis_1 allow_without_tech = yes {modules} }}
            create_equipment_variant = {{ name = "Short target" type = light_tank_chassis_1 allow_without_tech = yes {target_modules} }}"#
            )),
            owner,
        );
        let source = w.equipment.equipment_designs[c].iter().find(|d| d.name == "Short source").unwrap().id;
        w.equipment.equipment_designs[c].iter_mut().find(|d| d.id == source).unwrap().obsolete = true;
        let target = w.equipment.equipment_designs[c].iter().find(|d| d.name == "Short target").unwrap().id;
        for lines in &mut w.production.production_lines {
            lines.clear();
        }
        // The target conversion consumes tungsten per piece the country lacks.
        w.equipment.equipment_designs[c].iter_mut().find(|d| d.id == target).unwrap().plan.resources[res::TUNGSTEN] = 2;
        crate::sim::equipment_inventory::change_named_stock(
            &mut w,
            CountryId(owner),
            CountryId(owner),
            "light_tank_chassis_1",
            "Short source",
            100,
        )
        .unwrap();
        w.resources.state_resources[c][res::TUNGSTEN] = 0;
        let line = crate::sim::equipment_designs::add_design_production(&mut w, CountryId(owner), target, 5, 0.0, None, true).unwrap();
        w.production.production_lines[c].iter_mut().find(|l| l.id == line).unwrap().efficiency = 1000;
        let before = crate::sim::world_day::checksum(&w);
        assert!(set_equipment_conversion(&mut w, CountryId(owner), line, Some(u32::MAX)).is_err());
        assert_eq!(crate::sim::world_day::checksum(&w), before, "an unknown source stays atomic");
        let _ = crate::sim::world_commands::apply_commands(
            &mut w,
            &[Command::Economy(crate::sim::EconomyCommand::SetEquipmentConversion {
                owner: CountryId(owner),
                line_id: line,
                source: Some(source),
            })],
        );
        assert_eq!(
            equipment_conversion(&w, CountryId(owner), line).unwrap().resources[res::TUNGSTEN],
            2.0,
            "the frozen profile charges the target's extra tungsten per piece"
        );
        trade(&mut w);
        // Historical trade deals would import the missing tungsten and cover the
        // line; inject the shortage to exercise the production penalty itself.
        w.commerce.trade.res_shortage[c][res::TUNGSTEN] = 1.0;
        crate::testkit::steps::production(&mut w);
        let first = equipment_conversion(&w, CountryId(owner), line).unwrap().converted;
        assert!(first > 0 && first < 100, "short resources still convert a partial first day");
        assert!(
            w.production.production_lines[c].iter().find(|l| l.id == line).unwrap().penalty > 0,
            "the resource shortage penalises the conversion line"
        );
        assert_eq!(w.equipment.named_inventory.stock[c].count(source), 100 - first as i64);
        assert_eq!(w.equipment.named_inventory.stock[c].count(target), first as i64);
        assert_eq!(equipment_conversion(&w, CountryId(owner), line).unwrap().converted, first);
        assert!(crate::sim::equipment_inventory::named_inventory_valid(&w));
        // Retrying the same source is a no-op; unbinding keeps produced pieces.
        let before = crate::sim::world_day::checksum(&w);
        assert!(set_equipment_conversion(&mut w, CountryId(owner), line, Some(source)).is_ok());
        assert_eq!(crate::sim::world_day::checksum(&w), before, "rebinding the same source changes nothing");
        w.production.production_lines[c].iter_mut().find(|l| l.id == line).unwrap().factories = 0;
        assert!(set_equipment_conversion(&mut w, CountryId(owner), line, None).is_ok());
        assert!(equipment_conversion(&w, CountryId(owner), line).is_none());
        let kept = w.equipment.named_inventory.stock[c].count(target);
        assert_eq!(kept, first as i64, "unbinding keeps the converted pieces");
        w.day += 1;
        trade(&mut w);
        crate::testkit::steps::production(&mut w);
        assert_eq!(w.equipment.named_inventory.stock[c].count(target), kept, "an unbound line converts nothing further");
        // With factories restored, unbinding resumes ordinary manufacture. It
        // must produce new targets without consuming the remaining source stock.
        let source_kept = w.equipment.named_inventory.stock[c].count(source);
        let source_captured_kept = w.equipment.named_inventory.captured[c].count(source);
        let aggregate_kept = w.equipment.stockpiles[c][3];
        let captured_kept = w.equipment.captured[c][3];
        w.production.production_lines[c].iter_mut().find(|l| l.id == line).unwrap().factories = 5;
        for _ in 0..2 {
            w.day += 1;
            trade(&mut w);
            crate::testkit::steps::production(&mut w);
        }
        let newly_made = w.equipment.named_inventory.stock[c].count(target) - kept;
        assert!(newly_made > 0, "the unbound line with factories actually manufactures new pieces");
        assert_eq!(
            w.equipment.named_inventory.stock[c].count(source),
            source_kept,
            "ordinary manufacture does not consume conversion inputs"
        );
        assert_eq!(w.equipment.named_inventory.captured[c].count(source), source_captured_kept);
        assert_eq!(w.equipment.stockpiles[c][3], aggregate_kept + newly_made);
        assert_eq!(w.equipment.captured[c][3], captured_kept);
        assert!(equipment_conversion(&w, CountryId(owner), line).is_none());
        assert!(crate::sim::equipment_inventory::named_inventory_valid(&w));
    }
}

#[cfg(test)]
mod player_preview_tests {
    use super::set_equipment_conversion;
    use super::{CountryId, EquipmentConversion, EquipmentType, ProductionLine, WarMode, res};
    #[test]
    fn player_ui_conversion_reaffirmation_quotes_saved_profile_and_preserves_partial_progress() {
        let (mut w, _) = crate::testkit::world(WarMode::None);
        // This small admission fixture deliberately leaves model resolution
        // unavailable: an already installed binding must keep the setter's
        // identity no-op rather than attempting to admit it as a new binding.
        let line = ProductionLine { id: 91, design_id: 42, equipment_type: EquipmentType::Tanks, progress: 345, ..Default::default() };
        w.production.production_lines[0] = vec![line];
        let resources = [0.75; res::N];
        w.equipment.equipment_conversions =
            vec![EquipmentConversion { owner: 0, line: 91, source: 41, target: 42, ic_cost: 1234, resources, converted: 7 }];
        assert!(!crate::sim::equipment_designs::production_line_technology_ready(
            &w,
            aoww_types::CountryId(0),
            &w.production.production_lines[0][0]
        ));
        let before = crate::sim::world_day::checksum(&w);
        assert_eq!(
            crate::sim::equipment_conversion::equipment_conversion_preview(&w, CountryId(0), 91, Some(41)).unwrap(),
            Some((1234, resources))
        );
        set_equipment_conversion(&mut w, CountryId(0), 91, Some(41)).unwrap();
        assert_eq!(crate::sim::world_day::checksum(&w), before);
        assert_eq!(w.production.production_lines[0][0].progress, 345);
        assert_eq!(w.equipment.equipment_conversions[0].converted, 7);
        assert!(crate::sim::equipment_conversion::equipment_conversion_preview(&w, CountryId(0), 91, Some(43)).is_err());
        assert!(crate::sim::equipment_conversion::equipment_conversion_preview(&w, CountryId(1), 91, Some(41)).is_err());
        assert_eq!(crate::sim::world_day::checksum(&w), before);
    }
}
