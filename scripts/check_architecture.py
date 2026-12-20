"""Check the independent core dependency graph and the GUI query boundary."""
import argparse
import json
from pathlib import Path
import subprocess
import re
import tomllib


FORBIDDEN = {"wgpu", "wgpu-core", "wgpu-hal", "winit", "minifb", "pollster",
             "accesskit", "accesskit_winit", "bytemuck", "glam", "png", "aoww-assets", "aoww-audio",
             "cpal", "lewton", "mimalloc", "aoww", "aoww-query"}

LEAF_EDGES = {
    'aoww-assets': {'aoww-data', 'aoww-mount', 'aoww-script', 'aoww-types'},
    'aoww-profile': set(),
    'aoww-audio': {'aoww-data', 'aoww-script', 'aoww-types'},
    'aoww-mount': {'aoww-data'},
    'aoww-types': set(),
    'aoww-script': set(),
    'aoww-script-ops': {'aoww-script'},
    'aoww-save': {'aoww-types'},
    'aoww-save-io': {'aoww-data', 'aoww-save'},
    'aoww-rules': set(),
    'aoww-economy': {'aoww-types', 'aoww-save', 'aoww-logistics'},
    'aoww-diplomacy': {'aoww-save', 'aoww-types'},
    'aoww-country': {'aoww-save', 'aoww-types'},
    'aoww-intel': {'aoww-save', 'aoww-logistics', 'aoww-types', 'aoww-data', 'aoww-script'},
    'aoww-logistics': {'aoww-save', 'aoww-types', 'aoww-rules'},
    'aoww-air-combat': {'aoww-types'},
    'aoww-data': {'aoww-types', 'aoww-script'},
    'aoww-tactics': {'aoww-types', 'aoww-script', 'aoww-save', 'aoww-data'},
    'aoww-operatives': {'aoww-script', 'aoww-types'},
    'aoww-air-service': {'aoww-data', 'aoww-script', 'aoww-save'},
    'aoww-navy': {'aoww-data', 'aoww-save', 'aoww-script', 'aoww-types'},
    'aoww-world': {
        'aoww-air-combat', 'aoww-air-service', 'aoww-country', 'aoww-data',
        'aoww-diplomacy', 'aoww-economy', 'aoww-intel', 'aoww-logistics',
        'aoww-navy', 'aoww-operatives', 'aoww-rules', 'aoww-save',
        'aoww-script', 'aoww-tactics', 'aoww-types',
    },
    'aoww-sim-intel': {
        'aoww-country', 'aoww-data', 'aoww-diplomacy', 'aoww-economy',
        'aoww-intel', 'aoww-logistics', 'aoww-navy', 'aoww-operatives',
        'aoww-rules', 'aoww-save', 'aoww-script', 'aoww-types', 'aoww-world',
    },
    'aoww-sim-economy': {
        'aoww-profile',
        'aoww-air-service', 'aoww-country', 'aoww-data', 'aoww-diplomacy', 'aoww-economy',
        'aoww-logistics', 'aoww-navy', 'aoww-rules', 'aoww-script', 'aoww-types', 'aoww-world',
    },
    'aoww-sim-politics': {
        'aoww-country', 'aoww-data', 'aoww-diplomacy', 'aoww-economy',
        'aoww-logistics', 'aoww-rules', 'aoww-save', 'aoww-script',
        'aoww-types', 'aoww-world',
    },
    'aoww-sim-naval-air': {
        'aoww-air-combat', 'aoww-air-service', 'aoww-country', 'aoww-data',
        'aoww-diplomacy', 'aoww-economy', 'aoww-logistics', 'aoww-navy',
        'aoww-rules', 'aoww-save', 'aoww-script', 'aoww-tactics',
        'aoww-types', 'aoww-world',
    },
    'aoww-world-init': {'aoww-country', 'aoww-data', 'aoww-diplomacy', 'aoww-economy', 'aoww-intel', 'aoww-logistics', 'aoww-tactics', 'aoww-types', 'aoww-world'},
    'aoww-sim-personnel': {'aoww-types', 'aoww-country', 'aoww-data', 'aoww-script', 'aoww-world'},
    'aoww-sim-land': {
        'aoww-air-service', 'aoww-country', 'aoww-data', 'aoww-diplomacy', 'aoww-economy',
        'aoww-logistics', 'aoww-navy', 'aoww-rules', 'aoww-save',
        'aoww-script', 'aoww-tactics', 'aoww-types', 'aoww-world',
    },
    'aoww-ai-api': {
        'aoww-country', 'aoww-data', 'aoww-diplomacy', 'aoww-logistics', 'aoww-navy', 'aoww-types', 'aoww-world',
    },
    'aoww-commands': {
        'aoww-country', 'aoww-diplomacy', 'aoww-economy', 'aoww-logistics', 'aoww-types', 'aoww-world',
        'aoww-sim-intel', 'aoww-sim-naval-air', 'aoww-intel', 'aoww-operatives',
    },
    'aoww-sim-ai': {
        'aoww-ai-api',
        'aoww-country', 'aoww-data', 'aoww-diplomacy', 'aoww-logistics',
        'aoww-navy', 'aoww-save', 'aoww-types', 'aoww-world',
    },
}
# Crates downstream of aoww-core: they may read the simulation, nothing below may use them
# (aoww-query is in FORBIDDEN, so core and every leaf graph refuse it).
DOWNSTREAM_EDGES = {
    'aoww-query-model': {
        'aoww-country', 'aoww-data', 'aoww-diplomacy', 'aoww-economy', 'aoww-intel', 'aoww-logistics',
        'aoww-navy', 'aoww-tactics', 'aoww-types', 'aoww-world',
    },
    'aoww-query': {
        'aoww-commands', 'aoww-query-model', 'aoww-types', 'aoww-world',
        'aoww-air-service', 'aoww-country', 'aoww-data', 'aoww-diplomacy', 'aoww-economy', 'aoww-intel',
        'aoww-logistics', 'aoww-navy', 'aoww-operatives', 'aoww-script',
        'aoww-sim-economy', 'aoww-sim-intel', 'aoww-sim-land', 'aoww-sim-naval-air', 'aoww-sim-politics',
    },
}
# Cross-crate test source mounts are disallowed; the App owns cross-domain query contracts.
TEST_SOURCE_MOUNTS: set[tuple[str, str]] = set()
# Registry crates a leaf may use; every other external edge is refused.
EXTERNAL_EDGES = {
    'aoww-assets': {'glam', 'png', 'rayon', 'serde_json'},
    'aoww-audio': {'cpal', 'lewton'},
    'aoww-mount': {'serde', 'serde_json', 'rayon'},
    'aoww-air-service': {'serde'},
    'aoww-save': {'serde', 'postcard'},
    'aoww-economy': {'serde'},
    'aoww-country': {'serde'},
    'aoww-diplomacy': {'serde'},
    'aoww-intel': {'serde'},
    'aoww-logistics': {'serde', 'rayon'},
    'aoww-navy': {'serde'},
    'aoww-world': {'serde'},
    'aoww-sim-intel': {'serde', 'serde_json', 'rayon'},
    'aoww-sim-economy': {'rayon'},
    'aoww-sim-politics': {'serde', 'serde_json'},
    'aoww-sim-naval-air': {'serde', 'rayon'},
    'aoww-sim-land': {'rayon'},
    'aoww-sim-ai': {'rayon'},
    'aoww-query-model': {'serde', 'serde_json', 'rayon'},
    # Commands are serializable for command-stream recordings (docs/replay.md).
    'aoww-types': {'serde'},
    'aoww-commands': {'serde'},
    'aoww-query': {'serde', 'serde_json', 'rayon'},
}


def crate_dir(package):
    """Crate folders drop the `aoww-` package prefix (`aoww-core` lives in crates/core)."""
    return package.removeprefix('aoww-')


def leaf_dependencies(root):
    """Check every manifest edge, including optional, target, dev and build edges."""
    root = root.resolve()
    errors = []
    for package, allowed in {**LEAF_EDGES, **DOWNSTREAM_EDGES}.items():
        manifest = root / 'crates' / crate_dir(package) / 'Cargo.toml'
        if not manifest.is_file():
            if package in DOWNSTREAM_EDGES:
                continue
            errors.append({'file': str(manifest), 'rule': 'leaf crate manifest is required'})
            continue
        data = tomllib.loads(manifest.read_text(encoding='utf-8'))
        tables = [data, *data.get('target', {}).values()]
        for table in tables:
            for kind in ('dependencies', 'dev-dependencies', 'build-dependencies'):
                for alias, spec in table.get(kind, {}).items():
                    name = spec.get('package', alias) if isinstance(spec, dict) else alias
                    expected = root / 'crates' / crate_dir(name)
                    valid = (name in allowed and isinstance(spec, dict)
                             and 'path' in spec and not spec.get('workspace')
                             and (manifest.parent / spec['path']).resolve() == expected.resolve())
                    valid = valid or (name in EXTERNAL_EDGES.get(package, set()) and kind == 'dependencies'
                                      and (not isinstance(spec, dict) or ('path' not in spec and
                                               (not spec.get('optional') or (package, name) in {
                                                   ('aoww-mount', 'rayon'), ('aoww-assets', 'glam'), ('aoww-assets', 'png')
                                               }))))
                    if not valid:
                        errors.append({'file': str(manifest.relative_to(root)), 'dependency': alias,
                                       'rule': f'{package} dependency must be an intended local leaf edge'})
    return errors


