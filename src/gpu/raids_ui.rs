//! Raid selection and live preparation, using only player-facing semantic projections.
use crate::assets::{
    gui::TextAlign,
    image::Image,
    ui::{Hit, Rect, Ui},
};
use crate::view::raids::{CapturedLeaderRaidTargetView, RaidCandidateView, RaidPanel, RaidTravelView};
use std::collections::HashMap;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Types,
    Targets,
    Units,
    Active,
    History,
    Missiles,
    MissileTargets,
    MissileFlights,
}

pub enum Action {
    Create,
    Launch(u32),
    Cancel(u32),
    MissileCreate { state: Option<u32>, ship: Option<u64>, slot: u32 },
    MissileLoad { launcher: u32, design: u32, amount: u32 },
    MissileUnload { launcher: u32, amount: u32 },
    MissileProduction { equipment: String, factories: u32 },
    MissileLaunch { launcher: u32, target: u32, amount: u32 },
    SamPolicy { mapping: u8, targets: Vec<u8> },
    SamLauncher { launcher: u32, enabled: bool },
}
pub enum Pending {
    Create { target: u32, kind: String, unit: u32 },
    CreateShip { target: u32, ship: u64, kind: String, unit: u32 },
    CreateLeader { target: u32, leader: u32, capture_id: u64, kind: String, unit: u32 },
    Launch(u32),
    Cancel(u32),
    MissileCreate { state: Option<u32>, ship: Option<u64>, slot: u32 },
    MissileLoad { launcher: u32, design: u32, amount: u32, before: u32 },
    MissileUnload { launcher: u32, amount: u32, before: u32 },
    MissileProduction { equipment: String, factories: u32, before: Vec<u32> },
    MissileLaunch { launcher: u32, target: u32, amount: u32, before: Vec<u32> },
    SamPolicy { mapping: u8, targets: Vec<u8> },
    SamLauncher { launcher: u32, enabled: bool },
}

#[derive(Default)]
pub struct RaidsUi {
    pub open: bool,
    pub tab: Tab,
    pub page: usize,
    pub rows: usize,
    pub raid_type: Option<String>,
    pub target: Option<u32>,
    pub selected_leader: Option<(u32, u64)>,
    pub unit: Option<(String, u32, u32)>,
    pub source_ship: Option<u64>,
    pub risk: u8,
    pub picking_map: bool,
    pub dirty: bool,
    pub version: Option<u64>,
    pub panel: RaidPanel,
    pub targets: Vec<u32>,
    pub leader_targets: Vec<CapturedLeaderRaidTargetView>,
    pub candidates: Vec<RaidCandidateView>,
    pub names: HashMap<u32, String>,
    pub create_error: Option<String>,
    pub feedback: String,
    pub pending: Option<Pending>,
}

