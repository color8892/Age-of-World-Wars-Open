//! Player aircraft models. The simulation owns validation, air experience and design creation;
//! this screen drafts an airframe's modules and shows the submission preview.
use crate::assets::{
    gui::TextAlign,
    image::Image,
    ui::{Hit, Rect, Ui},
};
use crate::player::Action;
use crate::query::designers::DesignerQueries;
#[cfg(test)]
use crate::sim::World;
use crate::view::designers::AirDraft;
use std::collections::BTreeMap;

const PAGE: usize = 8;

fn slot_label(ui: &Ui, slot: &str) -> String {
    let key = format!("EQ_MOD_SLOT_{slot}_TITLE");
    let label = ui.loc.resolve(&key);
    if let Some(number) = slot.rsplit_once('_').filter(|(_, n)| n.parse::<u32>().is_ok()).map(|(_, n)| n) {
        if label == key {
            return slot.replace('_', " ");
        }
        if !label.ends_with(number) {
            return format!("{label} {number}");
        }
    }
    if label == key { slot.replace('_', " ") } else { label }
}

#[derive(Clone, Default)]
pub struct AirUi {
    pub draft: AirDraft,
    pub slot: Option<String>,
    pub page: usize,
    pub bases_page: usize,
    pub deriving: bool,
    pub choosing_mio: bool,
    pub editing_name: bool,
}

impl std::ops::Deref for AirUi {
    type Target = AirDraft;
    fn deref(&self) -> &AirDraft {
        &self.draft
    }
}
impl std::ops::DerefMut for AirUi {
    fn deref_mut(&mut self) -> &mut AirDraft {
        &mut self.draft
    }
}

impl AirUi {
    /// The airframes the engine can produce: modular, and fighter, CAS, bomber or transport.
    pub fn airframes(queries: &DesignerQueries<'_>) -> Vec<String> {
        queries.airframes()
    }

    pub fn slots(queries: &DesignerQueries<'_>, airframe: &str) -> Vec<String> {
        queries.air_slots(airframe)
    }

    pub fn open(queries: &DesignerQueries<'_>) -> Self {
        Self { draft: queries.air_open(), ..Default::default() }
    }

    fn select(&mut self, queries: &DesignerQueries<'_>, airframe: &str) {
        self.draft = queries.air_select(airframe);
        self.slot = None;
        self.page = 0;
        self.editing_name = false;
        self.choosing_mio = false;
    }

    /// The submission preview, as the simulation will judge a save.
    pub fn preview(&self, queries: &DesignerQueries<'_>) -> Result<crate::aircraft_design_validation::SubmissionPreview, String> {
        queries.air_preview(&self.draft)
    }

    /// The save action, if the draft can be committed right now; otherwise the loc key of why not.
    pub fn command(&self, queries: &DesignerQueries<'_>) -> Result<Action, String> {
        if self.deriving && self.parent.is_none() {
            return Err("ENGINE_TANK_UNAVAILABLE".into());
        }
        match queries.air_command(&self.draft)? {
            crate::sim::Command::Economy(crate::sim::EconomyCommand::DeriveAircraftDesign { parent, name, modules, mio, .. }) => {
                Ok(Action::AircraftDesign { airframe: None, name, modules, parent: Some(parent), mio })
            }
            crate::sim::Command::Economy(crate::sim::EconomyCommand::CreateAircraftDesignWithMio {
                airframe, name, modules, mio, ..
            }) => Ok(Action::AircraftDesign { airframe: Some(airframe), name, modules, parent: None, mio }),
            crate::sim::Command::Economy(crate::sim::EconomyCommand::CreateAircraftDesign { airframe, name, modules, .. }) => {
                Ok(Action::AircraftDesign { airframe: Some(airframe), name, modules, parent: None, mio: None })
            }
            _ => Err("ENGINE_TANK_INVALID".into()),
        }
    }

    /// The modules that fit a slot (the structure's rules), `empty` first, and whether the
    /// country has the technology.
    pub fn candidates(&self, queries: &DesignerQueries<'_>) -> Vec<(String, bool)> {
        queries.air_candidates(&self.airframe, self.slot.as_deref())
    }

