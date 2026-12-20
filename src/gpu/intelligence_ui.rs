//! The intelligence-agency panel, drawn for this engine from the game's own
//! icons and frames and connected to the local single-player agency,
//! operative, network and operation simulation.

use crate::assets::gui::{Element, TextAlign};
use crate::assets::image::Image;
use crate::assets::ui::{Hit, Rect, Ui};
use crate::view::government::{AgencyStatus, IntelligenceView, OperationBlocker, OperativeStatus};
use std::collections::HashMap;

pub const PANEL: &str = "countryintelligenceagencyview";

#[derive(Clone, Copy)]
pub enum Detail {
    Operative(u8),
    Candidate(u64),
    Operation(usize),
    Research(usize),
    Country,
}

#[derive(Default)]
pub struct IntelligenceUi {
    pub covert_region: Option<u16>,
    pub covert_wing: Option<u32>,
    pub covert_mission: u8,
    pub covert_error: Option<String>,
    pub coordination: bool,
    pub emblem_page: usize,
    pub spymaster_page: usize,
    pub crypto: bool,
    pub recon: bool,
    pub networks: bool,
    pub recon_scroll: usize,
    pub target_page: usize,
    pub target: Option<u16>,
    pub choosing_target: bool,
    pub network_anchor: Option<u16>,
    pub choosing_anchor: bool,
    pub anchor_page: usize,
    /// First named candidate shown in the list.
    pub candidate_scroll: usize,
    /// First operation shown in the list.
    pub op_scroll: usize,
    pub operative_scroll: usize,
    pub detail: Option<Detail>,
    pub detail_scroll: usize,
}
impl IntelligenceUi {
    pub fn select_target(&mut self, target: u16) {
        self.covert_region = None;
        self.covert_wing = None;
        self.covert_mission = 0;
        self.covert_error = None;
        self.target = Some(target);
        self.choosing_target = false;
        self.target_page = 0;
        self.network_anchor = None;
        self.choosing_anchor = false;
        self.anchor_page = 0;
        self.op_scroll = 0;
        self.detail = None;
        self.detail_scroll = 0;
    }
}

pub enum Action {
    Coordination,
    CoordinationClose,
    EmblemsPage(bool),
    SpymastersPage(bool),
    Emblem(usize),
    Spymaster(u16),
    SharePlans,
    ShowAlliedPlans,
    Tab(bool),
    Recon,
    Networks,
    ReconScroll(bool),
    TargetsPage(bool),
    Cipher(crate::sim::CipherAction),
    Upgrade(usize),
    Create,
    CancelCreation,
    CancelUpgrade,
    Recruit(u8),
    Retire(u8),
    OperativesScroll(bool),
    InspectOperative(u8),
    InspectCandidate(u64),
    InspectOperation(usize),
    InspectResearch(usize),
    InspectCountry,
    CloseDetails,
    DetailsScroll(bool),
    /// Recruit a named candidate from the pool (its id).
    Hire(u64),
    /// Page the named candidates (`true` = down).
    CandidatesScroll(bool),
    UpgradeOperativeSlot,
    AssignNetwork,
    RecallNetwork,
    QuietNetwork,
    Prepare(usize),
    CovertRegion,
    CovertWing,
    CovertMission,
    PrepareCovert(usize),
    Cancel(usize, u16),
    SelectTarget(u16),
    ToggleTargets,
    ToggleAnchors,
    AnchorsPage(bool),
    SelectAnchor(u16),
    /// Scroll the operation list one entry (`true` = down).
    OpsScroll(bool),
}

