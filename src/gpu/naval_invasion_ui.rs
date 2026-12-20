//! Naval invasion draft selection and live progress, using cached semantic views.

use super::ui_helpers::button;
use crate::assets::{
    gui::TextAlign,
    image::Image,
    ui::{Rect, Ui},
};
use crate::view::naval_invasion::*;
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Picker {
    Sources,
    Divisions,
    Targets,
    Countries,
}

pub enum Pending {
    Create { target: u32, divisions: Vec<u32> },
    Execute { plan: u32, target: u32, divisions: Vec<u32> },
    Cancel(u32),
}

#[derive(Default)]
pub struct InvasionUi {
    pub open: bool,
    pub plans_tab: bool,
    pub picker: Option<Picker>,
    pub picking_map: bool,
    pub page: usize,
    pub status_page: usize,
    pub source: Option<u32>,
    pub target: Option<u32>,
    pub target_country: Option<u16>,
    pub divisions: Vec<u32>,
    pub plan: Option<u32>,
    pub dirty: bool,
    pub version: Option<u64>,
    pub catalog: NavalInvasionCatalog,
    pub overview: NavalInvasionOverview,
    pub assessment: Option<NavalInvasionAssessment>,
    pub names: HashMap<u32, String>,
    pub countries: HashMap<u16, String>,
    pub feedback: String,
    pub pending: Option<Pending>,
    /// Session observations of actual launched division IDs; never saved as gameplay state.
    pub voyages: Vec<(u32, u32)>,
}

pub fn error_key(error: NavalInvasionError) -> &'static str {
    use NavalInvasionError::*;
    match error {
        EmptySelection => "ENGINE_INV_EMPTY",
        DivisionCap => "ENGINE_INV_DIVISION_CAP",
        PlanCap => "ENGINE_INV_PLAN_CAP",
        TargetNotCoastalLand => "ENGINE_INV_COAST",
        TargetNotOwnedOrEnemy => "ENGINE_INV_TARGET_OWNER",
        DivisionUnavailable => "ENGINE_INV_UNAVAILABLE",
        DivisionNotCoastal => "ENGINE_INV_INLAND",
        DivisionAssigned => "ENGINE_INV_ASSIGNED",
        PlanNotFound => "ENGINE_INV_PLAN_MISSING",
        Preparing => "ENGINE_INV_PREPARING",
        SourceNotFriendly => "ENGINE_INV_SOURCE_LOST",
        TargetNoLongerLegal => "ENGINE_INV_TARGET_LOST",
        NoRoute => "ENGINE_INV_ROUTE_BLOCKED",
        NoSeaControl => "ENGINE_INV_CONTROL_BLOCKED",
        NoLaunchableDivisions => "ENGINE_INV_NO_LAUNCH",
        InsufficientConvoys => "ENGINE_INV_CONVOYS_BLOCKED",
    }
}

impl InvasionUi {
    pub fn name(&self, province: u32) -> String {
        self.names.get(&province).cloned().unwrap_or_else(|| format!("#{province}"))
    }

    pub fn choose_target(&mut self, province: u32) -> bool {
        let Some(coast) = self.catalog.targets.iter().find(|c| c.province == province) else { return false };
        self.target = Some(province);
        self.target_country = Some(coast.controller);
        self.picker = None;
        self.picking_map = false;
        self.dirty = true;
        self.feedback.clear();
        true
    }

    pub fn observe_pending(&mut self, loc: &crate::assets::loc::Loc) {
        let Some(pending) = self.pending.take() else { return };
        let applied = match pending {
            Pending::Create { target, divisions } => {
                let plan = self.overview.plans.iter().find(|p| p.target == target && p.divisions == divisions);
                if let Some(plan) = plan {
                    self.plan = Some(plan.id);
                }
                plan.is_some()
            }
            Pending::Execute { plan, target, divisions } => {
                let launched = !self.overview.plans.iter().any(|p| p.id == plan)
                    && divisions.iter().any(|id| self.overview.sailings.iter().any(|s| s.division == *id && s.target == target));
                if launched {
                    for id in divisions {
                        self.voyages.retain(|(old, _)| *old != id);
                        self.voyages.push((id, target));
                    }
                    self.plan = None;
                }
                launched
            }
            Pending::Cancel(id) => !self.overview.plans.iter().any(|p| p.id == id),
        };
        self.feedback = loc.text(if applied { "ENGINE_INV_APPLIED" } else { "ENGINE_INV_NOT_APPLIED" });
    }