def crate_source_paths(root):
    """Keep explicit Rust module/include and Cargo target paths in their owner crate."""
    root = root.resolve()
    errors = []
    owners = [root, *sorted((root / 'crates').glob('*'))]
    for owner in owners:
        if not owner.is_dir():
            continue

        def owned(path):
            path = path.resolve()
            return path.is_relative_to(owner) and not (owner == root and path.is_relative_to(root / 'crates'))

        manifest = owner / 'Cargo.toml'
        if manifest.is_file():
            data = tomllib.loads(manifest.read_text(encoding='utf-8'))
            targets = [data.get('lib', {}), *[t for kind in ('bin', 'test', 'bench', 'example') for t in data.get(kind, [])]]
            build = data.get('package', {}).get('build')
            if isinstance(build, str):
                targets.append({'path': build})
            for target in targets:
                if 'path' in target and not owned(owner / target['path']):
                    errors.append({'file': str(manifest.relative_to(root)), 'rule': 'Cargo source path must stay inside its crate'})
        paths = [p for directory in ('src', 'tests', 'benches', 'examples') for p in (owner / directory).rglob('*.rs')]
        if (owner / 'build.rs').is_file():
            paths.append(owner / 'build.rs')
        for path in paths:
            raw = path.read_text(encoding='utf-8')
            pkg_name = f'aoww-{owner.name}'
            if pkg_name in LEAF_EDGES:
                if pkg_name == 'aoww-assets':
                    forbidden = (
                        r'\b(?:aoww_core|aoww_sim_ai|aoww|wgpu|winit|pollster)::'
                        r'|\bcrate::(?:sim|query|view|save|render|runner|player|gpu)\b'
                    )
                elif pkg_name in ('aoww-navy', 'aoww-world', 'aoww-world-init', 'aoww-sim-intel', 'aoww-sim-economy', 'aoww-sim-politics', 'aoww-sim-naval-air', 'aoww-sim-land', 'aoww-sim-personnel', 'aoww-ai-api', 'aoww-sim-ai'):
                    forbidden = (
                        r'\b(?:aoww_core|aoww|wgpu|winit|glam|png|pollster)::'
                        r'|\bcrate::(?:sim|query|view|render|runner|player|gpu|assets)\b'
                    )
                else:
                    forbidden = (
                        r'\b(?:aoww_core|aoww_navy|aoww|wgpu|winit|glam|png|pollster)::'
                        r'|\bcrate::(?:sim|query|view|save|render|runner|player|gpu|assets)\b'
                    )
                for match in re.finditer(forbidden, code_only(raw)):
                    errors.append({'file': str(path.relative_to(root)), 'line': raw[:match.start()].count('\n') + 1,
                                   'rule': 'leaf source cannot import simulation, application or graphics modules'})
            # Preserve strings in attributes/macros, but ignore commented-out examples.
            source = re.sub(r'//[^\n]*|/\*.*?\*/|"(?:\\.|[^"\\])*"',
                            lambda m: re.sub(r'[^\n]', ' ', m[0]) if m[0].startswith(('/', '/*')) else m[0], raw, flags=re.S)
            for match in re.finditer(r'#\s*\[\s*path\s*=\s*"([^"]+)"\s*\]|\binclude!\s*\(\s*"([^"]+)"\s*\)', source):
                target = path.parent / (match[1] or match[2])
                mount = (path.relative_to(root).as_posix(), match[1] or match[2])
                if not owned(target) and mount not in TEST_SOURCE_MOUNTS:
                    errors.append({'file': str(path.relative_to(root)), 'line': source[:match.start()].count('\n') + 1,
                                   'rule': 'Rust source path must stay inside its crate'})
            # Dynamic includes can hide cross-crate compilation; require reviewable literal paths.
            for match in re.finditer(r'\binclude!\s*\(\s*(?!")\S', source):
                errors.append({'file': str(path.relative_to(root)), 'line': source[:match.start()].count('\n') + 1,
                               'rule': 'Rust source include must use a literal path'})
    return errors


def code_only(source):
    """Mask comments and string literals while retaining lines and braces."""
    pattern = r'//[^\n]*|/\*.*?\*/|"(?:\\.|[^"\\])*"'
    return re.sub(pattern, lambda m: re.sub(r'[^\n]', ' ', m[0]), source, flags=re.S)


def without_test_modules(source):
    code = code_only(source)
    code = re.sub(r'#\[cfg\(test\)\]\s*use[^;]+;', lambda m: re.sub(r'[^\n]', ' ', m[0]), code)
    spans = []
    for match in re.finditer(r'#\[cfg\(test\)\]\s*(?:pub\s+)?mod\s+\w+\s*\{', code):
        depth = 1
        end = match.end()
        while end < len(code) and depth:
            depth += (code[end] == '{') - (code[end] == '}')
            end += 1
        spans.append((match.start(), end))
    for start, end in reversed(spans):
        code = code[:start] + re.sub(r'[^\n]', ' ', code[start:end]) + code[end:]
    return code


def source_boundary(root):
    errors = crate_source_paths(root)
    root = root.resolve()
    core_root = (root / 'crates/core/src').resolve()
    pending = [root / 'crates/core/src/lib.rs']
    core_files = set()
    modules = re.compile(r'(?:#\[path\s*=\s*"([^"]+)"\]\s*)?(?:pub(?:\([^)]*\))?\s+)?mod\s+(\w+)\s*;')
    while pending:
        path = pending.pop().resolve()
        if path in core_files:
            continue
        if not path.is_relative_to(core_root):
            errors.append({'file': str(path), 'rule': 'core source must be inside its crate'})
            continue
        core_files.add(path)
        raw = path.read_text(encoding='utf-8')
        code = code_only(raw)
        for match in re.finditer(r'crate::(?:assets|gpu|render|runner|player|cli|entry|eval|cpu|automation)\b|\b(?:wgpu|winit|glam|png|pollster)::', code):
            errors.append({'file': str(path.relative_to(root.resolve())), 'line': code[:match.start()].count('\n') + 1, 'rule': 'core cannot import application or graphics modules'})
        if re.search(r'feature\s*=\s*"(?:app|gui)"', raw):
            errors.append({'file': str(path.relative_to(root.resolve())), 'rule': 'core cannot depend on app/gui features'})
        for match in modules.finditer(raw):
            custom, name = match.groups()
            parent = path.parent if path.stem in ('lib', 'mod') else path.parent / path.stem
            choices = [path.parent / custom] if custom else [parent / (name + '.rs'), parent / name / 'mod.rs']
            child = next((p for p in choices if p.is_file()), None)
            if child:
                pending.append(child)
    for path in core_files:
        relative = path.relative_to(core_root)
        if relative.as_posix() != 'lib.rs' and (root / 'src' / relative).exists():
            errors.append({'file': str(root / 'src' / relative), 'rule': 'core source must not be duplicated in app src'})
    for name in ('sim', 'script', 'query', 'view', 'defines', 'equipment', 'intelligence', 'testkit'):
        for path in (root / 'src' / name).rglob('*.rs'):
            errors.append({'file': str(path), 'rule': 'core source directory must not remain in app src'})
    app_lib = (root / 'src/lib.rs').read_text(encoding='utf-8')
    for custom, name in modules.findall(app_lib):
        path = (root / 'src' / custom) if custom else (root / 'src' / (name + '.rs'))
        if path.resolve() in core_files:
            errors.append({'file': 'src/lib.rs', 'rule': 'core source must compile only in aoww-core', 'module': name})
    guarded = guarded_modules(root / 'src')
    for path in sorted((root / 'src/gpu').rglob('*.rs')):
        if path in guarded:
            continue
        code = without_test_modules(path.read_text(encoding='utf-8'))
        # app.rs, app_*.rs, screenshot.rs and hud_*/map_world.rs were split out of mod.rs and keep its rule.
        pattern = (r'\bWorld\b'
                   if path.parent != root / 'src/gpu' or path.name
                   not in ('mod.rs', 'app.rs', 'screenshot.rs', 'automation_ui.rs', 'hud_overlay.rs', 'hud_panels.rs', 'hud_widgets.rs', 'map_world.rs')
                   and not path.name.startswith('app_')
                   else r'\b(?:self\.world|setup\.world|world)\s*\.(?!as_ref\b|clone\b)')
        for match in re.finditer(pattern, code):
            errors.append({'file': str(path.relative_to(root)), 'line': code[:match.start()].count('\n') + 1, 'rule': 'GUI must consume semantic queries, not World fields'})
    errors.extend(app_world_writes(root))
    return {'core_source_files': len(core_files), 'violations': errors}


WORLD_WRITE = re.compile(
    r'\b(?:self\.world|setup\.world|sim\.world|world|w)\s*\.\s*[a-z_]\w*(?:\s*\[[^\]\n]*\])*(?:\s*\.\s*[a-z_]\w*(?:\s*\[[^\]\n]*\])*)*'
    r'\s*(?:[-+*/|&^]?=(?![=>])|\.\s*(?:push|insert|clear|remove|retain|extend|truncate|fill)\s*\()')


