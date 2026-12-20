//! The simulation thread: drain the queued inputs, then run a timed day unless paused.
//! Saves are written by [`super::writer`] and reported when they finish.
use super::commands::{apply_gui_commands, record_command_result};
use super::publish::{begin_segment, profile_runner, publish, record_step, restore_published};
use super::writer::{Done, Job, Request, Writer};
use super::{
    CommandOrigin, CommandReceipt, FileFailure, FileFeedback, Input, Published, popup_notification_visible, reassert_player_control,
};
#[cfg(feature = "gui")]
use crate::sim::CountryId;
use crate::sim::{PhaseTimes, World};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// What the thread shares with its [`super::SimRunner`].
pub(super) struct Shared {
    pub(super) published: Arc<Mutex<Published>>,
    pub(super) paused: Arc<AtomicBool>,
    pub(super) speed: Arc<AtomicU32>,
    pub(super) quit: Arc<AtomicBool>,
    pub(super) commands: Arc<Mutex<Vec<Input>>>,
    pub(super) player: Arc<AtomicU32>,
    pub(super) stopped: Arc<AtomicBool>,
}

/// Runs until asked to quit. A panic stops the simulation and is published, not propagated.
pub(super) fn run(shared: Shared, world: World, initial: Arc<World>, recorder: Option<crate::replay::Recorder>, pool: &rayon::ThreadPool) {
    let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        pool.install(|| SimThread::new(&shared, world, initial, recorder).run());
    }));
    if let Err(payload) = run {
        stop_after_panic(&shared, payload);
    }
}

fn stop_after_panic(shared: &Shared, payload: Box<dyn std::any::Any + Send>) {
    let reason = payload
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| payload.downcast_ref::<&str>().map(|s| (*s).into()))
        .unwrap_or_else(|| "unknown simulation panic".into());
    // Close the queue under its lock: dropping the queued inputs drops
    // their reply senders, so waiting callers see a disconnected channel.
    let mut pending = shared.commands.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    shared.stopped.store(true, Ordering::Release);
    pending.clear();
    drop(pending);
    shared.commands.clear_poison();
    shared.paused.store(true, Ordering::Relaxed);
    let mut p = shared.published.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    p.failure = Some(reason);
    p.version += 1;
    drop(p);
    shared.published.clear_poison();
}

/// What one drain of the input queue collects for its publication.
#[derive(Default)]
struct Batch {
    file_feedback: Vec<FileFeedback>,
    targeted_feedback: Vec<(u16, crate::sim::TargetedFeedback)>,
    /// Ordinary commands not yet applied; anything else applies them first.
    ordinary: Vec<crate::sim::Command>,
    origins: Vec<CommandOrigin>,
    command_receipts: Vec<CommandReceipt>,
    command_failures: Vec<CommandReceipt>,
    player_notices: Vec<(String, String)>,
    #[cfg(feature = "gui")]
    event_choice_receipts: Vec<(u64, super::EventChoiceContext)>,
    #[cfg(feature = "gui")]
    event_choice_failures: Vec<(u64, super::EventChoiceContext, super::EventChoiceFailure)>,
    /// The last ticket handled; a save still being written holds back what is published.
    reached: u64,
}

struct SimThread<'a> {
    shared: &'a Shared,
    world: World,
    /// The world as the session started, for Reset and as the base of a load.
    initial: Arc<World>,
    recorder: Option<crate::replay::Recorder>,
    player_runtime: crate::player::Runtime,
    popup_pause: bool,
    last_publish: Instant,
    /// A day has run that is not published yet.
    dirty: bool,
    writer: Writer,
    reached: u64,
}

impl<'a> SimThread<'a> {
    fn new(shared: &'a Shared, world: World, initial: Arc<World>, recorder: Option<crate::replay::Recorder>) -> Self {
        let player_runtime = crate::player::Runtime::from_world(&world);
        SimThread {
            shared,
            world,
            initial,
            recorder,
            player_runtime,
            popup_pause: false,
            last_publish: Instant::now(),
            dirty: false,
            writer: Writer::start(),
            reached: 0,
        }
    }

