"""Check the third-party asset ledger and write the credits text.

Every shipped third-party icon, music, sound or font has one row in
art/licenses.tsv. Only licenses that allow commercial use without
share-alike are accepted.
"""
import argparse
import csv
import hashlib
import json
from pathlib import Path

COLUMNS = ['id', 'kind', 'path', 'title', 'author', 'source_url', 'license', 'retrieved', 'sha256']
KINDS = {'icon', 'music', 'sfx', 'font', 'image'}
# license -> whether the credits must name the author
ALLOWED = {'CC0-1.0': False, 'CC-BY-3.0': True, 'CC-BY-4.0': True, 'OFL-1.1': True, 'PUBLIC-DOMAIN': False, 'MIT': True, 'Apache-2.0': True}


def read(path):
    with open(path, encoding='utf-8', newline='') as handle:
        return list(csv.DictReader((line for line in handle if line.strip() and not line.startswith('#')), delimiter='\t'))


def validate(root, rows):
    errors, seen = [], set()
    for number, row in enumerate(rows, start=1):
        where = f"row {number} ({row.get('id') or '?'})"
        missing = [c for c in COLUMNS if not (row.get(c) or '').strip()]
        if missing:
            errors.append(f'{where}: empty {", ".join(missing)}')
            continue
        if row['id'] in seen:
            errors.append(f'{where}: duplicate id')
        seen.add(row['id'])
        if row['kind'] not in KINDS:
            errors.append(f"{where}: kind `{row['kind']}` is not one of {sorted(KINDS)}")
        if row['license'] not in ALLOWED:
            errors.append(f"{where}: license `{row['license']}` is not accepted (allowed: {', '.join(sorted(ALLOWED))})")
        if not row['source_url'].startswith('https://'):
            errors.append(f'{where}: source_url must be an https URL')
        path = (root / row['path']).resolve()
        if not path.is_relative_to(root.resolve()):
            errors.append(f'{where}: path leaves the repository')
        elif not path.is_file():
            errors.append(f"{where}: file `{row['path']}` does not exist")
        elif hashlib.sha256(path.read_bytes()).hexdigest() != row['sha256'].lower():
            errors.append(f"{where}: sha256 does not match `{row['path']}`")
    return errors


def credits(rows):
    lines = ['Third-party assets', '']
    for row in sorted(rows, key=lambda r: (r['kind'], r['title'].lower())):
        line = f"{row['title']} by {row['author']} ({row['license']}) - {row['source_url']}"
        if ALLOWED.get(row['license']) and line not in lines:
            lines.append(line)
    return '\n'.join(lines) + '\n'


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--root', type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument('--ledger', type=Path)
    parser.add_argument('--credits', type=Path, help='write the credits text here')
    args = parser.parse_args()
    ledger = args.ledger or args.root / 'art' / 'licenses.tsv'
    rows = read(ledger) if ledger.is_file() else []
    errors = validate(args.root, rows)
    if args.credits and not errors:
        args.credits.parent.mkdir(parents=True, exist_ok=True)
        args.credits.write_text(credits(rows), encoding='utf-8', newline='\n')
    print(json.dumps({'rows': len(rows), 'errors': errors}, ensure_ascii=False))
    return int(bool(errors))


if __name__ == '__main__':
    raise SystemExit(main())
