//! Functional music catalog, transport and source/error status. No fake tracks.
use super::audio_engine::Controller;
use crate::assets::{
    gui::TextAlign,
    image::Image,
    ui::{Hit, Rect, Ui},
};

fn button(ui: &mut Ui, canvas: &mut Image, id: &str, text: &str, rect: Rect) {
    ui.draw_surface_sprite(canvas, "GFX_standard_button_142", 1, rect);
    ui.draw_text(canvas, "hoi_16mbs", text, rect, TextAlign::Centre, false);
    ui.hits.push(Hit { name: id.into(), rect });
    ui.sound_bindings.insert(id.into(), (Some("click_default".into()), Some("ui_menu_over".into())));
}
pub fn draw(ui: &mut Ui, canvas: &mut Image, audio: &Controller, launcher: bool) {
    if !audio.open {
        if launcher {
            button(ui, canvas, "audio_open", "音樂", Rect { x: canvas.width as f32 - 110.0, y: 90.0, w: 100.0, h: 28.0 });
        }
        return;
    }
    ui.clear_controls();
    let x = ((canvas.width as f32 - 760.0) / 2.0).max(0.0);
    let y = ((canvas.height as f32 - 600.0) / 2.0).max(0.0);
    let panel = Rect { x, y, w: 760.0, h: 600.0 };
    ui.draw_surface_sprite(canvas, "GFX_tiled_bg", 1, panel);
    let text = |ui: &mut Ui, canvas: &mut Image, label: &str, row: f32| {
        ui.draw_text(canvas, "hoi_16mbs", label, Rect { x: x + 12.0, y: y + row, w: 736.0, h: 24.0 }, TextAlign::Left, false)
    };
    text(ui, canvas, &audio.snapshot.status, 12.0);
    text(
        ui,
        canvas,
        &format!(
            "{}  {:.0}s / {:.0}s",
            audio.snapshot.current.as_deref().unwrap_or("尚無曲目"),
            audio.snapshot.elapsed,
            audio.snapshot.duration
        ),
        40.0,
    );
    for (id, label, i) in [
        ("audio_previous", "上一首", 0),
        ("audio_pause", if audio.snapshot.paused { "播放" } else { "暫停" }, 1),
        ("audio_next", "下一首", 2),
        ("audio_all_stations", "全部電台", 3),
        ("audio_close", "關閉", 4),
    ] {
        button(ui, canvas, id, label, Rect { x: x + 12.0 + i as f32 * 144.0, y: y + 72.0, w: 136.0, h: 28.0 });
    }
    let stations: std::collections::BTreeSet<_> = audio.snapshot.tracks.iter().map(|(_, s)| s).collect();
    let station_page = audio.station_page.min(stations.len().div_ceil(5).max(1) - 1);
    for (i, station) in stations.into_iter().enumerate().skip(station_page * 5).take(5) {
        button(
            ui,
            canvas,
            &format!("audio_station_{i}"),
            station,
            Rect { x: x + 12.0 + (i - station_page * 5) as f32 * 120.0, y: y + 110.0, w: 112.0, h: 28.0 },
        );
    }
    button(ui, canvas, "audio_station_previous", "<", Rect { x: x + 620.0, y: y + 110.0, w: 55.0, h: 28.0 });
    button(ui, canvas, "audio_station_next", ">", Rect { x: x + 685.0, y: y + 110.0, w: 55.0, h: 28.0 });
    let pages = audio.snapshot.tracks.len().div_ceil(9).max(1);
    let page = audio.page.min(pages - 1);
    for (i, (id, station)) in audio.snapshot.tracks.iter().enumerate().skip(page * 9).take(9) {
        button(
            ui,
            canvas,
            &format!("audio_track_{i}"),
            &format!("{id}  [{station}]"),
            Rect { x: x + 12.0, y: y + 148.0 + (i - page * 9) as f32 * 32.0, w: 736.0, h: 28.0 },
        );
    }
    button(ui, canvas, "audio_page_previous", "上一頁", Rect { x: x + 12.0, y: y + 445.0, w: 130.0, h: 28.0 });
    button(ui, canvas, "audio_page_next", "下一頁", Rect { x: x + 155.0, y: y + 445.0, w: 130.0, h: 28.0 });
    text(ui, canvas, &format!("第 {}/{} 頁 · 主音量 / 音效 / 音樂請在設定音訊頁調整", page + 1, pages), 483.0);
    if let Some(error) = audio.snapshot.errors.last() {
        text(ui, canvas, error, 513.0);
    }
    text(ui, canvas, &audio.snapshot.source, 550.0);
}

#[cfg(test)]
#[path = "audio_ui_caption_role_tests.rs"]
mod caption_role_tests;
