"""Source and data manifests, content digests and atomic JSON publication.

Split from validation.py; that module re-exports every name defined here.
"""
from __future__ import annotations

from collections import deque
from concurrent.futures import ThreadPoolExecutor
import glob
import hashlib
import json
import os
from pathlib import Path
import re
import time
import tomllib
import uuid


SCHEMA = 3

# Paths named per input when a build or test turns STALE; the total is always recorded.
STALE_CHANGE_LIMIT = 50

# Exact checkout-relative derived files, never a generic cache/gitignore policy.
DERIVED_SOURCE_FILES = frozenset(Path(".serena/cache/rust") / name for name in
    ("document_symbols.pkl", "raw_document_symbols.pkl"))

# `.claude` and `.remember` hold tool state (worktrees, hook logs and markers) that the assistant
# tooling rewrites while a run is going; they are not source and must not make a run STALE.
# The `.tmp.drive*` folders are Google Drive transfer state whose files vanish mid-scan.
EXCLUDED = {".git", "target", "game-data", "shots", "trailer", "wiki",
            "hoi4 wiki icon", "__pycache__", "node_modules", ".validation-resources", ".claude", ".remember",
            ".mypy_cache", ".ruff_cache", ".pytest_cache",
            ".tmp.driveupload", ".tmp.drivedownload"}

def digest(value):
    return hashlib.sha256(json.dumps(value, sort_keys=True, separators=(",", ":"),
                                     ensure_ascii=True).encode()).hexdigest()

def file_hash(path):
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()

def write_json(path, value, *, compact=False):
    """Atomically publish plain JSON; large receipts can omit formatting."""
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_name(path.name + "." + uuid.uuid4().hex + ".tmp")
    formatting = {"separators": (",", ":")} if compact else {"indent": 2}
    try:
        temporary.write_text(json.dumps(value, sort_keys=True, **formatting) + "\n", encoding="utf-8")
        for delay in (0.02, 0.05, 0.1, 0.2, None):
            try:
                os.replace(temporary, path)
                break
            except OSError as error:
                if delay is None or getattr(error, "winerror", None) not in (32, 33):
                    raise
                time.sleep(delay)
    finally:
        temporary.unlink(missing_ok=True)

SIMULATION_ROOTS = {"common", "history", "events", "map", "country_metadata", "script", "tutorial"}

def effective_data_scope(root, source=False, data_scope="full"):
    """DLC descriptors can mount any safe relative path: avoid guessing their grammar.

    With a registered descriptor, simulation snapshots conservatively cover the
    entire installation. Otherwise they may omit unrelated root directories.
    Match the engine inventory's root/one-pack-depth, case-insensitive discovery.
    """
    root = Path(root)
    if source or data_scope != "simulation" or not root.is_dir():
        return data_scope
    for name in ("dlc", "integrated_dlc"):
        registry = root / name
        folders = [registry]
        for folder in folders:
            if folder.is_symlink() or folder.is_junction():
                raise ValueError(f"Nested input link needs an explicit snapshot: {folder}")
            if not folder.is_dir():
                continue
            for entry in folder.iterdir():
                if entry.is_symlink() or entry.is_junction():
                    raise ValueError(f"Nested input link needs an explicit snapshot: {entry}")
                if entry.is_file() and entry.suffix.lower() == ".dlc":
                    return "full"
                if folder == registry and entry.is_dir():
                    folders.append(entry)
    return data_scope

def paths_under(root, source=False, data_scope="full"):
    root = Path(root)
    if not root.exists():
        raise ValueError(f"Missing input: {root}")
    if root.is_file():
        return [root]
    effective_scope = effective_data_scope(root, source, data_scope)
    paths = []
    for folder, dirs, files in os.walk(root, followlinks=False):
        dirs[:] = sorted(d for d in dirs if not (source and
            (d in {".git", "__pycache__", "node_modules"}
             # Local Cargo packages may create their own target/asset-cache.
             # Keep ordinary source directories named target in the snapshot.
             or (d == "target" and (Path(folder) / "Cargo.toml").is_file())
             or (Path(folder) == root and d in EXCLUDED))))
        if effective_scope == "simulation" and Path(folder) == root:
            dirs[:] = [d for d in dirs if d in SIMULATION_ROOTS | {"dlc", "integrated_dlc"}]
        for directory in dirs:
            if Path(folder, directory).is_symlink() or Path(folder, directory).is_junction():
                raise ValueError(f"Nested input link needs an explicit snapshot: {Path(folder, directory)}")
        for name in sorted(files):
            p = Path(folder, name)
            # Keep every file under DLC roots: descriptors may reference ZIPs
            # with arbitrary extensions or loose files with custom suffixes.
            # Root files (including version/checksum inputs) also remain covered.
            # Without descriptors, unrelated root directories are excluded above;
            # with descriptors their arbitrary content paths require full coverage.
            if source and p.relative_to(root) in DERIVED_SOURCE_FILES:
                continue
            if source and (name in EXCLUDED or p.suffix in {".aoww", ".log", ".pyc"} or name == "aoww-settings.txt"):
                continue
            if p.is_symlink():
                raise ValueError(f"Linked input needs an explicit snapshot: {p}")
            paths.append(p)
    return sorted(paths)

