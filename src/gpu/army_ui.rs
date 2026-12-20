//! The army view (`countryarmyview.gui`): the player's division count and
//! total battalions by template. Filters, per-battalion-type breakdowns and
//! army modifiers are not modelled.

use crate::render::Snapshot;

/// The panel's window name.
pub const PANEL: &str = "countryarmyview";

/// Elements for what the engine does not have: filters, special forces caps,
/// the per-type grids and the naval screens it links to.
const HIDDEN: &[&str] = &[
    "naval_hq_open",
    "destroyed_ships_open",
    "details_open",
    "filter_title",
    "filter",
    "temp_editbox_bg",
    "special_forces_icon",
    "special_forces_cap",
    "modifiers_grid",
    "sub_units_grid",
    "army_sort_name",
    "army_sort_theatre",
    "army_sort_type",
    "army_sort_group",
    "navy_sort_type",
    "navy_sort_name",
    "navy_sort_size",
    "air_sort_type",
    "air_sort_name",
    "air_sort_size",
    "air_sort_base",
    "air_sort_region",
    "navy_sort_region",
];

/// The containers `draw_armies` and `draw_tactics` place their rows by.
pub fn prepare(ui: &mut Ui) {
    ui.clickable.insert("army_content".into());
    ui.clickable.insert("tactics_area".into());
}

pub fn hide_unsupported(ui: &mut Ui) {
    for name in HIDDEN {
        ui.hidden.insert((*name).into());
    }
}

/// The army's headline numbers.
pub struct Army {
    pub title: String,
    pub unit_count: String,
    pub battalion_count: String,
}

/// Division and battalion totals for the player, from its templates.
pub fn build(ui: &Ui, snap: &Snapshot, player: u16, country: &str) -> Army {
    let templates = snap.templates.get(player as usize).map(Vec::as_slice).unwrap_or(&[]);
    let units: Vec<&SnapshotUnit> = snap.units.iter().filter(|u| u.owner == player).collect();
    let battalions: i64 = units
        .iter()
        .map(|u| {
            templates
                .iter()
                .find(|t| t.id == u32::from(u.template_id))
                .map(|t| {
                    t.infantry_battalions as i64
                        + t.cavalry_battalions as i64
                        + t.artillery_battalions as i64
                        + t.tank_battalions as i64
                        + t.motorized_battalions as i64
                })
                .unwrap_or(0)
        })
        .sum();
    Army {
        title: ui.loc.template("ENGINE_ARMY_TITLE", &[("COUNTRY", country)]),
        unit_count: ui.loc.template("ENGINE_ARMY_UNITS", &[("COUNT", &units.len().to_string())]),
        battalion_count: ui.loc.template("ENGINE_ARMY_BATTALIONS", &[("COUNT", &battalions.to_string())]),
    }
}

/// The panel's texts, set before its window is drawn.
pub fn set_summary(ui: &mut Ui, a: &Army) {
    ui.text_overrides.insert("army_title".into(), a.title.clone());
    ui.text_overrides.insert("unit_count".into(), a.unit_count.clone());
    ui.text_overrides.insert("battalion_count".into(), a.battalion_count.clone());
}

use crate::assets::ui::Ui;
type SnapshotUnit = crate::render::Unit;

use crate::assets::gui::TextAlign;
use crate::assets::image::Image;
use crate::assets::ui::Rect;
use crate::view::army::{ArmyPanelView, ArmyPlanView, BattlePhaseView, BattleTacticView, CommanderAssignment, CommanderSkills};

/// One of the player's armies, as the panel shows it.
#[derive(Clone)]
pub struct ArmyRow {
    pub id: u32,
    pub name: String,
    pub general: String,
    pub division_count_label: String,
    /// What its plan is doing, or why there is none.
    pub plan: String,
    pub executing: bool,
    pub exercising: bool,
    /// The army group it belongs to, if any.
    pub group: String,
}

/// One of the player's army groups, as the panel shows it.
#[derive(Clone)]
pub struct GroupRow {
    pub id: u32,
    pub name: String,
    pub marshal: String,
    /// Membership label, including the vanilla armies cap when one applies.
    pub armies_label: String,
}

/// The armies, army groups and the commanders that can lead them.
#[derive(Clone)]
pub struct Armies {
    pub rows: Vec<ArmyRow>,
    /// The player's army groups.
    pub groups: Vec<GroupRow>,
    /// (character index, name, skill line) of the country's own commanders.
    pub generals: Vec<(u32, String, String)>,
    /// The field marshals among them, for the group-marshal picker.
    pub marshals: Vec<(u32, String, String)>,
    /// Localised battle count and the first three current tactic rows.
    pub tactics: Tactics,
}

