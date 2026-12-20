use super::*;
use crate::query::economy_ui::{daily_output, daily_output_with_cost};
use crate::sim::CountryId;
use crate::sim::{Command, ProductionLine, World};

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn native_land_equipment_art_uses_declared_localisation_and_sprite_textures() {
    let Some(dir) = crate::testkit::game_dir() else {
        return;
    };
    let gfx = crate::assets::gfx::load(&dir);
    let equipment = crate::pdx::read_text(&dir.join("localisation/english/equipment_l_english.yml")).unwrap();
    let tanks = crate::pdx::read_text(&dir.join("localisation/english/tank_modules_l_english.yml")).unwrap();
    for (kind, expected_name, texture) in [
        (EquipmentType::ArmoredCar, "armored_car_equipment", "gfx/interface/archetypes/archetype_armored_car_equipment.dds"),
        (EquipmentType::ArmoredSupportVehicle, "armored_support_vehicle", "gfx/interface/technologies/generic_armored_support_vehicle.dds"),
        (EquipmentType::Helicopter, "helicopter_equipment", "gfx/interface/archetypes/archetype_helicopter_equipment.dds"),
        (EquipmentType::LandCruiser, "land_cruiser_chassis", "gfx/interface/technologies/generic_land_cruiser_armor.dds"),
        (EquipmentType::Motorbike, "motorbike_equipment", "gfx/interface/technologies/GER_motorbike_equipment_1.dds"),
        (
            EquipmentType::SelfPropelledSuperHeavyArtillery,
            "self_propelled_super_heavy_artillery_equipment",
            "gfx/interface/technologies/generic_self_propelled_super_heavy_artillery.dds",
        ),
        (
            EquipmentType::SuperHeavyArtillery,
            "super_heavy_artillery_equipment",
            "gfx/interface/technologies/generic_super_heavy_artillery.dds",
        ),
    ] {
        let (name, icon) = equipment_art(kind);
        assert_eq!(name, expected_name);
        let key = format!("{name}:");
        assert!(
            equipment.lines().chain(tanks.lines()).any(|line| line.trim_start().starts_with(&key)),
            "native localisation missing {name}"
        );
        let sprite = gfx.sprites.get(icon).unwrap_or_else(|| panic!("native sprite missing {icon}"));
        assert_eq!(sprite.texture, texture, "{kind:?} must use its actual native family art");
        assert!(dir.join(&sprite.texture).is_file(), "native texture missing {}", sprite.texture);
    }
}

fn choices(world: &World, owner: u16, category: Category) -> Vec<Choice> {
    crate::query::economy_ui::production_choices(&crate::query::RULES, world, owner, category.core())
}
fn selection_commands(world: &World, owner: u16, state: &ProductionUi, choice: Choice) -> Result<Vec<Command>, String> {
    crate::query::economy_ui::production_selection_commands(
        &crate::query::RULES,
        world,
        owner,
        state.picker.map(Category::core),
        state.target_line,
        choice,
    )
}

fn fixture() -> Option<(World, u16, u32, u32)> {
    let (mut world, data) = crate::testkit::real_world(crate::sim::WarMode::None)?;
    let owner = data.tag("GER").unwrap();
    let a = model(&mut world, owner, "GUI Tank A", "tank_small_cannon");
    let b = model(&mut world, owner, "GUI Tank B", "tank_small_cannon_2");
    Some((world, owner, a, b))
}

fn model(world: &mut World, owner: u16, name: &str, gun: &str) -> u32 {
    let text = format!(
        "create_equipment_variant = {{ name = \"{name}\" type = light_tank_chassis_1 allow_without_tech = yes modules = {{ main_armament_slot = {gun} }} }}"
    );
    reward(world, owner, &text)
}

