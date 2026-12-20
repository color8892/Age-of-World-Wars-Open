//! Player-owned MIO management, drawn from the core's semantic projection.
use crate::assets::{
    gui::TextAlign,
    image::Image,
    ui::{Hit, Rect, Ui},
};
use crate::player::{Action, ActionRequest};
use crate::view::economy_ui::MioManagementPanel;

const PAGE: usize = 4;
const ORGS: usize = 7;

#[derive(Default)]
pub struct MioUi {
    pub assignment_line: Option<u32>,
    pub assignment_page: usize,
    pub selected: Option<String>,
    pub organization_page: usize,
    pub page: usize,
    pub policies: bool,
    pub detail: Option<(bool, String)>,
    pub detail_page: usize,
    pub pending: Option<std::sync::mpsc::Receiver<Result<serde_json::Value, String>>>,
}

fn fill(canvas: &mut Image, r: Rect, color: [u8; 4]) {
    super::ui_helpers::fill_rect(canvas, r, color);
}

fn text(ui: &mut Ui, canvas: &mut Image, text: &str, r: Rect) {
    ui.draw_text(canvas, "hoi_16mbs", text, r, TextAlign::Left, false);
}

fn button(ui: &mut Ui, canvas: &mut Image, id: &str, label: &str, r: Rect, enabled: bool) {
    fill(
        canvas,
        r,
        if !enabled {
            [38, 38, 36, 255]
        } else if ui.hovered.as_deref() == Some(id) {
            [87, 80, 59, 255]
        } else {
            [63, 59, 45, 255]
        },
    );
    text(ui, canvas, label, Rect { x: r.x + 6.0, y: r.y + 3.0, w: r.w - 12.0, h: r.h - 6.0 });
    if enabled {
        ui.hits.push(Hit { name: id.into(), rect: r });
    }
}

fn bonuses(ui: &Ui, equipment: &[(String, f32)], production: &[(String, f32)], organization: &[(String, f32)]) -> String {
    [("ENGINE_MIO_EQUIPMENT", equipment), ("ENGINE_MIO_PRODUCTION", production), ("ENGINE_MIO_ORGANIZATION", organization)]
        .into_iter()
        .filter(|(_, entries)| !entries.is_empty())
        .map(|(kind, entries)| {
            format!(
                "{}: {}",
                ui.loc.text(kind),
                entries.iter().map(|(k, v)| format!("{} {v:+.1}", stat_label(ui, k))).collect::<Vec<_>>().join(", ")
            )
        })
        .collect::<Vec<_>>()
        .join(" | ")
}

fn stat_label(ui: &Ui, key: &str) -> String {
    if let Some((scope, stat)) = key.rsplit_once('/') {
        let scope = if scope == "same_as_mio" { ui.loc.text("ENGINE_MIO_SAME_TYPES") } else { ui.loc.resolve(scope) };
        return format!("{scope}/{}", stat_label(ui, stat));
    }
    let upper = key.to_ascii_uppercase();
    for candidate in [
        format!("STAT_COMMON_{upper}"),
        format!("STAT_ARMY_{upper}"),
        format!("STAT_NAVY_{upper}"),
        format!("STAT_AIR_{upper}"),
        format!("MODIFIER_{upper}"),
        key.to_owned(),
    ] {
        if ui.loc.entries.contains_key(&candidate) {
            return ui.loc.resolve(&candidate);
        }
    }
    key.to_owned()
}

fn typed_bonuses(
    ui: &Ui,
    equipment: &[(String, Vec<(String, f32)>)],
    production: &[(String, Vec<(String, f32)>)],
    organization: &[(String, f32)],
) -> String {
    let e: Vec<_> = equipment.iter().flat_map(|(scope, values)| values.iter().map(move |(k, v)| (format!("{scope}/{k}"), *v))).collect();
    let p: Vec<_> = production.iter().flat_map(|(scope, values)| values.iter().map(move |(k, v)| (format!("{scope}/{k}"), *v))).collect();
    bonuses(ui, &e, &p, organization)
}

