#!/usr/bin/env python3
"""Single entry point for the project's development and validation tools.

  python scripts/aoww.py smoke [...]      test changed modules and packages
  python scripts/aoww.py sim-run [...]    checkpointed chronicle, optionally in background
  python scripts/aoww.py dev [...]        compile (default aoww/gui); also core, pdx, navy
  python scripts/aoww.py targeted [...]   explicit filtered tests or a synthetic --suite
  python scripts/aoww.py plan [...]       changed-file compilation scope (alias: affected)
  python scripts/aoww.py report DIR ...   merge targeted and quick selection records
  python scripts/aoww.py quick [...]      bounded synthetic regressions (--suite legacy|contracts)
  python scripts/aoww.py check            architecture, Clippy safety, documentation links, ruff/mypy and git diff --check
  python scripts/aoww.py ci [...]         run .github/workflows/ci.yml here, without GitHub (--dry-run: plan)
  python scripts/aoww.py validate CMD     formal build/test/exec/snapshot/full with receipts
  python scripts/aoww.py accept [...]     final acceptance of a candidate build (--dry-run: plan)
  python scripts/aoww.py clean [...]      report (or --apply remove) scratch under target/
  python scripts/aoww.py trim [...]       trim old incremental sessions
  python scripts/aoww.py desktop [-- ARGS]  build with desktop-fast and launch its executable
  python scripts/aoww.py market-audit LOG verify trade receipts and material balances from AOWW_MARKET_DAYS
  python scripts/aoww.py audit-tests      check workspace Rust source inclusion using Cargo dep-info
  python scripts/aoww.py coverage [...]   Rust test coverage report (cargo-llvm-cov, synthetic tests)
  python scripts/aoww.py baseline [...]   re-measure the compile-time / synthetic-runtime baseline
  python scripts/aoww.py perf-matrix      compare simulation throughput, tails and checksums
  python scripts/aoww.py determinism      bench checksums vs the recorded baseline (needs game data)
  python scripts/aoww.py perf [...]       fast headless build + bench for performance experiments (--release: final numbers)
  python scripts/aoww.py map-pack CMD     generated open-data map pack: status, build, validate, install, check

Each command keeps the options of the tool it runs; add --help after the
command to see them. With no command, dev runs.
"""
from __future__ import annotations

import json
import shlex
import subprocess
import tomllib
import sys
from concurrent.futures import Future, ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
ITERATE = ("dev", "core", "pdx", "navy", "targeted", "plan", "affected")
COMMANDS = ITERATE + ("smoke", "sim-run", "desktop", "audit-tests", "report", "quick", "check", "ci", "validate", "accept", "clean", "trim", "baseline", "determinism", "perf-matrix", "perf", "coverage",
                      "map-pack", "market-audit")
# Commands that read results or sources only and never run Cargo on this checkout.
NO_BUILD = ("audit-tests", "report", "check", "ci", "market-audit", "clean", "trim")


def _run_captured(cmd: list[str]) -> tuple[int, str, str]:
    result = subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True, encoding="utf-8", errors="replace")
    return result.returncode, result.stdout, result.stderr


def check(argv: list[str]) -> int:
    if argv:
        print("check takes no options", file=sys.stderr)
        return 2

    tasks: tuple[tuple[str, list[str]], ...] = (
        ("architecture", [sys.executable, str(ROOT / "scripts" / "check_architecture.py"), "--root", str(ROOT)]),
        ("clippy safety", [sys.executable, str(ROOT / "scripts" / "clippy_safety.py")]),
        ("documentation links", [sys.executable, str(ROOT / "scripts" / "check_doc_links.py"), "--root", str(ROOT)]),
        ("toolchain sync", [sys.executable, str(ROOT / "scripts" / "check_hygiene.py"), "--root", str(ROOT)]),
        ("python lint/types", [sys.executable, str(ROOT / "scripts" / "check_python.py"), "--root", str(ROOT), "--require"]),
        ("credits crate list", [sys.executable, str(ROOT / "scripts" / "rust_crate_licenses.py"), "--check"]),
        ("interface fonts", [sys.executable, str(ROOT / "scripts" / "build_fonts.py"), "--check-committed"]),
        ("git diff --check", ["git", "diff", "--check"]),
    )
    failed: list[str] = []
    with ThreadPoolExecutor(max_workers=len(tasks)) as pool:
        futures: list[tuple[str, Future[tuple[int, str, str]]]] = [
            (label, pool.submit(_run_captured, cmd)) for label, cmd in tasks
        ]
        for label, future in futures:
            code, stdout, stderr = future.result()
            if stdout:
                sys.stdout.write(stdout if stdout.endswith("\n") else stdout + "\n")
            if stderr:
                sys.stderr.write(stderr if stderr.endswith("\n") else stderr + "\n")
            if code:
                failed.append(label)
    print("check: " + ("FAIL: " + ", ".join(failed) if failed else "PASS"))
    return 1 if failed else 0


