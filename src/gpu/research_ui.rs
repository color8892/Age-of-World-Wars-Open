//! The research panel (`countrytechnologyview.gui`) and the technology tree
//! (`countrytechtreeview.gui`) filled from the simulation: research slots
//! with their progress, and each folder's technologies laid out as in the
//! game, researchable with a click.

use super::ui_helpers::{find_mut, keyed, layout_of};
use crate::assets::gui::{Element, Len};
use crate::assets::image::Image;
use crate::assets::ui::{Hit, Rect, Ui, draw_region};
use crate::render::Snapshot;
use crate::tech::TechData;
use std::collections::HashMap;

/// The panel's window name.
pub const PANEL: &str = "countrytechnologyview";
const TREE: &str = "countrytechtreeview";
/// Grid slot of a technology in a folder.
const SLOT: f32 = 70.0;
/// Folders the engine's technology data uses (the base game's; the DLC
/// variants of the armour, naval and air trees are not loaded as separate
/// trees).
const FOLDERS: &[&str] = &[
    "infantry_folder",
    "support_folder",
    "armour_folder",
    "artillery_folder",
    "naval_folder",
    "air_techs_folder",
    "electronics_folder",
    "industry_folder",
];
const DLC_FOLDERS: &[&str] = &["nsb_armour_folder", "mtgnavalfolder", "mtgnavalsupportfolder", "bba_air_techs_folder"];

/// The panel's own state: whether the tree is open, for which slot, which
/// folder, and how far it is scrolled.
pub struct ResearchUi {
    pub tree_open: bool,
    pub facilities_open: bool,
    pub projects: super::special_projects_ui::State,
    pub slot: u8,
    pub folder: String,
    pub scroll: (f32, f32),
    pub team_slot: Option<u8>,
    pub team_scroll: usize,
}

impl Default for ResearchUi {
    fn default() -> Self {
        ResearchUi {
            tree_open: false,
            facilities_open: false,
            projects: Default::default(),
            slot: 0,
            folder: FOLDERS.first().copied().unwrap_or_default().into(),
            scroll: (0.0, 0.0),
            team_slot: None,
            team_scroll: 0,
        }
    }
}

/// Elements for systems the engine does not have (facilities, design
/// teams, special projects, research bonuses, sub-technologies).
const HIDDEN: &[&str] = &[
    "research_groups_grid",
    "focus_bonuses",
    "limited_research_bonus_text",
    "limited_research_bonus_value",
    "designer",
    "equipment",
    "carrier_fighter",
    "can_assign_design_team_icon",
    "special_project_specialization_list",
    "sub_technology_slot_0",
    "sub_technology_slot_1",
    "sub_technology_slot_2",
    "sub_technology_slot_3",
    "unlock_tech_info_window",
    "technology_info_window",
];

pub fn hide_unsupported(ui: &mut Ui) {
    for name in HIDDEN {
        ui.hidden.insert((*name).into());
    }
    ui.hidden.insert("bonus".into());
    ui.hidden.insert("bonus_icon".into());
    for f in DLC_FOLDERS {
        ui.hidden.insert(format!("{f}_tab"));
        ui.hidden.insert((*f).into());
    }
}

fn find<'a>(e: &'a Element, name: &str) -> Option<&'a Element> {
    if e.name == name {
        return Some(e);
    }
    e.children.iter().find_map(|c| find(c, name))
}

/// A technology's name: its own key, or else (as the game shows it) the
/// name of the first equipment it unlocks.
fn tech_name(ui: &Ui, def: &crate::tech::Technology) -> String {
    let own = ui.loc.resolve(&def.id);
    match def.enables.first() {
        Some(e) if own == def.id => ui.loc.resolve(e),
        _ => own,
    }
}

/// Research speed text before the panel is drawn.
pub fn set_summary(ui: &mut Ui, snap: &Snapshot, player: u16, state: &ResearchUi) {
    for (name, hidden) in [("research_slots", state.facilities_open), ("facilities", !state.facilities_open)] {
        if hidden {
            ui.hidden.insert(name.into());
        } else {
            ui.hidden.remove(name);
        }
    }
    ui.clickable.insert("facilities".into());
    let speed = snap.research_speed.get(player as usize).copied().unwrap_or(0.0);
    ui.text_overrides.insert("research_speed_value".into(), format!("{:+.0}%", speed * 100.0));
    ui.clickable.insert("research_slots_grid".into());
}

