"""check_doc_links 的單元測試；全部使用 tempfile 合成案例，不依賴真實 docs。

執行: python -m unittest discover -s scripts -p test_check_doc_links.py -v
"""

from __future__ import annotations

import csv
import io
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

import check_doc_links as cdl

SCRIPT = Path(__file__).resolve().parent / 'check_doc_links.py'


class FixtureCase(unittest.TestCase):
    """每個案例獨立的 tempfile 專案根目錄。"""

    def setUp(self):
        base = Path(tempfile.mkdtemp(prefix='doc-links-test-')).resolve()
        self.addCleanup(shutil.rmtree, base, ignore_errors=True)
        self.base = base
        self.root = base / 'proj'
        (self.root / 'docs').mkdir(parents=True)

    def write(self, rel: str, text: str) -> Path:
        path = self.root / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding='utf-8', newline='')
        return path

    def write_bytes(self, rel: str, data: bytes) -> Path:
        path = self.root / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
        return path

    def scan_text(self, text: str, rel: str = 'docs/a.md') -> list[dict]:
        """寫入文件後直接掃描，回傳連結條目（存在性檢查對照 fixture）。"""
        self.write(rel, text)
        return cdl.scan_document(Path(rel), text, self.root)

    @staticmethod
    def statuses(entries: list[dict]) -> list[str]:
        return [e['status'] for e in entries]

    def run_cli(self, *args: str, cwd: Path | None = None) -> subprocess.CompletedProcess:
        return subprocess.run(
            [sys.executable, str(SCRIPT), *args],
            cwd=str(cwd or self.root), capture_output=True,
            encoding='utf-8', errors='replace', timeout=120)


class LinkExistenceTests(FixtureCase):
    def test_existing_and_missing_link(self):
        self.write('docs/b.md', 'x')
        entries = self.scan_text('[b](b.md) [c](c.md)\n')
        self.assertEqual(self.statuses(entries), ['ok', 'broken'])
        self.assertEqual(entries[0]['local_target'], 'docs/b.md')
        self.assertEqual(entries[1]['local_target'], 'docs/c.md')
        self.assertEqual(entries[0]['raw_target'], 'b.md')

    def test_image_link(self):
        self.write('docs/img.png', 'x')
        entries = self.scan_text('![alt](img.png) ![gone](gone.png)\n')
        self.assertEqual([e['syntax'] for e in entries], ['image', 'image'])
        self.assertEqual(self.statuses(entries), ['ok', 'broken'])

    def test_parent_relative(self):
        self.write('docs/top.md', 'x')
        entries = self.scan_text('[t](../top.md) [u](../../../up.md)\n',
                                 rel='docs/sub/a.md')
        self.assertEqual(self.statuses(entries), ['ok', 'external_local'])
        self.assertEqual(entries[0]['local_target'], 'docs/top.md')

    def test_directory_target_is_ok(self):
        (self.root / 'docs' / 'folder').mkdir()
        entries = self.scan_text('[d](folder/)\n')
        self.assertEqual(self.statuses(entries), ['ok'])
        self.assertEqual(entries[0]['local_target'], 'docs/folder')

    def test_normalization_of_dot_segments(self):
        self.write('docs/sub/b.md', 'x')
        entries = self.scan_text('[t](./sub/../b.md)\n', rel='docs/sub/a.md')
        self.assertEqual(self.statuses(entries), ['ok'])
        self.assertEqual(entries[0]['local_target'], 'docs/sub/b.md')


