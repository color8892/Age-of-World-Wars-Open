"""Local, standard-library validation artifacts and resource scheduling.

Receipts are evidence, not permission to skip required acceptance. No data cache.
"""
from __future__ import annotations

import argparse
from concurrent.futures import ThreadPoolExecutor
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import threading
import time
import tomllib

# Moved out of this module; re-exported so `validation.X` keeps working for callers and tests.
from validation_manifest import (  # noqa: F401
    SCHEMA,
    DERIVED_SOURCE_FILES,
    EXCLUDED,
    digest,
    file_hash,
    write_json,
    SIMULATION_ROOTS,
    effective_data_scope,
    paths_under,
    manifest,
    content_identity,
    snapshot_record,
    manifest_changes,
    stale_changes,
    _rust_input_references,
    compilation_manifest,
    _reject_derived_source_reference,
    source_manifest,
    external_config,
)
from validation_process import (  # noqa: F401
    resource_directory,
    ResourceLock,
    process_parents,
    inherited_lease,
    heavy_lane,
    memory_sample,
    hardware,
    kill_owned_tree,
    measured,
)
from validation_parse import (
    parse_test_results,
    cargo_artifact,
    _feature_tokens,
    test_output_ok,
    validate_test_filters,
    test_discovery_command,
    listed_test_names,
    select_test_names,
    parse_libtest_json,
    isolated_names,
    merged_suite_report,
    parse_bench_checkpoints,
)
import build_paths
from isolated_tests import CORE_ISOLATED_TESTS
from validation_archive import (  # noqa: F401
    _archive_safe_path,
    _archive_source_state,
    _publish_archive,
    _seal_artifact,
    TACTICS_SUBSET_POLICY,
    TACTICS_SUBSET_FILES,
    _tactics_subset_snapshot,
    _materialize_tactics_subset,
    _check_tactics_subset_receipt,
)
















































def tool_identity():
    result = {}
    for name in ("cargo", "rustc"):
        path = shutil.which(name)
        if not path:
            raise ValueError(f"Missing tool: {name}")
        resolved = subprocess.check_output(["rustup", "which", name], text=True, timeout=30).strip()
        result[name] = {"version": subprocess.check_output([name, "-Vv"], text=True, timeout=30).strip(),
                        "proxy": str(Path(path).resolve()), "path": resolved, "sha256": file_hash(resolved)}
    return result


def recorded_snapshot(inputs):
    """A raw input snapshot as receipts store it: digests instead of per-file rows."""
    return {name: [snapshot_record(m) for m in value] if isinstance(value, list)
            else None if value is None else snapshot_record(value) for name, value in inputs.items()}


def request_identity(root, profile, kind, target_dir, features, data=None, fixtures=(), jobs=16,
                     threads=1, rayon=8, package="aoww", compile_inputs=(), *, _source_snapshot=None):
    # data/fixtures/thread arguments remain accepted for old callers, but belong
    # exclusively to the execution identity. env! inputs are captured below.
    env = {k: v for k, v in sorted(os.environ.items()) if k.startswith(("CARGO_", "RUST"))
           and k not in {"CARGO_TERM_COLOR", "CARGO_BUILD_JOBS", "CARGO_TARGET_DIR"}}
    # PATH/TEMP and tool overrides can change compiler/linker behavior.
    env.update({k: os.environ.get(k) for k in ("PATH", "TMP", "TEMP", "CC", "CXX", "AR",
        "LIB", "INCLUDE", "CL", "LINK", "VCINSTALLDIR", "VCToolsInstallDir", "VCToolsVersion",
        "WindowsSdkDir", "WindowsSDKVersion", "VisualStudioVersion", "SDKROOT")})
    source = compilation_manifest(root, package, _source_snapshot=_source_snapshot)
    for relative, _, _ in source["files"]:
        if relative.endswith(".rs"):
            for name in re.findall(r'(?:option_)?env!\s*\(\s*"([^"\n]+)"', (Path(root) / relative).read_text(encoding="utf-8")):
                # Cargo supplies these, rather than inheriting ambient values.
                if not name.startswith("CARGO_"):
                    env[name] = os.environ.get(name)
    inputs = {"source": source, "compile_inputs": [manifest(p) for p in compile_inputs]}
    identity = {"schema": SCHEMA, "root": str(Path(root).resolve()), "profile": profile, "kind": kind,
                "target_dir": str(Path(target_dir).resolve()), "features": sorted(features),
                "default_features": False, "package": package,
                "tools": tool_identity(), "config": external_config(root), "environment": env,
                "inputs": {k: [content_identity(v) for v in val] if isinstance(val, list)
                           else content_identity(val) for k, val in inputs.items()}}
    return identity, inputs


def valid_receipt(receipt, identity):
    try:
        if receipt["schema"] != SCHEMA or receipt["state"] != "PASS" or receipt["stale"] is not False:
            return False
        if receipt["identity"] != identity or receipt["key"] != digest(identity):
            return False
        artifact = receipt["artifact"]
        if artifact["kind"] != identity["kind"] or not Path(artifact["path"]).is_file():
            return False
        return file_hash(artifact["path"]) == artifact["sha256"]
    except (KeyError, TypeError, ValueError, OSError):
        return False






def resolved_package_features(root, package, requested):
    """Resolve selected-package local feature closure without running Cargo.

    Dependency-qualified flags belong to another package and are not local
    cfg features. Cargo tree independently validates the complete graph.
    """
    paths = [Path(root) / "Cargo.toml", *Path(root).glob("crates/*/Cargo.toml")]
    configs = [tomllib.loads(p.read_text(encoding="utf-8")) for p in paths if p.is_file()]
    selected = [c for c in configs if c.get("package", {}).get("name") == package]
    if len(selected) != 1:
        raise ValueError(f"Unknown package feature configuration: {package}")
    config = selected[0]
    definitions = config.get("features", {})
    optional = set()
    dependency_aliases = set()
    sections = [config, *config.get("target", {}).values()]
    for section in sections:
        for key in ("dependencies", "build-dependencies", "dev-dependencies"):
            for name, spec in section.get(key, {}).items():
                dependency_aliases.add(name)
                if isinstance(spec, dict) and spec.get("optional") is True:
                    optional.add(name)
    suppressed = {child[4:] for values in definitions.values() for child in values if child.startswith("dep:")}
    implicit = optional - suppressed - set(definitions)
    known = set(definitions) | implicit
    enabled = set()
    pending = []

    def enable(name):
        if name not in known:
            raise ValueError(f"Unknown local feature {name!r} for package {package!r}")
        if name not in enabled:
            enabled.add(name)
            pending.append(name)

    def feature_edge(child, *, cli=False):
        if child.startswith("dep:"):
            return
        if "/" in child:
            dependency, feature = child.split("/", 1)
            if cli and dependency == package and dependency not in dependency_aliases:
                enable(feature)
            elif not dependency.endswith("?") and dependency in optional and dependency in known:
                # Cargo enables the matching local feature for a strong
                # optional dep/feature edge, even when explicitly declared.
                enable(dependency)
            return
        enable(child)

    for token in _feature_tokens(requested):
        feature_edge(token, cli=True)
    while pending:
        for child in definitions.get(pending.pop(), []):
            feature_edge(child)
    return sorted(enabled)


def preflight_features(root, package, requested, kind, out, timeout):
    """Validate the actual Cargo feature graph before compilation.

    `cargo tree` checks graph resolution; its output is not an artifact-cfg
    oracle. The selected package's expected local cfgs come from the manifest.
    """
    if kind not in {"bin", "test"}:
        raise ValueError(f"Unsupported feature preflight kind: {kind}")
    root, out = Path(root), Path(out)
    out.mkdir(parents=True, exist_ok=True)
    tokens = _feature_tokens(requested)
    command = ["cargo", "tree", "-p", package, "--locked", "--offline", "--no-default-features",
               "--depth", "0", "--prefix", "none", "--format", "{p}", "--edges",
               "normal,build,dev" if kind == "test" else "normal,build"]
    if tokens:
        command += ["--features", ",".join(tokens)]
    receipt = {"state": "FAIL", "package": package, "requested": tokens, "kind": kind,
               "command": command, "expected_features": None, "process": None,
               "scope": "Cargo graph resolution; tree output is not an artifact cfg oracle"}
    try:
        expected = resolved_package_features(root, package, tokens)
        receipt["expected_features"] = expected
        result = measured(command, root, out, "feature-preflight", timeout=timeout)
        receipt["process"] = result
        if result.get("state") != "PASS" or result.get("exit_code") != 0:
            raise ValueError(f"Feature preflight failed for {package}; see {out / 'feature-preflight.stderr.log'}")
        receipt["state"] = "PASS"
        return expected
    except (ValueError, OSError, TimeoutError, subprocess.TimeoutExpired) as error:
        if receipt["process"] is None:
            process_path = out / "feature-preflight.process.json"
            try:
                receipt["process"] = json.loads(process_path.read_text(encoding="utf-8"))
            except (OSError, ValueError):
                pass
        receipt["error"] = f"{type(error).__name__}: {error}"
        raise ValueError(f"Feature preflight failed for {package}: {error}") from error
    finally:
        write_json(out / "feature-preflight-receipt.json", receipt)










def isolation_env(root, target_dir, environ=None):
    """Keep a dedicated target directory's intermediates inside it.

    Cargo config may move intermediates elsewhere (`build.build-dir`), which would
    silently share them between target directories. The checkout's own `target`
    follows that config, and an explicit environment value always wins.
    """
    env = dict(os.environ if environ is None else environ)
    target = Path(target_dir).resolve()
    if target != Path(root).resolve() / "target":
        env.setdefault("CARGO_BUILD_BUILD_DIR", str(target))
    return env


def configured_build_dir_record(root):
    """For evidence only: an unreadable config is recorded here and fails in the build stage."""
    try:
        return build_paths.local_build_dir(root)
    except (OSError, ValueError) as error:
        return f"unreadable: {error}"


