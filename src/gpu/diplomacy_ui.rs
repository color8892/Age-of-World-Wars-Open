//! The diplomacy panel (`countrydiplomacyview.gui`) for one country: its
//! flag, leader, government, focus, spirits and estimated strength, and the
//! diplomatic actions the player can take towards it. Clicking a country on
//! the map while the panel is open shows that country, as in the game.
use crate::sim::CountryId;

use super::frontend::CountryInfo;
use super::ui_helpers::{find_mut, keyed, layout_of};
use crate::assets::gui::{Element, Len};
use crate::assets::image::Image;
use crate::assets::ui::{Rect, Ui};
use crate::diplomacy::RequestKind;
use crate::game_data::PARTIES;
use crate::render::Snapshot;
use crate::sim::diplo;
use std::collections::HashMap;
use std::rc::Rc;

/// The panel's window name.
pub const PANEL: &str = "countrydiplomacyview";

/// Elements for what the engine does not have: opinion, factions shown by
/// name, relations, trade, intelligence, the country list and its tabs.
const HIDDEN: &[&str] = &[
    "faction",
    "opinion_info",
    "tabs_background",
    "relations_tab_button",
    "info_tab_button",
    "relations_info",
    "ideas_info",
    "trade_info",
    "intel_ledger_container",
    "show_national_goal_button",
    "estimated_enemy_force_info",
    "top_filter_window",
    "filters",
    "player_info_box",
    "opinion_bg1",
    "opinion_bg2",
    "our_opinion",
    "their_opinion",
    "accept_icon",
];

/// The parts shown only in one of the panel's two modes: the country list
/// (the player's own diplomacy) or one country's details.
const LIST_ONLY: &[&str] = &["country_list", "diplomacy_title"];
const DETAIL_ONLY: &[&str] = &["country_info"];

/// Countries in the list at once.
pub const LIST_ROWS: usize = 18;

/// The list's first row shown.
#[derive(Default)]
pub struct DiplomacyUi {
    pub scroll: usize,
    pub action_scroll: usize,
}

pub fn hide_unsupported(ui: &mut Ui) {
    for name in HIDDEN {
        ui.hidden.insert((*name).into());
    }
}

/// Everything the panel shows about the country.
pub struct Diplo<'a> {
    pub snap: &'a Snapshot,
    pub panel: &'a crate::view::government::DiplomacyView,
    pub action_scroll: usize,
    pub player: u16,
    pub target: u16,
    pub tag: &'a str,
    pub info: &'a CountryInfo,
    pub flag: Option<Rc<Image>>,
    pub focus: Option<&'a crate::focus::FocusTree>,
    pub ideas: &'a crate::ideas_data::IdeaData,
    pub colors: [[u8; 3]; 4],
    /// In the list mode (target is the player): the rows shown, as
    /// (country, name, flag).
    pub list: Vec<(u16, String, Option<Rc<Image>>)>,
}

