//! Naval module and legacy-upgrade drafts, consuming only semantic designer queries.
use crate::assets::{
    gui::TextAlign,
    image::Image,
    ui::{Hit, Rect, Ui},
};
use crate::player::Action;
use crate::query::naval_designer::NavalDesignerQueries;
use crate::view::naval_designer::{NavalDraft, NavalPreview};

const PAGE: usize = 8;

#[derive(Clone, Default)]
pub struct NavalUi {
    pub draft: NavalDraft,
    pub slot: Option<String>,
    pub page: usize,
    pub bases_page: usize,
    pub slots_page: usize,
    pub stats_page: usize,
    pub deriving: bool,
    pub choosing_mio: bool,
    pub editing_name: bool,
}
impl std::ops::Deref for NavalUi {
    type Target = NavalDraft;
    fn deref(&self) -> &NavalDraft {
        &self.draft
    }
}
impl std::ops::DerefMut for NavalUi {
    fn deref_mut(&mut self) -> &mut NavalDraft {
        &mut self.draft
    }
}

impl NavalUi {
    pub fn open(q: &NavalDesignerQueries<'_>) -> Self {
        Self { draft: q.open(), ..Default::default() }
    }
    fn selected(&mut self, draft: NavalDraft) {
        self.draft = draft;
        self.slot = None;
        self.page = 0;
        self.slots_page = 0;
        self.stats_page = 0;
        self.choosing_mio = false;
        self.editing_name = false;
    }
    pub fn preview(&self, q: &NavalDesignerQueries<'_>) -> NavalPreview {
        q.preview(&self.draft)
    }
    pub fn command(&self, q: &NavalDesignerQueries<'_>) -> Result<Action, String> {
        if self.deriving && self.source.is_none() {
            return Err("ENGINE_NAVAL_UNAVAILABLE".into());
        }
        match q.command(&self.draft)? {
            crate::sim::Command::AirNavy(crate::sim::AirNavyCommand::CreateNavalDesign {
                hull,
                name,
                source,
                modules,
                upgrades,
                mio,
                ..
            }) => Ok(Action::NavalDesign { hull, name, source, modules, upgrades, mio }),
            _ => Err("ENGINE_NAVAL_UNAVAILABLE".into()),
        }
    }
    pub fn click(&mut self, q: &NavalDesignerQueries<'_>, key: &str) -> Result<Option<Action>, String> {
        match key {
            "naval_new" => {
                self.selected(q.open());
                self.deriving = false;
                self.bases_page = 0;
            }
            "naval_derive" => {
                self.deriving = true;
                self.bases_page = 0;
                self.selected(q.bases().first().map(|b| q.parent_choice(&b.hull, &b.name)).transpose()?.unwrap_or_default());
            }
            "naval_name" => self.editing_name = true,
            "naval_mio" => {
                self.choosing_mio = true;
                self.slot = None;
                self.page = 0;
                self.editing_name = false;
            }
            "naval_mio_default" => {
                q.select_mio(&mut self.draft, None)?;
                self.choosing_mio = false;
            }
            "naval_list_prev" => self.bases_page = self.bases_page.saturating_sub(1),
            "naval_list_next" => self.bases_page = self.bases_page.saturating_add(1),
            "naval_module_prev" => self.page = self.page.saturating_sub(1),
            "naval_module_next" => self.page = self.page.saturating_add(1),
            "naval_slots_prev" => self.slots_page = self.slots_page.saturating_sub(1),
            "naval_slots_next" => self.slots_page = self.slots_page.saturating_add(1),
            "naval_stats_prev" => self.stats_page = self.stats_page.saturating_sub(1),
            "naval_stats_next" => self.stats_page = self.stats_page.saturating_add(1),
            "naval_module_back" => {
                self.slot = None;
                self.choosing_mio = false;
            }
            "naval_reset" => {
                let draft = if let Some(source) = self.source.as_deref() {
                    q.parent_choice(&self.hull, source)?
                } else {
                    q.hull_choice(&self.hull)?
                };
                self.selected(draft);
            }
            "naval_save" => return self.command(q).map(Some),
            "naval_obsolete" => {
                return q
                    .obsolete_toggle(&self.draft)
                    .and_then(|(command, _)| match command {
                        crate::sim::Command::AirNavy(crate::sim::AirNavyCommand::SetNavalDesignObsolete { design, obsolete, .. }) => {
                            Some(Some(Action::NavalDesignObsolete { design, obsolete }))
                        }
                        _ => None,
                    })
                    .ok_or_else(|| "ENGINE_NAVAL_UNAVAILABLE".into());
            }
            _ => {
                if let Some(hull) = key.strip_prefix("naval_hull_") {
                    self.selected(q.hull_choice(hull)?);
                    self.deriving = false;
                } else if let Some((hull, name)) = key.strip_prefix("naval_parent_").and_then(|s| s.split_once("::")) {
                    self.selected(q.parent_choice(hull, name)?);
                    self.deriving = true;
                } else if let Some(token) = key.strip_prefix("naval_mio_pick_") {
                    q.select_mio(&mut self.draft, Some(token))?;
                    self.choosing_mio = false;
                } else if let Some(slot) = key.strip_prefix("naval_slot_") {
                    if !q.modular() || !q.slots(&self.draft).iter().any(|s| s.slot == slot) {
                        return Err("ENGINE_NAVAL_UNAVAILABLE".into());
                    }
                    self.slot = Some(slot.into());
                    self.page = 0;
                    self.choosing_mio = false;
                    self.editing_name = false;
                } else if let Some(module) = key.strip_prefix("naval_module_pick_") {
                    let slot = self.slot.clone().ok_or("ENGINE_NAVAL_UNAVAILABLE")?;
                    q.set_module(&mut self.draft, &slot, module)?;
                    self.slot = None;
                } else if let Some((token, delta)) = key.strip_prefix("naval_upgrade_").and_then(|s| s.rsplit_once(':')) {
                    q.upgrade(&mut self.draft, token, delta.parse().map_err(|_| "ENGINE_NAVAL_UNAVAILABLE")?)?;
                }
            }
        }
        Ok(None)
    }
    pub fn type_text(&mut self, text: &str) {
        if self.editing_name {
            for ch in text.chars().filter(|c| !c.is_control()) {
                if self.name.chars().count() < 40 {
                    self.name.push(ch);
                }
            }
        }
    }
}

