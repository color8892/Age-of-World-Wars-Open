//! A modal for the player's pending peace conference.

use crate::assets::gui::TextAlign::{Centre, Left};
use crate::assets::image::Image;
use crate::assets::ui::{Hit, Rect, Ui};
use crate::view::presentation::PeaceView;
use std::collections::HashMap;

const ROW_H: f32 = 52.0;

pub fn page_size(height: u32) -> usize {
    aoww_types::cast::f32_to_usize(((height.min(700) as f32 - 260.0).max(ROW_H) / ROW_H).floor().max(1.0))
}

fn fill(canvas: &mut Image, r: Rect, rgb: [u8; 3]) {
    for y in aoww_types::cast::f32_to_u32(r.y.max(0.0))..aoww_types::cast::f32_to_u32((r.y + r.h).max(0.0)).min(canvas.height) {
        for x in aoww_types::cast::f32_to_u32(r.x.max(0.0))..aoww_types::cast::f32_to_u32((r.x + r.w).max(0.0)).min(canvas.width) {
            let o = (y as usize * canvas.width as usize + x as usize) * 4;
            if let Some(dst) = canvas.rgba.get_mut(o..o + 4) {
                dst.copy_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
            }
        }
    }
}

fn button(ui: &mut Ui, canvas: &mut Image, name: String, label: &str, r: Rect, enabled: bool) {
    ui.draw_surface_sprite(canvas, "GFX_government_button", if enabled { 1 } else { 2 }, r);
    ui.draw_text(canvas, "hoi_16mbs", label, r, Centre, false);
    ui.control_states.insert(name.clone(), (r, enabled, label.into()));
    if enabled {
        ui.hits.push(Hit { name, rect: r });
    }
}

pub fn row_count(p: &PeaceView) -> usize {
    p.states.iter().map(|s| s.demands.len().max(1)).sum()
}

fn action_label(action: crate::sim::PeaceAction, chinese: bool) -> &'static str {
    match (action, chinese) {
        (crate::sim::PeaceAction::Take, true) => "吞併",
        (crate::sim::PeaceAction::Puppet, true) => "傀儡",
        (crate::sim::PeaceAction::Liberate, true) => "解放",
        (crate::sim::PeaceAction::Take, false) => "Take",
        (crate::sim::PeaceAction::Puppet, false) => "Puppet",
        (crate::sim::PeaceAction::Liberate, false) => "Liberate",
    }
}

pub fn reason_label(reason: &str, chinese: bool) -> &str {
    if !chinese {
        return reason;
    }
    match reason {
        "conference not found" => "和平會議已結束",
        "not a conference participant" => "當前國家不能繼續參與",
        "turn already submitted" => "本輪已經提交",
        "invalid demand" | "invalid peace demand" | "invalid state" => "這項和平要求當前不可用",
        "state already awarded" => "該州已經得標",
        "demand already held" => "我方已經持有該州的要求",
        "insufficient conference score" => "和平會議分數不足",
        "no demand to withdraw" => "該州沒有可撤回的要求",
        _ => reason,
    }
}

