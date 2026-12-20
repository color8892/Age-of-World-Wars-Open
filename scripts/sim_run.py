"""Run a pinned local executable, preserving progress and validated checkpoints."""
import argparse
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

from validation_process import heavy_lane, resource_directory

ROOT = Path(__file__).resolve().parents[1]


def execute(folder: Path, command: list[str]) -> int:
    code = 1
    try:
        with heavy_lane(resource_directory(ROOT), 1800):
            start = time.monotonic()
            with (folder / "run.log").open("wb") as log:
                code = subprocess.run(command, cwd=ROOT, stdout=log, stderr=subprocess.STDOUT).returncode
            print(f"exit={code} elapsed={time.monotonic() - start:.2f}s")
    finally:
        (folder / "exit.txt").write_text(str(code), encoding="ascii")
    return code


def main(argv):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--days", type=int, default=12, help="additional days after loading")
    parser.add_argument("--war", choices=("historical", "chaos", "none"), default="historical")
    parser.add_argument("--threads", type=int, choices=range(1, 9), default=8)
    parser.add_argument("--load", type=Path)
    parser.add_argument("--data", type=Path, help="explicit data directory, also used when resuming")
    parser.add_argument("--out-root", type=Path, help="parent of the new private run directory")
    parser.add_argument("--checkpoints", help="comma-separated steps relative to start")
    parser.add_argument("--exe", type=Path, default=ROOT / "target/iterate/aoww.exe")
    parser.add_argument("--background", action="store_true")
    args = parser.parse_args(argv)
    if args.days <= 0 or not args.exe.is_file() or (args.load and not args.load.is_file()):
        parser.error("need positive days, an existing executable and a valid input file if loading")
    if args.data is not None and not args.data.is_dir():
        parser.error("--data must be an existing directory")
    try:
        steps = sorted({int(x) for x in (args.checkpoints or str(args.days)).split(",")})
    except ValueError:
        parser.error("expected comma-separated checkpoint days")
    if not 1 <= steps[0] <= steps[-1] <= args.days:
        parser.error("checkpoint outside requested interval")
    root = args.out_root.resolve() if args.out_root else ROOT / "target/sim-runs"
    root.mkdir(parents=True, exist_ok=True)
    folder = Path(tempfile.mkdtemp(dir=root, prefix="run-"))
    exe = shutil.copy2(args.exe, folder / args.exe.name)
    command = [str(exe), "chronicle", "--war", args.war, "--days", str(args.days),
               "--threads", str(args.threads), "--checkpoints", ",".join(map(str, steps)),
               "--save", str(folder / "end.aoww")]
    if args.data:
        command += ["--game", str(args.data.resolve())]
    if args.load:
        command += ["--load", str(args.load.resolve())]
    (folder / "command.json").write_text(json.dumps(command), encoding="utf-8")
    print(folder, flush=True)
    if not args.background:
        return execute(folder, command)
    with (folder / "worker.log").open("wb") as log:
        worker = subprocess.Popen([sys.executable, str(Path(__file__).resolve()), "--worker", str(folder), *command],
                                  cwd=ROOT, stdin=subprocess.DEVNULL, stdout=log, stderr=subprocess.STDOUT,
                                  creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
    print(f"worker pid={worker.pid}")
    return 0


if __name__ == "__main__":
    if len(sys.argv) > 2 and sys.argv[1] == "--worker":
        sys.exit(execute(Path(sys.argv[2]), sys.argv[3:]))
    sys.exit(main(sys.argv[1:]))
