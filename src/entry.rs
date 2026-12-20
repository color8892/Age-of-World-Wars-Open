use crate::cpu::MAX_SIM_THREADS;
#[cfg(feature = "gui")]
use crate::gpu;
#[cfg(feature = "gui")]
use crate::sim::CountryId;
use crate::{assets, automation, cli, cpu, data_mount, defines, eval, focus, game_data, map, player, render, replay, runner, script, sim};
#[cfg(feature = "gui")]
use render::Snapshot;
use render::{Camera, MapMode};
use sim::{PhaseTimes, WarMode, World};
use std::path::PathBuf;
use std::sync::Arc;
#[cfg(feature = "gui")]
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

mod dev_tools;
mod market_report;
#[cfg(feature = "gui")]
use dev_tools::ui_preview;
use dev_tools::{
    bench, chronicle, configured_thread_cpu_profile, cpu_ceiling, defines_dump, dlcs_dump, eval_cmd, focus_dump, packs_list, snapshot,
    validate_pack,
};

#[derive(Clone)]
pub(crate) struct StartupProgress(Arc<std::sync::Mutex<ProgressState>>, Arc<std::sync::atomic::AtomicBool>);
struct ProgressState {
    stage: String,
    completed: u64,
    total: u64,
    started: Instant,
    printed: Instant,
    percent: u64,
    ended: bool,
    detail: String,
    detail_completed: u64,
    detail_percent: u64,
    detail_printed: Instant,
}
impl StartupProgress {
    pub(crate) fn new() -> Self {
        Self(
            Arc::new(std::sync::Mutex::new(ProgressState {
                stage: String::new(),
                completed: 0,
                total: 0,
                started: Instant::now(),
                printed: Instant::now(),
                percent: 0,
                ended: true,
                detail: String::new(),
                detail_completed: 0,
                detail_percent: 0,
                detail_printed: Instant::now(),
            })),
            Arc::new(std::sync::atomic::AtomicBool::new(false)),
        )
    }
    pub(crate) fn cancellation_token(&self) -> Arc<std::sync::atomic::AtomicBool> {
        self.1.clone()
    }
    #[cfg(any(feature = "gui", test))]
    pub(crate) fn cancel(&self) {
        self.1.store(true, std::sync::atomic::Ordering::Release);
    }
    pub(crate) fn cancelled(&self) -> bool {
        self.1.load(std::sync::atomic::Ordering::Acquire)
    }
    pub(crate) fn check_cancel(&self) -> Result<(), String> {
        if self.cancelled() { Err("loading cancelled".into()) } else { Ok(()) }
    }
    #[cfg(feature = "gui")]
    pub(crate) fn heartbeat(&self) {
        let current = {
            let s = self.0.lock().unwrap_or_else(|e| e.into_inner());
            if s.ended {
                return;
            }
            (s.stage.clone(), s.completed, s.total)
        };
        self.update(&current.0, current.1, current.2);
    }
    pub(crate) fn update(&self, stage: &str, completed: u64, total: u64) {
        let mut s = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if s.stage != stage || (s.ended && completed == 0) {
            if !s.ended {
                eprintln!("loading {}: end {:.0} ms", s.stage, s.started.elapsed().as_secs_f64() * 1000.0);
            }
            *s = ProgressState {
                stage: stage.into(),
                completed: 0,
                total: 0,
                started: Instant::now(),
                printed: Instant::now(),
                percent: 0,
                ended: false,
                detail: String::new(),
                detail_completed: 0,
                detail_percent: 0,
                detail_printed: Instant::now(),
            };
            eprintln!("loading {stage}: begin");
            if stage == "materialize" {
                eprintln!("loading: creating or repairing data cache; first creation may take several minutes; no measured ETA available");
            }
        }
        s.completed = completed;
        s.total = total;
        let percent = if total > 0 { completed.saturating_mul(100).checked_div(total).unwrap_or(0).min(100) } else { 0 };
        if !s.ended
            && (s.printed.elapsed() >= Duration::from_secs(1)
                || percent >= s.percent.saturating_add(5)
                || (total > 0 && completed >= total))
        {
            if total > 0 {
                eprintln!("loading {stage}: {completed}/{total} ({percent}%; this stage only)");
            } else {
                eprintln!("loading {stage}: {completed} items; total unknown");
            }
            s.printed = Instant::now();
            s.percent = percent;
        }
        if !s.ended && total > 0 && completed >= total {
            eprintln!("loading {stage}: end {:.0} ms", s.started.elapsed().as_secs_f64() * 1000.0);
            s.ended = true;
        }
    }
    pub(crate) fn stage(&self, stage: &str) {
        self.update(stage, 0, 0);
    }
    fn copy_bytes(&self, completed: u64, total: u64) {
        let mut s = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if completed < s.detail_completed {
            s.detail_percent = 0;
        }
        let percent = completed.saturating_mul(100).checked_div(total).unwrap_or(0).min(100);
        s.detail = if total > 0 {
            format!("Current file: {completed}/{total} bytes ({percent}%; file only)")
        } else {
            format!("Current file: {completed} bytes; total unknown")
        };
        if s.detail_printed.elapsed() >= Duration::from_secs(1)
            || (total >= 16 * 1024 * 1024 && percent >= s.detail_percent.saturating_add(5))
        {
            eprintln!("loading {}: {}", s.stage, s.detail);
            s.detail_printed = Instant::now();
            s.detail_percent = percent;
        }
        s.detail_completed = completed;
    }
    pub(crate) fn finish(&self) {
        let mut s = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if !s.ended {
            eprintln!("loading {}: end {:.0} ms", s.stage, s.started.elapsed().as_secs_f64() * 1000.0);
            s.ended = true;
        }
    }
    #[cfg(any(feature = "gui", test))]
    pub(crate) fn text(&self) -> String {
        let s = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if self.cancelled() {
            return format!(
                "Cancelling loading...\n\nWaiting for the background worker to release files and cache locks.\nCurrent stage: {}\nThe window remains responsive and will close after cleanup.",
                s.stage
            );
        }
        let detail = if s.total > 0 {
            format!("{} / {} ({}%; current stage)", s.completed, s.total, s.completed.saturating_mul(100) / s.total)
        } else {
            "Working; total unknown".into()
        };
        let hint = if s.stage == "materialize" {
            "\nCreating or repairing cache. First creation may take several minutes.\nNo measured ETA is available."
        } else {
            ""
        };
        format!(
            "Loading Age of World Wars\n\n{}\n{}\n{}\nElapsed in stage: {:.0} seconds{}\n\nClose this window or press Escape to exit.",
            s.stage,
            detail,
            s.detail,
            s.started.elapsed().as_secs_f64(),
            hint
        )
    }
}