    pub fn click(&mut self, queries: &DesignerQueries<'_>, key: &str) -> Result<Option<Action>, String> {
        match key {
            "air_new" => {
                self.draft = queries.air_open();
                self.deriving = false;
                self.bases_page = 0;
                self.slot = None;
                self.choosing_mio = false;
                self.editing_name = false;
            }
            "air_derive" => {
                self.deriving = true;
                self.bases_page = 0;
                self.slot = None;
                self.choosing_mio = false;
                self.editing_name = false;
                self.draft = queries.air_bases().first().map(|(id, _)| queries.air_parent_choice(*id)).transpose()?.unwrap_or_default();
            }
            "air_mio" => {
                self.choosing_mio = true;
                self.slot = None;
                self.page = 0;
                self.editing_name = false;
            }
            "air_mio_default" => {
                queries.air_mio_selection(&mut self.draft, None)?;
                self.choosing_mio = false;
            }
            "air_name" => self.editing_name = true,
            "air_list_prev" => self.bases_page = self.bases_page.saturating_sub(1),
            "air_list_next" => self.bases_page += 1,
            "air_module_prev" => self.page = self.page.saturating_sub(1),
            "air_module_next" => self.page += 1,
            "air_module_back" => {
                self.slot = None;
                self.choosing_mio = false;
            }
            "air_reset" => {
                if let Some(parent) = self.parent {
                    self.draft = queries.air_parent_choice(parent)?;
                } else {
                    let frame = self.airframe.clone();
                    self.select(queries, &frame);
                }
                self.slot = None;
                self.choosing_mio = false;
                self.editing_name = false;
            }
            "air_save" => return self.command(queries).map(Some),
            _ => {
                if let Some(index) = key.strip_prefix("air_frame_").and_then(|s| s.parse::<usize>().ok()) {
                    self.draft = queries.airframe_choice(index)?;
                    self.deriving = false;
                    self.choosing_mio = false;
                    self.slot = None;
                    self.page = 0;
                    self.editing_name = false;
                } else if let Some(parent) = key.strip_prefix("air_parent_").and_then(|s| s.parse::<u32>().ok()) {
                    self.draft = queries.air_parent_choice(parent)?;
                    self.deriving = true;
                    self.slot = None;
                    self.page = 0;
                    self.editing_name = false;
                    self.choosing_mio = false;
                } else if let Some(token) = key.strip_prefix("air_mio_pick_") {
                    queries.air_mio_selection(&mut self.draft, Some(token))?;
                    self.choosing_mio = false;
                } else if let Some(slot) = key.strip_prefix("air_slot_") {
                    queries.air_slot_available(&self.draft, slot)?;
                    self.slot = Some(slot.into());
                    self.choosing_mio = false;
                    self.page = 0;
                    self.editing_name = false;
                } else if let Some(module) = key.strip_prefix("air_module_pick_") {
                    queries.air_set_module(&mut self.draft, self.slot.as_deref(), module)?;
                    self.slot = None;
                }
            }
        }
        Ok(None)
    }

    pub fn type_text(&mut self, text: &str) {
        if self.editing_name {
            for ch in text.chars().filter(|ch| !ch.is_control()) {
                if self.name.chars().count() < 40 {
                    self.name.push(ch);
                }
            }
        }
    }
}

/// The loc key of why a submission is refused, by the validation layer's blocker code.
pub fn error_key(code: &str) -> String {
    match code {
        "insufficient_xp" => "ENGINE_AIR_XP_LOW",
        "airframe_tech_locked" | "module_tech_locked" => "ENGINE_TANK_LOCKED",
        "name_taken" => "ENGINE_TANK_DUPLICATE",
        "name_invalid" => "ENGINE_TANK_NAME_EMPTY",
        "structure_invalid" => "ENGINE_TANK_INCOMPLETE",
        _ => "ENGINE_TANK_INVALID",
    }
    .into()
}

pub fn error_text(ui: &Ui, reason: &str) -> String {
    ui.loc.text(if reason.starts_with("ENGINE_") { reason } else { "ENGINE_TANK_INVALID" })
}

