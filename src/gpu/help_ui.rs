//! The help window: the game's `tutorial_screen_1` layout reused for the
//! engine's own help — the operations and shortcuts it implements. The
//! tutorial's objectives checklist and page texts are omitted. External links
//! are removed from the runtime UI tree by the single-player layout filter.

use crate::assets::gui::Element;
use crate::assets::image::Image;
use crate::assets::ui::{Rect, Ui};
use std::collections::HashMap;

/// The game's first tutorial window, as the help container.
pub const PANEL: &str = "tutorial_screen_1";

/// Tutorial elements the help does not use (they belong to the guided
/// tutorial, not to a static reference).
pub const HIDDEN: &[&str] = &[
    "minimize",
    "objectives",
    "obj_1",
    "obj_2",
    "obj_3",
    "obj_4",
    "obj_5",
    "obj_6",
    "tut_1_text_2",
    "tut_1_text_3",
    "tut_1_text_4",
    "tut_1_text_5",
    "tut_1_text_alert",
    "tut_1_img_1",
    "tut_1_img_2",
    "tut_1_img_3",
    "tut_1_img_4",
    "tut_1_img_5",
];

/// Fills the window's text slots. The
/// overrides stay in the `Ui` afterwards; they are inert while the window is
/// not drawn and refreshed on the next open.
pub fn prepare(ui: &mut Ui) {
    ui.text_overrides.insert("tutorial_screen_1/name".into(), "ENGINE_HELP_TITLE".into());
    ui.text_overrides.insert("tutorial_screen_1/tut_1_text_1".into(), "ENGINE_HELP_BODY".into());
}

fn remove_tutorial_only(e: &mut Element) {
    e.children.retain(|child| !HIDDEN.contains(&child.name.as_str()));
    for child in &mut e.children {
        remove_tutorial_only(child);
    }
}

/// Draws the help window over whatever screen is up.
pub fn draw(ui: &mut Ui, canvas: &mut Image, windows: &HashMap<String, Element>) {
    let full = Rect { x: 0.0, y: 0.0, w: canvas.width as f32, h: canvas.height as f32 };
    if let Some(e) = windows.get(PANEL) {
        // `minimize` also exists in the construction window. Filtering this
        // copy keeps the help layout local and avoids mutating Ui::hidden.
        let mut help = e.clone();
        remove_tutorial_only(&mut help);
        ui.draw_element(canvas, &help, full);
    }
}
