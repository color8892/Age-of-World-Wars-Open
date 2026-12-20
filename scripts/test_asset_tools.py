import hashlib
import tempfile
import unittest
from pathlib import Path

import check_asset_licenses as licenses
import ui_contract

HEAD = '\t'.join(licenses.COLUMNS)


def ledger(root, **override):
    data = root / 'a.ogg'
    data.write_bytes(b'sound')
    row = {'id': 'a', 'kind': 'music', 'path': 'a.ogg', 'title': 'Theme', 'author': 'Ann', 'source_url': 'https://example.org/a',
           'license': 'CC-BY-4.0', 'retrieved': '2026-11-07', 'sha256': hashlib.sha256(b'sound').hexdigest()}
    row.update(override)
    path = root / 'licenses.tsv'
    path.write_text('# note\n' + HEAD + '\n' + '\t'.join(row[c] for c in licenses.COLUMNS) + '\n', encoding='utf-8')
    return path


class LicenseTest(unittest.TestCase):
    def check(self, **override):
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            return licenses.validate(root, licenses.read(ledger(root, **override)))

    def test_valid_row_passes_and_credits_name_the_author(self):
        self.assertEqual([], self.check())
        rows = [{'kind': 'music', 'title': 'Theme', 'author': 'Ann', 'license': 'CC-BY-4.0', 'source_url': 'https://example.org/a'},
                {'kind': 'sfx', 'title': 'Boom', 'author': 'Bo', 'license': 'CC0-1.0', 'source_url': 'https://example.org/b'}]
        text = licenses.credits(rows)
        self.assertIn('Theme by Ann (CC-BY-4.0)', text)
        self.assertNotIn('Boom', text)
        self.assertEqual(1, licenses.credits(rows + rows[:1]).count('Theme by Ann'), 'files of one asset are credited once')

    def test_each_problem_is_reported(self):
        for override, expected in [({'license': 'CC-BY-NC-4.0'}, 'not accepted'), ({'license': 'CC-BY-SA-4.0'}, 'not accepted'),
                                   ({'kind': 'video'}, 'kind'), ({'source_url': 'http://x'}, 'https'),
                                   ({'sha256': '0' * 64}, 'sha256'), ({'path': 'missing.ogg'}, 'does not exist'),
                                   ({'path': '../out.ogg'}, 'leaves the repository'), ({'author': ' '}, 'empty author')]:
            self.assertTrue(any(expected in e for e in self.check(**override)), override)

    def test_project_ledger_is_valid(self):
        root = Path(__file__).resolve().parents[1]
        self.assertEqual([], licenses.validate(root, licenses.read(root / 'art' / 'licenses.tsv')))


class ContractTest(unittest.TestCase):
    def test_extracts_non_test_names_and_flags_dynamic_sites(self):
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            (root / 'src/gpu').mkdir(parents=True)
            (root / 'crates/assets/src/assets').mkdir(parents=True)
            (root / 'src/gpu/a.rs').write_text(
                'fn f() {\n let w = windows.get("main_window");\n draw("GFX_icon_a", "hoi_16mbs");\n windows.get(name);\n}\n'
                '#[cfg(test)]\nmod tests {\n fn t() { windows.get("only_in_tests"); }\n}\n', encoding='utf-8')
            rows, dynamic = ui_contract.extract(root)
            self.assertEqual({('window', 'main_window'), ('sprite', 'GFX_icon_a'), ('font', 'hoi_16mbs')}, {(k, n) for k, n, _, _ in rows})
            self.assertEqual(1, len(dynamic))

    def test_check_accepts_prefix_literals_and_extra_names(self):
        with tempfile.TemporaryDirectory() as raw:
            layout = Path(raw)
            (layout / 'x.gui').write_text('windowType = { name = "main_window" }\n', encoding='utf-8')
            (layout / 'x.gfx').write_text('spriteType = { name = "GFX_idea_one" }\n', encoding='utf-8')
            rows = [('window', 'main_window', 'f', 1), ('sprite', 'GFX_idea_', 'f', 2), ('sprite', 'GFX_extra', 'f', 3), ('sprite', 'GFX_gone', 'f', 4)]
            self.assertEqual([('sprite', 'GFX_gone')], ui_contract.check(rows, layout, extra={'GFX_extra'}))


if __name__ == '__main__':
    unittest.main()
