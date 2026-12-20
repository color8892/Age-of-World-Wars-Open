//! Paradrop draft selection and live progress, using cached semantic views.

use super::ui_helpers::button;
use crate::assets::{
    gui::TextAlign,
    image::Image,
    ui::{Rect, Ui},
};
use crate::view::paradrop::*;
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Picker {
    Sources,
    Divisions,
    Targets,
    Countries,
    Plans,
    Members,
    Transports,
}

pub enum Pending {
    Create { target: u32, divisions: Vec<u32> },
    Execute { plan: u32, target: u32, divisions: Vec<u32> },
    Cancel(u32),
    CancelFlight(u64),
    Transports { plan: u32, wings: Vec<u32> },
}

#[derive(Default)]
pub struct ParadropUi {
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
    pub catalog: ParadropCatalog,
    pub overview: ParadropOverview,
    pub assessment: Option<ParadropAssessment>,
    pub names: HashMap<u32, String>,
    pub countries: HashMap<u16, String>,
    pub base_names: HashMap<u16, String>,
    pub feedback: String,
    pub pending: Option<Pending>,
    /// Session observations of actual drops; never a permanent completion history.
    pub drops_session: Vec<(u32, u32)>,
}

pub fn error_key(error: ParadropError) -> &'static str {
    use ParadropError::*;
    match error {
        EmptySelection => "ENGINE_PARA_EMPTY",
        DivisionCap => "ENGINE_PARA_DIVISION_CAP",
        PlanCap => "ENGINE_PARA_PLAN_CAP",
        TargetNotLand => "ENGINE_PARA_LAND",
        TargetNotOwnedOrEnemy => "ENGINE_PARA_TARGET_OWNER",
        TargetOccupied => "ENGINE_PARA_OCCUPIED",
        DivisionAtSea | DivisionAtSeaCreation => "ENGINE_PARA_AT_SEA",
        DivisionUnavailable => "ENGINE_PARA_UNAVAILABLE",
        TemplateUnavailable => "ENGINE_PARA_TEMPLATE",
        DivisionCannotParadrop => "ENGINE_PARA_CANNOT_DROP",
        DivisionAssigned => "ENGINE_PARA_ASSIGNED",
        PlanNotFound => "ENGINE_PARA_PLAN_MISSING",
        Preparing => "ENGINE_PARA_PREPARING",
        InsufficientTransport => "ENGINE_PARA_TRANSPORT_BLOCKED",
        NoAirSuperiority => "ENGINE_PARA_CONTROL_BLOCKED",
        NoFuel => "ENGINE_PARA_FUEL_BLOCKED",
        InsufficientCommandPower => "ENGINE_PARA_COMMAND_POWER_BLOCKED",
        UnresolvedTargetModifiers => "ENGINE_PARA_TARGET_MODIFIER_BLOCKED",
    }
}

impl ParadropUi {
    pub fn name(&self, province: u32) -> String {
        self.names.get(&province).cloned().unwrap_or_else(|| format!("#{province}"))
    }

    pub fn base_name(&self, state: u16) -> String {
        self.base_names.get(&state).cloned().unwrap_or_else(|| format!("#{state}"))
    }

    pub fn choose_target(&mut self, province: u32) -> bool {
        let Some(target) = self.catalog.targets.iter().find(|c| c.province == province) else { return false };
        self.target = Some(province);
        self.target_country = Some(target.controller);
        self.picker = None;
        self.picking_map = false;
        self.dirty = true;
        self.feedback.clear();
        true
    }