/// The panel with the country filled in (a copy of the window), its texts
/// set, and the containers filled after drawing made to report their layout.
pub fn prepare(ui: &mut Ui, window: &Element, d: &Diplo) -> Element {
    let mut w = window.clone();
    let list = d.target == d.player;
    for name in LIST_ONLY {
        if list {
            ui.hidden.remove(*name)
        } else {
            ui.hidden.insert((*name).into())
        };
    }
    for name in DETAIL_ONLY {
        if list {
            ui.hidden.insert((*name).into())
        } else {
            ui.hidden.remove(*name)
        };
    }
    if list {
        ui.clickable.insert("countries_grid".into());
        return w;
    }
    let t = d.target as usize;
    let snap = d.snap;
    let name = super::labels::country_name(&ui.loc, d.panel.appearance.as_ref());
    let party_name = PARTIES.get(snap.ideology.get(t).copied().unwrap_or_default() as usize).copied().unwrap_or("neutrality");
    let party = format!("{}_{}_party", d.tag, party_name);
    let set = |ui: &mut Ui, k: &str, v: String| {
        ui.text_overrides.insert(k.to_owned(), v);
    };
    set(ui, "country_name", name);
    set(ui, "leader_name", d.info.leader.as_ref().map_or(String::new(), |(n, _)| ui.loc.resolve(n)));
    set(ui, "party_name", party);
    set(ui, "ideology_name", ui.loc.resolve(&d.info.ideology));
    set(ui, "ruling_party_info/elections", ui.loc.resolve(if d.info.elections { "TRIGGER_HAS_ELECTIONS" } else { "POLITICS_NOELECTIONS" }));
    set(ui, "stability_value", format!("{}%", snap.stability.get(t).copied().unwrap_or(0) / 10));
    set(ui, "war_support_value", format!("{}%", snap.war_support.get(t).copied().unwrap_or(0) / 10));
    let (civ, mil) = snap.factories.get(t).copied().unwrap_or((0, 0));
    set(ui, "estimated_military_forces", d.panel.divisions.to_string());
    set(ui, "estimated_navy_forces", snap.ships.get(t).copied().unwrap_or(0).to_string());
    set(ui, "estimated_airforce", (snap.fighters.get(t).copied().unwrap_or(0) + snap.cas.get(t).copied().unwrap_or(0)).to_string());
    set(ui, "estimated_civil_industry_size", civ.to_string());
    set(ui, "estimated_mil_industry_size", mil.to_string());
    if let Some(flag) = &d.flag {
        ui.image_overrides.insert("diplo_country_flag".into(), flag.clone());
    }
    if let Some(icon) = find_mut(&mut w, "ideology_icon") {
        icon.sprite = Some(format!("GFX_ideology_{party_name}_group"));
    }
    if let Some((_, portrait)) = &d.info.leader {
        super::frontend::portrait(ui, &mut w, "leader_portrait", portrait);
    }
    // The focus under way.
    match snap
        .focus_current
        .get(t)
        .copied()
        .flatten()
        .and_then(|(f, days)| d.focus.and_then(|tree| tree.focuses.get(f as usize)).map(|focus| (focus, days)))
    {
        Some((focus, days)) => {
            set(ui, "national_focus_label", ui.loc.resolve(&focus.id));
            if let Some(icon) = find_mut(&mut w, "goal_icon") {
                icon.sprite = Some(focus.icon.clone());
            }
            if let Some(bar) = find_mut(&mut w, "progress")
                && let Len::Px(full) = bar.size.0
            {
                bar.size.0 = Len::Px(full.max(1.0) * (days as f32 / focus.days.max(1) as f32).min(1.0));
            }
        }
        _ => {
            set(ui, "national_focus_label", String::new());
            for n in ["goal_icon", "progress"] {
                if let Some(e) = find_mut(&mut w, n) {
                    e.sprite = None;
                }
            }
        }
    }
    for c in ["actions_grid", "national_spirit_ideas_grid", "chart"] {
        ui.clickable.insert(c.into());
    }
    w
}