def manifest(root, source=False, data_scope="full", hash_workers=4, metrics=None):
    """Content identity plus observations to detect ordinary edit/restore during a run."""
    if not isinstance(hash_workers, int) or not 1 <= hash_workers <= 64:
        raise ValueError("Hash worker count must be between 1 and 64")
    started = time.perf_counter()
    root = Path(root)
    reported_root = str(root.resolve())
    if os.name == "nt":
        # A valid derived cache can contain paths beyond Win32's legacy limit.
        # Use the extended namespace for I/O while preserving the public input
        # identity and relative names used by existing receipts.
        absolute = os.path.abspath(root)
        if not absolute.startswith("\\\\?\\"):
            absolute = "\\\\?\\UNC\\" + absolute[2:] if absolute.startswith("\\\\") else "\\\\?\\" + absolute
        root = Path(absolute)
    effective_scope = effective_data_scope(root, source, data_scope)
    paths = paths_under(root, source, effective_scope)
    def dlc_directories():
        dlc = root / "dlc"
        return sorted(p.relative_to(root).as_posix() for p in dlc.iterdir() if p.is_dir()) if dlc.is_dir() and not source else []
    directories = dlc_directories()
    # Data directory timestamps also catch ordinary add/remove-and-restore
    # edits. Source directories are excluded: Cargo creates ignored outputs.
    observed_dirs = sorted({root, *(p.parent for p in paths), *(root / d for d in directories)}) if root.is_dir() and not source else []
    directory_observations = [[str(p.relative_to(root)), p.stat().st_mtime_ns, p.stat().st_ino] for p in observed_dirs]
    read_started = time.perf_counter()
    def read_input(p):
        before = p.stat()
        sha = file_hash(p)
        after = p.stat()
        stat = lambda s: (s.st_size, s.st_mtime_ns, s.st_ctime_ns, s.st_ino)
        if stat(before) != stat(after):
            raise ValueError(f"Input changed while hashing: {p}")
        relative = p.name if root.is_file() else p.relative_to(root).as_posix()
        return [relative, before.st_size, sha], [relative, *stat(before)]
    rows, observations = [], []
    workers = min(hash_workers, max(len(paths), 1))
    if workers == 1:
        for p in paths:
            row, observation = read_input(p)
            rows.append(row)
            observations.append(observation)
    else:
        # Keep file order and a bounded queue. Every byte is still read on every
        # snapshot; metadata never substitutes for a content hash.
        with ThreadPoolExecutor(max_workers=workers) as pool:
            remaining = iter(paths)
            pending = deque()
            for _ in range(workers * 4):
                p = next(remaining, None)
                if p is None:
                    break
                pending.append(pool.submit(read_input, p))
            while pending:
                row, observation = pending.popleft().result()
                rows.append(row)
                observations.append(observation)
                p = next(remaining, None)
                if p is not None:
                    pending.append(pool.submit(read_input, p))
    verify_started = time.perf_counter()
    if paths != paths_under(root, source, data_scope):
        raise ValueError(f"Input membership changed while hashing: {root}")
    if directories != dlc_directories():
        raise ValueError(f"DLC directory membership changed while hashing: {root}")
    if directory_observations != [[str(p.relative_to(root)), p.stat().st_mtime_ns, p.stat().st_ino] for p in observed_dirs]:
        raise ValueError(f"Input directory changed while hashing: {root}")
    if metrics is not None:
        metrics.update(workers=workers, files=len(rows), bytes=sum(r[1] for r in rows),
            scan_seconds=read_started - started, read_seconds=verify_started - read_started,
            verify_seconds=time.perf_counter() - verify_started,
            total_seconds=time.perf_counter() - started)
    result = {"root": reported_root, "sha256": digest([rows, directories]) if directories else digest(rows), "files": rows,
              "observations": observations, "directory_observations": directory_observations, "data_scope": data_scope, "directories": directories}
    if data_scope == "simulation":
        result["effective_data_scope"] = effective_scope
    return result

