use super::dev_tools::{runtime_profile_sample, thread_cpu_profile_mode, thread_cpu_profile_sample};
use super::*;

#[test]
fn thread_counts_are_positive_and_lists_are_limited_to_comparison_commands() {
    let parse = |cmd: &str, value: &str| parse_checkout_args([cmd, "--threads", value].into_iter().map(str::to_owned));
    for cmd in ["cli", "player", "play"] {
        assert_eq!(sim_threads(&parse(cmd, "4").unwrap()), 4);
        assert!(parse(cmd, "9").is_err());
        assert!(parse(cmd, "0").is_err());
        assert!(parse(cmd, "1,8").is_err());
    }
    for cmd in ["bench", "cpu"] {
        assert_eq!(parse(cmd, "1,8").unwrap().threads, [1, 8]);
        assert!(parse(cmd, "1,16").is_err());
        assert!(parse(cmd, "1,0").is_err());
    }
}

#[test]
fn removed_dlc_flags_are_unknown_arguments() {
    // DLC content is part of the base data: there is no external DLC directory or per-DLC switch.
    for flag in ["--dlc-dir", "--disable-dlc", "--enable-dlc"] {
        let error = parse_checkout_args(["cli", flag, "No Step Back"].into_iter().map(str::to_owned)).err().unwrap();
        assert!(error.contains("unknown argument"), "{flag}: {error}");
    }
    assert!(parse_checkout_args(["dlcs"].into_iter().map(str::to_owned)).is_ok());
}

#[test]
fn data_is_chosen_by_directory_or_by_pack_name_and_never_both() {
    let parse = |args: &[&str]| parse_checkout_args(args.iter().map(|a| (*a).to_owned()));
    let both = parse(&["bench", "--game", "somewhere", "--pack", "open_map_1936"]).err().unwrap();
    assert!(both.contains("--game and --pack"), "{both}");
    let game = parse(&["bench", "--game", "somewhere"]).unwrap();
    assert_eq!(game.game, PathBuf::from("somewhere"));
    assert_eq!(game.selection.unwrap().origin, aoww_assets::pack_select::Origin::GameFlag);
    let missing = parse(&["bench", "--pack", "no-such-pack-installed"]).err().unwrap();
    assert!(missing.contains("no-such-pack-installed") && missing.contains("not found"), "{missing}");
    let path = parse(&["bench", "--pack", "a/b"]).err().unwrap();
    assert!(path.contains("use --game DIR"), "{path}");
    // `packs` mounts nothing, so it never needs a data directory.
    assert!(parse(&["packs"]).unwrap().selection.is_none());
}

#[test]
fn gpu_flag_belongs_to_validate_pack() {
    let parse = |args: &[&str]| parse_checkout_args(args.iter().map(|a| (*a).to_owned()));
    assert!(parse(&["bench", "--gpu"]).is_err());
    assert!(parse(&["validate-pack", "--game", "somewhere", "--gpu"]).unwrap().require_render);
    assert!(!parse(&["validate-pack", "--game", "somewhere"]).unwrap().require_render);
}

#[test]
fn record_and_replay_flags_belong_to_their_commands() {
    let parse = |args: &[&str]| parse_checkout_args(args.iter().map(|a| (*a).to_owned()));
    for cmd in ["play", "player", "view", "cli"] {
        let args = parse(&[cmd, "--game", "somewhere", "--record", "run.aowwrpl"]).unwrap();
        assert_eq!(args.record, Some(PathBuf::from("run.aowwrpl")));
    }
    assert!(parse(&["bench", "--game", "somewhere", "--record", "run.aowwrpl"]).err().unwrap().contains("--record"));
    assert!(parse(&["replay", "--game", "somewhere"]).err().unwrap().contains("--script"));
    assert!(parse(&["replay", "--game", "somewhere", "--script", "run.aowwrpl", "--load", "a.aoww"]).is_err());
    let replay = parse(&["replay", "--game", "somewhere", "--script", "run.aowwrpl", "--save", "end.aoww"]).unwrap();
    assert_eq!((replay.script, replay.save), (Some(PathBuf::from("run.aowwrpl")), Some(PathBuf::from("end.aoww"))));
}

