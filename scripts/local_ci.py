#!/usr/bin/env python3
"""Run the CI workflow on this computer, without GitHub Actions.

    python scripts/aoww.py ci                 every blocking job, as a pull request would run them
    python scripts/aoww.py ci --event push    as a push to master (full determinism, geiger always)
    python scripts/aoww.py ci --job lint      only the named jobs (repeat --job; --skip to leave out)
    python scripts/aoww.py ci --dry-run       print the jobs and steps that would run
    python scripts/aoww.py ci --report        also post the results to GitHub as commit statuses
    python scripts/aoww.py ci --parallel 1    one job at a time (the default runs 6, each in its own clone)

The workflow is read from .github/workflows/ci.yml itself, so there is no second copy of the
checks to keep in step: every `run:` step is executed with PowerShell 7 exactly as the
self-hosted runner would, jobs started in file order (see --parallel). What GitHub provides is done here:

* actions/checkout: a separate clone in the work folder, set to the committed HEAD and cleaned
  with `git clean -ffdx` before each job. Uncommitted changes are not tested, and the
  developer's own checkout is never cleaned or changed.
* ./.github/actions/self-hosted-setup: the same layout as on the runner, in the work folder
  (`--work`, default `%SystemDrive%\\aoww-local-ci` on Windows): a CI-only Cargo home, one
  persistent target directory per job, the pinned toolchain from rustup and a Python virtual
  environment built from scripts/requirements-dev.txt.
* `${{ }}` expressions and `if:` conditions: evaluated against a local pull request whose base
  is the merge base of `--base` (default origin/master) and HEAD, or against a push.
* Steps that upload artifacts are skipped, and jobs marked `continue-on-error` (the coverage
  report) are not run; run `aoww.py coverage` for that.

With `--report`, each job's result and an overall `local-ci` result are posted to GitHub as commit
statuses on HEAD (through the GitHub CLI, `gh`), so a pull request shows them as checks. Commit
statuses are not GitHub Actions and use no Actions minutes. Only the state, the job name, the time
and the first failing step's name are sent, never step output.

The real-data determinism job reads AOWW_DATA_DIR from this process's environment. A step's
output is shown live and kept in <work>/logs/<job>.log. Exit status: 0 when every job passed,
1 when a job failed, 2 when the workflow or the setup could not be used.
"""
from __future__ import annotations

import argparse
import hashlib
import os
import re
import shutil
import subprocess
import sys
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass, field, replace
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[1]
WORKFLOW = Path(".github") / "workflows" / "ci.yml"
SETUP_ACTION = "./.github/actions/self-hosted-setup"
REQUIREMENTS = Path("scripts") / "requirements-dev.txt"
LOCAL_REPOSITORY = "local/checkout"
CHILD_ENV = "AOWW_LOCAL_CI_VENV"
STATUS_CONTEXT = "local-ci"
CHECKOUT_MARKER = "aoww-local-ci"
DEFAULT_PARALLEL = 6
# ci.yml pins `--jobs 4` for GitHub runners; `--cargo-jobs N` (or this variable) swaps in N here.
CARGO_JOBS_ENV = "AOWW_LOCAL_CI_CARGO_JOBS"
EVENTS = ("pull_request", "push")
STATUS_FUNCTIONS = ("always", "success", "failure", "cancelled")
# Context roots whose missing members read as empty, as on GitHub (a step with no outputs,
# pull request fields during a push). Any other unknown name is a workflow this script does
# not understand yet, and it stops with an error instead of guessing.
LENIENT_ROOTS = ("steps", "github.event", "inputs")
JOB_KEYS = {"if", "runs-on", "env", "steps", "timeout-minutes", "continue-on-error", "name"}
STEP_KEYS = {"name", "id", "if", "run", "uses", "with", "env", "shell"}


class WorkflowError(Exception):
    """ci.yml uses something this script cannot reproduce locally."""


# ---------------------------------------------------------------- expressions


_TOKEN = re.compile(
    r"\s*(?:(?P<str>'(?:[^']|'')*')|(?P<op>==|!=|&&|\|\||!|\(|\))"
    r"|(?P<num>\d+(?:\.\d+)?)|(?P<name>[A-Za-z_][A-Za-z0-9_-]*(?:\.[A-Za-z_][A-Za-z0-9_-]*)*))"
)


def _tokens(text: str) -> list[tuple[str, str]]:
    out: list[tuple[str, str]] = []
    pos = 0
    text = text.rstrip()
    while pos < len(text):
        match = _TOKEN.match(text, pos)
        if match is None or match.end() == pos:
            raise WorkflowError(f"cannot read expression {text!r} at {text[pos:]!r}")
        kind = match.lastgroup
        assert kind is not None
        out.append((kind, match.group(kind)))
        pos = match.end()
    return out