    // At the uncapped speed the window can only show about 60 states a
    // second, so days in between skip the snapshot and world copy
    // (`dirty` marks a day not yet published; a pause publishes it).
    fn run(mut self) {
        begin_segment(&mut self.recorder, &mut self.world, &self.initial, &self.player_runtime, crate::replay::SegmentStart::Session);
        while !self.shared.quit.load(Ordering::Relaxed) {
            let pending: Vec<_> = self.shared.commands.lock().unwrap_or_else(std::sync::PoisonError::into_inner).drain(..).collect();
            if !pending.is_empty() {
                self.apply_inputs(pending);
            }
            let saved = self.writer.ready();
            if !saved.is_empty() {
                self.publish_saved(saved);
            }
            if self.shared.paused.load(Ordering::Relaxed) {
                if self.dirty {
                    let revision = self.player_runtime.revision;
                    self.publish(self.current_player(), |p, _| p.player_revision = revision);
                    self.dirty = false;
                }
                std::thread::sleep(Duration::from_millis(15));
                continue;
            }
            self.timed_day();
        }
    }

    fn current_player(&self) -> Option<u16> {
        u16::try_from(self.shared.player.load(Ordering::Relaxed)).ok()
    }

    fn published(&self) -> MutexGuard<'a, Published> {
        self.shared.published.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn publish(&mut self, player: Option<u16>, update: impl FnOnce(&mut Published, &mut Vec<crate::country_ai::Event>)) {
        publish(&self.shared.published, &mut self.world, player, (&mut self.recorder, &self.player_runtime), update);
    }

    fn apply_ordinary(&mut self, batch: &mut Batch) {
        let completed = apply_gui_commands(
            &mut self.world,
            &mut self.player_runtime,
            &mut batch.ordinary,
            &mut batch.origins,
            &mut batch.command_receipts,
            &mut batch.command_failures,
            &mut self.recorder,
        );
        batch.reached = batch.reached.max(completed);
    }

    /// Applies one drain of the queue in order, then publishes the outcome.
    fn apply_inputs(&mut self, pending: Vec<Input>) {
        let mut batch = Batch { reached: self.reached, ..Batch::default() };
        for input in pending {
            self.apply_input(input, &mut batch);
        }
        self.apply_ordinary(&mut batch);
        if self.popup_pause
            && self.current_player().is_some_and(|p| self.world.event_queue.events.iter().any(|event| popup_notification_visible(event, p)))
        {
            self.shared.paused.store(true, Ordering::Relaxed);
        }
        self.publish_batch(batch);
    }

    /// Reports saves that finished between two drains of the queue.
    fn publish_saved(&mut self, saved: Vec<Done>) {
        let mut batch = Batch { reached: self.reached, ..Batch::default() };
        self.report_saves(saved, &mut batch);
        self.publish_batch(batch);
    }

    fn publish_batch(&mut self, batch: Batch) {
        self.reached = batch.reached;
        let completed = self.writer.completed(batch.reached);
        let revision = self.player_runtime.revision;
        self.publish(self.current_player(), |p, events| {
            p.events.append(events);
            p.file_feedback.extend(batch.file_feedback);
            super::commands::append_bounded(&mut p.command_receipts, batch.command_receipts);
            super::commands::append_bounded(&mut p.command_failures, batch.command_failures);
            p.targeted_feedback.extend(batch.targeted_feedback);
            keep_last_32(&mut p.targeted_feedback);
            p.completed_ticket = completed;
            p.player_revision = revision;
            p.player_notices.extend(batch.player_notices);
            #[cfg(feature = "gui")]
            {
                p.event_choice_receipts.extend(batch.event_choice_receipts);
                p.event_choice_failures.extend(batch.event_choice_failures);
                keep_last_32(&mut p.event_choice_failures);
                keep_last_32(&mut p.event_choice_receipts);
            }
            keep_last_32(&mut p.player_notices);
        });
        self.dirty = false;
    }

