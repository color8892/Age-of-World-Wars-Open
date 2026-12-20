#!/usr/bin/env python3
"""Rust test coverage report (synthetic tests only, no game data needed).

  python scripts/aoww.py coverage                 run the tests under cargo-llvm-cov and report
  python scripts/aoww.py coverage --from-json F   only re-summarise an existing llvm-cov JSON export

The run uses the same synthetic library and integration tests CI runs (`--tests`, proprietary-data
cases stay ignored), so the numbers say what the data-free suite protects. It
never changes Rust source. Output goes to `target/coverage/` (override with
--out): `coverage.json` (raw llvm-cov export), `summary.json` and `report.md`
(per crate, per module, and the least-covered modules to test first).

Requires `cargo install cargo-llvm-cov --locked` and
`rustup component add llvm-tools-preview` (see docs/development.md#coverage).
"""
from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_OUT = ROOT / "target" / "coverage"
# Test-only sources: they only run tests, so they are not modules worth covering.
TEST_FILE = re.compile(r"(^|/)(tests?|benches|examples)(/|$)|(^|/)tests_[^/]*(\.rs|/)|(_tests?|_test_support|test_support|_test_fixture|_test_helpers)\.rs$")
LEAF_EXCLUDE = ("aoww",)  # the App crate needs the GUI feature set; opt in with --app


def normalise(path: str, root: Path = ROOT) -> str:
    """Repository-relative path with forward slashes (llvm-cov emits absolute OS paths)."""
    text = path.replace("\\", "/")
    prefix = str(root).replace("\\", "/").rstrip("/") + "/"
    return text[len(prefix):] if text.startswith(prefix) else text


FILES_KEPT = 100  # per-file rows kept in summary.json
SPLIT_OVER = 40  # a top-level directory with more files than this is reported one level deeper


def classify(rel: str, split: frozenset = frozenset()) -> tuple[str, str] | None:
    """Return (crate, module) for a source file, or None if it is not first-party source.

    Module = first path component under src/ (file stem or directory); directories in
    `split` (crate/dir) use two components, so a 300-file `core/sim` is not one row.
    """
    parts = rel.split("/")
    if parts[0] == "crates" and len(parts) > 3 and parts[2] == "src":
        crate, inner = parts[1], parts[3:]
    elif parts[0] == "src":
        crate, inner = "app", parts[1:]
    else:
        return None
    if TEST_FILE.search(rel):
        return None
    # Module = the first path component under src/ (a file stem or a directory).
    stem = [c[:-3] if c.endswith(".rs") else c for c in inner]
    if len(stem) > 1 and f"{crate}/{stem[0]}" in split:
        return crate, f"{stem[0]}/{stem[1]}"
    return crate, stem[0]


def _pct(covered: int, count: int) -> float:
    return 100.0 * covered / count if count else 100.0


def _empty() -> dict:
    return {"lines": [0, 0], "functions": [0, 0], "regions": [0, 0], "files": 0}


def _add(bucket: dict, summary: dict) -> None:
    for key in ("lines", "functions", "regions"):
        bucket[key][0] += summary[key]["covered"]
        bucket[key][1] += summary[key]["count"]
    bucket["files"] += 1


def summarise(export: dict, root: Path = ROOT) -> dict:
    """Aggregate an llvm-cov JSON export into per-crate and per-module totals."""
    crates: dict[str, dict] = {}
    modules: dict[tuple[str, str], dict] = {}
    files = export["data"][0]["files"]
    sizes: dict[str, set] = {}
    for entry in files:
        key = classify(normalise(entry["filename"], root))
        if key is not None:
            sizes.setdefault(f"{key[0]}/{key[1]}", set()).add(entry["filename"])
    split = frozenset(k for k, v in sizes.items() if len(v) > SPLIT_OVER)
    file_rows: list[dict] = []
    for entry in files:
        key = classify(normalise(entry["filename"], root), split)
        if key is None:
            continue
        _add(crates.setdefault(key[0], _empty()), entry["summary"])
        _add(modules.setdefault(key, _empty()), entry["summary"])
        covered, count = entry["summary"]["lines"]["covered"], entry["summary"]["lines"]["count"]
        file_rows.append({"name": normalise(entry["filename"], root), "lines": count, "uncovered_lines": count - covered,
                          "line_pct": round(_pct(covered, count), 2)})

    def rows(source):
        out = []
        for name, b in source.items():
            lines, funcs, regions = b["lines"], b["functions"], b["regions"]
            out.append({
                "name": name if isinstance(name, str) else "/".join(name),
                "files": b["files"],
                "lines": lines[1],
                "uncovered_lines": lines[1] - lines[0],
                "line_pct": round(_pct(*lines), 2),
                "function_pct": round(_pct(*funcs), 2),
                "region_pct": round(_pct(*regions), 2),
            })
        return out

    crate_rows = sorted(rows(crates), key=lambda r: r["name"])
    module_rows = rows(modules)
    total = _empty()
    for b in crates.values():
        for metric in ("lines", "functions", "regions"):
            total[metric][0] += b[metric][0]
            total[metric][1] += b[metric][1]
    # Most uncovered lines first: a big module at 40% matters more than a tiny one at 0%.
    priority = sorted(
        (m for m in module_rows if m["uncovered_lines"] > 0),
        key=lambda m: (-m["uncovered_lines"], m["name"]),
    )
    return {
        "total": {
            "lines": total["lines"][1],
            "line_pct": round(_pct(*total["lines"]), 2),
            "function_pct": round(_pct(*total["functions"]), 2),
            "region_pct": round(_pct(*total["regions"]), 2),
        },
        "crates": crate_rows,
        "modules": sorted(module_rows, key=lambda m: m["name"]),
        "priority": priority,
        # The largest gaps by file, so a module-level number can be turned into a concrete list.
        "files_priority": sorted((f for f in file_rows if f["uncovered_lines"] > 0),
                                 key=lambda f: (-f["uncovered_lines"], f["name"]))[:FILES_KEPT],
    }


