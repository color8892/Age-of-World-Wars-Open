use super::{
    Alert, air_designer_ui, army_ui, bottom_nav, construction_ui, decision_ui, deployment_ui, diplomacy_ui, division_designer_ui,
    doctrine_ui, draw_alerts, draw_view_box, event_ui, faction_ui, focus_ui, intelligence_ui, logistics_ui, minimap_rect, mio_ui,
    naval_designer_ui, navy_air_ui, occupation_ui, officer_ui, politics_ui, production_ui, research_ui, state_ui, tank_designer_ui,
    tension_ui, trade_ui, war_ui,
};
use crate::assets::{self, gui::Element, image::Image, ui::Ui};
use crate::game_data::GameData;
use crate::render::Snapshot;
use std::collections::HashMap;

/// What the game's panels show from the simulation (see `compose_overlay`).
pub(super) struct PanelData<'a> {
    pub(super) snap: &'a Snapshot,
    pub(super) player: u16,
    pub(super) prod: &'a production_ui::ProductionUi,
    pub(super) production: crate::view::economy_ui::ProductionPanel,
    pub(super) designers: crate::query::designers::DesignerQueries<'a>,
    pub(super) naval_designers: crate::query::naval_designer::NavalDesignerQueries<'a>,
    pub(super) research: &'a research_ui::ResearchUi,
    pub(super) tech: &'a crate::tech::TechData,
    pub(super) events: &'a crate::events::EventData,
    pub(super) game_data: &'a GameData,
    pub(super) event_scroll: usize,
    pub(super) politics: Option<(politics_ui::Politics<'a>, &'a politics_ui::PoliticsUi)>,
    pub(super) deploy: Option<(&'a deployment_ui::DeploymentUi, &'a crate::units_data::UnitData)>,
    pub(super) designer: Option<(&'a division_designer_ui::DesignerUi, &'a crate::units_data::UnitData)>,
    pub(super) construction:
        Option<(&'a construction_ui::ConstructionUi, &'a dyn Fn(u32) -> String, crate::query::catalog_construction::Panel)>,
    pub(super) diplomacy: Option<diplomacy_ui::Diplo<'a>>,
    /// The player's flag (the logistics panel shows it).
    pub(super) player_flag: Option<std::rc::Rc<Image>>,
    pub(super) decisions: Option<(&'a decision_ui::DecisionUi, &'a crate::decisions::DecisionData)>,
    /// The trade panel: its state and the seller rows for the tab shown.
    pub(super) trade: Option<(&'a trade_ui::TradeUi, Vec<trade_ui::Row>)>,
    /// The officer corps: which office's candidates are listed.
    pub(super) officers: Option<&'a officer_ui::OfficerUi>,
    pub(super) spirits: Vec<crate::sim::MilitarySpiritOption>,
    /// The player's faction, if it belongs to one.
    pub(super) faction: Option<faction_ui::Faction>,
    /// The player's wars, while it is at war.
    pub(super) war: Option<war_ui::War>,
    /// The player's occupied territories, while it occupies any.
    pub(super) occupation: Option<occupation_ui::Occupation>,
    /// The world-tension window: its state and the rows to show.
    pub(super) tension: Option<(&'a tension_ui::TensionUi, Vec<tension_ui::Row>)>,
    /// The player's grand doctrines.
    pub(super) doctrine: Option<doctrine_ui::Doctrine>,
    /// Local intelligence-agency controls and their simulation state.
    pub(super) intelligence: Option<(crate::view::government::IntelligenceView, &'a intelligence_ui::IntelligenceUi)>,
    /// The state the map was clicked on, for the state view.
    pub(super) state_view: Option<state_ui::StateInfo>,
    pub(super) state_detail_page: usize,
    /// The player's fleets and air wings.
    pub(super) navy_air: Option<navy_air_ui::NavyAir>,
    /// The army view's headline numbers.
    pub(super) army: Option<army_ui::Army>,
    /// The player's armies and commanders, for the army panel's own section.
    pub(super) armies: Option<army_ui::Armies>,
    /// The army whose commander picker is open, if any.
    pub(super) army_picking: Option<u32>,
    pub(super) army_scroll: usize,
    pub(super) general_scroll: usize,
    /// The army whose army-group picker is open, if any.
    pub(super) group_picking: Option<u32>,
    /// The army group whose field-marshal picker is open, if any.
    pub(super) marshal_picking: Option<u32>,
    /// Shared page offset for the mutually exclusive group and marshal pickers.
    pub(super) other_picker_scroll: usize,
    /// Page offset for the army-group list itself.
    pub(super) group_list_scroll: usize,
}

/// The game's UI drawn with its own art into a transparent window-sized image:
/// the open panel (if any), then the top bar over it. Also records the
/// clickable areas in ui.hits.
pub(super) fn compose_overlay(
    ui: &mut Ui,
    windows: &HashMap<String, Element>,
    panel: Option<&str>,
    values: &[(&str, String)],
    (w, h): (u32, u32),
    view: Option<[f32; 4]>,
    alert_list: &[Alert],
    focus: Option<&focus_ui::FocusView>,
    data: Option<PanelData>,
) -> Image {
    for (name, text) in values {
        ui.text_overrides.insert((*name).to_owned(), text.clone());
    }
    if let Some(d) = &data {
        match panel {
            Some(production_ui::PANEL) => production_ui::set_summary(ui, d.snap, d.player),
            Some(research_ui::PANEL) => research_ui::set_summary(ui, d.snap, d.player, d.research),
            Some(construction_ui::PANEL) => construction_ui::set_summary(ui, d.snap, d.construction.as_ref().map(|(_, _, c)| c)),
            Some(logistics_ui::PANEL) => logistics_ui::set_summary(ui, d.snap, d.player),
            Some(trade_ui::PANEL) => trade_ui::set_summary(ui, d.snap),
            Some(faction_ui::PANEL) => {
                if let Some(f) = &d.faction {
                    faction_ui::set_summary(ui, f);
                }
            }
            Some(war_ui::PANEL) => {
                if let Some(w) = &d.war {
                    war_ui::set_summary(ui, w);
                }
            }
            Some(state_ui::PANEL) => {
                if let Some(sv) = &d.state_view {
                    state_ui::set_summary(ui, sv);
                }
            }
            Some(army_ui::PANEL) => {
                if let Some(a) = &d.army {
                    army_ui::set_summary(ui, a);
                }
            }
            _ => {}
        }
    }
    // The technology tree replaces the research panel while it is open.
    let tree = data.as_ref().is_some_and(|d| d.research.tree_open) && panel == Some(research_ui::PANEL);
    let panel = if tree { None } else { panel };
    if windows.contains_key("bottombar") {
        bottom_nav::sync(ui, panel);
    }
    // The politics panel is a copy of its window with the leader and focus set.
    let politics_window = match (&data, panel, windows.get(politics_ui::PANEL)) {
        (Some(PanelData { politics: Some(_), .. }), Some(politics_ui::PANEL), _) => None,
        _ => match (&data, panel, windows.get(diplomacy_ui::PANEL)) {
            (Some(PanelData { diplomacy: Some(d), .. }), Some(diplomacy_ui::PANEL), Some(win)) => Some(diplomacy_ui::prepare(ui, win, d)),
            _ => None,
        },
    };
    // The trade panel is a copy of its window with its card and tab
    // containers renamed (see `trade_ui::prepare_window`).
    let trade_window = match (&data, panel, windows.get(trade_ui::PANEL)) {
        (Some(PanelData { trade: Some(_), .. }), Some(trade_ui::PANEL), Some(win)) => Some(trade_ui::prepare_window(ui, win)),
        _ => None,
    };
    // The doctrine view is a copy of its window with the chosen folder's
    // grand doctrine filled in.
    let doctrine_window = match (&data, panel, windows.get(doctrine_ui::PANEL)) {
        (Some(PanelData { doctrine: Some(d), .. }), Some(doctrine_ui::PANEL), Some(win)) => Some(doctrine_ui::prepare_window(ui, win, d)),
        _ => None,
    };
    let occupation_window = if panel == Some(occupation_ui::PANEL) {
        windows.get(occupation_ui::PANEL).map(|win| occupation_ui::window(win, data.as_ref().and_then(|d| d.occupation.as_ref())))
    } else {
        None
    };
    let designer_window = if panel == Some(division_designer_ui::PANEL) {
        if let Some(PanelData { designer: Some((state, _)), .. }) = &data {
            ui.text_overrides.insert("division_title".into(), state.draft.name.clone());
            ui.text_overrides.insert("save_button".into(), "保存编制".into());
            // The checkbox's second frame is its ticked state.
            ui.frame_overrides.insert("foreign_equipment_allowed_button".into(), if state.draft.foreign_equipment { 2 } else { 1 });
        }
        windows.get(division_designer_ui::PANEL).map(|original| {
            let mut window = division_designer_ui::window(original);
            if data.as_ref().is_some_and(|d| d.designer.as_ref().is_some_and(|(state, _)| state.models.is_some())) {
                window.children.retain(|c| matches!(c.name.as_str(), "Background" | "division_title" | "close_button"));
            }
            window
        })
    } else {
        None
    };
    ui.clear_controls();
    if panel == Some(deployment_ui::PANEL) {
        deployment_ui::prepare(ui);
    }
    if panel == Some(decision_ui::PANEL) {
        decision_ui::prepare(ui);
    }
    if panel == Some(officer_ui::PANEL) {
        officer_ui::prepare(ui);
    }
    if panel == Some(army_ui::PANEL) {
        army_ui::prepare(ui);
    }
    if panel == Some(faction_ui::PANEL) {
        faction_ui::prepare(ui);
    }
    if panel == Some(war_ui::PANEL) {
        war_ui::prepare(ui);
    }
    if panel == Some(occupation_ui::PANEL) {
        occupation_ui::prepare(ui, data.as_ref().and_then(|d| d.occupation.as_ref()));
    }
    if panel == Some(doctrine_ui::PANEL) {
        doctrine_ui::prepare(ui);
    }
    if panel == Some(state_ui::PANEL) {
        state_ui::prepare(ui);
    }
    if panel == Some(tension_ui::PANEL) {
        tension_ui::prepare(ui);
    }
    if panel == Some(intelligence_ui::PANEL) {
        intelligence_ui::prepare(ui);
    }
    if panel == Some(navy_air_ui::NAVY_PANEL) {
        ui.clickable.insert("detailed_fleet_box".into());
    }
    if panel == Some(navy_air_ui::AIR_PANEL) {
        ui.clickable.insert("air_group_view_entries".into());
    }
    let mut canvas = Image::new(w, h);
    let screen = assets::ui::Rect { x: 0.0, y: 0.0, w: w as f32, h: h as f32 };
    // The centered designer reaches the toolbar at smaller window sizes.
    // Draw this modal after the toolbar so its title and close button stay usable.
    let designer_on_top = panel == Some(division_designer_ui::PANEL);
    for name in [
        Some("mini_map_interface"),
        Some("MapmodesInterface_Ingame"),
        if designer_on_top { Some("topbar") } else { panel },
        if designer_on_top { panel } else { Some("topbar") },
        Some("bottombar"),
    ]
    .into_iter()
    .flatten()
    {
        let window = if name == politics_ui::PANEL || name == diplomacy_ui::PANEL {
            politics_window.as_ref()
        } else if name == trade_ui::PANEL {
            trade_window.as_ref()
        } else if name == doctrine_ui::PANEL {
            doctrine_window.as_ref()
        } else if name == occupation_ui::PANEL {
            occupation_window.as_ref()
        } else if name == division_designer_ui::PANEL {
            designer_window.as_ref()
        } else {
            None
        };
        // The politics panel draws itself (`politics_ui::draw`).
        let own_politics = name == politics_ui::PANEL && matches!(&data, Some(PanelData { politics: Some(_), .. }));
        let own_intelligence = name == intelligence_ui::PANEL && matches!(&data, Some(PanelData { intelligence: Some(_), .. }));
        if !own_politics
            && !own_intelligence
            && let Some(e) = window.or_else(|| windows.get(name))
        {
            ui.draw_element(&mut canvas, e, screen);
        }
        if name == politics_ui::PANEL
            && let Some(PanelData { politics: Some((p, state)), .. }) = &data
        {
            politics_ui::draw(ui, &mut canvas, windows, p, state);
        }
        if name == deployment_ui::PANEL
            && let Some(PanelData { snap, player, deploy: Some((state, units)), .. }) = &data
        {
            deployment_ui::draw(ui, &mut canvas, windows, snap, *player, units, state);
        }
        if name == division_designer_ui::PANEL
            && let Some(PanelData { designer: Some((state, units)), snap, player, game_data, designers, .. }) = &data
        {
            division_designer_ui::draw(
                ui,
                &mut canvas,
                state,
                division_designer_ui::DesignerData::new(
                    units,
                    snap.templates.get(*player as usize).map(Vec::as_slice).unwrap_or(&[]),
                    &game_data.defines,
                    snap.army_experience.get(*player as usize).copied().unwrap_or(0),
                    &game_data.tech,
                    snap.researched.get(*player as usize).map(Vec::as_slice).unwrap_or(&[]),
                    Some(*designers),
                ),
            );
        }
        if name == decision_ui::PANEL
            && let Some(PanelData { snap, decisions: Some((state, dd)), .. }) = &data
        {
            decision_ui::draw(ui, &mut canvas, windows, snap, dd, state);
        }
        if name == trade_ui::PANEL
            && let Some(PanelData { snap, trade: Some((state, rows)), .. }) = &data
        {
            trade_ui::draw(ui, &mut canvas, windows, snap, rows, state);
        }
        if name == officer_ui::PANEL
            && let Some(PanelData { snap, officers: Some(state), game_data, spirits, .. }) = &data
        {
            officer_ui::draw(ui, &mut canvas, windows, snap, &game_data.characters, &game_data.idea_data, state);
            officer_ui::draw_spirits(ui, &mut canvas, spirits, state);
        }
        if name == faction_ui::PANEL
            && let Some(PanelData { faction: Some(f), .. }) = &data
        {
            faction_ui::draw(ui, &mut canvas, windows, f);
        }
        if name == war_ui::PANEL
            && let Some(PanelData { war: Some(w), .. }) = &data
        {
            war_ui::draw(ui, &mut canvas, windows, w);
        }
        if name == occupation_ui::PANEL
            && let Some(PanelData { occupation: Some(o), .. }) = &data
        {
            occupation_ui::draw(ui, &mut canvas, windows, o);
        }
        if name == doctrine_ui::PANEL
            && let Some(PanelData { doctrine: Some(d), .. }) = &data
        {
            doctrine_ui::draw(ui, &mut canvas, windows, d);
        }
        if name == state_ui::PANEL
            && let Some(PanelData { state_view: Some(sv), state_detail_page, .. }) = &data
        {
            state_ui::draw(ui, &mut canvas, windows, sv, *state_detail_page);
        }
        if name == tension_ui::PANEL
            && let Some(PanelData { tension: Some((state, rows)), .. }) = &data
        {
            tension_ui::draw(ui, &mut canvas, windows, rows, state);
        }
        if name == intelligence_ui::PANEL
            && let Some(PanelData { intelligence: Some((panel, state)), .. }) = &data
        {
            intelligence_ui::draw(ui, &mut canvas, windows, panel, state);
        }
        if name == army_ui::PANEL
            && let Some(PanelData {
                armies: Some(a),
                army_picking,
                army_scroll,
                general_scroll,
                group_picking,
                marshal_picking,
                other_picker_scroll,
                group_list_scroll,
                ..
            }) = &data
        {
            army_ui::draw_armies(
                ui,
                &mut canvas,
                a,
                *army_picking,
                *group_picking,
                *marshal_picking,
                *army_scroll,
                *general_scroll,
                *other_picker_scroll,
                *group_list_scroll,
            );
            army_ui::draw_tactics(ui, &mut canvas, &a.tactics);
        }
        if name == navy_air_ui::NAVY_PANEL
            && let Some(PanelData { navy_air: Some(n), .. }) = &data
        {
            navy_air_ui::draw_navy(ui, &mut canvas, windows, n);
        }
        if name == navy_air_ui::AIR_PANEL
            && let Some(PanelData { navy_air: Some(n), .. }) = &data
        {
            navy_air_ui::draw_air(ui, &mut canvas, windows, n);
        }
        if name == logistics_ui::PANEL
            && let Some(d) = &data
        {
            logistics_ui::draw(ui, &mut canvas, windows, d.snap, d.player, d.player_flag.clone(), d.prod.logistics_page);
        }
        if name == diplomacy_ui::PANEL
            && let Some(PanelData { diplomacy: Some(d), .. }) = &data
        {
            diplomacy_ui::draw(ui, &mut canvas, windows, d);
        }
        if name == construction_ui::PANEL
            && let Some(PanelData { snap, construction: Some((state, names, catalog)), .. }) = &data
        {
            construction_ui::draw(ui, &mut canvas, windows, snap, *names, state, catalog);
        }
        if let Some(d) = &data {
            if name == production_ui::PANEL {
                production_ui::draw(ui, &mut canvas, windows, production_ui::ProductionData { state: d.prod, panel: &d.production });
            } else if name == research_ui::PANEL {
                if d.research.facilities_open {
                    research_ui::draw_facilities(ui, &mut canvas, d.snap, &d.research.projects);
                } else {
                    research_ui::draw_slots(ui, &mut canvas, windows, d.snap, d.player, d.tech, &d.designers, d.research);
                }
            }
        }
        if name == "MapmodesInterface_Ingame"
            && tree
            && let Some(d) = &data
        {
            research_ui::draw_tree(ui, &mut canvas, windows, d.snap, d.player, d.tech, d.research);
        }
        if name == "mini_map_interface"
            && let (Some(v), Some(mm)) = (view, minimap_rect(ui))
        {
            draw_view_box(&mut canvas, mm, v);
        }
    }
    if let (Some("nationalfocusview"), Some(v)) = (panel, focus) {
        let hovered = ui.hovered.clone();
        focus_ui::draw(ui, &mut canvas, v, hovered.as_deref(), (w, h));
    }
    draw_alerts(ui, &mut canvas, windows, alert_list);
    if let Some(d) = &data {
        if panel == Some(production_ui::PANEL)
            && let Some(state) = &d.prod.tank
        {
            tank_designer_ui::draw(ui, &mut canvas, state, &d.designers);
        }
        if panel == Some(production_ui::PANEL)
            && let Some(state) = &d.prod.air
        {
            air_designer_ui::draw(ui, &mut canvas, state, &d.designers);
        }
        if panel == Some(production_ui::PANEL)
            && let Some(state) = &d.prod.naval
        {
            naval_designer_ui::draw(ui, &mut canvas, state, &d.naval_designers);
        }
        if panel == Some(production_ui::PANEL)
            && let Some(state) = &d.prod.mio
        {
            mio_ui::draw(ui, &mut canvas, state, &d.designers.mio_line_management(state.selected.as_deref(), state.assignment_line));
        }
        event_ui::draw(ui, &mut canvas, windows, d.snap, d.events, d.game_data, d.player, d.event_scroll);
    }
    canvas
}
