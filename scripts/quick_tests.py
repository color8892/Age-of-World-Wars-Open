"""Bounded synthetic regressions; legacy covers App/private tests, contracts only public core APIs."""
from __future__ import annotations

import argparse
from dataclasses import dataclass
import json
import os
import subprocess
import sys
import time
from pathlib import Path

import validation as v
import build_paths
import batch_report

ROOT = Path(__file__).resolve().parents[1]
# Original quick coverage. The two runtime selectors below moved to the small
# integration target; all other selectors still exercise their original harness.
CASES = (
    ("aoww", "review_guard_"),
    ("aoww", "runner_midday_energy_error_rejects_paused_and_timed_advance_atomically"),
    ("aoww", "player_checkpoint_restart"),
    ("aoww-save-io", "file::tests::"),
    ("aoww-save-io", "trailer_tests::"),
    ("aoww-save-io", "error::unit_tests::"),
    ("aoww-core", "player_journal::tests::"),
    ("aoww-core", "save::"),
    ("aoww-core", "sim::command_result_tests::"),
    ("aoww-core", "script::condition_dispatch_tests::"),
    ("aoww-core", "synthetic_war_is_deterministic_across_thread_counts"),
    ("aoww-core", "a_world_saved_mid_war_simulates_identically_after_loading"),
)
MOVED_RUNTIME_SELECTORS = frozenset(selector for _, selector in CASES[-2:])


@dataclass(frozen=True)
class Selection:
    package: str
    selector: str
    target: str = "lib"
    minimum_tests: int = 1


# Minimum counts keep a partially lost module from silently shrinking coverage.
# Exact old/new test membership is documented in tests/public_contracts/README.md.
CONTRACT_CASES = (
    Selection("aoww-core", "commands::", "public_contracts", 2),
    Selection("aoww-core", "save_boundary::", "public_contracts", 2),
    Selection("aoww-core", "codec::", "public_contracts", 24),
    Selection("aoww-core", "runtime::", "public_contracts", 3),
)


PRIVATE_RUNTIME_TARGETS = {
    "script::condition_dispatch_tests::": "core_runtime",
    "player_journal::tests::": "country_runtime",
    "save::": "catalog_runtime",
    "sim::command_result_tests::": "world_runtime",
}


def selections(suite: str) -> tuple[Selection, ...]:
    if suite == "contracts":
        return CONTRACT_CASES
    if suite == "legacy":
        return tuple(Selection(package, selector, PRIVATE_RUNTIME_TARGETS.get(selector, "lib")) for package, selector in CASES
                     if selector not in MOVED_RUNTIME_SELECTORS) + CONTRACT_CASES
    raise ValueError(f"unknown quick suite: {suite}")


CONTRACT_CONTEXTS: dict[str, dict[str, tuple[str, ...]]] = {
    "isolated": {"packages": ("aoww-core",), "features": ("test-support",), "core_features": ("builtin-ai", "default", "test-support")},
    "app-gui": {"packages": ("aoww", "aoww-core"),
                "features": ("aoww/gui", "aoww-core/test-support"), "core_features": ("builtin-ai", "default", "test-support")},
    "app-real": {"packages": ("aoww", "aoww-core"),
                 "features": ("aoww/gui", "aoww/real-data-tests", "aoww-core/test-support"),
                 "core_features": ("builtin-ai", "default", "real-data-tests", "test-support")},
}


def cargo_command(case: Selection, jobs: int, offline: bool, build_context="isolated") -> list[str]:
    command = ["cargo", "test", "--locked", "--profile", "iterate", "--jobs", str(jobs)]
    if case.target == "lib":
        command += ["-p", case.package, "--no-default-features", "--lib"]
        if case.package == "aoww":
            command += ["--features", "gui"]
    elif case.package == "aoww-core" and case.target in PRIVATE_RUNTIME_TARGETS.values():
        command += ["-p", case.package, "--test", case.target, "--features", "test-support"]
    elif case.target == "public_contracts" and case.package == "aoww-core":
        if build_context not in CONTRACT_CONTEXTS:
            raise ValueError(f"unsupported build context: {build_context}")
        context = CONTRACT_CONTEXTS[build_context]
        for package in context["packages"]:
            command += ["-p", package]
        target = ["--test", "public_contracts", "--no-default-features"] if build_context != "isolated" else ["--test", "public_contracts"]
        command += target + ["--features", ",".join(context["features"])]
    else:
        raise ValueError(f"unsupported quick target: {case.package}/{case.target}")
    if offline:
        command += ["--offline"]
    return command + ["--no-run", "--message-format=json"]