impl RaidsUi {
    fn name(&self, province: u32) -> String {
        self.names.get(&province).cloned().unwrap_or_else(|| format!("#{province}"))
    }
    pub fn choose_target(&mut self, province: u32) -> bool {
        if !self.leader_targets.is_empty() || !self.targets.contains(&province) {
            return false;
        }
        self.target = Some(province);
        self.selected_leader = None;
        self.unit = None;
        self.source_ship = None;
        self.tab = Tab::Units;
        self.page = 0;
        self.picking_map = false;
        self.dirty = true;
        self.feedback.clear();
        true
    }
    pub fn choose_captured_leader(&mut self, character: u32, capture_id: u64) -> bool {
        let Some(target) = self.leader_targets.iter().find(|t| t.character == character && t.capture_id == capture_id) else {
            return false;
        };
        self.target = Some(target.province);
        self.selected_leader = Some((character, capture_id));
        self.unit = None;
        self.source_ship = None;
        self.tab = Tab::Units;
        self.page = 0;
        self.picking_map = false;
        self.dirty = true;
        self.feedback.clear();
        true
    }
    pub fn observe_pending(&mut self, chinese: bool) {
        let Some(pending) = self.pending.take() else { return };
        let missile = matches!(
            &pending,
            Pending::MissileCreate { .. }
                | Pending::MissileLoad { .. }
                | Pending::MissileUnload { .. }
                | Pending::MissileProduction { .. }
                | Pending::MissileLaunch { .. }
                | Pending::SamPolicy { .. }
                | Pending::SamLauncher { .. }
        );
        let applied = match pending {
            Pending::SamPolicy { mapping, targets } => self.panel.sam_policy == (mapping, targets),
            Pending::SamLauncher { launcher, enabled } => {
                self.panel.missile_launchers.iter().any(|l| l.id == launcher && l.sam_enabled == enabled)
            }
            Pending::MissileCreate { state, ship, slot } => {
                self.panel.missile_launchers.iter().any(|l| l.state == state && l.ship == ship && l.slot == slot)
            }
            Pending::MissileLoad { launcher, design, amount, before } => self
                .panel
                .missile_launchers
                .iter()
                .any(|l| l.id == launcher && l.design == Some(design) && before.checked_add(amount) == Some(l.count)),
            Pending::MissileUnload { launcher, amount, before } => {
                self.panel.missile_launchers.iter().any(|l| l.id == launcher && before.checked_sub(amount) == Some(l.count))
            }
            Pending::MissileProduction { equipment, factories, before } => self
                .panel
                .missile_production
                .iter()
                .any(|l| !before.contains(&l.id) && l.equipment == equipment && l.factories == factories),
            Pending::MissileLaunch { launcher, target, amount, before } => self
                .panel
                .missile_flights
                .iter()
                .chain(&self.panel.missile_results)
                .any(|s| !before.contains(&s.id) && s.launcher == launcher && s.target == target && s.amount == amount),
            Pending::Create { target, kind, unit } => self.panel.active.iter().any(|r| {
                r.target == target && r.target_leader.is_none() && r.source_ship.is_none() && r.unit_kind == kind && r.unit == unit
            }),
            Pending::CreateShip { target, ship, kind, unit } => self.panel.active.iter().any(|r| {
                r.target == target && r.target_leader.is_none() && r.source_ship == Some(ship) && r.unit_kind == kind && r.unit == unit
            }),
            Pending::CreateLeader { target, leader, capture_id, kind, unit } => self.panel.active.iter().any(|r| {
                r.target == target
                    && r.target_leader == Some(leader)
                    && r.target_capture == Some(capture_id)
                    && r.unit_kind == kind
                    && r.unit == unit
            }),
            Pending::Launch(id) => {
                self.panel.active.iter().any(|r| r.id == id && r.launched) || self.panel.history.iter().any(|r| r.id == id)
            }
            Pending::Cancel(id) => !self.panel.active.iter().any(|r| r.id == id),
        };
        self.feedback = match (applied, chinese) {
            (true, true) => "命令已執行",
            (false, true) => "狀態已改變，命令未執行，請重新選擇",
            (true, false) => "Order applied",
            (false, false) => "State changed; order was not applied. Select again.",
        }
        .into();
        if applied {
            self.tab = if missile { Tab::Missiles } else { Tab::Active };
            self.page = 0;
            self.unit = None;
            self.source_ship = None;
        }
    }
    fn count(&self) -> usize {
        match self.tab {
            Tab::Types => self.panel.types.len(),
            Tab::Targets => self.targets.len() + self.leader_targets.len(),
            Tab::Units => self.candidates.len(),
            Tab::Active => self.panel.active.len() + self.panel.nuclear_strikes.len(),
            Tab::History => self.panel.history.len() + self.panel.nuclear_history.len(),
            Tab::Missiles => {
                self.panel.missile_models.len()
                    + self.panel.missile_production.len()
                    + self.panel.missile_orders.len()
                    + self.panel.missile_launchers.iter().filter(|l| l.conventional && l.count > 0).count()
            }
            Tab::MissileTargets => self.panel.missile_targets.len(),
            Tab::MissileFlights => self.panel.missile_flights.len() + self.panel.missile_results.len(),
        }
    }
}

fn label(ui: &mut Ui, canvas: &mut Image, text: &str, r: Rect) {
    ui.draw_text(canvas, "hoi_16mbs", text, r, TextAlign::Left, false);
}
fn route_name(mode: &str, chinese: bool) -> &'static str {
    match (mode, chinese) {
        ("ballistic", true) => "導彈航路",
        ("ballistic", false) => "Missile flight",
        ("air", true) => "航路",
        ("air", false) => "Air route",
        ("sea", true) => "海路",
        ("sea", false) => "Sea route",
        (_, true) => "陸路",
        (_, false) => "Land route",
    }
}
fn button(ui: &mut Ui, canvas: &mut Image, id: &str, text: &str, r: Rect, error: Option<&str>) {
    let enabled = error.is_none();
    ui.control_states.insert(id.into(), (r, enabled, crate::automation::plain_text(text)));
    ui.draw_surface_sprite(canvas, "GFX_main_lobby_button", if enabled && ui.hovered.as_deref() == Some(id) { 2 } else { 1 }, r);
    if !enabled {
        super::politics_ui::dim(canvas, r);
    }
    ui.draw_text(canvas, "hoi_16mbs", text, Rect { x: r.x + 4.0, y: r.y + 5.0, w: r.w - 8.0, h: r.h - 7.0 }, TextAlign::Centre, false);
    ui.hits.push(Hit { name: id.into(), rect: r });
    if ui.hovered.as_deref() == Some(id)
        && let Some(error) = error
    {
        super::draw_tooltip(ui, canvas, r.x + r.w, r.y, error);
    }
}

