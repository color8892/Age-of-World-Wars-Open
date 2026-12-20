//! The politics panel (`countrypoliticsview.gui`) filled from the
//! simulation: the leader, ruling ideology and elections, the focus under
//! way, national spirits, laws with the game's law picker, and party
//! popularity.

use super::frontend::CountryInfo;
use super::ui_helpers::{find_mut, keyed, layout_of};
use crate::assets::gui::{Element, Len};
use crate::assets::image::Image;
use crate::assets::ui::{Hit, Rect, Ui};
use crate::game_data::PARTIES;
use crate::render::Snapshot;
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;

/// The panel's window name.
pub const PANEL: &str = "countrypoliticsview";

/// Party colours from `common/ideologies` (`PARTIES` order).
pub fn load_colors(game_dir: &Path) -> [[u8; 3]; 4] {
    let mut out = [[124, 124, 124]; 4];
    let Ok(rd) = std::fs::read_dir(game_dir.join("common/ideologies")) else { return out };
    for f in rd.flatten() {
        let Ok(src) = crate::pdx::read_text(&f.path()) else { continue };
        let (root, _) = crate::pdx::parse(&src);
        let Some(list) = root.get_block("ideologies") else { continue };
        for (i, party) in PARTIES.iter().enumerate() {
            let rgb: Vec<u8> = list
                .get_block(party)
                .and_then(|b| b.get_block("color"))
                .map(|c| c.items.iter().filter_map(|x| x.value.as_str()?.parse().ok()).collect())
                .unwrap_or_default();
            if rgb.len() == 3
                && let (Some(slot), Some(&[r, g, b])) = (out.get_mut(i), rgb.first_chunk::<3>())
            {
                *slot = [r, g, b];
            }
        }
    }
    out
}

/// The panel's own state: the law group whose picker is open.
#[derive(Default)]
pub struct PoliticsUi {
    /// Vertical offset of the main panel body in pixels.
    pub scroll: f32,
    pub picker: Option<String>,
    pub advisor_picker: Option<u32>,
    pub advisor_scroll: usize,
    pub subjects_open: bool,
    pub subject_scroll: usize,
    pub exiles_open: bool,
    pub exile_scroll: usize,
    pub exile_air_picker: Option<u16>,
    pub exile_air_page: usize,
}

/// One subject shown in the original manage-subjects window.
pub struct SubjectRow {
    pub country: u16,
    pub tag: String,
    pub name: String,
    pub autonomy_state: String,
    pub freedom: u16,
    pub flag: Option<Rc<Image>>,
}

pub fn subject_rows(
    subjects: &[crate::view::government::SubjectView],
    front: &mut super::frontend::Frontend,
    game_dir: &Path,
    loc: &crate::assets::loc::Loc,
) -> Vec<SubjectRow> {
    subjects
        .iter()
        .map(|s| SubjectRow {
            country: s.appearance.country,
            flag: front.live_flag(game_dir, &s.appearance),
            name: super::labels::country_name(loc, Some(&s.appearance)),
            tag: s.appearance.original_tag.clone(),
            autonomy_state: s.autonomy_state.clone(),
            freedom: s.freedom,
        })
        .collect()
}

/// One government in exile shown in the original manage-exiles window.
pub struct ExileRow {
    pub country: u16,
    pub tag: String,
    pub name: String,
    pub legitimacy: f64,
    pub manpower: i64,
    pub capitulated: bool,
    pub liberated: bool,
    pub can_reinstate: bool,
    /// The player hosts it; while it is capitulated its button sends equipment instead.
    pub hosted_by_viewer: bool,
    pub can_equip: bool,
    /// Rewards reached: division recruitment, air wings, then each army leader level.
    pub divisions_unlocked: bool,
    pub air_unlocked: bool,
    pub air_recruitment: Vec<crate::view::government::ExileAirRecruitmentChoice>,
    pub leaders_unlocked: Vec<bool>,
    pub flag: Option<Rc<Image>>,
    pub occupier_flags: Vec<Rc<Image>>,
}

pub fn exile_rows(
    exiles: &[crate::view::government::ExileView],
    front: &mut super::frontend::Frontend,
    game_dir: &Path,
    loc: &crate::assets::loc::Loc,
) -> Vec<ExileRow> {
    exiles
        .iter()
        .map(|e| ExileRow {
            country: e.appearance.country,
            flag: front.live_flag(game_dir, &e.appearance),
            name: super::labels::country_name(loc, Some(&e.appearance)),
            tag: e.appearance.original_tag.clone(),
            legitimacy: e.legitimacy,
            manpower: e.manpower,
            capitulated: e.capitulated,
            liberated: e.liberated,
            can_reinstate: e.can_reinstate,
            hosted_by_viewer: e.hosted_by_viewer,
            can_equip: e.can_equip,
            divisions_unlocked: e.divisions_unlocked,
            air_unlocked: e.air_unlocked,
            air_recruitment: e.air_recruitment.clone(),
            leaders_unlocked: e.leaders_unlocked.clone(),
            occupier_flags: e.occupiers.iter().filter_map(|o| front.live_flag(game_dir, o)).collect(),
        })
        .collect()
}

/// Elements for systems the engine does not have (factions, advisors,
/// occupied territory management, exiles, balance of power).
const HIDDEN: &[&str] =
    &["faction", "power_balance_button", "autonomy_progress_view", "tutorial_glow", "switch", "idea_traits", "idea_alert_glow"];

/// Buttons shown as in the game for features the engine does not have yet.
pub const UNSUPPORTED: &[&str] = &["manage_occupied_button"];

pub fn hide_unsupported(ui: &mut Ui) {
    for name in HIDDEN {
        ui.hidden.insert((*name).into());
    }
}

