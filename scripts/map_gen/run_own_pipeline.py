"""Run the independent open-data map pipeline end to end, refusing any read of `game-data/`.

Usage:
    python -I scripts/map_gen/run_own_pipeline.py [--out-dir DIR] [--pack DIR] [--offline | --online]

Every stage runs in this process under a Python audit hook: opening, listing or copying anything under
`<repo>/game-data` raises, so a pass proves the pack is built from open data and our own files only.
Inputs: Natural Earth 10m, NOAA ETOPO 2022 and the cached OpenHistoricalMap 1936 extracts under
`target/map-data/`, plus the own rules pack `content/own`.

Network: `--offline` (what `scripts/map_pack.py` passes) sets `AOWW_MAP_OFFLINE=1` for the stages and makes the
hook refuse process spawning and socket use, naming the stage that tried; `--online` clears the variable and
allows both; with neither flag the variable is honoured as the caller set it.

What the hook can and cannot see (measured on CPython 3.14, Windows; see scripts/test_map_pack.py):
  * Paths are compared after stripping the extended-length `\\\\?\\` prefix, case-folding, and again after
    `os.path.realpath`, so a junction or symlink pointing into `game-data` is caught.
  * CPython raises no audit event for `os.stat`, `os.path.exists` or `os.access`, so those metadata probes
    cannot be watched; they reveal no file content.
  * `shutil.copy2` raises no event on this platform (it copies natively), so `shutil.copy2` and `shutil.copy`
    are wrapped to check source and destination before copying.
"""
from __future__ import annotations

import argparse
import functools
import os
import runpy
import shutil
import sys
import time
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[2]
HERE = Path(__file__).resolve().parent
FORBIDDEN_ROOTS: tuple[str, ...] = (str(ROOT / "game-data"),)

STAGES: tuple[tuple[str, list[str]], ...] = (
    ("global_stage1.py", ["--own"]),
    ("global_stage2.py", []),
    ("report_density.py", []),
    ("build_rivers.py", []),
    ("fetch_ohm_units_1936.py", []),
    ("build_own_states.py", []),
    ("fetch_ohm_1936.py", []),
    ("fetch_cities_1936.py", []),
    ("terrain_classifier.py", []),
    ("build_standalone_pack.py", ["--out", "{pack}"]),
    ("build_open_railways.py", ["--data", "{pack}"]),
    ("build_adjacencies.py", ["--pack", "{pack}"]),
    ("build_economy_1936.py", ["--pack", "{pack}"]),
    ("build_render_textures.py", ["--pack", "{pack}"]),
    ("build_unitstacks.py", ["--pack", "{pack}"]),
)
# Stages whose script may be absent; every other stage must exist or the run fails.
OPTIONAL_STAGES = frozenset({"build_unitstacks.py"})

# Audit event -> positions of the path arguments to compare with the forbidden roots.
WATCHED_EVENTS: dict[str, tuple[int, ...]] = {
    "open": (0,),
    "os.listdir": (0,),
    "os.scandir": (0,),
    "os.walk": (0,),
    "os.chdir": (0,),
    "os.rename": (0, 1),
    "os.link": (0, 1),
    "os.remove": (0,),
    "os.rmdir": (0,),
    "os.mkdir": (0,),
    "os.chmod": (0,),
    "os.utime": (0,),
    "glob.glob": (0,),
    "glob.glob/2": (0, 2),  # (pathname, recursive, root_dir, dir_fd)
    "pathlib.Path.glob": (0,),
    "pathlib.Path.rglob": (0,),
    "shutil.copyfile": (0, 1),
    "shutil.copymode": (0, 1),
    "shutil.copystat": (0, 1),
    "shutil.copytree": (0, 1),
    "shutil.move": (0, 1),
    "shutil.rmtree": (0,),
    "subprocess.Popen": (0, 2),
}
# Refused in offline mode: spawning a process (curl) or opening a connection.
OFFLINE_REFUSED = frozenset({
    "subprocess.Popen", "os.system", "os.spawn", "os.exec", "os.posix_spawn", "os.startfile",
    "socket.connect", "socket.getaddrinfo", "socket.gethostbyname", "urllib.Request", "http.client.connect",
})
GUARDED_COPIES = ("copy2", "copy")

OFFLINE = False
CURRENT_STAGE = "<startup>"


class OriginalDataAccess(RuntimeError):
    """Not an OSError, so directory walks such as Path.glob cannot swallow it."""


class NetworkAccessBlocked(RuntimeError):
    """Offline mode: a stage tried to spawn a process or open a connection."""


def _plain(raw: str) -> str:
    """Forward slashes and no extended-length (`\\\\?\\`) or device (`\\\\.\\`) prefix."""
    text = raw.replace("\\", "/")
    if text[:8].upper() == "//?/UNC/":
        return "//" + text[8:]
    if text.startswith(("//?/", "//./")):
        return text[4:]
    return text