class SyntaxTests(FixtureCase):
    def test_angle_bracket_spaces_and_percent(self):
        self.write('docs/my file.md', 'x')
        entries = self.scan_text('[a](<my file.md>) [b](my%20file.md) '
                                 '[c](my file.md)\n')
        self.assertEqual(self.statuses(entries),
                         ['ok', 'ok', 'unsupported'])
        self.assertEqual(entries[0]['raw_target'], 'my file.md')
        self.assertEqual(entries[1]['raw_target'], 'my%20file.md')

    def test_percent_encoded_unicode(self):
        self.write('docs/中.md', 'x')
        entries = self.scan_text('[t](%E4%B8%AD.md)\n')
        self.assertEqual(self.statuses(entries), ['ok'])
        self.assertEqual(entries[0]['local_target'], 'docs/中.md')

    def test_invalid_percent_encoding_unsupported(self):
        entries = self.scan_text('[t](a%FFb.md)\n')
        self.assertEqual(self.statuses(entries), ['unsupported'])
        self.assertIn('percent', entries[0]['reason'])

    def test_parentheses_filename(self):
        self.write('docs/file(1).md', 'x')
        self.write('docs/file (2).md', 'x')
        entries = self.scan_text('[a](file(1).md) [b](<file (2).md>)\n')
        self.assertEqual(self.statuses(entries), ['ok', 'ok'])

    def test_title_forms(self):
        self.write('docs/b.md', 'x')
        entries = self.scan_text(
            '[a](b.md "t") [c](b.md \'t\') [d](b.md (t)) [e](<b.md> "t")\n')
        self.assertEqual(self.statuses(entries), ['ok'] * 4)
        for entry in entries:
            self.assertEqual(entry['raw_target'], 'b.md')

    def test_empty_and_malformed_targets(self):
        entries = self.scan_text('[a]() [b](<>) [c](x y) [d](unclosed\n')
        self.assertEqual(self.statuses(entries), ['unsupported'] * 4)

    def test_image_inside_link_text(self):
        self.write('docs/img.png', 'x')
        self.write('docs/page.md', 'x')
        entries = self.scan_text('[![alt](img.png)](page.md)\n')
        self.assertEqual([e['syntax'] for e in entries], ['inline', 'image'])
        self.assertEqual(self.statuses(entries), ['ok', 'ok'])


class ReferenceTests(FixtureCase):
    def test_reference_definition_after_use(self):
        self.write('docs/target.md', 'x')
        entries = self.scan_text('see [doc][d]\n\n[d]: target.md\n')
        self.assertEqual([e['syntax'] for e in entries],
                         ['reference', 'definition'])
        self.assertEqual([e['line'] for e in entries], [1, 3])
        self.assertEqual(self.statuses(entries), ['ok', 'ok'])
        self.assertEqual(entries[0]['raw_target'], 'target.md')
        self.assertEqual(entries[0]['ref'], 'd')

    def test_reference_case_and_whitespace_insensitive(self):
        self.write('docs/t.md', 'x')
        entries = self.scan_text(
            '[a][D] [b][  d  ]\n\n[D]: t.md\n[d]: t.md\n')
        self.assertEqual(self.statuses(entries), ['ok', 'ok', 'ok', 'ok'])

    def test_missing_reference_definition_unsupported(self):
        entries = self.scan_text('[x][nope]\n')
        self.assertEqual(self.statuses(entries), ['unsupported'])
        self.assertIn('no reference definition', entries[0]['reason'])
        self.assertEqual(entries[0]['raw_target'], 'nope')

    def test_first_definition_wins(self):
        self.write('docs/a.md', 'x')
        entries = self.scan_text('[u][d]\n\n[d]: a.md\n[d]: missing.md\n')
        self.assertEqual(self.statuses(entries), ['ok', 'ok', 'broken'])
        self.assertEqual(entries[0]['raw_target'], 'a.md')

    def test_definition_target_checked_even_unused(self):
        entries = self.scan_text('[d]: missing.md\n')
        self.assertEqual(self.statuses(entries), ['broken'])
        self.assertEqual(entries[0]['syntax'], 'definition')

    def test_collapsed_reference(self):
        self.write('docs/t.md', 'x')
        entries = self.scan_text('[lab][]\n\n[lab]: t.md\n')
        self.assertEqual(self.statuses(entries), ['ok', 'ok'])
        self.assertEqual(entries[0]['syntax'], 'reference')

    def test_reference_target_with_angle_and_title(self):
        self.write('docs/my t.md', 'x')
        entries = self.scan_text('[u][d]\n\n[d]: <my t.md> "title"\n')
        self.assertEqual(self.statuses(entries), ['ok', 'ok'])
        self.assertEqual(entries[0]['raw_target'], 'my t.md')


