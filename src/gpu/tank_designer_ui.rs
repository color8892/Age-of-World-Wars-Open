//! Player tank drafts. The simulation owns validation, XP and design creation.
use crate::assets::{
    gui::TextAlign,
    image::Image,
    ui::{Hit, Rect, Ui},
};
use crate::equipment::DesignPlan;
use crate::player::Action;
use crate::query::designers::DesignerQueries;
#[cfg(test)]
use crate::sim::World;
use crate::view::designers::TankDraft;

const PAGE: usize = 8;

fn slot_label(ui: &Ui, slot: &str) -> String {
    let key = format!("EQ_MOD_SLOT_{slot}_TITLE");
    let label = ui.loc.resolve(&key);
    if let Some(number) = slot.strip_prefix("special_type_slot_") { format!("{label} {number}") } else { label }
}

#[derive(Clone, Default)]
pub struct TankUi {
    pub draft: TankDraft,
    pub slot: Option<String>,
    pub page: usize,
    pub bases_page: usize,
    pub deriving: bool,
    pub choosing_mio: bool,
    pub editing_name: bool,
}

impl std::ops::Deref for TankUi {
    type Target = TankDraft;
    fn deref(&self) -> &TankDraft {
        &self.draft
    }
}
impl std::ops::DerefMut for TankUi {
    fn deref_mut(&mut self) -> &mut TankDraft {
        &mut self.draft
    }
}