pub fn draw(ui: &mut Ui, canvas: &mut Image, state: &mut RaidsUi) {
    ui.clear_controls();
    let chinese = ui.loc.language.contains("chinese");
    let x = 10.0;
    let top = 70.0;
    let w = (canvas.width as f32 - 20.0).clamp(220.0, 510.0);
    let h = (canvas.height as f32 - top - 10.0).max(180.0);
    let cols = (w - 24.0) / 3.0;
    let mut y = draw_header(ui, canvas, state, x, top, w, h, cols, chinese);
    let footer = top + h - if state.tab == Tab::Units { 136.0 } else { 62.0 };
    let row_height = match state.tab {
        Tab::Active => 165.0,
        Tab::Units => 81.0,
        Tab::History => 57.0,
        _ => 34.0,
    };
    state.rows =
        aoww_types::cast::f32_to_usize(((footer - y - if state.tab == Tab::Missiles { 63.0 } else { 0.0 }) / row_height).floor().max(1.0));
    state.page = state.page.min(state.count().saturating_sub(1));
    match state.tab {
        Tab::Missiles => y = draw_missiles_tab(ui, canvas, state, x, w, y, row_height, chinese),
        Tab::MissileTargets => y = draw_missile_targets_tab(ui, canvas, state, x, w, y, row_height),
        Tab::MissileFlights => y = draw_missile_flights_tab(ui, canvas, state, x, w, y, row_height),
        Tab::Types => y = draw_types_tab(ui, canvas, state, x, w, y, row_height),
        Tab::Targets => y = draw_targets_tab(ui, canvas, state, x, w, y, row_height),
        Tab::Units => y = draw_units_tab(ui, canvas, state, x, w, y, row_height, chinese),
        Tab::Active => y = draw_active_tab(ui, canvas, state, x, w, cols, y, row_height, chinese),
        Tab::History => y = draw_history_tab(ui, canvas, state, x, w, y, row_height, chinese),
    }
    if state.tab == Tab::Active {
        y = draw_active_nuclear_strikes(ui, canvas, state, x, w, y, row_height, chinese);
    }
    if state.count() == 0 {
        label(
            ui,
            canvas,
            if chinese { "沒有符合條件的項目" } else { "No matching entries" },
            Rect { x: x + 12.0, y, w: w - 24.0, h: 25.0 },
        );
    }
    draw_footer(ui, canvas, state, x, w, cols, footer, chinese);
}

#[allow(clippy::too_many_arguments)]
fn draw_header(ui: &mut Ui, canvas: &mut Image, state: &RaidsUi, x: f32, top: f32, w: f32, h: f32, cols: f32, chinese: bool) -> f32 {
    ui.draw_surface_sprite(canvas, "GFX_tiled_bg", 1, Rect { x, y: top, w, h });
    label(ui, canvas, if chinese { "突襲" } else { "Raids" }, Rect { x: x + 12.0, y: top + 10.0, w: w - 60.0, h: 30.0 });
    button(ui, canvas, "raid_close", "×", Rect { x: x + w - 42.0, y: top + 8.0, w: 30.0, h: 28.0 }, None);
    let mut y = top + 46.0;
    let tabs = (w - 24.0) / 4.0;
    for (i, (id, text, tab)) in [
        ("raid_types", if chinese { "新建突襲" } else { "New raid" }, Tab::Types),
        ("raid_active", if chinese { "進行中" } else { "Active" }, Tab::Active),
        ("raid_history", if chinese { "結果" } else { "Results" }, Tab::History),
        ("raid_missiles", if chinese { "導彈" } else { "Missiles" }, Tab::Missiles),
    ]
    .into_iter()
    .enumerate()
    {
        let text = format!("{}{}", if state.tab == tab { "● " } else { "" }, text);
        button(ui, canvas, id, &text, Rect { x: x + 12.0 + tabs * i as f32, y, w: tabs - 4.0, h: 28.0 }, None);
    }
    y += 35.0;
    label(
        ui,
        canvas,
        &format!(
            "{}: {:.1}  |  {}: {} / {}",
            if chinese { "已分配指揮點" } else { "Allocated CP" },
            state.panel.allocated_command_power,
            if chinese { "核彈／氫彈" } else { "Nuclear / thermonuclear" },
            state.panel.available_nukes[0],
            state.panel.available_nukes[1]
        ),
        Rect { x: x + 12.0, y, w: w - 24.0, h: 24.0 },
    );
    y += 29.0;
    label(
        ui,
        canvas,
        &format!(
            "{}: {:.1}% (+{:.1}%/d)  /  {:.1}% (+{:.1}%/d)",
            if chinese { "核彈／氫彈生產" } else { "Bomb production" },
            state.panel.nuclear_progress[0] * 100.0,
            state.panel.nuclear_daily_rate[0] * 100.0,
            state.panel.nuclear_progress[1] * 100.0,
            state.panel.nuclear_daily_rate[1] * 100.0
        ),
        Rect { x: x + 12.0, y, w: w - 24.0, h: 24.0 },
    );
    y += 29.0;
    if matches!(state.tab, Tab::Targets | Tab::Units) {
        let name = state.raid_type.as_deref().map(|id| ui.loc.resolve(id)).unwrap_or_default();
        label(ui, canvas, &name, Rect { x: x + 12.0, y, w: w - 24.0, h: 24.0 });
        y += 26.0;
        button(
            ui,
            canvas,
            "raid_targets",
            if chinese { "選擇目標" } else { "Choose target" },
            Rect { x: x + 12.0, y, w: cols - 4.0, h: 28.0 },
            None,
        );
        button(
            ui,
            canvas,
            "raid_map",
            if chinese { "在地圖選擇" } else { "Pick on map" },
            Rect { x: x + 12.0 + cols, y, w: cols - 4.0, h: 28.0 },
            state.targets.is_empty().then_some(if chinese { "請選擇具名目標" } else { "Select a named target" }),
        );
        if let Some(target) = state.target {
            label(ui, canvas, &state.name(target), Rect { x: x + 12.0 + cols * 2.0, y, w: cols - 4.0, h: 28.0 });
        }
        y += 34.0;
    }
    y
}