fn reward(world: &mut World, owner: u16, text: &str) -> u32 {
    let count = world.equipment.equipment_designs[owner as usize].len();
    let (block, warnings) = crate::pdx::parse(text);
    assert!(warnings.is_empty());
    aoww_core::script::effect_dispatch::run_effects(world, &crate::pdx::Script::from_block(&block, &Default::default()), owner);
    assert_eq!(world.equipment.equipment_designs[owner as usize].len(), count + 1);
    world.equipment.equipment_designs[owner as usize].last().unwrap().id
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn model_selection_commands_retool_and_save_without_losing_factories_or_stock() {
    let Some((mut world, owner, a, b)) = fixture() else { return };
    let c = owner as usize;
    // Retooling has an available pool; initial GER lines already use it all.
    world.production.production_lines[c].clear();
    let mut state = ProductionUi::default();
    state.open_picker(Some(Category::Armor), None);
    let cmds = selection_commands(&world, owner, &state, Choice::Model(a)).unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(&mut world, &cmds);
    let id = world.production.production_lines[c].last().unwrap().id;
    world.production.production_lines[c].last_mut().unwrap().efficiency = 800;
    world.production.production_lines[c].last_mut().unwrap().progress = 42;
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut world,
        &[Command::Economy(crate::sim::EconomyCommand::SetProductionLine {
            owner: CountryId(owner),
            line_id: id,
            equipment_type: EquipmentType::Tanks,
            factories: 4,
        })],
    );
    let line = world.production.production_lines[c].last().unwrap();
    assert_eq!((line.design_id, line.efficiency, line.progress, line.factories), (a, 800, 42, 4));
    let cost = aoww_core::sim::equipment_designs::equipment_design(&world, aoww_types::CountryId(owner), a).unwrap().plan.ic_cost;
    let expected = 4.0 * crate::query::economy_ui::factory_daily_ic_budget() as f32 * 0.8 / cost as f32;
    assert!((daily_output_with_cost(line, 1.0, cost) - expected).abs() < 1e-5);
    assert_ne!(cost, line.equipment_type.ic_cost(), "a named model has its own cost");
    state.open_picker(Some(Category::Armor), Some(id));
    let cmds = selection_commands(&world, owner, &state, Choice::Model(a)).unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(&mut world, &cmds);
    assert_eq!(world.production.production_lines[c].last().unwrap().progress, 42, "choosing the current model does not retool");
    let old_stock = world.equipment.stockpiles[c];
    let cmds = selection_commands(&world, owner, &state, Choice::Model(b)).unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(&mut world, &cmds);
    let line = world.production.production_lines[c].last().unwrap();
    assert_eq!((line.design_id, line.efficiency, line.progress, line.factories), (b, 100, 0, 4));
    assert_eq!(world.equipment.stockpiles[c], old_stock, "retooling does not convert or remove old stock");
    let path = std::path::Path::new("target/verification/production-gui-20261002/retool-roundtrip.aoww");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    aoww_core::sim::save_state::save_to(&world, path).unwrap();
    let (mut loaded, _, _, _) = fixture().unwrap();
    aoww_core::sim::save_state::load_from(&mut loaded, path).unwrap();
    let restored = loaded.production.production_lines[c].iter().find(|l| l.id == id).unwrap();
    assert_eq!((restored.design_id, restored.factories), (b, 4));
    let before = crate::testkit::world_bytes(&world);
    assert_eq!(
        selection_commands(&world, owner, &state, Choice::Default(EquipmentType::Tanks)).unwrap_err(),
        "ENGINE_PROD_MODEL_UNAVAILABLE",
        "modular tanks cannot fall back to an unavailable anonymous model"
    );
    assert_eq!(crate::testkit::world_bytes(&world), before);
    state.open_picker(Some(Category::Infantry), Some(id));
    let cmds = selection_commands(&world, owner, &state, Choice::Default(EquipmentType::InfantryWeapons)).unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(&mut world, &cmds);
    let line = world.production.production_lines[c].last().unwrap();
    assert_eq!((line.design_id, line.factories), (0, 4));
    assert_eq!(line.equipment_type, EquipmentType::InfantryWeapons);
    assert_eq!(world.equipment.stockpiles[c], old_stock);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn player_ui_production_conversion_picker_and_json_receipts_settle_and_resume_manufacture() {
    use crate::player::{Action as PlayerAction, ActionRequest, Runtime};
    let Some((mut world, owner, _, _)) = fixture() else {
        return;
    };
    let c = owner as usize;
    world.session.human_country = Some(owner);
    world.research.researched[c].fill(true);
    // Isolate the production interface from army/training consumption while
    // retaining the installed economy, chassis, modules and conversion rules.
    world.divisions.clear();
    world.equipment.named_inventory.divisions.clear();
    for training in &mut world.training_state.training {
        training.clear();
    }
    for lines in &mut world.production.production_lines {
        lines.clear();
    }
    let source = reward(
        &mut world,
        owner,
        r#"create_equipment_variant = { name = "GUI conversion source" type = light_tank_chassis_1 allow_without_tech = yes
            modules = { turret_type_slot = tank_light_two_man_tank_turret main_armament_slot = tank_small_cannon
                suspension_type_slot = tank_bogie_suspension armor_type_slot = tank_riveted_armor engine_type_slot = tank_gasoline_engine special_type_slot_1 = tank_radio_1 } }"#,
    );
    let target = reward(
        &mut world,
        owner,
        r#"create_equipment_variant = { name = "GUI conversion target" type = light_tank_chassis_1 allow_without_tech = yes
            modules = { turret_type_slot = tank_light_two_man_tank_turret main_armament_slot = tank_small_cannon
                suspension_type_slot = tank_bogie_suspension armor_type_slot = tank_riveted_armor engine_type_slot = tank_gasoline_engine special_type_slot_1 = tank_radio_2 } }"#,
    );
    aoww_core::sim::equipment_inventory::change_named_stock(
        &mut world,
        CountryId(owner),
        CountryId(owner),
        "light_tank_chassis_1",
        "GUI conversion source",
        100,
    )
    .unwrap();
    let line = aoww_core::sim::equipment_designs::add_design_production(&mut world, CountryId(owner), target, 6, 0.0, None, true).unwrap();
    world.production.production_lines[c].iter_mut().find(|l| l.id == line).unwrap().efficiency = 800;
    // Native stock conversion admits outdated or captured equipment. A
    // current domestic design must be absent from the picker and rejected
    // by the same JSON path without changing its receipt revision.
    let mut ineligible_runtime = Runtime::from_world(&world);
    let ineligible_before = crate::testkit::world_bytes(&world);
    assert!(
        !crate::query::economy_ui::production_conversion_options(&crate::query::RULES, &world, owner, line)
            .iter()
            .any(|r| r.source == source)
    );
    let rejected = ActionRequest {
        command_id: "gui-conversion-active-source".into(),
        player_revision: ineligible_runtime.revision,
        action: PlayerAction::ProductionConversion { line_id: line, source: Some(source) },
    };
    let rejected_revision = ineligible_runtime.revision;
    assert!(ineligible_runtime.execute(&mut world, owner, &rejected).is_err());
    assert_eq!(ineligible_runtime.revision, rejected_revision);
    assert_eq!(crate::testkit::world_bytes(&world), ineligible_before);
    world.equipment.captured[c][3] += 3;
    world.equipment.named_inventory.captured[c].0.insert(source, 3);
    let captured_only = crate::query::economy_ui::production_conversion_options(&crate::query::RULES, &world, owner, line)
        .into_iter()
        .find(|r| r.source == source)
        .unwrap();
    assert_eq!((captured_only.stock, captured_only.captured), (0, 3), "picker quantities equal the physical eligible source budget");
    world.equipment.captured[c][3] -= 3;
    world.equipment.named_inventory.captured[c].0.remove(&source);
    world.equipment.equipment_designs[c].iter_mut().find(|d| d.id == source).unwrap().obsolete = true;
    let before = crate::testkit::world_bytes(&world);
    let panel = crate::query::economy_ui::production_panel(
        &crate::query::RULES,
        &world,
        &Snapshot::default(),
        owner,
        Some(Category::Armor.core()),
        Some(line),
    );
    let at = panel.conversion_options.iter().position(|r| r.source == source).expect("the native source is offered");
    let option = &panel.conversion_options[at];
    let expected =
        aoww_core::sim::equipment_conversion::equipment_conversion_preview(&world, CountryId(owner), line, Some(source)).unwrap().unwrap();
    assert_eq!((option.ic_cost, option.resources), expected);
    assert_eq!(option.stock, 100);
    let mut state = ProductionUi { target_line: Some(line), conversion_open: true, conversion_page: at / 7, ..Default::default() };
    let mut ui = Ui::new(
        std::path::Path::new("."),
        Default::default(),
        crate::assets::loc::Loc { language: "l_english".into(), entries: Default::default() },
    );
    let mut canvas = Image::new(1280, 800);
    draw_conversion(&mut ui, &mut canvas, &panel, &state);
    let key = format!("prod_conversion_select_{source}");
    assert!(ui.hits.iter().any(|h| h.name == key));
    assert!(matches!(click(&key,false,false,&state),Some(Action::ConversionSource(Some(id))) if id==source));
    assert_eq!(crate::testkit::world_bytes(&world), before, "picker and prices are read-only");
    let mut runtime = Runtime::from_world(&world);
    let request: ActionRequest =
        serde_json::from_value(serde_json::json!({"command_id":"gui-conversion-bind","player_revision":runtime.revision,
            "action":{"kind":"production_conversion","line_id":line,"source":source}}))
        .unwrap();
    let receipt = runtime.execute(&mut world, owner, &request).unwrap();
    let binding = world.equipment.equipment_conversions.iter().find(|x| x.owner == owner && x.line == line).unwrap();
    assert_eq!((binding.source, binding.target, binding.ic_cost, binding.resources), (source, target, expected.0, expected.1));
    let bound = crate::testkit::world_bytes(&world);
    assert_eq!(runtime.execute(&mut world, owner, &request).unwrap(), receipt);
    assert_eq!(crate::testkit::world_bytes(&world), bound, "exact retry retains receipt without resetting progress");
    let bad = ActionRequest {
        command_id: "gui-conversion-bad".into(),
        player_revision: runtime.revision,
        action: PlayerAction::ProductionConversion { line_id: line, source: Some(u32::MAX) },
    };
    let revision = runtime.revision;
    assert!(runtime.execute(&mut world, owner, &bad).is_err());
    assert_eq!(runtime.revision, revision);
    assert_eq!(crate::testkit::world_bytes(&world), bound);
    let source_before = world.equipment.named_inventory.stock[c].count(source);
    let target_before = world.equipment.named_inventory.stock[c].count(target);
    aoww_core::sim::world_day::try_step_day(&mut world).unwrap();
    let converted = world.equipment.equipment_conversions.iter().find(|x| x.owner == owner && x.line == line).unwrap().converted;
    assert!(converted > 0, "the selected source must actually convert under native economy rules");
    assert_eq!(world.equipment.named_inventory.stock[c].count(source), source_before - converted as i64);
    assert_eq!(world.equipment.named_inventory.stock[c].count(target), target_before + converted as i64);
    assert!(matches!(click("prod_conversion_none", false, false, &state), Some(Action::ConversionSource(None))));
    let unbind = ActionRequest {
        command_id: "gui-conversion-unbind".into(),
        player_revision: runtime.revision,
        action: PlayerAction::ProductionConversion { line_id: line, source: None },
    };
    let receipt = runtime.execute(&mut world, owner, &unbind).unwrap();
    assert!(!world.equipment.equipment_conversions.iter().any(|x| x.owner == owner && x.line == line));
    crate::testkit::assert_world_unchanged!(world, assert_eq!(runtime.execute(&mut world, owner, &unbind).unwrap(), receipt));
    let source_kept = world.equipment.named_inventory.stock[c].count(source);
    let target_kept = world.equipment.named_inventory.stock[c].count(target);
    aoww_core::sim::world_day::try_step_day(&mut world).unwrap();
    assert_eq!(world.equipment.named_inventory.stock[c].count(source), source_kept, "ordinary manufacture consumes no conversion source");
    assert!(world.equipment.named_inventory.stock[c].count(target) > target_kept, "unbinding resumes ordinary manufacture");
    state.conversion_busy = true;
    draw_conversion(&mut ui, &mut canvas, &panel, &state);
    assert!(!ui.hits.iter().any(|h| h.name == key || h.name == "prod_conversion_none"), "an outstanding receipt blocks resubmission hits");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn locked_obsolete_foreign_and_missing_models_are_rejected_without_mutation() {
    let Some((mut world, owner, a, b)) = fixture() else { return };
    let c = owner as usize;
    let foreign_owner = world.st.tags.iter().position(|t| t == "POL").unwrap() as u16;
    let foreign = model(&mut world, foreign_owner, "Foreign tank", "tank_small_cannon");
    let mut state = ProductionUi::default();
    state.open_picker(Some(Category::Armor), None);
    assert!(!choices(&world, owner, Category::Armor).contains(&Choice::Model(foreign)));
    world.equipment.equipment_designs[c].iter_mut().find(|d| d.id == a).unwrap().obsolete = true;
    world.equipment.equipment_designs[c].iter_mut().find(|d| d.id == b).unwrap().ready = false;
    let before = aoww_core::sim::world_day::checksum(&world);
    for design_id in [a, b, foreign, u32::MAX] {
        assert!(selection_commands(&world, owner, &state, Choice::Model(design_id)).is_err());
        let _ = aoww_core::sim::world_commands::apply_commands(
            &mut world,
            &[Command::Economy(crate::sim::EconomyCommand::AddDesignProduction { owner: CountryId(owner), design_id, factories: 1 })],
        );
    }
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut world,
        &[
            Command::Economy(crate::sim::EconomyCommand::AddDesignProduction {
                owner: CountryId(crate::sim::NONE),
                design_id: a,
                factories: 1,
            }),
            Command::Economy(crate::sim::EconomyCommand::SetProductionDesign {
                owner: CountryId(crate::sim::NONE),
                line_id: 0,
                design_id: 0,
            }),
        ],
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&world), before, "queued commands also revalidate");
    state.target_line = Some(u32::MAX);
    assert!(selection_commands(&world, owner, &state, Choice::Default(EquipmentType::Tanks)).is_err());
    assert!(selection_commands(&world, crate::sim::NONE, &state, Choice::Default(EquipmentType::Tanks)).is_err());
    state.open_picker(None, None);
    assert!(selection_commands(&world, owner, &state, Choice::Model(a)).is_err());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn the_model_picker_pages_own_designs_and_does_not_offer_disabled_click_targets() {
    let Some((mut world, owner, a, b)) = fixture() else { return };
    for i in 0..10 {
        model(&mut world, owner, &format!("GUI Extra {i}"), "tank_small_cannon");
    }
    let c = owner as usize;
    world.equipment.equipment_designs[c].iter_mut().find(|d| d.id == b).unwrap().obsolete = true;
    let mut state = ProductionUi::default();
    state.open_picker(Some(Category::Armor), None);
    let mut ui = Ui::new(
        std::path::Path::new("."),
        Default::default(),
        crate::assets::loc::Loc { language: "l_english".into(), entries: Default::default() },
    );
    let mut canvas = Image::new(1280, 800);
    let at = Rect { x: 539.0, y: 163.0, w: 495.0, h: 637.0 };
    draw_picker(
        &mut ui,
        &mut canvas,
        at,
        &crate::query::economy_ui::production_panel(
            &crate::query::RULES,
            &world,
            &Snapshot::default(),
            owner,
            state.picker.map(Category::core),
            state.target_line,
        ),
        &state,
    );
    assert!(ui.hits.iter().any(|h| h.name == format!("choose_model_{a}")));
    assert!(!ui.hits.iter().any(|h| h.name == format!("choose_model_{b}")));
    assert!(ui.hits.iter().any(|h| h.name == "prod_picker_next"));
    assert!(ui.hits.iter().all(|h| h.rect.y + h.rect.h <= canvas.height as f32));
    state.picker_page = 1;
    ui.clear_controls();
    draw_picker(
        &mut ui,
        &mut canvas,
        at,
        &crate::query::economy_ui::production_panel(
            &crate::query::RULES,
            &world,
            &Snapshot::default(),
            owner,
            state.picker.map(Category::core),
            state.target_line,
        ),
        &state,
    );
    assert!(ui.hits.iter().any(|h| h.name == "prod_picker_prev"));
    assert!(!ui.hits.iter().any(|h| h.name == format!("choose_model_{a}")));
    assert!(matches!(click("equipment_button_7", false, false, &state), Some(Action::Retool(7))));
    assert!(matches!(click("choose_model_8", false, false, &state), Some(Action::Model(8))));
    assert!(matches!(click("prod_picker_area", false, false, &state), Some(Action::Ignore)));
    state.open_picker(None, None);
    assert!(state.target_line.is_none() && state.picker_page == 0);
}