/// The idea's icon sprite.
fn idea_sprite(ideas: &crate::ideas_data::IdeaData, id: &str) -> String {
    let pic = ideas.ideas.get(id).and_then(|d| d.picture.clone()).unwrap_or_else(|| id.to_owned());
    format!("GFX_idea_{pic}")
}

/// Everything the panel shows about the player's country.
pub struct Politics<'a> {
    pub snap: &'a Snapshot,
    pub panel: &'a crate::view::government::PoliticsView,
    pub player: u16,
    pub tag: &'a str,
    pub leader: &'a CountryInfo,
    pub focus: Option<&'a crate::focus::FocusTree>,
    pub ideas: &'a crate::ideas_data::IdeaData,
    pub colors: [[u8; 3]; 4],
    pub subjects: &'a [SubjectRow],
    pub exiles: &'a [ExileRow],
}

const PANEL_W: f32 = 550.0;
const PANEL_H: f32 = 780.0;
const BODY_BOTTOM: f32 = 777.0;
const INK: [u8; 3] = [22, 26, 24];

pub fn max_scroll(height: u32) -> f32 {
    let panel_h = (height as f32 - 84.0).clamp(0.0, PANEL_H);
    (BODY_BOTTOM - panel_h + 12.0).max(0.0)
}

fn line(ui: &mut Ui, canvas: &mut Image, font: &str, key: &str, x: f32, y: f32, w: f32, align: crate::assets::gui::TextAlign) {
    let h = ui.font(font).map_or(16, |f| f.line_height) as f32;
    ui.draw_text(canvas, font, key, Rect { x, y, w, h }, align, false);
}

/// A dark strip with a heading, the divider of the panel's sections.
fn heading(ui: &mut Ui, canvas: &mut Image, key: &str, x: f32, y: f32, w: f32) {
    fill(canvas, Rect { x, y, w, h: 26.0 }, INK);
    line(ui, canvas, "hoi_18mbs", key, x + 10.0, y + 4.0, w - 20.0, crate::assets::gui::TextAlign::Left);
}

fn button(ui: &mut Ui, canvas: &mut Image, name: &str, label: &str, r: Rect) {
    let hovered = ui.hovered.as_deref() == Some(name);
    ui.draw_surface_sprite(canvas, "GFX_government_button", 1, r);
    if hovered {
        fill_alpha(canvas, r, [255, 255, 255], 30);
    }
    line(ui, canvas, "hoi_16mbs", label, r.x + 34.0, r.y + (r.h - 16.0) / 2.0, r.w - 38.0, crate::assets::gui::TextAlign::Centre);
    ui.hits.push(Hit { name: name.to_owned(), rect: r });
}

fn format_country_population(english: bool, pop: i64) -> String {
    let prefix = if english { "Population" } else { "人口" };
    if pop >= 1_000_000 {
        format!("{prefix}: {:.2}M", pop as f64 / 1_000_000.0)
    } else if pop >= 1_000 {
        format!("{prefix}: {:.1}K", pop as f64 / 1_000.0)
    } else {
        format!("{prefix}: {pop}")
    }
}