def _number(value: Any) -> float:
    if value is None or value is False:
        return 0.0
    if value is True:
        return 1.0
    if isinstance(value, (int, float)):
        return float(value)
    try:
        return float(str(value).strip() or 0)
    except ValueError:
        return float("nan")


def _equal(left: Any, right: Any) -> bool:
    if isinstance(left, str) and isinstance(right, str):
        return left.casefold() == right.casefold()
    if type(left) is type(right):
        return bool(left == right)
    return _number(left) == _number(right)


def _truthy(value: Any) -> bool:
    return value not in (None, False, "", 0, 0.0)


class _Parser:
    def __init__(self, text: str, context: dict[str, Any], prior_ok: bool) -> None:
        self.tokens = _tokens(text)
        self.pos = 0
        self.context = context
        self.prior_ok = prior_ok

    def parse(self) -> Any:
        value = self._or()
        if self.pos != len(self.tokens):
            raise WorkflowError(f"unexpected {self.tokens[self.pos][1]!r} in expression")
        return value

    def _peek(self) -> str | None:
        return self.tokens[self.pos][1] if self.pos < len(self.tokens) else None

    def _take(self, expected: str | None = None) -> tuple[str, str]:
        if self.pos >= len(self.tokens):
            raise WorkflowError("expression ends too early")
        token = self.tokens[self.pos]
        if expected is not None and token[1] != expected:
            raise WorkflowError(f"expected {expected!r}, found {token[1]!r}")
        self.pos += 1
        return token

    def _or(self) -> Any:
        value = self._and()
        while self._peek() == "||":
            self._take()
            right = self._and()
            value = value if _truthy(value) else right
        return value

    def _and(self) -> Any:
        value = self._compare()
        while self._peek() == "&&":
            self._take()
            right = self._compare()
            value = right if _truthy(value) else value
        return value

    def _compare(self) -> Any:
        value = self._unary()
        while self._peek() in ("==", "!="):
            op = self._take()[1]
            same = _equal(value, self._unary())
            value = same if op == "==" else not same
        return value

    def _unary(self) -> Any:
        if self._peek() == "!":
            self._take()
            return not _truthy(self._unary())
        return self._primary()

    def _primary(self) -> Any:
        kind, text = self._take()
        if text == "(":
            value = self._or()
            self._take(")")
            return value
        if kind == "str":
            return text[1:-1].replace("''", "'")
        if kind == "num":
            return float(text)
        if kind != "name":
            raise WorkflowError(f"unexpected {text!r} in expression")
        if self._peek() == "(":
            self._take()
            self._take(")")
            return self._call(text)
        if text in ("true", "false"):
            return text == "true"
        if text == "null":
            return None
        return lookup(self.context, text)

    def _call(self, name: str) -> bool:
        if name == "always":
            return True
        if name == "success":
            return self.prior_ok
        if name == "failure":
            return not self.prior_ok
        if name == "cancelled":
            return False
        raise WorkflowError(f"function {name}() is not supported locally")


def lookup(context: dict[str, Any], path: str) -> Any:
    value: Any = context
    for part in path.split("."):
        if isinstance(value, dict) and part in value:
            value = value[part]
            continue
        if any(path == root or path.startswith(root + ".") for root in LENIENT_ROOTS):
            return None
        raise WorkflowError(f"ci.yml reads {path}, which the local run does not provide")
    return value


def _strip_braces(text: str) -> str:
    match = re.fullmatch(r"\s*\$\{\{(.*)\}\}\s*", text, re.S)
    return match.group(1) if match else text


def evaluate(text: str, context: dict[str, Any], prior_ok: bool = True) -> Any:
    return _Parser(_strip_braces(text), context, prior_ok).parse()


def should_run(condition: Any, context: dict[str, Any], prior_ok: bool) -> bool:
    """GitHub's rule: without a status function, a condition also needs every earlier step to pass."""
    if condition is None:
        return prior_ok
    text = _strip_braces(str(condition).lower() if isinstance(condition, bool) else str(condition))
    has_status = re.search(r"\b(?:%s)\s*\(" % "|".join(STATUS_FUNCTIONS), text) is not None
    if not has_status and not prior_ok:
        return False
    return _truthy(evaluate(text, context, prior_ok))


def _text(value: Any) -> str:
    if value is None:
        return ""
    if isinstance(value, bool):
        return "true" if value else "false"
    if isinstance(value, float) and value.is_integer():
        return str(int(value))
    return str(value)


def substitute(text: str, context: dict[str, Any]) -> str:
    return re.sub(r"\$\{\{(.*?)\}\}", lambda m: _text(evaluate(m.group(1), context)), text, flags=re.S)


