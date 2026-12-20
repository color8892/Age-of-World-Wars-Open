#!/usr/bin/env python3
"""Replay corpus: record a fixed set of games once, then check that every recording replays.

  python scripts/replay_corpus.py list
  python scripts/replay_corpus.py record [--exe PATH] [--dir DIR] [--data DIR] [--only NAME,...] [--replace]
  python scripts/replay_corpus.py check  [--exe PATH] [--dir DIR] [--data DIR] [--only NAME,...] [--threads 1,8]

The recipes are in scripts/replay_corpus.json. `record` runs each recipe's text-CLI script with
`aoww cli --record` and writes DIR/own/NAME.aowwrpl or DIR/game/NAME.aowwrpl. `check` runs
`aoww replay --script FILE --threads N` for every recording in DIR/own and DIR/game, the corpus's
and any other `.aowwrpl` put there (for example a `play --record` session), at each thread
count, and fails on the first divergence.

To show that a change keeps results, record with an executable built from master and check
with one built from the change. A recording made by another build replays with a warning;
one made before a save-format change no longer loads, so record again from master.

`own` recordings use the repository's own data pack (content/own) and run anywhere. `game`
recordings need the original game data (--data, AOWW_DATA_DIR or game-data/) and an
executable built with `--features original-data`; without the data they are reported as
NOT_RUN. Their recordings contain saves of that data, so keep DIR outside the repository
and never upload it. DIR defaults to AOWW_REPLAY_CORPUS or target/replay-corpus.

Exit status: 0 pass, 1 a divergence or a failed run, 2 setup error (no executable or no recordings).
"""
from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
MANIFEST = Path(__file__).with_name('replay_corpus.json')
OWN_DATA = ROOT / 'content' / 'own'
WARS = ('none', 'historical', 'chaos')
DATA_KINDS = ('own', 'game')


def load_manifest(path=MANIFEST):
    """The recipes, checked for the fields `record` needs."""
    recipes = json.loads(path.read_text(encoding='utf-8'))['recordings']
    names = set()
    for recipe in recipes:
        name = recipe.get('name', '')
        if not name or not all(ch.isalnum() or ch == '-' for ch in name) or name in names:
            raise ValueError(f'replay corpus: bad or repeated name {name!r}')
        names.add(name)
        if recipe.get('data') not in DATA_KINDS:
            raise ValueError(f'replay corpus: {name}: data must be one of {", ".join(DATA_KINDS)}')
        if recipe.get('war') not in WARS:
            raise ValueError(f'replay corpus: {name}: war must be one of {", ".join(WARS)}')
        country = recipe.get('country', '')
        if not (len(country) == 3 and country.isalnum() and country.isupper()):
            raise ValueError(f'replay corpus: {name}: country must be a tag such as GER')
        steps = recipe.get('steps')
        if not steps or not all(isinstance(s, str) and s.strip() for s in steps):
            raise ValueError(f'replay corpus: {name}: steps must be a list of CLI lines')
        if any(s.split()[0] in ('save', 'load', 'quit', 'exit') for s in steps):
            raise ValueError(f'replay corpus: {name}: steps must not save, load or quit')
    return recipes


def default_exe():
    import perf_bench

    return perf_bench.target_dir() / 'iterate' / ('aoww.exe' if os.name == 'nt' else 'aoww')


def data_dir(kind, game_data):
    return OWN_DATA if kind == 'own' else game_data


def has_data(path):
    return (path / 'map' / 'definition.csv').is_file()


def selected(recipes, only):
    if not only:
        return recipes
    wanted = {n.strip() for n in only.split(',') if n.strip()}
    unknown = wanted - {r['name'] for r in recipes}
    if unknown:
        raise ValueError(f'replay corpus: unknown recording {", ".join(sorted(unknown))}')
    return [r for r in recipes if r['name'] in wanted]


def run(command):
    done = subprocess.run(command, cwd=ROOT, capture_output=True, text=True, encoding='utf-8', errors='replace')
    return done.returncode, done.stdout, done.stderr


def record(exe, corpus, game_data, recipes, replace):
    """Record each recipe; (problems, not_run)."""
    problems, not_run = [], []
    for recipe in recipes:
        data = data_dir(recipe['data'], game_data)
        if not has_data(data):
            not_run.append(f"{recipe['name']}: no game data at {data}")
            continue
        out = corpus / recipe['data'] / f"{recipe['name']}.aowwrpl"
        out.parent.mkdir(parents=True, exist_ok=True)
        if out.exists():
            if not replace:
                problems.append(f'{out}: already recorded; pass --replace to record it again')
                continue
            out.unlink()
        with tempfile.TemporaryDirectory() as temp:
            script = Path(temp) / 'steps.txt'
            script.write_text('\n'.join([*recipe['steps'], 'quit']) + '\n', encoding='utf-8')
            code, stdout, stderr = run([str(exe), 'cli', '--game', str(data), '--country', recipe['country'],
                                        '--war', recipe['war'], '--script', str(script), '--record', str(out)])
        if code != 0:
            tail = '\n'.join((stdout + stderr).strip().splitlines()[-3:])
            problems.append(f"{recipe['name']}: recording exited {code}\n{tail}")
        else:
            print(f"recorded {recipe['name']}: {out}")
    return problems, not_run