pub fn draw_facilities(ui: &mut Ui, canvas: &mut Image, snap: &Snapshot, state: &super::special_projects_ui::State) {
    let at = layout_of(ui, "facilities");
    if let (Some(at), Some(panel)) = (at, &snap.special_projects) {
        super::special_projects_ui::draw(ui, canvas, panel, state, at);
    }
}

/// The research slots (after the panel has been drawn).
pub fn draw_slots(
    ui: &mut Ui,
    canvas: &mut Image,
    windows: &HashMap<String, Element>,
    snap: &Snapshot,
    player: u16,
    tech: &TechData,
    designers: &crate::query::designers::DesignerQueries<'_>,
    state: &ResearchUi,
) {
    let grid = layout_of(ui, "research_slots_grid");
    ui.clickable.remove("research_slots_grid");
    let (Some(grid), Some(entry)) = (grid, windows.get("research_slot_entry")) else { return };
    let p = player as usize;
    let slots = snap.research_slots.get(p).copied().unwrap_or(0) as usize;
    let current = snap.current_research.get(p).cloned().unwrap_or_default();
    let bottom = if grid.h > 0.0 { (grid.y + grid.h).min(canvas.height as f32) } else { canvas.height as f32 };
    for i in 0..slots {
        let slot_y = grid.y + 100.0 * i as f32;
        if slot_y + 96.0 > bottom {
            break;
        }
        let key = format!("slot{i}");
        let mut e = keyed(entry, &key, &[HIDDEN]);
        e.name = format!("research_slot_{i}");
        ui.clickable.insert(e.name.clone());
        match current.get(i).copied().flatten() {
            Some((t, done, total)) => {
                let def = tech.get(t);
                let id = def.map_or("", |d| d.id.as_str());
                if let Some(icon) = find_mut(&mut e, &format!("technology_{key}")) {
                    icon.sprite = Some(format!("GFX_{id}_medium"));
                }
                if let Some(bar) = find_mut(&mut e, &format!("research_progressbar_{key}")) {
                    bar.size.0 = Len::Px(240.0 * done as f32 / total.max(1) as f32);
                }
                ui.hidden.insert(format!("empty_research_slot_glow_{key}"));
                ui.text_overrides.insert(format!("title_{key}"), def.map_or_else(String::new, |d| tech_name(ui, d)));
                ui.text_overrides.insert(format!("year_{key}"), def.map_or(String::new(), |d| d.start_year.to_string()));
                ui.text_overrides.insert(format!("eta_{key}"), format!("{}天", total.saturating_sub(done)));
            }
            None => {
                ui.hidden.remove(&format!("empty_research_slot_glow_{key}"));
                for n in ["technology", "research_progressbar", "research_progressbar_frame_icon"] {
                    ui.hidden.insert(format!("{n}_{key}"));
                }
                ui.text_overrides.insert(format!("title_{key}"), String::new());
                ui.text_overrides.insert(format!("year_{key}"), String::new());
                ui.text_overrides.insert(format!("eta_{key}"), String::new());
            }
        }
        ui.draw_element(canvas, &e, Rect { x: grid.x, y: slot_y, w: grid.w, h: 100.0 });
        if current.get(i).copied().flatten().is_some() {
            let team =
                designers.research_team_current(aoww_types::cast::to_u8(i)).map(|t| ui.loc.resolve(&t)).unwrap_or_else(|| "MIO: —".into());
            team_button(
                ui,
                canvas,
                &format!("research_mio_open_{i}"),
                &team,
                Rect { x: grid.x + 8.0, y: slot_y + 73.0, w: 225.0, h: 22.0 },
            );
        }
    }
    if let Some(slot) = state.team_slot {
        let choices = designers.research_team_choices(slot);
        let popup_w = 310.0_f32.min(grid.w.max(220.0)).min((canvas.width as f32 - 16.0).max(220.0));
        let x = (grid.x + 250.0).min(grid.x + grid.w - popup_w).min(canvas.width as f32 - popup_w - 8.0).max(0.0);
        let max_y = (bottom - 126.0).max(0.0);
        let y = (grid.y + 100.0 * slot as f32).min(max_y);
        for (row, (token, days, pp)) in choices.iter().skip(state.team_scroll).take(4).enumerate() {
            let text = format!("{} · {days}d · -{pp:.1} PP/d", ui.loc.resolve(token));
            team_button(
                ui,
                canvas,
                &format!("research_mio_select_{slot}:{token}"),
                &text,
                Rect { x, y: y + 25.0 * row as f32, w: popup_w, h: 23.0 },
            );
        }
        team_button(ui, canvas, "research_mio_prev", "‹", Rect { x, y: y + 103.0, w: 30.0, h: 23.0 });
        team_button(ui, canvas, "research_mio_next", "›", Rect { x: x + 32.0, y: y + 103.0, w: 30.0, h: 23.0 });
        team_button(ui, canvas, &format!("research_mio_clear_{slot}"), "MIO: —", Rect { x: x + 65.0, y: y + 103.0, w: 120.0, h: 23.0 });
        team_button(ui, canvas, "research_mio_close", "×", Rect { x: x + 190.0, y: y + 103.0, w: 30.0, h: 23.0 });
    }
}