/// The panel: leader and ruling party, the focus under way, party support,
/// national spirits, political advisors and laws, laid out for this engine.
/// Icons, portraits and frames are the game's own art.
pub fn draw(ui: &mut Ui, canvas: &mut Image, windows: &HashMap<String, Element>, p: &Politics, state: &PoliticsUi) {
    use crate::assets::gui::TextAlign::{Centre, Left, Right};
    let c = p.player as usize;
    let panel = Rect { x: 6.0, y: 78.0, w: PANEL_W, h: (canvas.height as f32 - 84.0).clamp(0.0, PANEL_H) };
    ui.hits.push(Hit { name: "politics_panel".into(), rect: panel });
    ui.draw_surface_sprite(canvas, "GFX_tiled_plain_bg", 1, panel);
    ui.draw_surface_sprite(canvas, "GFX_header_bg", 1, Rect { x: panel.x + 5.0, y: panel.y + 7.0, w: panel.w - 10.0, h: 36.0 });
    line(ui, canvas, "hoi_36header", "POLITICAL_POLITICAL", panel.x + 45.0, panel.y + 8.0, 400.0, Left);
    let close = Rect { x: panel.x + panel.w - 44.0, y: panel.y + 9.0, w: 32.0, h: 32.0 };
    ui.draw_sprite(canvas, "GFX_closebutton", 1, close);
    ui.hits.push(Hit { name: "close_button".into(), rect: close });

    // Draw the moving body on a copy, then copy only the panel's viewport.
    // This keeps the fixed header visible and prevents off-panel art or hit
    // targets from covering the map when the window is short.
    let mut body_canvas = canvas.clone();
    let body_hit_start = ui.hits.len();
    let offset = state.scroll.clamp(0.0, max_scroll(canvas.height));
    {
        let canvas = &mut body_canvas;
        // Leader and ruling party.
        let top = panel.y + 52.0 - offset;
        let portrait = Rect { x: panel.x + 12.0, y: top, w: 132.0, h: 165.0 };
        fill(canvas, portrait, INK);
        match &p.leader.leader {
            Some((_, gfx)) if gfx.starts_with("GFX_") => ui.draw_sprite(canvas, gfx, 1, portrait),
            Some((_, path)) => {
                if let Some(img) = ui.texture(path) {
                    crate::assets::ui::draw_image(canvas, &img, portrait);
                }
            }
            None => {}
        }
        let col = portrait.x + portrait.w + 16.0;
        let col_w = panel.x + panel.w - 12.0 - col;
        if let Some((name, _)) = &p.leader.leader {
            line(ui, canvas, "hoi_24header", name, col, top + 2.0, col_w, Left);
        }
        let group = if p.leader.party.is_empty() {
            PARTIES.get(p.snap.ideology.get(c).copied().unwrap_or_default() as usize).copied().unwrap_or("democratic")
        } else {
            p.leader.party.as_str()
        };
        ui.draw_sprite(canvas, &format!("GFX_ideology_{group}_group"), 1, Rect { x: col, y: top + 36.0, w: 48.0, h: 48.0 });
        line(ui, canvas, "hoi_18mbs", &p.leader.ideology, col + 58.0, top + 42.0, col_w - 58.0, Left);
        line(
            ui,
            canvas,
            "hoi_16mbs",
            if p.leader.elections { "TRIGGER_HAS_ELECTIONS" } else { "POLITICS_NOELECTIONS" },
            col + 58.0,
            top + 62.0,
            col_w - 58.0,
            Left,
        );
        let total_pop = p.snap.country_population.get(c).copied().unwrap_or(0);
        let pop_label = format_country_population(ui.loc.language.contains("english"), total_pop);
        line(ui, canvas, "hoi_16mbs", &pop_label, col + 58.0, top + 80.0, col_w - 58.0, Left);

        // The focus under way.
        let goal = Rect { x: col, y: top + 100.0, w: col_w, h: 62.0 };
        fill(canvas, goal, INK);
        ui.hits.push(Hit { name: "add_national_goal_button".into(), rect: goal });
        let current = p.snap.focus_current.get(c).copied().flatten();
        match (current, p.focus) {
            (Some((f, days)), Some(tree)) if tree.focuses.get(f as usize).is_some() => {
                if let Some(focus) = tree.focuses.get(f as usize) {
                    ui.draw_sprite(canvas, &focus.icon, 1, Rect { x: goal.x + 6.0, y: goal.y + 5.0, w: 52.0, h: 52.0 });
                    line(ui, canvas, "hoi_16mbs", &focus.id, goal.x + 66.0, goal.y + 8.0, goal.w - 72.0, Left);
                    let bar = Rect { x: goal.x + 66.0, y: goal.y + 36.0, w: goal.w - 78.0, h: 10.0 };
                    fill(canvas, bar, [50, 54, 50]);
                    let done = (days as f32 / focus.days.max(1) as f32).clamp(0.0, 1.0);
                    fill(canvas, Rect { w: bar.w * done, ..bar }, [214, 178, 96]);
                }
            }
            _ => line(ui, canvas, "hoi_16mbs", "ENGINE_POL_NO_FOCUS", goal.x + 10.0, goal.y + 22.0, goal.w - 20.0, Centre),
        }

        // Party support: the pie chart and one row per party.
        let mut y = top + 165.0 + 12.0;
        heading(ui, canvas, "ENGINE_POL_PARTIES", panel.x + 12.0, y, panel.w - 24.0);
        y += 32.0;
        let pop = p.snap.popularity.get(c).copied().unwrap_or([0.0, 0.0, 0.0, 1.0]);
        pie(canvas, Rect { x: panel.x + 22.0, y, w: 96.0, h: 96.0 }, &pop, &p.colors);
        for (i, ((party, &color), &share)) in PARTIES.iter().zip(&p.colors).zip(&pop).enumerate() {
            let ry = y + 24.0 * i as f32;
            let rx = panel.x + 136.0;
            let rw = panel.x + panel.w - 12.0 - rx;
            fill(canvas, Rect { x: rx, y: ry + 4.0, w: 12.0, h: 12.0 }, color);
            line(ui, canvas, "hoi_16mbs", &format!("{}_{party}_party", p.tag), rx + 20.0, ry + 2.0, rw - 80.0, Left);
            line(ui, canvas, "hoi_16mbs", &format!("{:.0}%", share * 100.0), rx, ry + 2.0, rw, Right);
        }
        y += 108.0;

        // National spirits: the country's ideas of the national-spirit category.
        heading(ui, canvas, "ENGINE_POL_SPIRITS", panel.x + 12.0, y, panel.w - 24.0);
        y += 32.0;
        let spirits = &p.panel.spirits;
        for (i, id) in spirits.iter().take(8).enumerate() {
            let r = Rect { x: panel.x + 16.0 + 64.0 * i as f32, y, w: 60.0, h: 60.0 };
            ui.draw_sprite(canvas, &idea_sprite(p.ideas, id), 1, r);
            ui.hits.push(Hit { name: format!("spirit_{i}"), rect: r });
            if ui.hovered.as_deref() == Some(format!("spirit_{i}").as_str()) {
                let text = ui.loc.resolve(id);
                super::draw_tooltip(ui, canvas, r.x, r.y + r.h + 2.0, &text);
            }
        }
        y += 68.0;

        // Political advisors: the chairs of the POLITICAL_ADVISOR_SLOTS_IN_MENU define.
        heading(ui, canvas, "political_advisor", panel.x + 12.0, y, panel.w - 24.0);
        y += 32.0;
        let holders = &p.panel.advisor_holders;
        for seat in 0..holders.len() {
            let holder = holders.get(seat).and_then(Option::as_ref);
            let r = Rect { x: panel.x + 16.0 + 72.0 * seat as f32, y, w: 64.0, h: 64.0 };
            let name = format!("political_advisor_open_{seat}");
            match holder.and_then(|(_, portrait)| portrait.as_ref()) {
                Some(gfx) => ui.draw_sprite(canvas, gfx, 1, r),
                None => ui.draw_sprite(canvas, "GFX_add_pol_idea_button", 1, r),
            }
            if ui.hovered.as_deref() == Some(name.as_str()) {
                fill_alpha(canvas, r, [255, 255, 255], 30);
                let text = holder.map(|(name, _)| ui.loc.resolve(name)).unwrap_or_else(|| ui.loc.resolve("political_advisor"));
                super::draw_tooltip(ui, canvas, r.x, r.y + r.h + 2.0, &text);
            }
            ui.hits.push(Hit { name, rect: r });
        }
        y += 72.0;

        // Laws: one card per law group with the law in force.
        heading(ui, canvas, "ENGINE_POL_LAWS", panel.x + 12.0, y, panel.w - 24.0);
        y += 32.0;
        let groups = p.panel.current_laws.len().max(1) as f32;
        let card_w = (panel.w - 24.0 - 8.0 * (groups - 1.0)) / groups;
        for (i, (group, law)) in p.panel.current_laws.iter().enumerate() {
            let card = Rect { x: panel.x + 12.0 + (card_w + 8.0) * i as f32, y, w: card_w, h: 112.0 };
            fill(canvas, card, INK);
            let law = law.as_ref();
            let icon = Rect { x: card.x + (card.w - 64.0) / 2.0, y: card.y + 6.0, w: 64.0, h: 64.0 };
            match law {
                Some(law) => ui.draw_sprite(canvas, &idea_sprite(p.ideas, law), 1, icon),
                None => ui.draw_sprite(canvas, "GFX_add_pol_idea_button", 1, icon),
            }
            line(ui, canvas, "hoi_16mbs", group, card.x + 4.0, card.y + 74.0, card.w - 8.0, Centre);
            if let Some(law) = law {
                line(ui, canvas, "hoi_14mbs", law, card.x + 4.0, card.y + 92.0, card.w - 8.0, Centre);
            }
            let name = format!("lawgroup_{group}");
            if ui.hovered.as_deref() == Some(name.as_str()) {
                fill_alpha(canvas, card, [255, 255, 255], 24);
            }
            ui.hits.push(Hit { name, rect: card });
        }
        y += 124.0;

        // The three management windows.
        let bw = (panel.w - 24.0 - 16.0) / 3.0;
        let by = y;
        button(ui, canvas, "manage_occupied_button", "MANAGE_OCCUPIED_TERRITORIES", Rect { x: panel.x + 12.0, y: by, w: bw, h: 36.0 });
        button(
            ui,
            canvas,
            "show_exiles_collaborations_button",
            "MANAGE_EXILED_GOVERNMENTS",
            Rect { x: panel.x + 12.0 + bw + 8.0, y: by, w: bw, h: 36.0 },
        );
        button(ui, canvas, "show_subjects_button", "MANAGE_SUBJECTS", Rect { x: panel.x + 12.0 + 2.0 * (bw + 8.0), y: by, w: bw, h: 36.0 });
    }
    let viewport_top = aoww_types::cast::to_usize(aoww_types::cast::f64_to_u32(f64::from((panel.y + 50.0).max(0.0))));
    let viewport_bottom =
        aoww_types::cast::to_usize(aoww_types::cast::f64_to_u32(f64::from((panel.y + panel.h).max(0.0))).min(canvas.height));
    let left = aoww_types::cast::to_usize(aoww_types::cast::f64_to_u32(f64::from(panel.x.max(0.0))));
    let right = aoww_types::cast::to_usize(aoww_types::cast::f64_to_u32(f64::from((panel.x + panel.w).max(0.0))).min(canvas.width));
    for row in viewport_top..viewport_bottom {
        let a = (row * canvas.width as usize + left) * 4;
        let b = (row * canvas.width as usize + right) * 4;
        if let (Some(dst), Some(src)) = (canvas.rgba.get_mut(a..b), body_canvas.rgba.get(a..b)) {
            dst.copy_from_slice(src);
        }
    }
    // Show the remaining scroll range without adding a hit target over a card.
    let range = max_scroll(canvas.height);
    if panel.h < PANEL_H && panel.h > 80.0 && range > 0.0 {
        let track = Rect { x: panel.x + panel.w - 8.0, y: panel.y + 50.0, w: 4.0, h: panel.h - 54.0 };
        let h = (track.h * track.h / (track.h + range)).max(18.0);
        let y = track.y + (track.h - h) * offset / range;
        fill(canvas, track, INK);
        fill(canvas, Rect { y, h, ..track }, [216, 183, 114]);
    }
    if let Some(hits) = ui.hits.get_mut(body_hit_start..) {
        hits.iter_mut().for_each(|hit| {
            let top = hit.rect.y.max(viewport_top as f32);
            let bottom = (hit.rect.y + hit.rect.h).min(viewport_bottom as f32);
            hit.rect.y = top;
            hit.rect.h = (bottom - top).max(0.0);
        });
    }
    ui.hits.retain(|hit| hit.rect.h > 0.0);

    if state.subjects_open {
        draw_subjects(ui, canvas, windows, p, state);
        return;
    }

    if state.exiles_open {
        draw_exiles(ui, canvas, windows, p, state);
        return;
    }

    if let Some(seat) = state.advisor_picker {
        draw_advisor_picker(ui, canvas, windows, p, state, seat);
        return;
    }

    // The law picker: the group's laws with their cost; ones that cannot be
    // adopted now are dimmed.
    let (Some(group), Some(window), Some(entry)) =
        (&state.picker, windows.get("political_ideas_window"), windows.get("political_selectable_idea_entry_list"))
    else {
        return;
    };
    let Some(laws) = p.panel.law_groups.iter().find(|g| &g.key == group) else { return };
    let options = &laws.options;
    let full = Rect { x: 0.0, y: 0.0, w: canvas.width as f32, h: canvas.height as f32 };
    let mut window = window.clone();
    if let Some(t) = find_mut(&mut window, "title") {
        t.text = Some(ui.loc.resolve(group));
    }
    ui.clickable.insert("grid".into());
    ui.draw_element(canvas, &window, full);
    ui.clickable.remove("grid");
    let Some(mut at) = layout_of(ui, "grid") else { return };
    // The grid's height is relative to the window (590 high, 50 down).
    if at.h <= 0.0 {
        at.h += 590.0 - 50.0 + 8.0;
    }
    for (i, option) in options.iter().enumerate() {
        let (law, cost, ok) = (&option.key, option.cost, option.enabled);
        let key = format!("law{i}");
        let mut e = keyed(entry, &key, &[HIDDEN]);
        if let Some(icon) = find_mut(&mut e, &format!("icon_{key}")) {
            icon.sprite = Some(idea_sprite(p.ideas, law));
        }
        // The name box slides in (`show_position`) and is centred vertically in
        // the game; place it where it ends up.
        if let Some(t) = find_mut(&mut e, &format!("traits_container_{key}")) {
            t.pos = (Len::Px(84.0), Len::Px(0.0));
        }
        if let Some(t) = find_mut(&mut e, &format!("name_{key}")) {
            t.pos.1 = Len::Px(15.0);
        }
        if let Some(b) = find_mut(&mut e, &format!("idea_entry_bg_{key}")) {
            b.name = format!("law_{law}");
        }
        let current = option.current;
        ui.text_overrides.insert(format!("name_{key}"), ui.loc.resolve(law));
        ui.text_overrides.insert(format!("cost_{key}"), cost.to_string());
        ui.text_overrides.insert(format!("stats_{key}"), String::new());
        ui.text_overrides.insert(format!("traits_{key}"), String::new());
        let r = Rect { x: at.x + 16.0, y: at.y + 10.0 + 76.0 * i as f32, w: 462.0, h: 74.0 };
        if r.y + r.h > at.y + at.h {
            break;
        }
        ui.draw_element(canvas, &e, r);
        if !ok && !current {
            dim(canvas, r);
        }
    }
}

