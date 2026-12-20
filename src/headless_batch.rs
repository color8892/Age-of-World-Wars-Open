//! Isolated offscreen cases over one loaded World; no interactive window.
use super::*;
use serde::Deserialize;
use std::collections::BTreeSet;
use std::io::Write;

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
struct Case {
    country: String,
    art: String,
    panel: String,
    out: PathBuf,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cases {
    cases: Vec<Case>,
}
fn parse(text: &str) -> Result<Vec<Case>, String> {
    let cases: Cases = serde_json::from_str(text).map_err(|e| e.to_string())?;
    if cases.cases.is_empty() {
        return Err("empty case list".into());
    }
    for c in &cases.cases {
        if c.country.trim().is_empty() || c.panel.trim().is_empty() || c.out.as_os_str().is_empty() {
            return Err("country, panel and out must be nonempty".into());
        }
    }
    Ok(cases.cases)
}
fn canonical_destination(path: &std::path::Path) -> Result<PathBuf, String> {
    let name = path.file_name().ok_or("output requires a filename")?;
    let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(std::path::Path::new("."));
    Ok(std::fs::canonicalize(parent).map_err(|e| format!("{}: {e}", parent.display()))?.join(name))
}
fn log_path(path: &std::path::Path) -> PathBuf {
    let mut n = path.as_os_str().to_os_string();
    n.push(".assets.tsv");
    PathBuf::from(n)
}
fn destinations(cases: &[Case], manifest: &std::path::Path, inputs: &[&std::path::Path]) -> Result<(), String> {
    let mut used = BTreeSet::new();
    for input in inputs {
        used.insert(if input.exists() {
            std::fs::canonicalize(input).map_err(|e| e.to_string())?
        } else {
            match canonical_destination(input) {
                Ok(p) => p,
                Err(_) => continue,
            }
        });
    }
    let mut pending = manifest.as_os_str().to_os_string();
    pending.push(".pending");
    for path in
        [manifest.to_path_buf(), PathBuf::from(pending)].into_iter().chain(cases.iter().flat_map(|c| [c.out.clone(), log_path(&c.out)]))
    {
        let path = canonical_destination(&path)?;
        if path.exists() || !used.insert(path.clone()) {
            return Err(format!("destination exists or overlaps: {}", path.display()));
        }
    }
    Ok(())
}
fn panel_disclosure(panel: &str) -> &'static str {
    match panel {
        "countryconstructionsview" | "countrydeploymentview" => "preview_queues",
        "countryfactionview" | "waroverview_window" | "countryoccupationview" => "may_fallback_to_other_country",
        _ => "shot_preview_or_live_state; inspect case-specific screenshot code",
    }
}
fn write_manifest(path: &std::path::Path, report: &serde_json::Value) -> Result<(), String> {
    let mut temp = path.as_os_str().to_os_string();
    temp.push(".pending");
    let temp = PathBuf::from(temp);
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&temp).map_err(|e| e.to_string())?;
    writeln!(file, "{}", serde_json::to_string_pretty(report).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    file.sync_all().map_err(|e| e.to_string())?;
    drop(file);
    std::fs::rename(&temp, path).map_err(|e| e.to_string())
}
fn file_hash(path: &std::path::Path) -> Result<String, String> {
    Ok(aoww_core::sha256_hex(&std::fs::read(path).map_err(|e| e.to_string())?))
}
pub(super) fn run(args: &Args) -> Result<(), String> {
    if args.order.is_some() || args.front.is_some() || args.save.is_some() {
        return Err("batch does not accept --order, --front or --save".into());
    }
    if args.size.0 == 0 || args.size.1 == 0 || u64::from(args.size.0) * u64::from(args.size.1) > 16_777_216 {
        return Err("invalid screenshot dimensions".into());
    }
    let input = args.script.as_ref().ok_or("shot-batch needs --script CASES.json")?;
    let text = std::fs::read_to_string(input).map_err(|e| e.to_string())?;
    let cases = parse(&text)?;
    let mut inputs = vec![input.as_path()];
    if let Some(load) = args.load.as_deref() {
        inputs.push(load);
    }
    destinations(&cases, &args.out, &inputs)?;
    let mut pending = args.out.as_os_str().to_os_string();
    pending.push(".pending");
    if canonical_destination(std::path::Path::new(&pending))?.exists() {
        return Err("pending manifest already exists".into());
    }
    let mut report = serde_json::json!({"schema":2,"scope":"offscreen_not_desktop","status":"PREPARED",
        "source_save":args.load,"source_save_sha256":null,
        "script":input,"script_sha256":aoww_core::sha256_hex(text.as_bytes()),"art_dir":args.art_dir,
        "size":[args.size.0,args.size.1],"mode":args.mode.name(),"hour":args.hour,"animation_time_seconds":0.0,
        "cases":cases.iter().enumerate().map(|(i,c)|serde_json::json!({"case":i,"country_requested":c.country,
            "art":c.art,"panel":c.panel,"out":c.out,"status":"NOT_RUN","reason":"setup pending"})).collect::<Vec<_>>()});
    write_manifest(&args.out, &report)?;
    let mut mounted = args.clone();
    let setup = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<_, String> {
        let save_hash = args.load.as_deref().map(file_hash).transpose()?;
        let progress = StartupProgress::new();
        configure_mount(&mounted, &progress)?;
        mount_game(&mut mounted, &progress)?;
        progress.finish();
        let (mut world, data) = load_world_and_data(&mounted)?;
        for _ in 0..mounted.days {
            super::advance_one_day(&mut world)?;
        }
        let windows = assets::gui::load_all(&assets::ui_source::active_root(&mounted.game).0);
        Ok((world, data, save_hash, windows))
    }));
    let (world, data, save_hash, windows) = match setup {
        Ok(Ok(pair)) => pair,
        other => {
            let reason = match other {
                Ok(Err(e)) => e,
                _ => "setup panicked".into(),
            };
            if let Some(obj) = report.as_object_mut() {
                obj.insert("status".into(), "SETUP_FAILED".into());
                obj.insert("setup_error".into(), reason.clone().into());
                if let Some(rows) = obj.get_mut("cases").and_then(serde_json::Value::as_array_mut) {
                    for row in rows {
                        if let Some(row_obj) = row.as_object_mut() {
                            row_obj.insert("reason".into(), reason.clone().into());
                        }
                    }
                }
            }
            write_manifest(&args.out, &report)?;
            return Err(format!("setup failed: {reason}"));
        }
    };
    let args = &mounted;
    let checksum = aoww_core::sim::world_day::checksum(&world);
    if let Some(obj) = report.as_object_mut() {
        obj.insert("source_save_sha256".into(), serde_json::json!(save_hash));
        obj.insert("effective_game_root".into(), serde_json::json!(args.game));
        obj.insert("world_day".into(), world.day.into());
        obj.insert("world_checksum".into(), checksum.into());
        obj.insert("status".into(), "RUNNING".into());
    }
    write_manifest(&args.out, &report)?;
    let mut failures = 0usize;
    for (index, c) in cases.iter().enumerate() {
        let log = log_path(&c.out);
        let player = data.tag(&c.country.to_ascii_uppercase());
        let mut error = None;
        let mut recorded = false;
        let mut effective_panel = None;
        let mut trace = gpu::ShotTrace::default();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<(), String> {
            let player = player.ok_or_else(|| format!("unknown country {}", c.country))?;
            let art = assets::art::ArtMode::parse(&c.art)?;
            effective_panel = Some(gpu::validate_batch_panel(&world, &data, player, &c.panel, &windows)?);
            let _reserve = std::fs::OpenOptions::new().write(true).create_new(true).open(&c.out).map_err(|e| e.to_string())?;
            assets::usage_log::begin_case(&log)?;
            recorded = true;
            let shot = gpu::Shot {
                art_mode: art,
                art_dir: args.art_dir.clone(),
                at: args.at,
                size: args.size,
                mode: args.mode,
                out: c.out.clone(),
                panel: Some(c.panel.clone()),
                hour: args.hour,
                animation_time: Some(0.0),
            };
            gpu::screenshot_with_trace(&args.game, &args.lang, &world, &data, player, &shot, &mut trace)
        }));
        let render = match result {
            Ok(r) => r,
            Err(_) => Err("screenshot panicked".into()),
        };
        let log_result = if recorded { assets::usage_log::finish_case() } else { Ok(()) };
        if let Err(e) = render {
            error = Some(e);
        }
        if let Err(e) = log_result {
            error = Some(format!("{}; asset log: {e}", error.unwrap_or_default()));
        }
        let hash = if error.is_none() {
            match std::fs::read(&c.out) {
                Ok(bytes) if bytes.starts_with(b"\x89PNG\r\n\x1a\n") => Some(aoww_core::sha256_hex(&bytes)),
                Ok(_) => {
                    error = Some("output is not a PNG".into());
                    None
                }
                Err(e) => {
                    error = Some(format!("PNG read: {e}"));
                    None
                }
            }
        } else {
            None
        };
        let log_hash = if recorded {
            match file_hash(&log) {
                Ok(h) => Some(h),
                Err(e) => {
                    error = Some(format!("asset log hash: {e}"));
                    None
                }
            }
        } else {
            None
        };
        if error.is_some() {
            failures += 1;
        }
        if let Some(slot) = report.get_mut("cases").and_then(serde_json::Value::as_array_mut).and_then(|rows| rows.get_mut(index)) {
            *slot = serde_json::json!({"case":index,"country_requested":c.country,"player_id":player,
                "art":c.art,"panel":c.panel,"effective_panel":effective_panel,"panel_disclosure":panel_disclosure(&c.panel),"out":c.out,
                "injected_clock_utc_seconds":trace.injected_clock_utc_seconds,"actual_faction_source":trace.faction_source,"actual_war_source":trace.war_source,"actual_occupation_source":trace.occupation_source,"snapshot_player_event_not_necessarily_drawn":trace.player_event,"event_legal_choices":trace.legal_event_choices,"event_rendered_choices":trace.rendered_event_choices,"snapshot_operative_event":trace.operative_event,"operative_legal_choices":trace.operative_choices,"operative_rendered_choices":trace.rendered_operative_choices,
                "asset_log":if recorded {Some(log)} else {None},"asset_log_sha256":log_hash,"png_sha256":hash,
                "status":if error.is_none(){"PASS"}else{"FAILED"},"error":error});
        }
        write_manifest(&args.out, &report)?;
    }
    if let Some(obj) = report.as_object_mut() {
        obj.insert("status".into(), if failures > 0 { "FAILED" } else { "COMPLETE" }.into());
        obj.insert("failures".into(), failures.into());
    }
    write_manifest(&args.out, &report)?;
    if failures > 0 { Err(format!("{failures} batch cases failed; manifest written")) } else { Ok(()) }
}

#[cfg(test)]
#[path = "headless_batch_unit_tests.rs"]
mod tests;