    pub fn pick(&mut self, picker: Picker) {
        self.picker = Some(picker);
        self.page = 0;
        self.picking_map = false;
        self.feedback.clear();
    }
}

fn fill(canvas: &mut Image, r: Rect, color: [u8; 4]) {
    super::ui_helpers::fill_rect(canvas, r, color);
}

fn text(ui: &mut Ui, canvas: &mut Image, value: &str, r: Rect) {
    ui.draw_text(canvas, "hoi_16mbs", value, r, TextAlign::Left, true);
}

fn label(ui: &Ui, key: &str, args: &[(&str, &str)]) -> String {
    ui.loc.template(key, args)
}

fn requirements(ui: &mut Ui, canvas: &mut Image, a: &NavalInvasionAssessment, x: f32, y: f32, w: f32) {
    let rows = [
        label(
            ui,
            "ENGINE_INV_CAPS",
            &[
                ("N", &a.division_count.to_string()),
                ("CAP", &a.division_cap.to_string()),
                ("PLANS", &a.plan_count.to_string()),
                ("MAX", &a.plan_cap.to_string()),
            ],
        ),
        label(ui, "ENGINE_INV_PREP", &[("LEFT", &a.days_left.to_string()), ("TOTAL", &a.prepare_days.to_string())]),
        label(ui, "ENGINE_INV_CONVOYS", &[("NEED", &a.convoys_needed.to_string()), ("FREE", &a.convoys_free.to_string())]),
        label(ui, "ENGINE_INV_CROSSING", &[("DAYS", &a.crossing_days.map_or("?".into(), |d| d.to_string()))]),
    ];
    for (i, row) in rows.iter().enumerate() {
        text(ui, canvas, row, Rect { x, y: y + i as f32 * 29.0, w, h: 26.0 });
    }
}