fn team_button(ui: &mut Ui, canvas: &mut Image, name: &str, text: &str, rect: Rect) {
    let color = if ui.hovered.as_deref() == Some(name) { [46, 52, 62, 245] } else { [30, 34, 42, 235] };
    for y in
        aoww_types::cast::f32_to_u32(rect.y.max(0.0))..aoww_types::cast::f32_to_u32((rect.y + rect.h).max(0.0).min(canvas.height as f32))
    {
        for x in
            aoww_types::cast::f32_to_u32(rect.x.max(0.0))..aoww_types::cast::f32_to_u32((rect.x + rect.w).max(0.0).min(canvas.width as f32))
        {
            let at = ((y * canvas.width + x) * 4) as usize;
            if let Some(dst) = canvas.rgba.get_mut(at..at + 4) {
                dst.copy_from_slice(&color);
            }
        }
    }
    ui.draw_text(canvas, "hoi_16mbs", text, rect, crate::assets::gui::TextAlign::Centre, false);
    ui.hits.push(Hit { name: name.into(), rect });
}

/// A technology's state in the tree, as the background sprite names it.
pub fn state_name(snap: &Snapshot, player: u16, _tech: &TechData, t: u16) -> &'static str {
    use crate::view::economy_ui::ResearchState;
    match crate::query::economy_ui::research_state(snap, player, t) {
        ResearchState::Researched => "researched",
        ResearchState::Researching => "currently_researching",
        ResearchState::Available => "available",
        ResearchState::Unavailable => "unavailable",
    }
}

/// Returns the localized lock reason text for technology `t`.
pub fn lock_reason_text(loc: &crate::assets::loc::Loc, snap: &Snapshot, player: u16, t: u16) -> String {
    let elig = crate::query::economy_ui::research_eligibility(snap, player, t);
    match elig {
        crate::sim::ResearchEligibility::Allowed => loc.text("ENGINE_RESEARCH_ELIGIBLE"),
        crate::sim::ResearchEligibility::AlreadyResearched => loc.text("ENGINE_RESEARCH_ALREADY_RESEARCHED"),
        crate::sim::ResearchEligibility::PrerequisiteMissing => loc.text("ENGINE_RESEARCH_PREREQUISITE_MISSING"),
        crate::sim::ResearchEligibility::XorBlocked => loc.text("ENGINE_RESEARCH_XOR_BLOCKED"),
        crate::sim::ResearchEligibility::AllowDenied => loc.text("ENGINE_RESEARCH_ALLOW_DENIED"),
        crate::sim::ResearchEligibility::AllowUnknown => loc.text("ENGINE_RESEARCH_ALLOW_UNKNOWN"),
        crate::sim::ResearchEligibility::Invalid => loc.text("ENGINE_RESEARCH_INVALID"),
    }
}

