//! Command-stream recording and replay ([docs/replay.md](../docs/replay.md)).
//!
//! A recording holds one segment per session start, load or reset. A segment begins with
//! the save bytes of the world and then lists every input the simulation thread applied, in
//! order, each followed by the day, state digest and player revision it produced. Replaying
//! loads the snapshot onto a world built from the same game data, applies the inputs the
//! same way and stops at the first check that differs.
//!
//! Recording also reloads the live world from the snapshot, so the recorded run and every
//! replay start from the same bytes rather than from a warm in-memory world.
use crate::player::{ActionRequest, Runtime, advance_days_atomically};
use crate::sim::{Command, CountryCommand, CountryId, TargetedFeedback, World};
use aoww_core::sim::save_state::{load_from_file_bytes, save_file_bytes};
use aoww_core::sim::world_commands::{apply_commands, apply_commands_atomic};
use aoww_core::sim::world_day::checksum;
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};

/// File magic; the trailing digit is the record format. Readers reject other formats.
pub const MAGIC: &[u8; 8] = b"AOWWRPL1";
/// Upper bound of one record, far above a full save, so a damaged length cannot allocate wildly.
const RECORD_LIMIT: usize = 1 << 30;

/// The build that wrote a segment. A replay on another build may diverge for legitimate reasons.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Build {
    pub package_version: String,
    pub save_version: u32,
    /// SHA-256 of the running executable, when it could be read.
    pub executable_sha256: Option<String>,
}

impl Build {
    pub fn current() -> Build {
        static EXE: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
        let exe = EXE.get_or_init(|| std::env::current_exe().ok().and_then(|p| std::fs::read(p).ok()).map(|b| aoww_core::sha256_hex(&b)));
        Build { package_version: env!("CARGO_PKG_VERSION").into(), save_version: crate::save::version(), executable_sha256: exe.clone() }
    }
}

/// Launch overrides kept in the static data rather than the save.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    pub ai_attack_min_ratio: i32,
    pub ai_build_defences: bool,
    pub ai_legacy: Vec<u8>,
}

impl Settings {
    fn of(world: &World) -> Settings {
        Settings {
            ai_attack_min_ratio: world.st.defines.ai_attack_min_ratio,
            ai_build_defences: world.st.defines.ai_build_defences,
            ai_legacy: world.st.ai_legacy.clone(),
        }
    }

    fn apply(&self, world: &mut World) {
        if Settings::of(world) == *self {
            return;
        }
        aoww_core::sim::set_ai_attack_ratio(world, self.ai_attack_min_ratio);
        aoww_core::sim::set_ai_build_defences(world, self.ai_build_defences);
        let legacy: Vec<(u16, u8)> = self
            .ai_legacy
            .iter()
            .enumerate()
            .filter(|(_, bits)| **bits != 0)
            .map(|(c, bits)| (aoww_types::cast::to_u16(c), *bits))
            .collect();
        aoww_core::sim::set_ai_legacy_rules(world, &legacy);
    }
}

/// Why a segment starts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SegmentStart {
    Session,
    Load(String),
    Reset,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Segment {
    pub build: Build,
    pub start: SegmentStart,
    pub settings: Settings,
    pub runtime_revision: u64,
    pub day: u32,
    pub digest: u64,
    /// A complete save file, integrity trailer included.
    pub snapshot: Vec<u8>,
}

/// One input as the simulation thread applied it.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Input {
    /// A queued window batch: `apply_commands`, then one player revision.
    Commands(Vec<Command>),
    /// A targeted decision or mission, which has its own entry point.
    Targeted(Command),
    /// A choice in a displayed event while paused, after the runner listed the legal options.
    EventChoice { owner: u16, event: u32, from: u16, option: u16 },
    /// One day of the running game loop.
    Day { owner: Option<u16>, popup_pause: bool },
    /// An explicit multi-day advance (test client).
    Advance { owner: Option<u16>, days: u32, popup_pause: bool },
    /// A player protocol request, kept as its JSON text because actions are internally tagged.
    Player { owner: u16, request: String, popup_pause: bool },
    /// A publication to the window. Its snapshot refreshes saved projections, such as the
    /// targeted decision rows, so it is part of the stream.
    Publish { owner: Option<u16> },
    /// `step` in `aoww cli`, with the shell state it reads. The shell answers events itself,
    /// so the whole span is one input.
    CliStep { owner: u16, days: u32, auto_events: bool, reported_peace: Vec<u16>, sent: u64 },
    /// `player TAG` in `aoww cli`.
    CliPlayer { country: u16 },
}

