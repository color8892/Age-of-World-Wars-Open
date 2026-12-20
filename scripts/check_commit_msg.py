"""Validate commit messages to enforce a subject line, blank separator, and non-empty body."""
from __future__ import annotations

import argparse
from pathlib import Path
import subprocess
import sys

AUTO_PREFIXES = ("Merge ", 'Revert "', "fixup! ", "squash! ", "amend! ")
SCISSOR_LINE = "# ------------------------ >8 ------------------------"


def clean_commit_lines(text: str) -> list[str]:
    """Strip Git scissor diff blocks, `#` comments, and surrounding blank lines."""
    raw_lines = text.splitlines()
    kept = []
    for line in raw_lines:
        if line == SCISSOR_LINE:
            break
        if line.lstrip().startswith("#"):
            continue
        kept.append(line.rstrip())
    while kept and not kept[0].strip():
        kept.pop(0)
    while kept and not kept[-1].strip():
        kept.pop()
    return kept


def validate_commit_message(text: str) -> list[str]:
    """Return a list of policy error strings; empty list means valid."""
    lines = clean_commit_lines(text)
    if not lines:
        return ["commit message must not be empty"]

    subject = lines[0].strip()
    if subject.startswith(AUTO_PREFIXES):
        return []

    errors = []
    if len(lines) < 3:
        errors.append("commit message must include a blank line and a non-empty body after the subject")
        return errors

    if lines[1].strip() != "":
        errors.append("second line of commit message must be blank to separate subject from body")

    body_lines = [line for line in lines[2:] if line.strip()]
    if not body_lines:
        errors.append("commit message body must not be empty")

    return errors


def check_rev_range(root: Path, rev_range: str) -> list[dict]:
    """Validate every commit reachable in `rev_range` (e.g. `base..head`)."""
    proc = subprocess.run(
        ["git", "rev-list", rev_range],
        cwd=root,
        capture_output=True,
        text=True,
        encoding="utf-8",
    )
    if proc.returncode != 0:
        return [{"rev_range": rev_range, "errors": [proc.stderr.strip() or "git rev-list failed"]}]

    failures = []
    for sha in [line.strip() for line in proc.stdout.splitlines() if line.strip()]:
        msg_proc = subprocess.run(
            ["git", "log", "-1", "--format=%B", sha],
            cwd=root,
            capture_output=True,
            text=True,
            encoding="utf-8",
        )
        if msg_proc.returncode != 0:
            failures.append({"sha": sha, "errors": [msg_proc.stderr.strip() or "git log failed"]})
            continue
        errors = validate_commit_message(msg_proc.stdout)
        if errors:
            subject = (msg_proc.stdout.splitlines() or [""])[0].strip()
            failures.append({"sha": sha[:12], "subject": subject, "errors": errors})
    return failures


def install_hook(root: Path) -> Path:
    """Install a local `.git/hooks/commit-msg` hook invoking this script."""
    hook_path = root / ".git" / "hooks" / "commit-msg"
    if not hook_path.parent.is_dir():
        raise RuntimeError(f"git hooks directory not found: {hook_path.parent}")
    hook_path.write_text(
        '#!/bin/sh\nexec python scripts/check_commit_msg.py --file "$1"\n',
        encoding="utf-8",
    )
    return hook_path


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Enforce subject + blank line + body in commit messages.")
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("message_file", nargs="?", type=Path, help="Path to COMMIT_EDITMSG when run as a hook")
    group.add_argument("--file", type=Path, dest="flag_file", help="Path to a commit message file to check")
    group.add_argument("--rev-range", help="Git revision range (e.g. BASE..HEAD) to check")
    group.add_argument("--install-hook", action="store_true", help="Install into .git/hooks/commit-msg")
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[1])
    args = parser.parse_args(argv)

    root = args.root.resolve()
    if args.install_hook:
        hook_path = install_hook(root)
        print(f"installed commit-msg hook: {hook_path}")
        return 0

    if args.rev_range:
        failures = check_rev_range(root, args.rev_range)
        if failures:
            for item in failures:
                print(f"commit-msg check failed for {item}:", file=sys.stderr)
            return 1
        print(f"commit-msg check: PASS ({args.rev_range})")
        return 0

    target = args.flag_file or args.message_file
    assert target is not None
    text = target.read_text(encoding="utf-8")
    errors = validate_commit_message(text)
    if errors:
        for err in errors:
            print(f"commit-msg error: {err}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