#[test]
#[ignore = "writes a disposable save for native model-production GUI acceptance"]
fn write_model_production_gui_scenario() {
    let Some((mut world, owner, a, b)) = fixture() else { return };
    for i in 0..9 {
        model(&mut world, owner, &format!("GUI Extra {i}"), "tank_small_cannon");
    }
    let locked = reward(
        &mut world,
        owner,
        "create_equipment_variant = { name = \"GUI Locked\" type = light_tank_chassis_3 modules = { main_armament_slot = tank_small_cannon } }",
    );
    let old = model(&mut world, owner, "GUI Obsolete", "tank_small_cannon");
    let incomplete = reward(
        &mut world,
        owner,
        "create_equipment_variant = { name = \"GUI Incomplete\" type = light_tank_chassis_1 allow_without_tech = yes modules = { main_armament_slot = empty } }",
    );
    let c = owner as usize;
    assert!(!aoww_core::sim::equipment_designs::equipment_design(&world, aoww_types::CountryId(owner), locked).unwrap().ready);
    world.equipment.equipment_designs[c].iter_mut().find(|d| d.id == old).unwrap().obsolete = true;
    assert!(!aoww_core::sim::equipment_designs::equipment_design(&world, aoww_types::CountryId(owner), incomplete).unwrap().plan.complete);
    world.production.production_lines[c].clear();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut world,
        &[
            Command::Economy(crate::sim::EconomyCommand::AddDesignProduction { owner: CountryId(owner), design_id: a, factories: 4 }),
            Command::Economy(crate::sim::EconomyCommand::AddProductionLine {
                owner: CountryId(owner),
                equipment_type: EquipmentType::InfantryWeapons,
                factories: 2,
            }),
        ],
    );
    world.production.production_lines[c][0].efficiency = 800;
    world.production.production_lines[c][0].progress = 42;
    world.equipment.named_inventory.stock[c].0.insert(a, 12);
    world.equipment.stockpiles[c][3] += 12;
    let path = std::path::Path::new("target/verification/production-gui-20261002/models.aoww");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    aoww_core::sim::save_state::save_to(&world, path).unwrap();
    println!("GUI owner {owner}, models A={a}, B={b}; locked={locked}, obsolete={old}, incomplete={incomplete}");
}