#[derive(Clone)]
pub struct Tactics {
    count_label: String,
    rows: Vec<String>,
}

/// Localise and lay out the core query without accessing simulation state.
pub fn build_armies(ui: &Ui, view: &ArmyPanelView) -> Armies {
    let loc = &ui.loc;
    let rows =
        view.armies
            .iter()
            .map(|a| {
                let mut general = a.general_name_key.as_deref().map(|key| loc.resolve(key)).unwrap_or_else(|| "（無將領）".to_owned());
                general.push_str(&health_suffix(loc, a.commander_health.as_ref()));
                let plan = match &a.plan {
                    Some(ArmyPlanView::Front { enemy: Some(enemy) }) => {
                        let id = enemy.id;
                        let name = enemy.name_key.as_deref().map_or_else(|| format!("國家{id}"), |key| loc.resolve(key));
                        format!("邊境計畫 → {}", name)
                    }
                    Some(ArmyPlanView::Front { enemy: None }) => "邊境計畫（未指定敵人）".to_owned(),
                    Some(ArmyPlanView::Move) => "移動計畫".to_owned(),
                    None => "無計畫".to_owned(),
                };
                let divisions = a.divisions;
                let division_count_label = match a.division_capacity {
                    Some(capacity) => loc
                        .template("ENGINE_ARMY_UNITS_CAPACITY", &[("COUNT", &divisions.to_string()), ("CAPACITY", &capacity.to_string())]),
                    None => loc.template("ENGINE_ARMY_UNITS", &[("COUNT", &divisions.to_string())]),
                };
                ArmyRow {
                    id: a.id,
                    name: a.name.clone(),
                    general,
                    division_count_label,
                    plan,
                    executing: a.executing,
                    exercising: a.exercising,
                    group: a.group_name.clone().unwrap_or_else(|| "未編入集團軍".to_owned()),
                }
            })
            .collect();
    let groups = view
        .groups
        .iter()
        .map(|g| {
            let mut marshal = g.marshal_name_key.as_deref().map(|key| loc.resolve(key)).unwrap_or_else(|| "（無元帥）".to_owned());
            marshal.push_str(&health_suffix(loc, g.commander_health.as_ref()));
            let armies_label = match g.army_capacity {
                Some(capacity) => format!("軍團 {}/{}", g.armies, capacity),
                None => format!("軍團 {}", g.armies),
            };
            GroupRow { id: g.id, name: g.name.clone(), marshal, armies_label }
        })
        .collect();
    // The query supplies the country's recruited commanders and assignments.
    let skill_line = |l: &CommanderSkills| format!("攻{} 防{} 計{} 勤{}", l.attack, l.defense, l.planning, l.logistics);
    let generals = view
        .commanders
        .iter()
        .map(|c| {
            let rank = if c.field_marshal { "元帥" } else { "將軍" };
            let assignment = match &c.assignment {
                Some(CommanderAssignment::Army(name)) => format!(" · 指揮{}", name),
                Some(CommanderAssignment::Group(name)) => format!(" · 統轄{}", name),
                None => String::new(),
            };
            (
                c.id,
                loc.resolve(&c.name_key),
                format!(
                    "{rank} · {skill}{assignment}{health}",
                    skill = skill_line(&c.skills),
                    health = health_suffix(loc, c.health.as_ref())
                ),
            )
        })
        .collect();
    let marshals = view
        .commanders
        .iter()
        .filter(|c| c.field_marshal)
        .map(|c| (c.id, loc.resolve(&c.name_key), format!("{}{}", skill_line(&c.skills), health_suffix(loc, c.health.as_ref()))))
        .collect();
    Armies { rows, groups, generals, marshals, tactics: build_tactics(ui, &view.tactics) }
}

