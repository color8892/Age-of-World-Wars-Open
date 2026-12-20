"""Merge explicit targeted/quick batch directories without counting reruns twice."""
import argparse
import json
from pathlib import Path
import subprocess
import tomllib

from validation_manifest import write_json

ROOT = Path(__file__).resolve().parents[1]


def metadata(command, env):
    def flag(name, fallback):
        return command[command.index(name) + 1] if name in command else fallback

    try:
        revision = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT,
                                           text=True, stderr=subprocess.DEVNULL).strip()
    except (OSError, subprocess.CalledProcessError):
        revision = "unknown"
    version = tomllib.loads((ROOT / "Cargo.toml").read_text("utf8"))["package"]["version"]
    return dict(version=version, base_revision=revision, profile=flag("--profile", "test"),
                features=flag("--features", "").replace(",", " ").split(),
                data_mode="required" if env.get("AOWW_REQUIRE_DATA") == "1" else "synthetic")


def merge(paths):
    files = set()
    for path in paths:
        found = set(path.rglob("selection.json")) if path.is_dir() else {path}
        if not found:
            raise ValueError(f"No selection records under {path}")
        files.update(p.resolve() for p in found)
    batches = []
    passed = set()
    for path in sorted(files):
        row = json.loads(path.read_text("utf8"))
        names = row["selected_names"]
        if row["state"] not in ("PASS", "FAIL") or not isinstance(names, list) or (
                row["state"] == "PASS" and not names) or not all(isinstance(n, str) and n for n in names):
            raise ValueError(f"Invalid selection in {path}")
        batch = {k: row[k] for k in ("package", "target", "state", "version", "base_revision",
                                     "profile", "features", "data_mode")}
        ignored = sorted({n for item in row["per_filter"].values() for n in item["ignored"]})
        batch.update(source=str(path), selected=len(set(names)), error=row.get("error"),
                     ignored={n: "libtest #[ignore] excluded during discovery" for n in ignored},
                     seconds=sum(p["duration_seconds"] for p in row["processes"]))
        batches.append(batch)
        if row["state"] == "PASS":
            passed.update((row["package"], row["target"], n) for n in names)
    return dict(state="PASS" if batches and all(b["state"] == "PASS" for b in batches) else "FAIL",
                batches=batches, unique_passed=len(passed), passed_cases=sorted(passed))


def main(argv):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("paths", type=Path, nargs="+")
    parser.add_argument("--out", type=Path, default=ROOT / "target/verification/batches.json")
    args = parser.parse_args(argv)
    try:
        report = merge(args.paths)
        write_json(args.out, report)
    except (KeyError, TypeError, ValueError, OSError) as error:
        parser.error(f"Expected current selection.json records: {error}")
    print(f"{report['state']}  {report['unique_passed']} unique passes  {args.out}")
    return int(report["state"] != "PASS")
