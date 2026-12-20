"""Full-validation workflow, lock and tactics-subset tests; no Cargo build or game install."""
import argparse
from contextlib import ExitStack, nullcontext
import copy
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
import unittest
from unittest.mock import patch

import validation as v
import validation_process as vp


class ExtractedCoverage(unittest.TestCase):
    def test_runtime_and_domain_contract_inventory(self):
        with tempfile.TemporaryDirectory() as temp:
            tests = Path(temp) / "crates/core/tests"
            tests.mkdir(parents=True)
            for name in ("new_contracts", "new_runtime", "core_runtime", "helpers"):
                (tests / f"{name}.rs").touch()
            targets = v.extracted_core_targets(Path(temp))
            self.assertEqual(targets, sorted({*v.CORE_EXTRACTED, "new_contracts", "new_runtime"}))
            self.assertIn("sim_contracts", targets)
            self.assertIn("fronts_contracts", targets)
            with self.assertRaises(ValueError):
                v.extracted_execution("Running tests/new_runtime.rs (bin)", targets)


class FullValidation(unittest.TestCase):
    def test_nested_abort_preserves_failed_parent(self):
        failed = "test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out;"
        log = "running 1 test\nrunning 1 test\nprocess exited abnormally\n" + failed
        self.assertEqual(v.parse_test_results(log), ([failed], True))

    def test_extracted_target_identity_cannot_be_replaced_by_duplicate(self):
        targets = ["army_runtime", "script_runtime"]
        army = "     Running tests/army_runtime.rs (binary)\n"
        script = "     Running tests\\script_runtime.rs (binary)\n"
        self.assertEqual(v.extracted_execution(script + army, targets), targets[::-1])
        with self.assertRaises(ValueError):
            v.extracted_execution(army * 2, targets)

    def test_extracted_receipt_rejects_missing_empty_or_filtered_suites(self):
        row = "test result: ok. 3 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out;\n"
        targets = ["army_runtime", "script_runtime"]
        self.assertEqual(v.extracted_counts(row * 2, targets)["passed"], 6)
        for extra in ("", row.replace("3 passed", "0 passed"), row.replace("0 filtered", "1 filtered")):
            with self.subTest(extra=extra), self.assertRaises(ValueError):
                v.extracted_counts(row + extra, targets)

    """Exercise orchestration through real on-disk mocked receipts, without Cargo."""
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        (self.root / 'Cargo.toml').write_text('[package]\nname="aoww"\nversion="0.1.0"\n[features]\napp=[]\ngui=["app"]\ndesktop=["gui"]\nreal-data-tests=[]\n',encoding='utf-8')
        parser = argparse.ArgumentParser()
        v.add_full_arguments(parser)
        self.args = parser.parse_args(["--root", str(self.root), "--out", str(self.root/"target/batch"),
            "--data", str(self.root/"data"), "--target-dir", str(self.root/"target"),
            "--expected-passed", "1", "--expected-ignored", "1"])
        self.real_manifest = v.manifest
        self.calls = []
        self.data_verify_builds = []
        self.mismatch = False
        self.tactics_failure = None
        self.air_combat_failure = None
        self.quick_fail = False
        self.quick_mutation = None
        self.contract_env = None
        self.clippy_failure = False
        self.clippy_mutation = None
        self.clippy_context = "strict-clippy"
        self.clippy_env = None
        self.stack = ExitStack()
        self.addCleanup(self.stack.close)
        self.stack.enter_context(patch.object(v, "heavy_lane", side_effect=lambda *args, **kwargs: nullcontext()))
        for name, value in (("source_manifest", {}), ("manifest", {}), ("current_build", ({}, {})),
                            ("valid_receipt", True), ("parse_bench_checkpoints", []),
                            ("tool_identity", {"cargo": {"path": "cargo"}, "rustc": {"path": "rustc"}}),
                            ("_clippy_identity", {"fixture": "clippy-tools"})):
            self.stack.enter_context(patch.object(v, name, return_value=value))
        self.real_preflight = v.preflight_features
        self.preflight = self.stack.enter_context(patch.object(v, "preflight_features", side_effect=self.fake_preflight))
        self.build = self.stack.enter_context(patch.object(v, "build", side_effect=self.fake_build))
        self.stack.enter_context(patch.object(v, "run_tests", side_effect=self.fake_tests))
        self.stack.enter_context(patch.object(v, "measured", side_effect=self.fake_measured))

    def fake_preflight(self, root, package, requested, kind, out, timeout):
        tokens=requested.replace(","," ").split()
        expected=sorted(tokens)
        v.write_json(Path(out) / "feature-preflight-receipt.json", {
            "state": "PASS", "package": package, "requested": tokens, "kind": kind, "expected_features": expected})
        return expected

    def fake_build(self, args):
        # The data-verify stage's CLI build is checked on its own; the suite builds keep their order.
        if Path(args.out).parent.name == "data-verify":
            self.data_verify_builds.append(copy.deepcopy(args))
        else:
            self.calls.append(("build", copy.deepcopy(args)))
        v.write_json(Path(args.out)/"build-receipt.json", {"reused":True, "artifact":{"path":"frozen.exe"}})

    def fake_tests(self, args):
        self.calls.append(("tests", copy.deepcopy(args)))
        names = ["test"+str(n) for n in range(args.expected_passed)]
        ignored = ["ignored"+str(n) for n in range(args.expected_ignored)]
        times = {"counts":{"passed":len(names), "ignored":len(ignored)},
            "tests":[{"test":n,"result":"ok","seconds":0.1} for n in names]
                  + [{"test":n,"result":"ignored","seconds":None} for n in ignored]}
        if self.mismatch and "app-suite" in args.out:
            times["tests"][0]["test"] = "wrong-name"
        if self.tactics_failure and Path(args.out).name == "tactics-suite":
            if self.tactics_failure == "missing":
                raise ValueError("tactics data unavailable")
            if self.tactics_failure == "name":
                times["tests"][0]["test"] = "wrong-name"
            if self.tactics_failure == "ignored":
                times["tests"][0]["result"] = "ignored"
            if self.tactics_failure == "count":
                times["counts"]["passed"] -= 1
        if self.air_combat_failure and Path(args.out).name == "air-combat-suite":
            if self.air_combat_failure == "missing":
                raise ValueError("air combat inventory unavailable")
            if self.air_combat_failure == "name":
                times["tests"][0]["test"] = "wrong-name"
            if self.air_combat_failure == "ignored":
                times["tests"][0]["result"] = "ignored"
            if self.air_combat_failure == "count":
                times["counts"]["passed"] -= 1
        v.write_json(Path(args.out)/"test-receipt.json", {"samples":[{"test_times":times}],
            "test_selection":{"per_filter":{"":{"matches":sorted(names+ignored),"ignored":ignored}}}})

    def fake_measured(self, command, root, out, name, **kwargs):
        self.calls.append((name, list(command)))
        out = Path(out)
        out.mkdir(parents=True, exist_ok=True)
        (out/(name+".stdout.log")).write_text("", encoding="utf-8")
        (out/(name+".stderr.log")).write_text("Ran 3 tests in 0.1s", encoding="utf-8")
        if name == "core-extracted":
            (out/(name+".stderr.log")).write_text(
                "".join(f"     Running tests/{target}.rs (binary)\n" for target in v.CORE_EXTRACTED), encoding="utf-8")
            self.assertEqual(command.count("--test"), len(v.CORE_EXTRACTED))
            for target in v.CORE_EXTRACTED:
                self.assertIn(target, command)
            (out/(name+".stdout.log")).write_text(
                "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s\n"
                * len(v.CORE_EXTRACTED), encoding="utf-8")
        if name in {"strict-clippy", "strict-clippy-core-default"}:
            self.clippy_env = kwargs["env"]
            events = [{"reason": "build-finished", "success": True}]
            if name == "strict-clippy-core-default":
                events.append({"reason": "compiler-artifact", "features": [], "profile": {"test": False},
                    "target": {"kind": ["lib"], "src_path": str(self.root / "crates/core/src/lib.rs")}})
            if self.clippy_mutation and name == self.clippy_context:
                self.clippy_mutation(events)
            (out/(name+".stdout.log")).write_text("\n".join(json.dumps(row) for row in events), encoding="utf-8")
            if self.clippy_failure and name == self.clippy_context:
                return {"state": "FAIL", "exit_code": 1}
        if name == "contracts":
            self.contract_env = kwargs["env"]
            folder = Path(command[command.index("--out")+1])
            context = command[command.index("--build-context")+1]
            receipt = {"state":"FAIL" if self.quick_fail else "PASS", "suite":"contracts",
                "build_context":context,"passed":21,"groups":[{"state":"PASS", "package":"aoww-core", "target":"public_contracts",
                    "passed":21,"selected_names":["contract"+str(n) for n in range(21)],
                    "production_core_artifact":{"fresh":True,"filenames":["core.rlib"]}}]}
            if self.quick_mutation:
                self.quick_mutation(receipt)
            v.write_json(folder/"summary.json", receipt)
        return {"state":"PASS","exit_code":0}

    def summary(self):
        return json.loads((Path(self.args.out)/"full-summary.json").read_text())

    def test_tactics_native_subset_routes_only_tactics_and_checks_real_snapshots(self):
        self.args.tactics_native_subset = True
        data = Path(self.args.data)
        for name in v.TACTICS_SUBSET_FILES:
            path = data / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(name.encode())
        original_tests = self.fake_tests
        def with_snapshots(args):
            original_tests(args)
            if Path(args.out).name == "tactics-suite":
                path = Path(args.out) / "test-receipt.json"
                row = json.loads(path.read_text())
                observations = {"data": v.snapshot_record(self.real_manifest(args.data)),
                    "fixtures": [v.snapshot_record(self.real_manifest(p)) for p in sorted(args.fixture)]}
                row.update(observations_before=observations, observations_after=observations)
                v.write_json(path, row)
        with patch.object(v, "manifest", side_effect=self.real_manifest), patch.object(v, "run_tests", side_effect=with_snapshots):
            self.assertEqual(0, v.run_full(self.args))
        runs = [a for kind, a in self.calls if kind == "tests"]
        tactics = next(a for a in runs if Path(a.out).name == "tactics-suite")
        core = next(a for a in runs if Path(a.out).name == "core-suite")
        self.assertEqual(v.TACTICS_SUBSET_POLICY, tactics.runtime_input_policy)
        self.assertEqual("full", tactics.data_scope)
        self.assertEqual([str(data / name) for name in v.TACTICS_SUBSET_FILES], tactics.fixture)
        self.assertEqual(str(data), core.data)
        self.assertEqual([], core.fixture)
        self.assertFalse(hasattr(core, "runtime_input_policy"))
        self.assertEqual("PASS", self.summary()["tactics_native_subset"]["state"])
        self.assertEqual(v.TACTICS_SUITE_COUNTS[0], next(row for row in self.summary()["stages"] if row["name"] == "tactics-suite")["counts"]["passed"])

    def test_contracts_context_uses_resolved_app_cfgs_for_equivalent_cli_forms(self):
        manifest = self.root / "Cargo.toml"
        with manifest.open("a", encoding="utf-8") as stream:
            stream.write('[dev-dependencies]\nexternal={path="crates/external"}\n')
        dependency = self.root / "crates/external/Cargo.toml"
        dependency.parent.mkdir(parents=True)
        dependency.write_text('[package]\nname="external"\nversion="0.1.0"\n[features]\nreal-data-tests=[]\n', encoding="utf-8")
        for index, features in enumerate(("gui,real-data-tests", "gui real-data-tests", "aoww/gui,aoww/real-data-tests", "gui,external/real-data-tests")):
            with self.subTest(features=features):
                self.args.out = str(self.root / "target" / ("feature-context-" + str(index)))
                self.args.app_features = features
                self.args.contracts = True
                self.assertEqual(0, v.run_full(self.args))
                expected = "app-gui" if features == "gui,external/real-data-tests" else "app-real"
                self.assertEqual(expected, self.summary()["contracts"]["build_context"])
                app_build = [options for kind, options in self.calls if kind == "build" and options.package == "aoww" and options.kind == "test"][-1]
                self.assertEqual(features, app_build.features)  # preserve original Cargo flags

    def test_default_retains_core_json_and_app_compile_only(self):
        self.assertEqual(0, v.run_full(self.args))
        runs = [a for kind,a in self.calls if kind == "tests"]
        self.assertEqual(3, len(runs))
        self.assertFalse(self.args.reuse_test_results)
        self.assertTrue(all(run.reuse_result is False for run in runs))
        self.assertTrue(all(not hasattr(run, "runtime_input_policy") for run in runs))
        self.assertIsNone(self.summary()["tactics_native_subset"])
        tactics, core = (next(run for run in runs if Path(run.out).name == name) for name in ("tactics-suite", "core-suite"))
        self.assertTrue(core.json_times)
        self.assertEqual(8, core.test_threads)
        self.assertEqual((v.CORE_ISOLATED_TESTS, ()), (core.isolate, tactics.isolate))
        self.assertEqual((*v.TACTICS_SUITE_COUNTS, [""], True, True, "full", False),
            (tactics.expected_passed, tactics.expected_ignored, tactics.filter, tactics.allow_all,
             tactics.json_times, tactics.data_scope, tactics.include_ignored))
        self.assertEqual(Path(self.args.out)/"tactics-build/build-receipt.json", Path(tactics.receipt))
        builds = [a for kind, a in self.calls if kind == "build"]
        self.assertEqual(("aoww-tactics", "real-data-tests", "test"),
            (builds[1].package, builds[1].features, builds[1].kind))
        self.assertTrue((Path(self.args.out)/"tactics-test-times.json").is_file())
        summary = self.summary()
        self.assertFalse(summary['reuse_test_results_requested'])
        self.assertEqual({'newly_executed': ['air-combat-suite', 'tactics-suite', 'core-suite'],
                          'reused': []}, summary['runtime_test_stages'])
        self.assertIn("App test runtime", summary["not_run_by_this_command"])
        self.assertNotIn("public_contracts", summary["not_run_by_this_command"])
        self.assertIn("separate synthetic public_contracts in App build context", summary["not_run_by_this_command"])
        self.assertNotIn("app-suite", [row["name"] for row in summary["stages"]])
        self.assertFalse(summary["strict_clippy"])
        self.assertIn("all-target/all-feature strict Clippy", summary["not_run_by_this_command"])
        self.assertNotIn("strict-clippy", [kind for kind, _ in self.calls])
        self.assertEqual("app,real-data-tests", [a.features for kind,a in self.calls if kind=="build"][-1])
        for name, flag in (("architecture", "--out"), ("doc-links", "--output-dir")):
            command, = [command for kind, command in self.calls if kind == name]
            self.assertEqual(str(self.root), command[command.index("--root") + 1])
            self.assertTrue(Path(command[command.index(flag) + 1]).is_relative_to(Path(self.args.out)))

    def test_full_result_reuse_opt_in_forwards_four_suites_and_reports_actual_execution(self):
        parser = argparse.ArgumentParser()
        v.add_full_arguments(parser)
        parsed = parser.parse_args(['--out', self.args.out, '--data', self.args.data,
            '--target-dir', self.args.target_dir, '--expected-passed', '1', '--expected-ignored', '1',
            '--reuse-test-results'])
        self.assertTrue(parsed.reuse_test_results)
        self.args.reuse_test_results = parsed.reuse_test_results
        self.args.run_app_tests = True
        self.args.expected_app_passed, self.args.expected_app_ignored = 2, 1

        def cached_or_fresh(args):
            self.fake_tests(args)
            path = Path(args.out) / 'test-receipt.json'
            proof = json.loads(path.read_text())
            proof['reused'] = Path(args.out).name in {'core-suite', 'app-suite'}
            v.write_json(path, proof)

        with patch.object(v, 'run_tests', side_effect=cached_or_fresh):
            self.assertEqual(0, v.run_full(self.args))
        runs = [args for kind, args in self.calls if kind == 'tests']
        self.assertEqual(['air-combat-suite', 'tactics-suite', 'core-suite', 'app-suite'],
                         [Path(args.out).name for args in runs])
        self.assertTrue(all(args.reuse_result is True for args in runs))
        summary = self.summary()
        self.assertTrue(summary['reuse_test_results_requested'])
        self.assertEqual({'newly_executed': ['air-combat-suite', 'tactics-suite'],
                          'reused': ['core-suite', 'app-suite']}, summary['runtime_test_stages'])
        stages = {row['name']: row for row in summary['stages']}
        for name in ('air-combat-suite', 'tactics-suite', 'core-suite', 'app-suite'):
            reused = name in {'core-suite', 'app-suite'}
            self.assertIs(stages[name]['reused'], reused)
            self.assertIs(stages[name]['runtime_newly_executed'], not reused)

    def test_moved_air_combat_coverage_is_mandatory_synthetic_and_receipted(self):
        self.assertEqual(0, v.run_full(self.args))
        build = next(args for kind, args in self.calls if kind == "build" and args.package == "aoww-air-combat")
        suite = next(args for kind, args in self.calls if kind == "tests" and Path(args.out).name == "air-combat-suite")
        self.assertEqual((build.kind, build.features, build.data), ("test", "", None))
        self.assertEqual((suite.expected_passed, suite.expected_ignored, suite.data, suite.filter, suite.allow_all,
                          suite.json_times, suite.include_ignored), (36, 0, None, [""], True, True, False))
        self.assertEqual(Path(build.out) / "build-receipt.json", Path(suite.receipt))
        times = json.loads((Path(self.args.out) / "air-combat-test-times.json").read_text())
        self.assertEqual(times["counts"], {"passed": 36, "ignored": 0})
        self.assertEqual(len({row["test"] for row in times["tests"]}), 36)
        self.assertEqual([row["name"] for row in self.summary()["stages"][:2]], ["data-verify", "air-combat-build"])

    def test_moved_air_combat_inventory_failures_stop_before_tactics_or_core(self):
        for failure in ("missing", "name", "ignored", "count"):
            with self.subTest(failure=failure):
                self.air_combat_failure = failure
                self.calls.clear()
                with self.assertRaises(ValueError):
                    v.run_full(self.args)
                summary = self.summary()
                self.assertEqual(summary["state"], "FAIL")
                self.assertEqual(summary["stages"][-1]["name"], "air-combat-suite")
                self.assertIn("tactics-build", summary["not_run_stages"])
                self.assertIn("core-build", summary["not_run_stages"])
                self.assertFalse(any(kind == "build" and args.package != "aoww-air-combat" for kind, args in self.calls))

    def test_data_is_verified_once_before_the_suites_and_must_stay_unchanged(self):
        envs = []
        measured = self.fake_measured
        def recording(command, root, out, name, **kwargs):
            envs.append((name, kwargs["env"]))
            return measured(command, root, out, name, **kwargs)
        with patch.object(v, "measured", side_effect=recording):
            self.assertEqual(0, v.run_full(self.args))
        summary = self.summary()
        self.assertEqual(summary["stages"][0]["name"], "data-verify")
        self.assertIn("once per run", summary["data_verification"])
        (cli,) = self.data_verify_builds
        self.assertEqual(("aoww", "bin", self.args.cli_features), (cli.package, cli.kind, cli.features))
        (verify,) = [command for name, command in self.calls if name == "data-verify"]
        self.assertEqual(verify, ["frozen.exe", "defines", "--game", str(Path(self.args.data).resolve()), "--verify-data"])
        self.assertTrue(envs and all("AOWW_VERIFY_DATA" not in env for _, env in envs))
        receipt = json.loads((Path(self.args.out) / "data-verify" / "data-verify-receipt.json").read_text())
        self.assertTrue(receipt["verify_data"])
        bench = json.loads((Path(self.args.out) / "bench" / "bench-receipt.json").read_text())
        self.assertEqual((False, "data-verify"), (bench["verify_data"], bench["data_verified_by"]))

    def test_data_changed_after_verification_fails_the_run(self):
        seen = []
        def drifting(*args, **kwargs):
            # The data is stable through every stage, then differs at the final check.
            seen.append(1)
            return {"sha256": "after"} if any(name == "diff-check" for name, _ in self.calls) else {"sha256": "verified"}
        with patch.object(v, "manifest", side_effect=drifting):
            with self.assertRaisesRegex(ValueError, "data changed after data-verify"):
                v.run_full(self.args)
        self.assertEqual(self.summary()["state"], "FAIL")
        self.assertTrue(seen)

    def test_tactics_default_precedes_core_and_has_exact_timings(self):
        self.assertEqual(0, v.run_full(self.args))
        stages = [row["name"] for row in self.summary()["stages"]]
        self.assertEqual(["data-verify", "air-combat-build", "air-combat-suite", "tactics-build", "tactics-suite", "core-build", "core-suite"],
            stages[:7])
        times = json.loads((Path(self.args.out)/"tactics-test-times.json").read_text())
        self.assertEqual(v.TACTICS_SUITE_COUNTS, (times["counts"]["passed"], times["counts"]["ignored"]))
        self.assertEqual(v.TACTICS_SUITE_COUNTS[0], len({row["test"] for row in times["tests"]}))

    def test_tactics_missing_or_mismatched_discovery_cannot_reach_core(self):
        for failure in ("missing", "name", "ignored", "count"):
            with self.subTest(failure=failure):
                self.tactics_failure = failure
                self.calls.clear()
                with self.assertRaises(ValueError):
                    v.run_full(self.args)
                summary = self.summary()
                self.assertEqual("FAIL", summary["state"])
                self.assertEqual("tactics-suite", summary["stages"][-1]["name"])
                self.assertIn("core-build", summary["not_run_stages"])
                self.assertIn("cli-build", summary["not_run_stages"])
                self.assertFalse(any(kind == "build" and args.package == "aoww-core" for kind, args in self.calls))

    def test_tactics_counts_must_be_positive_and_nonnegative(self):
        for passed, ignored in ((0, 0), (-1, 0), (40, -1)):
            with self.subTest(passed=passed, ignored=ignored):
                self.args.expected_tactics_passed, self.args.expected_tactics_ignored = passed, ignored
                with self.assertRaises(ValueError):
                    v.run_full(self.args)
                self.build.assert_not_called()

    def test_strict_clippy_with_a_dedicated_target_is_not_reported_stale(self):
        self.args.strict_clippy = True
        dedicated = self.root / "target" / "dedicated"
        self.args.target_dir = str(dedicated)
        with patch.dict(os.environ):
            os.environ.pop("CARGO_BUILD_BUILD_DIR", None)
            self.assertEqual(0, v.run_full(self.args))
        self.assertEqual(str(dedicated.resolve()), self.clippy_env["CARGO_BUILD_BUILD_DIR"])
        self.assertEqual(2, len([name for name, _ in self.calls if name.startswith("strict-clippy")]))

    def test_strict_clippy_runs_both_contexts_before_builds_and_preserves_runtime(self):
        self.args.strict_clippy = True
        with patch.dict(os.environ, RUSTC_BOOTSTRAP="1"):
            self.assertEqual(0, v.run_full(self.args))
            self.assertEqual("1", os.environ["RUSTC_BOOTSTRAP"])
        checks = [command for name, command in self.calls if name.startswith("strict-clippy")]
        self.assertEqual(2, len(checks))
        self.assertEqual(["strict-clippy", "strict-clippy-core-default"], [name for name, _ in self.calls[:2]])
        core = checks[1]
        for flag in ("--locked", "--offline", "--lib", "--no-default-features"):
            self.assertIn(flag, core)
        self.assertEqual("aoww-core", core[core.index("-p") + 1])
        for flag in ("--workspace", "--all-targets", "--all-features", "--features"):
            self.assertNotIn(flag, core)
        for flag in ("--profile", "--jobs", "--target-dir"):
            self.assertEqual(checks[0][checks[0].index(flag) + 1], core[core.index(flag) + 1])
        self.assertEqual(["-D", "warnings"], core[core.index("--") + 1:])
        self.assertEqual("strict-clippy", self.calls[0][0])
        self.assertEqual(self.preflight.call_count,5)
        self.assertEqual([row['context'] for row in self.summary()['feature_preflight']],['air-combat','tactics','core','app','cli'])
        self.assertTrue(all(row['state']=='PASS' for row in self.summary()['feature_preflight']))
        self.assertFalse(any('preflight' in name for name in self.summary()['planned_stages']))
        command = checks[0]
        for flag in ("--locked", "--offline", "--workspace", "--all-targets", "--all-features"):
            self.assertIn(flag, command)
        self.assertEqual(["-D", "warnings"], command[command.index("--") + 1:])
        self.assertEqual(str(self.root / "target"), command[command.index("--target-dir") + 1])
        self.assertNotIn("RUSTC_BOOTSTRAP", self.clippy_env)
        self.assertEqual(3, len([args for name, args in self.calls if name == "tests"]))
        summary = self.summary()
        self.assertTrue(summary["strict_clippy"])
        self.assertEqual(summary["planned_stages"], [row["name"] for row in summary["stages"]])
        self.assertEqual([], summary["not_run_stages"])
        self.assertNotIn("all-target/all-feature strict Clippy", summary["not_run_by_this_command"])
        receipt = json.loads((Path(self.args.out) / "strict-clippy/clippy-receipt.json").read_text())
        self.assertEqual(("PASS", 0, 0, False),
            (receipt["state"], receipt["warnings"], receipt["errors"], receipt["test_runtime_executed"]))
        self.assertEqual(["workspace-all-features", "core-default-lib"], [c["context"] for c in receipt["contexts"]])
        self.assertEqual(receipt["command"], receipt["contexts"][0]["command"])
        self.assertEqual(receipt["process"], receipt["contexts"][0]["process"])
        self.assertEqual(receipt["artifacts"], receipt["contexts"][0]["artifacts"])
        self.assertIn("Core lib", receipt["scope"])
        self.assertEqual(1, receipt["contexts"][1]["validated_core_lib_artifact_count"])
        self.assertEqual([], receipt["contexts"][1]["validated_core_lib_features"])

    def test_strict_clippy_receipt_records_compile_input_digests_instead_of_rows(self):
        self.args.strict_clippy = True
        sdk = self.root / "target/sdk-input.bin"
        sdk.parent.mkdir(parents=True, exist_ok=True)
        sdk.write_bytes(b"sdk")
        self.args.compile_input = [str(sdk)]
        def only_the_sdk(path, *args, **kwargs):
            return self.real_manifest(path) if str(path) == str(sdk) else {}
        with patch.object(v, "manifest", side_effect=only_the_sdk):
            self.assertEqual(0, v.run_full(self.args))
        receipt = json.loads((Path(self.args.out) / "strict-clippy/clippy-receipt.json").read_text())
        self.assertEqual([v.snapshot_record(self.real_manifest(sdk))], receipt["compile_inputs"])
        self.assertEqual(1, receipt["compile_inputs"][0]["file_count"])
        self.assertNotIn("files", receipt["compile_inputs"][0])
        self.assertNotIn("observations", receipt["compile_inputs"][0])

    def test_strict_clippy_failure_stops_before_builds_and_keeps_missing_stages(self):
        self.args.strict_clippy = True
        self.clippy_failure = True
        with self.assertRaisesRegex(ValueError, "strict-clippy failed"):
            v.run_full(self.args)
        self.build.assert_not_called()
        self.assertEqual(["strict-clippy"], [name for name, _ in self.calls])
        summary = self.summary()
        self.assertEqual("FAIL", summary["state"])
        self.assertEqual(["strict-clippy"], [row["name"] for row in summary["stages"]])
        self.assertEqual("FAIL", summary["stages"][0]["state"])
        self.assertIn("core-build", summary["not_run_stages"])
        self.assertIn("core-suite", summary["not_run_stages"])
        self.assertIn("cli-build", summary["not_run_stages"])

    def test_strict_clippy_cannot_claim_pass_from_incomplete_or_warning_output(self):
        self.args.strict_clippy = True
        mutations = {
            "missing finish": lambda events: events.clear(),
            "failed finish": lambda events: events[0].update(success=False),
            "duplicate finish": lambda events: events.append(dict(events[0])),
            "warning": lambda events: events.append({"reason": "compiler-message", "message": {"level": "warning"}}),
            "error": lambda events: events.append({"reason": "compiler-message", "message": {"level": "error"}}),
        }
        for name, mutate in mutations.items():
            with self.subTest(name=name):
                self.clippy_mutation = mutate
                with self.assertRaisesRegex(ValueError, "diagnostics or incomplete"):
                    v.run_full(self.args)
                self.build.assert_not_called()
                self.assertEqual("FAIL", self.summary()["state"])
                self.assertFalse((Path(self.args.out) / "strict-clippy/clippy-receipt.json").exists())

    def test_core_default_clippy_failure_never_publishes_pass_or_builds(self):
        self.args.strict_clippy = True
        self.clippy_context = "strict-clippy-core-default"
        failures = {
            "process": None,
            "incomplete": lambda events: events.clear(),
            "warning": lambda events: events.append({"reason": "compiler-message", "message": {"level": "warning"}}),
            "error": lambda events: events.append({"reason": "compiler-message", "message": {"level": "error"}}),
        }
        for label, mutation in failures.items():
            with self.subTest(failure=label):
                self.calls.clear()
                self.clippy_failure = label == "process"
                self.clippy_mutation = mutation
                with self.assertRaises(ValueError):
                    v.run_full(self.args)
                self.build.assert_not_called()
                self.assertEqual(["strict-clippy", "strict-clippy-core-default"], [name for name, _ in self.calls])
                self.assertEqual("FAIL", self.summary()["state"])
                self.assertFalse((Path(self.args.out) / "strict-clippy/clippy-receipt.json").exists())

    def test_core_default_clippy_requires_actual_feature_empty_lib_artifact(self):
        self.args.strict_clippy = True
        self.clippy_context = "strict-clippy-core-default"
        mutations = {
            "missing": lambda events: events.pop(),
            "wrong source": lambda events: events[1]["target"].update(src_path=str(self.root / "src/lib.rs")),
            "wrong kind": lambda events: events[1]["target"].update(kind=["bin"]),
            "test harness": lambda events: events[1]["profile"].update(test=True),
            "missing features": lambda events: events[1].pop("features"),
            "support feature": lambda events: events[1].update(features=["test-support"]),
            "mixed feature leak": lambda events: events.append({**events[1], "features": ["real-data-tests"]}),
        }
        for label, mutation in mutations.items():
            with self.subTest(artifact=label):
                self.clippy_mutation = mutation
                with self.assertRaisesRegex(ValueError, "Core default"):
                    v.run_full(self.args)
                self.build.assert_not_called()
                self.assertEqual("FAIL", self.summary()["state"])
                self.assertFalse((Path(self.args.out) / "strict-clippy/clippy-receipt.json").exists())

    def test_core_default_clippy_freeze_changes_stop_before_builds(self):
        self.args.strict_clippy = True
        self.clippy_context = "strict-clippy-core-default"
        for field in ("source", "tool", "environment", "input"):
            with self.subTest(field=field):
                changed = [False]
                self.clippy_mutation = lambda events: changed.__setitem__(0, True)
                with ExitStack() as guards:
                    if field == "source":
                        guards.enter_context(patch.object(v, "source_manifest", side_effect=lambda root: {"changed": True} if changed[0] else {}))
                    elif field == "tool":
                        guards.enter_context(patch.object(v, "_clippy_identity", side_effect=lambda *args: {"fixture": "changed" if changed[0] else "clippy-tools"}))
                    elif field == "input":
                        self.args.compile_input = ["fixture-sdk"]
                        guards.enter_context(patch.object(v, "manifest", side_effect=lambda path: {"changed": changed[0]}))
                    else:
                        guards.enter_context(patch.dict(os.environ))
                        self.clippy_mutation = lambda events: os.environ.__setitem__("AOWW_CLIPPY_FREEZE_TEST", "changed")
                    with self.assertRaisesRegex(ValueError, "source/tools/compiler inputs changed"):
                        v.run_full(self.args)
                self.args.compile_input = []
                self.build.assert_not_called()
                self.assertEqual("FAIL", self.summary()["state"])
                self.assertFalse((Path(self.args.out) / "strict-clippy/clippy-receipt.json").exists())

    def test_strict_clippy_source_change_stops_before_runtime(self):
        self.args.strict_clippy = True
        changed = [False]
        self.clippy_mutation = lambda events: changed.__setitem__(0, True)
        with patch.object(v, "source_manifest", side_effect=lambda root: {"changed": True} if changed[0] else {}):
            with self.assertRaisesRegex(ValueError, "source/tools/compiler inputs changed"):
                v.run_full(self.args)
        self.build.assert_not_called()
        self.assertEqual("FAIL", self.summary()["state"])
        self.assertTrue(all(row["state"] == "PASS" for row in self.summary()["feature_preflight"]))
        self.assertEqual("strict-clippy", self.summary()["stages"][-1]["name"])

    def test_preflight_source_change_stops_before_strict_or_builds(self):
        self.args.strict_clippy = True
        changed = [False]
        def mutate(root, package, requested, kind, out, timeout):
            result = self.fake_preflight(root, package, requested, kind, out, timeout)
            changed[0] = True
            return result
        self.preflight.side_effect = mutate
        with patch.object(v, "source_manifest", side_effect=lambda root: {"changed": True} if changed[0] else {}):
            with self.assertRaisesRegex(ValueError, "Source changed during feature preflight: STALE"):
                v.run_full(self.args)
        self.build.assert_not_called()
        self.assertEqual(self.calls, [])
        summary = self.summary()
        self.assertEqual(summary["state"], "FAIL")
        self.assertEqual(summary["stages"], [])
        self.assertEqual(summary["not_run_stages"], summary["planned_stages"])
        self.assertEqual([row["state"] for row in summary["feature_preflight"]], ["FAIL"])

    def test_strict_clippy_tool_change_stops_before_runtime(self):
        self.args.strict_clippy = True
        with patch.object(v, "_clippy_identity", side_effect=[{"sha256": "before"}, {"sha256": "changed"}]):
            with self.assertRaisesRegex(ValueError, "source/tools/compiler inputs changed"):
                v.run_full(self.args)
        self.build.assert_not_called()
        self.assertEqual("FAIL", self.summary()["state"])

    def test_opt_in_runs_app_receipt_then_contracts_before_cli(self):
        self.args.run_app_tests = self.args.contracts = True
        self.args.expected_app_passed, self.args.expected_app_ignored = 2, 1
        self.assertEqual(0, v.run_full(self.args))
        runs = [a for kind,a in self.calls if kind == "tests"]
        app = next(run for run in runs if Path(run.out).name == "app-suite")
        self.assertEqual(Path(app.receipt), Path(self.args.out)/"app-no-run/build-receipt.json")
        self.assertEqual(([""], True, True, "full", False, 2, 1),
            (app.filter, app.allow_all, app.json_times, app.data_scope, app.include_ignored, app.expected_passed, app.expected_ignored))
        sequence = [Path(a.out).name if kind in ("build","tests") else kind for kind,a in self.calls]
        self.assertLess(sequence.index("app-suite"), sequence.index("contracts"))
        self.assertLess(sequence.index("contracts"), sequence.index("cli-build"))
        summary = self.summary()
        self.assertEqual(("PASS", 21, "app-real"), (summary["state"],summary["contracts"]["passed"],summary["contracts"]["build_context"]))
        self.assertIn("production_core_artifact", summary["contracts"]["groups"][0])
        self.assertEqual(str(Path(self.args.out) / "contracts-output"), summary["contracts_output_directory"])
        self.assertEqual(str(self.root/"target"), self.contract_env["CARGO_TARGET_DIR"])
        self.assertEqual("iterate", summary["contracts_build_environment"]["profile"])
        self.assertEqual(summary["planned_stages"], [row["name"] for row in summary["stages"]])
        self.assertTrue((Path(self.args.out)/"app-test-times.json").is_file())
        self.assertEqual([], summary["not_run_stages"])
        self.assertNotIn("App test runtime", summary["not_run_by_this_command"])

    def test_contracts_default_with_external_full_output_is_rejected_before_work(self):
        self.args.contracts = True
        with tempfile.TemporaryDirectory() as external:
            self.args.out = str(Path(external) / "full-output")
            with patch.object(v, "heavy_lane") as lane, self.assertRaisesRegex(ValueError, "--contracts-out"):
                v.run_full(self.args)
            lane.assert_not_called()
            self.preflight.assert_not_called()
            self.build.assert_not_called()
            self.assertEqual(self.calls, [])
            self.assertFalse(Path(self.args.out).exists())

    def test_contracts_explicit_checkout_output_supports_external_full_receipts(self):
        with tempfile.TemporaryDirectory() as external:
            parser = argparse.ArgumentParser()
            v.add_full_arguments(parser)
            chosen = self.root / "target" / "contracts-separate"
            self.args = parser.parse_args(["--root", str(self.root), "--out", str(Path(external) / "full-output"),
                "--data", str(self.root / "data"), "--target-dir", str(self.root / "target"),
                "--expected-passed", "1", "--expected-ignored", "1", "--contracts", "--contracts-out", str(chosen)])
            self.assertEqual(v.run_full(self.args), 0)
            command, = [command for kind, command in self.calls if kind == "contracts"]
            self.assertEqual(command[command.index("--out") + 1], str(chosen.resolve()))
            summary = self.summary()
            self.assertEqual(summary["contracts_output_directory"], str(chosen.resolve()))
            self.assertEqual(Path(summary["contracts"]["receipt"]["path"]), chosen / "summary.json")
            self.assertEqual(summary["state"], "PASS")
            self.assertEqual(summary["planned_stages"], [row["name"] for row in summary["stages"]])
            self.assertEqual(summary["not_run_stages"], [])
            self.assertEqual(len(summary["feature_preflight"]), 5)
            self.assertTrue((Path(self.args.out) / "full-summary.json").is_file())

    def test_contracts_unsafe_or_existing_explicit_output_is_rejected_before_work(self):
        self.args.contracts = True
        existing = self.root / "target" / "existing-contracts"
        existing.mkdir(parents=True)
        marker = existing / "evidence.json"
        marker.write_bytes(b"original evidence")
        occupied = self.root / "target" / "occupied-file"
        occupied.write_bytes(b"original file")
        candidates = [self.root / "target" / ".." / "outside", self.root / "target-other" / "contracts",
                      self.root / "target", existing, occupied]
        for chosen in candidates:
            with self.subTest(path=chosen), patch.object(v, "heavy_lane") as lane:
                self.args.contracts_out = str(chosen)
                with self.assertRaisesRegex(ValueError, "Contracts output"):
                    v.run_full(self.args)
                lane.assert_not_called()
                self.preflight.assert_not_called()
                self.build.assert_not_called()
                self.assertEqual(self.calls, [])
        self.assertEqual(marker.read_bytes(), b"original evidence")
        self.assertEqual(occupied.read_bytes(), b"original file")

    def test_contracts_output_argument_requires_enabled_contracts(self):
        self.args.contracts_out = str(self.root / "target" / "unused-contracts")
        with patch.object(v, "heavy_lane") as lane, self.assertRaisesRegex(ValueError, "--contracts-out requires --contracts"):
            v.run_full(self.args)
        lane.assert_not_called()
        self.preflight.assert_not_called()
        self.build.assert_not_called()
        self.assertFalse(Path(self.args.out).exists())

    def test_contracts_gui_context_and_unsupported_profile_target_fail_early(self):
        self.args.contracts = True
        for field,value in (("profile","release"), ("target_dir",str(self.root/"target/other"))):
            old = getattr(self.args,field)
            setattr(self.args,field,value)
            with self.subTest(field=field), self.assertRaisesRegex(ValueError,"iterate profile and checkout target"):
                v.run_full(self.args)
            self.build.assert_not_called()
            setattr(self.args,field,old)
        self.args.app_features="gui"
        v.run_full(self.args)
        self.assertEqual("app-gui",self.summary()["contracts"]["build_context"])

    def test_app_counts_cannot_be_missing_negative_or_silently_ignored(self):
        for enabled,passed,ignored in ((True,None,None),(True,2,None),(True,0,0),(True,2,-1),(False,2,0)):
            with self.subTest(values=(enabled,passed,ignored)):
                self.args.run_app_tests=enabled
                self.args.expected_app_passed,self.args.expected_app_ignored=passed,ignored
                with self.assertRaises(ValueError):v.run_full(self.args)
                self.build.assert_not_called()

    def test_app_membership_failure_stops_before_contracts_and_cli(self):
        self.args.run_app_tests = self.args.contracts = True
        self.args.expected_app_passed,self.args.expected_app_ignored=2,1
        self.mismatch=True
        with self.assertRaisesRegex(ValueError,"membership"):
            v.run_full(self.args)
        summary=self.summary()
        self.assertEqual("FAIL",summary["state"])
        self.assertEqual("app-suite",summary["stages"][-1]["name"])
        self.assertNotIn('app-suite', summary['runtime_test_stages']['newly_executed'])
        self.assertNotIn('app-suite', summary['runtime_test_stages']['reused'])
        self.assertIn("contracts",summary["not_run_stages"])
        self.assertIn("cli-build",summary["not_run_stages"])

    def test_mismatched_quick_membership_cannot_claim_contract_coverage(self):
        self.args.contracts = True
        mutations = {
            "wrong suite": lambda row: row.update(suite="legacy"),
            "wrong target": lambda row: row["groups"][0].update(target="lib"),
            "wrong package": lambda row: row["groups"][0].update(package="aoww"),
            "duplicate names": lambda row: row["groups"][0].update(selected_names=["same"]*21),
            "wrong group count": lambda row: row["groups"][0].update(passed=20),
            "overlapping groups": lambda row: (row["groups"].append(copy.deepcopy(row["groups"][0])), row.update(passed=42)),
        }
        for index, (label,mutate) in enumerate(mutations.items()):
            with self.subTest(label=label):
                self.args.contracts_out = str(self.root / "target" / f"contracts-mismatch-{index}")
                self.quick_mutation = mutate
                with self.assertRaisesRegex(ValueError,"Contracts quick receipt"):
                    v.run_full(self.args)
                summary = self.summary()
                self.assertEqual("FAIL", summary["state"])
                self.assertEqual("contracts", summary["stages"][-1]["name"])
                self.assertIn("cli-build", summary["not_run_stages"])


    def test_failed_quick_receipt_does_not_claim_full_pass(self):
        self.args.contracts=True
        self.quick_fail=True
        with self.assertRaisesRegex(ValueError,"Contracts quick receipt failed"):
            v.run_full(self.args)
        self.assertEqual("FAIL",self.summary()["state"])
        self.assertEqual("contracts",self.summary()["stages"][-1]["name"])
        self.assertIn("cli-build",self.summary()["not_run_stages"])


    def test_bad_cli_features_stop_before_strict_builds_or_runtime_with_all_planned_not_run(self):
        for strict in (False,True):
            with self.subTest(strict=strict):
                self.args.strict_clippy=strict
                self.args.out=str(self.root/f'target/preflight-{strict}')
                self.args.cli_features='bad-cli-dependency/typo'
                tree_commands=[]
                def refuse(command,cwd,folder,name,**kwargs):
                    tree_commands.append(command)
                    self.assertEqual(command[:2],['cargo','tree'])
                    folder=Path(folder);folder.mkdir(parents=True,exist_ok=True)
                    (folder/(name+'.stdout.log')).write_text('',encoding='utf-8')
                    (folder/(name+'.stderr.log')).write_text('controlled invalid dependency feature',encoding='utf-8')
                    row={'state':'FAIL','exit_code':101}
                    v.write_json(folder/(name+'.process.json'),row)
                    return row
                def preflight(root,package,requested,kind,out,timeout):
                    if kind=='bin':
                        with patch.object(v,'measured',side_effect=refuse):
                            return self.real_preflight(root,package,requested,kind,out,timeout)
                    return self.fake_preflight(root,package,requested,kind,out,timeout)
                self.preflight.side_effect=preflight
                with self.assertRaisesRegex(ValueError,'Feature preflight'):
                    v.run_full(self.args)
                self.build.assert_not_called();self.assertEqual(self.calls,[])
                self.assertEqual(len(tree_commands),1)
                summary=self.summary()
                self.assertEqual(summary['state'],'FAIL');self.assertEqual(summary['stages'],[])
                self.assertEqual(summary['not_run_stages'],summary['planned_stages'])
                self.assertEqual([r['context'] for r in summary['feature_preflight']],['air-combat','tactics','core','app','cli'])
                self.assertEqual([r['state'] for r in summary['feature_preflight']],['PASS','PASS','PASS','PASS','FAIL'])
                failure=summary['feature_preflight'][-1]
                self.assertIn('Feature preflight',failure['error'])
                receipt_path=Path(failure['receipt'])
                receipt=json.loads(receipt_path.read_text(encoding='utf-8'))
                self.assertEqual((receipt['state'],receipt['process']['exit_code']),('FAIL',101))
                self.assertEqual((receipt_path.parent/'feature-preflight.stderr.log').read_text(encoding='utf-8'),'controlled invalid dependency feature')

    def test_gui_guard_resolves_self_qualified_and_alias_features(self):
        for feature in ('aoww/gui','desktop'):
            with self.subTest(feature=feature):
                self.args.app_features=feature
                self.args.out=str(self.root/'target'/feature.replace('/','-'))
                self.assertEqual(v.run_full(self.args),0)
                app=next(args for kind,args in self.calls if kind=='build' and args.kind=='test' and args.package=='aoww')
                self.assertEqual(app.features,feature)
                self.calls.clear()
        self.args.app_features='app'
        self.build.reset_mock();self.preflight.reset_mock()
        with patch.object(v,'heavy_lane') as lane, self.assertRaisesRegex(ValueError,'GUI'):
            v.run_full(self.args)
        lane.assert_not_called();self.build.assert_not_called();self.preflight.assert_not_called()