pub fn draw(ui: &mut Ui, canvas: &mut Image, state: &MioUi, panel: &MioManagementPanel) {
    // Modal input cannot fall through to the production lines underneath.
    ui.hits.clear();
    let w = (canvas.width as f32 - 24.0).min(1060.0);
    let h = (canvas.height as f32 - 56.0).min(650.0);
    let x = (canvas.width as f32 - w) / 2.0;
    let y = (canvas.height as f32 - h) / 2.0;
    fill(canvas, Rect { x, y, w, h }, [27, 29, 25, 255]);
    text(ui, canvas, "ENGINE_MIO_TITLE", Rect { x: x + 12.0, y: y + 10.0, w: w - 100.0, h: 24.0 });
    button(ui, canvas, "mio_close", "×", Rect { x: x + w - 42.0, y: y + 8.0, w: 30.0, h: 28.0 }, true);
    if let Some(line) = panel.assignment_line {
        draw_assignment(ui, canvas, state, panel, line, Rect { x, y: y + 44.0, w, h: h - 44.0 });
        return;
    }
    let left = (w * 0.28).min(290.0);
    let org_page = state.organization_page.min(panel.organizations.len().saturating_sub(1) / ORGS);
    let selected = panel.organizations.iter().find(|r| Some(r.summary.token.as_str()) == panel.selected.as_deref());
    for (n, r) in panel.organizations.iter().skip(org_page * ORGS).take(ORGS).enumerate() {
        let s = &r.summary;
        let label = format!(
            "{}{}\n{} {} · {} {}",
            ui.loc.resolve(&r.name),
            if panel.selected.as_deref() == Some(&s.token) { " ◀" } else { "" },
            ui.loc.text("ENGINE_MIO_SIZE"),
            s.size,
            ui.loc.text("ENGINE_MIO_POINTS_LABEL"),
            s.points
        );
        button(
            ui,
            canvas,
            &format!("mio_org_{}", s.token),
            &label,
            Rect { x: x + 12.0, y: y + 44.0 + n as f32 * 57.0, w: left - 20.0, h: 52.0 },
            true,
        );
    }
    button(ui, canvas, "mio_org_prev", "<", Rect { x: x + 12.0, y: y + h - 40.0, w: 40.0, h: 28.0 }, org_page > 0);
    button(
        ui,
        canvas,
        "mio_org_next",
        ">",
        Rect { x: x + left - 52.0, y: y + h - 40.0, w: 40.0, h: 28.0 },
        (org_page + 1) * ORGS < panel.organizations.len(),
    );
    let rx = x + left;
    let rw = w - left - 12.0;
    let Some(selected) = selected else {
        text(ui, canvas, "ENGINE_MIO_EMPTY", Rect { x: rx, y: y + 50.0, w: rw, h: 50.0 });
        return;
    };
    let s = &selected.summary;
    let capacity = if selected.task_capacity_enabled { selected.task_capacity.to_string() } else { ui.loc.text("ENGINE_MIO_UNLIMITED") };
    text(
        ui,
        canvas,
        &format!(
            "{} · {} {:.1}/{:.1} · {} {}/{}\n{}: {}",
            ui.loc.resolve(&selected.name),
            ui.loc.text("ENGINE_MIO_FUNDS"),
            s.funds,
            s.size_up_cost,
            ui.loc.text("ENGINE_MIO_TASKS"),
            selected.tasks,
            capacity,
            ui.loc.text("ENGINE_MIO_POLICIES"),
            selected.policy.as_deref().map(|p| ui.loc.resolve(p)).unwrap_or_else(|| ui.loc.text("ENGINE_MIO_NONE"))
        ),
        Rect { x: rx, y: y + 44.0, w: rw, h: 50.0 },
    );
    button(ui, canvas, "mio_traits", "ENGINE_MIO_TRAITS", Rect { x: rx, y: y + 98.0, w: rw / 2.0 - 5.0, h: 28.0 }, true);
    button(
        ui,
        canvas,
        "mio_policies",
        "ENGINE_MIO_POLICIES",
        Rect { x: rx + rw / 2.0 + 5.0, y: y + 98.0, w: rw / 2.0 - 5.0, h: 28.0 },
        true,
    );
    if let Some((policy, token)) = &state.detail {
        draw_detail(ui, canvas, state, panel, *policy, token, Rect { x: rx, y: y + 134.0, w: rw, h: h - 144.0 });
        return;
    }
    let count = if state.policies { panel.policies.len() } else { panel.traits.len() };
    let page = state.page.min(count.saturating_sub(1) / PAGE);
    let row_h = (h - 184.0) / PAGE as f32;
    for n in 0..PAGE {
        let idx = page * PAGE + n;
        let r = Rect { x: rx, y: y + 134.0 + n as f32 * row_h, w: rw, h: row_h - 6.0 };
        let (id, name, blocked, info, bonus) = if state.policies {
            let Some(p) = panel.policies.get(idx) else {
                break;
            };
            (
                format!("mio_policy_{}", p.token.as_deref().unwrap_or("none")),
                ui.loc.text(&p.name),
                p.blocked.as_deref(),
                format!(
                    "PP {} · {} {}",
                    p.cost_hundredths.map(|c| format!("{:.1}", c as f64 / 100.0)).unwrap_or_else(|| "?".into()),
                    ui.loc.text("ENGINE_MIO_DAYS"),
                    p.cooldown_remaining_days.map_or_else(|| "?".into(), |d| d.to_string())
                ),
                typed_bonuses(ui, &p.equipment_bonus, &p.production_bonus, &p.organization_modifier),
            )
        } else {
            let Some(t) = panel.traits.get(idx) else {
                break;
            };
            (
                format!("mio_trait_{}", t.token),
                ui.loc.resolve(&t.name),
                t.blocked.as_deref(),
                format!(
                    "{} {}/{} · {} {}",
                    ui.loc.text("ENGINE_MIO_PARENTS_LABEL"),
                    t.parents_needed,
                    t.parents.iter().map(|p| ui.loc.resolve(p)).collect::<Vec<_>>().join(", "),
                    ui.loc.text("ENGINE_MIO_EXCLUDES_LABEL"),
                    t.mutually_exclusive.iter().map(|p| ui.loc.resolve(p)).collect::<Vec<_>>().join(", ")
                ),
                bonuses(ui, &t.equipment_bonus, &t.production_bonus, &t.organization_modifier),
            )
        };
        fill(canvas, r, [39, 41, 35, 255]);
        let status = blocked.map(|s| ui.loc.text(s)).unwrap_or_else(|| ui.loc.text("ENGINE_MIO_AVAILABLE"));
        button(ui, canvas, &id, &format!("{name} · {status}"), Rect { h: 28.0, ..r }, blocked.is_none() && state.pending.is_none());
        text(ui, canvas, &info, Rect { x: r.x + 5.0, y: r.y + 30.0, w: r.w - 10.0, h: 25.0 });
        let short: String = bonus.chars().take(75).collect();
        text(
            ui,
            canvas,
            &format!("{short}{}", if bonus.chars().count() > 75 { "…" } else { "" }),
            Rect { x: r.x + 5.0, y: r.y + 56.0, w: r.w - 130.0, h: 25.0 },
        );
        let detail_id = id.replacen("mio_", "mio_detail_", 1);
        button(ui, canvas, &detail_id, "ENGINE_MIO_DETAILS", Rect { x: r.x + r.w - 120.0, y: r.y + 56.0, w: 115.0, h: 25.0 }, true);
    }
    if count == 0 {
        text(ui, canvas, "ENGINE_MIO_EMPTY_CHOICES", Rect { x: rx, y: y + 140.0, w: rw, h: 35.0 });
    }
    button(ui, canvas, "mio_prev", "<", Rect { x: rx, y: y + h - 40.0, w: 40.0, h: 28.0 }, page > 0);
    button(ui, canvas, "mio_next", ">", Rect { x: rx + rw - 40.0, y: y + h - 40.0, w: 40.0, h: 28.0 }, (page + 1) * PAGE < count);
    text(
        ui,
        canvas,
        &format!(
            "{} · {}/{}",
            ui.loc.text(if state.policies { "ENGINE_MIO_POLICIES" } else { "ENGINE_MIO_TRAITS" }),
            page + 1,
            count.div_ceil(PAGE).max(1)
        ),
        Rect { x: rx + 50.0, y: y + h - 37.0, w: rw - 100.0, h: 24.0 },
    );
}