/// The actions available towards the country, the spirits and the chart
/// (after the panel has been drawn).
pub fn draw(ui: &mut Ui, canvas: &mut Image, windows: &HashMap<String, Element>, d: &Diplo) {
    if d.target == d.player {
        draw_list(ui, canvas, windows, d);
        return;
    }
    let actions = layout_of(ui, "actions_grid");
    let spirits = layout_of(ui, "national_spirit_ideas_grid");
    let chart = layout_of(ui, "chart");
    for c in ["actions_grid", "national_spirit_ideas_grid", "chart"] {
        ui.clickable.remove(c);
    }
    let t = d.target as usize;
    let snap = d.snap;

    if let Some(r) = chart {
        let pop = snap.popularity.get(t).copied().unwrap_or([0.0, 0.0, 0.0, 1.0]);
        super::politics_ui::pie(canvas, Rect { x: r.x, y: r.y, w: r.w.max(60.0), h: r.h.max(60.0) }, &pop, &d.colors);
    }

    if let Some(at) = spirits {
        for (i, id) in d.panel.spirit_keys.iter().take(6).enumerate() {
            let pic = d.ideas.ideas.get(id).and_then(|x| x.picture.clone()).unwrap_or_else(|| id.clone());
            ui.draw_sprite(canvas, &format!("GFX_idea_{pic}"), 1, Rect { x: at.x + 43.0 * i as f32, y: at.y, w: 40.0, h: 46.0 });
        }
    }

    // Actions towards another country: justify (or stop justifying) a war
    // goal, and declare war with one. Ones not possible now are marked.
    let (Some(at), Some(entry)) = (actions, windows.get("diplomacy_action_entry")) else { return };
    if d.target == d.player {
        return;
    }
    let f = snap.diplo.get(t).copied().unwrap_or(0);
    let justify = if f & diplo::JUSTIFYING != 0 {
        let left = snap.justify_ready.map_or(0, |(_, left)| left);
        ("dipl_cancel_justify", ui.loc.template("ENGINE_JUSTIFY_LEFT", &[("DAYS", &left.to_string())]), String::new(), true)
    } else if f & diplo::WARGOAL != 0 {
        ("dipl_justify", "已有戰爭目標".to_owned(), String::new(), false)
    } else {
        ("dipl_justify", "正当化战争目标".to_owned(), "50".to_owned(), f & diplo::CAN_JUSTIFY != 0)
    };
    let war = ("dipl_declare", ui.loc.resolve("DIPLOMACY_WAR_TITLE"), String::new(), f & diplo::CAN_DECLARE != 0);
    let guarantee = if d.panel.guaranteed {
        ("dipl_guarantee", "撤销独立保障".to_owned(), String::new(), true)
    } else {
        ("dipl_guarantee", "保障独立".to_owned(), "25".to_owned(), d.panel.guarantee_allowed)
    };
    let mut actions = vec![justify, war, guarantee];
    let english = ui.loc.language == "english";
    actions.push((
        if d.panel.embargoed { "dipl_embargo_off" } else { "dipl_embargo_on" },
        if english {
            if d.panel.embargoed { "Lift embargo" } else { "Embargo" }
        } else {
            if d.panel.embargoed { "解除禁運" } else { "實施禁運" }
        }
        .into(),
        d.panel
            .embargo_toggle
            .as_ref()
            .err()
            .cloned()
            .unwrap_or_else(|| format!("PP {:.1}", d.panel.embargo_cost_hundredths as f64 / 100.0)),
        d.panel.embargo_toggle.is_ok(),
    ));
    actions.push((
        if d.panel.improving_relations { "dipl_improve_off" } else { "dipl_improve_on" },
        if english {
            if d.panel.improving_relations { "End relations drive" } else { "Improve relations" }
        } else {
            if d.panel.improving_relations { "停止改善關係" } else { "改善關係" }
        }
        .into(),
        d.panel.improve_relations_toggle.as_ref().err().cloned().unwrap_or_else(|| {
            format!(
                "PP {:.1} / {:.1}{}",
                d.panel.improve_relations_cost_hundredths as f64 / 100.0,
                d.panel.improve_relations_daily_hundredths as f64 / 100.0,
                if english { "/day" } else { "／日" }
            )
        }),
        d.panel.improve_relations_toggle.is_ok(),
    ));
    actions.push((
        "dipl_send_volunteers",
        format!("Send selected divisions as volunteers (limit {})", d.panel.volunteer_limit),
        String::new(),
        d.panel.volunteers_send_allowed,
    ));
    if d.panel.volunteers_sent {
        actions.push(("dipl_recall_volunteers", "Recall volunteers".into(), String::new(), true));
    }
    // Air volunteers (docs/air.md#air-volunteers): lend the first wing that qualifies, recall the lent ones.
    let english = ui.loc.language.contains("english");
    actions.push((
        "dipl_send_air_volunteers",
        match (english, d.panel.air_volunteer_planes) {
            (true, Some(n)) => format!("Send an air wing as volunteers ({n} planes)"),
            (true, None) => "Send an air wing as volunteers".into(),
            (false, Some(n)) => format!("派遣空軍志願聯隊（{n} 架）"),
            (false, None) => "派遣空軍志願聯隊".into(),
        },
        String::new(),
        d.panel.air_volunteer_wing.is_some(),
    ));
    if !d.panel.air_volunteers_lent.is_empty() {
        let n = d.panel.air_volunteers_lent.len();
        actions.push((
            "dipl_recall_air_volunteers",
            if english { format!("Recall air volunteers ({n} wings)") } else { format!("召回空軍志願聯隊（{n} 個）") },
            String::new(),
            true,
        ));
    }
    actions.push((
        "dipl_kick_faction",
        "Expel from faction".into(),
        d.panel.kick_faction.as_ref().err().cloned().unwrap_or_default(),
        d.panel.kick_faction.is_ok(),
    ));
    if let Some((year, month, day)) = d.panel.pact_until {
        let date = format!("{year}.{month:02}.{day:02}");
        actions.push(("dipl_pact_info", ui.loc.template("ENGINE_NAP_UNTIL", &[("DATE", &date)]), String::new(), false));
        let allowed = d.panel.pact_break;
        actions.push(("dipl_break_non_aggression", ui.loc.text("ENGINE_NAP_BREAK"), String::new(), allowed.is_ok()));
        if let Err(reason) = allowed {
            actions.push(("dipl_pact_reason", nap_refusal(&ui.loc, reason), String::new(), false));
        }
    }
    for (kind, button, label) in [
        (RequestKind::MilitaryAccess, "dipl_request_access", "请求军事通行"),
        (RequestKind::NonAggression, "dipl_request_non_aggression", "互不侵犯条约"),
        (RequestKind::FactionInvite, "dipl_request_faction_invite", "邀请加入阵营"),
        (RequestKind::FactionJoin, "dipl_request_faction_join", "申请加入阵营"),
        (RequestKind::WhitePeace, "dipl_request_white_peace", "提议无条件和平"),
        (RequestKind::Attache, "dipl_send_attache", "派遣軍事顧問"),
        (RequestKind::LendLease, "dipl_request_lend_lease", "請求對方租借"),
    ] {
        let Some(request) = d.panel.requests.iter().find(|r| r.kind == kind) else { continue };
        let can_send = request.allowed;
        let feedback = request.feedback.map(|accepted| if accepted { "（已接受）" } else { "（已拒絕）" }).unwrap_or("");
        if can_send || !feedback.is_empty() {
            actions.push((button, format!("{label}{feedback}"), String::new(), can_send));
        }
    }
    if let Some(kind) = d.panel.incoming {
        actions.push(("dipl_incoming", format!("收到請求：{}", kind.label()), String::new(), false));
        actions.push(("dipl_accept", "接受请求".into(), String::new(), true));
        actions.push(("dipl_reject", "拒绝请求".into(), String::new(), true));
    }
    if d.panel.attache_sent {
        actions.push(("dipl_recall_attache", "召回軍事顧問".to_owned(), String::new(), true));
    }
    // Lend-lease: shown while the target is at war; dimmed with the world tension reason.
    match d.panel.lend_lease {
        Ok(()) => actions.push((
            "dipl_lend_lease",
            if d.panel.lend_leasing { "調整租借（按庫存比例）" } else { "租借裝備（按庫存比例）" }.to_owned(),
            String::new(),
            true,
        )),
        Err(crate::sim::LendLeaseError::Tension) => {
            actions.push(("dipl_lend_lease", "租借裝備（世界緊張度不足）".to_owned(), String::new(), false))
        }
        Err(_) => {}
    }
    if d.panel.lend_leasing {
        actions.push(("dipl_cancel_lend_lease", "停止租借".to_owned(), String::new(), true));
    }
    if d.panel.release_states > 0 {
        let n = d.panel.release_states;
        actions.push(("dipl_release", format!("釋放為獨立國家（{n} 個州）"), String::new(), true));
        actions.push(("dipl_release_puppet", format!("釋放為傀儡（{n} 個州）"), String::new(), true));
    }
    if let Some(enemy) = d.panel.callable_enemy {
        actions.push(("dipl_call_ally", format!("召集參戰（對 {}）", enemy), String::new(), true));
    }
    let mut actions: Vec<_> = actions.into_iter().map(|(button, name, cost, ok)| (button.to_owned(), name, cost, ok)).collect();
    for (folder, enabled, blocked) in &d.panel.faction_sharing {
        actions.push((
            format!("dipl_faction_sharing_{folder}"),
            format!("Faction doctrine {folder}: {}", if *enabled { "disable sharing" } else { "unlock/enable sharing" }),
            blocked.clone().unwrap_or_default(),
            blocked.is_none(),
        ));
    }
    for (id, name) in &d.panel.faction_theaters {
        actions.push((
            format!("dipl_faction_theater_remove_{id}"),
            format!("Remove faction theater #{id}: {}", ui.loc.resolve(name)),
            String::new(),
            true,
        ));
    }
    for m in &d.panel.missile_lend_lease {
        let name = ui.loc.resolve(&m.name);
        actions.push((
            format!("dipl_missile_info_{}", m.model),
            format!("{name} #{} · 庫存 {} / 欠貨 {} / 在途 {}", m.model, m.stock, m.pending, m.sailing),
            String::new(),
            false,
        ));
        if let Some(reason) = &m.blocked {
            actions.push((format!("dipl_missile_block_{}", m.model), reason.clone(), String::new(), false));
        }
        actions.push((
            format!("dipl_missile_once_{}", m.model),
            format!("租借 {name} · 1枚（一次）"),
            String::new(),
            m.blocked.is_none() && m.stock > 0,
        ));
        if m.producing {
            actions.push((
                format!("dipl_missile_daily_{}", m.model),
                format!("租借 {name} · 每日產量10%"),
                String::new(),
                m.blocked.is_none(),
            ));
        }
    }
    let scroll = d.action_scroll.min(actions.len().saturating_sub(1));
    let mut refusal_tooltip = None;
    for (i, (button, name, cost, ok)) in actions.into_iter().skip(scroll).enumerate() {
        if at.y + 29.0 * i as f32 + 29.0 > canvas.height as f32 - 18.0 {
            break;
        }
        let key = format!("act{i}");
        let mut e = keyed(entry, &key, &[HIDDEN]);
        if let Some(b) = find_mut(&mut e, &format!("diplo_actions_entry_bg_{key}")) {
            b.name = button.to_owned();
        }
        ui.text_overrides.insert(format!("name_{key}"), name);
        ui.text_overrides.insert(format!("cost_{key}"), cost);
        let r = Rect { x: at.x, y: at.y + 29.0 * i as f32, w: at.w, h: 29.0 };
        ui.draw_element(canvas, &e, r);
        // Actions not possible now are dimmed.
        if !ok {
            super::politics_ui::dim(canvas, r);
            ui.hits.retain(|hit| hit.name != button);
            let reason = match button.as_str() {
                "dipl_justify" => d.panel.justification_error.as_deref(),
                "dipl_declare" => d.panel.declaration_error.as_deref(),
                _ => None,
            };
            if let Some(reason) = reason {
                ui.control_states.insert(button.clone(), (r, false, reason.into()));
                ui.hits.push(crate::assets::ui::Hit { name: button.clone(), rect: r });
                if ui.hovered.as_deref() == Some(button.as_str()) {
                    refusal_tooltip = Some((r, reason));
                }
            }
        }
    }
    if let Some((rect, reason)) = refusal_tooltip {
        super::draw_tooltip(ui, canvas, rect.x, rect.y + rect.h + 4.0, reason);
    }
}