#[test]
fn render_readiness_names_missing_files_and_mismatched_sizes() {
    let dir = std::env::temp_dir().join(format!("aoww-render-ready-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("map/terrain")).unwrap();
    let bmp = |width: i32, height: i32| {
        let mut head = vec![0u8; 54];
        head[..2].copy_from_slice(b"BM");
        head[18..22].copy_from_slice(&width.to_le_bytes());
        head[22..26].copy_from_slice(&height.to_le_bytes());
        head
    };
    std::fs::write(dir.join("map/provinces.bmp"), bmp(8, 4)).unwrap();
    let bare = dev_tools::render_problems(&dir);
    assert_eq!(bare.len(), 11, "every render file is missing: 3 scalar maps, the normal map and 7 images: {bare:?}");
    std::fs::write(dir.join("map/heightmap.bmp"), bmp(8, 4)).unwrap();
    std::fs::write(dir.join("map/terrain.bmp"), bmp(8, -4)).unwrap();
    std::fs::write(dir.join("map/rivers.bmp"), bmp(4, 4)).unwrap();
    std::fs::write(dir.join("map/world_normal.bmp"), bmp(2, 2)).unwrap();
    let sized = dev_tools::render_problems(&dir);
    assert!(sized.iter().any(|p| p.contains("rivers.bmp") && p.contains("pixels")), "{sized:?}");
    assert!(
        !sized.iter().any(|p| p.contains("heightmap.bmp") || p.contains("terrain.bmp")),
        "a flipped (top-down) BMP of the same size is fine: {sized:?}"
    );
    for name in [
        "colormap_rgb_cityemissivemask_a",
        "colormap_water_0",
        "atlas0",
        "atlas_normal0",
        "lean1",
        "fow_noise_0",
        "citylights_rgb_snowmask_a_0",
    ] {
        std::fs::write(dir.join(format!("map/terrain/{name}.tga")), b"x").unwrap();
    }
    std::fs::write(dir.join("map/rivers.bmp"), bmp(4, 8)).unwrap();
    assert!(dev_tools::render_problems(&dir).is_empty(), "a .tga stands in for a .dds like the image loader allows");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn radar_cli_mode_is_recognized() {
    let args = parse_checkout_args(["shot", "--mode", "radar"].into_iter().map(str::to_owned)).unwrap();
    assert_eq!(args.mode, MapMode::Radar);
}

#[test]
fn icon_cli_modes_audit_and_directory_are_explicit() {
    let args = parse_checkout_args(["ui", "--art-audit", "--art", "placeholder", "--art-dir", "custom-art"].into_iter().map(str::to_owned))
        .unwrap();
    assert!(args.art_audit);
    assert!(args.window.is_empty());
    assert_eq!(args.art_mode, assets::art_mode::ArtMode::Placeholder);
    assert_eq!(args.art_dir, PathBuf::from("custom-art"));
    assert!(parse_checkout_args(["ui", "--art", "invalid"].into_iter().map(str::to_owned)).is_err());
    assert!(parse_checkout_args(["ui", "--art"].into_iter().map(str::to_owned)).is_err());
    assert!(parse_checkout_args(["ui", "--art-dir"].into_iter().map(str::to_owned)).is_err());
    assert!(parse_checkout_args(["ui", "--audit", "--art-audit"].into_iter().map(str::to_owned)).is_err());
    assert!(parse_checkout_args(["play", "--art-audit"].into_iter().map(str::to_owned)).is_err());
    let ordinary = parse_checkout_args(["ui"].into_iter().map(str::to_owned)).unwrap();
    assert!(!ordinary.art_audit);
    assert_eq!(ordinary.art_mode, assets::art_mode::ArtMode::Original);
}

#[test]
fn startup_verify_and_sorted_checkpoints_keep_all_samples_explicit() {
    let args = parse_checkout_args(
        ["bench", "--days", "3", "--checkpoints", "3,1,3", "--repeat", "2", "--verify-data"].into_iter().map(str::to_owned),
    )
    .unwrap();
    assert_eq!(args.checkpoints, [1, 3]);
    assert!(args.verify_data);
    let run =
        parse_checkout_args(["chronicle", "--days", "12", "--save", "end.aoww", "--checkpoints", "12,3"].into_iter().map(str::to_owned))
            .unwrap();
    assert_eq!(run.checkpoints, [3, 12]);
    assert_eq!(args.repeat, 2);
    for flags in [
        vec!["chronicle", "--days", "12", "--checkpoints", "3"],
        vec!["chronicle", "--days", "12", "--save", "end.aoww", "--checkpoints", "13"],
        vec!["bench", "--checkpoints", "0"],
        vec!["bench", "--days", "1", "--checkpoints", "3"],
        vec!["play", "--checkpoints", "1"],
        vec!["bench", "--checkpoints", "1", "--fork", "1"],
    ] {
        assert!(parse_checkout_args(flags.into_iter().map(str::to_owned)).is_err());
    }
}

#[test]
fn runtime_profile_rows_preserve_sample_identity_zero_scopes_and_integer_clocks() {
    let mut raw = [(0, 0); sim::hot_profile::RUNTIME_KEYS.len()];
    raw[0] = (17, 9_007_199_254_740_993);
    raw[7] = (3, 123);
    let row = runtime_profile_sample(8, 2, 30, Duration::from_nanos(456), &raw);
    // Exercise actual JSON encoding/decoding, including clocks beyond f64's
    // exact-integer range and zero rows that top-N reports would omit.
    let decoded: serde_json::Value = serde_json::from_str(&row.to_string()).unwrap();
    assert_eq!((decoded["threads"].as_u64(), decoded["repeat"].as_u64(), decoded["days"].as_u64()), (Some(8), Some(2), Some(30)));
    assert_eq!(decoded["elapsed_ns"].as_u64(), Some(456));
    let scopes = decoded["scopes"].as_array().unwrap();
    assert_eq!(scopes.len(), 8);
    assert_eq!(scopes[0]["key"], "tail_deadlines");
    assert_eq!(scopes[0]["calls"].as_u64(), Some(17));
    assert_eq!(scopes[0]["ns"].as_u64(), Some(9_007_199_254_740_993));
    assert_eq!(scopes[1]["calls"].as_u64(), Some(0));
    assert_eq!(scopes[1]["ns"].as_u64(), Some(0));
    assert_eq!(scopes[7]["key"], "country_callbacks");
    assert_eq!(scopes[7]["ns"].as_u64(), Some(123));
}

#[test]
fn thread_cpu_profile_mode_rejects_invalid_combinations_without_loading_data() {
    assert_eq!(thread_cpu_profile_mode(false, false, false, 1), Ok(false));
    assert_eq!(thread_cpu_profile_mode(false, true, true, 1), Ok(false));
    assert!(thread_cpu_profile_mode(true, false, true, 0).unwrap_err().contains("AOWW_RUNTIME_PROFILE=1"));
    assert!(thread_cpu_profile_mode(true, true, false, 0).unwrap_err().contains("Windows"));
    assert!(thread_cpu_profile_mode(true, true, true, 1).unwrap_err().contains("--fork"));
    assert_eq!(thread_cpu_profile_mode(true, true, true, 0), Ok(true));
}

#[test]
fn thread_cpu_profile_json_preserves_integer_cycles_errors_and_unobserved_rows() {
    use sim::hot_profile::{ThreadCycleErrorCount, ThreadCycleErrorReason, ThreadCycleScope, ThreadCycleSnapshot};
    let mut raw = ThreadCycleSnapshot {
        runtime: sim::hot_profile::RUNTIME_KEYS
            .iter()
            .map(|(_, key)| ThreadCycleScope { key, valid_calls: 0, invalid_calls: 0, cycles: None, errors: Vec::new() })
            .collect(),
        named: vec![
            ThreadCycleScope {
                key: "invalid sample",
                valid_calls: 0,
                invalid_calls: 2,
                cycles: None,
                errors: vec![ThreadCycleErrorCount { reason: ThreadCycleErrorReason::Os, os_code: Some(5), calls: 2 }],
            },
            ThreadCycleScope { key: "zero sample", valid_calls: 1, invalid_calls: 0, cycles: Some(0), errors: Vec::new() },
        ],
    };
    raw.runtime[0].valid_calls = 17;
    raw.runtime[0].cycles = Some(9_007_199_254_740_993);
    let row = thread_cpu_profile_sample(8, 2, 30, &raw);
    let decoded: serde_json::Value = serde_json::from_str(&row.to_string()).unwrap();
    assert_eq!((decoded["threads"].as_u64(), decoded["repeat"].as_u64(), decoded["days"].as_u64()), (Some(8), Some(2), Some(30)));
    let rows = decoded["runtime"].as_array().unwrap();
    assert_eq!(rows.len(), 8);
    assert_eq!(rows[0]["cycles"].as_u64(), Some(9_007_199_254_740_993));
    assert_eq!(rows[0]["valid_calls"].as_u64(), Some(17));
    assert_eq!(rows[1]["observed"], false);
    assert!(rows[1]["cycles"].is_null());
    assert_eq!(decoded["named"][0]["observed"], true);
    assert!(decoded["named"][0]["cycles"].is_null());
    assert_eq!(decoded["named"][0]["errors"][0]["reason"], "os");
    assert_eq!(decoded["named"][0]["errors"][0]["os_code"].as_u64(), Some(5));
    assert_eq!(decoded["named"][1]["cycles"].as_u64(), Some(0));
    assert_eq!(decoded["named"][1]["observed"], true);
    assert!(decoded.get("elapsed_ns").is_none(), "cycles are not converted to elapsed time");
}

#[test]
fn unknown_stage_total_is_never_an_overall_percentage_and_cancel_is_shared() {
    let progress = StartupProgress::new();
    progress.stage("map");
    assert!(progress.text().contains("total unknown"));
    assert!(!progress.text().contains('%'));
    progress.update("hash", 1, 2);
    assert!(progress.text().contains("current stage"));
    let other = progress.clone();
    progress.cancel();
    assert!(other.check_cancel().is_err());
    assert!(other.text().contains("Cancelling"));
}

#[test]
#[cfg_attr(not(feature = "original-data"), ignore = "the DLC name list is only read with the original-data feature")]
fn dlcs_lists_the_builtin_names_and_refuses_leftover_dlc_folders() {
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let root = std::env::temp_dir().join(format!("aoww-entry-dlc-{}-{nonce}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("builtin_dlc.txt"), "Entry Fixture\n").unwrap();
    let mut args = parse_checkout_args(["dlcs"].into_iter().map(str::to_owned)).unwrap();
    args.game = root.clone();
    assert!(dlcs_dump(&args).is_ok());
    std::fs::create_dir_all(root.join("dlc/test")).unwrap();
    assert!(dlcs_dump(&args).unwrap_err().contains("merge_dlc_into_base"));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn help_is_successful_without_accepting_missing_or_invalid_arguments() {
    let parse = |args: &[&str]| parse_launch(args.iter().map(|s| (*s).to_owned()));
    for args in [&["-h"][..], &["--help"], &["bench", "--help"]] {
        assert!(parse(args).unwrap().is_none());
    }
    assert!(parse(&[]).is_err());
    assert!(parse(&["bench", "--unknown"]).is_err());
    assert!(parse(&["bench", "--days", "--help"]).is_err());
}

/// Manual measurement. Use a dedicated test process with AOWW_RUNNER_PROFILE=1
/// to separate the timed game loop from snapshot, copy and publication costs.
/// An observer takes the same short lock as the UI and never advances the world.
#[cfg(feature = "slow-tests")]
#[test]
#[ignore = "isolated mounted Chaos run at interactive speed 5"]
fn chaos_runner_publishes_the_same_world_on_one_and_eight_workers() {
    use std::sync::atomic::Ordering;

    let root = std::env::var("AOWW_DATA_DIR").expect("set AOWW_DATA_DIR to the local game data");
    let mut args = parse_checkout_args(["bench", "--game", &root, "--war", "chaos"].into_iter().map(str::to_owned)).unwrap();
    let progress = StartupProgress::new();
    configure_mount(&args, &progress).unwrap();
    mount_game(&mut args, &progress).unwrap();
    progress.finish();
    let base = load_world(&args).unwrap();
    let mut expected = None;
    for n in [1, 8] {
        let sim = runner::SimRunner::start(base.clone(), cpu::pool(n).unwrap());
        sim.speed.store(5, Ordering::Relaxed);
        let target = base.day + 24;
        eprintln!("runner_begin workers={n}");
        let start = Instant::now();
        sim.paused.store(false, Ordering::Relaxed);
        let (published, elapsed) = loop {
            let state = sim.published.lock().unwrap();
            assert!(state.failure.is_none(), "simulation stopped: {:?}", state.failure);
            assert!(state.player_notices.is_empty(), "unexpected notices: {:?}", state.player_notices);
            if state.world.day >= target {
                // Reject a missed last publication instead of timing different
                // numbers of days. Retain the immutable copy while the loop exits.
                assert_eq!(state.world.day, target, "observer missed the target day; repeat in isolation");
                assert_eq!(state.divisions, state.world.divisions.len());
                break (Arc::clone(&state.world), start.elapsed());
            }
            drop(state);
            assert!(start.elapsed() < Duration::from_secs(300), "runner stalled with {n} workers");
            std::thread::sleep(Duration::from_millis(5));
        };
        drop(sim);
        let digest = sim::save_state::saved_state_hash(&published);
        eprintln!("runner_end workers={n} day={target} elapsed_us={} digest={digest:016x}", elapsed.as_micros());
        assert_eq!(digest, *expected.get_or_insert(digest));
    }
}
