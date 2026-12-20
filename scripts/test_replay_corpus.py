import contextlib
import io
import json
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import replay_corpus as rc


def report(verified=True, divergence=None, day=10, digest='ab'):
    return json.dumps({'verified': verified, 'divergence': divergence, 'replayed_steps': 2, 'final_day': day,
                       'final_digest': digest})


class ManifestTests(unittest.TestCase):
    def test_repository_manifest_is_valid_and_has_both_kinds(self):
        recipes = rc.load_manifest()
        self.assertEqual({r['data'] for r in recipes}, {'own', 'game'})

    def write(self, recipes):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        path = Path(temp.name) / 'corpus.json'
        path.write_text(json.dumps({'recordings': recipes}), encoding='utf-8')
        return path

    def test_rejects_bad_recipes(self):
        good = {'name': 'a', 'data': 'own', 'country': 'AAA', 'war': 'historical', 'steps': ['step 1']}
        for change in ({'name': 'a b'}, {'data': 'mod'}, {'war': 'total'}, {'country': 'ger'}, {'steps': []},
                       {'steps': ['save x.aoww']}, {'steps': ['quit']}):
            with self.subTest(change=change), self.assertRaises(ValueError):
                rc.load_manifest(self.write([{**good, **change}]))
        with self.assertRaises(ValueError):
            rc.load_manifest(self.write([good, good]))
        self.assertEqual(len(rc.load_manifest(self.write([good]))), 1)

    def test_only_selects_known_names(self):
        recipes = rc.load_manifest()
        self.assertEqual([r['name'] for r in rc.selected(recipes, 'own-chaos')], ['own-chaos'])
        with self.assertRaises(ValueError):
            rc.selected(recipes, 'own-chaos,nope')

    def test_thread_counts(self):
        self.assertEqual(rc.thread_counts('1,8'), [1, 8])
        for bad in ('0', '9', '1,1', 'x'):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                rc.thread_counts(bad)


class RunTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.dir = Path(temp.name)
        self.corpus = self.dir / 'corpus'
        self.game = self.dir / 'game'
        self.recipes = [
            {'name': 'own-a', 'data': 'own', 'country': 'AAA', 'war': 'historical', 'steps': ['step 5']},
            {'name': 'game-b', 'data': 'game', 'country': 'GER', 'war': 'chaos', 'steps': ['step 5']},
        ]

    def quiet(self, call):
        with contextlib.redirect_stdout(io.StringIO()):
            return call()

    def test_record_writes_into_the_kind_folder_and_skips_missing_game_data(self):
        commands = []

        def fake(command):
            commands.append(command)
            Path(command[command.index('--record') + 1]).write_bytes(b'AOWWRPL1')
            self.assertIn('quit', Path(command[command.index('--script') + 1]).read_text(encoding='utf-8'))
            return 0, '', ''

        with mock.patch.object(rc, 'run', fake):
            problems, not_run = self.quiet(lambda: rc.record(Path('aoww'), self.corpus, self.game, self.recipes, False))
        self.assertEqual(problems, [])
        self.assertEqual(len(not_run), 1)
        self.assertTrue((self.corpus / 'own' / 'own-a.aowwrpl').is_file())
        self.assertEqual(commands[0][1:7], ['cli', '--game', str(rc.OWN_DATA), '--country', 'AAA', '--war'])
        with mock.patch.object(rc, 'run', fake):
            problems, _ = self.quiet(lambda: rc.record(Path('aoww'), self.corpus, self.game, self.recipes, False))
        self.assertIn('already recorded', problems[0])

    def test_check_replays_every_recording_at_every_thread_count(self):
        (self.corpus / 'own').mkdir(parents=True)
        (self.corpus / 'own' / 'own-a.aowwrpl').write_bytes(b'')
        (self.corpus / 'own' / 'session.aowwrpl').write_bytes(b'')
        seen = []

        def fake(command):
            seen.append((Path(command[command.index('--script') + 1]).stem, command[-1]))
            return 0, report(), 'loading\n'

        with mock.patch.object(rc, 'run', fake):
            problems, not_run, checked = self.quiet(lambda: rc.check(Path('aoww'), self.corpus, self.game, self.recipes, None, [1, 8]))
        self.assertEqual((problems, not_run, checked), ([], [], 4))
        self.assertEqual(sorted(seen), [('own-a', '1'), ('own-a', '8'), ('session', '1'), ('session', '8')])
        with mock.patch.object(rc, 'run', fake):
            _, _, checked = self.quiet(lambda: rc.check(Path('aoww'), self.corpus, self.game, self.recipes, 'own-a', [1]))
        self.assertEqual(checked, 1)

    def test_check_reports_divergence_missing_report_and_thread_differences(self):
        (self.corpus / 'own').mkdir(parents=True)
        (self.corpus / 'own' / 'own-a.aowwrpl').write_bytes(b'')
        outputs = {
            'diverged': lambda t: (1, report(False, {'index': 3}), ''),
            'crashed': lambda t: (101, '', 'panicked\n'),
            'threads': lambda t: (0, report(digest=t), ''),
        }
        for case, output in outputs.items():
            with self.subTest(case=case), mock.patch.object(rc, 'run', lambda c, output=output: output(c[-1])):
                problems, _, _ = self.quiet(lambda: rc.check(Path('aoww'), self.corpus, self.game, self.recipes, None, [1, 8]))
                self.assertTrue(problems)
        self.assertEqual(rc.replay_report('noise'), None)

    def test_main_needs_an_executable_and_some_recordings(self):
        with contextlib.redirect_stderr(io.StringIO()):
            self.assertEqual(rc.main(['check', '--exe', str(self.dir / 'absent'), '--dir', str(self.corpus)]), 2)
            exe = self.dir / 'aoww'
            exe.touch()
            self.assertEqual(self.quiet(lambda: rc.main(['check', '--exe', str(exe), '--dir', str(self.corpus)])), 2)


if __name__ == '__main__':
    unittest.main()
