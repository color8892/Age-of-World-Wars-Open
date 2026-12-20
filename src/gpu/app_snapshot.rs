//! Simulation snapshot synchronization and presentation descriptions.
use super::*;

impl App {
    pub(super) fn province_at(&self, screen: Vec2) -> u32 {
        let Some(r) = &self.renderer else { return 0 };
        let (w, h) = r.size();
        let Some(p) = self.camera.pick(screen, Vec2::new(w as f32, h as f32)) else { return 0 };
        crate::query::presentation::map_province_at(&self.world, p.x, p.y)
    }

    pub(super) fn describe(&self, p: u32) -> String {
        if p == 0 {
            return String::new();
        }
        let loc = &self.ui.loc;
        let description = crate::query::presentation::province_description(
            &crate::query::RULES,
            &self.world,
            &self.snap,
            &self.data,
            &self.prov_state,
            self.player,
            p,
        );
        let mut s = format!("省份 {p}");
        let vp_key = format!("VICTORY_POINTS_{p}");
        if loc.entries.contains_key(&vp_key) {
            s += &format!(" {}", loc.resolve(&vp_key));
        }
        if let Some(id) = description.state_id {
            s += &format!(" | {}", loc.resolve(&format!("STATE_{id}")));
        }
        if let Some(tag) = description.controller_tag.as_ref() {
            s += &format!(" | 控制者 {}", loc.resolve(tag));
        }
        s += &format!(" | {}", loc.resolve(&description.terrain_key));
        let divs = description.divisions;
        s += &format!(" | {divs} 個師");
        s
    }

    pub(super) fn country_name(&self, c: u16) -> String {
        country_name(&self.ui.loc, &self.world, c)
    }

    pub(super) fn event_text(&self, e: &crate::country_ai::Event) -> String {
        use crate::country_ai::Event;
        let n = |c: u16| self.country_name(c);
        match *e {
            Event::War { attacker, defender, .. } => format!("{} 向 {} 宣戰", n(attacker), n(defender)),
            Event::Justify { country, target, .. } => format!("{} 開始對 {} 正當化戰爭目標", n(country), n(target)),
            Event::Guarantee { guarantor, attacker, defender, .. } => {
                format!("{} 為保障 {} 對 {} 宣戰", n(guarantor), n(defender), n(attacker))
            }
            Event::CallToArms { caller, ally, enemy, .. } => format!("{} 響應 {} 盟約，對 {} 參戰", n(ally), n(caller), n(enemy)),
            Event::Capitulation { country, annexed_by, .. } => format!("{} 投降，被 {} 吞併", n(country), n(annexed_by)),
            Event::Peace { a, b, .. } => format!("{} 與 {} 白色和平", n(a), n(b)),
            Event::Focus { country, focus, ref id, .. } => format!(
                "{} 完成國策「{}」",
                n(country),
                self.ui.loc.resolve(id.as_deref().unwrap_or(&crate::query::government::event_focus_key(&self.world, country, focus)))
            ),
            Event::Tech { country, tech, .. } => {
                format!("{} 完成科技「{}」", n(country), self.ui.loc.resolve(&crate::query::government::event_tech_key(&self.world, tech)))
            }
            Event::EventAnswered { .. } => answered_news(&self.ui.loc, None),
        }
    }

