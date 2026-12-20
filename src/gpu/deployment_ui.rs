//! The deployment panel (`countrydeploymentview.gui`): the training queue
//! as the game's conveyor lines, and beside it the template list with the
//! buttons that queue new divisions.

use super::ui_helpers::{find_mut, keyed, layout_of};
use crate::assets::gui::{Element, Len, TextAlign};
use crate::assets::image::Image;
use crate::assets::ui::{Rect, Ui};
use crate::render::Snapshot;
use crate::sim::DivisionTemplate;
use crate::units_data::UnitData;
use std::collections::HashMap;

/// The panel's window name, and the template list shown beside it.
pub const PANEL: &str = "countrydeploymentview";
const TEMPLATES: &str = "templatedeploymentwindow";

/// Elements for what the engine does not have: foreign and special-forces
/// templates, custom symbols, obsolete templates, early deployment, names.
const HIDDEN: &[&str] = &[
    "special_forces_icon",
    "special_forces_cap",
    "show_decommissioned_templates_window",
    "foreign_templates_drop_down",
    "div_templ_custom_icon_view",
    "obsolete_template_warning",
    "allow_as_hq_icon",
    "can_paradrop_icon",
    "foreign_template_flag",
    "colonial_force_flag_frame",
    "exile_force_flag_frame",
    "tutorial_highlight_train",
    "Background_obsolete",
    "obsolete",
    "delete_button",
    "expand_button",
    "expanded_window",
    "deploy_line_button",
    "division_priority_icon",
    "deploy_group_button",
    "deploy_group_button_icon",
    "tutorial_highlight_add_unit",
    "deploy_conveyor_button",
];

pub fn hide_unsupported(ui: &mut Ui) {
    for name in HIDDEN {
        ui.hidden.insert((*name).into());
    }
}

/// The panel's own state: the first queue row shown.
#[derive(Default)]
pub struct DeploymentUi {
    pub scroll: usize,
    pub colonial: Option<crate::view::government::ColonialRecruitmentPanel>,
    pub colonial_subject: Option<String>,
    pub colonial_page: usize,
}

/// The division counter sprite for a template (its main unit type).
fn template_icon(t: &DivisionTemplate) -> &'static str {
    if t.tank_battalions > 0 {
        "GFX_div_templ_3_large"
    } else if t.motorized_battalions > 0 {
        "GFX_div_templ_1_large"
    } else if t.cavalry_battalions > 0 {
        "GFX_div_templ_2_large"
    } else {
        "GFX_div_templ_0_large"
    }
}

/// Before the panel is drawn: make the list containers report their layout.
pub fn prepare(ui: &mut Ui) {
    ui.clickable.insert("deployments_list_gridbox".into());
    ui.clickable.insert("templates_grid".into());
}