pub fn error_text(ui: &Ui, reason: &str) -> String {
    ui.loc.text(if reason.starts_with("ENGINE_") { reason } else { crate::query::naval_designer::error_key(reason) })
}
fn slot_label(ui: &Ui, slot: &str) -> String {
    let key = format!("EQ_MOD_SLOT_{slot}_TITLE");
    let label = ui.loc.resolve(&key);
    if label == key { slot.replace('_', " ") } else { label }
}
fn paged(ui: &mut Ui, canvas: &mut Image, page: usize, len: usize, x: f32, y: f32, previous: &str, next: &str) {
    use super::division_designer_ui::button;
    if page > 0 {
        button(ui, canvas, previous.into(), "ENGINE_SAVEDLG_PREV", Rect { x, y, w: 116.0, h: 28.0 });
    }
    if (page + 1) * PAGE < len {
        button(ui, canvas, next.into(), "ENGINE_SAVEDLG_NEXT", Rect { x: x + 126.0, y, w: 126.0, h: 28.0 });
    }
}
fn disabled(ui: &mut Ui, canvas: &mut Image, key: String, label: &str, rect: Rect) {
    super::division_designer_ui::button(ui, canvas, key.clone(), label, rect);
    ui.control_states.insert(key.clone(), (rect, false, ui.loc.text(label)));
    ui.hits.retain(|h| h.name != key);
    super::politics_ui::dim(canvas, rect);
}