pub fn draw(ui: &mut Ui, canvas: &mut Image, state: &InvasionUi) {
    // Keep underlying fleet controls from receiving clicks through this panel.
    ui.clear_controls();
    let r = Rect { x: 16.0, y: 104.0, w: 760.0_f32.min(canvas.width as f32 - 32.0), h: 650.0_f32.min(canvas.height as f32 - 132.0) };
    fill(canvas, r, [25, 29, 27, 255]);
    fill(canvas, Rect { h: 38.0, ..r }, [63, 57, 43, 255]);
    let title = ui.loc.text("ENGINE_INV_TITLE");
    text(ui, canvas, &title, Rect { x: r.x + 14.0, y: r.y + 9.0, w: r.w - 125.0, h: 24.0 });
    let back = ui.loc.text("ENGINE_INV_BACK");
    button(ui, canvas, "invasion_back", &back, Rect { x: r.x + r.w - 105.0, y: r.y + 4.0, w: 98.0, h: 31.0 }, true);
    let draft = ui.loc.text("ENGINE_INV_DRAFT");
    let plans = ui.loc.text("ENGINE_INV_PLANS");
    button(ui, canvas, "invasion_tab_draft", &draft, Rect { x: r.x + 12.0, y: r.y + 45.0, w: 175.0, h: 33.0 }, true);
    button(ui, canvas, "invasion_tab_plans", &plans, Rect { x: r.x + 195.0, y: r.y + 45.0, w: 230.0, h: 33.0 }, true);
    let x = r.x + 14.0;
    let y = r.y + 96.0;
    let cw = (r.w - 42.0) / 2.0;
    let rx = x + cw + 14.0;
    if let Some(picker) = state.picker {
        draw_picker(ui, canvas, state, picker, Rect { x, y, w: r.w - 28.0, h: r.h - 115.0 });
        return;
    }
    if !state.plans_tab {
        let source =
            label(ui, "ENGINE_INV_SOURCE", &[("NAME", &state.source.map_or_else(|| ui.loc.text("ENGINE_INV_CHOOSE"), |p| state.name(p)))]);
        button(ui, canvas, "invasion_sources", &source, Rect { x, y, w: cw, h: 36.0 }, true);
        let divisions = label(ui, "ENGINE_INV_DIVISIONS", &[("N", &state.divisions.len().to_string())]);
        button(ui, canvas, "invasion_divisions", &divisions, Rect { x, y: y + 43.0, w: cw, h: 36.0 }, true);
        let target =
            label(ui, "ENGINE_INV_TARGET", &[("NAME", &state.target.map_or_else(|| ui.loc.text("ENGINE_INV_CHOOSE"), |p| state.name(p)))]);
        button(ui, canvas, "invasion_targets", &target, Rect { x, y: y + 86.0, w: cw, h: 36.0 }, true);
        let map = ui.loc.text(if state.picking_map { "ENGINE_INV_MAP_CANCEL" } else { "ENGINE_INV_MAP" });
        button(ui, canvas, "invasion_target_map", &map, Rect { x, y: y + 129.0, w: cw, h: 36.0 }, true);
        let hint = ui.loc.text(if state.picking_map { "ENGINE_INV_MAP_HINT" } else { "ENGINE_INV_SOURCE_HINT" });
        text(ui, canvas, &hint, Rect { x: rx, y, w: cw, h: 90.0 });
        if let Some(a) = &state.assessment {
            requirements(ui, canvas, a, x, y + 179.0, cw);
            let create = ui.loc.text(a.create_error.map_or("ENGINE_INV_CREATE_READY", error_key));
            text(ui, canvas, &create, Rect { x: rx, y: y + 100.0, w: cw, h: 60.0 });
            let launch = label(
                ui,
                "ENGINE_INV_LAUNCH_CHECK",
                &[("REASON", &ui.loc.text(a.create_error.or(a.execute_error).map_or("ENGINE_INV_LAUNCH_READY", error_key)))],
            );
            text(ui, canvas, &launch, Rect { x: rx, y: y + 165.0, w: cw, h: 66.0 });
            for (i, route) in a.routes.iter().take(4).enumerate() {
                let route_text = label(
                    ui,
                    "ENGINE_INV_ROUTE",
                    &[
                        ("SOURCE", &route.source.to_string()),
                        ("KM", &route.distance_m.map_or("?".into(), |m| (m / 1000).to_string())),
                        (
                            "CONTROL",
                            &ui.loc.text(match route.sea_control {
                                Some(true) => "ENGINE_INV_OK",
                                Some(false) => "ENGINE_INV_CONTROL_BLOCKED",
                                None => "ENGINE_INV_ROUTE_BLOCKED",
                            }),
                        ),
                    ],
                );
                text(ui, canvas, &route_text, Rect { x: rx, y: y + 235.0 + i as f32 * 32.0, w: cw, h: 31.0 });
            }
        } else {
            let hint = ui.loc.text("ENGINE_INV_SELECT_HINT");
            text(ui, canvas, &hint, Rect { x: rx, y: y + 105.0, w: cw, h: 68.0 });
        }
        let create = ui.loc.text("ENGINE_INV_CREATE");
        let clear = ui.loc.text("ENGINE_INV_CLEAR");
        button(ui, canvas, "invasion_clear", &clear, Rect { x, y: y + 310.0, w: cw, h: 34.0 }, !state.divisions.is_empty());
        button(
            ui,
            canvas,
            "invasion_create",
            &create,
            Rect { x, y: r.y + r.h - 48.0, w: cw, h: 36.0 },
            state.pending.is_none() && state.assessment.as_ref().is_some_and(|a| a.create_error.is_none()),
        );
        text(ui, canvas, &state.feedback, Rect { x: rx, y: r.y + r.h - 75.0, w: cw, h: 66.0 });
    } else {
        draw_progress(ui, canvas, state, r, x, rx, y, cw);
    }
}