/// The training queue (after the panel has been drawn) and the template
/// list beside it.
pub fn draw(
    ui: &mut Ui,
    canvas: &mut Image,
    windows: &HashMap<String, Element>,
    snap: &Snapshot,
    player: u16,
    units: &UnitData,
    state: &DeploymentUi,
) {
    let list = layout_of(ui, "deployments_list_gridbox");
    let templates = snap.templates.get(player as usize).map(Vec::as_slice).unwrap_or(&[]);

    // The queue: a conveyor header per run of the same template, then one
    // line per division with its equipment and training progress.
    if let (Some(at), Some(conveyor), Some(line)) =
        (list, windows.get("military_deployment_conveyor_view"), windows.get("military_deployment_line_view"))
    {
        let bottom =
            if at.h > 0.0 { (at.y + at.h).min(canvas.height as f32 - 20.0) } else { at.y + (canvas.height as f32 - at.y - 20.0).max(0.0) };
        let conv_w = if at.w > 0.0 { at.w.min(488.0) } else { 488.0 };
        let line_w = if at.w > 10.0 { (at.w - 10.0).min(488.0) } else { 488.0 };
        let mut y = at.y;
        let mut prev: Option<(u8, u8, u32)> = None;
        let mut series = 0;
        for (i, &(tid, days_left, days, equipment, started, priority, deploy_state)) in snap.training.iter().enumerate().skip(state.scroll)
        {
            let t = templates.get(tid as usize);
            if prev != Some((tid, priority, deploy_state)) {
                series = 0;
                if y + 84.0 > bottom {
                    break;
                }
                let key = format!("conv{i}");
                let mut e = keyed(conveyor, &key, &[HIDDEN]);
                if let (Some(icon), Some(t)) = (find_mut(&mut e, &format!("template_icon_{key}")), t) {
                    icon.sprite = Some(template_icon(t).into());
                }
                ui.text_overrides.insert(format!("generic_name_edit_{key}"), t.map_or(String::new(), |t| t.name.clone()));
                // The run's size; its add button queues one more, its cancel
                // button removes the whole run.
                let run = snap
                    .training
                    .get(i..)
                    .map_or(0, |s| s.iter().take_while(|x| x.0 == tid && x.5 == priority && x.6 == deploy_state).count());
                ui.text_overrides.insert(format!("add_limit_{key}"), run.to_string());
                ui.text_overrides.insert(format!("amount_{key}"), run.to_string());
                if let Some(b) = find_mut(&mut e, &format!("add_button_{key}")) {
                    b.name = format!("recruit_{tid}");
                }
                if let Some(b) = find_mut(&mut e, &format!("decrease_amount_{key}")) {
                    b.name = format!("training_decrease_{i}_{run}");
                }
                if let Some(b) = find_mut(&mut e, &format!("increase_amount_{key}")) {
                    b.name = format!("training_increase_{i}_{run}");
                }
                if let Some(b) = find_mut(&mut e, &format!("cancel_conveyor_button_{key}")) {
                    b.name = format!("cancel_run_{i}_{run}");
                }
                for (name, value) in [("low_prio", 0), ("medium_prio", 1), ("high_prio", 2)] {
                    if let Some(b) = find_mut(&mut e, &format!("{name}_{key}")) {
                        b.name = format!("training_priority_{i}_{run}_{value}");
                        b.frame = if priority == value { 3 } else { 1 };
                    }
                }
                if let Some(b) = find_mut(&mut e, &format!("deploy_location_button_{key}")) {
                    b.name = format!("training_location_{i}_{run}");
                    b.frame = if deploy_state == u32::MAX { 1 } else { 2 };
                    b.font = Some("hoi_16mbs".into());
                    b.text = Some(ui.loc.text(if deploy_state == u32::MAX { "ENGINE_DEPLOY_AUTOMATIC" } else { "ENGINE_DEPLOY_SELECTED" }));
                    b.align = TextAlign::Centre;
                }
                ui.draw_element(canvas, &e, Rect { x: at.x, y, w: conv_w, h: 84.0 });
                y += 84.0;
                prev = Some((tid, priority, deploy_state));
            }
            series += 1;
            if y + 40.0 > bottom {
                break;
            }
            let key = format!("line{i}");
            let mut e = keyed(line, &key, &[HIDDEN]);
            if let Some(b) = find_mut(&mut e, &format!("equipment_progressbar_{key}")) {
                b.size.0 = Len::Px(68.0 * equipment.clamp(0.0, 1.0));
            }
            let trained = if started { 1.0 - days_left as f32 / days.max(1) as f32 } else { 0.0 };
            if let Some(b) = find_mut(&mut e, &format!("training_progressbar_{key}")) {
                b.size.0 = Len::Px(68.0 * trained.clamp(0.0, 1.0));
            }
            if let Some(b) = find_mut(&mut e, &format!("cancel_line_button_{key}")) {
                b.name = format!("cancel_train_{i}");
            }
            let name = t.map_or(String::new(), |t| t.name.clone());
            let status = if started {
                ui.loc.template("ENGINE_TRAINING_DAYS", &[("DAYS", &days_left.to_string())])
            } else {
                ui.loc.text("等待人力")
            };
            ui.text_overrides.insert(format!("editbox_{key}"), name);
            ui.text_overrides.insert(format!("series_number_{key}"), format!("{series} · {status}"));
            ui.draw_element(canvas, &e, Rect { x: at.x + 10.0, y, w: line_w, h: 40.0 });
            y += 40.0;
        }
    }

    // The template list, as the game shows it next to the panel.
    let Some(window) = windows.get(TEMPLATES) else { return };
    let full = Rect { x: 0.0, y: 0.0, w: canvas.width as f32, h: canvas.height as f32 };
    ui.draw_element(canvas, window, full);
    let (Some(at), Some(entry)) = (layout_of(ui, "templates_grid"), windows.get("named_division_template_entry")) else { return };
    colonial_button(
        ui,
        canvas,
        "colonial_open",
        if ui.loc.language == "english" { "Recruit subject templates" } else { "招募附庸編制" },
        Rect { x: at.x, y: (at.y - 32.0).max(0.0), w: 341.0, h: 28.0 },
        true,
    );
    let bottom = if at.h > 0.0 { (at.y + at.h).min(canvas.height as f32 - 20.0) } else { canvas.height as f32 - 20.0 };
    let tmpl_w = if at.w > 0.0 { at.w.min(341.0) } else { 341.0 };
    for (i, t) in templates.iter().enumerate() {
        let y = at.y + 74.0 * i as f32;
        if y + 72.0 > bottom {
            break;
        }
        let key = format!("tmpl{i}");
        let mut e = keyed(entry, &key, &[HIDDEN]);
        if let Some(c) = find_mut(&mut e, &format!("counter_{key}")) {
            c.sprite = Some(template_icon(t).into());
        }
        if let Some(b) = find_mut(&mut e, &format!("add_template_button_{key}")) {
            b.name = format!("recruit_{i}");
        }
        if let Some(b) = find_mut(&mut e, &format!("edit_button_{key}")) {
            b.name = format!("edit_template_{i}");
        }
        ui.text_overrides.insert(format!("name_{key}"), t.name.clone());
        let (men, days) = crate::query::economy_ui::template_training_requirements(t, units);
        ui.text_overrides.insert(
            format!("template_cap_{key}"),
            ui.loc.template("ENGINE_TRAINING_NEEDS", &[("MEN", &men.to_string()), ("DAYS", &days.to_string())]),
        );
        ui.draw_element(canvas, &e, Rect { x: at.x, y, w: tmpl_w, h: 72.0 });
    }
    draw_colonial(ui, canvas, state);
}

