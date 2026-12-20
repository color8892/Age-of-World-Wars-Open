#!/usr/bin/env python3
"""Lint (ruff) and type-check (mypy) the Python tools under scripts/.

Configuration lives in pyproject.toml. Both tools are third-party; install them with
`python -m pip install -r scripts/requirements-dev.txt`. A missing tool is reported as
NOT_RUN (exit 0) unless --require is given, which CI uses so a missing tool cannot pass silently.
"""
from __future__ import annotations

import argparse
import importlib.util
import os
import shutil
import subprocess
import sys
import threading
from collections.abc import Sequence
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
_PRINT_LOCK = threading.Lock()
# (display name, importable module, arguments after `python -m <module>`)
TOOLS: tuple[tuple[str, str, tuple[str, ...]], ...] = (
    ("ruff", "ruff", ("check", "scripts")),
    ("mypy", "mypy", ()),
)


def find_exe(module: str) -> str | None:
    exe = shutil.which(module)
    if exe is not None:
        return exe
    if sys.platform == "win32":
        candidates: list[Path] = []
        local_app_data = os.environ.get("LOCALAPPDATA")
        if local_app_data:
            candidates.append(Path(local_app_data) / "Microsoft" / "WinGet" / "Links" / f"{module}.exe")
        candidates.append(Path.home() / "AppData" / "Local" / "Microsoft" / "WinGet" / "Links" / f"{module}.exe")
        for candidate in candidates:
            if candidate.is_file():
                return str(candidate)
    return None


def available(module: str) -> bool:
    return importlib.util.find_spec(module) is not None or find_exe(module) is not None


def run_tool(name: str, module: str, args: Sequence[str], root: Path) -> int:
    if importlib.util.find_spec(module) is not None:
        cmd: list[str] = [sys.executable, "-m", module, *args]
    else:
        exe = find_exe(module)
        if exe is None:
            return 1
        cmd = [exe, *args]
    result = subprocess.run(cmd, cwd=root, capture_output=True, text=True, encoding="utf-8", errors="replace")
    with _PRINT_LOCK:
        print(f"check_python: {name}", flush=True)
        if result.stdout:
            sys.stdout.write(result.stdout if result.stdout.endswith("\n") else result.stdout + "\n")
            sys.stdout.flush()
        if result.stderr:
            sys.stderr.write(result.stderr if result.stderr.endswith("\n") else result.stderr + "\n")
            sys.stderr.flush()
    return result.returncode


def main(argv: Sequence[str] | None = None, root: Path = ROOT) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0] if __doc__ else None)
    parser.add_argument("--root", type=Path, default=root)
    parser.add_argument("--require", action="store_true", help="fail when ruff or mypy is not installed")
    args = parser.parse_args(argv)
    failed: list[str] = []
    skipped: list[str] = []
    to_run: list[tuple[str, str, tuple[str, ...]]] = []
    for name, module, tool_args in TOOLS:
        if not available(module):
            skipped.append(name)
        else:
            to_run.append((name, module, tool_args))
    if to_run:
        with ThreadPoolExecutor(max_workers=len(to_run)) as pool:
            futures = [(name, pool.submit(run_tool, name, module, tool_args, args.root))
                       for name, module, tool_args in to_run]
            for name, future in futures:
                if future.result():
                    failed.append(name)
    if skipped:
        print(f"check_python: NOT_RUN (not installed): {', '.join(skipped)}", file=sys.stderr)
    if failed:
        print(f"check_python: FAIL: {', '.join(failed)}")
        return 1
    if skipped and args.require:
        print("check_python: FAIL: required tools missing")
        return 1
    print("check_python: PASS" if not skipped else "check_python: PARTIAL")
    return 0


if __name__ == "__main__":
    sys.exit(main())