    /// Pulls the latest simulation day and refreshes GPU buffers when needed.
    pub(super) fn sync_simulation(&mut self) {
        self.pump_player_ui_actions();
        self.poll_pending_replies();
        let published_world;
        let prev_date;
        let (
            fresh,
            new_events,
            file_feedback,
            player_notices,
            command_failures,
            choice_receipts,
            choice_failures,
            completed_ticket,
            session_changed,
        ) = {
            let mut p = self.sim.published.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(reason) = &p.failure {
                // Refreshed every frame so the stop notice never expires.
                let text = self.ui.loc.template("ENGINE_SIM_STOPPED", &[("ERROR", reason)]);
                if self.notice.as_ref().is_none_or(|(shown, _)| *shown != text) {
                    self.overlay_dirty = true;
                }
                self.notice = Some((text, Instant::now()));
            }
            if p.version == self.seen_version && !self.mode_changed {
                drop(p);
                self.pump_command_notice();
                return;
            }
            if p.version != self.seen_version {
                self.day_started = Instant::now();
            }
            self.seen_version = p.version;
            published_world = Arc::clone(&p.world);
            prev_date = self.date;
            self.date = p.date;
            self.day_ms = p.last_day.total().as_secs_f64() * 1000.0;
            let new_events = std::mem::take(&mut p.events);
            let file_feedback = std::mem::take(&mut p.file_feedback);
            let player_notices = std::mem::take(&mut p.player_notices);
            // Successful receipts acknowledge execution without creating a notice.
            p.command_receipts.clear();
            let command_failures = std::mem::take(&mut p.command_failures);
            for (owner, feedback) in std::mem::take(&mut p.targeted_feedback) {
                if owner == self.player {
                    self.notice = Some((decision_ui::feedback_text(&self.ui.loc, &feedback), Instant::now()));
                }
            }
            let session_changed = self.event_choice_epoch != p.event_choice_epoch;
            self.event_choice_epoch = p.event_choice_epoch;
            (
                p.snap.clone(),
                new_events,
                file_feedback,
                player_notices,
                command_failures,
                std::mem::take(&mut p.event_choice_receipts),
                std::mem::take(&mut p.event_choice_failures),
                p.completed_ticket,
                session_changed,
            )
        };
        // The last GUI reference can own an entire retired World. Release it
        // after unlocking publication so destruction cannot stall the runner.
        self.world = published_world;
        if session_changed {
            self.command_notices.clear();
            self.notice = None;
        }
        self.apply_player_notices(player_notices);
        // Failure/cancel outcomes are displayed only for this exact local click
        // and current role, never attributed to another country's stale request.
        for (ticket, context, reason) in choice_failures {
            if self.event_news_context == Some((ticket, context)) && context.owner == self.player {
                self.notice = Some((reason.message(self.ui.loc.language.contains("chinese")).into(), Instant::now()));
                self.overlay_dirty = true;
            }
        }
        let loaded = file_feedback.iter().any(|f| matches!(f, crate::runner::FileFeedback::Loaded(_)));
        // A load publishes a date too. Rotate only after forward simulation,
        // never on startup, a paused redraw or a session replacement.
        let interval = self.config.autosave_days;
        let day = aoww_core::sim::world_day::day_of(self.date);
        if !loaded && !session_changed && crossed_autosave_boundary(aoww_core::sim::world_day::day_of(prev_date), day, interval) {
            self.sim.command(crate::sim::Command::Country(crate::sim::CountryCommand::SaveGame { path: "autosave.aoww".into() }));
        }
        let context = select_answer_context(
            self.event_news_context,
            &choice_receipts,
            &new_events,
            self.player,
            crate::query::client::world_day(&self.world),
            loaded || session_changed,
        );
        if loaded || session_changed || self.event_news_context.is_some_and(|(ticket, _)| completed_ticket >= ticket) {
            self.event_news_context = None;
        }
        self.apply_file_feedback(file_feedback);
        self.command_notices.extend(command_failures, self.player);
        self.emit_new_events(&new_events, context);
        self.sync_snapshot_state(fresh, self.date != prev_date);
        self.sync_renderer();
        self.pump_command_notice();
    }