def app_world_writes(root):
    """Front ends change the simulation through commands or core methods, never by writing World fields."""
    errors = []
    guarded = guarded_modules(root / 'src')
    for path in sorted((root / 'src').rglob('*.rs')):
        if path in guarded:
            continue
        code = without_test_modules(path.read_text(encoding='utf-8'))
        for match in WORLD_WRITE.finditer(code):
            errors.append({'file': path.relative_to(root).as_posix(), 'line': code[:match.start()].count('\n') + 1,
                           'rule': 'app must not write World fields directly'})
    return errors


WORLD_STATE_FILE = 'crates/world/src/world_state.rs'
# Ratchet: new simulation state goes into a domain sub-struct of `World`, not onto `World` itself.
# Lower this when fields move into sub-structs; raising it needs a reason in the commit message.
WORLD_FIELD_LIMIT = 37
WORLD_FIELD = re.compile(r'^    pub(?:\([a-z:]+\))? [a-z_0-9]+:', re.MULTILINE)


def world_field_count(root):
    path = root / WORLD_STATE_FILE
    if not path.is_file():
        return None
    source = path.read_text(encoding='utf-8')
    start = source.find('pub struct World {')
    if start < 0:
        return None
    end = source.find('\n}\n', start)
    return len(WORLD_FIELD.findall(source[start:end]))


def world_field_ratchet(root):
    """`World` must not grow: put new fields in a domain sub-struct (see docs/architecture.md)."""
    count = world_field_count(root)
    if count is None or count <= WORLD_FIELD_LIMIT:
        return []
    return [{'file': WORLD_STATE_FILE, 'rule': f'World has {count} fields, over the limit of {WORLD_FIELD_LIMIT}; '
                                               'add new state to a domain sub-struct'}]


# Ratchets for core-split-plan Phase 0:
# 1. No new `use super::*;` or `use crate::sim::*;` lines in `crates/core/src`.
CORE_WILDCARD_IMPORT_LIMIT = 0
CORE_WILDCARD_IMPORT = re.compile(r'\buse\s+(?:super|crate::sim)::\*\s*;')

# 2. No new non-test `fn` definitions inside `impl World` blocks in `crates/core/src`.
IMPL_WORLD_METHOD_LIMIT = 0
IMPL_WORLD_BLOCK = re.compile(r'\bimpl\s+World\s*\{')
IMPL_WORLD_FN = re.compile(r'^\s{4}(?:pub(?:\([^)]*\))?\s+)?(?:const\s+)?fn\s+\w+', re.MULTILINE)

# 4. No new raw `u16` country parameters (`owner: u16`, `country: u16`, ...) in non-test core
#    fn signatures; new code takes `CountryId`.
RAW_COUNTRY_PARAM_LIMIT = 0
RAW_COUNTRY_PARAM = re.compile(
    r'\b(?:owner|country|buyer|seller|sender|receiver|subject|overlord|attacker|defender|holder|controller)\s*:\s*&?u16\b'
)
FN_PARAMS = re.compile(r'\bfn\s+\w+\s*(?:<[^>{]*>)?\s*\(')

# The same two ratchets (1 and 4) for the `crates/sim-*` crates split out of core (measured 2026-12-08).
# Lower these when a count drops.
SIM_CRATE_WILDCARD_IMPORT_LIMIT = 0
SIM_CRATE_RAW_COUNTRY_PARAM_LIMIT = 0

# 3. Forbid new production references from `crates/core/src/sim/` to `crate::query::` or `crate::view::`.
SIM_TO_QUERY_VIEW_LINE_LIMIT = 0
SIM_TO_QUERY_VIEW_FILE_LIMIT = 0
SIM_TO_QUERY_VIEW = re.compile(r'\bcrate::(?:query|view)::')


def guarded_modules(src):
    """Only exclude files reached through explicit test-only module declarations."""
    guarded, parents = set(), {}
    declaration = re.compile(r'((?:#\[[^\]]*\]\s*)*)(?:pub(?:\([^)]*\))?\s+)?mod\s+(\w+)\s*;')
    for parent in src.rglob('*.rs'):
        source = parent.read_text(encoding='utf-8')
        masked = code_only(source)
        for inc in re.finditer(r'\binclude!\s*\(\s*"([^"]+\.rs)"\s*\)', source):
            if masked[inc.start():].startswith('include!'):
                parents.setdefault(parent.parent / inc[1], set()).add(parent)
        for match in declaration.finditer(masked):
            attrs = source[match.start(1):match.end(1)]
            name = match[2]
            custom = re.search(r'#\[path\s*=\s*"([^"]+)"\]', attrs)
            if custom:
                candidates = [parent.parent / custom[1]]
            else:
                folder = parent.parent if parent.stem in ('lib', 'main', 'mod') else parent.with_suffix('')
                candidates = [folder / (name + '.rs'), folder / name / 'mod.rs']
            test = re.search(r'#\[cfg\(\s*(?:test|feature\s*=\s*"test-support"|any\(test,\s*feature\s*=\s*"test-support"\))\s*\)\]', attrs)
            if test or re.search(r'#\[cfg\(all\(\s*test\s*,', attrs):
                guarded.update(candidates)
            else:
                for child in candidates:
                    parents.setdefault(child, set()).add(parent)
    # A test module can include other files. Any production mount wins.
    guarded.difference_update(parents)
    while True:
        extra = {p for p, owners in parents.items() if p not in guarded and owners <= guarded}
        if not extra:
            return guarded
        guarded.update(extra)


def wildcard_imports_in(src):
    return sum(len(CORE_WILDCARD_IMPORT.findall(code_only(path.read_text(encoding='utf-8'))))
               for path in sorted(src.rglob('*.rs')))


def core_wildcard_import_count(root):
    core_src = root / 'crates/core/src'
    return wildcard_imports_in(core_src) if core_src.is_dir() else None


def _requires_test(predicate):
    """With cfg(test) false, any() can still provide a usable integration hook."""
    predicate = predicate.strip()
    if predicate == "test":
        return True
    group = re.fullmatch(r"(all|any)\s*\((.*)\)", predicate, re.S)
    if not group:
        return False
    terms = group[2] + ","
    start = depth = 0
    requires = []
    for i, ch in enumerate(terms):
        depth += (ch == "(") - (ch == ")")
        if ch == "," and depth == 0:
            term = terms[start:i].strip()
            if term:
                requires.append(_requires_test(term))
            start = i + 1
    return bool(requires) and (any(requires) if group[1] == "all" else all(requires))


def core_test_guards(root):
    """The Core library has no unit-test harness. Its integration hooks need test-support."""
    violations = []
    guard = re.compile(r'#\s*\[\s*cfg\s*\(([^]]*)\)\s*\]')
    for path in sorted((root / 'crates/core/src').rglob('*.rs')):
        source = code_only(path.read_text(encoding='utf-8'))
        if any(_requires_test(m[1]) or re.fullmatch(r'\s*not\s*\(\s*test\s*\)\s*', m[1]) for m in guard.finditer(source)):
            violations.append({'file': path.relative_to(root).as_posix(),
                               'rule': 'Core has no unit-test harness. Move tests to tests/ or use test-support.'})
    return violations


def core_wildcard_import_ratchet(root):
    """`use super::*;` and `use crate::sim::*;` in `crates/core/src` must not grow."""
    count = core_wildcard_import_count(root)
    if count is None or count <= CORE_WILDCARD_IMPORT_LIMIT:
        return []
    return [{
        'file': 'crates/core/src',
        'rule': f'crates/core/src has {count} wildcard imports (`use super::*;` / `use crate::sim::*;`), '
                f'over the limit of {CORE_WILDCARD_IMPORT_LIMIT}; use explicit imports',
    }]


def impl_world_method_count(root):
    core_src = root / 'crates/core/src'
    if not core_src.is_dir():
        return None
    total = 0
    guarded = guarded_modules(core_src)
    for path in sorted(core_src.rglob('*.rs')):
        if path in guarded:
            continue
        code = without_test_modules(path.read_text(encoding='utf-8'))
        for match in IMPL_WORLD_BLOCK.finditer(code):
            depth = 1
            end = match.end()
            while end < len(code) and depth:
                depth += (code[end] == '{') - (code[end] == '}')
                end += 1
            total += len(IMPL_WORLD_FN.findall(code[match.end():end - 1]))
    return total


def impl_world_method_ratchet(root):
    """Non-test `impl World` methods in `crates/core/src` must not grow."""
    count = impl_world_method_count(root)
    if count is None or count <= IMPL_WORLD_METHOD_LIMIT:
        return []
    return [{
        'file': 'crates/core/src',
        'rule': f'impl World has {count} non-test methods, over the limit of {IMPL_WORLD_METHOD_LIMIT}; '
                'prefer domain functions or sub-struct methods (see docs/core-split-plan.md)',
    }]


def raw_country_params_in(src):
    total = 0
    guarded = guarded_modules(src)
    for path in sorted(src.rglob('*.rs')):
        if path in guarded:
            continue
        code = without_test_modules(code_only(path.read_text(encoding='utf-8')))
        for match in FN_PARAMS.finditer(code):
            depth, end = 1, match.end()
            while end < len(code) and depth:
                depth += (code[end] == '(') - (code[end] == ')')
                end += 1
            total += len(RAW_COUNTRY_PARAM.findall(code[match.end():end]))
    return total