def _table(rows: list[dict], header: str) -> list[str]:
    lines = [f"| {header} | Files | Lines | Uncovered | Line % | Function % | Region % |",
             "|---|---:|---:|---:|---:|---:|---:|"]
    for r in rows:
        lines.append(f"| `{r['name']}` | {r['files']} | {r['lines']} | {r['uncovered_lines']} "
                     f"| {r['line_pct']:.1f} | {r['function_pct']:.1f} | {r['region_pct']:.1f} |")
    return lines


def render(summary: dict, top: int = 25, top_files: int = 40) -> str:
    t = summary["total"]
    out = ["# Test coverage report", "",
           "Synthetic library and integration tests (no game data). Test-only sources are excluded. "
           "Line % is the headline figure; Function % and Region % are llvm-cov's.", "",
           f"**Total: {t['line_pct']:.1f}% lines** ({t['lines']} lines), "
           f"{t['function_pct']:.1f}% functions, {t['region_pct']:.1f}% regions.", "",
           "## Per crate", ""]
    out += _table(summary["crates"], "Crate")
    out += ["", f"## Test first: top {top} modules by uncovered lines", "",
            "Ranked by absolute uncovered lines, so a large half-covered module "
            "outranks a tiny empty one. Module = first path component under `src/`; directories over 40 files are split one level deeper.", ""]
    out += _table(summary["priority"][:top], "Crate/module")
    out += ["", f"## Test first: top {top_files} files by uncovered lines", "",
            "The same ranking one level down: the files that make up the module gaps above.", "",
            "| File | Lines | Uncovered | Line % |", "|---|---:|---:|---:|"]
    for f in summary.get("files_priority", [])[:top_files]:
        out.append(f"| `{f['name']}` | {f['lines']} | {f['uncovered_lines']} | {f['line_pct']:.1f} |")
    out += ["", "## Per module", ""]
    out += _table(summary["modules"], "Crate/module")
    return "\n".join(out) + "\n"


def cargo_env(environ=None):
    """Pin intermediates to the checkout's target for instrumented builds.

    cargo-llvm-cov does not read a Cargo config `include`, so with a configured
    build-dir it would clean and instrument the normal cache, then look elsewhere.
    """
    env = dict(os.environ if environ is None else environ)
    env.setdefault("CARGO_BUILD_BUILD_DIR", str(ROOT / "target"))
    return env


def cargo_command(args: argparse.Namespace, export: Path) -> list[str]:
    cmd = ["cargo", "llvm-cov", "test", "--locked", "--tests", "--profile", "iterate",
           "--jobs", str(args.jobs), "--json", "--output-path", str(export)]
    if args.package:
        for p in args.package:
            cmd += ["-p", p]
    else:
        cmd += ["--workspace"]
        if not args.app:
            cmd += ["--exclude", *LEAF_EXCLUDE]
    features = ["gui", "accessibility"] if args.app else []
    if not args.package or "aoww-core" in args.package:
        features.append("aoww-core/test-support")
    if args.app:
        cmd += ["--no-default-features"]
    if features:
        cmd += ["--features", ",".join(features)]
    return cmd


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(description="Rust test coverage report (synthetic tests).")
    ap.add_argument("--out", type=Path, default=DEFAULT_OUT, help="output directory (default target/coverage)")
    ap.add_argument("--from-json", type=Path, help="summarise this llvm-cov JSON export instead of running tests")
    ap.add_argument("--package", "-p", action="append", help="limit to a package (repeatable)")
    ap.add_argument("--app", action="store_true", help="also cover the App crate (builds the GUI feature set)")
    ap.add_argument("--jobs", type=int, default=16, help="cargo --jobs (default 16)")
    ap.add_argument("--top", type=int, default=25, help="modules listed in the test-first table")
    ap.add_argument("--dry-run", action="store_true", help="print the cargo command and exit")
    args = ap.parse_args(argv)

    out: Path = args.out
    export = args.from_json
    if export is None:
        export = out / "coverage.json"
        cmd = cargo_command(args, export)
        if args.dry_run:
            print(json.dumps(cmd))
            return 0
        if shutil.which("cargo") is None or subprocess.run(
                ["cargo", "llvm-cov", "--version"], capture_output=True, cwd=ROOT).returncode:
            print("cargo-llvm-cov is missing: cargo install cargo-llvm-cov --locked && "
                  "rustup component add llvm-tools-preview", file=sys.stderr)
            return 2
        out.mkdir(parents=True, exist_ok=True)
        code = subprocess.run(cmd, cwd=ROOT, env=cargo_env()).returncode
        if code:
            print(f"coverage: cargo llvm-cov failed ({code}); a failing test also fails the run", file=sys.stderr)
            return code
    summary = summarise(json.loads(export.read_text(encoding="utf-8")))
    out.mkdir(parents=True, exist_ok=True)
    (out / "summary.json").write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")
    (out / "report.md").write_text(render(summary, args.top), encoding="utf-8")
    t = summary["total"]
    print(f"coverage: {t['line_pct']:.1f}% lines over {t['lines']} lines; report: {out / 'report.md'}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
