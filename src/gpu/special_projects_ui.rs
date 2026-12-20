//! Facility staffing, scientist recruitment and project selection inside the research panel.
use crate::assets::gui::TextAlign;
use crate::assets::image::Image;
use crate::assets::ui::{Hit, Rect, Ui};
use crate::sim::Command;
use crate::sim::CountryId;
use crate::view::special_projects::SpecialProjectPanel;

#[derive(Default)]
pub struct State {
    pub selected: Option<u32>,
    pub scientists: bool,
    pub support: bool,
    pub rewards: bool,
    pub page: usize,
    pub facility_page: usize,
}

fn label(ui: &mut Ui, canvas: &mut Image, text: &str, r: Rect) {
    ui.draw_text(canvas, "hoi_16mbs", text, r, TextAlign::Left, false);
}

fn button(ui: &mut Ui, canvas: &mut Image, id: &str, text: &str, r: Rect, enabled: bool) {
    ui.control_states.insert(id.into(), (r, enabled, crate::automation::plain_text(text)));
    ui.draw_surface_sprite(canvas, "GFX_main_lobby_button", if enabled && ui.hovered.as_deref() == Some(id) { 2 } else { 1 }, r);
    if !enabled {
        super::politics_ui::dim(canvas, r);
    }
    ui.draw_text(canvas, "hoi_16mbs", text, Rect { x: r.x + 5.0, y: r.y + 5.0, w: r.w - 10.0, h: r.h - 7.0 }, TextAlign::Centre, false);
    ui.hits.push(Hit { name: id.into(), rect: r });
}