def content_identity(m):
    """What a manifest's content is, without its rows: `sha256` already commits to every one."""
    identity = {k: m[k] for k in ("root", "sha256", "data_scope", "effective_data_scope", "directories") if k in m}
    if "files" in m:
        identity["file_count"] = len(m["files"])
    return identity

def snapshot_record(m):
    """The serialized form of a manifest. STALE comparisons keep using the raw manifest."""
    record = content_identity(m)
    for key in ("observations", "directory_observations"):
        if key in m:
            record[key + "_sha256"] = digest(m[key])
    return record

def _path_states(m):
    """Everything a raw manifest says about each path; directories end in a slash."""
    states = {}
    for key in ("files", "observations"):
        for name, *values in m.get(key, ()):
            states.setdefault(name, []).append(values)
    for name, *values in m.get("directory_observations", ()):
        states.setdefault(Path(name).as_posix() + "/", []).append(values)
    for name in m.get("directories", ()):
        states.setdefault(name + "/", []).append("listed")
    return states

def manifest_changes(before, after):
    """Added, removed and changed paths between two raw manifests, bounded, with the total."""
    old, new = _path_states(before), _path_states(after)
    differing = sorted(name for name in old.keys() | new.keys() if old.get(name) != new.get(name))
    changes = {"total": len(differing), "added": [], "removed": [], "changed": []}
    for name in differing[:STALE_CHANGE_LIMIT]:
        changes["added" if name not in old else "removed" if name not in new else "changed"].append(name)
    return changes

def stale_changes(before, after):
    """`manifest_changes` for each input of two raw snapshots; unchanged inputs are left out."""
    def by_input(snapshot):
        inputs = {}
        for key, value in snapshot.items():
            if isinstance(value, list):
                inputs.update((f"{key}:{m['root']}", m) for m in value)
            elif value is not None:
                inputs[key] = value
        return inputs
    old, new = by_input(before), by_input(after)
    changes = {key: manifest_changes(old.get(key, {}), new.get(key, {})) for key in sorted(old.keys() | new.keys())}
    return {key: value for key, value in changes.items() if value["total"]}

def _rust_input_references(text, *, need_module_code=False):
    """Recognize literal inputs without interpreting Rust module layout."""
    if not need_module_code and "include" not in text and not ("#" in text and "path" in text):
        return [], ""
    tokens = re.compile(r'(?P<raw>(?:br|r)(?P<hash>#{0,255})".*?"(?P=hash))|"(?:\\.|[^"\\])*"'
        r"|'(?:\\(?:x[0-9a-fA-F]{2}|u\{[0-9a-fA-F_]+\}|.)|[^'\\\r\n])'|//[^\n]*|/\*", re.S)
    code, comments, cursor = [], [], 0
    while match := tokens.search(text, cursor):
        start, end = match.span()
        value = match.group()
        if value == "/*":
            depth = 1
            for marker in re.finditer(r"/\*|\*/", text[end:]):
                depth += 1 if marker.group() == "/*" else -1
                if depth == 0:
                    end += marker.end()
                    break
            if depth:
                raise ValueError("Unterminated Rust input comment")
            value = text[start:end]
        blank = re.sub(r"[^\n]", " ", value)
        code.extend((text[cursor:start], blank))
        comments.extend((text[cursor:start], blank if value.startswith(("//", "/*")) else value))
        cursor = end
    code.append(text[cursor:]); comments.append(text[cursor:])
    code, comments = "".join(code), "".join(comments)
    references = []
    for attr in re.finditer(r"#\s*\[[^\]]*\]", code):
        if not re.search(r"\bpath\b", attr.group()):
            continue
        literal = re.fullmatch(r'#\s*\[\s*path\s*=\s*"([^"\\\r\n]+)"\s*\]', comments[attr.start():attr.end()])
        if literal is None:
            raise ValueError("Unsupported Rust path input; require a plain literal")
        references.append(("path", literal[1]))
    for macro in re.finditer(r"\b(include(?:_str|_bytes)?)\s*!", code):
        literal = re.match(r'\s*\(\s*"([^"\\\r\n]+)"\s*,?\s*\)', comments[macro.end():])
        if literal is None:
            raise ValueError("Unsupported Rust include input; require a plain literal")
        references.append((macro[1], literal[1]))
    return references, code

