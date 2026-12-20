import tempfile
import unittest
from pathlib import Path
from unittest import mock

import phase_table
from phase_table import Workspace, expand_use, table, uncovered_calls, unresolved_entries, without_test_support

ROOT = Path(__file__).resolve().parents[1]


class ExpandUseTests(unittest.TestCase):
    def test_nested_groups_aliases_and_self(self):
        self.assertEqual(
            expand_use('crate::sim::{basic, a::b as c, d::{self, e}}'),
            [('basic', ('crate', 'sim', 'basic')), ('c', ('crate', 'sim', 'a', 'b')),
             ('d', ('crate', 'sim', 'd')), ('e', ('crate', 'sim', 'd', 'e'))],
        )

    def test_alias_is_not_confused_with_names_containing_as(self):
        self.assertEqual(expand_use('foo::base_as_of'), [('base_as_of', ('foo', 'base_as_of'))])
        self.assertEqual(expand_use('foo::bar as baz'), [('baz', ('foo', 'bar'))])

    def test_glob_and_underscore_imports_name_nothing(self):
        self.assertEqual(expand_use('aoww_world::*'), [])
        self.assertEqual(expand_use('std::io::Write as _'), [])


class TestSupportMaskTests(unittest.TestCase):
    def test_masks_the_statement_or_block_behind_a_feature(self):
        body = '{ a(w);\n#[cfg(feature = "")]\nobserve(w);\n#[cfg(feature = "")]\n{ check(w); }\nb(w); }'
        masked = without_test_support(body)
        self.assertIn('a(w)', masked)
        self.assertIn('b(w)', masked)
        self.assertNotIn('observe', masked)
        self.assertNotIn('check', masked)
        self.assertEqual(masked.count('\n'), body.count('\n'))


class WorkspaceTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.write('crates/core/Cargo.toml', '[package]\nname="aoww-core"\n[dependencies]\naoww-sim-land={path="../sim-land"}\n')
        self.write('crates/sim-land/Cargo.toml', '[package]\nname="aoww-sim-land"\n')
        self.write('crates/audio/Cargo.toml', '[package]\nname="aoww-audio"\n')
        self.write('crates/sim-land/src/lib.rs', 'pub mod battle;\n')
        self.write('crates/sim-land/src/battle.rs', (
            'pub fn fight(w: &mut World) { w.divisions.clear(); helper(w); }\n'
            'fn helper(w: &World) -> u32 { w.day }\n'
            'pub fn untouched(x: u32) { let _ = x; }\n'
        ))
        self.write('crates/audio/src/lib.rs', 'impl Mixer { pub fn start(&mut self, w: &mut World) { w.intel.clear(); } }\n')
        self.write('crates/core/src/script/effect_dispatch.rs', 'pub fn run_effect(w: &mut World) { w.politics.clear(); }\n')
        self.write('crates/core/src/sim/hourly.rs', (
            'use aoww_sim_land::battle;\nuse crate::script::effect_dispatch::run_effect;\n'
            'pub fn hours(w: &mut World) {\n'
            '    battle::fight(w);\n'
            '    land_then_script(w);\n'
            '    let n = count(3);\n'
            '    w.supply.start(w);\n'
            '    #[cfg(feature = "")]\n'
            '    observe(w);\n'
            '}\n'
            'fn land_then_script(w: &mut World) { run_effect(w); w.combat.clear(); }\n'
            'fn count(n: u32) -> u32 { n }\n'
            'fn observe(w: &World) { let _ = w.intel.len(); }\n'
        ))

    def write(self, rel, text):
        path = self.root / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding='utf-8')

    def test_follows_calls_handed_the_world_into_other_crates(self):
        reads, writes, functions, script = Workspace(self.root).reach(('aoww_sim_land::battle::fight',))
        self.assertEqual(writes, {'divisions'})
        self.assertEqual(reads, {'day'})
        self.assertEqual(functions, 2)
        self.assertFalse(script)

    def test_stops_at_script_effects_and_marks_them(self):
        reads, writes, functions, script = Workspace(self.root).reach(('land_then_script',))
        self.assertTrue(script)
        self.assertEqual(writes, {'combat'})
        self.assertNotIn('politics', writes)
        self.assertEqual(functions, 1)

    def test_methods_of_crates_out_of_reach_are_not_followed(self):
        workspace = Workspace(self.root)
        hours = workspace.entry('hours')
        self.assertEqual(len(hours), 1)
        reached = {f.name for f in workspace.calls(hours[0])}
        self.assertEqual(reached, {'fight', 'land_then_script'})

    def test_lists_hours_calls_that_no_phase_names(self):
        with mock.patch.object(phase_table, 'PHASES', (('land', 'hour', ('battle::fight',)),)):
            self.assertEqual(uncovered_calls(self.root), ['count', 'land_then_script', 'start'])
            self.assertEqual(unresolved_entries(self.root), [])
        with mock.patch.object(phase_table, 'PHASES', (('gone', 'hour', ('battle::renamed',)),)):
            self.assertEqual(unresolved_entries(self.root), ['battle::renamed'])

    def test_table_marks_writes_over_reads_and_separates_phases(self):
        rows = [('a', 'hour', {'day'}, {'divisions'}, 2, False), ('b', 'hour', {'intel'}, {'politics'}, 1, False),
                ('c', 'hour', set(), {'divisions'}, 1, True)]
        text = table(rows, with_fields=True)
        self.assertIn('| a | hour | W |  |  |  |  |  | R |  | 2 |', text)
        self.assertIn('| c | hour | W |  |  |  |  |  |  | yes | 1 |', text)
        self.assertIn('do not overlap: a / b.', text)


class RepositoryTests(unittest.TestCase):
    def test_every_phase_entry_resolves_and_every_call_in_hours_has_a_phase(self):
        if not (ROOT / phase_table.HOURLY).is_file():
            self.skipTest('no hourly.rs')
        self.assertEqual(unresolved_entries(ROOT), [])
        self.assertEqual(uncovered_calls(ROOT), [])


if __name__ == '__main__':
    unittest.main()