fn draw_assignment(ui: &mut Ui, canvas: &mut Image, state: &MioUi, panel: &MioManagementPanel, line: u32, area: Rect) {
    let english = ui.loc.language == "english";
    text(
        ui,
        canvas,
        &format!("{} #{line}", if english { "Manufacturer of production line" } else { "生產線製造商" }),
        Rect { x: area.x + 12.0, y: area.y, w: area.w - 24.0, h: 26.0 },
    );
    let page = state.assignment_page.min(panel.assignments.len().saturating_sub(1) / 7);
    for (i, a) in panel.assignments.iter().enumerate().skip(page * 7).take(7) {
        let y = area.y + 38.0 + (i % 7) as f32 * 64.0;
        let name = ui.loc.resolve(&a.name);
        let id = format!("mio_assign_{}", a.organization.as_deref().unwrap_or("none"));
        let enabled = a.blocked.is_none() && !a.selected && state.pending.is_none();
        let rect = Rect { x: area.x + 12.0, y, w: area.w - 24.0, h: 28.0 };
        let caption = format!("{}{}", if a.selected { "● " } else { "" }, name);
        ui.control_states.insert(id.clone(), (rect, enabled, crate::automation::plain_text(&caption)));
        button(ui, canvas, &id, &caption, rect, enabled);
        text(ui, canvas, a.blocked.as_deref().unwrap_or(""), Rect { y: y + 30.0, h: 25.0, ..rect });
    }
    button(ui, canvas, "mio_assignment_prev", "<", Rect { x: area.x + 12.0, y: area.y + area.h - 36.0, w: 42.0, h: 28.0 }, page > 0);
    button(
        ui,
        canvas,
        "mio_assignment_next",
        ">",
        Rect { x: area.x + area.w - 54.0, y: area.y + area.h - 36.0, w: 42.0, h: 28.0 },
        (page + 1) * 7 < panel.assignments.len(),
    );
}