/// The vanilla subject manager, populated from current overlord and autonomy state.
fn draw_subjects(ui: &mut Ui, canvas: &mut Image, windows: &HashMap<String, Element>, p: &Politics, state: &PoliticsUi) {
    let (Some(window), Some(entry)) = (windows.get("manage_subjects_window"), windows.get("subject_item")) else { return };
    let full = Rect { x: 0.0, y: 0.0, w: canvas.width as f32, h: canvas.height as f32 };
    ui.clickable.insert("subjects_grid".into());
    ui.draw_element(canvas, window, full);
    ui.clickable.remove("subjects_grid");
    let Some(at) = layout_of(ui, "subjects_grid") else { return };
    // Keep the manager's content area as a hit target so clicks cannot pass
    // through the modal and wheel scrolling works between the subject rows.
    ui.hits.push(Hit { name: "subjects_grid".into(), rect: at });
    if p.subjects.is_empty() {
        let empty = Element {
            kind: "instanttextboxtype".into(),
            name: "subjects_empty".into(),
            pos: (Len::Px(at.x + 18.0), Len::Px(at.y + 20.0)),
            font: Some("hoi_18mbs".into()),
            text: Some("當前沒有附庸國".into()),
            max_width: Some(420.0),
            max_height: Some(24.0),
            ..Default::default()
        };
        ui.draw_element(canvas, &empty, full);
        return;
    }
    let step = 76.0;
    let visible = aoww_types::cast::to_usize(aoww_types::cast::f64_to_u32(f64::from(((at.h + 20.0) / step).floor().max(1.0))));
    let first = state.subject_scroll.min(p.subjects.len().saturating_sub(visible));
    for subject in p.subjects.iter().skip(first).take(visible).enumerate().map(|(i, row)| (first + i, row)) {
        let (index, subject) = subject;
        let key = subject.tag.as_str();
        let mut row = keyed(entry, key, &[HIDDEN]);
        row.name = format!("subject_select_{}", subject.country);
        ui.clickable.insert(row.name.clone());
        if let Some(view) = find_mut(&mut row, "autonomy_progress_view") {
            view.name = format!("autonomy_progress_view_{key}");
        }
        if let Some(flag) = find_mut(&mut row, &format!("autonomy_country_flag_{key}")) {
            flag.name = format!("subject_flag_{}", subject.country);
            flag.kind = "icontype".into();
        }
        if let Some(flag) = &subject.flag {
            ui.image_overrides.insert(format!("subject_flag_{}", subject.country), flag.clone());
        }
        ui.text_overrides.insert(format!("autonomy_country_name_{key}"), subject.name.clone());
        let autonomy = ui.loc.resolve(&subject.autonomy_state);
        ui.text_overrides.insert(format!("current_autonomy_name_{key}"), format!("{autonomy} · 自由度 {}%", subject.freedom / 100));
        if let Some(progress) = find_mut(&mut row, &format!("autonomy_progress_{key}")) {
            progress.name = format!("subject_progress_{}", subject.country);
        }
        if let Some(button) = find_mut(&mut row, &format!("prev_autonomy_level_{key}")) {
            button.name = format!("subject_autonomy_down_{}", subject.country);
        }
        if let Some(button) = find_mut(&mut row, &format!("next_autonomy_level_{key}")) {
            button.name = format!("subject_autonomy_up_{}", subject.country);
        }
        ui.frame_overrides.insert(format!("subject_progress_{}", subject.country), (subject.freedom / 100).clamp(1, 100) as u32);
        let y = at.y + step * (index - first) as f32;
        if y >= at.y + at.h {
            break;
        }
        ui.draw_element(canvas, &row, Rect { x: at.x, y, w: 494.0, h: 87.0 });
    }
    for subject in p.subjects {
        ui.clickable.remove(&format!("subject_select_{}", subject.country));
    }
}