/// Explicit startup evidence, including a begin event before potentially slow mount.
struct StartupProfile {
    stage: &'static str,
    started: Option<Instant>,
    success: bool,
}
impl StartupProfile {
    fn begin(stage: &'static str) -> Self {
        let enabled = std::env::var_os("AOWW_STARTUP_PROFILE").is_some() || std::env::var_os("AOWW_ASSET_LOG").is_some();
        if enabled {
            eprintln!("AOWW_STARTUP_PROFILE {}", serde_json::json!({"stage":stage,"event":"begin"}));
        }
        Self { stage, started: enabled.then(Instant::now), success: false }
    }
    fn complete(&mut self) {
        self.success = true;
    }
}
impl Drop for StartupProfile {
    fn drop(&mut self) {
        if let Some(started) = self.started {
            eprintln!(
                "AOWW_STARTUP_PROFILE {}",
                serde_json::json!({"stage":self.stage,"event":"end","success":self.success,"elapsed_ms":started.elapsed().as_secs_f64()*1000.0})
            );
        }
    }
}

fn default_art_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe()
        && let Some(parent) = exe.parent()
    {
        for ancestor in parent.ancestors() {
            let art = ancestor.join("art");
            if art.join("icons.pdx").is_file() {
                return art;
            }
        }
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")).join("art")
}

const USAGE: &str = "\
aoww - grand strategy game engine

USAGE:
  aoww bench      [--days N] [--checkpoints 1,3] [--threads 1,8] [--war historical|chaos|none] [--div-scale F] [--repeat N] [--fork N]
                  [--air-scale N] [--navy-scale N]   (benchmark-only stress start, also for eval/snapshot: every starting
                  air wing / named ship and fleet repeated N times, pools to match, 1-100; not a game rule)
                  AOWW_RUNTIME_PROFILE=1 adds per-sample coarse runtime calls/ns (set before startup).
                  AOWW_THREAD_CPU_PROFILE=1 additionally needs AOWW_RUNTIME_PROFILE=1 and Windows; own-thread inclusive cycles only, no --fork or complete worker coverage.
  aoww cpu        [--threads ..] (1-8 simulation workers for all modes)
  aoww snapshot   [--days N] [--out FILE.png] [--mode political|naval|air|supply|terrain|resistance|compliance|resources|infrastructure|factions|radar] [--war ..] [--div-scale F]
                   [--save FILE.aoww] [--load FILE.aoww]
  aoww play       --automation [--country TAG] [--load FILE.aoww] (local JSON-lines desktop test mode)
  aoww ui         [--window NAME] [--lang simp_chinese|english|..] [--size 1920x1080] [--out FILE.png]
                   [--audit]   (writes the control inventory to --out instead of drawing)
                   [--art-audit] (all GUI definitions, CPU headless; JSON report to --out)
  UI art:        --art original|pack|placeholder --art-dir DIR (ui, play and shot)
  UI layout:     --ui original|own --ui-dir DIR (default own: interface/ and fonts/ from DIR, ui/ beside the executable)
  aoww defines    (the game constants read from common/defines, and which kept their defaults)
  aoww validate-pack [--game DIR | --pack NAME] [--gpu]   (check a content pack: manifest, required layout, script parse; exit 1 on errors; --gpu also requires the render files)
  aoww packs      (the content packs a name can select, in lookup order)
  aoww dlcs       (the DLC names merged into the data; has_dlc holds for each)
  aoww play       [--war ..] [--div-scale F] [--threads N] [--lang ..]   [--country TAG] [--load FILE.aoww]   (GPU, original art; F1-F10 map modes, Ctrl+S saves, Esc menu opens the settings)
  aoww shot-batch --script CASES.json --out MANIFEST.json [--load FILE.aoww] [--art-dir DIR] (GPU offscreen)
  aoww shot       [--at x,z,dist] [--days N] [--mode ..] [--size WxH] [--panel WINDOW] [--hour H] [--order FROM,TO (FROM 0: largest stack)] [--front TAG] [--out FILE.png]   (GPU, headless)
  aoww cli        [--country TAG] [--threads N] [--load FILE.aoww] [--script FILE] [--war ..] [--lang ..]   (the game as text commands; `help` inside lists them)
  aoww player     [--country TAG] [--load FILE.aoww] [--war ..] [--lang ..]   (player-only JSON stdio, no display required)
  aoww chronicle  [--days N] [--war historical|..] [--lang ..] [--load FILE] [--save FILE [--checkpoints 1,3]]
  aoww eval       [--days N] [--every N] [--war historical|chaos] [--threads T] [--baseline FILE] [--attack-ratio N] [--build-defences] [--old-ai TAG|*[:attack+production+naval+build],...] [--scenario poland|finland|china|west|east|pacific|all|long]   (AI scorecard of the major powers; save stdout to make a baseline)
  aoww view       [--war ..] [--div-scale F] [--threads N]
  Recording:     --record FILE.aowwrpl (play, player, view and cli) appends every applied input to a new file
  aoww replay     --script FILE.aowwrpl [--save FILE.aoww] [--threads N]   (replays a recording on the same data and checks
                   every state digest; JSON report on stdout, exit 1 at the first divergence; --save writes the world
                   at the end, or just before the divergent input)

Data: every command accepts --game DIR (a directory) or --pack NAME (a content pack looked up in
content/NAME beside the executable and its parents, then %LOCALAPPDATA%\\AgeOfWorldWars\\packs\\NAME, or in
AOWW_PACKS_DIR when that is set). Without a flag the order is AOWW_DATA_DIR, AOWW_PACK, the settings file's
`pack` (play only), then content/own beside the executable, then game-data in development builds.
The chosen directory and the rule that chose it are printed at the start of every run.
All commands accept --verify-data (or AOWW_VERIFY_DATA=1) for full content verification.
";

