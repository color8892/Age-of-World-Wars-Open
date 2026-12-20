//! Record a real simulation-thread run, then replay it from the file.
use super::*;
use crate::runner::{Control, SimRunner};
use crate::sim::{OperationsCommand, WarMode};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

fn temp_path(name: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    // Tests running side by side can read the same time, so number the paths as well.
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let next = NEXT.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("aoww-replay-{name}-{}-{nanos}-{next}.aowwrpl", std::process::id()))
}

fn visibility(enabled: bool) -> Command {
    Command::Operations(OperationsCommand::SetAlliedPlansVisible { owner: CountryId(0), enabled })
}

fn invalid_recruitment() -> Command {
    Command::Operations(OperationsCommand::RecruitScientist { owner: CountryId(0), specialization: u8::MAX })
}

fn wait(runner: &SimRunner, ticket: u64) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let p = runner.published.lock().unwrap();
        assert!(p.failure.is_none(), "runner failed: {:?}", p.failure);
        if p.completed_ticket >= ticket {
            return;
        }
        drop(p);
        assert!(Instant::now() < deadline, "runner did not publish ticket {ticket}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Lets the runner's own timed loop play `days` days at `speed`, then pauses it again.
fn play_days(runner: &SimRunner, speed: u32, days: u32) {
    let start = runner.published.lock().unwrap().world.day;
    runner.speed.store(speed, Ordering::Relaxed);
    runner.paused.store(false, Ordering::Relaxed);
    let deadline = Instant::now() + Duration::from_secs(60);
    while runner.published.lock().unwrap().world.day < start + days {
        assert!(Instant::now() < deadline, "the timed loop did not reach day {}", start + days);
        std::thread::sleep(Duration::from_millis(2));
    }
    runner.paused.store(true, Ordering::Relaxed);
    // The barrier is applied on the next loop pass, after any day already under way.
    wait(runner, runner.barrier());
}

fn request(id: &str, revision: u64) -> ActionRequest {
    ActionRequest { command_id: id.into(), player_revision: revision, action: crate::player::Action::Advance { days: 2 } }
}

fn base() -> World {
    let (mut world, _) = crate::testkit::world(WarMode::Chaos);
    let _ = apply_commands(&mut world, &[Command::Country(CountryCommand::SetHumanCountry { owner: CountryId(0) })]);
    world
}

/// A session with every kind of recorded input: window batches with a rejection, an explicit
/// advance, a player request, the timed loop at a capped and the uncapped speed, a reset and
/// a checkpoint load.
fn record_session(path: &Path) -> (u64, u32) {
    let recorder = Recorder::create(path).unwrap();
    let runner = SimRunner::start_with_recorder(base(), rayon::ThreadPoolBuilder::new().num_threads(2).build().unwrap(), Some(recorder));
    runner.player.store(0, Ordering::Relaxed);
    wait(&runner, runner.barrier());
    for command in [visibility(true), invalid_recruitment(), visibility(false)] {
        runner.command(command);
    }
    wait(&runner, runner.advance_paused(2));
    let revision = runner.published.lock().unwrap().player_revision;
    let (ticket, reply) = runner.player_action(0, request("replay-advance", revision));
    reply.recv_timeout(Duration::from_secs(30)).unwrap().unwrap();
    wait(&runner, ticket);
    play_days(&runner, 3, 2);
    play_days(&runner, 5, 3);
    let checkpoint = temp_path("checkpoint").with_extension("aoww");
    runner.command(Command::Country(CountryCommand::SaveGame { path: checkpoint.display().to_string() }));
    runner.command(visibility(true));
    // Replacing the world drops inputs still queued, so let these land first.
    wait(&runner, runner.barrier());
    runner.replace_world(Control::Reset);
    wait(&runner, runner.barrier());
    runner.command(visibility(true));
    wait(&runner, runner.advance_paused(1));
    runner.replace_world(Control::Load(checkpoint.clone()));
    wait(&runner, runner.barrier());
    play_days(&runner, 4, 1);
    let p = runner.published.lock().unwrap();
    let end = (aoww_core::sim::world_day::checksum(&p.world), p.world.day);
    drop(p);
    drop(runner);
    std::fs::remove_file(checkpoint).unwrap();
    end
}

#[test]
fn recorded_runner_session_replays_to_the_same_digests() {
    let path = temp_path("session");
    let (digest, day) = record_session(&path);
    let file = read(&path).unwrap();
    assert!(!file.truncated);
    let starts: Vec<_> = file.segments.iter().map(|s| s.header.start.clone()).collect();
    assert!(matches!(starts.as_slice(), [SegmentStart::Session, SegmentStart::Reset, SegmentStart::Load(_)]), "{starts:?}");
    let kinds: std::collections::BTreeSet<_> = file.segments.iter().flat_map(|s| s.steps.iter().map(|step| step.input.kind())).collect();
    for kind in ["commands", "advance", "player", "day", "publish"] {
        assert!(kinds.contains(kind), "no {kind} input in {kinds:?}");
    }
    let rejected = file.segments[0].steps.iter().find_map(|s| match (&s.input, &s.after.outcome) {
        (Input::Commands(c), Outcome::Rejected(r)) if c.len() == 3 => Some(r.clone()),
        _ => None,
    });
    assert_eq!(rejected, Some(vec![1]), "the window batch keeps its order and its rejection");

    let (report, world) = replay(&base(), &file);
    assert!(report.verified, "{report:#?}");
    assert_eq!(report.replayed_steps, report.steps);
    let world = world.unwrap();
    assert_eq!((checksum(&world), world.day), (digest, day));
    assert_eq!(report.final_digest, Some(format!("{digest:016x}")));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn a_changed_input_is_reported_at_that_input() {
    let path = temp_path("tampered");
    record_session(&path);
    let mut file = read(&path).unwrap();
    let (at, step) =
        file.segments[0].steps.iter_mut().enumerate().find(|(_, s)| matches!(&s.input, Input::Commands(c) if c.len() == 3)).unwrap();
    let Input::Commands(commands) = &mut step.input else { unreachable!() };
    commands[2] = visibility(true);
    let day = step.after.day;
    let (report, world) = replay(&base(), &file);
    assert!(!report.verified);
    let divergence = report.divergence.unwrap();
    assert_eq!((divergence.segment, divergence.step, divergence.input), (0, Some(at), Some("commands")));
    assert!(divergence.reason.contains("digest"), "{}", divergence.reason);
    assert_ne!(divergence.expected.unwrap().digest, divergence.actual.unwrap().digest);
    assert_eq!(world.unwrap().day, day, "the world is the one just before the changed input");
    std::fs::remove_file(path).unwrap();
}

#[test]
fn a_recording_cut_by_a_crash_replays_its_complete_records() {
    let path = temp_path("cut");
    record_session(&path);
    let bytes = std::fs::read(&path).unwrap();
    let whole = parse(&bytes).unwrap();
    let file = parse(&bytes[..bytes.len() - 3]).unwrap();
    assert!(file.truncated);
    assert_eq!(file.segments.iter().map(|s| s.steps.len()).sum::<usize>() + 1, whole.segments.iter().map(|s| s.steps.len()).sum::<usize>());
    let (report, _) = replay(&base(), &file);
    assert!(report.verified && report.truncated, "{report:#?}");
    assert!(parse(b"AOWWRPL0").is_err(), "another record format is refused");
    std::fs::remove_file(path).unwrap();
}

#[test]
fn a_recording_never_replaces_an_existing_file() {
    let path = temp_path("existing");
    std::fs::write(&path, b"keep").unwrap();
    assert!(Recorder::create(&path).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"keep");
    std::fs::remove_file(path).unwrap();
}

#[test]
fn a_snapshot_that_loads_differently_is_reported_before_any_input() {
    let path = temp_path("snapshot");
    record_session(&path);
    let mut file = read(&path).unwrap();
    file.segments[0].header.digest ^= 1;
    let (report, _) = replay(&base(), &file);
    let divergence = report.divergence.unwrap();
    assert_eq!((divergence.segment, divergence.step), (0, None));
    assert!(divergence.reason.contains("snapshot"), "{}", divergence.reason);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn a_save_command_put_into_a_recording_writes_nothing() {
    let path = temp_path("crafted");
    record_session(&path);
    let mut file = read(&path).unwrap();
    let target = temp_path("crafted-target").with_extension("aoww");
    std::fs::write(&target, b"keep").unwrap();
    let step = file.segments[0].steps.iter_mut().find(|s| matches!(s.input, Input::Commands(_))).unwrap();
    let Input::Commands(commands) = &mut step.input else { unreachable!() };
    commands.push(Command::Country(CountryCommand::SaveGame { path: target.display().to_string() }));
    let mut targeted = file.segments[0].steps[0].clone();
    targeted.input = Input::Targeted(Command::Country(CountryCommand::SaveGame { path: target.display().to_string() }));
    let mut second = read(&path).unwrap();
    second.segments[0].steps.insert(0, targeted);
    for crafted in [file, second] {
        let (report, _) = replay(&base(), &crafted);
        let divergence = report.divergence.unwrap();
        assert!(divergence.reason.contains("save command"), "{}", divergence.reason);
    }
    assert_eq!(std::fs::read(&target).unwrap(), b"keep");
    std::fs::remove_file(target).unwrap();
    std::fs::remove_file(path).unwrap();
}

#[test]
fn commands_survive_the_record_encoding() {
    let commands = vec![
        visibility(true),
        invalid_recruitment(),
        Command::Country(CountryCommand::SetHumanCountry { owner: CountryId(7) }),
        Command::Country(CountryCommand::SaveGame { path: "autosave.aoww".into() }),
    ];
    let bytes = postcard::to_stdvec(&Record::Step(Step {
        queued_events: 3,
        input: Input::Commands(commands.clone()),
        after: Check { day: 1, digest: 2, revision: 3, outcome: Outcome::Rejected(vec![1]) },
    }))
    .unwrap();
    let Record::Step(step) = postcard::from_bytes(&bytes).unwrap() else { panic!("not a step") };
    let Input::Commands(back) = step.input else { panic!("not commands") };
    assert_eq!(format!("{back:?}"), format!("{commands:?}"));
}

/// An `aoww cli` session: actions, a refusal, plain and auto-answered steps, a player
/// switch and a checkpoint load. Returns the shell's final digest and day.
fn record_cli_session(path: &Path) -> (u64, u32) {
    let pool = rayon::ThreadPoolBuilder::new().num_threads(2).build().unwrap();
    pool.install(|| {
        let mut cli = crate::cli::Cli::new(base(), 0, "english", Path::new("missing-cli-loc")).unwrap();
        cli.record(Recorder::create(path).unwrap(), base()).unwrap();
        let other = cli.world.st.tags[1].clone();
        let checkpoint = temp_path("cli-checkpoint").with_extension("aoww");
        let checkpoint = checkpoint.display().to_string();
        cli.exec("advance days=2").unwrap();
        assert!(cli.exec("army_create name=Ghost divisions=[999999]").is_err());
        cli.exec("step 3").unwrap();
        cli.exec("auto-events on").unwrap();
        cli.exec("step 4").unwrap();
        cli.exec(&format!("save {checkpoint}")).unwrap();
        cli.exec(&format!("player {other}")).unwrap();
        cli.exec("step 2").unwrap();
        cli.exec(&format!("load {checkpoint}")).unwrap();
        cli.exec("auto-events off").unwrap();
        cli.exec("step 2").unwrap();
        std::fs::remove_file(&checkpoint).unwrap();
        (checksum(&cli.world), cli.world.day)
    })
}

#[test]
fn a_recorded_cli_session_replays_to_the_same_digests() {
    let path = temp_path("cli");
    let (digest, day) = record_cli_session(&path);
    let file = read(&path).unwrap();
    let starts: Vec<_> = file.segments.iter().map(|s| s.header.start.clone()).collect();
    assert!(matches!(starts.as_slice(), [SegmentStart::Session, SegmentStart::Load(_)]), "{starts:?}");
    let kinds: Vec<_> = file.segments.iter().flat_map(|s| s.steps.iter().map(|step| step.input.kind())).collect();
    assert_eq!(kinds, ["player", "player", "cli_step", "cli_step", "cli_player", "cli_step", "cli_step"]);
    let refused = &file.segments[0].steps[1].after.outcome;
    assert_eq!(refused, &Outcome::Accepted(false), "the refused action is recorded with its result");
    let auto = file.segments[0].steps.iter().filter(|s| matches!(s.input, Input::CliStep { auto_events: true, .. })).count();
    assert_eq!(auto, 2, "steps after `auto-events on` carry it");

    let pool = rayon::ThreadPoolBuilder::new().num_threads(2).build().unwrap();
    let (report, world) = pool.install(|| replay(&base(), &file));
    assert!(report.verified, "{report:#?}");
    assert_eq!(report.replayed_steps, report.steps);
    let world = world.unwrap();
    assert_eq!((checksum(&world), world.day), (digest, day));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn a_changed_cli_step_is_reported_at_that_step() {
    let path = temp_path("cli-tampered");
    record_cli_session(&path);
    let mut file = read(&path).unwrap();
    let (at, step) = file.segments[0].steps.iter_mut().enumerate().find(|(_, s)| matches!(s.input, Input::CliStep { .. })).unwrap();
    let Input::CliStep { days, .. } = &mut step.input else { unreachable!() };
    *days += 1;
    let (report, _) = replay(&base(), &file);
    let divergence = report.divergence.unwrap();
    assert_eq!((divergence.segment, divergence.step, divergence.input), (0, Some(at), Some("cli_step")));
    std::fs::remove_file(path).unwrap();
}