fn draw_picker(ui: &mut Ui, canvas: &mut Image, state: &InvasionUi, picker: Picker, r: Rect) {
    let mut rows: Vec<(String, String, bool)> = Vec::new();
    let title = ui.loc.text(match picker {
        Picker::Sources => "ENGINE_INV_PICK_SOURCE",
        Picker::Divisions => "ENGINE_INV_PICK_DIVISIONS",
        Picker::Targets => "ENGINE_INV_PICK_TARGET",
        Picker::Countries => "ENGINE_INV_PICK_COUNTRY",
    });
    text(ui, canvas, &title, Rect { h: 28.0, ..r });
    match picker {
        Picker::Sources => {
            for c in &state.catalog.sources {
                let available = state.catalog.divisions.iter().filter(|d| d.source == c.province && d.eligibility.is_none()).count();
                let row = label(
                    ui,
                    "ENGINE_INV_SOURCE_ROW",
                    &[("NAME", &state.name(c.province)), ("PORT", &c.port_level.to_string()), ("N", &available.to_string())],
                );
                rows.push((format!("invasion_source_{}", c.province), row, true));
            }
        }
        Picker::Divisions => {
            for d in state.catalog.divisions.iter().filter(|d| state.source.is_none_or(|p| p == d.source)) {
                let reason = d.eligibility.map(|e| ui.loc.text(error_key(e))).unwrap_or_else(|| ui.loc.text("ENGINE_INV_OK"));
                rows.push((
                    format!("invasion_division_{}", d.id),
                    format!("{} #{} {} · {}", if state.divisions.contains(&d.id) { "[x]" } else { "[ ]" }, d.id, d.template_name, reason),
                    d.eligibility.is_none() || state.divisions.contains(&d.id),
                ));
            }
        }
        Picker::Targets => {
            for c in state.catalog.targets.iter().filter(|c| state.target_country.is_none_or(|country| c.controller == country)) {
                let country = state.countries.get(&c.controller).cloned().unwrap_or_else(|| c.controller.to_string());
                rows.push((format!("invasion_target_{}", c.province), format!("{} · {}", state.name(c.province), country), true));
            }
        }
        Picker::Countries => {
            let mut countries: Vec<_> = state.catalog.targets.iter().map(|c| c.controller).collect();
            countries.sort_unstable();
            countries.dedup();
            for c in countries {
                rows.push((
                    format!("invasion_target_country_{c}"),
                    state.countries.get(&c).cloned().unwrap_or_else(|| c.to_string()),
                    true,
                ));
            }
        }
    }
    let start = state.page.min(rows.len().saturating_sub(1));
    let count = rows.len();
    if count == 0 {
        let empty = ui.loc.text("ENGINE_INV_NONE");
        text(ui, canvas, &empty, Rect { y: r.y + 45.0, h: 65.0, ..r });
    }
    for (i, (id, row, enabled)) in rows.into_iter().skip(start).take(8).enumerate() {
        button(ui, canvas, &id, &row, Rect { y: r.y + 34.0 + i as f32 * 39.0, h: 35.0, ..r }, enabled);
    }
    let bottom = r.y + r.h - 39.0;
    for (id, key, bx, enabled) in [
        ("invasion_picker_prev", "ENGINE_INV_PREV", r.x, start > 0),
        ("invasion_picker_next", "ENGINE_INV_NEXT", r.x + 126.0, start + 8 < count),
        ("invasion_picker_back", "ENGINE_INV_RETURN", r.x + r.w - 132.0, true),
    ] {
        let name = ui.loc.text(key);
        button(ui, canvas, id, &name, Rect { x: bx, y: bottom, w: 120.0, h: 34.0 }, enabled);
    }
    if picker == Picker::Targets {
        let name = ui.loc.text("ENGINE_INV_PICK_COUNTRY");
        button(ui, canvas, "invasion_target_country", &name, Rect { x: r.x + 254.0, y: bottom, w: 210.0, h: 34.0 }, true);
    }
}