#[derive(Clone)]
struct Args {
    cmd: String,
    game: PathBuf,
    /// How `game` was chosen (None for `packs`, which mounts nothing).
    selection: Option<aoww_assets::pack_select::Selection>,
    /// `validate-pack --gpu`: a missing render file is an error, not a note.
    require_render: bool,
    days: u32,
    threads: Vec<usize>,
    war: WarMode,
    /// Whether `--war` was given (`play` defaults to the historical scenario).
    war_set: bool,
    /// Whether `--lang` was given (else the settings file's language applies).
    lang_set: bool,
    div_scale: f64,
    /// `--air-scale`/`--navy-scale N`: the benchmark-only starting-force multiplier.
    forces: aoww_core::sim::stress::ForceScale,
    out: PathBuf,
    mode: MapMode,
    repeat: u32,
    /// `bench --fork N`: measure the cost of branching the world N times.
    fork: u32,
    /// `eval --baseline FILE`: compare the scorecard with a saved one.
    baseline: Option<PathBuf>,
    /// `eval --every N`: days between checkpoints.
    every: u32,
    /// `eval --from-day N`: advance the world N days before a scenario's wars are declared.
    from_day: u32,
    /// `eval --attack-ratio N`: override `Defines::ai_attack_min_ratio` (per mille) for this run.
    attack_ratio: Option<i32>,
    /// `eval --old-ai TAG,TAG`: these countries run the AI without the rules added on 2026-10-01.
    old_ai: Vec<String>,
    /// `eval --build-defences`: enable the AI's extra construction (forts, infrastructure).
    build_defences: bool,
    /// `eval --scenario NAME|all`: limited wars instead of the plain scorecard.
    scenario: String,
    window: String,
    lang: String,
    size: (u32, u32),
    at: (f32, f32, f32),
    country: String,
    /// Whether --country was given (the GPU client then skips its menus).
    country_given: bool,
    /// `cli --script FILE`: commands read from a file instead of the terminal.
    script: Option<PathBuf>,
    panel: Option<String>,
    hour: f32,
    /// `shot`: order the player's divisions in one province to another (from, to).
    order: Option<(u32, u32)>,
    /// `shot`: put all the player's divisions on a front line against this tag.
    front: Option<String>,
    /// `snapshot`/`chronicle`: save the world to this file after simulating.
    save: Option<PathBuf>,
    /// Load the world from this file instead of starting a new game.
    load: Option<PathBuf>,
    /// `--record FILE`: append the command stream to a new replay recording.
    record: Option<PathBuf>,
    /// `ui`: write the control inventory to `--out` instead of drawing a window.
    audit: bool,
    art_audit: bool,
    art_mode: assets::art_mode::ArtMode,
    art_dir: PathBuf,
    ui_source: assets::ui_source::UiSource,
    ui_dir: PathBuf,
    automation: bool,
    verify_data: bool,
    checkpoints: Vec<u32>,
}

fn parse_launch(args: impl Iterator<Item = String>) -> Result<Option<Args>, String> {
    let mut args = args.peekable();
    match args.peek().map(String::as_str) {
        None => Err(USAGE.to_owned()),
        Some("-h" | "--help") => Ok(None),
        Some(_) => match parse_args_from(args) {
            Err(message) if message == USAGE => Ok(None),
            result => result.map(Some),
        },
    }
}

fn parse_args_from(it: impl Iterator<Item = String>) -> Result<Args, String> {
    parse_args_with(it, &aoww_assets::pack_select::select)
}

/// Parse like `aoww` does, but with the data chosen from this checkout alone. The real lookup starts at
/// the running executable, so a test binary in a build directory outside the checkout (`build-dir`,
/// `CARGO_TARGET_DIR`) would find no `content/own`, and `AOWW_DATA_DIR`/`AOWW_PACK` would change the
/// answer. Here the executable is placed in the checkout and the process environment is left out.
#[cfg(test)]
fn parse_checkout_args(it: impl Iterator<Item = String>) -> Result<Args, String> {
    let checkout = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let env = aoww_assets::pack_select::Environment { exe: Some(checkout.join("target").join("aoww")), ..Default::default() };
    let fallback = move || checkout.join("game-data");
    parse_args_with(it, &|request| aoww_assets::pack_select::select_with(request, &env, &fallback))
}