#[allow(clippy::too_many_arguments)]
fn draw_missiles_tab(ui: &mut Ui, canvas: &mut Image, state: &RaidsUi, x: f32, w: f32, mut y: f32, row_height: f32, chinese: bool) -> f32 {
    let reserve: u64 = state.panel.missile_models.iter().map(|m| m.available as u64).sum();
    let loaded: u64 = state.panel.missile_launchers.iter().map(|l| l.count as u64).sum();
    label(
        ui,
        canvas,
        &format!(
            "{}: {reserve} / {loaded} / {}",
            if chinese { "庫存 / 已裝彈 / 發射單元" } else { "Reserve / loaded / launchers" },
            state.panel.missile_launchers.len()
        ),
        Rect { x: x + 12.0, y, w: w - 24.0, h: 24.0 },
    );
    y += 29.0;
    let target = state.target.map_or_else(|| "???".into(), |p| state.name(p));
    button(
        ui,
        canvas,
        "raid_missile_targets",
        &format!("{} {target}", if chinese { "常規目標" } else { "Conventional target" }),
        Rect { x: x + 12.0, y, w: (w - 28.0) / 2.0, h: 28.0 },
        None,
    );
    button(
        ui,
        canvas,
        "raid_missile_flights",
        if chinese { "導彈飛行 / 回執" } else { "Flights / results" },
        Rect { x: x + 14.0 + (w - 28.0) / 2.0, y, w: (w - 28.0) / 2.0, h: 28.0 },
        None,
    );
    y += 34.0;
    let models = state.panel.missile_models.iter().map(|m| {
        (
            None,
            format!(
                "#{} {} · {} {} · {:.0}km",
                m.design,
                ui.loc.resolve(&m.equipment),
                if chinese { "庫存" } else { "stock" },
                m.available,
                m.range_km
            ),
            None,
        )
    });
    let lines = state.panel.missile_production.iter().map(|l| {
        (
            None,
            format!(
                "#{} {} · {} MIL · {} #{}",
                l.id,
                ui.loc.resolve(&l.equipment),
                l.factories,
                if chinese { "型號" } else { "model" },
                l.design
            ),
            None,
        )
    });
    let orders = models
        .chain(lines)
        .chain(
            state
                .panel
                .missile_orders
                .iter()
                .enumerate()
                .map(|(i, order)| (Some(format!("raid_missile_order_{i}")), order.name.clone(), order.blocked.clone())),
        )
        .chain(state.panel.missile_launchers.iter().filter(|l| l.conventional && l.count > 0).map(|l| {
            let blocked = if !l.available || l.busy {
                Some("missile launcher unavailable or busy".into())
            } else if state.target.is_none() {
                Some("select a conventional target".into())
            } else {
                None
            };
            (
                Some(format!("raid_missile_launch_{}", l.id)),
                format!(
                    "#{} · {} {} → {target}",
                    l.id,
                    if chinese { "發射1枚" } else { "launch 1" },
                    l.equipment.as_deref().unwrap_or("???")
                ),
                blocked,
            )
        }))
        .collect::<Vec<_>>();
    for (id, name, blocked) in orders.into_iter().skip(state.page).take(state.rows) {
        let blocked = blocked.as_deref().or_else(|| state.pending.is_some().then_some("Waiting for published state"));
        let rect = Rect { x: x + 12.0, y, w: w - 24.0, h: 30.0 };
        if let Some(id) = id {
            button(ui, canvas, &id, &name, rect, blocked);
        } else {
            label(ui, canvas, &name, rect);
        }
        y += row_height;
    }
    y
}