def desktop(args: list[str]) -> int:
    """Use the same final-link options as desktop-fast and run only Cargo's reported binary."""
    edit = args[:1] == ["--edit"]
    if edit:
        args = args[1:]
    if args and args[0] != "--":
        print("usage: python scripts/aoww.py desktop [--edit] [-- GAME_ARGS...]")
        return 0 if args in (["--help"], ["-h"]) else 2
    from validation_process import heavy_lane, resource_directory
    config = tomllib.loads((ROOT / ".cargo/config.toml").read_text(encoding="utf-8"))
    cmd = ["cargo", *shlex.split(config["alias"]["desktop-edit" if edit else "desktop-fast"])]
    cmd.insert(cmd.index("--"), "--message-format=json-render-diagnostics")
    with heavy_lane(resource_directory(ROOT), 1800):
        build = subprocess.run(cmd, cwd=ROOT, stdout=subprocess.PIPE, text=True, encoding="utf-8")
    if build.returncode:
        return build.returncode
    for line in build.stdout.splitlines():
        event = json.loads(line)
        if event["reason"] != "compiler-artifact" or not event.get("executable"):
            continue
        target = event["target"]
        if target["name"] == "aoww" and target["kind"] == ["bin"] and Path(target["src_path"]) == ROOT / "src/main.rs":
            return subprocess.run([event["executable"], *args[1:]], cwd=ROOT).returncode
    print("Cargo did not report the aoww launcher", file=sys.stderr)
    return 1


def main(argv: list[str] | None = None) -> int:
    argv = list(sys.argv[1:] if argv is None else argv)
    if argv and argv[0] in ("-h", "--help"):
        print(__doc__)
        return 0
    if argv and argv[0] not in COMMANDS and not argv[0].startswith("-"):
        print(f"unknown command {argv[0]!r}; see --help", file=sys.stderr)
        return 2
    command = argv.pop(0) if argv and argv[0] in COMMANDS else "dev"
    if command not in NO_BUILD:
        import build_paths
        if reason := build_paths.foreign_build_dir(ROOT):
            print(reason, file=sys.stderr)
            return 2
    if command == "desktop":
        return desktop(argv)
    if command == "smoke":
        import smoke
        return smoke.main(argv)
    if command == "sim-run":
        import sim_run
        return sim_run.main(argv)
    if command in ITERATE:
        import iterate
        return iterate.main([command, *argv])
    if command == "market-audit":
        import market_audit
        return market_audit.main(argv)
    if command == "report":
        import batch_report
        return batch_report.main(argv)
    if command == "quick":
        import quick_tests
        return quick_tests.main(argv)
    if command == "check":
        return check(argv)
    if command == "ci":
        import local_ci
        return local_ci.main(argv)
    if command == "validate":
        import validation
        saved = sys.argv
        try:
            sys.argv = ["validation.py", *argv]
            return validation.main()
        finally:
            sys.argv = saved
    if command == "accept":
        import final_accept
        return final_accept.main(argv)
    if command == "clean":
        import clean
        return clean.main(argv)
    if command in ("audit-tests", "coverage", "baseline", "determinism", "perf-matrix", "perf"):
        if "-h" in argv or "--help" in argv or (command == "coverage" and argv == ["--dry-run"]):
            return run_heavy_tool(command, argv)
        from validation_process import heavy_lane, resource_directory
        with heavy_lane(resource_directory(ROOT), 1800):
            return run_heavy_tool(command, argv)
    if command == "map-pack":
        import map_pack
        return map_pack.main(argv)
    import trim_incremental
    return trim_incremental.main(argv)


def run_heavy_tool(command: str, argv: list[str]) -> int:
    if command == "audit-tests":
        import audit_tests
        return audit_tests.main(argv)
    if command == "coverage":
        import coverage_report
        return coverage_report.main(argv)
    if command == "baseline":
        import measure_baseline
        return measure_baseline.main(argv)
    if command == "determinism":
        import determinism_matrix
        return determinism_matrix.main(argv)
    if command == "perf-matrix":
        import performance_matrix
        return performance_matrix.main(argv)
    if command == "perf":
        import perf_bench
        return perf_bench.main(argv)
    raise ValueError(command)


if __name__ == "__main__":
    sys.exit(main())