def raw_country_param_count(root):
    core_src = root / 'crates/core/src'
    return raw_country_params_in(core_src) if core_src.is_dir() else None


def raw_country_param_ratchet(root):
    """Raw `u16` country parameters in non-test core fn signatures must not grow."""
    count = raw_country_param_count(root)
    if count is None or count <= RAW_COUNTRY_PARAM_LIMIT:
        return []
    return [{
        'file': 'crates/core/src',
        'rule': f'core fn signatures have {count} raw u16 country parameters, over the limit of {RAW_COUNTRY_PARAM_LIMIT}; '
                'take `CountryId` instead',
    }]


def sim_crate_sources(root):
    return sorted(p for p in (root / 'crates').glob('*/src') if p.is_dir() and (
        p.parent.name.startswith('sim-') or p.parent.name in {'world-init', 'script-ops', 'ai-api'}))


def sim_crate_ratchets(root):
    """The `crates/sim-*` domain crates follow the same two core ratchets, summed over all of them."""
    sources = sim_crate_sources(root)
    violations = []
    for count_in, limit, found, advice in (
        (wildcard_imports_in, SIM_CRATE_WILDCARD_IMPORT_LIMIT,
         'wildcard imports (`use super::*;` / `use crate::sim::*;`)', 'use explicit imports'),
        (raw_country_params_in, SIM_CRATE_RAW_COUNTRY_PARAM_LIMIT,
         'raw u16 country parameters', 'take `CountryId` instead'),
    ):
        count = sum(count_in(src) for src in sources)
        if count > limit:
            violations.append({'file': 'crates/sim-*/src',
                               'rule': f'sim crates have {count} {found}, over the limit of {limit}; {advice}'})
    return violations


def sim_query_view_counts(root):
    core_src = root / 'crates/core/src'
    sim_dir = core_src / 'sim'
    if not sim_dir.is_dir():
        return None
    lines = 0
    files = set()
    guarded = guarded_modules(core_src)
    for path in sorted(sim_dir.rglob('*.rs')):
        if path in guarded:
            continue
        code = without_test_modules(path.read_text(encoding='utf-8'))
        for line in code.splitlines():
            if SIM_TO_QUERY_VIEW.search(line):
                lines += 1
                files.add(path.relative_to(root).as_posix())
    return lines, len(files)


def sim_query_view_ratchet(root):
    """Forbid new production references from `crates/core/src/sim/` to `crate::query::` or `crate::view::`."""
    counts = sim_query_view_counts(root)
    if counts is None:
        return []
    lines, files = counts
    if lines <= SIM_TO_QUERY_VIEW_LINE_LIMIT and files <= SIM_TO_QUERY_VIEW_FILE_LIMIT:
        return []
    return [{
        'file': 'crates/core/src/sim',
        'rule': f'crates/core/src/sim has {lines} production references across {files} files to crate::query:: / crate::view::, '
                f'over the limit of {SIM_TO_QUERY_VIEW_LINE_LIMIT} lines / {SIM_TO_QUERY_VIEW_FILE_LIMIT} files',
    }]


# World split plan, step 0: every `World` field has one owning domain. A domain crate that writes
# another domain's field, or a Core field, counts a cross-domain write. The counts may only fall.
# Lower a limit when its count drops; raising one needs a reason in the commit message.
WORLD_FIELD_OWNERS = {
    **dict.fromkeys(('divisions', 'combat', 'army_command'), 'sim-land'),
    **dict.fromkeys(('naval', 'air', 'strategic'), 'sim-naval-air'),
    **dict.fromkeys(('logistics', 'supply', 'resources', 'buildings', 'production', 'commerce',
                     'equipment', 'pools'), 'sim-economy'),
    **dict.fromkeys(('politics', 'focus', 'diplomacy', 'statecraft', 'occupation', 'script_vars',
                     'people', 'research', 'war', 'wars', 'experience'), 'sim-politics'),
    'intel': 'sim-intel',
    'training_state': 'sim-personnel',
    # Read by every domain; only Core writes them, between phases.
    **dict.fromkeys(('st', 'day', 'controller', 'state_owner', 'alive', 'capital', 'event_queue',
                     'session', 'countries', 'state_grid'), 'core'),
}
# World split plan, step 6: a part of another domain's field that only one domain changes belongs to that
# domain. The battle zones of a war and the troops in transit at sea are naval-air's, though they sit in
# `war` and `logistics`; the fields stay where they are, so saves do not change. Step 7: the special
# projects are politics', though they sit in `strategic`; the few edits other domains make to them go
# through owner methods on `SpecialProjectState` (see OWNER_METHODS). The intelligence agencies are intel's,
# though they sit in `people`; politics' one edit, clearing a country's collaboration, goes through
# `PeopleState::clear_agency_collaboration_with`.
WORLD_SUBFIELD_OWNERS = {
    ('war', 'zones'): 'sim-naval-air',
    ('logistics', 'transit'): 'sim-naval-air',
    ('strategic', 'special_projects'): 'sim-politics',
    ('people', 'agency'): 'sim-intel',
    # Step 4's scattered land writes: the script template locks, the daily unit and doctrine mastery,
    # the medals awarded to divisions and the border wars are kept by land rules alone (Core only resets
    # and saves them), though they sit in `equipment`, `experience`, `people` and `war.conflicts`. A
    # dotted head names a part one level further down, `w.war.conflicts.border_wars`.
    ('equipment', 'template_locks'): 'sim-land',
    ('equipment', 'country_template_locks'): 'sim-land',
    ('experience', 'unit_mastery_daily'): 'sim-land',
    ('people', 'unit_medals_awarded'): 'sim-land',
    ('war', 'conflicts.border_wars'): 'sim-land',
    # The AI's own receipts for the divisions it lent to a landing or an airdrop sit in `naval` and
    # `army_command`, but only AI rules keep them (Core only resets them and calls the AI to save them).
    ('naval', 'ai_naval_staging'): 'sim-ai',
    ('army_command', 'ai_airborne_operations'): 'sim-ai',
}


def field_owner(field, head):
    """The domain that owns `w.field.head`: its subfield owner, or else the field's."""
    return WORLD_SUBFIELD_OWNERS.get((field, head), WORLD_FIELD_OWNERS[field])


DOMAIN_CRATES = ('sim-land', 'sim-naval-air', 'sim-economy', 'sim-politics', 'sim-intel',
                 'sim-personnel', 'sim-ai')
