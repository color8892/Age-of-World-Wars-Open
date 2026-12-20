//! The original event paper, picture and option art from `eventwindow.gui`.

use super::ui_helpers::find_mut;
use crate::assets::gui::Element;
use crate::assets::image::Image;
use crate::assets::ui::{Hit, Rect, Ui};
use crate::events::EventData;
use crate::game_data::GameData;
use crate::render::Snapshot;
use std::collections::HashMap;

fn remove_minimize(e: &mut Element) {
    e.children.retain(|child| child.name != "btn_minimize");
    for child in &mut e.children {
        remove_minimize(child)
    }
}

fn resolve(ui: &Ui, data: &GameData, player: u16, from: u16, key: &str) -> String {
    resolve_scoped(&ui.loc, data, player, from, key)
}

pub(super) fn resolve_scoped(loc: &crate::assets::loc::Loc, data: &GameData, player: u16, from: u16, key: &str) -> String {
    let text = loc.resolve(key);
    crate::assets::scripted_loc::fill(&text, &|scope| scope_name(loc, data, player, from, scope))
}

pub(super) fn scope_name(loc: &crate::assets::loc::Loc, data: &GameData, player: u16, from: u16, scope: &str) -> Option<String> {
    if scope == "FROM"
        && let Some(state) = crate::query::event_from_state(from)
    {
        return data.states.get(state).map(|state| loc.resolve(&format!("STATE_{}", state.id)));
    }
    let c = match scope {
        "ROOT" | "THIS" => Some(player),
        "FROM" => Some(from),
        tag => data.tag(tag),
    }?;
    data.countries.get(c as usize).map(|country| loc.resolve(&country.tag))
}

#[derive(Clone, Debug)]
struct OptionPart {
    index: usize,
    first: usize,
    count: usize,
    height: f32,
}

