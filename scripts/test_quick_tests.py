import io
import contextlib
import json
import os
from pathlib import Path
import re
import tempfile
import tomllib
import unittest
from unittest.mock import patch

import quick_tests as q
from quick_tests import (CASES, CONTRACT_CASES, MOVED_RUNTIME_SELECTORS, Selection,
                         cargo_command, grouped_selections, main, selections, utf8_console)


class QuickResultsTests(unittest.TestCase):
    def test_synthetic_harnesses_request_the_same_workspace_dependency_features(self):
        # Cargo resolves dev-dependencies only for the package under test.
        # A mismatch here can invalidate every rlib downstream of the codec.
        def manifest(path):
            return tomllib.loads((q.ROOT / path / "Cargo.toml").read_text(encoding="utf-8"))

        core = manifest("crates/core")
        app = manifest(".")
        save_io = manifest("crates/save-io")
        self.assertIn("test-support", app["dev-dependencies"]["aoww-core"]["features"])
        unit_features = {
            f"{package}/{feature}"
            for package, spec in core["dev-dependencies"].items()
            if package.startswith("aoww-") and isinstance(spec, dict)
            for feature in spec.get("features", [])
        }
        self.assertEqual(core["features"]["builtin-ai"], ["dep:aoww-sim-ai"])
        self.assertTrue(core["dependencies"]["aoww-sim-ai"]["optional"])
        self.assertIn("aoww-sim-ai", core["dev-dependencies"])
        self.assertEqual(set(core["features"]["test-support"]), unit_features | {"builtin-ai"})
        self.assertEqual(set(save_io["dev-dependencies"]["aoww-save"]["features"]),
                         set(core["dev-dependencies"]["aoww-save"]["features"]))
        for package in (app, core, save_io):
            for spec in package["dependencies"].values():
                if isinstance(spec, dict):
                    self.assertFalse({"test-support", "layout-proofs"}.intersection(spec.get("features", [])))

    def test_app_context_selects_both_packages_but_only_the_named_contract_target(self):
        for context, features in (("app-gui", "aoww/gui,aoww-core/test-support"),
                                  ("app-real", "aoww/gui,aoww/real-data-tests,aoww-core/test-support")):
            with self.subTest(context=context):
                groups = grouped_selections(CONTRACT_CASES, 24, True, context)
                self.assertEqual(len(groups), 1)
                self.assertEqual(groups[0][1], list(CONTRACT_CASES))
                command = groups[0][0]
                self.assertEqual([command[i+1] for i, value in enumerate(command) if value == "-p"], ["aoww", "aoww-core"])
                self.assertEqual(command[command.index("--features") + 1], features)
                self.assertNotIn("--lib", command)
                self.assertNotIn("--tests", command)
                self.assertEqual(cargo_command(Selection("aoww", "x"), 24, True, context),
                                 cargo_command(Selection("aoww", "x"), 24, True))
        with self.assertRaises(ValueError):
            cargo_command(CONTRACT_CASES[0], 24, True, "unsupported")

    def test_cp950_console_echoes_cargo_output_without_aborting(self):
        raw = io.BytesIO()
        console = io.TextIOWrapper(raw, encoding="cp950", newline="\n")
        utf8_console(console)
        console.write("warning: → �\n")
        console.flush()
        self.assertEqual(raw.getvalue().decode("utf-8"), "warning: → �\n")

    def test_contracts_never_compile_library_unit_or_app_harness(self):
        cases = selections("contracts")
        self.assertEqual(cases, CONTRACT_CASES)
        self.assertEqual(sum(case.minimum_tests for case in cases), 31)
        self.assertEqual({case.selector for case in cases}, {"commands::", "save_boundary::", "codec::", "runtime::"})
        for case in cases:
            command = cargo_command(case, jobs=7, offline=True)
            self.assertEqual(command[command.index("-p") + 1], "aoww-core")
            self.assertEqual(command[command.index("--test") + 1], "public_contracts")
            self.assertEqual(command[command.index("--features") + 1], "test-support")
            self.assertEqual(command[command.index("--jobs") + 1], "7")
            self.assertIn("--offline", command)
            self.assertNotIn("--lib", command)
            self.assertNotIn("gui", command)
            self.assertNotIn("real-data-tests", command)
            self.assertEqual(command[-2:], ["--no-run", "--message-format=json"])
            self.assertNotIn(case.selector, command)

    def test_legacy_retains_all_unmoved_selectors_and_extracted_modules(self):
        cases = selections("legacy")
        originals = {(package, selector) for package, selector in CASES if selector not in MOVED_RUNTIME_SELECTORS}
        self.assertEqual({(case.package, case.selector) for case in cases if case.target != "public_contracts"}, originals)
        self.assertEqual({case.selector: case.target for case in cases if case.target.endswith("_runtime")}, {
            "player_journal::tests::": "country_runtime", "save::": "catalog_runtime",
            "sim::command_result_tests::": "world_runtime", "script::condition_dispatch_tests::": "core_runtime",
        })
        self.assertEqual(tuple(case for case in cases if case.target == "public_contracts"), CONTRACT_CASES)
        self.assertEqual(MOVED_RUNTIME_SELECTORS, {
            "synthetic_war_is_deterministic_across_thread_counts",
            "a_world_saved_mid_war_simulates_identically_after_loading",
        })
        self.assertEqual(cargo_command(Selection("aoww", "review_guard_"), 4, False)[-5:],
                         ["--lib", "--features", "gui", "--no-run", "--message-format=json"])

    def test_extracted_membership_and_module_minimums_cover_the_moved_tests(self):
        directory = Path(__file__).resolve().parents[1] / "crates/core/tests/public_contracts"
        documented = set(re.findall(r"\| `((?:commands|codec|runtime|save_boundary)::\w+)` \|",
                                    (directory / "README.md").read_text(encoding="utf-8")))
        actual = set()
        for case in CONTRACT_CASES:
            module = case.selector.removesuffix("::")
            names = re.findall(r"#\[test\]\s+fn (\w+)\(",
                               (directory / f"{module}.rs").read_text(encoding="utf-8"))
            self.assertGreaterEqual(len(names), case.minimum_tests, module)
            actual.update(f"{module}::{name}" for name in names)
        self.assertEqual(actual, documented)
        self.assertEqual({name.removeprefix("runtime::") for name in actual if name.startswith("runtime::")},
                         MOVED_RUNTIME_SELECTORS | {"synthetic_worlds_match_one_and_eight_threads_every_day"})

    def test_grouping_keeps_target_features_and_all_selector_minimums(self):
        for suite, expected in [("legacy", 7), ("contracts", 1)]:
            cases = selections(suite)
            groups = grouped_selections(cases, 24, True)
            self.assertEqual(len(groups), expected)
            self.assertEqual(tuple(case for _, group in groups for case in group), cases)
            for command, group in groups:
                self.assertTrue(all(cargo_command(case, 24, True) == command for case in group))

    def test_unknown_suite_and_target_are_not_silently_reinterpreted(self):
        with self.assertRaises(ValueError):
            selections("unknown")
        with self.assertRaises(ValueError):
            cargo_command(Selection("aoww", "x", "public_contracts"), 4, False)


