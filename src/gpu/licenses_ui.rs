//! Explicit model licensing, negotiated access and party-owned contract management.
use crate::assets::{
    gui::TextAlign,
    image::Image,
    ui::{Hit, Rect, Ui},
};
use crate::player::{Action, ActionRequest, LicenseSelection};
use crate::sim::LicenseSource;
use crate::view::production_licenses::ProductionLicensesPanel;

const ROWS: usize = 6;
#[derive(Default)]
pub struct LicensesUi {
    pub selected: Option<String>,
    pub seller_page: usize,
    pub page: usize,
    /// 0 models, 1 requests, 2 access grants, 3 contracts.
    pub tab: u8,
    pub feedback: String,
    pub pending: Option<std::sync::mpsc::Receiver<Result<serde_json::Value, String>>>,
}
fn label<'a>(english: bool, en: &'a str, zh: &'a str) -> &'a str {
    if english { en } else { zh }
}
pub fn source_label(source: &LicenseSource) -> String {
    match source {
        LicenseSource::BaseEquipment { equipment } => equipment.clone(),
        LicenseSource::Equipment { design } => format!("model #{design}"),
        LicenseSource::Naval { hull, version } => format!("{} · {hull}", version.as_deref().unwrap_or("base")),
    }
}
fn selection(source: &LicenseSource) -> LicenseSelection {
    match source {
        LicenseSource::BaseEquipment { equipment } => LicenseSelection::BaseEquipment { equipment: equipment.clone() },
        LicenseSource::Equipment { design } => LicenseSelection::Equipment { design: *design },
        LicenseSource::Naval { hull, version } => LicenseSelection::Naval { hull: hull.clone(), version: version.clone() },
    }
}
fn fill(canvas: &mut Image, r: Rect, color: [u8; 4]) {
    for y in aoww_types::cast::f32_to_u32(r.y.max(0.0))..aoww_types::cast::f32_to_u32((r.y + r.h).max(0.0).min(canvas.height as f32)) {
        for x in aoww_types::cast::f32_to_u32(r.x.max(0.0))..aoww_types::cast::f32_to_u32((r.x + r.w).max(0.0).min(canvas.width as f32)) {
            let at = ((y * canvas.width + x) * 4) as usize;
            if let Some(dst) = canvas.rgba.get_mut(at..at + 4) {
                dst.copy_from_slice(&color);
            }
        }
    }
}
fn text(ui: &mut Ui, canvas: &mut Image, value: &str, r: Rect) {
    ui.draw_text(canvas, "hoi_16mbs", value, r, TextAlign::Left, true);
}
fn button(ui: &mut Ui, canvas: &mut Image, id: &str, value: &str, r: Rect, enabled: bool) {
    ui.control_states.insert(id.into(), (r, enabled, crate::automation::plain_text(value)));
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
    text(ui, canvas, value, Rect { x: r.x + 4.0, y: r.y + 2.0, w: r.w - 8.0, h: r.h - 4.0 });
    if enabled {
        ui.hits.push(Hit { name: id.into(), rect: r });
    }
}
pub fn draw(ui: &mut Ui, canvas: &mut Image, state: &LicensesUi, p: &ProductionLicensesPanel) {
    let english = ui.loc.language == "english";
    ui.clear_controls();
    ui.hits.push(Hit { name: "licenses_backdrop".into(), rect: Rect { x: 0.0, y: 0.0, w: canvas.width as f32, h: canvas.height as f32 } });
    let w = (canvas.width as f32 - 24.0).min(1090.0);
    let h = (canvas.height as f32 - 32.0).min(670.0);
    let x = (canvas.width as f32 - w) / 2.0;
    let y = (canvas.height as f32 - h) / 2.0;
    let r = |dx, dy, rw, rh| Rect { x: x + dx, y: y + dy, w: rw, h: rh };
    fill(canvas, r(0.0, 0.0, w, h), [27, 29, 25, 255]);
    text(ui, canvas, label(english, "Production licenses", "生產許可"), r(12.0, 8.0, w - 130.0, 26.0));
    button(ui, canvas, "licenses_close", label(english, "Close", "關閉"), r(w - 100.0, 8.0, 88.0, 26.0), true);
    for (tab, (en, zh)) in
        [("Models", "申請型號"), ("Requests", "請求回覆"), ("Access", "存取授權"), ("Contracts", "現有合約")].into_iter().enumerate()
    {
        button(
            ui,
            canvas,
            &format!("licenses_tab_{tab}"),
            &format!("{}{}", if state.tab as usize == tab { "● " } else { "" }, label(english, en, zh)),
            r(12.0 + tab as f32 * 190.0, 44.0, 180.0, 28.0),
            true,
        );
    }
    let ready = state.pending.is_none();
    let mut count = match state.tab {
        0 => p.models.len(),
        1 => p.requests.len(),
        2 => p.access.len(),
        _ => p.contracts.len() + p.legacy_contracts.len(),
    };
    let page = state.page.min(count.saturating_sub(1) / ROWS);
    let rx = if state.tab == 0 { 310.0 } else { 12.0 };
    let rw = w - rx - 12.0;
    if state.tab == 0 {
        let sp = state.seller_page.min(p.sellers.len().saturating_sub(1) / 10);
        for (i, s) in p.sellers.iter().enumerate().skip(sp * 10).take(10) {
            button(
                ui,
                canvas,
                &format!("licenses_seller_{i}"),
                &format!("{}{}{}", if p.selected.as_deref() == Some(&s.tag) { "● " } else { "" }, s.tag, if s.access { " ✓" } else { "" }),
                r(12.0, 88.0 + (i % 10) as f32 * 35.0, 280.0, 30.0),
                true,
            );
        }
        button(ui, canvas, "licenses_seller_prev", "<", r(12.0, h - 76.0, 38.0, 26.0), sp > 0);
        button(ui, canvas, "licenses_seller_next", ">", r(254.0, h - 76.0, 38.0, 26.0), (sp + 1) * 10 < p.sellers.len());
        if let Some(s) = p.sellers.iter().find(|s| Some(&s.tag) == p.selected.as_ref()) {
            button(
                ui,
                canvas,
                "licenses_request_access",
                label(english, "Request access", "請求生產存取"),
                r(rx, 88.0, rw, 27.0),
                ready && s.access_blocked.is_none(),
            );
            text(ui, canvas, s.access_blocked.as_deref().unwrap_or(""), r(rx, 119.0, rw, 30.0));
        } else {
            count = 0;
            text(ui, canvas, label(english, "Select a seller", "選擇授權國"), r(rx, 88.0, rw, 30.0));
        }
    }
    let top = if state.tab == 0 { 160.0 } else { 90.0 };
    let row_h = ((h - top - 91.0) / ROWS as f32).max(52.0);
    for idx in page * ROWS..((page + 1) * ROWS).min(count) {
        let dy = top + (idx % ROWS) as f32 * row_h;
        match state.tab {
            0 => {
                let Some(a) = p.models.get(idx) else { continue };
                let name = match &a.source {
                    LicenseSource::BaseEquipment { equipment } => ui.loc.resolve(equipment),
                    LicenseSource::Equipment { .. } => a.label.clone(),
                    LicenseSource::Naval { hull, version } => {
                        version.as_ref().map_or_else(|| ui.loc.resolve(hull), |v| format!("{v} · {}", ui.loc.resolve(hull)))
                    }
                };
                button(
                    ui,
                    canvas,
                    &format!("licenses_model_{idx}"),
                    &format!(
                        "{} · {} {} · {}",
                        name,
                        a.daily_factories,
                        label(english, "factories/day", "民工／日"),
                        label(english, "Request (fee ×1)", "請求（費用 ×1）")
                    ),
                    r(rx, dy, rw, 26.0),
                    ready && a.blocked.is_none(),
                );
                text(ui, canvas, a.blocked.as_deref().unwrap_or(""), r(rx, dy + 28.0, rw, 24.0));
            }
            1 => {
                let Some(a) = p.requests.get(idx) else { continue };
                let src = a.source.as_ref().map(source_label).unwrap_or_else(|| label(english, "Access", "存取").into());
                text(
                    ui,
                    canvas,
                    &format!("#{} {} → {} · {} · ×{:.1}", a.id, a.buyer, a.seller, src, a.factor),
                    r(rx, dy, rw - 240.0, 45.0),
                );
                button(
                    ui,
                    canvas,
                    &format!("licenses_accept_{}", a.id),
                    label(english, "Accept", "批准"),
                    r(w - 236.0, dy, 104.0, 26.0),
                    ready && a.can_reply && a.accept_blocked.is_none(),
                );
                button(
                    ui,
                    canvas,
                    &format!("licenses_reject_{}", a.id),
                    label(english, "Reject", "拒絕"),
                    r(w - 120.0, dy, 104.0, 26.0),
                    ready && a.can_reply,
                );
                text(ui, canvas, a.accept_blocked.as_deref().unwrap_or(""), r(rx, dy + 44.0, rw, 24.0));
            }
            2 => {
                let Some(a) = p.access.get(idx) else { continue };
                text(ui, canvas, &format!("{} → {}", a.buyer, a.seller), r(rx, dy, rw - 240.0, 26.0));
                button(
                    ui,
                    canvas,
                    &format!("licenses_revoke_{idx}"),
                    label(english, "Revoke access", "撤回存取授權"),
                    r(w - 236.0, dy, 220.0, 26.0),
                    ready && a.can_revoke,
                );
            }
            _ if idx >= p.contracts.len() => {
                let legacy_index = idx - p.contracts.len();
                let Some(a) = p.legacy_contracts.get(legacy_index) else { continue };
                let equipment = ui.loc.resolve(&a.equipment);
                text(
                    ui,
                    canvas,
                    &format!(
                        "{} · {} → {} · {}\n{} {} · ×{:.1} · {} {} · {} {}",
                        label(english, "Legacy contract", "舊格式合約"),
                        a.buyer,
                        a.seller,
                        equipment,
                        a.daily_factories,
                        label(english, "factories/day", "民工／日"),
                        a.cost_factor,
                        label(english, "since day", "取得日"),
                        a.since,
                        a.remaining_days,
                        label(english, "days to cancellation", "天後可取消")
                    ),
                    r(rx, dy, rw - 240.0, row_h - 3.0),
                );
                button(
                    ui,
                    canvas,
                    &format!("licenses_legacy_cancel_{legacy_index}"),
                    label(english, "Cancel contract", "取消合約"),
                    r(w - 236.0, dy, 220.0, 26.0),
                    ready && a.remaining_days == 0 && a.blocked.is_none(),
                );
            }
            _ => {
                let Some(a) = p.contracts.get(idx) else { continue };
                text(
                    ui,
                    canvas,
                    &format!(
                        "#{} {} → {} · {} · local #{}\n{} · {} {} · {} {}",
                        a.id,
                        a.buyer,
                        a.seller,
                        source_label(&a.source),
                        a.local_design,
                        label(english, if a.active { "Active" } else { "Inactive" }, if a.active { "有效" } else { "已取消" }),
                        a.daily_factories,
                        label(english, "factories/day", "民工／日"),
                        a.remaining_days,
                        label(english, "days to cancellation", "天後可取消")
                    ),
                    r(rx, dy, rw - 240.0, row_h - 3.0),
                );
                button(
                    ui,
                    canvas,
                    &format!("licenses_cancel_{}", a.id),
                    label(english, "Cancel contract", "取消合約"),
                    r(w - 236.0, dy, 220.0, 26.0),
                    ready && a.active && a.remaining_days == 0,
                );
            }
        }
    }
    if count == 0 {
        text(ui, canvas, label(english, "No entries", "沒有項目"), r(rx, top + 45.0, rw, 30.0));
    }
    button(ui, canvas, "licenses_prev", "<", r(rx, h - 75.0, 40.0, 26.0), page > 0);
    button(ui, canvas, "licenses_next", ">", r(w - 52.0, h - 75.0, 40.0, 26.0), (page + 1) * ROWS < count);
    text(ui, canvas, &format!("{}/{}", page + 1, count.div_ceil(ROWS).max(1)), r(rx + 60.0, h - 75.0, rw - 120.0, 26.0));
    text(
        ui,
        canvas,
        if !ready { label(english, "Waiting for command receipt", "等待操作回執") } else { &state.feedback },
        r(12.0, h - 43.0, w - 24.0, 35.0),
    );
}

