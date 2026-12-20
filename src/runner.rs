//! Runs the simulation on its own thread pool and publishes a snapshot after
//! every day, for whichever front end is displaying it.
//!
//! This file is the handle other threads hold. [`sim_thread`] is the loop behind it,
//! [`messages`] is what passes between the two, [`commands`] applies queued commands,
//! [`publish`] publishes the world and [`writer`] writes saves on a thread of its own.
mod commands;
mod messages;
mod publish;
mod sim_thread;
mod writer;

pub(crate) use commands::reassert_player_control;
#[cfg(test)]
use commands::record_command_result;
use messages::CommandOrigin;
#[cfg(any(feature = "gui", test))]
pub use messages::Control;
use messages::Input;
#[cfg(any(feature = "gui", test))]
use messages::replace_pending_inputs;
pub use messages::{CommandReceipt, CommandRejection, FileFailure, FileFeedback, Published};
#[cfg(feature = "gui")]
pub use messages::{EventChoiceContext, EventChoiceFailure};
#[cfg(test)]
use publish::restore_published;

pub use crate::query::take_snapshot;
#[cfg(test)]
use crate::sim::CountryId;
use crate::sim::{PhaseTimes, World};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
#[cfg(test)]
use std::time::{Duration, Instant};

/// Match exactly the GUI news filter; decision events retain mandatory pause.
pub fn popup_notification_visible(event: &crate::country_ai::Event, player: u16) -> bool {
    !matches!(event,crate::country_ai::Event::Focus {country,..}|crate::country_ai::Event::EventAnswered {country,..}|crate::country_ai::Event::Tech {country,..} if *country!=player)
}

pub(crate) const COMMAND_FEEDBACK_LIMIT: usize = 32;

#[cfg(all(feature = "gui", test))]
#[derive(Clone, Copy)]
pub enum EventChoiceTestInterleaving {
    ResetBeforeDrain,
    SwitchRoleBeforeDrain(u16),
    RunningAtDispatch,
}

pub struct SimRunner {
    pub published: Arc<Mutex<Published>>,
    #[cfg(any(feature = "gui", test))]
    pub paused: Arc<AtomicBool>,
    /// 1 (slowest) ..= 5 (unthrottled)
    #[cfg(any(feature = "gui", test))]
    pub speed: Arc<AtomicU32>,
    /// Player commands waiting for the simulation thread (applied even while paused).
    commands: Arc<Mutex<Vec<Input>>>,
    next_ticket: AtomicU64,
    /// The player's country (u32::MAX: none), for the snapshot's player-only parts.
    pub player: Arc<AtomicU32>,
    quit: Arc<AtomicBool>,
    /// The simulation thread panicked: new inputs are dropped instead of queued.
    stopped: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

#[cfg(test)]
#[path = "runner_targeted_tests.rs"]
mod targeted_tests;

#[cfg(test)]
#[path = "runner_command_tests.rs"]
mod command_tests;

impl SimRunner {
    #[cfg(test)]
    pub fn start(world: World, pool: rayon::ThreadPool) -> SimRunner {
        Self::start_with_recorder(world, pool, None)
    }

    /// Like [`SimRunner::start`], appending every applied input to `recorder` ([docs/replay.md](../docs/replay.md)).
    pub fn start_with_recorder(world: World, pool: rayon::ThreadPool, recorder: Option<crate::replay::Recorder>) -> SimRunner {
        // Reset and the first publication share the same immutable baseline.
        let initial = Arc::new(world.clone());
        let published = Arc::new(Mutex::new(Published {
            snap: Arc::new(take_snapshot(&crate::query::RULES, &world)),
            world: Arc::clone(&initial),
            date: aoww_core::sim::world_day::date(&world),
            last_day: PhaseTimes::default(),
            divisions: world.divisions.len(),
            version: 0,
            completed_ticket: 0,
            #[cfg(any(feature = "gui", test))]
            popup_pause_receipt: (0, false),
            events: Vec::new(),
            file_feedback: Vec::new(),
            command_receipts: Vec::new(),
            command_failures: Vec::new(),
            targeted_feedback: Vec::new(),
            player_revision: world.session.player_command_journal.revision,
            player_notices: Vec::new(),
            #[cfg(feature = "gui")]
            event_choice_receipts: Vec::new(),
            #[cfg(feature = "gui")]
            event_choice_failures: Vec::new(),
            event_choice_epoch: 0,
            failure: None,
        }));
        let paused = Arc::new(AtomicBool::new(true));
        let speed = Arc::new(AtomicU32::new(3));
        let quit = Arc::new(AtomicBool::new(false));
        let stopped = Arc::new(AtomicBool::new(false));
        let commands: Arc<Mutex<Vec<Input>>> = Arc::new(Mutex::new(Vec::new()));
        let player = Arc::new(AtomicU32::new(u32::MAX));
        let handle = {
            let thread = sim_thread::Shared {
                published: published.clone(),
                paused: paused.clone(),
                speed: speed.clone(),
                quit: quit.clone(),
                commands: commands.clone(),
                player: player.clone(),
                stopped: stopped.clone(),
            };
            std::thread::spawn(move || sim_thread::run(thread, world, initial, recorder, &pool))
        };
        SimRunner {
            published,
            #[cfg(any(feature = "gui", test))]
            paused,
            #[cfg(any(feature = "gui", test))]
            speed,
            commands,
            next_ticket: AtomicU64::new(0),
            player,
            quit,
            stopped,
            handle: Some(handle),
        }
    }