pub fn draw(ui: &mut Ui, canvas: &mut Image, panel: &SpecialProjectPanel, state: &State, at: Rect) {
    let x = at.x + 12.0;
    let w = (at.w - 24.0).max(1.0);
    let mut y = at.y + 10.0;
    let bottom = canvas.height as f32 - 34.0;
    ui.draw_surface_sprite(canvas, "GFX_tiled_plain_bg", 1, Rect { x: at.x, y: at.y, w: at.w, h: bottom - at.y });
    let chinese = ui.loc.language.contains("chinese");
    for (id, points) in &panel.breakthroughs {
        label(ui, canvas, &format!("{}: {points:.1}", ui.loc.resolve(id)), Rect { x, y, w, h: 23.0 });
        y += 24.0;
    }
    button(
        ui,
        canvas,
        "sp_support_tab",
        if state.support {
            if chinese { "返回設施研究" } else { "Back to facilities" }
        } else {
            if chinese { "陣營科學家援助" } else { "Faction scientist support" }
        },
        Rect { x, y, w: w * 0.5 - 3.0, h: 30.0 },
        true,
    );
    button(
        ui,
        canvas,
        "sp_rewards_tab",
        if state.rewards {
            if chinese { "返回設施研究" } else { "Back to facilities" }
        } else {
            if chinese { "裝備獎勵" } else { "Equipment rewards" }
        },
        Rect { x: x + w * 0.5 + 3.0, y, w: w * 0.5 - 3.0, h: 30.0 },
        true,
    );
    y += 36.0;
    if state.rewards {
        draw_rewards(ui, canvas, panel, state, Rect { x, y, w, h: (bottom - y).max(1.0) }, chinese);
        return;
    }
    if state.support {
        draw_support(ui, canvas, panel, state, Rect { x, y, w, h: (bottom - y).max(1.0) }, chinese);
        return;
    }
    if panel.facilities.is_empty() {
        label(
            ui,
            canvas,
            if chinese {
                "尚無實驗設施。請在建造面板選擇設施並放置到地圖。"
            } else {
                "Build a facility from the construction panel to begin."
            },
            Rect { x, y: y + 12.0, w, h: 40.0 },
        );
        return;
    }
    let Some(selected) = state.selected.and_then(|id| panel.facilities.iter().find(|f| f.id == id)).or_else(|| panel.facilities.first())
    else {
        return;
    };
    if selected.damage > 0.0 {
        label(
            ui,
            canvas,
            &format!(
                "{}: {:.0}%",
                if chinese {
                    "設施受損，研究暫停；請在建造頁安排維修"
                } else {
                    "Research paused; queue repairs in construction"
                },
                selected.damage * 100.0
            ),
            Rect { x, y, w, h: 30.0 },
        );
        y += 34.0;
    }
    let offset = state.facility_page.min(panel.facilities.len().saturating_sub(1));
    for f in panel.facilities.iter().skip(offset).take(2) {
        let text = format!("{} — {}{}", ui.loc.resolve(&f.specialization_id), f.province, if f.id == selected.id { " ◀" } else { "" });
        button(ui, canvas, &format!("sp_fac_{}", f.id), &text, Rect { x, y, w, h: 30.0 }, true);
        y += 34.0;
    }
    button(ui, canvas, "sp_fac_prev", "◀", Rect { x, y, w: 45.0, h: 26.0 }, offset > 0);
    button(ui, canvas, "sp_fac_next", "▶", Rect { x: x + w - 45.0, y, w: 45.0, h: 26.0 }, offset + 2 < panel.facilities.len());
    y += 32.0;
    let scientist = selected.scientist.as_deref().unwrap_or(if chinese { "未指派科學家" } else { "No scientist assigned" });
    label(
        ui,
        canvas,
        &format!(
            "{scientist}  Lv.{}{}",
            selected.scientist_level,
            if selected.injured_days > 0 { format!(" ({}d)", selected.injured_days) } else { String::new() }
        ),
        Rect { x, y, w, h: 24.0 },
    );
    y += 27.0;
    if selected.supporters > 0 {
        label(
            ui,
            canvas,
            &format!(
                "{}: {} (+{:.1}%)",
                if chinese { "援助科學家" } else { "Supporting scientists" },
                selected.supporters,
                selected.support_speed * 100.0
            ),
            Rect { x, y, w, h: 24.0 },
        );
        y += 27.0;
    }
    button(
        ui,
        canvas,
        "sp_scientists",
        if chinese { "指派科學家" } else { "Assign scientist" },
        Rect { x, y, w: w / 2.0 - 4.0, h: 30.0 },
        selected.active_project.is_none(),
    );
    button(
        ui,
        canvas,
        "sp_recruit",
        &format!("{} ({:.0} PP)", if chinese { "招募" } else { "Recruit" }, selected.recruit_cost),
        Rect { x: x + w / 2.0 + 4.0, y, w: w / 2.0 - 4.0, h: 30.0 },
        selected.can_recruit,
    );
    y += 36.0;
    if let Some(project) = &selected.active_project {
        label(
            ui,
            canvas,
            &format!(
                "{}: {:.1}% ({:.1}/{}d)",
                ui.loc.resolve(project),
                selected.progress,
                selected.iteration_days,
                selected.prototype_time
            ),
            Rect { x, y, w, h: 26.0 },
        );
        y += 30.0;
        button(
            ui,
            canvas,
            "sp_cancel",
            if chinese { "暫停計畫（保留進度）" } else { "Stop project (keep progress)" },
            Rect { x, y, w, h: 30.0 },
            true,
        );
        return;
    }
    button(
        ui,
        canvas,
        "sp_projects",
        if chinese { "選擇特殊計畫" } else { "Choose project" },
        Rect { x, y, w: w / 2.0 - 4.0, h: 30.0 },
        true,
    );
    button(
        ui,
        canvas,
        "sp_unassign",
        if chinese { "撤回科學家" } else { "Unassign scientist" },
        Rect { x: x + w / 2.0 + 4.0, y, w: w / 2.0 - 4.0, h: 30.0 },
        selected.scientist.is_some(),
    );
    y += 37.0;
    let count = if state.scientists { selected.candidates.len() } else { selected.projects.len() };
    let rows = aoww_types::cast::f32_to_usize(((bottom - y - 34.0) / 34.0).floor().max(1.0));
    let offset = state.page.min(count.saturating_sub(1));
    if state.scientists {
        for (id, name, level) in selected.candidates.iter().skip(offset).take(rows) {
            button(ui, canvas, &format!("sp_assign_{id}"), &format!("{name} Lv.{level}"), Rect { x, y, w, h: 30.0 }, true);
            y += 34.0;
        }
    } else {
        for p in selected.projects.iter().skip(offset).take(rows) {
            let text = format!(
                "{} — {}",
                ui.loc.resolve(&p.token),
                if p.completed { if chinese { "已完成".into() } else { "Completed".into() } } else { format!("{:.1}%", p.progress) }
            );
            let id = format!("sp_start_{}", p.id);
            let r = Rect { x, y, w, h: 30.0 };
            button(ui, canvas, &id, &text, r, p.blocked.is_none());
            if ui.hovered.as_deref() == Some(id.as_str())
                && let Some(reason) = &p.blocked
            {
                super::draw_tooltip(ui, canvas, r.x, r.y + r.h, reason);
            }
            y += 34.0;
        }
    }
    button(ui, canvas, "sp_prev", "◀", Rect { x, y, w: 45.0, h: 26.0 }, offset > 0);
    button(ui, canvas, "sp_next", "▶", Rect { x: x + w - 45.0, y, w: 45.0, h: 26.0 }, offset + rows < count);
}