fn draw_progress(ui: &mut Ui, canvas: &mut Image, state: &InvasionUi, r: Rect, x: f32, rx: f32, y: f32, cw: f32) {
    let selected = state.plan.and_then(|id| state.overview.plans.iter().find(|p| p.id == id)).or_else(|| state.overview.plans.first());
    if let Some(plan) = selected {
        let row = label(ui, "ENGINE_INV_PLAN_ROW", &[("ID", &plan.id.to_string()), ("TARGET", &state.name(plan.target))]);
        button(ui, canvas, &format!("invasion_plan_{}", plan.id), &row, Rect { x, y, w: cw, h: 36.0 }, true);
        requirements(ui, canvas, &plan.assessment, x, y + 48.0, cw);
        let reason = ui.loc.text(plan.assessment.execute_error.map_or("ENGINE_INV_LAUNCH_READY", error_key));
        text(ui, canvas, &reason, Rect { x, y: y + 175.0, w: cw, h: 31.0 });
        let launch = label(
            ui,
            "ENGINE_INV_LAUNCH_CHECK",
            &[("REASON", &ui.loc.text(plan.assessment.launch_error_after_prepare.map_or("ENGINE_INV_LAUNCH_READY", error_key)))],
        );
        text(ui, canvas, &launch, Rect { x, y: y + 210.0, w: cw, h: 61.0 });
        let units =
            label(ui, "ENGINE_INV_PLAN_UNITS", &[("IDS", &plan.divisions.iter().map(u32::to_string).collect::<Vec<_>>().join(", "))]);
        text(ui, canvas, &units, Rect { x, y: y + 278.0, w: cw, h: 39.0 });
        let exec = ui.loc.text("ENGINE_INV_EXECUTE");
        button(
            ui,
            canvas,
            "invasion_execute",
            &exec,
            Rect { x, y: r.y + r.h - 90.0, w: cw, h: 35.0 },
            state.pending.is_none() && plan.assessment.execute_error.is_none(),
        );
        let cancel = ui.loc.text("ENGINE_INV_CANCEL");
        button(ui, canvas, "invasion_cancel", &cancel, Rect { x, y: r.y + r.h - 48.0, w: cw, h: 35.0 }, state.pending.is_none());
        if state.overview.plans.len() > 1 {
            let next = ui.loc.text("ENGINE_INV_NEXT_PLAN");
            button(ui, canvas, "invasion_plan_next", &next, Rect { x, y: y + 314.0, w: cw, h: 35.0 }, true);
        }
    } else {
        let empty = ui.loc.text("ENGINE_INV_NO_PLANS");
        text(ui, canvas, &empty, Rect { x, y, w: cw, h: 80.0 });
    }
    let mut rows = Vec::new();
    for s in &state.overview.sailings {
        rows.push(label(
            ui,
            if s.fighting_for_beach { "ENGINE_INV_FIGHTING" } else { "ENGINE_INV_SAILING" },
            &[
                ("ID", &s.division.to_string()),
                ("TARGET", &s.target.to_string()),
                ("DAYS", &s.days_left.to_string()),
                ("N", &s.convoys.to_string()),
            ],
        ));
    }
    for l in &state.overview.landings {
        rows.push(label(
            ui,
            "ENGINE_INV_LANDING",
            &[("ID", &l.division.to_string()), ("TARGET", &l.province.to_string()), ("PCT", &format!("{:.0}", l.progress * 100.0))],
        ));
    }
    for &(id, target) in &state.voyages {
        if state.overview.sailings.iter().any(|s| s.division == id) || state.overview.landings.iter().any(|l| l.division == id) {
            continue;
        }
        let unit = state.overview.units.iter().find(|u| u.id == id && u.alive);
        let key = if unit.is_some_and(|u| u.province == target) {
            "ENGINE_INV_ARRIVED"
        } else if unit.is_some() {
            "ENGINE_INV_ENDED_ELSEWHERE"
        } else {
            "ENGINE_INV_UNIT_GONE"
        };
        rows.push(label(
            ui,
            key,
            &[("ID", &id.to_string()), ("TARGET", &target.to_string()), ("LOC", &unit.map_or("?".into(), |u| u.province.to_string()))],
        ));
    }
    let title = ui.loc.text("ENGINE_INV_VOYAGES");
    text(ui, canvas, &title, Rect { x: rx, y, w: cw, h: 27.0 });
    if rows.is_empty() {
        rows.push(ui.loc.text("ENGINE_INV_NO_VOYAGES"));
    }
    let count = rows.len();
    let start = state.status_page.min(count.saturating_sub(1));
    for (i, row) in rows.iter().skip(start).take(6).enumerate() {
        text(ui, canvas, row, Rect { x: rx, y: y + 34.0 + i as f32 * 48.0, w: cw, h: 43.0 });
    }
    for (id, key, bx, enabled) in [
        ("invasion_status_prev", "ENGINE_INV_PREV", rx, start > 0),
        ("invasion_status_next", "ENGINE_INV_NEXT", rx + 126.0, start + 6 < count),
    ] {
        let name = ui.loc.text(key);
        button(ui, canvas, id, &name, Rect { x: bx, y: r.y + r.h - 90.0, w: 120.0, h: 35.0 }, enabled);
    }
    text(ui, canvas, &state.feedback, Rect { x: rx, y: r.y + r.h - 48.0, w: cw, h: 42.0 });
}