    fn apply_input(&mut self, input: Input, batch: &mut Batch) {
        if let Input::Command(origin, command) = input {
            self.apply_command(origin, command, batch);
            return;
        }
        self.apply_ordinary(batch);
        // A load may read a save still being written, and a new session clears receipts.
        let settle = match &input {
            #[cfg(any(feature = "gui", test))]
            Input::Control(_) => true,
            Input::PlayerFile(..) => true,
            _ => false,
        };
        if settle {
            let saved = self.writer.finish();
            self.report_saves(saved, batch);
        }
        match input {
            #[cfg(any(feature = "gui", test))]
            Input::Control(super::Control::Reset) => {
                self.world = (*self.initial).clone();
                self.player_runtime.loaded(&mut self.world);
                begin_segment(&mut self.recorder, &mut self.world, &self.initial, &self.player_runtime, crate::replay::SegmentStart::Reset);
                self.new_session(batch);
            }
            #[cfg(any(feature = "gui", test))]
            Input::Control(super::Control::Load(path)) => self.load_game(&path, batch),
            #[cfg(feature = "gui")]
            Input::UiEventChoice(ticket, context) => self.choose_event(ticket, context, batch),
            #[cfg(all(feature = "gui", test))]
            Input::TestSetPaused(value) => self.shared.paused.store(value, Ordering::Relaxed),
            #[cfg(test)]
            Input::TestPanic => panic!("injected runner panic"),
            #[cfg(feature = "gui")]
            Input::CancelUiEventChoice(ticket, context) => {
                batch.event_choice_failures.push((ticket, context, super::EventChoiceFailure::SessionReplaced));
                batch.reached = batch.reached.max(ticket);
            }
            Input::Barrier(ticket) => batch.reached = ticket,
            #[cfg(any(feature = "gui", test))]
            Input::PopupPause(ticket, on) => {
                self.popup_pause = on;
                self.published().popup_pause_receipt = (ticket, on);
                batch.reached = ticket;
            }
            #[cfg(any(feature = "gui", test))]
            Input::Advance(ticket, days) => {
                self.advance_paused(days, batch);
                batch.reached = ticket;
            }
            Input::Player(ticket, owner, request, notify, reply) => {
                let _ = reply.send(self.player_action(owner, &request, notify, batch));
                batch.reached = ticket;
            }
            Input::PlayerFile(ticket, owner, file, load, reply) => {
                self.player_file(ticket, owner, file, load, reply, batch);
                batch.reached = ticket;
            }
            Input::Command(..) => unreachable!(),
        }
    }

    /// Targeted decisions and saves apply on their own; other commands collect into the batch.
    fn apply_command(&mut self, origin: CommandOrigin, command: crate::sim::Command, batch: &mut Batch) {
        use crate::sim::{Command, CountryCommand};
        match &command {
            Command::Country(CountryCommand::TakeTargetedDecision { .. } | CountryCommand::CompleteTargetedMission { .. }) => {
                self.apply_ordinary(batch);
                self.apply_targeted(origin, &command, batch);
            }
            Command::Country(CountryCommand::SaveGame { path }) => {
                self.apply_ordinary(batch);
                let path = path.clone();
                self.save_game(origin, path, command, batch);
            }
            _ => {
                batch.ordinary.push(command);
                batch.origins.push(origin);
            }
        }
    }