fn draw_detail(ui: &mut Ui, canvas: &mut Image, state: &MioUi, panel: &MioManagementPanel, policy: bool, token: &str, area: Rect) {
    let mut lines = Vec::new();
    let (title, action, blocked) = if policy {
        let Some(p) = panel.policies.iter().find(|p| p.token.as_deref().unwrap_or("none") == token) else {
            return;
        };
        lines.push(format!(
            "PP {} · {} {}",
            p.cost_hundredths.map_or_else(|| "?".into(), |c| format!("{:.1}", c as f64 / 100.0)),
            ui.loc.text("ENGINE_MIO_DAYS"),
            p.cooldown_remaining_days.map_or_else(|| "?".into(), |d| d.to_string())
        ));
        for (kind, entries) in [("ENGINE_MIO_EQUIPMENT", &p.equipment_bonus), ("ENGINE_MIO_PRODUCTION", &p.production_bonus)] {
            for (scope, values) in entries {
                for (key, value) in values {
                    lines.push(format!("{}: {} {value:+.1}", ui.loc.text(kind), stat_label(ui, &format!("{scope}/{key}"))));
                }
            }
        }
        lines.extend(
            p.organization_modifier
                .iter()
                .map(|(k, v)| format!("{}: {} {v:+.1}", ui.loc.text("ENGINE_MIO_ORGANIZATION"), stat_label(ui, k))),
        );
        (ui.loc.text(&p.name), format!("mio_policy_{token}"), p.blocked.as_deref())
    } else {
        let Some(t) = panel.traits.iter().find(|t| t.token == token) else {
            return;
        };
        lines.push(format!("{}: {}", ui.loc.text("ENGINE_MIO_PARENTS_LABEL"), t.parents_needed));
        lines.extend(t.parents.iter().map(|p| format!("{}: {}", ui.loc.text("ENGINE_MIO_PARENTS_LABEL"), ui.loc.resolve(p))));
        lines.extend(t.mutually_exclusive.iter().map(|p| format!("{}: {}", ui.loc.text("ENGINE_MIO_EXCLUDES_LABEL"), ui.loc.resolve(p))));
        for (kind, values) in [
            ("ENGINE_MIO_EQUIPMENT", &t.equipment_bonus),
            ("ENGINE_MIO_PRODUCTION", &t.production_bonus),
            ("ENGINE_MIO_ORGANIZATION", &t.organization_modifier),
        ] {
            lines.extend(values.iter().map(|(k, v)| format!("{}: {} {v:+.1}", ui.loc.text(kind), stat_label(ui, k))));
        }
        (ui.loc.resolve(&t.name), format!("mio_trait_{token}"), t.blocked.as_deref())
    };
    text(ui, canvas, &title, Rect { h: 26.0, ..area });
    let capacity = aoww_types::cast::f32_to_usize(((area.h - 100.0) / 29.0).floor().max(1.0));
    let page = state.detail_page.min(lines.len().saturating_sub(1) / capacity);
    for (n, line) in lines.iter().skip(page * capacity).take(capacity).enumerate() {
        text(ui, canvas, line, Rect { y: area.y + 32.0 + n as f32 * 29.0, h: 26.0, ..area });
    }
    let y = area.y + area.h - 62.0;
    button(ui, canvas, "mio_detail_prev", "<", Rect { x: area.x, y, w: 40.0, h: 25.0 }, page > 0);
    button(
        ui,
        canvas,
        "mio_detail_next",
        ">",
        Rect { x: area.x + area.w - 40.0, y, w: 40.0, h: 25.0 },
        (page + 1) * capacity < lines.len(),
    );
    text(
        ui,
        canvas,
        &format!("{}/{}", page + 1, lines.len().div_ceil(capacity).max(1)),
        Rect { x: area.x + 45.0, y, w: area.w - 90.0, h: 25.0 },
    );
    button(ui, canvas, "mio_detail_back", "ENGINE_MIO_BACK", Rect { x: area.x, y: y + 30.0, w: 110.0, h: 26.0 }, true);
    let label = blocked.map(|b| ui.loc.text(b)).unwrap_or_else(|| ui.loc.text("ENGINE_MIO_APPLY"));
    button(
        ui,
        canvas,
        &action,
        &label,
        Rect { x: area.x + 120.0, y: y + 30.0, w: area.w - 120.0, h: 26.0 },
        blocked.is_none() && state.pending.is_none(),
    );
}

