//! GUI test requests go through the same input methods as winit events.
use super::*;
use crate::automation::{Control, Input, Pending, Request, Transport};
use serde_json::{Value, json};

fn string<'a>(p: &'a Value, key: &str) -> Result<&'a str, String> {
    p.get(key).and_then(Value::as_str).ok_or_else(|| format!("missing string: {key}"))
}
fn number(p: &Value, key: &str) -> Result<f64, String> {
    p.get(key).and_then(Value::as_f64).ok_or_else(|| format!("missing number: {key}"))
}
fn key(name: &str) -> Result<KeyCode, String> {
    Ok(match name {
        "Escape" => KeyCode::Escape,
        "Enter" => KeyCode::Enter,
        "Backspace" => KeyCode::Backspace,
        "Tab" => KeyCode::Tab,
        "Space" => KeyCode::Space,
        "Control" => KeyCode::ControlLeft,
        "Shift" => KeyCode::ShiftLeft,
        "Alt" => KeyCode::AltLeft,
        "A" => KeyCode::KeyA,
        "S" => KeyCode::KeyS,
        "N" => KeyCode::KeyN,
        "F1" => KeyCode::F1,
        "F2" => KeyCode::F2,
        "F3" => KeyCode::F3,
        "F4" => KeyCode::F4,
        "F5" => KeyCode::F5,
        "F6" => KeyCode::F6,
        "F7" => KeyCode::F7,
        "F8" => KeyCode::F8,
        "F9" => KeyCode::F9,
        "F10" => KeyCode::F10,
        "ArrowDown" => KeyCode::ArrowDown,
        "ArrowUp" => KeyCode::ArrowUp,
        "ArrowLeft" => KeyCode::ArrowLeft,
        "ArrowRight" => KeyCode::ArrowRight,
        "Delete" => KeyCode::Delete,
        "Home" => KeyCode::Home,
        "End" => KeyCode::End,
        _ => return Err(format!("unsupported key: {name}")),
    })
}