class NoiseMaskingTests(FixtureCase):
    def test_fenced_code_ignored(self):
        self.write('docs/a.md', 'x')
        self.write('docs/d.md', 'x')
        text = ('[a](a.md)\n'
                '```py\n'
                '[b](missing.md)\n'
                '```\n'
                '~~~\n'
                '[c](missing.md)\n'
                '~~~~\n'
                '[d](d.md)\n')
        entries = self.scan_text(text)
        self.assertEqual(self.statuses(entries), ['ok', 'ok'])
        self.assertEqual([e['line'] for e in entries], [1, 8])

    def test_closing_fence_must_be_long_enough(self):
        self.write('docs/a.md', 'x')
        self.write('docs/d.md', 'x')
        text = ('[a](a.md)\n'
                '````\n'
                '[b](missing.md)\n'
                '```\n'
                'still fenced [c](missing.md)\n'
                '````\n'
                '[d](d.md)\n')
        entries = self.scan_text(text)
        self.assertEqual(self.statuses(entries), ['ok', 'ok'])
        self.assertEqual([e['line'] for e in entries], [1, 7])

    def test_unclosed_fence_runs_to_end(self):
        self.write('docs/a.md', 'x')
        text = '[a](a.md)\n```\n[b](missing.md)\n'
        entries = self.scan_text(text)
        self.assertEqual(self.statuses(entries), ['ok'])

    def test_inline_code_ignored(self):
        self.write('docs/ok.md', 'x')
        text = 'x `[i](missing.md)` y [ok](ok.md) t `a` [j](ok.md) `b`\n'
        entries = self.scan_text(text)
        self.assertEqual(self.statuses(entries), ['ok', 'ok'])
        self.assertEqual([e['raw_target'] for e in entries],
                         ['ok.md', 'ok.md'])

    def test_html_comment_ignored(self):
        self.write('docs/b.md', 'x')
        self.write('docs/d.md', 'x')
        text = ('<!-- [a](missing.md) -->\n'
                '[b](b.md)\n'
                '<!-- start\n'
                '[c](missing.md)\n'
                'end --> [d](d.md)\n')
        entries = self.scan_text(text)
        self.assertEqual(self.statuses(entries), ['ok', 'ok'])
        self.assertEqual([e['line'] for e in entries], [2, 5])

    def test_comment_close_then_link_on_same_line(self):
        self.write('docs/d.md', 'x')
        text = '<!--\nmulti\n--> [d](d.md) <!-- [x](missing.md)\n'
        entries = self.scan_text(text)
        self.assertEqual(self.statuses(entries), ['ok'])
        self.assertEqual(entries[0]['line'], 3)

    def test_line_numbers_preserved(self):
        self.write('docs/t.md', 'x')
        text = ('line1\n'
                '```\n'
                'fenced [x](missing.md)\n'
                '```\n'
                'line5\n'
                '[t](t.md)\n')
        entries = self.scan_text(text)
        self.assertEqual([e['line'] for e in entries], [6])