pub fn draw(ui: &mut Ui, canvas: &mut Image, state: &NavalUi, q: &NavalDesignerQueries<'_>) {
    use super::division_designer_ui::{button, fill};
    let x = (canvas.width as f32 - 1000.0) / 2.0;
    let y = ((canvas.height as f32 - 640.0) / 2.0).max(50.0);
    let rect = |dx, dy, w, h| Rect { x: x + dx, y: y + dy, w, h };
    ui.clear_controls();
    ui.hits.push(Hit { name: "naval_background".into(), rect: Rect { x: 0.0, y: 0.0, w: canvas.width as f32, h: canvas.height as f32 } });
    fill(canvas, rect(0.0, 0.0, 1000.0, 640.0), [24, 28, 27, 255]);
    ui.draw_text(
        canvas,
        "hoi_20b",
        if state.deriving { "ENGINE_NAVAL_DERIVE_TITLE" } else { "ENGINE_NAVAL_TITLE" },
        rect(22.0, 16.0, 800.0, 28.0),
        TextAlign::Left,
        false,
    );
    button(ui, canvas, "naval_close".into(), "ENGINE_DESIGNER_BACK", rect(846.0, 14.0, 132.0, 30.0));
    button(
        ui,
        canvas,
        "naval_name".into(),
        &format!("{}: {}{}", ui.loc.text("ENGINE_TANK_NAME"), state.name, if state.editing_name { " |" } else { "" }),
        rect(22.0, 57.0, 656.0, 32.0),
    );
    ui.draw_text(
        canvas,
        "hoi_18mbs",
        &format!("{}: {:.1}", ui.loc.text("ENGINE_NAVAL_XP"), q.navy_experience() as f64 / 100.0),
        rect(700.0, 60.0, 270.0, 26.0),
        TextAlign::Right,
        false,
    );
    let mio = q.mio_label(&state.draft).map(|k| ui.loc.resolve(&k)).unwrap_or_else(|| ui.loc.text("ENGINE_NAVAL_MIO_NONE"));
    button(ui, canvas, "naval_mio".into(), &format!("{}: {mio}", ui.loc.text("ENGINE_AIR_MIO")), rect(302.0, 95.0, 666.0, 27.0));
    button(ui, canvas, "naval_new".into(), "ENGINE_NAVAL_NEW", rect(22.0, 127.0, 119.0, 30.0));
    button(ui, canvas, "naval_derive".into(), "ENGINE_TANK_DERIVE", rect(148.0, 127.0, 126.0, 30.0));
    let bases: Vec<_> = if state.deriving {
        q.bases()
            .into_iter()
            .map(|b| {
                let selected = state.hull == b.hull && state.source.as_deref() == Some(b.name.as_str());
                (format!("naval_parent_{}::{}", b.hull, b.name), b.name, true, selected)
            })
            .collect()
    } else {
        q.hulls()
            .into_iter()
            .map(|h| {
                let selected = state.source.is_none() && state.hull == h.hull;
                (format!("naval_hull_{}", h.hull), ui.loc.resolve(&h.hull), h.unlocked, selected)
            })
            .collect()
    };
    let page = state.bases_page.min(bases.len().saturating_sub(1) / PAGE);
    for (i, (key, name, unlocked, selected)) in bases.iter().skip(page * PAGE).take(PAGE).enumerate() {
        let label = format!(
            "{}{}{}",
            if *selected { "> " } else { "" },
            name,
            if *unlocked { String::new() } else { format!(" · {}", ui.loc.text("ENGINE_TANK_LOCKED_SHORT")) }
        );
        let r = rect(22.0, 172.0 + i as f32 * 43.0, 252.0, 38.0);
        if *unlocked {
            button(ui, canvas, key.clone(), &label, r);
        } else {
            disabled(ui, canvas, key.clone(), &label, r);
        }
    }
    if bases.is_empty() {
        ui.draw_text(canvas, "hoi_16mbs", "ENGINE_NAVAL_NO_MODELS", rect(22.0, 181.0, 252.0, 70.0), TextAlign::Left, true);
    }
    if let Some((_, obsolete)) = q.obsolete_toggle(&state.draft) {
        button(
            ui,
            canvas,
            "naval_obsolete".into(),
            if obsolete { "ENGINE_NAVAL_DESIGN_RESTORE" } else { "ENGINE_NAVAL_DESIGN_OBSOLETE" },
            rect(22.0, 561.0, 252.0, 27.0),
        );
    }
    paged(ui, canvas, page, bases.len(), x + 22.0, y + 526.0, "naval_list_prev", "naval_list_next");
    if state.choosing_mio {
        ui.draw_text(canvas, "hoi_18mbs", "ENGINE_AIR_MIO", rect(302.0, 130.0, 666.0, 28.0), TextAlign::Left, false);
        button(ui, canvas, "naval_mio_default".into(), "ENGINE_NAVAL_MIO_NONE", rect(302.0, 167.0, 666.0, 30.0));
        let mios = q.mios(&state.draft);
        let page = state.page.min(mios.len().saturating_sub(1) / PAGE);
        for (i, m) in mios.iter().skip(page * PAGE).take(PAGE).enumerate() {
            let label = format!("{}{}", if state.mio.as_deref() == Some(m.token.as_str()) { "> " } else { "" }, ui.loc.resolve(&m.name));
            button(ui, canvas, format!("naval_mio_pick_{}", m.token), &label, rect(302.0, 207.0 + i as f32 * 38.0, 666.0, 33.0));
        }
        if mios.is_empty() {
            ui.draw_text(canvas, "hoi_16mbs", "ENGINE_NAVAL_MIO_EMPTY", rect(302.0, 210.0, 666.0, 50.0), TextAlign::Left, true);
        }
        paged(ui, canvas, page, mios.len(), x + 302.0, y + 526.0, "naval_module_prev", "naval_module_next");
        button(ui, canvas, "naval_module_back".into(), "ENGINE_DESIGNER_BACK", rect(838.0, 526.0, 130.0, 28.0));
    } else if let Some(slot) = state.slot.as_deref() {
        ui.draw_text(
            canvas,
            "hoi_18mbs",
            &format!("{}: {}", ui.loc.text("ENGINE_TANK_MODULE"), slot_label(ui, slot)),
            rect(302.0, 130.0, 666.0, 28.0),
            TextAlign::Left,
            false,
        );
        let modules = q.candidates(&state.draft, slot);
        let page = state.page.min(modules.len().saturating_sub(1) / PAGE);
        for (i, m) in modules.iter().skip(page * PAGE).take(PAGE).enumerate() {
            let label = if m.module == "empty" { ui.loc.text("ENGINE_TANK_REMOVE") } else { ui.loc.resolve(&m.module) };
            let label = if !m.unlocked {
                format!("{label} · {}", ui.loc.text("ENGINE_TANK_LOCKED_SHORT"))
            } else if !m.compatible {
                format!("{label} · {}", ui.loc.text("ENGINE_NAVAL_INCOMPATIBLE"))
            } else {
                label
            };
            let r = rect(302.0, 172.0 + i as f32 * 43.0, 666.0, 38.0);
            let key = format!("naval_module_pick_{}", m.module);
            if m.unlocked && m.compatible {
                button(ui, canvas, key, &label, r);
            } else {
                disabled(ui, canvas, key, &label, r);
            }
        }
        paged(ui, canvas, page, modules.len(), x + 302.0, y + 526.0, "naval_module_prev", "naval_module_next");
        button(ui, canvas, "naval_module_back".into(), "ENGINE_DESIGNER_BACK", rect(838.0, 526.0, 130.0, 28.0));
    } else {
        if q.modular() {
            let slots = q.slots(&state.draft);
            let page = state.slots_page.min(slots.len().saturating_sub(1) / PAGE);
            for (i, s) in slots.iter().skip(page * PAGE).take(PAGE).enumerate() {
                let module = s.module.as_deref().map(|m| ui.loc.resolve(m)).unwrap_or_else(|| ui.loc.text("ENGINE_TANK_EMPTY"));
                let label = format!("{}{}: {module}", slot_label(ui, &s.slot), if s.required { " *" } else { "" });
                button(ui, canvas, format!("naval_slot_{}", s.slot), &label, rect(302.0, 140.0 + i as f32 * 43.0, 392.0, 38.0));
            }
            paged(ui, canvas, page, slots.len(), x + 302.0, y + 526.0, "naval_slots_prev", "naval_slots_next");
        } else {
            ui.draw_text(canvas, "hoi_16mbs", "ENGINE_NAVAL_LEGACY", rect(302.0, 136.0, 392.0, 45.0), TextAlign::Left, true);
            for (i, u) in q.upgrades(&state.draft).iter().take(PAGE).enumerate() {
                let dy = 192.0 + i as f32 * 38.0;
                ui.draw_text(
                    canvas,
                    "hoi_16mbs",
                    &format!("{}: {}/{}", ui.loc.resolve(&u.token), u.level, u.maximum),
                    rect(302.0, dy, 274.0, 30.0),
                    TextAlign::Left,
                    false,
                );
                for (j, delta, enabled) in [(0, -1, u.level > 0), (1, 1, u.can_raise)] {
                    let r = rect(586.0 + j as f32 * 55.0, dy, 44.0, 28.0);
                    let key = format!("naval_upgrade_{}:{delta}", u.token);
                    let label = if delta < 0 { "-" } else { "+" };
                    if enabled {
                        button(ui, canvas, key, label, r);
                    } else {
                        disabled(ui, canvas, key, label, r);
                    }
                }
            }
        }
        let preview = state.preview(q);
        if let Some(s) = preview.stats.as_ref() {
            ui.draw_text(
                canvas,
                "hoi_18mbs",
                &format!("IC: {:.1}", s.build_cost_ic),
                rect(722.0, 130.0, 246.0, 24.0),
                TextAlign::Left,
                false,
            );
            let stats = [
                ("ENGINE_NAVAL_LIGHT_ATTACK", s.lg_attack),
                ("ENGINE_NAVAL_HEAVY_ATTACK", s.hg_attack),
                ("ENGINE_NAVAL_TORPEDO", s.torpedo_attack),
                ("ENGINE_NAVAL_SUB_ATTACK", s.sub_attack),
                ("ENGINE_NAVAL_AA", s.anti_air_attack),
                ("ENGINE_TANK_ARMOR", s.armor_value),
                ("ENGINE_TANK_SPEED", s.naval_speed),
                ("ENGINE_NAVAL_RANGE", s.naval_range),
                (if ui.loc.language.contains("chinese") { "支援容量" } else { "Support capacity" }, s.naval_general_support),
                (if ui.loc.language.contains("chinese") { "維修支援容量" } else { "Repair support capacity" }, s.naval_repair_support),
                ("ENGINE_NAVAL_HP", s.max_strength),
                ("ENGINE_TANK_RELIABILITY", s.reliability * 100.0),
                ("ENGINE_NAVAL_SURFACE_DETECTION", s.surface_detection),
                ("ENGINE_NAVAL_SUB_DETECTION", s.sub_detection),
                ("ENGINE_NAVAL_DECK", s.carrier_size),
                ("ENGINE_NAVAL_FUEL", s.fuel_consumption),
                ("ENGINE_NAVAL_LIGHT_PIERCING", s.lg_armor_piercing),
                ("ENGINE_NAVAL_HEAVY_PIERCING", s.hg_armor_piercing),
                ("ENGINE_NAVAL_SURFACE_VISIBILITY", s.surface_visibility),
                ("ENGINE_NAVAL_SUB_VISIBILITY", s.sub_visibility),
                ("ENGINE_NAVAL_MANPOWER", s.manpower),
                ("ENGINE_NAVAL_DOMINANCE", s.naval_dominance_factor),
                ("ENGINE_NAVAL_EVASION", s.evasion),
                ("ENGINE_NAVAL_LIGHT_HIT", s.naval_light_gun_hit_chance_factor * 100.0),
                ("ENGINE_NAVAL_HEAVY_HIT", s.naval_heavy_gun_hit_chance_factor * 100.0),
                ("ENGINE_NAVAL_TORPEDO_HIT", s.naval_torpedo_hit_chance_factor * 100.0),
                ("ENGINE_NAVAL_TORPEDO_PROTECTION", s.naval_torpedo_damage_reduction_factor * 100.0),
                ("ENGINE_NAVAL_TORPEDO_CRITICAL", s.naval_torpedo_enemy_critical_chance_factor * 100.0),
                ("ENGINE_NAVAL_WEATHER", s.naval_weather_penalty_factor * 100.0),
            ];
            let page = state.stats_page.min(stats.len().saturating_sub(1) / 14);
            for (i, (key, value)) in stats.iter().skip(page * 14).take(14).enumerate() {
                let percent = matches!(
                    *key,
                    "ENGINE_TANK_RELIABILITY"
                        | "ENGINE_NAVAL_LIGHT_HIT"
                        | "ENGINE_NAVAL_HEAVY_HIT"
                        | "ENGINE_NAVAL_TORPEDO_HIT"
                        | "ENGINE_NAVAL_TORPEDO_PROTECTION"
                        | "ENGINE_NAVAL_TORPEDO_CRITICAL"
                        | "ENGINE_NAVAL_WEATHER"
                );
                let label = format!("{}: {:.1}{}", ui.loc.text(key), value, if percent { "%" } else { "" });
                ui.draw_text(canvas, "hoi_16mbs", &label, rect(722.0, 164.0 + i as f32 * 24.0, 246.0, 23.0), TextAlign::Left, false);
            }
            let resources = preview
                .resources
                .iter()
                .filter(|(_, v)| **v > 0.0)
                .map(|(k, v)| format!("{} {v:.1}", ui.loc.resolve(&format!("PRODUCTION_MATERIALS_{}", k.to_uppercase()))))
                .collect::<Vec<_>>()
                .join(" · ");
            ui.draw_text(canvas, "hoi_16mbs", &resources, rect(722.0, 502.0, 246.0, 23.0), TextAlign::Left, false);
            if page > 0 {
                button(ui, canvas, "naval_stats_prev".into(), "ENGINE_SAVEDLG_PREV", rect(722.0, 526.0, 116.0, 28.0));
            }
            if (page + 1) * 14 < stats.len() {
                button(ui, canvas, "naval_stats_next".into(), "ENGINE_SAVEDLG_NEXT", rect(848.0, 526.0, 120.0, 28.0));
            }
        }
        let status = if let Some(error) = preview.blocker.as_deref() {
            error_text(ui, error)
        } else {
            format!("{}: {:.1} XP", ui.loc.text("ENGINE_TANK_COST"), preview.xp_cost.unwrap_or(0) as f64 / 100.0)
        };
        ui.draw_text(canvas, "hoi_16mbs", &status, rect(302.0, 557.0, 666.0, 24.0), TextAlign::Left, false);
        button(ui, canvas, "naval_reset".into(), "ENGINE_TANK_RESET", rect(688.0, 596.0, 130.0, 29.0));
        if state.command(q).is_ok() {
            button(ui, canvas, "naval_save".into(), "ENGINE_TANK_SAVE", rect(838.0, 596.0, 130.0, 29.0));
        } else {
            disabled(ui, canvas, "naval_save".into(), "ENGINE_TANK_SAVE", rect(838.0, 596.0, 130.0, 29.0));
        }
    }
    ui.draw_text(canvas, "hoi_16mbs", "ENGINE_NAVAL_HELP", rect(22.0, 582.0, 638.0, 48.0), TextAlign::Left, true);
}

#[cfg(test)]
#[path = "naval_designer_ui_unit_tests.rs"]
mod tests;