impl App {
    pub(super) fn update_control_tree(&mut self) {
        #[cfg(test)]
        let test_inventory = self.test_settings_path.is_some();
        #[cfg(not(test))]
        let test_inventory = false;
        if self.automation.is_none() && !cfg!(feature = "accessibility") && !test_inventory {
            return;
        }
        let Some(canvas) = &self.ui_canvas else {
            return;
        };
        let (width, height) = (canvas.width as f32, canvas.height as f32);
        let mut controls = Vec::new();
        for hit in &self.ui.hits {
            let r = hit.rect;
            if r.w <= 0.0 || r.h <= 0.0 || r.x + r.w <= 0.0 || r.y + r.h <= 0.0 || r.x >= width || r.y >= height {
                continue;
            }
            if hit.name.ends_with("background") {
                continue;
            } // Pointer shield, not an interactive control.
            let visible = [r.x.max(0.0), r.y.max(0.0), (r.x + r.w).min(width) - r.x.max(0.0), (r.y + r.h).min(height) - r.y.max(0.0)];
            let cx = visible[0] + visible[2] / 2.0;
            let cy = visible[1] + visible[3] / 2.0;
            let label = self
                .ui
                .labels
                .iter()
                .enumerate()
                .filter(|(i, (_, t))| {
                    if self.ui.transient_labels.contains(i) {
                        return false;
                    }
                    // Text rectangles often span their whole column; compare their origin.
                    t.x >= r.x - 1.0 && t.x < r.x + r.w && t.y >= r.y - 1.0 && t.y < r.y + r.h
                })
                .map(|(_, (t, _))| crate::automation::plain_text(t))
                .collect::<Vec<_>>()
                .join(" ");
            let mut node = Control {
                id: hit.name.clone(),
                name: if label.is_empty() { hit.name.replace('_', " ") } else { label },
                role: "button".into(),
                rect: visible,
                enabled: None,
                value: None,
                focused: false,
                actions: vec!["click".into()],
                hit: hit.name.clone(),
            };
            // A control covered by a modal or another hit cannot be activated through it.
            if self.ui.hits.iter().rev().find(|h| h.rect.contains(cx, cy)).is_none_or(|h| h.name != hit.name) {
                continue;
            }
            if let Some((_, enabled, name)) = self.ui.control_states.get(&hit.name) {
                node.enabled = Some(*enabled);
                node.name = name.clone();
            }
            if let Some(i) = hit.name.strip_prefix("air_frame_").and_then(|s| s.parse::<usize>().ok())
                && let Some(frame) = crate::query::designers::DesignerQueries::new(&self.world, self.player).airframes().get(i)
            {
                node.id = format!("airframe/{frame}");
                node.enabled = Some(crate::query::designers::DesignerQueries::new(&self.world, self.player).design_type_unlocked(frame));
            }
            if let Some(i) = hit.name.strip_prefix("targeted_complete_").and_then(|s| s.parse::<usize>().ok())
                && let Some(row) = self.snap.targeted_active.get(i)
            {
                node.id = format!("targeted/{}/{}/{}", row.category, row.decision, row.target_key);
                node.enabled = Some(row.completion.as_ref().is_some_and(Result::is_ok));
                node.name = format!("{} · {} · {}", self.ui.loc.resolve(&row.decision), self.country_label_for_target(row), node.name);
            }
            if let Some(i) = hit.name.strip_prefix("targeted_launch_").and_then(|s| s.parse::<usize>().ok())
                && let Some(row) = self.snap.targeted_offers.get(i)
            {
                node.id = format!(
                    "targeted-launch/{}/{}/{}",
                    row.category,
                    row.decision,
                    if row.target.is_some() { row.target_key.as_str() } else { "none" }
                );
                node.enabled = Some(row.target.is_some() && row.verdict == crate::targeted_decision_runtime::TargetedVerdict::Allowed);
                node.name = format!("{} · {} · {}", self.ui.loc.resolve(&row.decision), self.ui.loc.resolve(&row.target_key), node.name);
            }
            if hit.name == "air_name" {
                node.value = self.prod.air.as_ref().map(|a| a.name.clone());
                node.focused = self.prod.air.as_ref().is_some_and(|a| a.editing_name);
                node.role = "text_input".into();
                node.actions.extend(["focus".into(), "set_value".into()]);
            }
            if hit.name == "air_save" {
                node.enabled = self
                    .prod
                    .air
                    .as_ref()
                    .map(|air| air.command(&crate::query::designers::DesignerQueries::new(&self.world, self.player)).is_ok());
            }
            if let Some(id) = hit.name.strip_prefix("intel_hire_").and_then(|s| s.parse::<u64>().ok())
                && let Some(candidate_name) = crate::query::app::operative_candidate_name(&self.world, self.player, id)
            {
                node.name = format!("{} · {}", candidate_name, node.name);
            }
            controls.push(node);
        }
        // Panels also publish drawn, disabled buttons that do not have a hit rectangle,
        // in id order so the published tree is the same in every run.
        let mut drawn: Vec<_> = self.ui.control_states.iter().collect();
        drawn.sort_unstable_by(|a, b| a.0.cmp(b.0));
        for (id, (r, enabled, name)) in drawn {
            if !*enabled && !controls.iter().any(|n| &n.hit == id) && r.x >= 0.0 && r.y >= 0.0 && r.x + r.w <= width && r.y + r.h <= height
            {
                controls.push(Control {
                    id: id.clone(),
                    name: name.clone(),
                    role: "button".into(),
                    rect: [r.x, r.y, r.w, r.h],
                    enabled: Some(false),
                    value: None,
                    focused: false,
                    actions: vec![],
                    hit: String::new(),
                });
            }
        }
        controls.sort_by(|a, b| a.id.cmp(&b.id));
        for (i, (text, r)) in self.ui.labels.iter().enumerate() {
            if r.x + r.w <= 0.0 || r.y + r.h <= 0.0 || r.x >= width || r.y >= height {
                continue;
            }
            controls.push(Control {
                id: format!("label/{}/{i}", self.panel.as_deref().unwrap_or("screen")),
                name: crate::automation::plain_text(text),
                role: "label".into(),
                rect: [r.x, r.y, r.w, r.h],
                enabled: None,
                value: None,
                focused: false,
                actions: vec![],
                hit: String::new(),
            });
        }
        // Inventory and native accessibility expose physical window bounds.
        let viewport = self.ui_viewport();
        for control in &mut controls {
            control.rect = viewport.physical_rect(control.rect);
        }
        self.control_tree.update(controls);
        #[cfg(feature = "accessibility")]
        if let Some(bridge) = &mut self.accessibility {
            let focus = self.prod.air.as_ref().filter(|a| a.editing_name).map(|_| "air_name");
            bridge.update(&self.control_tree, focus);
        }
    }