impl Input {
    pub fn kind(&self) -> &'static str {
        match self {
            Input::Commands(_) => "commands",
            Input::Targeted(_) => "targeted",
            Input::EventChoice { .. } => "event_choice",
            Input::Day { .. } => "day",
            Input::Advance { .. } => "advance",
            Input::Player { .. } => "player",
            Input::Publish { .. } => "publish",
            Input::CliStep { .. } => "cli_step",
            Input::CliPlayer { .. } => "cli_player",
        }
    }
}

/// What the input returned, compared on replay alongside the state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Outcome {
    /// Original indices of the rejected commands.
    Rejected(Vec<u32>),
    Targeted(Option<String>),
    Accepted(bool),
    Advanced(u32),
    /// The JSON reply or the error of an `aoww cli` command.
    Reply(Result<String, String>),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Check {
    pub day: u32,
    pub digest: u64,
    pub revision: u64,
    pub outcome: Outcome,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Step {
    /// Front-end notifications still queued in the world before this input. The window drains
    /// the queue on its own schedule and the queue is saved, so the replay drains to this length.
    pub queued_events: u32,
    pub input: Input,
    pub after: Check,
}

#[derive(Serialize, Deserialize)]
enum Record {
    Segment(Segment),
    Step(Step),
}

/// Appends records as they happen, so a crash still leaves every completed input.
pub struct Recorder {
    path: PathBuf,
    out: std::io::BufWriter<std::fs::File>,
}

impl Recorder {
    /// Never replaces an existing file: an earlier recording may be a bug report.
    pub fn create(path: &Path) -> Result<Recorder, String> {
        let file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(|e| format!("replay recording {}: {e}", path.display()))?;
        let mut out = std::io::BufWriter::new(file);
        out.write_all(MAGIC).and_then(|()| out.flush()).map_err(|e| format!("replay recording {}: {e}", path.display()))?;
        // Hash the executable once at startup rather than at the first segment.
        let _ = Build::current();
        Ok(Recorder { path: path.to_owned(), out })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Starts a segment from `world`: saves it, reloads the save onto `base` and replaces
    /// `world` with the reloaded copy, exactly as a replay will start.
    pub fn begin(&mut self, world: &mut World, base: &World, runtime: &Runtime, start: SegmentStart) -> Result<(), String> {
        let snapshot = save_file_bytes(world).map_err(|e| format!("replay snapshot: {e}"))?;
        let mut reloaded = base.clone();
        load_from_file_bytes(&mut reloaded, snapshot.clone()).map_err(|e| format!("replay snapshot reload: {e}"))?;
        Settings::of(world).apply(&mut reloaded);
        *world = reloaded;
        let segment = Segment {
            build: Build::current(),
            start,
            settings: Settings::of(world),
            runtime_revision: runtime.revision,
            day: world.day,
            digest: checksum(world),
            snapshot,
        };
        self.write(&Record::Segment(segment))
    }

    /// Records an input already applied to `world`. `queued_events` is the notification
    /// queue length read just before the input.
    pub fn step(&mut self, queued_events: usize, input: Input, outcome: Outcome, world: &World, runtime: &Runtime) -> Result<(), String> {
        let after = Check { day: world.day, digest: checksum(world), revision: runtime.revision, outcome };
        self.write(&Record::Step(Step { queued_events: aoww_types::cast::to_u32(queued_events), input, after }))
    }

    fn write(&mut self, record: &Record) -> Result<(), String> {
        let bytes = postcard::to_stdvec(record).map_err(|e| format!("replay record: {e}"))?;
        let len = u32::try_from(bytes.len()).ok().filter(|&n| (n as usize) <= RECORD_LIMIT).ok_or("replay record too large")?;
        let io = |e: std::io::Error| format!("replay recording {}: {e}", self.path.display());
        self.out.write_all(&len.to_le_bytes()).map_err(io)?;
        self.out.write_all(&bytes).map_err(io)?;
        self.out.flush().map_err(io)
    }
}

/// A recording read back.
pub struct ReplayFile {
    pub segments: Vec<SegmentLog>,
    /// The file ended inside a record, as after a crash; complete records were kept.
    pub truncated: bool,
}

pub struct SegmentLog {
    pub header: Segment,
    pub steps: Vec<Step>,
}

pub fn read(path: &Path) -> Result<ReplayFile, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    parse(&bytes)
}

pub fn parse(bytes: &[u8]) -> Result<ReplayFile, String> {
    let rest = bytes.strip_prefix(MAGIC.as_slice()).ok_or("not an aoww replay recording (format 1)")?;
    let mut file = ReplayFile { segments: Vec::new(), truncated: false };
    let mut at = 0;
    while at < rest.len() {
        let Some(len) = rest.get(at..at + 4).and_then(|bytes| <[u8; 4]>::try_from(bytes).ok()) else {
            file.truncated = true;
            break;
        };
        let len = u32::from_le_bytes(len) as usize;
        if len > RECORD_LIMIT {
            return Err(format!("replay record at byte {} is damaged", at + MAGIC.len()));
        }
        let Some(body) = rest.get(at + 4..at + 4 + len) else {
            file.truncated = true;
            break;
        };
        let record: Record = postcard::from_bytes(body).map_err(|e| format!("replay record at byte {}: {e}", at + MAGIC.len()))?;
        match record {
            Record::Segment(header) => file.segments.push(SegmentLog { header, steps: Vec::new() }),
            Record::Step(step) => file.segments.last_mut().ok_or("replay step before its first segment")?.steps.push(step),
        }
        at += 4 + len;
    }
    Ok(file)
}

fn notification(popup_pause: bool) -> impl Fn(&World, u16) -> bool {
    move |w: &World, p: u16| popup_pause && w.event_queue.events.iter().any(|event| crate::runner::popup_notification_visible(event, p))
}

fn targeted_label(feedback: Option<&TargetedFeedback>) -> Option<String> {
    feedback.map(|f| format!("{f:?}"))
}

/// Whether a targeted outcome consumed a player revision on the simulation thread.
pub fn targeted_changed(feedback: &TargetedFeedback) -> bool {
    matches!(feedback, TargetedFeedback::Started(_) | TargetedFeedback::Completed | TargetedFeedback::PartiallyApplied)
}

pub fn targeted_outcome(feedback: Option<&TargetedFeedback>) -> Outcome {
    Outcome::Targeted(targeted_label(feedback))
}

/// Commands that touch the disk. The runner handles saves itself and never records them, so
/// one in a recording was put there by hand and must not write a file on the replaying machine.
fn touches_files(command: &Command) -> bool {
    matches!(command, Command::Country(CountryCommand::SaveGame { .. }))
}

/// Applies one recorded input the way the simulation thread did.
pub fn apply(world: &mut World, runtime: &mut Runtime, input: &Input) -> Result<Outcome, String> {
    if let Input::Commands(commands) = input
        && commands.iter().any(touches_files)
    {
        return Err("the recording holds a save command, which recordings never contain".into());
    }
    if let Input::Targeted(command) = input
        && touches_files(command)
    {
        return Err("the recording holds a save command, which recordings never contain".into());
    }
    Ok(match input {
        Input::Commands(commands) => {
            let outcome = apply_commands(world, commands);
            runtime.changed(world);
            Outcome::Rejected(outcome.rejected.iter().map(|(at, _)| aoww_types::cast::to_u32(*at)).collect())
        }
        Input::Targeted(command) => {
            let feedback = crate::sim::targeted_decision_frontend::apply_targeted_command(world, command).map(|(_, f)| f);
            if feedback.as_ref().is_some_and(targeted_changed) {
                runtime.changed(world);
            }
            targeted_outcome(feedback.as_ref())
        }
        Input::EventChoice { owner, event, from, option } => {
            let legal = crate::script::event_sources::player_event_choices(world, *event, CountryId(*owner), *from).contains(option);
            let choice = Command::Country(CountryCommand::EventChoice { owner: CountryId(*owner), option: *option });
            let accepted = legal && apply_commands_atomic(world, &[choice]).rejected.is_empty();
            if accepted {
                runtime.changed(world);
            }
            Outcome::Accepted(accepted)
        }
        Input::Day { owner, popup_pause } => {
            let progress = advance_days_atomically(world, *owner, 1, &notification(*popup_pause))?;
            if progress.advanced > 0 {
                runtime.changed(world);
            }
            Outcome::Advanced(progress.advanced)
        }
        Input::Advance { owner, days, popup_pause } => {
            let progress = advance_days_atomically(world, *owner, *days, &notification(*popup_pause))?;
            if progress.advanced > 0 {
                runtime.changed(world);
            }
            Outcome::Advanced(progress.advanced)
        }
        Input::Player { owner, request, popup_pause } => {
            let parsed: ActionRequest = serde_json::from_str(request).map_err(|e| format!("recorded player request: {e}"))?;
            if serde_json::to_string(&parsed).map_err(|e| e.to_string())? != *request {
                return Err("recorded player request does not round-trip through JSON".into());
            }
            Outcome::Accepted(runtime.execute_with_advance_policy(world, *owner, &parsed, &notification(*popup_pause)).is_ok())
        }
        Input::Publish { owner } => {
            drop(crate::client_rules::take_live_snapshot(world, *owner));
            Outcome::Accepted(true)
        }
        Input::CliStep { owner, days, auto_events, reported_peace, sent } => {
            let (mut sent, mut reported_peace) = (*sent, reported_peace.clone());
            let mut driver = crate::cli::Driver {
                world,
                runtime,
                player: *owner,
                sent: &mut sent,
                auto_events: *auto_events,
                reported_peace: &mut reported_peace,
            };
            Outcome::Reply(driver.step(*days).map(|reply| reply.to_string()))
        }
        Input::CliPlayer { country } => {
            let accepted = crate::runner::reassert_player_control(world, *country).is_ok();
            if accepted {
                runtime.loaded(world);
            }
            Outcome::Accepted(accepted)
        }
    })
}

/// The JSON text a player request is recorded as. A request that cannot be written fails on replay.
pub fn player_request_text(request: &ActionRequest) -> String {
    serde_json::to_string(request).unwrap_or_default()
}

/// The first point where a replay differed from the recording.
#[derive(Clone, Debug, Serialize)]
pub struct Divergence {
    pub segment: usize,
    /// Index of the input in its segment; absent when the segment's snapshot itself failed.
    pub step: Option<usize>,
    pub input: Option<&'static str>,
    pub day: u32,
    pub reason: String,
    pub expected: Option<CheckText>,
    pub actual: Option<CheckText>,
}

/// A check with digests in the 16-hex-digit form the other tools print.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct CheckText {
    pub day: u32,
    pub digest: String,
    pub revision: u64,
    pub outcome: String,
}

