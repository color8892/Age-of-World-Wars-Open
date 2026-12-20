#!/usr/bin/env python3
"""Which `World` fields each phase of the simulated hour reads and writes (World split plan, step 0).

  python scripts/phase_table.py [--root DIR] [--fields]

Each phase in PHASES names the functions that `crates/core/src/sim/hourly.rs` calls for it. The
script follows their calls through the workspace's production code and collects every `w.field`
and `world.field` access it reaches, with the same patterns as the architecture check, and prints
a Markdown table of the domains each phase reads (R) and writes (W). `--fields` adds the written
fields and the pairs of loop phases whose fields do not overlap.

Calls are resolved by name: a `use` import or a path picks the module, a bare name looks in the
same file, module and crate, and a method call takes every method of that name, so a phase may
reach more than it really does. Accesses through other variable names, function pointers and
closures stored in fields are not seen, so it may also miss some. Use the table to choose which
phases are worth checking by hand, not as proof that two phases can run side by side.
"""
from __future__ import annotations

import argparse
import re
import sys
import tomllib
from dataclasses import dataclass, field
from pathlib import Path

import check_architecture as architecture

HOURLY = 'crates/core/src/sim/hourly.rs'
# The phases of one simulated hour, in the order `hours()` runs them, with the functions it calls for
# each as they are written there. Day start and day end run once a day around the hourly loop.
PHASES = (
    ('day start', 'day', ('reconcile_lend_lease_origins', 'refresh_hourly_supply_demand', 'advance_air_invasion_preparation')),
    ('unit fuel', 'hour', ('FuelReachCache::reach', 'crate::sim::unit_fuel::prepare::prepare_unit_fuel_hour_with_reach_cached')),
    ('naval navigation', 'hour', ('naval_hourly_work', 'aoww_sim_naval_air::hourly::navigation')),
    ('naval search and operations', 'hour', ('aoww_sim_naval_air::hourly::search_and_operations', 'CoreSpottingHost::new')),
    ('air and carriers', 'hour', ('air_hourly_work', 'aoww_sim_naval_air::hourly::air_and_carriers')),
    ('air and naval losses', 'hour', ('settle_air_naval_losses',)),
    ('military deadlines', 'hour', ('settle_military_deadlines',)),
    ('sea refuel deliveries', 'hour', ('settle_sea_refuel_deliveries',)),
    ('hourly supply demand', 'hour', ('refresh_hourly_supply_demand',)),
    ('next boundary', 'hour', ('prepare_naval_support_wear_interval', 'needs_every_hour', 'next_boundary')),
    ('land battle batch', 'hour', ('hours_batch',)),
    ('naval support wear', 'hour', ('advance_naval_support_wear',)),
    ('refit port captures', 'hour', ('settle_naval_refit_port_captures',)),
    ('air invasion preparation', 'hour', ('advance_air_invasion_preparation',)),
    ('border wars', 'hour', ('tick_border_wars_hour',)),
    ('day end', 'day', (
        'apply_combat_army_experience', 'award_lend_lease_land_combat', 'award_named_lend_lease_land_combat',
        'gain_land_unit_mastery', 'apply_province_attrition', 'settle_combat_fort_damage', 'settle_peace_combat_credit',
        'record_peace_capture', 'settle_battle_capture')),
)
# Calls in `hours()` that are not phases: timing, the scheduler's own predicates and the loop's guards.
NOT_PHASES = frozenset((
    'timed', 'runtime_timed', 'default', 'reach', 'is_some', 'is_empty', 'into_iter', 'enumerate', 'map', 'collect',
    'iter', 'copied', 'get', 'unwrap_or', 'with_capacity', 'entry', 'or_insert', 'filter_map', 'sort_unstable', 'to_u16',
    'to_u32', 'len', 'has_due_military_deadline', 'drop', 'Some', 'Ok', 'vec', 'new',
))
# The static data: read by every phase, written by none.
SKIP_FIELDS = frozenset(('st',))
# Script effects can change any field. A phase that reaches them is marked in the `script` column, and
# the walk stops there, so the domain columns show what the phase's own rules touch.
SCRIPT_EFFECTS = 'crates/core/src/script/effect_dispatch'
DOMAINS = (*architecture.DOMAIN_CRATES[:-1], 'core')

