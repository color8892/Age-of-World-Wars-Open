//! Writes saves on their own thread, so a day of play does not wait for encoding and the disk.
//!
//! The simulation thread hands over a copy of the world and collects the outcomes later, in
//! the order the saves were asked for. One thread writes them, so two saves to one path cannot
//! overtake each other. Anything that reads a save, or replaces the world, first waits with
//! [`Writer::finish`].
use super::CommandOrigin;
use super::publish::profile_runner;
use crate::sim::{Command, World};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, SyncSender, TryRecvError};
use std::thread::JoinHandle;

/// Who asked for a save, and so who hears how it went.
pub(super) enum Request {
    /// A `SaveGame` command: it gets a command receipt and file feedback.
    Command(CommandOrigin, Command),
    /// A player-API save: its caller waits for the reply.
    Player { ticket: u64, reply: Sender<Result<serde_json::Value, String>>, accepted: serde_json::Value },
}

impl Request {
    fn ticket(&self) -> u64 {
        match self {
            Request::Command(origin, _) => origin.ticket,
            Request::Player { ticket, .. } => *ticket,
        }
    }
}

pub(super) struct Job {
    pub(super) world: World,
    pub(super) path: PathBuf,
    /// The rotating autosave rather than a file of the player's choice.
    pub(super) autosave: bool,
    pub(super) request: Request,
}

pub(super) struct Done {
    pub(super) path: PathBuf,
    pub(super) autosave: bool,
    pub(super) request: Request,
    pub(super) result: Result<(), aoww_core::save::SaveError>,
}

/// What stays with the simulation thread while a save is written, so that every request is
/// answered even if the writer stops.
struct Waiting {
    path: PathBuf,
    autosave: bool,
    request: Request,
}

struct Order {
    world: World,
    path: PathBuf,
    autosave: bool,
}

type Outcome = Result<(), aoww_core::save::SaveError>;

pub(super) struct Writer {
    /// `None` only while dropping.
    orders: Option<SyncSender<Order>>,
    /// One outcome per order, in the same order.
    outcomes: Receiver<Outcome>,
    thread: Option<JoinHandle<()>>,
    /// The saves not collected yet, oldest first.
    pending: VecDeque<Waiting>,
}

impl Writer {
    pub(super) fn start() -> Writer {
        // One save may wait behind the one being written; a third blocks the sender, which
        // bounds the world copies alive at once.
        let (orders, queue) = std::sync::mpsc::sync_channel::<Order>(1);
        let (finished, outcomes) = std::sync::mpsc::channel();
        let thread = std::thread::spawn(move || {
            for order in queue {
                if finished.send(write(order)).is_err() {
                    break;
                }
            }
        });
        Writer { orders: Some(orders), outcomes, thread: Some(thread), pending: VecDeque::new() }
    }

    pub(super) fn submit(&mut self, job: Job) {
        let Job { world, path, autosave, request } = job;
        self.pending.push_back(Waiting { path: path.clone(), autosave, request });
        // A writer that has stopped shows up when the outcome is collected.
        if let Some(orders) = &self.orders {
            let _ = orders.send(Order { world, path, autosave });
        }
    }

    /// The saves that have finished since the last call.
    pub(super) fn ready(&mut self) -> Vec<Done> {
        let mut ready = Vec::new();
        while !self.pending.is_empty() {
            match self.outcomes.try_recv() {
                Ok(outcome) => ready.extend(self.collected(outcome)),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => ready.extend(self.restart()),
            }
        }
        ready
    }

    /// Waits for every save handed over so far.
    pub(super) fn finish(&mut self) -> Vec<Done> {
        let mut finished = Vec::new();
        while !self.pending.is_empty() {
            match self.outcomes.recv() {
                Ok(outcome) => finished.extend(self.collected(outcome)),
                Err(_) => finished.extend(self.restart()),
            }
        }
        finished
    }

    /// `reached` is the last ticket the simulation thread handled; tickets from the oldest
    /// unfinished save onwards are not complete yet.
    pub(super) fn completed(&self, reached: u64) -> u64 {
        self.pending.front().map_or(reached, |waiting| reached.min(waiting.request.ticket().saturating_sub(1)))
    }

    fn collected(&mut self, result: Outcome) -> Option<Done> {
        let Waiting { path, autosave, request } = self.pending.pop_front()?;
        Some(Done { path, autosave, request, result })
    }

    /// The writer stopped, which only a bug in it can cause: fail the saves it still held and
    /// start another for the next one.
    fn restart(&mut self) -> Vec<Done> {
        let lost = std::mem::take(&mut self.pending);
        *self = Writer::start();
        lost.into_iter()
            .map(|Waiting { path, autosave, request }| {
                let result = Err(aoww_core::save::SaveError::Encode("the save writer stopped".into()));
                Done { path, autosave, request, result }
            })
            .collect()
    }
}

impl Drop for Writer {
    /// Quitting waits for the saves already asked for.
    fn drop(&mut self) {
        self.orders = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn write(order: Order) -> Outcome {
    let Order { world, path, autosave } = order;
    let start = std::time::Instant::now();
    let result =
        if autosave { aoww_core::sim::save_state::autosave_owned(world) } else { aoww_core::sim::save_state::save_owned(world, &path) };
    if profile_runner() {
        eprintln!("runner_save write_us={}", start.elapsed().as_micros());
    }
    result
}

#[cfg(test)]
#[path = "../runner_writer_tests.rs"]
mod tests;