    fn apply_targeted(&mut self, origin: CommandOrigin, command: &crate::sim::Command, batch: &mut Batch) {
        use crate::sim::{CommandError, TargetedFeedback};
        let queued = self.world.event_queue.events.len();
        let applied = crate::sim::targeted_decision_frontend::apply_targeted_command(&mut self.world, command);
        if applied.as_ref().is_some_and(|feedback| crate::replay::targeted_changed(&feedback.1)) {
            self.player_runtime.changed(&mut self.world);
        }
        record_step(
            &mut self.recorder,
            queued,
            || crate::replay::Input::Targeted(command.clone()),
            crate::replay::targeted_outcome(applied.as_ref().map(|feedback| &feedback.1)),
            &self.world,
            &self.player_runtime,
        );
        let result = match applied.as_ref().map(|feedback| &feedback.1) {
            None => Err(CommandError::Forbidden("targeted decision was not applied")),
            Some(TargetedFeedback::Rejected) => Err(CommandError::Forbidden("targeted decision was rejected")),
            Some(TargetedFeedback::Unknown) => Err(CommandError::Forbidden("targeted decision outcome is unknown")),
            Some(_) => Ok(()),
        };
        // Targeted decisions retain their dedicated localized feedback.
        record_command_result(origin, 0, command, result, &mut batch.command_receipts, &mut batch.command_failures, false);
        batch.reached = batch.reached.max(origin.ticket);
        batch.targeted_feedback.extend(applied);
    }

    fn save_game(&mut self, origin: CommandOrigin, path: String, command: crate::sim::Command, batch: &mut Batch) {
        let autosave = path == "autosave.aoww";
        self.save(path.into(), autosave, Request::Command(origin, command));
        batch.reached = batch.reached.max(origin.ticket);
    }

    /// Copies the world and leaves encoding and writing it to the writer thread.
    fn save(&mut self, path: std::path::PathBuf, autosave: bool, request: Request) {
        let start = Instant::now();
        let world = self.world.clone();
        if profile_runner() {
            eprintln!("runner_save copy_us={}", start.elapsed().as_micros());
        }
        self.writer.submit(Job { world, path, autosave, request });
    }

    fn report_saves(&mut self, saved: Vec<Done>, batch: &mut Batch) {
        for done in saved {
            let path = done.path.display().to_string();
            match done.request {
                Request::Command(origin, command) => {
                    let feedback = save_feedback(path, done.autosave, done.result);
                    let result = match &feedback {
                        FileFeedback::BackupWarning(warning) => {
                            eprintln!("{}", warning.error);
                            Ok(())
                        }
                        FileFeedback::SaveFailed(failure) => Err(crate::sim::CommandError::io(failure.error.to_string())),
                        _ => Ok(()),
                    };
                    record_command_result(origin, 0, &command, result, &mut batch.command_receipts, &mut batch.command_failures, false);
                    batch.file_feedback.push(feedback);
                }
                Request::Player { reply, accepted, .. } => {
                    let result = done.result.map(|()| accepted).map_err(String::from);
                    if result.is_ok() {
                        batch.file_feedback.push(FileFeedback::Saved(path));
                    }
                    let _ = reply.send(result);
                }
            }
        }
    }

    /// The world was replaced: drop what belonged to the previous one, published or pending.
    fn new_session(&mut self, batch: &mut Batch) {
        let mut p = self.published();
        p.events.clear();
        #[cfg(feature = "gui")]
        {
            p.event_choice_receipts.clear();
            p.event_choice_failures.clear();
        }
        p.command_receipts.clear();
        p.command_failures.clear();
        p.event_choice_epoch = p.event_choice_epoch.saturating_add(1);
        #[cfg(feature = "gui")]
        batch.event_choice_receipts.clear();
        batch.command_receipts.clear();
        batch.command_failures.clear();
    }

    #[cfg(any(feature = "gui", test))]
    fn load_game(&mut self, path: &std::path::Path, batch: &mut Batch) {
        let mut loaded = (*self.initial).clone();
        let result = aoww_core::sim::save_state::load_from(&mut loaded, path).and_then(|()| {
            loaded.war.peace_conference |= self.initial.war.peace_conference;
            // GUI loading keeps the selected player, including older saves
            // made before --country registered the human country.
            if let Ok(owner) = u16::try_from(self.shared.player.load(Ordering::Relaxed))
                && loaded.alive.get(owner as usize) == Some(&true)
            {
                reassert_player_control(&mut loaded, owner).map_err(aoww_core::save::SaveError::Invalid)?;
            }
            Ok(())
        });
        let feedback = match result {
            Ok(()) => {
                self.replace_with(loaded, path, batch);
                FileFeedback::Loaded(path.display().to_string())
            }
            Err(error) => {
                eprintln!("讀檔失敗：{error}");
                FileFeedback::LoadFailed(FileFailure { path: path.display().to_string(), error })
            }
        };
        batch.file_feedback.push(feedback);
    }