FN_DEF = re.compile(r'\bfn\s+([A-Za-z_]\w*)\s*(?:<[^>{;]*>)?\s*\(')
SELF_PARAM = re.compile(r"\s*(?:&\s*(?:'\w+\s+)?(?:mut\s+)?)?(?:mut\s+)?self\b")
PATH_CALL = re.compile(r'((?:[A-Za-z_]\w*\s*::\s*)+)([A-Za-z_]\w*)\s*(?:::\s*<[^>;{}]*>)?\s*\(')
BARE_CALL = re.compile(r'(?<![\w.:])([a-z_]\w*)\s*(?:::\s*<[^>;{}]*>)?\s*\(')
WORLD_ARG = re.compile(r'(?<![\w.])(?:w|world)\b(?!\s*:)')
METHOD_CALL = re.compile(r'\.\s*([a-z_]\w*)\s*(?:::\s*<[^>;{}]*>)?\s*\(')
USE = re.compile(r'\buse\s+([^;]+);')
# `impl<..> Trait<..> for Type<..> {` or `impl Type {`: the last path segment before the generics names the type.
IMPL = re.compile(r'\bimpl\b(?:\s*<[^{;]*?>)?[^{;]*?(?:\bfor\s+)?(?:[A-Za-z_]\w*\s*::\s*)*([A-Z]\w*)\s*(?:<[^{;]*>)?\s*(?:where[^{;]*)?\{')
# Statements behind a feature (in production code, the test-support observers); strings are masked, so any feature.
TEST_SUPPORT = re.compile(r'#\[cfg\(feature\s*=\s*"?[\w\s-]*"?\s*\)\]')
KEYWORDS = frozenset(('if', 'while', 'match', 'for', 'return', 'fn', 'loop', 'in', 'as', 'let', 'move', 'else', 'where',
                      'impl', 'mut', 'ref', 'dyn', 'pub', 'crate', 'super', 'self', 'unsafe', 'async', 'await'))
# A method name with more definitions than this is too common to follow without type information.
METHOD_FANOUT = 8


@dataclass
class Function:
    name: str
    crate: str
    file: str
    modules: tuple[str, ...]
    method: bool
    body: str
    impl_type: str = ''
    reads: set[str] = field(default_factory=set)
    writes: set[str] = field(default_factory=set)

    @property
    def key(self):
        return (self.file, self.name, self.body[:64])


def matching_paren(code, start):
    depth = 0
    for at in range(start, len(code)):
        depth += (code[at] in '([') - (code[at] in ')]')
        if depth == 0:
            return at
    return len(code)


def block_end(code, start):
    depth = 0
    for at in range(start, len(code)):
        depth += (code[at] == '{') - (code[at] == '}')
        if depth == 0:
            return at + 1
    return len(code)


def expand_use(tree, prefix=()):
    """(alias, path segments) for one `use` tree such as `a::{b, c::d as e}`."""
    tree = re.sub(r'\s*(::|\{|\}|,)\s*', r'\1', tree.strip())
    if '{' in tree:
        head, _, rest = tree.partition('{')
        inner = rest[:rest.rfind('}')]
        base = prefix + tuple(s for s in head.split('::') if s)
        parts, depth, start = [], 0, 0
        for at, ch in enumerate(inner):
            depth += (ch == '{') - (ch == '}')
            if ch == ',' and depth == 0:
                parts.append(inner[start:at])
                start = at + 1
        parts.append(inner[start:])
        return [item for part in parts if part for item in expand_use(part, base)]
    renamed = re.fullmatch(r'(.*?)\s+as\s+(\w+)', tree)
    path, alias = (renamed[1], renamed[2]) if renamed else (tree, '')
    segments = prefix + tuple(s for s in path.split('::') if s)
    if segments and segments[-1] == 'self':
        segments = segments[:-1]
    if not segments or segments[-1] == '*' or alias == '_':
        return []
    return [(alias or segments[-1], segments)]


def without_test_support(body):
    """Mask each statement or block behind `#[cfg(feature = "test-support")]` (its string is already masked)."""
    for match in reversed(list(TEST_SUPPORT.finditer(body))):
        start = match.end()
        brace, semicolon = body.find('{', start), body.find(';', start)
        let = re.match(r'\s*let\b', body[start:])
        end = semicolon + 1 if let or brace < 0 or 0 <= semicolon < brace else block_end(body, brace)
        body = body[:match.start()] + re.sub(r'[^\n]', ' ', body[match.start():end]) + body[end:]
    return body


def imports_of(code):
    names = {}
    for match in USE.finditer(code):
        for alias, segments in expand_use(match[1]):
            names[alias] = segments
    return names


def accesses(body):
    """(reads, writes) of `World` fields in a function body; ledger and owner method calls are writes."""
    writes = {f for f, _, _, _ in architecture.world_field_accesses(body)}
    write_lines = {(f, line) for f, line, _, _ in architecture.world_field_accesses(body)}
    reads = set()
    for match in architecture.WORLD_FIELD_ACCESS.finditer(body):
        name = match[2]
        if name in architecture.WORLD_FIELD_OWNERS and (name, body.count('\n', 0, match.start()) + 1) not in write_lines:
            reads.add(name)
    return reads - SKIP_FIELDS, writes - SKIP_FIELDS