fn draw_missile_targets_tab(ui: &mut Ui, canvas: &mut Image, state: &RaidsUi, x: f32, w: f32, mut y: f32, row_height: f32) -> f32 {
    for &target in state.panel.missile_targets.iter().skip(state.page).take(state.rows) {
        button(
            ui,
            canvas,
            &format!("raid_missile_target_{target}"),
            &state.name(target),
            Rect { x: x + 12.0, y, w: w - 24.0, h: 30.0 },
            None,
        );
        y += row_height;
    }
    y
}

fn draw_missile_flights_tab(ui: &mut Ui, canvas: &mut Image, state: &RaidsUi, x: f32, w: f32, mut y: f32, row_height: f32) -> f32 {
    for s in state.panel.missile_flights.iter().chain(&state.panel.missile_results).skip(state.page).take(state.rows) {
        label(
            ui,
            canvas,
            &format!(
                "#{} {} ×{} → {} · {}",
                s.id,
                ui.loc.resolve(&s.equipment),
                s.amount,
                state.name(s.target),
                s.damage.map_or_else(|| format!("{}h", s.remaining_hours), |d| format!("damage fort/MIL/CIV/rail: {d:?}"))
            ),
            Rect { x: x + 12.0, y, w: w - 24.0, h: 30.0 },
        );
        y += row_height;
    }
    y
}

fn draw_types_tab(ui: &mut Ui, canvas: &mut Image, state: &RaidsUi, x: f32, w: f32, mut y: f32, row_height: f32) -> f32 {
    for (i, raid_type) in state.panel.types.iter().enumerate().skip(state.page).take(state.rows) {
        button(
            ui,
            canvas,
            &format!("raid_type_{i}"),
            &format!("{} ({:.0} CP, {}d)", ui.loc.resolve(&raid_type.id), raid_type.command_power, raid_type.prepare_days),
            Rect { x: x + 12.0, y, w: w - 24.0, h: 30.0 },
            None,
        );
        y += row_height;
    }
    y
}

fn draw_targets_tab(ui: &mut Ui, canvas: &mut Image, state: &RaidsUi, x: f32, w: f32, mut y: f32, row_height: f32) -> f32 {
    let rows = state
        .targets
        .iter()
        .map(|&target| (format!("raid_target_{target}"), state.name(target)))
        .chain(state.leader_targets.iter().map(|target| {
            (
                format!("raid_leader_target_{}_{}", target.character, target.capture_id),
                format!("{} · {}", ui.loc.resolve(&target.name), state.name(target.province)),
            )
        }))
        .skip(state.page)
        .take(state.rows)
        .collect::<Vec<_>>();
    for (id, text) in rows {
        button(ui, canvas, &id, &text, Rect { x: x + 12.0, y, w: w - 24.0, h: 30.0 }, None);
        y += row_height;
    }
    y
}

#[allow(clippy::too_many_arguments)]
fn draw_units_tab(ui: &mut Ui, canvas: &mut Image, state: &RaidsUi, x: f32, w: f32, mut y: f32, row_height: f32, chinese: bool) -> f32 {
    for (i, unit) in state.candidates.iter().enumerate().skip(state.page).take(state.rows) {
        let selected = state.source_ship == unit.source_ship
            && state.unit.as_ref().is_some_and(|(kind, id, source)| kind == &unit.unit_kind && *id == unit.unit && *source == unit.source);
        button(
            ui,
            canvas,
            &format!("raid_unit_{i}"),
            &format!("{}{} · {}", if selected { "● " } else { "" }, ui.loc.resolve(&unit.name), state.name(unit.source)),
            Rect { x: x + 12.0, y, w: w - 24.0, h: 30.0 },
            unit.blocked.as_deref(),
        );
        if let Some(t) = unit.travel {
            label(ui, canvas, &travel_text(t, chinese), Rect { x: x + 12.0, y: y + 31.0, w: w - 24.0, h: 22.0 });
        }
        if let Some(r) = &unit.route {
            label(
                ui,
                canvas,
                &format!(
                    "{} · {} {}",
                    route_name(&r.mode, chinese),
                    r.provinces.len().saturating_sub(1),
                    if chinese { "路段" } else { "legs" }
                ),
                Rect { x: x + 12.0, y: y + 54.0, w: w - 24.0, h: 22.0 },
            );
        }
        y += row_height;
    }
    y
}

