use aoww_types::TargetId;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TargetedRuntimeInstance {
    pub definition: u32,
    pub source_file: String,
    pub category_id: String,
    pub decision_id: String,
    pub target: TargetId,
    /// The definition has a timeout (`days_mission_timeout` or `days_decision_timeout`):
    /// while available, the instance counts its timeout down.
    pub timed: bool,
    /// `AVAILABLE`, `ACTIVE` or `COOLDOWN`.
    pub state: u8,
    /// Days left in the current state; `None` only together with `unresolved`.
    pub timer: Option<i32>,
    /// Unsupported input after a committed prefix is not a successful zero.
    pub unresolved: Option<String>,
    /// Day the instance was created or last became active (UI provenance only).
    pub started_day: u32,
}

impl TargetedRuntimeInstance {
    /// Waiting to be taken; a timed instance counts its timeout down.
    pub const AVAILABLE: u8 = 0;
    /// Taken (or the unfavourable outcome of a mission): its modifiers apply.
    pub const ACTIVE: u8 = 1;
    /// Finished; available again when the cooldown ends, never for `fire_only_once`.
    pub const COOLDOWN: u8 = 2;
}
