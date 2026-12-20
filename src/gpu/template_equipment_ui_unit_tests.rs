use super::*;
use crate::sim::{DivisionKind, WarMode};

fn variant(w: &mut World, owner: u16, name: &str, equipment: &str) -> u32 {
    let text = format!(
        r#"create_equipment_variant = {{ name = "{name}" type = {equipment} allow_without_tech = yes modules = {{ main_armament_slot = tank_close_support_gun }} }}"#
    );
    aoww_core::script::effect_dispatch::run_effects(
        w,
        &crate::pdx::Script::from_block(&crate::pdx::parse(&text).0, &Default::default()),
        owner,
    );
    w.equipment.equipment_designs[owner as usize].last().unwrap().id
}

fn setup() -> Option<(World, u16, u16, u32)> {
    let (mut w, data) = crate::testkit::real_world(WarMode::None)?;
    let (owner, foreign) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    let id = w.training_state.templates[owner as usize][2].id;
    w.training_state.templates[owner as usize][2] =
        DivisionTemplate { id, name: "Model policy fixture".into(), kind: DivisionKind::Armor, tank_battalions: 4, ..Default::default() };
    let model = variant(&mut w, owner, "GUI tank", "light_tank_chassis_1");
    Some((w, owner, foreign, model))
}

fn open(w: &World, owner: u16) -> PolicyUi {
    PolicyUi::open(&DesignerQueries::new(w, owner), Some(2), &w.training_state.templates[owner as usize][2]).unwrap()
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn staged_model_choices_apply_through_commands_reopen_save_and_clear() {
    let Some((mut w, owner, _, model)) = setup() else { return };
    let before = aoww_core::sim::world_day::checksum(&w);
    let mut state = open(&w, owner);
    state.click(&DesignerQueries::new(&w, owner), &format!("designer_model_pick_{model}")).unwrap();
    state.click(&DesignerQueries::new(&w, owner), "designer_model_mode").unwrap();
    state.click(&DesignerQueries::new(&w, owner), "designer_model_auto").unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "staging or cancelling is read-only");
    let stock = w.equipment.stockpiles[owner as usize];
    let xp = w.experience.army_experience[owner as usize];
    let command = state.click(&DesignerQueries::new(&w, owner), "designer_model_apply").unwrap().unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[command]);
    assert_eq!(w.equipment.stockpiles[owner as usize], stock);
    assert_eq!(w.experience.army_experience[owner as usize], xp);
    let reopened = open(&w, owner);
    assert_eq!((reopened.design, reopened.strict, reopened.automatic), (model, true, false));
    let path = crate::testkit::TempSave::new("gui-policy");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let (mut loaded, _, _, _) = setup().unwrap();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!((open(&loaded, owner).design, open(&loaded, owner).strict), (model, true));
    state.choose(&DesignerQueries::new(&w, owner), 0).unwrap();
    let cmd = state.command(&DesignerQueries::new(&w, owner)).unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[cmd]);
    assert!(aoww_core::sim::equipment_refit::preferred_equipment(&w, CountryId(owner), 2, 3).is_none());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn new_unsaved_and_changed_templates_cannot_receive_model_policies() {
    let Some((mut w, owner, _, model)) = setup() else { return };
    let draft = w.training_state.templates[owner as usize][2].clone();
    assert!(matches!(PolicyUi::open(&DesignerQueries::new(&w, owner), None, &draft), Err("ENGINE_MODEL_SAVE_FIRST")));
    let mut changed = draft.clone();
    changed.foreign_equipment = true;
    assert!(matches!(PolicyUi::open(&DesignerQueries::new(&w, owner), Some(2), &changed), Err("ENGINE_MODEL_SAVE_FIRST")));
    let mut state = open(&w, owner);
    state.choose(&DesignerQueries::new(&w, owner), model).unwrap();
    let command = state.command(&DesignerQueries::new(&w, owner)).unwrap();
    w.training_state.templates[owner as usize][2].id += 100_000;
    assert!(matches!(state.command(&DesignerQueries::new(&w, owner)), Err("ENGINE_MODEL_TEMPLATE_CHANGED")));
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[command]);
    assert!(
        aoww_core::sim::equipment_refit::preferred_equipment(&w, CountryId(owner), 2, 3).is_none(),
        "stale queued command cannot target a replacement template"
    );
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn foreign_and_incompatible_models_are_gated_but_production_tech_does_not_hide_stock() {
    let Some((mut w, owner, foreign, model)) = setup() else { return };
    let foreign_model = variant(&mut w, foreign, "GUI foreign tank", "light_tank_chassis_1");
    aoww_core::sim::equipment_inventory::change_named_stock(
        &mut w,
        CountryId(owner),
        CountryId(foreign),
        "light_tank_chassis_1",
        "GUI foreign tank",
        23,
    )
    .unwrap();
    let medium = variant(&mut w, owner, "GUI medium tank", "medium_tank_chassis_1");
    let mut state = open(&w, owner);
    assert_eq!(state.choose(&DesignerQueries::new(&w, owner), foreign_model), Err("ENGINE_MODEL_FOREIGN_BLOCKED"));
    assert_eq!(state.choose(&DesignerQueries::new(&w, owner), medium), Err("ENGINE_MODEL_INCOMPATIBLE"));
    let d = w.equipment.equipment_designs[owner as usize].iter_mut().find(|d| d.id == model).unwrap();
    d.allow_without_tech = false;
    d.ready = false;
    state.choose(&DesignerQueries::new(&w, owner), model).unwrap();
    assert!(!state.rows(&DesignerQueries::new(&w, owner)).iter().find(|r| r.id == model).unwrap().production_ready);
    assert!(state.command(&DesignerQueries::new(&w, owner)).is_ok(), "existing stock may be selected even before production technology");
    w.training_state.templates[owner as usize][2].foreign_equipment = true;
    state = open(&w, owner);
    state.choose(&DesignerQueries::new(&w, owner), foreign_model).unwrap();
    let cmd = state.command(&DesignerQueries::new(&w, owner)).unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[cmd]);
    assert_eq!(aoww_core::sim::equipment_refit::preferred_equipment(&w, CountryId(owner), 2, 3).unwrap().design, foreign_model);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn picker_blocks_underlying_controls_and_incompatible_rows_and_pages_models() {
    let Some((mut w, owner, _, _)) = setup() else { return };
    for i in 0..9 {
        variant(&mut w, owner, &format!("GUI extra {i}"), "light_tank_chassis_1");
    }
    let medium = variant(&mut w, owner, "GUI incompatible", "medium_tank_chassis_1");
    let mut state = open(&w, owner);
    let mut ui = Ui::new(
        std::path::Path::new("."),
        crate::assets::gfx::GfxDb::default(),
        crate::assets::loc::Loc { language: "l_english".into(), entries: Default::default() },
    );
    let mut canvas = Image::new(1280, 800);
    ui.hits.push(Hit { name: "save_button".into(), rect: Rect { x: 0.0, y: 0.0, w: 50.0, h: 30.0 } });
    draw(&mut ui, &mut canvas, &state, &DesignerQueries::new(&w, owner), 40.0, 40.0);
    assert!(!ui.hits.iter().any(|h| h.name == "save_button"));
    assert!(ui.hits.iter().any(|h| h.name == "designer_model_next"));
    let first = state.rows(&DesignerQueries::new(&w, owner))[0].id;
    assert!(ui.hits.iter().any(|h| h.name == format!("designer_model_pick_{first}")));
    state.page = state.rows(&DesignerQueries::new(&w, owner)).len().div_ceil(PAGE_SIZE) - 1;
    draw(&mut ui, &mut canvas, &state, &DesignerQueries::new(&w, owner), 40.0, 40.0);
    assert!(!ui.hits.iter().any(|h| h.name == format!("designer_model_pick_{medium}")));
    assert!(!ui.hits.iter().any(|h| h.name == format!("designer_model_pick_{first}")), "page one hits do not leak into later pages");
    assert!(ui.hits.iter().any(|h| h.name == "designer_model_prev"));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn mixed_armour_policy_cannot_select_a_category_wide_model() {
    let Some((mut w, owner, _, model)) = setup() else { return };
    let mut t = w.training_state.templates[owner as usize][2].clone();
    t.set_layout_cells(&[(0, 0, "light_armor"), (1, 0, "medium_armor")], &w.st.unit_data).unwrap();
    w.training_state.templates[owner as usize][2] = t;
    let mut state = open(&w, owner);
    assert_eq!(state.choose(&DesignerQueries::new(&w, owner), model), Err("ENGINE_MODEL_MIXED"));
    state.choose(&DesignerQueries::new(&w, owner), 0).unwrap();
    assert!(state.command(&DesignerQueries::new(&w, owner)).is_ok());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn multiple_priorities_reorder_block_reopen_and_round_trip() {
    let Some((mut w, owner, _, first)) = setup() else { return };
    let second = variant(&mut w, owner, "GUI second", "light_tank_chassis_1");
    let third = variant(&mut w, owner, "GUI blocked", "light_tank_chassis_1");
    let before = aoww_core::sim::world_day::checksum(&w);
    let mut state = open(&w, owner);
    for id in [first, second, third] {
        state.choose(&DesignerQueries::new(&w, owner), id).unwrap();
    }
    state.click(&DesignerQueries::new(&w, owner), &format!("designer_model_up_{second}")).unwrap();
    state.click(&DesignerQueries::new(&w, owner), &format!("designer_model_block_{third}")).unwrap();
    state.click(&DesignerQueries::new(&w, owner), "designer_model_mode").unwrap();
    assert_eq!(state.order, vec![second, first]);
    assert_eq!(state.blocked, vec![third]);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "editing a policy must not change simulation state");
    let cmd = state.command(&DesignerQueries::new(&w, owner)).unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[cmd]);
    let reopened = open(&w, owner);
    assert_eq!((reopened.order.clone(), reopened.blocked.clone(), reopened.strict), (vec![second, first], vec![third], true));
    let path = crate::testkit::TempSave::new("gui-priority");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = w.clone();
    loaded.equipment.equipment_policies.clear();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    let mut restored = open(&loaded, owner);
    assert_eq!((restored.order.clone(), restored.blocked.clone()), (vec![second, first], vec![third]));
    restored.click(&DesignerQueries::new(&loaded, owner), &format!("designer_model_down_{second}")).unwrap();
    assert_eq!(restored.order, vec![first, second]);
    restored.click(&DesignerQueries::new(&loaded, owner), &format!("designer_model_block_{third}")).unwrap();
    assert!(restored.blocked.is_empty());
    restored.choose(&DesignerQueries::new(&loaded, owner), third).unwrap();
    restored.choose(&DesignerQueries::new(&loaded, owner), third).unwrap();
    assert_eq!(restored.order, vec![first, second, third], "repeat selection does not duplicate the model");
    restored.choose(&DesignerQueries::new(&loaded, owner), 0).unwrap();
    let cmd = restored.command(&DesignerQueries::new(&loaded, owner)).unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(&mut loaded, &[cmd]);
    assert!(aoww_core::sim::equipment_refit::preferred_equipment(&loaded, CountryId(owner), 2, 3).is_none(), "reset clears both lists");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn blocked_only_policy_and_zero_stock_foreign_models_remain_editable() {
    let Some((mut w, owner, foreign, first)) = setup() else { return };
    let foreign_model = variant(&mut w, foreign, "GUI zero stock foreign", "light_tank_chassis_1");
    // A saved foreign block must remain visible even when no stock remains.
    aoww_core::sim::equipment_refit::set_equipment_priority(&mut w, CountryId(owner), 2, 3, &[first], &[foreign_model], true, true)
        .unwrap();
    let mut state = open(&w, owner);
    assert!(state.rows(&DesignerQueries::new(&w, owner)).iter().any(|r| r.id == foreign_model));
    state.click(&DesignerQueries::new(&w, owner), &format!("designer_model_remove_{first}")).unwrap();
    assert!(!state.strict);
    state.click(&DesignerQueries::new(&w, owner), "designer_model_mode").unwrap();
    assert!(!state.strict, "an empty list cannot enter strict mode");
    let cmd = state.command(&DesignerQueries::new(&w, owner)).unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[cmd]);
    let p = aoww_core::sim::equipment_refit::preferred_equipment(&w, CountryId(owner), 2, 3).unwrap();
    assert!(p.order().is_empty());
    assert_eq!(p.blocked, vec![foreign_model]);
    let mut state = open(&w, owner);
    assert_eq!(state.choose(&DesignerQueries::new(&w, owner), foreign_model), Err("ENGINE_MODEL_FOREIGN_BLOCKED"));
    state.toggle_block(&DesignerQueries::new(&w, owner), foreign_model).unwrap();
    assert!(state.blocked.is_empty());
    assert!(state.command(&DesignerQueries::new(&w, owner)).is_ok());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn priority_buttons_have_separate_hits_and_respect_list_boundaries() {
    let Some((mut w, owner, _, first)) = setup() else { return };
    let second = variant(&mut w, owner, "GUI order second", "light_tank_chassis_1");
    let mut state = open(&w, owner);
    state.choose(&DesignerQueries::new(&w, owner), first).unwrap();
    state.choose(&DesignerQueries::new(&w, owner), second).unwrap();
    let mut ui = Ui::new(
        std::path::Path::new("."),
        crate::assets::gfx::GfxDb::default(),
        crate::assets::loc::Loc { language: "l_english".into(), entries: Default::default() },
    );
    let mut canvas = Image::new(1280, 800);
    draw(&mut ui, &mut canvas, &state, &DesignerQueries::new(&w, owner), 40.0, 40.0);
    assert!(!ui.hits.iter().any(|h| h.name == format!("designer_model_up_{first}")));
    assert!(!ui.hits.iter().any(|h| h.name == format!("designer_model_down_{second}")));
    let pick = ui.hits.iter().find(|h| h.name == format!("designer_model_pick_{first}")).unwrap().rect;
    let block = ui.hits.iter().find(|h| h.name == format!("designer_model_block_{first}")).unwrap().rect;
    assert!(pick.x + pick.w <= block.x, "block cannot also select the row");
    state.click(&DesignerQueries::new(&w, owner), &format!("designer_model_block_{first}")).unwrap();
    draw(&mut ui, &mut canvas, &state, &DesignerQueries::new(&w, owner), 40.0, 40.0);
    assert!(!ui.hits.iter().any(|h| h.name == format!("designer_model_remove_{first}")));
    assert!(ui.hits.iter().any(|h| h.name == format!("designer_model_block_{first}")), "a block can be reversed");
}

#[test]
#[ignore = "writes isolated model-picker acceptance saves"]
fn write_model_picker_fixtures() {
    let (mut w, owner, foreign, model) = setup().unwrap();
    aoww_core::sim::equipment_inventory::change_named_stock(
        &mut w,
        CountryId(owner),
        CountryId(owner),
        "light_tank_chassis_1",
        "GUI tank",
        80,
    )
    .unwrap();
    for i in 0..9 {
        variant(
            &mut w,
            owner,
            &format!("GUI tank variant {}", i + 2),
            if i == 0 { "light_tank_chassis_3" } else { "light_tank_chassis_1" },
        );
    }
    variant(&mut w, owner, "GUI medium chassis", "medium_tank_chassis_1");
    variant(&mut w, foreign, "GUI captured tank", "light_tank_chassis_1");
    aoww_core::sim::equipment_inventory::change_named_stock(
        &mut w,
        CountryId(owner),
        CountryId(foreign),
        "light_tank_chassis_1",
        "GUI captured tank",
        23,
    )
    .unwrap();
    let pending = w.equipment.equipment_designs[owner as usize].iter_mut().find(|d| d.name == "GUI tank variant 2").unwrap();
    pending.allow_without_tech = false;
    pending.ready = false;
    aoww_core::sim::equipment_refit::set_equipment_policy_mode(&mut w, CountryId(owner), 2, 3, model, true, false).unwrap();
    let dir = std::path::Path::new("target/verification/template-models-20261002");
    std::fs::create_dir_all(dir).unwrap();
    aoww_core::sim::save_state::save_to(&w, &dir.join("prefer.aoww")).unwrap();
    aoww_core::sim::equipment_refit::set_equipment_policy_mode(&mut w, CountryId(owner), 2, 3, model, false, true).unwrap();
    aoww_core::sim::save_state::save_to(&w, &dir.join("only.aoww")).unwrap();
    w.training_state.templates[owner as usize][2].foreign_equipment = true;
    aoww_core::sim::save_state::save_to(&w, &dir.join("foreign.aoww")).unwrap();
    let second = w.equipment.equipment_designs[owner as usize].iter().find(|d| d.name == "GUI tank variant 3").unwrap().id;
    let third = w.equipment.equipment_designs[owner as usize].iter().find(|d| d.name == "GUI tank variant 4").unwrap().id;
    let blocked = w.equipment.equipment_designs[foreign as usize].iter().find(|d| d.name == "GUI captured tank").unwrap().id;
    aoww_core::sim::equipment_refit::set_equipment_priority(
        &mut w,
        CountryId(owner),
        2,
        3,
        &[second, model, third],
        &[blocked],
        true,
        true,
    )
    .unwrap();
    aoww_core::sim::save_state::save_to(&w, &dir.join("multiple.aoww")).unwrap();
}
