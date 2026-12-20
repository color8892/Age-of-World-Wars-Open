use super::*;
use crate::assets::gui::Element;

fn names<'a>(e: &'a Element, out: &mut Vec<&'a str>) {
    out.push(&e.name);
    for child in &e.children {
        names(child, out);
    }
}

#[test]
fn secondary_panels_are_reachable_from_the_status_bar() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("ui");
    let windows = crate::assets::gui::load_all(&root);
    let mut present = Vec::new();
    names(&windows["bottombar"], &mut present);
    for (button, panel) in
        [("decisionview_button", super::super::decision_ui::PANEL), ("intel_agency_button", super::super::intelligence_ui::PANEL)]
    {
        assert!(present.contains(&button), "bottombar lacks {button}");
        assert_eq!(super::super::panel_for(button), Some(panel));
    }
}

#[test]
fn every_item_opens_its_panel_and_has_all_four_elements_and_both_icons() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("ui");
    let gfx = crate::assets::gfx::load(&root);
    let windows = crate::assets::gui::load_all(&root);
    let mut present = Vec::new();
    names(&windows["topbar"], &mut present);
    for &(button, panel, icon) in ITEMS {
        assert_eq!(super::super::panel_for(button), Some(panel), "{button} must open the panel the bar lights");
        for part in [button.to_owned(), format!("{button}_indicator"), format!("{button}_icon"), format!("{button}_label")] {
            assert!(present.contains(&part.as_str()), "topbar lacks {part}");
        }
        for sprite in [format!("GFX_m3_icon_{icon}"), format!("GFX_m3_icon_{icon}_selected")] {
            assert!(gfx.sprites.contains_key(&sprite), "{sprite} is not defined");
        }
    }
}