pub fn draw(ui: &mut Ui, canvas: &mut Image, state: &AirUi, queries: &DesignerQueries<'_>) {
    use super::division_designer_ui::{button, fill};
    let x = (canvas.width as f32 - 1000.0) / 2.0;
    let y = ((canvas.height as f32 - 640.0) / 2.0).max(50.0);
    ui.clear_controls();
    ui.hits.push(Hit { name: "air_background".into(), rect: Rect { x: 0.0, y: 0.0, w: canvas.width as f32, h: canvas.height as f32 } });
    fill(canvas, Rect { x, y, w: 1000.0, h: 640.0 }, [24, 28, 27, 255]);
    let rect = |dx, dy, w, h| Rect { x: x + dx, y: y + dy, w, h };
    ui.draw_text(
        canvas,
        "hoi_20b",
        if state.deriving { "ENGINE_AIR_DERIVE_TITLE" } else { "ENGINE_AIR_TITLE" },
        rect(22.0, 16.0, 700.0, 28.0),
        TextAlign::Left,
        false,
    );
    button(ui, canvas, "air_close".into(), "ENGINE_DESIGNER_BACK", rect(846.0, 14.0, 132.0, 30.0));
    button(
        ui,
        canvas,
        "air_name".into(),
        &format!("{}: {}{}", ui.loc.text("ENGINE_TANK_NAME"), state.name, if state.editing_name { " |" } else { "" }),
        rect(22.0, 57.0, 656.0, 32.0),
    );
    let team = queries.air_mio_label(&state.draft).map(|key| ui.loc.resolve(&key)).unwrap_or_else(|| ui.loc.text("ENGINE_AIR_MIO_NONE"));
    let team = format!(
        "{}: {}{}",
        ui.loc.text("ENGINE_AIR_MIO"),
        team,
        if state.parent.is_some() && state.mio.is_none() {
            format!(" · {}", ui.loc.text("ENGINE_AIR_MIO_INHERITED"))
        } else {
            String::new()
        }
    );
    button(ui, canvas, "air_mio".into(), &team, rect(302.0, 95.0, 666.0, 27.0));
    ui.draw_text(
        canvas,
        "hoi_18mbs",
        &format!("{}: {:.1}", ui.loc.text("ENGINE_AIR_XP"), queries.air_experience() as f64 / 100.0),
        rect(700.0, 60.0, 270.0, 26.0),
        TextAlign::Right,
        false,
    );
    button(ui, canvas, "air_new".into(), "ENGINE_AIR_NEW", rect(22.0, 127.0, 119.0, 30.0));
    button(ui, canvas, "air_derive".into(), "ENGINE_TANK_DERIVE", rect(148.0, 127.0, 126.0, 30.0));
    let bases: Vec<(String, String, bool, bool)> = if state.deriving {
        queries.air_bases().into_iter().map(|(id, name)| (format!("air_parent_{id}"), name, true, state.parent == Some(id))).collect()
    } else {
        AirUi::airframes(queries)
            .into_iter()
            .enumerate()
            .map(|(i, frame)| {
                let unlocked = queries.design_type_unlocked(&frame);
                let selected = state.parent.is_none() && state.airframe == frame;
                (format!("air_frame_{i}"), ui.loc.resolve(&frame), unlocked, selected)
            })
            .collect()
    };
    let page = state.bases_page.min(bases.len().saturating_sub(1) / PAGE);
    for (i, (key, label, unlocked, selected)) in bases.iter().skip(page * PAGE).take(PAGE).enumerate() {
        let r = rect(22.0, 172.0 + i as f32 * 43.0, 252.0, 38.0);
        let label = format!(
            "{}{}{}",
            if *selected { "> " } else { "" },
            label,
            if *unlocked { String::new() } else { format!(" · {}", ui.loc.text("ENGINE_TANK_LOCKED_SHORT")) }
        );
        if *unlocked {
            button(ui, canvas, key.clone(), &label, r);
        } else {
            ui.draw_text(canvas, "hoi_16mbs", &label, r, TextAlign::Left, false);
        }
    }
    if bases.is_empty() {
        ui.draw_text(
            canvas,
            "hoi_16mbs",
            if state.deriving { "ENGINE_TANK_NO_MODELS" } else { "ENGINE_AIR_NO_AIRFRAMES" },
            rect(22.0, 181.0, 250.0, 70.0),
            TextAlign::Left,
            true,
        );
    }
    if page > 0 {
        button(ui, canvas, "air_list_prev".into(), "ENGINE_SAVEDLG_PREV", rect(22.0, 526.0, 116.0, 28.0));
    }
    if (page + 1) * PAGE < bases.len() {
        button(ui, canvas, "air_list_next".into(), "ENGINE_SAVEDLG_NEXT", rect(148.0, 526.0, 126.0, 28.0));
    }
    let preview = state.preview(queries);
    if state.choosing_mio {
        ui.draw_text(canvas, "hoi_18mbs", "ENGINE_AIR_MIO", rect(302.0, 130.0, 666.0, 28.0), TextAlign::Left, false);
        let candidates = queries.air_mios(&state.draft);
        let page = state.page.min(candidates.len().saturating_sub(1) / PAGE);
        button(
            ui,
            canvas,
            "air_mio_default".into(),
            if state.parent.is_some() { "ENGINE_AIR_MIO_INHERIT" } else { "ENGINE_AIR_MIO_NONE" },
            rect(302.0, 167.0, 666.0, 30.0),
        );
        for (i, mio) in candidates.iter().skip(page * PAGE).take(PAGE).enumerate() {
            let label =
                format!("{}{}", if state.mio.as_deref() == Some(mio.token.as_str()) { "> " } else { "" }, ui.loc.resolve(&mio.name));
            button(ui, canvas, format!("air_mio_pick_{}", mio.token), &label, rect(302.0, 207.0 + i as f32 * 38.0, 666.0, 33.0));
        }
        if candidates.is_empty() {
            ui.draw_text(canvas, "hoi_16mbs", "ENGINE_AIR_MIO_EMPTY", rect(302.0, 210.0, 666.0, 50.0), TextAlign::Left, true);
        }
        if page > 0 {
            button(ui, canvas, "air_module_prev".into(), "ENGINE_SAVEDLG_PREV", rect(302.0, 526.0, 130.0, 28.0));
        }
        if (page + 1) * PAGE < candidates.len() {
            button(ui, canvas, "air_module_next".into(), "ENGINE_SAVEDLG_NEXT", rect(442.0, 526.0, 130.0, 28.0));
        }
        button(ui, canvas, "air_module_back".into(), "ENGINE_DESIGNER_BACK", rect(838.0, 526.0, 130.0, 28.0));
    } else if let Some(slot) = &state.slot {
        let title = format!("{}: {}", ui.loc.text("ENGINE_TANK_MODULE"), slot_label(ui, slot));
        ui.draw_text(canvas, "hoi_18mbs", &title, rect(302.0, 130.0, 666.0, 28.0), TextAlign::Left, false);
        let candidates = state.candidates(queries);
        let page = state.page.min(candidates.len().saturating_sub(1) / PAGE);
        for (i, (module, unlocked)) in candidates.iter().enumerate().skip(page * PAGE).take(PAGE) {
            let r = rect(302.0, 172.0 + (i - page * PAGE) as f32 * 43.0, 666.0, 38.0);
            let label = if module == "empty" { ui.loc.text("ENGINE_TANK_REMOVE") } else { ui.loc.resolve(module) };
            let label = if *unlocked { label } else { format!("{label} · {}", ui.loc.text("ENGINE_TANK_LOCKED_SHORT")) };
            if *unlocked {
                button(ui, canvas, format!("air_module_pick_{module}"), &label, r);
            } else {
                ui.draw_text(canvas, "hoi_16mbs", &label, r, TextAlign::Left, false);
            }
        }
        if page > 0 {
            button(ui, canvas, "air_module_prev".into(), "ENGINE_SAVEDLG_PREV", rect(302.0, 526.0, 130.0, 28.0));
        }
        if (page + 1) * PAGE < candidates.len() {
            button(ui, canvas, "air_module_next".into(), "ENGINE_SAVEDLG_NEXT", rect(442.0, 526.0, 130.0, 28.0));
        }
        button(ui, canvas, "air_module_back".into(), "ENGINE_DESIGNER_BACK", rect(838.0, 526.0, 130.0, 28.0));
    } else {
        let fitted: BTreeMap<String, String> =
            preview.as_ref().ok().and_then(|p| p.stat_preview.as_ref()).map(|s| s.fitted.iter().cloned().collect()).unwrap_or_default();
        for (i, slot) in AirUi::slots(queries, &state.airframe).iter().enumerate() {
            let module = state.modules.get(slot).or_else(|| fitted.get(slot)).map_or("empty", String::as_str);
            let label = format!(
                "{}: {}",
                slot_label(ui, slot),
                if module == "empty" { ui.loc.text("ENGINE_TANK_EMPTY") } else { ui.loc.resolve(module) }
            );
            button(ui, canvas, format!("air_slot_{slot}"), &label, rect(302.0, 127.0 + i as f32 * 33.0, 392.0, 29.0));
        }
        if let Ok(p) = &preview {
            let ic = p.production_cost_ic_hundredths.map_or("?".to_owned(), |v| format!("{:.1}", v as f64 / 100.0));
            ui.draw_text(canvas, "hoi_18mbs", &format!("IC: {ic}"), rect(722.0, 130.0, 246.0, 24.0), TextAlign::Left, false);
            if let Some(stats) = p.stat_preview.as_ref().map(|s| &s.totals) {
                for (i, (key, label)) in [
                    ("air_attack", "ENGINE_AIR_ATTACK"),
                    ("air_defence", "ENGINE_AIR_DEFENCE"),
                    ("air_agility", "ENGINE_AIR_AGILITY"),
                    ("maximum_speed", "ENGINE_TANK_SPEED"),
                    ("air_range", "ENGINE_AIR_RANGE"),
                    ("reliability", "ENGINE_TANK_RELIABILITY"),
                ]
                .iter()
                .enumerate()
                {
                    let Some(value) = stats.get(*key) else { continue };
                    let value = if *key == "reliability" { format!("{:.1}%", value * 100.0) } else { format!("{value:.1}") };
                    ui.draw_text(
                        canvas,
                        "hoi_16mbs",
                        &format!("{}: {value}", ui.loc.text(label)),
                        rect(722.0, 166.0 + i as f32 * 30.0, 246.0, 24.0),
                        TextAlign::Left,
                        false,
                    );
                }
            }
            let resources = p
                .resources
                .iter()
                .filter(|(_, n)| **n != 0)
                .map(|(name, n)| format!("{} {n}", ui.loc.resolve(&format!("PRODUCTION_MATERIALS_{}", name.to_uppercase()))))
                .collect::<Vec<_>>()
                .join(" · ");
            ui.draw_text(canvas, "hoi_16mbs", &resources, rect(722.0, 360.0, 246.0, 58.0), TextAlign::Left, true);
        }
        let status = match &preview {
            Ok(p) => match p.blockers().next() {
                None => format!(
                    "{}: {} XP",
                    ui.loc.text("ENGINE_TANK_COST"),
                    p.xp_cost_hundredths.map_or("?".to_owned(), |v| format!("{:.1}", v as f64 / 100.0))
                ),
                Some(reason) => ui.loc.text(&error_key(reason.code)),
            },
            Err(reason) => error_text(ui, reason),
        };
        ui.draw_text(canvas, "hoi_16mbs", &status, rect(302.0, 557.0, 666.0, 24.0), TextAlign::Left, false);
        button(ui, canvas, "air_reset".into(), "ENGINE_TANK_RESET", rect(688.0, 596.0, 130.0, 29.0));
        let save_rect = rect(838.0, 596.0, 130.0, 29.0);
        let can_save = state.command(queries).is_ok();
        button(ui, canvas, "air_save".into(), "ENGINE_TANK_SAVE", save_rect);
        ui.control_states.insert("air_save".into(), (save_rect, can_save, ui.loc.text("ENGINE_TANK_SAVE")));
        if !can_save {
            ui.hits.retain(|hit| hit.name != "air_save");
            super::politics_ui::dim(canvas, save_rect);
        }
    }
    ui.draw_text(canvas, "hoi_16mbs", "ENGINE_AIR_HELP", rect(22.0, 582.0, 638.0, 48.0), TextAlign::Left, true);
}

#[cfg(test)]
#[path = "air_designer_ui_unit_tests.rs"]
mod tests;