    fn country_label_for_target(&self, row: &crate::render::TargetedRow) -> String {
        match row.target {
            crate::targeted_decision_candidates::TargetId::Country(c) => self.country_name(c),
            _ => self.ui.loc.resolve(&row.target_key),
        }
    }

    pub(super) fn pointer_click(&mut self, id: &str) -> Result<(), String> {
        let node = self.control_tree.find(id)?.clone();
        let (x, y) = node.center();
        if self.button_hit_at(x, y).as_deref() != Some(node.hit.as_str()) {
            return Err("control is occluded; input rejected".into());
        }
        self.input_cursor(winit::dpi::PhysicalPosition::new(x as f64, y as f64));
        self.input_mouse(ElementState::Pressed, MouseButton::Left);
        self.input_mouse(ElementState::Released, MouseButton::Left);
        Ok(())
    }
    fn button_hit_at(&self, x: f32, y: f32) -> Option<String> {
        let point = self.ui_viewport().logical_point(Vec2::new(x, y));
        let (x, y) = (point.x, point.y);
        self.ui.hits.iter().rev().find(|h| h.rect.contains(x, y)).map(|h| h.name.clone())
    }

    pub(super) fn input_text(&mut self, text: &str) -> Result<(), String> {
        let editable = self.prod.air.as_ref().is_some_and(|a| a.editing_name) || self.save_dialog.is_some() || self.find_open;
        if !editable || text.chars().count() > 4096 {
            return Err("no supported text field focused, or text exceeds 4096 characters".into());
        }
        self.input_key(KeyCode::F24, ElementState::Pressed, Some(text), false);
        self.input_key(KeyCode::F24, ElementState::Released, None, false);
        Ok(())
    }