/// The country list: flag, name and the player's standing with each.
fn draw_list(ui: &mut Ui, canvas: &mut Image, windows: &HashMap<String, Element>, d: &Diplo) {
    let grid = layout_of(ui, "countries_grid");
    ui.clickable.remove("countries_grid");
    let (Some(at), Some(entry)) = (grid, windows.get("diplomacy_country_list_country_entry")) else { return };
    for (i, (c, name, flag)) in d.list.iter().enumerate() {
        let y = at.y + 45.0 * i as f32;
        if y + 44.0 > canvas.height as f32 - 10.0 {
            break;
        }
        let key = format!("c{c}");
        let mut e = keyed(entry, &key, &[HIDDEN]);
        e.name = format!("dipl_country_{c}");
        ui.clickable.insert(e.name.clone());
        if let Some(flag) = flag {
            ui.image_overrides.insert(format!("diplolist_country_flag_{key}"), flag.clone());
        }
        if let Some(f) = find_mut(&mut e, &format!("diplolist_country_flag_{key}")) {
            f.size = (Len::Px(41.0), Len::Px(26.0));
        }
        let f = d.snap.diplo.get(*c as usize).copied().unwrap_or(0);
        let standing = if f & diplo::WAR != 0 {
            "交战中"
        } else if f & diplo::ALLY != 0 {
            "盟友"
        } else if f & diplo::WARGOAL != 0 {
            "拥有战争目标"
        } else if f & diplo::JUSTIFYING != 0 {
            "正当化战争目标中"
        } else if f & diplo::TRUCE != 0 {
            "停战"
        } else {
            ""
        };
        ui.text_overrides.insert(format!("name_{key}"), name.clone());
        ui.text_overrides.insert(format!("our_opinion_{key}"), String::new());
        ui.text_overrides.insert(format!("their_opinion_{key}"), String::new());
        ui.text_overrides.insert(format!("relations_{key}"), standing.to_owned());
        ui.draw_element(canvas, &e, Rect { x: at.x, y, w: at.w, h: 44.0 });
    }
}