/// Structured technology status information for UI inspection and tooltips.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TechStatusInfo {
    pub name: String,
    pub state: &'static str,
    pub eligibility: crate::sim::ResearchEligibility,
    pub preview_days: Option<u32>,
    pub bonus_hint: Option<String>,
    pub status_text: String,
}

pub fn tech_status_info(
    loc: &crate::assets::loc::Loc,
    snap: &Snapshot,
    player: u16,
    tech_idx: u16,
    def: &crate::tech::Technology,
) -> TechStatusInfo {
    use crate::view::economy_ui::ResearchState;
    let facts = crate::query::economy_ui::research_status(snap, player, tech_idx);
    let st = match facts.state {
        ResearchState::Researched => "researched",
        ResearchState::Researching => "currently_researching",
        ResearchState::Available => "available",
        ResearchState::Unavailable => "unavailable",
    };
    let (elig, preview_days, bonus_hint) = (facts.eligibility, facts.preview_days, facts.bonus_hint);

    let status_text = match st {
        "researched" => loc.text("ENGINE_RESEARCH_ALREADY_RESEARCHED"),
        "currently_researching" => loc.text("ENGINE_RESEARCH_CURRENTLY_RESEARCHING"),
        "available" => {
            if let Some(days) = preview_days {
                loc.template("ENGINE_RESEARCH_DAYS", &[("DAYS", &days.to_string())])
            } else {
                loc.text("ENGINE_RESEARCH_ELIGIBLE")
            }
        }
        _ => lock_reason_text(loc, snap, player, tech_idx),
    };

    let own = loc.resolve(&def.id);
    let name = match def.enables.first() {
        Some(e) if own == def.id => loc.resolve(e),
        _ => own,
    };

    TechStatusInfo { name, state: st, eligibility: elig, preview_days, bonus_hint, status_text }
}

/// The folder's technologies and the tree each belongs to: a technology
/// sits in the grid box named after the first technology on its chain of
/// prerequisites that has one (`<tech>_tree`).
/// A folder with no anchors in its layout: every root with its descendants, one under another.
fn stacked_placements(tech: &TechData, folder: &str) -> Vec<(u16, (f32, f32))> {
    let in_folder: Vec<u16> =
        tech.techs.iter().enumerate().filter(|(_, t)| t.folder == folder).map(|(i, _)| aoww_types::cast::to_u16(i)).collect();
    let is_child: std::collections::HashSet<u16> = in_folder
        .iter()
        .filter_map(|&i| tech.techs.get(i as usize))
        .flat_map(|t| t.leads_to.iter().copied())
        .filter(|&n| tech.techs.get(n as usize).is_some_and(|t| t.folder == folder))
        .collect();
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    let mut top = 16.0;
    let roots = in_folder.iter().copied().filter(|i| !is_child.contains(i));
    // Anything in a cycle has no root; it still gets a row of its own after the rest.
    for root in roots.chain(in_folder.iter().copied()) {
        if !seen.insert(root) {
            continue;
        }
        let mut group = vec![root];
        let mut head = 0;
        while let Some(&cur) = group.get(head) {
            head += 1;
            if let Some(t) = tech.techs.get(cur as usize) {
                for &n in &t.leads_to {
                    if tech.techs.get(n as usize).is_some_and(|nt| nt.folder == folder) && seen.insert(n) {
                        group.push(n);
                    }
                }
            }
        }
        let rows = group.iter().filter_map(|&i| tech.techs.get(i as usize)).map(|t| t.x);
        let (low, high) = (rows.clone().min().unwrap_or(0), rows.max().unwrap_or(0));
        for &i in &group {
            if let Some(t) = tech.techs.get(i as usize) {
                out.push((i, (120.0 + t.y as f32 * SLOT, top + (t.x - low) as f32 * SLOT)));
            }
        }
        top += (high - low + 2) as f32 * SLOT;
    }
    out
}

