"""Check repository hygiene invariants such as CI toolchain synchronization."""
from __future__ import annotations

import argparse
import json
from pathlib import Path
import re
import sys
import tomllib


def read_toolchain_channel(root: Path) -> tuple[str | None, list[dict]]:
    """Read `[toolchain].channel` from `rust-toolchain.toml`."""
    path = root / "rust-toolchain.toml"
    if not path.is_file():
        return None, [{"file": "rust-toolchain.toml", "rule": "rust-toolchain.toml is required"}]
    try:
        data = tomllib.loads(path.read_text(encoding="utf-8"))
    except tomllib.TOMLDecodeError as exc:
        return None, [{"file": "rust-toolchain.toml", "rule": f"invalid TOML: {exc}"}]
    channel = data.get("toolchain", {}).get("channel")
    if not isinstance(channel, str) or not channel.strip():
        return None, [{"file": "rust-toolchain.toml", "rule": "[toolchain].channel must be a non-empty string"}]
    return channel.strip(), []


def find_ci_toolchains(workflow_path: Path) -> list[tuple[int, str]]:
    """Extract `(line_number, toolchain)` pairs from a GitHub Actions workflow YAML."""
    matches = []
    for lineno, raw in enumerate(workflow_path.read_text(encoding="utf-8").splitlines(), start=1):
        # Ignore YAML full-line comments and inline comments.
        stripped = re.sub(r"\s+#.*$", "", raw).strip()
        if not stripped or stripped.startswith("#"):
            continue
        match = re.match(r'^toolchain:\s*["\']?([^"\'\s#]+)["\']?$', stripped)
        if match:
            matches.append((lineno, match.group(1)))
    return matches


def check_toolchain_sync(root: Path) -> dict:
    """Verify every CI workflow `toolchain:` matches `rust-toolchain.toml`."""
    root = root.resolve()
    channel, violations = read_toolchain_channel(root)
    workflows_dir = root / ".github" / "workflows"
    workflows = sorted([*workflows_dir.glob("*.yml"), *workflows_dir.glob("*.yaml")]) if workflows_dir.is_dir() else []

    pins = []
    for wf in workflows:
        rel = str(wf.relative_to(root))
        for lineno, version in find_ci_toolchains(wf):
            pins.append({"file": rel, "line": lineno, "toolchain": version})
            if channel is not None and version != channel:
                violations.append(
                    {
                        "file": rel,
                        "line": lineno,
                        "expected": channel,
                        "actual": version,
                        "rule": "CI Rust toolchain version must match rust-toolchain.toml",
                    }
                )

    if not pins:
        violations.append(
            {
                "file": ".github/workflows",
                "rule": "at least one CI workflow toolchain pin must be present",
            }
        )

    return {
        "state": "PASS" if not violations else "FAIL",
        "rust_toolchain_toml": channel,
        "ci_toolchains": pins,
        "violations": violations,
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Check CI/toolchain hygiene invariants.")
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[1])
    args = parser.parse_args(argv)
    report = check_toolchain_sync(args.root)
    print(json.dumps(report, ensure_ascii=False))
    return 1 if report["violations"] else 0


if __name__ == "__main__":
    sys.exit(main())