def make_context(event: str, base_sha: str, head_sha: str, ref: str) -> dict[str, Any]:
    github: dict[str, Any] = {
        "event_name": event,
        "repository": LOCAL_REPOSITORY,
        "ref": ref,
        "sha": head_sha,
        "workflow": "ci",
        "event": {},
    }
    if event == "pull_request":
        github["event"] = {"pull_request": {
            "number": 0,
            "base": {"sha": base_sha},
            "head": {"sha": head_sha, "repo": {"full_name": LOCAL_REPOSITORY}},
        }}
    return {"github": github, "inputs": {"final_accept": False}, "steps": {}}


# ---------------------------------------------------------------- workflow


@dataclass
class Step:
    name: str
    kind: str  # run | checkout | setup | skip
    run: str = ""
    condition: Any = None
    env: dict[str, str] = field(default_factory=dict)
    step_id: str | None = None
    inputs: dict[str, str] = field(default_factory=dict)
    reason: str = ""


@dataclass
class Job:
    job_id: str
    condition: Any
    env: dict[str, str]
    steps: list[Step]
    non_blocking: bool


def _env(raw: Any, where: str) -> dict[str, str]:
    if raw is None:
        return {}
    if not isinstance(raw, dict):
        raise WorkflowError(f"{where}: env must be a mapping")
    return {str(k): _text(v) for k, v in raw.items()}


def _step(raw: dict[str, Any], job_id: str, index: int, shell: str) -> Step:
    unknown = set(raw) - STEP_KEYS
    if unknown:
        raise WorkflowError(f"{job_id} step {index + 1}: {', '.join(sorted(unknown))} is not supported locally")
    uses = raw.get("uses")
    name = str(raw.get("name") or uses or (str(raw.get("run") or "step").strip().splitlines() or ["step"])[0])
    step = Step(name, "run", condition=raw.get("if"), env=_env(raw.get("env"), f"{job_id}/{name}"),
                step_id=None if raw.get("id") is None else str(raw["id"]),
                inputs={str(k): _text(v) for k, v in (raw.get("with") or {}).items()})
    if uses is not None:
        uses = str(uses)
        if uses.startswith("actions/checkout@"):
            step.kind = "checkout"
        elif uses == SETUP_ACTION:
            step.kind = "setup"
        elif uses.startswith("actions/upload-artifact@"):
            step.kind, step.reason = "skip", "uploads an artifact"
        else:
            raise WorkflowError(f"{job_id}: action {uses} is not supported locally")
        return step
    if (raw.get("shell") or shell) != "pwsh":
        raise WorkflowError(f"{job_id}/{name}: only pwsh steps are supported locally")
    step.run = str(raw["run"])
    return step


def load_workflow(path: Path) -> tuple[dict[str, str], list[Job]]:
    import yaml  # from scripts/requirements-dev.txt

    data = yaml.safe_load(path.read_text(encoding="utf-8"))
    shell = (((data.get("defaults") or {}).get("run") or {}).get("shell")) or "pwsh"
    jobs: list[Job] = []
    for job_id, raw in (data.get("jobs") or {}).items():
        unknown = set(raw) - JOB_KEYS
        if unknown:
            raise WorkflowError(f"job {job_id}: {', '.join(sorted(unknown))} is not supported locally")
        steps = [_step(s, job_id, i, shell) for i, s in enumerate(raw.get("steps") or [])]
        jobs.append(Job(job_id, raw.get("if"), _env(raw.get("env"), job_id), steps,
                        bool(raw.get("continue-on-error"))))
    return _env(data.get("env"), "workflow"), jobs


@dataclass
class Selected:
    job: Job
    skip: str = ""


def select_jobs(jobs: list[Job], context: dict[str, Any], only: list[str], skip: list[str]) -> list[Selected]:
    names = {job.job_id for job in jobs}
    for name in [*only, *skip]:
        if name not in names:
            raise WorkflowError(f"no job named {name!r} in ci.yml (jobs: {', '.join(sorted(names))})")
    selected: list[Selected] = []
    for job in jobs:
        if only and job.job_id not in only:
            continue
        if job.job_id in skip:
            reason = "--skip"
        elif not should_run(job.condition, context, True):
            reason = f"not run on {context['github']['event_name']}"
        elif job.non_blocking and job.job_id not in only:
            reason = "non-blocking on GitHub (continue-on-error); name it with --job to run it"
        else:
            reason = ""
        selected.append(Selected(job, reason))
    return selected


# ---------------------------------------------------------------- local machine


def git(*args: str, cwd: Path = ROOT, check: bool = True) -> str:
    proc = subprocess.run(["git", *args], cwd=cwd, capture_output=True, text=True, encoding="utf-8", errors="replace")
    if check and proc.returncode != 0:
        raise WorkflowError(f"git {' '.join(args)} failed: {proc.stderr.strip()}")
    return proc.stdout.strip()


