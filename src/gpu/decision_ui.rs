//! The decisions panel (`countrydecisionview.gui`): the player's decisions by
//! category, with their cost or time left; a click takes one.

use super::ui_helpers::{find_mut, keyed, layout_of};
use crate::assets::gui::{Element, Len, TextAlign};
use crate::assets::image::Image;
use crate::assets::ui::{Rect, Ui};
use crate::decisions::DecisionData;
use crate::render::Snapshot;
use crate::sim::decision_state::*;
use std::collections::HashMap;

#[cfg(test)]
#[path = "targeted_launch_tests.rs"]
mod targeted_launch_tests;

/// The panel's window name.
pub const PANEL: &str = "countrydecisionview";

/// Elements for what the engine does not have: tracking, collapsing,
/// progress bars and targets.
const HIDDEN: &[&str] = &[
    "track_decisions_checkbox",
    "track_decision_checkbox",
    "category_collapse_btn",
    "btn_progress_good",
    "btn_progress_bad",
    "target_flag",
    "target_flag_frame",
];

pub fn hide_unsupported(ui: &mut Ui) {
    for name in HIDDEN {
        ui.hidden.insert((*name).into());
    }
}

/// The first row shown.
#[derive(Default)]
pub struct DecisionUi {
    pub scroll: usize,
}

/// A localised text with its dynamic texts (`[ROOT.GetX]`) filled in for
/// the player.
fn resolve(ui: &Ui, snap: &Snapshot, key: &str) -> String {
    let text = ui.loc.resolve(key);
    let mut out = String::new();
    let mut rest = text.as_str();
    while let Some(open) = rest.find('[') {
        let Some(close) = rest[open..].find(']') else { break };
        out.push_str(&rest[..open]);
        let inside = &rest[open + 1..open + close];
        let name = inside.rsplit('.').next().unwrap_or(inside);
        match snap.defined_texts.get(name) {
            Some(k) => out.push_str(&ui.loc.resolve(k)),
            None => out.push_str(&rest[open..=open + close]),
        }
        rest = &rest[open + close + 1..];
    }
    out.push_str(rest);
    out
}

/// A targeted decision's text with the tokens the target decides filled in: `[FROM.GetName]`
/// and `[FROM.GetNameDef]` read as the target's name, `[<state id>.GetName]` as that state's.
fn fill_targets(ui: &Ui, text: &str, target: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        let Some(close) = rest[open..].find(']') else { break };
        out.push_str(&rest[..open]);
        let inside = &rest[open + 1..open + close];
        match inside.split_once('.') {
            Some((scope, "GetName" | "GetNameDef")) if scope.eq_ignore_ascii_case("FROM") => out.push_str(target),
            Some((id, "GetName")) if !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) => {
                out.push_str(&ui.loc.resolve(&format!("STATE_{id}")))
            }
            _ => out.push_str(&rest[open..=open + close]),
        }
        rest = &rest[open + close + 1..];
    }
    out.push_str(rest);
    out
}

fn sprite(prefix: &str, icon: &str) -> String {
    if icon.starts_with("GFX_") { icon.to_owned() } else { format!("{prefix}{icon}") }
}

pub fn prepare(ui: &mut Ui) {
    ui.clickable.insert("decision_grid".into());
}

use crate::query::government::decision_rows as rows;
use crate::view::government::DecisionRow as Row;

/// Keep the final item reachable, including mission-only categories.
#[cfg(test)]
pub fn max_scroll(snap: &Snapshot, data: &DecisionData) -> usize {
    crate::query::government::decision_max_scroll(snap, data)
}

pub fn mission_reason(loc: &crate::assets::loc::Loc, reason: crate::sim::MissionCompletionError) -> String {
    use crate::sim::MissionCompletionError::*;
    loc.text(match reason {
        InvalidCountry => "ENGINE_MISSION_INVALID_COUNTRY",
        InvalidMission => "ENGINE_MISSION_INVALID",
        NotActive => "ENGINE_MISSION_NOT_ACTIVE",
        NotSelectable => "ENGINE_MISSION_NOT_SELECTABLE",
        Cancelled => "ENGINE_MISSION_CANCELLED",
        Expired => "ENGINE_MISSION_EXPIRED",
        Unavailable => "ENGINE_MISSION_UNAVAILABLE",
        Unknown => "ENGINE_MISSION_UNKNOWN",
    })
}