pub fn draw(ui: &mut Ui, canvas: &mut Image, p: &PeaceView, state_names: &HashMap<u32, String>, scroll: usize) {
    let screen = Rect { x: 0.0, y: 0.0, w: canvas.width as f32, h: canvas.height as f32 };
    ui.clear_controls();
    ui.hits.push(Hit { name: "peace_backdrop".into(), rect: screen });
    let w = (screen.w - 20.0).min(920.0);
    let h = (screen.h - 32.0).min(668.0);
    let panel = Rect { x: (screen.w - w) / 2.0, y: (screen.h - h) / 2.0, w, h };
    ui.draw_surface_sprite(canvas, "GFX_tiled_plain_bg", 1, panel);
    let zh = ui.loc.language.contains("chinese");
    let title = if zh { "和平會議" } else { "Peace conference" };
    ui.draw_text(
        canvas,
        "hoi_24header",
        &format!(
            "{} · {} · {} {}",
            title,
            super::labels::country_name(&ui.loc, p.appearance.as_ref()),
            if zh { "回合" } else { "Turn" },
            p.turn + 1
        ),
        Rect { x: panel.x + 16., y: panel.y + 12., w: w - 32., h: 32. },
        Centre,
        false,
    );
    let participants = p
        .participants
        .iter()
        .map(|x| {
            format!(
                "{} {:.0}/{:.0} ({} {:.1}, {} {:.0}){}",
                x.country,
                x.available,
                x.allocation,
                if zh { "貢獻" } else { "contribution" },
                x.contribution,
                if zh { "已花" } else { "spent" },
                x.spent,
                if x.done {
                    if zh { " 已結束" } else { " finished" }
                } else if x.submitted {
                    if zh { " 已提交" } else { " submitted" }
                } else {
                    ""
                }
            )
        })
        .collect::<Vec<_>>()
        .join(" · ");
    ui.draw_text(canvas, "hoi_16mbs", &participants, Rect { x: panel.x + 16., y: panel.y + 52., w: w - 32., h: 52. }, Left, true);
    ui.draw_text(canvas, "hoi_16mbs", &format!("{} {} · {}", if zh { "剩餘天數" } else { "Days left" }, p.remaining_days, if zh { "引擎約定會期為30天。要求先排隊並提交回合；會議結束時移交得標州，未分配州保留原屬國。" } else { "Engine convention: 30-day deadline. Queue and submit demands; awards transfer at conference end. Unassigned states keep their owner." }), Rect { x:panel.x+16., y:panel.y+102., w:w-32., h:40. }, Left, true);
    let rows: Vec<_> = p
        .states
        .iter()
        .flat_map(|s| if s.demands.is_empty() { vec![(s, None)] } else { s.demands.iter().map(|d| (s, Some(d))).collect() })
        .collect();
    let count = page_size(canvas.height).min(aoww_types::cast::f32_to_usize(((h - 218.) / ROW_H).floor().max(1.)));
    let first = scroll.min(rows.len().saturating_sub(count));
    for (row, (s, d)) in rows.iter().skip(first).take(count).enumerate() {
        let y = panel.y + 148. + row as f32 * ROW_H;
        let rect = Rect { x: panel.x + 16., y, w: w - 32., h: ROW_H - 3. };
        fill(canvas, rect, if row % 2 == 0 { [41, 46, 43] } else { [49, 53, 48] });
        let state = state_names.get(&s.state_id).cloned().unwrap_or_else(|| format!("State {}", s.state_id));
        let bids = s
            .bids
            .iter()
            .map(|b| {
                format!(
                    "{}→{} {:.0} {}{}",
                    b.bidder,
                    b.recipient,
                    b.cost,
                    if b.settled { if zh { "已得標" } else { "awarded" } } else { if zh { "競價" } else { "bid" } },
                    if b.contests > 0 { format!(" {} {}", if zh { "冲突" } else { "conflict" }, b.contests) } else { String::new() }
                )
            })
            .collect::<Vec<_>>()
            .join("; ");
        let label =
            d.map_or_else(|| state.clone(), |d| format!("{} · {} {} · {:.0}", state, action_label(d.action, zh), d.recipient_tag, d.cost));
        ui.draw_text(canvas, "hoi_16mbs", &label, Rect { x: rect.x + 7., y: y + 3., w: rect.w - 206., h: 22. }, Left, false);
        let reason = d.and_then(|d| d.reason.as_deref()).map(|reason| reason_label(reason, zh)).unwrap_or("");
        let detail = if bids.is_empty() {
            reason.to_owned()
        } else if reason.is_empty() {
            bids
        } else {
            format!("{bids}; {reason}")
        };
        ui.draw_text(canvas, "hoi_16mbs", &detail, Rect { x: rect.x + 7., y: y + 25., w: rect.w - 206., h: 22. }, Left, false);
        if let Some(d) = d {
            button(
                ui,
                canvas,
                format!("peace_demand_{}_{}_{}_{}", p.defeated, s.index, d.recipient, d.action as u8),
                if zh { "要求" } else { "Demand" },
                Rect { x: rect.x + rect.w - 190., y: y + 8., w: 88., h: 32. },
                d.reason.is_none(),
            );
        }
        if d.is_none()
            || s.demands
                .first()
                .is_some_and(|first| d.is_some_and(|current| current.recipient == first.recipient && current.action == first.action))
        {
            button(
                ui,
                canvas,
                format!("peace_withdraw_{}_{}", p.defeated, s.index),
                if zh { "撤回" } else { "Withdraw" },
                Rect { x: rect.x + rect.w - 96., y: y + 8., w: 88., h: 32. },
                s.can_withdraw,
            );
        }
    }
    ui.draw_text(
        canvas,
        "hoi_16mbs",
        &format!("{}–{} / {}", if rows.is_empty() { 0 } else { first + 1 }, (first + count).min(rows.len()), rows.len()),
        Rect { x: panel.x + 16., y: panel.y + h - 72., w: w - 32., h: 22. },
        Centre,
        false,
    );
    for (offset, key, label, enabled) in [
        (0., "submit", if zh { "提交回合" } else { "Submit turn" }, p.submit_reason.is_none()),
        (160., "skip", if zh { "跳過回合" } else { "Skip turn" }, p.submit_reason.is_none() && !p.states.iter().any(|s| s.can_withdraw)),
        (320., "done", if zh { "結束參與" } else { "Finish participation" }, p.done_reason.is_none()),
    ] {
        button(
            ui,
            canvas,
            format!("peace_{key}_{}", p.defeated),
            label,
            Rect { x: panel.x + 16. + offset, y: panel.y + h - 46., w: 152., h: 32. },
            enabled,
        );
    }
}

#[cfg(test)]
#[path = "peace_ui_unit_tests.rs"]
mod tests;