/// The vanilla manage-exiles window: the governments in exile the player hosts (or the player's
/// own while in exile), with legitimacy, manpower, occupiers and the Reinstate button.
fn draw_exiles(ui: &mut Ui, canvas: &mut Image, windows: &HashMap<String, Element>, p: &Politics, state: &PoliticsUi) {
    let (Some(window), Some(entry)) = (windows.get("exiles_window"), windows.get("exile_item")) else { return };
    let full = Rect { x: 0.0, y: 0.0, w: canvas.width as f32, h: canvas.height as f32 };
    ui.clickable.insert("exiles_grid".into());
    ui.draw_element(canvas, window, full);
    ui.clickable.remove("exiles_grid");
    let Some(mut at) = layout_of(ui, "exiles_grid") else { return };
    // The grid fills the scrolling items window (620 high, 37 down, 15 margins).
    if at.h <= 0.0 {
        at.h += 620.0 - 37.0 - 30.0;
    }
    ui.hits.push(Hit { name: "exiles_grid".into(), rect: at });
    if p.exiles.is_empty() {
        let empty = Element {
            kind: "instanttextboxtype".into(),
            name: "exiles_empty".into(),
            pos: (Len::Px(at.x + 18.0), Len::Px(at.y + 20.0)),
            font: Some("hoi_18mbs".into()),
            text: Some(ui.loc.text("ENGINE_EXILES_EMPTY")),
            max_width: Some(420.0),
            max_height: Some(24.0),
            ..Default::default()
        };
        ui.draw_element(canvas, &empty, full);
        return;
    }
    let step = 100.0;
    let visible = aoww_types::cast::to_usize(aoww_types::cast::f64_to_u32(f64::from(((at.h + 5.0) / step).floor().max(1.0))));
    let first = state.exile_scroll.min(p.exiles.len().saturating_sub(visible));
    for (index, exile) in p.exiles.iter().enumerate().skip(first).take(visible) {
        let key = exile.tag.as_str();
        let mut row = keyed(entry, key, &[HIDDEN]);
        ui.hidden.insert(format!("player_icon_{key}"));
        if let Some(flag) = find_mut(&mut row, &format!("exile_country_flag_{key}")) {
            flag.name = format!("exile_flag_{}", exile.country);
            flag.kind = "icontype".into();
        }
        if let Some(flag) = &exile.flag {
            ui.image_overrides.insert(format!("exile_flag_{}", exile.country), flag.clone());
        }
        // A host cannot reinstate a capitulated exile; its button sends equipment instead.
        let equip = exile.hosted_by_viewer && exile.capitulated;
        let button_id = format!("exile_{}_{}", if equip { "equip" } else { "reinstate" }, exile.country);
        if let Some(b) = find_mut(&mut row, &format!("reinstate_btn_{key}")) {
            b.name = button_id.clone();
        }
        if equip {
            ui.text_overrides.insert(button_id.clone(), ui.loc.text("ENGINE_EXILE_EQUIP"));
        }
        ui.text_overrides.insert(format!("exile_country_name_{key}"), exile.name.clone());
        ui.text_overrides.insert(format!("legitimacy_{key}"), format!("{:.0}", exile.legitimacy));
        ui.text_overrides.insert(format!("manpower_text_{key}"), exile.manpower.max(0).to_string());
        let status = if exile.capitulated {
            "ENGINE_EXILE_CAPITULATED"
        } else if exile.liberated {
            "ENGINE_EXILE_LIBERATED"
        } else {
            "ENGINE_EXILE_OCCUPIERS"
        };
        let status = ui.loc.text(status);
        ui.text_overrides.insert(format!("occupier_text_{key}"), status);
        ui.frame_overrides
            .insert(format!("exile_legitimacy_progress_{key}"), aoww_types::cast::f64_to_u32(exile.legitimacy.round()).clamp(1, 100));
        // `GFX_government_in_exile_reward_icons`: frames 1-3 (division, leader, air wing) reached,
        // 4-6 the same greyed out.
        let reward = |reached: bool, frame: u32| if reached { frame } else { frame + 3 };
        ui.frame_overrides.insert(format!("exile_division_recruitment_{key}"), reward(exile.divisions_unlocked, 1));
        ui.frame_overrides.insert(format!("exile_airwing_recruitment_{key}"), reward(exile.air_unlocked, 3));
        for k in 0..3 {
            let reached = exile.leaders_unlocked.get(k).copied().unwrap_or(false);
            ui.frame_overrides.insert(format!("exile_army_leader_recruitment_{}_{key}", k + 1), reward(reached, 2));
        }
        let y = at.y + step * (index - first) as f32;
        if y >= at.y + at.h {
            break;
        }
        let r = Rect { x: at.x, y, w: 494.0, h: 95.0 };
        ui.draw_element(canvas, &row, r);
        if exile.hosted_by_viewer && exile.air_unlocked {
            button(
                ui,
                canvas,
                &format!("exile_air_open_{}", exile.country),
                "GIE_EXILE_AIRWINGS",
                Rect { x: r.x + 330.0, y: r.y + 62.0, w: 155.0, h: 27.0 },
            );
        }
        // `occupier_flags` (an overlapping box, 220 x 32 at 90, -37 from the bottom).
        for (i, flag) in exile.occupier_flags.iter().take(5).enumerate() {
            crate::assets::ui::draw_image(canvas, flag, Rect { x: r.x + 90.0 + 44.0 * i as f32, y: r.y + r.h - 37.0, w: 41.0, h: 26.0 });
        }
        if !(if equip { exile.can_equip } else { exile.can_reinstate })
            && let Some(hit) = ui.hits.iter().rev().find(|h| h.name == button_id)
        {
            dim(canvas, hit.rect);
        }
    }
    if let Some(country) = state.exile_air_picker
        && let Some(exile) = p.exiles.iter().find(|e| e.country == country)
    {
        let x = (at.x + 510.0).min(full.w - 460.0);
        let y = at.y;
        button(ui, canvas, "exile_air_close", "Close", Rect { x, y, w: 440.0, h: 30.0 });
        for (i, choice) in exile.air_recruitment.iter().enumerate().skip(state.exile_air_page * 9).take(9) {
            let label = format!("{} · {:?} × {}", choice.base_name, choice.wing_type, choice.count);
            button(
                ui,
                canvas,
                &format!("exile_air_recruit_{country}_{i}"),
                &label,
                Rect { x, y: y + 34.0 + (i % 9) as f32 * 31.0, w: 440.0, h: 28.0 },
            );
        }
        button(ui, canvas, "exile_air_prev", "Previous", Rect { x, y: y + 320.0, w: 215.0, h: 28.0 });
        button(ui, canvas, "exile_air_next", "Next", Rect { x: x + 225.0, y: y + 320.0, w: 215.0, h: 28.0 });
    }
}

