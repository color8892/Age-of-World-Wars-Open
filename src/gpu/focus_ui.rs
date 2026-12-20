//! The national focus tree inside the game's `nationalfocusview` window: each
//! focus as the game lays it out (96 x 130 pixels per grid step), its goal
//! icon over a name plate (`GFX_focus_unavailable` / `_can_start` /
//! `_completed`), prerequisite links, progress of the focus under way, and a
//! tooltip with what completing it does.

use crate::assets::image::Image;
use crate::assets::ui::{self, Hit, Rect, Ui};
use crate::focus::{self, Effect, FocusTree};
use glam::Vec2;

pub const STEP_X: f32 = 96.0;
pub const STEP_Y: f32 = 130.0;
const PLATE: (f32, f32) = (164.0, 50.0);
const ICON: (f32, f32) = (94.0, 76.0);

/// What the view shows for one country.
pub struct FocusView<'a> {
    pub bypass: Vec<bool>,
    pub tree: &'a FocusTree,
    pub done: &'a [bool],
    pub current: Option<(u16, u32)>,
    /// Per focus: can be started now (prerequisites and `available` trigger),
    /// as the simulation evaluated it; empty to use prerequisites only.
    pub allowed: &'a [bool],
    /// Pixel offset of the tree's grid origin inside the area.
    pub scroll: Vec2,
    /// State names by the game's state id, for effect descriptions.
    pub state_name: &'a dyn Fn(u32) -> Option<String>,
}

impl FocusView<'_> {
    fn can_start(&self, i: usize) -> bool {
        match self.allowed.get(i) {
            Some(&a) => a,
            None => focus::available(&self.tree.focuses, self.done, self.current, aoww_types::cast::to_u16(i)),
        }
    }
}

/// Where the tree is drawn: under the window's title bar, above the bottom edge.
pub fn area(screen: (u32, u32)) -> Rect {
    Rect { x: 8.0, y: 132.0, w: screen.0 as f32 - 16.0, h: screen.1 as f32 - 140.0 }
}

/// A scroll that puts the tree's first row in view, centred.
pub fn initial_scroll(tree: &FocusTree, screen: (u32, u32)) -> Vec2 {
    let a = area(screen);
    let roots: Vec<i32> = tree.focuses.iter().filter(|f| f.y == 0).map(|f| f.x).collect();
    let xs: Vec<i32> = if roots.is_empty() { tree.focuses.iter().map(|f| f.x).collect() } else { roots };
    let mid = xs.iter().sum::<i32>() as f32 / xs.len().max(1) as f32;
    Vec2::new(a.w / 2.0 - mid * STEP_X, 20.0)
}

fn put(canvas: &mut Image, clip: Rect, x: i64, y: i64, c: [u8; 4]) {
    if (x as f32) < clip.x || (y as f32) < clip.y || x as f32 >= clip.x + clip.w || y as f32 >= clip.y + clip.h {
        return;
    }
    if x < 0 || y < 0 || x >= i64::from(canvas.width) || y >= i64::from(canvas.height) {
        return;
    }
    let o = (aoww_types::cast::to_usize(y) * aoww_types::cast::to_usize(canvas.width) + aoww_types::cast::to_usize(x)) * 4;
    if let Some(dst) = canvas.rgba.get_mut(o..o + 4) {
        dst.copy_from_slice(&c);
    }
}

/// An axis-aligned line 3 pixels wide.
fn line(canvas: &mut Image, clip: Rect, a: Vec2, b: Vec2, c: [u8; 4]) {
    let (lo, hi) = (a.min(b), a.max(b));
    for y in aoww_types::cast::f32_to_i64(lo.y) - 1..=aoww_types::cast::f32_to_i64(hi.y) + 1 {
        for x in aoww_types::cast::f32_to_i64(lo.x) - 1..=aoww_types::cast::f32_to_i64(hi.x) + 1 {
            put(canvas, clip, x, y, c);
        }
    }
}