def default_work() -> Path:
    configured = os.environ.get("AOWW_LOCAL_CI_DIR")
    if configured:
        return Path(configured)
    if sys.platform == "win32":
        return Path(os.environ.get("SystemDrive", "C:") + "\\") / "aoww-local-ci"
    return Path.home() / ".cache" / "aoww-local-ci"


def venv_dir(work: Path, root: Path) -> Path:
    digest = hashlib.sha256((root / REQUIREMENTS).read_bytes()).hexdigest()[:12]
    return work / f"python-{digest}"


def venv_bin(venv: Path) -> Path:
    return venv / ("Scripts" if sys.platform == "win32" else "bin")


def venv_python(venv: Path) -> Path:
    return venv_bin(venv) / ("python.exe" if sys.platform == "win32" else "python")


def ensure_venv(venv: Path, root: Path) -> None:
    if (venv / "aoww-ready").exists():
        return
    print(f"local-ci: building the Python tools in {venv}", flush=True)
    subprocess.run([sys.executable, "-m", "venv", "--clear", str(venv)], check=True)
    subprocess.run([str(venv_python(venv)), "-m", "pip", "install", "--disable-pip-version-check",
                    "-r", str(root / REQUIREMENTS)], check=True)
    (venv / "aoww-ready").write_text("", encoding="utf-8")


def prepare_checkout(work: Path, root: Path, head: str, name: str = "checkout") -> Path:
    checkout = work / name
    marker = checkout / ".git" / CHECKOUT_MARKER
    if not (checkout / ".git").exists():
        if checkout.exists():
            raise WorkflowError(f"{checkout} exists but is not a git clone; remove it or pick another --work")
        git("clone", "--quiet", "--no-checkout", str(root), str(checkout))
    elif not marker.exists() and not (work / "cargo-home").is_dir():
        # Every job runs `git clean -ffdx` here, so never adopt a clone this script did not make.
        # (A clone from before the marker is known by the Cargo home next to it.)
        raise WorkflowError(f"{checkout} is a git clone this script did not make; remove it or pick another --work")
    marker.touch()
    # Follow the folder being run now: the one first cloned from may be a worktree since removed.
    git("remote", "set-url", "origin", str(root), cwd=checkout)
    git("fetch", "--quiet", "--no-tags", "origin", head, cwd=checkout)
    # A step's own `git fetch --depth=1` can leave this clone shallow; the commit-message
    # check needs the whole range back to the base again.
    if git("rev-parse", "--is-shallow-repository", cwd=checkout) == "true":
        git("fetch", "--quiet", "--unshallow", "origin", cwd=checkout, check=False)
    return checkout


def reset_checkout(checkout: Path, head: str) -> None:
    git("checkout", "--quiet", "--force", "--detach", head, cwd=checkout)
    git("clean", "-ffdxq", cwd=checkout)


def _read_kv(path: Path) -> dict[str, str]:
    """Parse a GITHUB_OUTPUT / GITHUB_ENV file: NAME=value and NAME<<DELIMITER blocks."""
    if not path.exists():
        return {}
    lines = path.read_text(encoding="utf-8-sig").splitlines()
    out: dict[str, str] = {}
    i = 0
    while i < len(lines):
        line = lines[i]
        i += 1
        if "<<" in line and ("=" not in line or line.index("<<") < line.index("=")):
            name, delimiter = line.split("<<", 1)
            body: list[str] = []
            while i < len(lines) and lines[i] != delimiter:
                body.append(lines[i])
                i += 1
            i += 1
            out[name] = "\n".join(body)
        elif "=" in line:
            name, value = line.split("=", 1)
            out[name] = value
    return out


@dataclass
class Machine:
    work: Path
    checkout: Path
    venv: Path
    pwsh: str
    head: str
    log_dir: Path


@dataclass
class JobResult:
    job_id: str
    status: str  # PASS | FAIL | SKIP
    note: str = ""
    seconds: float = 0.0


# rustup does not take concurrent installs well, so parallel jobs set up one at a time.
_SETUP_LOCK = threading.Lock()
# Set on a thread running a parallel job: its step output goes to the log only, or lines from
# several jobs would mix on screen. Headings and results are still shown.
_PARALLEL = threading.local()


def _emit(text: str, log: Any) -> None:
    if not getattr(_PARALLEL, "quiet", False) or text.lstrip().startswith("== "):
        sys.stdout.write(text)
        sys.stdout.flush()
    log.write(text)
    log.flush()


