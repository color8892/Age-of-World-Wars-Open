import unittest

import smoke


class ChangeTests(unittest.TestCase):
    def test_script_frames_and_numeric_operations_check_world_consumers(self):
        for module in ("evaluation", "numeric", "scope"):
            unit, *checks = smoke.commands([f"crates/script-ops/src/{module}.rs"])
            self.assertIn("aoww-script-ops", unit)
            targets = ["core_runtime", "script_runtime", "sim_contracts"]
            if module == "scope":
                targets.extend(["content_contracts", "progression_contracts"])
                self.assertTrue(any("occupation_thresholds::" in cmd for cmd in checks))
            self.assertCountEqual([cmd[cmd.index("--test") + 1] for cmd in checks], targets)

    def test_world_init_tests_run_in_isolation_and_implementation_also_checks_day_one(self):
        unit, = smoke.commands(["crates/world-init/src/seed_tests.rs"])
        self.assertIn("aoww-world-init", unit)
        self.assertEqual(unit[-1], "seed_tests::")
        local, replay = smoke.commands(["crates/world-init/src/military.rs"])
        self.assertEqual(local, unit)
        self.assertIn("sim_contracts", replay)
        self.assertEqual(replay[-1], "synthetic_day_golden::")

    def test_starting_armies_and_training_use_focused_harnesses(self):
        base = "crates/sim-personnel/src/"
        unit, = smoke.commands([base + "starting_armies_tests.rs"])
        self.assertIn("aoww-sim-personnel", unit)
        self.assertEqual(unit[-1], "starting_armies::")
        training, = smoke.commands([base + "training_tests.rs"])
        self.assertIn("aoww-sim-personnel", training)
        self.assertEqual(training[-1], "training::")
        for path in ("training.rs", "deployment.rs"):
            commands = list(smoke.commands([base + path, base + "starting_armies.rs", "crates/sim-economy/src/recruitment.rs"]))
            economy = commands.pop(0)
            self.assertIn("aoww-sim-economy", economy)
            self.assertIn("--lib", economy)
            self.assertEqual(commands[0], [*unit, "training::"])
            self.assertCountEqual([cmd[cmd.index("--test") + 1] for cmd in commands[1:]],
                                  ["army_runtime", "world_runtime", "sim_contracts", "equipment_contracts", "diplomacy_contracts"])
            self.assertFalse(any("aoww" in cmd for cmd in commands))

    def test_mobilization_fixture_edits_do_not_rebuild_core(self):
        path = "crates/sim-personnel/src/regional/mobilization"
        unit, = smoke.commands([path + "_tests.rs"])
        self.assertIn("aoww-sim-personnel", unit)
        self.assertNotIn("aoww-core", unit)
        self.assertEqual(unit[-1], "regional::mobilization::")
        for source in (path + ".rs", "crates/core/src/sim/world/state_recruitment.rs"):
            commands = list(smoke.commands([path + "_tests.rs", source]))
            self.assertEqual(commands[0], unit)
            self.assertEqual([cmd[cmd.index("--test") + 1] for cmd in commands[1:]], ["core_runtime", "mobilization_contracts"])
            self.assertIn("recruitment_rate_reuse_witness::", commands[1])
            self.assertIn("state_recruitment_tests::", commands[2])

    def test_core_synthetic_targets_use_the_same_features_as_core_tests(self):
        for path in ("crates/core/tests/cache_contracts/model_source_memo_tests.rs",
                     "crates/core/tests/industry_runtime/sim/world_hourly_prep/tests.rs"):
            cmd, = smoke.commands([path])
            self.assertIn("aoww-core", cmd)
            self.assertEqual(cmd[cmd.index("--features") + 1], "default,test-support")
            self.assertNotIn("aoww", cmd)
        cmd, = smoke.commands(["crates/core/src/sim.rs"])
        features = cmd[cmd.index("--features") + 1].split(",")
        self.assertIn("aoww-core/default", features)
        self.assertIn("aoww-core/test-support", features)

    def test_inventory_module_with_only_native_cases_selects_the_synthetic_harness(self):
        cmd, = smoke.commands(["crates/core/tests/inventory_contracts/equipment_readiness_tests.rs",
                               "crates/core/tests/inventory_contracts/equipment_refit_tests.rs"])
        self.assertEqual(cmd[cmd.index("--test") + 1], "inventory_contracts")
        self.assertEqual(cmd[cmd.index("--features") + 1], "default,test-support")
        self.assertEqual(cmd[-1], "--test-threads=8")
        self.assertNotIn("--lib", cmd)

    def test_query_contracts_are_headless_and_not_scheduled_twice(self):
        path = "tests/query_contracts/air_tests.rs"
        command, = smoke.commands([path])
        self.assertEqual(command[command.index("--test") + 1], "query_contracts")
        self.assertNotIn("--features", command)
        combined, = smoke.commands([path, "crates/core/src/sim.rs"])
        self.assertIn("--tests", combined)
        self.assertIn("aoww", combined)
        self.assertNotIn("aoww-query", combined)

    def test_script_operations_are_isolated(self):
        cmd, = smoke.commands(["crates/script-ops/src/lib_unit_tests.rs"])
        self.assertIn("aoww-script-ops", cmd)
        self.assertNotIn("aoww-core", cmd)
        commands = smoke.commands(["crates/script-ops/src/flow.rs"])
        self.assertTrue(any("core_runtime" in cmd and "script::condition_dispatch_tests::" in cmd for cmd in commands))
        self.assertTrue(any("script_effects::" in cmd for cmd in commands))
        unit, contract = smoke.commands(["crates/script-ops/src/lib.rs"])
        self.assertIn("aoww-script-ops", unit)
        self.assertIn("sim_contracts", contract)
        self.assertIn("script_arrays::", contract)
        self.assertIn("script_effects::", contract)

    def test_state_ticks_and_supply_select_only_the_relevant_harnesses(self):
        economy, tick = smoke.commands(["crates/sim-economy/src/state_ticks.rs"])
        self.assertIn("aoww-sim-economy", economy)
        self.assertIn("--lib", economy)
        self.assertIn("gap_modifier_tests::", tick)
        economy, cache, contracts = smoke.commands(["crates/sim-economy/src/supply/network.rs"])
        self.assertIn("aoww-sim-economy", economy)
        self.assertIn("cache_contracts", cache)
        self.assertNotIn("--lib", cache)
        self.assertIn("ground_work_reuse_tests::", cache)
        self.assertIn("supply_cache_dependency_tests::", cache)
        self.assertIn("supply_rail_cache_tests::", cache)
        self.assertIn("logistics_contracts", contracts)
        self.assertIn("maritime_contracts", contracts)
        self.assertNotIn("--tests", contracts)

    def test_export_funding_exercises_domain_and_cold_reference_solvers(self):
        commands = list(smoke.commands(["crates/sim-naval-air/src/sea_supply/funding.rs"]))
        self.assertEqual(len(commands), 4)
        self.assertTrue(any("sea_supply_fast_path_tests::" in cmd and "cache_contracts" in cmd for cmd in commands))
        self.assertTrue(any("sea_balance_memo_tests::" in cmd and "readiness_contracts" in cmd for cmd in commands))

    def test_docs_only(self):
        self.assertEqual(list(smoke.commands(["AGENTS.md"])), [[smoke.sys.executable, "scripts/check_doc_links.py"]])

    def test_contract_is_isolated(self):
        cmd, = smoke.commands(["crates/core/tests/public_contracts.rs"])
        self.assertEqual(cmd[-4:-2], ["--test", "public_contracts"])

    def test_catalog_cache_cases_need_native_data_but_wing_sizes_have_a_synthetic_filter(self):
        base = "crates/core/tests/catalog_runtime/"
        cache, = smoke.commands([base + "cache_mode_tests.rs"])
        self.assertIn("catalog_runtime", cache)
        self.assertNotIn("cache_mode_tests::", cache)
        wing, = smoke.commands([base + "air_wing_sizes.rs"])
        self.assertIn("catalog_runtime", wing)
        self.assertEqual(wing[-1], "air_wing_sizes::")

    def test_module_deduplicated_and_superseded(self):
        paths = ["crates/core/src/script/catalog_buildings.rs", "crates/core/tests/industry_runtime/sim/economy_wrappers/runtime_buildings/catalog_buildings/tests.rs"]
        cmd, = smoke.commands(paths)
        self.assertIn("industry_runtime", cmd)
        self.assertIn("catalog_buildings::", cmd)
        cmd, = smoke.commands(paths + ["crates/core/src/lib.rs"])
        self.assertIn("--tests", cmd)
        self.assertIn("aoww-core", cmd)

    def test_python_filter(self):
        cmd, = smoke.commands(["scripts/smoke.py"])
        self.assertEqual(cmd[-2:], ["-p", "test_smoke.py"])

    def test_contract_module_and_harness_precedence(self):
        path = "crates/core/tests/fronts_contracts/acclimatization_tests.rs"
        cmd, = smoke.commands([path, "crates/sim-land/src/acclimatization.rs"])
        self.assertEqual(cmd[-1], "acclimatization_tests::")
        cmd, = smoke.commands([path, "crates/core/tests/fronts_contracts.rs"])
        self.assertNotIn("acclimatization_tests::", cmd)

    def test_runner_and_capitulation_do_not_pull_unrelated_packages(self):
        plan = list(smoke.commands(["src/runner.rs", "crates/sim-ai/src/country_ai/capitulation.rs"]))
        self.assertEqual(len(plan), 2)
        self.assertIn("--lib", plan[0])
        self.assertIn("catalog_runtime", plan[1])
        self.assertTrue(all("--tests" not in cmd for cmd in plan))

    def test_core_filters_select_only_their_own_runtime(self):
        army, catalog = smoke.commands(["crates/core/tests/catalog_runtime/country_ai/capitulation_tests.rs",
                               "crates/core/tests/army_runtime/sim/world_recruitment/role_tests.rs"])
        self.assertIn("army_runtime", army)
        self.assertEqual(army[-1], "world_recruitment::role_tests::")
        self.assertIn("catalog_runtime", catalog)
        self.assertEqual(catalog[-1], "country_ai::capitulation_tests::")