    /// Takes over a world read from `path`.
    fn replace_with(&mut self, loaded: World, path: &std::path::Path, batch: &mut Batch) {
        self.world = loaded;
        self.player_runtime.loaded(&mut self.world);
        begin_segment(
            &mut self.recorder,
            &mut self.world,
            &self.initial,
            &self.player_runtime,
            crate::replay::SegmentStart::Load(path.display().to_string()),
        );
        self.new_session(batch);
    }

    #[cfg(feature = "gui")]
    fn choose_event(&mut self, ticket: u64, context: super::EventChoiceContext, batch: &mut Batch) {
        use super::EventChoiceFailure as Failure;
        let queued = self.world.event_queue.events.len();
        let mut failure = if !self.shared.paused.load(Ordering::Relaxed) {
            Some(Failure::NotPaused)
        } else if self.shared.player.load(Ordering::Relaxed) != u32::from(context.owner) {
            Some(Failure::WrongPlayer)
        } else if self.world.day != context.day {
            Some(Failure::StaleDay)
        } else if self.player_runtime.revision != context.revision {
            Some(Failure::StaleRevision)
        } else if self.world.event_queue.player_events.get(context.owner as usize).and_then(|q| q.front()).copied()
            != Some((context.event, context.from))
        {
            Some(Failure::PendingChanged)
        } else {
            None
        };
        // Listing the options runs script scopes, so a recording replays it too.
        let consulted = failure.is_none();
        if consulted
            && !crate::script::event_sources::player_event_choices(&mut self.world, context.event, CountryId(context.owner), context.from)
                .contains(&context.option)
        {
            failure = Some(Failure::IllegalOption);
        }
        let mut accepted = false;
        if let Some(reason) = failure {
            batch.event_choice_failures.push((ticket, context, reason));
        } else {
            let choice = crate::sim::CountryCommand::EventChoice { owner: CountryId(context.owner), option: context.option };
            let outcome = aoww_core::sim::world_commands::apply_commands_atomic(&mut self.world, &[crate::sim::Command::Country(choice)]);
            if outcome.rejected.is_empty() {
                self.player_runtime.changed(&mut self.world);
                accepted = true;
                batch.event_choice_receipts.push((ticket, context));
            } else {
                batch.event_choice_failures.push((ticket, context, Failure::IllegalOption));
            }
        }
        if consulted {
            record_step(
                &mut self.recorder,
                queued,
                || crate::replay::Input::EventChoice {
                    owner: context.owner,
                    event: context.event,
                    from: context.from,
                    option: context.option,
                },
                crate::replay::Outcome::Accepted(accepted),
                &self.world,
                &self.player_runtime,
            );
        }
        batch.reached = batch.reached.max(ticket);
    }

    /// Only the opt-in test client queues these; ordinary play still
    /// uses exactly the existing timed loop. Never dismiss events.
    #[cfg(any(feature = "gui", test))]
    fn advance_paused(&mut self, days: u32, batch: &mut Batch) {
        if !self.shared.paused.load(Ordering::Relaxed) {
            return;
        }
        let current_player = self.current_player();
        let popup_pause = self.popup_pause;
        let queued = self.world.event_queue.events.len();
        match crate::player::advance_days_atomically(&mut self.world, current_player, days, &|w, p| {
            popup_pause && w.event_queue.events.iter().any(|event| popup_notification_visible(event, p))
        }) {
            Ok(progress) => {
                if progress.advanced > 0 {
                    self.player_runtime.changed(&mut self.world);
                }
                record_step(
                    &mut self.recorder,
                    queued,
                    || crate::replay::Input::Advance { owner: current_player, days, popup_pause },
                    crate::replay::Outcome::Advanced(progress.advanced),
                    &self.world,
                    &self.player_runtime,
                );
                if progress.stop_reason != "completed" {
                    self.shared.paused.store(true, Ordering::Relaxed);
                }
            }
            Err(error) => batch.player_notices.push(("advance_error".into(), error)),
        }
    }