/// Native template geometry drives the description and bottom placement.
/// One logical page retains complete wrapped lines and a page of legal choices.
fn event_geometry(
    ui: &mut Ui,
    win: &Element,
    desc: &str,
    choices: &[(u16, String)],
    entry: &Element,
) -> Option<(f32, f32, f32, f32, f32, usize, usize, usize, Vec<Vec<OptionPart>>)> {
    let mid = win.children.iter().find(|e| e.name == "midsection")?;
    let description = mid.children.iter().find(|e| e.name == "Description")?;
    let bottom = win.children.iter().find(|e| e.name == "bottom_Window")?;
    let width = win.size.0.resolve(0.0, 581.0).max(1.0);
    let mid_y = mid.pos.1.resolve(0.0, 0.0);
    let desc_x = description.pos.0.resolve(width, 0.0) + description.text_offset.0;
    let desc_y = description.pos.1.resolve(0.0, 0.0) + description.text_offset.1;
    let desc_width = description.max_width.unwrap_or(width - desc_x).max(1.0);
    let font = description.font.as_deref()?;
    let face = ui.font(font)?;
    let line = face.line_height.max(1) as f32;
    let over = face.glyphs.values().map(|g| (g.yoff as f32 + g.h as f32 - line).max(0.0)).fold(0.0, f32::max);
    let max_height = description.max_height.unwrap_or(230.0).max(line + over);
    let per = aoww_types::cast::f32_to_usize(((max_height - over) / line).floor().max(1.0));
    let mut measure = Image::new(1, 1);
    let saved = ui.labels.len();
    let lines = ui.draw_text_page(
        &mut measure,
        font,
        desc,
        Rect { x: 0.0, y: 0.0, w: desc_width, h: max_height },
        crate::assets::gui::TextAlign::Left,
        true,
        0,
        0,
    );
    ui.labels.truncate(saved);
    let text_h = ((lines.min(per) as f32) * line + over).max(line);
    let original_mid = mid.size.1.resolve(0.0, 0.0).max(0.0);
    let mid_height = original_mid.max(desc_y + text_h);
    let bottom_y = mid_y + mid_height;
    // Four native rows define the page budget. Tall captions are split on
    // measured wrapped-line boundaries; every segment retains the original id.
    let name = entry.children.iter().find(|e| e.name == "Name")?;
    let option_font = name.font.as_deref()?;
    let face = ui.font(option_font)?;
    let option_line = face.line_height.max(1) as f32;
    let option_over = face.glyphs.values().map(|g| (g.yoff as f32 + g.h as f32 - option_line).max(0.0)).fold(0.0, f32::max);
    let option_width = name.max_width.unwrap_or(300.0).max(1.0);
    let row = entry.size.1.resolve(0.0, 47.0).max(option_line + option_over);
    let budget = row * 4.0;
    let max_lines = aoww_types::cast::f32_to_usize(((budget - option_over) / option_line).floor().max(1.0));
    let mut option_pages: Vec<Vec<OptionPart>> = Vec::new();
    let mut page = Vec::new();
    let mut used = 0.0;
    for (index, (_, caption)) in choices.iter().enumerate() {
        let n = ui
            .draw_text_page(
                &mut measure,
                option_font,
                caption,
                Rect { x: 0.0, y: 0.0, w: option_width, h: option_line },
                crate::assets::gui::TextAlign::Centre,
                true,
                0,
                0,
            )
            .max(1);
        ui.labels.truncate(saved);
        let mut first = 0;
        while first < n {
            let count = (n - first).min(max_lines);
            let h = (count as f32 * option_line + option_over).max(row);
            if !page.is_empty() && (page.len() == 4 || used + h > budget + 0.01) {
                option_pages.push(std::mem::take(&mut page));
                used = 0.0;
            }
            page.push(OptionPart { index, first, count, height: h });
            used += h;
            first += count;
            if first < n {
                option_pages.push(std::mem::take(&mut page));
                used = 0.0;
            }
        }
    }
    if !page.is_empty() {
        option_pages.push(page);
    }

    let grid = bottom.children.iter().find(|e| e.name == "options_grid")?;
    let grid_y = grid.pos.1.resolve(0.0, 0.0).max(0.0);
    let bottom_height = bottom.size.1.resolve(0.0, 206.0).max(grid_y + budget + 24.0);
    let height = (bottom_y + bottom_height).max(win.size.1.resolve(0.0, 0.0)).ceil();
    let pages = lines.div_ceil(per).max(option_pages.len()).max(1);
    Some((width, height, mid_y, mid_height, desc_width, per, lines, pages, option_pages))
}
fn event_content(
    ui: &Ui,
    snap: &Snapshot,
    events: &EventData,
    data: &GameData,
    player: u16,
) -> Option<(String, String, Vec<(u16, String)>, Option<String>, bool)> {
    if let Some((event, from)) = snap.player_event {
        let def = events.events.get(event as usize)?;
        let choices = snap
            .player_event_choices
            .iter()
            .filter_map(|&id| def.options.get(id as usize).map(|c| (id, resolve(ui, data, player, from, &c.name))))
            .collect();
        return Some((
            resolve(ui, data, player, from, &def.title),
            resolve(ui, data, player, from, &def.desc),
            choices,
            def.picture.clone(),
            def.news,
        ));
    }
    let event = snap.operative_event.as_ref()?;
    Some((
        operative_text(ui, data, event, &event.title),
        operative_text(ui, data, event, &event.desc),
        event.choices.iter().map(|c| (c.index, operative_text(ui, data, event, &c.name))).collect(),
        event.picture.clone(),
        false,
    ))
}
pub fn page_count(
    ui: &mut Ui,
    windows: &HashMap<String, Element>,
    snap: &Snapshot,
    events: &EventData,
    data: &GameData,
    player: u16,
) -> usize {
    let Some((_, desc, choices, _, news)) = event_content(ui, snap, events, data, player) else {
        return 1;
    };
    let Some(win) = windows.get(if news { "EventWindow_News" } else { "EventWindow" }) else {
        return 1;
    };
    let Some(entry) = windows.get("event_option_entry") else {
        return 1;
    };
    event_geometry(ui, win, &desc, &choices, entry).map_or(1, |g| g.7)
}
pub fn draw(
    ui: &mut Ui,
    canvas: &mut Image,
    windows: &HashMap<String, Element>,
    snap: &Snapshot,
    events: &EventData,
    data: &GameData,
    player: u16,
    scroll: usize,
) {
    use crate::assets::gui::{Anchor, Len, TextAlign};
    let Some((title, desc, choices, picture, news)) = event_content(ui, snap, events, data, player) else {
        return;
    };
    let Some(mut win) = windows.get(if news { "EventWindow_News" } else { "EventWindow" }).cloned() else {
        return;
    };
    let Some(entry) = windows.get("event_option_entry") else {
        return;
    };
    let Some((width, height, mid_y, mid_height, desc_width, per, lines, pages, option_pages)) =
        event_geometry(ui, &win, &desc, &choices, entry)
    else {
        return;
    };
    let page = scroll.min(pages - 1);
    let desc_page = page.min(lines.div_ceil(per).saturating_sub(1));
    let option_page = page.min(option_pages.len().saturating_sub(1));
    for px in canvas.rgba.as_chunks_mut::<4>().0 {
        px.copy_from_slice(&[0, 0, 0, 150]);
    }
    ui.clear_controls();
    remove_minimize(&mut win);
    if let (Some(picture), Some(icon)) = (&picture, find_mut(&mut win, "event_picture")) {
        icon.sprite = Some(picture.clone());
    }
    let (desc_x, desc_y, font) = match find_mut(&mut win, "Description") {
        Some(d) => {
            (d.pos.0.resolve(width, 0.0) + d.text_offset.0, d.pos.1.resolve(0.0, 0.0) + d.text_offset.1, d.font.clone().unwrap_or_default())
        }
        None => return,
    };
    if let Some(mid) = find_mut(&mut win, "midsection") {
        mid.size.1 = Len::Px(mid_height);
    }
    if let Some(bottom) = find_mut(&mut win, "bottom_Window") {
        bottom.pos.1 = Len::Px(mid_y + mid_height);
        bottom.size.1 = Len::Px(height - mid_y - mid_height);
    }
    win.pos = (Len::Px(0.0), Len::Px(0.0));
    win.orientation = Anchor(0.0, 0.0);
    win.origo = Anchor(0.0, 0.0);
    win.size = (Len::Px(width), Len::Px(height));
    let old_title = ui.text_overrides.insert("Title".into(), title);
    let hidden = ui.hidden.insert("Description".into());
    ui.clickable.insert("options_grid".into());
    let mut paper = Image::new(aoww_types::cast::f32_to_u32(width.ceil()), aoww_types::cast::f32_to_u32(height.ceil()));
    ui.draw_element(&mut paper, &win, Rect { x: 0.0, y: 0.0, w: width, h: height });
    ui.clickable.remove("options_grid");
    if hidden {
        ui.hidden.remove("Description");
    }
    ui.draw_text_page(
        &mut paper,
        &font,
        &desc,
        Rect { x: desc_x, y: mid_y + desc_y, w: desc_width, h: mid_height - desc_y },
        TextAlign::Left,
        true,
        desc_page * per,
        per,
    );
    if let Some(position) = ui.hits.iter().position(|h| h.name == "options_grid") {
        let grid = ui.hits.remove(position).rect;
        let mut y = grid.y;
        if let Some(parts) = option_pages.get(option_page) {
            for part in parts {
                let Some((option, name)) = choices.get(part.index) else { continue };
                let mut item = entry.clone();
                let Some(caption) = find_mut(&mut item, "Name") else { continue };
                let Some(font) = caption.font.clone() else { continue };
                let align = caption.align;
                let option_width = caption.max_width.unwrap_or(300.0).max(1.0);
                let left = caption.pos.0.resolve(0.0, 0.0).max(0.0) + caption.text_offset.0.max(0.0);
                let top = caption.pos.1.resolve(0.0, 0.0) + caption.text_offset.1;
                let item_width = option_width + left * 2.0;
                item.size = (Len::Px(item_width), Len::Px(part.height));
                let rect = Rect { x: grid.x, y, w: item_width, h: part.height };
                let was_hidden = ui.hidden.insert("Name".into());
                ui.draw_element(&mut paper, &item, rect);
                if was_hidden {
                    ui.hidden.remove("Name");
                }
                ui.draw_text_page(
                    &mut paper,
                    &font,
                    name,
                    Rect { x: rect.x + left, y: rect.y + top, w: option_width, h: part.height },
                    align,
                    true,
                    part.first,
                    part.count,
                );
                ui.hits.push(Hit {
                    name: format!("{}_event_option_{option}", if snap.player_event.is_some() { "player" } else { "operative" })
                        .replace("player_event_option_", "event_option_"),
                    rect,
                });
                y += part.height;
            }
        }
    }
    if pages > 1 {
        ui.draw_text(
            &mut paper,
            "hoi_16mbs",
            &format!(
                "Text {} / {} · Choices {} / {}",
                desc_page + 1,
                lines.div_ceil(per).max(1),
                option_page + 1,
                option_pages.len().max(1)
            ),
            Rect { x: width - 175.0, y: height - 22.0, w: 170.0, h: 20.0 },
            TextAlign::Right,
            false,
        );
    }
    restore_override(ui, "Title", old_title);
    // Fit the complete native paper, then transform every hit and recorded label
    // by exactly the same scale. UI viewport scaling happens later, once.
    let scale = (canvas.width as f32 / width).min(canvas.height as f32 / height).clamp(0.0, 1.0);
    if scale <= 0.0 {
        return;
    }
    let x = (canvas.width as f32 - width * scale) / 2.0;
    let y = (canvas.height as f32 - height * scale) / 2.0;
    // paper is already premultiplied by Ui's compositor. Apply the same
    // source-over rule as Viewport::blend; sprite blit would multiply alpha twice.
    for dy in 0..canvas.height {
        for dx in 0..canvas.width {
            let fx = (dx as f32 + 0.5 - x) / scale;
            let fy = (dy as f32 + 0.5 - y) / scale;
            if fx < 0.0 || fy < 0.0 || fx >= width || fy >= height {
                continue;
            }
            let pixel =
                paper.pixel(aoww_types::cast::f32_to_u32(fx).min(paper.width - 1), aoww_types::cast::f32_to_u32(fy).min(paper.height - 1));
            let at = ((dy * canvas.width + dx) * 4) as usize;
            let inv = 255 - u32::from(pixel[3]);
            if let Some(dst) = canvas.rgba.get_mut(at..at + 4) {
                for (dst_c, &src_c) in dst.iter_mut().zip(&pixel) {
                    *dst_c = aoww_types::cast::to_u8((u32::from(src_c) + u32::from(*dst_c) * inv / 255).min(255));
                }
            }
        }
    }
    let transform = |r: &mut Rect| {
        r.x = x + r.x * scale;
        r.y = y + r.y * scale;
        r.w *= scale;
        r.h *= scale;
    };
    for h in &mut ui.hits {
        transform(&mut h.rect);
    }
    for (_, r) in &mut ui.labels {
        transform(r);
    }
    #[expect(clippy::iter_over_hash_type, reason = "applies the same transform to every rectangle")]
    for (r, _, _) in ui.control_states.values_mut() {
        transform(r);
    }
}