fn draw_advisor_picker(ui: &mut Ui, canvas: &mut Image, windows: &HashMap<String, Element>, p: &Politics, state: &PoliticsUi, seat: u32) {
    let (Some(window), Some(entry)) = (windows.get("political_ideas_window"), windows.get("political_selectable_idea_entry_list")) else {
        return;
    };
    let candidates = &p.panel.advisor_candidates;
    let full = Rect { x: 0.0, y: 0.0, w: canvas.width as f32, h: canvas.height as f32 };
    let mut window = window.clone();
    if let Some(title) = find_mut(&mut window, "title") {
        title.text = Some(ui.loc.resolve("political_advisor"));
    }
    ui.clickable.insert("grid".into());
    ui.draw_element(canvas, &window, full);
    ui.clickable.remove("grid");
    let Some(mut at) = layout_of(ui, "grid") else { return };
    if at.h <= 0.0 {
        at.h += 590.0 - 50.0 + 8.0;
    }
    for candidate in candidates.iter().filter(|c| c.source_index >= state.advisor_scroll) {
        let i = candidate.source_index - state.advisor_scroll;
        let (ci, ai) = (candidate.character, candidate.advisor);
        let key = format!("candidate{ci}_{ai}");
        let mut e = keyed(entry, &key, &[HIDDEN]);
        if let Some(gfx) = &candidate.portrait
            && let Some(icon) = find_mut(&mut e, &format!("icon_{key}"))
        {
            icon.sprite = Some(gfx.clone());
        }
        if let Some(traits) = find_mut(&mut e, &format!("traits_container_{key}")) {
            traits.pos = (Len::Px(84.0), Len::Px(0.0));
        }
        if let Some(name) = find_mut(&mut e, &format!("name_{key}")) {
            name.pos.1 = Len::Px(15.0);
        }
        if let Some(button) = find_mut(&mut e, &format!("idea_entry_bg_{key}")) {
            button.name = format!("political_advisor_pick_{ci}_{ai}_{seat}");
        }
        ui.text_overrides.insert(format!("name_{key}"), ui.loc.resolve(&candidate.name_key));
        // The vanilla entry nests the name inside this container; the compact
        // card cannot show its long effect text without covering the name.
        // Keep the candidate name legible here; full effects remain in data.
        ui.text_overrides.insert(format!("traits_{key}"), String::new());
        ui.text_overrides.insert(format!("cost_{key}"), candidate.cost.to_string());
        ui.text_overrides.insert(format!("stats_{key}"), String::new());
        let r = Rect { x: at.x + 16.0, y: at.y + 10.0 + 76.0 * i as f32, w: 462.0, h: 74.0 };
        if r.y + r.h > at.y + at.h {
            break;
        }
        ui.draw_element(canvas, &e, r);
    }
}

