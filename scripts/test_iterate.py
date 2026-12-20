import unittest
import contextlib
import io
import json
import os
import hashlib
from pathlib import Path
import re
import tempfile
import tomllib
from unittest import mock

import iterate
from iterate import cargo_commands, impacted, parser


class ImpactSelection(unittest.TestCase):
    def test_core_contract_and_unit_dependency_features_match(self):
        manifest = Path(__file__).resolve().parents[1] / "crates/core/Cargo.toml"
        core = tomllib.loads(manifest.read_text(encoding="utf-8"))
        unit = {f"{name}/{feature}" for name, spec in core["dev-dependencies"].items()
                if name.startswith("aoww-") and isinstance(spec, dict) for feature in spec.get("features", [])}
        self.assertIn("aoww-sim-ai", core["dev-dependencies"])
        self.assertEqual(core["features"]["builtin-ai"], ["dep:aoww-sim-ai"])
        self.assertEqual(unit | {"builtin-ai"}, set(core["features"]["test-support"]))

    def test_desktop_links_ai_without_enabling_the_builtin_planner(self):
        root = Path(__file__).resolve().parents[1]
        app = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))
        query = tomllib.loads((root / "crates/query/Cargo.toml").read_text(encoding="utf-8"))
        self.assertIn("aoww-sim-ai", app["dependencies"])
        for section in ("dependencies", "dev-dependencies", "build-dependencies"):
            self.assertNotIn("aoww-core", query.get(section, {}))
        for package, dependency in [(app, "aoww-core"), (app, "aoww-query")]:
            edge = package["dependencies"][dependency]
            self.assertFalse(edge.get("default-features", True))
            self.assertNotIn("builtin-ai", edge.get("features", []))

    def test_desktop_fast_limits_linker_override_to_final_binary(self):
        root = Path(__file__).resolve().parents[1]
        config = tomllib.loads((root / ".cargo/config.toml").read_text(encoding="utf-8"))
        cargo, rustc = config["alias"]["desktop-fast"].split(" -- ")
        self.assertEqual(cargo.split(), ["rustc", "--locked", "--offline", "--profile", "iterate",
                                         "-p", "aoww", "--features", "original-data", "--bin", "aoww"])
        self.assertEqual(rustc.split(), ["-C", "linker=rust-lld"])
        self.assertEqual(config["alias"]["desktop-check"].split(), ["check", *cargo.split()[1:]])

    def test_targeted_link_mode_changes_only_the_final_integration_link(self):
        argv = ["targeted", "--package", "aoww-core", "--test", "script_runtime", "--filter", "array_runtime"]
        pkg, features, (baseline,) = cargo_commands(parser().parse_args(argv))
        self.assertIn("--no-run", baseline)
        root = Path(__file__).resolve().parents[1]
        aliases = tomllib.loads((root / ".cargo/config.toml").read_text(encoding="utf-8"))["alias"]
        for mode in ("fast", "edit"):
            args = parser().parse_args([*argv, "--link-mode", mode])
            with mock.patch.object(iterate.sys, "platform", "win32"):
                package, selected, (command,) = cargo_commands(args)
            self.assertEqual((package, selected), (pkg, features))
            self.assertEqual(command[:2], ["cargo", "rustc"])
            self.assertEqual(command[2:command.index("--")], [a for a in baseline[2:] if a != "--no-run"])
            self.assertEqual(command[command.index("--")+1:], aliases["sim-" + mode].split(" -- ")[1].split())
            with mock.patch.object(iterate.sys, "platform", "linux"), self.assertRaisesRegex(ValueError, "Windows"):
                cargo_commands(args)
        with self.assertRaisesRegex(ValueError, "integration target"):
            cargo_commands(parser().parse_args(["targeted", "--package", "aoww-script-ops", "--filter", "tests", "--link-mode", "edit"]))

    def test_simulation_link_profiles_keep_the_normal_feature_set(self):
        root = Path(__file__).resolve().parents[1]
        aliases = tomllib.loads((root / ".cargo/config.toml").read_text(encoding="utf-8"))["alias"]
        for suffix in ("fast", "edit"):
            cargo, flags = aliases["sim-" + suffix].split(" -- ")
            self.assertEqual(cargo.split(), ["rustc", *aliases["sim-build"].split()[1:]])
            self.assertEqual(flags, aliases["desktop-" + suffix].split(" -- ")[1])

    def test_core_contract_alias_covers_all_harnesses_and_matches_ci(self):
        root = Path(__file__).resolve().parents[1]
        aliases = tomllib.loads((root / ".cargo/config.toml").read_text(encoding="utf-8"))["alias"]
        targets = {path.stem for path in (root / "crates/core/tests").glob("*.rs")}
        ci = (root / ".github/workflows/ci.yml").read_text(encoding="utf-8")
        core = next(line for line in ci.splitlines() if "cargo test " in line and "core-tests.log" in line)
        contracts = next(line for line in ci.splitlines() if "cargo test " in line and "core-contracts.log" in line)
        for command in (aliases["core-contracts"], core + " " + contracts):
            self.assertCountEqual(re.findall(r"--test (\w+)", command), targets)
        self.assertNotIn("--lib ", core)
        self.assertIn("--test core_runtime", aliases["core-tests"])
        manifest = tomllib.loads((root / "crates/core/Cargo.toml").read_text(encoding="utf-8"))
        self.assertIs(manifest["lib"]["test"], False)
        self.assertIn({"name": "core_runtime", "path": "tests/core_runtime.rs", "required-features": ["test-support"]}, manifest["test"])
        self.assertNotIn("--lib ", contracts)
        self.assertCountEqual(re.findall(r"--test (\w+)", core), [
            "cache_contracts", "inventory_contracts", "deployment_contracts",
            "core_runtime", "army_runtime", "catalog_runtime", "country_runtime", "industry_runtime",
            "operations_runtime", "script_runtime", "world_runtime",
        ])
        for command in (aliases["core-contracts"], core, contracts):
            self.assertIn("--features test-support", command)
        self.assertRegex(ci, r"check_test_floor\.py core-tests\.log 429\s+if \(\$LASTEXITCODE -ne 0\)")

    def test_core_test_aliases_share_the_same_cargo_feature_set(self):
        root = Path(__file__).resolve().parents[1]
        aliases = tomllib.loads((root / ".cargo/config.toml").read_text(encoding="utf-8"))["alias"]
        commands = {k: v.split() for k, v in aliases.items() if v.startswith("test ") and "-p aoww-core " in v}
        self.assertIn("cache-contracts", commands)
        self.assertIn("inventory-contracts", commands)
        self.assertIn("deployment-contracts", commands)
        self.assertIn("core-tests", commands)
        for name, command in commands.items():
            with self.subTest(alias=name):
                self.assertNotIn("--no-default-features", command)
                self.assertEqual(command[command.index("--features") + 1], "test-support")
                self.assertEqual(command[command.index("--profile") + 1], "iterate")

    def test_contracts_do_not_select_the_app(self):
        for target in ("cache_contracts/model_source_memo_tests.rs", "fronts_contracts/army_abilities_tests.rs", "readiness_contracts/airport_fuel_tests.rs",
                       "mobilization_contracts/peace_tests.rs", "modifiers_contracts/gap_modifier_tests.rs",
                       "airspace_contracts/air_operations_tests.rs", "airfleet_contracts/carrier_aircraft_tests.rs",
                       "fleet_contracts/naval_spotting_tests.rs", "shipyard_contracts/naval_ships_tests.rs",
                       "strike_contracts/raids_tests.rs", "campaign_contracts/army_exercise_tests.rs",
                       "industry_contracts/mio_tests.rs", "aviation_contracts/air_training_tests.rs",
                       "agency_contracts/operative_events_tests.rs", "maritime_contracts/dockyard_tests.rs",
                       "statecraft_contracts/special_projects_tests.rs", "content_contracts/decision_lifecycle_tests.rs", "relations_contracts/attache_tests.rs",
                       "operations_contracts/intel_networks_tests.rs", "progression_contracts/power_balance_tests.rs",
                       "data_contracts/game_rules.rs", "sim_contracts/sea_route.rs", "equipment_contracts/production.rs", "logistics_contracts/sea_refuel.rs", "command_display.rs"):
            path = "crates/core/tests/" + target
            plan = impacted([path])
            self.assertEqual(plan["packages"], ["aoww-core"])
            self.assertIn("--test " + target.split("/")[0].removesuffix(".rs"), plan["reasons"][0][1])
            self.assertEqual(impacted([path, "crates/core/src/sea_route.rs"])["packages"], ["aoww-core", "aoww"])

    def test_ai_strategy_iteration_distinguishes_tests_from_desktop_changes(self):
        tests = "crates/sim-ai/src/ai_build_strategy_tests.rs"
        logic = "crates/sim-ai/src/ai_build_strategy.rs"
        self.assertEqual(impacted([tests])["packages"], ["aoww-sim-ai"])
        self.assertEqual(impacted([logic, tests])["packages"], ["aoww-sim-ai", "aoww"])
        package, features, commands = cargo_commands(parser().parse_args(["targeted", "--suite", "ai-build"]))
        self.assertEqual((package, features), ("aoww-sim-ai", []))
        self.assertEqual(commands[0][commands[0].index("--package") + 1], package)

    def test_world_init_excludes_query_and_ai(self):
        self.assertEqual(impacted(["crates/world-init/src/geography.rs"])["packages"], ["aoww-world-init", "aoww-core", "aoww"])

    def test_parser_includes_all_consumers_but_not_types(self):
        self.assertEqual(impacted(["crates/script/src/lib.rs"])["packages"], ["aoww-save-io", "aoww-script", "aoww-script-ops", "aoww-navy", "aoww-data", "aoww-audio", "aoww-assets", "aoww-mount", "aoww-intel", "aoww-tactics", "aoww-operatives", "aoww-air-service", "aoww-world", "aoww-world-init", "aoww-sim-intel", "aoww-sim-economy", "aoww-sim-politics", "aoww-sim-naval-air", "aoww-sim-land", "aoww-sim-personnel", "aoww-ai-api", "aoww-sim-ai", "aoww-commands", "aoww-core", "aoww-query-model", "aoww-query", "aoww"])

    def test_extracted_tests_exclude_consumers_only_for_known_test_modules(self):
        for path, package in (
            ("crates/sim-personnel/src/regional/mobilization_tests.rs", "aoww-sim-personnel"),
            ("crates/world-init/src/seed_tests.rs", "aoww-world-init"),
            ("crates/sim-personnel/src/training_tests.rs", "aoww-sim-personnel"),
            ("crates/sim-personnel/src/starting_armies_tests.rs", "aoww-sim-personnel"),
            ("crates/sim-personnel/src/recruitment_tests.rs", "aoww-sim-personnel"),
            ("crates/core/tests/script_runtime/script/loops/tests.rs", "aoww-core"),
            ("crates/data/src/country_declaration_tests.rs", "aoww-data"),
            ("crates/data/src/world_data_parser_tests.rs", "aoww-data"),
            ("crates/query-model/src/eval_unit_tests.rs", "aoww-query-model"),
            ("crates/query/src/model/preflight_tests.rs", "aoww-query"),
            ("crates/commands/src/commands_diagnostic_tests.rs", "aoww-commands"),
            ("crates/core/tests/catalog_runtime/modifiers/numeric/tests.rs", "aoww-core"),
            ("crates/core/tests/catalog_runtime/on_actions.rs", "aoww-core"),
            ("crates/data/src/equipment/designs_player_design_cost_tests.rs", "aoww-data"),
            ("crates/tactics/src/land_tactics_catalog_unit_tests.rs", "aoww-tactics"),
        ):
            with self.subTest(path=path):
                self.assertEqual(impacted([path.replace("/", "\\")])["packages"], [package])
        core = "crates/core/tests/relations_contracts/diplomacy_unit_tests.rs"
        data = "crates/data/src/aircraft_data_unit_tests.rs"
        self.assertEqual(impacted([core, data])["packages"], ["aoww-data", "aoww-core"])
        self.assertEqual(impacted([core, "crates/data/src/aircraft_data.rs"])["packages"],
                         impacted(["crates/data/src/aircraft_data.rs"])["packages"])
        self.assertEqual(impacted(["crates/core/src/unknown_unit_tests.rs"])["packages"], ["aoww-core", "aoww"])

    def test_save_io_tests_do_not_pull_in_world_consumers(self):
        for name in ("file_tests", "error_unit_tests", "trailer_tests"):
            self.assertEqual(impacted([f"crates/save-io/src/{name}.rs"])["packages"], ["aoww-save-io"])
        self.assertEqual(impacted(["crates/save-io/src/file.rs"])["packages"],
                         ["aoww-save-io", "aoww-core", "aoww"])

    def test_types_and_data_propagate_only_to_their_consumers(self):
        self.assertEqual(impacted(["crates/types/src/lib.rs"])["packages"], ["aoww-types", "aoww-save", "aoww-save-io", "aoww-navy", "aoww-data", "aoww-audio", "aoww-assets", "aoww-mount", "aoww-economy", "aoww-diplomacy", "aoww-country", "aoww-intel", "aoww-logistics", "aoww-tactics", "aoww-air-combat", "aoww-operatives", "aoww-air-service", "aoww-world", "aoww-world-init", "aoww-sim-intel", "aoww-sim-economy", "aoww-sim-politics", "aoww-sim-naval-air", "aoww-sim-land", "aoww-sim-personnel", "aoww-ai-api", "aoww-sim-ai", "aoww-commands", "aoww-core", "aoww-query-model", "aoww-query", "aoww"])
        self.assertEqual(impacted(["crates\\data\\src\\defines.rs"])["packages"], ["aoww-save-io", "aoww-navy", "aoww-data", "aoww-audio", "aoww-assets", "aoww-mount", "aoww-intel", "aoww-tactics", "aoww-air-service", "aoww-world", "aoww-world-init", "aoww-sim-intel", "aoww-sim-economy", "aoww-sim-politics", "aoww-sim-naval-air", "aoww-sim-land", "aoww-sim-personnel", "aoww-ai-api", "aoww-sim-ai", "aoww-commands", "aoww-core", "aoww-query-model", "aoww-query", "aoww"])

    def test_leaf_packages_can_be_checked_and_targeted(self):
        for name in ("aoww-types", "aoww-data", "aoww-rules", "aoww-tactics"):
            for argv in (["dev", "--package", name], ["targeted", "--package", name, "--filter", "synthetic"]):
                package, features, commands = cargo_commands(parser().parse_args(argv))
                self.assertEqual(package, name)
                self.assertEqual(features, [])
                self.assertIn(name, commands[0])

    def test_model_and_ai_contract_have_distinct_consumers(self):
        self.assertEqual(impacted(["crates/query-model/src/view.rs"])["packages"], ["aoww-query-model", "aoww-query", "aoww"])
        self.assertEqual(impacted(["crates/ai-api/src/lib.rs"])["packages"],
                         ["aoww-ai-api", "aoww-sim-ai", "aoww-core", "aoww"])

    def test_query_impact_includes_its_app_consumer(self):
        self.assertEqual(impacted(["crates/query/src/lib.rs"])["packages"], ["aoww-query", "aoww"])
        args = parser().parse_args(["dev", "--package", "aoww-query"])
        self.assertEqual(cargo_commands(args)[0], "aoww-query")

    def test_rule_edits_select_only_rule_consumers(self):
        self.assertEqual(impacted(["crates/rules/src/supply.rs"])["packages"], ["aoww-rules", "aoww-economy", "aoww-intel", "aoww-logistics", "aoww-world", "aoww-world-init", "aoww-sim-intel", "aoww-sim-economy", "aoww-sim-politics", "aoww-sim-naval-air", "aoww-sim-land", "aoww-sim-personnel", "aoww-ai-api", "aoww-sim-ai", "aoww-commands", "aoww-core", "aoww-query-model", "aoww-query", "aoww"])

    def test_tactics_edits_select_leaf_core_and_app_without_unrelated_packages(self):
        self.assertEqual(impacted(["crates/tactics/src/land_tactics_runtime.rs"])["packages"],
                         ["aoww-tactics", "aoww-world", "aoww-world-init", "aoww-sim-intel", "aoww-sim-economy", "aoww-sim-politics", "aoww-sim-naval-air", "aoww-sim-land", "aoww-sim-personnel", "aoww-ai-api", "aoww-sim-ai", "aoww-commands", "aoww-core", "aoww-query-model", "aoww-query", "aoww"])

    def test_air_combat_leaf_edits_select_only_leaf_and_consumers(self):
        for path in ("crates/air-combat/src/lib.rs", "crates/air-combat/src/tests.rs", "crates/air-combat/Cargo.toml"):
            with self.subTest(path=path):
                plan = impacted([path])
                self.assertEqual(plan["packages"], ["aoww-air-combat", "aoww-world", "aoww-world-init", "aoww-sim-intel", "aoww-sim-economy", "aoww-sim-politics", "aoww-sim-naval-air", "aoww-sim-land", "aoww-sim-personnel", "aoww-ai-api", "aoww-sim-ai", "aoww-commands", "aoww-core", "aoww-query-model", "aoww-query", "aoww"])
                self.assertTrue(plan["plan_only"])
                self.assertEqual(plan["commands"], [])
        package, features, commands = cargo_commands(parser().parse_args(["dev", "--package", "aoww-air-combat"]))
        self.assertEqual((package, features), ("aoww-air-combat", []))
        self.assertEqual(commands[0][commands[0].index("--package") + 1], package)

    def test_navy_includes_world_consumer(self):
        self.assertEqual(impacted(["crates/navy/src/naval_repair_scheduler.rs"])["packages"], ["aoww-navy", "aoww-world", "aoww-world-init", "aoww-sim-intel", "aoww-sim-economy", "aoww-sim-politics", "aoww-sim-naval-air", "aoww-sim-land", "aoww-sim-personnel", "aoww-ai-api", "aoww-sim-ai", "aoww-commands", "aoww-core", "aoww-query-model", "aoww-query", "aoww"])

    def test_world_edits_select_world_core_and_app(self):
        self.assertEqual(impacted(["crates/world/src/lib.rs"])["packages"], ["aoww-world", "aoww-world-init", "aoww-sim-intel", "aoww-sim-economy", "aoww-sim-politics", "aoww-sim-naval-air", "aoww-sim-land", "aoww-sim-personnel", "aoww-ai-api", "aoww-sim-ai", "aoww-commands", "aoww-core", "aoww-query-model", "aoww-query", "aoww"])

    def test_mount_test_selection_includes_synthetic_cache_cases(self):
        for base in (["dev", "--package", "aoww-mount", "--tests"],
                     ["targeted", "--package", "aoww-mount", "--filter", "cross_cwd"]):
            for flags, expected in (([], ["original-data"]), (["--headless"], []), (["--features", "test-support"], ["test-support"])):
                package, features, _ = cargo_commands(parser().parse_args(base + flags))
                self.assertEqual((package, features), ("aoww-mount", expected))

    def test_pack_selection_stays_outside_simulation(self):
        self.assertEqual(impacted(["crates/assets/src/pack_select.rs"])["packages"], ["aoww-assets", "aoww"])
        self.assertEqual(impacted(["crates/assets/src/pack_select_tests.rs"])["packages"], ["aoww-assets"])
        self.assertEqual(impacted(["crates/mount/src/directories_tests.rs"])["packages"], ["aoww-mount"])

    def test_asset_and_profile_consumers(self):
        self.assertEqual(impacted(["crates/assets/src/assets/art.rs"])["packages"], ["aoww-assets", "aoww"])
        self.assertEqual(impacted(["crates/assets/src/assets/art_unit_tests.rs"])["packages"], ["aoww-assets"])
        profile = impacted(["crates/profile/src/hot_profile.rs"])["packages"]
        self.assertTrue({"aoww-profile", "aoww-core", "aoww", "aoww-sim-economy", "aoww-query"}.issubset(profile))
        self.assertNotIn("aoww-query-model", profile)
        for leaf in ("country", "rules"):
            self.assertIn("aoww-sim-economy", impacted([f"crates/{leaf}/src/lib.rs"])["packages"])
        self.assertEqual(impacted(["crates/profile/src/hot_profile_runtime_tests.rs"])["packages"], ["aoww-profile"])

    def test_audio_and_mount_have_separate_consumers(self):
        self.assertEqual(impacted(["crates/audio/src/audio_engine.rs"])["packages"], ["aoww-audio", "aoww"])
        self.assertEqual(impacted(["crates/mount/src/data_mount.rs"])["packages"],
                         ["aoww-assets", "aoww-mount", "aoww-core", "aoww"])
        self.assertEqual(impacted(["crates/audio/src/audio_decode_unit_tests.rs"])["packages"], ["aoww-audio"])
        self.assertEqual(impacted(["crates/mount/src/data_mount_cache_tests.rs"])["packages"], ["aoww-mount"])

    def test_command_edits_select_consumers_but_skip_planner(self):
        self.assertEqual(impacted(["crates/commands/src/army.rs"])["packages"],
                         ["aoww-commands", "aoww-core", "aoww-query", "aoww"])

    def test_sim_intel_edits_select_sim_intel_core_and_app(self):
        self.assertEqual(impacted(["crates/sim-intel/src/lib.rs"])["packages"], ["aoww-sim-intel", "aoww-commands", "aoww-core", "aoww-query", "aoww"])

    def test_economy_test_files_do_not_pull_in_downstream_packages(self):
        for name in ("factory_capacity", "production_line", "queue"):
            path = f"crates/sim-economy/src/{name}_tests.rs"
            self.assertEqual(impacted([path])["packages"], ["aoww-sim-economy"])
            self.assertEqual(impacted([path, "crates/sim-economy/src/queues.rs"])["packages"],
                             ["aoww-sim-economy", "aoww-core", "aoww-query", "aoww"])

    def test_sim_economy_edits_select_sim_economy_core_and_app(self):
        self.assertEqual(impacted(["crates/sim-economy/src/lib.rs"])["packages"], ["aoww-sim-economy", "aoww-core", "aoww-query", "aoww"])

    def test_sim_politics_edits_select_sim_politics_core_and_app(self):
        self.assertEqual(impacted(["crates/sim-politics/src/lib.rs"])["packages"], ["aoww-sim-politics", "aoww-core", "aoww-query", "aoww"])

    def test_desktop_ai_skips_core_unlike_naval_and_land_edits(self):
        self.assertEqual(impacted(["crates/sim-naval-air/src/lib.rs"])["packages"], ["aoww-sim-naval-air", "aoww-commands", "aoww-core", "aoww-query", "aoww"])
        self.assertEqual(impacted(["crates/sim-personnel/src/recruitment.rs"])["packages"], ["aoww-sim-personnel", "aoww-core", "aoww"])
        self.assertEqual(impacted(["crates/sim-land/src/lib.rs"])["packages"], ["aoww-sim-land", "aoww-core", "aoww-query", "aoww"])
        ai = impacted(["crates/sim-ai/src/lib.rs"])
        self.assertEqual(ai["packages"], ["aoww-sim-ai", "aoww"])
        self.assertNotIn("Core", ai["reasons"][0][1])

    def test_shared_save_and_unknown_dependencies_widen_to_whole_core(self):
        for path in ["crates/core/src/save.rs", "crates/core/src/sim.rs", "crates/core/src/sim/new_domain.rs"]:
            self.assertEqual(impacted([path])["packages"], ["aoww-core", "aoww"])
        self.assertEqual(impacted(["src/gpu/state_ui.rs"])["packages"], ["aoww"])

    def test_unknown_and_configuration_widen_workspace(self):
        for path in ["Cargo.toml", "new/build.py", "scripts/accept-gui.py"]:
            self.assertEqual(impacted([path])["packages"], iterate.PACKAGES)

    def test_documentation_needs_no_compilation(self):
        self.assertEqual(impacted(["README.md", "docs/development.md"])["packages"], [])

    def test_selection_is_only_a_plan(self):
        plan = impacted(["crates/script/src/lib.rs"])
        self.assertTrue(plan["plan_only"])
        self.assertEqual(plan["commands"], [])

    def test_plan_and_affected_record_selected_build_dir_without_claiming(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve()
            cache = root / "not-created"
            for mode in ("plan", "affected"):
                for explicit in (False, True):
                    with self.subTest(mode=mode, explicit=explicit), contextlib.redirect_stdout(io.StringIO()) as output, \
                            mock.patch.dict(iterate.os.environ, {"CARGO_BUILD_BUILD_DIR": "{cargo-cache-home}/build/{workspace-path-hash}"}), \
                            mock.patch.object(iterate, "changed_paths", return_value=["crates/core/src/util.rs"]), \
                            mock.patch.object(iterate.build_paths, "claim_build_dir") as claim, \
                            mock.patch.object(iterate.v, "measured") as measured:
                        arguments = [mode, "--root", str(root)] + (["--build-dir", str(cache)] if explicit else [])
                        self.assertEqual(iterate.main(arguments), 0)
                        plan = json.loads(output.getvalue())
                        self.assertEqual(plan["build_dir"]["source"], "cli" if explicit else "environment")
                        self.assertEqual(plan["build_dir"]["value"], str(cache) if explicit else "{cargo-cache-home}/build/{workspace-path-hash}")
                        self.assertTrue(plan["plan_only"])
                        claim.assert_not_called()
                        measured.assert_not_called()
                        self.assertFalse(cache.exists())

    def test_daily_default_only_checks_application(self):
        package, features, commands = cargo_commands(parser().parse_args(["dev"]))
        self.assertEqual(package, "aoww")
        self.assertEqual(features, ["gui"])
        self.assertEqual(len(commands), 1)
        self.assertEqual(commands[0][:2], ["cargo", "check"])
        self.assertEqual(commands[0][commands[0].index("--jobs") + 1], "16")

    def test_explicit_targeted_filters_stay_local(self):
        args = parser().parse_args(["targeted", "--package", "aoww-navy", "--filter", "repair", "--filter", "catalog"])
        package, features, commands = cargo_commands(args)
        self.assertEqual(package, "aoww-navy")
        self.assertEqual(features, [])
        self.assertEqual(len(commands), 1)
        self.assertIn("--no-run", commands[0])
        self.assertNotIn("repair", commands[0])
        self.assertTrue(all(command[:2] == ["cargo", "test"] for command in commands))


class TestCodeCompilation(unittest.TestCase):
    @staticmethod
    def cargo_events():
        return [{"reason": "compiler-artifact", "target": {"name": "aoww_core", "kind": ["lib"]},
                 "profile": {"test": True, "opt_level": "1"}, "features": [],
                 "filenames": ["core-test.rmeta"], "executable": None},
                {"reason": "build-finished", "success": True}]

    def test_checks_are_opt_in_for_each_compile_mode(self):
        for mode, package, features in (("dev", "aoww", ["gui"]), ("core", "aoww-core", []),
                                        ("pdx", "aoww-script", []), ("navy", "aoww-navy", [])):
            with self.subTest(mode=mode):
                plain = cargo_commands(parser().parse_args([mode]))
                checked = cargo_commands(parser().parse_args([mode, "--tests"]))
                self.assertEqual(plain[:2], (package, features))
                self.assertEqual(checked[:2], (package, ["default", "test-support"] if mode == "core" else features))
                self.assertEqual(plain[2][0], ["cargo", "check", "--locked", "--offline", "--profile", "iterate",
                                             "--jobs", "16", "--package", package, "--no-default-features"]
                                 + (["--features", "gui"] if features else []))
                extra = ["--features", "default,test-support"] if mode == "core" else []
                self.assertEqual(checked[2], [plain[2][0] + extra + ["--lib", "--tests", "--message-format=json"]])

    def test_other_modes_and_compile_policy_misuse_are_rejected(self):
        for argv in (["targeted", "--suite", "commands", "--tests"], ["plan", "--tests"],
                     ["affected", "--tests"], ["core", "--tests", "--core-opt0"],
                     ["core", "--tests", "--real-data"]):
            with self.subTest(argv=argv), contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit):
                parser().parse_args(argv)
        args = parser().parse_args(["targeted", "--suite", "commands"])
        args.tests = True
        with self.assertRaisesRegex(ValueError, "only supported"):
            cargo_commands(args)
        for features in ("real-data-tests", "slow-tests", "aoww-data/real-data-tests"):
            with self.subTest(features=features), contextlib.redirect_stderr(io.StringIO()), \
                    self.assertRaises(SystemExit), mock.patch.object(iterate.v, "measured") as measured:
                iterate.main(["core", "--tests", "--features", features, "--dry-run"])
            measured.assert_not_called()

    def test_dry_run_reports_zero_runtime_without_acquiring_lane(self):
        with tempfile.TemporaryDirectory() as directory, contextlib.redirect_stdout(io.StringIO()) as output, \
                mock.patch.object(iterate.v, "heavy_lane") as lane, mock.patch.object(iterate.v, "measured") as measured:
            root = Path(directory).resolve()
            self.assertEqual(iterate.main(["core", "--tests", "--root", str(root), "--dry-run"]), 0)
            plan = json.loads(output.getvalue())
            self.assertTrue(plan["plan_only"])
            self.assertEqual(plan["scope"], "test-code compilation only")
            self.assertEqual(plan["runtime_tests_executed"], 0)
            self.assertIn("runtime tests", plan["not_run"])
            self.assertIn("compilation", plan["not_run"])
            self.assertFalse(Path(plan["evidence_directory"]).exists())
            lane.assert_not_called()
            measured.assert_not_called()

    def test_compile_receipt_distinguishes_success_failure_and_runtime(self):
        for exit_code in (0, 7):
            def compile(command, cwd, out, name, **kwargs):
                (out / (name + ".stdout.log")).write_text(
                    "\n".join(map(json.dumps, self.cargo_events())), encoding="utf-8")
                return {"state": "PASS" if exit_code == 0 else "FAIL", "exit_code": exit_code}
            with self.subTest(exit_code=exit_code), tempfile.TemporaryDirectory() as directory, \
                    contextlib.redirect_stdout(io.StringIO()) as output, \
                    mock.patch.object(iterate.v, "heavy_lane", return_value=contextlib.nullcontext()), \
                    mock.patch.object(iterate.v, "resource_directory", return_value=Path(directory) / "resources"), \
                    mock.patch.object(iterate.v, "measured", side_effect=compile) as measured, \
                    mock.patch.object(iterate, "targeted") as targeted:
                root = Path(directory).resolve()
                self.assertEqual(iterate.main(["core", "--tests", "--root", str(root), "--out", str(root / "evidence")]), exit_code)
                plan = json.loads(output.getvalue().splitlines()[0])
                receipt = json.loads((Path(plan["evidence_directory"]) / "test-check.json").read_text(encoding="utf-8"))
                self.assertEqual(receipt["state"], "PASS" if exit_code == 0 else "FAIL")
                self.assertEqual(receipt["scope"], "test-code compilation only")
                if exit_code == 0:
                    self.assertEqual(receipt["artifacts"], [{key: self.cargo_events()[0][key]
                                     for key in ("target", "features", "profile", "filenames")}])
                self.assertEqual(receipt["runtime_tests_executed"], 0)
                self.assertIn("runtime tests", receipt["not_run"])
                self.assertNotIn("selected_names", receipt)
                self.assertNotIn("passed", receipt)
                self.assertFalse((Path(plan["evidence_directory"]) / "selection.json").exists())
                measured.assert_called_once()
                self.assertEqual(measured.call_args.args[0][-3:], ["--lib", "--tests", "--message-format=json"])
                targeted.assert_not_called()


    def test_green_exit_without_successful_test_check_evidence_fails(self):
        events = self.cargo_events()
        cases = [("empty", "", "PASS"), ("malformed", "{broken", "PASS"),
                 ("missing-test", json.dumps(events[1]), "PASS"),
                 ("missing-finish", json.dumps(events[0]), "PASS"),
                 ("duplicate-finish", "\n".join(map(json.dumps, [*events, events[1]])), "PASS"),
                 ("failed-finish", "\n".join(map(json.dumps, [events[0], {"reason": "build-finished", "success": False}])), "PASS"),
                 ("executable", "\n".join(map(json.dumps, [{**events[0], "executable": "test.exe"}, events[1]])), "PASS"),
                 ("failed-process", "\n".join(map(json.dumps, events)), "FAIL")]
        for label, stdout, process_state in cases:
            with self.subTest(label=label), tempfile.TemporaryDirectory() as directory:
                root = Path(directory).resolve()
                def compile(command, cwd, out, name, **kwargs):
                    (out / (name + ".stdout.log")).write_text(stdout, encoding="utf-8")
                    return {"state": process_state, "exit_code": 0}
                with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()), \
                        mock.patch.object(iterate.v, "heavy_lane", return_value=contextlib.nullcontext()), \
                        mock.patch.object(iterate.v, "resource_directory", return_value=root / "resources"), \
                        mock.patch.object(iterate.v, "measured", side_effect=compile):
                    self.assertEqual(iterate.main(["core", "--tests", "--root", str(root), "--out", str(root / "evidence")]), 1)
                receipt = json.loads((root / "evidence/core/test-check.json").read_text(encoding="utf-8"))
                self.assertEqual(receipt["state"], "FAIL")
                self.assertEqual(receipt["runtime_tests_executed"], 0)