# core_runtime retains its exact inventory, isolation and per-test timings.
# Run each extracted target in the same validation lane and target directory.
# Keep a floor so deleting a file cannot silently remove its acceptance target.
# New runtime and domain contract suites join the same stage automatically.
CORE_EXTRACTED = (
    "agency_contracts",
    "airfleet_contracts",
    "airspace_contracts",
    "army_runtime",
    "aviation_contracts",
    "cache_contracts",
    "campaign_contracts",
    "catalog_runtime",
    "content_contracts",
    "country_runtime",
    "data_contracts",
    "deployment_contracts",
    "diplomacy_contracts",
    "equipment_contracts",
    "fleet_contracts",
    "fronts_contracts",
    "industry_contracts",
    "industry_runtime",
    "inventory_contracts",
    "logistics_contracts",
    "maritime_contracts",
    "mobilization_contracts",
    "modifiers_contracts",
    "operations_contracts",
    "operations_runtime",
    "progression_contracts",
    "public_contracts",
    "readiness_contracts",
    "relations_contracts",
    "script_runtime",
    "shipyard_contracts",
    "sim_contracts",
    "statecraft_contracts",
    "strike_contracts",
    "world_runtime",
)


def extracted_core_targets(root):
    tests = root / "crates/core/tests"
    discovered = {path.stem for pattern in ("*_runtime.rs", "*_contracts.rs") for path in tests.glob(pattern)}
    return sorted(set(CORE_EXTRACTED) | (discovered - {"core_runtime"}))


def extracted_counts(output, targets):
    outer, interrupted = parse_test_results(output)
    rows = re.findall(r"^test result: ok\. (\d+) passed; 0 failed; (\d+) ignored; 0 measured; 0 filtered out;", "\n".join(outer), re.M)
    if interrupted or len(outer) != len(targets) or len(rows) != len(targets) or any(int(passed) == 0 for passed, _ in rows):
        raise ValueError("Missing, empty or filtered extracted Core suite")
    return {"targets": targets, "passed": sum(int(p) for p, _ in rows), "ignored": sum(int(i) for _, i in rows)}


def extracted_execution(stderr, targets):
    ran = re.findall(r"(?m)^\s*Running tests[/\\](\w+)\.rs \(", stderr)
    if sorted(ran) != targets:
        raise ValueError(f"Expected {targets}, Cargo ran {ran}")
    return ran


def run_extracted_core(args, root, out):
    targets = extracted_core_targets(root)
    command = ["cargo", "test", "--offline", "--locked", "-p", "aoww-core",
               "--profile", args.profile, "--jobs", str(args.jobs), "--target-dir", str(Path(args.target_dir).resolve()),
               "--features", "default,real-data-tests,test-support"]
    for target in targets:
        command.extend(["--test", target])
    command.extend(["--", "--test-threads", str(args.test_threads)])
    env = dict(os.environ, AOWW_DATA_DIR=str(Path(args.data).resolve()), AOWW_REQUIRE_DATA="1",
               RAYON_NUM_THREADS=str(args.rayon_threads))
    folder = out / "core-extracted"
    result = measured(command, root, folder, "core-extracted", env=env, timeout=args.timeout)
    if result["state"] != "PASS":
        raise ValueError(f"core-extracted failed: {result.get('exit_code')}")
    stderr = (folder / "core-extracted.stderr.log").read_text(encoding="utf-8", errors="replace")
    ran = extracted_execution(stderr, targets)
    counts = extracted_counts((folder / "core-extracted.stdout.log").read_text(encoding="utf-8"), targets)
    counts["execution_order"] = ran
    write_json(folder / "suites.json", {"process": result, **counts})
    return counts


def _core_runtime_artifact(root, event):
    target = event.get("target") or {}
    return (target.get("name") == "core_runtime" and target.get("kind") == ["test"]
            and Path(target.get("src_path") or "").resolve() == (root / "crates/core/tests/core_runtime.rs").resolve())


def build(args):
    core_runtime = getattr(args, "package", "aoww") == "aoww-core" and args.kind == "test"
    if core_runtime:
        args = argparse.Namespace(**vars(args))
        args.features = ",".join(sorted(set(_feature_tokens(args.features or "")) | {"default", "test-support"}))
    root, out = Path(args.root).resolve(), Path(args.out).resolve()
    out.mkdir(parents=True, exist_ok=True)
    target = Path(args.target_dir).resolve()
    if not target.is_relative_to(root / "target"):
        raise ValueError("Use a dedicated target directory inside this checkout's target; shared writable targets are forbidden")
    resources = Path(args.resources) if args.resources else resource_directory(root)
    total = time.perf_counter()
    with heavy_lane(resources, args.queue_timeout) as lease:
        expected_features = preflight_features(root, getattr(args, "package", "aoww"),
            args.features or "", args.kind, out / "feature-preflight", args.timeout)
        write_json(out / "progress.json", {"phase": "input_hash", "pid": os.getpid(), "started_unix": time.time()})
        hash_start = time.perf_counter()
        fixtures = list(args.fixture)
        for key, value in os.environ.items():
            if key.startswith("AOWW_LEGACY_"):
                fixtures.append(value)
        identity, observations = request_identity(root, args.profile, args.kind, args.target_dir,
            _feature_tokens(args.features or ""), args.data, sorted(set(fixtures)),
            args.jobs, args.test_threads, args.rayon_threads,
            getattr(args, "package", "aoww"), getattr(args, "compile_input", ()))
        hash_seconds = time.perf_counter() - hash_start
        write_json(out / "input-snapshot.json", {"identity": identity, "observations": recorded_snapshot(observations),
            "hash_seconds": hash_seconds, "queue_wait_seconds": lease.wait_seconds if lease else 0})
        key = digest(identity)
        archive_root = root / "target/validation/artifacts"
        cache = archive_root / key
        receipt_path = cache / "receipt.json"
        receipt = None
        try:
            receipt = json.loads(receipt_path.read_text(encoding="utf-8"))
        except (OSError, ValueError):
            pass
        reused = not args.force and valid_receipt(receipt, identity)
        if reused:
            artifact = receipt.get("artifact")
            cargo = artifact.get("cargo") if isinstance(artifact, dict) else None
            actual = cargo.get("features") if isinstance(cargo, dict) else None
            if not isinstance(actual, list) or not all(isinstance(x, str) for x in actual) or sorted(actual) != expected_features:
                reused = False
            elif core_runtime and not _core_runtime_artifact(root, cargo):
                reused = False
        record = {"schema": SCHEMA, "key": key, "identity": identity, "state": "FAIL", "stale": True,
                  "run_defaults": {"data": str(Path(args.data).resolve()) if args.data else None,
                      "fixtures": sorted(set(fixtures)), "test_threads": args.test_threads, "rayon_threads": args.rayon_threads},
                  "observations_before": recorded_snapshot(observations), "queue_wait_seconds": lease.wait_seconds if lease else 0,
                  "hash_seconds": hash_seconds, "reused": reused, "build_seconds": 0,
                  "link_seconds": None, "link_observation": "Cargo stable timings include linking in rustc; no separate linker timer"}
        try:
            _archive_safe_path(receipt_path, archive_root)
            _archive_safe_path(cache / ("test.exe" if args.kind == "test" else "bin.exe"), archive_root)
            if not reused:
                command = ["cargo", "test" if args.kind == "test" else "build", "--package", getattr(args, "package", "aoww"), "--profile", args.profile,
                    "--no-default-features", "--locked", "--offline", "--jobs", str(args.jobs),
                    "--target-dir", args.target_dir, "--message-format=json-render-diagnostics", "--timings"]
                if args.features:
                    command += ["--features", args.features]
                if args.kind == "test":
                    command += ["--no-run", "--test", "core_runtime"] if core_runtime else ["--no-run", "--lib"]
                else:
                    command += ["--bin", "aoww"]
                result = measured(command, root, out, "build", env=isolation_env(root, args.target_dir),
                                  timeout=args.timeout)
                record["build_seconds"] = result["duration_seconds"]
                if result["state"] != "PASS":
                    raise ValueError(f"Build failed: exit={result['exit_code']}; see {out}")
                target_name = "core_runtime" if core_runtime else getattr(args, "package", "aoww")
                event = cargo_artifact(out / "build.stdout.log", args.kind, root, target_name)
                if core_runtime and not _core_runtime_artifact(root, event):
                    raise ValueError("Expected the core_runtime integration executable")
                if sorted(event["features"]) != expected_features:
                    raise ValueError("Cargo reported unexpected features")
                exe = Path(event["executable"])
                archived = cache / ("test.exe" if args.kind == "test" else "bin.exe")
                sealed_sha = _seal_artifact(exe, archived, archive_root, record)
                record["artifact"] = {"path": str(archived), "sha256": sealed_sha,
                    "original": str(exe), "kind": args.kind, "cargo": event}
                timing = Path(args.target_dir) / "cargo-timings/cargo-timing.html"
                if timing.is_file():
                    shutil.copy2(timing, out / "cargo-timing.html")
            else:
                record["artifact"] = receipt["artifact"]
            hash_start = time.perf_counter()
            after_identity, after = request_identity(root, args.profile, args.kind, args.target_dir,
                identity["features"], args.data, sorted(set(fixtures)), args.jobs, args.test_threads, args.rayon_threads,
                getattr(args, "package", "aoww"), getattr(args, "compile_input", ()))
            record["post_hash_seconds"] = time.perf_counter() - hash_start
            record["observations_after"] = recorded_snapshot(after)
            record["stale"] = identity != after_identity or observations != after
            if record["stale"]:
                record["stale_changes"] = stale_changes(observations, after)
                raise ValueError("Inputs changed during build/reuse: STALE")
            record["state"] = "PASS"
            write_json(receipt_path, record)
        except BaseException as error:
            record["error"] = f"{type(error).__name__}: {error}"
            raise
        finally:
            record["total_seconds"] = time.perf_counter() - total
            write_json(out / "build-receipt.json", record)
    print(json.dumps({"receipt": str(out / "build-receipt.json"), "reused": reused,
                      "artifact": record["artifact"]["path"], "total_seconds": record["total_seconds"]}))