class GroupedQuickExecution(unittest.TestCase):
    def test_build_directory_claim_and_child_environment_are_recorded_without_altering_parent(self):
        for cli in (False, True):
            with self.subTest(cli=cli), tempfile.TemporaryDirectory() as directory:
                root = Path(directory).resolve()
                cache = root / "cache"
                raw = "{workspace-root}/ambient/{workspace-path-hash}"
                observed = []
                def run_group(command, cases, out, env):
                    observed.append(env["CARGO_BUILD_BUILD_DIR"])
                    if cli:
                        self.assertTrue((cache / q.build_paths.MARKER).is_file())
                    return {"passed": 30}
                with patch.object(q, "ROOT", root), patch.dict(os.environ, {"CARGO_BUILD_BUILD_DIR": raw}), \
                     patch.object(q.v, "heavy_lane", return_value=contextlib.nullcontext()), \
                     patch.object(q.v, "resource_directory", return_value=root / "resources"), \
                     patch.object(q, "run_group", side_effect=run_group), patch.object(q, "utf8_console"), \
                     patch("sys.stdout", new_callable=io.StringIO), patch("sys.stderr", new_callable=io.StringIO):
                    argv = ["--suite", "contracts", "--out", str(root / "target/evidence")]
                    if cli:
                        argv += ["--build-dir", "cache"]
                    self.assertEqual(main(argv), 0)
                    self.assertEqual(os.environ["CARGO_BUILD_BUILD_DIR"], raw)
                expected = str(cache) if cli else raw
                report = json.loads((root / "target/evidence/summary.json").read_text())
                self.assertEqual(observed, [expected])
                self.assertEqual(report["build_dir"], {"source": "cli" if cli else "environment", "value": expected, "environment_value": expected})
                if not cli:
                    self.assertFalse(cache.exists())

    def test_main_unsets_incremental_override_only_in_child_environment(self):
        for inherited in (None, "0", "1"):
            with self.subTest(inherited=inherited), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                parent = {"QUICK_ENV_WITNESS": "kept"}
                if inherited is not None:
                    parent["CARGO_INCREMENTAL"] = inherited
                observed = []
                def run_group(command, cases, out, env):
                    observed.append(dict(env))
                    return {"state": "PASS", "passed": 1}
                with patch.dict(os.environ, parent, clear=True), patch.object(q, "ROOT", root), \
                     patch.object(q.v, "resource_directory", return_value=root / "resources"), \
                     patch.object(q.v, "heavy_lane", return_value=contextlib.nullcontext()), \
                     patch.object(q, "run_group", side_effect=run_group), patch.object(q, "utf8_console"), \
                     patch("sys.stdout", new_callable=io.StringIO), patch("sys.stderr", new_callable=io.StringIO) as errors:
                    before = dict(os.environ)
                    result = main(["--suite", "contracts", "--out", str(root / "target/evidence")])
                    self.assertEqual(dict(os.environ), before, "the calling process environment must not change")
                    self.assertEqual(result, 0, errors.getvalue())
                report = json.loads((root / "target/evidence/summary.json").read_text(encoding="utf-8"))
                self.assertEqual(report["unset_environment"], ["CARGO_INCREMENTAL"] if inherited is not None else [])
                self.assertEqual(len(observed), 1)
                self.assertNotIn("CARGO_INCREMENTAL", observed[0])
                self.assertEqual(observed[0]["QUICK_ENV_WITNESS"], "kept")
                self.assertEqual(observed[0]["TMP"], str(root / "target/evidence/tmp"))
                self.assertEqual(observed[0]["TEMP"], observed[0]["TMP"])

    def run_quick(self, argv=(), *, cases=None, drop=(), ignored=(), passed_delta=0, exit_code=0, artifact_features=None,
                  core_features=None, core_fresh=True, extra_artifacts=(), core_source=None, duplicate_core=False):
        chosen = tuple(cases or selections("contracts" if "contracts" in argv else "legacy"))
        inventory = {}
        for case in chosen:
            inventory.setdefault((case.package, case.target), set()).update(
                case.selector + f"test_{i}" for i in range(case.minimum_tests))
        for key in inventory:
            inventory[key].difference_update(drop)
            inventory[key].update(ignored)
        calls, binaries = [], {}
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)

            def measured(command, cwd, out, phase, **kwargs):
                calls.append((phase, command))
                if phase == "build":
                    target = command[command.index("--test") + 1] if "--test" in command else "lib"
                    # A multi-package named-test build's first -p is App, but
                    # the only executable belongs to Core public_contracts.
                    package = "aoww-core" if target == "public_contracts" else command[command.index("-p") + 1]
                    app_real = "aoww/real-data-tests" in command[command.index("--features") + 1] if "--features" in command else False
                    requested = ["builtin-ai", "test-support"]
                    if command.count("-p") > 1 or "--no-default-features" not in command:
                        requested.insert(1, "default")
                    if app_real:
                        requested.insert(2, "real-data-tests")
                    binary = str(root / (package + "-" + target + ".exe"))
                    binaries[binary] = (package, target)
                    source = (root / "src/lib.rs" if package == "aoww" else root / "crates" / package.removeprefix("aoww-") / "src/lib.rs") if target == "lib" else root / "crates" / package.removeprefix("aoww-") / "tests" / (target + ".rs")
                    output = json.dumps({"reason": "compiler-artifact", "executable": binary,
                                         "manifest_path": str(root / "Cargo.toml" if package == "aoww" else root / "crates" / package.removeprefix("aoww-") / "Cargo.toml"),
                                         "package_id": package,
                                         "target": {"name": package.replace("-", "_") if target == "lib" else target,
                                                    "src_path": str(source), "kind": ["lib" if target == "lib" else "test"]},
                                         "profile": {"test": True},
                                         "features": (artifact_features if artifact_features is not None else requested if target != "lib"
                                                      else command[command.index("--features") + 1].split(",") if "--features" in command else [])})
                    if target != "lib":
                        files = [root / "libaoww_core.rlib", root / "libaoww_core.rmeta"]
                        for path in files:
                            path.write_bytes(b"mock compiled Core artifact")
                        core = {"reason": "compiler-artifact", "executable": None, "fresh": core_fresh,
                                "manifest_path": str(root / "crates/core/Cargo.toml"), "package_id": "aoww-core",
                                "target": {"name": "aoww_core", "kind": ["lib"],
                                           "src_path": str(core_source or root / "crates/core/src/lib.rs")},
                                "profile": {"test": False}, "features": core_features if core_features is not None else requested,
                                "filenames": [str(path) for path in files]}
                        output += "\n" + json.dumps(core)
                        if duplicate_core:
                            output += "\n" + json.dumps(core)
                    extras = extra_artifacts(root) if callable(extra_artifacts) else extra_artifacts
                    output += "\n" + "\n".join(json.dumps(event) for event in extras)
                else:
                    key = binaries[command[0]]
                    if phase.startswith("list-"):
                        names = set(ignored) if phase == "list-ignored" else inventory[key]
                        filters = [value for value in command[1:] if not value.startswith("--")]
                        names = {name for name in names if not filters or any(value in name for value in filters)}
                        output = "\n".join(name + ": test" for name in sorted(names))
                    else:
                        names = command[1:command.index("--exact")]
                        self.assertNotIn("", names)
                        output = f"test result: ok. {len(names) + passed_delta} passed; 0 failed; 0 ignored; 0 measured; 0 filtered out"
                Path(out).mkdir(parents=True, exist_ok=True)
                (Path(out) / (phase + ".stdout.log")).write_text(output, encoding="utf-8")
                (Path(out) / (phase + ".stderr.log")).write_text("", encoding="utf-8")
                code = exit_code if phase == "tests" else 0
                return {"state": "FAIL" if code else "PASS", "exit_code": code, "duration_seconds": 0.01}

            with patch.object(q, "ROOT", root), patch.object(q.v, "measured", side_effect=measured), \
                    patch.object(q.v, "heavy_lane", return_value=contextlib.nullcontext()), \
                    patch.object(q, "selections", return_value=chosen), patch.object(q, "utf8_console"), \
                    patch("sys.stdout", new_callable=io.StringIO) as output, patch("sys.stderr", new_callable=io.StringIO) as errors:
                result = main([*argv, "--out", str(root / "target/evidence")])
            record = json.loads((root / "target/evidence/summary.json").read_text())
            record["_selection_receipts"] = [json.loads(path.read_text()) for path in sorted((root / "target/evidence").glob("group-*/selection.json"))]
            return result, record, calls, output.getvalue(), errors.getvalue()

    def test_default_legacy_and_contracts_use_seven_and_one_build_and_test_processes(self):
        for argv, count in [((), 7), (("--suite", "contracts"), 1)]:
            with self.subTest(argv=argv):
                code, report, calls, output, _ = self.run_quick(argv)
                self.assertEqual(code, 0)
                self.assertEqual(report["state"], "PASS")
                self.assertEqual(report["build_context"], "isolated" if argv else "app-gui")
                self.assertIsNone(report["requested_build_context"])
                self.assertEqual(sum(phase == "build" for phase, _ in calls), count)
                self.assertEqual(sum(phase == "tests" for phase, _ in calls), count)
                self.assertEqual(sum(phase.startswith("list-") for phase, _ in calls), count * 2)
                self.assertEqual(report["selectors"], 4 if argv else 14)
                self.assertIn("NOT_RUN" if argv else "Legacy scope", output)

    def test_default_legacy_matches_explicit_isolated_coverage_and_only_changes_contract_build_context(self):
        # A representative 58-name inventory checks coverage independently of
        # compilation context; actual names remain verified by the CLI run.
        legacy = list(selections("legacy"))
        first = legacy[0]
        legacy[0] = Selection(first.package, first.selector, first.target,
                              first.minimum_tests + 58 - sum(case.minimum_tests for case in legacy))
        default_code, default, default_calls, _, _ = self.run_quick(cases=legacy)
        old_code, isolated, old_calls, _, _ = self.run_quick(("--build-context", "isolated"), cases=legacy)
        gui_code, explicit_gui, gui_calls, _, _ = self.run_quick(("--build-context", "app-gui"), cases=legacy)
        self.assertEqual((default_code, old_code, gui_code), (0, 0, 0))
        self.assertEqual((default["passed"], isolated["passed"], explicit_gui["passed"]), (58, 58, 58))
        self.assertIsNone(default["requested_build_context"])
        self.assertEqual(isolated["requested_build_context"], "isolated")
        self.assertEqual(explicit_gui["requested_build_context"], "app-gui")
        self.assertEqual([g["selected_names"] for g in default["groups"]], [g["selected_names"] for g in isolated["groups"]])
        builds = lambda calls: [command for phase, command in calls if phase == "build"]
        default_builds, old_builds = builds(default_calls), builds(old_calls)
        self.assertEqual(default_builds, builds(gui_calls))
        self.assertEqual(default_builds[:-1], old_builds[:-1])
        self.assertEqual(old_builds[-1], cargo_command(CONTRACT_CASES[0], 4, False))
        self.assertEqual(default_builds[-1], cargo_command(CONTRACT_CASES[0], 4, False, "app-gui"))
        self.assertNotIn("real-data-tests", default_builds[-1][default_builds[-1].index("--features") + 1])

    def test_contracts_app_gui_is_explicit_and_preserves_synthetic_selection_without_core_hashes(self):
        code, baseline, _, _, _ = self.run_quick(("--suite", "contracts"))
        gui_code, gui, _, _, _ = self.run_quick(("--suite", "contracts", "--build-context", "app-gui"))
        self.assertEqual((code, gui_code), (0, 0))
        self.assertEqual(gui["requested_build_context"], "app-gui")
        self.assertEqual(gui["groups"][0]["selected_names"], baseline["groups"][0]["selected_names"])
        self.assertEqual(gui["groups"][0]["resolved_core_features"], ["builtin-ai", "default", "test-support"])
        self.assertTrue(all("sha256" not in row for row in gui["groups"][0]["production_core_files"]))

    def test_app_context_preserves_all_synthetic_names_and_reports_actual_graph_artifacts(self):
        code, baseline, _, _, _ = self.run_quick(("--suite", "contracts"))
        self.assertEqual(code, 0)
        code, aligned, calls, _, _ = self.run_quick(("--suite", "contracts", "--build-context", "app-real"))
        self.assertEqual(code, 0)
        expected = ["builtin-ai", "default", "real-data-tests", "test-support"]
        self.assertEqual(aligned["build_context"], "app-real")
        group = aligned["groups"][0]
        self.assertEqual(group["requested_features"], ["aoww/gui", "aoww/real-data-tests", "aoww-core/test-support"])
        self.assertEqual(group["selected_packages"], ["aoww", "aoww-core"])
        self.assertEqual(group["resolved_features"], expected)
        self.assertEqual(group["resolved_core_features"], expected)
        self.assertTrue(group["production_core_artifact"]["fresh"])
        self.assertFalse(group["production_core_artifact"]["profile"]["test"])
        self.assertEqual(len(group["production_core_files"]), 2)
        self.assertTrue(all(row["bytes"] > 0 and len(row["sha256"]) == 64 for row in group["production_core_files"]))
        self.assertEqual(group["selected_names"], baseline["groups"][0]["selected_names"])
        self.assertEqual(group["passed"], 31)
        self.assertEqual([phase for phase, _ in calls], ["build", "list-tests", "list-ignored", "tests"])

    def test_wrong_contract_artifact_features_stop_before_discovery_and_are_persisted(self):
        for actual in (["builtin-ai", "default", "test-support"], ["builtin-ai", "real-data-tests", "test-support"],
                       ["builtin-ai", "real-data-tests", "test-support", "slow-tests"], []):
            with self.subTest(actual=actual):
                code, report, calls, _, errors = self.run_quick(("--suite", "contracts", "--build-context", "app-real"), artifact_features=actual)
                self.assertEqual(code, 1)
                self.assertEqual([phase for phase, _ in calls], ["build"])
                self.assertIn("artifact features", errors)
                self.assertEqual(report["state"], "FAIL")
                receipt, = report["_selection_receipts"]
                self.assertEqual(receipt["requested_features"], ["aoww/gui", "aoww/real-data-tests", "aoww-core/test-support"])
                self.assertEqual(receipt["resolved_features"], sorted(actual))
                self.assertEqual(receipt["state"], "FAIL")

    def test_nondefault_context_requires_contracts_suite_before_any_build(self):
        for argv in (["--build-context", "app-real"],
                     ["--suite", "legacy", "--build-context", "app-real"],
                     ["--suite", "contracts", "--build-context", "unknown"],
                     ["--suite", "contracts", "--contract-features", "test-support"]):
            with self.subTest(argv=argv), patch.object(q, "utf8_console"), patch.object(q.v, "measured") as measured, \
                 contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit):
                main(argv)
            measured.assert_not_called()

    def test_app_context_allows_cold_core_and_dependency_or_build_script_artifacts(self):
        extras = ({"reason": "build-script-executed", "package_id": "build-helper"},
                  {"reason": "compiler-artifact", "target": {"name": "dependency", "kind": ["lib"]},
                   "profile": {"test": False}, "executable": None})
        code, report, _, _, _ = self.run_quick(("--suite", "contracts", "--build-context", "app-real"), core_fresh=False, extra_artifacts=extras)
        self.assertEqual(code, 0)
        self.assertFalse(report["groups"][0]["production_core_artifact"]["fresh"])

    def test_app_context_rejects_extra_harness_app_target_or_incorrect_core_before_discovery(self):
        def app(root):
            return ({"reason": "compiler-artifact", "target": {"name": "aoww", "kind": ["lib"], "src_path": str(root / "src/lib.rs")},
                     "profile": {"test": False}, "executable": None},)
        extra_harness = ({"reason": "compiler-artifact", "target": {"name": "another_test", "kind": ["test"]},
                          "profile": {"test": True}, "executable": "unexpected-test.exe"},)
        for options, message in (({"extra_artifacts": app}, "App library/binary"),
                                 ({"extra_artifacts": extra_harness}, "exactly one test harness"),
                                 ({"core_features": ["test-support"]}, "production Core artifact features"),
                                 ({"core_source": "unrelated-source.rs"}, "one production Core library"),
                                 ({"duplicate_core": True}, "one production Core library")):
            contexts = ("app-real",) if "core_features" in options else ("app-gui", "app-real")
            for context in contexts:
                with self.subTest(options=options, context=context):
                    code, report, calls, _, errors = self.run_quick(("--suite", "contracts", "--build-context", context), **options)
                    self.assertEqual(code, 1)
                    self.assertEqual([phase for phase, _ in calls], ["build"])
                    self.assertIn(message, errors)
                    self.assertEqual(report["_selection_receipts"][0]["state"], "FAIL")

    def test_each_selector_must_retain_its_minimum_even_when_other_modules_match(self):
        for drop in [("commands::test_1",), ("commands::test_0", "commands::test_1")]:
            code, report, calls, _, errors = self.run_quick(("--suite", "contracts"), drop=drop)
            self.assertEqual(code, 1)
            self.assertEqual(report["state"], "FAIL")
            self.assertIn("requires >= 2", errors)
            self.assertFalse(any(phase == "tests" for phase, _ in calls))

    def test_discovery_uses_group_selectors_without_exact_or_ignored_execution_flags(self):
        cases = [Selection("aoww-core", "alpha", minimum_tests=2), Selection("aoww-core", "beta")]
        code, report, calls, _, _ = self.run_quick(cases=cases, ignored=("unrelated::ignored",))
        self.assertEqual(code, 0)
        listings = [(phase, command) for phase, command in calls if phase.startswith("list-")]
        self.assertEqual([phase for phase, _ in listings], ["list-tests", "list-ignored"])
        for phase, command in listings:
            self.assertEqual([value for value in command[1:] if not value.startswith("--")], ["alpha", "beta"])
            self.assertEqual(command.count("--list"), 1)
            self.assertEqual(command.count("--format=terse"), 1)
            self.assertEqual(command.count("--ignored"), int(phase == "list-ignored"))
            self.assertNotIn("--exact", command)
            self.assertNotIn("--include-ignored", command)
        selection = report["_selection_receipts"][0]
        self.assertEqual(selection["selected_names"], ["alphatest_0", "alphatest_1", "betatest_0"])
        self.assertEqual(selection["per_filter"]["alpha"]["runnable"], ["alphatest_0", "alphatest_1"])
        command = next(command for phase, command in calls if phase == "tests")
        self.assertEqual(command[1:command.index("--exact")], selection["selected_names"])
        self.assertNotIn("unrelated::ignored", command)

    def test_duplicate_discovery_selectors_keep_strictest_minimum_and_unique_execution(self):
        cases = [Selection("aoww-core", "alpha"), Selection("aoww-core", "alpha", minimum_tests=2)]
        for drop, expected in [((), 0), (("alphatest_1",), 1)]:
            with self.subTest(drop=drop):
                code, report, calls, _, errors = self.run_quick(cases=cases, drop=drop)
                self.assertEqual(code, expected)
                for phase, command in calls:
                    if phase.startswith("list-"):
                        self.assertEqual(command.count("alpha"), 1)
                tests = [command for phase, command in calls if phase == "tests"]
                if expected:
                    self.assertEqual(report["state"], "FAIL")
                    self.assertIn("requires >= 2", errors)
                    self.assertEqual(tests, [])
                else:
                    self.assertEqual(report["passed"], 2)
                    self.assertEqual(tests[0][1:tests[0].index("--exact")], ["alphatest_0", "alphatest_1"])

    def test_filtered_discovery_rejects_missing_or_ignored_only_second_selector(self):
        cases = [Selection("aoww-core", "alpha"), Selection("aoww-core", "beta")]
        for ignored in ((), ("betatest_0",)):
            with self.subTest(ignored=ignored):
                code, report, calls, _, errors = self.run_quick(cases=cases, drop=("betatest_0",), ignored=ignored)
                self.assertEqual(code, 1)
                self.assertEqual(report["state"], "FAIL")
                self.assertIn("'beta'", errors)
                self.assertIn("requires >= 1", errors)
                self.assertEqual([phase for phase, _ in calls], ["build", "list-tests", "list-ignored"])
                for phase, command in calls:
                    if phase.startswith("list-"):
                        self.assertEqual([value for value in command[1:] if not value.startswith("--")], ["alpha", "beta"])

    def test_empty_partial_or_failed_execution_never_passes(self):
        for delta, code in [(-30, 0), (-1, 0), (0, 1)]:
            result, report, _, _, _ = self.run_quick(("--suite", "contracts"), passed_delta=delta, exit_code=code)
            self.assertEqual(result, 1)
            self.assertEqual(report["state"], "FAIL")

    def test_ignored_test_cannot_supply_a_missing_selector(self):
        code, _, calls, _, errors = self.run_quick(("--suite", "contracts"),
            drop=("commands::test_1",), ignored=("commands::test_1",))
        self.assertEqual(code, 1)
        self.assertIn("requires >= 2", errors)
        self.assertFalse(any(phase == "tests" for phase, _ in calls))

    def test_overlapping_selectors_execute_each_test_once(self):
        cases = [Selection("aoww-core", "alpha"), Selection("aoww-core", "alphatest_0")]
        code, report, calls, _, _ = self.run_quick(cases=cases, drop=("alphatest_0test_0",))
        self.assertEqual(code, 0)
        self.assertEqual(report["passed"], 1)
        command = next(command for phase, command in calls if phase == "tests")
        self.assertEqual(command.count("alphatest_0"), 1)

    def test_named_artifact_must_match_the_integration_source_and_kind(self):
        case = CONTRACT_CASES[0]
        with tempfile.TemporaryDirectory() as directory:
            log = Path(directory) / "cargo.json"
            source = q.ROOT / "crates/core/tests/public_contracts.rs"
            event = {"reason": "compiler-artifact", "executable": "contract.exe", "profile": {"test": True},
                     "package_id": "aoww-core", "manifest_path": str(q.ROOT / "crates/core/Cargo.toml"),
                     "features": ["builtin-ai", "default", "test-support"],
                     "target": {"name": "public_contracts", "kind": ["test"], "src_path": str(source)}}
            files = [Path(directory) / "core.rlib", Path(directory) / "core.rmeta"]
            for path in files:
                path.write_bytes(b"core")
            core = {"reason": "compiler-artifact", "executable": None, "fresh": True, "profile": {"test": False},
                    "package_id": "aoww-core", "manifest_path": str(q.ROOT / "crates/core/Cargo.toml"),
                    "features": ["builtin-ai", "default", "test-support"], "filenames": [str(path) for path in files],
                    "target": {"name": "aoww_core", "kind": ["lib"], "src_path": str(q.ROOT / "crates/core/src/lib.rs")}}
            for context in ("app-gui", "isolated"):
                features = ["builtin-ai", "default", "test-support"]
                log.write_text(json.dumps(dict(event, features=features)) + "\n" + json.dumps(dict(core, features=features)), encoding="utf-8")
                evidence = {}
                with patch.object(q.v, "file_hash") as hash_file:
                    self.assertEqual(q.test_executable(log, case, context, feature_evidence=evidence), "contract.exe")
                hash_file.assert_not_called()
                self.assertTrue(all("sha256" not in row for row in evidence["production_core_files"]))
            for field, value in [("src_path", str(source.parent / "another.rs")), ("kind", ["example"])]:
                changed = dict(event, target=dict(event["target"], **{field: value}))
                log.write_text(json.dumps(changed) + "\n" + json.dumps(core), encoding="utf-8")
                with self.assertRaisesRegex(ValueError, "found 0"):
                    q.test_executable(log, case)
            for field, value in (("features", None), ("fresh", None), ("filenames", None),
                                 ("manifest_path", str(q.ROOT / "Cargo.toml")), ("package_id", "other-package"),
                                 ("target", dict(core["target"], kind=None)),
                                 ("target", dict(core["target"], kind=["bin"])),
                                 ("profile", None), ("target", None)):
                with self.subTest(field=field):
                    changed = dict(core, **{field: value})
                    log.write_text(json.dumps(event) + "\n" + json.dumps(changed), encoding="utf-8")
                    with self.assertRaises(ValueError):
                        q.test_executable(log, case)
            for field in ("features", "fresh", "filenames", "manifest_path", "package_id"):
                with self.subTest(missing=field):
                    changed = {key: value for key, value in core.items() if key != field}
                    log.write_text(json.dumps(event) + "\n" + json.dumps(changed), encoding="utf-8")
                    with self.assertRaises(ValueError):
                        q.test_executable(log, case)


if __name__ == "__main__":
    unittest.main()