def recordings(corpus, recipes, only):
    """(name, data kind, file) for every recording to check: the selected recipes', and with no
    --only every other `.aowwrpl` in the corpus folders as well."""
    found = []
    for kind in DATA_KINDS:
        folder = corpus / kind
        files = sorted(folder.glob('*.aowwrpl')) if folder.is_dir() else []
        names = {r['name'] for r in recipes if r['data'] == kind}
        found += [(f.stem, kind, f) for f in files if f.stem in names or not only]
    return found


def replay_report(stdout):
    """The JSON report `aoww replay` prints on stdout, or None."""
    text = stdout.strip()
    start = text.find('{')
    if start < 0:
        return None
    try:
        report = json.loads(text[start:])
    except ValueError:
        return None
    return report if isinstance(report, dict) else None


def check(exe, corpus, game_data, recipes, only, threads):
    """Replay each recording at each thread count; (problems, not_run, checked)."""
    problems, not_run, checked = [], [], 0
    for name, kind, path in recordings(corpus, recipes, only):
        data = data_dir(kind, game_data)
        if not has_data(data):
            not_run.append(f'{name}: no game data at {data}')
            continue
        finals = set()
        for t in threads:
            code, stdout, stderr = run([str(exe), 'replay', '--game', str(data), '--script', str(path), '--threads', str(t)])
            report = replay_report(stdout)
            checked += 1
            if report is None:
                tail = '\n'.join((stdout + stderr).strip().splitlines()[-3:])
                problems.append(f'{name} threads={t}: exited {code} without a report\n{tail}')
            elif code != 0 or not report.get('verified') or report.get('divergence') is not None:
                problems.append(f"{name} threads={t}: diverged {json.dumps(report.get('divergence'), ensure_ascii=False)}")
            else:
                finals.add((report.get('final_day'), report.get('final_digest')))
                print(f"replayed {name} threads={t}: {report.get('replayed_steps')} steps, "
                      f"day {report.get('final_day')}, digest {report.get('final_digest')}")
        if len(finals) > 1:
            problems.append(f'{name}: thread counts end in different states {sorted(finals)}')
    return problems, not_run, checked


def thread_counts(text):
    parts = [p.strip() for p in text.split(',')]
    if not parts or any(p not in set('12345678') for p in parts) or len(set(parts)) != len(parts):
        raise ValueError('--threads takes distinct counts from 1 to 8, such as 1,8')
    return [int(p) for p in parts]


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('command', choices=('list', 'record', 'check'))
    parser.add_argument('--exe', type=Path, help='aoww executable (default: target/iterate/aoww)')
    parser.add_argument('--dir', type=Path, default=Path(os.environ.get('AOWW_REPLAY_CORPUS', ROOT / 'target' / 'replay-corpus')),
                        help='where the recordings are kept (default: AOWW_REPLAY_CORPUS or target/replay-corpus)')
    parser.add_argument('--data', type=Path, default=Path(os.environ.get('AOWW_DATA_DIR', ROOT / 'game-data')),
                        help='original game data for the `game` recordings')
    parser.add_argument('--only', help='comma-separated recording names')
    parser.add_argument('--threads', default='1,8', help='thread counts to replay with (check)')
    parser.add_argument('--replace', action='store_true', help='record over existing recordings (record)')
    args = parser.parse_args(argv)
    try:
        recipes = selected(load_manifest(), args.only)
        threads = thread_counts(args.threads)
    except (OSError, ValueError) as error:
        print(error, file=sys.stderr)
        return 2
    if args.command == 'list':
        for recipe in recipes:
            print(f"{recipe['name']}  {recipe['data']}  {recipe['country']} {recipe['war']}  {recipe['covers']}")
        return 0
    exe = args.exe or default_exe()
    if not exe.is_file():
        print(f'missing executable {exe}; pass --exe', file=sys.stderr)
        return 2
    exe = exe.resolve()
    if args.command == 'record':
        problems, not_run = record(exe, args.dir, args.data, recipes, args.replace)
        checked = 1
    else:
        problems, not_run, checked = check(exe, args.dir, args.data, recipes, args.only, threads)
    for line in not_run:
        print(f'NOT_RUN {line}')
    for line in problems:
        print(f'FAIL {line}', file=sys.stderr)
    if problems:
        return 1
    if not checked:
        print(f'no recordings in {args.dir}; run `record` first', file=sys.stderr)
        return 2
    print('PASS')
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
