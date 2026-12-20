use super::*;

fn line(id: u32, kind: LineKind) -> BattlePlanLineView {
    BattlePlanLineView { id, kind, active: false, path: vec![1], border_enemy: None }
}

#[test]
fn battle_plan_ui_parent_cycle_excludes_ineligible_lines_and_returns_to_auto() {
    let lines = vec![
        line(9, LineKind::Fallback),
        line(7, LineKind::Offensive),
        line(2, LineKind::Front),
        line(4, LineKind::Spearhead),
        line(5, LineKind::AreaDefense),
    ];
    let mut draw = PlanDraw::new(LineKind::Offensive);
    assert!(draw.cycle_parent(&lines));
    assert_eq!(draw.parent, Some(2));
    draw.cycle_parent(&lines);
    assert_eq!(draw.parent, Some(7));
    draw.cycle_parent(&lines);
    assert_eq!(draw.parent, None);
    draw.parent = Some(99);
    draw.cycle_parent(&lines);
    assert_eq!(draw.parent, None);
    let mut fallback = PlanDraw::new(LineKind::Fallback);
    assert!(!fallback.cycle_parent(&lines));
    assert!(!fallback.uses_border());
}

#[test]
fn battle_plan_ui_area_keeps_only_picked_provinces_and_advance_inherits_selection() {
    let mut area = PlanDraw::new(LineKind::AreaDefense);
    area.points = vec![2, 9];
    assert_eq!(area.preview_points(9), vec![2, 9]);
    assert_eq!(area.preview_points(20), vec![2, 9, 20]);
    let action = area.action(&[10, 11]);
    assert!(matches!(action, Action::BattlePlanCreate { line_kind, points, divisions, parent: None }
            if line_kind == "area_defense" && points == vec![2, 9] && divisions == vec![10, 11]));
    let mut advance = PlanDraw::new(LineKind::Spearhead);
    advance.points = vec![12];
    advance.parent = Some(7);
    assert!(matches!(advance.action(&[10, 11]),
            Action::BattlePlanCreate { line_kind, divisions, parent: Some(7), .. }
                if line_kind == "spearhead" && divisions.is_empty()));
}