pub fn click(button: &str) -> Option<Action> {
    Some(match button {
        "intel_covert_region" => Action::CovertRegion,
        "intel_covert_wing" => Action::CovertWing,
        "intel_covert_mission" => Action::CovertMission,
        "intel_coordination" | "agency_logo" | "spymaster_button" => Action::Coordination,
        "intel_coordination_close" => Action::CoordinationClose,
        "intel_emblems_prev" => Action::EmblemsPage(false),
        "intel_emblems_next" => Action::EmblemsPage(true),
        "intel_spymasters_prev" => Action::SpymastersPage(false),
        "intel_spymasters_next" => Action::SpymastersPage(true),
        "intel_share_plans" => Action::SharePlans,
        "intel_show_allied_plans" => Action::ShowAlliedPlans,
        "intel_agency_tab" => Action::Tab(false),
        "crypto_tab_button" => Action::Tab(true),
        "intel_recon_tab" => Action::Recon,
        "intel_networks_tab" => Action::Networks,
        "intel_recon_prev" => Action::ReconScroll(false),
        "intel_recon_next" => Action::ReconScroll(true),
        "intel_targets_prev" => Action::TargetsPage(false),
        "intel_targets_next" => Action::TargetsPage(true),
        "intel_cipher_start" => Action::Cipher(crate::sim::CipherAction::Start),
        "intel_cipher_stop" => Action::Cipher(crate::sim::CipherAction::Stop),
        "intel_cipher_activate" => Action::Cipher(crate::sim::CipherAction::Activate),
        "creation_button" => Action::Create,
        "cancel_creation_button" => Action::CancelCreation,
        "cancel_upgrade" => Action::CancelUpgrade,
        "intel_target_button" => Action::ToggleTargets,
        "intel_anchor_button" => Action::ToggleAnchors,
        "intel_anchors_prev" => Action::AnchorsPage(false),
        "intel_anchors_next" => Action::AnchorsPage(true),
        "intel_upgrade_slots" => Action::UpgradeOperativeSlot,
        "intel_branch_training" => Action::UpgradeOperativeSlot,
        "intel_network_assign" => Action::AssignNetwork,
        "intel_network_recall" => Action::RecallNetwork,
        "intel_network_quiet" => Action::QuietNetwork,
        "intel_ops_prev" => Action::OpsScroll(false),
        "intel_ops_next" => Action::OpsScroll(true),
        "intel_candidates_prev" => Action::CandidatesScroll(false),
        "intel_candidates_next" => Action::CandidatesScroll(true),
        "intel_operatives_prev" => Action::OperativesScroll(false),
        "intel_operatives_next" => Action::OperativesScroll(true),
        "intel_details_close" => Action::CloseDetails,
        "intel_details_prev" => Action::DetailsScroll(false),
        "intel_details_next" => Action::DetailsScroll(true),
        "intel_research_open" => Action::InspectResearch(0),
        "intel_counts_open" => Action::InspectCountry,
        _ => {
            if let Some(s) = button.strip_prefix("intel_emblem_select_") {
                Action::Emblem(s.parse().ok()?)
            } else if let Some(s) = button.strip_prefix("intel_spymaster_select_") {
                Action::Spymaster(s.parse().ok()?)
            } else if let Some(s) = button.strip_prefix("intel_crypto_upgrade_") {
                Action::Upgrade(s.parse().ok()?)
            } else if let Some(s) = button.strip_prefix("intel_hire_") {
                Action::Hire(s.parse().ok()?)
            } else if let Some(s) = button.strip_prefix("intel_recruit_") {
                Action::Recruit(s.parse().ok()?)
            } else if let Some(s) = button.strip_prefix("intel_retire_") {
                Action::Retire(s.parse().ok()?)
            } else if let Some(s) = button.strip_prefix("intel_inspect_operative_") {
                Action::InspectOperative(s.parse().ok()?)
            } else if let Some(s) = button.strip_prefix("intel_inspect_candidate_") {
                Action::InspectCandidate(s.parse().ok()?)
            } else if let Some(s) = button.strip_prefix("intel_inspect_operation_") {
                Action::InspectOperation(s.parse().ok()?)
            } else if let Some(s) = button.strip_prefix("intel_research_category_") {
                let category = s.parse().ok()?;
                if category >= 4 {
                    return None;
                }
                Action::InspectResearch(category)
            } else if let Some(s) = button.strip_prefix("intel_covert_prepare_") {
                Action::PrepareCovert(s.parse().ok()?)
            } else if let Some(s) = button.strip_prefix("intel_prepare_") {
                Action::Prepare(s.parse().ok()?)
            } else if let Some(s) = button.strip_prefix("intel_cancel_") {
                let (op, target) = s.split_once('_')?;
                Action::Cancel(op.parse().ok()?, target.parse().ok()?)
            } else if let Some(s) = button.strip_prefix("intel_anchor_") {
                Action::SelectAnchor(s.parse().ok()?)
            } else {
                Action::SelectTarget(button.strip_prefix("intel_target_")?.parse().ok()?)
            }
        }
    })
}