fn placements(tech: &TechData, folder: &str, trees: &HashMap<String, (f32, f32)>) -> Vec<(u16, (f32, f32))> {
    if trees.is_empty() {
        return stacked_placements(tech, folder);
    }
    let mut root: HashMap<u16, (f32, f32)> = HashMap::new();
    let in_folder: Vec<u16> =
        tech.techs.iter().enumerate().filter(|(_, t)| t.folder == folder).map(|(i, _)| aoww_types::cast::to_u16(i)).collect();
    // Roots first, then everything that leads from them, breadth first.
    let mut queue: Vec<u16> =
        in_folder.iter().copied().filter(|&i| tech.techs.get(i as usize).is_some_and(|t| trees.contains_key(&t.id))).collect();
    for &r in &queue {
        if let Some(&pos) = tech.techs.get(r as usize).and_then(|t| trees.get(&t.id)) {
            root.insert(r, pos);
        }
    }
    let mut head = 0;
    while let Some(&t) = queue.get(head) {
        head += 1;
        let Some(&at) = root.get(&t) else { continue };
        if let Some(t_def) = tech.techs.get(t as usize) {
            for &n in &t_def.leads_to {
                if tech.techs.get(n as usize).is_some_and(|nt| nt.folder == folder) && !root.contains_key(&n) {
                    root.insert(n, at);
                    queue.push(n);
                }
            }
        }
    }
    in_folder
        .into_iter()
        .filter_map(|i| {
            let (gx, gy) = *root.get(&i)?;
            let t = tech.techs.get(i as usize)?;
            // A folder runs left to right by year: `y` (the year row in the
            // files) is the column, `x` the row.
            Some((i, (gx + t.y as f32 * SLOT, gy + t.x as f32 * SLOT)))
        })
        .collect()
}

/// Draws a line on `img` (1 pixel, no anti-aliasing).
fn line(img: &mut Image, a: (f32, f32), b: (f32, f32), c: [u8; 4]) {
    let n = aoww_types::cast::f32_to_i32((b.0 - a.0).abs().max((b.1 - a.1).abs()).ceil().max(1.0));
    for i in 0..=n {
        let t = i as f32 / n as f32;
        let (x, y) = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
        for d in 0..2 {
            let (x, y) = (aoww_types::cast::f32_to_i64(x) + d, aoww_types::cast::f32_to_i64(y));
            if x >= 0 && y >= 0 && x < i64::from(img.width) && y < i64::from(img.height) {
                let o = (aoww_types::cast::to_usize(y) * aoww_types::cast::to_usize(img.width) + aoww_types::cast::to_usize(x)) * 4;
                if let Some(dst) = img.rgba.get_mut(o..o + 4) {
                    dst.copy_from_slice(&c);
                }
            }
        }
    }
}