class Workspace:
    def __init__(self, root: Path):
        self.root = root
        self.by_name: dict[str, list[Function]] = {}
        self.imports: dict[str, dict[str, tuple[str, ...]]] = {}
        self.crate_of_dir: dict[str, str] = {}
        depends: dict[str, set[str]] = {}
        for manifest in sorted((root / 'crates').glob('*/Cargo.toml')):
            data = tomllib.loads(manifest.read_text(encoding='utf-8'))
            crate = data.get('package', {}).get('name', '').replace('-', '_')
            self.crate_of_dir[manifest.parent.name] = crate
            depends[crate] = {name.replace('-', '_') for name in data.get('dependencies', {}) if name.startswith('aoww')}
            src = manifest.parent / 'src'
            if src.is_dir():
                self._index(src, crate)
        # The crates whose functions a crate can call: itself and its dependencies, transitively.
        self.visible: dict[str, set[str]] = {}
        for crate in depends:
            seen, pending = {crate}, [crate]
            while pending:
                for dep in depends.get(pending.pop(), ()):
                    if dep not in seen:
                        seen.add(dep)
                        pending.append(dep)
            self.visible[crate] = seen

    def _index(self, src, crate):
        for path in sorted(src.rglob('*.rs')):
            if path.name.endswith('_tests.rs') or path.name == 'tests.rs' or 'tests' in path.relative_to(src).parts:
                continue
            code = architecture.without_test_modules(path.read_text(encoding='utf-8'))
            rel = path.relative_to(self.root).as_posix()
            self.imports[rel] = imports_of(code)
            modules = tuple(p for p in path.relative_to(src).with_suffix('').parts if p not in ('mod', 'lib', 'main'))
            impls = []
            for header in IMPL.finditer(code):
                brace = header.end() - 1
                impls.append((brace, block_end(code, brace), header[1]))
            for match in FN_DEF.finditer(code):
                close = matching_paren(code, match.end() - 1)
                semicolon, brace = code.find(';', close), code.find('{', close)
                if brace < 0 or 0 <= semicolon < brace:
                    continue  # A trait method without a default body.
                body = without_test_support(code[brace:block_end(code, brace)])
                impl_type = next((t for start, end, t in reversed(impls) if start < match.start() < end), '')
                function = Function(match[1], crate, rel, modules, bool(SELF_PARAM.match(code, match.end())), body, impl_type)
                function.reads, function.writes = accesses(body)
                self.by_name.setdefault(match[1], []).append(function)

    def resolve(self, name, qualifier, file, crate, modules):
        """Definitions a call of `qualifier::name` in `file` may reach."""
        candidates = self.by_name.get(name, [])
        if not candidates:
            return []
        segments = tuple(s for s in re.split(r'\s*::\s*', qualifier) if s) if qualifier else ()
        imports = self.imports.get(file, {})
        if segments and segments[0] in imports:
            segments = imports[segments[0]] + segments[1:]
        elif not segments and name in imports:
            segments = imports[name][:-1]
        if not segments:
            for scope in (lambda f: f.file == file, lambda f: f.crate == crate and f.modules[:-1] == modules[:-1],
                          lambda f: f.crate == crate):
                found = [f for f in candidates if scope(f) and not f.method]
                if found:
                    return found
            return []
        target_crate = crate if segments[0] in ('crate', 'self', 'super') else segments[0] if segments[0].startswith('aoww') else None
        inner = [s for s in segments if s not in ('crate', 'self', 'super') and s != target_crate]
        typed = [s for s in inner if s[:1].isupper()]
        inner = [s for s in inner if not s[:1].isupper()]
        pool = [f for f in candidates if target_crate is None or f.crate == target_crate] or candidates
        if typed:
            pool = [f for f in pool if f.impl_type == typed[-1]] or pool
        if inner:
            narrowed = [f for f in pool if inner[-1] in f.modules]
            pool = narrowed or pool
        return pool

    def calls(self, function):
        """What a function may call with the World: only a call that is handed `w` or `world` can reach its
        fields, since no function makes a World of its own and `World` has no methods."""
        found = []
        body = function.body
        visible = self.visible.get(function.crate, {function.crate})

        def handed_world(match):
            close = matching_paren(body, match.end() - 1)
            return WORLD_ARG.search(body, match.end(), close) is not None

        for match in PATH_CALL.finditer(body):
            if handed_world(match):
                found += self.resolve(match[2], match[1], function.file, function.crate, function.modules)
        for match in BARE_CALL.finditer(body):
            if match[1] not in KEYWORDS and handed_world(match):
                found += self.resolve(match[1], '', function.file, function.crate, function.modules)
        for match in METHOD_CALL.finditer(body):
            if handed_world(match):
                methods = [f for f in self.by_name.get(match[1], []) if f.method and f.crate in visible]
                if len(methods) <= METHOD_FANOUT:
                    found += methods
        return [f for f in found if f.crate in visible]

    def entry(self, reference):
        """The definitions that `reference`, as written in hourly.rs, names."""
        qualifier, _, name = reference.rpartition('::')
        modules = ('sim', 'hourly')
        if qualifier and qualifier[:1].isupper():
            return [f for f in self.by_name.get(name, []) if f.impl_type == qualifier]
        return self.resolve(name, qualifier, HOURLY, 'aoww_core', modules)

    def reach(self, references):
        """(reads, writes, functions, script) over every function the references reach before script effects."""
        pending = [f for ref in references for f in self.entry(ref)]
        seen = {}
        script = False
        while pending:
            function = pending.pop()
            if function.key in seen:
                continue
            if function.file.startswith(SCRIPT_EFFECTS):
                script = True
                continue
            seen[function.key] = function
            pending.extend(self.calls(function))
        reads = set().union(*(f.reads for f in seen.values())) if seen else set()
        writes = set().union(*(f.writes for f in seen.values())) if seen else set()
        return reads - writes, writes, len(seen), script