fn parse_args_with(
    mut it: impl Iterator<Item = String>,
    select: &dyn Fn(&aoww_assets::pack_select::Request) -> Result<aoww_assets::pack_select::Selection, String>,
) -> Result<Args, String> {
    let cmd = it.next().ok_or_else(|| USAGE.to_string())?;
    let mut a = Args {
        cmd,
        game: PathBuf::new(),
        selection: None,
        require_render: false,
        days: 0,
        threads: Vec::new(),
        war: WarMode::Historical,
        war_set: false,
        lang_set: false,
        div_scale: 1.0,
        forces: aoww_core::sim::stress::ForceScale::ONE,
        out: "snapshot.png".into(),
        mode: MapMode::Political,
        repeat: 1,
        fork: 0,
        baseline: None,
        every: 90,
        from_day: 0,
        attack_ratio: None,
        old_ai: Vec::new(),
        build_defences: false,
        scenario: String::new(),
        window: String::new(),
        lang: "simp_chinese".into(),
        size: (1920, 1080),
        at: (2900.0, 520.0, 700.0),
        country: "GER".into(),
        country_given: false,
        script: None,
        panel: None,
        hour: 12.0,
        order: None,
        front: None,
        save: None,
        load: None,
        record: None,
        audit: false,
        art_audit: false,
        art_mode: assets::art_mode::ArtMode::Original,
        art_dir: default_art_dir(),
        ui_source: assets::ui_source::UiSource::Own,
        ui_dir: assets::ui_source::default_ui_dir(),
        automation: false,
        verify_data: false,
        checkpoints: Vec::new(),
    };
    let (mut game_flag, mut pack_flag) = (None, None);
    while let Some(flag) = it.next() {
        let mut val = || it.next().ok_or_else(|| format!("{flag} needs a value"));
        match flag.as_str() {
            "--game" => game_flag = Some(PathBuf::from(val()?)),
            "--pack" => pack_flag = Some(val()?),
            "--gpu" => a.require_render = true,
            "--days" => a.days = val()?.parse().map_err(|e| format!("--days: {e}"))?,
            "--threads" => {
                a.threads = val()?.split(',').map(|s| s.trim().parse().map_err(|e| format!("--threads: {e}"))).collect::<Result<_, _>>()?
            }
            "--war" => {
                a.war_set = true;
                a.war = match val()?.as_str() {
                    "historical" => WarMode::Historical,
                    "chaos" => WarMode::Chaos,
                    "none" => WarMode::None,
                    other => return Err(format!("unknown war mode {other}")),
                }
            }
            "--window" => a.window = val()?,
            "--automation" => a.automation = true,
            "--verify-data" => a.verify_data = true,
            "--checkpoints" => {
                a.checkpoints = val()?
                    .split(',')
                    .map(|v| v.trim().parse::<u32>().map_err(|e| format!("--checkpoints: {e}")))
                    .collect::<Result<_, _>>()?;
                a.checkpoints.sort_unstable();
                a.checkpoints.dedup();
                if a.checkpoints.contains(&0) {
                    return Err("--checkpoints days must be positive".into());
                }
            }
            "--audit" => a.audit = true,
            "--art-audit" => a.art_audit = true,
            "--art" => a.art_mode = assets::art_mode::ArtMode::parse(&val()?)?,
            "--art-dir" => a.art_dir = val()?.into(),
            "--ui" => a.ui_source = assets::ui_source::UiSource::parse(&val()?)?,
            "--ui-dir" => a.ui_dir = val()?.into(),
            "--lang" => {
                a.lang = val()?;
                a.lang_set = true;
            }
            "--panel" => a.panel = Some(val()?),
            "--hour" => a.hour = val()?.parse().map_err(|e| format!("--hour: {e}"))?,
            "--front" => a.front = Some(val()?.to_ascii_uppercase()),
            "--save" => a.save = Some(val()?.into()),
            "--load" => a.load = Some(val()?.into()),
            "--record" => a.record = Some(val()?.into()),
            "--order" => {
                let v = val()?;
                let (from, to) = v.split_once(',').ok_or("--order expects FROM,TO province ids")?;
                a.order = Some((
                    from.trim().parse().map_err(|e| format!("--order: {e}"))?,
                    to.trim().parse().map_err(|e| format!("--order: {e}"))?,
                ));
            }
            "--script" => a.script = Some(val()?.into()),
            "--country" => {
                a.country = val()?.to_ascii_uppercase();
                a.country_given = true;
            }
            "--at" => {
                let v: Vec<f32> =
                    val()?.split(',').map(|s| s.trim().parse().map_err(|e| format!("--at: {e}"))).collect::<Result<_, _>>()?;
                let &[x, z, distance] = v.as_slice() else {
                    return Err("--at expects x,z,distance".into());
                };
                a.at = (x, z, distance);
            }
            "--size" => {
                let v = val()?;
                let (w, h) = v.split_once('x').ok_or("--size expects WxH")?;
                a.size = (w.parse().map_err(|e| format!("--size: {e}"))?, h.parse().map_err(|e| format!("--size: {e}"))?);
            }
            "--repeat" => a.repeat = val()?.parse().map_err(|e| format!("--repeat: {e}"))?,
            "--fork" => a.fork = val()?.parse().map_err(|e| format!("--fork: {e}"))?,
            "--baseline" => a.baseline = Some(val()?.into()),
            "--every" => a.every = val()?.parse().map_err(|e| format!("--every: {e}"))?,
            "--from-day" => a.from_day = val()?.parse().map_err(|e| format!("--from-day: {e}"))?,
            "--attack-ratio" => a.attack_ratio = Some(val()?.parse().map_err(|e| format!("--attack-ratio: {e}"))?),
            "--old-ai" => a.old_ai = val()?.split(',').filter(|t| !t.is_empty()).map(str::to_owned).collect(),
            "--build-defences" => a.build_defences = true,
            "--scenario" => a.scenario = val()?,
            "--div-scale" => a.div_scale = val()?.parse().map_err(|e| format!("--div-scale: {e}"))?,
            "--air-scale" => a.forces.air = parse_force_scale("--air-scale", &val()?)?,
            "--navy-scale" => a.forces.navy = parse_force_scale("--navy-scale", &val()?)?,
            "--out" => a.out = val()?.into(),
            "--mode" => {
                a.mode = match val()?.as_str() {
                    "political" => MapMode::Political,
                    "naval" => MapMode::Naval,
                    "air" => MapMode::Air,
                    "supply" => MapMode::Supply,
                    "terrain" => MapMode::Terrain,
                    "resistance" => MapMode::Resistance,
                    "compliance" => MapMode::Compliance,
                    "resources" => MapMode::Resources,
                    "infrastructure" => MapMode::Infrastructure,
                    "factions" => MapMode::Factions,
                    "radar" => MapMode::Radar,
                    other => return Err(format!("unknown map mode {other}")),
                }
            }
            "-h" | "--help" => return Err(USAGE.to_string()),
            other => return Err(format!("unknown argument {other}\n\n{USAGE}")),
        }
    }
    // Without --war, play the open-ended scenario where the country AI decides the wars.
    if (a.cmd == "play" || a.cmd == "chronicle" || a.cmd == "cli" || a.cmd == "player" || (a.cmd == "eval" && !a.scenario.is_empty()))
        && !a.war_set
    {
        a.war = WarMode::Historical;
    }
    if a.threads.iter().any(|n| !(1..=MAX_SIM_THREADS).contains(n)) || (!matches!(a.cmd.as_str(), "bench" | "cpu") && a.threads.len() > 1) {
        return Err("--threads requires 1 to 8; only bench and cpu accept a list".into());
    }
    if a.audit && a.art_audit {
        return Err("--audit and --art-audit are separate reports; choose one".into());
    }
    if a.art_audit && a.cmd != "ui" {
        return Err("--art-audit requires the ui command".into());
    }
    if !a.checkpoints.is_empty()
        && (match a.cmd.as_str() {
            "bench" => a.fork > 0,
            "chronicle" => a.save.is_none() || a.days == 0,
            _ => true,
        } || a.checkpoints.last().copied().unwrap_or(0) > if a.days == 0 { 180 } else { a.days })
    {
        return Err("--checkpoints requires bench without --fork or chronicle with --days and --save, within --days".into());
    }
    if !a.forces.is_one() && (!matches!(a.cmd.as_str(), "bench" | "eval" | "snapshot") || a.load.is_some()) {
        return Err("--air-scale/--navy-scale are benchmark-only: use them with bench, eval or snapshot and no --load".into());
    }
    if a.record.is_some() && !matches!(a.cmd.as_str(), "play" | "player" | "view" | "cli") {
        return Err("--record works with play, player, view and cli".into());
    }
    if a.cmd == "replay" && (a.script.is_none() || a.load.is_some()) {
        return Err("replay needs --script FILE (a --record recording) and starts from its own snapshots, without --load".into());
    }
    if a.require_render && a.cmd != "validate-pack" {
        return Err("--gpu belongs to validate-pack".into());
    }
    if a.cmd != "packs" {
        let request = aoww_assets::pack_select::Request { game: game_flag, pack: pack_flag, settings_pack: settings_pack(&a.cmd) };
        let selection = select(&request)?;
        a.game = selection.dir.clone();
        a.selection = Some(selection);
    }
    Ok(a)
}

