#!/usr/bin/env python3
"""Final acceptance for an agreed candidate completion build (Windows).

Runs the full real-data workspace tests (with slow-tests), the release CLI
smokes, the 100/1100-day historical runs, save round trip and truncation, thread
determinism and the CLI line shell. Results go to
target/verification/<run>/summary.json; desktop interaction stays NOT_RUN.

Usage:
  python scripts/aoww.py accept            run (queued through validation.py exec)
  python scripts/aoww.py accept --dry-run  print the plan only

AOWW_DATA_DIR selects the installed data (default: <repo>/game-data).
AOWW_CHECK_TIMEOUT caps each long step in seconds (default 5400). The real-data test
build is its own step, so a cold build (22 min on 2026-11-28) no longer uses up the
test run's limit. AOWW_TEST_TIMEOUT caps the full real-data test step alone (default
10800): on 2026-12-03 the App suite took 769 s and the Core suite with slow-tests
7288 s, so 5400 s cut it off.
AOWW_TEST_THREADS sets libtest threads for the real-data tests (default 12 of the
24-thread development machine; each real-data world takes about 0.5-1.5 GB).
"""
import datetime
import json
import os
import re
import subprocess
import sys
import time
from pathlib import Path

from isolated_tests import CORE_ISOLATED_TESTS
from validation_parse import parse_test_results

ROOT = Path(__file__).resolve().parents[1]


def default_cargo_jobs():
    return min(24, max(1, os.cpu_count() or 8))


def _configured_cargo_jobs():
    raw = os.environ.get("CARGO_BUILD_JOBS", "")
    return int(raw) if raw.isdigit() and int(raw) >= 1 else default_cargo_jobs()


# Make the targets gated by test-support explicit in the workspace run,
# including the tests extracted from the Core library.
TEST_FEATURES = "gui,accessibility,real-data-tests,slow-tests,aoww-core/default,aoww-core/test-support"

PLAN = {
    "mode": "final-accept",
    "state": "PLAN_ONLY",
    "cargo_jobs": _configured_cargo_jobs(),
    "profile": "release",
    "features": TEST_FEATURES,
    "steps": ["clippy safety", "real-data test build", "isolated long core tests (own processes)", "full real-data workspace tests", "CLI smoke and T13 routes", "100/1100-day historical runs", "Chaos day 12 save and day 13 continuation", "save/load and thread consistency"],
    "not_run": ["all planned steps", "native desktop interaction", "external frozen-save fixtures", "old/new simulation comparison"],
}
NOT_RUN = ["native desktop interaction", "external frozen-save fixtures", "old/new simulation comparison"]
# Each runs in its own process from the start while the workspace run skips it.
ISOLATED_TESTS = CORE_ISOLATED_TESTS
CORE_TEST_TARGET = "core_runtime"


def test_executable(build_log, target):
    """The integration test executable of `target` from `cargo test --no-run --message-format=json`."""
    for line in Path(build_log).read_text(errors="replace").splitlines():
        if not line.startswith("{"):
            continue
        try:
            message = json.loads(line)
        except ValueError:
            continue
        built = message.get("target") or {}
        if (message.get("reason") == "compiler-artifact" and (message.get("profile") or {}).get("test")
                and built.get("name") == target and built.get("kind") == ["test"] and message.get("executable")):
            return message["executable"]
    return None


class Failed(Exception):
    pass


def same_path(text):
    """The CLI prints the canonical Windows form (a leading `\\\\?\\` and backslashes); compare normalised paths."""
    return text.removeprefix("\\\\?\\").replace("\\", "/").rstrip("/").casefold()


def git(*args):
    return subprocess.run(["git", *args], cwd=ROOT, capture_output=True, text=True).stdout.strip()


def fingerprint():
    sys.path.insert(0, str(ROOT / "scripts"))
    import validation

    return validation.source_manifest(ROOT)["sha256"]


def tool_version(*command):
    try:
        return subprocess.run(command, capture_output=True, text=True).stdout.strip()
    except OSError as error:
        return str(error)