#[allow(clippy::too_many_arguments)]
fn draw_active_tab(
    ui: &mut Ui,
    canvas: &mut Image,
    state: &RaidsUi,
    x: f32,
    w: f32,
    cols: f32,
    mut y: f32,
    row_height: f32,
    chinese: bool,
) -> f32 {
    for raid in state.panel.active.iter().skip(state.page).take(state.rows) {
        let identity = format!(
            "{}{}",
            raid.target_leader.map(|c| format!(" · #leader {c}")).unwrap_or_default(),
            raid.source_ship.map(|s| format!(" · #ship {s}")).unwrap_or_default()
        );
        label(
            ui,
            canvas,
            &format!("#{} {} → {}{identity}", raid.id, ui.loc.resolve(&raid.raid_type), state.name(raid.target)),
            Rect { x: x + 12.0, y, w: w - 24.0, h: 23.0 },
        );
        label(
            ui,
            canvas,
            &if raid.returning {
                format!(
                    "{}: {}h{}",
                    if chinese { "返程" } else { "Returning" },
                    raid.remaining_hours,
                    if raid.return_blocked {
                        if chinese { " · 等待可用路線／基地" } else { " · waiting for route/base" }
                    } else {
                        ""
                    }
                )
            } else if raid.launched {
                format!("{}: {}h", if chinese { "在途" } else { "Travelling" }, raid.remaining_hours)
            } else {
                format!("{}: {}/{}d", if chinese { "準備" } else { "Preparation" }, raid.preparation, raid.prepare_days)
            },
            Rect { x: x + 12.0, y: y + 23.0, w: w - 24.0, h: 23.0 },
        );
        if let Some([success, critical, disaster]) = raid.chances {
            label(
                ui,
                canvas,
                &format!(
                    "{} {:.0}% · {} {:.0}% · {} {:.0}%",
                    if chinese { "成功" } else { "Success" },
                    success * 100.0,
                    if chinese { "成功后大捷" } else { "Critical if successful" },
                    critical * 100.0,
                    if chinese { "災難" } else { "Disaster" },
                    disaster * 100.0
                ),
                Rect { x: x + 12.0, y: y + 46.0, w: w - 24.0, h: 23.0 },
            );
        }
        if !raid.launched {
            button(
                ui,
                canvas,
                &format!("raid_launch_{}", raid.id),
                if chinese { "發起" } else { "Launch" },
                Rect { x: x + 12.0, y: y + 123.0, w: cols - 4.0, h: 28.0 },
                raid.launch_blocked.as_deref(),
            );
            button(
                ui,
                canvas,
                &format!("raid_cancel_{}", raid.id),
                if chinese { "取消" } else { "Cancel" },
                Rect { x: x + 12.0 + cols, y: y + 123.0, w: cols - 4.0, h: 28.0 },
                None,
            );
        }
        if let Some(t) = raid.travel {
            label(ui, canvas, &travel_text(t, chinese), Rect { x: x + 12.0, y: y + 73.0, w: w - 24.0, h: 23.0 });
        }
        if let Some(r) = &raid.route {
            let position = r.current_province.map(|p| state.name(p)).unwrap_or_default();
            label(
                ui,
                canvas,
                &format!(
                    "{} · {} · {:.0}km",
                    if r.blocked { if chinese { "路線受阻" } else { "Route blocked" } } else { route_name(&r.mode, chinese) },
                    position,
                    r.remaining_km
                ),
                Rect { x: x + 12.0, y: y + 99.0, w: w - 24.0, h: 23.0 },
            );
        }
        y += row_height;
    }
    y
}

#[allow(clippy::too_many_arguments)]
fn draw_history_tab(ui: &mut Ui, canvas: &mut Image, state: &RaidsUi, x: f32, w: f32, mut y: f32, row_height: f32, chinese: bool) -> f32 {
    let rows = state
        .panel
        .history
        .iter()
        .map(|raid| {
            (
                format!(
                    "#{} {} → {}{}",
                    raid.id,
                    ui.loc.resolve(&raid.raid_type),
                    state.name(raid.target),
                    raid.target_leader.map(|c| format!(" · #leader {c}")).unwrap_or_default()
                ),
                format!("{} · day {} {:02}:00", ui.loc.resolve(&format!("raid_outcome_{}", raid.outcome)), raid.day, raid.hour % 24),
            )
        })
        .chain(state.panel.nuclear_history.iter().map(|result| {
            (
                format!(
                    "#{} {} → {}",
                    result.strike.id,
                    if result.strike.weapon == "nuclear_bomb" {
                        if chinese { "核爆" } else { "Nuclear blast" }
                    } else {
                        if chinese { "氫彈爆炸" } else { "Thermonuclear blast" }
                    },
                    state.name(result.strike.target)
                ),
                format!(
                    "day {} · {} {} · {} -{:.1}%",
                    result.strike.due_hour / 24,
                    result.aircraft_lost,
                    if chinese { "飛機損失" } else { "aircraft lost" },
                    if chinese { "戰爭支持度" } else { "war support" },
                    result.war_support_lost * 100.0
                ),
            )
        }))
        .skip(state.page)
        .take(state.rows)
        .collect::<Vec<_>>();
    for (title, result) in rows {
        label(ui, canvas, &title, Rect { x: x + 12.0, y, w: w - 24.0, h: 24.0 });
        label(ui, canvas, &result, Rect { x: x + 12.0, y: y + 24.0, w: w - 24.0, h: 24.0 });
        y += row_height;
    }
    y
}