def current_build(receipt, root, *, _source_snapshot=None):
    i = receipt["identity"]
    return request_identity(root, i["profile"], i["kind"], i["target_dir"], i["features"],
        package=i["package"], compile_inputs=[p["root"] for p in i["inputs"]["compile_inputs"]],
        _source_snapshot=_source_snapshot)











def runtime_package_features(root, receipt):
    """Local cfg features, never dependency-qualified CLI suffixes.

    Cargo's recorded cfg list is authoritative after matching the same local
    closure enforced by build/preflight. Legacy receipts without Cargo evidence
    resolve their requested features from the current, snapshotted manifest.
    """
    identity = receipt["identity"]
    package = identity.get("package")
    if package is None:
        package = tomllib.loads((Path(root) / "Cargo.toml").read_text(encoding="utf-8"))["package"]["name"]
    expected = resolved_package_features(root, package, identity["features"])
    artifact = receipt.get("artifact", {})
    if "cargo" not in artifact:
        return expected
    cargo = artifact["cargo"]
    actual = cargo.get("features") if isinstance(cargo, dict) else None
    if (not isinstance(actual, list) or not all(isinstance(name, str) for name in actual)
            or len(set(actual)) != len(actual) or sorted(actual) != expected):
        raise ValueError("Cargo artifact local features disagree with the selected package")
    return sorted(actual)


# The complete aoww-tactics suite (passed, ignored): the full-run default and the only
# shape the native two-file subset accepts.
TACTICS_SUITE_COUNTS = (47, 0)
TACTICS_SUITE_LABEL = f"{TACTICS_SUITE_COUNTS[0]}/{TACTICS_SUITE_COUNTS[1]}"


def execution_identity(root, receipt, args, *, _source_snapshot=None):
    policy = getattr(args, "runtime_input_policy", None)
    if policy is not None and (policy != TACTICS_SUBSET_POLICY
            or receipt["identity"].get("package") != "aoww-tactics"
            or receipt["identity"].get("kind") != "test"):
        raise ValueError(f"Tactics native subset requires the exact native full suite {TACTICS_SUITE_LABEL}")
    features = runtime_package_features(root, receipt)
    if policy is not None:
        if (features != ["real-data-tests"]
                or args.filter != [""] or not getattr(args, "allow_all", False)
                or getattr(args, "exact", False) or getattr(args, "include_ignored", False)
                or getattr(args, "data_scope", "full") != "full"
                or args.repeat != 1 or (args.expected_passed, args.expected_ignored) != TACTICS_SUITE_COUNTS
                or len(getattr(args, "fixture", [])) != 2):
            raise ValueError(f"Tactics native subset requires the exact native full suite {TACTICS_SUITE_LABEL}")
    defaults = receipt.get("run_defaults", {})
    data = getattr(args, "data", None) or defaults.get("data")
    fixtures = getattr(args, "fixture", None)
    if fixtures is None:
        fixtures = defaults.get("fixtures", [])
    fixtures = sorted(set(fixtures + [v for k, v in os.environ.items() if k.startswith("AOWW_LEGACY_")]))
    threads = getattr(args, "test_threads", None) or defaults.get("test_threads", 1)
    rayon = getattr(args, "rayon_threads", None) or defaults.get("rayon_threads", 2)
    if min(threads, rayon) < 1:
        raise ValueError("Thread limits must be positive")
    if data and not (Path(data) / "map/definition.csv").is_file():
        raise ValueError("Missing runtime game data map/definition.csv")
    if "real-data-tests" in features and not data:
        raise ValueError("real-data-tests requires --data at execution time")
    scope = getattr(args, "data_scope", "full")
    if scope == "simulation" and {"app", "gui", "accessibility"}.intersection(features):
        raise ValueError("App/GUI artifacts require full data scope")
    inputs = {"source": source_manifest(root) if _source_snapshot is None else _source_snapshot,
              "data": manifest(data, data_scope=scope) if data else None,
              "fixtures": [manifest(p) for p in fixtures]}
    env = os.environ.copy()
    # An omitted data argument is a synthetic run, never inherited real data: no data directory and
    # no pack name (a name selects data exactly like a directory does).
    env.pop("AOWW_DATA_DIR", None)
    env.pop("AOWW_PACK", None)
    env.pop("AOWW_PACKS_DIR", None)
    env.pop("AOWW_REQUIRE_DATA", None)
    env.update(RAYON_NUM_THREADS=str(rayon), AOWW_TEST_WORLD_CACHE=getattr(args, "world_cache", "on"))
    if data:
        env.update(AOWW_DATA_DIR=str(Path(data).resolve()), AOWW_REQUIRE_DATA="1")
    if getattr(args, "json_times", False):
        env["RUSTC_BOOTSTRAP"] = "1"  # already-built libtest only, never Cargo
    # Runtime library lookup and temporary file behavior are part of execution.
    captured_env = {k: v for k, v in sorted(env.items()) if k != "AOWW_VALIDATION_LEASE" and
                   (k.startswith(("RAYON", "RUST", "AOWW_"))
                    or k in {"PATH", "TMP", "TEMP", "LD_LIBRARY_PATH", "DYLD_LIBRARY_PATH"})}
    identity = {"schema": SCHEMA, "build_key": receipt["key"], "binary_sha256": receipt["artifact"]["sha256"],
        "selection": args.filter, "repeat": args.repeat, "expected_passed": args.expected_passed,
        "expected_ignored": getattr(args, "expected_ignored", 0), "exact": getattr(args, "exact", False),
        "include_ignored": getattr(args, "include_ignored", False), "timeout": args.timeout,
        "allow_all": getattr(args, "allow_all", False),
        "test_threads": threads, "rayon_threads": rayon, "environment": captured_env,
        "json_times": getattr(args, "json_times", False),
        "inputs": {k: [content_identity(p) for p in v] if isinstance(v, list)
                   else content_identity(v) if v is not None else None for k, v in inputs.items()}}
    if policy is not None:
        identity["runtime_input_policy"] = policy
    isolate = list(getattr(args, "isolate", None) or ())
    if isolate:
        if not identity["json_times"] or identity["exact"] or identity["include_ignored"]:
            raise ValueError("Isolated tests need JSON timings without --exact or --include-ignored")
        identity["isolated"] = isolate
    return identity, inputs, env


def run_logs(out, name):
    """The hashed stdout/stderr log rows of one test process and their joined text."""
    paths = [Path(out) / (name + suffix) for suffix in (".stdout.log", ".stderr.log")]
    output = "\n".join(p.read_text(encoding="utf-8", errors="replace") for p in paths)
    return [{"path": str(p), "sha256": file_hash(p)} for p in paths], output


def valid_test_receipt(receipt, identity):
    """Reusing PASS also requires complete, intact raw execution evidence."""
    try:
        if (receipt["schema"] != SCHEMA or receipt["state"] != "PASS" or receipt["stale"] is not False
                or receipt["identity"] != identity or receipt["key"] != digest(identity)):
            return False
        # A cached aggregate PASS alone cannot prove every selector matched.
        # Reconstruct the per-filter evidence from intact discovery logs tied to
        # this immutable binary identity; old receipts without it must rerun.
        discovery = receipt["discovery"]
        if [row["phase"] for row in discovery] != ["list-tests", "list-ignored"]:
            return False
        inventories = []
        for row in discovery:
            if row["process"]["state"] != "PASS" or row["process"]["exit_code"] != 0:
                return False
            logs = row["logs"]
            if len(logs) != 2 or any(file_hash(p["path"]) != p["sha256"] for p in logs):
                return False
            output = "\n".join(Path(p["path"]).read_text(encoding="utf-8", errors="replace") for p in logs)
            inventories.append(listed_test_names(output))
        selection = select_test_names(*inventories, identity["selection"], exact=identity["exact"],
            include_ignored=identity["include_ignored"], allow_all=identity.get("allow_all", False))
        if receipt["test_selection"] != selection:
            return False
        expected_passed = identity["expected_passed"]
        if expected_passed is None:
            expected_passed = len(selection["selected_names"])
        elif expected_passed != len(selection["selected_names"]):
            return False
        samples = receipt["samples"]
        if len(samples) != identity["repeat"]:
            return False
        expected = [(repeat + 1, identity["selection"]) for repeat in range(identity["repeat"])]
        if [(s["repeat"], s["selection"]) for s in samples] != expected:
            return False
        isolated = isolated_names(identity.get("isolated", ()), selection, inventories[0])

        def intact_output(process, logs):
            if process["state"] != "PASS" or process["exit_code"] != 0:
                return None
            if len(logs) != 2 or any(file_hash(p["path"]) != p["sha256"] for p in logs):
                return None
            return "\n".join(Path(p["path"]).read_text(encoding="utf-8", errors="replace") for p in logs)

        for sample in samples:
            output = intact_output(sample["process"], sample["logs"])
            if not sample["semantic_pass"] or output is None:
                return False
            own = sample.get("isolated", [])
            if [row["test"] for row in own] != isolated:
                return False
            own_outputs = [(row["test"], intact_output(row["process"], row["logs"])) for row in own]
            if any(text is None for _, text in own_outputs):
                return False
            if identity.get("json_times", False):
                if isolated:
                    merged_suite_report(output, own_outputs, expected_passed, identity["expected_ignored"])
                else:
                    parse_libtest_json(output, expected_passed, identity["expected_ignored"])
            elif not test_output_ok(output, expected_passed, identity["expected_ignored"]):
                return False
        return True
    except (KeyError, TypeError, ValueError, OSError):
        return False


