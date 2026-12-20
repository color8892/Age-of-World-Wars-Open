#!/usr/bin/env python3
"""Re-measurable compile-time and synthetic-runtime baseline (no game data needed).

  python scripts/aoww.py baseline [--profile iterate] [--repeat 3] [--out DIR]
                                  [--skip-runtime] [--time-passes]

Measures, in a private target dir (target/baseline/<profile>-<unique>/build) so the warm
development cache is never touched:

  clean-lib     cold `cargo build -p aoww-core --lib` with --timings; per-crate unit times
  time-passes   `RUSTC_BOOTSTRAP=1 cargo rustc -p aoww-core --lib -- -Z time-passes` frontend/backend pass breakdown
  touch-core    mtime-only touch of an isolated copy of crates/core/src/sim.rs, then rebuild (`cargo build` and `cargo check`)
  edit-core     a real (dead-code) edit appended to that file, then rebuild (`cargo build` and `cargo check`)
  clean-test    cold `cargo test -p aoww-core --features test-support --test core_runtime --no-run` (deps already built)
  edit-test     a real edit then rebuild of the core test binary
  runtime       wall time of the synthetic 12x6 whole-engine tests

The edited file is restored byte-for-byte afterwards. Results: DIR/baseline.json
and DIR/baseline.md (default target/baseline/results). Times depend on the
machine; compare numbers only from the same machine and same profile.
"""
from __future__ import annotations

import argparse
import json
import os
import platform
import re
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from perf_bench import target_dir

ROOT = Path(__file__).resolve().parents[1]
PROBE_RELATIVE = Path("crates/core/src/sim.rs")
SYNTH_FILTER = "synthetic_day_golden"


def run(cmd, env, capture=False):
    started = time.perf_counter()
    proc = subprocess.run(cmd, cwd=env["AOWW_PROBE_ROOT"], env=env, text=True, stdout=subprocess.PIPE if capture else None, stderr=subprocess.STDOUT if capture else None)
    return time.perf_counter() - started, proc


def cargo(args, env):
    cmd = ["cargo", *args]
    secs, proc = run(cmd, env)
    if proc.returncode:
        raise SystemExit(f"command failed ({proc.returncode}): {' '.join(cmd)}")
    return secs


def timing_units(target_dir, since):
    files = sorted((target_dir / "cargo-timings").glob("cargo-timing-*.html"), key=lambda p: p.stat().st_mtime)
    files = [p for p in files if p.stat().st_mtime >= since - 1]
    if not files:
        return {}
    text = files[-1].read_text(encoding="utf-8", errors="replace")
    match = re.search(r"const UNIT_DATA = (\[.*?\]);\s*\n", text, re.S)
    if not match:
        return {}
    units = {}
    for unit in json.loads(match.group(1)):
        key = unit["name"] + (" (build script)" if unit.get("mode") == "run-custom-build" else "")
        units[key] = units.get(key, 0.0) + float(unit["duration"])
    return dict(sorted(units.items(), key=lambda kv: -kv[1]))


TIME_PASS_RE = re.compile(r"^\s*time:\s+([0-9]+(?:\.[0-9]+)?)\s*;\s*rss:.*?\t([A-Za-z0-9_]+)\s*$")


def parse_time_passes(output: str) -> dict[str, float]:
    """Parse `rustc -Z time-passes` output lines into pass_name -> float seconds."""
    passes: dict[str, float] = {}
    for line in output.splitlines():
        match = TIME_PASS_RE.match(line)
        if match:
            secs, name = float(match.group(1)), match.group(2)
            passes[name] = round(passes.get(name, 0.0) + secs, 3)
    return passes