class GroupedTargeted(unittest.TestCase):
    def test_build_dir_plan_never_claims_and_actual_compile_receives_owned_literal(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve()
            cache = root / "new-cache"
            stdout = io.StringIO()
            argv = ["dev", "--root", str(root), "--build-dir", "new-cache"]
            with mock.patch.object(iterate.build_paths, "claim_build_dir") as claim, \
                 mock.patch.object(iterate.v, "measured") as measured, contextlib.redirect_stdout(stdout):
                self.assertEqual(iterate.main([*argv, "--dry-run"]), 0)
            claim.assert_not_called()
            measured.assert_not_called()
            self.assertFalse(cache.exists())
            self.assertEqual(json.loads(stdout.getvalue())["build_dir"]["value"], str(cache))
            observed = []
            def compile(command, cwd, out, name, **kwargs):
                self.assertTrue((cache / iterate.build_paths.MARKER).is_file())
                observed.append(kwargs["env"]["CARGO_BUILD_BUILD_DIR"])
                return {"exit_code": 0}
            with mock.patch.object(iterate.v, "heavy_lane", return_value=contextlib.nullcontext()), \
                 mock.patch.object(iterate.v, "resource_directory", return_value=root / "resources"), \
                 mock.patch.object(iterate.v, "measured", side_effect=compile), contextlib.redirect_stdout(io.StringIO()):
                self.assertEqual(iterate.main(argv), 0)
            # dev is a check mode: its parallel-frontend cache stays apart inside the claimed directory.
            self.assertEqual(observed, [str(cache / "check-par")])

    def test_ambient_build_dir_is_observed_raw_without_claim_or_assumed_default(self):
        for ambient in (None, "{workspace-root}/cache/{workspace-path-hash}"):
            with self.subTest(ambient=ambient), mock.patch.dict(iterate.os.environ, {}, clear=True):
                if ambient is not None:
                    iterate.os.environ["CARGO_BUILD_BUILD_DIR"] = ambient
                with contextlib.redirect_stdout(io.StringIO()) as output, mock.patch.object(iterate.build_paths, "claim_build_dir") as claim:
                    self.assertEqual(iterate.main(["dev", "--dry-run"]), 0)
                choice = json.loads(output.getvalue())["build_dir"]
                self.assertEqual(choice["value"], ambient)
                self.assertEqual(choice["source"], "environment" if ambient is not None else "cargo-default-or-config")
                claim.assert_not_called()

    def run_targeted(self, filters=("alpha", "beta"), *, available=None, ignored=(), failure=None,
                     summary=None, suite=None, list_extra="", cargo_extra=(), timeout_phase=None,
                     timeout_record=True, real_data=False, core_opt0=False, artifact_opt="0", artifact_features=(), package="aoww-core",
                     artifact_target=None, core_target=None):
        """Exercise real selection/artifact/log plumbing with only processes mocked."""
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        root = Path(temporary.name)
        available = available if available is not None else ("tests::alpha", "tests::alpha_beta")
        calls = []
        binary = str(root / "core-tests.exe")

        def measured(command, cwd, out, name, **kwargs):
            calls.append((name, command))
            out.mkdir(parents=True, exist_ok=True)
            if name == timeout_phase:
                if timeout_record:
                    (out / f"{name}.process.json").write_text(json.dumps({
                        "state": "RUNNING", "duration_seconds": 4.75,
                        "command": command, "pid": 123}), encoding="utf-8")
                raise TimeoutError("Owned process exceeded 4s")
            if name == "cargo-1":
                target = {"name": (iterate.SUITES[suite][0] if suite else package).replace("-", "_")}
                integration = command[command.index("--test") + 1] if "--test" in command else None
                if integration:
                    target = {"name": integration, "kind": ["test"],
                              "src_path": str(root / "crates/core/tests" / f"{integration}.rs")}
                output = json.dumps({"reason": "compiler-artifact", "executable": binary,
                    "target": artifact_target or target, "profile": {"test": True, "opt_level": artifact_opt}, "features": list(artifact_features)})
                output += "\n" + "\n".join(json.dumps(event) for event in cargo_extra)
            elif name.startswith("list-"):
                output = "\n".join(name + ": test" for name in (ignored if name == "list-ignored" else available))
                if name == "list-tests":
                    output += "\n" + list_extra
            else:
                # The real runner executes exact discovered names, not every
                # test in the inventory (which may include unrelated cases).
                count = len((set(available) - set(ignored)).intersection(command[1:]))
                output = summary or f"test result: ok. {count} passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n"
            (out / f"{name}.stdout.log").write_text(output, encoding="utf-8")
            (out / f"{name}.stderr.log").write_text("", encoding="utf-8")
            return {"exit_code": 7 if name == failure else 0, "duration_seconds": 0.25}

        argv = ["targeted", "--root", str(root), "--out", "evidence"]
        if core_opt0:
            argv += ["--core-opt0"]
        if real_data:
            data = root / "native"
            (data / "map").mkdir(parents=True)
            (data / "map/definition.csv").touch()
            argv += ["--real-data", "--data", str(data)]
        if suite:
            argv += ["--suite", suite]
        else:
            argv += ["--package", package]
            if core_target:
                argv += ["--test", core_target]
            for selector in filters:
                argv += ["--filter", selector]
        with mock.patch.object(iterate.v, "measured", side_effect=measured), \
             mock.patch.object(iterate.v, "heavy_lane", return_value=contextlib.nullcontext()), \
             contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
            result = iterate.main(argv)
        evidence = json.loads((root / "evidence/targeted/selection.json").read_text())
        return result, calls, evidence

    def test_build_once_discover_twice_and_execute_union_once(self):
        result, calls, evidence = self.run_targeted()
        self.assertEqual(result, 0)
        self.assertEqual([name for name, _ in calls], ["cargo-1", "list-tests", "list-ignored", "tests-1"])
        self.assertEqual(calls[-1][1][1:], ["tests::alpha", "tests::alpha_beta", "--exact", "--test-threads=1"])
        self.assertEqual(evidence["per_filter"]["beta"]["runnable"], ["tests::alpha_beta"])
        self.assertEqual(evidence["timings_seconds"], {"build": 0.25, "discovery": 0.5, "execution": 0.25})

    def test_scoped_discovery_passes_identical_or_selectors_and_suite_exactness(self):
        for suite, filters in ((None, ("alpha", "beta")), ("recruitment", ())):
            with self.subTest(suite=suite):
                names = iterate.SUITES[suite][1] if suite else ("tests::alpha", "tests::alpha_beta")
                expected = names if suite else filters
                result, calls, _ = self.run_targeted(filters=filters, suite=suite, available=names)
                self.assertEqual(result, 0)
                first, second = calls[1][1], calls[2][1]
                for command in (first, second):
                    self.assertIn("--list", command)
                    self.assertIn("--format=terse", command)
                    self.assertEqual(command[0], calls[-1][1][0])
                    self.assertEqual("--exact" in command, bool(suite))
                    self.assertTrue(all(command.count(selector) == 1 for selector in expected))
                self.assertNotIn("--ignored", first)
                self.assertEqual(second.count("--ignored"), 1)
                self.assertEqual([arg for arg in second if arg != "--ignored"], first)

    def test_overlong_discovery_selectors_fail_before_any_listing(self):
        result, calls, evidence = self.run_targeted(filters=("x" * 31000,))
        self.assertEqual(result, 1)
        self.assertEqual([name for name, _ in calls], ["cargo-1"])
        self.assertEqual(evidence["state"], "FAIL")
        self.assertIn("error", evidence)

    def test_missing_filter_cannot_be_masked_by_valid_filter(self):
        for filters in [("alpha", "typo"), ("typo",)]:
            with self.subTest(filters=filters):
                result, calls, evidence = self.run_targeted(filters)
                self.assertEqual(result, 1)
                self.assertNotIn("tests-1", [name for name, _ in calls])
                self.assertEqual(evidence["per_filter"]["typo"]["matches"], [])
                self.assertEqual(evidence["state"], "FAIL")

    def test_ignored_only_filter_is_rejected(self):
        result, calls, evidence = self.run_targeted(ignored=("tests::alpha_beta",))
        self.assertEqual(result, 1)
        self.assertEqual(len(calls), 3)
        self.assertEqual(evidence["per_filter"]["beta"]["ignored"], ["tests::alpha_beta"])

    def test_native_ignored_only_selector_still_stops_before_execution(self):
        result, calls, evidence = self.run_targeted(("alpha", "beta"), real_data=True, ignored=("tests::alpha_beta",))
        self.assertEqual(result, 1)
        self.assertNotIn("tests-1", [name for name, _ in calls])
        self.assertEqual(evidence["per_filter"]["alpha"]["runnable"], ["tests::alpha"])
        self.assertEqual(evidence["per_filter"]["beta"]["ignored"], ["tests::alpha_beta"])

    def test_native_dry_run_exposes_short_and_explicit_long_feature_policy(self):
        for extra, expected in (([], ["default", "real-data-tests", "test-support"]),
                                (["--features", "slow-tests"], ["real-data-tests", "slow-tests", "test-support"]),
                                (["--features", "aoww-core/slow-tests"], ["aoww-core/slow-tests", "real-data-tests", "test-support"]),
                                (["--features", "aoww-core/real-data-tests"], ["aoww-core/real-data-tests", "real-data-tests", "test-support"])):
            with self.subTest(extra=extra), mock.patch.dict(iterate.os.environ, {"CARGO_INCREMENTAL": "0"}), \
                 mock.patch.object(iterate.v, "measured") as measured, contextlib.redirect_stdout(io.StringIO()) as output:
                result = iterate.main(["targeted", "--package", "aoww-core", "--filter", "native_short",
                                       "--real-data", "--data", "native", "--dry-run", *extra])
            self.assertEqual(result, 0)
            measured.assert_not_called()
            plan = json.loads(output.getvalue())
            self.assertEqual(plan["features"], expected)
            command = plan["commands"][0]
            self.assertEqual(command[command.index("--features") + 1], ",".join(expected))
            self.assertIn("CARGO_INCREMENTAL", plan["unset_environment"])
            self.assertEqual(plan["environment"]["AOWW_REQUIRE_DATA"], "1")
            if any(feature.rsplit("/", 1)[-1] == "slow-tests" for feature in expected):
                self.assertEqual(plan["slow_tests"], "enabled explicitly")
            else:
                self.assertIn("not enabled", plan["slow_tests"])
                self.assertIn("--features slow-tests", plan["slow_tests"])

    def test_slow_feature_cannot_bypass_required_native_data_opt_in(self):
        for feature in ("slow-tests", "aoww-core/slow-tests", "aoww-core/real-data-tests"):
            with self.subTest(feature=feature), mock.patch.object(iterate.v, "measured") as measured, \
                 contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit):
                iterate.main(["targeted", "--package", "aoww-core", "--filter", "native_long", "--features", feature, "--dry-run"])
            measured.assert_not_called()

    def test_mixed_filter_executes_only_runnable_names(self):
        result, calls, evidence = self.run_targeted(("alpha",), ignored=("tests::alpha_beta",))
        self.assertEqual(result, 0)
        self.assertEqual(evidence["selected_names"], ["tests::alpha"])
        self.assertNotIn("tests::alpha_beta", calls[-1][1])

    def test_each_process_failure_stops_and_retains_evidence(self):
        for phase in ("cargo-1", "list-tests", "list-ignored", "tests-1"):
            with self.subTest(phase=phase):
                result, calls, evidence = self.run_targeted(failure=phase)
                self.assertEqual(result, 1)
                self.assertEqual(calls[-1][0], phase)
                self.assertEqual(evidence["state"], "FAIL")

    def test_timeout_retains_failed_phase_raw_timing_and_error(self):
        for phase, timing_group in (("cargo-1", "build"), ("list-tests", "discovery"),
                                    ("list-ignored", "discovery"), ("tests-1", "execution")):
            with self.subTest(phase=phase):
                result, calls, evidence = self.run_targeted(timeout_phase=phase)
                self.assertEqual(result, 1)
                self.assertEqual(calls[-1][0], phase)
                self.assertEqual(evidence["state"], "FAIL")
                self.assertIn("Owned process exceeded", evidence["error"])
                failed = evidence["processes"][-1]
                self.assertEqual((failed["phase"], failed["state"], failed["pid"]), (phase, "FAIL", 123))
                self.assertIn("TimeoutError", failed["error"])
                self.assertEqual(failed["duration_seconds"], 4.75)
                self.assertGreaterEqual(evidence["timings_seconds"][timing_group], 4.75)

    def test_timeout_without_raw_record_retains_minimal_failed_phase(self):
        result, calls, evidence = self.run_targeted(timeout_phase="list-tests", timeout_record=False)
        self.assertEqual(result, 1)
        self.assertEqual(calls[-1][0], "list-tests")
        failed = evidence["processes"][-1]
        self.assertEqual((failed["phase"], failed["state"]), ("list-tests", "FAIL"))
        self.assertTrue(failed["timing_unavailable"])
        self.assertIn("Owned process exceeded", evidence["error"])

    def test_zero_ignored_or_wrong_count_cannot_pass(self):
        for summary in ("test result: ok. 0 passed; 0 failed; 2 ignored; 0 measured; 0 filtered out",
                        "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out",
                        "skipped: no game data at game-data\ntest result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out"):
            with self.subTest(summary=summary):
                result, _, evidence = self.run_targeted(summary=summary)
                self.assertEqual(result, 1)
                self.assertEqual(evidence["state"], "FAIL")

    def test_named_suites_resolve_exact_synthetic_names(self):
        for suite in iterate.SUITES:
            package, names = iterate.SUITES[suite]
            with self.subTest(suite=suite):
                result, calls, evidence = self.run_targeted(available=names, suite=suite)
                self.assertEqual(result, 0)
                self.assertEqual(evidence["selected_names"], sorted(names))
                self.assertIn(package, calls[0][1])

    def test_core_opt0_is_explicit_in_plan_and_does_not_claim_resources(self):
        for suite in ("commands", "economy", "script", "recruitment", "rail-cache", "sea-supply", "nav-cache", "air-cache"):
            with self.subTest(suite=suite), contextlib.redirect_stdout(io.StringIO()) as output, \
                    mock.patch.object(iterate.v, "heavy_lane") as lane, \
                    mock.patch.object(iterate.v, "measured") as measured, \
                    mock.patch.object(iterate.build_paths, "claim_build_dir") as claim:
                self.assertEqual(iterate.main(["targeted", "--suite", suite, "--core-opt0", "--dry-run"]), 0)
            plan = json.loads(output.getvalue())
            self.assertTrue(plan["core_opt0"])
            target = iterate.CORE_SUITE_TARGETS.get(suite)
            self.assertEqual(plan["features"], ["default", "test-support"] if target else [])
            self.assertEqual(len(plan["commands"]), 1)
            command = plan["commands"][0]
            self.assertEqual(command[command.index("--config") + 1], "profile.iterate.package.aoww-core.opt-level=0")
            if target:
                self.assertEqual(command[command.index("--test") + 1], target)
                self.assertNotIn("--lib", command)
            else:
                self.assertIn("--lib", command)
            self.assertIn("--no-run", command)
            lane.assert_not_called()
            measured.assert_not_called()
            claim.assert_not_called()
        _, _, commands = cargo_commands(parser().parse_args(["targeted", "--suite", "commands"]))
        self.assertNotIn("--config", commands[0])

    def test_explicit_core_test_targets_match_cargo_alias_and_only_build_one_binary(self):
        root = Path(__file__).resolve().parents[1]
        alias = tomllib.loads((root / ".cargo/config.toml").read_text(encoding="utf-8"))["alias"]["core-contracts"]
        self.assertEqual(set(iterate.CORE_TEST_SOURCES), set(re.findall(r"--test (\w+)", alias)))
        _, features, _ = cargo_commands(parser().parse_args(["targeted", "--suite", "rail-cache", "--headless", "--core-opt0"]))
        self.assertEqual(features, ["default", "test-support"])
        for name in sorted(iterate.CORE_TEST_SOURCES):
            with self.subTest(name=name):
                code, calls, evidence = self.run_targeted(core_target=name)
                self.assertEqual(code, 0)
                self.assertEqual(evidence["target"], name)
                self.assertEqual([phase for phase, _ in calls], ["cargo-1", "list-tests", "list-ignored", "tests-1"])
                cmd = calls[0][1]
                self.assertNotIn("--lib", cmd)
                self.assertEqual(cmd.count("--test"), 1)
                self.assertEqual(cmd[cmd.index("--test") + 1], name)
                self.assertEqual(cmd[cmd.index("--features") + 1], "default,test-support")
        code, calls, _ = self.run_targeted(core_target="inventory_contracts", artifact_target={
            "name": "inventory_contracts", "kind": ["test"], "src_path": "other.rs"})
        self.assertNotEqual(code, 0)
        self.assertEqual(len(calls), 1)

    def test_explicit_core_targets_retain_data_flags_and_reject_ignored_only_filters(self):
        base = ["targeted", "--package", "aoww-core", "--test", "inventory_contracts", "--filter", "design"]
        for extra, expected in [
            (["--real-data", "--data", "local"], ["default", "real-data-tests", "test-support"]),
            (["--real-data", "--data", "local", "--features", "slow-tests"], ["real-data-tests", "slow-tests", "test-support"]),
            (["--headless"], ["test-support"]),
        ]:
            _, features, _ = cargo_commands(parser().parse_args(base + extra))
            self.assertEqual(features, expected)
        code, calls, evidence = self.run_targeted(core_target="inventory_contracts", filters=("design",),
                                                  available=("native::design",), ignored=("native::design",))
        self.assertNotEqual(code, 0)
        self.assertEqual(evidence["state"], "FAIL")
        self.assertEqual(len(calls), 3)

    def test_explicit_integration_target_rejects_other_packages_suites_and_paths(self):
        for extra in (["--suite", "rail-cache"], ["--package", "aoww-query", "--filter", "contact"],
                      ["--package", "aoww-core", "--filter", "abc", "--core-opt0"]):
            with self.subTest(extra=extra):
                args = parser().parse_args(["targeted", "--test", "cache_contracts", *extra])
                with self.assertRaises(ValueError):
                    cargo_commands(args)
        with contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit):
            parser().parse_args(["targeted", "--package", "aoww-core", "--test", "../cache_contracts", "--filter", "abc"])

    def test_cache_suites_require_the_integration_executable_and_its_feature_set(self):
        suite = "rail-cache"
        names = iterate.SUITES[suite][1]
        result, calls, evidence = self.run_targeted(suite=suite, available=names, core_opt0=True,
                                                    artifact_features=("builtin-ai", "default", "test-support"))
        self.assertEqual(result, 0)
        self.assertEqual(evidence["target"], "cache_contracts")
        self.assertEqual(evidence["selected_names"], sorted(names))
        for target in ({"name": "cache_contracts", "kind": ["lib"]},
                       {"name": "cache_contracts", "kind": ["test"], "src_path": "unrelated.rs"}):
            with self.subTest(target=target):
                result, calls, evidence = self.run_targeted(suite=suite, available=names, artifact_target=target)
                self.assertNotEqual(result, 0)
                self.assertEqual([call[0] for call in calls], ["cargo-1"])
        result, calls, evidence = self.run_targeted(suite=suite, available=names, core_opt0=True)
        self.assertNotEqual(result, 0)
        self.assertEqual(len(calls), 1)

    def test_core_opt0_rejects_other_scopes_before_resources(self):
        selections = (["dev"], ["targeted", "--suite", "supply"],
                      ["targeted", "--package", "aoww-core", "--filter", "synthetic"],
                      ["targeted", "--suite", "commands", "--profile", "fast"],
                      ["targeted", "--suite", "commands", "--features", "test-support"],
                      ["targeted", "--suite", "commands", "--real-data", "--data", "missing"])
        for selection in selections:
            with self.subTest(selection=selection), contextlib.redirect_stdout(io.StringIO()), \
                    contextlib.redirect_stderr(io.StringIO()), \
                    mock.patch.object(iterate.v, "heavy_lane") as lane, \
                    mock.patch.object(iterate.v, "measured") as measured:
                try:
                    result = iterate.main([*selection, "--core-opt0"])
                except SystemExit as error:
                    result = error.code
                self.assertNotEqual(result, 0)
                lane.assert_not_called()
                measured.assert_not_called()

    def test_core_opt0_uses_one_exact_run_and_records_actual_artifact(self):
        names = iterate.SUITES["commands"][1]
        result, calls, evidence = self.run_targeted(suite="commands", available=names, core_opt0=True,
                                                     artifact_features=("builtin-ai", "default", "test-support"))
        self.assertEqual(result, 0)
        self.assertEqual([name for name, _ in calls], ["cargo-1", "list-tests", "list-ignored", "tests-1"])
        self.assertEqual(evidence["selected_names"], sorted(names))
        self.assertTrue(evidence["core_opt0"])
        self.assertEqual(evidence["core_artifact"], {"opt_level": "0", "features": ["builtin-ai", "default", "test-support"]})

    def test_core_opt0_rejects_wrong_artifact_before_discovery(self):
        for opt, features in (("1", ()), ("0", ("test-support",))):
            with self.subTest(opt=opt, features=features):
                result, calls, evidence = self.run_targeted(suite="commands", core_opt0=True,
                    artifact_opt=opt, artifact_features=features)
                self.assertEqual(result, 1)
                self.assertEqual([name for name, _ in calls], ["cargo-1"])
                self.assertIn("expected an opt0", evidence["error"])

    def test_core_opt0_keeps_ignored_only_suite_failure(self):
        names = iterate.SUITES["commands"][1]
        result, calls, evidence = self.run_targeted(suite="commands", available=names, ignored=names, core_opt0=True,
                                                     artifact_features=("builtin-ai", "default", "test-support"))
        self.assertEqual(result, 1)
        self.assertNotIn("tests-1", [name for name, _ in calls])
        self.assertEqual(evidence["selected_names"], [])

    def test_duplicate_selectors_do_not_duplicate_execution(self):
        result, calls, evidence = self.run_targeted(("alpha", "alpha", "beta"))
        self.assertEqual(result, 0)
        self.assertEqual(evidence["filters"], ["alpha", "beta"])
        self.assertEqual(calls[-1][1].count("tests::alpha_beta"), 1)

    def test_script_suite_targets_core_runtime_instead_of_parser(self):
        package, names = iterate.SUITES["script"]
        self.assertEqual(package, "aoww-core")
        self.assertEqual(names, (
            "script::condition_dispatch_tests::every_condition_helper_distinguishes_unknown_from_unhandled_and_stops_fallback",
            "script::condition_dispatch_tests::condition_dispatch_preserves_three_valued_logic_and_short_circuit_order"))

    def test_recruitment_suite_selects_exact_synthetic_cases_without_expansion(self):
        package, names = iterate.SUITES["recruitment"]
        expected = (
            "sim::state_recruitment::tests::signature_rate_reuse_preserves_fractional_raw_bits_and_report_projection",
            "sim::state_recruitment::tests::signature_rate_reuse_keeps_none_zero_population_and_distinct_local_inputs",
            "sim::state_recruitment::tests::signature_rate_reuse_preserves_original_error_priority",
            "sim::state_recruitment::tests::signature_rate_reuse_tracks_actual_effect_source_changes_and_complete_header",
            "script::variables::world::recruitment_rate_reuse_witness::active_evaluation_recruitment_signature_matches_original_temp_effects_and_raw_rates",
            "script::variables::world::recruitment_rate_reuse_witness::rate_reuse_eligibility_keeps_cold_audit_and_all_active_frames_conservative",
            "script::variables::world::recruitment_rate_reuse_witness::audit_enabled_recruitment_signature_preserves_masked_unknown_query_counts",
        )
        self.assertEqual((package, names), ("aoww-core", expected))
        extra = "sim::state_recruitment::tests::native_hol_focus_state_modifier_recruits_and_survives_header_one_eight"
        for opt0 in (False, True):
            with self.subTest(core_opt0=opt0):
                result, calls, evidence = self.run_targeted(suite="recruitment", available=(*names, extra), core_opt0=opt0,
                                                             artifact_features=("builtin-ai", "default", "test-support"),
                                                             summary="test result: ok. 7 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out")
                self.assertEqual(result, 0)
                self.assertEqual([name for name, _ in calls], ["cargo-1", "list-tests", "list-ignored", "tests-1"])
                self.assertEqual(evidence["selected_names"], sorted(names))
                self.assertEqual(calls[-1][1][1:], [*sorted(names), "--exact", "--test-threads=1"])
                self.assertNotIn(extra, calls[-1][1])
                if opt0:
                    self.assertEqual(evidence["core_artifact"], {"opt_level": "0", "features": ["builtin-ai", "default", "test-support"]})
                self.assertEqual(calls[0][1][calls[0][1].index("--features") + 1], "default,test-support")

    def test_air_combat_suite_covers_all_moved_cases_without_widening_or_ignored_passes(self):
        package, names = iterate.SUITES["air-combat"]
        self.assertEqual(package, "aoww-air-combat")
        self.assertEqual(len(names), 29)
        self.assertEqual(len(set(names)), 29)
        result, calls, evidence = self.run_targeted(suite="air-combat", available=(*names, "tests::unrelated"))
        self.assertEqual(result, 0)
        self.assertEqual(evidence["selected_names"], sorted(names))
        self.assertEqual([name for name, _ in calls], ["cargo-1", "list-tests", "list-ignored", "tests-1"])
        self.assertNotIn("--features", calls[0][1])
        self.assertEqual(calls[-1][1][1:], [*sorted(names), "--exact", "--test-threads=1"])
        for available, ignored in ((names[:-1], ()), (names, (names[-1],))):
            with self.subTest(ignored=ignored):
                result, calls, _ = self.run_targeted(suite="air-combat", available=available, ignored=ignored)
                self.assertEqual(result, 1)
                self.assertNotIn("tests-1", [name for name, _ in calls])

    def test_tactics_suite_is_exactly_36_synthetic_cases_and_native_filters_remain_explicit(self):
        package, names = iterate.SUITES["tactics"]
        native = (
            "land_tactics_catalog::tests::real_file_basic_attack_and_counterattack_match_the_data",
            "land_tactics_catalog::tests::real_file_parses_with_expected_structure",
            "land_tactics_runtime::tests::real_data_germany_attacks_poland_deterministically",
            "land_tactics_runtime::tests::real_data_pair_fixtures_show_damage_width_and_counter_recovery",
        )
        self.assertEqual(package, "aoww-tactics")
        self.assertEqual(len(names), len(set(names)))
        self.assertEqual(len(names), 36)
        self.assertEqual(hashlib.sha256("\n".join(names).encode("utf-8")).hexdigest(), "abc0f9577b09cd7d9f2fb75f5654234231f01dd5cdd63493b073ef75d556adb9")
        self.assertFalse(set(names) & set(native))
        result, calls, evidence = self.run_targeted(suite="tactics", available=(*names, *native), ignored=native)
        self.assertEqual(result, 0)
        self.assertEqual(evidence["selected_names"], sorted(names))
        for _, command in calls[1:3]:
            self.assertEqual(command[1:1 + len(names)], list(names))
            self.assertIn("--exact", command)
        self.assertEqual(calls[-1][1][1:], [*sorted(names), "--exact", "--test-threads=1"])
        self.assertNotIn("--features", calls[0][1])
        result, calls, evidence = self.run_targeted(filters=("land_tactics_",), package=package, real_data=True,
                                                    available=(*names, *native), artifact_features=("real-data-tests",))
        self.assertEqual(result, 0)
        self.assertEqual(evidence["selected_names"], sorted((*names, *native)))
        self.assertEqual(calls[0][1][calls[0][1].index("--features") + 1], "real-data-tests")
        self.assertNotIn("--exact", calls[1][1])
        with contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit):
            iterate.main(["dev", "--package", package, "--features", "real-data-tests", "--dry-run"])
        with self.assertRaises(ValueError):
            cargo_commands(parser().parse_args(["targeted", "--suite", "tactics", "--core-opt0"]))

    def test_suite_source_tests_have_no_ignore_attributes(self):
        # Narrow source guard for our explicit names; actual binary discovery
        # remains authoritative for cfg/module-level policy at runtime.
        root = Path(iterate.__file__).resolve().parents[1]
        files = {
            "constants": ["numeric_constants_tests.rs"],
            "sea-supply": ["sea_supply_fast_path_tests.rs"],
            "rail-cache": ["supply_rail_cache_tests.rs"],
            "air-cache": ["model_source_memo_tests.rs"],
            "nav-cache": ["naval_search_stats_cache_tests.rs", "intel_visibility_tests.rs"],
            "commands": ["../tests/world_runtime/sim/command_result_tests.rs", "../tests/world_runtime/sim/tests_economy.rs"],
            "ai-build": ["ai_build_strategy_tests.rs"],
            "queues": ["queue_tests.rs"],
            "economy": ["../tests/world_runtime/sim/economy_wrappers/runtime_buildings/trade/tests_host.rs", "../tests/world_runtime/sim/tests_economy.rs"],
            "supply": ["supply_tests.rs"],
            "tactics": ["land_tactics_catalog_unit_tests.rs", "land_tactics_runtime.rs", "land_tactics_runtime_tests.rs"],
            "air-combat": ["tests.rs", "disruption_tests.rs"],
            "script": ["../tests/core_runtime/script/condition_dispatch_tests.rs"],
            "recruitment": ["../tests/core_runtime/sim/state_recruitment/tests.rs", "../tests/core_runtime/script/variables/world/recruitment_rate_reuse_witness.rs"],
        }
        for suite, (package, names) in iterate.SUITES.items():
            source_dir = root / "crates" / package.removeprefix("aoww-") / "src"
            if suite in iterate.CACHE_SUITES:
                source_dir = source_dir.parent / "tests/cache_contracts"
            sources = "\n".join((source_dir / file).read_text(encoding="utf-8") for file in files[suite])
            for name in names:
                with self.subTest(suite=suite, name=name):
                    short_name = name.rsplit("::", 1)[1]
                    declaration = re.search(r"((?:^[ \t]*#\[[^\n]*\]\s*\n)+)[ \t]*(?:pub(?:\([^)]*\))?[ \t]+)?fn "
                                            + re.escape(short_name) + r"\(", sources, re.M)
                    self.assertIsNotNone(declaration, f"missing attributed test {name}")
                    self.assertIn("#[test]", declaration[1])
                    self.assertNotRegex(declaration[1], r"\bignore\b")
                    if suite == "recruitment":
                        self.assertNotRegex(declaration[1], r"real-data-tests|slow-tests")

    def test_broad_exact_expansion_fails_clearly_before_launch(self):
        names = ("tests::alpha_beta_" + "x" * 31000, "tests::alpha_beta_other")
        result, calls, evidence = self.run_targeted(available=names)
        self.assertEqual(result, 1)
        self.assertNotIn("tests-1", [name for name, _ in calls])
        self.assertIn("use narrower --filter", evidence["error"])
        self.assertEqual(evidence["state"], "FAIL")

    def test_no_selection_has_no_whole_suite_fallback(self):
        with contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit):
            parser().parse_args(["targeted", "--package", "aoww-core"])

    def test_benchmarks_do_not_satisfy_a_test_selector(self):
        result, calls, evidence = self.run_targeted(("alpha", "benchmark_only"),
            list_extra="tests::benchmark_only: benchmark\n")
        self.assertEqual(result, 1)
        self.assertEqual(evidence["per_filter"]["benchmark_only"]["matches"], [])
        self.assertNotIn("tests-1", [name for name, _ in calls])

    def test_compiler_messages_and_dependency_artifacts_are_not_selected(self):
        extra = ({"reason": "compiler-message", "message": {"rendered": "warning"}},
                 {"reason": "compiler-artifact", "executable": "dependency-tests.exe",
                  "target": {"name": "aoww_script"}, "profile": {"test": True}},
                 {"reason": "build-finished", "success": True})
        result, calls, evidence = self.run_targeted(cargo_extra=extra)
        self.assertEqual(result, 0)
        self.assertNotEqual(evidence["binary"], "dependency-tests.exe")
        self.assertEqual(calls[-1][1][0], evidence["binary"])

    def test_ambiguous_matching_cargo_artifacts_fail_before_discovery(self):
        extra = ({"reason": "compiler-artifact", "executable": "second-core-tests.exe",
                  "target": {"name": "core_runtime"}, "profile": {"test": True}},)
        result, calls, evidence = self.run_targeted(cargo_extra=extra)
        self.assertEqual(result, 1)
        self.assertEqual([name for name, _ in calls], ["cargo-1"])
        self.assertEqual(evidence["state"], "FAIL")

    def test_option_like_filters_are_rejected(self):
        for value in ("--ignored", " -Z", "", " "):
            with self.subTest(value=value), contextlib.redirect_stderr(io.StringIO()):
                with self.assertRaises(SystemExit):
                    parser().parse_args(["targeted", "--package", "aoww-core", f"--filter={value}"])

    def test_control_characters_are_rejected_before_any_build(self):
        for value in ("alpha\nbeta", "alpha\r", "alpha\t", "alpha\0", "alpha\x1b", "alpha\x7f", "alpha\x85", "alpha\u2028", "alpha\u2029"):
            with self.subTest(value=value), contextlib.redirect_stderr(io.StringIO()):
                with self.assertRaises(SystemExit):
                    parser().parse_args(["targeted", "--package", "aoww-core", f"--filter={value}"])

    def test_filter_requires_package_and_suites_reject_data_or_conflicting_package(self):
        for argv in (["--filter", "alpha"], ["--suite", "commands", "--package", "aoww"],
                     ["--suite", "commands", "--real-data", "--data", "data"],
                     ["--suite", "commands", "--features", "slow-tests"]):
            with self.subTest(argv=argv), contextlib.redirect_stderr(io.StringIO()):
                with self.assertRaises(SystemExit):
                    iterate.main(["targeted", *argv, "--dry-run"])