/// What a click in the panel means.
pub enum Action {
    Embargo(bool),
    ImproveRelations(bool),
    FactionSharing(String),
    FactionTheaterRemove(u32),
    BreakNonAggression,
    Justify,
    CancelJustify,
    Declare,
    Guarantee,
    CallAlly,
    Request(RequestKind),
    RecallAttache,
    SendVolunteers,
    RecallVolunteers,
    SendAirVolunteers,
    RecallAirVolunteers,
    KickFaction,
    LendLease,
    MissileLendLease {
        model: u32,
        amount: u32,
        monthly: bool,
        percent: bool,
        daily: bool,
    },
    CancelLendLease,
    Respond {
        accept: bool,
    },
    Incoming,
    /// Give the country back its core states, as an independent country or a puppet.
    Release {
        puppet: bool,
    },
    Show(u16),
}

pub fn click(button: &str) -> Option<Action> {
    if let Some(folder) = button.strip_prefix("dipl_faction_sharing_") {
        return Some(Action::FactionSharing(folder.into()));
    }
    if let Some(id) = button.strip_prefix("dipl_faction_theater_remove_") {
        return id.parse().ok().map(Action::FactionTheaterRemove);
    }
    if let Some(model) = button.strip_prefix("dipl_missile_once_") {
        let model = model.parse::<u32>().ok().filter(|&id| id > 0)?;
        return Some(Action::MissileLendLease { model, amount: 1, monthly: false, percent: false, daily: false });
    }
    if let Some(model) = button.strip_prefix("dipl_missile_daily_") {
        let model = model.parse::<u32>().ok().filter(|&id| id > 0)?;
        return Some(Action::MissileLendLease { model, amount: 100, monthly: true, percent: true, daily: true });
    }
    Some(match button {
        "dipl_embargo_on" => Action::Embargo(true),
        "dipl_embargo_off" => Action::Embargo(false),
        "dipl_improve_on" => Action::ImproveRelations(true),
        "dipl_improve_off" => Action::ImproveRelations(false),
        "dipl_break_non_aggression" => Action::BreakNonAggression,
        "dipl_justify" => Action::Justify,
        "dipl_cancel_justify" => Action::CancelJustify,
        "dipl_declare" => Action::Declare,
        "dipl_guarantee" => Action::Guarantee,
        "dipl_call_ally" => Action::CallAlly,
        "dipl_request_non_aggression" => Action::Request(RequestKind::NonAggression),
        "dipl_request_access" => Action::Request(RequestKind::MilitaryAccess),
        "dipl_request_faction_invite" => Action::Request(RequestKind::FactionInvite),
        "dipl_request_faction_join" => Action::Request(RequestKind::FactionJoin),
        "dipl_request_white_peace" => Action::Request(RequestKind::WhitePeace),
        "dipl_send_attache" => Action::Request(RequestKind::Attache),
        "dipl_request_lend_lease" => Action::Request(RequestKind::LendLease),
        "dipl_recall_attache" => Action::RecallAttache,
        "dipl_send_volunteers" => Action::SendVolunteers,
        "dipl_recall_volunteers" => Action::RecallVolunteers,
        "dipl_send_air_volunteers" => Action::SendAirVolunteers,
        "dipl_recall_air_volunteers" => Action::RecallAirVolunteers,
        "dipl_kick_faction" => Action::KickFaction,
        "dipl_lend_lease" => Action::LendLease,
        "dipl_cancel_lend_lease" => Action::CancelLendLease,
        "dipl_accept" => Action::Respond { accept: true },
        "dipl_reject" => Action::Respond { accept: false },
        "dipl_incoming" => Action::Incoming,
        "dipl_release" => Action::Release { puppet: false },
        "dipl_release_puppet" => Action::Release { puppet: true },
        b => Action::Show(b.strip_prefix("dipl_country_")?.parse().ok()?),
    })
}

