import importlib.util
import os
import subprocess
import tempfile
import threading
import tomllib
import unittest
from pathlib import Path
from unittest.mock import patch

import local_ci

ROOT = Path(__file__).resolve().parents[1]
PR = local_ci.make_context("pull_request", "base000", "head111", "refs/pull/0/merge")
PUSH = local_ci.make_context("push", "head111", "head111", "refs/heads/master")
SAME_REPO = ("github.event_name != 'workflow_dispatch' && (github.event_name != 'pull_request' || "
             "github.event.pull_request.head.repo.full_name == github.repository)")
# Reading the workflow needs PyYAML (scripts/requirements-dev.txt); CI always installs it.
NEEDS_YAML = unittest.skipUnless(importlib.util.find_spec("yaml"), "PyYAML is not installed")


class CargoJobsTests(unittest.TestCase):
    def test_the_requested_job_count_replaces_ci_ymls_four(self):
        script = "cargo test --jobs 4 -- --test-threads=12\ncargo check --jobs 40"
        with patch.dict(os.environ, {local_ci.CARGO_JOBS_ENV: "12"}):
            self.assertEqual(local_ci.with_cargo_jobs(script), "cargo test --jobs 12 -- --test-threads=12\ncargo check --jobs 40")
        with patch.dict(os.environ, {local_ci.CARGO_JOBS_ENV: ""}):
            self.assertEqual(local_ci.with_cargo_jobs(script), script)
        with patch.dict(os.environ, {local_ci.CARGO_JOBS_ENV: "0"}):
            self.assertEqual(local_ci.with_cargo_jobs(script), script)


class ExpressionTests(unittest.TestCase):
    def test_job_conditions_from_ci_yml(self):
        self.assertTrue(local_ci.should_run(SAME_REPO, PR, True))
        self.assertTrue(local_ci.should_run(SAME_REPO, PUSH, True))
        self.assertTrue(local_ci.should_run("github.event_name == 'push'", PUSH, True))
        self.assertFalse(local_ci.should_run("github.event_name == 'push'", PR, True))
        dispatch = "github.event_name == 'workflow_dispatch' && inputs.final_accept == true"
        self.assertFalse(local_ci.should_run(dispatch, PR, True))
        self.assertFalse(local_ci.should_run(dispatch, PUSH, True))

    def test_status_functions_and_implicit_success(self):
        self.assertFalse(local_ci.should_run("github.event_name == 'pull_request'", PR, False))
        self.assertTrue(local_ci.should_run("always()", PR, False))
        self.assertTrue(local_ci.should_run("failure()", PR, False))
        self.assertFalse(local_ci.should_run("failure()", PR, True))
        self.assertFalse(local_ci.should_run(None, PR, False))
        self.assertTrue(local_ci.should_run("${{ success() }}", PR, True))
        self.assertTrue(local_ci.should_run(True, PR, True))

    def test_strings_compare_without_case_and_values_coerce(self):
        self.assertTrue(local_ci.evaluate("github.event_name == 'PULL_REQUEST'", PR))
        self.assertTrue(local_ci.evaluate("!(1 == 2) && 'it''s' == 'IT''S'", PR))
        self.assertTrue(local_ci.evaluate("true == 1", PR))
        self.assertEqual(local_ci.evaluate("'' || 'fallback'", PR), "fallback")

    def test_missing_values_read_as_empty_only_where_github_does(self):
        self.assertEqual(local_ci.substitute("x${{ github.event.pull_request.base.sha }}y", PUSH), "xy")
        self.assertEqual(local_ci.substitute("${{ github.event.pull_request.base.sha }}..${{ "
                                             "github.event.pull_request.head.sha }}", PR), "base000..head111")
        self.assertIsNone(local_ci.evaluate("steps.deps.outputs.run", PR))
        for unknown in ("secrets.TOKEN", "github.actor", "matrix.os"):
            with self.subTest(unknown), self.assertRaises(local_ci.WorkflowError):
                local_ci.evaluate(unknown, PR)
        with self.assertRaises(local_ci.WorkflowError):
            local_ci.evaluate("hashFiles('x')", PR)
        with self.assertRaises(local_ci.WorkflowError):
            local_ci.evaluate("a ==", PR)