def measure_time_passes(common, env) -> dict[str, float]:
    tp_env = dict(env, RUSTC_BOOTSTRAP="1")
    os.utime(Path(env["AOWW_PROBE_ROOT"]) / PROBE_RELATIVE, None)
    cmd = ["cargo", "rustc", "-p", "aoww-core", "--lib", *common, "--", "-Z", "time-passes"]
    _, proc = run(cmd, tp_env, capture=True)
    if proc.returncode:
        return {}
    return parse_time_passes(proc.stdout or "")


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--profile", choices=("dev", "iterate", "fast", "release", "test", "bench"), default="iterate", help="cargo profile (default iterate; release is slow)")
    ap.add_argument("--jobs", type=int, default=0, help="cargo --jobs (default: cargo's own)")
    ap.add_argument("--repeat", type=int, default=3, help="repeats for the edit rebuilds and runtime")
    ap.add_argument("--out")
    ap.add_argument("--skip-runtime", action="store_true")
    ap.add_argument("--time-passes", action="store_true", default=True, help="record -Z time-passes breakdown (default: enabled)")
    ap.add_argument("--no-time-passes", dest="time_passes", action="store_false", help="skip -Z time-passes measurement")
    ap.add_argument(
        "--original-data",
        dest="original_data",
        action="store_true",
        default=None,
        help="build core_runtime runtime tests with --features original-data (default: auto if game-data/ exists without pack.txt)",
    )
    ap.add_argument(
        "--no-original-data",
        dest="original_data",
        action="store_false",
        help="do not pass --features original-data for core_runtime runtime tests",
    )
    args = ap.parse_args(argv)

    base = target_dir() / "baseline"
    if args.out is None:
        args.out = base / "results"
    base.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=base, prefix=f"{args.profile}-") as scratch:
        return measure(args, Path(scratch))