class ClassificationTests(FixtureCase):
    def test_fragment_links(self):
        self.write('docs/ok.md', '# H\n')
        entries = self.scan_text('# Top\n[a](#top) [b](ok.md#h) [c](missing.md#h)\n')
        self.assertEqual(self.statuses(entries), ['ok', 'ok', 'broken'])
        self.assertIn('anchor found', entries[1]['reason'])
        self.assertIn('fragment ignored', entries[2]['reason'])

    def test_external_schemes(self):
        entries = self.scan_text(
            '[h](http://x.com/a) [hs](https://x.com/b) [m](mailto:a@b.c) '
            '[app](app://x) [cx](codex://y)\n')
        self.assertEqual(self.statuses(entries), ['external'] * 5)
        for entry in entries:
            self.assertIsNone(entry['local_target'])

    def test_protocol_relative_url(self):
        entries = self.scan_text('[p](//example.com/x)\n')
        self.assertEqual(self.statuses(entries), ['external'])

    def test_root_external_paths_not_reported_missing(self):
        (self.base / 'outside.md').write_text('x', encoding='utf-8')
        entries = self.scan_text('[o](../../../outside.md) '
                                 '[m](../../../nope.md)\n',
                                 rel='docs/sub/a.md')
        self.assertEqual(self.statuses(entries),
                         ['external_local', 'external_local'])
        self.assertTrue(entries[0]['local_target'].endswith('outside.md'))
        target = Path(entries[0]['local_target']).resolve()
        self.assertFalse(target.is_relative_to(self.root.resolve()), target)

    def test_absolute_path_inside_root(self):
        self.write('docs/ok.md', 'x')
        # Forward slashes: in Markdown a backslash before punctuation is an escape,
        # so a Windows temp path such as D:\a\_temp would lose a backslash.
        target = (self.root / 'docs' / 'ok.md').as_posix()
        entries = self.scan_text(f'[t]({target})\n')
        self.assertEqual(self.statuses(entries), ['ok'])
        self.assertEqual(entries[0]['local_target'], 'docs/ok.md')

    def test_absolute_path_outside_root_windows(self):
        if os.name != 'nt':
            self.skipTest('Windows 絕對路徑語義只在 Windows 上驗證')
        entries = self.scan_text('[t](C:/Windows/nonexistent-file.md)\n')
        self.assertEqual(self.statuses(entries), ['external_local'])

    def test_file_url(self):
        self.write('docs/ok.md', 'x')
        good = (self.root / 'docs' / 'ok.md').as_uri()
        bad = (self.root / 'docs' / 'missing.md').as_uri()
        entries = self.scan_text(f'[g]({good}) [b]({bad})\n')
        self.assertEqual(self.statuses(entries), ['ok', 'broken'])
        self.assertEqual(entries[0]['local_target'], 'docs/ok.md')

    def test_home_relative_unsupported(self):
        entries = self.scan_text('[t](~/notes.md) [u](~x.md)\n')
        self.assertEqual(self.statuses(entries), ['unsupported', 'unsupported'])