#[test]
fn clicks_become_production_actions() {
    let mut state = ProductionUi::default();
    assert!(matches!(click("tank_button", false, false, &state), Some(Action::Picker(Some(Category::Armor)))));
    state.picker = Some(Category::Armor);
    assert!(matches!(click("tank_button", false, false, &state), Some(Action::Picker(None))), "the same button closes it");
    assert!(matches!(click("close", false, false, &state), Some(Action::Picker(None))));
    assert!(matches!(click("choose_eq3", false, false, &state), Some(Action::Add(EquipmentType::Tanks))));
    assert!(matches!(click("close_production_line_7", false, false, &state), Some(Action::Remove(7))));
    assert!(matches!(click("factories_grid_7", false, false, &state), Some(Action::Factories(7, 1))));
    assert!(matches!(click("factories_grid_7", true, true, &state), Some(Action::Factories(7, -10))), "right click removes, shift by ten");
    assert!(matches!(click("factories_add_10x_7", false, false, &state), Some(Action::Factories(7, 10))));
    assert!(matches!(click("factories_add_10x_7", true, false, &state), Some(Action::Factories(7, -10))));
    assert!(matches!(click("factories_grid_7", true, false, &state), Some(Action::Factories(7, -1))));
    assert!(click("close_button", false, false, &ProductionUi::default()).is_none(), "the panel's own close stays with the panel");
}

