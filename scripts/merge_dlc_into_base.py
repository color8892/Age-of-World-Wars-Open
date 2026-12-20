#!/usr/bin/env python3
"""Merge every DLC into the base game data, so the data tree has no DLC folders left.

Same rule as the engine's mount (src: crates/mount/src/data_mount_cache.rs): the base files first,
then each DLC in order of its descriptor name; a later file replaces an earlier one with the
same path, compared without case, and keeps the earlier spelling. A DLC whose descriptor names
an `archive` is read from that zip. The descriptor, the archive itself and the DLC's
thumbnail are not content. The DLC names go to `builtin_dlc.txt`, so `has_dlc` still holds.

The source tree is only read; the result is written to a new directory.

    python scripts/merge_dlc_into_base.py --game game-data --out game-data-merged
"""
import argparse
import os
import re
import shutil
import sys
import zipfile
from pathlib import Path

SKIP_DIRS = {'dlc', 'integrated_dlc'}
NOT_CONTENT = {'thumbnail.png'}


def relative(path, base):
    """The path below base with forward slashes (Windows Python mixes separators in pathlib)."""
    return os.path.relpath(path, base).replace(os.sep, '/').replace(chr(92), '/')


def descriptor(path):
    text = path.read_text(encoding='utf-8-sig', errors='replace')
    name = re.search(r'^\s*name\s*=\s*"([^"]+)"', text, re.M)
    archive = re.search(r'^\s*archive\s*=\s*"([^"]+)"', text, re.M)
    if not name:
        sys.exit(f'{path}: no name')
    return name.group(1), archive.group(1) if archive else None


def packs(game):
    found = {}
    for folder in ('integrated_dlc', 'dlc'):  # a pack in dlc/ wins, as in the engine's inventory
        root = game / folder
        if not root.is_dir():
            continue
        for d in sorted(p for p in root.iterdir() if p.is_dir()):
            for desc in sorted(d.glob('*.dlc')):
                name, archive = descriptor(desc)
                zip_path = d / Path(archive).name if archive else None
                found[name] = (d, zip_path if zip_path and zip_path.is_file() else None)
    return [(name, *found[name]) for name in sorted(found)]


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('--game', type=Path, required=True)
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    game, out = args.game.resolve(), args.out.resolve()
    if out.exists():
        sys.exit(f'{out} exists; remove it first')
    # relative path (lower case) -> (spelling, source)
    plan = {}
    for path in sorted(game.rglob('*')):
        rel = relative(path, game)
        if rel.split('/')[0] in SKIP_DIRS or not path.is_file():
            continue
        plan[rel.lower()] = (rel, path)
    names = []
    for name, folder, archive in packs(game):
        names.append(name)
        if archive:
            with zipfile.ZipFile(archive) as z:
                entries = [i.filename for i in z.infolist() if not i.is_dir()]
            for entry in entries:
                key = entry.lower()
                plan[key] = (plan.get(key, (entry, None))[0], (archive, entry))
            continue
        for path in sorted(folder.rglob('*')):
            rel = relative(path, folder)
            if not path.is_file() or ('/' not in rel and (path.suffix.lower() in ('.dlc', '.zip') or rel.lower() in NOT_CONTENT)):
                continue
            key = rel.lower()
            plan[key] = (plan.get(key, (rel, None))[0], path)
    out.mkdir(parents=True)
    archives = {}
    for i, (spelling, source) in enumerate(plan.values()):
        target = out / spelling
        target.parent.mkdir(parents=True, exist_ok=True)
        if isinstance(source, tuple):
            z = archives.setdefault(source[0], zipfile.ZipFile(source[0]))
            with z.open(source[1]) as src, open(target, 'wb') as dst:
                shutil.copyfileobj(src, dst)
        else:
            shutil.copy2(source, target)
        if i % 20000 == 0:
            print(f'{i} / {len(plan)} files', flush=True)
    (out / 'builtin_dlc.txt').write_text(
        '# DLCs merged into this data; has_dlc holds for each name.\n' + ''.join(f'{n}\n' for n in names), encoding='utf-8')
    print(f'{len(plan)} files, {len(names)} DLCs merged into {out}')


if __name__ == '__main__':
    main()