pub fn click(state: &mut MioUi, panel: &MioManagementPanel, id: &str) -> Result<Option<ActionRequest>, String> {
    if id == "mio_assignment_prev" {
        state.assignment_page = state.assignment_page.saturating_sub(1);
        return Ok(None);
    }
    if id == "mio_assignment_next" {
        state.assignment_page += 1;
        return Ok(None);
    }
    if let Some(token) = id.strip_prefix("mio_assign_") {
        if state.pending.is_some() {
            return Err("ENGINE_MIO_PENDING".into());
        }
        let line = panel.assignment_line.ok_or("Production line context unavailable")?;
        let organization = (token != "none").then(|| token.to_owned());
        let choice = panel.assignments.iter().find(|a| a.organization == organization).ok_or("Organization unavailable for this line")?;
        if let Some(e) = &choice.blocked {
            return Err(e.clone());
        }
        if choice.selected {
            return Err("Manufacturer already assigned".into());
        }
        let action = Action::MioAssign { line_id: line, organization };
        let hash = serde_json::to_vec(&action)
            .map_err(|e| e.to_string())?
            .iter()
            .fold(0xcbf29ce484222325u64, |h, &b| (h ^ b as u64).wrapping_mul(0x100000001b3));
        return Ok(Some(ActionRequest {
            command_id: format!("gui-mio-{}-{}-{hash:016x}", panel.country, panel.revision),
            player_revision: panel.revision,
            action,
        }));
    }
    if let Some(token) = id.strip_prefix("mio_org_")
        && id != "mio_org_prev"
        && id != "mio_org_next"
    {
        if !panel.organizations.iter().any(|r| r.summary.token == token) {
            return Err("ENGINE_MIO_UNAVAILABLE".into());
        }
        state.selected = Some(token.into());
        state.page = 0;
        state.detail = None;
        return Ok(None);
    }
    match id {
        "mio_traits" => {
            state.policies = false;
            state.page = 0;
            state.detail = None;
            return Ok(None);
        }
        "mio_policies" => {
            state.policies = true;
            state.page = 0;
            state.detail = None;
            return Ok(None);
        }
        "mio_detail_back" => {
            state.detail = None;
            return Ok(None);
        }
        "mio_detail_prev" => {
            state.detail_page = state.detail_page.saturating_sub(1);
            return Ok(None);
        }
        "mio_detail_next" => {
            state.detail_page = state.detail_page.saturating_add(1);
            return Ok(None);
        }
        "mio_prev" => {
            state.page = state.page.saturating_sub(1);
            return Ok(None);
        }
        "mio_next" => {
            state.page = state.page.saturating_add(1);
            return Ok(None);
        }
        "mio_org_prev" => {
            state.organization_page = state.organization_page.saturating_sub(1);
            return Ok(None);
        }
        "mio_org_next" => {
            state.organization_page = state.organization_page.saturating_add(1);
            return Ok(None);
        }
        _ => {}
    }
    if let Some(token) = id.strip_prefix("mio_detail_trait_") {
        if !panel.traits.iter().any(|t| t.token == token) {
            return Err("ENGINE_MIO_UNAVAILABLE".into());
        }
        state.detail = Some((false, token.into()));
        state.detail_page = 0;
        return Ok(None);
    }
    if let Some(token) = id.strip_prefix("mio_detail_policy_") {
        if !panel.policies.iter().any(|p| p.token.as_deref().unwrap_or("none") == token) {
            return Err("ENGINE_MIO_UNAVAILABLE".into());
        }
        state.detail = Some((true, token.into()));
        state.detail_page = 0;
        return Ok(None);
    }
    if state.pending.is_some() {
        return Err("ENGINE_MIO_PENDING".into());
    }
    let organization = panel.selected.clone().ok_or("ENGINE_MIO_UNAVAILABLE")?;
    let action = if let Some(token) = id.strip_prefix("mio_trait_") {
        let t = panel.traits.iter().find(|t| t.token == token).ok_or("ENGINE_MIO_UNAVAILABLE")?;
        if let Some(blocked) = &t.blocked {
            return Err(blocked.clone());
        }
        Action::MioUnlockTrait { organization, trait_token: token.into() }
    } else if let Some(token) = id.strip_prefix("mio_policy_") {
        let policy = (token != "none").then(|| token.to_owned());
        let p = panel.policies.iter().find(|p| p.token == policy).ok_or("ENGINE_MIO_UNAVAILABLE")?;
        if let Some(blocked) = &p.blocked {
            return Err(blocked.clone());
        }
        Action::MioPolicy { organization, policy }
    } else {
        return Ok(None);
    };
    // Same click on the same published revision is an exact retry, including after save/load.
    let hash = super::player_actions::action_hash(&action);
    Ok(Some(ActionRequest {
        command_id: format!("gui-mio-{}-{}-{hash:016x}", panel.country, panel.revision),
        player_revision: panel.revision,
        action,
    }))
}

#[cfg(test)]
#[path = "mio_ui_unit_tests.rs"]
mod tests;