# Production write sites to fields that the crate does not own (measured 2026-12-15, after step 5's
# first slice moved economy edits of diplomacy, war contributions, missile origins and training runs to
# owner methods; ledger and owner method calls are not counted here). Step 6's naval slice lowered
# sim-naval-air from 135 to 94: the battle zones and the troops in transit became its own (see
# WORLD_SUBFIELD_OWNERS above), and the ship fuel rules borrow the fuel ledgers through its world_view.
# Its second naval slice lowered it by 13, and Step 6's air slice lowered it by 16 (to 65):
# landings, admirals and the sea refuel delivery borrow the divisions, characters, political power
# and faction theaters through world_view, and the airport fuel rules borrow their stores through the same view.
# Its second air slice lowered it by 10 (to 55): paratroopers borrow the divisions and air supply the
# province supply through world_view, and the war score tallies and command power go through owner methods.
# Step 7's first politics slice lowered sim-politics from 127 to 90: the special-project and branch
# experience rules borrow `strategic.special_projects` and `air.experience` through its world_view.
# Its second slice lowered it from 90 to 43: civil wars, governments in exile, peace treaties and
# commander changes borrow the forces (divisions, armies, wings, fleets, transit, templates) and Core's
# country books (alive, capital, countries) through split_forces and split_country_books, and the
# remembered lend-lease and the player command journal through their own small views.
# Its third slice lowered it from 49 to 25 (under the old regex 43 to 23): the FROM scope and focus
# notifications borrow the event queue, the province modifiers and the controllers handed back after a
# war have their own small views, and country resets, elections, decision rewards, faction influence and
# victory points borrow Core's country books; what is left is occupation's damage to buildings and
# resources. The limit was lowered in a follow-up, after the re-measure below merged first.
# Re-measured 2026-12-16 when field_chain replaced the chain regex. The regex stopped at a call whose
# arguments held parentheses (`get_mut(owner.index())`, a closure in `retain`), so those writes were not
# counted; it also counted the iterator `take(n)` as a write. The limits rose once, with no Rust change:
# sim-land 59 -> 73, sim-naval-air 55 -> 68, sim-economy 47 -> 53, sim-politics 43 -> 49,
# sim-intel 57 -> 75, sim-personnel 5 -> 5, sim-ai 79 -> 104.
# The 11 direct stock writes that re-measure found (STOCK_LEDGER_BACKLOG) then moved to ledger methods:
# sim-land 73 -> 72, sim-naval-air 35 -> 27 (after step 6's strategic-weapons slice took it from 68 to 35),
# sim-intel 75 -> 73.
# Step 7's special-project slice made `strategic.special_projects` politics' own (WORLD_SUBFIELD_OWNERS):
# sim-politics 25 -> 24 (its view no longer writes another domain's field), and the supportive scientist
# bindings, the AI's facility repair and the nuclear wreck of a facility became owner methods, so
# sim-land 72 -> 68 and sim-ai 104 -> 103; sim-naval-air stays 27 (its one write would have become
# cross-domain). Saving the supportive bindings is the one write left in sim-land.
# Step 6's second strategic-weapons slice moved a nuclear strike's war support cut and raid cargo loss, and
# the missile reset's pruning of raid and lend-lease shipment origins, to owner methods: sim-naval-air 27 -> 23.
# Its leftover slice moved the air volunteers' tension tally, the naval experience paid for ship designs and
# work orders, and the sea supply of ports to owner methods: sim-naval-air 23 -> 17. What is left is save
# reading and writing of other domains' fields, a test seed, and the views in world_view.rs.
# The land fuel slice moved the unit fuel rules (buffer reconcile and transfer, hourly refill and use,
# fleet fuel returns, naval fuel activity payments and their save sections) onto split_fuel in sim-land's
# world_view, which lends the logistics fuel ledgers, naval fuel activity and air fuel carry:
# sim-land 68 -> 53.
# The agencies became intel's own (see WORLD_SUBFIELD_OWNERS): sim-intel 73 -> 56, with no rule change.
# The intel raid slice moved the raid queue, cargo wings, raid bombs, armies and command power refund to owner
# methods (see OWNER_METHODS): sim-intel 56 -> 21. Raids still move divisions, and save their own sections.
# Step 4's scattered slice made the template locks, daily mastery, awarded medals and border wars land's own
# (WORLD_SUBFIELD_OWNERS) and moved command power, war support, experience, training, garrison manpower,
# light tank designs and lines, tension and event writes to owner methods: sim-land 53 -> 12.
# The economy's edits of the training queues (recruiting, a run's growth, colonial templates, the refit that
# redraws a queue, clearing a lend-lease sender from named equipment) and of research (the MIO rules that
# start, change and cancel research and spend a research bonus) moved to owner methods on TrainingState
# and ResearchState: sim-economy 53 -> 35.
# The division slice gave the divisions an owner method set (DivisionOwnerMethods, see OWNER_METHODS): raids
# taking a division and putting it back, refits, recruits and the AI's leases, wipe-outs and directives call it.
# sim-economy 35 -> 32, sim-intel 21 -> 18, sim-ai 103 -> 95.
# The save sections for raids (sim-intel), returned casualties and supportive scientists (sim-land) moved to
# Core's save_state/sections/cross_domain.rs, the domains keeping read-only checks: sim-intel 18 -> 13,
# sim-land 12 -> 10.
# The AI's construction writes (finishing and repairing buildings, taking out and putting back a country's
# build queue, queueing repairs) moved to owner methods on BuildingState and ProductionState: sim-ai 95 -> 64.
# The AI's landing and airdrop receipts (`naval.ai_naval_staging`, `army_command.ai_airborne_operations`)
# became its own (see WORLD_SUBFIELD_OWNERS), and its edits of the landing and airdrop plans and the
# recruit queue moved to owner methods on NavalState, AirState and TrainingState: sim-ai 64 -> 42.
# The AI's diplomacy, war and capitulation writes (war goals, guarantees, factions, the war log, political
# power, the event log, and who holds land and capitals) moved to owner methods: sim-ai 42 -> 0.
CROSS_DOMAIN_WRITE_LIMITS = {
    'sim-land': 10, 'sim-naval-air': 17, 'sim-economy': 32, 'sim-politics': 24, 'sim-intel': 13,
    'sim-personnel': 5, 'sim-ai': 0,
}
# Methods of the `*Host` traits through which Core lends a domain crate the rest of the World. Step 6's
# naval slice lowered sim-naval-air from 194 to 182 by dropping the methods that only called back into
# the crate itself or into aoww_world::sea_paths. Its air slice lowered it by 12 and the second naval
# slice by 5 (to 165): port and kamikaze strikes, recon areas, air base places, raid distance, train
# disruption and admiral reads are now called directly.
# Step 7's first politics slice lowered sim-politics from 171 to 154 the same way (calls back into the
# crate, aoww_world::inspection, shared_reads or aoww_logistics::fuel).
# Step 5's host slice lowered sim-economy from 179 to 132: 39 methods only called back into the crate,
# into aoww_world (inspection, shared_reads, is_ally, same_faction) or into Core wrappers that call the
# crate again; 8 pure reads (division at sea or in an airborne drop, raid use, aircraft profile, missile
# stock and model, armor models, edge length) moved to shared_reads taking only the state they read.
HOST_TRAIT_CRATES = DOMAIN_CRATES + ('ai-api',)
HOST_METHOD_LIMITS = {
    'sim-land': 126, 'sim-naval-air': 165, 'sim-economy': 132, 'sim-politics': 154, 'sim-intel': 57, 'ai-api': 163,
}

_WRITING_METHODS = (
    'push|push_str|insert|remove|clear|retain|retain_mut|extend|iter_mut|values_mut|get_mut|entry|swap|'
    'swap_remove|sort|sort_by|sort_by_key|sort_unstable|sort_unstable_by|sort_unstable_by_key|truncate|drain|'
    'pop|resize|fill|append|dedup|first_mut|last_mut|as_mut|take|replace|set|split_at_mut|chunks_mut|'
    'make_mut|or_insert|or_insert_with|or_default|reserve|copy_from_slice|clone_from|add|sub|insert_entry'
)
WRITING_METHODS = frozenset(_WRITING_METHODS.split('|'))
WORLD_FIELD_ACCESS = re.compile(r'(&\s*mut\s+)?\b(?:w|world)\s*\.\s*([a-z_][a-z_0-9]*)\b')
WORLD_FIELD_ASSIGN = re.compile(r'\s*(?:[-+*/%|&^]|<<|>>)?=(?![=>])')
CHAIN_SEGMENT = re.compile(r'\s*\.\s*([A-Za-z_]\w*|\d+)')
TURBOFISH = re.compile(r'::\s*<')
# A char literal, as opposed to a lifetime: `'('`, `'\''`, `'\u{28}'`. Strings are masked by code_only.
CHAR_LITERAL = re.compile(r"'(?:\\(?:x[0-9a-fA-F]{2}|u\{[0-9a-fA-F_]+\}|.)|[^\\'\n])'")
CLOSERS = {'(': ')', '[': ']', '{': '}', '<': '>'}


def balanced_end(code, start):
    """The index just past the bracket group that opens at `code[start]`, or None if it does not close.
    Nested brackets of every kind and char literals count; a `<` opens only the turbofish group itself,
    since inside parentheses it is a comparison or a shift as often as a generic."""
    stack = [CLOSERS[code[start]]]
    i = start + 1
    while i < len(code):
        ch = code[i]
        if ch == "'":
            literal = CHAR_LITERAL.match(code, i)
            if literal:
                i = literal.end()
                continue
        elif ch == '-' and code.startswith('->', i):
            i += 2
            continue
        elif ch in '([{':
            stack.append(CLOSERS[ch])
        elif ch == '<' and stack[-1] == '>':
            stack.append('>')
        elif ch in ')]}' or (ch == '>' and stack[-1] == '>'):
            if ch != stack[-1]:
                return None
            stack.pop()
            if not stack:
                return i + 1
        i += 1
    return None


def is_writing_call(name, arguments):
    """Whether a chain segment is a mutating call. `take()` empties an Option or a Cell; `take(n)` is the
    iterator adapter, which only reads."""
    if arguments is None or name not in WRITING_METHODS:
        return False
    return name != 'take' or not arguments.strip()


def field_chain(code, pos):
    """The chain after `w.field` from `pos`: ([(segment, arguments)], end), where arguments is the text
    between a call's parentheses, or None where the segment is not called. Arguments and indexes may hold
    nested brackets, closures, char literals and line breaks; a group that never closes ends the chain."""
    segments = []
    while True:
        index = re.compile(r'\s*\[').match(code, pos)
        if index:
            end = balanced_end(code, index.end() - 1)
            if end is None:
                break
            pos = end
            continue
        if code.startswith('?', pos) and segments and segments[-1][1] is not None:
            pos += 1
            continue
        segment = CHAIN_SEGMENT.match(code, pos)
        if not segment:
            break
        after = segment.end()
        turbofish = TURBOFISH.match(code, after)
        if turbofish:
            end = balanced_end(code, turbofish.end() - 1)
            if end is None:
                break
            after = end
        arguments = None
        if code.startswith('(', after):
            end = balanced_end(code, after)
            if end is None:
                break
            arguments, after = code[after + 1:end - 1], end
        segments.append((segment[1], arguments))
        pos = after
    return segments, pos