def compilation_manifest(root, package="aoww", *, _source_snapshot=None):
    """Project package-owned Rust plus explicit inputs from a fresh full snapshot.

    All cfg branches, tests and orphan Rust files in each local package remain
    covered. Build scripts keep the full captured source and still require
    callers to declare external compiler inputs with --compile-input.
    """
    root = Path(root).resolve()
    source = dict(source_manifest(root) if _source_snapshot is None else _source_snapshot)
    captured = {row[0] for row in source["files"]}
    captured_paths = {name: root / name for name in captured}
    by_basename = {}
    for name, path in captured_paths.items():
        by_basename.setdefault(path.name, set()).add(name)
    manifests = {captured_paths[name]: tomllib.loads(captured_paths[name].read_text(encoding="utf-8"))
                 for name in by_basename.get("Cargo.toml", ())}
    package_roots, visited, explicit_sources = set(), set(), set()
    wide = False

    def local_package(path):
        nonlocal wide
        if path in visited:
            return
        visited.add(path)
        if path not in manifests:
            raise ValueError("Missing captured local Cargo manifest: " + str(path))
        config = manifests[path]
        owner = path.parent
        package_roots.add(owner)
        targets = [config.get("lib", {}), *[t for kind in ("bin", "test", "bench", "example") for t in config.get(kind, [])]]
        for target in targets:
            if "path" not in target:
                continue
            if not isinstance(target["path"], str):
                wide = True
                continue
            declared = (owner / target["path"]).resolve()
            if not declared.is_relative_to(root):
                raise ValueError("External Cargo source is not snapshotted")
            relative = declared.relative_to(root).as_posix()
            if relative not in captured:
                raise ValueError("Missing captured Cargo source: " + relative)
            explicit_sources.add(relative)
        build = config.get("package", {}).get("build")
        if isinstance(build, str):
            declared = (owner / build).resolve()
            if not declared.is_relative_to(root):
                raise ValueError("External build source is not snapshotted")
            relative = declared.relative_to(root).as_posix()
            if relative not in captured:
                raise ValueError("Missing captured build source: " + relative)
            explicit_sources.add(relative)
        if (owner / "build.rs").exists() or build not in (None, False):
            wide = True
        workspace = config.get("package", {}).get("workspace")
        if isinstance(workspace, str) and not (owner / workspace).resolve().is_relative_to(root):
            raise ValueError("External workspace is not snapshotted")
        if workspace is not None:
            wide = True  # Explicit workspace relocation needs a separate resolver.
        for table in [config, *config.get("target", {}).values()]:
            for kind in ("dependencies", "dev-dependencies", "build-dependencies"):
                for alias, spec in table.get(kind, {}).items():
                    base = owner
                    if isinstance(spec, dict) and spec.get("workspace"):
                        workspaces = [p for p in (owner, *owner.parents)
                            if p / "Cargo.toml" in manifests and "workspace" in manifests[p / "Cargo.toml"]]
                        inherited = manifests[workspaces[0] / "Cargo.toml"]["workspace"].get("dependencies", {}).get(alias) if workspaces else None
                        if inherited is None or "path" in spec or (isinstance(inherited, dict) and inherited.get("workspace")):
                            wide = True
                            continue
                        spec = inherited
                        base = workspaces[0]
                    if isinstance(spec, dict) and "path" in spec:
                        if not isinstance(spec["path"], str):
                            wide = True
                            continue
                        target = (base / spec["path"] / "Cargo.toml").resolve()
                        if not target.is_relative_to(root):
                            raise ValueError("External local Cargo path is not snapshotted")
                        local_package(target)

    def override_paths(value, base):
        # Do not resolve registry replacement semantics; only prevent a local
        # override from escaping the captured source behind a wide fallback.
        if isinstance(value, dict):
            if "path" in value:
                if not isinstance(value["path"], str):
                    raise ValueError("Unsupported Cargo source override path")
                target = (base / value["path"] / "Cargo.toml").resolve()
                if not target.is_relative_to(root) or target not in manifests:
                    raise ValueError("Cargo source override is not snapshotted")
                local_package(target)
            for child in value.values():
                override_paths(child, base)
        elif isinstance(value, list):
            for child in value:
                override_paths(child, base)

    for path, config in manifests.items():
        for key in ("patch", "replace"):
            if key in config:
                wide = True
                override_paths(config[key], path.parent)
    # The local file is reachable only through the tracked config's optional include,
    # so it is held to the same rules (its bytes are already part of the snapshot).
    local_include = [{"path": "config.local.toml", "optional": True}]
    root_configs = {os.path.normcase(name) for name in
                    (".cargo/config", ".cargo/config.toml", ".cargo/config.local.toml")}
    for name in captured:
        if os.path.normcase(name) in root_configs:
            config = tomllib.loads((root / name).read_text(encoding="utf-8-sig"))
            if os.path.normcase(name) == os.path.normcase(".cargo/config.toml") and config.get("include") == local_include:
                del config["include"]
            if any(key in config for key in ("paths", "patch", "replace", "source", "include")):
                raise ValueError("Unsupported captured Cargo source override configuration: " + name)
    if package != "aoww":
        selected = [p for p, config in manifests.items() if config.get("package", {}).get("name") == package]
        if len(selected) != 1:
            raise ValueError(f"Unknown or ambiguous local package: {package}")
        local_package(selected[0])
    rust = {name for name, path in captured_paths.items() if path.suffix == ".rs" and
            (wide or package == "aoww" or any(path.is_relative_to(owner) for owner in package_roots))}
    rust.update(explicit_sources)
    pending, scanned, embedded = list(rust), set(), set()
    while pending:
        name = pending.pop()
        if name in scanned:
            continue
        scanned.add(name)
        path = captured_paths[name]
        owners = [owner for owner in package_roots if path.is_relative_to(owner)]
        references, code = _rust_input_references(path.read_text(encoding="utf-8"),
            need_module_code=package != "aoww" and not owners)
        if package != "aoww" and not owners and re.search(r"\bmod\b", code):
            wide = True  # Do not infer the external module base, or skip input guards.
            additional = {p for p, item in captured_paths.items() if item.suffix == ".rs"} - rust
            rust.update(additional); pending.extend(additional)
        for kind, literal in references:
            target = (path.parent / literal).resolve()
            if not target.is_relative_to(root):
                raise ValueError("External Rust input is not snapshotted")
            relative = target.relative_to(root).as_posix()
            if relative not in captured:
                # Inside an inline module rustc resolves #[path] from a deeper directory than
                # the file's own; accept it only when a captured file matches the literal's tail.
                parts = Path(literal).parts
                while parts and parts[0] in (".", ".."):
                    parts = parts[1:]
                tail = "/".join(parts)
                if kind != "path" or not tail or not any(
                        name == tail or name.endswith("/" + tail) for name in captured):
                    raise ValueError("Missing captured Rust input: " + literal)
            if kind == "path":
                # #[path] inside inline modules can have another base directory.
                # Keep every same-name candidate within the owner, or globally
                # when a literal can leave it; never choose a decoy file alone.
                owner = max(owners, key=lambda p: len(p.parts)) if owners else path.parent
                scope = owner if target.is_relative_to(owner) else root
                candidates = {p for p in by_basename.get(Path(literal).name, ()) if captured_paths[p].is_relative_to(scope)}
                if not candidates:
                    raise ValueError("Missing captured Rust path input: " + literal)
                rust.update(candidates); pending.extend(candidates)
            else:
                embedded.add(relative)
                if kind == "include":
                    rust.add(relative); pending.append(relative)
    if wide:
        return source
    def compiled(relative):
        p = captured_paths[relative]
        return (relative in rust or p.suffix == ".wgsl" or p.name in
                {"Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "rust-toolchain"}
                or os.path.normcase(relative).startswith(os.path.normcase(".cargo/")) or relative in embedded)
    source["files"] = [row for row in source["files"] if compiled(row[0])]
    source["observations"] = [row for row in source["observations"] if compiled(row[0])]
    source["sha256"] = digest(source["files"])
    return source

def _reject_derived_source_reference(path, text, root):
    """Conservative literal guard, not a Rust parser or computed-input resolver.

    Inspect string literals even in comments/ordinary strings: a false positive
    rejects the snapshot instead of silently dropping an explicit compiler input.
    Path suffixes also cover ambiguous inline-module relative bases.
    """
    literals = r'r(?P<hashes>#{0,255})"(?P<raw>.*?)"(?P=hashes)|"(?P<normal>(?:\\.|[^"\\\r\n])*)"'
    for match in re.finditer(literals, text, re.S):
        value = match['raw'] if match['raw'] is not None else match['normal']
        if match['normal'] is not None and "\\" in value and re.search(
                r'(?:include(?:_str|_bytes)?!\s*\(\s*|#\s*\[\s*path\s*=\s*)$', text[:match.start()]):
            raise ValueError(f"Escaped Rust path literal unsupported with excluded derived cache: {path}")
        value = value.replace('\\', '/')
        literal = Path(value)
        # Non-path literals (e.g. multiline UI text) cannot be these exact files.
        if '\x00' in value or '\n' in value or '\r' in value:
            continue
        # Normalize lexically without guessing an inline module's base directory.
        parts = []
        for part in literal.parts:
            if part == ".":
                continue
            if part == ".." and parts and parts[-1] not in {"..", literal.anchor}:
                parts.pop()
            else:
                parts.append(part)
        suffix_match = any(len(parts) >= len(excluded.parts)
            and Path(*parts[-len(excluded.parts):]) == excluded for excluded in DERIVED_SOURCE_FILES)
        if suffix_match:
            raise ValueError(f"Explicit Rust literal references excluded derived cache: {path}: {value}")
        if literal.name not in {excluded.name for excluded in DERIVED_SOURCE_FILES}:
            continue
        try:
            relative = (path.parent / literal).resolve().relative_to(root)
        except (ValueError, OSError):
            continue
        if relative in DERIVED_SOURCE_FILES:
            raise ValueError(f"Explicit Rust literal references excluded derived cache: {path}: {value}")

def source_manifest(root):
    # Conservative whole-checkout scan: covers future workspace directories,
    # build scripts, shaders, embedded assets and untracked acceptance scripts.
    m = manifest(root, source=True)
    for required in ("Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "src/main.rs"):
        if not any(row[0] == required for row in m["files"]):
            raise ValueError(f"Missing required source: {required}")
    # An external local crate would escape this source snapshot. Refuse it until
    # the workspace/declared inputs are brought into the captured checkout.
    root = Path(root).resolve()
    captured = {row[0] for row in m["files"]}
    for relative in captured:
        path = root / relative
        if path.name == "Cargo.toml":
            config = tomllib.loads(path.read_text(encoding="utf-8"))
            for member in config.get("workspace", {}).get("members", []):
                declared = (path.parent / member).resolve()
                if not declared.is_relative_to(root):
                    raise ValueError(f"External workspace member is not snapshotted: {declared}")
                for match in glob.glob(str(path.parent / member)):
                    if not Path(match).resolve().is_relative_to(root):
                        raise ValueError(f"External workspace member link is not snapshotted: {match}")
            def inspect(value):
                if isinstance(value, dict):
                    if isinstance(value.get("path"), str):
                        declared = (path.parent / value["path"]).resolve()
                        if not declared.is_relative_to(root):
                            raise ValueError(f"External local Cargo path is not snapshotted: {declared}")
                    for child in value.values():
                        inspect(child)
                elif isinstance(value, list):
                    for child in value:
                        inspect(child)
            inspect(config)
        if path.suffix == ".rs":
            text = path.read_text(encoding="utf-8")
            _reject_derived_source_reference(path, text, root)
            for included in re.findall(r'include_(?:str|bytes)!\s*\(\s*"([^"\n]+)"', text):
                included_path = (path.parent / included).resolve()
                if not included_path.is_relative_to(root) or included_path.relative_to(root).as_posix() not in captured:
                    raise ValueError(f"Embedded input is missing from source manifest: {included_path}")
    return m

def external_config(root):
    candidates = []
    for ancestor in (Path(root), *Path(root).parents):
        # config.local.toml: an enclosing checkout's config includes it for nested worktrees too.
        candidates.extend(ancestor / ".cargo" / name for name in ("config", "config.toml", "config.local.toml"))
        candidates.extend(ancestor / name for name in ("rust-toolchain", "rust-toolchain.toml"))
    cargo_home = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))
    candidates.extend(cargo_home / name for name in ("config", "config.toml"))
    return [[str(p), file_hash(p) if p.is_file() else None] for p in sorted(set(candidates))]