    fn player_is_in_control(&self, owner: u16) -> bool {
        self.shared.paused.load(Ordering::Relaxed) && self.shared.player.load(Ordering::Relaxed) == owner as u32
    }

    fn player_action(
        &mut self,
        owner: u16,
        request: &crate::player::ActionRequest,
        notify: bool,
        batch: &mut Batch,
    ) -> Result<serde_json::Value, String> {
        let before_revision = self.player_runtime.revision;
        let result = if !self.player_is_in_control(owner) {
            Err("player action requires the active, paused country".into())
        } else {
            let popup_pause = self.popup_pause;
            let queued = self.world.event_queue.events.len();
            let result = self.player_runtime.execute_with_advance_policy(&mut self.world, owner, request, &|w, p| {
                popup_pause && w.event_queue.events.iter().any(|event| popup_notification_visible(event, p))
            });
            record_step(
                &mut self.recorder,
                queued,
                || crate::replay::Input::Player { owner, request: crate::replay::player_request_text(request), popup_pause },
                crate::replay::Outcome::Accepted(result.is_ok()),
                &self.world,
                &self.player_runtime,
            );
            result
        };
        if notify
            && let Ok(value) = &result
            && self.player_runtime.revision != before_revision
        {
            batch.player_notices.push((
                value.get("action").and_then(|a| a.get("kind")).and_then(|k| k.as_str()).unwrap_or("").into(),
                value.get("message").and_then(|m| m.as_str()).unwrap_or("").into(),
            ));
        }
        result
    }

    /// A save is answered when it is written, everything else at once.
    fn player_file(
        &mut self,
        ticket: u64,
        owner: u16,
        file: crate::player::FileRequest,
        load: bool,
        reply: std::sync::mpsc::Sender<Result<serde_json::Value, String>>,
        batch: &mut Batch,
    ) {
        let allowed = self.player_runtime.check(file.player_revision).and_then(|()| {
            if self.player_is_in_control(owner) { Ok(()) } else { Err("player file operation requires the active, paused country".into()) }
        });
        if let Err(error) = allowed {
            let _ = reply.send(Err(error));
        } else if load {
            let _ = reply.send(self.player_load(owner, &file.path, batch));
        } else {
            let accepted = self.accepted(&file.path);
            self.save(file.path, false, Request::Player { ticket, reply, accepted });
        }
    }

    fn accepted(&self, path: &std::path::Path) -> serde_json::Value {
        serde_json::json!({"accepted":true,"path":path,"player_revision":self.player_runtime.revision,"day":self.world.day})
    }

    fn player_load(&mut self, owner: u16, path: &std::path::Path, batch: &mut Batch) -> Result<serde_json::Value, String> {
        let mut loaded = (*self.initial).clone();
        aoww_core::sim::save_state::load_from(&mut loaded, path)?;
        if loaded.alive.get(owner as usize) != Some(&true) {
            return Err("checkpoint does not contain a living player country".into());
        }
        loaded.war.peace_conference |= self.initial.war.peace_conference;
        reassert_player_control(&mut loaded, owner)?;
        self.replace_with(loaded, path, batch);
        batch.file_feedback.push(FileFeedback::Loaded(path.display().to_string()));
        Ok(self.accepted(path))
    }