def run_tests(args):
    validate_test_filters(args.filter, allow_all=getattr(args, "allow_all", False))
    root, out = Path(args.root).resolve(), Path(args.out).resolve()
    out.mkdir(parents=True, exist_ok=True)
    resources = Path(args.resources) if args.resources else resource_directory(root)
    total = time.perf_counter()
    with heavy_lane(resources, args.queue_timeout) as lease:
        receipt = json.loads(Path(args.receipt).read_text(encoding="utf-8"))
        hash_start = time.perf_counter()
        source_before = source_manifest(root)
        build_id, build_observations = current_build(receipt, root, _source_snapshot=source_before)
        if receipt["identity"]["kind"] != "test" or not valid_receipt(receipt, build_id):
            raise ValueError("Build receipt invalid for current compilation input; rebuild required")
        identity, observations, env = execution_identity(root, receipt, args, _source_snapshot=source_before)
        key = digest(identity)
        cache = root / "target/validation/results" / key / "receipt.json"
        previous = None
        if getattr(args, "reuse_result", False):
            try:
                previous = json.loads(cache.read_text(encoding="utf-8"))
            except (OSError, ValueError):
                pass
        reused = getattr(args, "reuse_result", False) and valid_test_receipt(previous, identity)
        record = {"schema": SCHEMA, "state": "FAIL", "stale": True, "key": key,
            "build_key": receipt["key"], "identity": identity, "observations_before": recorded_snapshot(observations),
            "reused": reused, "reused_from": str(cache) if reused else None,
            "queue_wait_seconds": lease.wait_seconds if lease else 0,
            "hash_seconds": time.perf_counter() - hash_start, "samples": [], "test_runtime_seconds": 0,
            "discovery": [], "test_selection": None}
        try:
            if reused:
                record["discovery"] = previous["discovery"]
                record["test_selection"] = previous["test_selection"]
                record["samples"] = previous["samples"]
                if "isolation" in previous:
                    record["isolation"] = previous["isolation"]
                record["original_test_runtime_seconds"] = previous["test_runtime_seconds"]
            else:
                inventories = []
                for name, ignored in (("list-tests", False), ("list-ignored", True)):
                    command = test_discovery_command(receipt["artifact"]["path"], identity["selection"],
                        exact=identity["exact"], ignored=ignored, allow_all=identity["allow_all"])
                    result = measured(command, root, out, name, env=env, timeout=args.timeout)
                    paths = [out / (name + suffix) for suffix in (".stdout.log", ".stderr.log")]
                    record["discovery"].append({"phase": name, "process": result,
                        "logs": [{"path": str(p), "sha256": file_hash(p)} for p in paths]})
                    if result["state"] != "PASS" or result["exit_code"] != 0:
                        raise ValueError(f"Test discovery {name} failed; see raw logs")
                    output = "\n".join(p.read_text(encoding="utf-8", errors="replace") for p in paths)
                    inventories.append(listed_test_names(output))
                record["test_selection"] = select_test_names(*inventories, args.filter,
                    exact=identity["exact"], include_ignored=identity["include_ignored"],
                    allow_all=identity["allow_all"])
                expected_passed = args.expected_passed
                if expected_passed is None:
                    expected_passed = len(record["test_selection"]["selected_names"])
                elif expected_passed != len(record["test_selection"]["selected_names"]):
                    raise ValueError("Expected passed count disagrees with discovered runnable selection")
                isolated = isolated_names(identity.get("isolated", ()), record["test_selection"], inventories[0])
                if identity.get("isolated"):
                    # The identity lists what was asked for; say which ran alone and which the selection does not run.
                    record["isolation"] = {"requested": identity["isolated"], "run_alone": isolated,
                                           "not_selected": [test for test in identity["isolated"] if test not in isolated]}
                json_flags = ["-Z", "unstable-options", "--report-time", "--format", "json"]
                for repeat in range(args.repeat):
                    # libtest supports OR filters in one process. Keep OnceLock
                    # and the initial-world seeds shared across selected tests.
                    name = f"tests-{repeat + 1}-1"
                    command = [receipt["artifact"]["path"], *args.filter, "--nocapture",
                               f"--test-threads={identity['test_threads']}"]
                    if identity.get("json_times", False):
                        command.remove("--nocapture")
                        command += json_flags
                    if identity["exact"]:
                        command.append("--exact")
                    if identity["include_ignored"]:
                        command.append("--include-ignored")
                    command += [arg for test in isolated for arg in ("--skip", test)]
                    # The isolated tests start with the shared process, each in its own. A process
                    # that raises stops the others instead of waiting for them to finish.
                    own_names = [f"{name}-isolated-{index + 1}" for index in range(len(isolated))]
                    stop = threading.Event()
                    group_start = time.perf_counter()
                    with ThreadPoolExecutor(max_workers=max(1, len(isolated))) as pool:
                        own = [pool.submit(measured, [receipt["artifact"]["path"], test, "--exact",
                                   f"--test-threads={identity['test_threads']}", *json_flags],
                                   root, out, own_name, env=env, timeout=args.timeout, stop=stop)
                               for test, own_name in zip(isolated, own_names)]
                        try:
                            result = measured(command, root, out, name, env=env, timeout=args.timeout)
                        except BaseException:
                            stop.set()
                            raise
                        own_results = []
                        for test, own_name, future in zip(isolated, own_names, own):
                            try:
                                own_results.append(future.result())
                            except BaseException as error:
                                stop.set()
                                raise RuntimeError(f"Isolated test process {own_name} ({test}) failed: "
                                                   f"{type(error).__name__}: {error}") from error
                    wall = time.perf_counter() - group_start
                    logs, output = run_logs(out, name)
                    own_rows, own_outputs = [], []
                    for test, own_name, own_result in zip(isolated, own_names, own_results):
                        own_logs, own_output = run_logs(out, own_name)
                        own_rows.append({"test": test, "process": own_result, "logs": own_logs})
                        own_outputs.append((test, own_output))
                    timing_report, evidence_error = None, None
                    if identity.get("json_times", False):
                        try:
                            timing_report = (merged_suite_report(output, own_outputs, expected_passed, identity["expected_ignored"])
                                             if isolated else parse_libtest_json(output, expected_passed, identity["expected_ignored"]))
                        except ValueError as error:
                            evidence_error = error
                        else:
                            write_json(out / (name + ".test-times.json"), timing_report)
                    passed = (evidence_error is None and result["state"] == "PASS" and all(r["state"] == "PASS" for r in own_results)
                              and (timing_report is not None or test_output_ok(output, expected_passed, identity["expected_ignored"])))
                    # A failed sample keeps every process's record and log hashes in the receipt.
                    sample = {"selection": args.filter, "repeat": repeat + 1,
                        "process": result, "semantic_pass": passed, "test_times": timing_report, "logs": logs}
                    if isolated:
                        sample.update(isolated=own_rows, wall_seconds=wall)
                    record["samples"].append(sample)
                    if evidence_error is not None:
                        raise evidence_error
                    if not passed:
                        raise ValueError("Test evidence failed, unexpected ignored count, or missing; see raw logs")
                record["test_runtime_seconds"] = sum(s.get("wall_seconds", s["process"]["duration_seconds"]) for s in record["samples"])
            hash_start = time.perf_counter()
            source_after = source_manifest(root)
            after_build, after_build_obs = current_build(receipt, root, _source_snapshot=source_after)
            after_identity, after, _ = execution_identity(root, receipt, args, _source_snapshot=source_after)
            record["post_hash_seconds"] = time.perf_counter() - hash_start
            record["observations_after"] = recorded_snapshot(after)
            record["stale"] = (identity != after_identity or observations != after
                or build_observations != after_build_obs or not valid_receipt(receipt, after_build)
                or (reused and not valid_test_receipt(previous, after_identity)))
            if record["stale"]:
                # Explicit compiler inputs are only in the build's snapshot; its source is part of the run's.
                record["stale_changes"] = stale_changes(
                    {**observations, "compile_inputs": build_observations.get("compile_inputs", [])},
                    {**after, "compile_inputs": after_build_obs.get("compile_inputs", [])})
                raise ValueError("Test evidence or its inputs changed during execution: STALE")
            record["state"] = "PASS"
            if not reused:
                write_json(cache, record, compact=True)
        except BaseException as error:
            record["error"] = f"{type(error).__name__}: {error}"
            raise
        finally:
            record["total_seconds"] = time.perf_counter() - total
            write_json(out / "test-receipt.json", record, compact=True)
    print(json.dumps({"state": record["state"], "reused": reused, "runtime": record["test_runtime_seconds"], "out": str(out)}))


def batch_scratch(root, out, mode, scratch_dirs=(), scope="all"):
    """Measure (and, in apply mode, clear) disposable scratch after a batch.

    The report is written beside the schedule so a batch leaves a record of the
    scratch it is still keeping; `off` records nothing and removes nothing.
    The default all scope preserves discovery; explicit scans only named tmp
    directories, and all with named dirs adds them to the default discovery.
    """
    if scope not in ("all", "explicit"):
        raise ValueError(f"invalid scratch scope: {scope!r}")
    if mode == "off":
        if scope != "all" or scratch_dirs:
            raise ValueError("scratch scope/directories cannot be combined with --clean-tmp off")
        return None
    if scope == "explicit" and not scratch_dirs:
        raise ValueError("explicit scratch scope requires at least one --scratch-dir")
    import clean
    canonical_dirs = tuple(str(path) for path in clean.explicit_scratch_dirs(root, scratch_dirs)) if scratch_dirs else ()
    if scope == "all" and not canonical_dirs:
        report = clean.sweep(root, apply=mode == "apply")
    else:
        report = clean.sweep(root, apply=mode == "apply", scratch_dirs=canonical_dirs, scope=scope)
    report["mode"] = mode
    write_json(Path(out) / "scratch.json", report)
    return {"mode": mode, "scope": scope, "scratch_dirs": list(canonical_dirs),
            "candidates": len(report["candidates"]), "candidate_bytes": report["candidate_bytes"],
            "eligible_bytes": report["eligible_bytes"], "protected_bytes": report["protected_bytes"],
            "removed": len(report["removed"]), "removed_bytes": report["removed_bytes"],
            "refused": len(report["refused"]), "errors": report["errors"], "report": str(Path(out) / "scratch.json")}


