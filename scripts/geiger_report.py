#!/usr/bin/env python3
"""Unsafe-code report for dependencies, with a ratchet (cargo-geiger).

Our own crates forbid `unsafe` through `[workspace.lints]`; this script covers the
third-party code that ends up in the Windows build. It runs

    cargo geiger --locked --target x86_64-pc-windows-msvc --output-format Json

counts every unsafe function, expression, impl, trait and method per package (used and
unused code alike, so the number does not depend on the host that runs it), and compares
the result with scripts/geiger_baseline.json:

* a package that is not in the baseline and has any unsafe code fails,
* a package whose count rose above the baseline fails (a version bump that adds unsafe),
* a lower count passes; refresh the baseline with --update so the ratchet only tightens.

Workspace crates are not taken from geiger (it also scans the build output folder under the
root package). They are checked directly: the workspace must set `unsafe_code = "forbid"`,
every member must inherit it, and no source file may contain the `unsafe` keyword.

Install the tool with `cargo install cargo-geiger --version 0.14.0 --locked`.
"""
import argparse
import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
BASELINE = Path(__file__).with_name("geiger_baseline.json")
TARGET = "x86_64-pc-windows-msvc"
SKIP_DIRS = {"target", ".git", "game-data", "node_modules"}

_STRIP = re.compile(
    r'//[^\n]*|/\*.*?\*/|b?r(#*)".*?"\1|b?"(?:\\.|[^"\\])*"|\'(?:\\.|[^\'\\\n])\'', re.S
)
_UNSAFE = re.compile(r"\bunsafe\b")


def package_unsafe_count(unsafety):
    return sum(counts["unsafe_"] for part in ("used", "unused") for counts in unsafety[part].values())


def parse_report(stdout):
    """{`name version`: unsafe count} for registry/git packages, from geiger's JSON."""
    start = stdout.index('{"packages"')
    report = json.loads(stdout[start:].splitlines()[0])
    counts = {}
    for entry in report["packages"]:
        ident = entry["package"]["id"]
        source = ident["source"]
        if isinstance(source, dict) and "Path" in source or source == "Path":
            continue  # workspace crates: checked by workspace_findings
        key = f"{ident['name']} {ident['version']}"
        counts[key] = max(counts.get(key, 0), package_unsafe_count(entry["unsafety"]))
    return dict(sorted(counts.items()))


def regressions(current, baseline):
    return {k: (baseline.get(k, 0), v) for k, v in current.items() if v > baseline.get(k, 0)}


def strip_comments_and_strings(text):
    return _STRIP.sub(" ", text)


def has_unsafe_keyword(text):
    return bool(_UNSAFE.search(strip_comments_and_strings(text)))


def workspace_findings(root):
    findings = []
    manifest = (root / "Cargo.toml").read_text(encoding="utf-8")
    if not re.search(r'^unsafe_code\s*=\s*"forbid"', manifest, re.M):
        findings.append("Cargo.toml: [workspace.lints] must set unsafe_code = \"forbid\"")
    for cargo in sorted(root.glob("crates/*/Cargo.toml")):
        if not re.search(r"^\[lints\]\s*\nworkspace\s*=\s*true", cargo.read_text(encoding="utf-8"), re.M):
            findings.append(f"{cargo.relative_to(root).as_posix()}: missing `[lints] workspace = true`")
    for path in sorted(root.rglob("*.rs")):
        if SKIP_DIRS.intersection(path.relative_to(root).parts):
            continue
        if has_unsafe_keyword(path.read_text(encoding="utf-8", errors="replace")):
            findings.append(f"{path.relative_to(root).as_posix()}: contains the `unsafe` keyword")
    return findings


def measure(root):
    command = ["cargo", "geiger", "--locked", "--target", TARGET, "--manifest-path", str(root / "Cargo.toml"),
               "--output-format", "Json"]
    result = subprocess.run(command, cwd=root, capture_output=True, text=True)
    if result.returncode != 0:
        sys.stderr.write(result.stderr)
        raise SystemExit(result.returncode)
    return parse_report(result.stdout)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--update", action="store_true", help="rewrite the baseline from this run")
    parser.add_argument("--top", type=int, default=10, help="how many of the heaviest packages to print")
    args = parser.parse_args()
    bad = workspace_findings(ROOT)
    for finding in bad:
        print(f"WORKSPACE {finding}")
    current = measure(ROOT)
    unsafe = {k: v for k, v in current.items() if v}
    print(f"{len(current)} dependency packages, {len(unsafe)} contain unsafe code, {sum(unsafe.values())} unsafe items in total")
    for key, count in sorted(unsafe.items(), key=lambda kv: -kv[1])[: args.top]:
        print(f"  {count:>9}  {key}")
    if args.update:
        BASELINE.write_text(json.dumps(unsafe, indent=2) + "\n", encoding="utf-8")
        print(f"baseline updated: {len(unsafe)} packages")
        return 1 if bad else 0
    baseline = json.loads(BASELINE.read_text(encoding="utf-8"))
    worse = regressions(current, baseline)
    for key, (old, new) in sorted(worse.items()):
        print(f"REGRESSION {key}: {old} -> {new} (review the dependency, then run --update)")
    return 1 if worse or bad else 0


if __name__ == "__main__":
    raise SystemExit(main())