# World split plan, step 2: the national stock ledger. Other domains change country pools and
# equipment stock only through the methods in these files, which still write at once and in order.
LEDGER_FILES = ('crates/country/src/pools/ledger.rs', 'crates/world/src/ledger.rs')
LEDGER_FIELDS = {
    'pools': None,
    'equipment': ('stockpiles', 'captured', 'train_stockpiles', 'named_inventory'),
    'logistics': ('train_inventory',),
}
LEDGER_METHODS = frozenset((
    'column_mut', 'air_columns_mut', 'count_mut', 'credit', 'debit', 'debit_floored', 'manpower_mut',
    'manpower_column_mut', 'credit_manpower', 'debit_manpower', 'restore_manpower', 'fuel_mut', 'credit_fuel',
    'debit_fuel', 'max_fuel_column_mut', 'conscription_law_column_mut', 'stock_row_mut', 'stock_mut',
    'captured_row_mut', 'captured_mut', 'captured_and_named_mut', 'train_stock_mut', 'named_stock_mut',
    'named_captured_mut', 'named_garrison_mut', 'named_garrison_and_stock_mut', 'division_equipment_mut',
    'take_division_equipment', 'assign_division_equipment', 'set_division_deficit', 'clear_division_deficit',
    'train_lots_mut', 'replace_train_lots', 'drop_empty_division_equipment',
))
LEDGER_OWNER = 'sim-economy'
# Direct stock writes outside the economy that a file may still keep, path -> sites. The 11 the counting
# fix found all moved to ledger methods; the list stays empty, and a file that needs one again names it here.
STOCK_LEDGER_BACKLOG: dict[str, int] = {}
# World split plan, step 5: an edit one domain's rule makes to another domain's state is a method on
# that state's own type, in one of these files, so the owning domain sees and reviews every way its state
# is changed from outside. The methods write at once and in the caller's order, like the ledger. Their
# calls are not counted as cross-domain writes; owner_method_calls counts them. States defined in
# aoww-world are edited in its file; `ExperienceState` lives in aoww-country, so its methods (step 6,
# air) are in a file of that crate.
OWNER_METHODS_FILES = ('crates/world/src/owner_methods.rs', 'crates/country/src/experience/owner_methods.rs',
                       'crates/country/src/owner_methods.rs', 'crates/world/src/division_owner_methods.rs',
                       'crates/world/src/core_owner_methods.rs')
OWNER_METHODS = {
    'diplomacy': ('set_embargo', 'open_market_access', 'add_guarantee', 'remove_guarantee', 'expire_truces'),
    ('diplomacy', 'factions'): ('clear_joined_day', 'clear_faction_rules'),
    'statecraft': ('ease_world_tension',),
    ('statecraft', 'war_goals'): ('set_justifying',),
    'controller': ('set_holder',),
    'state_owner': ('reassign_holders',),
    'alive': ('mark_dead',),
    'capital': ('seat_capital',),
    'war': ('add_war_contribution', 'cut_war_contribution', 'cut_first_war_contribution', 'drop_raid_cargo_wings',
            'for_each_raid_missile_origins', 'log_war', 'retain_war_log',
            'forget_goal_origins_between'),
    # The raid queue's methods: `w.war.conflicts.take_raid(..)`.
    ('war', 'conflicts'): ('raid_mut', 'raid_by_id_mut', 'take_raid', 'put_raid_back', 'record_raid', 'forget_raid_history_of'),
    'air': ('add_raid_cargo_wing', 'remove_wing', 'lose_wing_planes', 'restore_wing_mission', 'spend_air_experience',
            'remove_air_invasion_divisions', 'drop_air_invasion'),
    'naval': ('drop_naval_invasion',),
    'army_command': ('drop_division_from_armies', 'return_division_to_army'),
    'commerce': ('for_each_passing_missile_origins',),
    'politics': ('cut_war_support', 'spend_political_power'),
    'strategic': ('draw_missile_origins', 'take_missile_stock', 'add_missile_origins', 'return_nuclear_stock',
                  'draw_nuclear_stock', 'reset_nuclear_of'),
    'training_state': ('training_run_mut', 'set_recruit_manual', 'add_template', 'drop_training_of_template',
                       'queue_training', 'insert_training', 'replace_training_queue', 'clear_training_origin_sender',
                       'push_template'),
    'research': ('set_tech_manual', 'set_research_slot', 'take_research_slot', 'ensure_research_slot',
                 'spend_research_bonus'),
    'logistics': ('add_supply_disruption', 'carry_train_loss', 'supply_by_sea'),
    'combat': ('add_front_province',),
    'people': ('set_exile_air_crews', 'clear_agency_collaboration_with'),
    'countries': ('add_weekly_bombed', 'add_weekly_convoys_lost', 'decay_bombing_war_score', 'add_tension_generated',
                  'set_construction', 'set_last_war', 'take_construction_target', 'clear_construction_progress'),
    'experience': ('spend_command_power', 'refund_command_power', 'spend_army_experience', 'spend_navy_experience',
                   'refund_command_power_capped'),
    'occupation': ('clear_garrison_manpower', 'raise_state_compliance', 'set_state_compliance_owner'),
    'event_queue': ('queue_event', 'log_event'),
    'production': ('assign_unset_tank_lines', 'take_build_queue', 'set_build_queue', 'push_build_project',
                   'prepend_build_projects', 'set_build_manual'),
    'buildings': ('repair_infra_damage', 'raise_infra_bonus', 'repair_factory', 'repair_land_fort', 'convert_factory',
                  'add_state_building', 'add_fort_level'),
    'equipment': ('allow_designs_without_tech',),
    'resources': ('clear_refinery_rubber_bonus',),
    # The divisions are a plain `Vec<Division>`; their owner methods are the trait DivisionOwnerMethods
    # in crates/world/src/division_owner_methods.rs, implemented for that Vec.
    'divisions': ('take_division', 'add_division', 'restore_orders_of', 'retemplate_where', 'set_strength_and_exp_of',
                  'set_manual_order_where', 'set_manual_order_of_first', 'set_manual_order_at', 'wipe_out_divisions_of',
                  'set_directives_where'),
    # A subfield's owner methods: `w.strategic.special_projects.wreck_facilities_at(..)`.
    ('strategic', 'special_projects'): ('wreck_facilities_at', 'repair_damaged_facility', 'bind_support_scientist',
                                        'unbind_support_scientist', 'keep_support_bindings'),
}


def is_owner_method(field, segments):
    """Whether the chain after `w.field` calls an owner method of the field, or of a subfield with its own."""
    head = segments[0][0] if segments else ''
    if head in OWNER_METHODS.get(field, ()):
        return True
    return len(segments) > 1 and segments[1][0] in OWNER_METHODS.get((field, head), ())


def world_field_accesses(code):
    """(field, line, head, kind) for each write to a `w.` or `world.` field, where kind is 'ledger' for a call
    of a ledger method, 'owner' for a call of an owner method and 'write' for `&mut`, an assignment or a
    mutating call."""
    accesses = []
    for match in WORLD_FIELD_ACCESS.finditer(code):
        field = match[2]
        if field not in WORLD_FIELD_OWNERS:
            continue
        segments, end = field_chain(code, match.end())
        head = segments[0][0] if segments else ''
        line = code.count('\n', 0, match.start()) + 1
        if field in LEDGER_FIELDS and head in LEDGER_METHODS:
            accesses.append((field, line, head, 'ledger'))
            continue
        if len(segments) > 1 and (field, f'{head}.{segments[1][0]}') in WORLD_SUBFIELD_OWNERS:
            head = f'{head}.{segments[1][0]}'
        if is_owner_method(field, segments):
            accesses.append((field, line, head, 'owner'))
        elif (match[1] or WORLD_FIELD_ASSIGN.match(code, end)
              or any(is_writing_call(name, arguments) for name, arguments in segments)):
            accesses.append((field, line, head, 'write'))
    return accesses


def world_field_writes(code):
    """(field, line) for each write to a `w.` or `world.` field: `&mut`, an assignment or a mutating call.
    Ledger and owner method calls are not counted here; ledger_calls and owner_method_calls count them."""
    return [(field, line) for field, line, _, kind in world_field_accesses(code) if kind == 'write']


def is_stock_write(field, head):
    """Whether a direct write to `field` (first chain segment `head`) changes the national stock ledger."""
    subfields = LEDGER_FIELDS.get(field, ())
    return field in LEDGER_FIELDS and (subfields is None or head in subfields)


def domain_sources(root, crate):
    src = root / 'crates' / crate / 'src'
    if not src.is_dir():
        return []
    guarded = guarded_modules(src)
    return [p for p in sorted(src.rglob('*.rs')) if p not in guarded]


def cross_domain_writes(root):
    """{crate: {owner: count}} for production writes by a domain crate to fields it does not own."""
    table = {}
    for crate in DOMAIN_CRATES:
        counts = {}
        for path in domain_sources(root, crate):
            for field, _, head, kind in world_field_accesses(without_test_modules(path.read_text(encoding='utf-8'))):
                owner = field_owner(field, head)
                if kind == 'write' and owner != crate:
                    counts[owner] = counts.get(owner, 0) + 1
        if counts or (root / 'crates' / crate / 'src').is_dir():
            table[crate] = counts
    return table


def ledger_calls(root):
    """{crate: calls} for production calls of ledger methods by the domain crates that do not own the ledger."""
    table = {}
    for crate in DOMAIN_CRATES:
        if crate == LEDGER_OWNER:
            continue
        table[crate] = sum(1 for path in domain_sources(root, crate)
                           for *_, kind in world_field_accesses(without_test_modules(path.read_text(encoding='utf-8')))
                           if kind == 'ledger')
    return table