    /// Queues one ticketed input; after a simulation panic the ticket is still
    /// issued but the input (and any reply sender in it) is dropped.
    fn enqueue(&self, input: impl FnOnce(u64) -> Input) -> u64 {
        let mut pending = self.commands.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let ticket = self.next_ticket.fetch_add(1, Ordering::Relaxed) + 1;
        if !self.stopped.load(Ordering::Acquire) {
            pending.push(input(ticket));
        }
        ticket
    }

    /// Replaces the world (see `Control`); pending commands are dropped.
    #[cfg(any(feature = "gui", test))]
    pub fn replace_world(&self, change: Control) {
        let mut pending = self.commands.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if !self.stopped.load(Ordering::Acquire) {
            replace_pending_inputs(&mut pending, change);
        }
    }

    #[cfg(any(feature = "gui", test))]
    pub fn set_popup_pause(&self, on: bool) -> u64 {
        self.enqueue(|ticket| Input::PopupPause(ticket, on))
    }
    #[cfg(any(feature = "gui", test))]
    pub fn popup_pause_receipt(&self) -> (u64, bool) {
        self.published.lock().unwrap_or_else(std::sync::PoisonError::into_inner).popup_pause_receipt
    }

    #[cfg(feature = "gui")]
    pub fn toggle_pause(&self) {
        self.paused.fetch_xor(true, Ordering::Relaxed);
    }

    pub fn command(&self, cmd: crate::sim::Command) {
        let _ = self.command_with_ticket(cmd);
    }

    /// Enqueues a GUI command. Whole-world replacement can discard pending inputs,
    /// as for `command`; receipts describe only commands actually executed.
    pub fn command_with_ticket(&self, cmd: crate::sim::Command) -> u64 {
        let player = u16::try_from(self.player.load(Ordering::Relaxed)).ok();
        self.enqueue(|ticket| Input::Command(CommandOrigin { ticket, player }, cmd))
    }

    /// Ordered with GUI commands and whole-world replacement, not a separate queue.
    pub fn barrier(&self) -> u64 {
        self.enqueue(Input::Barrier)
    }

    #[cfg(feature = "gui")]
    pub fn choose_displayed_event(&self, context: EventChoiceContext) -> u64 {
        self.enqueue(|ticket| Input::UiEventChoice(ticket, context))
    }

    /// Deterministic queue scheduling only: the real UiEventChoice/Control
    /// consumers still run on the runner thread. No outcomes/world state are
    /// fabricated, and no sleep/barrier can accidentally acknowledge the click.
    #[cfg(all(feature = "gui", test))]
    pub fn event_choice_interleaving_for_test(&self, context: EventChoiceContext, case: EventChoiceTestInterleaving) -> u64 {
        let mut pending = self.commands.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let ticket = self.next_ticket.fetch_add(1, Ordering::Relaxed) + 1;
        if matches!(case, EventChoiceTestInterleaving::RunningAtDispatch) {
            pending.push(Input::TestSetPaused(false));
        }
        pending.push(Input::UiEventChoice(ticket, context));
        match case {
            EventChoiceTestInterleaving::ResetBeforeDrain => replace_pending_inputs(&mut pending, Control::Reset),
            EventChoiceTestInterleaving::SwitchRoleBeforeDrain(owner) => {
                self.player.store(u32::from(owner), Ordering::Relaxed);
            }
            // Check the real running-state refusal, then restore the test's
            // paused schedule before the runner can perform a timed day.
            EventChoiceTestInterleaving::RunningAtDispatch => pending.push(Input::TestSetPaused(true)),
        }
        ticket
    }

    #[cfg(any(feature = "gui", test))]
    pub fn advance_paused(&self, days: u32) -> u64 {
        self.enqueue(|ticket| Input::Advance(ticket, days))
    }

    /// General/RPC actions retain their published action-summary notification.
    pub fn player_action(
        &self,
        owner: u16,
        request: crate::player::ActionRequest,
    ) -> (u64, std::sync::mpsc::Receiver<Result<serde_json::Value, String>>) {
        self.enqueue_player_action(owner, request, true)
    }
    /// Local UI with its own reply consumer must not also publish a generic
    /// notice for the same request, even if reply and publication span frames.
    #[cfg(any(feature = "gui", test))]
    pub fn player_ui_action(
        &self,
        owner: u16,
        request: crate::player::ActionRequest,
    ) -> (u64, std::sync::mpsc::Receiver<Result<serde_json::Value, String>>) {
        self.enqueue_player_action(owner, request, false)
    }
    fn enqueue_player_action(
        &self,
        owner: u16,
        request: crate::player::ActionRequest,
        notify: bool,
    ) -> (u64, std::sync::mpsc::Receiver<Result<serde_json::Value, String>>) {
        let (tx, rx) = std::sync::mpsc::channel();
        (self.enqueue(|ticket| Input::Player(ticket, owner, request, notify, tx)), rx)
    }
    pub fn player_file(
        &self,
        owner: u16,
        file: crate::player::FileRequest,
        load: bool,
    ) -> (u64, std::sync::mpsc::Receiver<Result<serde_json::Value, String>>) {
        let (tx, rx) = std::sync::mpsc::channel();
        (self.enqueue(|ticket| Input::PlayerFile(ticket, owner, file, load, tx)), rx)
    }

    #[cfg(feature = "gui")]
    pub fn change_speed(&self, delta: i32) {
        let s = aoww_types::cast::to_i32(self.speed.load(Ordering::Relaxed));
        self.speed.store(aoww_types::cast::to_u32((s + delta).clamp(1, 5)), Ordering::Relaxed);
    }
}

impl Drop for SimRunner {
    fn drop(&mut self) {
        self.quit.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            h.join().ok();
        }
    }
}

#[cfg(test)]
#[path = "runner_unit_tests.rs"]
mod tests;