fn rect_bounds(canvas: &Image, r: Rect) -> (std::ops::Range<u32>, std::ops::Range<u32>) {
    let y0 = aoww_types::cast::f64_to_u32(f64::from(r.y.max(0.0)));
    let y1 = aoww_types::cast::f64_to_u32(f64::from((r.y + r.h).max(0.0))).min(canvas.height);
    let x0 = aoww_types::cast::f64_to_u32(f64::from(r.x.max(0.0)));
    let x1 = aoww_types::cast::f64_to_u32(f64::from((r.x + r.w).max(0.0))).min(canvas.width);
    (x0..x1, y0..y1)
}

/// Blends `rgb` over `r` at `alpha`/255 (hover highlight).
fn fill_alpha(canvas: &mut Image, r: Rect, rgb: [u8; 3], alpha: u32) {
    let (xs, ys) = rect_bounds(canvas, r);
    for y in ys {
        for x in xs.clone() {
            let o = (y as usize * canvas.width as usize + x as usize) * 4;
            if let Some(px) = canvas.rgba.get_mut(o..o + 3) {
                for (ch, &c_val) in px.iter_mut().zip(&rgb) {
                    *ch = aoww_types::cast::to_u8((*ch as u32 * (255 - alpha) + c_val as u32 * alpha) / 255);
                }
            }
        }
    }
}

fn fill(canvas: &mut Image, r: Rect, rgb: [u8; 3]) {
    let (xs, ys) = rect_bounds(canvas, r);
    for y in ys {
        for x in xs.clone() {
            let o = (y as usize * canvas.width as usize + x as usize) * 4;
            if let Some(px) = canvas.rgba.get_mut(o..o + 4) {
                px.copy_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
            }
        }
    }
}

/// Darkens `r` (an option that cannot be chosen now).
pub fn dim(canvas: &mut Image, r: Rect) {
    let (xs, ys) = rect_bounds(canvas, r);
    for y in ys {
        for x in xs.clone() {
            let o = (y as usize * canvas.width as usize + x as usize) * 4;
            if let Some(px) = canvas.rgba.get_mut(o..o + 3) {
                for ch in px {
                    *ch /= 2;
                }
            }
        }
    }
}