fn draw_support(ui: &mut Ui, canvas: &mut Image, panel: &SpecialProjectPanel, state: &State, at: Rect, chinese: bool) {
    let (x, w) = (at.x, at.w);
    let mut y = at.y;
    label(
        ui,
        canvas,
        &format!("{}: +{:.1}%", if chinese { "陣營科技分享" } else { "Faction technology sharing" }, panel.faction_sharing_bonus * 100.0),
        Rect { x, y, w, h: 24.0 },
    );
    y += 28.0;
    let mut entries = Vec::<(String, String, bool)>::new();
    for s in &panel.supporting {
        entries.push((
            format!("sp_support_recall_{}", s.scientist),
            format!("{} → {} · {} · {}", s.name, s.host, ui.loc.resolve(&s.project), if chinese { "召回" } else { "Recall" }),
            true,
        ));
    }
    for f in &panel.support_targets {
        entries.push((String::new(), format!("{} · {} · {}/{}", f.host, ui.loc.resolve(&f.project), f.filled, f.limit), false));
        if f.candidates.is_empty() {
            entries.push((
                String::new(),
                if chinese { "沒有可派遣科學家或援助名額已滿" } else { "No available scientist or support slots" }.into(),
                false,
            ));
        }
        for s in &f.candidates {
            entries.push((
                format!("sp_support_send_{}_{}", s.scientist, f.facility),
                format!("{} Lv.{} · {}", s.name, s.level, if chinese { "派遣" } else { "Send" }),
                true,
            ));
        }
    }
    if entries.is_empty() {
        label(
            ui,
            canvas,
            if chinese {
                "需要盟友正在研究的特殊計畫及對應專業的閒置科學家。"
            } else {
                "Support requires an ally's active project and an idle scientist of its specialization."
            },
            Rect { x, y, w, h: 45.0 },
        );
        return;
    }
    let rows = aoww_types::cast::f32_to_usize(((at.y + at.h - y - 36.0) / 34.0).floor().max(1.0));
    let offset = state.page.min(entries.len().saturating_sub(1));
    for (id, text, enabled) in entries.iter().skip(offset).take(rows) {
        if id.is_empty() {
            label(ui, canvas, text, Rect { x, y, w, h: 30.0 });
        } else {
            button(ui, canvas, id, text, Rect { x, y, w, h: 30.0 }, *enabled);
        }
        y += 34.0;
    }
    button(ui, canvas, "sp_prev", "◀", Rect { x, y, w: 45.0, h: 28.0 }, offset > 0);
    button(ui, canvas, "sp_next", "▶", Rect { x: x + w - 45.0, y, w: 45.0, h: 28.0 }, offset + rows < entries.len());
}

fn draw_rewards(ui: &mut Ui, canvas: &mut Image, panel: &SpecialProjectPanel, state: &State, at: Rect, chinese: bool) {
    if panel.equipment_rewards.is_empty() {
        label(ui, canvas, if chinese { "尚未獲得裝備獎勵。" } else { "No equipment rewards yet." }, Rect { h: 30.0, ..at });
        return;
    }
    let rows = aoww_types::cast::f32_to_usize(((at.h - 34.0) / 100.0).floor().max(1.0));
    let offset = state.page.min(panel.equipment_rewards.len().saturating_sub(1));
    for (row, reward) in panel.equipment_rewards.iter().skip(offset).take(rows).enumerate() {
        let y = at.y + row as f32 * 100.0;
        let title = reward
            .project
            .as_deref()
            .map(|p| ui.loc.resolve(p))
            .unwrap_or_else(|| ui.loc.resolve(if reward.name.is_empty() { &reward.equipment } else { &reward.name }));
        let prefix = if reward.prefix.is_empty() { String::new() } else { format!("{} ", ui.loc.resolve(&reward.prefix)) };
        label(ui, canvas, &format!("{prefix}{title}"), Rect { x: at.x, y, w: at.w, h: 24.0 });
        let mode = if reward.instant {
            if chinese { "立即生效" } else { "Applies immediately" }
        } else {
            if chinese { "建立新型號時生效" } else { "Applies to new variants" }
        };
        label(ui, canvas, &format!("{} · {mode}", ui.loc.resolve(&reward.equipment)), Rect { x: at.x, y: y + 24.0, w: at.w, h: 24.0 });
        let text = reward
            .stats
            .iter()
            .map(|(key, value)| format!("{} {:+.1}%", ui.loc.resolve(key), value * 100.0))
            .collect::<Vec<_>>()
            .join(" · ");
        ui.draw_text(canvas, "hoi_16mbs", &text, Rect { x: at.x, y: y + 48.0, w: at.w, h: 48.0 }, TextAlign::Left, true);
    }
    let y = at.y + rows as f32 * 100.0;
    button(ui, canvas, "sp_prev", "◀", Rect { x: at.x, y, w: 45.0, h: 28.0 }, offset > 0);
    button(ui, canvas, "sp_next", "▶", Rect { x: at.x + at.w - 45.0, y, w: 45.0, h: 28.0 }, offset + rows < panel.equipment_rewards.len());
}