@NEEDS_YAML
class WorkflowTests(unittest.TestCase):
    def test_ci_yml_loads_and_every_job_uses_the_pinned_toolchain(self):
        _env, jobs = local_ci.load_workflow(ROOT / local_ci.WORKFLOW)
        channel = tomllib.loads((ROOT / "rust-toolchain.toml").read_text(encoding="utf-8"))["toolchain"]["channel"]
        self.assertIn("lint", [job.job_id for job in jobs])
        for job in jobs:
            setups = [s for s in job.steps if s.kind == "setup"]
            self.assertEqual([s.inputs["toolchain"] for s in setups], [channel], job.job_id)
            self.assertEqual(job.steps[0].kind, "checkout", job.job_id)

    def test_blocking_jobs_run_for_both_events(self):
        _env, jobs = local_ci.load_workflow(ROOT / local_ci.WORKFLOW)
        # The real-data tests run on a push only.
        for context, left in ((PR, {"real-data-tests"}), (PUSH, set())):
            selected = local_ci.select_jobs(jobs, context, [], [])
            skipped = {item.job.job_id for item in selected if item.skip}
            self.assertEqual(skipped, {"coverage", "final-accept"} | left)
        only = local_ci.select_jobs(jobs, PUSH, ["coverage"], [])
        self.assertEqual([(item.job.job_id, item.skip) for item in only], [("coverage", "")])
        left_out = local_ci.select_jobs(jobs, PR, [], ["real-data-determinism"])
        self.assertIn(("real-data-determinism", "--skip"), [(item.job.job_id, item.skip) for item in left_out])
        with self.assertRaises(local_ci.WorkflowError):
            local_ci.select_jobs(jobs, PR, ["no-such-job"], [])

    def test_unsupported_workflow_features_stop_the_run(self):
        cases = (
            "jobs:\n  a:\n    runs-on: x\n    steps:\n      - uses: actions/cache@v4\n",
            "jobs:\n  a:\n    runs-on: x\n    needs: b\n    steps: []\n",
            "jobs:\n  a:\n    runs-on: x\n    steps:\n      - run: echo\n        shell: bash\n",
            "jobs:\n  a:\n    runs-on: x\n    steps:\n      - run: echo\n        working-directory: sub\n",
        )
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "ci.yml"
            for text in cases:
                path.write_text("defaults:\n  run:\n    shell: pwsh\n" + text, encoding="utf-8")
                with self.subTest(text), self.assertRaises(local_ci.WorkflowError):
                    local_ci.load_workflow(path)


WORKFLOW = """\
defaults:
  run:
    shell: pwsh
env:
  WIDE: "1"
jobs:
  build:
    runs-on: x
    env:
      BASE: ${{ github.event.pull_request.base.sha }}
    steps:
      - uses: actions/checkout@v5
      - id: deps
        run: write-output
      - name: Uses output
        if: steps.deps.outputs.run == 'true'
        run: needs-output
      - name: Breaks
        run: fail
      - name: After failure
        run: never
      - name: Cleanup
        if: always()
        run: cleanup
      - uses: actions/upload-artifact@v4
        if: always()
"""


@NEEDS_YAML
class RunJobTests(unittest.TestCase):
    def test_steps_follow_outputs_conditions_and_failures(self):
        with tempfile.TemporaryDirectory() as tmp:
            work = Path(tmp)
            (work / "ci.yml").write_text(WORKFLOW, encoding="utf-8")
            workflow_env, jobs = local_ci.load_workflow(work / "ci.yml")
            machine = local_ci.Machine(work, work / "checkout", work / "venv", "pwsh", "head111", work)
            seen: list[tuple[str, str, str]] = []

            def fake_script(_machine, script, env, _temp, _log):
                seen.append((script, env["WIDE"], env["BASE"]))
                if script == "write-output":
                    Path(env["GITHUB_OUTPUT"]).write_text("run=true\n", encoding="utf-8")
                return 3 if script == "fail" else 0

            with patch.object(local_ci, "run_script", fake_script), \
                    patch.object(local_ci, "reset_checkout") as reset, \
                    patch("sys.stdout"):
                result = local_ci.run_job(machine, workflow_env, jobs[0], dict(PR, steps={}))
            reset.assert_called_once_with(machine.checkout, "head111")
            self.assertEqual([s for s, _w, _b in seen], ["write-output", "needs-output", "fail", "cleanup"])
            self.assertEqual({(w, b) for _s, w, b in seen}, {("1", "base000")})
            self.assertEqual((result.status, result.note), ("FAIL", "Breaks"))
            log = (work / "build.log").read_text(encoding="utf-8")
            self.assertIn("After failure (skipped)", log)
            self.assertIn("skipped locally: uploads an artifact", log)