fn restore_override(ui: &mut Ui, key: &str, previous: Option<String>) {
    if let Some(text) = previous {
        ui.text_overrides.insert(key.into(), text);
    } else {
        ui.text_overrides.remove(key);
    }
}

pub fn click(button: &str) -> Option<u16> {
    button.strip_prefix("event_option_")?.parse().ok()
}

pub fn operative_click(button: &str) -> Option<u16> {
    button.strip_prefix("operative_event_option_")?.parse().ok()
}

fn operative_text(ui: &Ui, data: &GameData, event: &crate::view::operative_events::OperativeEventView, key: &str) -> String {
    let mut event = event.clone();
    event.from_agency = event.from_agency.as_ref().map(|key| ui.loc.resolve(key));
    event.actor_name = ui.loc.resolve(&event.actor_name);
    event.fill_text(
        &ui.loc.operative_pronouns(&ui.loc.resolve(key), event.actor_gender),
        &|id, function| {
            let Some(country) = data.countries.get(id as usize) else { return String::new() };
            let key = if function == "GetAdjective" { format!("{}_ADJ", country.tag) } else { country.tag.clone() };
            ui.loc.resolve(&key)
        },
        &|id| ui.loc.resolve(&format!("STATE_{id}")),
    )
}

#[cfg(test)]
#[path = "event_ui_operative_event_tests.rs"]
mod operative_event_tests;

#[cfg(test)]
#[path = "event_ui_event_presentation_regressions_tests.rs"]
mod event_presentation_regressions;