def owner_method_calls(root):
    """{crate: calls} for production calls of owner methods on state that another domain owns."""
    return {crate: sum(1 for path in domain_sources(root, crate)
                       for field, _, head, kind in world_field_accesses(without_test_modules(path.read_text(encoding='utf-8')))
                       if kind == 'owner' and field_owner(field, head) != crate)
            for crate in DOMAIN_CRATES}


def trait_method_names(code):
    """The methods declared in the `pub trait` blocks of `code`: an owner method set for a type of another
    crate, such as `DivisionOwnerMethods` for `Vec<Division>`, declares them there without `pub`."""
    names = []
    for match in re.finditer(r'\bpub\s+trait\s+\w+[^{;]*\{', code):
        end = balanced_end(code, match.end() - 1)
        if end is not None:
            names += re.findall(r'\bfn ([a-z_0-9]+)', code[match.end():end])
    return names


def owner_method_violations(root):
    """The owner methods named in OWNER_METHODS are the public functions of OWNER_METHODS_FILES."""
    defined, found = {}, False
    for rel in OWNER_METHODS_FILES:
        path = root / rel
        if path.is_file():
            found = True
            code = without_test_modules(path.read_text(encoding='utf-8'))
            for name in re.findall(r'\bpub fn ([a-z_0-9]+)', code) + trait_method_names(code):
                defined.setdefault(name, rel)
    if not found:
        return []
    listed = {name for names in OWNER_METHODS.values() for name in names}
    return ([{'file': OWNER_METHODS_FILES[0], 'rule': f'owner method `{name}` is listed but not defined'}
             for name in sorted(listed - defined.keys())]
            + [{'file': defined[name], 'rule': f'owner method `{name}` is not in OWNER_METHODS'}
               for name in sorted(defined.keys() - listed)])


def stock_ledger_violations(root):
    """Only the economy writes pools and equipment stock directly; other domains go through the ledger methods."""
    violations, backlog = [], {}
    for crate in DOMAIN_CRATES:
        if crate == LEDGER_OWNER:
            continue
        for path in domain_sources(root, crate):
            code = without_test_modules(path.read_text(encoding='utf-8'))
            rel = path.relative_to(root).as_posix()
            sites = [(field, line, head) for field, line, head, kind in world_field_accesses(code)
                     if kind == 'write' and is_stock_write(field, head)]
            backlog[rel] = len(sites)
            if len(sites) <= STOCK_LEDGER_BACKLOG.get(rel, 0):
                continue
            for field, line, head in sites:
                violations.append({'file': f'{rel}:{line}',
                                   'rule': f'{crate} writes `{field}.{head}` directly; change national stock '
                                           f'through a ledger method in {" or ".join(LEDGER_FILES)}'})
    for rel, allowed in sorted(STOCK_LEDGER_BACKLOG.items()):
        found = backlog.get(rel, 0)
        if (root / rel).is_file() and found < allowed:
            violations.append({'file': rel, 'rule': f'{rel} has {found} direct stock writes, fewer than the {allowed} '
                                                    f'in STOCK_LEDGER_BACKLOG; lower or remove its entry'})
    defined = set()
    for rel in LEDGER_FILES:
        path = root / rel
        if path.is_file():
            defined.update(re.findall(r'\bpub fn ([a-z_0-9]+)', without_test_modules(path.read_text(encoding='utf-8'))))
    if defined:
        for name in sorted(LEDGER_METHODS - defined):
            violations.append({'file': LEDGER_FILES[0], 'rule': f'ledger method `{name}` is listed but not defined'})
        for name in sorted(defined - LEDGER_METHODS):
            violations.append({'file': LEDGER_FILES[0], 'rule': f'ledger method `{name}` is not in LEDGER_METHODS'})
    return violations


def cross_domain_write_ratchet(root):
    """A domain crate's writes to other domains' `World` fields must not grow."""
    violations = []
    for crate, counts in cross_domain_writes(root).items():
        count, limit = sum(counts.values()), CROSS_DOMAIN_WRITE_LIMITS.get(crate, 0)
        if count > limit:
            violations.append({'file': f'crates/{crate}/src',
                               'rule': f'{crate} writes other domains\' World fields at {count} sites, over the limit of '
                                       f'{limit}; take a view of the fields it changes, or ask the owning domain'})
    return violations


def world_field_owner_violations(root):
    """Every `World` field needs an owner in WORLD_FIELD_OWNERS, so a new field also names its domain."""
    path = root / WORLD_STATE_FILE
    if not path.is_file():
        return []
    source = path.read_text(encoding='utf-8')
    start = source.find('pub struct World {')
    if start < 0:
        return []
    body = source[start:source.find('\n}\n', start)]
    fields = re.findall(r'^    pub(?:\([a-z:]+\))? ([a-z_0-9]+):', body, re.MULTILINE)
    return [{'file': WORLD_STATE_FILE, 'rule': f'World field `{field}` has no owner in WORLD_FIELD_OWNERS'}
            for field in fields if field not in WORLD_FIELD_OWNERS]


HOST_TRAIT = re.compile(r'\bpub\s+trait\s+(\w*Host)\b[^{;]*\{')
TRAIT_FN = re.compile(r'\bfn\s+\w+')


def host_method_counts(root):
    """{crate: {trait: methods}} for the `*Host` traits a crate declares."""
    table = {}
    for crate in HOST_TRAIT_CRATES:
        traits = {}
        for path in domain_sources(root, crate):
            code = without_test_modules(path.read_text(encoding='utf-8'))
            for match in HOST_TRAIT.finditer(code):
                depth, end = 1, match.end()
                while end < len(code) and depth:
                    depth += (code[end] == '{') - (code[end] == '}')
                    end += 1
                traits[match[1]] = len(TRAIT_FN.findall(code[match.end():end - 1]))
        if traits:
            table[crate] = traits
    return table


def host_method_ratchet(root):
    """The `*Host` traits must not grow: a new need of the rest of the World goes through a view."""
    violations = []
    for crate, traits in host_method_counts(root).items():
        count, limit = sum(traits.values()), HOST_METHOD_LIMITS.get(crate, 0)
        if count > limit:
            violations.append({'file': f'crates/{crate}/src',
                               'rule': f'{crate} host traits have {count} methods, over the limit of {limit}'})
    return violations


def domain_table(root):
    """Markdown: who writes whose `World` fields, and the host methods of each crate."""
    table = cross_domain_writes(root)
    hosts = host_method_counts(root)
    ledger = ledger_calls(root)
    owner_calls = owner_method_calls(root)
    owners = [*DOMAIN_CRATES[:-1], 'core']
    lines = ['| writer | ' + ' | '.join(owners) + ' | total | ledger calls | owner-method calls | host methods |',
             '| --- |' + ' ---: |' * (len(owners) + 4)]
    for crate, counts in table.items():
        cells = ['-' if owner == crate else str(counts.get(owner, 0)) for owner in owners]
        lines.append(f'| {crate} | ' + ' | '.join(cells) + f' | {sum(counts.values())} | {ledger.get(crate, "-")} '
                     f'| {owner_calls.get(crate, 0)} | {sum(hosts.get(crate, {}).values())} |')
    return '\n'.join(lines) + '\n'


# Simulation randomness comes only from `aoww_types::rng` (one SplitMix64 source, one salt per
# `Stream`), so no system draws from a mixer of its own that could correlate with another's.
RNG_HOME = 'crates/types/src/rng.rs'
# Crates outside the simulation: their randomness (sound, assets, UI) stays separate.
NON_SIM_CRATES = {'assets', 'audio', 'commands', 'mount', 'profile', 'query', 'query-model', 'save-io', 'types'}
# The SplitMix64, Murmur3 and xxHash mixing constants that hand-written random draws used.
MIXER_CONSTANTS = {
    '9e3779b97f4a7c15', 'bf58476d1ce4e5b9', '94d049bb133111eb', 'ff51afd7ed558ccd', 'c4ceb9fe1a85ec53',
    'c2b2ae3d27d4eb4f', 'd6e8feb86659fd93', '9e3779b9', '9e3779b1', '85ebca6b', 'c2b2ae35', '27d4eb2f', '165667b1',
}
# Fingerprints that use a mixing constant but draw nothing random: path -> (count, reason).
MIXER_ALLOWLIST = {
    'crates/sim-naval-air/src/sea_access.rs': (1, 'sea-route fingerprint for the access cache'),
    'crates/sim-naval-air/src/naval_spotting.rs': (3, 'saved revision id of an anonymous fleet sighting'),
    'crates/core/src/sim/world/world_ai.rs': (1, 'rail-network fingerprint for the AI planning cache'),
}


def mixer_constants_in(source):
    """Mixing constants in non-test code, comments and strings ignored."""
    literals = re.finditer(r'\b0[xX]([0-9a-fA-F_]+)', without_test_modules(source))
    return sum(1 for m in literals if m[1].replace('_', '').lower().lstrip('0') in MIXER_CONSTANTS)


def rng_source_violations(root):
    """Simulation crates draw only through `aoww_types::rng`: no hand-written mixers."""
    violations = []
    for path in sorted((root / 'crates').glob('*/src/**/*.rs')):
        relative = path.relative_to(root).as_posix()
        crate = path.relative_to(root / 'crates').parts[0]
        if relative == RNG_HOME or crate in NON_SIM_CRATES or path.name.endswith(('tests.rs', '_test.rs')):
            continue
        count = mixer_constants_in(path.read_text(encoding='utf-8'))
        allowed, reason = MIXER_ALLOWLIST.get(relative, (0, ''))
        if count > allowed:
            violations.append({'file': relative, 'rule': f'{count} random-mixer constants (allowed {allowed}{": " + reason if reason else ""}); '
                               'draw with aoww_types::rng::{roll, unit, chance, below, index, StreamRng} and a Stream'})
    return violations