fn colonial_button(ui: &mut Ui, canvas: &mut Image, id: &str, label: &str, r: Rect, enabled: bool) {
    ui.control_states.insert(id.into(), (r, enabled, crate::automation::plain_text(label)));
    super::ui_helpers::fill_rect(canvas, r, if enabled { [63, 59, 45, 255] } else { [38, 38, 36, 255] });
    ui.draw_text(canvas, "hoi_16mbs", label, r, TextAlign::Left, true);
    if enabled {
        ui.hits.push(crate::assets::ui::Hit { name: id.into(), rect: r });
    }
}
pub fn draw_colonial(ui: &mut Ui, canvas: &mut Image, state: &DeploymentUi) {
    let Some(panel) = &state.colonial else {
        return;
    };
    ui.clear_controls();
    ui.hits.push(crate::assets::ui::Hit {
        name: "colonial_backdrop".into(),
        rect: Rect { x: 0.0, y: 0.0, w: canvas.width as f32, h: canvas.height as f32 },
    });
    let english = ui.loc.language == "english";
    let x = ((canvas.width as f32 - 930.0) / 2.0).max(8.0);
    let y = 100.0;
    let r = |dx, dy, w, h| Rect { x: x + dx, y: y + dy, w, h };
    colonial_button(
        ui,
        canvas,
        "colonial_backdrop",
        if english { "Recruit subject templates" } else { "招募附庸編制" },
        r(0.0, 0.0, 930.0, 530.0),
        false,
    );
    colonial_button(ui, canvas, "colonial_close", if english { "Close" } else { "關閉" }, r(820.0, 8.0, 98.0, 28.0), true);
    let subjects: Vec<_> = panel.choices.iter().map(|c| &c.subject).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
    let subject = state.colonial_subject.as_ref().filter(|s| subjects.contains(s)).or_else(|| subjects.first().copied());
    // The chosen country's own templates are selected by stable source identity on submission.
    if let Some(subject) = subject {
        colonial_button(ui, canvas, "colonial_subject_prev", "<", r(12.0, 45.0, 38.0, 26.0), true);
        colonial_button(ui, canvas, "colonial_subject_next", ">", r(60.0, 45.0, 38.0, 26.0), true);
        ui.draw_text(canvas, "hoi_16mbs", subject, r(112.0, 45.0, 790.0, 26.0), TextAlign::Left, false);
        let rows: Vec<_> = panel.choices.iter().enumerate().filter(|(_, c)| &c.subject == subject).collect();
        let page = state.colonial_page.min(rows.len().saturating_sub(1) / 6);
        for (n, (idx, c)) in rows.iter().skip(page * 6).take(6).enumerate() {
            let dy = 90.0 + n as f32 * 62.0;
            let label = format!(
                "{} · {} · #{} · {} {} · {} {} · {:.0}% {}",
                c.name,
                c.subject,
                c.template_id,
                c.manpower,
                if english { "men" } else { "人力" },
                c.days,
                if english { "days" } else { "天" },
                c.manpower_share * 100.0,
                if english { "subject share" } else { "附庸分攤" }
            );
            colonial_button(ui, canvas, &format!("colonial_recruit_{idx}"), &label, r(12.0, dy, 906.0, 28.0), c.blocked.is_none());
            ui.draw_text(canvas, "hoi_16mbs", c.blocked.as_deref().unwrap_or(""), r(12.0, dy + 30.0, 906.0, 25.0), TextAlign::Left, false);
        }
        colonial_button(ui, canvas, "colonial_prev", "<", r(12.0, 488.0, 40.0, 28.0), page > 0);
        colonial_button(ui, canvas, "colonial_next", ">", r(878.0, 488.0, 40.0, 28.0), (page + 1) * 6 < rows.len());
    } else {
        ui.draw_text(
            canvas,
            "hoi_16mbs",
            if english { "No eligible subject templates" } else { "沒有可招募的附庸編制" },
            r(12.0, 90.0, 906.0, 32.0),
            TextAlign::Left,
            false,
        );
    }
}