mod details;
mod sections;
mod widgets;
use details::*;
use sections::*;
use widgets::*;

pub fn prepare(_ui: &mut Ui) {}

/// The panel. `windows` is unused: nothing of the original layout is kept.
pub fn draw(ui: &mut Ui, canvas: &mut Image, _windows: &HashMap<String, Element>, view: &IntelligenceView, state: &IntelligenceUi) {
    let panel = Rect { x: 6.0, y: 78.0, w: PANEL_W, h: (canvas.height as f32 - 84.0).min(PANEL_H) };
    let (x, mut y, w) = draw_header_and_tabs(ui, canvas, state, panel);
    if state.coordination {
        draw_coordination(ui, canvas, view, state, x, y, w, panel);
        return;
    }
    if state.detail.is_some() {
        draw_details(ui, canvas, view, state, x, y, w, panel);
        return;
    }
    if state.networks {
        draw_network(ui, canvas, view, state, x, y, w, panel);
        return;
    }
    if state.recon {
        draw_recon(ui, canvas, view, state, x, y, w);
        return;
    }
    if state.crypto {
        draw_crypto(ui, canvas, view, state, x, y, w);
        return;
    }
    y = draw_agency_card(ui, canvas, view, x, y, w);
    if !matches!(view.agency_status, AgencyStatus::Created) {
        return;
    }
    y = draw_upgrades(ui, canvas, view, x, y, w);
    y = draw_operatives(ui, canvas, view, state, x, y, w);
    y = draw_candidates(ui, canvas, view, state, x, y, w);
    y = draw_operative_deaths(ui, canvas, view, x, y, w, panel);
    // The dedicated network tab always keeps the full operation list reachable.
    if y + 230.0 < panel.y + panel.h {
        draw_network(ui, canvas, view, state, x, y, w, panel);
    }
}

fn draw_header_and_tabs(ui: &mut Ui, canvas: &mut Image, state: &IntelligenceUi, panel: Rect) -> (f32, f32, f32) {
    ui.hits.push(Hit { name: "intelligence_panel".into(), rect: panel });
    ui.draw_surface_sprite(canvas, "GFX_tiled_plain_bg", 1, panel);
    ui.draw_surface_sprite(canvas, "GFX_header_bg", 1, Rect { x: panel.x + 5.0, y: panel.y + 7.0, w: panel.w - 10.0, h: 36.0 });
    line(ui, canvas, "hoi_36header", "ENGINE_INTEL_TITLE", panel.x + 45.0, panel.y + 8.0, 400.0, TextAlign::Left);
    let close = Rect { x: panel.x + panel.w - 44.0, y: panel.y + 9.0, w: 32.0, h: 32.0 };
    ui.draw_sprite(canvas, "GFX_closebutton", 1, close);
    ui.hits.push(Hit { name: "close_button".into(), rect: close });

    let (x, w) = (panel.x + 12.0, panel.w - 24.0);
    let mut y = panel.y + 54.0;
    let tab_w = (w - 24.0) / 4.0;
    btn(
        ui,
        canvas,
        "intel_agency_tab",
        "ENGINE_INTEL_TITLE",
        Rect { x, y, w: tab_w, h: 28.0 },
        state.crypto || state.recon || state.networks,
    );
    btn(
        ui,
        canvas,
        "crypto_tab_button",
        "ENGINE_CRYPTO_TITLE",
        Rect { x: x + tab_w + 8.0, y, w: tab_w, h: 28.0 },
        !state.crypto || state.recon || state.networks,
    );
    btn(ui, canvas, "intel_recon_tab", "ENGINE_RECON_TITLE", Rect { x: x + 2.0 * (tab_w + 8.0), y, w: tab_w, h: 28.0 }, !state.recon);
    btn(
        ui,
        canvas,
        "intel_networks_tab",
        "ENGINE_INTEL_NETWORK_TAB",
        Rect { x: x + 3.0 * (tab_w + 8.0), y, w: tab_w, h: 28.0 },
        !state.networks,
    );
    y += 36.0;
    btn(ui, canvas, "intel_coordination", "ENGINE_INTEL_COORDINATION", Rect { x, y, w, h: 28.0 }, true);
    y += 34.0;
    (x, y, w)
}