class Run:
    def __init__(self, data, limit):
        self.data = data
        self.limit = limit
        self.test_limit = limit
        self.test_threads = 12
        stamp = datetime.datetime.now().strftime("%Y%m%d-%H%M%S-%f")
        self.report = ROOT / "target" / "verification" / f"{stamp}-final-accept"
        self.report.mkdir(parents=True)
        self.summary = self.report / "summary.txt"
        self.steps = []
        # Failures of steps run with keep_going: recorded now, reported as the final failure.
        self.deferred = []

    def log(self, text):
        print(text, flush=True)
        with self.summary.open("a", encoding="utf-8") as f:
            f.write(text + "\n")

    def record(self, name, state, code, seconds, command, logfile, *, summarize=True):
        item = dict(Name=name, State=state, ExitCode=code, DurationSeconds=float(seconds), Command=command, Log=str(logfile))
        # A later assertion can inspect the same log. Attribute its counts
        # only to the command that ran the harness.
        if summarize and "tests" in name and Path(logfile).is_file():
            output = Path(logfile).read_text(errors="replace")
            result = re.compile(
                r"^test result: (?:ok|FAILED)\.\s+(\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured; (\d+) filtered out",
                re.MULTILINE,
            )
            results, incomplete = parse_test_results(output)
            matches = [m.groups() for line in results if (m := result.match(line))]
            if incomplete or len(matches) != len(results):
                item["TestSummaryIncomplete"] = True
            if matches:
                # Cargo writes one result per binary, including doc tests and failed suites.
                fields = ("Passed", "Failed", "Ignored", "Measured", "Filtered")
                item["TestSummary"] = {key: sum(int(row[i]) for row in matches) for i, key in enumerate(fields)}
        self.steps.append(item)

    def step(self, name, logname, expected, seconds, command, keep_going=False):
        logfile = self.report / logname
        started = time.monotonic()
        with logfile.open("w", encoding="utf-8", errors="replace") as out:
            try:
                code = subprocess.run(command, cwd=ROOT, stdout=out, stderr=subprocess.STDOUT, timeout=seconds).returncode
            except subprocess.TimeoutExpired:
                code = 124
        elapsed = round(time.monotonic() - started)
        shown = " ".join(str(c) for c in command)
        if code == expected:
            self.record(name, "PASS", code, elapsed, shown, logfile)
            self.log(f"PASS  {name} ({elapsed}s)  {logfile}")
        else:
            self.record(name, "FAIL", code, elapsed, shown, logfile)
            if keep_going:
                # The remaining steps still produce evidence (1100-day run, save round trips, ...);
                # the run ends FAIL at the end of accept().
                message = f"{name} (exit {code}, expected {expected}); see {logfile}"
                self.log(f"FAIL  {message} (continuing so the remaining steps report)")
                self.deferred.append(message)
            else:
                self.fail(f"{name} (exit {code}, expected {expected}); see {logfile}")

    def start(self, name, logname, command, seconds):
        """Starts a step in the background; `finish` waits for it and records it like a keep_going step."""
        logfile = self.report / logname
        out = logfile.open("w", encoding="utf-8", errors="replace")
        process = subprocess.Popen(command, cwd=ROOT, stdout=out, stderr=subprocess.STDOUT)
        return dict(name=name, logfile=logfile, out=out, process=process, command=command,
                    started=time.monotonic(), deadline=time.monotonic() + seconds)

    def finish(self, handle):
        """Waits for a started single-test step. It passes only with exit 0 and exactly one test passed,
        so a name that matches nothing (0 tests, exit 0) cannot pass silently."""
        try:
            code = handle["process"].wait(timeout=max(1.0, handle["deadline"] - time.monotonic()))
        except subprocess.TimeoutExpired:
            handle["process"].kill()
            handle["process"].wait()
            code = 124
        handle["out"].close()
        elapsed = round(time.monotonic() - handle["started"])
        name, logfile = handle["name"], handle["logfile"]
        shown = " ".join(str(c) for c in handle["command"])
        results, incomplete = parse_test_results(logfile.read_text(errors="replace"))
        ran_one = (not incomplete and len(results) == 1
                   and re.match(r"test result: ok\.\s+1 passed; 0 failed; 0 ignored; 0 measured;", results[0]) is not None)
        if code == 0 and ran_one:
            self.record(name, "PASS", code, elapsed, shown, logfile)
            self.log(f"PASS  {name} ({elapsed}s)  {logfile}")
        else:
            reason = f"exit {code}" if code else "did not run exactly one test"
            self.record(name, "FAIL", code if code else 1, elapsed, shown, logfile)
            message = f"{name} ({reason}); see {logfile}"
            self.log(f"FAIL  {message} (continuing so the remaining steps report)")
            self.deferred.append(message)

    def expect_tests(self, logname):
        logfile = self.report / logname
        passed = any(step["Log"] == str(logfile) and not step.get("TestSummaryIncomplete")
                     and step.get("TestSummary", {}).get("Passed", 0) > 0
                     for step in self.steps)
        self.record("tests executed", "PASS" if passed else "FAIL", 0 if passed else 1, 0,
                    "at least one workspace test passed", logfile, summarize=False)
        if not passed:
            self.fail(f"incomplete report or no passing workspace tests in {logfile}")
        self.log("PASS  tests executed")

    def expect(self, name, logname, pattern):
        logfile = self.report / logname
        if pattern in logfile.read_text(errors="replace"):
            self.record(name, "PASS", 0, 0, f"contains {pattern}", logfile)
            self.log(f"PASS  {name}")
        else:
            self.record(name, "FAIL", 1, 0, f"contains {pattern}", logfile)
            self.fail(f"{name}: expected '{pattern}' in {logfile}")

    def fail(self, text):
        self.log(f"FAIL  {text}")
        raise Failed(text)

    def game(self, name, logname, expected, seconds, *args):
        command = ["cargo", "run", "--release", "--no-default-features", "--features", "gui,accessibility,real-data-tests", "--", *args]
        self.step(name, logname, expected, seconds, command)