/// A pie chart of `shares` in the circle inscribed in `r`.
pub fn pie(canvas: &mut Image, r: Rect, shares: &[f64; 4], colors: &[[u8; 3]; 4]) {
    let (cx, cy, rad) = (r.x + r.w / 2.0, r.y + r.h / 2.0, r.w.min(r.h) / 2.0 - 2.0);
    let total: f64 = shares.iter().sum::<f64>().max(1e-9);
    let y0 = aoww_types::cast::f64_to_i32(f64::from(cy - rad)).max(0);
    let y1 = aoww_types::cast::f64_to_i32(f64::from(cy + rad)).min(aoww_types::cast::to_i32(canvas.height) - 1);
    let x0 = aoww_types::cast::f64_to_i32(f64::from(cx - rad)).max(0);
    let x1 = aoww_types::cast::f64_to_i32(f64::from(cx + rad)).min(aoww_types::cast::to_i32(canvas.width) - 1);
    for y in y0..=y1 {
        for x in x0..=x1 {
            let (dx, dy) = (x as f32 - cx, y as f32 - cy);
            if dx * dx + dy * dy > rad * rad {
                continue;
            }
            // Clockwise from the top.
            let a = (dx.atan2(-dy) as f64).rem_euclid(std::f64::consts::TAU) / std::f64::consts::TAU;
            let mut acc = 0.0;
            let mut slice = 3;
            for (i, s) in shares.iter().enumerate() {
                acc += s / total;
                if a < acc {
                    slice = i;
                    break;
                }
            }
            let o = (aoww_types::cast::to_usize(y) * canvas.width as usize + aoww_types::cast::to_usize(x)) * 4;
            if let (Some(c), Some(px)) = (colors.get(slice), canvas.rgba.get_mut(o..o + 4)) {
                px.copy_from_slice(&[c[0], c[1], c[2], 255]);
            }
        }
    }
}

/// What a click in the panel means.
pub enum Action {
    Picker(Option<String>),
    SetLaw(String),
    AdvisorPicker(Option<u32>),
    HireAdvisor { character: u32, advisor: u32, seat: u32 },
    ToggleSubjects,
    ShowSubject(u16),
    ChangeSubjectAutonomy { country: u16, increase: bool },
    SubjectsBackground,
    ToggleExiles,
    ExilesBackground,
    ReinstateExile(u16),
    EquipExile(u16),
    ExileAirPicker(Option<u16>),
    ExileAirPage(bool),
    RecruitExileAir { country: u16, choice: usize },
}

pub fn click(button: &str, state: &PoliticsUi) -> Option<Action> {
    if button == "exile_air_close" {
        return Some(Action::ExileAirPicker(None));
    }
    if button == "exile_air_prev" || button == "exile_air_next" {
        return Some(Action::ExileAirPage(button == "exile_air_next"));
    }
    if let Some(c) = button.strip_prefix("exile_air_open_").and_then(|s| s.parse().ok()) {
        return Some(Action::ExileAirPicker(Some(c)));
    }
    if let Some(id) = button.strip_prefix("exile_air_recruit_")
        && let Some((c, i)) = id.split_once('_')
        && let (Ok(country), Ok(choice)) = (c.parse(), i.parse())
    {
        return Some(Action::RecruitExileAir { country, choice });
    }
    if button == "show_subjects_button" {
        return Some(Action::ToggleSubjects);
    }
    if button == "close_button" && state.subjects_open {
        return Some(Action::ToggleSubjects);
    }
    if button == "show_exiles_collaborations_button" || (button == "close_button" && state.exiles_open) {
        return Some(Action::ToggleExiles);
    }
    if button == "exiles_grid" && state.exiles_open {
        return Some(Action::ExilesBackground);
    }
    if let Some(country) = button.strip_prefix("exile_reinstate_").and_then(|id| id.parse::<u16>().ok()) {
        return Some(Action::ReinstateExile(country));
    }
    if let Some(country) = button.strip_prefix("exile_equip_").and_then(|id| id.parse::<u16>().ok()) {
        return Some(Action::EquipExile(country));
    }
    if button == "subjects_grid" && state.subjects_open {
        return Some(Action::SubjectsBackground);
    }
    if let Some(country) = button.strip_prefix("subject_select_").and_then(|id| id.parse::<u16>().ok()) {
        return Some(Action::ShowSubject(country));
    }
    if let Some(country) = button.strip_prefix("subject_autonomy_up_").and_then(|id| id.parse::<u16>().ok()) {
        return Some(Action::ChangeSubjectAutonomy { country, increase: true });
    }
    if let Some(country) = button.strip_prefix("subject_autonomy_down_").and_then(|id| id.parse::<u16>().ok()) {
        return Some(Action::ChangeSubjectAutonomy { country, increase: false });
    }
    if let Some(seat) = button.strip_prefix("political_advisor_open_").and_then(|x| x.parse::<u32>().ok()) {
        return Some(Action::AdvisorPicker(if state.advisor_picker == Some(seat) { None } else { Some(seat) }));
    }
    if let Some(rest) = button.strip_prefix("political_advisor_pick_") {
        let mut parts = rest.split('_');
        let (Some(c), Some(a), Some(s), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else { return None };
        return Some(Action::HireAdvisor { character: c.parse().ok()?, advisor: a.parse().ok()?, seat: s.parse().ok()? });
    }
    if let Some(g) = button.strip_prefix("lawgroup_") {
        return Some(Action::Picker(if state.picker.as_deref() == Some(g) { None } else { Some(g.to_owned()) }));
    }
    if let Some(law) = button.strip_prefix("law_") {
        return Some(Action::SetLaw(law.to_owned()));
    }
    if button == "close" {
        if state.advisor_picker.is_some() {
            return Some(Action::AdvisorPicker(None));
        }
        if state.picker.is_some() {
            return Some(Action::Picker(None));
        }
    }
    None
}

#[cfg(test)]
#[path = "politics_ui_unit_tests.rs"]
mod tests;
