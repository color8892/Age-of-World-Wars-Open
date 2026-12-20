use super::{EquipmentType, ProductionLine, retool_anonymous, retool_native};

fn active_line() -> ProductionLine {
    ProductionLine {
        equipment_type: EquipmentType::InfantryWeapons,
        design_id: 7,
        progress: 350,
        remaining: Some(10),
        efficiency: 850,
        ..Default::default()
    }
}

#[test]
fn same_model_preserves_the_current_run() {
    let mut line = active_line();
    retool_native(&mut line, EquipmentType::InfantryWeapons, 7, 100, 400);
    assert_eq!(line, active_line());
    retool_anonymous(&mut line, EquipmentType::InfantryWeapons, 100);
    assert_eq!(line, active_line());
}

#[test]
fn new_design_keeps_at_least_the_starting_efficiency() {
    for (kept, expected) in [(400, 400), (100, 100), (50, 100)] {
        let mut line = active_line();
        retool_native(&mut line, EquipmentType::Artillery, 8, 100, kept);
        assert_eq!((line.equipment_type, line.design_id), (EquipmentType::Artillery, 8));
        assert_eq!((line.progress, line.remaining, line.efficiency), (0, None, expected));
    }
}

#[test]
fn switching_to_anonymous_resets_progress_only_for_named_designs() {
    for (design_id, expected) in [(7, 0), (0, 350)] {
        let mut line = ProductionLine { design_id, ..active_line() };
        retool_anonymous(&mut line, EquipmentType::Train, 100);
        assert_eq!((line.equipment_type, line.design_id), (EquipmentType::Train, 0));
        assert_eq!((line.progress, line.remaining, line.efficiency), (expected, None, 100));
    }
}
