use super::*;
use crate::sim::{Command, CountryId};

fn apply(w: &mut World, owner: u16, action: &Action) {
    if let Ok(Some(command)) = crate::player::plan(w, owner, action) {
        let _ = aoww_core::sim::world_commands::apply_commands(w, &[command]);
    }
}

fn fixture() -> Option<(World, u16, TankUi)> {
    let (mut w, data) = crate::testkit::real_world(crate::sim::WarMode::None)?;
    let owner = data.tag("GER").unwrap();
    w.research.researched[owner as usize].fill(true);
    w.experience.army_experience[owner as usize] = 50_000;
    let mut state = TankUi::open(&DesignerQueries::new(&w, owner));
    state.select(&DesignerQueries::new(&w, owner), "light_tank_chassis_1", None);
    state.name = "GUI test light".into();
    state.click(&DesignerQueries::new(&w, owner), "tank_slot_main_armament_slot").unwrap();
    state.click(&DesignerQueries::new(&w, owner), "tank_module_pick_tank_small_cannon").unwrap();
    Some((w, owner, state))
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn player_ui_tank_team_selection_prices_submits_inherits_and_unassigns() {
    let Some((mut w, owner, mut state)) = fixture() else {
        return;
    };
    let st = std::sync::Arc::make_mut(&mut w.st);
    let mut data = st.mio.as_ref().clone();
    let org = data.organizations.len() as u16;
    data.by_token.insert("gui_tank_team".into(), org);
    data.organizations.push(crate::mio::MioDef {
        token: "gui_tank_team".into(),
        equipment_type: vec!["armor".into()],
        initial_trait: Some(crate::mio::MioTrait { equipment_bonus: vec![("soft_attack".into(), 0.25)], ..Default::default() }),
        ..Default::default()
    });
    st.mio = std::sync::Arc::new(data);
    w.production.mio.mios.push(crate::sim::MioInstance { country: owner, org, policy_initialized: true, ..Default::default() });
    w.production.mio.mios.sort_by_key(|m| (m.country, m.org));
    let before = crate::testkit::world_bytes(&w);
    let plain = state.plan(&DesignerQueries::new(&w, owner)).unwrap();
    state.click(&DesignerQueries::new(&w, owner), "tank_mio_pick_gui_tank_team").unwrap();
    assert!(state.plan(&DesignerQueries::new(&w, owner)).unwrap().stats["soft_attack"] > plain.stats["soft_attack"]);
    let (_, cost, _) = state.preview(&DesignerQueries::new(&w, owner)).unwrap();
    let action = state.command(&DesignerQueries::new(&w, owner)).unwrap();
    assert!(matches!(&action, Action::LandDesign { organization: Some(token), inherit_mio: false, .. } if token == "gui_tank_team"));
    assert_eq!(crate::testkit::world_bytes(&w), before, "selection and preview are read-only");
    let xp = w.experience.army_experience[owner as usize];
    apply(&mut w, owner, &action);
    let parent = w.equipment.equipment_designs[owner as usize].last().unwrap().clone();
    assert_eq!(parent.design_team, Some(org));
    assert_eq!(w.experience.army_experience[owner as usize], xp - cost);
    state.click(&DesignerQueries::new(&w, owner), &format!("tank_parent_{}", parent.id)).unwrap();
    assert!(state.inherit_mio);
    assert!(matches!(
        state.command(&DesignerQueries::new(&w, owner)).unwrap(),
        Action::LandDesign { organization: None, inherit_mio: true, .. }
    ));
    state.click(&DesignerQueries::new(&w, owner), "tank_mio_none").unwrap();
    let action = state.command(&DesignerQueries::new(&w, owner)).unwrap();
    assert!(matches!(&action, Action::LandDesign { organization: None, inherit_mio: false, .. }));
    apply(&mut w, owner, &action);
    assert_eq!(w.equipment.equipment_designs[owner as usize].last().unwrap().design_team, None);
    state.click(&DesignerQueries::new(&w, owner), "tank_mio_inherit").unwrap();
    assert!(state.inherit_mio);
    state.click(&DesignerQueries::new(&w, owner), "tank_new").unwrap();
    assert!(state.parent.is_none() && state.mio.is_none() && !state.deriving);
    state.click(&DesignerQueries::new(&w, owner), "tank_mio_pick_gui_tank_team").unwrap();
    w.production.mio.mios.retain(|m| m.org != org);
    assert!(state.command(&DesignerQueries::new(&w, owner)).is_err(), "stale teams cannot submit");
    assert!(state.click(&DesignerQueries::new(&w, owner), "tank_mio_pick_missing").is_err());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn gui_draft_command_pays_exact_xp_and_roundtrips_a_producible_new_model() {
    let Some((mut w, owner, mut state)) = fixture() else { return };
    let before = aoww_core::sim::world_day::checksum(&w);
    state.click(&DesignerQueries::new(&w, owner), "tank_upgrade_tank_nsb_engine_upgrade:1").unwrap();
    state.click(&DesignerQueries::new(&w, owner), "tank_upgrade_tank_nsb_armor_upgrade:1").unwrap();
    let (plan, cost, _) = state.preview(&DesignerQueries::new(&w, owner)).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "staging and preview are read-only");
    let xp = w.experience.army_experience[owner as usize];
    let stock = w.equipment.stockpiles[owner as usize];
    let count = w.equipment.equipment_designs[owner as usize].len();
    let action = state.click(&DesignerQueries::new(&w, owner), "tank_save").unwrap().unwrap();
    apply(&mut w, owner, &action);
    assert_eq!(w.equipment.equipment_designs[owner as usize].len(), count + 1);
    assert_eq!(w.experience.army_experience[owner as usize], xp - cost);
    assert_eq!(w.equipment.stockpiles[owner as usize], stock);
    let design = w.equipment.equipment_designs[owner as usize].last().unwrap().clone();
    assert_eq!(design.plan, plan);
    let mut production = super::super::production_ui::ProductionUi::default();
    production.open_picker(Some(super::super::production_ui::Category::Armor), None);
    let commands = crate::query::economy_ui::production_selection_commands(
        &crate::query::RULES,
        &w,
        owner,
        production.picker.map(|c| c.core()),
        production.target_line,
        super::super::production_ui::Choice::Model(design.id),
    )
    .unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &commands);
    assert!(w.production.production_lines[owner as usize].iter().any(|line| line.design_id == design.id));
    let path = crate::testkit::TempSave::new("gui-tank");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let (mut loaded, _, _) = fixture().unwrap();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(aoww_core::sim::equipment_designs::equipment_design(&loaded, aoww_types::CountryId(owner), design.id).unwrap().plan, plan);
    assert_eq!(loaded.experience.army_experience[owner as usize], xp - cost);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn deriving_creates_a_new_id_and_keeps_the_parent_and_existing_line() {
    let Some((mut w, owner, state)) = fixture() else { return };
    let action = state.command(&DesignerQueries::new(&w, owner)).unwrap();
    apply(&mut w, owner, &action);
    let parent = w.equipment.equipment_designs[owner as usize].last().unwrap().clone();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(crate::sim::EconomyCommand::AddDesignProduction {
            owner: CountryId(owner),
            design_id: parent.id,
            factories: 1,
        })],
    );
    let mut draft = TankUi::open(&DesignerQueries::new(&w, owner));
    draft.click(&DesignerQueries::new(&w, owner), &format!("tank_parent_{}", parent.id)).unwrap();
    assert_eq!(draft.plan(&DesignerQueries::new(&w, owner)).unwrap(), parent.plan);
    draft.click(&DesignerQueries::new(&w, owner), "tank_slot_main_armament_slot").unwrap();
    draft.click(&DesignerQueries::new(&w, owner), "tank_module_pick_tank_small_cannon_2").unwrap();
    let action = draft.command(&DesignerQueries::new(&w, owner)).unwrap();
    apply(&mut w, owner, &action);
    let child = w.equipment.equipment_designs[owner as usize].last().unwrap();
    assert_ne!(child.id, parent.id);
    assert!(child.version > parent.version);
    assert_eq!(aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(owner), parent.id).unwrap().plan, parent.plan);
    assert!(w.production.production_lines[owner as usize].iter().any(|line| line.design_id == parent.id));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn queued_design_is_revalidated_for_xp_technology_duplicate_name_and_invalid_owner() {
    let Some((mut w, owner, state)) = fixture() else { return };
    let action = state.command(&DesignerQueries::new(&w, owner)).unwrap();
    let xp = w.experience.army_experience[owner as usize];
    w.experience.army_experience[owner as usize] = 0;
    assert!(state.command(&DesignerQueries::new(&w, owner)).is_err());
    let before = aoww_core::sim::world_day::checksum(&w);
    apply(&mut w, owner, &action);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    w.experience.army_experience[owner as usize] = xp;
    w.research.researched[owner as usize].fill(false);
    let before = aoww_core::sim::world_day::checksum(&w);
    apply(&mut w, owner, &action);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    w.research.researched[owner as usize].fill(true);
    apply(&mut w, owner, &action);
    let before = aoww_core::sim::world_day::checksum(&w);
    apply(&mut w, owner, &action);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "duplicate submission does not charge again");
    assert!(matches!(&action, Action::LandDesign { inherit_mio: true, .. }));
    apply(&mut w, crate::sim::NONE, &action);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn candidates_use_real_slot_rules_and_locked_modules_have_no_click_target() {
    let Some((mut w, owner, mut state)) = fixture() else { return };
    state.click(&DesignerQueries::new(&w, owner), "tank_slot_main_armament_slot").unwrap();
    assert!(!state.candidates(&DesignerQueries::new(&w, owner)).iter().any(|(id, _)| id == "tank_radio_1"));
    let gate = w.st.tech.techs.iter().position(|t| t.id == "interwar_artillery").unwrap();
    w.research.researched[owner as usize][gate] = false;
    assert!(state.candidates(&DesignerQueries::new(&w, owner)).iter().any(|(id, unlocked)| id == "tank_small_cannon_2" && !unlocked));
    assert!(state.click(&DesignerQueries::new(&w, owner), "tank_module_pick_tank_small_cannon_2").is_err());
    let mut ui = Ui::new(
        std::path::Path::new("."),
        crate::assets::gfx::GfxDb::default(),
        crate::assets::loc::Loc { language: "l_english".into(), entries: Default::default() },
    );
    let mut canvas = Image::new(1280, 800);
    ui.hits.push(Hit { name: "save_button".into(), rect: Rect { x: 0.0, y: 0.0, w: 80.0, h: 20.0 } });
    state.page = state.candidates(&DesignerQueries::new(&w, owner)).iter().position(|(id, _)| id == "tank_small_cannon_2").unwrap() / PAGE;
    draw(&mut ui, &mut canvas, &state, &DesignerQueries::new(&w, owner));
    assert!(!ui.hits.iter().any(|h| h.name == "save_button" || h.name == "tank_module_pick_tank_small_cannon_2" || h.name == "tank_save"));
    assert!(ui.hits.iter().any(|h| h.name == "tank_background"));
    assert!(ui.hits.iter().all(|h| h.rect.x >= 0.0 && h.rect.y >= 0.0 && h.rect.x + h.rect.w <= 1280.0 && h.rect.y + h.rect.h <= 800.0));
    state.click(&DesignerQueries::new(&w, owner), "tank_module_pick_empty").unwrap();
    assert!(!state.plan(&DesignerQueries::new(&w, owner)).unwrap().complete);
    assert!(state.command(&DesignerQueries::new(&w, owner)).is_err());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn upgrade_gates_reset_and_name_editing_do_not_mutate_the_world() {
    let Some((mut w, owner, mut state)) = fixture() else { return };
    let gate = w.st.tech.techs.iter().position(|t| t.id == "engine_tech_1").unwrap();
    w.research.researched[owner as usize][gate] = false;
    for _ in 0..4 {
        state.click(&DesignerQueries::new(&w, owner), "tank_upgrade_tank_nsb_engine_upgrade:1").unwrap();
    }
    assert!(state.click(&DesignerQueries::new(&w, owner), "tank_upgrade_tank_nsb_engine_upgrade:1").is_err());
    assert_eq!(state.upgrades["tank_nsb_engine_upgrade"], 4);
    let before = aoww_core::sim::world_day::checksum(&w);
    state.click(&DesignerQueries::new(&w, owner), "tank_name").unwrap();
    state.name.clear();
    state.type_text("中文\n坦克");
    assert_eq!(state.name, "中文坦克");
    state.type_text(&"x".repeat(100));
    assert_eq!(state.name.chars().count(), 40);
    state.click(&DesignerQueries::new(&w, owner), "tank_reset").unwrap();
    assert!(state.modules.is_empty() && state.upgrades.is_empty() && !state.editing_name);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
}

#[test]
#[ignore = "writes isolated tank designer GPU acceptance saves"]
fn write_tank_designer_fixtures() {
    let (mut w, owner, mut state) = fixture().unwrap();
    state.name = "GUI Light Tank".into();
    state.click(&DesignerQueries::new(&w, owner), "tank_upgrade_tank_nsb_engine_upgrade:1").unwrap();
    let action = state.command(&DesignerQueries::new(&w, owner)).unwrap();
    apply(&mut w, owner, &action);
    let dir = std::path::Path::new("target/verification/tank-designer-20261002");
    std::fs::create_dir_all(dir).unwrap();
    let id = w.equipment.equipment_designs[owner as usize].last().unwrap().id;
    std::fs::write(dir.join("design-id.txt"), id.to_string()).unwrap();
    aoww_core::sim::save_state::save_to(&w, &dir.join("ready.aoww")).unwrap();
    w.experience.army_experience[owner as usize] = 0;
    aoww_core::sim::save_state::save_to(&w, &dir.join("low-xp.aoww")).unwrap();
    let gate = w.st.tech.techs.iter().position(|t| t.id == "interwar_artillery").unwrap();
    w.research.researched[owner as usize][gate] = false;
    aoww_core::sim::save_state::save_to(&w, &dir.join("locked.aoww")).unwrap();
}