class Locks(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)

    def test_exception_releases_and_owner_records_pid(self):
        with self.assertRaises(RuntimeError):
            with v.ResourceLock(self.root, timeout=1):
                owner = json.loads((self.root / 'heavy.owner.json').read_text())
                self.assertEqual(os.getpid(), owner['pid'])
                raise RuntimeError('failure')
        self.assertFalse((self.root / 'heavy.owner.json').exists())
        with v.ResourceLock(self.root, timeout=1):
            pass

    def test_posix_ancestry_and_invalid_lease_fail_closed(self):
        with patch.object(v.os, 'name', 'posix'), \
             patch.object(v.subprocess, 'check_output', return_value=' 10 1\n 20 10\n'):
            self.assertEqual(v.process_parents(), {10: 1, 20: 10})
        v.write_json(self.root / 'heavy.owner.json', {'pid': 10, 'token': 'lease'})
        with patch.object(v.os, 'getpid', return_value=20), \
             patch.object(vp, 'process_parents', return_value={20: 10, 10: 1}), \
             patch.dict(os.environ, {'AOWW_VALIDATION_LEASE': 'lease'}):
            self.assertTrue(v.inherited_lease(self.root))
        with patch.object(vp, 'process_parents', return_value={}), \
             patch.dict(os.environ, {'AOWW_VALIDATION_LEASE': 'lease'}), \
             self.assertRaisesRegex(ValueError, 'invalid'):
            v.inherited_lease(self.root)

    def test_two_processes_compete_timeout_and_cancel_release(self):
        code = 'import sys,time; from pathlib import Path; import validation as v; ' \
               'lock=v.ResourceLock(Path(sys.argv[1]),timeout=2); lock.__enter__(); print("ready",flush=True); time.sleep(30)'
        child = subprocess.Popen([sys.executable, '-c', code, str(self.root)], cwd=Path(__file__).parent,
                                 stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        self.addCleanup(lambda: v.kill_owned_tree(child))
        self.assertEqual('ready', child.stdout.readline().strip())
        started = time.perf_counter()
        with self.assertRaisesRegex(TimeoutError, 'owner='):
            with v.ResourceLock(self.root, timeout=0.2):
                pass
        self.assertGreaterEqual(time.perf_counter() - started, 0.2)
        self.assertIsNone(child.poll(), 'contender must not kill owner')
        child.terminate()  # only this test's owned process; OS releases its handle
        child.wait(timeout=5)
        with v.ResourceLock(self.root, timeout=1):
            self.assertEqual(os.getpid(), json.loads((self.root / 'heavy.owner.json').read_text())['pid'])
        child.stdout.close()
        child.stderr.close()

    def test_successful_contender_waits_for_release(self):
        code = 'import sys,time; import validation as v; ' \
               'lock=v.ResourceLock(sys.argv[1],timeout=2); lock.__enter__(); print("ready",flush=True); time.sleep(.4); lock.__exit__()'
        child = subprocess.Popen([sys.executable, '-c', code, str(self.root)], cwd=Path(__file__).parent,
                                 stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        self.addCleanup(lambda: v.kill_owned_tree(child))
        self.assertEqual('ready', child.stdout.readline().strip())
        with v.ResourceLock(self.root, timeout=2) as contender:
            self.assertGreater(contender.wait_seconds, 0.1)
        self.assertEqual(0, child.wait(timeout=3))
        child.stdout.close()
        child.stderr.close()

    def test_serial_observations_use_real_output_and_do_not_invent_parallel_times(self):
        code = 'import time; print("test first ... ok",flush=True); time.sleep(.35); print("test second ... ok",flush=True)'
        v.measured([sys.executable, '-c', code, '--test-threads=1'], self.root, self.root, 'serial', timeout=5)
        timing = json.loads((self.root / 'serial.test-observations.json').read_text())
        self.assertEqual([row['test'] for row in timing['completions']], ['first', 'second'])
        self.assertGreater(timing['completions'][1]['observed_seconds'], timing['completions'][0]['observed_seconds'])
        v.measured([sys.executable, '-c', code, '--test-threads=2'], self.root, self.root, 'parallel', timeout=5)
        self.assertFalse((self.root / 'parallel.test-observations.json').exists())


class TacticsNativeSubset(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        (self.root / "Cargo.toml").write_text(
            '[package]\nname="aoww-tactics"\nversion="0.1.0"\n[features]\nreal-data-tests=[]\n', encoding="utf-8")
        self.data = self.root / "native"
        self.out = self.root / "out"
        self.out.mkdir()
        for name in v.TACTICS_SUBSET_FILES:
            path = self.data / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(("actual-native:" + name).encode())

    def observations(self, subset):
        return {"data": v.manifest(subset["root"]),
                "fixtures": [v.manifest(row["root"]) for row in subset["sources"]]}

    def recorded(self, observed):
        return {"data": v.snapshot_record(observed["data"]),
                "fixtures": [v.snapshot_record(row) for row in observed["fixtures"]]}

    def test_materialized_bytes_native_identity_and_private_publication(self):
        before = v._tactics_subset_snapshot(self.data)
        subset = v._materialize_tactics_subset(self.data, self.out)
        self.assertEqual(before, subset["sources"])
        self.assertEqual(before, v._tactics_subset_snapshot(self.data))
        self.assertEqual("PASS", subset["state"])
        self.assertFalse(Path(subset["staging"]).exists())
        self.assertEqual(list(v.TACTICS_SUBSET_FILES), [r[0] for r in v.manifest(subset["root"])["files"]])
        for name in v.TACTICS_SUBSET_FILES:
            self.assertEqual((self.data / name).read_bytes(), (Path(subset["root"]) / name).read_bytes())
        # The bounded root cannot find a third native file through AOWW_DATA_DIR.
        (self.data / "third.txt").write_text("unmonitored installation data")
        self.assertFalse((Path(subset["root"]) / "third.txt").exists())
        with self.assertRaises(FileNotFoundError):
            (Path(subset["root"]) / "third.txt").read_bytes()
        evidence = {key: self.recorded(self.observations(subset)) for key in ("observations_before", "observations_after")}
        v._check_tactics_subset_receipt(evidence, subset)
        with self.assertRaises(FileExistsError):
            v._materialize_tactics_subset(self.data, self.out)

    def test_copy_faults_preserve_diagnostics_and_never_publish_partial_root(self):
        copy_file = shutil.copyfileobj
        for fault in ("partial", "wrong", "source-change"):
            with self.subTest(fault=fault):
                out = self.root / fault
                out.mkdir()
                def copy(src, dst, *args):
                    if fault == "partial":
                        dst.write(b"partial")
                        raise OSError("injected disk full")
                    if fault == "wrong":
                        dst.write(b"wrong copied bytes")
                    else:
                        copy_file(src, dst, *args)
                        Path(src.name).write_bytes(b"changed during copy")
                with patch.object(v.shutil, "copyfileobj", side_effect=copy), self.assertRaises((OSError, ValueError)):
                    v._materialize_tactics_subset(self.data, out)
                record = json.loads((out / "tactics-native-subset.json").read_text())
                self.assertEqual("FAIL", record["state"])
                self.assertFalse(record["published"])
                self.assertTrue(Path(record["staging"]).is_dir())
                self.assertFalse(Path(record["root"]).exists())

    def test_copy_to_run_gap_and_runtime_additions_are_rejected(self):
        subset = v._materialize_tactics_subset(self.data, self.out)
        baseline = self.observations(subset)

        def new_content(row):
            row["files"][0][2] = "new hash"
            row["sha256"] = v.digest(row["files"])

        def added_file(row):
            row["files"].append(["new.txt", 0, "empty"])
            row["observations"].append(["new.txt", 0, 0, 0, 0])
            row["sha256"] = v.digest(row["files"])

        def empty_pack(row):
            row["directories"] = ["dlc/pack"]
            row["sha256"] = v.digest([row["files"], row["directories"]])

        mutations = {
            "source content": lambda o: new_content(o["fixtures"][0]),
            "source observation": lambda o: o["fixtures"][1]["observations"][0].__setitem__(2, 1),
            "source directory observation": lambda o: o["fixtures"][0]["directory_observations"].append([".", 1, 1]),
            "source data scope": lambda o: o["fixtures"][1].update(data_scope="simulation"),
            "source root": lambda o: o["fixtures"][0].update(root="elsewhere"),
            "source missing": lambda o: o["fixtures"].pop(),
            "copy content": lambda o: new_content(o["data"]),
            "copy observation": lambda o: o["data"]["observations"][0].__setitem__(2, 1),
            "copy added file": lambda o: added_file(o["data"]),
            "copy root": lambda o: o["data"].update(root="elsewhere"),
            "copy data scope": lambda o: o["data"].update(data_scope="simulation"),
            "copy empty pack": lambda o: empty_pack(o["data"]),
        }
        # A change in either phase alone, or equally in both, cannot certify the copy-time inputs.
        phases = ("observations_before", "observations_after")
        for name, mutate in mutations.items():
            for changed in ((phases[0],), (phases[1],), phases):
                with self.subTest(change=name, phases=changed):
                    evidence = {}
                    for phase in phases:
                        observed = copy.deepcopy(baseline)
                        if phase in changed:
                            mutate(observed)
                        evidence[phase] = self.recorded(observed)
                    with self.assertRaisesRegex(ValueError, "STALE"):
                        v._check_tactics_subset_receipt(evidence, subset)

    def test_missing_and_linked_inputs_refused_without_touching_external_files(self):
        source = self.data / v.TACTICS_SUBSET_FILES[0]
        source.unlink()
        with self.assertRaises(FileNotFoundError):
            v._materialize_tactics_subset(self.data, self.out)
        other = self.root / "external"
        other.write_bytes(b"external original")
        try:
            source.symlink_to(other)
        except OSError:
            self.skipTest("symlink privilege unavailable")
        second = self.root / "second"
        second.mkdir()
        with self.assertRaisesRegex(ValueError, "reparse|Linked"):
            v._materialize_tactics_subset(self.data, second)
        self.assertEqual(b"external original", other.read_bytes())

    def test_policy_identity_and_eligibility_are_exact_and_default_compatible(self):
        subset = v._materialize_tactics_subset(self.data, self.out)
        args = argparse.Namespace(data=subset["root"], fixture=[row["root"] for row in subset["sources"]],
            filter=[""], allow_all=True, repeat=1, expected_passed=v.TACTICS_SUITE_COUNTS[0], expected_ignored=v.TACTICS_SUITE_COUNTS[1],
            timeout=10, data_scope="full", runtime_input_policy=v.TACTICS_SUBSET_POLICY)
        receipt = {"key": "build", "artifact": {"sha256": "binary"},
            "identity": {"package": "aoww-tactics", "kind": "test", "features": ["real-data-tests"]}}
        identity, _, env = v.execution_identity(self.root, receipt, args, _source_snapshot={})
        self.assertEqual(v.TACTICS_SUBSET_POLICY, identity["runtime_input_policy"])
        self.assertEqual(subset["root"], env["AOWW_DATA_DIR"])
        self.assertEqual("1", env["AOWW_REQUIRE_DATA"])
        qualified = copy.deepcopy(receipt)
        qualified["identity"]["features"] = ["aoww-tactics/real-data-tests"]
        qualified["artifact"]["cargo"] = {"features": ["real-data-tests"]}
        self.assertEqual(v.TACTICS_SUBSET_POLICY,
            v.execution_identity(self.root, qualified, args, _source_snapshot={})[0]["runtime_input_policy"])
        dependency = copy.deepcopy(qualified)
        dependency["identity"]["features"] = ["aoww-script/real-data-tests"]
        dependency["artifact"]["cargo"]["features"] = []
        with self.assertRaisesRegex(ValueError, v.TACTICS_SUITE_LABEL):
            v.execution_identity(self.root, dependency, args, _source_snapshot={})
        ordinary = copy.deepcopy(args)
        del ordinary.runtime_input_policy
        old, _, _ = v.execution_identity(self.root, receipt, ordinary, _source_snapshot={})
        self.assertNotIn("runtime_input_policy", old)
        self.assertNotEqual(v.digest(identity), v.digest(old))
        for field, value in (("filter", ["partial"]), ("include_ignored", True), ("expected_passed", v.TACTICS_SUITE_COUNTS[0] - 1),
                             ("expected_ignored", 1), ("repeat", 2), ("data_scope", "simulation")):
            with self.subTest(field=field):
                bad = copy.deepcopy(args)
                setattr(bad, field, value)
                with self.assertRaisesRegex(ValueError, v.TACTICS_SUITE_LABEL):
                    v.execution_identity(self.root, receipt, bad, _source_snapshot={})
        wrong = copy.deepcopy(receipt)
        wrong["identity"]["package"] = "aoww-core"
        with self.assertRaisesRegex(ValueError, v.TACTICS_SUITE_LABEL):
            v.execution_identity(self.root, wrong, args, _source_snapshot={})
        parser = argparse.ArgumentParser()
        v.add_full_arguments(parser)
        full = parser.parse_args(["--root", str(self.root), "--out", str(self.out), "--data", str(self.data),
            "--target-dir", str(self.root / "target"), "--expected-passed", "1", "--expected-ignored", "0",
            "--expected-tactics-passed", str(v.TACTICS_SUITE_COUNTS[0] - 1), "--tactics-native-subset"])
        with patch.object(v, "heavy_lane") as lane, self.assertRaisesRegex(ValueError, v.TACTICS_SUITE_LABEL):
            v.run_full(full)
        lane.assert_not_called()


if __name__ == '__main__':
    unittest.main()