fn effect_text(ui: &Ui, e: &Effect, state_name: &dyn Fn(u32) -> Option<String>) -> String {
    let country = |t: &str| ui.loc.resolve(t);
    let state = |id: u32| state_name(id).unwrap_or_else(|| ui.loc.template("ENGINE_STATE_ID", &[("ID", &id.to_string())]));
    match *e {
        Effect::PoliticalPower(v) => ui.loc.template("ENGINE_FOCUS_PP", &[("VALUE", &format!("{:+}", v / 100))]),
        Effect::Stability(v) => ui.loc.template("ENGINE_FOCUS_STABILITY", &[("VALUE", &format!("{:+}", v / 10))]),
        Effect::WarSupport(v) => ui.loc.template("ENGINE_FOCUS_WAR_SUPPORT", &[("VALUE", &format!("{:+}", v / 10))]),
        Effect::Factories { military, count, state } => {
            let kind = ui.loc.text(if military { "军用工厂" } else { "民用工厂" });
            let where_ = state.and_then(state_name).map(|n| ui.loc.template("ENGINE_FOCUS_IN_STATE", &[("STATE", &n)])).unwrap_or_default();
            ui.loc.template("ENGINE_FOCUS_BUILD", &[("COUNT", &count.to_string()), ("KIND", &kind), ("WHERE", &where_)])
        }
        Effect::SetPolitics(ref p) => ui.loc.template("ENGINE_FOCUS_SET_POLITICS", &[("PARTY", &ui.loc.resolve(p))]),
        Effect::AddIdea(ref i) => ui.loc.template("ENGINE_FOCUS_ADD_IDEA", &[("IDEA", &ui.loc.resolve(i))]),
        Effect::Wargoal(ref t) => ui.loc.template("ENGINE_FOCUS_WARGOAL", &[("COUNTRY", &country(t))]),
        Effect::DeclareWar(ref t) => ui.loc.template("ENGINE_FOCUS_DECLARE_WAR", &[("COUNTRY", &country(t))]),
        Effect::Annex(ref t) => ui.loc.template("ENGINE_FOCUS_ANNEX", &[("COUNTRY", &country(t))]),
        Effect::TransferState(id, ref to) => match to {
            Some(t) => ui.loc.template("ENGINE_FOCUS_STATE_FOR", &[("COUNTRY", &country(t)), ("STATE", &state(id))]),
            None => ui.loc.template("ENGINE_FOCUS_STATE", &[("STATE", &state(id))]),
        },
    }
}

/// A focus's display name (see `focus::display_name`).
pub fn focus_name(ui: &Ui, id: &str) -> String {
    focus::display_name(&ui.loc, id)
}

