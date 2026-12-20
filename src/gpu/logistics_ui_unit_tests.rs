use super::{LAST_PAGE, PAGE_SIZE, equipment_from_button, supply_shortage};
use crate::render::Snapshot;

#[test]
fn supply_shortage_counts_only_player_provinces_and_selects_worst_coverage() {
    let snap = Snapshot {
        controller: vec![1, 1, 2, 1],
        supply: vec![80, 50, 0, 0],
        supply_demand: vec![100, 200, 50, 0],
        supply_ratio: vec![800, 250, 0, 1000],
        ..Snapshot::default()
    };
    assert_eq!(supply_shortage(&snap, 1), (2, Some(1)));
    assert_eq!(supply_shortage(&snap, 2), (1, Some(2)));
    assert_eq!(supply_shortage(&snap, 3), (0, None));
}

#[test]
fn equipment_rows_route_to_their_production_type() {
    assert_eq!(equipment_from_button("logistics_equipment_0"), Some(crate::sim::EquipmentType::InfantryWeapons));
    assert_eq!(equipment_from_button("logistics_equipment_3"), Some(crate::sim::EquipmentType::Tanks));
    assert_eq!(equipment_from_button("logistics_equipment_5"), Some(crate::sim::EquipmentType::AntiTank));
    assert_eq!(equipment_from_button("logistics_equipment_9"), Some(crate::sim::EquipmentType::ArmoredCar));
    assert_eq!(equipment_from_button(&format!("logistics_equipment_{}", crate::sim::KINDS)), None);
    assert_eq!(equipment_from_button("logistics_equipment_invalid"), None);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn original_logistics_rows_have_live_production_links() {
    let Some(dir) = crate::testkit::game_dir() else { return };
    let (mut ui, windows) = super::super::new_ui(&dir, "simp_chinese");
    super::hide_unsupported(&mut ui);
    let defaults = Snapshot::default();
    let snap = Snapshot {
        stockpiles: vec![[100; crate::sim::KINDS]],
        production_lines: vec![vec![]],
        equipment_need_field: [20; crate::sim::KINDS],
        equipment_need_training: [10; crate::sim::KINDS],
        equipment_need: [30; crate::sim::KINDS],
        ..defaults
    };
    let mut canvas = crate::assets::image::Image::new(1600, 900);
    let screen = crate::assets::ui::Rect { x: 0.0, y: 0.0, w: 1600.0, h: 900.0 };
    super::set_summary(&mut ui, &snap, 0);
    ui.draw_element(&mut canvas, windows.get(super::PANEL).unwrap(), screen);
    super::draw(&mut ui, &mut canvas, &windows, &snap, 0, None, 0);
    assert!(!ui.hits.iter().any(|h| h.name == "logistics_equipment_5"));
    assert!(ui.hits.iter().any(|h| h.name == "logistics_page_next"));
    for i in 0..PAGE_SIZE {
        let name = format!("logistics_equipment_{i}");
        assert!(ui.hits.iter().any(|h| h.name == name && h.rect.w > 0.0 && h.rect.h > 0.0), "missing {name}");
    }
    for page in 1..=LAST_PAGE {
        ui.clear_controls();
        super::set_summary(&mut ui, &snap, 0);
        ui.draw_element(&mut canvas, windows.get(super::PANEL).unwrap(), screen);
        super::draw(&mut ui, &mut canvas, &windows, &snap, 0, None, page);
        for i in 0..crate::sim::KINDS {
            let name = format!("logistics_equipment_{i}");
            let hit = ui.hits.iter().find(|h| h.name == name);
            if i / PAGE_SIZE == page {
                assert!(
                    hit.is_some_and(|h| h.rect.w > 0.0 && h.rect.h > 0.0 && h.rect.y + h.rect.h < 590.0),
                    "missing or overlapping summary: {name}"
                );
            } else {
                assert!(hit.is_none(), "row from another page: {name}");
            }
        }
        assert_eq!(super::page_from_button("logistics_page_next", page), Some((page + 1).min(LAST_PAGE)));
    }
    assert_eq!(super::page_from_button("logistics_page_next", 0), Some(1));
    assert_eq!(super::page_from_button("logistics_page_next", LAST_PAGE), Some(LAST_PAGE));
    assert_eq!(super::page_from_button("logistics_page_prev", 0), Some(0));
}