def _canonical(path: str) -> str:
    """Absolute, normalised, lower-case, forward-slash form; relative paths resolve against the cwd."""
    return os.path.abspath(_plain(path)).replace("\\", "/").lower().rstrip("/")


@functools.lru_cache(maxsize=65536)
def _resolved(path: str) -> str:
    """The canonical form after following symlinks and junctions (cached: stages reopen the same files)."""
    return _canonical(os.path.realpath(_plain(path)))


@functools.lru_cache(maxsize=16)
def _forbidden_forms(roots: tuple[str, ...]) -> tuple[str, ...]:
    forms: set[str] = set()
    for root in roots:
        forms.add(_canonical(root))
        forms.add(_resolved(root))
    return tuple(sorted(forms))


def guard_blocks(path: str, roots: tuple[str, ...] | None = None) -> bool:
    """Whether `path` is, or lies below, a forbidden root (also through links, `\\\\?\\` and case changes)."""
    forbidden = _forbidden_forms(FORBIDDEN_ROOTS if roots is None else roots)
    for candidate in (_canonical(path), _resolved(path)):
        for root in forbidden:
            if candidate == root or candidate.startswith(root + "/"):
                return True
    return False


def _check(event: str, target: Any) -> None:
    if target is None or isinstance(target, int):
        return
    try:
        raw = os.fsdecode(target)
        blocked = guard_blocks(raw)
    except (TypeError, ValueError):
        return
    if blocked:
        raise OriginalDataAccess(f"independent pipeline touched original data: {event} {_canonical(raw)}")


def _offline_message(event: str, args: tuple[Any, ...]) -> str:
    detail = args[1] if event in {"subprocess.Popen", "socket.connect"} and len(args) > 1 else args[:1]
    return (f"offline pipeline: stage {CURRENT_STAGE} attempted {event} {str(detail)[:160]}; "
            "provide the cached input under target/map-data, or run with --online")


def guard(event: str, args: tuple[Any, ...]) -> None:
    if OFFLINE and event in OFFLINE_REFUSED:
        raise NetworkAccessBlocked(_offline_message(event, args))
    positions = WATCHED_EVENTS.get(event)
    if positions is None or not args:
        return
    for position in positions:
        if position < len(args):
            _check(event, args[position])


def install_copy_guards() -> None:
    """Wrap the shutil copies that raise no audit event here (copy2 copies natively on Windows)."""
    for name in GUARDED_COPIES:
        real = getattr(shutil, name)

        def guarded(src: Any, dst: Any, *args: Any, _real: Any = real, _name: str = name, **kwargs: Any) -> Any:
            _check(f"shutil.{_name}", src)
            _check(f"shutil.{_name}", dst)
            return _real(src, dst, *args, **kwargs)

        # A module attribute assignment is a plain dict store; no stage has bound the originals yet.
        vars(shutil)[name] = functools.update_wrapper(guarded, real)


def main(argv: list[str] | None = None) -> None:
    global OFFLINE, CURRENT_STAGE
    ap = argparse.ArgumentParser(description="Run the independent open-data map pipeline.")
    ap.add_argument("--out-dir", type=Path, default=ROOT / "target/map-own/out")
    ap.add_argument("--pack", type=Path, default=ROOT / "target/map-own/pack")
    mode = ap.add_mutually_exclusive_group()
    mode.add_argument("--offline", action="store_true", help="no process spawning or sockets; AOWW_MAP_OFFLINE=1")
    mode.add_argument("--online", action="store_true", help="allow the stages to fetch (clears AOWW_MAP_OFFLINE)")
    args = ap.parse_args(argv)
    OFFLINE = args.offline or (not args.online and os.environ.get("AOWW_MAP_OFFLINE") == "1")
    if OFFLINE:
        os.environ["AOWW_MAP_OFFLINE"] = "1"
    elif args.online:
        os.environ.pop("AOWW_MAP_OFFLINE", None)
    args.out_dir.mkdir(parents=True, exist_ok=True)
    os.environ["AOWW_MAP_OUT"] = str(args.out_dir)
    sys.addaudithook(guard)
    install_copy_guards()
    sys.path.insert(0, str(HERE))
    t0 = time.time()
    for script, stage_args in STAGES:
        if script in OPTIONAL_STAGES and not (HERE / script).is_file():
            print(f"== {script} skipped: optional stage, script not present", flush=True)
            continue
        CURRENT_STAGE = script
        t = time.time()
        sys.argv = [str(HERE / script), *(a.format(pack=args.pack) for a in stage_args)]
        runpy.run_path(str(HERE / script), run_name="__main__")
        print(f"== {script} done in {time.time() - t:.1f}s", flush=True)
    CURRENT_STAGE = "<finished>"
    print(f"== pipeline done in {time.time() - t0:.1f}s; no access to {ROOT / 'game-data'}"
          f"{'; offline' if OFFLINE else ''}")


if __name__ == "__main__":
    main()