def run_exec(args):
    """Run one scheduled command, retaining child evidence and scheduler timings.

    Timings cover this helper only. Child duration/start/finish/exit fields retain
    measured() semantics; outer failure never fabricates or loads child evidence.
    """
    exec_start = time.perf_counter()
    schedule = {
        "state": "FAIL", "child_state": None, "exit_code": None,
        "duration_seconds": None, "started_unix": None, "finished_unix": None,
        "scheduler_exit_code": 1, "failed_phase": None,
        "exec_timing_schema": 1, "exec_started_unix": time.time(), "exec_finished_unix": None,
        "setup_seconds": None, "queue_acquire_seconds": None, "child_wall_seconds": None,
        "scratch_seconds": None, "lease_release_seconds": None, "exec_total_seconds": None,
        "queue_wait_seconds": None, "scratch": None, "scratch_state": "NOT_RUN",
        "scratch_scope": "all", "scratch_dirs": [],
        "timing_method": (
            "perf_counter phase spans: setup sums command/resources/environment preparation before and after acquisition; "
            "queue_acquire is the complete heavy_lane __enter__, including inherited-lease checks; "
            "child_wall wraps measured(); scratch wraps batch_scratch(); lease_release wraps __exit__. "
            "exec_total spans run_exec entry through lease release/final bookkeeping before schedule.json write. "
            "Excludes Python startup/imports, argparse, final schedule write and final stdout output; "
            "child duration_seconds/started_unix/finished_unix keep their original measured() meanings. "
            "Unexecuted phases are null; scratch off is NOT_SCANNED."
        ),
    }
    phase, manager, entered = "setup", None, False
    failure_info = (None, None, None)
    try:
        try:
            command = args.args[1:] if args.args and args.args[0] == "--" else args.args
            schedule["command"] = list(command)
            if not command:
                raise ValueError("exec needs a command after --")
            mode = args.clean_tmp
            schedule["scratch_mode"] = mode
            scope = getattr(args, "scratch_scope", "all")
            scratch_dirs = getattr(args, "scratch_dirs", ())
            schedule["scratch_scope"] = scope
            if scope not in ("all", "explicit"):
                raise ValueError(f"invalid scratch scope: {scope!r}")
            if mode == "off" and (scope != "all" or scratch_dirs):
                raise ValueError("scratch scope/directories cannot be combined with --clean-tmp off")
            if scope == "explicit" and not scratch_dirs:
                raise ValueError("explicit scratch scope requires at least one --scratch-dir")
            if scope != "all" or scratch_dirs:
                import clean
                scratch_dirs = tuple(str(path) for path in clean.explicit_scratch_dirs(args.root, scratch_dirs))
                schedule["scratch_dirs"] = list(scratch_dirs)
            if mode == "off":
                schedule["scratch_state"] = "NOT_SCANNED"
            resources = Path(args.resources) if args.resources else resource_directory(args.root)
            env = os.environ.copy()
            manager = heavy_lane(resources, args.queue_timeout)
        finally:
            schedule["setup_seconds"] = time.perf_counter() - exec_start
        phase = "queue_acquire"
        phase_start = time.perf_counter()
        try:
            lease = manager.__enter__()
            entered = True
        finally:
            schedule["queue_acquire_seconds"] = time.perf_counter() - phase_start
        phase = "setup"
        phase_start = time.perf_counter()
        try:
            schedule["queue_wait_seconds"] = lease.wait_seconds if lease else 0
            if lease:
                env["AOWW_VALIDATION_LEASE"] = json.loads(lease.owner_path.read_text())["token"]
        finally:
            schedule["setup_seconds"] += time.perf_counter() - phase_start
        phase = "child"
        phase_start = time.perf_counter()
        try:
            child = measured(command, args.root, args.out, "scheduled", env=env, timeout=args.timeout)
        finally:
            schedule["child_wall_seconds"] = time.perf_counter() - phase_start
        schedule.update(child)
        schedule["child_state"] = child["state"]
        schedule["scheduler_exit_code"] = child["exit_code"]
        schedule["failed_phase"] = "child" if child["state"] != "PASS" or child["exit_code"] else None
        phase = "scratch"
        if mode != "off":
            phase_start = time.perf_counter()
            try:
                if scope == "all" and not scratch_dirs:
                    schedule["scratch"] = batch_scratch(args.root, args.out, mode)
                else:
                    schedule["scratch"] = batch_scratch(args.root, args.out, mode, scratch_dirs=scratch_dirs, scope=scope)
                if schedule["scratch"] and schedule["scratch"].get("errors"):
                    raise ValueError("scratch cleanup reported errors; see scratch.json")
                schedule["scratch_state"] = "COMPLETE"
            finally:
                schedule["scratch_seconds"] = time.perf_counter() - phase_start
    except BaseException as error:
        failure_info = sys.exc_info()
        schedule.update(state="FAIL", scheduler_exit_code=1, failed_phase=phase,
                        error=f"{type(error).__name__}: {error}")
        if phase == "scratch":
            schedule["scratch_state"] = "FAILED"
        raise
    finally:
        try:
            if entered:
                phase_start = time.perf_counter()
                try:
                    manager.__exit__(*failure_info)
                except BaseException as error:
                    schedule["lease_release_error"] = f"{type(error).__name__}: {error}"
                    schedule.update(state="FAIL", scheduler_exit_code=1)
                    if failure_info[1] is None:
                        schedule.update(failed_phase="lease_release", error=schedule["lease_release_error"])
                        raise
                    failure_info[1].add_note("Lease release also failed: " + schedule["lease_release_error"])
                finally:
                    schedule["lease_release_seconds"] = time.perf_counter() - phase_start
        finally:
            schedule["exec_finished_unix"] = time.time()
            schedule["exec_total_seconds"] = time.perf_counter() - exec_start
            write_json(Path(args.out) / "schedule.json", schedule)
    return schedule







def _clippy_identity(root, tools):
    """Bind Cargo's Clippy alias and driver to the selected local toolchain."""
    proxy, rustup = shutil.which("cargo-clippy"), shutil.which("rustup")
    if not proxy or not rustup:
        raise ValueError("Strict Clippy requires cargo-clippy and rustup")
    proxy, rustup = Path(proxy).resolve(), Path(rustup).resolve()
    selected = {}
    for name in ("cargo-clippy", "clippy-driver"):
        path = Path(subprocess.check_output([str(rustup), "which", name], cwd=root, text=True, timeout=30).strip()).resolve()
        if path.parent != Path(tools["rustc"]["path"]).resolve().parent:
            raise ValueError("Clippy and rustc belong to different toolchains")
        selected[name] = {"path": str(path), "bytes": path.stat().st_size, "sha256": file_hash(path)}
    # Cargo resolves external subcommands through PATH. Accept the selected
    # executable itself or the verified rustup shim that selects it in root.
    proxy_sha, rustup_sha = file_hash(proxy), file_hash(rustup)
    if str(proxy) != selected["cargo-clippy"]["path"] and proxy_sha != rustup_sha:
        raise ValueError("cargo-clippy PATH alias is neither the selected tool nor its rustup shim")
    selected["proxy"] = {"path": str(proxy), "sha256": proxy_sha}
    selected["rustup"] = {"path": str(rustup), "sha256": rustup_sha}
    return selected


def _full_clippy(args, root, out, frozen_source):
    """One uncached lint stage under run_full's existing heavy-lane lease."""
    folder = out / "strict-clippy"
    tools = tool_identity()
    clippy_tools = _clippy_identity(root, tools)
    inputs = [manifest(path) for path in getattr(args, "compile_input", ())]
    if source_manifest(root) != frozen_source:
        raise ValueError("Strict Clippy source changed before execution: STALE")
    common = ["--profile", args.profile, "--jobs", str(args.jobs),
        "--target-dir", str(Path(args.target_dir).resolve()), "--message-format=json", "--", "-D", "warnings"]
    contexts = []
    env = isolation_env(root, args.target_dir)
    env.pop("RUSTC_BOOTSTRAP", None)
    selections = [
        ("workspace-all-features", "strict-clippy", ["--workspace", "--all-targets", "--all-features"]),
        ("core-default-lib", "strict-clippy-core-default", ["-p", "aoww-core", "--lib", "--no-default-features"]),
    ]
    for context, name, selection in selections:
        command = [tools["cargo"]["path"], "clippy", "--locked", "--offline", *selection, *common]
        process = measured(command, root, folder, name, env=env, timeout=args.timeout)
        if process["state"] != "PASS" or process["exit_code"] != 0:
            raise ValueError(f"strict-clippy failed ({context}): {process.get('exit_code')}; see raw logs")
        events = [json.loads(line) for line in (folder / (name + ".stdout.log")).read_text(encoding="utf-8").splitlines()
                  if line.startswith("{")]
        endings = [event for event in events if event.get("reason") == "build-finished"]
        diagnostics = [event for event in events if event.get("reason") == "compiler-message"
                       and event["message"].get("level") in {"warning", "error"}]
        if len(endings) != 1 or endings[0].get("success") is not True or diagnostics:
            raise ValueError(f"Strict Clippy reported diagnostics or incomplete compilation ({context})")
        artifacts = [event for event in events if event.get("reason") == "compiler-artifact"]
        core_lib_evidence = {}
        if context == "core-default-lib":
            core_source = (root / "crates/core/src/lib.rs").resolve()
            core_libs = [event for event in artifacts
                if isinstance(event.get("target", {}).get("src_path"), str)
                and Path(event["target"]["src_path"]).resolve() == core_source
                and event.get("profile", {}).get("test") is False]
            if any(event.get("features") != [] for event in core_libs):
                raise ValueError("Strict Clippy Core default lib artifact has unexpected features")
            validated = [event for event in core_libs if event["target"].get("kind") == ["lib"]]
            if not validated:
                raise ValueError("Strict Clippy missing Core default lib compiler artifact")
            core_lib_evidence = {"validated_core_lib_artifact_count": len(validated), "validated_core_lib_features": []}
        current_env = isolation_env(root, args.target_dir)
        current_env.pop("RUSTC_BOOTSTRAP", None)
        if (source_manifest(root) != frozen_source or tools != tool_identity() or clippy_tools != _clippy_identity(root, tools)
                or env != current_env
                or inputs != [manifest(path) for path in getattr(args, "compile_input", ())]):
            raise ValueError("Strict Clippy source/tools/compiler inputs changed: STALE")
        contexts.append({"context": context, "state": "PASS", "command": command, "process": process,
            "warnings": 0, "errors": 0,
            "artifacts": artifacts, **core_lib_evidence})
    workspace = contexts[0]
    receipt = {"schema": 1, "state": "PASS",
        "scope": "workspace all-targets all-features and Core lib no-default-features strict Clippy",
        "source": content_identity(frozen_source), "tools": tools, "clippy_tools": clippy_tools,
        "compile_inputs": [snapshot_record(m) for m in inputs],
        "profile": args.profile, "target_dir": str(Path(args.target_dir).resolve()), "command": workspace["command"],
        "process": workspace["process"], "environment_sha256": digest(env), "warnings": 0, "errors": 0,
        "test_runtime_executed": False, "artifacts": workspace["artifacts"], "contexts": contexts}
    write_json(folder / "clippy-receipt.json", receipt)
    return receipt