    fn handle_test(&mut self, request: &Request) -> Result<u64, String> {
        let p = &request.params;
        if p.get("revision").is_some_and(|v| v.as_u64() != Some(self.control_tree.revision)) {
            return Err("stale control tree revision; read ui.snapshot again".into());
        }
        match request.method.as_str() {
            "player.observe" | "player.query" => {
                if !self.sim.paused.load(Ordering::Relaxed) || self.screen != frontend::Screen::Game || self.ingame_menu {
                    return Err("player operation requires a paused game without an open menu".into());
                }
            }
            "player.command" | "player.save" | "player.load" => {
                if !self.sim.paused.load(Ordering::Relaxed) || self.screen != frontend::Screen::Game || self.ingame_menu {
                    return Err("player operation requires a paused game without an open menu".into());
                }
                let (ticket, reply) = if request.method == "player.command" {
                    self.sim.player_action(self.player, serde_json::from_value(p.clone()).map_err(|e| e.to_string())?)
                } else {
                    self.sim.player_file(
                        self.player,
                        serde_json::from_value(p.clone()).map_err(|e| e.to_string())?,
                        request.method == "player.load",
                    )
                };
                self.test_player_reply = Some(reply);
                return Ok(ticket);
            }
            "ui.snapshot" | "world.snapshot" | "ui.screenshot" => {
                if request.method == "ui.screenshot" {
                    string(p, "path")?;
                }
            }
            "ui.click" => self.pointer_click(string(p, "node")?)?,
            "ui.pointer" => {
                let (x, y) = (number(p, "x")?, number(p, "y")?);
                let size = self.renderer.as_ref().map(|r| r.size()).ok_or("window unavailable")?;
                if x < 0.0 || y < 0.0 || x >= size.0 as f64 || y >= size.1 as f64 {
                    return Err("pointer outside window".into());
                }
                let button = match p.get("button").and_then(Value::as_str).unwrap_or("left") {
                    "left" => MouseButton::Left,
                    "right" => MouseButton::Right,
                    _ => return Err("unsupported mouse button".into()),
                };
                self.input_cursor(winit::dpi::PhysicalPosition::new(x, y));
                self.input_mouse(ElementState::Pressed, button);
                self.input_mouse(ElementState::Released, button);
            }
            "ui.scroll" => {
                let (x, y, steps) = (number(p, "x")?, number(p, "y")?, number(p, "steps")?);
                let size = self.renderer.as_ref().map(|r| r.size()).ok_or("window unavailable")?;
                if x < 0.0 || y < 0.0 || x >= size.0 as f64 || y >= size.1 as f64 || steps.abs() > 100.0 {
                    return Err("invalid scroll position or amount".into());
                }
                self.input_cursor(winit::dpi::PhysicalPosition::new(x, y));
                self.input_scroll(MouseScrollDelta::LineDelta(0.0, aoww_types::cast::f64_to_f32(steps)));
            }
            "ui.key" => {
                let code = key(string(p, "key")?)?;
                let modifiers = p
                    .get("modifiers")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().map(|s| key(s.as_str().ok_or("modifier must be a string")?)).collect::<Result<Vec<_>, String>>())
                    .transpose()?
                    .unwrap_or_default();
                if modifiers.iter().any(|k| !matches!(k, KeyCode::ControlLeft | KeyCode::ShiftLeft | KeyCode::AltLeft)) {
                    return Err("invalid key modifier".into());
                }
                for m in &modifiers {
                    self.input_key(*m, ElementState::Pressed, None, false);
                }
                self.input_key(code, ElementState::Pressed, None, false);
                self.input_key(code, ElementState::Released, None, false);
                for m in modifiers.iter().rev() {
                    self.input_key(*m, ElementState::Released, None, false);
                }
            }
            "ui.text" => self.input_text(string(p, "text")?)?,
            "sim.advance" => {
                let days = p.get("days").and_then(Value::as_u64).filter(|n| (1..=365).contains(n)).ok_or("days must be 1..365")?;
                if !self.sim.paused.load(Ordering::Relaxed) || self.screen != frontend::Screen::Game || self.ingame_menu {
                    return Err("day stepping requires a paused game without an open menu".into());
                }
                return Ok(self.sim.advance_paused(aoww_types::cast::to_u32(days)));
            }
            "file.save" => {
                self.test_file_result = None;
                self.sim.command(crate::sim::Command::Country(crate::sim::CountryCommand::SaveGame { path: string(p, "path")?.into() }));
            }
            "file.load" => {
                self.test_file_result = None;
                self.sim.replace_world(crate::runner::Control::Load(string(p, "path")?.into()));
            }
            "app.quit" => {}
            _ => return Err(format!("unknown method: {}", request.method)),
        }
        self.overlay_dirty = true;
        Ok(self.sim.barrier())
    }

    pub(super) fn poll_test_input(&mut self) {
        #[cfg(feature = "accessibility")]
        self.poll_accessibility();
        if self.pending_test.is_some() || self.renderer.is_none() {
            return;
        }
        let Some(transport) = &self.automation else {
            return;
        };
        let input = match transport.rx.try_recv() {
            Ok(i) => i,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(_) => {
                self.quit = true;
                return;
            }
        };
        match input {
            Input::Eof => self.quit = true,
            Input::Invalid(error) => {
                if Transport::reply(None, Err(error)).is_err() {
                    self.quit = true;
                }
            }
            Input::Request(request) => {
                self.sync_simulation();
                self.refresh_overlay(true);
                self.update_control_tree();
                match self.handle_test(&request) {
                    Ok(ticket) => {
                        self.pending_test = Some(Pending {
                            request,
                            ticket,
                            started: Instant::now(),
                            day_before: crate::query::app::simulation_day(&self.world),
                        })
                    }
                    Err(error) => {
                        if Transport::reply(Some(request.id), Err(error)).is_err() {
                            self.quit = true;
                        }
                    }
                }
            }
        }
    }

    pub(super) fn finish_test_input(&mut self) {
        let Some(pending) = &self.pending_test else {
            return;
        };
        let published = self.sim.published.lock().unwrap_or_else(|e| e.into_inner());
        let ready = published.completed_ticket >= pending.ticket && published.version == self.seen_version;
        drop(published);
        if !ready && pending.started.elapsed() < Duration::from_secs(60) {
            return;
        }
        let Some(pending) = self.pending_test.take() else {
            return;
        };
        let result = if !ready {
            self.quit = true;
            Err("simulation acknowledgement timed out; closing session".into())
        } else {
            self.test_result(&pending)
        };
        if Transport::reply(Some(pending.request.id), result).is_err() || pending.request.method == "app.quit" {
            self.quit = true;
        }
    }

    fn test_result(&mut self, pending: &Pending) -> Result<Value, String> {
        let mut value = json!({"frame":self.rendered_frame,"revision":self.control_tree.revision,"simulation_version":self.seen_version,"ticket":pending.ticket,"day":crate::query::app::simulation_day(&self.world),"paused":self.sim.paused.load(Ordering::Relaxed),"panel":self.panel,"notice":self.notice.as_ref().map(|n|n.0.as_str()),"file_alert":self.file_alert.as_ref().map(|a|a.text.as_str())});
        match pending.request.method.as_str() {
            "player.observe" | "player.query" | "player.command" | "player.save" | "player.load" => {
                // Sample the world and its revision together, including concurrent human input.
                let (world, revision) = {
                    let published = self.sim.published.lock().unwrap_or_else(|e| e.into_inner());
                    (std::sync::Arc::clone(&published.world), published.player_revision)
                };
                let state = crate::player::observe(&world, self.player, revision, Some(&self.ui.loc))?;
                if pending.request.method == "player.observe" {
                    return Ok(state);
                }
                if pending.request.method == "player.query" {
                    let q = serde_json::from_value(pending.request.params.clone()).map_err(|e| e.to_string())?;
                    return Ok(
                        json!({"query":crate::player::query(&world,self.player,revision,&q,Some(&self.ui.loc))?,"observation":state}),
                    );
                }
                let receipt = self.test_player_reply.take().ok_or("player reply missing")?.try_recv().map_err(|e| e.to_string())??;
                return Ok(json!({"receipt":receipt,"observation":state}));
            }
            "file.save" | "file.load" => {
                if let Some(obj) = value.as_object_mut() {
                    obj.insert("path".into(), json!(self.test_file_result.take().ok_or("file operation produced no feedback")??));
                }
            }
            "ui.snapshot" => {
                if let Some(obj) = value.as_object_mut() {
                    obj.insert("controls".into(), serde_json::to_value(&self.control_tree.controls).map_err(|e| e.to_string())?);
                    obj.insert("window".into(), json!(self.renderer.as_ref().map(|r| r.size())));
                    obj.insert("coordinates".into(), json!("physical_pixels"));
                    obj.insert(
                        "root".into(),
                        json!({"id":"window","name":"aoww","role":"window","children":self.control_tree.controls.iter().map(|n|n.id.as_str()).collect::<Vec<_>>()}),
                    );
                }
            }
            "world.snapshot" => {
                if let Some(obj) = value.as_object_mut() {
                    obj.insert("state".into(), self.test_world_state());
                }
            }
            "sim.advance" => {
                if let Some(obj) = value.as_object_mut() {
                    obj.insert("advanced".into(), json!(crate::query::app::simulation_day(&self.world).saturating_sub(pending.day_before)));
                    obj.insert("blocked_on_event".into(), json!((self.snap.player_event.is_some() || self.snap.operative_event.is_some())));
                }
            }
            "ui.screenshot" => {
                let path = string(&pending.request.params, "path")?;
                let image = self.renderer.as_ref().ok_or("renderer unavailable")?.capture()?;
                let pixels: Vec<u32> =
                    image.rgba.as_chunks::<4>().0.iter().map(|p| ((p[0] as u32) << 16) | ((p[1] as u32) << 8) | p[2] as u32).collect();
                crate::render::write_png(std::path::Path::new(path), &pixels, image.width as usize, image.height as usize)?;
                if let Some(obj) = value.as_object_mut() {
                    obj.insert("path".into(), json!(path));
                }
            }
            _ => {}
        }
        Ok(value)
    }

    fn test_world_state(&self) -> Value {
        crate::query::app::automation_world_state(&crate::query::RULES, &self.world, &self.snap, self.player)
    }
}

#[cfg(test)]
#[path = "automation_ui_icon_shortcut_tests.rs"]
mod icon_shortcut_tests;