/// The settings file's `pack` key. Only `play` reads it, so a settings file never changes what a
/// headless run (bench, eval, validation) mounts.
#[cfg(feature = "gui")]
fn settings_pack(cmd: &str) -> Option<String> {
    if cmd == "play" { gpu::config::Config::load(&gpu::config::settings_path()).pack } else { None }
}

#[cfg(not(feature = "gui"))]
fn settings_pack(_cmd: &str) -> Option<String> {
    None
}

/// `--air-scale`/`--navy-scale N`: the benchmark-only starting-force multiplier, 1 to `ForceScale::MAX`.
fn parse_force_scale(flag: &str, value: &str) -> Result<u32, String> {
    let max = aoww_core::sim::stress::ForceScale::MAX;
    match value.parse::<u32>() {
        Ok(n) if (1..=max).contains(&n) => Ok(n),
        Ok(_) => Err(format!("{flag} must be between 1 and {max}")),
        Err(e) => Err(format!("{flag}: {e}")),
    }
}

pub fn run() {
    // Before any world exists, so the first day can already distribute modifier reads.
    aoww_core::script::init_audit_policy();
    if let Err(error) = aoww_core::install_ai(&aoww_sim_ai::RUNTIME) {
        eprintln!("{error}");
        std::process::exit(1);
    }
    let mut args = match parse_launch(std::env::args().skip(1)) {
        Ok(Some(a)) => a,
        Ok(None) => {
            println!("{USAGE}");
            return;
        }
        Err(msg) => {
            eprintln!("{msg}");
            std::process::exit(2);
        }
    };
    if args.cmd != "cpu"
        && let Err(error) = cpu::configure_background_workers(args.threads.iter().copied().max())
    {
        eprintln!("{error}");
        std::process::exit(1);
    }
    if let Some(selection) = &args.selection {
        eprintln!("{}", selection.line());
    }
    if args.cmd == "bench"
        && let Err(error) = configured_thread_cpu_profile(&args)
    {
        eprintln!("error: {error}");
        std::process::exit(1);
    }
    // Before the shot-batch early return: its windows come from the selected layout root, and without a
    // selection the default is the original layout, which an own pack does not have.
    assets::ui_source::select(args.ui_source, args.ui_dir.clone());
    #[cfg(feature = "gui")]
    if args.cmd == "shot-batch" {
        if let Err(error) = headless_batch::run(&args) {
            eprintln!("error: {error}");
            std::process::exit(1);
        }
        return;
    }
    let progress = StartupProgress::new();
    if args.cmd != "play"
        && let Err(error) = configure_mount(&args, &progress)
    {
        eprintln!("error: {error}");
        std::process::exit(1);
    }
    if matches!(
        args.cmd.as_str(),
        "bench"
            | "eval"
            | "snapshot"
            | "view"
            | "cli"
            | "player"
            | "replay"
            | "shot"
            | "shot-batch"
            | "chronicle"
            | "ui"
            | "defines"
            | "focus"
    ) && let Err(error) = mount_game(&mut args, &progress)
    {
        eprintln!("error: {error}");
        std::process::exit(1);
    }
    progress.finish();
    let result = match args.cmd.as_str() {
        #[cfg(not(feature = "gui"))]
        "play" | "shot" | "shot-batch" | "view" | "ui" => Err("This command requires the gui feature".into()),
        "bench" => bench(&args),
        "eval" => eval_cmd(&args),
        "snapshot" => snapshot(&args),
        #[cfg(feature = "gui")]
        "view" => view(&args),
        #[cfg(feature = "gui")]
        "play" => play(&args),
        "cli" => cli_cmd(&args),
        "player" => player_cmd(&args),
        "replay" => replay_cmd(&args),
        #[cfg(feature = "gui")]
        "shot" => shot(&args),
        #[cfg(feature = "gui")]
        "shot-batch" => headless_batch::run(&args),
        "chronicle" => chronicle(&args),
        "cpu" => cpu_ceiling(&args),
        #[cfg(feature = "gui")]
        "ui" => ui_preview(&args),
        "defines" => defines_dump(&args),
        "dlcs" => dlcs_dump(&args),
        "validate-pack" => validate_pack(&args),
        "packs" => packs_list(),
        "focus" => focus_dump(&args),
        _ => Err(USAGE.to_string()),
    };
    script::print_script_audit();
    if let Err(e) = result {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn configure_mount(args: &Args, progress: &StartupProgress) -> Result<(), String> {
    let cancelled = Some(progress.cancellation_token());
    let progress = progress.clone();
    data_mount::configure_mount(data_mount::MountOptions {
        verify_data: args.verify_data || std::env::var("AOWW_VERIFY_DATA").as_deref() == Ok("1"),
        progress: Some(Arc::new(move |event: data_mount::MountProgress| {
            // Overall mount begin/end is timed by mount_game; nested callback
            // stages are individual counters, never an invented overall ratio.
            match event.stage {
                "mount" => {}
                "copy_bytes" => progress.copy_bytes(event.completed, event.total),
                _ => progress.update(event.stage, event.completed, event.total),
            }
        })),
        cancelled,
    })
}

fn mount_game(args: &mut Args, progress: &StartupProgress) -> Result<(), String> {
    let mut profile = StartupProfile::begin("mount");
    let started = Instant::now();
    eprintln!("loading mount: begin");
    progress.check_cancel()?;
    let result = data_mount::mount(&args.game);
    match result {
        Ok(mounted) => {
            args.game = mounted.root.clone();
            profile.complete();
            eprintln!("loading mount: end {:.0} ms", started.elapsed().as_secs_f64() * 1000.0);
        }
        Err(error) => {
            eprintln!("loading mount: failed after {:.0} ms: {error}", started.elapsed().as_secs_f64() * 1000.0);
            return Err(error);
        }
    }
    progress.finish();
    progress.check_cancel()
}

fn all_threads() -> usize {
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(8)
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

// ---------------------------------------------------------------- cpu

// ---------------------------------------------------------------- ui

// ---------------------------------------------------------------- parse-all

// ---------------------------------------------------------------- loading

fn load_world(args: &Args) -> Result<World, String> {
    load_world_and_data(args).map(|(w, _)| w)
}

fn load_world_and_data(args: &Args) -> Result<(World, game_data::GameData), String> {
    load_world_and_data_progress(args, &StartupProgress::new())
}

fn load_world_and_data_progress(args: &Args, progress: &StartupProgress) -> Result<(World, game_data::GameData), String> {
    progress.check_cancel()?;
    let mut profile = StartupProfile::begin("world");
    println!("game data: {}", data_mount::source_root(&args.game).display());
    progress.stage("map-and-game-data");
    let game_dir = &args.game;
    let ((map_res, t_map), (data_res, t_data)) = rayon::join(
        || {
            let started = Instant::now();
            (map::load(game_dir), started.elapsed())
        },
        || {
            let started = Instant::now();
            (game_data::load(game_dir), started.elapsed())
        },
    );
    let map = Arc::new(map_res?);
    let data = data_res?;
    progress.check_cancel()?;
    progress.finish();
    progress.stage("world-initialization");
    let mut world = aoww_core::sim::new_world_with_forces(map.clone(), &data, args.war, args.div_scale, args.forces);
    progress.check_cancel()?;
    if args.build_defences {
        aoww_core::sim::set_ai_build_defences(&mut world, true);
    }
    if let Some(ratio) = args.attack_ratio {
        aoww_core::sim::set_ai_attack_ratio(&mut world, ratio);
    }
    let mut world = match &args.load {
        Some(path) => {
            let t = Instant::now();
            let mut world = world;
            aoww_core::sim::save_state::load_from(&mut world, path)?;
            println!("loaded {} in {:.0} ms, day {}", path.display(), ms(t.elapsed()), world.day);
            world
        }
        None => world,
    };
    if !args.old_ai.is_empty() {
        // TAG, or TAG:rule+rule with rules from attack, production, naval, build (default: all of them).
        let mut spec = Vec::new();
        for item in &args.old_ai {
            let (tag, rules) = item.split_once(':').unwrap_or((item.as_str(), "all"));
            let mut bits = 0u8;
            for r in rules.split('+') {
                bits |= sim::ai_rules::parse(r).ok_or(format!("--old-ai: unknown rule {r} (attack, production, naval, build, all)"))?;
            }
            if tag == "*" {
                spec.extend((0..aoww_types::cast::to_u16(world.st.n_countries)).map(|c| (c, bits)));
            } else {
                let c = data.tag(tag).ok_or(format!("--old-ai: no country {tag}"))?;
                spec.push((c, bits));
            }
        }
        aoww_core::sim::set_ai_legacy_rules(&mut world, &spec);
        println!("AI evaluation overrides for {:?}", args.old_ai);
    }
    let n_land = (0..map.num_provinces()).filter(|&p| world.st.is_land(p)).count();
    println!(
        "loaded map {}x{}, {} provinces ({} land), {} adjacency edges in {:.0} ms",
        map.width,
        map.height,
        map.num_provinces(),
        n_land,
        map.adj.len() / 2,
        ms(t_map)
    );
    println!(
        "loaded {} countries, {} states in {:.0} ms; {} starting divisions, war mode {:?}",
        data.countries.len(),
        data.states.len(),
        ms(t_data),
        world.divisions.len(),
        args.war
    );
    // Fire on_startup hooks (canals, AI strategies, etc.) – placed here so
    // unit-tests that construct a World directly are unaffected.
    if args.load.is_none() {
        aoww_core::sim::world_decisions::fire_on_action(&mut world, "on_startup", 0, sim::NONE);
    }
    profile.complete();
    progress.finish();
    Ok((world, data))
}

// ---------------------------------------------------------------- eval

// ---------------------------------------------------------------- bench

// ---------------------------------------------------------------- snapshot / view

/// Simulation threads for interactive front ends: leave four logical CPUs for
/// rendering and the OS, and never more than `MAX_SIM_THREADS`. Explicit --threads wins.
fn sim_threads(args: &Args) -> usize {
    args.threads.first().copied().unwrap_or_else(|| {
        let logical = all_threads();
        logical.saturating_sub(4).clamp(1, MAX_SIM_THREADS)
    })
}

fn select_player_country(args: &Args, world: &World, data: &game_data::GameData) -> Result<u16, String> {
    if args.country_given {
        return data.tag(&args.country).ok_or_else(|| format!("unknown country tag {}", args.country));
    }
    let alive = |id: &u16| world.alive.get(usize::from(*id)) == Some(&true);
    world
        .session
        .human_country
        .filter(alive)
        .or_else(|| {
            crate::query::presentation::load_bookmarks(&args.game)
                .into_iter()
                .filter_map(|bookmark| data.tag(&bookmark.default_country))
                .find(alive)
        })
        .or_else(|| {
            data.countries
                .iter()
                .filter_map(|country| Some((country.tag.as_str(), data.tag(&country.tag).filter(alive)?)))
                .min_by_key(|&(tag, _)| tag)
                .map(|(_, id)| id)
        })
        .ok_or_else(|| "no playable country in the selected world".into())
}

fn advance_one_day(world: &mut World) -> Result<PhaseTimes, String> {
    let day = world.day;
    // Batch callers return immediately and discard this private run on error.
    use aoww_core::sim::world_day::{checksum, try_step_day_in_transaction, try_step_day_observed_in_transaction};
    fn selected(days: &std::sync::OnceLock<Vec<u32>>, key: &str, day: u32) -> bool {
        days.get_or_init(|| std::env::var(key).unwrap_or_default().split(',').filter_map(|s| s.trim().parse().ok()).collect())
            .contains(&day)
    }
    static TRACE: std::sync::OnceLock<Vec<u32>> = std::sync::OnceLock::new();
    static MARKET: std::sync::OnceLock<Vec<u32>> = std::sync::OnceLock::new();
    let next = day.saturating_add(1);
    let trace = selected(&TRACE, "AOWW_TRACE_DAYS", next);
    let market = selected(&MARKET, "AOWW_MARKET_DAYS", next);
    if trace || market {
        try_step_day_observed_in_transaction(
            world,
            &mut |name, w| {
                if trace {
                    eprintln!("DAY_PHASE,{next},{name},{:016x}", checksum(w));
                }
            },
            &mut |settled, accounts| {
                if market {
                    market_report::emit(next, settled, accounts)
                }
            },
        )
    } else {
        try_step_day_in_transaction(world)
    }
    .map_err(|error| format!("day {day} did not complete: {error}"))
}

/// `aoww cli`: the player JSON protocol as one command per line (see `cli.rs`).
fn cli_cmd(args: &Args) -> Result<(), String> {
    let (world, data) = load_world_and_data(args)?;
    let player = select_player_country(args, &world, &data)?;
    let lang = if args.lang_set { args.lang.clone() } else { "english".into() };
    let recorder = recorder(args)?;
    // The world before the shell takes control: replay loads each snapshot onto the same data.
    let base = recorder.as_ref().map(|_| world.clone());
    let pool = cpu::pool(sim_threads(args))?;
    let cli = pool.install(|| {
        let mut cli = cli::Cli::new(world, player, &lang, &args.game)?;
        if let (Some(recorder), Some(base)) = (recorder, base) {
            cli.record(recorder, base)?;
        }
        Ok::<_, String>(cli)
    })?;
    cli::run(cli, &pool, args.script.as_deref())
}

fn player_cmd(args: &Args) -> Result<(), String> {
    automation::enable();
    let (mut world, data) = load_world_and_data(args)?;
    let owner = select_player_country(args, &world, &data)?;
    aoww_core::sim::world_day::set_peace_conference(&mut world, true);
    let sim = runner::SimRunner::start_with_recorder(world, cpu::pool(sim_threads(args))?, recorder(args)?);
    player::run(sim, owner, assets::loc::Loc::load(&args.game, &args.lang))
}

/// The `--record` file, created before the game starts so a bad path fails at once.
fn recorder(args: &Args) -> Result<Option<replay::Recorder>, String> {
    let Some(path) = &args.record else { return Ok(None) };
    let recorder = replay::Recorder::create(path)?;
    eprintln!("recording commands to {}", recorder.path().display());
    Ok(Some(recorder))
}

/// `aoww replay`: replays a recording on a world built from the same game data.
fn replay_cmd(args: &Args) -> Result<(), String> {
    // Startup lines go to stderr so stdout holds only the JSON report.
    automation::enable();
    let path = args.script.as_deref().ok_or("replay needs --script FILE")?;
    let file = replay::read(path)?;
    let (base, _data) = load_world_and_data(args)?;
    let pool = cpu::pool(sim_threads(args))?;
    let (report, world) = pool.install(|| replay::replay(&base, &file));
    std::println!("{}", serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?);
    if let (Some(out), Some(world)) = (&args.save, &world) {
        aoww_core::sim::save_state::save_to(world, out).map_err(|e| e.to_string())?;
        eprintln!("saved day {} to {}", world.day, out.display());
    }
    match &report.divergence {
        None if report.verified => Ok(()),
        None => Err("the recording holds nothing to replay".into()),
        Some(d) => Err(format!("replay diverged in segment {} at input {:?} on day {}: {}", d.segment, d.step, d.day, d.reason)),
    }
}

#[cfg(feature = "gui")]
fn play(args: &Args) -> Result<(), String> {
    if args.automation {
        automation::enable();
    }
    // A folder without the map cannot load; refuse before opening a window that would only
    // show the failure and wait for someone to close it.
    if !args.game.join("map").join("definition.csv").is_file() {
        return Err(format!("no game data at {}: map/definition.csv is missing", args.game.display()));
    }
    let mut args = args.clone();
    gpu::loading::run(move |progress| {
        configure_mount(&args, &progress)?;
        mount_game(&mut args, &progress)?;
        let (mut world, data) = load_world_and_data_progress(&args, &progress)?;
        aoww_core::sim::world_day::set_peace_conference(&mut world, true);
        let player = select_player_country(&args, &world, &data)?;
        let sim = runner::SimRunner::start_with_recorder(world.clone(), cpu::pool(sim_threads(&args))?, recorder(&args)?);
        // An explicit --country skips the menus and plays that country.
        let config = gpu::config::Config::load(&gpu::config::settings_path());
        let language = if args.lang_set { args.lang.clone() } else { config.language.clone() };
        Ok(gpu::Setup {
            game_dir: args.game.clone(),
            language,
            config,
            world,
            data,
            sim,
            player,
            menu: !args.country_given,
            automation: args.automation,
            art_mode: args.art_mode,
            art_dir: args.art_dir.clone(),
        })
    })
}

#[cfg(feature = "gui")]
#[path = "headless_batch.rs"]
mod headless_batch;

#[cfg(feature = "gui")]
fn shot(args: &Args) -> Result<(), String> {
    let (mut world, data) = load_world_and_data(args)?;
    for _ in 0..args.days {
        advance_one_day(&mut world)?;
    }
    let player = select_player_country(args, &world, &data)?;
    if let Some((from, to)) = args.order {
        // FROM 0: the player's province with the most divisions.
        let from = if from != 0 {
            from
        } else {
            let mut count: std::collections::HashMap<u32, usize> = std::collections::HashMap::new();
            for d in world.divisions.iter().filter(|d| d.owner == player) {
                *count.entry(d.loc).or_default() += 1;
            }
            count.into_iter().max_by_key(|&(p, n)| (n, std::cmp::Reverse(p))).map_or(0, |(p, _)| p)
        };
        // As a right click would: the player's divisions there, ordered on, one day on.
        let ids: Vec<u32> = world.divisions.iter().filter(|d| d.owner == player && d.loc == from).map(|d| d.id).collect();
        println!("ordering {} divisions from province {from} to {to}", ids.len());
        let outcome = aoww_core::sim::world_commands::apply_commands_atomic(
            &mut world,
            &[sim::Command::Army(crate::sim::ArmyCommand::Move { owner: CountryId(player), divisions: ids, target: to })],
        );
        if let Some((_, error)) = outcome.rejected.into_iter().next() {
            return Err(error.into());
        }
        advance_one_day(&mut world)?;
    }
    if let Some(tag) = &args.front {
        let enemy = data.tag(tag).ok_or_else(|| format!("unknown country tag {tag}"))?;
        let ids: Vec<u32> = world.divisions.iter().filter(|d| d.owner == player).map(|d| d.id).collect();
        println!("front line against {tag} with {} divisions", ids.len());
        let outcome = aoww_core::sim::world_commands::apply_commands_atomic(
            &mut world,
            &[sim::Command::Army(crate::sim::ArmyCommand::Front { owner: CountryId(player), divisions: ids, enemy: CountryId(enemy) })],
        );
        if let Some((_, error)) = outcome.rejected.into_iter().next() {
            return Err(error.into());
        }
        for _ in 0..3 {
            advance_one_day(&mut world)?;
        }
    }
    let shot = gpu::Shot {
        at: args.at,
        size: args.size,
        mode: args.mode,
        out: args.out.clone(),
        panel: args.panel.clone(),
        hour: args.hour,
        animation_time: None,
        art_mode: args.art_mode,
        art_dir: args.art_dir.clone(),
    };
    gpu::screenshot(&args.game, &args.lang, &world, &data, player, &shot)
}

#[cfg(feature = "gui")]
fn view(args: &Args) -> Result<(), String> {
    use minifb::{Key, KeyRepeat, MouseButton, MouseMode, Window, WindowOptions};

    // Separate pools: the simulation holds its pool for the whole day,
    // so the renderer gets its own threads instead of queueing behind it.
    let threads = sim_threads(args);
    let render_pool = cpu::pool(2)?;
    let world = load_world(args)?;
    let st = world.st.clone();
    let sim = runner::SimRunner::start_with_recorder(world, cpu::pool(threads)?, recorder(args)?);

    let (mut w, mut h) = (1600usize, 900usize);
    let mut window =
        Window::new("Age of World Wars", w, h, WindowOptions { resize: true, ..WindowOptions::default() }).map_err(|e| e.to_string())?;
    window.set_target_fps(60);
    let mut buf = vec![0u32; w * h];
    let mut cam = Camera { x: 2400.0, y: 250.0, zoom: 1.0 };
    let mut mode = MapMode::Political;
    let mut drag: Option<(f32, f32)> = None;
    let mut seen_version = u64::MAX;
    let mut snap: Arc<Snapshot> = Default::default();
    let mut colors = Vec::new();
    let mut hud = String::new();
    let mut last_title = Instant::now() - Duration::from_secs(1);
    let mut render_ms = 0.0;

    while window.is_open() && !window.is_key_down(Key::Escape) {
        let (nw, nh) = window.get_size();
        if (nw, nh) != (w, h) && nw > 0 && nh > 0 {
            (w, h) = (nw, nh);
            buf.resize(w * h, 0);
        }
        for k in window.get_keys_pressed(KeyRepeat::No) {
            match k {
                Key::Space => sim.toggle_pause(),
                Key::M => {
                    mode = mode.next();
                    seen_version = u64::MAX;
                }
                Key::Equal | Key::NumPadPlus => sim.change_speed(1),
                Key::Minus | Key::NumPadMinus => sim.change_speed(-1),
                _ => {}
            }
        }
        let pan = 12.0 / cam.zoom;
        if window.is_key_down(Key::Left) || window.is_key_down(Key::A) {
            cam.x -= pan;
        }
        if window.is_key_down(Key::Right) || window.is_key_down(Key::D) {
            cam.x += pan;
        }
        if window.is_key_down(Key::Up) || window.is_key_down(Key::W) {
            cam.y -= pan;
        }
        if window.is_key_down(Key::Down) || window.is_key_down(Key::S) {
            cam.y += pan;
        }
        if let Some((mx, my)) = window.get_mouse_pos(MouseMode::Pass) {
            if window.get_mouse_down(MouseButton::Left) {
                if let Some((px, py)) = drag {
                    cam.x -= (mx - px) as f64 / cam.zoom;
                    cam.y -= (my - py) as f64 / cam.zoom;
                }
                drag = Some((mx, my));
            } else {
                drag = None;
            }
            if let Some((_, wy)) = window.get_scroll_wheel()
                && wy != 0.0
            {
                let before = (cam.x + mx as f64 / cam.zoom, cam.y + my as f64 / cam.zoom);
                let factor = if wy > 0.0 { 1.15 } else { 1.0 / 1.15 };
                cam.zoom = (cam.zoom * factor).clamp(0.2, 12.0);
                cam.x = before.0 - mx as f64 / cam.zoom;
                cam.y = before.1 - my as f64 / cam.zoom;
            }
        }
        cam.x = cam.x.rem_euclid(st.map.width as f64);

        {
            let p = sim.published.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if p.version != seen_version {
                seen_version = p.version;
                snap = p.snap.clone();
                colors = render::province_colors(&st, &snap, mode);
                let (y, m, d) = p.date;
                let t = p.last_day;
                hud = format!(
                    "{y}.{m:02}.{d:02} | {} div | day {:.1} ms (prod {:.1} supply {:.1} hourly {:.1} ai {:.1})",
                    p.divisions,
                    ms(t.total()),
                    ms(t.production),
                    ms(t.supply),
                    ms(t.hourly),
                    ms(t.ai)
                );
            }
        }
        let t = Instant::now();
        render_pool.install(|| render::render(&st, &snap, &colors, cam, &mut buf, w, h));
        render_ms = render_ms * 0.9 + ms(t.elapsed()) * 0.1;
        if last_title.elapsed() > Duration::from_millis(250) {
            last_title = Instant::now();
            let state = if sim.paused.load(Ordering::Relaxed) {
                "PAUSED".to_string()
            } else {
                format!("speed {}", sim.speed.load(Ordering::Relaxed))
            };
            window.set_title(&format!(
                "Age of World Wars | {state} | {hud} | render {render_ms:.1} ms | {threads} threads | map {} | Space pause, +/- speed, M map mode, drag/WASD pan, wheel zoom",
                mode.name()
            ));
        }
        window.update_with_buffer(&buf, w, h).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "entry_unit_tests.rs"]
mod argument_tests;