impl From<&Check> for CheckText {
    fn from(c: &Check) -> Self {
        CheckText { day: c.day, digest: format!("{:016x}", c.digest), revision: c.revision, outcome: format!("{:?}", c.outcome) }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Report {
    pub verified: bool,
    pub segments: usize,
    pub steps: usize,
    pub replayed_steps: usize,
    pub truncated: bool,
    pub final_day: Option<u32>,
    pub final_digest: Option<String>,
    pub divergence: Option<Divergence>,
    pub warnings: Vec<String>,
}

/// Replays every segment on copies of `base`, a world built from the recording's game data.
/// Returns the report and the world at the end, or just before the first divergent input.
pub fn replay(base: &World, file: &ReplayFile) -> (Report, Option<World>) {
    let mut report = Report {
        verified: false,
        segments: file.segments.len(),
        steps: file.segments.iter().map(|s| s.steps.len()).sum(),
        replayed_steps: 0,
        truncated: file.truncated,
        final_day: None,
        final_digest: None,
        divergence: None,
        warnings: Vec::new(),
    };
    if file.truncated {
        report.warnings.push("the recording ends inside a record; the complete records were replayed".into());
    }
    let current = Build::current();
    let mut last = None;
    for (index, segment) in file.segments.iter().enumerate() {
        let header = &segment.header;
        if header.build != current {
            let warning = format!("segment {index} was recorded by another build ({:?}); differences may be expected", header.build);
            if !report.warnings.contains(&warning) {
                report.warnings.push(warning);
            }
        }
        let fail = |step: Option<usize>,
                    input: Option<&'static str>,
                    day: u32,
                    reason: String,
                    expected: Option<&Check>,
                    actual: Option<&Check>| {
            Divergence { segment: index, step, input, day, reason, expected: expected.map(Into::into), actual: actual.map(Into::into) }
        };
        let mut world = base.clone();
        if let Err(error) = load_from_file_bytes(&mut world, header.snapshot.clone()) {
            report.divergence = Some(fail(None, None, header.day, format!("snapshot does not load: {error}"), None, None));
            return (report, last);
        }
        header.settings.apply(&mut world);
        let digest = checksum(&world);
        if world.day != header.day || digest != header.digest {
            let reason = format!(
                "snapshot loads as day {} digest {digest:016x}, recorded day {} digest {:016x}",
                world.day, header.day, header.digest
            );
            report.divergence = Some(fail(None, None, header.day, reason, None, None));
            return (report, Some(world));
        }
        let mut runtime = Runtime::from_world(&world);
        runtime.revision = header.runtime_revision;
        for (at, step) in segment.steps.iter().enumerate() {
            let kind = step.input.kind();
            let queued = step.queued_events as usize;
            let len = world.event_queue.events.len();
            if len < queued {
                let reason = format!("{len} notifications are queued, the recording had {queued}");
                report.divergence = Some(fail(Some(at), Some(kind), world.day, reason, None, None));
                return (report, Some(world));
            }
            // The window drained the front of the queue between inputs.
            world.event_queue.events.drain(..len - queued);
            let before = world.clone();
            let outcome = match apply(&mut world, &mut runtime, &step.input) {
                Ok(outcome) => outcome,
                Err(error) => {
                    report.divergence =
                        Some(fail(Some(at), Some(kind), before.day, format!("input failed: {error}"), Some(&step.after), None));
                    return (report, Some(before));
                }
            };
            let actual = Check { day: world.day, digest: checksum(&world), revision: runtime.revision, outcome };
            if actual != step.after {
                let reason = differing_fields(&step.after, &actual);
                report.divergence = Some(fail(Some(at), Some(kind), before.day, reason, Some(&step.after), Some(&actual)));
                return (report, Some(before));
            }
            report.replayed_steps += 1;
        }
        report.final_day = Some(world.day);
        report.final_digest = Some(format!("{:016x}", checksum(&world)));
        last = Some(world);
    }
    report.verified = report.divergence.is_none() && !file.segments.is_empty();
    if file.segments.is_empty() {
        report.warnings.push("the recording holds no segment".into());
    }
    (report, last)
}

fn differing_fields(expected: &Check, actual: &Check) -> String {
    let mut fields = Vec::new();
    if expected.day != actual.day {
        fields.push("day");
    }
    if expected.digest != actual.digest {
        fields.push("digest");
    }
    if expected.revision != actual.revision {
        fields.push("player revision");
    }
    if expected.outcome != actual.outcome {
        fields.push("result");
    }
    format!("{} differs after the input", fields.join(", "))
}

#[cfg(test)]
#[path = "replay_tests.rs"]
mod tests;
