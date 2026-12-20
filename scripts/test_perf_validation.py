"""Synthetic coverage of the performance validation tools; no Cargo/game/cache scans."""
import argparse
import contextlib
import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
import validation as v
import clean


def full_manifest(root):
    (root/'Cargo.toml').write_text('[package]\nname="aoww"\nversion="0.1.0"\n[features]\napp=[]\ngui=["app"]\nreal-data-tests=[]\n',encoding='utf-8')


def libtest_output(names=("slow", "fast"), ignored=("native-long",)):
    rows=[{"type":"suite","event":"started","test_count":len(names)+len(ignored)}]
    for index,name in enumerate(names):
        rows.extend([{"type":"test","event":"started","name":name},
                     {"type":"test","event":"ok","name":name,"exec_time":2.0/(index+1)}])
    rows.extend({"type":"test","event":"ignored","name":name} for name in ignored)
    rows.append({"type":"suite","event":"ok","passed":len(names),"failed":0,"ignored":len(ignored),"filtered_out":0,"exec_time":3.0})
    return "\n".join(map(json.dumps,rows))


class ExactTimingEvidence(unittest.TestCase):
    def test_complete_report_keeps_ignored_and_ranks_actual_timers(self):
        report=v.parse_libtest_json(libtest_output(),2,1)
        self.assertEqual([row["test"] for row in report["top50"]],["slow","fast"])
        self.assertEqual(report["counts"]["ignored"],1)
        self.assertEqual(report["tests"][-1]["result"],"ignored")

    def test_missing_timer_duplicate_completion_truncation_and_wrong_counts_fail(self):
        good=libtest_output()
        variants=[good.replace('"exec_time": 2.0','"other": 2.0'),
                  good+"\n"+json.dumps({"type":"test","event":"ok","name":"slow","exec_time":1}),
                  "\n".join(good.splitlines()[:-1]),good.replace('"passed": 2','"passed": 3'),
                  good.replace('"exec_time": 2.0','"exec_time": NaN')]
        for text in variants:
            with self.subTest(text=text[-100:]), self.assertRaises(ValueError):
                v.parse_libtest_json(text,2,1)
        with self.assertRaises(ValueError):v.parse_libtest_json(good,2,0)
        with self.assertRaises(ValueError):v.parse_libtest_json(good,1,1)

    def test_zero_tests_cannot_pass(self):
        with self.assertRaises(ValueError):v.parse_libtest_json(libtest_output((),()),0,0)

    def test_isolated_processes_merge_into_the_counts_of_one_run(self):
        shared=libtest_output(("fast",)).replace('"filtered_out": 0','"filtered_out": 1')
        alone=libtest_output(("slow",),()).replace('"filtered_out": 0','"filtered_out": 2')
        report=v.merged_suite_report(shared,[("slow",alone)],2,1)
        self.assertEqual({"passed":2,"failed":0,"ignored":1,"filtered_out":0},report["counts"])
        self.assertEqual(["fast","native-long","slow"],sorted(row["test"] for row in report["tests"]))
        self.assertEqual(["slow"],report["isolated"])
        with self.assertRaisesRegex(ValueError,"ran other tests"):
            v.merged_suite_report(shared,[("other",alone)],2,1)
        both=libtest_output().replace('"filtered_out": 0','"filtered_out": 1')
        with self.assertRaises(ValueError):
            v.merged_suite_report(both,[("slow",alone)],3,1)

    def test_runtime_bootstrap_and_verification_mode_participate_in_identity(self):
        args=argparse.Namespace(filter=[""],repeat=1,expected_passed=2,expected_ignored=1,timeout=10,
            data=None,fixture=[],test_threads=2,rayon_threads=1,data_scope="full",world_cache="on",json_times=True)
        receipt={"key":"build","identity":{"features":[]},"artifact":{"sha256":"binary"}}
        with patch.object(v,"source_manifest",return_value={"sha256":"source"}),patch.dict(os.environ,{},clear=True):
            first,_,runtime=v.execution_identity(Path.cwd(),receipt,args)
            self.assertEqual(runtime["RUSTC_BOOTSTRAP"],"1")
            self.assertNotIn("RUSTC_BOOTSTRAP",os.environ)
            os.environ["AOWW_VERIFY_DATA"]="1"
            second,_,_=v.execution_identity(Path.cwd(),receipt,args)
            self.assertNotEqual(first,second)