/// Only commands represented by the player's current projection may be emitted.
pub fn click(id: &str, panel: &SpecialProjectPanel, state: &mut State) -> Option<Option<Command>> {
    if id == "sp_support_tab" {
        state.support = !state.support;
        state.rewards = false;
        state.page = 0;
        return Some(None);
    }
    if id == "sp_rewards_tab" {
        state.rewards = !state.rewards;
        state.support = false;
        state.page = 0;
        return Some(None);
    }
    if state.rewards {
        if id == "sp_prev" {
            state.page = state.page.saturating_sub(1);
            return Some(None);
        }
        if id == "sp_next" {
            state.page = state.page.saturating_add(1);
            return Some(None);
        }
        return None;
    }
    if state.support {
        if id == "sp_prev" {
            state.page = state.page.saturating_sub(1);
            return Some(None);
        }
        if id == "sp_next" {
            state.page = state.page.saturating_add(1);
            return Some(None);
        }
        if let Some(scientist) = id.strip_prefix("sp_support_recall_").and_then(|id| id.parse().ok())
            && panel.supporting.iter().any(|s| s.scientist == scientist)
        {
            return Some(Some(Command::Operations(crate::sim::OperationsCommand::SupportScientist {
                owner: CountryId(panel.country),
                scientist,
                facility: None,
            })));
        }
        if let Some((scientist, facility)) = id.strip_prefix("sp_support_send_").and_then(|id| id.split_once('_'))
            && let (Ok(scientist), Ok(facility)) = (scientist.parse::<u32>(), facility.parse::<u32>())
            && panel.support_targets.iter().any(|f| f.facility == facility && f.candidates.iter().any(|s| s.scientist == scientist))
        {
            return Some(Some(Command::Operations(crate::sim::OperationsCommand::SupportScientist {
                owner: CountryId(panel.country),
                scientist,
                facility: Some(facility),
            })));
        }
        return None;
    }
    if let Some(f) = id.strip_prefix("sp_fac_").and_then(|s| s.parse().ok()) {
        if panel.facilities.iter().any(|x| x.id == f) {
            state.selected = Some(f);
            state.page = 0;
            return Some(None);
        }
        return None;
    }
    let f = state.selected.and_then(|id| panel.facilities.iter().find(|f| f.id == id)).or_else(|| panel.facilities.first())?;
    let owner = panel.country;
    Some(match id {
        "sp_fac_prev" => {
            state.facility_page = state.facility_page.saturating_sub(2);
            None
        }
        "sp_fac_next" => {
            state.facility_page = (state.facility_page + 2).min(panel.facilities.len().saturating_sub(1));
            None
        }
        "sp_prev" => {
            state.page = state.page.saturating_sub(1);
            None
        }
        "sp_next" => {
            state.page = state.page.saturating_add(1);
            None
        }
        "sp_scientists" => {
            state.scientists = true;
            state.page = 0;
            None
        }
        "sp_projects" => {
            state.scientists = false;
            state.page = 0;
            None
        }
        "sp_recruit" if f.can_recruit => Some(Command::Operations(crate::sim::OperationsCommand::RecruitScientist {
            owner: CountryId(owner),
            specialization: f.specialization,
        })),
        "sp_unassign" if f.active_project.is_none() => Some(Command::Operations(crate::sim::OperationsCommand::AssignScientist {
            owner: CountryId(owner),
            facility: f.id,
            scientist: None,
        })),
        "sp_cancel" if f.active_project.is_some() => {
            Some(Command::Operations(crate::sim::OperationsCommand::CancelSpecialProject { owner: CountryId(owner), facility: f.id }))
        }
        _ => {
            if let Some(s) = id.strip_prefix("sp_assign_").and_then(|s| s.parse().ok()) {
                if f.active_project.is_some() || !f.candidates.iter().any(|x| x.0 == s) {
                    return None;
                }
                state.scientists = false;
                Some(Command::Operations(crate::sim::OperationsCommand::AssignScientist {
                    owner: CountryId(owner),
                    facility: f.id,
                    scientist: Some(s),
                }))
            } else {
                let p = id.strip_prefix("sp_start_").and_then(|s| s.parse().ok())?;
                if !f.projects.iter().any(|x| x.id == p && x.blocked.is_none()) {
                    return None;
                }
                Some(Command::Operations(crate::sim::OperationsCommand::StartSpecialProject {
                    owner: CountryId(owner),
                    facility: f.id,
                    project: p,
                }))
            }
        }
    })
}
