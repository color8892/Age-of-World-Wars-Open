//! Developer-only subcommands: benchmarks, data dumps, and previews.
//! The player-facing entry points stay in `entry.rs`.
use crate::sim::CountryId;

use super::*;

/// Scalar maps the renderer reads; each must have as many pixels as the province raster.
const RENDER_SCALARS: [&str; 3] = ["map/heightmap.bmp", "map/terrain.bmp", "map/rivers.bmp"];
/// Colour and normal maps the renderer needs (any of `.dds`, `.tga`, `.png`, like the image loader).
const RENDER_IMAGES: [&str; 7] = [
    "map/terrain/colormap_rgb_cityemissivemask_a.dds",
    "map/terrain/colormap_water_0.dds",
    "map/terrain/atlas0.dds",
    "map/terrain/atlas_normal0.dds",
    "map/terrain/lean1.dds",
    "map/terrain/fow_noise_0.dds",
    "map/terrain/citylights_rgb_snowmask_a_0.dds",
];

/// Width and height from a BMP header, without reading the pixels.
fn bmp_size(path: &std::path::Path) -> Option<(u32, u32)> {
    use std::io::Read;
    let mut head = [0u8; 26];
    std::fs::File::open(path).ok()?.read_exact(&mut head).ok()?;
    if &head[..2] != b"BM" {
        return None;
    }
    let width = i32::from_le_bytes(head[18..22].try_into().ok()?);
    let height = i32::from_le_bytes(head[22..26].try_into().ok()?);
    Some((width.unsigned_abs(), height.unsigned_abs()))
}

/// What would stop `play` or `shot` from opening a window on this pack: missing render files and
/// scalar maps whose size differs from the province raster. A pack with problems still simulates.
pub(super) fn render_problems(root: &std::path::Path) -> Vec<String> {
    let mut problems = Vec::new();
    let pixels = |size: Option<(u32, u32)>| size.map(|(w, h)| u64::from(w) * u64::from(h));
    let province = pixels(bmp_size(&root.join("map/provinces.bmp")));
    for rel in RENDER_SCALARS.iter().copied().chain(["map/world_normal.bmp"]) {
        let path = root.join(rel);
        if !path.is_file() {
            problems.push(format!("missing {rel}"));
        } else if RENDER_SCALARS.contains(&rel) && province.is_some() && pixels(bmp_size(&path)) != province {
            problems.push(format!("{rel} does not have as many pixels as map/provinces.bmp"));
        }
    }
    for rel in RENDER_IMAGES {
        let base = root.join(rel);
        if ![base.clone(), base.with_extension("tga"), base.with_extension("png")].iter().any(|p| p.is_file()) {
            problems.push(format!("missing {rel} (or a .tga/.png of the same name)"));
        }
    }
    problems
}

/// Every content pack a name can select, in lookup order.
pub(super) fn packs_list() -> Result<(), String> {
    let env = aoww_assets::pack_select::Environment::current();
    match aoww_assets::pack_select::packs_dir(&env) {
        Some(dir) => println!("per-user pack directory: {}", dir.display()),
        None => println!("per-user pack directory: none (LOCALAPPDATA and AOWW_PACKS_DIR are unset)"),
    }
    let listing = aoww_assets::pack_select::list_packs(&env);
    if listing.is_empty() {
        println!("no content packs found");
    }
    for pack in &listing {
        let kind = match &pack.manifest {
            Ok(m) if m.source == aoww_core::pack::Source::Own => "own",
            Ok(_) => "original",
            Err(_) => "unreadable",
        };
        let note = if pack.shadowed { "  (shadowed: a name reaches the earlier one)" } else { "" };
        println!("{:<24} {kind:<10} {}{note}", pack.name, pack.dir.display());
    }
    Ok(())
}

/// Structural check of a content pack; it never mounts or loads the world.
pub(super) fn validate_pack(args: &Args) -> Result<(), String> {
    let mut report = aoww_core::pack::validate(&args.game);
    if let Err(error) = aoww_core::start_tables::StartTables::load(&args.game) {
        report.errors.push(error);
    }
    let manifest = &report.manifest;
    println!(
        "pack `{}` ({}; {}; format {}) at {}",
        manifest.name,
        if manifest.source == aoww_core::pack::Source::Own { "own" } else { "original" },
        if manifest.declared { "manifest" } else { "no manifest, implied" },
        manifest.pack_format,
        args.game.display()
    );
    println!("script files parsed: {}; parser warnings: {}", report.files_parsed, report.parse_warnings);
    for error in &report.errors {
        println!("error: {error}");
    }
    let render = render_problems(&args.game);
    if render.is_empty() {
        println!("render files: complete");
    } else {
        let label = if args.require_render { "error" } else { "note" };
        println!("render files: {} problem(s); play and shot need them, headless commands do not", render.len());
        for problem in &render {
            println!("{label}: {problem}");
        }
    }
    let failures = report.errors.len() + if args.require_render { render.len() } else { 0 };
    if failures == 0 { Ok(()) } else { Err(format!("{failures} pack error(s)")) }
}

pub(super) fn dlcs_dump(args: &Args) -> Result<(), String> {
    let packs = data_mount::inventory(&args.game)?;
    println!("built-in DLCs: {}", packs.len());
    println!("Their content is part of the base data; each name keeps has_dlc script gates true.");
    if let Some(list) = packs.first().map(|p| p.descriptor.display().to_string()) {
        println!("name list: {list}");
    }
    for pack in packs {
        println!("{}", pack.name);
    }
    Ok(())
}

/// Scaling ceiling of this machine: pure integer work, no shared memory, no sync.
pub(super) fn cpu_ceiling(args: &Args) -> Result<(), String> {
    use rayon::prelude::*;
    let mut threads = args.threads.clone();
    if threads.is_empty() {
        threads = vec![1, 8];
    }
    let work = |i: u64| {
        let mut x = i.wrapping_mul(0x9E3779B97F4A7C15);
        for _ in 0..2000 {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
        }
        x
    };
    let items = 200_000u32;
    let mut base = 0.0;
    println!("threads |    ms | speedup");
    for &n in &threads {
        let pool = cpu::pool(n)?;
        let n = pool.current_num_threads();
        let (t, sum) = pool.install(|| {
            let t = Instant::now();
            let sum = (0..items).into_par_iter().with_min_len(64).map(|i| work(i as u64)).reduce(|| 0, |a, b| a ^ b);
            (t.elapsed(), sum)
        });
        if base == 0.0 {
            base = ms(t);
        }
        println!("{n:>7} | {:>5.0} | {:>5.2}x   ({sum:x})", ms(t), base / ms(t));
    }
    Ok(())
}

#[cfg(feature = "gui")]
fn write_rgba_png(path: &std::path::Path, img: &assets::image::Image) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), img.width, img.height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(&img.rgba).map_err(|e| e.to_string())
}

#[cfg(feature = "gui")]
fn count_elements(e: &assets::gui::Element) -> usize {
    1 + e.children.iter().map(count_elements).sum::<usize>()
}

