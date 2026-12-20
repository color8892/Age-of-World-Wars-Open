use super::*;
fn loc() -> crate::assets::loc::Loc {
    crate::assets::loc::Loc { language: "english".into(), entries: Default::default() }
}
fn view() -> ArmyAbilitiesPanel {
    use crate::view::army_abilities::{ArmyAbilityScopeView, ArmyAbilityView};
    ArmyAbilitiesPanel {
        owner: 0,
        hour: 0,
        command_power: 10_000,
        scopes: vec![
            ArmyAbilityScopeView {
                kind: "army".into(),
                id: 1,
                name: "Actual Army".into(),
                commander: Some(0),
                commander_name_key: Some("Commander".into()),
                battalions: 3,
                abilities: vec![ArmyAbilityView {
                    id: "glider_planes".into(),
                    name_key: "ABILITY_GLIDER_PLANES".into(),
                    description_key: String::new(),
                    cost_cp: Some(30),
                    duration_hours: Some(168),
                    active_hours_left: 0,
                    cooldown_hours_left: 0,
                    strength_per_mille: 0,
                    blocked: None,
                    unsupported_modifiers: Vec::new(),
                }],
            },
            ArmyAbilityScopeView {
                kind: "group".into(),
                id: 2,
                name: "Actual Group".into(),
                commander: Some(1),
                commander_name_key: Some("Marshal".into()),
                battalions: 3,
                abilities: Vec::new(),
            },
        ],
    }
}
#[test]
fn ability_menu_requests_actual_scope_once_and_keeps_pending_across_close() {
    let army = ArmyAbilityScope::Army(1);
    let mut state = ArmyAbilitiesUi::default();
    state.refresh(view(), 1, &loc());
    state.handle_action("army_abilities_open");
    let index = state.view.scopes[0].abilities.iter().position(|a| a.id == "glider_planes").unwrap();
    state.handle_action(&format!("army_abilities_use_{index}"));
    assert!(matches!(state.requested,Some(Pending::Activate {scope,..}) if scope==army));
    state.pending = state.requested.take();
    state.handle_action(&format!("army_abilities_use_{index}"));
    assert!(state.requested.is_none());
    state.handle_action("army_abilities_close");
    assert!(!state.open && state.pending.is_some());
    state.handle_action("army_abilities_open");
    state.handle_action("army_abilities_scope_1");
    assert_eq!(state.scope, 1);
    assert!(state.pending.is_some());
}
#[test]
fn ability_overlay_blocks_underlying_hits_and_disabled_activation_has_no_hit() {
    let army = ArmyAbilityScope::Army(1);
    let mut state = ArmyAbilitiesUi::default();
    state.refresh(view(), 1, &loc());
    state.open = true;
    state.pending = Some(Pending::Activate { scope: army, ability: "glider_planes".into() });
    let mut ui = Ui::new(std::path::Path::new("missing-ability-ui"), Default::default(), loc());
    ui.hits.push(Hit { name: "underlying_army_command".into(), rect: Rect { x: 0.0, y: 0.0, w: 1280.0, h: 720.0 } });
    let mut canvas = Image::new(1280, 720);
    draw(&mut ui, &mut canvas, &state);
    assert_eq!(ui.hits[0].name, "army_abilities_backdrop");
    assert!(ui.hits.iter().all(|h| h.name != "underlying_army_command" && !h.name.starts_with("army_abilities_use_")));
    assert!(ui.hits.iter().any(|h| h.name == "army_abilities_close"));
    assert_eq!(canvas.pixel(140, 88), [26, 29, 27, 255]);
    assert!(ui.control_states.iter().filter(|(id, _)| id.starts_with("army_abilities_use_")).all(|(_, (_, enabled, _))| !*enabled));
}