/// Draws the tree into `canvas`, recording `focus_N` click areas, and the
/// hovered focus's tooltip.
pub fn draw(ui: &mut Ui, canvas: &mut Image, v: &FocusView, hovered: Option<&str>, screen: (u32, u32)) {
    let clip = area(screen);
    let origin = Vec2::new(clip.x, clip.y) + v.scroll;
    let fs = &v.tree.focuses;
    let pos = |i: usize| origin + fs.get(i).map_or(Vec2::ZERO, |f| Vec2::new(f.x as f32 * STEP_X, f.y as f32 * STEP_Y));
    let done = |i: usize| v.done.get(i).copied().unwrap_or(false);
    let visible = |p: Vec2| p.x > clip.x - 200.0 && p.x < clip.x + clip.w + 200.0 && p.y > clip.y - 200.0 && p.y < clip.y + clip.h + 60.0;

    // Links: from the bottom of each prerequisite's plate to the top of the
    // focus's icon; gold once the prerequisite is done.
    for (i, f) in fs.iter().enumerate() {
        let to = pos(i) + Vec2::new(0.0, 4.0);
        for g in &f.prerequisites {
            for &p in g {
                let from = pos(p as usize) + Vec2::new(0.0, ICON.1 + PLATE.1 - 8.0);
                if !visible(to) && !visible(from) {
                    continue;
                }
                let c = if done(p as usize) { [214, 170, 80, 255] } else { [110, 110, 104, 255] };
                let mid = (from.y + to.y) / 2.0;
                line(canvas, clip, from, Vec2::new(from.x, mid), c);
                line(canvas, clip, Vec2::new(from.x, mid), Vec2::new(to.x, mid), c);
                line(canvas, clip, Vec2::new(to.x, mid), to, c);
            }
        }
        // Mutually exclusive neighbours: a red link between the plates.
        for &e in &f.exclusive {
            if (e as usize) < i && fs.get(e as usize).is_some_and(|other| other.y == f.y) {
                let (a, b) = (pos(i), pos(e as usize));
                let y = a.y + ICON.1 + PLATE.1 / 2.0;
                line(
                    canvas,
                    clip,
                    Vec2::new(a.x.min(b.x) + PLATE.0 / 2.0, y),
                    Vec2::new(a.x.max(b.x) - PLATE.0 / 2.0, y),
                    [190, 50, 40, 255],
                );
            }
        }
    }

    let mut tooltip = None;
    for (i, f) in fs.iter().enumerate() {
        let p = pos(i);
        if !visible(p) {
            continue;
        }
        let current = v.current.filter(|c| c.0 as usize == i);
        let can_start = v.can_start(i);
        let plate = if done(i) {
            "GFX_focus_completed"
        } else if current.is_some() || can_start {
            "GFX_focus_can_start"
        } else {
            "GFX_focus_unavailable"
        };
        let icon_r = Rect { x: p.x - ICON.0 / 2.0, y: p.y, w: ICON.0, h: ICON.1 };
        let plate_r = Rect { x: p.x - PLATE.0 / 2.0, y: p.y + ICON.1 - 6.0, w: PLATE.0, h: PLATE.1 };
        // Everything must stay inside the window.
        if plate_r.y + plate_r.h > clip.y + clip.h || icon_r.y < clip.y {
            continue;
        }
        ui.draw_surface_sprite(canvas, plate, 1, plate_r);
        if ui.has_sprite(&f.icon) {
            ui.draw_sprite(canvas, &f.icon, 1, icon_r);
        } else {
            ui.draw_sprite(canvas, "GFX_goal_unknown", 1, icon_r);
        }
        let name = focus_name(ui, &f.id);
        let text_r = Rect { x: plate_r.x + 12.0, y: plate_r.y + 16.0, w: plate_r.w - 24.0, h: 20.0 };
        ui.draw_text(canvas, "hoi_16mbs", &name, text_r, crate::assets::gui::TextAlign::Centre, false);
        // Progress of the focus under way, as a bar along the plate's bottom.
        if let Some((_, days)) = current {
            let frac = days as f32 / f.days.max(1) as f32;
            let (x0, y0, w) = (plate_r.x + 14.0, plate_r.y + plate_r.h - 11.0, plate_r.w - 28.0);
            for y in 0..4 {
                for x in 0..aoww_types::cast::f32_to_i64(w) {
                    let on = (x as f32) < w * frac;
                    put(
                        canvas,
                        clip,
                        aoww_types::cast::f32_to_i64(x0) + x,
                        aoww_types::cast::f32_to_i64(y0) + y,
                        if on { [120, 210, 90, 255] } else { [30, 30, 30, 255] },
                    );
                }
            }
        }
        let hit = Rect { x: plate_r.x, y: icon_r.y, w: plate_r.w, h: plate_r.y + plate_r.h - icon_r.y };
        let bypass = v.bypass.get(i).copied().unwrap_or(false);
        let hit_name = if bypass { format!("focus_bypass_{i}") } else { format!("focus_{i}") };
        if hovered == Some(hit_name.as_str()) {
            tooltip = Some((i, hit));
        }
        ui.control_states.insert(hit_name.clone(), (hit, can_start || bypass, if bypass { format!("Bypass: {name}") } else { name }));
        ui.hits.push(Hit { name: hit_name, rect: hit });
    }

    if let Some((i, r)) = tooltip
        && let Some(f) = fs.get(i)
    {
        let mut lines = vec![ui.loc.template("ENGINE_FOCUS_TITLE", &[("NAME", &focus_name(ui, &f.id)), ("DAYS", &f.days.to_string())])];
        let state = if done(i) {
            ui.loc.text("已完成")
        } else if let Some((_, d)) = v.current.filter(|c| c.0 as usize == i) {
            ui.loc.template("ENGINE_FOCUS_IN_PROGRESS", &[("DAYS", &f.days.saturating_sub(d).to_string())])
        } else if v.can_start(i) {
            ui.loc.text("可以开始（点击）")
        } else {
            ui.loc.text("前置国策未完成、与已完成的国策互斥，或条件不满足")
        };
        lines.push(state);
        for e in &f.effects {
            lines.push(format!("· {}", effect_text(ui, e, v.state_name)));
        }
        if !f.unsupported.is_empty() {
            lines.push(ui.loc.template("ENGINE_FOCUS_UNSUPPORTED", &[("COUNT", &f.unsupported.len().to_string())]));
        }
        let mut y = r.y + r.h + 4.0;
        if y + lines.len() as f32 * 30.0 > (screen.1 as f32) {
            y = r.y - lines.len() as f32 * 30.0 - 4.0;
        }
        for l in lines {
            super::draw_tooltip(ui, canvas, r.x, y, &l);
            y += 30.0;
        }
    }
    let _ = ui::draw_image;
}
