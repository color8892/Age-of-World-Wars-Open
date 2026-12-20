"""Detect Rust files absent from Cargo's workspace test build for the current platform."""
from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]


def included_sources(root: Path, messages: str) -> set[Path]:
    """Read only dep-info for this invocation, including fresh artifacts."""
    seen: set[Path] = set()
    finished = False
    for line in messages.splitlines():
        event = json.loads(line)
        if event["reason"] == "build-finished":
            finished = event["success"]
        if event["reason"] == "compiler-message":
            print(event["message"]["rendered"], file=sys.stderr)
        if event["reason"] != "compiler-artifact":
            continue
        target = event["target"]
        if not Path(target["src_path"]).is_relative_to(root) or "custom-build" in target["kind"]:
            continue
        artifact = Path(event["filenames"][0])
        stem = artifact.stem
        if stem.startswith("lib" + target["name"] + "-"):
            stem = stem[3:]
        dep = artifact.with_name(stem + ".d")
        # rustc writes an empty rule per dependency. Avoid splitting Windows
        # drive letters or paths containing spaces in the main Makefile rule.
        for rule in dep.read_text(encoding="utf-8").splitlines():
            if rule.endswith(".rs:") and not rule.startswith("#"):
                seen.add(root / os.path.normpath(rule[:-1].replace("\\ ", " ")))
    if not finished or not seen:
        raise ValueError("missing successful Cargo build or Rust dependency records")
    return seen


def inline_inventory(root: Path, sources: set[Path]) -> list[tuple[int, str]]:
    """Count literal test attributes in files read by the production build."""
    rows = []
    for path in sources:
        if path.suffix != ".rs" or not path.is_relative_to(root):
            continue
        relative = path.relative_to(root)
        if relative.parts[0] not in {"crates", "src"}:
            continue
        count = len(re.findall(r"^[ \t]*#\[test\]", path.read_text(encoding="utf-8"), re.MULTILINE))
        if count:
            rows.append((count, relative.as_posix()))
    return sorted(rows, key=lambda row: (-row[0], row[1]))


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--inventory", action="store_true", help="also list inline test candidates in GUI production libraries")
    args = parser.parse_args(argv)
    base = ["cargo", "check", "--locked", "--offline", "--profile", "iterate", "--workspace", "--message-format=json"]
    # Check the launcher as a real binary. Its empty test harness is disabled.
    command = base + ["--all-features", "--tests", "--bins"]
    try:
        result = subprocess.run(command, cwd=ROOT, stdout=subprocess.PIPE, encoding="utf-8")
        seen = included_sources(ROOT, result.stdout)
        if result.returncode:
            return result.returncode
        if args.inventory:
            normal = base + ["--lib", "--no-default-features", "--features", "gui,accessibility"]
            built = subprocess.run(normal, cwd=ROOT, stdout=subprocess.PIPE, encoding="utf-8")
            production = included_sources(ROOT, built.stdout)
            rows = inline_inventory(ROOT, production)
            for count, relative_name in rows:
                print(f"{count:4}  {relative_name}")
            print(f"Production libraries: {len(rows)} files with {sum(n for n, _ in rows)} literal #[test] attributes.")
    except (OSError, ValueError, KeyError, IndexError) as error:
        print(f"Cannot verify Rust test sources: {error}", file=sys.stderr)
        return 1
    files = {path for folder in ("crates", "src", "tests") for path in (ROOT / folder).rglob("*.rs")}
    missing = files - seen
    for path in sorted(missing):
        print(f"Not included: {path.relative_to(ROOT)}")
    print(f"Workspace test and binary checks include {len(files - missing)}/{len(files)} Rust source files.")
    return int(bool(missing))


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