pub fn targeted_reason(loc: &crate::assets::loc::Loc, reason: &crate::sim::TargetedMissionError) -> String {
    use crate::sim::{MissionCompletionError as M, TargetedMissionError as T};
    mission_reason(
        loc,
        match reason {
            T::NotActive => M::NotActive,
            T::NotSelectable => M::NotSelectable,
            T::Expired => M::Expired,
            T::Cancelled => M::Cancelled,
            T::Unavailable => M::Unavailable,
            T::Unknown => M::Unknown,
        },
    )
}

pub fn feedback_text(loc: &crate::assets::loc::Loc, result: &crate::sim::TargetedFeedback) -> String {
    use crate::sim::TargetedFeedback::*;
    match result {
        Started(cost) => loc.template("ENGINE_TARGETED_STARTED", &[("COST", &cost.to_string())]),
        Completed => loc.text("ENGINE_TARGETED_COMPLETED"),
        Rejected => loc.text("ENGINE_TARGETED_REJECTED"),
        Unknown => loc.text("ENGINE_TARGETED_UNKNOWN"),
        PartiallyApplied => loc.text("ENGINE_TARGETED_PARTIAL"),
    }
}

pub use crate::query::government::offer_status;

pub fn launch_action(
    button: &str,
    snap: &Snapshot,
) -> Option<Result<(String, String, crate::targeted_decision_candidates::TargetId), &'static str>> {
    let rest = button.strip_prefix("targeted_launch_")?;
    let index: usize = rest.strip_suffix("_bg").unwrap_or(rest).parse().ok()?;
    Some(crate::query::government::targeted_launch_selection(snap, index))
}

fn offer_info(ui: &Ui, t: &crate::sim::TargetedOffer) -> String {
    use crate::targeted_decision_runtime::{ResolvedCost as C, TargetedDuration as D};
    let cost = match t.cost {
        C::None => "0".into(),
        C::Points(p) => p.to_string(),
        C::Unknown => "?".into(),
    };
    let duration = match t.duration {
        D::Immediate => "0".into(),
        D::Days(d) => d.to_string(),
        D::Permanent => "∞".into(),
        D::Unknown => "?".into(),
    };
    let cooldown = t.cooldown_days.map_or("?".into(), |d| d.to_string());
    let mut status = ui.loc.text(offer_status(t));
    if let Some(days) = crate::query::government::offer_cooldown_left(t) {
        status.push_str(&format!(" ({days})"));
    }
    if t.pool != crate::targeted_decision_candidates::ResolutionStatus::Complete {
        status.push_str(&format!(" · {}", ui.loc.text("ENGINE_TARGETED_SOURCE_PARTIAL")));
    }
    ui.loc.template("ENGINE_TARGETED_OFFER", &[("COST", &cost), ("DAYS", &duration), ("COOLDOWN", &cooldown), ("STATUS", &status)])
}

/// Distinct mission IDs cannot accidentally dispatch an ordinary decision.
pub fn mission_action(button: &str, snap: &Snapshot) -> Option<Result<u16, crate::sim::MissionCompletionError>> {
    let mission: u16 = button.strip_prefix("mission_complete_")?.parse().ok()?;
    Some(crate::query::government::mission_selection(snap, mission))
}