#[test]
fn output_matches_the_simulation_rate() {
    // 10 factories of rifles at 50% efficiency: 10 x 4.5 IC (POWERED_FACTORY_SPEED_MIL) x 0.5 / 0.5 IC = 45 a day.
    let line = ProductionLine {
        id: 1,
        equipment_type: EquipmentType::InfantryWeapons,
        factories: 10,
        efficiency: 500,
        progress: 0,
        penalty: 0,
        design_id: 0,
        remaining: None,
    };
    assert!((daily_output(&line, 1.0) - 45.0).abs() < 1e-3);
}

#[test]
fn the_category_switches_limit_the_line_list() {
    assert!(matches!(click("show_armor", false, false, &ProductionUi::default()), Some(Action::Filter(Category::Armor))));
    assert!(matches!(click("show_air", false, false, &ProductionUi::default()), Some(Action::Filter(Category::Air))));
    assert!(matches!(click("show_equipment", false, false, &ProductionUi::default()), Some(Action::Filter(Category::Infantry))));

    let mut state = ProductionUi::default();
    assert!(state.shows(EquipmentType::InfantryWeapons) && state.shows(EquipmentType::Tanks), "everything by default");
    state.toggle_filter(Category::Armor);
    assert_eq!(state.filter, Some(Category::Armor));
    assert!(state.shows(EquipmentType::Tanks) && !state.shows(EquipmentType::InfantryWeapons));
    state.toggle_filter(Category::Armor);
    assert_eq!(state.filter, None, "the same switch clears the limit");
    assert!(state.shows(EquipmentType::InfantryWeapons));
    state.scroll = 4;
    state.toggle_filter(Category::Air);
    assert_eq!(state.scroll, 0, "a new filter starts at the top of the list");
}