def add_full_arguments(p):
    p.add_argument("--root", default=str(Path(__file__).resolve().parents[1]))
    p.add_argument("--out", required=True)
    p.add_argument("--data", required=True)
    p.add_argument("--target-dir", required=True)
    p.add_argument("--tmp-dir", help="temporary directory inside this checkout's target (default: OUT/tmp); use the batch TMP to avoid deep Windows paths")
    p.add_argument("--resources")
    p.add_argument("--compile-input", action="append", default=[], help="external compiler/native metadata input for every Core/App/CLI build receipt")
    p.add_argument("--profile", choices=("iterate", "fast", "release"), default="iterate")
    p.add_argument("--jobs", type=int, default=16)
    p.add_argument("--test-threads", type=int, default=8)
    p.add_argument("--rayon-threads", type=int, default=2)
    p.add_argument("--queue-timeout", type=float, default=1800)
    p.add_argument("--timeout", type=float, default=3600)
    p.add_argument("--tactics-native-subset", action="store_true", help=f"opt-in fixed native two-file fixture for the complete Tactics {TACTICS_SUITE_LABEL} suite; other stages keep full data")
    p.add_argument("--expected-air-combat-passed", type=int, default=36, help="expected synthetic air-combat leaf suite pass count (default: 36)")
    p.add_argument("--expected-air-combat-ignored", type=int, default=0, help="expected air-combat leaf suite ignored count (default: 0)")
    p.add_argument("--expected-tactics-passed", type=int, default=TACTICS_SUITE_COUNTS[0],
                   help=f"expected tactics leaf suite pass count (default: {TACTICS_SUITE_COUNTS[0]})")
    p.add_argument("--expected-tactics-ignored", type=int, default=TACTICS_SUITE_COUNTS[1],
                   help=f"expected tactics leaf suite ignored count (default: {TACTICS_SUITE_COUNTS[1]})")
    p.add_argument("--expected-passed", type=int, required=True, help="explicit core_runtime count (extracted suites are counted separately)")
    p.add_argument("--expected-ignored", type=int, required=True, help="explicit current ignored policy; no silent skips")
    p.add_argument("--app-features", default="gui,real-data-tests")
    p.add_argument("--cli-features", default="app,real-data-tests")
    p.add_argument("--run-app-tests", action="store_true", help="run the complete already-built App lib suite with exact JSON timings")
    p.add_argument("--reuse-test-results", action="store_true", help="reuse intact PASS suite results only for identical source/build/data/runtime inputs; default reruns. Keep the same --tmp-dir across new outputs to preserve TMP/TEMP identity")
    p.add_argument("--expected-app-passed", type=int)
    p.add_argument("--expected-app-ignored", type=int)
    p.add_argument("--contracts", action="store_true", help="run synthetic public contracts in the preceding App dependency context (iterate, checkout target only)")
    p.add_argument("--contracts-out", help="new contracts evidence directory inside ROOT/target (default: OUT/contracts-output); requires --contracts")
    p.add_argument("--strict-clippy", action="store_true", help="first run strict workspace/all-target/all-feature then Core lib/no-default-feature Clippy in one stage; no test runtime coverage")


