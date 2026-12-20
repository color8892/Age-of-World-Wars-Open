"""Explicit daily Cargo intermediate paths and read-only ownership validation.

Ambient Cargo paths are observations, never authority for destructive maintenance.
"""
from __future__ import annotations

import json
import os
from pathlib import Path
import stat
import tomllib

MARKER = ".aoww-cache-owner.json"
# Subdirectory of a target/build directory that holds the check-only (parallel frontend) cache.
CHECK_CACHE = "check-par"


def _no_links(path):
    for current in (path, *path.parents):
        try:
            info = current.lstat()
        except FileNotFoundError:
            continue
        if stat.S_ISLNK(info.st_mode) or getattr(info, "st_file_attributes", 0) & 0x400:
            raise ValueError(f"build directory contains a symlink or junction: {current}")


def _literal(root, value):
    raw = os.fspath(value)
    if not isinstance(raw, str) or not raw.strip() or "{" in raw or "}" in raw:
        raise ValueError("--build-dir requires a nonempty literal path without Cargo template braces")
    workspace = Path(os.path.abspath(root))
    _no_links(workspace)
    workspace = workspace.resolve(strict=True)
    path = Path(raw)
    path = Path(os.path.abspath(path if path.is_absolute() else workspace / path))
    _no_links(path)
    path = path.resolve()
    if path == Path(path.anchor) or path == workspace:
        raise ValueError("build directory cannot be a drive root or workspace root")
    try:
        info = path.lstat()
    except FileNotFoundError:
        pass
    else:
        if not stat.S_ISDIR(info.st_mode):
            raise ValueError(f"build directory is not a directory: {path}")
    return workspace, path


def _owner(workspace, path):
    marker = path / MARKER
    _no_links(marker)
    try:
        info = marker.lstat()
    except FileNotFoundError:
        return False
    if not stat.S_ISREG(info.st_mode):
        raise ValueError(f"cache owner marker is not a regular file: {marker}")
    try:
        owner = json.loads(marker.read_text(encoding="utf-8"))
    except (ValueError, UnicodeError) as error:
        raise ValueError(f"invalid cache owner marker: {marker}") from error
    if (not isinstance(owner, dict) or type(owner.get("schema")) is not int or owner["schema"] != 1
            or not isinstance(owner.get("workspace"), str) or Path(owner["workspace"]) != workspace
            or not isinstance(owner.get("build_dir"), str) or Path(owner["build_dir"]) != path):
        raise ValueError(f"cache owner marker does not match workspace/build directory: {marker}")
    return True


def local_build_dir(root):
    """`build.build-dir` from this checkout's git-ignored Cargo config, or None.

    Only for placing caches next to the configured intermediates; never authority
    for deletion. Relative values are relative to the checkout, as Cargo reads them.
    """
    try:
        text = (Path(root) / ".cargo" / "config.local.toml").read_text(encoding="utf-8-sig")
    except FileNotFoundError:
        return None
    build = tomllib.loads(text).get("build", {})
    value = build.get("build-dir") if isinstance(build, dict) else build
    if value is None:
        return None
    if not isinstance(value, str):
        raise ValueError("config.local.toml: build.build-dir must be a string in a [build] table")
    return value if value.startswith("{") else str(Path(root) / value)


def foreign_build_dir(root, *, environ=None):
    """Why this checkout must not build where its local Cargo config points, or None.

    Cargo judges freshness by file times and names artifacts by paths relative to the
    workspace, so two checkouts that share a build directory can run each other's
    binaries. This happens when `.cargo/config.local.toml` is copied into a worktree.
    """
    env = os.environ if environ is None else environ
    try:
        text = (Path(root) / ".cargo" / "config.local.toml").read_text(encoding="utf-8-sig")
    except FileNotFoundError:
        return None
    build = tomllib.loads(text).get("build")
    if not isinstance(build, dict):
        return None
    workspace = Path(root).resolve()
    for key, variable in (("build-dir", "CARGO_BUILD_BUILD_DIR"), ("target-dir", "CARGO_TARGET_DIR")):
        value = build.get(key)
        if variable in env or not isinstance(value, str) or "{" in value:
            continue
        marker = workspace / value / MARKER  # an absolute value replaces the workspace
        try:
            owner = json.loads(marker.read_text(encoding="utf-8"))["workspace"]
        except (OSError, ValueError, KeyError, TypeError):
            continue
        if isinstance(owner, str) and Path(owner) != workspace:
            return (f"build.{key} in .cargo/config.local.toml belongs to another checkout ({owner}). "
                    "Sharing it can run that checkout's binaries. Remove the [build] table from this "
                    f"checkout's copy, or point it at a directory of its own (marker: {marker}).")
    return None


def select_build_dir(root, cli_value=None, *, environ=None):
    """Select without mkdir/claim; ambient values (including templates) stay raw.

    A null value means Cargo's effective default/config has not been inspected.
    CLI literals are workspace-relative, canonicalized and checked for links.
    """
    env = os.environ if environ is None else environ
    if cli_value is not None:
        _, path = _literal(root, cli_value)
        value, source = str(path), "cli"
    elif "CARGO_BUILD_BUILD_DIR" in env:
        value, source = env["CARGO_BUILD_BUILD_DIR"], "environment"
    else:
        value, source = None, "cargo-default-or-config"
    return {"source": source, "value": value, "environment_value": value}


def validate_owned(root, path):
    """Read-only, fail-closed validation for explicitly requested maintenance.

    Only the legacy workspace/target directory may lack an owner marker.
    Never reads Cargo environment/config and never creates a path or marker.
    """
    workspace, path = _literal(root, path)
    info = path.lstat()  # Missing paths and all unexpected I/O errors fail closed.
    if not stat.S_ISDIR(info.st_mode):
        raise ValueError(f"build directory is not a directory: {path}")
    if not _owner(workspace, path) and path != workspace / "target":
        raise ValueError(f"build directory has no matching owner marker: {path}")
    return path


def claim_build_dir(root, path):
    """Claim only a new/empty directory, or validate an existing owned one.

    Existing markers are never overwritten, including benchmark-specific fields.
    Call only while holding the workspace heavy lane; it is not a writer lease
    against unrelated processes changing an external directory concurrently.
    """
    workspace, path = _literal(root, path)
    if _owner(workspace, path):
        return validate_owned(workspace, path)
    if path == workspace / "target":
        path.mkdir(parents=True, exist_ok=True)
        return validate_owned(workspace, path)
    try:
        path.lstat()
    except FileNotFoundError:
        path.mkdir(parents=True)
    else:
        if next(path.iterdir(), None) is not None:
            raise ValueError(f"refusing to claim an unknown nonempty build directory: {path}")
    _no_links(path)
    marker = path / MARKER
    with marker.open("x", encoding="utf-8") as writer:
        json.dump({"schema": 1, "workspace": str(workspace), "build_dir": str(path)}, writer, indent=2)
        writer.write("\n")
    return validate_owned(workspace, path)
