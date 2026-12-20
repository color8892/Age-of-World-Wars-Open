"""Fast, change-directed checks. This is not a release gate."""
import argparse
from contextlib import nullcontext
from pathlib import Path
import re
import subprocess
import sys

from iterate import changed_paths, impacted
from validation_process import heavy_lane, resource_directory

ROOT = Path(__file__).resolve().parents[1]


def contract_module(path, name):
    """Narrow only when the integration harness mounts the exact file."""
    harness = ROOT / "crates/core/tests" / (name + ".rs")
    if not harness.is_file() or not (ROOT / path).is_file():
        return None
    relative = path.removeprefix("crates/core/tests/")
    mount = re.search(r'#\[path = "' + re.escape(relative) + r'"\]\s*mod (\w+);', harness.read_text(encoding="utf-8"))
    return mount[1] + "::" if mount else None


def commands(paths):
    rust = []
    python = set()
    docs = False
    targets = set()
    modules = set()
    filters = {}
    query_contracts = False
    for path in paths:
        path = path.replace("\\", "/")
        if path.endswith(".md"):
            docs = True
        elif path.startswith("scripts/") and path.endswith(".py"):
            stem = Path(path).stem
            test = stem if stem.startswith("test_") else "test_" + stem
            python.add(test if (ROOT / "scripts" / (test + ".py")).is_file() else "*")
        elif path in {"crates/core/tests/industry_runtime/sim/economy_wrappers/runtime_buildings/catalog_buildings/tests.rs", "crates/core/src/script/catalog_buildings.rs",
                      "crates/sim-economy/src/catalog_buildings.rs"}:
            if path.startswith("crates/sim-economy/"):
                modules.add(("aoww-sim-economy", ""))
            filters.setdefault("industry_runtime", set()).add("catalog_buildings::")
        elif path in {"crates/navy/src/naval_ship_catalog/loader.rs", "crates/navy/src/naval_ship_catalog/tests.rs"}:
            modules.add(("aoww-navy", "naval_ship_catalog"))
        elif path in {"crates/core/src/sim/acclimatization.rs", "crates/sim-land/src/acclimatization.rs"}:
            filters.setdefault("fronts_contracts", set()).add("acclimatization_tests::")
        elif path.startswith("crates/world-init/"):
            modules.add(("aoww-world-init", "seed_tests::"))
            if path != "crates/world-init/src/seed_tests.rs":
                filters.setdefault("sim_contracts", set()).add("synthetic_day_golden::")
        elif path == "crates/sim-personnel/src/training_tests.rs":
            modules.add(("aoww-sim-personnel", "training::"))
        elif path == "crates/sim-personnel/src/starting_armies_tests.rs":
            modules.add(("aoww-sim-personnel", "starting_armies::"))
        elif path == "crates/sim-personnel/src/starting_armies.rs":
            modules.add(("aoww-sim-personnel", "starting_armies::"))
            filters.setdefault("sim_contracts", set()).add("synthetic_day_golden::")
        elif path in {"crates/sim-personnel/src/training.rs", "crates/sim-personnel/src/deployment.rs",
                      "crates/sim-economy/src/recruitment.rs"}:
            if path.startswith("crates/sim-economy/"):
                modules.add(("aoww-sim-economy", ""))
            filters.setdefault("army_runtime", set()).add("world_recruitment::role_tests::")
            filters.setdefault("world_runtime", set()).add("training_equipment::")
            filters.setdefault("diplomacy_contracts", set()).add("subject_levels::")
            filters.setdefault("equipment_contracts", set()).add("refit::")
            filters.setdefault("sim_contracts", set()).add("synthetic_day_golden::")
            modules.add(("aoww-sim-personnel", "training::"))
            if path.endswith("/deployment.rs"):
                modules.add(("aoww-sim-personnel", "starting_armies::"))
        elif path == "crates/sim-personnel/src/regional/mobilization_tests.rs":
            modules.add(("aoww-sim-personnel", "regional::mobilization::"))
        elif path in {"crates/sim-personnel/src/regional/mobilization.rs", "crates/core/src/sim/world/state_recruitment.rs"}:
            modules.add(("aoww-sim-personnel", "regional::mobilization::"))
            filters.setdefault("mobilization_contracts", set()).update(("state_recruitment_tests::", "direct_state_modifiers_tests::"))
            filters.setdefault("core_runtime", set()).update(("state_recruitment::tests::", "recruitment_rate_reuse_witness::"))
        elif path in {"crates/core/tests/army_runtime/sim/world_recruitment/role_tests.rs", "crates/sim-personnel/src/recruitment.rs"}:
            filters.setdefault("army_runtime", set()).add("world_recruitment::role_tests::")
            if path.startswith("crates/sim-personnel/"):
                modules.add(("aoww-sim-personnel", "recruitment::"))
        elif path in {"crates/core/tests/catalog_runtime/country_ai/capitulation_tests.rs", "crates/sim-ai/src/country_ai/capitulation.rs"}:
            filters.setdefault("catalog_runtime", set()).add("country_ai::capitulation_tests::")
        elif path in {"crates/script-ops/src/evaluation.rs", "crates/script-ops/src/numeric.rs", "crates/script-ops/src/scope.rs",
                      "crates/core/src/script/scope.rs", "crates/core/src/script/targeted_invocation.rs", "crates/core/src/script/occupation_thresholds.rs"}:
            modules.add(("aoww-script-ops", "tests::"))
            filters.setdefault("core_runtime", set()).update(("script::variables::", "script::condition_dispatch_tests::"))
            filters.setdefault("script_runtime", set()).add("script::")
            if path.endswith(("/scope.rs", "/targeted_invocation.rs", "/occupation_thresholds.rs")):
                filters.setdefault("content_contracts", set()).add("script_targeted_invocation_tests::")
                filters.setdefault("progression_contracts", set()).add("occupation_threshold_refresh_tests::")
                filters.setdefault("sim_contracts", set()).add("occupation_thresholds::")
            filters.setdefault("sim_contracts", set()).update(("script_arrays::", "script_effects::"))
        elif path in {"crates/script-ops/src/lib.rs", "crates/script-ops/src/flow.rs"}:
            if path.endswith("/flow.rs"):
                filters.setdefault("core_runtime", set()).add("script::condition_dispatch_tests::")
            modules.add(("aoww-script-ops", "tests::"))
            filters.setdefault("sim_contracts", set()).update(("script_arrays::", "script_effects::"))
        elif path == "crates/sim-economy/src/state_ticks.rs":
            modules.add(("aoww-sim-economy", ""))
            filters.setdefault("modifiers_contracts", set()).add("gap_modifier_tests::")
        elif path == "crates/core/tests/industry_runtime/sim/world_hourly_prep/tests.rs":
            filters.setdefault("industry_runtime", set()).add("world_hourly_prep::tests::")
        elif path in {"crates/sim-economy/src/supply/network.rs", "crates/sim-economy/src/supply/network_cache.rs",
                      "crates/sim-economy/src/supply/hourly.rs", "crates/sim-economy/src/supply/ground_refresh.rs"}:
            targets.update(("logistics_contracts", "maritime_contracts"))
            modules.add(("aoww-sim-economy", ""))
            filters.setdefault("cache_contracts", set()).update((
                "ground_work_reuse_tests::", "supply_cache_dependency_tests::",
                "supply_rail_cache_tests::", "supply_distribution_tests::",
                "supply_pure_work_tests::", "supply_repeated_work_tests::",
            ))
        elif path in {"crates/sim-economy/src/supply/sea_funding.rs",
                      "crates/sim-naval-air/src/sea_supply/funding.rs",
                      "crates/sim-naval-air/src/sea_supply/funding_unit_tests.rs"}:
            modules.add(("aoww-sim-economy", "sea_funding::"))
            modules.add(("aoww-sim-naval-air", "sea_supply::funding::"))
            filters.setdefault("cache_contracts", set()).add("sea_supply_fast_path_tests::")
            filters.setdefault("readiness_contracts", set()).add("sea_balance_memo_tests::")
        elif path == "src/runner.rs" or path.startswith("src/runner/"):
            modules.add(("aoww", "runner::"))
        elif path.startswith("tests/query_contracts/") and path.endswith(".rs"):
            query_contracts = True
        elif path == "src/entry_unit_tests.rs":
            modules.add(("aoww", "argument_tests"))
        elif path.startswith("crates/core/tests/") and path.endswith(".rs"):
            name = path.split("/")[3].removesuffix(".rs")
            # Native-only modules have no runnable synthetic filter. Check
            # their containing target and keep the native cases visibly ignored.
            if name == "inventory_contracts" or path == "crates/core/tests/catalog_runtime/cache_mode_tests.rs":
                targets.add(name)
            elif selector := contract_module(path, name):
                filters.setdefault(name, set()).add(selector)
            elif (ROOT / "crates/core/tests" / (name + ".rs")).is_file():
                targets.add(name)
            else:
                rust.append(path)
        elif path == "scripts/determinism_baseline.json":
            python.add("test_determinism_matrix")
        else:
            rust.append(path)
    if docs:
        yield [sys.executable, "scripts/check_doc_links.py"]
    if python:
        cmd = [sys.executable, "-m", "unittest", "discover", "-s", "scripts"]
        if "*" in python:
            yield cmd
        else:
            # -k alone imports unrelated test modules and their optional dependencies.
            for name in sorted(python):
                yield cmd + ["-p", name + ".py"]
    packages = impacted(rust)["packages"]
    base = ["cargo", "test", "--locked", "--profile", "iterate", "--no-default-features", "--jobs", "8"]
    for package in sorted({pkg for pkg, _ in modules}):
        selectors = sorted(key for pkg, key in modules if pkg == package)
        if package not in packages:
            cmd = base + ["-p", package, "--lib"]
            if package == "aoww":
                cmd += ["--features", "gui,accessibility"]
            yield cmd + ["--", "--test-threads=8", *([] if "" in selectors else selectors)]
    if query_contracts and "aoww" not in packages:
        yield base + ["-p", "aoww", "--test", "query_contracts", "--", "--test-threads=8"]
    if "aoww-core" not in packages:
        for name in sorted(filters.keys() - targets):
            yield base + ["-p", "aoww-core", "--features", "default,test-support", "--test", name,
                          "--", "--test-threads=8", *sorted(filters[name])]
    if targets and "aoww-core" not in packages:
        yield base + ["-p", "aoww-core", "--features", "default,test-support"] + [
            arg for name in sorted(targets) for arg in ("--test", name)] + ["--", "--test-threads=8"]
    if packages:
        cmd = base + ["--tests"] + [arg for pkg in packages for arg in ("-p", pkg)]
        features = ["aoww/gui", "aoww/accessibility"] if "aoww" in packages else []
        if "aoww-core" in packages:
            features.extend(["aoww-core/default", "aoww-core/test-support"])
        if features:
            cmd += ["--features", ",".join(features)]
        yield cmd + ["--", "--test-threads=8"]


def main(argv):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", default="HEAD")
    parser.add_argument("--dry-run", action="store_true")
    args = parser.parse_args(argv)
    plan = list(commands(changed_paths(ROOT, args.base)))
    if not plan:
        print("No affected tests selected.")
    for cmd in plan:
        print(subprocess.list2cmdline(cmd), flush=True)
        if args.dry_run:
            continue
        # Python entry-point tests launch tools that acquire their own lease.
        with heavy_lane(resource_directory(ROOT), 1800) if cmd[0] == "cargo" else nullcontext():
            if "--lib" in cmd or ("--test" in cmd and cmd[-1].endswith("::")):
                result = subprocess.run(cmd, cwd=ROOT, stdout=subprocess.PIPE, encoding="utf-8", errors="replace")
                print(result.stdout)
                selectors = cmd[cmd.index("--test-threads=8") + 1:]
                passed = [line for line in result.stdout.splitlines() if line.startswith("test ") and line.endswith(" ... ok")]
                if not result.returncode and any(not any(key in line for line in passed) for key in selectors):
                    print("One or more filters matched no passing tests", file=sys.stderr)
                    return 1
                code = result.returncode
            else:
                code = subprocess.run(cmd, cwd=ROOT).returncode
        if code:
            return code
    return 0
