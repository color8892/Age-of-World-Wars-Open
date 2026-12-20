//! What crosses between the simulation thread and its callers: queued inputs, the published
//! state and the receipts in it.
use crate::render::Snapshot;
use crate::sim::{PhaseTimes, World};
use std::sync::Arc;

pub struct Published {
    /// Shared, so readers take it without copying or holding the lock.
    pub snap: Arc<Snapshot>,
    /// A copy of the world as of `snap`, for the panels that read simulation
    /// state directly (armies, wars, ownership). The window's own `World` is
    /// only what the game started with.
    pub world: Arc<World>,
    pub date: (u32, u32, u32),
    pub last_day: PhaseTimes,
    pub divisions: usize,
    /// Incremented every simulated day.
    pub version: u64,
    /// Last test barrier applied and published (not persistent game state).
    pub completed_ticket: u64,
    #[cfg(any(feature = "gui", test))]
    pub popup_pause_receipt: (u64, bool),
    /// Country-AI events since the front end last took them, oldest first.
    pub events: Vec<crate::country_ai::Event>,
    /// Results of user-initiated file operations, shown by the desktop UI.
    pub file_feedback: Vec<FileFeedback>,
    /// Bounded acknowledgements for queued GUI commands, including successful ones.
    pub command_receipts: Vec<CommandReceipt>,
    /// Kept separately so successful traffic cannot hide an unconsumed refusal.
    pub command_failures: Vec<CommandReceipt>,
    pub targeted_feedback: Vec<(u16, crate::sim::TargetedFeedback)>,
    pub player_revision: u64,
    pub player_notices: Vec<(String, String)>,
    #[cfg(feature = "gui")]
    pub event_choice_receipts: Vec<(u64, EventChoiceContext)>,
    #[cfg(feature = "gui")]
    pub event_choice_failures: Vec<(u64, EventChoiceContext, EventChoiceFailure)>,
    /// Transient world/session identity; no provenance survives Reset or load.
    pub event_choice_epoch: u64,
    /// Set once if the simulation thread panicked; it then accepts no input.
    pub failure: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandRejection {
    pub province: Option<u32>,
    pub context: String,
    pub reason: crate::sim::CommandError,
}

/// Runtime-only acknowledgement. `index` is zero-based within the applied batch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandReceipt {
    pub ticket: u64,
    pub index: usize,
    pub player: Option<u16>,
    pub rejection: Option<CommandRejection>,
}

#[derive(Clone, Copy)]
pub(super) struct CommandOrigin {
    pub(super) ticket: u64,
    pub(super) player: Option<u16>,
}

/// Transient proof that a GUI choice applied to its displayed queue front.
/// Never serialized into World or notifications.
#[cfg(feature = "gui")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EventChoiceContext {
    pub owner: u16,
    pub event: u32,
    pub from: u16,
    pub option: u16,
    pub day: u32,
    pub revision: u64,
}

#[cfg(feature = "gui")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventChoiceFailure {
    NotPaused,
    WrongPlayer,
    StaleDay,
    StaleRevision,
    PendingChanged,
    IllegalOption,
    SessionReplaced,
}
#[cfg(feature = "gui")]
impl EventChoiceFailure {
    pub fn message(self, chinese: bool) -> &'static str {
        match (chinese, self) {
            (false, Self::NotPaused) => "Event choice rejected: pause the game and try again.",
            (false, Self::WrongPlayer) => "Event choice rejected: the active country changed.",
            (false, Self::StaleDay) => "Event choice rejected: the displayed day changed; review the event again.",
            (false, Self::StaleRevision) => "Event choice rejected: the displayed state changed; review the event again.",
            (false, Self::PendingChanged) => "Event choice rejected: the pending event changed.",
            (false, Self::IllegalOption) => "Event choice rejected: this option is no longer available.",
            (false, Self::SessionReplaced) => "Event choice canceled: the game session was replaced.",
            (true, Self::NotPaused) => "事件選擇未執行：請暫停遊戲後重試。",
            (true, Self::WrongPlayer) => "事件選擇未執行：當前國家已改變。",
            (true, Self::StaleDay) => "事件選擇未執行：日期已改變，請重新查看事件。",
            (true, Self::StaleRevision) => "事件選擇未執行：顯示的狀態已改變，請重新查看事件。",
            (true, Self::PendingChanged) => "事件選擇未執行：待處理事件已改變。",
            (true, Self::IllegalOption) => "事件選擇未執行：該選項已不再可用。",
            (true, Self::SessionReplaced) => "事件選擇已取消：遊戲會話已替換。",
        }
    }
}