def grouped_selections(cases, jobs, offline, build_context="isolated"):
    """Keep target/feature configurations separate and preserve their order."""
    groups = {}
    for case in cases:
        key = tuple(cargo_command(case, jobs, offline, build_context))
        groups.setdefault(key, []).append(case)
    return [(list(command), group) for command, group in groups.items()]


def test_executable(log, case, build_context="isolated", *, feature_evidence=None):
    if case.target == "lib":
        return v.cargo_artifact(log, "test", ROOT, case.package)["executable"]
    # A named integration harness is not the package's lib target. Match its
    # source as well as its target name so a dependency cannot supply it.
    expected = (ROOT / "crates" / case.package.removeprefix("aoww-") / "tests" / (case.target + ".rs")).resolve()
    artifacts = []
    compiler_artifacts = []
    for line in Path(log).read_text(encoding="utf-8").splitlines():
        try:
            event = json.loads(line)
        except ValueError:
            continue
        if not isinstance(event, dict) or event.get("reason") != "compiler-artifact":
            continue
        if not isinstance(event.get("target"), dict) or not isinstance(event.get("profile"), dict):
            raise ValueError("Malformed Cargo compiler artifact target/profile")
        if (not isinstance(event["target"].get("kind"), list)
                or not all(isinstance(kind, str) for kind in event["target"]["kind"])):
            raise ValueError("Malformed Cargo compiler artifact target kind")
        compiler_artifacts.append(event)
        if not isinstance(event.get("executable"), str) or not event["executable"]:
            continue
        target = event.get("target", {})
        if (event.get("profile", {}).get("test") is True and target.get("name") == case.target
                and "test" in target.get("kind", []) and isinstance(target.get("src_path"), str)
                and Path(target["src_path"]).resolve() == expected):
            artifacts.append(event)
    if len(artifacts) != 1:
        raise ValueError(f"Expected one {case.package}/{case.target} test executable, found {len(artifacts)}")
    artifact = artifacts[0]
    if build_context not in CONTRACT_CONTEXTS:
        raise ValueError(f"unsupported build context: {build_context}")
    expected_features = list(CONTRACT_CONTEXTS[build_context]["core_features"])
    actual_features = artifact.get("features")
    if feature_evidence is not None:
        feature_evidence["resolved_features"] = (sorted(actual_features)
            if isinstance(actual_features, list) and all(isinstance(name, str) for name in actual_features) else actual_features)
    if (not isinstance(actual_features, list) or not all(isinstance(name, str) for name in actual_features)
            or sorted(actual_features) != expected_features):
        raise ValueError(f"Unexpected {case.package}/{case.target} artifact features: expected {expected_features}, got {actual_features}")
    if build_context in {"app-gui", "app-real"}:
        harnesses = [row for row in compiler_artifacts if row.get("profile", {}).get("test") is True and row.get("executable")]
        if harnesses != [artifact]:
            raise ValueError(f"{build_context} must build exactly one test harness: Core public_contracts")
        for row in compiler_artifacts:
            target = row.get("target", {})
            if (set(target.get("kind", [])) & {"lib", "bin"}
                    and ((isinstance(row.get("manifest_path"), str) and Path(row["manifest_path"]).resolve() == ROOT / "Cargo.toml")
                         or target.get("name") == "aoww")):
                raise ValueError(f"{build_context} unexpectedly built an App library/binary target")
    source = (ROOT / "crates/core/src/lib.rs").resolve()
    cores = [row for row in compiler_artifacts if row.get("profile", {}).get("test") is False
             and row["target"].get("name") == "aoww_core" and row["target"].get("kind") == ["lib"]
             and isinstance(row["target"].get("src_path"), str) and Path(row["target"]["src_path"]).resolve() == source
             and row.get("executable") is None]
    if len(cores) != 1:
        raise ValueError(f"Expected one production Core library artifact, found {len(cores)}")
    core = cores[0]
    if feature_evidence is not None:
        feature_evidence["production_core_artifact"] = core
        feature_evidence["resolved_core_features"] = core.get("features")
    manifest = (ROOT / "crates/core/Cargo.toml").resolve()
    if (not isinstance(core.get("manifest_path"), str) or Path(core["manifest_path"]).resolve() != manifest
            or not isinstance(core.get("package_id"), str) or not core["package_id"]
            or core["package_id"] != artifact.get("package_id")
            or not isinstance(artifact.get("manifest_path"), str) or Path(artifact["manifest_path"]).resolve() != manifest):
        raise ValueError("production Core and contracts must belong to the same workspace Core package")
    if (not isinstance(core.get("features"), list) or not all(isinstance(name, str) for name in core["features"])
            or sorted(core["features"]) != expected_features):
        raise ValueError(f"Unexpected production Core artifact features: expected {expected_features}, got {core.get('features')}")
    if not isinstance(core.get("fresh"), bool):
        raise ValueError("production Core artifact must report Cargo fresh status")
    files = core.get("filenames")
    if (not isinstance(files, list) or not all(isinstance(name, str) for name in files)
            or not any(name.endswith(".rlib") for name in files) or not any(name.endswith(".rmeta") for name in files)):
        raise ValueError("production Core artifact must include rlib and rmeta")
    identities = []
    for name in files:
        path = Path(name)
        if not path.is_absolute() or not path.is_file():
            raise ValueError(f"production Core artifact is not an absolute regular file: {name}")
        row = {"path": name, "bytes": path.stat().st_size}
        if build_context == "app-real":
            row["sha256"] = v.file_hash(path)
        identities.append(row)
    if feature_evidence is not None:
        feature_evidence["production_core_files"] = identities
    return artifact["executable"]