class EvidenceDirectories(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name).resolve()
        self.suite = "recruitment"
        self.fail = False
        self.calls = []
        stack = contextlib.ExitStack()
        self.addCleanup(stack.close)
        self.lane = stack.enter_context(mock.patch.object(
            iterate.v, "heavy_lane", side_effect=lambda *a, **k: contextlib.nullcontext()))
        stack.enter_context(mock.patch.object(iterate.v, "resource_directory", return_value=self.root / "resources"))
        self.claim = stack.enter_context(mock.patch.object(iterate.build_paths, "claim_build_dir"))
        self.measured = stack.enter_context(mock.patch.object(iterate.v, "measured", side_effect=self.process))

    def process(self, command, root, out, name, **kwargs):
        out = Path(out)
        self.assertTrue((out / "tmp").is_dir())
        self.assertEqual(str(out / "tmp"), kwargs["env"]["TMP"])
        self.assertEqual(kwargs["env"]["TMP"], kwargs["env"]["TEMP"])
        self.calls.append((out, name, list(command)))
        names = iterate.SUITES[self.suite][1]
        if name == "cargo-1":
            output = json.dumps({"reason": "compiler-artifact", "executable": str(self.root / "tests.exe"),
                "target": {"name": "core_runtime", "kind": ["test"],
                    "src_path": str(self.root / "crates/core/tests/core_runtime.rs")}, "profile": {"test": True}, "features": ["builtin-ai", "default", "test-support"]})
        elif name == "list-tests":
            output = "\n".join(value + ": test" for value in names)
        elif name == "list-ignored":
            output = ""
        else:
            output = f"test result: ok. {len(names)} passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n"
        (out / (name + ".stdout.log")).write_text(output, encoding="utf-8")
        (out / (name + ".stderr.log")).write_text(
            "failure witness" if self.fail and name == "tests-1" else "", encoding="utf-8")
        return {"exit_code": 7 if self.fail and name == "tests-1" else 0, "duration_seconds": 0.01}

    def invoke(self, argv):
        with contextlib.redirect_stdout(io.StringIO()) as stdout, contextlib.redirect_stderr(io.StringIO()):
            code = iterate.main([argv[0], "--root", str(self.root), *argv[1:]])
        return code, json.loads(stdout.getvalue().splitlines()[0])

    def test_default_failure_then_different_suite_pass_preserves_both_invocations(self):
        self.fail = True
        code, first = self.invoke(["targeted", "--suite", "recruitment"])
        self.assertEqual(1, code)
        directory = Path(first["evidence_directory"])
        before = {str(path.relative_to(directory)): path.read_bytes()
                  for path in directory.rglob("*") if path.is_file()}
        self.assertEqual("FAIL", json.loads(before["selection.json"])["state"])
        self.fail = False
        self.suite = "script"
        code, second = self.invoke(["targeted", "--suite", "script"])
        self.assertEqual(0, code)
        self.assertNotEqual(first["evidence_directory"], second["evidence_directory"])
        self.assertEqual(before, {str(path.relative_to(directory)): path.read_bytes()
                                 for path in directory.rglob("*") if path.is_file()})
        later = json.loads((Path(second["evidence_directory"]) / "selection.json").read_text())
        self.assertEqual(("PASS", "script"), (later["state"], later["suite"]))
        for out in (directory, Path(second["evidence_directory"])):
            self.assertEqual(["cargo-1", "list-tests", "list-ignored", "tests-1"],
                             [name for folder, name, _ in self.calls if folder == out])

    def test_explicit_existing_directory_or_file_refuses_before_lane_and_claim(self):
        for kind in ("directory", "file"):
            with self.subTest(kind=kind):
                parent = self.root / kind
                parent.mkdir()
                mode = parent / "dev"
                if kind == "file":
                    mode.write_bytes(b'keep file')
                else:
                    mode.mkdir()
                    (mode / "failed.log").write_bytes(b'keep diagnostic')
                code, _ = self.invoke(["dev", "--out", str(parent), "--build-dir", str(self.root / "new-cache")])
                self.assertEqual(1, code)
                self.assertEqual(b'keep file' if kind == "file" else b'keep diagnostic',
                                 (mode if kind == "file" else mode / "failed.log").read_bytes())
                self.lane.assert_not_called()
                self.claim.assert_not_called()
                self.measured.assert_not_called()

    def test_competing_reservation_cannot_overwrite_winner(self):
        parent = self.root / "racing"
        parent.mkdir()
        mode = parent / "dev"
        mkdir = Path.mkdir
        def race(path, *args, **kwargs):
            if path == mode:
                mkdir(path)
                (path / "winner.log").write_bytes(b'winner evidence')
            return mkdir(path, *args, **kwargs)
        with mock.patch.object(Path, "mkdir", race):
            code, _ = self.invoke(["dev", "--out", str(parent)])
        self.assertEqual(1, code)
        self.assertEqual(b'winner evidence', (mode / "winner.log").read_bytes())
        self.assertFalse((mode / "tmp").exists())
        self.lane.assert_not_called()
        self.claim.assert_not_called()
        self.measured.assert_not_called()

    def test_dryrun_and_plan_show_evidence_and_tmp_without_side_effects(self):
        with mock.patch.object(iterate, "changed_paths", return_value=[]):
            for mode in ("dev", "targeted", "plan", "affected"):
                with self.subTest(mode=mode):
                    extra = ["--suite", "commands"] if mode == "targeted" else []
                    code, plan = self.invoke([mode, "--dry-run", "--build-dir", str(self.root / "cache"), *extra])
                    self.assertEqual(0, code)
                    out = Path(plan["evidence_directory"])
                    self.assertTrue(out.is_absolute())
                    self.assertEqual(mode, out.name)
                    self.assertEqual(str(out / "tmp"), plan["temporary_directory"])
                    self.assertEqual({"TMP": str(out / "tmp"), "TEMP": str(out / "tmp")},
                                     {key: plan["environment"][key] for key in ("TMP", "TEMP")})
                    self.assertFalse(out.exists())
        code, _ = self.invoke(["targeted", "--package", "aoww-core", "--filter", "native",
                               "--real-data", "--data", str(self.root / "missing-data")])
        self.assertEqual(1, code)
        self.assertEqual([], list(self.root.iterdir()), "planning and missing native data must not reserve output")
        self.lane.assert_not_called()
        self.claim.assert_not_called()
        self.measured.assert_not_called()

    def test_explicit_parent_supports_distinct_modes_with_owned_tmp(self):
        parent = self.root / "evidence"
        for mode in ("dev", "core"):
            code, plan = self.invoke([mode, "--out", str(parent)])
            self.assertEqual(0, code)
            self.assertEqual(str(parent / mode), plan["evidence_directory"])
            self.assertTrue((parent / mode / "cargo-1.stdout.log").is_file())
        self.assertEqual({"dev", "core"}, {out.name for out, _, _ in self.calls})

    def test_explicit_broken_mode_symlink_is_refused_without_following_it(self):
        parent = self.root / "evidence"
        parent.mkdir()
        mode = parent / "dev"
        target = self.root / "missing-target"
        try:
            mode.symlink_to(target, target_is_directory=True)
        except OSError as error:
            self.skipTest("symlink creation unavailable: " + str(error))
        code, _ = self.invoke(["dev", "--out", str(parent)])
        self.assertEqual(1, code)
        self.assertTrue(mode.is_symlink())
        self.assertFalse(target.exists())
        self.lane.assert_not_called()
        self.claim.assert_not_called()
        self.measured.assert_not_called()