def phase_rows(root):
    workspace = Workspace(root)
    rows = []
    for name, when, references in PHASES:
        reads, writes, functions, script = workspace.reach(references)
        rows.append((name, when, reads, writes, functions, script))
    return rows


def unresolved_entries(root):
    """Phase entries that no longer name a function, so a renamed or moved call is noticed."""
    workspace = Workspace(root)
    return [ref for _, _, refs in PHASES for ref in refs if not workspace.entry(ref)]


def uncovered_calls(root):
    """Functions `hours()` calls that no phase names, so a new step in the hour is noticed."""
    path = root / HOURLY
    if not path.is_file():
        return []
    code = architecture.without_test_modules(path.read_text(encoding='utf-8'))
    match = re.search(r'\bfn\s+hours\s*\(', code)
    if not match:
        return []
    brace = code.find('{', matching_paren(code, match.end() - 1))
    body = without_test_support(code[brace:block_end(code, brace)])
    named = {ref.rpartition('::')[2] for _, _, refs in PHASES for ref in refs}
    called = {m[2] for m in PATH_CALL.finditer(body)} | {m[1] for m in BARE_CALL.finditer(body)}
    called |= {m[1] for m in METHOD_CALL.finditer(body)}
    return sorted(c for c in called - named - NOT_PHASES - KEYWORDS if c[:1].islower() or c[:1] == '_')


def owners(fields):
    return {architecture.WORLD_FIELD_OWNERS[f] for f in fields}


def table(rows, with_fields=False):
    lines = ['| phase | runs | ' + ' | '.join(DOMAINS) + ' | script | functions |',
             '| --- | --- |' + ' :---: |' * (len(DOMAINS) + 1) + ' ---: |']
    for name, when, reads, writes, functions, script in rows:
        written, read = owners(writes), owners(reads)
        cells = ['W' if d in written else 'R' if d in read else '' for d in DOMAINS]
        lines.append(f'| {name} | {when} | ' + ' | '.join(cells) + f' | {"yes" if script else ""} | {functions} |')
    if with_fields:
        lines += ['', '| phase | writes |', '| --- | --- |']
        lines += [f'| {name} | {", ".join(f"`{f}`" for f in sorted(writes))} |' for name, _, _, writes, _, _ in rows]
        hourly = [r for r in rows if r[1] == 'hour' and not r[5]]
        apart = [(a[0], b[0]) for i, a in enumerate(hourly) for b in hourly[i + 1:]
                 if not a[3] & (b[2] | b[3]) and not b[3] & (a[2] | a[3])]
        lines += ['', 'Loop phases without script effects whose fields do not overlap: ' + ('; '.join(f'{a} / {b}' for a, b in apart) or 'none') + '.']
    return '\n'.join(lines) + '\n'


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('--root', type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument('--fields', action='store_true', help='also list written fields and non-overlapping phases')
    args = parser.parse_args(argv)
    missing, uncovered = unresolved_entries(args.root), uncovered_calls(args.root)
    if missing or uncovered:
        for ref in missing:
            print(f'{HOURLY}: phase entry `{ref}` names no function', file=sys.stderr)
        for call in uncovered:
            print(f'{HOURLY}: hours() calls `{call}`, which no phase in scripts/phase_table.py names', file=sys.stderr)
        return 1
    print(table(phase_rows(args.root), args.fields), end='')
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