/// The armies section of the panel, drawn over its lower half: a row per
/// army with its buttons, the army-group section on the right, and the
/// commander / group / marshal pickers when one is open.
pub fn draw_armies(
    ui: &mut Ui,
    canvas: &mut Image,
    a: &Armies,
    picking_general: Option<u32>,
    picking_group: Option<u32>,
    picking_marshal: Option<u32>,
    scroll: usize,
    general_scroll: usize,
    other_picker_scroll: usize,
    group_list_scroll: usize,
) {
    // The drawer's content area; the pickers open to its left, beside the map.
    let content = super::ui_helpers::layout_of(ui, "army_content");
    ui.clickable.remove("army_content");
    let Some(content) = content else { return };
    let (x, top) = (content.x, content.y);
    let picker_x = (x - 16.0 - 8.0 - 440.0).max(0.0);
    let picker_w = 430.0;
    let col = (content.w - 8.0) / 3.0;
    let at = |c: usize| x + c as f32 * (col + 4.0);
    // The armies: heading and paging, the two create buttons, then one card per army (four rows of three
    // buttons); the army groups follow under them.
    let card = 124.0;
    let group_area = 118.0;
    let avail = canvas.height as f32 - top - 36.0 - 56.0 - group_area;
    let army_page_size = aoww_types::cast::f32_to_usize((avail / card).floor().max(1.0));
    let mut y = top;
    heading(ui, canvas, "軍團", x, y);
    if a.rows.len() > army_page_size {
        button(ui, canvas, "army_list_prev".into(), "上移", Rect { x: x + content.w - 150.0, y, w: 72.0, h: 20.0 });
        button(ui, canvas, "army_list_next".into(), "下移", Rect { x: x + content.w - 74.0, y, w: 72.0, h: 20.0 });
    }
    y += 26.0;
    let english = ui.loc.language.contains("english");
    button(ui, canvas, "army_new".into(), if english { "New army" } else { "新建軍團" }, Rect { x, y, w: col, h: 24.0 });
    button(ui, canvas, "army_medal_award".into(), if english { "Award medal" } else { "授予勳章" }, Rect { x: at(1), y, w: col, h: 24.0 });
    let abilities = ui.loc.text("ENGINE_ABILITIES_TITLE");
    button(ui, canvas, "army_abilities_open".into(), &abilities, Rect { x: at(2), y, w: col, h: 24.0 });
    y += 30.0;
    for row in a.rows.iter().skip(scroll).take(army_page_size) {
        let line = format!("{}：{} · {} · {} · {}", row.name, row.general, row.division_count_label, row.plan, row.group);
        heading(ui, canvas, &line, x, y);
        let by = y + 20.0;
        let exec = if row.executing { "暫停" } else { "執行" };
        let exercise = if row.exercising { "停止操練" } else { "開始操練" };
        let rename = ui.loc.text("ENGINE_NAME_RENAME");
        let buttons: [(String, &str); 11] = [
            (format!("army_general_{}", row.id), "任命將領"),
            (format!("army_front_{}", row.id), "邊境計畫（點地圖）"),
            (format!("army_move_{}", row.id), "移動計畫（點地圖）"),
            (format!("army_exec_{}", row.id), exec),
            (format!("army_exercise_{}", row.id), exercise),
            (format!("army_add_{}", row.id), "加入選中師"),
            (format!("army_remove_{}", row.id), "移出選中師"),
            (format!("army_group_{}", row.id), "編入集團軍"),
            (format!("army_ungroup_{}", row.id), "脫離集團軍"),
            (format!("army_rename_{}", row.id), &rename),
            (format!("army_disband_{}", row.id), "解散"),
        ];
        for (i, (name, label)) in buttons.into_iter().enumerate() {
            button(ui, canvas, name, label, Rect { x: at(i % 3), y: by + (i / 3) as f32 * 24.0, w: col, h: 22.0 });
        }
        y += card;
    }
    if a.rows.is_empty() {
        heading(ui, canvas, "（還沒有軍團：選中若干師後點上面的按鈕）", x, y);
        y += 24.0;
    }
    // The army-group section, under the armies.
    let mut gy = y + 6.0;
    heading(ui, canvas, "集團軍", x, gy);
    let group_page_size = 2usize;
    if a.groups.len() > group_page_size {
        button(ui, canvas, "group_list_prev".into(), "上移", Rect { x: x + content.w - 150.0, y: gy, w: 72.0, h: 20.0 });
        button(ui, canvas, "group_list_next".into(), "下移", Rect { x: x + content.w - 74.0, y: gy, w: 72.0, h: 20.0 });
    }
    gy += 26.0;
    button(ui, canvas, "group_new".into(), "新建集團軍", Rect { x, y: gy, w: col, h: 24.0 });
    gy += 30.0;
    for group in a.groups.iter().skip(group_list_scroll).take(group_page_size) {
        heading(ui, canvas, &format!("{}：{} · {}", group.name, group.marshal, group.armies_label), x, gy);
        let by = gy + 20.0;
        let rename = ui.loc.text("ENGINE_NAME_RENAME");
        button(ui, canvas, format!("group_marshal_{}", group.id), "任命元帥", Rect { x: at(0), y: by, w: col, h: 22.0 });
        button(ui, canvas, format!("group_clear_marshal_{}", group.id), "解除元帥", Rect { x: at(1), y: by, w: col, h: 22.0 });
        button(ui, canvas, format!("group_rename_{}", group.id), &rename, Rect { x: at(2), y: by, w: col / 2.0 - 2.0, h: 22.0 });
        button(
            ui,
            canvas,
            format!("group_disband_{}", group.id),
            "解散",
            Rect { x: at(2) + col / 2.0 + 2.0, y: by, w: col / 2.0 - 2.0, h: 22.0 },
        );
        gy += 50.0;
    }
    if a.groups.is_empty() {
        heading(ui, canvas, "（還沒有集團軍）", x, gy);
    }
    // The commander picker, when one is open.
    if let Some(army_id) = picking_general {
        let mut py = canvas.height as f32 - 40.0 - 22.0 * (a.generals.len().min(12) + 1) as f32;
        heading(ui, canvas, "選擇將領（點選任命）", picker_x, py - 22.0);
        if a.generals.len() > 12 {
            button(
                ui,
                canvas,
                "army_picker_prev".into(),
                "上一頁",
                Rect { x: picker_x + picker_w - 150.0, y: py - 24.0, w: 72.0, h: 20.0 },
            );
            button(ui, canvas, "army_picker_next".into(), "下一頁", Rect { x: picker_x + picker_w - 74.0, y: py - 24.0, w: 72.0, h: 20.0 });
        }
        button(ui, canvas, format!("army_clear_general_{army_id}"), "解除將領任命", Rect { x: picker_x, y: py, w: picker_w, h: 20.0 });
        py += 22.0;
        for (ci, name, skills) in a.generals.iter().skip(general_scroll).take(12) {
            if py > canvas.height as f32 - 30.0 {
                break;
            }
            let label = format!("{name} — {skills}");
            button(
                ui,
                canvas,
                format!("army_pick_general_{army_id}_{ci}"),
                &label,
                Rect { x: picker_x, y: py, w: picker_w - 64.0, h: 20.0 },
            );
            button(
                ui,
                canvas,
                format!("army_promote_leader_{ci}"),
                if english { "Promote" } else { "晉升" },
                Rect { x: picker_x + picker_w - 60.0, y: py, w: 60.0, h: 20.0 },
            );
            py += 22.0;
        }
    }
    // The group picker, when an army is being assigned to an army group.
    if let Some(army_id) = picking_group {
        let shown = a.groups.len().min(8);
        let mut py = canvas.height as f32 - 40.0 - 22.0 * (shown + 1) as f32;
        heading(ui, canvas, "選擇集團軍（點選編入）", picker_x, py - 22.0);
        if a.groups.len() > 8 {
            button(
                ui,
                canvas,
                "group_picker_prev".into(),
                "上一頁",
                Rect { x: picker_x + picker_w - 150.0, y: py - 24.0, w: 72.0, h: 20.0 },
            );
            button(
                ui,
                canvas,
                "group_picker_next".into(),
                "下一頁",
                Rect { x: picker_x + picker_w - 74.0, y: py - 24.0, w: 72.0, h: 20.0 },
            );
        }
        button(ui, canvas, format!("army_ungroup_{army_id}"), "脫離集團軍", Rect { x: picker_x, y: py, w: picker_w, h: 20.0 });
        py += 22.0;
        for group in a.groups.iter().skip(other_picker_scroll).take(8) {
            if py > canvas.height as f32 - 30.0 {
                break;
            }
            let label = format!("{} — {}（{}）", group.name, group.marshal, group.armies_label);
            button(
                ui,
                canvas,
                format!("army_pick_group_{army_id}_{}", group.id),
                &label,
                Rect { x: picker_x, y: py, w: picker_w, h: 20.0 },
            );
            py += 22.0;
        }
    }
    // The field-marshal picker, when a group is being given a commander.
    if let Some(group_id) = picking_marshal {
        let shown = a.marshals.len().min(8);
        let mut py = canvas.height as f32 - 40.0 - 22.0 * (shown + 1) as f32;
        heading(ui, canvas, "選擇元帥（點選任命）", picker_x, py - 22.0);
        if a.marshals.len() > 8 {
            button(
                ui,
                canvas,
                "marshal_picker_prev".into(),
                "上一頁",
                Rect { x: picker_x + picker_w - 150.0, y: py - 24.0, w: 72.0, h: 20.0 },
            );
            button(
                ui,
                canvas,
                "marshal_picker_next".into(),
                "下一頁",
                Rect { x: picker_x + picker_w - 74.0, y: py - 24.0, w: 72.0, h: 20.0 },
            );
        }
        button(ui, canvas, format!("group_clear_marshal_{group_id}"), "解除元帥任命", Rect { x: picker_x, y: py, w: picker_w, h: 20.0 });
        py += 22.0;
        for (ci, name, skills) in a.marshals.iter().skip(other_picker_scroll).take(8) {
            if py > canvas.height as f32 - 30.0 {
                break;
            }
            let label = format!("{name} — {skills}");
            button(ui, canvas, format!("group_pick_marshal_{group_id}_{ci}"), &label, Rect { x: picker_x, y: py, w: picker_w, h: 20.0 });
            py += 22.0;
        }
    }
}