#[cfg(feature = "gui")]
pub(super) fn ui_preview(args: &Args) -> Result<(), String> {
    if args.art_audit {
        return assets::icon_audit::write_report(&args.game, &args.lang, args.art_mode, &args.art_dir, args.size, &args.out);
    }
    if args.audit {
        let t = Instant::now();
        gpu::audit::write_report(&args.game, &args.lang, &args.out)?;
        println!("wrote {} in {:.0} ms", args.out.display(), ms(t.elapsed()));
        return Ok(());
    }
    let t = Instant::now();
    let (layout, _) = assets::ui_source::active_root(&args.game);
    let gfx = assets::gfx::load_for_ui(&args.game);
    let loc = assets::loc::Loc::load_for_ui(&args.game, &args.lang);
    let windows = assets::gui::load_all(&layout);
    println!(
        "loaded {} sprites, {} fonts, {} windows, {} {} strings in {:.0} ms",
        gfx.sprites.len(),
        gfx.fonts.len(),
        windows.len(),
        loc.entries.len(),
        loc.language,
        ms(t.elapsed())
    );
    if args.window.is_empty() {
        let mut list: Vec<_> = windows.values().map(|w| (count_elements(w), w.name.as_str())).collect();
        list.sort_by(|a, b| b.cmp(a));
        println!("largest windows (pass one with --window):");
        for (n, name) in list.iter().take(40) {
            println!("  {n:>5}  {name}");
        }
        return Ok(());
    }
    let window = windows.get(&args.window).ok_or_else(|| format!("no window named {}", args.window))?;
    let mut ui = assets::ui::Ui::from_active_layout(&args.game, gfx, loc);
    ui.configure_art(args.art_mode, &args.art_dir)?;
    let (w, h) = args.size;
    let mut canvas = assets::image::Image::new(w, h);
    for px in canvas.rgba.as_chunks_mut::<4>().0 {
        px.copy_from_slice(&[24, 28, 34, 255]);
    }
    let t = Instant::now();
    let screen = assets::ui::Rect { x: 0.0, y: 0.0, w: w as f32, h: h as f32 };
    ui.draw_element(&mut canvas, window, screen);
    println!("drew {} ({} elements) in {:.0} ms", window.name, count_elements(window), ms(t.elapsed()));
    let mut missing = ui.missing.clone();
    missing.sort();
    missing.dedup();
    if !missing.is_empty() {
        println!("{} missing assets, first few:", missing.len());
        for m in missing.iter().take(8) {
            println!("  {m}");
        }
    }
    write_rgba_png(&args.out, &canvas)?;
    println!("wrote {}", args.out.display());
    Ok(())
}

/// `eval --scenario NAME|all`: the limited wars of `eval::SCENARIOS`, each from a fresh world,
/// run for `--days` (default 180) and scored per side.
fn eval_scenarios(args: &Args) -> Result<(), String> {
    let (mut base, data) = load_world_and_data(args)?;
    let pool = cpu::pool(args.threads.first().copied().unwrap_or(1))?;
    if args.from_day > 0 {
        pool.install(|| (0..args.from_day).try_for_each(|_| super::advance_one_day(&mut base).map(|_| ())))?;
    }
    println!("scenario\tside\ttag\tfielded\tfactories\tnet_provinces\tscore");
    let mut total = 0;
    for s in eval::SCENARIOS
        .iter()
        .filter(|s| s.name == args.scenario || (args.scenario == "all" && !s.long) || (args.scenario == "long" && s.long))
    {
        let days = if args.days != 0 {
            args.days
        } else if s.long {
            365
        } else {
            180
        };
        let mut w = base.clone();
        let mut sides = Vec::new();
        for &(a, d) in s.wars {
            let (ca, cd) = (data.tag(a).ok_or(format!("no country {a}"))?, data.tag(d).ok_or(format!("no country {d}"))?);
            w.wars.declare(ca, cd);
            if !sides.iter().any(|x: &(&str, &str, u16)| x.2 == ca) {
                sides.push(("attacker", a, ca));
            }
            if !sides.iter().any(|x: &(&str, &str, u16)| x.2 == cd) {
                sides.push(("defender", d, cd));
            }
        }
        let start: Vec<[i64; 9]> = sides.iter().map(|&(_, _, c)| eval::row(&w, c)).collect();
        pool.install(|| {
            for d in 1..=days {
                super::advance_one_day(&mut w)?;
                if d % args.every.max(1) == 0 {
                    for (_, tag, c) in &sides {
                        let r = eval::row(&w, *c);
                        println!("# {} +{d} {tag} divisions {} strength {} provinces {}", s.name, r[2], r[3], r[0]);
                    }
                }
            }
            Ok::<(), String>(())
        })?;
        for ((role, tag, c), start) in sides.iter().zip(&start) {
            let r = eval::side_result(&w, start, tag, *c);
            println!("{}\t{role}\t{}\t{}\t{}\t{}\t{}", s.name, r.tag, r.fielded, r.factories, r.net_provinces, r.score());
            total += r.score();
        }
        println!("# {} checksum {:016x}", s.name, aoww_core::sim::world_day::checksum(&w));
    }
    println!("# total score {total}");
    Ok(())
}

/// `aoww eval`: the AI evaluation benchmark. Prints the major powers' scorecard every
/// `--every` days and the world checksum at the end; `--baseline FILE` also prints the
/// change against a scorecard saved from an earlier run (the lines starting with a digit).
pub(super) fn eval_cmd(args: &Args) -> Result<(), String> {
    if !args.scenario.is_empty() {
        return eval_scenarios(args);
    }
    let (mut w, data) = load_world_and_data(args)?;
    let days = if args.days == 0 { 365 } else { args.days };
    let every = args.every.max(1);
    let tags: Vec<(String, u16)> = eval::MAJORS.iter().filter_map(|t| data.tag(t).map(|c| (t.to_string(), c))).collect();
    let pool = cpu::pool(args.threads.first().copied().unwrap_or(1))?;
    let mut lines = Vec::new();
    let t = Instant::now();
    pool.install(|| {
        lines.extend(eval::scorecard(&w, &tags));
        for d in 1..=days {
            super::advance_one_day(&mut w)?;
            if d % every == 0 || d == days {
                lines.extend(eval::scorecard(&w, &tags));
            }
        }
        Ok::<(), String>(())
    })?;
    println!("{}", eval::header());
    for l in &lines {
        println!("{l}");
    }
    println!(
        "# war {:?}, {days} days, {:.2} ms/day, checksum {:016x}, divisions {}",
        args.war,
        ms(t.elapsed()) / days as f64,
        aoww_core::sim::world_day::checksum(&w),
        w.divisions.len()
    );
    if let Some(path) = &args.baseline {
        let old = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        println!("\n{}", eval::compare(&old, &lines).join("\n"));
    }
    Ok(())
}

/// Median wall time of `n` runs of `f`, in milliseconds.
fn median_ms(n: u32, mut f: impl FnMut()) -> f64 {
    let mut times: Vec<f64> = (0..n.max(1))
        .map(|_| {
            let t = Instant::now();
            f();
            ms(t.elapsed())
        })
        .collect();
    times.sort_by(f64::total_cmp);
    times.get(times.len() / 2).copied().unwrap_or(0.0)
}