def run_group(command, cases, out, env, build_context="isolated"):
    out.mkdir(parents=True)
    record = {"state": "FAIL", "package": cases[0].package, "target": cases[0].target,
              "processes": [], "per_filter": {}, "selected_names": [], "selectors": [case.selector for case in cases]}

    record.update(batch_report.metadata(command, env))

    def process(command, phase, echo=False):
        print("+ " + subprocess.list2cmdline(command), flush=True)
        result = v.measured(command, ROOT, out, phase, env=env, timeout=1200)
        record["processes"].append(dict(result, phase=phase))
        output = "\n".join((out / (phase + suffix)).read_text(encoding="utf-8", errors="replace")
                           for suffix in (".stdout.log", ".stderr.log"))
        if echo or result["exit_code"]:
            print(output, flush=True)
        if result["exit_code"]:
            raise ValueError(f"{phase} failed (exit {result['exit_code']}); see {out}")
        return output

    try:
        if cases[0].target == "public_contracts":
            record["build_context"] = build_context
            record["selected_packages"] = [command[i+1] for i, value in enumerate(command) if value == "-p"]
            record["requested_features"] = command[command.index("--features") + 1].split(",")
        process(command, "build")
        if cases[0].target == "public_contracts":
            binary = test_executable(out / "build.stdout.log", cases[0], build_context, feature_evidence=record)
        else:
            binary = test_executable(out / "build.stdout.log", cases[0])
        record["binary"] = binary

        def listed(phase, ignored=False):
            output = process(v.test_discovery_command(binary, [case.selector for case in cases],
                             ignored=ignored, exact=False, allow_all=False), phase)
            return {line.removesuffix(": test") for line in output.splitlines() if line.endswith(": test")}

        available = listed("list-tests")
        ignored = listed("list-ignored", True)
        minimums = {}
        for case in cases:
            minimums[case.selector] = max(case.minimum_tests, minimums.get(case.selector, 0))
        selection = v.select_test_names(available, ignored, minimums, minimums=minimums)
        record.update(selection)
        names = selection["selected_names"]
        run_command = [binary, *names, "--exact", "--test-threads=4"]
        units = len(subprocess.list2cmdline(run_command).encode("utf-16-le")) // 2 + 1
        if units > 30000:
            raise ValueError(f"Selected test command is too large ({units} UTF-16 units); narrow the suite")
        output = process(run_command, "tests", echo=True)
        if not v.test_output_ok(output, expected=len(names), expected_ignored=0):
            raise ValueError("Selected tests did not all pass with zero ignored tests")
        record.update(state="PASS", passed=len(names))
        return record
    except BaseException as error:
        record["error"] = f"{type(error).__name__}: {error}"
        raise
    finally:
        v.write_json(out / "selection.json", record)


def utf8_console(*streams) -> None:
    """Cargo output is UTF-8; a CP950 console must not abort the run while echoing it."""
    for stream in streams:
        if hasattr(stream, "reconfigure"):
            stream.reconfigure(encoding="utf-8", errors="replace")