fn draw_recon(ui: &mut Ui, canvas: &mut Image, view: &IntelligenceView, state: &IntelligenceUi, x: f32, mut y: f32, w: f32) {
    let target_name = view
        .target
        .as_ref()
        .map(|_| super::labels::country_name(&ui.loc, view.target.as_ref()))
        .unwrap_or_else(|| ui.loc.text("ENGINE_INTEL_PICK_TARGET"));
    let anchor = Rect { x, y, w: 250.0, h: 28.0 };
    btn(ui, canvas, "intel_target_button", &target_name, anchor, true);
    y += 36.0;
    y = draw_country_intel(ui, canvas, view, x, y, w);
    heading(ui, canvas, "ENGINE_RECON_TITLE", x, y, w);
    y += 34.0;
    line(ui, canvas, "hoi_16mbs", "ENGINE_RECON_COLUMNS", x, y, w, TextAlign::Left);
    y += 28.0;
    if view.recon.is_empty() {
        line(ui, canvas, "hoi_16mbs", "ENGINE_RECON_EMPTY", x, y, w, TextAlign::Left);
        y += 28.0;
    }
    for row in view.recon.iter().skip(state.recon_scroll).take(6) {
        let name = ui.loc.resolve(row.appearance.name_keys.first().unwrap_or(&row.appearance.original_tag));
        let levels = row.levels.map(|n| format!("{n:.1}"));
        let text = ui.loc.template(
            "ENGINE_RECON_ROW",
            &[
                ("NAME", &name),
                ("CIV", &levels[0]),
                ("ARMY", &levels[1]),
                ("NAVY", &levels[2]),
                ("AIR", &levels[3]),
                ("LAND", &row.provinces.len().to_string()),
                ("FLEETS", &row.fleets.len().to_string()),
                ("SHIPS", &row.ships.len().to_string()),
            ],
        );
        line(ui, canvas, "hoi_16mbs", &text, x, y, w, TextAlign::Left);
        y += 46.0;
    }
    btn(ui, canvas, "intel_recon_prev", "ENGINE_RECON_PREV", Rect { x, y, w: 140.0, h: 28.0 }, state.recon_scroll > 0);
    btn(
        ui,
        canvas,
        "intel_recon_next",
        "ENGINE_RECON_NEXT",
        Rect { x: x + 148.0, y, w: 140.0, h: 28.0 },
        state.recon_scroll + 6 < view.recon.len(),
    );
    if state.choosing_target {
        draw_target_picker(ui, canvas, view, anchor, state.target_page);
    }
}