def chaos_continuation(run):
    """Bench digests skip strict save validation. Exercise the real writer and loader."""
    report = run.report
    day12 = report / "chaos12.aoww"
    resumed = report / "chaos13-resumed.aoww"
    direct = report / "chaos13-direct.aoww"
    for path, days, extra in [(day12, 12, []), (resumed, 1, ["--load", str(day12)]), (direct, 13, [])]:
        run.game(path.stem, path.stem + ".log", 0, run.limit, "snapshot", "--war", "chaos",
                 "--threads", "8", "--days", str(days), "--save", str(path), "--out", str(path.with_suffix(".png")), *extra)
        if not path.is_file() or not path.stat().st_size:
            run.fail(f"missing or empty save: {path.name}")
    if resumed.read_bytes() != direct.read_bytes():
        run.fail("Chaos day 13 differs after reloading day 12")


def accept(run):
    data, limit, report = run.data, run.limit, run.report
    if not (data / "map" / "definition.csv").is_file():
        run.fail("project game-data missing")
    revision = (data / "hoi4_rev.txt").read_text().strip() if (data / "hoi4_rev.txt").is_file() else ""
    if not re.fullmatch(r"[0-9a-fA-F]{40}", revision) and not run.data_version:
        run.fail("game-data version metadata missing or invalid")
    run.step("git diff --check", "git-diff.log", 0, 30, ["git", "diff", "--check"])
    run.step("clippy safety", "clippy-safety.log", 0, limit, [sys.executable, str(ROOT / "scripts" / "clippy_safety.py")])
    run.step("game-data not tracked", "tracked-data.log", 0, 30, ["git", "ls-files", "game-data"])
    if (report / "tracked-data.log").stat().st_size:
        run.fail("game-data is tracked")
    run.step("game-data ignored", "ignored-data.log", 0, 30, ["git", "check-ignore", "game-data/history"])
    # --no-fail-fast: one failing test binary must not hide the results of the remaining binaries
    # (the core slow-tests ran after the App binary and were skipped by the first failure).
    test_command = ["cargo", "test", "--workspace", "--release", "--no-default-features", "--features", TEST_FEATURES]
    # Build first, as its own step: a cold build must not use up the test step's time limit.
    run.step("real-data test build", "test-build.log", 0, limit, [*test_command, "--no-run", "--message-format=json"])
    core_tests = test_executable(report / "test-build.log", CORE_TEST_TARGET)
    if core_tests is None:
        run.fail(f"no {CORE_TEST_TARGET} test executable in the build output; see {report / 'test-build.log'}")
    # The longest single tests start now in their own processes; the workspace run skips them.
    isolated = [run.start(f"isolated tests: {name.rsplit('::', 1)[-1]}", f"isolated-{index}.log",
                          [core_tests, "--exact", name, "--nocapture"], limit)
                for index, name in enumerate(ISOLATED_TESTS)]
    skips = [arg for name in ISOLATED_TESTS for arg in ("--skip", name)]
    run.step("full real-data tests", "tests.log", 0, run.test_limit, [*test_command, "--no-fail-fast", "--", "--nocapture",
             f"--test-threads={run.test_threads}", *skips], keep_going=True)
    for handle in isolated:
        run.finish(handle)
    run.expect_tests("tests.log")
    # Building the test harness does not build the CLI executable; keep cold
    # compilation under the build timeout rather than the 120 s usage smoke.
    run.step("release CLI build", "build.log", 0, limit, ["cargo", "build", "--release", "--no-default-features", "--features", "gui,accessibility,real-data-tests"])
    run.game("CLI usage", "help.log", 0, 120, "--help")
    run.expect("CLI usage present", "help.log", "USAGE:")
    run.game("one-day chronicle", "chronicle1.log", 0, limit, "chronicle", "--days", "1", "--war", "none")
    printed = [line.removeprefix("game data: ") for line in (report / "chronicle1.log").read_text(errors="replace").splitlines() if line.startswith("game data: ")]
    if not any(same_path(line) == same_path(str(data)) for line in printed):
        run.fail("one-day chronicle read a different data path")
    run.record("project data path", "PASS", 0, 0, "exact game data path", report / "chronicle1.log")
    run.log("PASS  project data path")
    test_logs = [report / "tests.log", *(report / f"isolated-{index}.log" for index in range(len(ISOLATED_TESTS)))]
    if any(re.search(r"skipped: no (native )?game data at", log.read_text(errors="replace")) for log in test_logs):
        run.fail("real-data tests were skipped")
    run.game("defines dump", "defines.log", 0, 120, "defines")
    run.game("UI audit", "audit.log", 0, 300, "ui", "--audit", "--out", str(report / "ui-controls.md"))
    if not (report / "ui-controls.md").is_file() or not (report / "ui-controls.md").stat().st_size:
        run.fail("UI audit empty")
    (report / "empty-game-data").mkdir()
    run.game("missing data rejected", "missing.log", 1, 120, "play", "--game", str(report / "empty-game-data"))
    run.expect("missing data error", "missing.log", "error:")
    run.game("100-day historical run", "chronicle100.log", 0, limit, "chronicle", "--days", "100", "--war", "historical")
    run.game("1100-day historical run", "chronicle1100.log", 0, limit, "chronicle", "--days", "1100", "--war", "historical")
    chaos_continuation(run)
    save = report / "roundtrip.aoww"
    run.game("write round-trip save", "save.log", 0, limit, "chronicle", "--days", "30", "--war", "none", "--save", str(save))
    if not save.is_file() or not save.stat().st_size:
        run.fail("round-trip save empty")
    run.game("load round-trip save", "load.log", 0, limit, "chronicle", "--days", "10", "--war", "none", "--load", str(save))
    run.expect("loaded save day", "load.log", "day 30")
    cut = report / "truncated.aoww"
    run.game("write truncation save", "cut-save.log", 0, limit, "chronicle", "--days", "5", "--war", "none", "--save", str(cut))
    raw = cut.read_bytes()
    if len(raw) < 4:
        run.fail("could not truncate save")
    cut.write_bytes(raw[: len(raw) // 2])
    run.game("truncated save rejected", "cut-load.log", 1, 120, "chronicle", "--days", "1", "--war", "none", "--load", str(cut))
    run.expect("truncated save error", "cut-load.log", "error:")
    run.game("thread determinism", "bench.log", 0, limit, "bench", "--days", "60", "--war", "historical", "--threads", "1,8")
    sums = re.findall(r"([0-9a-f]{16})\s+(same|diff)", (report / "bench.log").read_text(errors="replace"), re.I)
    if len(sums) < 2 or len({s[0] for s in sums}) != 1 or any(s[1] != "same" for s in sums):
        run.fail("thread determinism failed")
    # Game routes through the CLI live in the real-data tests (src/cli/tests.rs); this only
    # checks the line shell itself: quoted save paths and stopping at a refused line.
    shell_save = report / "cli save.aoww"
    (report / "cli-route.txt").write_text(f'auto-events on\nquery templates\nstep 1\nsave "{shell_save}"\nload "{shell_save}"\n')
    run.game("CLI line shell", "cli.log", 0, limit, "cli", "--country", "GER", "--script", str(report / "cli-route.txt"))
    run.expect("CLI quoted save reloaded", "cli.log", '"loaded"')
    (report / "cli-reject.txt").write_text("trade_add seller=POL resource=nothing\nstep 999\n")
    run.game("CLI stops at a refused line", "cli-reject.log", 1, 120, "cli", "--country", "GER", "--script", str(report / "cli-reject.txt"))
    run.expect("CLI refusal names its line", "cli-reject.log", "cli-reject.txt:1:")
    run.log("NOTE  desktop clicks in docs/development.md#acceptance-t13 remain NOT_RUN.")
    if run.deferred:
        run.fail("; ".join(run.deferred))


def main(argv):
    if argv in (["--dry-run"], ["--plan"]):
        print(json.dumps(PLAN))
        return 0
    if argv in (["--help"], ["-h"]):
        print(__doc__)
        return 0
    if argv:
        print("final_accept.py supports only --dry-run; use AOWW_DATA_DIR for the installed data.", file=sys.stderr)
        return 2
    limit = os.environ.get("AOWW_CHECK_TIMEOUT", "5400")
    if not limit.isdigit():
        print("AOWW_CHECK_TIMEOUT must be seconds", file=sys.stderr)
        return 2
    test_limit = os.environ.get("AOWW_TEST_TIMEOUT", "10800")
    if not test_limit.isdigit():
        print("AOWW_TEST_TIMEOUT must be seconds", file=sys.stderr)
        return 2
    test_threads = os.environ.get("AOWW_TEST_THREADS", "12")
    if not test_threads.isdigit() or int(test_threads) < 1:
        print("AOWW_TEST_THREADS must be a positive integer", file=sys.stderr)
        return 2
    cargo_jobs = os.environ.get("CARGO_BUILD_JOBS")
    if cargo_jobs is not None:
        if not cargo_jobs.isdigit() or int(cargo_jobs) < 1:
            print("CARGO_BUILD_JOBS must be a positive integer", file=sys.stderr)
            return 2
    else:
        cargo_jobs = str(default_cargo_jobs())
    os.environ.setdefault("AOWW_DATA_DIR", str(ROOT / "game-data"))
    os.environ.update(AOWW_REQUIRE_DATA="1", CARGO_TERM_COLOR="never", CARGO_BUILD_JOBS=cargo_jobs, RAYON_NUM_THREADS="8", CARGO_INCREMENTAL="0")
    # All cooperating worktrees share the same OS-owned heavy lane.
    from validation_process import inherited_lease, resource_directory
    if os.environ.get("AOWW_VALIDATION_LEASE") and not inherited_lease(resource_directory(ROOT)):
        print("Invalid or expired validation lease", file=sys.stderr)
        return 2
    if not os.environ.get("AOWW_VALIDATION_LEASE"):
        stamp = datetime.datetime.now().strftime("%Y%m%d-%H%M%S-%f")
        return subprocess.run([sys.executable, str(ROOT / "scripts" / "validation.py"), "exec", "--root", str(ROOT),
                               "--out", str(ROOT / "target" / "validation" / f"scheduled-{stamp}"),
                               "--clean-tmp", os.environ.get("AOWW_CLEAN_TMP", "report"), "--timeout", "21600",
                               "--", sys.executable, str(Path(__file__).resolve())]).returncode
    data = Path(os.environ["AOWW_DATA_DIR"])
    run = Run(data, int(limit))
    run.test_threads = int(test_threads)
    run.test_limit = int(test_limit)
    try:
        launcher = json.loads((data / "launcher-settings.json").read_text())
        run.data_version = launcher.get("rawVersion", "")
    except (OSError, ValueError):
        run.data_version = ""
    started = datetime.datetime.now().astimezone().isoformat()
    head_before, status_before = git("rev-parse", "HEAD"), git("status", "--short")
    before = fingerprint()
    run.log("mode: final-accept")
    run.log(f"commit: {head_before}; source: {before}")
    run.log(f"game data: {data}")
    state, failure = "PASS", ""
    try:
        accept(run)
    except Failed as error:
        state, failure = "FAIL", str(error)
    try:
        after = fingerprint()
    except Exception:
        after = ""
    if before != after:
        state, failure = "STALE", "source changed during verification"
    run.log(f"RESULT: {state} (final-accept) {'— ' + failure if failure else ''}")
    summary = dict(
        RunId=run.report.name, Mode="final-accept", State=state, Failure=failure, StartedAt=started,
        FinishedAt=datetime.datetime.now().astimezone().isoformat(), GitHeadBefore=head_before, GitHead=git("rev-parse", "HEAD"),
        GitStatusBefore=status_before.splitlines(), GitStatus=git("status", "--short").splitlines(),
        SourceFingerprintBefore=before, SourceFingerprintAfter=after, Stale=state == "STALE",
        Rustc=tool_version("rustc", "--version"), Cargo=tool_version("cargo", "--version"), GameData=str(data),
        GameDataRevision=(data / "hoi4_rev.txt").read_text().strip() if (data / "hoi4_rev.txt").is_file() else "",
        GameDataVersion=run.data_version, Steps=run.steps, DesktopAcceptance="NOT_RUN", NotRun=NOT_RUN,
    )
    (run.report / "summary.json").write_text(json.dumps(summary, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    return 0 if state == "PASS" else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