def run_full(args):
    """One existing heavy-lane lease; builds/runs retain their own exact receipts."""
    air_combat_counts = (getattr(args, "expected_air_combat_passed", 36), getattr(args, "expected_air_combat_ignored", 0))
    tactics_passed = getattr(args, "expected_tactics_passed", TACTICS_SUITE_COUNTS[0])
    tactics_ignored = getattr(args, "expected_tactics_ignored", TACTICS_SUITE_COUNTS[1])
    tactics_subset_requested = getattr(args, "tactics_native_subset", False)
    if tactics_subset_requested and (tactics_passed, tactics_ignored) != TACTICS_SUITE_COUNTS:
        raise ValueError(f"--tactics-native-subset requires Tactics {TACTICS_SUITE_LABEL}")
    if (min(args.jobs, args.test_threads, args.rayon_threads, args.expected_passed, tactics_passed, air_combat_counts[0]) < 1
            or min(args.expected_ignored, tactics_ignored, air_combat_counts[1]) < 0):
        raise ValueError("Positive resource/pass counts and nonnegative ignored count required")
    app_features = resolved_package_features(Path(args.root).resolve(), "aoww", args.app_features)
    if "gui" not in app_features:
        raise ValueError("Formal full requires GUI App no-run coverage")
    run_app = getattr(args, "run_app_tests", False)
    contracts = getattr(args, "contracts", False)
    requested_contracts_out = getattr(args, "contracts_out", None)
    if requested_contracts_out is not None and not contracts:
        raise ValueError("--contracts-out requires --contracts")
    strict_clippy = getattr(args, "strict_clippy", False)
    app_counts = (getattr(args, "expected_app_passed", None), getattr(args, "expected_app_ignored", None))
    if run_app:
        if app_counts[0] is None or app_counts[1] is None or app_counts[0] < 1 or app_counts[1] < 0:
            raise ValueError("--run-app-tests requires positive --expected-app-passed and nonnegative --expected-app-ignored")
    elif any(value is not None for value in app_counts):
        raise ValueError("App expected counts require --run-app-tests")
    root, out = Path(args.root).resolve(), Path(args.out).resolve()
    if contracts and (args.profile != "iterate" or Path(args.target_dir).resolve() != root / "target"):
        raise ValueError("--contracts uses quick's iterate profile and checkout target; select --profile iterate --target-dir ROOT/target")
    contracts_out = None
    if contracts:
        contracts_out = (Path(requested_contracts_out) if requested_contracts_out is not None else out / "contracts-output").resolve()
        contracts_target = (root / "target").resolve()
        if not contracts_out.is_relative_to(contracts_target) or contracts_out == contracts_target:
            raise ValueError("Contracts output must be inside ROOT/target; use --contracts-out when full OUT is elsewhere")
        if contracts_out.exists():
            raise ValueError("Contracts output already exists; use a new --contracts-out directory to preserve evidence")
    requested_tmp = getattr(args, "tmp_dir", None)
    tmp = Path(requested_tmp).resolve() if requested_tmp else out / "tmp"
    if requested_tmp and not tmp.is_relative_to(root / "target"):
        raise ValueError("Full temporary directory must stay inside this checkout's target")
    out.mkdir(parents=True, exist_ok=True)
    resources = Path(args.resources) if args.resources else resource_directory(root)
    summary = {"schema": 1, "state": "FAIL", "formal_data_verification": True, "stages": [],
        "data_verification": "once per run: the data-verify stage mounts with --verify-data before every suite; "
                             "later processes mount in fast mode and the data manifest must not change until the end",
        "scope": "Air-combat, Tactics and core_runtime with exact JSON timings plus all other Core runtime and domain contract suites, App no-run, CLI build, day1/3 dynamic 1/8 checkpoints, Python/static checks",
        "temporary_directory": str(tmp),
        "contracts_output_directory": str(contracts_out) if contracts else None,
        "not_run_by_this_command": ["365/1100 day acceptance", "desktop GUI acceptance", "App test runtime"]}
    summary["strict_clippy"] = strict_clippy
    summary["reuse_test_results_requested"] = bool(getattr(args, "reuse_test_results", False))
    summary["runtime_test_stages"] = {"newly_executed": [], "reused": []}
    summary["feature_preflight"] = []
    if strict_clippy:
        summary["scope"] += ", workspace all-target/all-feature and Core lib/no-default-feature strict Clippy"
    else:
        summary["not_run_by_this_command"].append("all-target/all-feature strict Clippy")
    if run_app:
        summary["scope"] += ", App full suite + exact JSON timings"
        summary["not_run_by_this_command"].remove("App test runtime")
    if contracts:
        summary["scope"] += ", synthetic public_contracts in App build context"
    else:
        summary["not_run_by_this_command"].append("separate synthetic public_contracts in App build context")
    summary["contracts_build_environment"] = {"profile": args.profile, "jobs": args.jobs,
        "target_dir": str(Path(args.target_dir).resolve()),
        "CARGO_BUILD_BUILD_DIR": os.environ.get("CARGO_BUILD_BUILD_DIR"),
        # Without the variable, the git-ignored Cargo config decides where intermediates go.
        "configured_build_dir": configured_build_dir_record(root)} if contracts else None
    summary["tactics_native_subset"] = {"policy": TACTICS_SUBSET_POLICY, "state": "PLANNED"} if tactics_subset_requested else None
    tactics_subset = None
    total = time.perf_counter()
    old_env = {k: os.environ.get(k) for k in ("AOWW_VALIDATION_LEASE", "AOWW_VERIFY_DATA", "RUSTC_BOOTSTRAP", "TMP", "TEMP")}
    def stage(name, action, receipt=None):
        row = {"name": name, "state": "FAIL"}; summary["stages"].append(row)
        start = time.perf_counter()
        try:
            value = action()
            if receipt:
                path = Path(receipt); row["receipt"] = {"path": str(path), "sha256": file_hash(path)}
                evidence = json.loads(path.read_text(encoding="utf-8"))
                row["reused"] = evidence.get("reused", False)
                if name in {"air-combat-suite", "tactics-suite", "core-suite", "app-suite"}:
                    timings = evidence["samples"][0]["test_times"]
                    selection = evidence["test_selection"]["per_filter"][""]
                    expected = {"air-combat-suite": air_combat_counts, "tactics-suite": (tactics_passed, tactics_ignored),
                                "core-suite": (args.expected_passed, args.expected_ignored),
                                "app-suite": app_counts}[name]
                    if (sorted(test["test"] for test in timings["tests"]) != selection["matches"]
                            or sorted(test["test"] for test in timings["tests"] if test["result"] == "ignored") != selection["ignored"]
                            or (timings["counts"]["passed"], timings["counts"]["ignored"]) != expected):
                        raise ValueError(f"{name} JSON testcase membership or counts disagree with discovery")
                    timing_file = {"air-combat-suite": "air-combat-test-times.json", "tactics-suite": "tactics-test-times.json", "core-suite": "test-times.json",
                                   "app-suite": "app-test-times.json"}[name]
                    write_json(out / timing_file, timings)
                    row["counts"] = timings["counts"]
                    if "isolation" in evidence:
                        row["isolation"] = evidence["isolation"]
                if name == "tactics-suite" and tactics_subset is not None:
                    _check_tactics_subset_receipt(evidence, tactics_subset)
                value = evidence
            if name == "bench": row["checkpoints"] = value["checkpoints"]
            if name == "python-tests": row["counts"] = value["test_counts"]
            row["state"] = "PASS"
            if name in {"air-combat-suite", "tactics-suite", "core-suite", "app-suite"}:
                row["runtime_newly_executed"] = not row["reused"]
                summary["runtime_test_stages"]["reused" if row["reused"] else "newly_executed"].append(name)
            return value
        except BaseException as error:
            row["error"] = f"{type(error).__name__}: {error}"; raise
        finally:
            row["seconds"] = time.perf_counter() - start
            write_json(out / "full-summary.json", summary)
    try:
        with heavy_lane(resources, args.queue_timeout) as lease:
            summary["queue_wait_seconds"] = lease.wait_seconds if lease else 0
            if lease:
                os.environ["AOWW_VALIDATION_LEASE"] = json.loads(lease.owner_path.read_text())["token"]
            # Suites and the bench mount in fast mode; the data-verify stage verifies once per run.
            os.environ.pop("AOWW_VERIFY_DATA", None)
            os.environ.pop("RUSTC_BOOTSTRAP", None)  # never pass runtime bootstrap to Cargo
            tmp.mkdir(parents=True, exist_ok=True)
            os.environ["TMP"] = os.environ["TEMP"] = str(tmp)
            frozen_source = source_manifest(root)
            summary["source"] = content_identity(frozen_source)
            contexts = [("air-combat", "aoww-air-combat", "test", ""),
                        ("tactics", "aoww-tactics", "test", "real-data-tests"),
                        ("core", "aoww-core", "test", "default,real-data-tests,test-support"),
                        ("app", "aoww", "test", args.app_features),
                        ("cli", "aoww", "bin", args.cli_features)]
            for name, package, kind, features in contexts:
                folder = out / "feature-preflight" / name
                receipt = folder / "feature-preflight-receipt.json"
                row = {"context": name, "package": package, "kind": kind,
                       "requested": _feature_tokens(features), "state": "FAIL", "receipt": str(receipt)}
                summary["feature_preflight"].append(row)
                try:
                    row["expected_features"] = preflight_features(root, package, features, kind, folder, args.timeout)
                    if source_manifest(root) != frozen_source:
                        raise ValueError("Source changed during feature preflight: STALE")
                    row["state"] = "PASS"
                except BaseException as error:
                    row["error"] = f"{type(error).__name__}: {error}"
                    raise
                finally:
                    write_json(out / "full-summary.json", summary)
            def do_build(name, package, kind, features):
                folder = out / name
                options = argparse.Namespace(root=str(root), out=str(folder), resources=str(resources),
                    queue_timeout=args.queue_timeout, timeout=args.timeout, profile=args.profile, kind=kind,
                    target_dir=str(Path(args.target_dir).resolve()), data=None, fixture=[], features=features,
                    jobs=args.jobs, test_threads=args.test_threads, rayon_threads=args.rayon_threads,
                    package=package, compile_input=getattr(args, "compile_input", []), force=False)
                return stage(name, lambda: build(options), folder / "build-receipt.json")
            def checked(command, name, env=None):
                record = measured(command,root,out/name,name,env=os.environ.copy() if env is None else env,timeout=args.timeout)
                if record["state"] != "PASS":
                    raise ValueError(f"{name} failed: {record.get('exit_code')}")
                if name == "python-tests":
                    text = (out/name/(name+".stderr.log")).read_text(encoding="utf-8",errors="replace")
                    match = re.search(r"Ran (\d+) tests? in",text)
                    if not match or int(match.group(1)) == 0:
                        raise ValueError("Python suite reported no test count")
                    skipped = re.search(r"skipped=(\d+)",text)
                    record["test_counts"] = {"run":int(match.group(1)),"skipped":int(skipped.group(1)) if skipped else 0}
                return record
            if strict_clippy:
                stage("strict-clippy", lambda: _full_clippy(args, root, out, frozen_source), out/"strict-clippy/clippy-receipt.json")
            def verify_data_once():
                # Data is verified once per run (user decision 2026-12-02): one CLI process mounts the
                # data with --verify-data, re-reading every source and cache byte before any suite;
                # every later process mounts in fast mode, and the data manifest must stay equal to
                # this one until the run ends.
                folder = out / "data-verify"
                options = argparse.Namespace(root=str(root), out=str(folder / "cli"), resources=str(resources),
                    queue_timeout=args.queue_timeout, timeout=args.timeout, profile=args.profile, kind="bin",
                    target_dir=str(Path(args.target_dir).resolve()), data=None, fixture=[], features=args.cli_features,
                    jobs=args.jobs, test_threads=args.test_threads, rayon_threads=args.rayon_threads,
                    package="aoww", compile_input=getattr(args, "compile_input", []), force=False)
                build(options)
                cli_receipt = json.loads((folder / "cli" / "build-receipt.json").read_text(encoding="utf-8"))
                before = manifest(args.data)
                record = checked([cli_receipt["artifact"]["path"], "defines", "--game", str(Path(args.data).resolve()),
                    "--verify-data"], "data-verify")
                if manifest(args.data) != before:
                    raise ValueError("Data changed during data verification")
                verified_data["manifest"] = before
                evidence = {"state": "PASS", "process": record, "binary": cli_receipt["artifact"],
                    "data": content_identity(before), "verify_data": True}
                write_json(folder / "data-verify-receipt.json", evidence)
                return evidence
            verified_data = {}
            stage("data-verify", verify_data_once, out / "data-verify" / "data-verify-receipt.json")
            def do_suite(name, build_name, passed, ignored, *, synthetic=False):
                options = argparse.Namespace(root=str(root),out=str(out/name),resources=str(resources),
                    queue_timeout=args.queue_timeout,timeout=args.timeout,receipt=str(out/build_name/"build-receipt.json"),
                    filter=[""],repeat=1,expected_passed=passed,expected_ignored=ignored,
                    data=None if synthetic else str(Path(args.data).resolve()),fixture=[],test_threads=args.test_threads,rayon_threads=args.rayon_threads,
                    data_scope="full",world_cache="on",exact=False,include_ignored=False,
                    reuse_result=getattr(args, "reuse_test_results", False),json_times=True,allow_all=True,
                    isolate=CORE_ISOLATED_TESTS if name == "core-suite" else ())
                if name == "tactics-suite" and tactics_subset is not None:
                    options.data = tactics_subset["root"]
                    options.fixture = [str(Path(args.data).resolve() / name) for name in TACTICS_SUBSET_FILES]
                    # execution_identity sorts fixtures; preserve that same order.
                    options.fixture.sort()
                    options.runtime_input_policy = TACTICS_SUBSET_POLICY
                return stage(name, lambda: run_tests(options), out/name/"test-receipt.json")
            do_build("air-combat-build", "aoww-air-combat", "test", "")
            do_suite("air-combat-suite", "air-combat-build", *air_combat_counts, synthetic=True)
            if tactics_subset_requested:
                try:
                    tactics_subset = _materialize_tactics_subset(args.data, out)
                finally:
                    provenance = out / "tactics-native-subset.json"
                    if provenance.is_file():
                        summary["tactics_native_subset"] = json.loads(provenance.read_text(encoding="utf-8"))
            do_build("tactics-build", "aoww-tactics", "test", "real-data-tests")
            do_suite("tactics-suite", "tactics-build", tactics_passed, tactics_ignored)
            do_build("core-build", "aoww-core", "test", "default,real-data-tests,test-support")
            do_suite("core-suite", "core-build", args.expected_passed, args.expected_ignored)
            def run_extracted():
                summary["core_extracted"] = run_extracted_core(args, root, out)
            stage("core-extracted", run_extracted, out / "core-extracted/suites.json")
            do_build("app-no-run", "aoww", "test", args.app_features)
            if run_app:
                do_suite("app-suite", "app-no-run", *app_counts)
            if contracts:
                context = "app-real" if "real-data-tests" in app_features else "app-gui"
                def run_contracts():
                    folder = contracts_out
                    command = [sys.executable, "-B", str(root/"scripts/quick_tests.py"), "--suite", "contracts",
                        "--build-context", context, "--jobs", str(args.jobs), "--offline", "--out", str(folder)]
                    contract_env = os.environ.copy()
                    contract_env["CARGO_TARGET_DIR"] = str(Path(args.target_dir).resolve())
                    process = checked(command, "contracts", env=contract_env)
                    path = folder/"summary.json"
                    evidence = json.loads(path.read_text(encoding="utf-8"))
                    if (evidence["state"] != "PASS" or evidence.get("suite") != "contracts"
                            or evidence["build_context"] != context or not evidence["groups"]):
                        raise ValueError("Contracts quick receipt failed or mismatched suite/build context")
                    unique_tests = set()
                    for group in evidence["groups"]:
                        names = group.get("selected_names")
                        if (group.get("state") != "PASS" or group.get("package") != "aoww-core"
                                or group.get("target") != "public_contracts"
                                or not isinstance(names, list) or not names
                                or any(not isinstance(name, str) or not name for name in names)
                                or len(set(names)) != len(names) or type(group.get("passed")) is not int
                                or group["passed"] != len(names)):
                            raise ValueError("Contracts quick receipt has mismatched target/test membership")
                        unique_tests.update((group["package"], group["target"], name) for name in names)
                    if (type(evidence.get("passed")) is not int
                            or evidence["passed"] != sum(group["passed"] for group in evidence["groups"])
                            or evidence["passed"] != len(unique_tests)):
                        raise ValueError("Contracts quick receipt has inconsistent unique passed counts")
                    summary["contracts"] = {"process": process, "receipt": {"path":str(path), "sha256":file_hash(path)},
                        "build_context":context, "passed":evidence["passed"], "groups":evidence["groups"]}
                    return evidence
                stage("contracts", run_contracts)
            cli = do_build("cli-build", "aoww", "bin", args.cli_features)
            bench_command = [cli["artifact"]["path"],"bench","--game",str(Path(args.data).resolve()),
                "--days","3","--checkpoints","1,3","--threads","1,8","--repeat","1","--war","historical"]
            def bench():
                before = manifest(args.data)
                record = checked(bench_command,"bench")
                output = (out/"bench/bench.stdout.log").read_text(encoding="utf-8",errors="replace")
                checkpoints = parse_bench_checkpoints(output)
                if manifest(args.data) != before:
                    raise ValueError("Bench data changed during execution")
                current, _ = current_build(cli,root)
                if not valid_receipt(cli,current):
                    raise ValueError("Bench binary/compilation inputs stale")
                evidence = {"state":"PASS","process":record,"checkpoints":checkpoints,
                    "binary":cli["artifact"],"data":content_identity(before),"verify_data":False,
                    "data_verified_by":"data-verify"}
                write_json(out/"bench/bench-receipt.json",evidence)
                return evidence
            stage("bench",bench)
            for name, command in [
                ("python-tests",[sys.executable,"-m","unittest","discover","-s","scripts","-p","test_*.py"]),
                ("architecture",[sys.executable,"scripts/check_architecture.py", "--root", str(root), "--out", str(out/"architecture/architecture.json")]),
                ("doc-links",[sys.executable,"scripts/check_doc_links.py", "--root", str(root), "--output-dir", str(out/"doc-links/report")]),
                ("diff-check",["git","diff","--check"])]:
                stage(name,lambda c=command,n=name:checked(c,n))
            if source_manifest(root)!=frozen_source:
                raise ValueError("Full validation source changed: STALE")
            if manifest(args.data)!=verified_data["manifest"]:
                raise ValueError("Full validation data changed after data-verify: STALE")
            summary["state"] = "PASS"
    except BaseException as error:
        summary["error"] = f"{type(error).__name__}: {error}"
        raise
    finally:
        for key,value in old_env.items():
            if value is None: os.environ.pop(key,None)
            else: os.environ[key]=value
        summary["total_seconds"] = time.perf_counter()-total
        planned = (["strict-clippy"] if strict_clippy else []) + ["data-verify", "air-combat-build","air-combat-suite","tactics-build","tactics-suite","core-build","core-suite","core-extracted","app-no-run"]
        if run_app: planned.append("app-suite")
        if contracts: planned.append("contracts")
        planned += ["cli-build","bench","python-tests","architecture","doc-links","diff-check"]
        summary["planned_stages"] = planned
        summary["not_run_stages"] = [name for name in planned if name not in {row["name"] for row in summary["stages"]}]
        write_json(out/"full-summary.json",summary)
    return 0


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    full_parser = commands.add_parser("full", help="serialized formal validation; full data verification is mandatory")
    add_full_arguments(full_parser)
    stage_parser = commands.add_parser("core-extracted", help="run only the extracted Core stage of full validation")
    for flag in ("out", "data", "target-dir"):
        stage_parser.add_argument("--" + flag, required=True)
    stage_parser.add_argument("--profile", choices=("release", "fast", "iterate"), default="iterate")
    stage_parser.add_argument("--jobs", type=int, default=8)
    stage_parser.add_argument("--test-threads", type=int, default=8)
    stage_parser.add_argument("--rayon-threads", type=int, choices=range(1, 9), default=8)
    stage_parser.add_argument("--timeout", type=float, default=3600)
    for name in ("build", "test", "exec", "snapshot"):
        p = commands.add_parser(name)
        p.add_argument("--root", default=str(Path(__file__).resolve().parents[1]))
        p.add_argument("--out", required=True)
        p.add_argument("--resources")
        p.add_argument("--queue-timeout", type=float, default=1800)
        p.add_argument("--timeout", type=float, default=3600)
        if name == "build":
            p.add_argument("--profile", choices=("release", "fast", "iterate"), default="release")
            p.add_argument("--kind", choices=("test", "bin"), default="test")
            p.add_argument("--target-dir", required=True)
            p.add_argument("--data")
            p.add_argument("--package", default="aoww")
            p.add_argument("--compile-input", action="append", default=[])
            p.add_argument("--fixture", action="append", default=[])
            p.add_argument("--features", default="real-data-tests")
            p.add_argument("--jobs", type=int, default=16, help="Cargo jobs (default: 16)")
            p.add_argument("--test-threads", type=int, default=1)
            p.add_argument("--rayon-threads", type=int, default=2)
            p.add_argument("--force", action="store_true")
        elif name == "test":
            p.add_argument("--receipt", required=True)
            p.add_argument("--filter", required=True, action="append")
            p.add_argument("--repeat", type=int, default=1)
            p.add_argument("--expected-passed", type=int)
            p.add_argument("--expected-ignored", type=int, default=0)
            p.add_argument("--data")
            p.add_argument("--fixture", action="append")
            p.add_argument("--test-threads", type=int)
            p.add_argument("--rayon-threads", type=int)
            p.add_argument("--world-cache", choices=("on", "off"), default="on")
            p.add_argument("--data-scope", choices=("full", "simulation"), default="full")
            p.add_argument("--exact", action="store_true")
            p.add_argument("--include-ignored", action="store_true")
            p.add_argument("--reuse-result", action="store_true")
            p.add_argument("--json-times", action="store_true", help="runtime-only libtest JSON timing and Top50")
        elif name == "exec":
            p.add_argument("args", nargs=argparse.REMAINDER)
            p.add_argument("--clean-tmp", choices=("off", "report", "apply"), default="report",
                           help="scratch under target/ after the batch: report it (default), remove the eligible part, or ignore it")
            p.add_argument("--scratch-scope", choices=("all", "explicit"), default="all",
                           help="all: default scratch discovery plus named dirs; explicit: scan only named existing tmp directories")
            p.add_argument("--scratch-dir", dest="scratch_dirs", action="append", default=[],
                           help="existing tmp directory inside target, repository-relative or bounded absolute; repeatable")
        elif name == "snapshot":
            p.add_argument("--data")
            p.add_argument("--data-scope", choices=("full", "simulation"), default="full")
    args = parser.parse_args()
    try:
        if args.command == "full":
            return run_full(args)
        elif args.command == "core-extracted":
            root = Path(__file__).resolve().parents[1]
            if min(args.jobs, args.test_threads, args.timeout) <= 0 or not Path(args.data).is_dir():
                raise ValueError("Expected a data directory and positive limits")
            out = Path(args.out).resolve()
            with heavy_lane(resource_directory(root), 1800):
                print(json.dumps(run_extracted_core(args, root, out)))
        elif args.command == "build":
            if min(args.jobs, args.test_threads, args.rayon_threads) < 1:
                raise ValueError("Thread/job limits must be positive")
            build(args)
        elif args.command == "test":
            if args.repeat < 1:
                raise ValueError("Repeat count must be positive")
            run_tests(args)
        elif args.command == "snapshot":
            value = {"source": source_manifest(args.root), "config": external_config(args.root)}
            if args.data:
                value["data"] = manifest(args.data, data_scope=args.data_scope)
            value["fixtures"] = [manifest(v) for k, v in sorted(os.environ.items()) if k.startswith("AOWW_LEGACY_")]
            value["sha256"] = digest(value)
            write_json(args.out, value)
        else:
            result = run_exec(args)
            print(json.dumps(result))
            return result["exit_code"]
    except (ValueError, OSError, TimeoutError, subprocess.TimeoutExpired, KeyboardInterrupt) as error:
        write_json(Path(args.out).parent / (Path(args.out).name + ".failure.json") if args.command == "snapshot"
                   else Path(args.out) / "failure.json", {"state": "FAIL", "error": f"{type(error).__name__}: {error}",
                   "command": sys.argv, "finished_unix": time.time()})
        print(f"validation: {type(error).__name__}: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