class ClaimTargetTests(unittest.TestCase):
    def test_sources_are_touched_only_when_the_target_last_served_another_clone(self):
        with tempfile.TemporaryDirectory() as temporary:
            base = Path(temporary)
            clone, other, target = base / "checkout", base / "checkout-lint", base / "target"
            for folder in (clone, other):
                folder.mkdir()
                (folder / "lib.rs").write_text("", encoding="utf-8")
                os.utime(folder / "lib.rs", (1, 1))
                subprocess.run(["git", "init", "-q"], cwd=folder, check=True)
                subprocess.run(["git", "add", "lib.rs"], cwd=folder, check=True)
            self.assertFalse(local_ci.claim_target(clone, target), "nothing is built yet")
            (target / "iterate").mkdir()
            self.assertFalse(local_ci.claim_target(clone, target))
            self.assertEqual((clone / "lib.rs").stat().st_mtime, 1)
            self.assertTrue(local_ci.claim_target(other, target))
            self.assertGreater((other / "lib.rs").stat().st_mtime, 1)
            self.assertFalse(local_ci.claim_target(other, target))


class OutputFileTests(unittest.TestCase):
    def test_output_files_with_multiline_values(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "out"
            path.write_text("\ufeffrun=true\nnotes<<EOF\na=b\nc\nEOF\nlast=1\n", encoding="utf-8")
            self.assertEqual(local_ci._read_kv(path), {"run": "true", "notes": "a=b\nc", "last": "1"})


class CheckoutTests(unittest.TestCase):
    def test_reused_clone_follows_the_folder_being_run(self):
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
            work = Path(tmp) / "work"
            work.mkdir()
            first, second = Path(tmp) / "first", Path(tmp) / "second"
            first.mkdir()
            local_ci.git("init", "--quiet", cwd=first)
            local_ci.git("-c", "user.name=t", "-c", "user.email=t@t", "commit", "--quiet", "--allow-empty", "-m", "a",
                         cwd=first)
            head = local_ci.git("rev-parse", "HEAD", cwd=first)
            checkout = local_ci.prepare_checkout(work, first, head)
            local_ci.git("clone", "--quiet", str(first), str(second))
            local_ci.prepare_checkout(work, second, head)
            self.assertEqual(Path(local_ci.git("remote", "get-url", "origin", cwd=checkout)), second)

            (checkout / ".git" / local_ci.CHECKOUT_MARKER).unlink()
            with self.assertRaises(local_ci.WorkflowError):
                local_ci.prepare_checkout(work, second, head)
            (work / "cargo-home").mkdir()  # a work folder from before the marker
            local_ci.prepare_checkout(work, second, head)


class FakeReporter:
    def __init__(self):
        self.posts = []

    def post(self, context, state, description):
        self.posts.append((context, state, description))


def _job(job_id):
    return local_ci.Job(job_id, None, {}, [], False)


class ReportTests(unittest.TestCase):
    def test_repository_from_remote_urls(self):
        for url in ("https://github.com/example/strategy.git", "git@github.com:example/strategy.git",
                    "https://github.com/example/strategy\n", "ssh://git@github.com/example/strategy"):
            self.assertEqual(local_ci.github_repository(url), "example/strategy", url)
        self.assertIsNone(local_ci.github_repository("https://gitlab.com/a/b.git"))
        self.assertIsNone(local_ci.github_repository(""))

    def test_post_sends_only_state_context_and_short_description(self):
        reporter = local_ci.Reporter("gh", "o/r", "abc123")
        with patch.object(local_ci.subprocess, "run") as run:
            run.return_value = local_ci.subprocess.CompletedProcess([], 0, "", "")
            reporter.post("local-ci/lint", "success", "x" * 200)
        command = run.call_args.args[0]
        self.assertEqual(command[:5], ["gh", "api", "--method", "POST", "repos/o/r/statuses/abc123"])
        self.assertEqual(command[5:], ["-f", "state=success", "-f", "context=local-ci/lint", "-f", "description=" + "x" * 140])

    def test_first_failed_post_stops_reporting(self):
        reporter = local_ci.Reporter("gh", "o/r", "abc123")
        with patch.object(local_ci.subprocess, "run") as run, patch("sys.stdout"):
            run.return_value = local_ci.subprocess.CompletedProcess([], 1, "", "HTTP 422: No commit found for SHA")
            reporter.post("local-ci", "pending", "a")
            reporter.post("local-ci", "success", "b")
        self.assertEqual(run.call_count, 1)
        self.assertFalse(reporter.enabled)

    def run_selected(self, outcomes, overall, interrupt_at=None, reporter=None):
        selected = [local_ci.Selected(_job("lint")), local_ci.Selected(_job("coverage"), "non-blocking"),
                    local_ci.Selected(_job("test-core"))]
        reporter = reporter or FakeReporter()

        def fake_job(_machine, _env, job, _context):
            if job.job_id == interrupt_at:
                raise KeyboardInterrupt
            return local_ci.JobResult(job.job_id, outcomes[job.job_id], "Strict Clippy" if outcomes[job.job_id] == "FAIL" else "", 90.0)

        with patch.object(local_ci, "run_job", fake_job):
            results = local_ci.run_selected(None, {}, selected, PR, reporter, overall)
        return results, reporter.posts

    def test_each_job_and_the_whole_run_are_reported(self):
        results, posts = self.run_selected({"lint": "FAIL", "test-core": "PASS"}, overall=True)
        self.assertEqual([r.status for r in results], ["FAIL", "SKIP", "PASS"])
        finals = [p for p in posts if p[1] != "pending"]
        self.assertEqual(finals, [
            ("local-ci/lint", "failure", "failed in 1.5 min on this computer: Strict Clippy"),
            ("local-ci/test-core", "success", "passed in 1.5 min on this computer"),
            ("local-ci", "failure", "failed: lint"),
        ])
        self.assertNotIn("local-ci/coverage", {p[0] for p in posts})
        self.assertEqual(posts[:3], [("local-ci/lint", "pending", "waiting to run on this computer"),
                                     ("local-ci/test-core", "pending", "waiting to run on this computer"),
                                     ("local-ci", "pending", "2 jobs to run on this computer")])

    def test_parallel_jobs_overlap_and_keep_workflow_order(self):
        selected = [local_ci.Selected(_job("lint")), local_ci.Selected(_job("coverage"), "non-blocking"),
                    local_ci.Selected(_job("test-core"))]
        both = threading.Barrier(2, timeout=30)  # breaks unless the two jobs run at the same time
        used = {}

        def fake_job(machine, _env, job, context):
            used[job.job_id] = machine
            context["steps"]["mine"] = job.job_id
            both.wait()
            self.assertEqual(context["steps"], {"mine": job.job_id})
            return local_ci.JobResult(job.job_id, "PASS")

        reporter = FakeReporter()
        with patch.object(local_ci, "run_job", fake_job):
            results = local_ci.run_selected("shared", {}, selected, PR, reporter, True, 2, {"lint": "own"})
        self.assertEqual([(r.job_id, r.status) for r in results],
                         [("lint", "PASS"), ("coverage", "SKIP"), ("test-core", "PASS")])
        self.assertEqual(used, {"lint": "own", "test-core": "shared"})
        self.assertEqual(reporter.posts[-1], ("local-ci", "success", "2 jobs passed on this computer"))

    def test_partial_run_never_posts_the_overall_status(self):
        _results, posts = self.run_selected({"lint": "PASS", "test-core": "PASS"}, overall=False)
        self.assertNotIn("local-ci", {p[0] for p in posts})

    def test_interrupt_marks_unfinished_jobs_as_errors(self):
        reporter = FakeReporter()
        with self.assertRaises(KeyboardInterrupt):
            self.run_selected({"lint": "PASS", "test-core": "PASS"}, overall=True, interrupt_at="test-core",
                              reporter=reporter)
        self.assertEqual([p for p in reporter.posts if p[1] in ("success", "error")], [
            ("local-ci/lint", "success", "passed in 1.5 min on this computer"),
            ("local-ci/test-core", "error", "interrupted before it finished"),
            ("local-ci", "error", "interrupted before every job finished"),
        ])


if __name__ == "__main__":
    unittest.main()