pub fn click(state: &mut LicensesUi, p: &ProductionLicensesPanel, id: &str) -> Result<Option<ActionRequest>, String> {
    if let Some(tab) = id.strip_prefix("licenses_tab_").and_then(|s| s.parse::<u8>().ok()).filter(|&n| n < 4) {
        state.tab = tab;
        state.page = 0;
        return Ok(None);
    }
    if let Some(i) = id.strip_prefix("licenses_seller_").and_then(|s| s.parse::<usize>().ok()) {
        state.selected = Some(p.sellers.get(i).ok_or("Seller unavailable")?.tag.clone());
        state.page = 0;
        return Ok(None);
    }
    match id {
        "licenses_prev" => {
            state.page = state.page.saturating_sub(1);
            return Ok(None);
        }
        "licenses_next" => {
            state.page += 1;
            return Ok(None);
        }
        "licenses_seller_prev" => {
            state.seller_page = state.seller_page.saturating_sub(1);
            return Ok(None);
        }
        "licenses_seller_next" => {
            state.seller_page += 1;
            return Ok(None);
        }
        _ => {}
    }
    if state.pending.is_some() {
        return Err("Command pending".into());
    }
    let action = if id == "licenses_request_access" {
        let s = p.sellers.iter().find(|s| Some(&s.tag) == p.selected.as_ref()).ok_or("Select a seller")?;
        if let Some(e) = &s.access_blocked {
            return Err(e.clone());
        }
        Action::LicenseAccessRequest { seller: s.tag.clone() }
    } else if let Some(i) = id.strip_prefix("licenses_model_").and_then(|s| s.parse::<usize>().ok()) {
        let model = p.models.get(i).ok_or("Model unavailable")?;
        if let Some(e) = &model.blocked {
            return Err(e.clone());
        }
        Action::LicenseRequest { seller: p.selected.clone().ok_or("Select a seller")?, source: selection(&model.source), cost_factor: None }
    } else if let Some((request, accept)) = id
        .strip_prefix("licenses_accept_")
        .map(|s| (s, true))
        .or_else(|| id.strip_prefix("licenses_reject_").map(|s| (s, false)))
        .and_then(|(s, a)| Some((s.parse::<u64>().ok()?, a)))
    {
        let r = p.requests.iter().find(|r| r.id == request).ok_or("Request unavailable")?;
        if !r.can_reply {
            return Err("Only the requested licensor may answer".into());
        }
        if accept && let Some(e) = &r.accept_blocked {
            return Err(e.clone());
        }
        if r.source.is_some() { Action::LicenseReply { request, accept } } else { Action::LicenseAccessReply { request, accept } }
    } else if let Some(i) = id.strip_prefix("licenses_revoke_").and_then(|s| s.parse::<usize>().ok()) {
        let a = p.access.get(i).ok_or("Access unavailable")?;
        if !a.can_revoke {
            return Err("Only the licensor may revoke access".into());
        }
        Action::LicenseAccessRevoke { buyer: a.buyer.clone() }
    } else if let Some(i) = id.strip_prefix("licenses_legacy_cancel_").and_then(|s| s.parse::<usize>().ok()) {
        let l = p.legacy_contracts.get(i).ok_or("Legacy license unavailable")?;
        if let Some(e) = &l.blocked {
            return Err(e.clone());
        }
        if l.remaining_days != 0 {
            return Err(format!("Cannot cancel; {} day(s) remaining", l.remaining_days));
        }
        Action::LegacyLicenseCancel { seller: l.seller.clone(), buyer: l.buyer.clone(), equipment: l.equipment.clone() }
    } else if let Some(license) = id.strip_prefix("licenses_cancel_").and_then(|s| s.parse::<u64>().ok()) {
        let l = p.contracts.iter().find(|l| l.id == license).ok_or("Contract unavailable")?;
        if !l.active || l.remaining_days != 0 {
            return Err(format!("Cannot cancel; {} day(s) remaining", l.remaining_days));
        }
        Action::LicenseCancel { license }
    } else {
        return Ok(None);
    };
    let hash = serde_json::to_vec(&action)
        .map_err(|e| e.to_string())?
        .iter()
        .fold(0xcbf29ce484222325u64, |h, &b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    Ok(Some(ActionRequest {
        command_id: format!("gui-license-{}-{}-{hash:016x}", p.country, p.revision),
        player_revision: p.revision,
        action,
    }))
}
pub fn poll(state: &mut LicensesUi) {
    let Some(rx) = &state.pending else {
        return;
    };
    match rx.try_recv() {
        Ok(result) => {
            state.pending = None;
            state.feedback = match result {
                Ok(_) => "Accepted / 已接受".into(),
                Err(e) => e,
            };
        }
        Err(std::sync::mpsc::TryRecvError::Disconnected) => {
            state.pending = None;
            state.feedback = "Command receipt unavailable / 操作回執中斷".into();
        }
        Err(std::sync::mpsc::TryRecvError::Empty) => {}
    }
}

#[cfg(test)]
#[path = "licenses_ui_unit_tests.rs"]
mod tests;