def run_script(machine: Machine, script: str, env: dict[str, str], temp: Path, log: Any) -> int:
    path = temp / "aoww-local-ci-step.ps1"
    # The same wrapper GitHub uses for `shell: pwsh`.
    path.write_text("$ErrorActionPreference = 'stop'\n" + script.rstrip() +
                    "\nif ((Test-Path -LiteralPath variable:\\LASTEXITCODE)) { exit $LASTEXITCODE }\n",
                    encoding="utf-8")
    quoted = str(path).replace("'", "''")
    proc = subprocess.Popen([machine.pwsh, "-NoProfile", "-NonInteractive", "-Command", f". '{quoted}'"],
                            cwd=machine.checkout, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    assert proc.stdout is not None
    try:
        for raw in iter(proc.stdout.readline, b""):
            _emit(raw.decode("utf-8", errors="replace").replace("\r\n", "\n"), log)
    finally:
        proc.stdout.close()
    return proc.wait()


TARGET_STAMP = ".aoww-ci-checkout"


def claim_target(checkout: Path, target: Path) -> bool:
    """Make Cargo rebuild when `target` was last built from another clone.

    A job builds in `checkout` or `checkout-<job>` depending on --parallel. Cargo compares
    file times only, so artifacts from the other clone would pass for fresh. Returns whether
    the sources were touched.
    """
    stamp = target / TARGET_STAMP
    try:
        previous = stamp.read_text(encoding="utf-8")
    except FileNotFoundError:
        previous = None
    target.mkdir(parents=True, exist_ok=True)
    built = any(entry.name != TARGET_STAMP for entry in target.iterdir())
    stale = built and previous != str(checkout)
    if stale:
        listed = subprocess.run(["git", "ls-files", "-z"], cwd=checkout, capture_output=True, check=True).stdout
        for name in listed.decode("utf-8").split("\0"):
            if name and (checkout / name).is_file():
                os.utime(checkout / name)
    stamp.write_text(str(checkout), encoding="utf-8")
    return stale


def setup_job(machine: Machine, step: Step, env: dict[str, str], temp: Path, log: Any) -> int:
    """What ./.github/actions/self-hosted-setup does on the runner."""
    cargo_home = machine.work / "cargo-home"
    (cargo_home / "bin").mkdir(parents=True, exist_ok=True)
    env.update({"TMP": str(temp), "TEMP": str(temp), "CARGO_HOME": str(cargo_home)})
    if step.inputs.get("target"):
        target = machine.work / "target" / step.inputs["target"]
        env["CARGO_TARGET_DIR"] = str(target)
        if claim_target(machine.checkout, target):
            _emit(f"{target.name} was built from another clone: rebuilding the workspace\n", log)
    env["PATH"] = os.pathsep.join([str(venv_bin(machine.venv)), str(cargo_home / "bin"), env.get("PATH", "")])
    command = ["rustup", "toolchain", "install", step.inputs["toolchain"], "--profile", "minimal", "--no-self-update"]
    if step.inputs.get("components"):
        command += ["--component", step.inputs["components"]]
    _emit(f"> {' '.join(command)}\n", log)
    proc = subprocess.run(command, cwd=machine.checkout, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    _emit(proc.stdout.decode("utf-8", errors="replace"), log)
    return proc.returncode


def run_job(machine: Machine, workflow_env: dict[str, str], job: Job, context: dict[str, Any]) -> JobResult:
    started = time.monotonic()
    temp = machine.work / "temp" / job.job_id
    shutil.rmtree(temp, ignore_errors=True)
    temp.mkdir(parents=True)
    files = {name: temp.parent / f"{job.job_id}.{name}" for name in ("output", "env", "path", "summary")}
    env = dict(os.environ)
    env.update(workflow_env)
    env.update({
        "CI": "true",
        "GITHUB_EVENT_NAME": context["github"]["event_name"],
        "GITHUB_SHA": machine.head,
        "GITHUB_REF": context["github"]["ref"],
        "GITHUB_REPOSITORY": LOCAL_REPOSITORY,
        "GITHUB_WORKSPACE": str(machine.checkout),
        "GITHUB_JOB": job.job_id,
        "GITHUB_RUN_ID": time.strftime("%Y%m%d%H%M%S"),
        "GITHUB_RUN_ATTEMPT": "1",
        "GITHUB_OUTPUT": str(files["output"]),
        "GITHUB_ENV": str(files["env"]),
        "GITHUB_PATH": str(files["path"]),
        "GITHUB_STEP_SUMMARY": str(files["summary"]),
        "RUNNER_TEMP": str(temp),
        "RUNNER_OS": "Windows" if sys.platform == "win32" else "Linux",
    })
    env.update({k: substitute(v, context) for k, v in job.env.items()})
    context["steps"] = {}
    prior_ok = True
    failed = ""
    with (machine.log_dir / f"{job.job_id}.log").open("w", encoding="utf-8") as log:
        for step in job.steps:
            if not should_run(step.condition, context, prior_ok):
                _emit(f"\n== {job.job_id}: {step.name} (skipped)\n", log)
                continue
            if step.kind == "skip":
                _emit(f"\n== {job.job_id}: {step.name} (skipped locally: {step.reason})\n", log)
                continue
            _emit(f"\n== {job.job_id}: {step.name}\n", log)
            step_started = time.monotonic()
            for path in files.values():
                path.unlink(missing_ok=True)
            step_env = dict(env)
            step_env.update({k: substitute(v, context) for k, v in step.env.items()})
            if step.kind == "checkout":
                reset_checkout(machine.checkout, machine.head)
                code = 0
            elif step.kind == "setup":
                with _SETUP_LOCK:
                    code = setup_job(machine, step, env, temp, log)
            else:
                code = run_script(machine, with_cargo_jobs(substitute(step.run, context)), step_env, temp, log)
            env.update(_read_kv(files["env"]))
            if files["path"].exists():
                added = [p for p in files["path"].read_text(encoding="utf-8-sig").splitlines() if p.strip()]
                env["PATH"] = os.pathsep.join([*reversed(added), env.get("PATH", "")])
            outcome = "success" if code == 0 else "failure"
            _emit(f"== {job.job_id}: {step.name} took {time.monotonic() - step_started:.0f} s\n", log)
            if step.step_id:
                context["steps"][step.step_id] = {"outputs": _read_kv(files["output"]),
                                                  "outcome": outcome, "conclusion": outcome}
            if code != 0:
                _emit(f"== {job.job_id}: {step.name} failed (exit {code})\n", log)
                if prior_ok:
                    failed = step.name
                prior_ok = False
    status = "PASS" if prior_ok else "FAIL"
    return JobResult(job.job_id, status, failed, time.monotonic() - started)


# ---------------------------------------------------------------- GitHub commit statuses


def github_repository(url: str) -> str | None:
    """owner/name from a github.com remote URL (https or ssh), or None."""
    match = re.search(r"github\.com[:/]+([^/\s]+)/([^/\s]+?)(?:\.git)?/?$", url.strip())
    return f"{match.group(1)}/{match.group(2)}" if match else None


class Reporter:
    """Posts commit statuses with `gh api`; the first failure stops further posts with one warning."""

    def __init__(self, gh: str, repository: str, sha: str) -> None:
        self.gh = gh
        self.repository = repository
        self.sha = sha
        self.enabled = True

    def post(self, context: str, state: str, description: str) -> None:
        if not self.enabled:
            return
        command = [self.gh, "api", "--method", "POST", f"repos/{self.repository}/statuses/{self.sha}",
                   "-f", f"state={state}", "-f", f"context={context}", "-f", f"description={description[:140]}"]
        proc = subprocess.run(command, capture_output=True, text=True, encoding="utf-8", errors="replace")
        if proc.returncode != 0:
            self.enabled = False
            detail = (proc.stderr or proc.stdout).strip().splitlines()
            print(f"local-ci: could not post to GitHub ({detail[-1] if detail else f'exit {proc.returncode}'}); "
                  f"is {self.sha[:12]} pushed and gh signed in? No more results are posted this run.", flush=True)


def _describe_result(result: JobResult) -> str:
    text = f"{'passed' if result.status == 'PASS' else 'failed'} in {result.seconds / 60:.1f} min on this computer"
    return text + (f": {result.note}" if result.status == "FAIL" and result.note else "")


def run_selected(machine: Machine, workflow_env: dict[str, str], selected: list[Selected], context: dict[str, Any],
                 reporter: Reporter | None, overall: bool, parallel: int = 1,
                 machines: dict[str, Machine] | None = None) -> list[JobResult]:
    """Run the jobs, `parallel` at a time, and return results in workflow order; with a reporter,
    post pending first and each result as it ends. `machines` gives a job its own clone.

    `overall` posts the combined `local-ci` status too; it is only true when every blocking job
    was selected, so a partial run never shows as a passing whole.
    """
    to_run = [item.job.job_id for item in selected if not item.skip]
    if reporter is not None:
        for job_id in to_run:
            reporter.post(f"{STATUS_CONTEXT}/{job_id}", "pending", "waiting to run on this computer")
        if overall:
            reporter.post(STATUS_CONTEXT, "pending", f"{len(to_run)} jobs to run on this computer")
    finished: dict[str, JobResult] = {}

    def one(job: Job) -> None:
        _PARALLEL.quiet = parallel > 1
        if reporter is not None:
            reporter.post(f"{STATUS_CONTEXT}/{job.job_id}", "pending", "running on this computer")
        try:
            # Each job has its own step outputs.
            result = run_job((machines or {}).get(job.job_id, machine), workflow_env, job, dict(context, steps={}))
        except WorkflowError as exc:
            result = JobResult(job.job_id, "FAIL", str(exc))
        finished[job.job_id] = result
        if reporter is not None:
            reporter.post(f"{STATUS_CONTEXT}/{result.job_id}", "success" if result.status == "PASS" else "failure",
                          _describe_result(result))

    jobs = [item.job for item in selected if not item.skip]
    try:
        if parallel > 1:
            pool = ThreadPoolExecutor(max_workers=parallel)
            try:
                for future in [pool.submit(one, job) for job in jobs]:
                    future.result()
            finally:
                pool.shutdown(cancel_futures=True)
        else:
            for job in jobs:
                one(job)
    except KeyboardInterrupt:
        if reporter is not None:
            for job_id in to_run:
                if job_id not in finished:
                    reporter.post(f"{STATUS_CONTEXT}/{job_id}", "error", "interrupted before it finished")
            if overall:
                reporter.post(STATUS_CONTEXT, "error", "interrupted before every job finished")
        raise
    results = [JobResult(item.job.job_id, "SKIP", item.skip) if item.skip else finished[item.job.job_id]
               for item in selected]
    if reporter is not None and overall:
        failed = [r.job_id for r in results if r.status == "FAIL"]
        passed = sum(r.status == "PASS" for r in results)
        if failed:
            reporter.post(STATUS_CONTEXT, "failure", f"failed: {', '.join(failed)}")
        else:
            reporter.post(STATUS_CONTEXT, "success", f"{passed} jobs passed on this computer")
    return results


# ---------------------------------------------------------------- entry point


def make_reporter(head: str) -> Reporter | None:
    gh = shutil.which("gh")
    if gh is None:
        print("local-ci: --report needs the GitHub CLI: winget install GitHub.cli, then gh auth login", file=sys.stderr)
        return None
    repository = github_repository(git("remote", "get-url", "origin", check=False))
    if repository is None:
        print("local-ci: --report needs an origin remote on github.com", file=sys.stderr)
        return None
    return Reporter(gh, repository, head)


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(prog="aoww.py ci", description=__doc__.splitlines()[0] if __doc__ else None)
    parser.add_argument("--event", choices=EVENTS,
                        help="pull_request (default when HEAD has commits beyond --base) or push")
    parser.add_argument("--base", default="origin/master", help="base of the local pull request (default origin/master)")
    parser.add_argument("--job", action="append", default=[], help="run only this job (repeatable)")
    parser.add_argument("--skip", action="append", default=[], help="leave this job out (repeatable)")
    parser.add_argument("--work", type=Path, default=None,
                        help="work folder for the clone, caches and logs (default %%SystemDrive%%\\aoww-local-ci "
                             "on Windows, or AOWW_LOCAL_CI_DIR)")
    parser.add_argument("--dry-run", action="store_true", help="print the jobs and steps, run nothing")
    parser.add_argument("--report", action="store_true",
                        help="post each job's result and an overall local-ci result to GitHub as commit statuses "
                             "on HEAD (needs gh, signed in, and HEAD pushed)")
    parser.add_argument("--parallel", type=int, default=DEFAULT_PARALLEL, metavar="N",
                        help=f"run up to N jobs at once, each in its own clone (default {DEFAULT_PARALLEL}; above 1, "
                             "step output goes to the logs only)")
    parser.add_argument("--cargo-jobs", type=int, default=0, metavar="N",
                        help="build with cargo --jobs N instead of the 4 that ci.yml sets for GitHub runners "
                             f"(default: as ci.yml; also ${CARGO_JOBS_ENV})")
    return parser.parse_args(argv)


def with_cargo_jobs(script: str) -> str:
    """The step script with ci.yml's `--jobs 4` replaced by the requested cargo job count, if any."""
    jobs = os.environ.get(CARGO_JOBS_ENV, "").strip()
    if not jobs.isdigit() or int(jobs) < 1:
        return script
    return re.sub(r"--jobs 4\b", f"--jobs {int(jobs)}", script)


def describe(selected: list[Selected], context: dict[str, Any]) -> None:
    for item in selected:
        if item.skip:
            print(f"{item.job.job_id}: skipped ({item.skip})")
            continue
        print(f"{item.job.job_id}:")
        prior_ok = True  # a dry run assumes every step passes
        for step in item.job.steps:
            note = ""
            if step.kind == "skip":
                note = f" (skipped locally: {step.reason})"
            elif "steps." in str(step.condition):
                note = " (runs if an earlier step's output says so)"
            elif not should_run(step.condition, context, prior_ok):
                note = " (skipped: condition false)"
            print(f"  - {step.name}{note}")


def main(argv: list[str] | None = None) -> int:
    args = parse_args(list(sys.argv[1:] if argv is None else argv))
    for stream in (sys.stdout, sys.stderr):
        reconfigure = getattr(stream, "reconfigure", None)
        if reconfigure is not None:
            reconfigure(encoding="utf-8", errors="replace")
    work = (args.work or default_work()).resolve()
    venv = venv_dir(work, ROOT)
    try:
        import yaml  # noqa: F401
        have_yaml = True
    except ImportError:
        have_yaml = False
    inside = os.environ.get(CHILD_ENV) == str(venv)
    if not inside and (not args.dry_run or not have_yaml):
        if sys.version_info < (3, 12):
            print("local-ci: Python 3.12 or newer is required", file=sys.stderr)
            return 2
        if args.dry_run and not (venv / "aoww-ready").exists():
            print(f"local-ci: --dry-run needs PyYAML and downloads nothing; install it "
                  f"(pip install -r {REQUIREMENTS.as_posix()}) or do one real run first", file=sys.stderr)
            return 2
        work.mkdir(parents=True, exist_ok=True)
        try:
            ensure_venv(venv, ROOT)
        except subprocess.CalledProcessError as exc:
            print(f"local-ci: building the Python tools failed: {exc}", file=sys.stderr)
            return 2
        child_env = dict(os.environ, **{CHILD_ENV: str(venv)})
        command = [str(venv_python(venv)), str(Path(__file__).resolve()), *(sys.argv[1:] if argv is None else argv)]
        return subprocess.run(command, env=child_env).returncode

    try:
        head = git("rev-parse", "HEAD")
        base_tip = git("rev-parse", "--verify", f"{args.base}^{{commit}}")
        base = git("merge-base", base_tip, head)
        event = args.event or ("pull_request" if base != head else "push")
        ref = "refs/heads/master" if event == "push" else "refs/pull/0/merge"
        context = make_context(event, base, head, ref)
        workflow_env, jobs = load_workflow(ROOT / WORKFLOW)
        selected = select_jobs(jobs, context, args.job, args.skip)
    except WorkflowError as exc:
        print(f"local-ci: {exc}", file=sys.stderr)
        return 2

    dirty = git("status", "--porcelain", "--untracked-files=no")
    print(f"local-ci: {event} at {head[:12]}" + (f", base {base[:12]} ({args.base})" if event == "pull_request" else ""))
    if dirty:
        print("local-ci: uncommitted changes are not part of the run; commit them to include them")
    if args.cargo_jobs > 0:
        os.environ[CARGO_JOBS_ENV] = str(args.cargo_jobs)
    if args.dry_run:
        describe(selected, context)
        return 0

    pwsh = shutil.which("pwsh")
    if pwsh is None:
        print("local-ci: PowerShell 7 (pwsh) is required: winget install Microsoft.PowerShell", file=sys.stderr)
        return 2
    log_dir = work / "logs"
    log_dir.mkdir(parents=True, exist_ok=True)
    machines: dict[str, Machine] = {}
    try:
        checkout = prepare_checkout(work, ROOT, head)
        machine = Machine(work, checkout, venv, pwsh, head, log_dir)
        if args.parallel > 1:
            # Jobs running side by side cannot clean and check out one folder.
            for item in selected:
                if not item.skip:
                    name = f"checkout-{item.job.job_id}"
                    machines[item.job.job_id] = replace(machine, checkout=prepare_checkout(work, ROOT, head, name))
    except WorkflowError as exc:
        print(f"local-ci: {exc}", file=sys.stderr)
        return 2
    print(f"local-ci: work folder {work}")
    reporter = None
    if args.report:
        reporter = make_reporter(head)
        if reporter is None:
            return 2
        print(f"local-ci: posting results to {reporter.repository} at {head[:12]}")

    started = time.monotonic()
    results = run_selected(machine, workflow_env, selected, context, reporter, overall=not args.job and not args.skip,
                           parallel=args.parallel, machines=machines)

    print("\nlocal-ci summary")
    for result in results:
        minutes = f" {result.seconds / 60:.1f} min" if result.status != "SKIP" else ""
        note = f" ({result.note})" if result.note else ""
        print(f"  {result.job_id}: {result.status}{minutes}{note}")
    print(f"total: {(time.monotonic() - started) / 60:.1f} min")
    print(f"logs: {log_dir}")
    failed = [r for r in results if r.status == "FAIL"]
    print("local-ci: FAIL" if failed else "local-ci: PASS")
    return 1 if failed else 0


if __name__ == "__main__":
    raise SystemExit(main())