/// The technology tree for `state.folder`, over the map: the folder's
/// window, its tabs, and the technologies. The folder's content is drawn
/// off screen, scrolled, then copied into the window's frame, so nothing
/// spills over the tabs.
pub fn draw_tree(
    ui: &mut Ui,
    canvas: &mut Image,
    windows: &HashMap<String, Element>,
    snap: &Snapshot,
    player: u16,
    tech: &TechData,
    state: &ResearchUi,
) {
    let Some(window) = windows.get(TREE) else { return };
    let full = Rect { x: 0.0, y: 0.0, w: canvas.width as f32, h: canvas.height as f32 };
    // The window with the chosen folder's frame, content drawn separately.
    let mut shell = window.clone();
    let folder_name = state.folder.clone();
    shell.children.retain(|c| !FOLDERS.contains(&c.name.as_str()) && !DLC_FOLDERS.contains(&c.name.as_str()) || c.name == folder_name);
    let Some(folder) = find(window, &folder_name).cloned() else { return };
    if let Some(f) = find_mut(&mut shell, &folder_name) {
        f.children.clear();
        ui.clickable.insert(folder_name.clone());
    }
    for f in FOLDERS {
        ui.frame_overrides.insert(format!("{f}_tab"), if *f == folder_name { 2 } else { 1 });
    }
    ui.draw_element(canvas, &shell, full);
    ui.clickable.remove(&folder_name);
    let Some(view) = layout_of(ui, &folder_name) else { return };
    let (vw, vh) = (aoww_types::cast::f32_to_u32(view.w.max(1.0)), aoww_types::cast::f32_to_u32(view.h.max(1.0)));

    // The folder's content: background art, titles, and the grid boxes.
    let mut content = folder.clone();
    content.pos = (Len::Px(0.0), Len::Px(0.0));
    content.background = None;
    let mut trees: HashMap<String, (f32, f32)> = HashMap::new();
    for c in &content.children {
        if let Some(root) = c.name.strip_suffix("_tree") {
            trees.insert(root.to_owned(), (c.pos.0.resolve(0.0, 0.0), c.pos.1.resolve(0.0, 0.0)));
        }
    }
    let mut off = Image::new(vw, vh);
    let (sx, sy) = state.scroll;
    let origin = Rect { x: -sx, y: -sy, w: 1400.0, h: 1275.0 };
    let hits_before = ui.hits.len();
    ui.draw_element(&mut off, &content, origin);
    ui.hits.truncate(hits_before);

    let placed = placements(tech, &folder_name, &trees);
    let pos: HashMap<u16, (f32, f32)> = placed.iter().copied().collect();
    // Links from prerequisites (gold once researched).
    let researched: &[bool] = snap.researched.get(player as usize).map_or(&[], Vec::as_slice);
    for &(t, (x, y)) in &placed {
        if let Some(t_def) = tech.techs.get(t as usize) {
            for &n in &t_def.leads_to {
                if let Some(&(nx, ny)) = pos.get(&n) {
                    let c = if researched.get(t as usize).copied().unwrap_or(false) { [214, 170, 80, 255] } else { [120, 120, 112, 255] };
                    let (a, b) = ((x - sx + SLOT / 2.0, y - sy + SLOT / 2.0), (nx - sx + SLOT / 2.0, ny - sy + SLOT / 2.0));
                    line(&mut off, a, b, c);
                }
            }
        }
    }
    let large = windows.get(&format!("techtree_{folder_name}_item"));
    let small = windows.get(&format!("techtree_{folder_name}_small_item")).or(large);
    let mut tech_hits = Vec::new();
    for &(t, (x, y)) in &placed {
        let Some(def) = tech.techs.get(t as usize) else { continue };
        let big = !def.enables.is_empty();
        let Some(template) = (if big { large } else { small }) else { continue };
        let key = format!("t{t}");
        let mut e = keyed(template, &key, &[HIDDEN]);
        let st = state_name(snap, player, tech, t);
        let size = if big { "" } else { "_small" };
        let bg = [format!("GFX_technology_{folder_name}{size}_{st}_item_bg"), format!("GFX_technology_{st}_item_bg")]
            .into_iter()
            .find(|s| ui.gfx.sprites.contains_key(s))
            .unwrap_or_default();
        // The state's background: the item's own `background` (large
        // items) or its `bg` icon (small ones).
        if e.background.is_some() {
            e.background = Some(bg.clone());
        }
        if let Some(b) = find_mut(&mut e, &format!("bg_{key}")) {
            b.sprite = Some(bg.clone());
        }
        if let Some(icon) = find_mut(&mut e, &format!("Icon_{key}")) {
            icon.sprite = Some(format!("GFX_{}_medium", def.id));
        }
        // Vanilla title boxes are a single short line. Keep the full status in
        // the hover tooltip rather than clipping the name or lock reason.
        ui.text_overrides.insert(format!("Name_{key}"), tech_name(ui, def));

        if let Some(hint) = snap
            .research_bonus_desc
            .get(t as usize)
            .cloned()
            .flatten()
            .filter(|_| snap.research_player == Some(player) && st == "available")
        {
            ui.text_overrides.insert(format!("bonus_{key}"), hint);
            ui.hidden.remove(&format!("bonus_{key}"));
            ui.hidden.remove(&format!("bonus_icon_{key}"));
        } else {
            ui.hidden.insert(format!("bonus_{key}"));
            ui.hidden.insert(format!("bonus_icon_{key}"));
        }
        let r = Rect { x: x - sx, y: y - sy, w: SLOT, h: SLOT };
        ui.draw_element(&mut off, &e, r);
        // Clickable where it is fully in view.
        if r.x >= 0.0 && r.y >= 0.0 && r.x + SLOT <= view.w && r.y + SLOT <= view.h {
            tech_hits.push(Hit { name: format!("tech_{t}"), rect: Rect { x: view.x + r.x, y: view.y + r.y, w: SLOT, h: SLOT } });
        }
    }
    ui.hits.truncate(hits_before);
    draw_region(canvas, &off, 0.0, 0.0, vw as f32, vh as f32, view.x, view.y);
    if let Some(hit) = tech_hits.iter().find(|h| ui.hovered.as_deref() == Some(h.name.as_str()))
        && let Some(t) = hit.name.strip_prefix("tech_").and_then(|s| s.parse::<u16>().ok())
        && let Some(def) = tech.get(t)
    {
        let info = tech_status_info(&ui.loc, snap, player, t, def);
        let mut text = format!("{}\n{}", info.name, info.status_text);
        if let Some(bonus) = info.bonus_hint {
            text.push('\n');
            text.push_str(&ui.loc.template("ENGINE_RESEARCH_BONUS_HINT", &[("BONUS", &bonus)]));
        }
        super::draw_tooltip(ui, canvas, hit.rect.x, hit.rect.y + hit.rect.h + 4.0, &text);
    }
    ui.hits.extend(tech_hits);
}