#[allow(clippy::too_many_arguments)]
fn draw_active_nuclear_strikes(
    ui: &mut Ui,
    canvas: &mut Image,
    state: &RaidsUi,
    x: f32,
    w: f32,
    mut y: f32,
    row_height: f32,
    chinese: bool,
) -> f32 {
    let skipped = state.page.saturating_sub(state.panel.active.len());
    let used = state.panel.active.len().saturating_sub(state.page).min(state.rows);
    for strike in state.panel.nuclear_strikes.iter().skip(skipped).take(state.rows.saturating_sub(used)) {
        label(
            ui,
            canvas,
            &format!("#{} {} → {}", strike.id, if chinese { "核武投放" } else { "Nuclear drop" }, state.name(strike.target)),
            Rect { x: x + 12.0, y, w: w - 24.0, h: 24.0 },
        );
        label(
            ui,
            canvas,
            &format!("{} {}", strike.remaining_hours, if chinese { "小時後引爆" } else { "hours until detonation" }),
            Rect { x: x + 12.0, y: y + 24.0, w: w - 24.0, h: 24.0 },
        );
        y += row_height;
    }
    y
}

#[allow(clippy::too_many_arguments)]
fn draw_footer(ui: &mut Ui, canvas: &mut Image, state: &RaidsUi, x: f32, w: f32, cols: f32, footer: f32, chinese: bool) {
    let mut y = footer;
    button(ui, canvas, "raid_prev", "◀", Rect { x: x + 12.0, y, w: 38.0, h: 26.0 }, (state.page == 0).then_some("First page"));
    button(
        ui,
        canvas,
        "raid_next",
        "▶",
        Rect { x: x + w - 50.0, y, w: 38.0, h: 26.0 },
        (state.page.saturating_add(state.rows) >= state.count()).then_some("Last page"),
    );
    y += 31.0;
    if state.tab == Tab::Units {
        for (i, text) in
            if chinese { ["低風險", "中風險", "高風險"] } else { ["Low risk", "Medium risk", "High risk"] }.into_iter().enumerate()
        {
            button(
                ui,
                canvas,
                &format!("raid_risk_{i}"),
                &format!("{}{text}", if state.risk == aoww_types::cast::to_u8(i) { "● " } else { "" }),
                Rect { x: x + 12.0 + cols * i as f32, y, w: cols - 4.0, h: 28.0 },
                None,
            );
        }
        y += 34.0;
        let error = state.create_error.as_deref().or_else(|| state.unit.is_none().then_some("Choose a unit"));
        button(
            ui,
            canvas,
            "raid_create",
            if chinese { "建立並準備突襲" } else { "Create and prepare raid" },
            Rect { x: x + 12.0, y, w: w - 24.0, h: 28.0 },
            error,
        );
        y += 32.0;
    }
    label(
        ui,
        canvas,
        if state.picking_map {
            if chinese { "點選地圖上的有效目標" } else { "Click an eligible target on the map" }
        } else {
            &state.feedback
        },
        Rect { x: x + 12.0, y, w: w - 24.0, h: 25.0 },
    );
}

fn travel_text(t: RaidTravelView, chinese: bool) -> String {
    let range = t.range_km.map(|r| format!(" · {} {r:.0}km", if chinese { "航程" } else { "range" })).unwrap_or_default();
    format!("{:.0}km · {:.1}km/h · {}h{range}", t.distance_km, t.speed_kmh, t.hours)
}