pub fn nap_command(
    allowed: Result<(), crate::sim::NapBreakRefusal>,
    owner: u16,
    target: u16,
) -> Result<crate::sim::Command, crate::sim::NapBreakRefusal> {
    allowed?;
    Ok(crate::sim::Command::Diplomacy(crate::sim::DiplomacyCommand::BreakNonAggression { owner: CountryId(owner), target }))
}

pub fn nap_refusal(loc: &crate::assets::loc::Loc, reason: crate::sim::NapBreakRefusal) -> String {
    use crate::sim::NapBreakRefusal;
    match reason {
        NapBreakRefusal::NoPact => loc.text("ENGINE_NAP_NONE"),
        NapBreakRefusal::Unbreakable { months_left } => loc.template("ENGINE_NAP_LOCKED", &[("MONTHS", &months_left.to_string())]),
        NapBreakRefusal::NoCommonBorder => loc.text("ENGINE_NAP_NO_BORDER"),
        NapBreakRefusal::TooFewForces { own, theirs, needed } => loc.template(
            "ENGINE_NAP_FORCES",
            &[("OWN", &own.to_string()), ("THEIRS", &theirs.to_string()), ("RATIO", &format!("{needed:.1}"))],
        ),
    }
}

#[cfg(test)]
#[path = "diplomacy_ui_unit_tests.rs"]
mod tests;