class CheckpointEvidence(unittest.TestCase):
    def output(self):
        return "\n".join(f"checkpoint threads={t} repeat=1 day={d} checksum={d:016x}" for t in (1,8) for d in (1,3))
    def test_exact_thread_and_day_matrix(self):
        self.assertEqual(len(v.parse_bench_checkpoints(self.output())),4)
    def test_missing_duplicate_malformed_and_mismatch_fail(self):
        good=self.output()
        for text in (good.rsplit("\n",1)[0],good+"\n"+good.splitlines()[0],
                     good.replace("day=3 checksum=0000000000000003","day=3 checksum=bad",1),
                     good.rsplit("checksum=",1)[0]+"0000000000000004"):
            with self.subTest(text=text),self.assertRaises(ValueError):v.parse_bench_checkpoints(text)


class DlcCacheReport(unittest.TestCase):
    def setUp(self):
        self.temp=tempfile.TemporaryDirectory();self.addCleanup(self.temp.cleanup)
        self.root=Path(self.temp.name);self.user=self.root/"local";self.home=self.root/"home"
        self.env={"LOCALAPPDATA":str(self.user)}
        self.shared=self.user/"AgeOfWorldWars/cache/dlc";self.shared.mkdir(parents=True)
        self.legacy=self.root/"target/asset-cache/dlc";self.legacy.mkdir(parents=True)
        self.fingerprint={k:"a"*64 for k in ("simulation_digest","cosmetic_digest","configuration_digest")}
    def cache(self,root,name):
        child=root/name;child.mkdir();(child/".aoww-mount.json").write_text(json.dumps(self.fingerprint));return child
    def report(self,**kwargs):
        return clean.dlc_cache_report(self.root,environ=self.env,home=self.home,platform="nt",**kwargs)
    def test_default_is_bounded_metadata_only_and_never_claims_liveness(self):
        self.cache(self.shared,"new");self.cache(self.legacy,"old")
        with patch.object(clean,"_measure",side_effect=AssertionError("default must not recursively scan")):
            report=self.report()
        entries=[entry for root in report["roots"] for entry in root["entries"]]
        self.assertEqual(len(entries),2)
        self.assertTrue(all(row["usage"]=="unknown" and not row["eligible"] for row in entries))
        self.assertTrue(all(row["bytes"] is None for row in entries))
    def test_explicit_selection_and_publish_lock_remain_manual_only(self):
        selected=self.cache(self.shared,"selected");other=self.cache(self.shared,"other")
        other.with_suffix(".publish-lock").write_text("busy")
        report=self.report(active=[selected])
        rows={Path(e["path"]).name:e for r in report["roots"] for e in r["entries"]}
        self.assertEqual(rows["selected"]["usage"],"selected")
        self.assertEqual(rows["other"]["usage"],"busy-or-publishing")
        self.assertFalse(rows["other"]["manual_review_candidate"])
    def test_apply_scratch_cannot_remove_shared_or_legacy_cache(self):
        shared=self.cache(self.shared,"keep");legacy=self.cache(self.legacy,"keep")
        clean.sweep(self.root,apply=True,days=0,include_expensive=True)
        self.assertTrue(shared.is_dir());self.assertTrue(legacy.is_dir())
    def test_missing_windows_localappdata_does_not_invent_a_default(self):
        paths=clean.dlc_cache_roots(self.root,{},self.home,"nt")
        self.assertEqual([kind for kind,_ in paths],["legacy-home","legacy-checkout"])
        report=clean.dlc_cache_report(self.root,environ={},home=self.home,platform="nt")
        self.assertIsNotNone(report["configuration_warning"])
    def test_override_and_unix_defaults_match_mount_contract(self):
        paths=clean.dlc_cache_roots(self.root,{"AOWW_CACHE_DIR":str(self.root/"override"),"XDG_CACHE_HOME":str(self.root/"xdg")},self.home,"posix")
        self.assertEqual(paths[0][1],self.root/"override")
        self.assertEqual(paths[1][1],self.root/"xdg/AgeOfWorldWars/dlc")