class AnchorTests(FixtureCase):
    def test_heading_slugs_and_explicit_ids(self):
        self.write('docs/t.md',
                   '# Hello, World!\n'
                   '## `PREV` 作用域跟踪\n'
                   '### [Link](x.md) and <b>bold</b> ###\n'
                   '<a id="custom-id"></a>\n'
                   "<a name='named'></a>\n"
                   '## snake_case\n')
        entries = self.scan_text(
            '[a](t.md#hello-world) [b](t.md#prev-作用域跟踪) '
            '[c](t.md#link-and-bold) [d](t.md#custom-id) [e](t.md#named) '
            '[f](t.md#snake_case) [g](t.md#Hello-World)\n')
        self.assertEqual(self.statuses(entries), ['ok'] * 6 + ['broken'])
        self.assertIn("'#Hello-World' not found", entries[6]['reason'])

    def test_duplicate_headings_get_suffixes(self):
        self.write('docs/t.md', '# Notes\n## Notes\n### Notes\n')
        entries = self.scan_text(
            '[a](t.md#notes) [b](t.md#notes-1) [c](t.md#notes-2) '
            '[d](t.md#notes-3)\n')
        self.assertEqual(self.statuses(entries),
                         ['ok', 'ok', 'ok', 'broken'])

    def test_code_and_comments_are_not_anchors(self):
        self.write('docs/t.md',
                   '```\n# Fenced\n<a id="fenced-id"></a>\n```\n'
                   '<!-- # Commented -->\n'
                   '`<a id="inline-id"></a>`\n'
                   '#NoSpace\n')
        entries = self.scan_text(
            '[a](t.md#fenced) [b](t.md#fenced-id) [c](t.md#commented) '
            '[d](t.md#inline-id) [e](t.md#nospace)\n')
        self.assertEqual(self.statuses(entries), ['broken'] * 5)

    def test_percent_encoded_and_empty_fragment(self):
        self.write('docs/t.md', '## 規則\n')
        entries = self.scan_text(
            '[a](t.md#%E8%A6%8F%E5%89%87) [b](t.md#) [c](t.md#%FF)\n')
        self.assertEqual(self.statuses(entries),
                         ['ok', 'ok', 'unsupported'])

    def test_in_document_anchor_uses_own_text(self):
        entries = self.scan_text('# Intro\n[a](#intro) [b](#missing) [c](#)\n')
        self.assertEqual(self.statuses(entries), ['ok', 'broken', 'ok'])
        self.assertEqual(entries[1]['local_target'], 'docs/a.md')

    def test_non_markdown_fragment_unchecked(self):
        self.write('src/x.rs', 'fn main() {}\n')
        self.write('docs/sub/y.txt', 'y')
        entries = self.scan_text('[a](../src/x.rs#L1) [b](sub#y)\n')
        self.assertEqual(self.statuses(entries),
                         ['anchor_unchecked', 'anchor_unchecked'])

    def test_anchor_index_reads_each_target_once(self):
        self.write('docs/t.md', '# H\n')
        anchors = cdl.AnchorIndex()
        text = '[a](t.md#h) [b](t.md#h)\n'
        self.write('docs/a.md', text)
        cdl.scan_document(Path('docs/a.md'), text, self.root, anchors)
        (self.root / 'docs' / 't.md').write_text('# Changed\n', encoding='utf-8')
        entries = cdl.scan_document(Path('docs/a.md'), text, self.root, anchors)
        self.assertEqual(self.statuses(entries), ['ok', 'ok'])


class SourceReferenceTests(FixtureCase):
    def test_source_references_checked_from_root(self):
        self.write('docs/ok.md', '<a id="h"></a>\n')
        text = ('//! See docs/ok.md#h. and `docs/ok.md`\n'
                '// docs/missing.md, docs/ok.md#nope; game-data/docs/x.md\n'
                '// docs/eval/a.tsv docs/ok.mdx\n')
        self.write('src/m.rs', text)
        entries = cdl.scan_source(Path('src/m.rs'), text, self.root,
                                  cdl.AnchorIndex())
        self.assertEqual([(e['line'], e['raw_target'], e['status'])
                          for e in entries],
                         [(1, 'docs/ok.md#h', 'ok'),
                          (1, 'docs/ok.md', 'ok'),
                          (2, 'docs/missing.md', 'broken'),
                          (2, 'docs/ok.md#nope', 'broken')])
        self.assertEqual({e['syntax'] for e in entries}, {'source_reference'})

    def test_source_collection_scope(self):
        for rel in ('src/a.rs', 'src/sub/b.py', 'crates/c/src/d.rs',
                    'scripts/e.sh', 'scripts/test_check_doc_links.py',
                    'scripts/check_doc_links.py', 'tools/f.ps1',
                    '.github/workflows/ci.yml', 'src/g.png', 'src/target/h.rs',
                    'tools/node_modules/i.txt', 'other/j.rs', 'k.rs'):
            self.write(rel, 'x')
        self.assertEqual([p.as_posix() for p in cdl.collect_sources(self.root)],
                         ['.github/workflows/ci.yml', 'crates/c/src/d.rs',
                          'scripts/e.sh', 'src/a.rs', 'src/sub/b.py',
                          'tools/f.ps1'])

    def test_cli_fails_on_stale_source_reference(self):
        self.write('docs/a.md', '# A\n')
        self.write('src/lib.rs', '//! See docs/a.md#gone.\n')
        proc = self.run_cli('--root', '.', '--output-dir', 'out')
        self.assertEqual(proc.returncode, 1, proc.stderr)
        report = json.loads((self.root / 'out' / 'doc-links.json')
                            .read_text(encoding='utf-8'))
        self.assertIn('src/lib.rs', report['documents'])
        broken = [e for e in report['links'] if e['status'] == 'broken']
        self.assertEqual([(e['source'], e['raw_target']) for e in broken],
                         [('src/lib.rs', 'docs/a.md#gone')])