/// The per-interaction costs that copy the whole world: the player-command preflight in
/// `player/{administration,intelligence,statecraft}.rs` (clone, hash, apply, hash, where
/// `saved_state_hash` clones and serialises again) and the runner's GUI publication
/// (a live snapshot, then `World::clone` while holding the GUI lock).
fn interaction_costs(w: &World, n: u32, label: &str) {
    let clone = median_ms(n, || {
        std::hint::black_box(w.clone());
    });
    let hash = median_ms(n, || {
        std::hint::black_box(aoww_core::sim::save_state::saved_state_hash(w));
    });
    let refused = crate::sim::Command::AirNavy(crate::sim::AirNavyCommand::DisbandAirWing { owner: CountryId(0), wing_id: u32::MAX });
    let preflight = median_ms(n, || {
        let mut preview = w.clone();
        let before = aoww_core::sim::save_state::saved_state_hash(&preview);
        // This benchmark deliberately measures a refused command's preflight.
        let _ = aoww_core::sim::world_commands::apply_commands(&mut preview, std::slice::from_ref(&refused));
        std::hint::black_box(aoww_core::sim::save_state::saved_state_hash(&preview) == before);
    });
    let mut live = w.clone();
    // Administration actions skip the preview: a refusal now costs only the core checks.
    let refused_admin =
        crate::sim::Command::Economy(crate::sim::EconomyCommand::SetHubMotorization { owner: CountryId(0), province: 0, level: u8::MAX });
    let admin = median_ms(n, || {
        std::hint::black_box(aoww_core::sim::world_commands::try_apply_command(&mut live, &refused_admin).is_err());
    });
    let player = live.session.human_country.or(Some(0));
    let snapshot = median_ms(n, || {
        std::hint::black_box(crate::query::take_live_snapshot(&mut live, player));
    });
    println!(
        "[{label}] World::clone {clone:.2} ms; saved_state_hash {hash:.2} ms; refused player preflight {preflight:.2} ms; \
         refused administration action {admin:.3} ms; GUI publish {:.2} ms (live snapshot {snapshot:.2} + clone {clone:.2}, outside the lock)",
        snapshot + clone
    );
}

/// `bench --fork N`: what branching the world costs, for AI look-ahead. Reports the time to
/// clone it, the size of its serialised state, and a rollout of `--days` days on a clone
/// (so the copy cost can be read against the simulation it pays for), then the
/// per-interaction world copies at the start and after the rollout.
fn bench_fork(base: &World, args: &Args) -> Result<(), String> {
    let n = args.fork.max(1);
    let days = if args.days == 0 { 30 } else { args.days };
    let threads = args.threads.first().copied().unwrap_or(1);
    let pool = cpu::pool(threads)?;
    let threads = pool.current_num_threads();
    println!("{}; branching cost on {threads} thread(s), {n} clones, {days}-day rollouts\n", cpu::describe());
    let mut sizing = base.clone();
    let t = Instant::now();
    let bytes = aoww_core::sim::save_state::state_bytes(&mut sizing)?;
    println!("state serialised: {} bytes in {:.2} ms", bytes, ms(t.elapsed()));
    let mut times = Vec::new();
    for _ in 0..n {
        let t = Instant::now();
        let c = base.clone();
        times.push(ms(t.elapsed()));
        std::hint::black_box(&c);
    }
    times.sort_by(f64::total_cmp);
    let median_clone = times.get(times.len() / 2).copied().unwrap_or(0.0);
    println!(
        "World::clone: median {:.2} ms, min {:.2} ms, max {:.2} ms",
        median_clone,
        times.first().copied().unwrap_or(0.0),
        times.last().copied().unwrap_or(0.0)
    );
    let mut target = base.clone();
    let mut reuse = Vec::new();
    for _ in 0..n {
        let t = Instant::now();
        target.clone_from(base);
        reuse.push(ms(t.elapsed()));
    }
    reuse.sort_by(f64::total_cmp);
    println!("World::clone_from (into an existing world): median {:.2} ms", reuse.get(reuse.len() / 2).copied().unwrap_or(0.0));
    let mut roll = base.clone();
    let t = Instant::now();
    pool.install(|| (0..days).try_for_each(|_| super::advance_one_day(&mut roll).map(|_| ())))?;
    let rollout = ms(t.elapsed());
    println!(
        "{days}-day rollout: {:.1} ms ({:.2} ms/day); clone is {:.1}% of it",
        rollout,
        rollout / days as f64,
        100.0 * median_clone / rollout
    );
    let per_branch = rollout + median_clone;
    println!("estimated sequential branches per second with {threads} thread(s) per rollout: {:.1}", 1000.0 / per_branch);
    pool.install(|| {
        interaction_costs(base, n, "start");
        interaction_costs(&roll, n, &format!("after {days} days"));
    });
    Ok(())
}

/// All coarse scopes for one sample, including zeros and exact integer clocks.
/// Serialization runs after the elapsed clock stops, never in the hourly loop.
pub(super) fn runtime_profile_sample(threads: usize, repeat: u32, days: u32, elapsed: Duration, raw: &[(u64, u64)]) -> serde_json::Value {
    assert_eq!(raw.len(), sim::hot_profile::RUNTIME_KEYS.len());
    let scopes: Vec<_> = sim::hot_profile::RUNTIME_KEYS
        .iter()
        .zip(raw)
        .map(|((_, key), (calls, ns))| serde_json::json!({"key": key, "calls": calls, "ns": ns}))
        .collect();
    serde_json::json!({"schema": 1, "threads": threads, "repeat": repeat, "days": days,
        "elapsed_ns": elapsed.as_nanos(), "scopes": scopes})
}

pub(super) fn thread_cpu_profile_mode(requested: bool, runtime: bool, supported: bool, fork: u32) -> Result<bool, String> {
    if !requested {
        return Ok(false);
    }
    if !runtime {
        return Err("AOWW_THREAD_CPU_PROFILE=1 requires AOWW_RUNTIME_PROFILE=1 before startup".into());
    }
    if !supported {
        return Err("AOWW_THREAD_CPU_PROFILE=1 requires Windows QueryThreadCycleTime support".into());
    }
    if fork != 0 {
        return Err("AOWW_THREAD_CPU_PROFILE=1 does not support bench --fork".into());
    }
    Ok(true)
}

pub(super) fn configured_thread_cpu_profile(args: &Args) -> Result<bool, String> {
    thread_cpu_profile_mode(
        sim::hot_profile::thread_cpu_requested(),
        sim::hot_profile::runtime_enabled(),
        sim::hot_profile::thread_cpu_supported(),
        args.fork,
    )
}