fn heading(ui: &mut Ui, canvas: &mut Image, text: &str, x: f32, y: f32) {
    ui.draw_text(canvas, "hoi_18mbs", text, Rect { x, y, w: 1000.0, h: 20.0 }, TextAlign::Left, false);
}

fn button(ui: &mut Ui, canvas: &mut Image, name: String, label: &str, r: Rect) {
    let hovered = ui.hovered.as_deref() == Some(name.as_str());
    let color = if hovered { [92, 80, 54, 255] } else { [48, 43, 34, 255] };
    for py in aoww_types::cast::f32_to_u32(r.y.max(0.0))..aoww_types::cast::f32_to_u32((r.y + r.h).max(0.0)) {
        for px in aoww_types::cast::f32_to_u32(r.x.max(0.0))..aoww_types::cast::f32_to_u32((r.x + r.w).max(0.0)) {
            if px < canvas.width && py < canvas.height {
                let o = ((py * canvas.width + px) * 4) as usize;
                if let Some(dst) = canvas.rgba.get_mut(o..o + 4) {
                    dst.copy_from_slice(&color);
                }
            }
        }
    }
    ui.draw_text(canvas, "hoi_16mbs", label, r, TextAlign::Centre, false);
    ui.hits.push(crate::assets::ui::Hit { name, rect: r });
}