fn draw_agency_card(ui: &mut Ui, canvas: &mut Image, view: &IntelligenceView, x: f32, y: f32, w: f32) -> f32 {
    // The agency card: logo, name and a one-line state.
    let card = Rect { x, y, w, h: 112.0 };
    box_fill(canvas, card, INK);
    let logo = Rect { x: card.x + 10.0, y: card.y + 8.0, w: 96.0, h: 96.0 };
    ui.hits.push(Hit { name: "agency_logo".into(), rect: logo });
    if let Some(picture) = &view.agency_picture {
        ui.draw_sprite(canvas, picture, 1, logo);
    }
    let text_x = logo.x + logo.w + 14.0;
    let text_w = card.x + card.w - text_x - 10.0;
    let name = view.agency_name.clone().unwrap_or_else(|| ui.loc.text("ENGINE_INTEL_TITLE"));
    line(ui, canvas, "hoi_24header", &name, text_x, card.y + 10.0, text_w, TextAlign::Left);
    let free = view.free_factories;
    let creation_factories = view.creation_factories;
    let creation_days = view.creation_days;
    match view.agency_status {
        AgencyStatus::Absent => {
            line(ui, canvas, "hoi_16mbs", "ENGINE_INTEL_INTRO", text_x, card.y + 44.0, text_w, TextAlign::Left);
            let need = ui.loc.template(
                "ENGINE_INTEL_COST",
                &[("FACTORIES", &creation_factories.to_string()), ("DAYS", &creation_days.to_string()), ("FREE", &free.to_string())],
            );
            line(ui, canvas, "hoi_16mbs", &need, text_x, card.y + 66.0, text_w, TextAlign::Left);
            btn(
                ui,
                canvas,
                "creation_button",
                &ui.loc.text("ENGINE_INTEL_CREATE"),
                Rect { x: text_x, y: card.y + 84.0, w: 220.0, h: 24.0 },
                view.can_create,
            );
        }
        AgencyStatus::Creating(elapsed) => {
            let total = creation_days.max(1);
            let text = ui.loc.template("ENGINE_INTEL_BUILDING", &[("DAY", &elapsed.min(total).to_string()), ("DAYS", &total.to_string())]);
            line(ui, canvas, "hoi_16mbs", &text, text_x, card.y + 46.0, text_w, TextAlign::Left);
            bar(canvas, Rect { x: text_x, y: card.y + 68.0, w: text_w, h: 10.0 }, elapsed as f32 / total as f32, [214, 178, 96, 255]);
            btn(
                ui,
                canvas,
                "cancel_creation_button",
                &ui.loc.text("ENGINE_INTEL_CANCEL_BUILD"),
                Rect { x: text_x, y: card.y + 84.0, w: 220.0, h: 24.0 },
                true,
            );
        }
        AgencyStatus::Created => {
            let cap = view.operative_capacity;
            let text = ui.loc.template(
                "ENGINE_INTEL_SUMMARY",
                &[("N", &view.operative_count.to_string()), ("CAP", &cap.to_string()), ("FREE", &free.to_string())],
            );
            line(ui, canvas, "hoi_16mbs", &text, text_x, card.y + 46.0, text_w, TextAlign::Left);
            line(ui, canvas, "hoi_16mbs", "ENGINE_INTEL_COUNTER", text_x, card.y + 70.0, text_w, TextAlign::Left);
        }
    }
    y + card.h + 10.0
}

fn draw_upgrades(ui: &mut Ui, canvas: &mut Image, view: &IntelligenceView, x: f32, mut y: f32, w: f32) -> f32 {
    // Upgrades: the operative slot upgrade, the one branch the simulation runs.
    heading(ui, canvas, "ENGINE_INTEL_UPGRADES", x, y, w);
    y += 32.0;
    let has_extra_slot = view.slot_upgraded;
    let factories = view.slot_upgrade_factories;
    let upgrade_days = view.upgrade_days.max(1);
    let row = Rect { x, y, w, h: 44.0 };
    box_fill(canvas, row, INK);
    line(ui, canvas, "hoi_18mbs", "ENGINE_INTEL_TRAINING", row.x + 10.0, row.y + 4.0, 200.0, TextAlign::Left);
    let status = if has_extra_slot {
        ui.loc.text("ENGINE_INTEL_SLOT_DONE")
    } else if let Some(days) = view.upgrading_days {
        ui.loc.template("ENGINE_INTEL_UPGRADING", &[("DAY", &days.min(upgrade_days).to_string()), ("DAYS", &upgrade_days.to_string())])
    } else {
        ui.loc.template("ENGINE_INTEL_UPGRADE_COST", &[("FACTORIES", &factories.to_string()), ("DAYS", &upgrade_days.to_string())])
    };
    line(ui, canvas, "hoi_16mbs", &status, row.x + 10.0, row.y + 24.0, 300.0, TextAlign::Left);
    if view.upgrading_days.is_some() {
        btn(
            ui,
            canvas,
            "cancel_upgrade",
            &ui.loc.text("ENGINE_INTEL_CANCEL_UPGRADE"),
            Rect { x: row.x + row.w - 170.0, y: row.y + 10.0, w: 160.0, h: 26.0 },
            true,
        );
    } else {
        btn(
            ui,
            canvas,
            "intel_upgrade_slots",
            &ui.loc.text("ENGINE_INTEL_UPGRADE"),
            Rect { x: row.x + row.w - 170.0, y: row.y + 10.0, w: 160.0, h: 26.0 },
            view.slot_upgrade_allowed,
        );
    }
    y + row.h + 10.0
}