class DocumentCollectionTests(FixtureCase):
    def test_collection_scope_and_order(self):
        self.write('README.md', 'r')
        self.write('CLAUDE.md', 'c')
        self.write('AGENTS.md', 'a')
        self.write('GEMINI.md', 'g')
        self.write('docs/a.md', 'a')
        self.write('docs/sub/b.md', 'b')
        self.write('docs/c.txt', 't')
        self.write('target/x.md', 'x')
        self.write('game-data/y.md', 'y')
        docs = cdl.collect_documents(self.root)
        self.assertEqual([p.as_posix() for p in docs],
                         ['AGENTS.md', 'CLAUDE.md', 'GEMINI.md', 'README.md', 'docs/a.md',
                          'docs/sub/b.md'])

    def test_entries_sorted_by_source_then_line(self):
        self.write('docs/b.md', 'x')
        self.write('docs/a.md', 'x')
        entries = (self.scan_text('[x](missing.md)\n\n[y](missing.md)\n',
                                  rel='docs/b.md')
                   + self.scan_text('[z](missing.md)\n\n[w](missing.md)\n',
                                    rel='docs/a.md'))
        entries.sort(key=lambda e: (e['source'], e['line']))
        self.assertEqual([(e['source'], e['line']) for e in entries],
                         [('docs/a.md', 1), ('docs/a.md', 3),
                          ('docs/b.md', 1), ('docs/b.md', 3)])

    def test_read_document_accepts_bom(self):
        self.write('docs/ok.md', 'x')
        self.write_bytes('docs/bom.md', b'\xef\xbb\xbf[t](ok.md)\n')
        text = cdl.read_document(self.root / 'docs' / 'bom.md')
        entries = cdl.scan_document(Path('docs/bom.md'), text, self.root)
        self.assertEqual(self.statuses(entries), ['ok'])

    def test_read_document_rejects_invalid_utf8(self):
        self.write_bytes('docs/bad.md', b'# \xff\xfe\n')
        with self.assertRaises(cdl.DocLinksError):
            cdl.read_document(self.root / 'docs' / 'bad.md')


class ReportTests(FixtureCase):
    def test_json_report_shape(self):
        self.write('docs/ok.md', 'x')
        entries = self.scan_text('# F\n[a](ok.md) [b](missing.md) '
                                 '[c](https://x) [d](#f)\n')
        report = cdl.build_report('.', [Path('docs/a.md')], entries)
        self.assertEqual(report['schema_version'], 1)
        self.assertEqual(report['documents_scanned'], 1)
        self.assertEqual(report['documents'], ['docs/a.md'])
        self.assertEqual(
            list(report['counts']),
            ['total', 'ok', 'broken', 'external', 'external_local',
             'anchor_unchecked', 'unsupported'])
        self.assertEqual(report['counts']['broken'], 1)
        for entry in report['links']:
            self.assertEqual(
                list(entry),
                ['source', 'line', 'syntax', 'raw_target', 'local_target',
                 'status', 'reason', 'ref'])

    def test_tsv_escaping(self):
        entries = self.scan_text('[t](<a\tb.md>)\n')
        self.assertEqual(len(entries), 1)
        text = cdl.report_tsv_text(entries)
        rows = list(csv.reader(io.StringIO(text), delimiter='\t'))
        self.assertEqual(rows[0], list(cdl.TSV_COLUMNS))
        self.assertEqual(rows[1][3], 'a\tb.md')
        self.assertEqual(rows[1][5], 'broken')

    def test_json_roundtrip_special_chars(self):
        self.write('docs/中 文.md', 'x')
        entries = self.scan_text('[t](<中 文.md>)\n')
        report = cdl.build_report('.', [Path('docs/a.md')], entries)
        text = json.dumps(report, ensure_ascii=False, indent=2)
        loaded = json.loads(text)
        self.assertEqual(loaded['links'][0]['raw_target'], '中 文.md')