/// A save or load that did not go as asked. The GUI words it for the player.
pub struct FileFailure {
    #[cfg_attr(not(feature = "gui"), expect(dead_code, reason = "the GUI consumes this shared file-feedback payload"))]
    pub path: String,
    pub error: aoww_core::save::SaveError,
}

pub enum FileFeedback {
    Saved(#[cfg_attr(not(feature = "gui"), expect(dead_code, reason = "the GUI consumes this shared file-feedback payload"))] String),
    /// The rotating autosave was written. The player hears nothing, but an earlier
    /// autosave failure is over.
    Autosaved(#[cfg_attr(not(feature = "gui"), expect(dead_code, reason = "the GUI consumes this shared file-feedback payload"))] String),
    BackupWarning(FileFailure),
    SaveFailed(FileFailure),
    Loaded(#[cfg_attr(not(feature = "gui"), expect(dead_code, reason = "the GUI consumes this shared file-feedback payload"))] String),
    #[cfg(any(feature = "gui", test))]
    LoadFailed(
        #[cfg_attr(not(feature = "gui"), expect(dead_code, reason = "the GUI consumes this shared file-feedback payload"))] FileFailure,
    ),
}

/// Replacing the world as a whole: back to the start (the main menu's new
/// game), or a saved game.
#[cfg(any(feature = "gui", test))]
pub enum Control {
    Reset,
    Load(std::path::PathBuf),
}

pub(super) enum Input {
    Command(CommandOrigin, crate::sim::Command),
    #[cfg(any(feature = "gui", test))]
    Control(Control),
    Barrier(u64),
    #[cfg(any(feature = "gui", test))]
    PopupPause(u64, bool),
    #[cfg(any(feature = "gui", test))]
    Advance(u64, u32),
    #[cfg(feature = "gui")]
    UiEventChoice(u64, EventChoiceContext),
    #[cfg(feature = "gui")]
    CancelUiEventChoice(u64, EventChoiceContext),
    #[cfg(all(feature = "gui", test))]
    TestSetPaused(bool),
    #[cfg(test)]
    TestPanic,
    Player(u64, u16, crate::player::ActionRequest, bool, std::sync::mpsc::Sender<Result<serde_json::Value, String>>),
    PlayerFile(u64, u16, crate::player::FileRequest, bool, std::sync::mpsc::Sender<Result<serde_json::Value, String>>),
}

#[cfg(any(feature = "gui", test))]
pub(super) fn replace_pending_inputs(pending: &mut Vec<Input>, change: Control) {
    // Keep canceled UI tickets in queue order so every local click receives
    // an explicit outcome; replacing a world must not orphan its UI gate.
    let kept = pending
        .drain(..)
        .filter_map(|input| match input {
            #[cfg(feature = "gui")]
            Input::UiEventChoice(ticket, context) => Some(Input::CancelUiEventChoice(ticket, context)),
            #[cfg(feature = "gui")]
            keep @ (Input::PopupPause(..) | Input::CancelUiEventChoice(..)) => Some(keep),
            #[cfg(not(feature = "gui"))]
            keep @ Input::PopupPause(..) => Some(keep),
            _ => None,
        })
        .collect();
    *pending = kept;
    pending.push(Input::Control(change));
}