PARALLEL_GATE_HOME = 'crates/types/src/parallel.rs'
# Crates without simulation or query work: asset decoding, audio, data mounting, profiling.
PARALLEL_GATE_EXEMPT = {'assets', 'audio', 'mount', 'profile', 'save-io', 'types'}
PARALLEL_CALL = re.compile(r'par_iter|par_chunks|into_par_iter|par_sort|par_extend|par_bridge|rayon::join|rayon::scope|'
                           r'in_place_scope|current_num_threads')
SIZE_LITERAL = re.compile(r'(?:\.len\(\)|\b[a-z_][a-z0-9_]*)\s*(?:>=|<=|<|>)\s*\d{2,}\b')


def parallel_gate_violations(root):
    """A parallel path's size cut-off is a named `Gate` in aoww_types::parallel, so tests can force it open."""
    violations = []
    for path in sorted((root / 'crates').glob('*/src/**/*.rs')):
        relative = path.relative_to(root).as_posix()
        crate = path.relative_to(root / 'crates').parts[0]
        if crate in PARALLEL_GATE_EXEMPT or path.name.endswith(('tests.rs', '_test.rs')) or '/testkit' in relative:
            continue
        lines = without_test_modules(path.read_text(encoding='utf-8')).splitlines()
        flagged = set()
        for i, line in enumerate(lines):
            if not PARALLEL_CALL.search(line):
                continue
            for j in range(max(0, i - 6), i + 1):
                if j not in flagged and 'with_min_len' not in lines[j] and SIZE_LITERAL.search(lines[j]):
                    flagged.add(j)
                    violations.append({'file': relative, 'line': j + 1,
                                       'rule': f'size literal beside a parallel path: `{lines[j].strip()[:80]}`; '
                                               f'name it as a Gate in {PARALLEL_GATE_HOME} and test with `.open(len)`'})
    return violations

def workspace_lint_violations(root):
    """Every workspace member must inherit the workspace lints (unsafe_code = forbid)."""
    if not (root / "Cargo.toml").exists():
        return []
    manifest = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))
    violations = []
    if manifest.get("workspace", {}).get("lints", {}).get("rust", {}).get("unsafe_code") != "forbid":
        violations.append("Cargo.toml: [workspace.lints.rust] must set unsafe_code = \"forbid\"")
    members = [root / "Cargo.toml"] + [root / m / "Cargo.toml" for m in manifest["workspace"]["members"]]
    for path in members:
        data = tomllib.loads(path.read_text(encoding="utf-8"))
        if data.get("lints", {}).get("workspace") is not True:
            violations.append(f"{path.relative_to(root).as_posix()}: missing [lints] workspace = true")
    return violations


def workspace_leaf_coverage(root):
    """Ensure every workspace leaf crate under crates/ (except crates/core) is registered in LEAF_EDGES."""
    if not (root / "Cargo.toml").exists():
        return []
    manifest = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))
    members = manifest.get("workspace", {}).get("members", [])
    workspace_leaves = set()
    for member in members:
        rel = Path(member)
        if len(rel.parts) == 2 and rel.parts[0] == "crates" and rel.parts[1] != "core":
            pkg_manifest = root / rel / "Cargo.toml"
            pkg = (
                tomllib.loads(pkg_manifest.read_text(encoding="utf-8")).get("package", {}).get("name")
                if pkg_manifest.is_file()
                else None
            )
            workspace_leaves.add(pkg or f"aoww-{rel.parts[1]}")
    violations = []
    workspace_leaves -= set(DOWNSTREAM_EDGES)
    for pkg in sorted(workspace_leaves - set(LEAF_EDGES)):
        violations.append({
            "file": "scripts/check_architecture.py",
            "package": pkg,
            "rule": "workspace leaf crate must be registered in LEAF_EDGES",
        })
    for pkg in sorted(set(LEAF_EDGES) - workspace_leaves):
        violations.append({
            "file": "scripts/check_architecture.py",
            "package": pkg,
            "rule": "LEAF_EDGES entry must correspond to a workspace leaf crate",
        })
    return violations


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument("--out", type=Path)
    parser.add_argument("--domain-table", action="store_true",
                        help="print who writes whose World fields as a Markdown table and exit")
    args = parser.parse_args()
    if args.domain_table:
        print(domain_table(args.root), end='')
        return 0
    graphs = {}
    for package, features in (("aoww-core", ""), ("aoww-core", "real-data-tests"),
                              ("aoww-core", "test-support"), ("aoww-script", ""), ("aoww-script-ops", ""), ("aoww-navy", ""),
                              ("aoww-profile", ""), ("aoww-assets", ""), ("aoww-assets", "gui"),
                              ("aoww-audio", ""), ("aoww-mount", ""), ("aoww-mount", "original-data"),
                              ("aoww-types", ""), ("aoww-save", ""), ("aoww-save-io", ""), ("aoww-data", ""), ("aoww-rules", ""), ("aoww-economy", ""), ("aoww-diplomacy", ""), ("aoww-country", ""), ("aoww-intel", ""), ("aoww-logistics", ""),
                              ("aoww-tactics", ""), ("aoww-tactics", "real-data-tests"),
                              ("aoww-air-combat", ""), ("aoww-air-combat", "test-support"),
                              ("aoww-operatives", ""), ("aoww-operatives", "real-data-tests"), ("aoww-air-service", ""),
                              ("aoww-world", ""), ("aoww-world", "layout-proofs"), ("aoww-world", "test-support"),
                              ("aoww-sim-intel", ""), ("aoww-sim-economy", ""), ("aoww-sim-politics", ""),
                              ("aoww-sim-naval-air", ""), ("aoww-sim-land", ""), ("aoww-sim-personnel", ""), ("aoww-world-init", ""), ("aoww-sim-ai", ""),
                              ("aoww-ai-api", ""), ("aoww-commands", ""), ("aoww-query-model", ""), ("aoww-query", ""), ("aoww-query", "test-support")):
        command = ["cargo", "tree", "--locked", "--offline", "--package", package,
                   "--no-default-features", "--edges", "normal,build,dev" if package in ("aoww-query", "aoww-query-model") else "normal,build",
                   "--prefix", "none"]
        if features:
            command += ["--features", features]
        result = subprocess.run(command, cwd=args.root, capture_output=True, text=True, check=True)
        dependencies = sorted({line.split()[0] for line in result.stdout.splitlines() if line.strip()})
        forbidden = FORBIDDEN.copy()
        if package == "aoww-audio":
            forbidden.difference_update({"cpal", "lewton"})
        if package == "aoww-assets" and features == "gui":
            forbidden.difference_update({"png", "glam"})
        if package in {"aoww-profile", "aoww-assets", "aoww-audio", "aoww-mount", "aoww-ai-api", "aoww-commands", "aoww-query-model", "aoww-query"}:
            forbidden.update({"aoww-core", "aoww-sim-ai"})
        if package == "aoww-core" and not features:
            forbidden.add("aoww-sim-ai")
        if package == "aoww-core":
            forbidden.add("aoww-query-model")
        if package == "aoww-query-model":
            forbidden.add("aoww-commands")
            forbidden.update(name for name in dependencies if name.startswith("aoww-sim-"))
        leaked = sorted(forbidden.intersection(dependencies) - {package})
        graphs[package + (':' + features if features else '')] = {"dependencies": dependencies, "forbidden": leaked, "command": command}
    sources = source_boundary(args.root)
    sources['violations'].extend(leaf_dependencies(args.root))
    sources['violations'].extend(workspace_leaf_coverage(args.root))
    sources['violations'].extend(workspace_lint_violations(args.root))
    sources['violations'].extend(world_field_ratchet(args.root))
    sources['violations'].extend(core_test_guards(args.root))
    sources['violations'].extend(core_wildcard_import_ratchet(args.root))
    sources['violations'].extend(impl_world_method_ratchet(args.root))
    sources['violations'].extend(raw_country_param_ratchet(args.root))
    sources['violations'].extend(sim_crate_ratchets(args.root))
    sources['violations'].extend(sim_query_view_ratchet(args.root))
    sources['violations'].extend(world_field_owner_violations(args.root))
    sources['violations'].extend(cross_domain_write_ratchet(args.root))
    sources['violations'].extend(stock_ledger_violations(args.root))
    sources['violations'].extend(owner_method_violations(args.root))
    sources['violations'].extend(host_method_ratchet(args.root))
    sources['violations'].extend(rng_source_violations(args.root))
    sources['violations'].extend(parallel_gate_violations(args.root))
    report = {"state": "FAIL" if any(g["forbidden"] for g in graphs.values()) or sources['violations'] else "PASS", "graphs": graphs, "sources": sources}
    if args.out:
        args.out.parent.mkdir(parents=True, exist_ok=True)
        args.out.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(report))
    return int(report["state"] != "PASS")


if __name__ == "__main__":
    raise SystemExit(main())