def main(argv: list[str] | None = None) -> int:
    utf8_console(sys.stdout, sys.stderr)
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--suite", choices=("legacy", "contracts"), default="legacy",
                        help="legacy: complete previous quick coverage plus extracted contracts (default); "
                             "contracts: public core APIs only, excludes App/GUI and private core tests")
    parser.add_argument("--jobs", type=int, default=4)
    parser.add_argument("--offline", action="store_true")
    parser.add_argument("--build-context", choices=CONTRACT_CONTEXTS, default=None,
                        help="default: app-gui for legacy, isolated for contracts; explicit isolated retains the old legacy build config. "
                             "app-gui reuses a warm App GUI dependency graph; app-real aligns App gui+real-data (contracts suite only). "
                             "Cold/stale Core may compile. Context changes only public_contracts builds, not selected tests")
    parser.add_argument("--build-dir", help="literal Cargo intermediate directory; claim a new/empty or already owned path")
    parser.add_argument("--out", help="new evidence directory inside target/ (default: a fresh quick-test batch)")
    args = parser.parse_args(argv)
    if args.jobs < 1:
        parser.error("--jobs must be positive")
    build_context = args.build_context or ("app-gui" if args.suite == "legacy" else "isolated")
    if args.suite != "contracts" and build_context == "app-real":
        parser.error("--build-context app-real requires --suite contracts")
    cases = selections(args.suite)
    out = (Path(args.out) if args.out else ROOT / "target/validation/quick" / f"{args.suite}-{time.time_ns()}").resolve()
    if not out.is_relative_to((ROOT / "target").resolve()) or out == (ROOT / "target").resolve():
        parser.error("--out must be inside this checkout's target directory")
    if out.exists():
        parser.error("--out already exists; use a new directory to preserve evidence")
    if args.suite == "contracts":
        print("Contracts scope: public core command/save/codec/runtime APIs only; "
              "App/GUI, private script dispatch, journal decoding and team panic tests NOT_RUN.", flush=True)
    else:
        print("Legacy scope: previous App/private core quick coverage plus all extracted public contracts.", flush=True)
    out.mkdir(parents=True)
    tmp = out / "tmp"
    tmp.mkdir()
    env = os.environ.copy()
    removed_environment = ["CARGO_INCREMENTAL"] if "CARGO_INCREMENTAL" in env else []
    env.pop("CARGO_INCREMENTAL", None)
    for key in ("AOWW_DATA_DIR", "AOWW_REQUIRE_DATA", "AOWW_PACK", "AOWW_PACKS_DIR"):
        if env.pop(key, None) is not None:
            removed_environment.append(key)
    env.update(TMP=str(tmp), TEMP=str(tmp))
    report = {"state": "FAIL", "suite": args.suite, "groups": [], "selectors": len(cases),
              "requested_build_context": args.build_context, "build_context": build_context,
              "unset_environment": removed_environment,
              "not_run": ["complete workspace tests", "source/data identity checks", "Release/desktop/long acceptance"]}
    try:
        build_dir = build_paths.select_build_dir(ROOT, args.build_dir, environ=env)
        report["build_dir"] = build_dir
        if build_dir["environment_value"] is not None:
            env["CARGO_BUILD_BUILD_DIR"] = build_dir["environment_value"]
        with v.heavy_lane(v.resource_directory(ROOT), 600):
            if build_dir["source"] == "cli":
                build_paths.claim_build_dir(ROOT, build_dir["value"])
            for index, (command, group) in enumerate(grouped_selections(cases, args.jobs, args.offline, build_context), 1):
                if build_context == "isolated":
                    record = run_group(command, group, out / f"group-{index}", env)
                else:
                    record = run_group(command, group, out / f"group-{index}", env, build_context)
                report["groups"].append(record)
        report.update(state="PASS", passed=sum(group["passed"] for group in report["groups"]))
        print(f"Quick {args.suite} regressions: {report['passed']} unique target/test pairs passed; "
              f"{len(cases)} nonempty selectors; {len(report['groups'])} build/test groups; evidence: {out}", flush=True)
        return 0
    except (ValueError, OSError, TimeoutError, subprocess.TimeoutExpired) as error:
        report["error"] = f"{type(error).__name__}: {error}"
        print(f"FAIL: {error}; evidence: {out}", file=sys.stderr)
        return 1
    finally:
        v.write_json(out / "summary.json", report)


if __name__ == "__main__":
    raise SystemExit(main())