fn draw_operatives(ui: &mut Ui, canvas: &mut Image, view: &IntelligenceView, state: &IntelligenceUi, x: f32, mut y: f32, w: f32) -> f32 {
    // Operatives: one row per slot.
    heading(ui, canvas, "ENGINE_INTEL_OPERATIVES", x, y, w);
    y += 32.0;
    let recruit_days = view.recruitment_days;
    let first_operative = state.operative_scroll.min(view.operatives.len().saturating_sub(3));
    for operative in view.operatives.iter().skip(first_operative).take(3) {
        let slot = operative.slot;
        let details = !operative.traits.is_empty() || operative.xp_milli > 0;
        let r = Rect { x, y, w, h: if details { 54.0 } else { 30.0 } };
        box_fill(canvas, r, INK);
        line(
            ui,
            canvas,
            "hoi_16mbs",
            &ui.loc.template("ENGINE_INTEL_SLOT", &[("N", &(slot as u16 + 1).to_string())]),
            r.x + 10.0,
            r.y + 7.0,
            90.0,
            TextAlign::Left,
        );
        let status = match &operative.status {
            OperativeStatus::Empty => operative.refresh_days.map_or_else(
                || ui.loc.text("ENGINE_INTEL_EMPTY"),
                |days| ui.loc.template("ENGINE_INTEL_REFRESH", &[("DAYS", &days.to_string())]),
            ),
            OperativeStatus::Recruiting { name, days_left } => {
                ui.loc.template("ENGINE_INTEL_RECRUITING", &[("NAME", name), ("DAYS", &days_left.to_string())])
            }
            OperativeStatus::Training(days) => ui.loc.template("ENGINE_INTEL_TRAINING_DAYS", &[("DAYS", &days.to_string())]),
            OperativeStatus::Captured { captor, days_left } => ui.loc.template(
                "ENGINE_INTEL_CAPTURED",
                &[("COUNTRY", &super::labels::country_name(&ui.loc, captor.as_ref())), ("DAYS", &days_left.to_string())],
            ),
            OperativeStatus::Network => ui.loc.text("ENGINE_INTEL_ON_NETWORK"),
            OperativeStatus::Operation(key) => ui.loc.resolve(key),
            OperativeStatus::Mission { key, .. } => ui.loc.resolve(&format!("ENGINE_OPERATIVE_MISSION_{}", key.to_uppercase())),
            OperativeStatus::Ready => ui.loc.text("ENGINE_INTEL_READY"),
        };
        let status = match &operative.name {
            Some(name) => format!("{name} · {status}"),
            None => status,
        };
        line(ui, canvas, "hoi_16mbs", &status, r.x + 100.0, r.y + 7.0, 220.0, TextAlign::Left);
        if matches!(operative.status, OperativeStatus::Empty) {
            btn(
                ui,
                canvas,
                &format!("intel_recruit_{slot}"),
                &ui.loc.template("ENGINE_INTEL_RECRUIT", &[("DAYS", &recruit_days.to_string())]),
                Rect { x: r.x + r.w - 170.0, y: r.y + 3.0, w: 164.0, h: 24.0 },
                operative.can_recruit,
            );
        }
        if !matches!(operative.status, OperativeStatus::Empty | OperativeStatus::Recruiting { .. }) {
            btn(
                ui,
                canvas,
                &format!("intel_inspect_operative_{slot}"),
                "ENGINE_INTEL_DETAILS",
                Rect { x: r.x + r.w - 200.0, y: r.y + 3.0, w: 88.0, h: 24.0 },
                true,
            );
            btn(
                ui,
                canvas,
                &format!("intel_retire_{slot}"),
                "ENGINE_INTEL_RETIRE",
                Rect { x: r.x + r.w - 106.0, y: r.y + 3.0, w: 100.0, h: 24.0 },
                operative.can_retire,
            );
        }
        if details {
            let mut values = vec![ui.loc.template("ENGINE_INTEL_XP", &[("XP", &format!("{:.1}", operative.xp_milli as f64 / 1000.0))])];
            if let Some(level) = operative.skill_level {
                values.push(format!("Level {level}"));
            }
            values.extend(operative.traits.iter().map(|id| ui.loc.resolve(id)));
            if let Some((id, xp, cost)) = operative
                .trait_progress
                .iter()
                .filter(|(_, xp, cost)| xp < cost)
                .max_by(|(_, a, ac), (_, b, bc)| ((*a as u128) * (*bc as u128)).cmp(&((*b as u128) * (*ac as u128))))
            {
                values.push(ui.loc.template(
                    "ENGINE_INTEL_TRAIT_PROGRESS",
                    &[
                        ("TRAIT", &ui.loc.resolve(id)),
                        ("XP", &format!("{:.1}", *xp as f64 / 1000.0)),
                        ("NEED", &format!("{:.1}", *cost as f64 / 1000.0)),
                    ],
                ));
            }
            line(ui, canvas, "hoi_14mbs", &values.join(" · "), r.x + 10.0, r.y + 31.0, r.w - 20.0, TextAlign::Left);
        }
        y += r.h + 4.0;
    }
    if view.operatives.len() > 3 {
        btn(ui, canvas, "intel_operatives_prev", "ENGINE_INTEL_PREV", Rect { x, y, w: 150.0, h: 26.0 }, first_operative > 0);
        btn(
            ui,
            canvas,
            "intel_operatives_next",
            "ENGINE_INTEL_NEXT",
            Rect { x: x + w - 150.0, y, w: 150.0, h: 26.0 },
            first_operative + 3 < view.operatives.len(),
        );
        y += 30.0;
    }
    y + 6.0
}