class ParallelFrontendTests(unittest.TestCase):
    def run_dry(self, argv, environ=None, local_config=None):
        env = {} if environ is None else dict(environ)
        with tempfile.TemporaryDirectory() as directory, contextlib.redirect_stdout(io.StringIO()) as output, \
                mock.patch.dict(iterate.os.environ, env, clear=True), \
                mock.patch.object(iterate.v, "heavy_lane"), mock.patch.object(iterate.v, "measured"):
            root = Path(directory).resolve()
            if local_config is not None:
                (root / ".cargo").mkdir()
                (root / ".cargo" / "config.local.toml").write_text(local_config, encoding="utf-8")
            code = iterate.main([*argv, "--root", str(root), "--dry-run"])
            return root, code, json.loads(output.getvalue())

    def test_check_cache_follows_the_local_build_dir_config(self):
        for environ in ({}, {"CARGO_TARGET_DIR": "D:/custom-target"}):
            with self.subTest(environ=environ):
                root, code, plan = self.run_dry(["core"], environ, """[build]
build-dir = "../outside"
""")
                self.assertEqual(0, code)
                self.assertEqual(os.path.join(str(root / "../outside"), "check-par"),
                                 plan["environment"]["CARGO_BUILD_BUILD_DIR"])

    def test_check_modes_enable_parallel_frontend_in_isolated_target_dir(self):
        for mode in ("dev", "core", "pdx", "navy"):
            with self.subTest(mode=mode):
                root, code, plan = self.run_dry([mode])
                self.assertEqual(0, code)
                env = plan["environment"]
                self.assertEqual(env["RUSTC_BOOTSTRAP"], "1")
                self.assertEqual(env["RUSTFLAGS"], "-Z threads=16")
                self.assertEqual(env["CARGO_TARGET_DIR"], str(root / "target" / "check-par"))
                self.assertEqual(env["CARGO_BUILD_BUILD_DIR"], str(root / "target" / "check-par"))

    def test_app_synthetic_target_matches_gui_and_preserves_explicit_choices(self):
        _, code, plan = self.run_dry(["dev", "--tests"])
        self.assertEqual(code, 0)
        self.assertEqual(plan["features"], ["gui"])
        self.assertNotIn("RUSTFLAGS", plan["environment"])
        self.assertNotIn("CARGO_TARGET_DIR", plan["environment"])
        args = ["targeted", "--package", "aoww", "--filter", "review_guard_"]
        for extra, expected in (([], ["gui"]), (["--headless"], []), (["--features", "app"], ["app"]),
                                (["--real-data", "--data", "data"], ["real-data-tests"])):
            with self.subTest(extra=extra):
                package, features, _ = cargo_commands(parser().parse_args(args + extra))
                self.assertEqual((package, features), ("aoww", expected))

    def test_targeted_core_reuses_core_runtime_unless_overridden(self):
        for base in (["targeted", "--suite", "script"], ["targeted", "--package", "aoww-core", "--filter", "training"]):
            for extra, expected in (([], ["default", "test-support"]), (["--headless"], ["test-support"]), (["--features", "original-data"], ["original-data", "test-support"]),
                                    (["--real-data", "--data", "data"], ["default", "real-data-tests", "test-support"])):
                with self.subTest(base=base, extra=extra):
                    package, features, commands = cargo_commands(parser().parse_args(base + extra))
                    self.assertEqual((package, features), ("aoww-core", expected))
                    self.assertEqual(commands[0][commands[0].index("--test") + 1], "core_runtime")

    def test_world_suites_build_only_the_runtime_target(self):
        for suite in ("commands", "economy"):
            for extra, expected in (([], ["default", "test-support"]), (["--headless"], ["test-support"]),
                                    (["--features", "original-data"], ["original-data", "test-support"]),
                                    (["--core-opt0"], ["default", "test-support"])):
                with self.subTest(suite=suite, extra=extra):
                    package, features, commands = cargo_commands(parser().parse_args(["targeted", "--suite", suite, *extra]))
                    self.assertEqual((package, features), ("aoww-core", expected))
                    self.assertEqual(len(commands), 1)
                    self.assertNotIn("--lib", commands[0])
                    self.assertEqual(commands[0][commands[0].index("--test") + 1], "world_runtime")

    def test_query_compilation_is_independent_and_filters_select_the_app_contracts(self):
        self.assertEqual(impacted(["tests/query_contracts/air_tests.rs"])["packages"], ["aoww"])
        package, features, commands = cargo_commands(parser().parse_args(["dev", "--tests", "--package", "aoww-query"]))
        self.assertEqual((package, features), ("aoww-query", ["default", "test-support"]))
        for extra, expected in (([], []), (["--headless"], []), (["--features", "original-data"], ["original-data"])):
            args = ["targeted", "--filter", "naval_tests", "--package", "aoww-query", *extra]
            package, features, (command,) = cargo_commands(parser().parse_args(args))
            self.assertEqual((package, features), ("aoww", expected))
            self.assertEqual(command[command.index("--test") + 1], "query_contracts")
            self.assertNotIn("--lib", command)

    def test_query_checks_share_the_standard_cache(self):
        for package in ("aoww-query", "aoww-query-model", "aoww-commands"):
            _, code, plan = self.run_dry(["dev", "--package", package, "--tests"])
            self.assertEqual(code, 0)
            for key in ("RUSTFLAGS", "RUSTC_BOOTSTRAP", "CARGO_TARGET_DIR", "CARGO_BUILD_BUILD_DIR"):
                self.assertNotIn(key, plan["environment"])

    def test_ai_test_check_shares_cargo_cache_unless_overridden(self):
        args = ["dev", "--package", "aoww-sim-ai", "--tests"]
        _, code, plan = self.run_dry(args)
        self.assertEqual(code, 0)
        self.assertEqual(plan["features"], [])
        for key in ("RUSTFLAGS", "RUSTC_BOOTSTRAP", "CARGO_TARGET_DIR", "CARGO_BUILD_BUILD_DIR"):
            self.assertNotIn(key, plan["environment"])
        _, code, plan = self.run_dry(args + ["--parallel-frontend"])
        self.assertEqual(code, 0)
        self.assertEqual(plan["environment"]["RUSTFLAGS"], "-Z threads=16")

    def test_core_test_check_shares_cargo_cache_unless_overridden(self):
        for argv in (["core", "--tests"], ["dev", "--package", "aoww-core", "--tests"]):
            _, code, plan = self.run_dry(argv)
            self.assertEqual(code, 0)
            self.assertEqual(plan["features"], ["default", "test-support"])
            for key in ("RUSTFLAGS", "RUSTC_BOOTSTRAP", "CARGO_TARGET_DIR", "CARGO_BUILD_BUILD_DIR"):
                self.assertNotIn(key, plan["environment"])
        _, code, plan = self.run_dry(["core", "--tests", "--headless", "--parallel-frontend"])
        self.assertEqual(code, 0)
        self.assertEqual(plan["features"], [])
        self.assertEqual(plan["environment"]["RUSTFLAGS"], "-Z threads=16")
        _, code, plan = self.run_dry(["core", "--tests", "--features", "original-data"])
        self.assertEqual(code, 0)
        self.assertEqual(plan["features"], ["original-data"])

    def test_parallel_frontend_preserves_existing_rustflags_and_explicit_target_or_build_dir(self):
        _, code, plan = self.run_dry(["core"], {"RUSTFLAGS": "-D warnings", "CARGO_TARGET_DIR": "D:/custom-target"})
        self.assertEqual(0, code)
        self.assertEqual(plan["environment"]["RUSTFLAGS"], "-D warnings -Z threads=16")
        self.assertNotIn("CARGO_TARGET_DIR", plan["environment"])
        self.assertNotIn("CARGO_BUILD_BUILD_DIR", plan["environment"])

        root, code, plan = self.run_dry(["core", "--build-dir", "custom-build"])
        self.assertEqual(0, code)
        self.assertEqual(plan["build_dir"]["value"], str(root / "custom-build"))
        self.assertNotIn("CARGO_TARGET_DIR", plan["environment"])
        self.assertEqual(plan["environment"]["CARGO_BUILD_BUILD_DIR"], str(root / "custom-build" / "check-par"))

    def test_no_parallel_frontend_flag_and_targeted_mode_omit_bootstrap_flags(self):
        _, code, plan = self.run_dry(["core", "--no-parallel-frontend"])
        self.assertEqual(0, code)
        for key in ("RUSTC_BOOTSTRAP", "RUSTFLAGS", "CARGO_TARGET_DIR"):
            self.assertNotIn(key, plan["environment"])

        _, code, plan = self.run_dry(["targeted", "--suite", "commands"])
        self.assertEqual(0, code)
        for key in ("RUSTC_BOOTSTRAP", "RUSTFLAGS", "CARGO_TARGET_DIR"):
            self.assertNotIn(key, plan["environment"])

    def test_real_data_caps_test_threads_without_affecting_synthetic(self):
        _, code, synthetic_plan = self.run_dry(["targeted", "--suite", "commands", "--test-threads", "16"])
        self.assertEqual(0, code)
        self.assertEqual(synthetic_plan["test_threads"], 16)

        _, code, real_plan = self.run_dry([
            "targeted", "--package", "aoww-core", "--filter", "real_world",
            "--real-data", "--data", "native", "--test-threads", "16",
        ])
        self.assertEqual(0, code)
        self.assertEqual(real_plan["test_threads"], iterate.MAX_REAL_DATA_TEST_THREADS)


if __name__ == "__main__":
    unittest.main()