/// What a click in the research panel or tree means.
pub enum Action {
    Facilities(bool),
    /// Open the tree to fill this slot.
    OpenTree(u8),
    CloseTree,
    Folder(String),
    Research(u8, u16),
    Cancel(u8),
    /// A technology that cannot be researched now.
    Unavailable,
}

pub fn click(button: &str, right: bool, state: &ResearchUi, snap: &Snapshot, player: u16, tech: &TechData) -> Option<Action> {
    if button == "facilities_tab" {
        return Some(Action::Facilities(true));
    }
    if button == "research_slots_tab" {
        return Some(Action::Facilities(false));
    }
    if let Some(i) = button.strip_prefix("research_slot_").and_then(|k| k.parse::<u8>().ok()) {
        return Some(if right { Action::Cancel(i) } else { Action::OpenTree(i) });
    }
    if !state.tree_open {
        return None;
    }
    if button == "close_button" {
        return Some(Action::CloseTree);
    }
    if let Some(f) = button.strip_suffix("_tab").filter(|f| FOLDERS.contains(f)) {
        return Some(Action::Folder(f.to_owned()));
    }
    if let Some(t) = button.strip_prefix("tech_").and_then(|k| k.parse::<u16>().ok()) {
        return Some(if state_name(snap, player, tech, t) == "available" { Action::Research(state.slot, t) } else { Action::Unavailable });
    }
    None
}

/// The folder of the technology being researched in `slot`, if any.
pub fn folder_of_slot(snap: &Snapshot, player: u16, tech: &TechData, slot: u8) -> Option<String> {
    let (t, _, _) = snap.current_research.get(player as usize)?.get(slot as usize).copied().flatten()?;
    let f = tech.get(t)?.folder.clone();
    FOLDERS.contains(&f.as_str()).then_some(f)
}

/// Returns the localized notice reason string for why `tech_idx` cannot be researched.
pub fn unavailable_reason(loc: &crate::assets::loc::Loc, snap: &Snapshot, player: u16, tech_idx: u16) -> String {
    use crate::view::economy_ui::ResearchState;
    match crate::query::economy_ui::research_state(snap, player, tech_idx) {
        ResearchState::Researched => loc.text("ENGINE_RESEARCH_ALREADY_RESEARCHED"),
        ResearchState::Researching => loc.text("ENGINE_RESEARCH_CURRENTLY_RESEARCHING"),
        _ => lock_reason_text(loc, snap, player, tech_idx),
    }
}

#[cfg(test)]
#[path = "research_ui_unit_tests.rs"]
mod tests;