    pub fn observe_pending(&mut self, loc: &crate::assets::loc::Loc) {
        let Some(pending) = self.pending.take() else { return };
        let executing = matches!(&pending, Pending::Execute { .. });
        let applied = match pending {
            Pending::Create { target, divisions } => {
                let plan = self.overview.plans.iter().find(|p| p.target == target && p.divisions == divisions);
                if let Some(plan) = plan {
                    self.plan = Some(plan.id);
                }
                plan.is_some()
            }
            Pending::Execute { plan, target, divisions } => {
                let remaining = self.overview.plans.iter().find(|p| p.id == plan);
                let mut applied =
                    self.overview.flights.iter().any(|f| f.plan == Some(plan) && f.target == target && divisions.contains(&f.division));
                for id in divisions {
                    if remaining.is_none_or(|p| !p.divisions.contains(&id))
                        && self.overview.drops.iter().any(|d| d.division == id && d.province == target)
                    {
                        self.drops_session.retain(|(old, _)| *old != id);
                        self.drops_session.push((id, target));
                        applied = true;
                    }
                }
                if remaining.is_none() {
                    self.plan = None;
                }
                applied
            }
            Pending::Cancel(id) => !self.overview.plans.iter().any(|p| p.id == id),
            Pending::CancelFlight(id) => {
                self.overview.flights.iter().any(|f| f.id == id && f.cancelled)
                    || self.overview.outcomes.iter().any(|h| h.id == id && h.result == "cancelled")
            }
            Pending::Transports { plan, wings } => self.overview.plans.iter().any(|p| p.id == plan && p.selected_wings == wings),
        };
        self.feedback = if applied && executing {
            if loc.language.contains("chinese") {
                "運輸飛行已提交；落地結果將在實際飛行後顯示".into()
            } else {
                "Transport flight committed; landing follows the actual flight".into()
            }
        } else {
            loc.text(if applied { "ENGINE_PARA_APPLIED" } else { "ENGINE_PARA_NOT_APPLIED" })
        };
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

// Evaluate localisation before taking the mutable renderer borrow.
macro_rules! paint_text {
    ($ui:expr, $canvas:expr, $value:expr, $r:expr) => {{
        let value = $value;
        text($ui, $canvas, value, $r);
    }};
}
macro_rules! paint_button {
    ($ui:expr, $canvas:expr, $id:expr, $value:expr, $r:expr, $enabled:expr) => {{
        let value = $value;
        button($ui, $canvas, $id, value, $r, $enabled);
    }};
}

fn requirements(ui: &mut Ui, canvas: &mut Image, a: &ParadropAssessment, r: Rect) {
    let rows = [
        label(
            ui,
            "ENGINE_PARA_CAPS",
            &[
                ("N", &a.division_count.to_string()),
                ("CAP", &a.division_cap.to_string()),
                ("PLANS", &a.plan_count.to_string()),
                ("MAX", &a.plan_cap.to_string()),
            ],
        ),
        label(ui, "ENGINE_PARA_PREP", &[("LEFT", &a.days_left.to_string()), ("TOTAL", &a.prepare_days.to_string())]),
        label(
            ui,
            "ENGINE_PARA_TRANSPORT",
            &[("NEED", &a.planes_needed.to_string()), ("TOTAL", &a.transport_planes.to_string()), ("IDLE", &a.idle_planes.to_string())],
        ),
        label(
            ui,
            "ENGINE_PARA_PARTIAL",
            &[("LAUNCH", &a.launchable.to_string()), ("WAIT", &a.remaining.to_string()), ("REMOVED", &a.removed.to_string())],
        ),
    ];
    for (i, row) in rows.iter().enumerate() {
        paint_text!(ui, canvas, row, Rect { y: r.y + i as f32 * 36.0, h: 34.0, ..r });
    }
}

pub fn draw(ui: &mut Ui, canvas: &mut Image, state: &ParadropUi) {
    ui.clear_controls();
    let r = Rect { x: 16.0, y: 104.0, w: 930.0_f32.min(canvas.width as f32 - 32.0), h: 730.0_f32.min(canvas.height as f32 - 132.0) };
    fill(canvas, r, [25, 29, 27, 255]);
    fill(canvas, Rect { h: 38.0, ..r }, [63, 57, 43, 255]);
    paint_text!(ui, canvas, &ui.loc.text("ENGINE_PARA_TITLE"), Rect { x: r.x + 14.0, y: r.y + 9.0, w: r.w - 170.0, h: 24.0 });
    paint_button!(
        ui,
        canvas,
        "paradrop_back",
        &ui.loc.text("ENGINE_PARA_BACK"),
        Rect { x: r.x + r.w - 155.0, y: r.y + 4.0, w: 148.0, h: 31.0 },
        true
    );
    paint_button!(
        ui,
        canvas,
        "paradrop_tab_draft",
        &ui.loc.text("ENGINE_PARA_DRAFT"),
        Rect { x: r.x + 12.0, y: r.y + 45.0, w: 210.0, h: 33.0 },
        true
    );
    paint_button!(
        ui,
        canvas,
        "paradrop_tab_plans",
        &ui.loc.text("ENGINE_PARA_PLANS"),
        Rect { x: r.x + 230.0, y: r.y + 45.0, w: 270.0, h: 33.0 },
        true
    );
    let x = r.x + 14.0;
    let y = r.y + 96.0;
    let cw = (r.w - 42.0) / 2.0;
    let rx = x + cw + 14.0;
    if let Some(picker) = state.picker {
        draw_picker(ui, canvas, state, picker, Rect { x, y, w: r.w - 28.0, h: r.h - 115.0 });
        return;
    }
    if state.plans_tab {
        draw_progress(ui, canvas, state, r, x, rx, y, cw);
        return;
    }
    let source =
        label(ui, "ENGINE_PARA_SOURCE", &[("NAME", &state.source.map_or_else(|| ui.loc.text("ENGINE_PARA_ALL"), |p| state.name(p)))]);
    let target =
        label(ui, "ENGINE_PARA_TARGET", &[("NAME", &state.target.map_or_else(|| ui.loc.text("ENGINE_PARA_CHOOSE"), |p| state.name(p)))]);
    for (id, name, dy) in [
        ("paradrop_sources", source, 0.0),
        ("paradrop_divisions", label(ui, "ENGINE_PARA_DIVISIONS", &[("N", &state.divisions.len().to_string())]), 43.0),
        ("paradrop_targets", target, 86.0),
        ("paradrop_target_map", ui.loc.text(if state.picking_map { "ENGINE_PARA_MAP_CANCEL" } else { "ENGINE_PARA_MAP" }), 129.0),
    ] {
        paint_button!(ui, canvas, id, &name, Rect { x, y: y + dy, w: cw, h: 36.0 }, true);
    }
    paint_text!(
        ui,
        canvas,
        &ui.loc.text(if state.picking_map { "ENGINE_PARA_MAP_HINT" } else { "ENGINE_PARA_SOURCE_HINT" }),
        Rect { x: rx, y, w: cw, h: 96.0 }
    );
    if let Some(a) = &state.assessment {
        requirements(ui, canvas, a, Rect { x, y: y + 185.0, w: cw, h: 144.0 });
        let create = label(
            ui,
            "ENGINE_PARA_CREATE_CHECK",
            &[("REASON", &ui.loc.text(a.create_error.map_or("ENGINE_PARA_CREATE_READY", error_key)))],
        );
        paint_text!(ui, canvas, &create, Rect { x: rx, y: y + 100.0, w: cw, h: 65.0 });
        let launch = label(
            ui,
            "ENGINE_PARA_LAUNCH_CHECK",
            &[("REASON", &ui.loc.text(a.create_error.or(a.launch_error_after_prepare).map_or("ENGINE_PARA_LAUNCH_READY", error_key)))],
        );
        paint_text!(ui, canvas, &launch, Rect { x: rx, y: y + 168.0, w: cw, h: 62.0 });
        draw_transports(ui, canvas, state, a, Rect { x: rx, y: y + 236.0, w: cw, h: 210.0 });
    } else {
        paint_text!(ui, canvas, &ui.loc.text("ENGINE_PARA_SELECT_HINT"), Rect { x: rx, y: y + 105.0, w: cw, h: 75.0 });
    }
    paint_text!(ui, canvas, &ui.loc.text("ENGINE_PARA_CREATE_HINT"), Rect { x, y: y + 337.0, w: cw, h: 94.0 });
    paint_button!(
        ui,
        canvas,
        "paradrop_clear",
        &ui.loc.text("ENGINE_PARA_CLEAR"),
        Rect { x, y: y + 442.0, w: cw, h: 34.0 },
        !state.divisions.is_empty()
    );
    paint_button!(
        ui,
        canvas,
        "paradrop_create",
        &ui.loc.text("ENGINE_PARA_CREATE"),
        Rect { x, y: r.y + r.h - 48.0, w: cw, h: 36.0 },
        state.pending.is_none() && state.assessment.as_ref().is_some_and(|a| a.create_error.is_none())
    );
    paint_text!(ui, canvas, &state.feedback, Rect { x: rx, y: r.y + r.h - 66.0, w: cw, h: 58.0 });
}

fn draw_transports(ui: &mut Ui, canvas: &mut Image, state: &ParadropUi, a: &ParadropAssessment, r: Rect) {
    let count = a.transports.len();
    let start = state.status_page.min(count.saturating_sub(1));
    for (i, t) in a.transports.iter().skip(start).take(3).enumerate() {
        let range = ui.loc.text(match t.in_range {
            Some(true) => "ENGINE_PARA_IN_RANGE",
            Some(false) => "ENGINE_PARA_OUT_RANGE",
            None => "ENGINE_PARA_UNKNOWN",
        });
        let route = ui.loc.text(match t.route_allowed {
            Some(true) => "ENGINE_PARA_ROUTE_OK",
            Some(false) => "ENGINE_PARA_CONTROL_BLOCKED",
            None => "ENGINE_PARA_UNKNOWN",
        });
        let mission = ui.loc.text(if t.mission != crate::sim::AirMission::None {
            "ENGINE_PARA_TASKED"
        } else if t.available {
            "ENGINE_PARA_STANDBY"
        } else {
            "ENGINE_PARA_TRANSPORT_UNAVAILABLE"
        });
        let row = label(
            ui,
            "ENGINE_PARA_WING",
            &[
                ("ID", &t.id.to_string()),
                ("BASE", &state.base_name(t.base_state)),
                ("N", &t.count.to_string()),
                ("DAYS", &t.busy_days.to_string()),
                ("MISSION", &mission),
                ("RANGE", &range),
                ("ROUTE", &route),
            ],
        );
        paint_text!(ui, canvas, &row, Rect { y: r.y + i as f32 * 61.0, h: 59.0, ..r });
    }
    if count == 0 {
        paint_text!(ui, canvas, &ui.loc.text("ENGINE_PARA_NO_TRANSPORT"), Rect { h: 55.0, ..r });
    }
    for (id, key, bx, enabled) in [
        ("paradrop_status_prev", "ENGINE_PARA_PREV", r.x, start > 0),
        ("paradrop_status_next", "ENGINE_PARA_NEXT", r.x + 126.0, start + 3 < count),
    ] {
        paint_button!(ui, canvas, id, &ui.loc.text(key), Rect { x: bx, y: r.y + 189.0, w: 120.0, h: 34.0 }, enabled);
    }
}

fn draw_picker(ui: &mut Ui, canvas: &mut Image, state: &ParadropUi, picker: Picker, r: Rect) {
    let mut rows: Vec<(String, String, bool)> = Vec::new();
    paint_text!(
        ui,
        canvas,
        &ui.loc.text(match picker {
            Picker::Sources => "ENGINE_PARA_PICK_SOURCE",
            Picker::Divisions => "ENGINE_PARA_PICK_DIVISIONS",
            Picker::Targets => "ENGINE_PARA_PICK_TARGET",
            Picker::Countries => "ENGINE_PARA_PICK_COUNTRY",
            Picker::Plans => "ENGINE_PARA_PICK_PLAN",
            Picker::Members => "ENGINE_PARA_PICK_MEMBERS",
            Picker::Transports => "ENGINE_PARA_PICK_TRANSPORTS",
        }),
        Rect { h: 28.0, ..r }
    );
    match picker {
        Picker::Sources => {
            rows.push(("paradrop_source_all".into(), ui.loc.text("ENGINE_PARA_ALL"), true));
            for &province in &state.catalog.sources {
                let n = state.catalog.divisions.iter().filter(|d| d.source == province && d.eligibility.is_none()).count();
                rows.push((
                    format!("paradrop_source_{province}"),
                    label(ui, "ENGINE_PARA_SOURCE_ROW", &[("NAME", &state.name(province)), ("N", &n.to_string())]),
                    true,
                ));
            }
        }
        Picker::Divisions => {
            for d in state.catalog.divisions.iter().filter(|d| state.source.is_none_or(|p| p == d.source)) {
                let reason = ui.loc.text(d.eligibility.map_or("ENGINE_PARA_OK", error_key));
                let row = label(
                    ui,
                    "ENGINE_PARA_DIVISION_ROW",
                    &[
                        ("MARK", if state.divisions.contains(&d.id) { "[x]" } else { "[ ]" }),
                        ("ID", &d.id.to_string()),
                        ("NAME", &d.template_name),
                        ("SOURCE", &state.name(d.source)),
                        ("NEED", &d.planes_needed.to_string()),
                        ("REASON", &reason),
                    ],
                );
                rows.push((format!("paradrop_division_{}", d.id), row, d.eligibility.is_none() || state.divisions.contains(&d.id)));
            }
        }
        Picker::Targets => {
            for t in state.catalog.targets.iter().filter(|t| state.target_country.is_none_or(|c| c == t.controller)) {
                let country = state.countries.get(&t.controller).cloned().unwrap_or_else(|| t.controller.to_string());
                rows.push((
                    format!("paradrop_target_{}", t.province),
                    label(ui, "ENGINE_PARA_TARGET_ROW", &[("NAME", &state.name(t.province)), ("COUNTRY", &country)]),
                    true,
                ));
            }
        }
        Picker::Countries => {
            rows.push(("paradrop_target_country_all".into(), ui.loc.text("ENGINE_PARA_ALL_COUNTRIES"), true));
            let mut countries: Vec<_> = state.catalog.targets.iter().map(|t| t.controller).collect();
            countries.sort_unstable();
            countries.dedup();
            for c in countries {
                rows.push((
                    format!("paradrop_target_country_{c}"),
                    state.countries.get(&c).cloned().unwrap_or_else(|| c.to_string()),
                    true,
                ));
            }
        }
        Picker::Plans => {
            for p in &state.overview.plans {
                rows.push((
                    format!("paradrop_plan_{}", p.id),
                    label(
                        ui,
                        "ENGINE_PARA_PLAN_ROW",
                        &[
                            ("ID", &p.id.to_string()),
                            ("TARGET", &state.name(p.target)),
                            ("DAYS", &p.assessment.days_left.to_string()),
                            ("N", &p.divisions.len().to_string()),
                        ],
                    ),
                    true,
                ));
            }
        }
        Picker::Members | Picker::Transports => {
            let a = if state.plans_tab {
                state
                    .plan
                    .and_then(|id| state.overview.plans.iter().find(|p| p.id == id))
                    .or_else(|| state.overview.plans.first())
                    .map(|p| &p.assessment)
            } else {
                state.assessment.as_ref()
            };
            if let Some(a) = a {
                if picker == Picker::Members {
                    for m in &a.members {
                        let reason =
                            ui.loc.text(if m.removed { "ENGINE_PARA_REMOVED" } else { m.error.map_or("ENGINE_PARA_OK", error_key) });
                        rows.push((
                            format!("paradrop_member_{}", m.division),
                            label(
                                ui,
                                "ENGINE_PARA_MEMBER",
                                &[("ID", &m.division.to_string()), ("NEED", &m.planes_needed.to_string()), ("REASON", &reason)],
                            ),
                            false,
                        ));
                    }
                } else {
                    for t in &a.transports {
                        let range = ui.loc.text(match t.in_range {
                            Some(true) => "ENGINE_PARA_IN_RANGE",
                            Some(false) => "ENGINE_PARA_OUT_RANGE",
                            None => "ENGINE_PARA_UNKNOWN",
                        });
                        let route = ui.loc.text(match t.route_allowed {
                            Some(true) => "ENGINE_PARA_ROUTE_OK",
                            Some(false) => "ENGINE_PARA_CONTROL_BLOCKED",
                            None => "ENGINE_PARA_UNKNOWN",
                        });
                        let mission = ui.loc.text(if t.mission != crate::sim::AirMission::None {
                            "ENGINE_PARA_TASKED"
                        } else if t.available {
                            "ENGINE_PARA_STANDBY"
                        } else {
                            "ENGINE_PARA_TRANSPORT_UNAVAILABLE"
                        });
                        let plan = state
                            .plan
                            .and_then(|id| state.overview.plans.iter().find(|p| p.id == id))
                            .or_else(|| state.overview.plans.first());
                        let selected = plan.is_some_and(|p| p.selected_wings.contains(&t.id));
                        let row = label(
                            ui,
                            "ENGINE_PARA_WING",
                            &[
                                ("ID", &t.id.to_string()),
                                ("BASE", &state.base_name(t.base_state)),
                                ("N", &t.count.to_string()),
                                ("DAYS", &t.busy_days.to_string()),
                                ("MISSION", &mission),
                                ("RANGE", &range),
                                ("ROUTE", &route),
                            ],
                        );
                        rows.push((
                            format!("paradrop_wing_{}", t.id),
                            format!("{} {row}", if selected { "[x]" } else { "[ ]" }),
                            state.plans_tab && plan.is_some() && state.pending.is_none(),
                        ));
                    }
                }
            }
        }
    }
    let count = rows.len();
    let start = state.page.min(count.saturating_sub(1));
    if count == 0 {
        paint_text!(ui, canvas, &ui.loc.text("ENGINE_PARA_NONE"), Rect { y: r.y + 45.0, h: 65.0, ..r });
    }
    for (i, (id, row, enabled)) in rows.into_iter().skip(start).take(8).enumerate() {
        let row_rect = Rect { y: r.y + 34.0 + i as f32 * 51.0, h: 47.0, ..r };
        if picker == Picker::Members {
            paint_text!(ui, canvas, &row, row_rect);
        } else {
            paint_button!(ui, canvas, &id, &row, row_rect, enabled);
        }
    }
    let bottom = r.y + r.h - 39.0;
    for (id, key, bx, enabled) in [
        ("paradrop_picker_prev", "ENGINE_PARA_PREV", r.x, start > 0),
        ("paradrop_picker_next", "ENGINE_PARA_NEXT", r.x + 126.0, start + 8 < count),
        ("paradrop_picker_back", "ENGINE_PARA_RETURN", r.x + r.w - 132.0, true),
    ] {
        paint_button!(ui, canvas, id, &ui.loc.text(key), Rect { x: bx, y: bottom, w: 120.0, h: 34.0 }, enabled);
    }
    if picker == Picker::Targets {
        paint_button!(
            ui,
            canvas,
            "paradrop_target_country",
            &ui.loc.text("ENGINE_PARA_PICK_COUNTRY"),
            Rect { x: r.x + 254.0, y: bottom, w: 285.0, h: 34.0 },
            true
        );
    }
}

fn draw_progress(ui: &mut Ui, canvas: &mut Image, state: &ParadropUi, r: Rect, x: f32, rx: f32, y: f32, cw: f32) {
    let selected = state.plan.and_then(|id| state.overview.plans.iter().find(|p| p.id == id)).or_else(|| state.overview.plans.first());
    paint_button!(
        ui,
        canvas,
        "paradrop_plans",
        &ui.loc.text("ENGINE_PARA_PICK_PLAN"),
        Rect { x, y, w: cw, h: 35.0 },
        !state.overview.plans.is_empty()
    );
    if let Some(p) = selected {
        paint_text!(
            ui,
            canvas,
            &label(
                ui,
                "ENGINE_PARA_PLAN_ROW",
                &[
                    ("ID", &p.id.to_string()),
                    ("TARGET", &state.name(p.target)),
                    ("DAYS", &p.assessment.days_left.to_string()),
                    ("N", &p.divisions.len().to_string())
                ]
            ),
            Rect { x, y: y + 44.0, w: cw, h: 45.0 }
        );
        requirements(ui, canvas, &p.assessment, Rect { x, y: y + 94.0, w: cw, h: 144.0 });
        let reason = ui
            .loc
            .text(p.assessment.execute_error.or(p.assessment.launch_error_after_prepare).map_or("ENGINE_PARA_LAUNCH_READY", error_key));
        paint_text!(ui, canvas, &reason, Rect { x, y: y + 244.0, w: cw, h: 48.0 });
        paint_text!(ui, canvas, &ui.loc.text("ENGINE_PARA_PARTIAL_HINT"), Rect { x, y: y + 297.0, w: cw, h: 80.0 });
        paint_button!(
            ui,
            canvas,
            "paradrop_members",
            &ui.loc.text("ENGINE_PARA_PICK_MEMBERS"),
            Rect { x, y: y + 381.0, w: cw, h: 35.0 },
            true
        );
        paint_button!(
            ui,
            canvas,
            "paradrop_transports",
            &ui.loc.text("ENGINE_PARA_PICK_TRANSPORTS"),
            Rect { x, y: y + 424.0, w: cw, h: 35.0 },
            true
        );
        paint_button!(
            ui,
            canvas,
            "paradrop_execute",
            &ui.loc.text("ENGINE_PARA_EXECUTE"),
            Rect { x, y: r.y + r.h - 90.0, w: cw, h: 35.0 },
            state.pending.is_none() && p.assessment.execute_error.is_none() && p.assessment.launchable > 0
        );
        paint_button!(
            ui,
            canvas,
            "paradrop_cancel",
            &ui.loc.text("ENGINE_PARA_CANCEL"),
            Rect { x, y: r.y + r.h - 48.0, w: cw, h: 35.0 },
            state.pending.is_none()
        );
    } else {
        paint_text!(ui, canvas, &ui.loc.text("ENGINE_PARA_NO_PLANS"), Rect { x, y: y + 45.0, w: cw, h: 65.0 });
    }
    let mut rows = Vec::new();
    let mut flight_buttons = Vec::new();
    for flight in &state.overview.flights {
        let status = if ui.loc.language.contains("chinese") {
            format!(
                "航班 #{} · 師 {} · {}→{} · 飛機 {}/{} · 已送達 {}{}",
                flight.id,
                flight.division,
                state.name(flight.source),
                state.name(flight.target),
                flight.survived,
                flight.departed,
                flight.delivered,
                if flight.cancel_available { " · 取消任務" } else { " · 已取消" }
            )
        } else {
            format!(
                "Flight #{} · division {} · {}→{} · planes {}/{} · delivered {}{}",
                flight.id,
                flight.division,
                state.name(flight.source),
                state.name(flight.target),
                flight.survived,
                flight.departed,
                flight.delivered,
                if flight.cancel_available { " · Cancel flight" } else { " · Cancelled" }
            )
        };
        if flight.cancel_available {
            flight_buttons.push((rows.len(), flight.id));
        }
        rows.push(status);
        for wing in &flight.wings {
            let phase = if ui.loc.language.contains("chinese") {
                match wing.phase {
                    "pre_takeoff" => "起飛前",
                    "outbound" => "飛往目標",
                    "returning" => "返航",
                    "home" => "已歸航",
                    "awaiting_delivery" => "等待投送",
                    "stranded" => "滯留",
                    _ => "未知",
                }
            } else {
                wing.phase
            };
            rows.push(format!(
                "Wing #{} · {} · {}/{} · {} → {}",
                wing.wing,
                phase,
                wing.survived,
                wing.departed,
                state.base_name(wing.base),
                state.base_name(wing.return_base)
            ));
        }
    }
    for outcome in state.overview.outcomes.iter().rev().take(20) {
        rows.push(format!(
            "Flight #{} · {} · division {} · planes {} · delivered {} · hour {}",
            outcome.id, outcome.result, outcome.division, outcome.departed, outcome.delivered, outcome.finished_hour
        ));
    }
    for d in &state.overview.drops {
        rows.push(label(
            ui,
            "ENGINE_PARA_DROP",
            &[
                ("ID", &d.division.to_string()),
                ("LOC", &state.name(d.province)),
                ("COMBAT", &d.combat_days_left.to_string()),
                ("REGAIN", &d.regain_days_left.to_string()),
            ],
        ));
        if d.supply_grace_hours_left > 0 {
            rows.push(label(
                ui,
                "ENGINE_PARA_SUPPLY_GRACE",
                &[("ID", &d.division.to_string()), ("HOURS", &d.supply_grace_hours_left.to_string())],
            ));
        }
    }
    for l in &state.overview.lifts {
        rows.push(label(
            ui,
            "ENGINE_PARA_LIFT",
            &[
                ("ID", &l.wing.to_string()),
                ("BASE", &state.base_name(l.base_state)),
                ("N", &l.count.to_string()),
                ("DAYS", &l.days_left.to_string()),
            ],
        ));
    }
    for &(id, target) in &state.drops_session {
        if state.overview.drops.iter().any(|d| d.division == id) {
            continue;
        }
        let unit = state.overview.units.iter().find(|u| u.id == id && u.alive);
        rows.push(label(
            ui,
            if unit.is_some() { "ENGINE_PARA_SESSION_UNIT" } else { "ENGINE_PARA_UNIT_GONE" },
            &[
                ("ID", &id.to_string()),
                ("TARGET", &state.name(target)),
                ("LOC", &unit.map_or_else(|| ui.loc.text("ENGINE_PARA_UNKNOWN"), |u| state.name(u.province))),
            ],
        ));
    }
    paint_text!(ui, canvas, &ui.loc.text("ENGINE_PARA_LIVE"), Rect { x: rx, y, w: cw, h: 28.0 });
    if rows.is_empty() {
        rows.push(ui.loc.text("ENGINE_PARA_NO_DROPS"));
    }
    let count = rows.len();
    let start = state.status_page.min(count.saturating_sub(1));
    for (i, row) in rows.iter().skip(start).take(7).enumerate() {
        let rect = Rect { x: rx, y: y + 36.0 + i as f32 * 59.0, w: cw, h: 55.0 };
        if let Some((_, flight)) = flight_buttons.iter().find(|(index, _)| *index == start + i) {
            paint_button!(ui, canvas, &format!("paradrop_cancel_flight_{flight}"), row, rect, state.pending.is_none());
        } else {
            paint_text!(ui, canvas, row, rect);
        }
    }
    for (id, key, bx, enabled) in [
        ("paradrop_status_prev", "ENGINE_PARA_PREV", rx, start > 0),
        ("paradrop_status_next", "ENGINE_PARA_NEXT", rx + 126.0, start + 7 < count),
    ] {
        paint_button!(ui, canvas, id, &ui.loc.text(key), Rect { x: bx, y: r.y + r.h - 90.0, w: 120.0, h: 35.0 }, enabled);
    }
    paint_text!(ui, canvas, &state.feedback, Rect { x: rx, y: r.y + r.h - 48.0, w: cw, h: 42.0 });
}
