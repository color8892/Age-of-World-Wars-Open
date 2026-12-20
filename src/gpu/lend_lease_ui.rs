//! Model-specific lend-lease draft editor; submission is routed through player receipts.
use crate::assets::{
    gui::TextAlign,
    image::Image,
    ui::{Hit, Rect, Ui},
};
use crate::player::{Action, LendLeaseOrder};
use crate::view::lend_lease_ui::{LendLeasePanel, LendLeaseTerm};

pub struct LendLeaseUi {
    pub target: u16,
    pub target_tag: String,
    pub lines: Vec<LendLeaseTerm>,
    pub selected: Option<usize>,
    pub page: usize,
    pub pending: bool,
    pub error: Option<String>,
}
impl LendLeaseUi {
    pub fn open(p: &LendLeasePanel) -> Self {
        Self {
            target: p.target,
            target_tag: p.target_tag.clone(),
            lines: p.current.clone(),
            selected: (!p.current.is_empty()).then_some(0),
            page: 0,
            pending: false,
            error: None,
        }
    }
}
const ROWS: usize = 5;
fn button(ui: &mut Ui, canvas: &mut Image, id: &str, label: &str, r: Rect, enabled: bool) {
    ui.draw_surface_sprite(canvas, "GFX_standard_button_142", 1, r);
    ui.draw_text(canvas, "hoi_16mbs", label, r, TextAlign::Left, false);
    if enabled {
        ui.hits.push(Hit { name: id.into(), rect: r });
    }
}
fn label(ui: &mut Ui, canvas: &mut Image, s: &str, r: Rect) {
    ui.draw_text(canvas, "hoi_16mbs", s, r, TextAlign::Left, false);
}
pub fn draw(ui: &mut Ui, canvas: &mut Image, s: &LendLeaseUi, p: &LendLeasePanel) {
    ui.hits.clear();
    let r = Rect { x: 20.0, y: 70.0, w: (canvas.width as f32 - 40.0).min(1000.0), h: (canvas.height as f32 - 90.0).min(630.0) };
    super::ui_helpers::fill_rect(canvas, r, [27, 31, 28, 255]);
    ui.hits.push(Hit { name: "ll_window".into(), rect: r });
    let title = format!("{} — {}", ui.loc.text("ENGINE_LL_TITLE"), s.target_tag);
    label(ui, canvas, &title, Rect { x: r.x + 12.0, y: r.y + 8.0, w: r.w - 80.0, h: 28.0 });
    button(ui, canvas, "ll_close", "X", Rect { x: r.x + r.w - 50.0, y: r.y + 4.0, w: 38.0, h: 30.0 }, !s.pending);
    // Choice controls use absolute projection indices; selecting one creates an explicit stable model term.
    let page = s.page.min(p.choices.len().saturating_sub(1) / ROWS);
    for (row, (i, c)) in p.choices.iter().enumerate().skip(page * ROWS).take(ROWS).enumerate() {
        let name = if c.name.starts_with("ENGINE_") { ui.loc.text(&c.name) } else { c.name.clone() };
        let txt = format!("{} · {} #{} · {} {}", ui.loc.resolve(&c.equipment), name, c.model, ui.loc.text("ENGINE_LL_STOCK"), c.stock);
        button(
            ui,
            canvas,
            &format!("ll_add_{i}"),
            &txt,
            Rect { x: r.x + 12.0, y: r.y + 42.0 + row as f32 * 34.0, w: r.w - 24.0, h: 30.0 },
            !s.pending && c.blocked.is_none() && s.lines.len() < 100,
        );
    }
    for (id, key, x) in [("ll_prev", "ENGINE_MARKET_PREV", 12.0), ("ll_next", "ENGINE_MARKET_NEXT", 150.0)] {
        let t = ui.loc.text(key);
        button(ui, canvas, id, &t, Rect { x: r.x + x, y: r.y + 215.0, w: 130.0, h: 30.0 }, !s.pending);
    }
    let selected = s.selected.and_then(|i| s.lines.get(i));
    let txt = selected.map_or_else(
        || ui.loc.text("ENGINE_LL_EMPTY"),
        |l| {
            let name = p
                .choices
                .iter()
                .find(|c| c.model == l.model && c.equipment == l.equipment)
                .map(|c| if c.name.starts_with("ENGINE_") { ui.loc.text(&c.name) } else { c.name.clone() })
                .unwrap_or_else(|| format!("#{}", l.model));
            format!(
                "{}/{} · {} · {} · {} {} · {}",
                s.selected.map_or(0, |index| index + 1),
                s.lines.len(),
                ui.loc.resolve(&l.equipment),
                name,
                l.amount,
                ui.loc.text(if l.share { "ENGINE_LL_SHARE" } else { "ENGINE_LL_QUANTITY" }),
                ui.loc.text(match l.frequency.as_str() {
                    "daily" => "ENGINE_LL_DAILY",
                    "monthly" => "ENGINE_LL_MONTHLY",
                    _ => "ENGINE_LL_ONCE",
                })
            )
        },
    );
    label(ui, canvas, &txt, Rect { x: r.x + 12.0, y: r.y + 257.0, w: r.w - 24.0, h: 30.0 });
    for (i, (id, key)) in [
        ("ll_line_prev", "ENGINE_MARKET_PREV"),
        ("ll_line_next", "ENGINE_MARKET_NEXT"),
        ("ll_remove", "ENGINE_LL_REMOVE"),
        ("ll_mode", "ENGINE_LL_MODE"),
        ("ll_frequency", "ENGINE_LL_FREQUENCY"),
    ]
    .into_iter()
    .enumerate()
    {
        let t = ui.loc.text(key);
        button(
            ui,
            canvas,
            id,
            &t,
            Rect { x: r.x + 12.0 + i as f32 * 140.0, y: r.y + 290.0, w: 132.0, h: 30.0 },
            !s.pending && selected.is_some(),
        );
    }
    for (i, (id, t)) in
        [("ll_less100", "-100"), ("ll_less10", "-10"), ("ll_less1", "-1"), ("ll_more1", "+1"), ("ll_more10", "+10"), ("ll_more100", "+100")]
            .into_iter()
            .enumerate()
    {
        button(
            ui,
            canvas,
            id,
            t,
            Rect { x: r.x + 12.0 + i as f32 * 90.0, y: r.y + 325.0, w: 82.0, h: 30.0 },
            !s.pending && selected.is_some(),
        );
    }
    let status = if s.pending {
        ui.loc.text("ENGINE_LL_PENDING")
    } else {
        s.error
            .as_deref()
            .or(p.blocked.as_deref())
            .map(|e| if e.starts_with("ENGINE_") { ui.loc.text(e) } else { e.into() })
            .unwrap_or_else(|| ui.loc.text("ENGINE_LL_HINT"))
    };
    label(ui, canvas, &status, Rect { x: r.x + 12.0, y: r.y + 370.0, w: r.w - 24.0, h: 50.0 });
    for (id, key, x, ok) in [
        ("ll_apply", "ENGINE_LL_APPLY", 12.0, !s.lines.is_empty() && p.blocked.is_none()),
        ("ll_cancel_agreement", "ENGINE_LL_CANCEL_AGREEMENT", 260.0, p.active),
    ] {
        let t = ui.loc.text(key);
        button(ui, canvas, id, &t, Rect { x: r.x + x, y: r.y + r.h - 42.0, w: 240.0, h: 32.0 }, !s.pending && ok);
    }
}

