//! Playthrough statistics dialog opened from the in-game pause menu.

use super::ui_helpers::{fill_rect, m3_button, m3_panel_frame};
use crate::assets::{
    gui::TextAlign,
    image::Image,
    ui::{Rect, Ui},
};
use crate::game_data::GameData;
use crate::render::Snapshot;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatRow {
    pub label: String,
    pub value: String,
}

pub struct PlaythroughStats {
    pub country_name: String,
    pub date_text: String,
    pub rows: Vec<StatRow>,
}

pub fn collect(snap: &Snapshot, data: &GameData, ui: &Ui, player: u16, date: (u32, u32, u32)) -> PlaythroughStats {
    let p = player as usize;
    let tag = data.countries.get(p).map_or("?", |c| c.tag.as_str());
    let country_name = ui.loc.resolve(tag);
    let date_text = format!("{}-{:02}-{:02}", date.0, date.1, date.2);

    let mut controlled_provinces = 0usize;
    for &owner in &snap.controller {
        if owner == player {
            controlled_provinces += 1;
        }
    }
    let mut controlled_states = 0usize;
    let mut dockyards = 0i32;
    for s in &data.states {
        let capital = s.victory_points.iter().max_by_key(|v| v.1).map(|v| v.0).or(s.provinces.first().copied());
        if capital.and_then(|prov| snap.controller.get(prov as usize)).is_some_and(|&c| c == player) {
            controlled_states += 1;
            dockyards += s.dockyards;
        }
    }
    let (civ, mil) = snap.factories.get(p).copied().unwrap_or((0, 0));
    let population = snap.country_population.get(p).copied().unwrap_or(0);
    let manpower = snap.manpower.get(p).copied().unwrap_or(0);
    let divisions = snap.divisions.get(p).copied().unwrap_or(0);
    let ships = snap.ships.get(p).copied().unwrap_or(0);
    let subs = snap.submarines.get(p).copied().unwrap_or(0);
    let fighters = snap.fighters.get(p).copied().unwrap_or(0);
    let cas = snap.cas.get(p).copied().unwrap_or(0);
    let researched = snap.researched.get(p).map_or(0, |v| v.iter().filter(|&&b| b).count());
    let total_techs = snap.researched.get(p).map_or(0, Vec::len);
    let completed_focuses = snap.focus_done.get(p).map_or(0, |v| v.iter().filter(|&&b| b).count());
    let wars = snap.wars.get(p).copied().unwrap_or(0);
    let pp = snap.political_power.get(p).copied().unwrap_or(0) / 100;
    let cp = snap.command_power.get(p).copied().unwrap_or(0) / 100;
    let convoys = snap.convoys.get(p).copied().unwrap_or(0);
    let fuel = snap.fuel.get(p).copied().unwrap_or(0);
    let stability = snap.stability.get(p).copied().unwrap_or(500) / 10;
    let war_support = snap.war_support.get(p).copied().unwrap_or(500) / 10;

    let rows = vec![
        StatRow { label: ui.loc.text("M3_STATS_STATES_PROVINCES"), value: format!("{controlled_states} / {controlled_provinces}") },
        StatRow { label: ui.loc.text("M3_STATS_FACTORIES"), value: format!("{civ} / {mil} / {dockyards}") },
        StatRow {
            label: ui.loc.text("M3_STATS_POPULATION"),
            value: format!("{} / {}", super::format_amount(population as f64), super::format_amount(manpower as f64)),
        },
        StatRow { label: ui.loc.text("M3_STATS_DIVISIONS"), value: divisions.to_string() },
        StatRow { label: ui.loc.text("M3_STATS_SHIPS"), value: format!("{ships} / {subs}") },
        StatRow { label: ui.loc.text("M3_STATS_PLANES"), value: format!("{fighters} / {cas}") },
        StatRow { label: ui.loc.text("M3_STATS_TECHS"), value: format!("{researched} / {total_techs}") },
        StatRow { label: ui.loc.text("M3_STATS_FOCUSES"), value: completed_focuses.to_string() },
        StatRow { label: ui.loc.text("M3_STATS_STABILITY"), value: format!("{stability}% / {war_support}%") },
        StatRow { label: ui.loc.text("M3_STATS_POWER"), value: format!("{pp} / {cp}") },
        StatRow { label: ui.loc.text("M3_STATS_CONVOYS"), value: format!("{convoys} / {}", super::format_amount(fuel as f64)) },
        StatRow { label: ui.loc.text("M3_STATS_WARS"), value: format!("{wars} / {:.0}%", snap.tension as f64 / 10.0) },
    ];
    PlaythroughStats { country_name, date_text, rows }
}

pub fn draw(ui: &mut Ui, canvas: &mut Image, stats: &PlaythroughStats) {
    ui.clear_controls();
    let w = (canvas.width as f32 - 80.0).clamp(520.0, 780.0);
    let h = (canvas.height as f32 - 80.0).clamp(420.0, 540.0);
    let area = Rect { x: ((canvas.width as f32 - w) * 0.5).max(0.0), y: ((canvas.height as f32 - h) * 0.5).max(0.0), w, h };

    let title = format!("{} — {} ({})", ui.loc.text("M3_PLAYTHROUGH_STATS"), stats.country_name, stats.date_text);
    m3_panel_frame(ui, canvas, "playthrough_stats_window", &title, area);

    let col_w = (area.w - 60.0) * 0.5;
    for (idx, row) in stats.rows.iter().enumerate() {
        let col = idx % 2;
        let line = idx / 2;
        let card = Rect { x: area.x + 24.0 + col as f32 * (col_w + 12.0), y: area.y + 68.0 + line as f32 * 64.0, w: col_w, h: 52.0 };
        fill_rect(canvas, card, [53, 50, 42, 255]);
        ui.draw_text(
            canvas,
            "hoi_16mbs",
            &row.label,
            Rect { x: card.x + 12.0, y: card.y + 6.0, w: card.w - 24.0, h: 20.0 },
            TextAlign::Left,
            false,
        );
        ui.draw_text(
            canvas,
            "hoi_16mbs",
            &row.value,
            Rect { x: card.x + 12.0, y: card.y + 26.0, w: card.w - 24.0, h: 22.0 },
            TextAlign::Left,
            false,
        );
    }

    let close_label = ui.loc.text("ENGINE_CLOSE");
    m3_button(
        ui,
        canvas,
        "playthrough_stats_close",
        &close_label,
        Rect { x: area.x + area.w - 136.0, y: area.y + area.h - 52.0, w: 112.0, h: 34.0 },
        true,
        true,
    );
}