#[cfg(test)]
#[path = "army_ui_unit_tests.rs"]
mod tests;

/// Localised rows from the same view as the army list and commander pickers.
fn build_tactics(ui: &Ui, tactics: &[BattleTacticView]) -> Tactics {
    let count_label = ui.loc.template("ENGINE_TACTICS_COUNT", &[("COUNT", &tactics.len().to_string())]);
    let rows = tactics
        .iter()
        .take(3)
        .map(|tactic| {
            let province = tactic.province;
            let a = tactic.attacker_tactic_key.as_deref().map(|id| ui.loc.resolve(id)).unwrap_or_else(|| "—".into());
            let d = tactic.defender_tactic_key.as_deref().map(|id| ui.loc.resolve(id)).unwrap_or_else(|| "—".into());
            format!(
                "{province}: {a} / {d} · {}",
                match &tactic.phase {
                    BattlePhaseView::Standard => ui.loc.text("ENGINE_TACTIC_STANDARD"),
                    BattlePhaseView::Named(id) => ui.loc.resolve(id),
                }
            )
        })
        .collect();
    Tactics { count_label, rows }
}

/// Draw the current query's battle count and up to three tactic rows.
pub fn draw_tactics(ui: &mut Ui, canvas: &mut Image, tactics: &Tactics) {
    let area = super::ui_helpers::layout_of(ui, "tactics_area");
    ui.clickable.remove("tactics_area");
    let Some(area) = area else { return };
    heading(ui, canvas, &tactics.count_label, area.x, area.y);
    for (i, row) in tactics.rows.iter().enumerate() {
        heading(ui, canvas, row, area.x, area.y + 26.0 + i as f32 * 22.0);
    }
}

fn health_suffix(loc: &crate::assets::loc::Loc, health: Option<&crate::view::army::LeaderHealthView>) -> String {
    let Some(health) = health.filter(|h| h.sick) else {
        return String::new();
    };
    let duration = health.sick_hours_left.map(|h| h.div_ceil(24).to_string()).unwrap_or_else(|| loc.text("ENGINE_LEADER_NO_EXPIRY"));
    let abilities =
        loc.text(if health.cannot_use_abilities { "ENGINE_LEADER_ABILITIES_BLOCKED" } else { "ENGINE_LEADER_ABILITIES_AVAILABLE" });
    loc.template(
        "ENGINE_LEADER_SICK",
        &[("DAYS", &duration), ("FACTOR", &format!("{:.0}", health.skill_bonus_factor * 100.0)), ("ABILITIES", &abilities)],
    )
}

#[cfg(test)]
#[path = "army_ui_sickness_gui_tests.rs"]
mod sickness_gui_tests;