def measure(args, scratch):
    # Run probes against an independent source snapshot. Even interruption or
    # concurrent edits cannot cause cleanup to overwrite a developer's files.
    source = scratch / "source"
    source.mkdir()
    for entry in ("Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "README.md"):
        shutil.copyfile(ROOT / entry, source / entry)
    (source / ".cargo").mkdir()
    shutil.copyfile(ROOT / ".cargo/config.toml", source / ".cargo/config.toml")
    for entry in ("crates", "src", "ui", "content"):
        shutil.copytree(ROOT / entry, source / entry, ignore=shutil.ignore_patterns("target", "__pycache__"))
    probe = source / PROBE_RELATIVE
    target = scratch / "build"
    # Both directories: a configured build-dir would otherwise keep the "clean" build warm.
    env = dict(os.environ, CARGO_TARGET_DIR=str(target), CARGO_BUILD_BUILD_DIR=str(target))
    env["AOWW_PROBE_ROOT"] = str(source)
    env.setdefault("AOWW_DATA_DIR", str(ROOT / "game-data"))
    env.pop("CARGO_INCREMENTAL", None)
    if not env.get("AOWW_CACHE_DIR"):
        cache_dir = Path(tempfile.gettempdir()) / "aoww-baseline-cache"
        cache_dir.mkdir(parents=True, exist_ok=True)
        env["AOWW_CACHE_DIR"] = str(cache_dir)
    common = ["--locked", "--offline", "--profile", args.profile, *(["--jobs", str(args.jobs)] if args.jobs else [])]
    out = ROOT / args.out
    out.mkdir(parents=True, exist_ok=True)

    result = {
        "date": time.strftime("%Y-%m-%d"),
        "platform": platform.platform(),
        "cpus": os.cpu_count(),
        "profile": args.profile,
        "jobs": args.jobs or "default",
        "rustc": subprocess.run(["rustc", "-V"], cwd=ROOT, text=True, stdout=subprocess.PIPE).stdout.strip(),
        "commit": subprocess.run(["git", "rev-parse", "--short", "HEAD"], cwd=ROOT, text=True, stdout=subprocess.PIPE).stdout.strip(),
    }

    t0 = time.time()
    result["clean_lib_s"] = round(cargo(["build", "-p", "aoww-core", "--lib", "--timings", *common], env), 1)
    result["clean_lib_units_s"] = {k: round(v, 1) for k, v in timing_units(target, t0).items()}

    original = probe.read_bytes()
    try:
        def touch_rebuild(build):
            os.utime(probe, None)
            return cargo(build, env)

        def edit_rebuild(build, n):
            probe.write_bytes(original + f"\n#[allow(dead_code)]\nfn __baseline_probe_{n}() {{}}\n".encode())
            return cargo(build, env)

        lib = ["build", "-p", "aoww-core", "--lib", *common]
        chk = ["check", "-p", "aoww-core", "--lib", *common]
        test = ["test", "-p", "aoww-core", "--features", "test-support", "--test", "core_runtime", "--no-run", *common]

        result["touch_core_lib_s"] = [round(touch_rebuild(lib), 1) for _ in range(args.repeat)]
        result["edit_core_lib_s"] = [round(edit_rebuild(lib, i), 1) for i in range(args.repeat)]
        result["touch_check_core_s"] = [round(touch_rebuild(chk), 1) for _ in range(args.repeat)]
        result["edit_check_core_s"] = [round(edit_rebuild(chk, 200 + i), 1) for i in range(args.repeat)]

        probe.write_bytes(original)
        if args.time_passes:
            passes = measure_time_passes(common, env)
            if passes:
                result["time_passes_s"] = passes
            cargo(lib, env)

        t0 = time.time()
        result["clean_test_s"] = round(cargo([*test, "--timings"], env), 1)
        result["clean_test_units_s"] = {k: round(v, 1) for k, v in list(timing_units(target, t0).items())[:6]}
        result["edit_core_test_s"] = [round(edit_rebuild(test, 100 + i), 1) for i in range(args.repeat)]
    finally:
        probe.write_bytes(original)

    if not args.skip_runtime:
        def find_test_exe(test_cmd):
            target_name = test_cmd[test_cmd.index("--test") + 1]
            cargo(test_cmd, env)
            _, proc = run(["cargo", *test_cmd, "--message-format=json"], env, capture=True)
            for line in proc.stdout.splitlines():
                if line.startswith("{") and '"executable"' in line:
                    data = json.loads(line)
                    if (
                        data.get("target", {}).get("name") == target_name
                        and data["target"].get("kind") == ["test"]
                        and data.get("executable")
                        and data.get("profile", {}).get("test")
                    ):
                        return data["executable"]
            return None

        exe = find_test_exe(test)
        if exe:
            env_rt = dict(env, RUST_TEST_THREADS="1")

            def timed(binary, extra, *, record_counts=False):
                secs, p = run([binary, *extra], env_rt, capture=True)
                if p.returncode or not re.search(r"test result: ok\. [1-9]\d* passed", p.stdout):
                    raise SystemExit(f"test run failed: {binary} {extra}\n{p.stdout[-2000:]}")
                if record_counts:
                    match = re.search(r"^test result: ok\. (\d+) passed; 0 failed; (\d+) ignored;", p.stdout, re.M)
                    if not match:
                        raise SystemExit("missing core_runtime test counts")
                    counts = {"passed": int(match[1]), "ignored": int(match[2])}
                    if result.setdefault("core_runtime_counts", counts) != counts:
                        raise SystemExit("core_runtime inventory changed between samples")
                return round(secs, 3)

            day_test = test.copy()
            day_test[day_test.index("--test") + 1] = "sim_contracts"
            day_exe = find_test_exe(day_test)
            if not day_exe:
                raise SystemExit("sim_contracts test executable not found")
            result["runtime_synthetic_day_s"] = [timed(day_exe, [SYNTH_FILTER]) for _ in range(args.repeat + 2)]
            # Native mount tests need original-data for a local unpacked data directory.
            use_original_data = (
                args.original_data
                if args.original_data is not None
                else Path(env["AOWW_DATA_DIR"]).is_dir() and not (Path(env["AOWW_DATA_DIR"]) / "pack.txt").is_file()
            )
            try:
                full_exe = find_test_exe([*test, "--features", "original-data"]) if use_original_data else exe
                if not full_exe:
                    raise SystemExit("test executable not found for original-data core_runtime run")
                result["runtime_full_lib_s"] = [timed(full_exe, [], record_counts=True) for _ in range(args.repeat)]
            except SystemExit as err:
                result["runtime_full_lib_error"] = str(err).splitlines()[0]
        else:
            result["runtime_error"] = "test executable not found"

    (out / "baseline.json").write_text(json.dumps(result, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    (out / "baseline.md").write_text(render(result), encoding="utf-8")
    print(render(result))
    return 0


def med(xs):
    return f"{statistics.median(xs):.1f}" if xs else "-"


def render(r):
    rows = [
        f"- 環境：{r['platform']}，{r['cpus']} CPU，{r['rustc']}，profile `{r['profile']}`，jobs {r['jobs']}，commit {r['commit']}（{r['date']}）",
        "",
        "| 項目 | 秒（中位數） | 各次 |",
        "|---|---|---|",
        f"| 冷建置 aoww-core lib（含所有相依） | {r['clean_lib_s']} | {r['clean_lib_s']} |",
        f"| 只 touch sim.rs 後重建 core lib | {med(r['touch_core_lib_s'])} | {r['touch_core_lib_s']} |",
        f"| 改 sim.rs 一個函式後重建 core lib | {med(r['edit_core_lib_s'])} | {r['edit_core_lib_s']} |",
        *(
            [
                f"| 只 touch sim.rs 後 cargo check core lib | {med(r['touch_check_core_s'])} | {r['touch_check_core_s']} |",
                f"| 改 sim.rs 一個函式後 cargo check core lib | {med(r['edit_check_core_s'])} | {r['edit_check_core_s']} |",
            ]
            if "touch_check_core_s" in r and "edit_check_core_s" in r
            else []
        ),
        f"| 冷建置 core 測試執行檔（相依已建） | {r['clean_test_s']} | {r['clean_test_s']} |",
        f"| 改 sim.rs 後重建 core 測試執行檔 | {med(r['edit_core_test_s'])} | {r['edit_core_test_s']} |",
    ]
    if "runtime_synthetic_day_s" in r:
        rows += [
            f"| 合成世界 12×6 整引擎測試（4 模式×7 天×2） | {med(r['runtime_synthetic_day_s'])} | {r['runtime_synthetic_day_s']} |",
        ]
        if "runtime_full_lib_s" in r:
            rows.append(f"| `core_runtime` ({r['core_runtime_counts']['passed']} passed, {r['core_runtime_counts']['ignored']} ignored) | {med(r['runtime_full_lib_s'])} | {r['runtime_full_lib_s']} |")
        else:
            rows.append(f"| `core_runtime` 全部測試 | 未量測 | {r.get('runtime_full_lib_error', '')} |")
    rows += ["", "冷建置各 crate 耗時（秒，cargo --timings，單元會平行，不可相加）：", "", "| crate | 秒 |", "|---|---|"]
    rows += [f"| {k} | {v} |" for k, v in list(r["clean_lib_units_s"].items())[:12]]
    rows += ["", "核心測試執行檔冷建置最慢單元：", "", "| 單元 | 秒 |", "|---|---|"]
    rows += [f"| {k} | {v} |" for k, v in r["clean_test_units_s"].items()]
    if r.get("time_passes_s"):
        rows += ["", "aoww-core `-Z time-passes` 拆分（秒）：", "", "| pass | 秒 |", "|---|---|"]
        rows += [f"| {k} | {v} |" for k, v in r["time_passes_s"].items()]
    return "\n".join(rows) + "\n"


if __name__ == "__main__":
    sys.exit(main())