/// Navigation stays local; recruitment uses the published subject template ID and revision.
pub fn colonial_click(state: &mut DeploymentUi, button: &str) -> Result<Option<crate::player::ActionRequest>, String> {
    if button == "colonial_close" {
        state.colonial = None;
        return Ok(None);
    }
    let Some(panel) = &state.colonial else {
        return Ok(None);
    };
    if button == "colonial_subject_prev" || button == "colonial_subject_next" {
        let subjects: Vec<_> = panel.choices.iter().map(|c| &c.subject).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
        if subjects.is_empty() {
            return Ok(None);
        }
        let current = state.colonial_subject.as_ref().and_then(|s| subjects.iter().position(|t| *t == s)).unwrap_or(0);
        let next = if button.ends_with("next") { (current + 1) % subjects.len() } else { (current + subjects.len() - 1) % subjects.len() };
        if let Some(sub) = subjects.get(next) {
            state.colonial_subject = Some((*sub).clone());
        }
        state.colonial_page = 0;
        return Ok(None);
    }
    if button == "colonial_prev" {
        state.colonial_page = state.colonial_page.saturating_sub(1);
        return Ok(None);
    }
    if button == "colonial_next" {
        state.colonial_page += 1;
        return Ok(None);
    }
    let Some(index) = button.strip_prefix("colonial_recruit_").and_then(|s| s.parse::<usize>().ok()) else {
        return Ok(None);
    };
    let c = panel.choices.get(index).ok_or("Subject template unavailable")?;
    if let Some(e) = &c.blocked {
        return Err(e.clone());
    }
    let action = crate::player::Action::Recruit {
        template: c.template,
        expected_template_id: c.template_id,
        count: 1,
        subject: Some(c.subject.clone()),
    };
    let hash = serde_json::to_vec(&action)
        .map_err(|e| e.to_string())?
        .iter()
        .fold(0xcbf29ce484222325u64, |h, &b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    Ok(Some(crate::player::ActionRequest {
        command_id: format!("gui-colonial-{}-{}-{hash:016x}", panel.country, panel.revision),
        player_revision: panel.revision,
        action,
    }))
}

/// What a click in the panel means. Clicks inside the open colonial panel go to
/// `colonial_click` instead.
pub enum Action {
    OpenColonial,
    /// Queue divisions of this template (Shift: five).
    Recruit(u8),
    CancelTraining(u16),
    /// Cancel `count` entries from this index.
    CancelRun(u16, u16),
    SetPriority(u16, u16, u8),
    SetLocation(u16, u16),
    /// Add or remove one division from a contiguous conveyor run.
    ResizeTrainingRun(u16, u16, bool),
}

pub fn click(button: &str) -> Option<Action> {
    if button == "colonial_open" {
        return Some(Action::OpenColonial);
    }
    if let Some(i) = button.strip_prefix("recruit_") {
        return i.parse().ok().map(Action::Recruit);
    }
    if let Some((i, n)) = button.strip_prefix("cancel_run_").and_then(|r| r.split_once('_')) {
        return Some(Action::CancelRun(i.parse().ok()?, n.parse().ok()?));
    }
    if let Some(i) = button.strip_prefix("cancel_train_") {
        return i.parse().ok().map(Action::CancelTraining);
    }
    if let Some(parts) = button.strip_prefix("training_priority_") {
        let mut parts = parts.split('_');
        return Some(Action::SetPriority(parts.next()?.parse().ok()?, parts.next()?.parse().ok()?, parts.next()?.parse().ok()?));
    }
    if let Some((index, count)) = button.strip_prefix("training_location_").and_then(|s| s.split_once('_')) {
        return Some(Action::SetLocation(index.parse().ok()?, count.parse().ok()?));
    }
    for (prefix, increase) in [("training_increase_", true), ("training_decrease_", false)] {
        if let Some((index, count)) = button.strip_prefix(prefix).and_then(|s| s.split_once('_')) {
            return Some(Action::ResizeTrainingRun(index.parse().ok()?, count.parse().ok()?, increase));
        }
    }
    None
}

#[cfg(test)]
#[path = "deployment_ui_unit_tests.rs"]
mod tests;