fn draw_candidates(ui: &mut Ui, canvas: &mut Image, view: &IntelligenceView, state: &IntelligenceUi, x: f32, mut y: f32, w: f32) -> f32 {
    // Named candidates (`create_operative_leader` with `bypass_recruitment = no`), three a page.
    let candidates = &view.candidates;
    if candidates.is_empty() {
        return y;
    }
    heading(ui, canvas, "ENGINE_INTEL_CANDIDATES", x, y, w);
    y += 32.0;
    let first = state.candidate_scroll.min(candidates.len().saturating_sub(3));
    for k in candidates.iter().skip(first).take(3) {
        let r = Rect { x, y, w, h: 30.0 };
        box_fill(canvas, r, INK);
        let traits = k.traits.iter().map(|t| ui.loc.resolve(t)).collect::<Vec<_>>().join("、");
        let label = if traits.is_empty() { k.name.clone() } else { format!("{} · {traits}", k.name) };
        btn(
            ui,
            canvas,
            &format!("intel_inspect_candidate_{}", k.id),
            &label,
            Rect { x: r.x + 6.0, y: r.y + 3.0, w: r.w - 182.0, h: 24.0 },
            true,
        );
        let hire = if k.recruitment_days == 0 {
            ui.loc.text("ENGINE_INTEL_HIRE_READY")
        } else {
            ui.loc.template("ENGINE_INTEL_RECRUIT", &[("DAYS", &k.recruitment_days.to_string())])
        };
        btn(ui, canvas, &format!("intel_hire_{}", k.id), &hire, Rect { x: r.x + r.w - 170.0, y: r.y + 3.0, w: 164.0, h: 24.0 }, k.can_hire);
        y += 34.0;
    }
    if first > 0 {
        btn(ui, canvas, "intel_candidates_prev", &ui.loc.text("ENGINE_INTEL_PREV"), Rect { x, y, w: 150.0, h: 26.0 }, true);
    }
    if first + 3 < candidates.len() {
        btn(ui, canvas, "intel_candidates_next", &ui.loc.text("ENGINE_INTEL_NEXT"), Rect { x: x + w - 150.0, y, w: 150.0, h: 26.0 }, true);
    }
    if first > 0 || first + 3 < candidates.len() {
        y += 32.0;
    }
    y + 6.0
}