class FullOrchestration(unittest.TestCase):
    def exercise_full(self, tmp_relative=None, compile_input=None, tactics_fail=False):
        with tempfile.TemporaryDirectory() as temp:
            root=Path(temp);out=root/"target/validation/full"
            full_manifest(root)
            tmp=root/tmp_relative if tmp_relative else out/"tmp"
            args=argparse.Namespace(root=str(root),out=str(out),data=str(root/"game-data"),target_dir=str(root/"target/iterate"),
                resources=str(root/"resources"),profile="iterate",jobs=16,test_threads=8,rayon_threads=8,queue_timeout=1,timeout=1,
                expected_passed=2,expected_ignored=1,app_features="gui,real-data-tests",cli_features="app,real-data-tests",cores="all",
                tmp_dir=str(tmp) if tmp_relative else None)
            if compile_input is not None: args.compile_input=compile_input
            expected_compile_inputs=[] if compile_input is None else compile_input
            calls=[];build_compile_inputs=[];preflight_calls=[]
            def preflight(root, package, requested, kind, out, timeout):
                preflight_calls.append((package, kind, requested))
                expected = sorted(requested.split(",")) if requested else []
                v.write_json(Path(out)/"feature-preflight-receipt.json", {"state":"PASS", "expected_features":expected})
                return expected
            def build(options):
                self.assertNotIn("RUSTC_BOOTSTRAP",os.environ)
                # Suites and builds run in fast mounting mode; only the data-verify process verifies.
                self.assertNotIn("AOWW_VERIFY_DATA",os.environ)
                self.assertEqual(os.environ["TMP"],str(tmp));self.assertEqual(os.environ["TEMP"],str(tmp))
                calls.append(options.package+":"+options.kind)
                build_compile_inputs.append(list(options.compile_input))
                self.assertEqual(options.compile_input,expected_compile_inputs)
                expected_features = {("aoww-air-combat", "test"): "", ("aoww-tactics", "test"): "real-data-tests",
                    ("aoww-core", "test"): "default,real-data-tests,test-support", ("aoww", "test"): args.app_features,
                    ("aoww", "bin"): args.cli_features}
                self.assertEqual(options.features, expected_features[(options.package, options.kind)])
                self.assertIsNone(options.data, "native data belongs to runtime evidence, not compilation")
                v.write_json(Path(options.out)/"build-receipt.json",{"state":"PASS","reused":True,"artifact":{"path":"cached.exe","sha256":"binary"}})
            def tests(options):
                self.assertTrue(options.json_times);self.assertFalse(options.include_ignored);self.assertEqual(options.filter,[""])
                self.assertNotIn("RUSTC_BOOTSTRAP",os.environ)
                suite = Path(options.out).name
                is_tactics = suite == "tactics-suite"
                if suite == "air-combat-suite":
                    names, ignored, build_name = tuple(f"air-combat-{i}" for i in range(36)), (), "air-combat-build"
                    self.assertIsNone(options.data, "moved pure leaf must not acquire native data requirements")
                elif is_tactics:
                    names, ignored, build_name = tuple(f"tactic-{i}" for i in range(v.TACTICS_SUITE_COUNTS[0])), (), "tactics-build"
                    self.assertEqual(options.data, str(root / "game-data"))
                else:
                    self.assertEqual(suite, "core-suite", "unexpected full suite must not borrow Core's mock inventory")
                    names, ignored, build_name = ("slow", "fast"), ("native-long",), "core-build"
                    self.assertEqual(options.data, str(root / "game-data"))
                self.assertEqual(Path(options.receipt), out / build_name / "build-receipt.json")
                self.assertTrue(options.allow_all)
                self.assertEqual(options.data_scope, "full")
                self.assertEqual((options.expected_passed, options.expected_ignored), (len(names), len(ignored)))
                calls.append(Path(options.out).name)
                if is_tactics and tactics_fail:
                    raise ValueError("tactics fixture failure")
                timing = v.parse_libtest_json(libtest_output(names, ignored), len(names), len(ignored))
                v.write_json(Path(options.out)/"test-receipt.json", {"state":"PASS", "samples":[{"test_times":timing}],
                    "test_selection":{"per_filter":{"":{"matches":sorted((*names, *ignored)),"ignored":sorted(ignored)}}}})
            verify_commands=[]
            def measure(command,cwd,folder,name,**kwargs):
                self.assertEqual(kwargs["env"]["TMP"],str(tmp));self.assertEqual(kwargs["env"]["TEMP"],str(tmp))
                self.assertNotIn("AOWW_VERIFY_DATA",kwargs["env"])
                if name=="data-verify": verify_commands.append(list(command))
                folder=Path(folder);folder.mkdir(parents=True,exist_ok=True)
                (folder/(name+".stdout.log")).write_text(CheckpointEvidence().output() if name=="bench" else
                    "test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s\n" * command.count("--test") if name=="core-extracted" else "")
                (folder/(name+".stderr.log")).write_text("Ran 7 tests in 0.01s\nOK (skipped=1)\n" if name=="python-tests" else "")
                if name == "core-extracted":
                    (folder/(name+".stderr.log")).write_text(
                        "".join(f"     Running tests/{target}.rs (binary)\n" for target in v.CORE_EXTRACTED), encoding="utf-8")
                return {"state":"PASS","exit_code":0,"duration_seconds":0.01}
            with patch.object(v,"heavy_lane",return_value=contextlib.nullcontext(None)) as lane, \
                 patch.object(v,"source_manifest",return_value={"sha256":"source"}),patch.object(v,"manifest",return_value={"sha256":"data"}), \
                 patch.object(v,"build",side_effect=build),patch.object(v,"run_tests",side_effect=tests), \
                 patch.object(v,"preflight_features",side_effect=preflight), \
                 patch.object(v,"measured",side_effect=measure),patch.object(v,"current_build",return_value=({},{})), \
                 patch.object(v,"valid_receipt",return_value=True),patch.dict(os.environ,{"RUSTC_BOOTSTRAP":"old","AOWW_VERIFY_DATA":"0","TMP":"ambient-tmp","TEMP":"ambient-temp"}):
                if tactics_fail:
                    with self.assertRaisesRegex(ValueError, "tactics fixture failure"):
                        v.run_full(args)
                else:
                    self.assertEqual(v.run_full(args),0)
                lane.assert_called_once()
                self.assertEqual(os.environ["RUSTC_BOOTSTRAP"],"old");self.assertEqual(os.environ["AOWW_VERIFY_DATA"],"0")
                self.assertEqual(os.environ["TMP"],"ambient-tmp");self.assertEqual(os.environ["TEMP"],"ambient-temp")
            report=json.loads((out/"full-summary.json").read_text())
            self.assertEqual(preflight_calls, [("aoww-air-combat","test",""), ("aoww-tactics","test","real-data-tests"),
                ("aoww-core","test","default,real-data-tests,test-support"), ("aoww","test",args.app_features), ("aoww","bin",args.cli_features)])
            self.assertEqual([row["context"] for row in report["feature_preflight"]], ["air-combat","tactics","core","app","cli"])
            self.assertTrue(all(row["state"] == "PASS" for row in report["feature_preflight"]))
            self.assertFalse(any("preflight" in name for name in report["planned_stages"]))
            if tactics_fail:
                self.assertEqual(report["state"], "FAIL")
                self.assertEqual(calls, ["aoww:bin", "aoww-air-combat:test", "air-combat-suite", "aoww-tactics:test", "tactics-suite"])
                self.assertEqual(build_compile_inputs, [expected_compile_inputs] * 3)
                air = json.loads((out / "air-combat-test-times.json").read_text())
                self.assertEqual(air["counts"], {"passed": 36, "failed": 0, "ignored": 0, "filtered_out": 0})
                self.assertEqual(report["stages"][2]["state"], "PASS")
                self.assertEqual(report["stages"][-1]["name"], "tactics-suite")
                self.assertIn("core-build", report["not_run_stages"])
                self.assertIn("cli-build", report["not_run_stages"])
                return
            self.assertEqual(report["state"],"PASS")
            self.assertEqual(report["temporary_directory"],str(tmp))
            self.assertEqual(calls,["aoww:bin","aoww-air-combat:test","air-combat-suite","aoww-tactics:test","tactics-suite","aoww-core:test","core-suite","aoww:test","aoww:bin"])
            self.assertEqual(build_compile_inputs,[expected_compile_inputs]*6)
            self.assertEqual([row["name"] for row in report["stages"][:7]],
                ["data-verify", "air-combat-build", "air-combat-suite", "tactics-build", "tactics-suite", "core-build", "core-suite"])
            verify = json.loads((out / "data-verify" / "data-verify-receipt.json").read_text())
            self.assertTrue(verify["verify_data"])
            self.assertEqual(verify["process"]["state"], "PASS")
            self.assertEqual(verify_commands, [["cached.exe", "defines", "--game", str((root / "game-data").resolve()), "--verify-data"]])
            air = json.loads((out / "air-combat-test-times.json").read_text())
            self.assertEqual(air["counts"], {"passed": 36, "failed": 0, "ignored": 0, "filtered_out": 0})
            self.assertEqual(len({row["test"] for row in air["tests"]}), 36)
            self.assertEqual(report["stages"][2]["counts"], air["counts"])
            self.assertEqual(report["not_run_stages"], [])
            self.assertEqual(report["planned_stages"], [row["name"] for row in report["stages"]])
            self.assertTrue((out/"tactics-test-times.json").is_file())
            self.assertEqual(len(next(r for r in report["stages"] if r["name"]=="bench")["checkpoints"]),4)

    def test_reuses_lane_receipts_runtime_only_bootstrap_and_releases_env(self):
        self.exercise_full()

    def test_tactics_failure_stops_before_core_and_cli(self):
        self.exercise_full(tactics_fail=True)

    def test_explicit_batch_tmp_reaches_children_and_is_restored(self):
        self.exercise_full("target/validation/batch/tmp")

    def test_explicit_compile_inputs_reach_all_five_full_build_calls(self):
        # These are outside exercise_full's synthetic checkout, like a native
        # tool metadata sidecar. Exercise real run_full, only replacing workers.
        with tempfile.TemporaryDirectory() as temp:
            native=Path(temp)/"native-inputs";native.mkdir()
            compiler=Path(temp)/"compiler-inputs";compiler.mkdir()
            (native/"cmake.json").write_text('{"tool":"cmake","sha256":"pinned"}')
            (compiler/"flags.json").write_text('{"_CL_":"/Z7"}')
            parser=argparse.ArgumentParser();v.add_full_arguments(parser)
            required=["--out","unused-full","--data","unused-data","--target-dir","unused-target","--expected-passed","2","--expected-ignored","1"]
            self.assertEqual(parser.parse_args(required).compile_input,[])
            args=parser.parse_args(required+["--compile-input",str(native),"--compile-input",str(compiler)])
            self.assertEqual(args.compile_input,[str(native),str(compiler)])
            self.exercise_full(compile_input=args.compile_input)

    def test_explicit_tmp_outside_target_is_refused_before_work(self):
        with tempfile.TemporaryDirectory() as temp:
            root=Path(temp)
            full_manifest(root)
            parser=argparse.ArgumentParser();v.add_full_arguments(parser)
            args=parser.parse_args(["--root",str(root),"--out",str(root/"target/validation/full"),
                "--target-dir",str(root/"target"),"--data",str(root/"game-data"),
                "--expected-passed","2","--expected-ignored","1","--tmp-dir",str(root/"elsewhere")])
            with patch.object(v,"heavy_lane",side_effect=AssertionError("must reject before scheduling")), \
                 self.assertRaisesRegex(ValueError,"inside this checkout's target"):
                v.run_full(args)


if __name__=="__main__":unittest.main()