    fn timed_day(&mut self) {
        let start = Instant::now();
        let current_player = self.current_player();
        let popup_pause = self.popup_pause;
        let undelivered = self.world.event_queue.events.len();
        let published = &self.shared.published;
        let restore = (!self.dirty).then_some(|| restore_published(published, undelivered));
        let result = crate::player::Runtime::advance_timed_day(
            &mut self.world,
            current_player,
            &|w, p| popup_pause && w.event_queue.events.iter().any(|event| popup_notification_visible(event, p)),
            restore,
        );
        if profile_runner() {
            eprintln!(
                "runner_advance day={} staged={} ok={} elapsed_us={}",
                self.world.day,
                self.dirty,
                result.is_ok(),
                start.elapsed().as_micros()
            );
        }
        let progress = match result {
            Ok(progress) => progress,
            Err(error) => {
                self.shared.paused.store(true, Ordering::Relaxed);
                // A failed atomic advance leaves World intact. Publish the current
                // state as well: an earlier uncapped day may still be dirty.
                let revision = self.player_runtime.revision;
                self.publish(current_player, |p, events| {
                    p.player_revision = revision;
                    p.events.append(events);
                    p.player_notices.push(("advance_error".into(), error));
                });
                self.dirty = false;
                return;
            }
        };
        if progress.advanced > 0 {
            self.player_runtime.changed(&mut self.world);
        }
        record_step(
            &mut self.recorder,
            undelivered,
            || crate::replay::Input::Day { owner: current_player, popup_pause },
            crate::replay::Outcome::Advanced(progress.advanced),
            &self.world,
            &self.player_runtime,
        );
        if progress.stop_reason != "completed" {
            self.shared.paused.store(true, Ordering::Relaxed);
        }
        self.publish_day(progress.last_day, start);
    }

    /// Publishes a timed day, pauses on what needs the player, and keeps the chosen speed.
    fn publish_day(&mut self, times: PhaseTimes, start: Instant) {
        let current_player = self.current_player();
        let period = match self.shared.speed.load(Ordering::Relaxed) {
            1 => 1000,
            2 => 400,
            3 => 150,
            4 => 50,
            _ => 0,
        };
        if current_player.is_some_and(|p| {
            self.world.event_queue.player_events.get(usize::from(p)).is_some_and(|events| !events.is_empty())
                || crate::query::operative_events::has_pending(&self.world, p)
        }) {
            self.shared.paused.store(true, Ordering::Relaxed);
        }
        if self.popup_pause
            && current_player.is_some_and(|p| self.world.event_queue.events.iter().any(|event| popup_notification_visible(event, p)))
        {
            self.shared.paused.store(true, Ordering::Relaxed);
        }
        if period == 0 && !self.shared.paused.load(Ordering::Relaxed) && self.last_publish.elapsed() < Duration::from_millis(16) {
            // Country-AI events must reach the front end; the rest waits.
            let mut p = self.published();
            p.events.append(&mut self.world.event_queue.events);
            p.last_day = times;
            self.dirty = true;
        } else {
            // This site always published a copy without the day's events.
            let mut events = std::mem::take(&mut self.world.event_queue.events);
            let revision = self.player_runtime.revision;
            self.publish(current_player, |p, _| {
                p.events.append(&mut events);
                p.last_day = times;
                p.player_revision = revision;
            });
            self.dirty = false;
            self.last_publish = Instant::now();
        }
        let wait = Duration::from_millis(period).saturating_sub(start.elapsed());
        if !wait.is_zero() {
            std::thread::sleep(wait);
        }
    }
}

/// What the player is told about a finished `SaveGame`, and what the console logs.
fn save_feedback(path: String, autosave: bool, saved: Result<(), aoww_core::save::SaveError>) -> FileFeedback {
    match saved {
        Ok(()) => {
            println!("已保存到 {path}");
            if autosave { FileFeedback::Autosaved(path) } else { FileFeedback::Saved(path) }
        }
        Err(error @ aoww_core::save::SaveError::Io { operation: aoww_core::save::SaveOperation::PublishBackup, .. }) => {
            FileFeedback::BackupWarning(FileFailure { path, error })
        }
        Err(error) => {
            eprintln!("儲存失敗：{error}");
            FileFeedback::SaveFailed(FileFailure { path, error })
        }
    }
}

fn keep_last_32<T>(queue: &mut Vec<T>) {
    if queue.len() > 32 {
        let excess = queue.len() - 32;
        queue.drain(..excess);
    }
}