    fn poll_pending_replies(&mut self) {
        if let Some(state) = self.licenses_ui.as_mut() {
            let was_pending = state.pending.is_some();
            licenses_ui::poll(state);
            if was_pending && state.pending.is_none() {
                self.overlay_dirty = true;
            }
        }
        if let Some(reply) = self.name_edit_reply.as_ref() {
            let result = match reply.try_recv() {
                Ok(result) => Some(result),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
                Err(_) => Some(Err("Rename command runner disconnected".into())),
            };
            if let Some(result) = result {
                self.name_edit_reply = None;
                match result {
                    Ok(_) => self.name_edit = None,
                    Err(error) => {
                        if let Some(state) = self.name_edit.as_mut() {
                            state.pending = false;
                            state.error = Some(error);
                        }
                    }
                }
                self.overlay_dirty = true;
            }
        }
        self.prod.conversion_busy = self.player_ui_actions.busy();
        if let Some(reply) = self.air_batches_reply.as_ref() {
            let result = match reply.try_recv() {
                Ok(result) => Some(result),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
                Err(_) => Some(Err("Aircraft command runner disconnected".into())),
            };
            if let Some(result) = result {
                self.air_batches_reply = None;
                match result {
                    Ok(_) if self.air_batches.as_ref().is_some_and(|s| s.policy_update_pending) => {
                        if let Some(state) = self.air_batches.as_mut() {
                            state.policy_update_pending = false;
                        }
                    }
                    Ok(_) => self.air_batches = None,
                    Err(error) => {
                        if let Some(s) = self.air_batches.as_mut() {
                            s.policy_update_pending = false;
                        }
                        self.notice = Some((error, Instant::now()));
                    }
                }
                self.overlay_dirty = true;
            }
        }
        if let Some(reply) = self.parent_fleet_editor_reply.as_ref() {
            let result = match reply.try_recv() {
                Ok(r) => Some(r),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
                Err(_) => Some(Err("parent fleet request interrupted".into())),
            };
            if let Some(result) = result {
                self.parent_fleet_editor_reply = None;
                self.overlay_dirty = true;
                if let Some(state) = self.parent_fleet_editor.as_mut() {
                    state.pending = false;
                    state.error = result.err();
                }
            }
        }
        if let Some(reply) = self.fleet_editor_reply.as_ref() {
            let result = match reply.try_recv() {
                Ok(result) => Some(result),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
                Err(_) => Some(Err("Fleet command runner disconnected".into())),
            };
            if let Some(result) = result {
                self.fleet_editor_reply = None;
                match result {
                    Ok(_) => self.fleet_editor = None,
                    Err(error) => {
                        if let Some(state) = self.fleet_editor.as_mut() {
                            state.pending = false;
                            state.error = Some(error);
                        }
                    }
                }
                self.overlay_dirty = true;
            }
        }
        if let Some(reply) = self.lend_lease_reply.as_ref() {
            let result = match reply.try_recv() {
                Ok(result) => Some(result),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
                Err(_) => Some(Err("Lend lease command runner disconnected".into())),
            };
            if let Some(result) = result {
                self.lend_lease_reply = None;
                match result {
                    Ok(_) => {
                        self.lend_lease_ui = None;
                        self.notice = Some((self.ui.loc.text("ENGINE_PLAYER_UI_DONE"), Instant::now()));
                    }
                    Err(error) => {
                        if let Some(state) = self.lend_lease_ui.as_mut() {
                            state.pending = false;
                            state.error = Some(error);
                        }
                    }
                }
                self.overlay_dirty = true;
            }
        }
        if let Some(reply) = self.market_reply.as_ref() {
            let result = match reply.try_recv() {
                Ok(result) => Some(result),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
                Err(_) => Some(Err("Market command runner disconnected".into())),
            };
            if let Some(result) = result {
                self.market_reply = None;
                if let Some(state) = self.market_ui.as_mut() {
                    state.pending = false;
                }
                self.notice = Some((result.map_or_else(|error| error, |_| self.ui.loc.text("ENGINE_PLAYER_UI_DONE")), Instant::now()));
                self.overlay_dirty = true;
            }
        }
        if let Some(state) = self.prod.mio.as_mut()
            && let Some(reply) = state.pending.as_ref()
        {
            match reply.try_recv() {
                Ok(result) => {
                    state.pending = None;
                    let message = match result {
                        Ok(_) => self.ui.loc.text("ENGINE_MIO_DONE"),
                        Err(reason) => {
                            if reason.starts_with("ENGINE_") {
                                self.ui.loc.text(&reason)
                            } else {
                                reason
                            }
                        }
                    };
                    self.notice = Some((message, Instant::now()));
                    self.overlay_dirty = true;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    state.pending = None;
                    self.notice = Some((self.ui.loc.text("ENGINE_MIO_UNAVAILABLE"), Instant::now()));
                    self.overlay_dirty = true;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
    }

    fn apply_player_notices(&mut self, player_notices: Vec<(String, String)>) {
        for (kind, message) in player_notices {
            let text = if kind == "advance_error" {
                message
            } else {
                let action: serde_json::Value = serde_json::from_str(&message).unwrap_or_default();
                let description = crate::player::describe_action(&action, &self.ui.loc);
                self.ui.loc.template("ENGINE_PLAYER_ACTION", &[("ACTION", &description)])
            };
            self.notice = Some((text, Instant::now()));
            self.panel = match kind.as_str() {
                "research_start" | "research_cancel" => {
                    self.research = research_ui::ResearchUi::default();
                    Some(research_ui::PANEL.into())
                }
                "focus_start" | "focus_cancel" => Some(politics_ui::PANEL.into()),
                "production_set" | "production_add" | "production_remove" => Some(production_ui::PANEL.into()),
                _ => self.panel.take(),
            };
            self.overlay_dirty = true;
        }
    }

    fn apply_file_feedback(&mut self, file_feedback: Vec<crate::runner::FileFeedback>) {
        for feedback in file_feedback {
            use crate::runner::FileFeedback;
            self.test_file_result = Some(match &feedback {
                FileFeedback::Saved(path) | FileFeedback::Autosaved(path) | FileFeedback::Loaded(path) => Ok(path.clone()),
                FileFeedback::BackupWarning(failure) | FileFeedback::SaveFailed(failure) | FileFeedback::LoadFailed(failure) => {
                    Err(failure.error.to_string())
                }
            });
            self.file_alert = file_alert::after(self.file_alert.take(), &feedback, &mut self.quitting, &self.ui.loc);
            self.overlay_dirty = true;
            let message = match feedback {
                FileFeedback::Saved(path) => self.ui.loc.template("ENGINE_SAVE_OK", &[("PATH", &path)]),
                FileFeedback::Loaded(path) => {
                    self.invasion = Default::default();
                    self.paradrop = Default::default();
                    self.raids = Default::default();
                    self.occupation_pending = None;
                    self.occupation_picker = None;
                    self.occupation_picker_page = 0;
                    self.state_detail_page = 0;
                    self.held_history.clear();
                    self.selection.clear();
                    self.reset_player_ui();
                    self.ui.loc.template("ENGINE_LOAD_OK", &[("PATH", &path)])
                }
                // Failures stay on screen as `file_alert`; a good autosave says nothing.
                FileFeedback::Autosaved(_) | FileFeedback::BackupWarning(_) | FileFeedback::SaveFailed(_) | FileFeedback::LoadFailed(_) => {
                    continue;
                }
            };
            self.notice = Some((message, Instant::now()));
        }
    }

    fn emit_new_events(&mut self, new_events: &[crate::country_ai::Event], context: Option<crate::runner::EventChoiceContext>) {
        for e in new_events {
            self.audio_news(e);
            // Only the player's own focuses make news.
            if !crate::runner::popup_notification_visible(e, self.player) {
                continue;
            }
            let text = if matches!(e, crate::country_ai::Event::EventAnswered { .. }) {
                let title = context.and_then(|c| {
                    let key = self.data.events.events.get(c.event as usize)?.title.as_str();
                    safe_scoped_title(&self.ui.loc, &self.data, c.owner, c.from, key)
                });
                answered_news(&self.ui.loc, title.as_deref())
            } else {
                self.event_text(e)
            };
            println!("{} {text}", date_text(&self.ui, self.date));
            self.news = Some((text, Instant::now()));
        }
    }

    fn sync_snapshot_state(&mut self, fresh: Arc<Snapshot>, date_changed: bool) {
        // Provinces the player holds, one entry per simulated day, last 31 days.
        if self.snap.controller.len() != fresh.controller.len() || date_changed {
            let held = crate::query::presentation::held_provinces(&fresh, self.player);
            self.held_history.push_back(held);
            while self.held_history.len() > 31 {
                self.held_history.pop_front();
            }
        }
        if self.snap.player_event != fresh.player_event || self.snap.operative_event != fresh.operative_event {
            self.event_scroll = 0;
        }
        if fresh.player_event.is_some() || fresh.operative_event.is_some() {
            self.ingame_menu = false;
        }
        if fresh.player_event != self.snap.player_event
            && let Some(event) = fresh.player_event
        {
            self.audio.event(format!("popup:{}:{event:?}", self.seen_version), "event_popup");
        }
        if fresh.operative_event != self.snap.operative_event
            && let Some(event) = &fresh.operative_event
        {
            self.audio.event(format!("operative:{}:{}", self.seen_version, event.event_id), "event_popup");
        }
        self.snap = fresh;
        // Paused commands publish a new version without advancing the date.
        // Their results must repaint the panel even if the cursor stays still.
        if !date_changed {
            self.overlay_dirty = true;
        }
        self.mode_changed = false;
    }

    fn sync_renderer(&mut self) {
        if let Some(r) = &mut self.renderer {
            if crate::query::presentation::appearance_changed(&self.world, &self.presentation_tags, &self.presentation_ideology) {
                let updated_in_place = if let Some(labels) = &mut self.labels {
                    let names = labels::live_country_names(&self.ui.loc, &crate::query::presentation::country_appearances(&self.world));
                    if labels.try_update_names(names) {
                        r.set_labels(&labels.layout(
                            crate::query::app::map_geometry(&self.world),
                            &crate::query::presentation::map_label_regions(&self.world, &self.snap),
                        ));
                        self.labels_for = self.snap.controller.clone();
                        true
                    } else {
                        false
                    }
                } else {
                    false
                };
                if !updated_in_place {
                    match new_labels(&self.game_dir, &self.ui, &self.world) {
                        Ok(labels) => {
                            r.set_label_atlas(labels.atlas());
                            r.set_labels(&labels.layout(
                                crate::query::app::map_geometry(&self.world),
                                &crate::query::presentation::map_label_regions(&self.world, &self.snap),
                            ));
                            self.labels = Some(labels);
                            self.labels_for = self.snap.controller.clone();
                        }
                        Err(error) => println!("country name refresh unavailable: {error}"),
                    }
                }
                r.set_counter_atlas(&units::build_atlas_with_nato(
                    &mut self.ui,
                    &self.game_dir,
                    &crate::query::presentation::country_appearances(&self.world),
                    self.counter_color,
                    self.config.singleplayer[3],
                ));
                set_live_player_flag(&mut self.ui, &self.game_dir, &self.world, self.player);
                (self.presentation_tags, self.presentation_ideology) = crate::query::presentation::appearance_identity(&self.world);
                self.overlay_dirty = true;
            }
            self.flags = province_flags(&self.world, &self.snap, self.player, self.fog_of_war);
            upload_provinces(r, &self.world, &self.snap, self.player, self.mode, &self.prov_state, &self.flags);
            r.set_battles(&battles::instances(
                &self.snap,
                &self.unit_pos,
                crate::query::app::map_geometry(&self.world).width as f32,
                &self.flags,
                self.player,
            ));
            r.set_orders(&order_arrows(&self.snap, &self.unit_pos, crate::query::app::map_geometry(&self.world).width as f32, self.player));
            self.soldiers = soldier_instances(&self.world, &self.snap, &self.unit_pos, &self.soldier_models, &self.flags, self.player);
            // Divisions that no longer exist drop out of the selection.
            let alive: HashSet<u32> = crate::query::presentation::owned_unit_ids(&self.snap, self.player).into_iter().collect();
            self.selection.retain(|id| alive.contains(id));
            // Names follow the borders, re-laid out at most a few times a second.
            if let Some(labels) = &self.labels
                && self.labels_for != self.snap.controller
                && self.labels_at.elapsed() >= Duration::from_millis(400)
            {
                r.set_labels(&labels.layout(
                    crate::query::app::map_geometry(&self.world),
                    &crate::query::presentation::map_label_regions(&self.world, &self.snap),
                ));
                self.labels_for = self.snap.controller.clone();
                self.labels_at = Instant::now();
            }
        }
    }

    fn pump_command_notice(&mut self) {
        if self.notice.is_none()
            && let Some(message) = self.command_notices.next(&self.ui.loc, self.player)
        {
            self.notice = Some((message, Instant::now()));
            self.overlay_dirty = true;
        }
    }
}

// A local ticket is required: a previous snapshot alone cannot establish RPC provenance.
fn select_answer_context(
    local: Option<(u64, crate::runner::EventChoiceContext)>,
    receipts: &[(u64, crate::runner::EventChoiceContext)],
    events: &[crate::country_ai::Event],
    player: u16,
    day: u32,
    loaded: bool,
) -> Option<crate::runner::EventChoiceContext> {
    let proof = local?;
    let c = proof.1;
    if loaded || c.owner != player || c.day != day || receipts != [proof] {
        return None;
    }
    let answers: Vec<_> =
        events.iter().filter(|e| matches!(e,crate::country_ai::Event::EventAnswered {country,..} if *country==player)).collect();
    let &[answer] = answers.as_slice() else {
        return None;
    };
    match answer {
        crate::country_ai::Event::EventAnswered { country, event, option, day }
            if *country == c.owner && *event == c.event && *option == c.option && *day == c.day =>
        {
            Some(c)
        }
        _ => None,
    }
}
fn answered_news(loc: &crate::assets::loc::Loc, title: Option<&str>) -> String {
    let chinese = loc.language.contains("chinese");
    match title {
        Some(title) if !title.is_empty() && !title.contains(['[', ']', '$']) => {
            if chinese {
                format!("事件「{title}」")
            } else {
                format!("Event “{title}”")
            }
        }
        _ => {
            if chinese {
                "事件已回應".into()
            } else {
                "Event resolved".into()
            }
        }
    }
}
fn safe_scoped_title(loc: &crate::assets::loc::Loc, data: &GameData, player: u16, from: u16, key: &str) -> Option<String> {
    if !loc.entries.contains_key(key) {
        return None;
    }
    // Unknown scope/functions are removed by fill for ordinary modal text.
    // News must instead reject them, so deletion cannot imply a guessed actor.
    let text = loc.resolve(key);
    let failed = std::cell::Cell::new(false);
    crate::assets::scripted_loc::fill(&text, &|scope| {
        let value = event_ui::scope_name(loc, data, player, from, scope);
        if value.is_none() {
            failed.set(true);
        }
        value
    });
    let title = event_ui::resolve_scoped(loc, data, player, from, key);
    // Require that every placeholder was actually evaluated, including unknown functions.
    let mut rest = text.as_str();
    while let Some(open) = rest.find('[') {
        let tail = &rest[open + 1..];
        let close = tail.find(']')?;
        let token = &tail[..close];
        if token.contains('[') || !token.contains('.') {
            return None;
        }
        let func = token.rsplit('.').next()?;
        if ![
            "getname",
            "getnamedef",
            "getnamedefcap",
            "getnamewithflag",
            "getadjective",
            "getadjectivecap",
            "getnonideologyname",
            "getnonideologynamedefcap",
            "getnonideologynamedef",
        ]
        .iter()
        .any(|name| func.eq_ignore_ascii_case(name))
        {
            return None;
        }
        rest = &tail[close + 1..];
    }
    if failed.get() || title.is_empty() || title.contains(['[', ']', '$']) { None } else { Some(title) }
}

fn crossed_autosave_boundary(previous: u32, current: u32, interval: u32) -> bool {
    interval != 0 && current / interval > previous / interval
}

#[cfg(test)]
#[path = "app_snapshot_notice_tests.rs"]
mod notice_tests;