pub fn click(id: &str, state: &mut RaidsUi) -> Option<Action> {
    match id {
        "raid_close" => {
            state.open = false;
            state.picking_map = false;
        }
        "raid_types" => {
            state.tab = Tab::Types;
            state.page = 0;
        }
        "raid_active" => {
            state.tab = Tab::Active;
            state.page = 0;
        }
        "raid_history" => {
            state.tab = Tab::History;
            state.page = 0;
        }
        "raid_missiles" => {
            state.tab = Tab::Missiles;
            state.page = 0;
        }
        "raid_missile_targets" => {
            state.tab = Tab::MissileTargets;
            state.page = 0;
        }
        "raid_missile_flights" => {
            state.tab = Tab::MissileFlights;
            state.page = 0;
        }
        "raid_targets" => {
            state.tab = Tab::Targets;
            state.page = 0;
        }
        "raid_map" if !state.targets.is_empty() => {
            state.picking_map = true;
        }
        "raid_prev" => state.page = state.page.saturating_sub(state.rows),
        "raid_next" => {
            if state.page.saturating_add(state.rows) < state.count() {
                state.page += state.rows;
            }
        }
        "raid_create" if state.unit.is_some() && state.create_error.is_none() && state.pending.is_none() => return Some(Action::Create),
        _ => {
            if let Some(target) = id.strip_prefix("raid_missile_target_").and_then(|v| v.parse::<u32>().ok()) {
                if state.panel.missile_targets.contains(&target) {
                    state.target = Some(target);
                    state.tab = Tab::Missiles;
                    state.page = 0;
                    state.dirty = true;
                }
                return None;
            }
            if let Some(launcher) = id.strip_prefix("raid_missile_launch_").and_then(|v| v.parse::<u32>().ok()) {
                let target = state.target?;
                if state.pending.is_none()
                    && state.panel.missile_targets.contains(&target)
                    && state
                        .panel
                        .missile_launchers
                        .iter()
                        .any(|l| l.id == launcher && l.conventional && l.count > 0 && l.available && !l.busy)
                {
                    return Some(Action::MissileLaunch { launcher, target, amount: 1 });
                }
                return None;
            }
            if let Some(i) = id.strip_prefix("raid_missile_order_").and_then(|v| v.parse::<usize>().ok()) {
                if state.pending.is_some() {
                    return None;
                }
                let order = state.panel.missile_orders.get(i)?;
                if order.blocked.is_some() {
                    return None;
                }
                return Some(match order.order.clone() {
                    crate::view::raids::MissileOrderKind::Create { state, ship, slot } => Action::MissileCreate { state, ship, slot },
                    crate::view::raids::MissileOrderKind::Load { launcher, design, amount, .. } => {
                        Action::MissileLoad { launcher, design, amount }
                    }
                    crate::view::raids::MissileOrderKind::Unload { launcher, amount, .. } => Action::MissileUnload { launcher, amount },
                    crate::view::raids::MissileOrderKind::Production { equipment, factories } => {
                        Action::MissileProduction { equipment, factories }
                    }
                    crate::view::raids::MissileOrderKind::SamPolicy { mapping, targets } => Action::SamPolicy { mapping, targets },
                    crate::view::raids::MissileOrderKind::SamLauncher { launcher, enabled } => Action::SamLauncher { launcher, enabled },
                });
            }
            if let Some(i) = id.strip_prefix("raid_type_").and_then(|n| n.parse::<usize>().ok()) {
                if let Some(raid_type) = state.panel.types.get(i) {
                    state.raid_type = Some(raid_type.id.clone());
                    state.target = None;
                    state.selected_leader = None;
                    state.targets.clear();
                    state.leader_targets.clear();
                    state.unit = None;
                    state.source_ship = None;
                    state.tab = Tab::Targets;
                    state.page = 0;
                    state.picking_map = false;
                    state.dirty = true;
                }
            } else if let Some((character, capture_id)) = id
                .strip_prefix("raid_leader_target_")
                .and_then(|ids| ids.split_once('_'))
                .and_then(|(c, capture)| Some((c.parse::<u32>().ok()?, capture.parse::<u64>().ok()?)))
            {
                state.choose_captured_leader(character, capture_id);
            } else if let Some(target) = id.strip_prefix("raid_target_").and_then(|n| n.parse().ok()) {
                state.choose_target(target);
            } else if let Some(i) = id.strip_prefix("raid_unit_").and_then(|n| n.parse::<usize>().ok()) {
                if let Some(unit) = state.candidates.get(i).filter(|u| u.blocked.is_none()) {
                    state.unit = Some((unit.unit_kind.clone(), unit.unit, unit.source));
                    state.source_ship = unit.source_ship;
                    state.dirty = true;
                }
            } else if let Some(risk) = id.strip_prefix("raid_risk_").and_then(|n| n.parse::<u8>().ok()).filter(|&r| r <= 2) {
                state.risk = risk;
                state.dirty = true;
            } else if let Some(id) = id.strip_prefix("raid_launch_").and_then(|n| n.parse().ok()) {
                if state.pending.is_none() && state.panel.active.iter().any(|r| r.id == id && !r.launched && r.launch_blocked.is_none()) {
                    return Some(Action::Launch(id));
                }
            } else if let Some(id) = id.strip_prefix("raid_cancel_").and_then(|n| n.parse().ok())
                && state.pending.is_none()
                && state.panel.active.iter().any(|r| r.id == id && !r.launched)
            {
                return Some(Action::Cancel(id));
            }
        }
    }
    None
}

#[cfg(test)]
#[path = "raids_ui_unit_tests.rs"]
mod tests;