impl TankUi {
    pub fn chassis(queries: &DesignerQueries<'_>) -> Vec<String> {
        queries.tank_chassis()
    }
    pub fn open(queries: &DesignerQueries<'_>) -> Self {
        Self { draft: queries.tank_open(), ..Default::default() }
    }
    fn select(&mut self, queries: &DesignerQueries<'_>, equipment: &str, parent: Option<u32>) {
        self.draft = queries.tank_select(equipment, parent);
        self.slot = None;
        self.page = 0;
        self.editing_name = false;
        self.choosing_mio = false;
    }
    pub fn plan(&self, queries: &DesignerQueries<'_>) -> Result<DesignPlan, String> {
        queries.tank_plan(&self.draft)
    }
    pub fn preview(&self, queries: &DesignerQueries<'_>) -> Result<(DesignPlan, i32, u32), String> {
        queries.tank_preview(&self.draft)
    }
    pub fn command(&self, queries: &DesignerQueries<'_>) -> Result<Action, String> {
        match queries.tank_command(&self.draft)? {
            crate::sim::Command::Economy(crate::sim::EconomyCommand::CreatePlayerDesign {
                equipment,
                name,
                parent,
                modules,
                upgrades,
                ..
            }) => Ok(Action::LandDesign { equipment, name, parent, modules, upgrades, organization: None, inherit_mio: true }),
            crate::sim::Command::Economy(crate::sim::EconomyCommand::CreatePlayerDesignWithMio {
                equipment,
                name,
                parent,
                modules,
                upgrades,
                organization,
                ..
            }) => Ok(Action::LandDesign { equipment, name, parent, modules, upgrades, organization, inherit_mio: false }),
            _ => Err("ENGINE_TANK_INVALID".into()),
        }
    }
    /// Resolve each candidate against the whole draft, including turret-granted categories.
    pub fn candidates(&self, queries: &DesignerQueries<'_>) -> Vec<(String, bool)> {
        queries.tank_candidates(&self.draft, self.slot.as_deref())
    }
    pub fn click(&mut self, queries: &DesignerQueries<'_>, key: &str) -> Result<Option<Action>, String> {
        match key {
            "tank_name" => self.editing_name = true,
            "tank_mio" => {
                self.choosing_mio = true;
                self.slot = None;
                self.page = 0;
                self.editing_name = false;
            }
            "tank_mio_none" | "tank_mio_inherit" => {
                queries.tank_mio_selection(&mut self.draft, None, key == "tank_mio_inherit")?;
                self.choosing_mio = false;
            }
            "tank_new" => {
                self.draft = queries.tank_open();
                self.deriving = false;
                self.bases_page = 0;
                self.slot = None;
                self.page = 0;
                self.editing_name = false;
                self.choosing_mio = false;
            }
            "tank_derive" => {
                self.draft = queries.tank_bases().first().map(|(id, _)| queries.tank_parent_choice(*id)).transpose()?.unwrap_or_default();
                self.deriving = true;
                self.bases_page = 0;
                self.slot = None;
                self.page = 0;
                self.editing_name = false;
                self.choosing_mio = false;
            }
            "tank_list_prev" => self.bases_page = self.bases_page.saturating_sub(1),
            "tank_list_next" => self.bases_page += 1,
            "tank_module_prev" => self.page = self.page.saturating_sub(1),
            "tank_module_next" => self.page += 1,
            "tank_module_back" => {
                self.slot = None;
                self.choosing_mio = false;
            }
            "tank_reset" => {
                let equipment = self.equipment.clone();
                self.select(queries, &equipment, self.parent);
            }
            "tank_save" => return self.command(queries).map(Some),
            _ => {
                if let Some(index) = key.strip_prefix("tank_chassis_").and_then(|s| s.parse::<usize>().ok()) {
                    self.draft = queries.tank_chassis_choice(index)?;
                    self.slot = None;
                    self.page = 0;
                    self.editing_name = false;
                    self.choosing_mio = false;
                } else if let Some(id) = key.strip_prefix("tank_parent_").and_then(|s| s.parse::<u32>().ok()) {
                    self.draft = queries.tank_parent_choice(id)?;
                    self.slot = None;
                    self.page = 0;
                    self.editing_name = false;
                    self.choosing_mio = false;
                } else if let Some(token) = key.strip_prefix("tank_mio_pick_") {
                    queries.tank_mio_selection(&mut self.draft, Some(token), false)?;
                    self.choosing_mio = false;
                } else if let Some(slot) = key.strip_prefix("tank_slot_") {
                    queries.tank_slot_available(&self.draft, slot)?;
                    self.slot = Some(slot.into());
                    self.page = 0;
                    self.editing_name = false;
                    self.choosing_mio = false;
                } else if let Some(module) = key.strip_prefix("tank_module_pick_") {
                    queries.tank_set_module(&mut self.draft, self.slot.as_deref(), module)?;
                    self.slot = None;
                } else if let Some(rest) = key.strip_prefix("tank_upgrade_") {
                    let (upgrade, delta) = rest.rsplit_once(':').ok_or("ENGINE_TANK_UNAVAILABLE")?;
                    let level = queries.tank_upgrade(&self.draft, upgrade, delta)?;
                    self.upgrades.insert(upgrade.into(), level);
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

pub fn error_key(reason: &str) -> &str {
    if reason.starts_with("ENGINE_") {
        reason
    } else if reason.contains("technology") {
        "ENGINE_TANK_LOCKED"
    } else if reason.contains("name already") {
        "ENGINE_TANK_DUPLICATE"
    } else if reason.contains("name cannot") {
        "ENGINE_TANK_NAME_EMPTY"
    } else if reason.contains("required modules") {
        "ENGINE_TANK_INCOMPLETE"
    } else {
        "ENGINE_TANK_INVALID"
    }
}

pub fn draw(ui: &mut Ui, canvas: &mut Image, state: &TankUi, queries: &DesignerQueries<'_>) {
    use super::division_designer_ui::{button, fill};
    let x = (canvas.width as f32 - 1000.0) / 2.0;
    let y = ((canvas.height as f32 - 640.0) / 2.0).max(50.0);
    ui.clear_controls();
    ui.hits.push(Hit { name: "tank_background".into(), rect: Rect { x: 0.0, y: 0.0, w: canvas.width as f32, h: canvas.height as f32 } });
    fill(canvas, Rect { x, y, w: 1000.0, h: 640.0 }, [24, 28, 27, 255]);
    let rect = |dx, dy, w, h| Rect { x: x + dx, y: y + dy, w, h };
    ui.draw_text(canvas, "hoi_20b", "ENGINE_TANK_TITLE", rect(22.0, 16.0, 700.0, 28.0), TextAlign::Left, false);
    button(ui, canvas, "tank_close".into(), "ENGINE_DESIGNER_BACK", rect(846.0, 14.0, 132.0, 30.0));
    button(
        ui,
        canvas,
        "tank_name".into(),
        &format!("{}: {}{}", ui.loc.text("ENGINE_TANK_NAME"), state.name, if state.editing_name { " |" } else { "" }),
        rect(22.0, 57.0, 656.0, 32.0),
    );
    let team = queries.tank_mio_label(&state.draft).map(|key| ui.loc.resolve(&key)).unwrap_or_else(|| ui.loc.text("ENGINE_AIR_MIO_NONE"));
    let team = format!(
        "{}: {}{}",
        ui.loc.text("ENGINE_AIR_MIO"),
        team,
        if state.parent.is_some() && state.inherit_mio {
            format!(" · {}", ui.loc.text("ENGINE_AIR_MIO_INHERITED"))
        } else {
            String::new()
        }
    );
    button(ui, canvas, "tank_mio".into(), &team, rect(302.0, 95.0, 666.0, 27.0));
    ui.draw_text(
        canvas,
        "hoi_18mbs",
        &format!("{}: {:.1}", ui.loc.text("ENGINE_TANK_XP"), queries.army_experience() as f64 / 100.0),
        rect(700.0, 60.0, 270.0, 26.0),
        TextAlign::Right,
        false,
    );
    button(ui, canvas, "tank_new".into(), "ENGINE_TANK_NEW", rect(22.0, 127.0, 119.0, 30.0));
    button(ui, canvas, "tank_derive".into(), "ENGINE_TANK_DERIVE", rect(148.0, 127.0, 126.0, 30.0));
    let bases: Vec<(String, String, bool, bool)> = if state.deriving {
        queries.tank_bases().into_iter().map(|(id, name)| (format!("tank_parent_{id}"), name, true, state.parent == Some(id))).collect()
    } else {
        TankUi::chassis(queries)
            .into_iter()
            .enumerate()
            .map(|(i, e)| {
                (
                    format!("tank_chassis_{i}"),
                    ui.loc.resolve(&e),
                    queries.design_type_unlocked(&e),
                    state.parent.is_none() && state.equipment == e,
                )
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
        ui.draw_text(canvas, "hoi_16mbs", "ENGINE_TANK_NO_MODELS", rect(22.0, 181.0, 250.0, 70.0), TextAlign::Left, true);
    }
    if page > 0 {
        button(ui, canvas, "tank_list_prev".into(), "ENGINE_SAVEDLG_PREV", rect(22.0, 526.0, 116.0, 28.0));
    }
    if (page + 1) * PAGE < bases.len() {
        button(ui, canvas, "tank_list_next".into(), "ENGINE_SAVEDLG_NEXT", rect(148.0, 526.0, 126.0, 28.0));
    }
    let plan = state.plan(queries);
    if state.choosing_mio {
        let candidates = queries.tank_mios(&state.draft);
        let page = state.page.min(candidates.len().saturating_sub(1) / PAGE);
        button(ui, canvas, "tank_mio_none".into(), "ENGINE_AIR_MIO_NONE", rect(302.0, 130.0, 320.0, 30.0));
        if state.parent.is_some() {
            button(ui, canvas, "tank_mio_inherit".into(), "ENGINE_AIR_MIO_INHERIT", rect(638.0, 130.0, 330.0, 30.0));
        }
        for (i, mio) in candidates.iter().skip(page * PAGE).take(PAGE).enumerate() {
            let label = ui.loc.resolve(&mio.name);
            button(ui, canvas, format!("tank_mio_pick_{}", mio.token), &label, rect(302.0, 172.0 + i as f32 * 43.0, 666.0, 38.0));
        }
        if candidates.is_empty() {
            ui.draw_text(canvas, "hoi_16mbs", "ENGINE_AIR_MIO_EMPTY", rect(302.0, 172.0, 666.0, 50.0), TextAlign::Left, true);
        }
        if page > 0 {
            button(ui, canvas, "tank_module_prev".into(), "ENGINE_SAVEDLG_PREV", rect(302.0, 526.0, 130.0, 28.0));
        }
        if (page + 1) * PAGE < candidates.len() {
            button(ui, canvas, "tank_module_next".into(), "ENGINE_SAVEDLG_NEXT", rect(442.0, 526.0, 130.0, 28.0));
        }
        button(ui, canvas, "tank_module_back".into(), "ENGINE_DESIGNER_BACK", rect(838.0, 526.0, 130.0, 28.0));
    } else if let Some(slot) = &state.slot {
        let title = format!("{}: {}", ui.loc.text("ENGINE_TANK_MODULE"), slot_label(ui, slot));
        ui.draw_text(canvas, "hoi_18mbs", &title, rect(302.0, 130.0, 666.0, 28.0), TextAlign::Left, false);
        let candidates = state.candidates(queries);
        let page = state.page.min(candidates.len().saturating_sub(1) / PAGE);
        for (i, (module, unlocked)) in candidates.iter().skip(page * PAGE).take(PAGE).enumerate() {
            let r = rect(302.0, 172.0 + i as f32 * 43.0, 666.0, 38.0);
            let label = if module == "empty" { ui.loc.text("ENGINE_TANK_REMOVE") } else { ui.loc.resolve(module) };
            let label = if *unlocked { label } else { format!("{label} · {}", ui.loc.text("ENGINE_TANK_LOCKED_SHORT")) };
            if *unlocked {
                button(ui, canvas, format!("tank_module_pick_{module}"), &label, r);
            } else {
                ui.draw_text(canvas, "hoi_16mbs", &label, r, TextAlign::Left, false);
            }
        }
        if page > 0 {
            button(ui, canvas, "tank_module_prev".into(), "ENGINE_SAVEDLG_PREV", rect(302.0, 526.0, 130.0, 28.0));
        }
        if (page + 1) * PAGE < candidates.len() {
            button(ui, canvas, "tank_module_next".into(), "ENGINE_SAVEDLG_NEXT", rect(442.0, 526.0, 130.0, 28.0));
        }
        button(ui, canvas, "tank_module_back".into(), "ENGINE_DESIGNER_BACK", rect(838.0, 526.0, 130.0, 28.0));
    } else {
        let slots = queries.tank_slots(&state.equipment).unwrap_or_default();
        for (i, slot) in slots.iter().enumerate() {
            let module = plan.as_ref().ok().and_then(|p| p.modules.get(slot)).map_or("empty", String::as_str);
            let label = format!(
                "{}: {}",
                slot_label(ui, slot),
                if module == "empty" { ui.loc.text("ENGINE_TANK_EMPTY") } else { ui.loc.resolve(module) }
            );
            button(ui, canvas, format!("tank_slot_{slot}"), &label, rect(302.0, 127.0 + i as f32 * 33.0, 392.0, 29.0));
        }
        if let Ok(plan) = &plan {
            ui.draw_text(
                canvas,
                "hoi_18mbs",
                &format!("IC: {:.1}", plan.ic_cost as f64 / 100.0),
                rect(722.0, 130.0, 246.0, 24.0),
                TextAlign::Left,
                false,
            );
            for (i, (key, label)) in [
                ("soft_attack", "ENGINE_TANK_SOFT"),
                ("hard_attack", "ENGINE_TANK_HARD"),
                ("armor_value", "ENGINE_TANK_ARMOR"),
                ("ap_attack", "ENGINE_TANK_PIERCING"),
                ("maximum_speed", "ENGINE_TANK_SPEED"),
                ("reliability", "ENGINE_TANK_RELIABILITY"),
            ]
            .iter()
            .enumerate()
            {
                let value = plan.stats.get(*key).copied().unwrap_or(0.0);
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
            let resources = plan
                .resources
                .iter()
                .enumerate()
                .filter(|(_, n)| **n != 0)
                .map(|(i, n)| {
                    format!(
                        "{} {n}",
                        ui.loc.resolve(&format!(
                            "PRODUCTION_MATERIALS_{}",
                            crate::sim::res::NAMES.get(i).copied().unwrap_or("").to_uppercase()
                        ))
                    )
                })
                .collect::<Vec<_>>()
                .join(" · ");
            ui.draw_text(canvas, "hoi_16mbs", &resources, rect(722.0, 360.0, 246.0, 58.0), TextAlign::Left, true);
            for (i, (upgrade, label)) in
                [("tank_nsb_engine_upgrade", "ENGINE_TANK_ENGINE"), ("tank_nsb_armor_upgrade", "ENGINE_TANK_ARMOR_UPGRADE")]
                    .iter()
                    .enumerate()
            {
                let level = plan.upgrades.get(*upgrade).copied().unwrap_or(0);
                let dy = 472.0 + i as f32 * 37.0;
                ui.draw_text(
                    canvas,
                    "hoi_16mbs",
                    &format!("{}: {level}", ui.loc.text(label)),
                    rect(302.0, dy, 220.0, 27.0),
                    TextAlign::Left,
                    false,
                );
                for (j, delta) in [-1, 1].iter().enumerate() {
                    let key = format!("tank_upgrade_{upgrade}:{delta}");
                    let mut draft = state.clone();
                    if (*delta > 0 || level > 0) && draft.click(queries, &key).is_ok() {
                        button(ui, canvas, key, if *delta < 0 { "-" } else { "+" }, rect(544.0 + j as f32 * 55.0, dy, 44.0, 27.0));
                    }
                }
            }
        }
    }
    if state.slot.is_none() && !state.choosing_mio {
        let preview = state.preview(queries);
        let status = match &preview {
            Ok((_, cost, _)) => format!("{}: {:.1} XP", ui.loc.text("ENGINE_TANK_COST"), *cost as f64 / 100.0),
            Err(reason) => ui.loc.text(error_key(reason)),
        };
        ui.draw_text(canvas, "hoi_16mbs", &status, rect(302.0, 557.0, 666.0, 24.0), TextAlign::Left, false);
        button(ui, canvas, "tank_reset".into(), "ENGINE_TANK_RESET", rect(688.0, 596.0, 130.0, 29.0));
        if state.command(queries).is_ok() {
            button(ui, canvas, "tank_save".into(), "ENGINE_TANK_SAVE", rect(838.0, 596.0, 130.0, 29.0));
        } else if preview.is_ok() {
            ui.draw_text(canvas, "hoi_16mbs", "ENGINE_TANK_XP_LOW", rect(722.0, 432.0, 246.0, 33.0), TextAlign::Left, true);
        }
    }
    ui.draw_text(canvas, "hoi_16mbs", "ENGINE_TANK_HELP", rect(22.0, 582.0, 638.0, 48.0), TextAlign::Left, true);
}

#[cfg(test)]
#[path = "tank_designer_ui_unit_tests.rs"]
mod tests;