pub(super) fn thread_cpu_profile_sample(
    threads: usize,
    repeat: u32,
    days: u32,
    raw: &sim::hot_profile::ThreadCycleSnapshot,
) -> serde_json::Value {
    let rows = |scopes: &[sim::hot_profile::ThreadCycleScope]| {
        scopes
            .iter()
            .map(|scope| {
                let errors: Vec<_> = scope
                    .errors
                    .iter()
                    .map(|error| {
                        serde_json::json!({
                            "reason": error.reason.as_str(), "os_code": error.os_code, "calls": error.calls,
                        })
                    })
                    .collect();
                serde_json::json!({"key": scope.key, "valid_calls": scope.valid_calls, "invalid_calls": scope.invalid_calls,
                "cycles": scope.cycles, "observed": scope.valid_calls != 0 || scope.invalid_calls != 0, "errors": errors})
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(raw.runtime.len(), sim::hot_profile::RUNTIME_KEYS.len());
    serde_json::json!({"schema": 1, "threads": threads, "repeat": repeat, "days": days,
        "metric": "query_thread_cycle_time", "aggregation": "inclusive_current_thread_per_scope_summed_over_threads",
        "limits": "Existing scopes only, not complete worker CPU. Serial parent cycles exclude other workers; nested scopes overlap and include child instrumentation. No conversion to elapsed time.",
        "runtime": rows(&raw.runtime), "named": rows(&raw.named)})
}

pub(super) fn bench(args: &Args) -> Result<(), String> {
    let runtime_profile = sim::hot_profile::runtime_enabled();
    // run() also checks this policy before mount/DLC startup.
    let thread_cpu_profile = configured_thread_cpu_profile(args)?;
    let base = load_world(args)?;
    let census = aoww_core::sim::stress::force_census(&base);
    println!(
        "starting forces: {} air wings ({} aircraft), {} named ships, {} fleets; force scale air x{} navy x{}",
        census.air_wings, census.aircraft_in_wings, census.named_ships, census.fleets, args.forces.air, args.forces.navy
    );
    if aoww_types::parallel::forced() {
        println!("parallel size gates forced open (AOWW_FORCE_PARALLEL=1): every phase takes its parallel path");
    }
    if args.fork > 0 {
        return bench_fork(&base, args);
    }
    let days = if args.days == 0 { 180 } else { args.days };
    let mut threads = args.threads.clone();
    if threads.is_empty() {
        // One thread and eight: enough to show that the result does not depend on the thread count.
        threads = [1, 8].into_iter().filter(|&t| t <= all_threads()).collect();
    }
    println!("{}", cpu::describe());
    println!("\nsimulating {days} days per run, best of {}\n", args.repeat.max(1));
    println!("threads |  ms/day | speedup | production  supply  hourly      ai country  cleanup military | divisions | checksum");
    let mut baseline: Option<(f64, u64)> = None;
    let mut expected_checkpoints = std::collections::BTreeMap::new();
    let mut expected_checksum = None;
    let mut mismatches = Vec::new();
    let mut end_day = base.day;
    let mut hot_profile = Vec::new();
    // Setup is outside every timed sample and its work must not be divided by
    // the number of simulated days. Keep the following runs accumulated.
    sim::hot_profile::take_named();
    for &n in &threads {
        // Background programs make single runs noisy; keep the fastest of `repeat`.
        let pool = cpu::pool(n)?;
        let n = pool.current_num_threads();
        let mut best: Option<(Duration, PhaseTimes, World, _)> = None;
        for repeat in 0..args.repeat.max(1) {
            let mut w = base.clone();
            sim::take_ai_busy();
            sim::hot_profile::take_hot();
            if runtime_profile {
                sim::hot_profile::take_runtime();
            }
            if thread_cpu_profile {
                sim::hot_profile::take_thread_cycles();
            }
            let (elapsed, times, checkpoints) = pool.install(|| {
                let mut times = PhaseTimes::default();
                let t = Instant::now();
                let daily = std::env::var_os("AOWW_BENCH_DAILY").is_some();
                let mut checkpoints = Vec::new();
                for day in 0..days {
                    let d0 = daily.then(Instant::now);
                    let pt = super::advance_one_day(&mut w)?;
                    if let Some(d0) = d0 {
                        eprintln!(
                            "day\t{n}\t{}\t{:.1}\t{:.1}\t{:.1}\t{:.1}\t{:.1}\t{}",
                            day + 1,
                            ms(d0.elapsed()),
                            ms(pt.hourly),
                            ms(pt.supply),
                            ms(pt.country),
                            ms(pt.military),
                            w.divisions.len()
                        );
                    }
                    times += pt;
                    if args.checkpoints.binary_search(&(day + 1)).is_ok() {
                        checkpoints.push((day + 1, aoww_core::sim::world_day::checksum(&w)));
                    }
                }
                Ok::<_, String>((t.elapsed(), times, checkpoints))
            })?;
            // pool.install has joined the sample's work; cycle drain leaves
            // both existing wall channels untouched.
            let cycles = thread_cpu_profile.then(sim::hot_profile::take_thread_cycles);
            let runtime = runtime_profile.then(sim::hot_profile::take_runtime);
            for (day, checksum) in checkpoints {
                println!("checkpoint threads={n} repeat={} day={day} checksum={checksum:016x}", repeat + 1);
                let expected = *expected_checkpoints.entry(day).or_insert(checksum);
                if checksum != expected {
                    mismatches.push(format!("threads={n} repeat={} day={day}: {checksum:016x} != {expected:016x}", repeat + 1));
                }
            }
            sim::take_ai_busy();
            let hot = sim::hot_profile::take_hot();
            let sample_checksum = pool.install(|| aoww_core::sim::world_day::checksum(&w));
            println!("sample threads={n} repeat={} days={days} elapsed_ms={:.3} checksum={sample_checksum:016x}", repeat + 1, ms(elapsed));
            let expected = *expected_checksum.get_or_insert(sample_checksum);
            if sample_checksum != expected {
                mismatches.push(format!("threads={n} repeat={} final: {sample_checksum:016x} != {expected:016x}", repeat + 1));
            }
            if let Some(runtime) = runtime {
                println!("runtime_profile {}", runtime_profile_sample(n, repeat + 1, days, elapsed, &runtime));
            }
            if let Some(cycles) = cycles {
                println!("thread_cpu_profile {}", thread_cpu_profile_sample(n, repeat + 1, days, &cycles));
            }
            if best.as_ref().is_none_or(|b| elapsed < b.0) {
                best = Some((elapsed, times, w, (hot, sample_checksum)));
            }
        }
        let Some((elapsed, times, w, (best_hot, sum))) = best else {
            continue;
        };
        let per_day = ms(elapsed) / days as f64;
        hot_profile.push((n, best_hot));
        let (base_ms, base_sum) = *baseline.get_or_insert((per_day, sum));
        end_day = w.day;
        let d = days as f64;
        println!(
            "{n:>7} | {per_day:>7.2} | {:>6.2}x | {:>10.2} {:>7.2} {:>7.2} {:>7.2} {:>7.2} {:>8.2} {:>8.2} | {:>9} | {sum:016x} {}",
            base_ms / per_day,
            ms(times.production) / d,
            ms(times.supply) / d,
            ms(times.hourly) / d,
            ms(times.ai) / d,
            ms(times.country) / d,
            ms(times.cleanup) / d,
            ms(times.military) / d,
            w.divisions.len(),
            if sum == base_sum { "same" } else { "DIFFERENT!" }
        );
        let forces = aoww_core::sim::stress::force_census(&w);
        println!(
            "forces threads={n} day={days} air_wings={} aircraft_in_wings={} named_ships={} fleets={}",
            forces.air_wings, forces.aircraft_in_wings, forces.named_ships, forces.fleets
        );
    }
    let (y, m, d) = aoww_core::sim::world_day::date_of(end_day);
    println!("\nend date {y}.{m}.{d}; per-phase columns are ms/day");

    let d = days as f64;
    println!("\nhot supply/fuel steps per day, calls and ms summed over threads:");
    for (n, hot) in &hot_profile {
        let cells: Vec<_> = sim::hot_profile::HOT
            .iter()
            .zip(hot)
            .map(|((_, name), (calls, time))| format!("{name} {:.0}x {:.2}", *calls as f64 / d, ms(*time) / d))
            .collect();
        println!("{n:>7} | {}", cells.join(" | "));
    }
    let named = sim::hot_profile::take_named();
    if !named.is_empty() {
        println!("\nnamed scopes, all runs, ms/day (slowest first):");
        let runs = threads.len() as f64 * args.repeat.max(1) as f64 * d;
        for (name, calls, time) in &named {
            println!("  {name:<32} {:>8.0}x {:>9.2}", *calls as f64 / runs, ms(*time) / runs);
        }
    }
    if mismatches.is_empty() { Ok(()) } else { Err(format!("benchmark checksum mismatch\n{}", mismatches.join("\n"))) }
}

/// Runs the scenario and prints the country AI's decisions as a dated chronicle.
pub(super) fn chronicle(args: &Args) -> Result<(), String> {
    use crate::country_ai::Event;
    let (mut w, data) = load_world_and_data(args)?;
    let loc = assets::loc::Loc::load(&args.game, &args.lang);
    let tag_of = |c: usize| data.countries.get(c).map_or("", |country| country.tag.as_str());
    // Several tags share a display name (e.g. rival Chinese governments), so show the tag too.
    let name = |c: u16| {
        let tag = tag_of(c as usize);
        format!("{}({tag})", loc.resolve(tag))
    };
    let days = if args.days == 0 { 4 * 365 } else { args.days };
    let t = Instant::now();
    let mut lines = Vec::new();
    let trace: Vec<u16> = std::env::var("AOWW_TRACE_TAGS").unwrap_or_default().split(',').filter_map(|t| data.tag(t)).collect();
    let ai_report = std::env::var("AOWW_AI_REPORT").as_deref() == Ok("1");
    let mut traced: Option<u32> = None;
    // Governments in exile are not in the event list; log changes of host day by day.
    let mut exiles: Vec<Option<u16>> = w.people.exile.hosts.clone();
    let mut leaders_seen = w.people.generated_leaders.len();
    let pool = cpu::pool(sim_threads(args))?;
    for step in 1..=days {
        // Discard this private run on failure, before publishing a partial day.
        pool.install(|| super::advance_one_day(&mut w))?;
        if step % 30 == 0 || step == days {
            eprintln!("chronicle step={step}/{days} day={} elapsed={:.2}s", w.day, t.elapsed().as_secs_f64());
        }
        if ai_report {
            // Keep AI_REPORT compatible. A dormant line can retain its last
            // penalty, so expose a separate daily capacity-weighted measure.
            let mut assigned = 0u64;
            let mut affected = 0u64;
            let mut affected_lines = 0u64;
            let mut penalty_milli = 0u64;
            for (c, lines) in w.production.production_lines.iter().enumerate() {
                if w.alive.get(c) != Some(&true) {
                    continue;
                }
                for line in lines.iter().filter(|line| line.factories > 0 && line.remaining != Some(0)) {
                    let count = u64::from(line.factories);
                    assigned += count;
                    if line.penalty > 0 {
                        affected_lines += 1;
                        affected += count;
                        penalty_milli += count * u64::from(line.penalty);
                    }
                }
            }
            eprintln!("AI_CAPACITY,{},{assigned},{affected_lines},{affected},{penalty_milli}", w.day);
        }
        if ai_report && matches!(w.day, 40 | 150 | 365 | 1100) {
            // Observe natural starts without changing player control or consuming RNG.
            for (c, _) in w.alive.iter().enumerate().filter(|(_, alive)| **alive) {
                let mut fielded = 0usize;
                let mut unsupplied = 0usize;
                for d in w.divisions.iter().filter(|d| d.owner == aoww_types::cast::to_u16(c) && d.strength > 0) {
                    fielded += 1;
                    unsupplied += usize::from(w.supply.get(d.loc as usize) == Some(&0));
                }
                let (Some(lines), Some(researched), Some(training), Some(focus), Some(power), Some(queue)) = (
                    w.production.production_lines.get(c),
                    w.research.researched.get(c),
                    w.training_state.training.get(c),
                    w.focus.current.get(c),
                    w.politics.political_power.get(c),
                    w.production.build_queue.get(c),
                ) else {
                    eprintln!("AI_REPORT missing country data for {c} on day {}", w.day);
                    continue;
                };
                let factories: u64 = lines.iter().map(|l| u64::from(l.factories)).sum();
                let constrained = lines.iter().filter(|l| l.penalty > 0).count();
                let techs = researched.iter().filter(|&&t| t).count();
                eprintln!(
                    "AI_REPORT,{},{},{},{},{},{},{},{},{},{},{}",
                    w.day,
                    tag_of(c),
                    fielded,
                    unsupplied,
                    training.len(),
                    factories,
                    constrained,
                    techs,
                    focus.is_some(),
                    power,
                    queue.len()
                );
            }
        }
        for (c, (before, now)) in exiles.iter().zip(w.people.exile.hosts.iter()).enumerate() {
            let c = aoww_types::cast::to_u16(c);
            match (before, now) {
                (None, Some(h)) => lines.push((
                    w.day,
                    format!("  ★ {} 投降，流亡至 {}（合法性 {:.0}）", name(c), name(*h), aoww_core::sim::exile::legitimacy(&w, c)),
                )),
                (Some(_), Some(h)) if before != now => lines.push((w.day, format!("  ★ {} 的流亡政府轉往 {}", name(c), name(*h)))),
                (Some(_), None) if w.alive.get(c as usize).copied().unwrap_or(false) => {
                    lines.push((w.day, format!("  ☆ {} 結束流亡", name(c))))
                }
                _ => {}
            }
        }
        exiles.clone_from(&w.people.exile.hosts);
        for l in w.people.generated_leaders.get(leaders_seen..).into_iter().flatten() {
            let holder = w
                .people
                .characters
                .iter()
                .position(|chars| chars.contains(&l.id))
                .map_or_else(|| "-".to_owned(), |c| name(aoww_types::cast::to_u16(c)));
            lines.push((w.day, format!("  ☆ {} 獲得 {} 的流亡將領 {}", holder, name(l.nationality), l.name)));
        }
        leaders_seen = w.people.generated_leaders.len();
        // AOWW_TRACE_DIV = a division id, or a tag (its first marching
        // division when the window opens); AOWW_TRACE_FROM = first day (6 days).
        if let Ok(spec) = std::env::var("AOWW_TRACE_DIV") {
            let from: u32 = std::env::var("AOWW_TRACE_FROM").ok().and_then(|v| v.parse().ok()).unwrap_or(290);
            if w.day == from && traced.is_none() {
                traced = spec.parse::<u32>().ok().or_else(|| {
                    let (tag, theatre) = spec.split_once(':').map_or((spec.as_str(), None), |(a, b)| (a, Some(b)));
                    let tag = data.tag(tag)?;
                    let theatre = theatre.and_then(|t| data.tag(t));
                    w.divisions
                        .iter()
                        .find(|d| {
                            d.owner == tag
                                && crate::query::client::division_motion(d).progress_m > 0
                                && theatre.is_none_or(|t| d.front == t)
                        })
                        .map(|d| d.id)
                });
            }
            if let Some(id) = traced
                && let Some(d) = w.divisions.iter().find(|d| d.id == id)
                && (from..from + 6).contains(&w.day)
            {
                let front = if d.front == sim::NONE { "-".to_owned() } else { tag_of(d.front.index()).to_owned() };
                eprintln!(
                    "div {id} day {}: loc {} next {} progress {} org {} str {} supply {} theatre {front} field loc {} next {}",
                    w.day,
                    d.loc,
                    crate::query::client::division_motion(d).next,
                    crate::query::client::division_motion(d).progress_m,
                    d.org,
                    d.strength,
                    w.supply.get(d.loc as usize).copied().unwrap_or(0),
                    crate::query::client::province_front_distance(&w, d.loc as usize),
                    crate::query::client::next_province_front_distance(&w, crate::query::client::division_motion(d).next as usize)
                );
            }
        }
        let every: u32 = std::env::var("AOWW_TRACE_EVERY").ok().and_then(|v| v.parse().ok()).unwrap_or(15);
        if w.day % every == 0 {
            for &c in &trace {
                let divs: Vec<_> = w.divisions.iter().filter(|d| d.owner == c).collect();
                let n = aoww_types::cast::to_i64(divs.len().max(1));
                let org = divs.iter().map(|d| d.org as i64).sum::<i64>() / n;
                let sup = divs.iter().map(|d| w.supply.get(d.loc as usize).copied().unwrap_or(0) as i64).sum::<i64>() / n;
                let zero = divs.iter().filter(|d| w.supply.get(d.loc as usize).copied().unwrap_or(0) == 0).count();
                let provs = w.controller.iter().filter(|&&x| x == c).count();
                let mut at: std::collections::HashMap<u32, usize> = Default::default();
                for d in &divs {
                    *at.entry(d.loc).or_default() += 1;
                }
                let front_flags = aoww_core::sim::world_army::front_flags(&w);
                let front = divs.iter().filter(|d| front_flags.get(d.loc as usize).copied().unwrap_or(false)).count();
                if let Some((&p, _)) = at.iter().max_by_key(|x| *x.1) {
                    let nb: Vec<(u32, u16, u16)> =
                        w.st.map
                            .neighbors(p as usize)
                            .iter()
                            .map(|&q| {
                                (
                                    q,
                                    crate::query::client::province_front_distance(&w, q as usize),
                                    w.controller.get(q as usize).copied().unwrap_or(sim::CountryId::NONE).raw(),
                                )
                            })
                            .collect();
                    if let Some(d) = divs.iter().filter(|d| d.loc == p).nth(50) {
                        eprintln!(
                            "   #50: id {} next {} progress {} org {} manual {} in_front {} field here {} next field {}",
                            d.id,
                            crate::query::client::division_motion(d).next,
                            crate::query::client::division_motion(d).progress_m,
                            d.org,
                            d.manual,
                            front_flags.get(p as usize).copied().unwrap_or(false),
                            crate::query::client::province_front_distance(&w, p as usize),
                            crate::query::client::next_province_front_distance(&w, crate::query::client::division_motion(d).next as usize)
                        );
                    }
                    if let Some(d) = divs.iter().find(|d| d.loc == p) {
                        eprintln!(
                            "   first: id {} next {} progress {} manual {} order {} front {} org {} str {}",
                            d.id,
                            crate::query::client::division_motion(d).next,
                            crate::query::client::division_motion(d).progress_m,
                            d.manual,
                            d.order,
                            d.front,
                            d.org,
                            d.strength
                        );
                    }
                    eprintln!(
                        "   stack at {p} field {} front {} ctl {}; neighbours (prov, field, ctl) {:?}",
                        crate::query::client::province_front_distance(&w, p as usize),
                        front_flags.get(p as usize).copied().unwrap_or(false),
                        w.controller.get(p as usize).copied().unwrap_or(sim::CountryId::NONE),
                        nb
                    );
                }
                eprintln!(
                    "   {} places, biggest stack {}, {front} on a front, wars {}",
                    at.len(),
                    at.values().max().unwrap_or(&0),
                    w.wars.count(c)
                );
                let mut lost: std::collections::BTreeMap<String, usize> = Default::default();
                for (p, &h) in w.controller.iter().enumerate() {
                    if crate::query::client::original_province_owner(&w, p) == c && h != c && h != sim::NONE {
                        *lost.entry(tag_of(h.index()).to_owned()).or_default() += 1;
                    }
                }
                eprintln!("   lost provinces by holder: {lost:?}");
                let mut facing: std::collections::BTreeMap<String, (usize, usize)> = Default::default();
                for d in &divs {
                    for &q in w.st.map.neighbors(d.loc as usize) {
                        let h = w.controller.get(q as usize).copied().unwrap_or(sim::CountryId::NONE);
                        if h != sim::NONE && w.wars.at_war(c, h.raw()) {
                            facing.entry(tag_of(h.index()).to_owned()).or_default().0 += 1;
                            break;
                        }
                    }
                }
                for (p, &h) in w.controller.iter().enumerate() {
                    if h == c
                        && let Some(e) =
                            w.st.map
                                .neighbors(p)
                                .iter()
                                .filter_map(|&q| w.controller.get(q as usize).copied())
                                .find(|&e| w.wars.at_war(c, e.raw()))
                    {
                        facing.entry(tag_of(e.index()).to_owned()).or_default().1 += 1;
                    }
                }
                eprintln!("   (divisions, border provinces) facing: {facing:?}");
                let mut theatre: std::collections::BTreeMap<String, (usize, usize, usize)> = Default::default();
                for d in &divs {
                    let t = if d.front == sim::NONE { "-".to_owned() } else { tag_of(d.front.index()).to_owned() };
                    let e = theatre.entry(t).or_default();
                    e.0 += 1;
                    e.1 += (crate::query::client::division_motion(d).next != u32::MAX) as usize;
                    e.2 += (crate::query::client::division_motion(d).progress_m > 0) as usize;
                }
                eprintln!("   theatre (divisions, with next hop, marching): {theatre:?}");
                let cap = w.capital.get(c as usize).copied().unwrap_or(sim::ProvinceId(u32::MAX));
                eprintln!(
                    "day {} {}: {} divs, {provs} provs, org {org}, supply {sup}, {zero} unsupplied, capital {cap} held by {}",
                    w.day,
                    tag_of(c as usize),
                    divs.len(),
                    w.controller.get(cap.index()).map_or("-".into(), |&h| if h == sim::NONE {
                        "-".to_owned()
                    } else {
                        tag_of(h.index()).to_owned()
                    })
                );
            }
        }
        for e in w.event_queue.events.drain(..) {
            // Focuses: the major powers' only, or the log would be all focuses.
            if let Event::Focus { country, focus, day, id } = e {
                let tag = tag_of(country as usize);
                if ["GER", "SOV", "ENG", "FRA", "ITA", "JAP", "USA"].contains(&tag) {
                    let f = id.unwrap_or_else(|| {
                        w.focus
                            .tree
                            .get(country as usize)
                            .copied()
                            .flatten()
                            .and_then(|t| w.st.focus.trees.get(t))
                            .and_then(|tree| tree.focuses.get(focus as usize))
                            .map(|f| f.id.clone())
                            .unwrap_or_default()
                    });
                    lines.push((day, format!("    · {} 完成國策「{}」", name(country), focus::display_name(&loc, &f))));
                }
                continue;
            }
            if let Event::Tech { country, tech, day } = e {
                let tag = tag_of(country as usize);
                if ["GER", "SOV", "ENG", "FRA", "ITA", "JAP", "USA"].contains(&tag) {
                    let tid = w.st.tech.techs.get(tech as usize).map_or("", |t| t.id.as_str());
                    lines.push((day, format!("    ★ {} 研發完成「{}」", name(country), loc.resolve(tid))));
                }
                continue;
            }
            if let Event::EventAnswered { country, event, option, day } = e {
                let tag = tag_of(country as usize);
                if let Some(def) = w.st.events.events.get(event as usize)
                    && ["GER", "SOV", "ENG", "FRA", "ITA", "JAP", "USA", "AUS", "CZE", "POL"].contains(&tag)
                    && !def.title.is_empty()
                {
                    let fill = |key: &str| {
                        assets::scripted_loc::fill(&loc.resolve(key), &|s| match s {
                            "ROOT" | "THIS" => Some(name(country)),
                            _ => focus::tag_name(&loc, s),
                        })
                    };
                    let opt = def.options.get(option as usize).map_or(String::new(), |o| fill(&o.name));
                    lines.push((day, format!("    ▸ {} 事件「{}」：{}", name(country), fill(&def.title), opt)));
                }
                continue;
            }
            lines.push(match e {
                Event::War { attacker, defender, day } => (day, format!("{} 向 {} 宣戰", name(attacker), name(defender))),
                Event::Justify { country, target, day } => (day, format!("    {} 開始對 {} 正當化戰爭目標", name(country), name(target))),
                Event::Guarantee { guarantor, attacker, defender, day } => {
                    (day, format!("    {} 保障 {}，對 {} 宣戰", name(guarantor), name(defender), name(attacker)))
                }
                Event::CallToArms { caller, ally, enemy, day } => {
                    (day, format!("    {} 響應 {} 盟約，對 {} 參戰", name(ally), name(caller), name(enemy)))
                }
                Event::Capitulation { country, annexed_by, day } => {
                    (day, format!("  ★ {} 投降，被 {} 吞併", name(country), name(annexed_by)))
                }
                Event::Peace { a, b, day } => (day, format!("  ☆ {} 與 {} 白色和平，歸還佔領區", name(a), name(b))),
                Event::Focus { .. } | Event::Tech { .. } | Event::EventAnswered { .. } => unreachable!(),
            });
        }
        if args.checkpoints.binary_search(&step).is_ok() {
            let path = args.save.as_ref().ok_or("missing checkpoint base")?.with_extension(format!("day-{}.aoww", w.day));
            aoww_core::sim::save_state::save_to(&w, &path)?;
            let mut restored = w.clone();
            aoww_core::sim::save_state::load_from(&mut restored, &path)?;
            let digest = aoww_core::sim::world_day::checksum(&w);
            if restored.day != w.day || aoww_core::sim::world_day::checksum(&restored) != digest {
                return Err(format!("checkpoint round trip mismatch at day {}", w.day));
            }
            eprintln!("verified day={} checksum={digest:016x} path={}", w.day, path.display());
        }
    }
    let elapsed = t.elapsed();
    if let Some(path) = &args.save {
        let t = Instant::now();
        aoww_core::sim::save_state::save_to(&w, path)?;
        println!("saved to {} in {:.0} ms", path.display(), ms(t.elapsed()));
    }
    for (day, text) in &lines {
        let (y, m, d) = aoww_core::sim::world_day::date_of(*day);
        println!("{y}年{m:>2}月{d:>2}日  {text}");
    }

    // Ongoing wars: how many provinces each side holds.
    let nc = aoww_types::cast::to_u16(data.countries.len());
    let mut held = vec![0u32; nc as usize];
    for &c in &w.controller {
        if c != sim::NONE
            && let Some(slot) = held.get_mut(c.index())
        {
            *slot += 1;
        }
    }
    println!("\n仍在進行的戰爭（方括號內為控制的省份數）：");
    for a in 0..nc {
        for b in (a + 1)..nc {
            if w.wars.at_war(a, b) {
                println!(
                    "  {} [{}]  vs  {} [{}]",
                    name(a),
                    held.get(a as usize).copied().unwrap_or(0),
                    name(b),
                    held.get(b as usize).copied().unwrap_or(0)
                );
            }
        }
    }
    let mut divs = vec![0u32; nc as usize];
    for d in &w.divisions {
        if let Some(slot) = divs.get_mut(d.owner.index()) {
            *slot += 1;
        }
    }
    let held_factories = crate::query::client::held_state_factory_counts(&w);
    let civ: Vec<_> = held_factories.iter().map(|f| f.0).collect();
    let mil: Vec<_> = held_factories.iter().map(|f| f.1).collect();
    let majors: Vec<String> = ["GER", "FRA", "ENG", "SOV", "ITA", "JAP", "USA", "CHI"]
        .iter()
        .filter_map(|t| data.tag(t))
        .filter(|&c| w.alive.get(c as usize).copied().unwrap_or(false))
        .map(|c| {
            format!(
                "{} {} 師/{} 戰鬥機/{} 攻擊機/民用{} 軍工{}",
                name(c),
                divs.get(c as usize).copied().unwrap_or(0),
                w.pools.fighters.get(c as usize).copied().unwrap_or(0),
                w.pools.cas.get(c as usize).copied().unwrap_or(0),
                civ.get(c as usize).copied().unwrap_or(0),
                mil.get(c as usize).copied().unwrap_or(0)
            )
        })
        .collect();
    println!(
        "
主要國家兵力：
  {}
全世界 {} 個師",
        majors.join(
            "
  "
        ),
        w.divisions.len()
    );
    let in_exile: Vec<String> = (0..nc)
        .filter_map(|c| {
            let host = aoww_core::sim::exile::exile_host(&w, c)?;
            let fielded = w.divisions.iter().filter(|d| d.owner == c && d.strength > 0).count();
            let escaping = w.people.exile.escapes.iter().filter(|e| e.division.owner == c).count();
            let escaping = if escaping > 0 { format!("（另 {escaping} 師在途）") } else { String::new() };
            Some(format!(
                "{} 在 {}：合法性 {:.1}，人力 {}，{fielded} 師{escaping}",
                name(c),
                name(host),
                aoww_core::sim::exile::legitimacy(&w, c),
                w.pools.manpower.get(c as usize).copied().unwrap_or(0)
            ))
        })
        .collect();
    if !in_exile.is_empty() {
        println!(
            "
流亡政府：
  {}",
            in_exile.join(
                "
  "
            )
        );
    }
    let alive = w.alive.iter().filter(|&&a| a).count();
    let at_war = (0..aoww_types::cast::to_u16(data.countries.len()))
        .filter(|&c| w.alive.get(c as usize).copied().unwrap_or(false) && w.wars.any(c))
        .count();
    println!(
        "\n{days} 天用時 {:.1} 秒；世界緊張度 {:.0}%；存活國家 {alive}，參戰 {at_war} 國",
        elapsed.as_secs_f64(),
        w.statecraft.world_tension.tension as f64 / 10.0
    );
    Ok(())
}

/// Compare normalized simulation bytes via the same checksum used by bench.
/// Only modify the comparison clone. Never overwrite a save or a baseline.
fn compare_day(w: &World, path: &std::path::Path) -> Result<(), String> {
    use aoww_core::sim::world_day::checksum;
    let mut prior = w.clone();
    aoww_core::sim::save_state::load_from(&mut prior, path).map_err(|e| e.to_string())?;
    if prior.day != w.day || prior.focus.tree != w.focus.tree {
        return Err("comparison requires the same day and focus trees".into());
    }
    let expected = checksum(w);
    println!("day={} reference={:016x} current={expected:016x}", w.day, checksum(&prior));
    for (c, tag) in w.st.tags.iter().enumerate() {
        if let (Some(old), Some(new)) = (prior.pools.fuel.get(c), w.pools.fuel.get(c))
            && old != new
        {
            println!("{tag} pools.fuel[{c}] {old} -> {new}");
        }
        if let Some(tree) = w.focus.tree.get(c).copied().flatten().and_then(|t| w.st.focus.trees.get(t))
            && let (Some(old), Some(new)) = (prior.focus.done.get(c), w.focus.done.get(c))
        {
            for (i, (a, b)) in old.iter().zip(new).enumerate() {
                if a != b
                    && let Some(focus) = tree.focuses.get(i)
                {
                    println!("{tag} focus.done[{c}][{i}] {} {a} -> {b}", focus.id);
                }
            }
        }
    }
    prior.focus.done.clone_from(&w.focus.done);
    println!("after focus.done={:016x}", checksum(&prior));
    prior.pools.fuel.clone_from(&w.pools.fuel);
    let adjusted = checksum(&prior);
    println!("after pools.fuel={adjusted:016x}");
    if adjusted != expected {
        return Err("unexplained simulation differences remain outside focus.done and pools.fuel".into());
    }
    Ok(())
}

pub(super) fn snapshot(args: &Args) -> Result<(), String> {
    let mut w = load_world(args)?;
    let t = Instant::now();
    for _ in 0..args.days {
        super::advance_one_day(&mut w)?;
    }
    let (y, m, d) = aoww_core::sim::world_day::date(&w);
    println!("simulated {} days to {y}.{m}.{d} in {:.0} ms", args.days, ms(t.elapsed()));
    if let Some(path) = &args.save {
        let t = Instant::now();
        aoww_core::sim::save_state::save_to(&w, path)?;
        println!("saved to {} in {:.0} ms", path.display(), ms(t.elapsed()));
    }
    if let Some(path) = std::env::var_os("AOWW_COMPARE_DAY") {
        compare_day(&w, std::path::Path::new(&path))?;
    }
    let snap = runner::take_snapshot(&crate::query::RULES, &w);
    let colors = if args.mode == MapMode::Radar {
        let player = w.st.tags.iter().position(|t| t == &args.country).map_or(sim::NONE, |i| aoww_types::cast::to_u16(i));
        crate::query::app::province_colors(&crate::query::RULES, &w, &snap, player, args.mode)
            .into_iter()
            .map(|c| ((c & 0xff) << 16) | (c & 0xff00) | ((c >> 16) & 0xff))
            .collect()
    } else {
        render::province_colors(&w.st, &snap, args.mode)
    };
    let (width, height) = (w.st.map.width / 2, w.st.map.height / 2);
    let mut buf = vec![0u32; width * height];
    let cam = Camera { x: 0.0, y: 0.0, zoom: 0.5 };
    let t = Instant::now();
    render::render(&w.st, &snap, &colors, cam, &mut buf, width, height);
    println!("rendered {width}x{height} in {:.1} ms", ms(t.elapsed()));
    render::write_png(&args.out, &buf, width, height)?;
    println!("wrote {}", args.out.display());
    Ok(())
}

pub(super) fn focus_dump(args: &Args) -> Result<(), String> {
    let t = Instant::now();
    let (w, data) = load_world_and_data(args)?;
    // How many `available` triggers the interpreter decides at the start.
    let (mut decided, mut unknown, mut none) = (0, 0, 0);
    for (c, &tree_opt) in w.focus.tree.iter().enumerate().take(w.st.n_countries) {
        let Some(tree) = tree_opt else { continue };
        let Some(focus_tree) = w.st.focus.trees.get(tree) else { continue };
        for f in &focus_tree.focuses {
            match f
                .available
                .as_ref()
                .filter(|s| !s.items.is_empty())
                .map(|s| aoww_core::script::conditions::trigger(&w, s, aoww_types::cast::to_u16(c)))
            {
                None => none += 1,
                Some(Some(_)) => decided += 1,
                Some(None) => unknown += 1,
            }
        }
    }
    println!(
        "available triggers at the start, all countries: {decided} decided, {unknown} unknown (treated as allowed), {none} focuses without one"
    );
    let fd = &data.focus;
    let total: usize = fd.trees.iter().map(|t| t.focuses.len()).sum();
    println!("{} focus trees, {total} focuses, loaded with the game data in {:.0} ms", fd.trees.len(), t.elapsed().as_secs_f64() * 1000.0);
    let owner = data.tag(&args.country).ok_or("unknown country")?;
    if let Some(error) = aoww_core::sim::national_politics::focus_selection_error(&w, aoww_types::CountryId(owner)) {
        return Err(error.to_owned());
    }
    let tree = w.focus.tree.get(owner as usize).copied().flatten().and_then(|i| fd.trees.get(i)).ok_or("no tree")?;
    let loc = assets::loc::Loc::load(&args.game, &args.lang);
    let with_effects = tree.focuses.iter().filter(|f| !f.effects.is_empty()).count();
    println!("{}: tree {} with {} focuses ({with_effects} with simulated effects)", args.country, tree.id, tree.focuses.len());
    for f in tree.focuses.iter().take(args.days.max(12) as usize) {
        println!(
            "  ({:>3},{:>3}) {:>3}天 {} [{}] 前置 {:?} 互斥 {:?} 效果 {:?} 未模擬 {:?}",
            f.x,
            f.y,
            f.days,
            loc.resolve(&f.id),
            f.id,
            f.prerequisites,
            f.exclusive,
            f.effects,
            f.unsupported
        );
    }
    Ok(())
}

pub(super) fn defines_dump(args: &Args) -> Result<(), String> {
    let dir = args.game.join("common/defines");
    let sections = defines::read_sections(&dir);
    if sections.is_empty() {
        return Err(format!("no defines found in {}", dir.display()));
    }
    let loaded = format!("{:#?}", defines::from_sections(&sections).map_err(|error| error.to_string())?);
    let default = format!("{:#?}", defines::Defines::default());
    for (l, d) in loaded.lines().zip(default.lines()) {
        let mark = if l == d { "  (default)" } else { "" };
        println!("{l}{mark}");
    }
    Ok(())
}