class CliTests(FixtureCase):
    def test_cli_exit_0_without_broken(self):
        self.write('docs/ok.md', 'x')
        self.write('docs/sub/x.txt', 'x')
        self.write('docs/a.md',
                   '# F\n[a](ok.md) [b](https://x) [c](#f) [d](x y) '
                   '[e](sub#x)\n')
        proc = self.run_cli('--root', '.', '--output-dir', 'out')
        self.assertEqual(proc.returncode, 0, proc.stderr)
        report = json.loads((self.root / 'out' / 'doc-links.json')
                            .read_text(encoding='utf-8'))
        self.assertEqual(report['counts']['broken'], 0)
        self.assertEqual(report['counts']['ok'], 2)
        self.assertEqual(report['counts']['unsupported'], 1)
        self.assertEqual(report['counts']['external'], 1)
        self.assertEqual(report['counts']['anchor_unchecked'], 1)

    def test_cli_exit_1_with_broken(self):
        self.write('docs/a.md', '[a](missing.md)\n')
        proc = self.run_cli('--root', '.', '--output-dir', 'out')
        self.assertEqual(proc.returncode, 1, proc.stderr)
        report = json.loads((self.root / 'out' / 'doc-links.json')
                            .read_text(encoding='utf-8'))
        self.assertEqual(report['counts']['broken'], 1)
        tsv = (self.root / 'out' / 'doc-links.tsv').read_text(
            encoding='utf-8')
        self.assertIn('docs/a.md', tsv)
        self.assertIn('broken', tsv)

    def test_cli_exit_2_for_missing_root(self):
        proc = self.run_cli('--root', 'no-such-dir', '--output-dir', 'out')
        self.assertEqual(proc.returncode, 2)
        self.assertIn('not a directory', proc.stderr)
        self.assertFalse((self.root / 'out' / 'doc-links.json').exists())

    def test_cli_exit_2_for_invalid_utf8_and_no_report_left(self):
        self.write('docs/a.md', '[a](b.md)\n')
        self.write_bytes('docs/bad.md', b'\xff\xfe\n')
        out = self.root / 'out'
        out.mkdir()
        (out / 'doc-links.json').write_text('stale', encoding='utf-8')
        proc = self.run_cli('--root', '.', '--output-dir', 'out')
        self.assertEqual(proc.returncode, 2)
        self.assertIn('invalid UTF-8', proc.stderr)
        self.assertFalse((out / 'doc-links.json').exists())
        self.assertFalse((out / 'doc-links.tsv').exists())

    def test_cli_reports_are_byte_identical_across_runs(self):
        self.write('docs/ok.md', 'x')
        self.write('docs/a.md',
                   '[a](ok.md) [b](missing.md) [c](<my t.md>) [d]: t.md\n')
        self.run_cli('--root', '.', '--output-dir', 'out1')
        first_json = (self.root / 'out1' / 'doc-links.json').read_bytes()
        first_tsv = (self.root / 'out1' / 'doc-links.tsv').read_bytes()
        self.run_cli('--root', '.', '--output-dir', 'out2')
        second_json = (self.root / 'out2' / 'doc-links.json').read_bytes()
        second_tsv = (self.root / 'out2' / 'doc-links.tsv').read_bytes()
        self.assertEqual(first_json, second_json)
        self.assertEqual(first_tsv, second_tsv)


if __name__ == '__main__':
    unittest.main()