pub fn click(s: &mut LendLeaseUi, p: &LendLeasePanel, id: &str) -> Result<Option<Action>, String> {
    if s.pending {
        return Ok(None);
    }
    if p.target != s.target || p.target_tag != s.target_tag {
        return Err("ENGINE_LL_INVALID".into());
    }
    match id {
        "ll_prev" => s.page = s.page.saturating_sub(1),
        "ll_next" => s.page = (s.page + 1).min(p.choices.len().saturating_sub(1) / ROWS),
        "ll_line_prev" => {
            if !s.lines.is_empty() {
                s.selected = Some(s.selected.unwrap_or(0).saturating_sub(1));
            }
        }
        "ll_line_next" => {
            if !s.lines.is_empty() {
                s.selected = Some((s.selected.unwrap_or(0) + 1).min(s.lines.len() - 1));
            }
        }
        "ll_remove" => {
            if let Some(i) = s.selected.filter(|&i| i < s.lines.len()) {
                s.lines.remove(i);
                s.selected = (!s.lines.is_empty()).then_some(i.min(s.lines.len().saturating_sub(1)));
            }
        }
        "ll_cancel_agreement" => {
            if !p.active {
                return Err("ENGINE_LL_INVALID".into());
            }
            return Ok(Some(Action::LendLeaseCancel { target: s.target_tag.clone() }));
        }
        "ll_apply" => {
            if let Some(e) = &p.blocked {
                return Err(e.clone());
            }
            if s.lines.is_empty() || s.lines.len() > 100 {
                return Err("ENGINE_LL_INVALID".into());
            }
            let mut lines = Vec::new();
            for l in &s.lines {
                let c = p.choices.iter().find(|c| c.model == l.model && c.equipment == l.equipment).ok_or("ENGINE_LL_INVALID")?;
                if let Some(e) = &c.blocked {
                    return Err(e.clone());
                }
                if l.amount == 0
                    || (l.share && (!c.share_allowed || l.amount > 1000))
                    || !matches!(l.frequency.as_str(), "once" | "monthly" | "daily")
                {
                    return Err("ENGINE_LL_INVALID".into());
                }
                lines.push(LendLeaseOrder {
                    equipment: l.equipment.clone(),
                    model: (l.model > 0).then_some(l.model),
                    quantity: (!l.share).then_some(l.amount),
                    production_share_per_mille: l.share.then_some(l.amount),
                    frequency: l.frequency.clone(),
                });
            }
            return Ok(Some(Action::LendLease { target: s.target_tag.clone(), lines }));
        }
        _ => {
            if let Some(i) = id.strip_prefix("ll_add_").and_then(|v| v.parse::<usize>().ok()) {
                let c = p.choices.get(i).ok_or("ENGINE_LL_INVALID")?;
                if s.lines.len() >= 100 {
                    return Err("ENGINE_LL_INVALID".into());
                }
                if let Some(e) = &c.blocked {
                    return Err(e.clone());
                }
                s.lines.push(LendLeaseTerm {
                    equipment: c.equipment.clone(),
                    model: c.model,
                    amount: 1,
                    share: false,
                    frequency: "once".into(),
                });
                s.selected = Some(s.lines.len() - 1);
            } else if let Some(l) = s.selected.and_then(|i| s.lines.get_mut(i)) {
                match id {
                    "ll_mode" => {
                        let c = p.choices.iter().find(|c| c.model == l.model && c.equipment == l.equipment).ok_or("ENGINE_LL_INVALID")?;
                        if c.share_allowed {
                            l.share = !l.share;
                            if l.share {
                                l.amount = l.amount.min(1000);
                            }
                        }
                    }
                    "ll_frequency" => {
                        l.frequency = match l.frequency.as_str() {
                            "once" => "monthly",
                            "monthly" => "daily",
                            _ => "once",
                        }
                        .into()
                    }
                    "ll_less100" => l.amount = l.amount.saturating_sub(100).max(1),
                    "ll_less10" => l.amount = l.amount.saturating_sub(10).max(1),
                    "ll_less1" => l.amount = l.amount.saturating_sub(1).max(1),
                    "ll_more1" => l.amount = l.amount.saturating_add(1),
                    "ll_more10" => l.amount = l.amount.saturating_add(10),
                    "ll_more100" => l.amount = l.amount.saturating_add(100),
                    _ => {}
                }
                if l.share {
                    l.amount = l.amount.min(1000);
                }
            }
        }
    }
    s.error = None;
    Ok(None)
}

#[cfg(test)]
#[path = "lend_lease_ui_unit_tests.rs"]
mod tests;
