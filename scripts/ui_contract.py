"""Extract the UI names the GUI code depends on and check a layout root defines them.

The contract is the set of window, sprite and font names written as string
literals in src/. Names built at run time are invisible here and are listed
by --report so they can be reviewed by hand.
"""
import argparse
import json
import re
from pathlib import Path

WINDOW = re.compile(r'windows\.get\("([A-Za-z0-9_]+)"\)')
SPRITE = re.compile(r'"(GFX_[A-Za-z0-9_]+)"')
FONT = re.compile(r'"(hoi_[A-Za-z0-9_]+)"')
DYNAMIC = re.compile(r'windows\.get\((?!")[^)]*\)|format!\("(?:GFX_|hoi_)[^"]*\{')
DEFINED = re.compile(r'\bname\s*=\s*"([^"]+)"')


def without_tests(source):
    """Drop #[cfg(test)] modules so test-only fixtures do not become requirements."""
    out, depth, skipping = [], 0, False
    lines = source.split('\n')
    i = 0
    while i < len(lines):
        line = lines[i]
        if not skipping and line.strip().startswith('#[cfg(test)]'):
            j = i + 1
            while j < len(lines) and lines[j].strip().startswith('#['):
                j += 1
            if j < len(lines) and re.match(r'\s*(pub(\([^)]*\))?\s+)?mod\s+\w+\s*\{', lines[j]):
                skipping, depth, i = True, 0, j
                continue
        if skipping:
            depth += line.count('{') - line.count('}')
            if depth <= 0 and i > 0 and '{' in ''.join(lines[max(0, i - 0):i + 1]) or depth <= 0 and line.strip() == '}':
                skipping = False
            i += 1
            continue
        out.append(line)
        i += 1
    return '\n'.join(out)


def source_files(root):
    for directory in ('src/gpu', 'crates/assets/src/assets'):
        for path in sorted((root / directory).glob('*.rs')):
            if path.name.endswith('_tests.rs') or path.name in ('tests.rs',):
                continue
            yield path


def extract(root):
    root = root.resolve()
    rows, dynamic = [], []
    for path in source_files(root):
        text = without_tests(path.read_text(encoding='utf-8'))
        rel = path.relative_to(root).as_posix()
        for kind, pattern in (('window', WINDOW), ('sprite', SPRITE), ('font', FONT)):
            for match in pattern.finditer(text):
                rows.append((kind, match.group(1), rel, text[:match.start()].count('\n') + 1))
        for match in DYNAMIC.finditer(text):
            dynamic.append((rel, text[:match.start()].count('\n') + 1, match.group(0)[:80]))
    return rows, dynamic


def defined_names(layout_root):
    names = set()
    for suffix in ('*.gui', '*.gfx'):
        for path in Path(layout_root).rglob(suffix):
            names.update(DEFINED.findall(path.read_text(encoding='utf-8-sig', errors='ignore')))
    return names


def project_names(root):
    """Sprites the project's own art metadata defines, beyond any layout root."""
    path = root / 'art' / 'sprite-metadata.tsv'
    if not path.is_file():
        return set()
    return {line.split('	')[0] for line in path.read_text(encoding='utf-8').splitlines()[1:] if line}


def check(rows, layout_root, extra=()):
    """Names missing from the layout. A literal ending in `_` is a prefix of built names."""
    defined = defined_names(layout_root) | set(extra)
    def found(name):
        return name in defined or (name.endswith('_') and any(d.startswith(name) for d in defined))
    return sorted({(kind, name) for kind, name, _, _ in rows if not found(name)})


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--root', type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument('--layout', type=Path, help='interface directory to check the contract against')
    parser.add_argument('--out', type=Path, help='write the contract as TSV')
    args = parser.parse_args()
    rows, dynamic = extract(args.root)
    names = sorted({(kind, name) for kind, name, _, _ in rows})
    counts = {kind: sum(1 for k, _ in names if k == kind) for kind in ('window', 'sprite', 'font')}
    if args.out:
        args.out.parent.mkdir(parents=True, exist_ok=True)
        args.out.write_text('kind\tname\tfirst_use\n' + ''.join(
            f'{kind}\t{name}\t{next(f"{f}:{n}" for k, nm, f, n in rows if k == kind and nm == name)}\n' for kind, name in names),
            encoding='utf-8', newline='\n')
    report = {'counts': counts, 'dynamic_sites': len(dynamic)}
    missing = []
    if args.layout:
        missing = check(rows, args.layout, project_names(args.root.resolve()))
        report['missing'] = [f'{kind}:{name}' for kind, name in missing]
    print(json.dumps(report, ensure_ascii=False))
    for site in dynamic:
        print('dynamic', *site)
    return int(bool(missing))


if __name__ == '__main__':
    raise SystemExit(main())