pub fn draw(ui: &mut Ui, canvas: &mut Image, windows: &HashMap<String, Element>, snap: &Snapshot, data: &DecisionData, state: &DecisionUi) {
    let grid = layout_of(ui, "decision_grid");
    ui.clickable.remove("decision_grid");
    let (Some(at), Some(header), Some(item), Some(end)) =
        (grid, windows.get("category_header"), windows.get("decision_item"), windows.get("category_end"))
    else {
        return;
    };
    let bottom = (at.y + at.h.max(100.0)).min(canvas.height as f32);
    let mut y = at.y;
    let list = rows(snap, data);
    let scroll = state.scroll.min(list.len().saturating_sub(2));
    for (i, row) in list.into_iter().enumerate().skip(scroll) {
        let key = format!("r{i}");
        let (e, h) = match row {
            Row::Header(c) => {
                let Some(cat) = data.categories.get(c as usize) else { continue };
                let mut e = keyed(header, &key, &[HIDDEN]);
                if let (Some(icon), Some(name)) = (find_mut(&mut e, &format!("icon_{key}")), &cat.icon) {
                    icon.sprite = Some(sprite("GFX_decision_category_", name));
                }
                let name = resolve(ui, snap, &cat.id);
                ui.text_overrides.insert(format!("name_text_{key}"), name);
                (e, 58.0)
            }
            Row::Item(d, s, days) => {
                let Some(def) = data.decisions.get(d as usize) else { continue };
                let mut e = keyed(item, &key, &[HIDDEN]);
                if let Some(icon) = find_mut(&mut e, &format!("icon_{key}")) {
                    icon.sprite =
                        Some(def.icon.as_deref().map_or_else(|| "GFX_decision_unknown".to_owned(), |x| sprite("GFX_decision_", x)));
                }
                if let Some(b) = find_mut(&mut e, &format!("btn_select_{key}")) {
                    b.name = format!("decision_{d}");
                    b.frame = if s == READY { 1 } else { 2 };
                }
                if let Some(b) = find_mut(&mut e, &format!("btn_bg_{key}")) {
                    b.name = format!("decision_{d}_bg");
                }
                let cost = snap.decision_costs.get(&d).copied().unwrap_or(def.cost);
                let info = match s {
                    ACTIVE if days == u32::MAX => ui.loc.resolve("ENGINE_DECISION_ACTIVE_INDEFINITE"),
                    ACTIVE => ui.loc.template("ENGINE_DECISION_ACTIVE", &[("DAYS", &days.to_string())]),
                    COOLDOWN => ui.loc.template("ENGINE_DECISION_COOLDOWN", &[("DAYS", &days.to_string())]),
                    _ if cost > 0 => ui.loc.template("ENGINE_DECISION_COST", &[("COST", &cost.to_string())]),
                    _ => String::new(),
                };
                let name = resolve(ui, snap, &def.id);
                ui.text_overrides.insert(format!("name_text_{key}"), name);
                ui.text_overrides.insert(format!("cost_and_timer_text_{key}"), info);
                (e, 41.0)
            }
            Row::Mission(m, days, eligibility) => {
                let Some(def) = data.missions.get(m as usize) else { continue };
                let mut e = keyed(item, &key, &[HIDDEN]);
                if let Some(icon) = find_mut(&mut e, &format!("icon_{key}")) {
                    icon.sprite =
                        Some(def.icon.as_deref().map_or_else(|| "GFX_decision_unknown".to_owned(), |x| sprite("GFX_decision_", x)));
                }
                if let Some(b) = find_mut(&mut e, &format!("btn_select_{key}")) {
                    b.name = format!("mission_complete_{m}");
                    b.frame = if eligibility.is_ok() { 2 } else { 1 };
                    ui.frame_overrides.insert(b.name.clone(), b.frame);
                }
                if let Some(name) = find_mut(&mut e, &format!("name_text_{key}")) {
                    name.max_height = Some(18.0);
                    name.max_width = Some(365.0);
                }
                if let Some(info) = find_mut(&mut e, &format!("cost_and_timer_text_{key}")) {
                    info.pos = (Len::Px(63.0), Len::Px(22.0));
                    info.max_width = Some(365.0);
                    info.max_height = Some(18.0);
                    info.align = TextAlign::Left;
                }
                let status = eligibility.map_or_else(|reason| mission_reason(&ui.loc, reason), |()| ui.loc.text("ENGINE_MISSION_COMPLETE"));
                let info = ui.loc.template("ENGINE_MISSION_STATUS", &[("DAYS", &days.to_string()), ("STATUS", &status)]);
                ui.text_overrides.insert(format!("name_text_{key}"), resolve(ui, snap, &def.id));
                ui.text_overrides.insert(format!("cost_and_timer_text_{key}"), info);
                (e, 41.0)
            }
            Row::Targeted(index) => {
                let Some(t) = snap.targeted_active.get(index) else { continue };
                let mut e = keyed(item, &key, &[HIDDEN]);
                if let Some(icon) = find_mut(&mut e, &format!("icon_{key}")) {
                    icon.sprite = Some(sprite("GFX_decision_", "generic_decision"));
                }
                if let Some(b) = find_mut(&mut e, &format!("btn_select_{key}")) {
                    b.name = format!("targeted_complete_{index}");
                    let ready = t.completion.as_ref().is_some_and(Result::is_ok);
                    b.frame = if ready { 2 } else { 1 };
                    if t.completion.is_some() {
                        ui.frame_overrides.insert(b.name.clone(), b.frame);
                    }
                }
                if let Some(name) = find_mut(&mut e, &format!("name_text_{key}")) {
                    name.max_height = Some(18.0);
                    name.max_width = Some(365.0);
                }
                if let Some(info) = find_mut(&mut e, &format!("cost_and_timer_text_{key}")) {
                    info.pos = (Len::Px(63.0), Len::Px(22.0));
                    info.max_width = Some(365.0);
                    info.max_height = Some(18.0);
                    info.align = TextAlign::Left;
                }
                let status = match &t.completion {
                    Some(Ok(())) => ui.loc.text("ENGINE_MISSION_COMPLETE"),
                    Some(Err(reason)) => targeted_reason(&ui.loc, reason),
                    None => ui.loc.text("ENGINE_TARGETED_ACTIVE"),
                };
                let target = ui.loc.resolve(&t.target_key);
                let info = match t.days_left {
                    Some(days) => ui.loc.template("ENGINE_MISSION_STATUS", &[("DAYS", &days.to_string()), ("STATUS", &status)]),
                    None => status,
                };
                let title = fill_targets(ui, &resolve(ui, snap, &t.decision), &target);
                ui.text_overrides.insert(format!("name_text_{key}"), format!("{title} ({target})"));
                ui.text_overrides.insert(format!("cost_and_timer_text_{key}"), info);
                (e, 41.0)
            }
            Row::Offer(index) => {
                let Some(t) = snap.targeted_offers.get(index) else { continue };
                let mut e = keyed(item, &key, &[HIDDEN]);
                if let Some(b) = find_mut(&mut e, &format!("btn_select_{key}")) {
                    b.name = format!("targeted_launch_{index}");
                    let ready = t.verdict == crate::targeted_decision_runtime::TargetedVerdict::Allowed;
                    b.frame = if ready { 1 } else { 2 };
                    ui.frame_overrides.insert(b.name.clone(), b.frame);
                }
                if let Some(b) = find_mut(&mut e, &format!("btn_bg_{key}")) {
                    b.name = format!("targeted_launch_{index}_bg");
                }
                if let Some(name) = find_mut(&mut e, &format!("name_text_{key}")) {
                    name.max_width = Some(365.0);
                    name.max_height = Some(18.0);
                }
                if let Some(info) = find_mut(&mut e, &format!("cost_and_timer_text_{key}")) {
                    info.pos = (Len::Px(63.0), Len::Px(22.0));
                    info.max_width = Some(365.0);
                    info.max_height = Some(36.0);
                    info.align = TextAlign::Left;
                }
                let target = ui.loc.resolve(&t.target_key);
                let title = fill_targets(ui, &resolve(ui, snap, &t.decision), &target);
                ui.text_overrides
                    .insert(format!("name_text_{key}"), if t.target.is_some() { format!("{title} ({target})") } else { title });
                ui.text_overrides.insert(format!("cost_and_timer_text_{key}"), offer_info(ui, t));
                (e, 61.0)
            }
            Row::End => (keyed(end, &key, &[HIDDEN]), 20.0),
        };
        if y + h > bottom {
            break;
        }
        let r = Rect { x: at.x, y, w: at.w, h };
        ui.draw_element(canvas, &e, r);
        if let Row::Item(_, s, _) = row
            && s != READY
            && s != ACTIVE
        {
            super::politics_ui::dim(canvas, r);
        }
        y += h;
    }
    if let Some(button) = ui.hovered.clone()
        && let Some(result) = mission_action(&button, snap)
        && let Some(at) = ui.hits.iter().find(|hit| hit.name == button).map(|hit| hit.rect)
    {
        let text = result.map_or_else(|reason| mission_reason(&ui.loc, reason), |_| ui.loc.text("ENGINE_MISSION_COMPLETE"));
        super::draw_tooltip(ui, canvas, at.x, at.y + at.h + 4.0, &text);
    }
}

/// A click on a targeted mission's button: its row in `Snapshot::targeted_active`, with the
/// result of the completion check the snapshot holds.
pub fn targeted_action(
    button: &str,
    snap: &Snapshot,
) -> Option<Result<(String, String, crate::targeted_decision_candidates::TargetId), crate::sim::TargetedMissionError>> {
    let index: usize = button.strip_prefix("targeted_complete_")?.parse().ok()?;
    crate::query::government::targeted_completion_selection(snap, index)
}

/// A click on a decision: its index.
pub fn click(button: &str) -> Option<u16> {
    let rest = button.strip_prefix("decision_")?;
    rest.strip_suffix("_bg").unwrap_or(rest).parse().ok()
}

#[cfg(test)]
#[path = "decision_ui_unit_tests.rs"]
mod tests;