fn draw_operative_deaths(ui: &mut Ui, canvas: &mut Image, view: &IntelligenceView, x: f32, mut y: f32, w: f32, panel: Rect) -> f32 {
    for death in view.operative_deaths.iter().take(2) {
        if y + 22.0 > panel.y + panel.h - 6.0 {
            break;
        }
        let name =
            death.name.clone().unwrap_or_else(|| ui.loc.template("ENGINE_INTEL_SLOT", &[("N", &(death.slot as u16 + 1).to_string())]));
        let date = format!("{}-{:02}-{:02}", death.date.0, death.date.1, death.date.2);
        let cause = ui.loc.text(if death.suicide { "ENGINE_INTEL_SUICIDE" } else { "ENGINE_INTEL_EXECUTED" });
        let label = ui.loc.template(
            "ENGINE_INTEL_DEATH",
            &[
                ("NAME", &name),
                ("DATE", &date),
                ("CAUSE", &cause),
                ("COUNTRY", &super::labels::country_name(&ui.loc, death.captor.as_ref())),
            ],
        );
        line(ui, canvas, "hoi_14mbs", &label, x + 10.0, y, w - 20.0, TextAlign::Left);
        y += 22.0;
    }
    y
}

impl IntelligenceUi {
    pub fn cycle_covert(&mut self, view: &IntelligenceView, action: &Action) {
        let Some(covert) = &view.coordinated_strike else {
            return;
        };
        self.covert_error = None;
        match action {
            Action::CovertRegion => {
                let mut regions = covert.choices.iter().map(|r| r.region).collect::<Vec<_>>();
                regions.sort_unstable();
                regions.dedup();
                self.covert_region = if regions.is_empty() {
                    None
                } else {
                    regions
                        .get(self.covert_region.and_then(|r| regions.iter().position(|n| *n == r)).map_or(0, |i| (i + 1) % regions.len()))
                        .copied()
                };
                self.covert_wing = None;
            }
            Action::CovertMission => {
                self.covert_mission = 1 - u8::from(self.covert_mission == 1);
                self.covert_wing = None;
            }
            Action::CovertWing => {
                let wings = covert
                    .choices
                    .iter()
                    .filter(|r| Some(r.region) == self.covert_region && r.mission == self.covert_mission)
                    .map(|r| r.wing)
                    .collect::<Vec<_>>();
                self.covert_wing = if wings.is_empty() {
                    None
                } else {
                    wings
                        .get(self.covert_wing.and_then(|w| wings.iter().position(|n| *n == w)).map_or(0, |i| (i + 1) % wings.len()))
                        .copied()
                };
            }
            _ => {}
        }
    }
}

pub fn coordinated_prepare_selection(state: &IntelligenceUi) -> Result<(u16, u16, u32, u8), String> {
    let target = state.target.ok_or("ENGINE_INTEL_PICK_TARGET")?;
    let region = state.covert_region.ok_or("ENGINE_COVERT_PICK_REGION")?;
    let wing = state.covert_wing.ok_or("ENGINE_COVERT_PICK_WING")?;
    Ok((target, region, wing, state.covert_mission))
}

#[cfg(test)]
mod tests;
