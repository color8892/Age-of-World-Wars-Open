import tempfile
import unittest
import contextlib
import io
import json
from unittest import mock

import check_architecture as architecture
from pathlib import Path

from check_architecture import (
    app_world_writes,
    crate_source_paths,
    leaf_dependencies,
    source_boundary,
    workspace_leaf_coverage,
)


class LeafBoundaryTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.write('crates/air-combat/Cargo.toml', '[package]\nname="aoww-air-combat"\nversion="0.1.0"\n[features]\ntest-support=[]\n')
        self.write('crates/types/Cargo.toml', '[package]\nname="aoww-types"\nversion="0.1.0"\n')
        self.write('crates/script-ops/Cargo.toml', '[package]\nname="aoww-script-ops"\nversion="0.1.0"\n[dependencies]\naoww-script={path="../script"}\n')
        self.write('crates/script/Cargo.toml', '[package]\nname="aoww-script"\nversion="0.1.0"\n')
        self.write('crates/save-io/Cargo.toml', '[package]\nname="aoww-save-io"\nversion="0.1.0"\n[dependencies]\naoww-save={path="../save"}\naoww-data={path="../data"}\n')
        self.write('crates/save/Cargo.toml', '[package]\nname="aoww-save"\nversion="0.1.0"\n[dependencies]\naoww-types={path="../types"}\nserde={version="1",features=["derive"]}\npostcard={version="1",default-features=false,features=["use-std"]}\n')
        self.write('crates/rules/Cargo.toml', '[package]\nname="aoww-rules"\nversion="0.1.0"\n')
        self.write('crates/economy/Cargo.toml', '[package]\nname="aoww-economy"\nversion="0.1.0"\n')
        self.write('crates/diplomacy/Cargo.toml', '[package]\nname="aoww-diplomacy"\nversion="0.1.0"\n')
        self.write('crates/country/Cargo.toml', '[package]\nname="aoww-country"\nversion="0.1.0"\n')
        self.write('crates/intel/Cargo.toml', '[package]\nname="aoww-intel"\nversion="0.1.0"\n')
        self.write('crates/profile/Cargo.toml', '[package]\nname="aoww-profile"\nversion="0.1.0"\n')
        self.write('crates/assets/Cargo.toml', '[package]\nname="aoww-assets"\nversion="0.1.0"\n')
        self.write('crates/audio/Cargo.toml', '[package]\nname="aoww-audio"\nversion="0.1.0"\n[dependencies]\nlewton="0.10"\n')
        self.write('crates/mount/Cargo.toml', '[package]\nname="aoww-mount"\nversion="0.1.0"\n[dependencies]\nrayon={version="1",optional=true}\n')
        self.write('crates/commands/Cargo.toml', '[package]\nname="aoww-commands"\nversion="0.1.0"\n[dependencies]\naoww-world={path="../world"}\n')
        self.write('crates/logistics/Cargo.toml', '[package]\nname="aoww-logistics"\nversion="0.1.0"\n')
        self.write('crates/tactics/Cargo.toml', '[package]\nname="aoww-tactics"\nversion="0.1.0"\n[dependencies]\naoww-types={path="../types"}\naoww-script={path="../script"}\n')
        self.write('crates/data/Cargo.toml', '[package]\nname="aoww-data"\nversion="0.1.0"\n[dependencies]\naoww-types={path="../types"}\naoww-script={path="../script"}\n')
        self.write('crates/operatives/Cargo.toml', '[package]\nname="aoww-operatives"\nversion="0.1.0"\n[dependencies]\naoww-script={path="../script"}\n')
        self.write('crates/air-service/Cargo.toml', '[package]\nname="aoww-air-service"\nversion="0.1.0"\n[dependencies]\nserde={version="1",features=["derive"]}\n[dev-dependencies]\naoww-data={path="../data"}\naoww-script={path="../script"}\n')
        self.write(
            'crates/navy/Cargo.toml',
            '[package]\nname="aoww-navy"\nversion="0.1.0"\n[dependencies]\n'
            'aoww-data={path="../data"}\naoww-save={path="../save"}\n'
            'aoww-script={path="../script"}\naoww-types={path="../types"}\nserde="1"\n',
        )
        self.write(
            'crates/world/Cargo.toml',
            '[package]\nname="aoww-world"\nversion="0.1.0"\n[dependencies]\n'
            'aoww-air-combat={path="../air-combat"}\naoww-data={path="../data"}\n'
            'aoww-diplomacy={path="../diplomacy"}\naoww-intel={path="../intel"}\n'
            'aoww-logistics={path="../logistics"}\naoww-navy={path="../navy"}\n'
            'aoww-save={path="../save"}\naoww-script={path="../script"}\n'
            'aoww-tactics={path="../tactics"}\naoww-types={path="../types"}\nserde="1"\n',
        )
        self.write(
            'crates/sim-intel/Cargo.toml',
            '[package]\nname="aoww-sim-intel"\nversion="0.1.0"\n[dependencies]\n'
            'aoww-country={path="../country"}\naoww-data={path="../data"}\n'
            'aoww-diplomacy={path="../diplomacy"}\naoww-economy={path="../economy"}\n'
            'aoww-intel={path="../intel"}\naoww-logistics={path="../logistics"}\n'
            'aoww-navy={path="../navy"}\naoww-operatives={path="../operatives"}\n'
            'aoww-rules={path="../rules"}\naoww-save={path="../save"}\n'
            'aoww-script={path="../script"}\naoww-types={path="../types"}\n'
            'aoww-world={path="../world"}\nserde_json="1"\n',
        )
        self.write(
            'crates/sim-economy/Cargo.toml',
            '[package]\nname="aoww-sim-economy"\nversion="0.1.0"\n[dependencies]\n'
            'aoww-air-service={path="../air-service"}\naoww-data={path="../data"}\n'
            'aoww-diplomacy={path="../diplomacy"}\naoww-economy={path="../economy"}\n'
            'aoww-logistics={path="../logistics"}\naoww-navy={path="../navy"}\n'
            'aoww-script={path="../script"}\naoww-types={path="../types"}\n'
            'aoww-world={path="../world"}\n',
        )
        self.write(
            'crates/sim-politics/Cargo.toml',
            '[package]\nname="aoww-sim-politics"\nversion="0.1.0"\n[dependencies]\n'
            'aoww-country={path="../country"}\naoww-data={path="../data"}\n'
            'aoww-diplomacy={path="../diplomacy"}\naoww-economy={path="../economy"}\n'
            'aoww-save={path="../save"}\naoww-script={path="../script"}\n'
            'aoww-types={path="../types"}\naoww-world={path="../world"}\nserde_json="1"\n',
        )
        self.write(
            'crates/sim-naval-air/Cargo.toml',
            '[package]\nname="aoww-sim-naval-air"\nversion="0.1.0"\n[dependencies]\n'
            'aoww-world={path="../world"}\n',
        )
        self.write(
            'crates/sim-land/Cargo.toml',
            '[package]\nname="aoww-sim-land"\nversion="0.1.0"\n[dependencies]\n'
            'aoww-world={path="../world"}\n',
        )
        self.write(
            'crates/world-init/Cargo.toml',
            '[package]\nname="aoww-world-init"\nversion="0.1.0"\n[dependencies]\n'
            'aoww-world={path="../world"}\n',
        )
        self.write(
            'crates/sim-personnel/Cargo.toml',
            '[package]\nname="aoww-sim-personnel"\nversion="0.1.0"\n[dependencies]\n'
            'aoww-world={path="../world"}\n',
        )
        self.write(
            'crates/ai-api/Cargo.toml',
            '[package]\nname="aoww-ai-api"\nversion="0.1.0"\n[dependencies]\n'
            'aoww-world={path="../world"}\n',
        )
        self.write(
            'crates/sim-ai/Cargo.toml',
            '[package]\nname="aoww-sim-ai"\nversion="0.1.0"\n[dependencies]\n'
            'aoww-world={path="../world"}\n',
        )

    def write(self, name, text):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding='utf-8')

    def test_commands_must_remain_independent_of_core_query_and_planner(self):
        path = 'crates/commands/Cargo.toml'
        original = (self.root / path).read_text()
        for package in ("core", "query", "query-model", "sim-ai"):
            with self.subTest(package=package):
                self.write(path, original + f'aoww-{package}={{path="../{package}"}}\n')
                self.assertEqual(len(leaf_dependencies(self.root)), 1)

    def test_intended_local_dependencies_pass(self):
        self.assertEqual(leaf_dependencies(self.root), [])

    def test_air_combat_rejects_every_dependency_kind_even_optional_or_test_only(self):
        path = 'crates/air-combat/Cargo.toml'
        original = (self.root / path).read_text()
        for table in ('dependencies', 'dev-dependencies', 'build-dependencies', "target.'cfg(windows)'.dependencies"):
            with self.subTest(table=table):
                self.write(path, original + f'[{table}]\nserde={{version="1",optional=true}}\n')
                self.assertEqual(len(leaf_dependencies(self.root)), 1)
        self.write(path, original)

    def test_types_reject_all_dependency_kinds_including_target_and_optional(self):
        for table in ('dependencies', 'dev-dependencies', 'build-dependencies', 'target.\'cfg(windows)\'.dependencies'):
            with self.subTest(table=table):
                self.write('crates/types/Cargo.toml', f'[{table}]\nserde={{version="1",optional=true}}\n')
                self.assertEqual(len(leaf_dependencies(self.root)), 1)

    def test_data_rejects_renames_workspace_external_and_wrong_local_paths(self):
        for spec in ('hidden={package="aoww-core",path="../core"}',
                     'aoww-types={path="../core"}', 'aoww-script="1"',
                     'aoww-script={workspace=true}', 'render={package="wgpu",version="1"}'):
            with self.subTest(spec=spec):
                self.write('crates/data/Cargo.toml', '[dependencies]\n' + spec)
                self.assertEqual(len(leaf_dependencies(self.root)), 1)

    def test_air_service_allows_only_serde_as_a_registry_dependency(self):
        base = '[package]\nname="aoww-air-service"\nversion="0.1.0"\n'
        for spec in ('[dependencies]\nrayon="1"', '[dependencies]\naoww-core={path="../core"}',
                     '[dev-dependencies]\nserde="1"', '[dependencies]\nserde={version="1",optional=true}'):
            with self.subTest(spec=spec):
                self.write('crates/air-service/Cargo.toml', base + spec + '\n')
                self.assertEqual(len(leaf_dependencies(self.root)), 1)

    def test_rules_reject_simulation_and_optional_dependencies(self):
        for spec in ('aoww-core={path="../core"}', 'rayon={version="1",optional=true}'):
            with self.subTest(spec=spec):
                self.write('crates/rules/Cargo.toml', '[dependencies]\n' + spec)
                self.assertEqual(len(leaf_dependencies(self.root)), 1)

    def test_diplomacy_allows_only_save_and_serde(self):
        base = '[package]\nname="aoww-diplomacy"\nversion="0.1.0"\n'
        self.write('crates/diplomacy/Cargo.toml', base + '[dependencies]\naoww-save={path="../save"}\nserde="1"\n')
        self.assertEqual(leaf_dependencies(self.root), [])

    def test_country_allows_only_save_and_serde(self):
        base = '[package]\nname="aoww-country"\nversion="0.1.0"\n'
        self.write('crates/country/Cargo.toml', base + '[dependencies]\naoww-save={path="../save"}\nserde="1"\n')
        self.assertEqual(leaf_dependencies(self.root), [])
        for spec in ('aoww-core={path="../core"}', 'aoww-script={path="../script"}', 'postcard="1"'):
            with self.subTest(spec=spec):
                self.write('crates/country/Cargo.toml', base + '[dependencies]\n' + spec + '\n')
                self.assertEqual(len(leaf_dependencies(self.root)), 1)

    def test_intel_allows_only_save_logistics_and_serde(self):
        base = '[package]\nname="aoww-intel"\nversion="0.1.0"\n'
        self.write('crates/intel/Cargo.toml', base + '[dependencies]\naoww-save={path="../save"}\naoww-logistics={path="../logistics"}\nserde="1"\n')
        self.assertEqual(leaf_dependencies(self.root), [])
        for spec in ('aoww-core={path="../core"}', 'aoww-navy={path="../navy"}', 'postcard="1"'):
            with self.subTest(spec=spec):
                self.write('crates/intel/Cargo.toml', base + '[dependencies]\n' + spec + '\n')
                self.assertEqual(len(leaf_dependencies(self.root)), 1)

    def test_logistics_allows_only_save_and_serde(self):
        base = '[package]\nname="aoww-logistics"\nversion="0.1.0"\n'
        self.write('crates/logistics/Cargo.toml', base + '[dependencies]\naoww-save={path="../save"}\nserde="1"\n')
        self.assertEqual(leaf_dependencies(self.root), [])
        for spec in ('aoww-core={path="../core"}', 'aoww-data={path="../data"}', 'postcard="1"'):
            with self.subTest(spec=spec):
                self.write('crates/logistics/Cargo.toml', base + '[dependencies]\n' + spec + '\n')
                self.assertEqual(len(leaf_dependencies(self.root)), 1)

    def test_diplomacy_rejects_simulation_and_any_registry_dependency(self):
        for package in ('aoww-diplomacy',):
            for spec in ('aoww-core={path="../core"}', 'postcard="1"'):
                with self.subTest(package=package, spec=spec):
                    self.setUp()
                    self.write(f'crates/{package.removeprefix("aoww-")}/Cargo.toml', '[dependencies]\n' + spec)
                    self.assertEqual(len(leaf_dependencies(self.root)), 1)

    def test_economy_allows_only_types_save_and_serde(self):
        base = '[package]\nname="aoww-economy"\nversion="0.1.0"\n'
        self.write('crates/economy/Cargo.toml', base + '[dependencies]\naoww-types={path="../types"}\naoww-save={path="../save"}\nserde="1"\n')
        self.assertEqual(leaf_dependencies(self.root), [])
        for spec in ('aoww-core={path="../core"}', 'postcard="1"', 'aoww-data={path="../data"}'):
            with self.subTest(spec=spec):
                self.write('crates/economy/Cargo.toml', base + '[dependencies]\n' + spec + '\n')
                self.assertEqual(len(leaf_dependencies(self.root)), 1)

    def test_leaf_manifest_is_required(self):
        (self.root / 'crates/data/Cargo.toml').unlink()
        self.assertEqual(len(leaf_dependencies(self.root)), 1)

    def test_module_and_include_escape_in_both_directions_is_rejected(self):
        for owner, target in (('crates/data', '../../core/src/lib.rs'),
                              ('crates/core', '../../data/src/lib.rs'),
                              ('crates/core', '../../tactics/src/lib.rs'),
                              ('crates/tactics', '../../core/src/lib.rs'),
                              ('', '../crates/data/src/lib.rs')):
            for source in (f'#[path="{target}"] mod foreign;', f'include!("{target}");'):
                with self.subTest(owner=owner, source=source):
                    path = '/'.join(filter(None, (owner, 'src/lib.rs')))
                    self.write(path, source)
                    self.assertTrue(crate_source_paths(self.root))
                    (self.root / path).unlink()

    def test_local_paths_and_commented_external_paths_pass(self):
        self.write('crates/data/src/lib.rs', '#[path="defines.rs"] mod defines;\ninclude!("local.rs");\n// include!("../../../src/legacy.rs");\n')
        self.assertEqual(crate_source_paths(self.root), [])

    def test_no_cross_crate_test_source_mount_is_allowed(self):
        # Cross-domain tests exercise the public APIs at the App boundary, so any
        # `#[path]` mount that leaves its crate, from core or a leaf, is refused.
        self.write('crates/core/src/lib.rs', '#[cfg(test)]\n#[path = "../../query/src"]\nmod query_source {}\n')
        self.assertEqual(len(crate_source_paths(self.root)), 1)
        self.write('crates/data/src/lib.rs', '#[path = "../../query/src"]\nmod copy {}\n')
        self.assertEqual(len(crate_source_paths(self.root)), 2)

    def test_shared_interfaces_reject_core_and_planner_implementations(self):
        for package in ("query", "query-model", "ai-api"):
            for edge in ("core", "sim-ai"):
                with self.subTest(package=package, edge=edge):
                    path = f"crates/{package}/Cargo.toml"
                    manifest = f'[package]\nname="aoww-{package}"\n[dependencies]\naoww-world={{path="../world"}}\n'
                    self.write(path, manifest)
                    self.assertEqual(leaf_dependencies(self.root), [])
                    self.write(path, manifest + f'aoww-{edge}={{path="../{edge}"}}\n')
                    self.assertEqual(len(leaf_dependencies(self.root)), 1)
                    self.write(path, manifest)

    def test_downstream_query_crate_edges_are_checked_when_present(self):
        query = '[package]\nname="aoww-query"\nversion="0.1.0"\n[dependencies]\naoww-commands={path="../commands"}\naoww-types={path="../types"}\nserde="1"\n'
        self.write('crates/query/Cargo.toml', query)
        self.assertEqual(leaf_dependencies(self.root), [])
        for kind in ("dev-dependencies", "build-dependencies", "target.'cfg(windows)'.dependencies"):
            self.write('crates/query/Cargo.toml', query + f'[{kind}]\nengine={{package="aoww-core",path="../core"}}\n')
            self.assertEqual(len(leaf_dependencies(self.root)), 1)
        self.write('crates/query/Cargo.toml', query + 'wgpu="1"\n')
        self.assertEqual(len(leaf_dependencies(self.root)), 1)

    def test_dynamic_includes_and_foreign_cargo_targets_are_rejected(self):
        self.write('crates/data/src/lib.rs', 'include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../core/src/lib.rs"));')
        self.assertEqual(len(crate_source_paths(self.root)), 1)
        self.write('crates/data/src/lib.rs', '')
        self.write('crates/data/Cargo.toml', '[lib]\npath="../core/src/lib.rs"\n')
        self.assertEqual(len(crate_source_paths(self.root)), 1)

    def test_asset_codecs_do_not_allow_renderer_or_core_imports(self):
        self.write('crates/assets/src/lib.rs',
                   'use png::Decoder; use glam::Vec3; use crate::assets::ui; use wgpu::Device; use aoww_core::sim;')
        self.assertEqual(len(crate_source_paths(self.root)), 2)

    def test_leaf_source_imports_reject_core_navy_and_graphics_but_ignore_comments(self):
        self.write('crates/data/src/lib.rs', 'use aoww_core::sim; use aoww_navy::Ship; use crate::render;\n// use wgpu::Device;')
        self.assertEqual(len(crate_source_paths(self.root)), 3)


    def test_tactics_rejects_back_edges_and_nonlocal_dependencies_in_all_tables(self):
        for table in ('dependencies', 'dev-dependencies', 'build-dependencies', "target.'cfg(windows)'.dependencies"):
            for spec in ('back={package="aoww-core",path="../core"}',
                         'aoww-navy={path="../navy"}', 'aoww-rules={path="../rules"}',
                         'aoww-script="1"',
                         'aoww-types={path="../core"}', 'aoww-script={workspace=true}',
                         'wgpu={version="1",optional=true}'):
                with self.subTest(table=table, spec=spec):
                    self.write('crates/tactics/Cargo.toml', f'[{table}]\n' + spec)
                    self.assertEqual(len(leaf_dependencies(self.root)), 1)
        self.write('crates/tactics/src/lib.rs', 'use aoww_core::sim; use wgpu::Device;')
        self.assertEqual(len(crate_source_paths(self.root)), 2)

    def test_types_and_rules_cannot_depend_back_on_tactics(self):
        for package in ('aoww-types', 'aoww-rules'):
            with self.subTest(package=package):
                path = f'crates/{package.removeprefix("aoww-")}/Cargo.toml'
                original = (self.root / path).read_text(encoding='utf-8')
                self.write(path, '[dependencies]\naoww-tactics={path="../tactics"}\n')
                self.assertEqual(len(leaf_dependencies(self.root)), 1)
                self.write(path, original)

    def test_script_rejects_all_dependency_kinds_including_target_and_optional(self):
        for table in ('dependencies', 'dev-dependencies', 'build-dependencies', "target.'cfg(windows)'.dependencies"):
            with self.subTest(table=table):
                self.write('crates/script/Cargo.toml', f'[{table}]\nserde={{version="1",optional=true}}\n')
                self.assertEqual(len(leaf_dependencies(self.root)), 1)

    def test_navy_allows_intended_edges_and_own_save_module_only(self):
        base = '[package]\nname="aoww-navy"\nversion="0.1.0"\n'
        for spec in ('aoww-core={path="../core"}', 'postcard="1"', 'aoww-rules={path="../rules"}'):
            with self.subTest(spec=spec):
                self.write('crates/navy/Cargo.toml', base + '[dependencies]\n' + spec + '\n')
                self.assertEqual(len(leaf_dependencies(self.root)), 1)
        self.write('crates/navy/src/lib.rs', 'mod save;\nuse crate::save::serde_saveable;\n')
        self.assertEqual(crate_source_paths(self.root), [])
        self.write('crates/navy/src/lib.rs', 'use aoww_core::sim;\nuse wgpu::Device;\nuse crate::sim;\n')
        self.assertEqual(len(crate_source_paths(self.root)), 3)

    def test_query_graphs_reject_transitive_core_in_test_dependencies(self):
        self.write('crates/core/src/lib.rs', '')
        self.write('src/lib.rs', '')

        def cargo(command, **kwargs):
            package = command[command.index('--package') + 1]
            edges = command[command.index('--edges') + 1].split(',')
            names = [package]
            if package in ('aoww-query', 'aoww-query-model') and 'dev' in edges:
                names.extend(['test-helper', 'aoww-core'])
                if package == 'aoww-query-model':
                    names.extend(['aoww-commands', 'aoww-sim-land'])
            return mock.Mock(stdout='\n'.join(name + ' v0.1.0' for name in names))

        with mock.patch('sys.argv', ['check_architecture.py', '--root', str(self.root)]), \
                mock.patch.object(architecture.subprocess, 'run', side_effect=cargo), contextlib.redirect_stdout(io.StringIO()) as output:
            self.assertEqual(architecture.main(), 1)
            graphs = json.loads(output.getvalue())['graphs']
            for key in ('aoww-query', 'aoww-query:test-support', 'aoww-query-model'):
                expected = ['aoww-commands', 'aoww-core', 'aoww-sim-land'] if key == 'aoww-query-model' else ['aoww-core']
                self.assertEqual(graphs[key]['forbidden'], expected, key)

    def test_tactics_graphs_are_headless_and_core_may_depend_on_tactics(self):
        self.write('crates/core/src/lib.rs', '')
        self.write('src/lib.rs', '')
        for leaked in (False, True):
            def cargo(command, **kwargs):
                package = command[command.index('--package') + 1]
                names = [package]
                if package in ('aoww-core', 'aoww-tactics'):
                    names += ['aoww-tactics', 'aoww-types', 'aoww-script']
                if leaked and package == 'aoww-tactics':
                    names.append('wgpu')
                return mock.Mock(stdout='\n'.join(name + ' v0.1.0' for name in names))
            with self.subTest(leaked=leaked), mock.patch('sys.argv', ['check_architecture.py', '--root', str(self.root)]), \
                    mock.patch.object(architecture.subprocess, 'run', side_effect=cargo), contextlib.redirect_stdout(io.StringIO()) as output:
                self.assertEqual(architecture.main(), int(leaked))
                report = json.loads(output.getvalue())
                for key in ('aoww-air-combat', 'aoww-air-combat:test-support'):
                    self.assertIn(key, report['graphs'])
                    self.assertEqual(report['graphs'][key]['dependencies'], ['aoww-air-combat'])
                    self.assertEqual(report['graphs'][key]['forbidden'], [])
                self.assertIn('aoww-tactics', report['graphs']['aoww-core']['dependencies'])
                for key in ('aoww-tactics', 'aoww-tactics:real-data-tests'):
                    self.assertIn(key, report['graphs'])
                    self.assertEqual(report['graphs'][key]['forbidden'], ['wgpu'] if leaked else [])


class CoreSourceBoundaryTests(unittest.TestCase):
    def test_legacy_core_directory_in_app_is_rejected(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            core = root / 'crates/core/src'
            core.mkdir(parents=True)
            (root / 'src/gpu').mkdir(parents=True)
            (root / 'src/sim').mkdir()
            (root / 'src/lib.rs').write_text('', encoding='utf-8')
            (root / 'src/sim/stray.rs').write_text('', encoding='utf-8')
            (core / 'lib.rs').write_text('', encoding='utf-8')
            rules = [row['rule'] for row in source_boundary(root)['violations']]
            self.assertIn('core source directory must not remain in app src', rules)

    def test_external_core_module_is_rejected(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            core = root / 'crates/core/src'
            core.mkdir(parents=True)
            (root / 'src/gpu').mkdir(parents=True)
            (root / 'src/lib.rs').write_text('', encoding='utf-8')
            (root / 'src/legacy.rs').write_text('', encoding='utf-8')
            (core / 'lib.rs').write_text('#[path = "../../../src/legacy.rs"]\nmod legacy;\n', encoding='utf-8')
            rules = [row['rule'] for row in source_boundary(root)['violations']]
            self.assertIn('core source must be inside its crate', rules)

    def test_duplicate_core_source_in_app_is_rejected(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            core = root / 'crates/core/src'
            core.mkdir(parents=True)
            (root / 'src/gpu').mkdir(parents=True)
            (root / 'src/lib.rs').write_text('', encoding='utf-8')
            (root / 'src/domain.rs').write_text('', encoding='utf-8')
            (core / 'domain.rs').write_text('', encoding='utf-8')
            (core / 'lib.rs').write_text('mod domain;\n', encoding='utf-8')
            rules = [row['rule'] for row in source_boundary(root)['violations']]
            self.assertIn('core source must not be duplicated in app src', rules)


class AppWorldWriteTests(unittest.TestCase):
    def test_app_world_field_writes_are_rejected_outside_tests(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / 'src/player').mkdir(parents=True)
            (root / 'src/entry.rs').write_text(
                'fn run(w: &mut World) {\n    w.day = 3;\n    world.events.push(e);\n'
                '    match x { _ if w.alive[c] => {} }\n    if w.day == 2 {}\n    w.set_peace_conference(true);\n}\n'
                '#[cfg(test)]\nmod tests {\n    fn f(w: &mut World) { w.day = 9; }\n}\n', encoding='utf-8')
            with (root / 'src' / 'player.rs').open('a', encoding='utf-8') as module:
                module.write('\n#[cfg(test)]\nmod navy_tests;\n')
            (root / 'src/player/navy_tests.rs').write_text('fn f(w: &mut World) { w.day = 1; }\n', encoding='utf-8')
            rows = app_world_writes(root)
            self.assertEqual([(row['file'], row['line']) for row in rows], [('src/entry.rs', 2), ('src/entry.rs', 3)])


class WorkspaceLeafCoverageTests(unittest.TestCase):
    def test_missing_root_manifest_returns_empty(self):
        with tempfile.TemporaryDirectory() as directory:
            self.assertEqual(workspace_leaf_coverage(Path(directory)), [])

    def test_real_workspace_matches_leaf_edges(self):
        root = Path(__file__).resolve().parents[1]
        self.assertEqual(workspace_leaf_coverage(root), [])

    def test_unregistered_workspace_leaf_is_flagged(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            members = sorted(
                f'"crates/{architecture.crate_dir(pkg)}"' for pkg in architecture.LEAF_EDGES
            ) + ['"crates/core"', '"crates/new-leaf"']
            (root / 'Cargo.toml').write_text(
                '[workspace]\nmembers = [' + ', '.join(members) + ']\n',
                encoding='utf-8',
            )
            (root / 'crates/new-leaf').mkdir(parents=True)
            (root / 'crates/new-leaf/Cargo.toml').write_text(
                '[package]\nname = "aoww-new-leaf"\nversion = "0.1.0"\n',
                encoding='utf-8',
            )
            rows = workspace_leaf_coverage(root)
            self.assertEqual(len(rows), 1)
            self.assertEqual(rows[0]['package'], 'aoww-new-leaf')


class WorldFieldRatchetTests(unittest.TestCase):
    def check(self, count):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / architecture.WORLD_STATE_FILE
            path.parent.mkdir(parents=True)
            fields = ''.join(f'    pub(crate) f{i}: u32,\n' for i in range(count))
            path.write_text('pub struct World {\n' + fields + '}\n', encoding='utf-8')
            return architecture.world_field_ratchet(Path(temp))

    def test_limit_passes_and_growth_fails(self):
        self.assertEqual(self.check(architecture.WORLD_FIELD_LIMIT), [])
        self.assertEqual(len(self.check(architecture.WORLD_FIELD_LIMIT + 1)), 1)

    def test_missing_file_is_ignored(self):
        with tempfile.TemporaryDirectory() as temp:
            self.assertEqual(architecture.world_field_ratchet(Path(temp)), [])

    def test_real_world_is_within_limit(self):
        root = Path(__file__).resolve().parents[1]
        count = architecture.world_field_count(root)
        self.assertTrue(count is None or count <= architecture.WORLD_FIELD_LIMIT)


class CoreSplitPhaseZeroRatchetTests(unittest.TestCase):
    def test_core_hooks_need_integration_feature(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            src = root / "crates/core/src"
            src.mkdir(parents=True)
            path = src / "lib.rs"
            path.write_text('// #[cfg(test)]\n#[cfg(any(test, feature="test-support"))] mod hooks;', encoding="utf-8")
            self.assertEqual(architecture.core_test_guards(root), [])
            path.write_text('#[cfg(all(feature="x", any(test, feature="test-support")))] mod hooks;', encoding="utf-8")
            self.assertEqual(architecture.core_test_guards(root), [])
            for guard in ("test", "not(test)", 'all(test, feature="real-data-tests")', 'all(feature="x", test)'):
                path.write_text(f"#[cfg({guard})] mod hooks;", encoding="utf-8")
                self.assertEqual(len(architecture.core_test_guards(root)), 1)

    def test_production_module_with_test_filename_is_checked(self):
        with tempfile.TemporaryDirectory() as temp:
            src = Path(temp) / "crates/world-init/src"
            src.mkdir(parents=True)
            (src / "lib.rs").write_text('mod hidden_tests;\n', encoding="utf-8")
            (src / "hidden_tests.rs").write_text('fn bad(owner: u16) {}', encoding="utf-8")
            self.assertEqual(architecture.raw_country_params_in(src), 1)
            self.assertIn(src, architecture.sim_crate_sources(Path(temp)))

    def test_wildcard_import_ratchet_passes_at_limit_and_fails_above(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            core = root / 'crates/core/src'
            core.mkdir(parents=True)
            lines = 'use super::*;\n' * architecture.CORE_WILDCARD_IMPORT_LIMIT
            (core / 'lib.rs').write_text(lines, encoding='utf-8')
            self.assertEqual(architecture.core_wildcard_import_ratchet(root), [])
            (core / 'extra.rs').write_text('use crate::sim::*;\n', encoding='utf-8')
            self.assertEqual(len(architecture.core_wildcard_import_ratchet(root)), 1)

    def test_impl_world_method_ratchet_ignores_tests_and_caps_production(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            core = root / 'crates/core/src'
            core.mkdir(parents=True)
            methods = ''.join(f'    pub fn m{i}(&self) {{}}\n' for i in range(architecture.IMPL_WORLD_METHOD_LIMIT))
            (core / 'sim.rs').write_text(
                'impl World {\n' + methods + '}\n#[cfg(test)]\nmod tests {\n    impl World {\n        fn helper(&self) {}\n    }\n}\n',
                encoding='utf-8',
            )
            with (core / 'lib.rs').open('a', encoding='utf-8') as module:
                module.write('\n#[cfg(test)]\nmod sim_tests;\n')
            (core / 'sim_tests.rs').write_text('impl World {\n    fn test_only(&self) {}\n}\n', encoding='utf-8')
            self.assertEqual(architecture.impl_world_method_ratchet(root), [])
            (core / 'more.rs').write_text('impl World {\n    fn extra(&self) {}\n}\n', encoding='utf-8')
            self.assertEqual(len(architecture.impl_world_method_ratchet(root)), 1)

    def test_raw_country_param_ratchet_counts_only_production_signatures(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            core = root / 'crates/core/src'
            core.mkdir(parents=True)
            params = ''.join(f'fn f{i}(owner: u16) {{}}\n' for i in range(architecture.RAW_COUNTRY_PARAM_LIMIT))
            (core / 'sim.rs').write_text(
                params + 'fn typed(owner: CountryId, n: u16) { let country: u16 = 0; }\n'
                '#[cfg(test)]\nmod tests {\n    fn helper(owner: u16) {}\n}\n',
                encoding='utf-8',
            )
            with (core / 'lib.rs').open('a', encoding='utf-8') as module:
                module.write('\n#[cfg(test)]\nmod sim_tests;\n')
            (core / 'sim_tests.rs').write_text('fn test_only(country: u16) {}\n', encoding='utf-8')
            self.assertEqual(architecture.raw_country_param_ratchet(root), [])
            (core / 'more.rs').write_text('fn extra(&self, seller: &u16) {}\n', encoding='utf-8')
            self.assertEqual(len(architecture.raw_country_param_ratchet(root)), 1)

    def test_sim_crate_ratchets_sum_all_sim_crates_and_cap_growth(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            for crate in ('sim-a', 'sim-b'):
                src = root / 'crates' / crate / 'src'
                src.mkdir(parents=True)
                (src / 'lib.rs').write_text('use super::*;\npub fn f(owner: u16) {}\n', encoding='utf-8')
                with (src / 'lib.rs').open('a', encoding='utf-8') as module:
                    module.write('\n#[cfg(test)]\nmod rules_tests;\n')
                (src / 'rules_tests.rs').write_text('fn t(owner: u16) {}\n', encoding='utf-8')
            for limit, violations in ((2, 0), (1, 2)):
                with mock.patch.multiple(architecture, SIM_CRATE_WILDCARD_IMPORT_LIMIT=limit,
                                         SIM_CRATE_RAW_COUNTRY_PARAM_LIMIT=limit):
                    self.assertEqual(len(architecture.sim_crate_ratchets(root)), violations)

    def test_sim_query_view_ratchet_caps_lines_and_files(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            sim = root / 'crates/core/src/sim'
            sim.mkdir(parents=True)
            for i in range(architecture.SIM_TO_QUERY_VIEW_FILE_LIMIT):
                (sim / f'f{i}.rs').write_text('use crate::view::Snapshot;\n', encoding='utf-8')
            self.assertEqual(architecture.sim_query_view_ratchet(root), [])
            (sim / 'extra.rs').write_text('use crate::query::take_snapshot;\n', encoding='utf-8')
            self.assertEqual(len(architecture.sim_query_view_ratchet(root)), 1)

    def test_rng_rule_rejects_hand_written_mixers_in_simulation_code(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            sim = root / 'crates/sim-a/src'
            sim.mkdir(parents=True)
            (sim / 'lib.rs').write_text('fn f() -> u64 { 1 }\n// 0x9e37_79b9_7f4a_7c15 in a comment\nconst S: &str = "0xBF58476D1CE4E5B9";\n'
                                        '#[cfg(test)]\nmod t { const K: u64 = 0x9E37_79B9_7F4A_7C15; }\n', encoding='utf-8')
            (sim / 'roll_tests.rs').write_text('const K: u64 = 0x9e3779b97f4a7c15;\n', encoding='utf-8')
            for crate in ('types', 'audio'):
                (root / 'crates' / crate / 'src').mkdir(parents=True)
                (root / 'crates' / crate / 'src/rng.rs').write_text('const K: u64 = 0x9e3779b97f4a7c15;\n', encoding='utf-8')
            self.assertEqual(architecture.rng_source_violations(root), [])
            (sim / 'draw.rs').write_text('fn d(x: u64) -> u64 { x.wrapping_mul(0x9E37_79B9) ^ 0x0000_94d0_49bb_1331_11eb }\n', encoding='utf-8')
            violations = architecture.rng_source_violations(root)
            self.assertEqual([v['file'] for v in violations], ['crates/sim-a/src/draw.rs'])
            self.assertIn('2 random-mixer constants', violations[0]['rule'])
            with mock.patch.dict(architecture.MIXER_ALLOWLIST, {'crates/sim-a/src/draw.rs': (2, 'a fingerprint')}, clear=True):
                self.assertEqual(architecture.rng_source_violations(root), [])
            with mock.patch.dict(architecture.MIXER_ALLOWLIST, {'crates/sim-a/src/draw.rs': (1, 'a fingerprint')}, clear=True):
                self.assertEqual(len(architecture.rng_source_violations(root)), 1)

    def test_parallel_size_cut_offs_must_be_named_gates(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            sim = root / 'crates/sim-a/src'
            sim.mkdir(parents=True)
            (sim / 'lib.rs').write_text(
                'fn f(v: &[u8]) {\n'
                '    if aoww_types::parallel::ROWS.open(v.len()) && rayon::current_num_threads() > 1 {\n'
                '        v.par_iter().with_min_len(64).count();\n'
                '    }\n'
                '    // if v.len() >= 512 { v.par_iter() }\n'
                '}\n#[cfg(test)]\nmod t { fn g(v: &[u8]) { if v.len() >= 512 { v.par_iter(); } } }\n', encoding='utf-8')
            (sim / 'f_tests.rs').write_text('fn g(v: &[u8]) { if v.len() >= 512 { v.par_iter(); } }\n', encoding='utf-8')
            (root / 'crates/assets/src').mkdir(parents=True)
            (root / 'crates/assets/src/image.rs').write_text('fn g(h: usize) { if h >= 128 { rayon::join(|| 1, || 2); } }\n', encoding='utf-8')
            self.assertEqual(architecture.parallel_gate_violations(root), [])
            (sim / 'phase.rs').write_text('fn p(v: &[u8]) {\n    let parallel = v.len() >= 4096;\n'
                                          '    if parallel { v.par_iter().count(); }\n}\n', encoding='utf-8')
            violations = architecture.parallel_gate_violations(root)
            self.assertEqual([(v['file'], v['line']) for v in violations], [('crates/sim-a/src/phase.rs', 2)])

    def test_real_workspace_names_every_parallel_gate(self):
        root = Path(__file__).resolve().parents[1]
        self.assertEqual(architecture.parallel_gate_violations(root), [])

    def test_cross_domain_writes_count_only_production_writes_to_other_domains(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            src = root / 'crates/sim-intel/src'
            src.mkdir(parents=True)
            (src / 'lib.rs').write_text(
                'pub fn f(w: &mut World) {\n'
                '    w.intel.agencies.push(1);\n'          # own field
                '    w.pools.manpower[0] -= 5;\n'          # economy
                '    let m = &mut w.war.conflicts;\n'      # politics
                '    w.countries.trickle_carry.get_mut(0);\n'  # core
                '    let n = w.pools.fuel.len();\n'        # a read
                '    // w.pools.fuel.push(1);\n'
                '    let s = "w.pools.fuel = 1";\n'
                '}\n#[cfg(test)]\nmod lib_tests;\n#[cfg(test)]\nmod t { fn g(w: &mut World) { w.pools.fuel.clear(); } }\n',
                encoding='utf-8')
            (src / 'lib_tests.rs').write_text('fn h(w: &mut World) { w.pools.fuel.clear(); }\n', encoding='utf-8')
            self.assertEqual(architecture.cross_domain_writes(root)['sim-intel'], {'sim-economy': 1, 'sim-politics': 1, 'core': 1})
            with mock.patch.dict(architecture.CROSS_DOMAIN_WRITE_LIMITS, {'sim-intel': 3}):
                self.assertEqual(architecture.cross_domain_write_ratchet(root), [])
            with mock.patch.dict(architecture.CROSS_DOMAIN_WRITE_LIMITS, {'sim-intel': 2}):
                self.assertEqual(len(architecture.cross_domain_write_ratchet(root)), 1)
            self.assertIn('| sim-intel | 0 | 0 | 1 | 1 | - | 0 | 1 | 3 | 0 | 0 | 0 |', architecture.domain_table(root))

    def test_subfield_owners_take_their_part_of_another_domains_field(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            naval = root / 'crates/sim-naval-air/src'
            politics = root / 'crates/sim-politics/src'
            naval.mkdir(parents=True)
            politics.mkdir(parents=True)
            (naval / 'lib.rs').write_text(
                'pub fn f(w: &mut World) {\n'
                '    w.war.zones.get_mut(&1);\n'            # naval-air's part of `war`
                '    w.logistics.transit.push(t);\n'        # naval-air's part of `logistics`
                '    w.war.conflicts.clear();\n'            # politics
                '    w.logistics.unit_fuel_buffers.clear();\n'  # economy
                '}\n', encoding='utf-8')
            (politics / 'lib.rs').write_text('pub fn p(w: &mut World) { w.logistics.transit.retain(|t| t.ok); }\n',
                                             encoding='utf-8')
            table = architecture.cross_domain_writes(root)
            self.assertEqual(table['sim-naval-air'], {'sim-politics': 1, 'sim-economy': 1})
            self.assertEqual(table['sim-politics'], {'sim-naval-air': 1})

    def test_a_dotted_subfield_owner_takes_a_part_one_level_further_down(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            land = root / 'crates/sim-land/src'
            land.mkdir(parents=True)
            (land / 'lib.rs').write_text(
                'pub fn f(w: &mut World) {\n'
                '    w.war.conflicts.border_wars.push(b);\n'        # land's part of `war.conflicts`
                '    w.war\n        .conflicts\n        .border_wars\n        .get_mut(i);\n'
                '    w.war.conflicts.active_raids.clear();\n'       # still politics'
                '    let c = &mut w.war.conflicts;\n'               # the whole of `conflicts` is politics'
                '}\n', encoding='utf-8')
            table = architecture.cross_domain_writes(root)
            self.assertEqual(table['sim-land'], {'sim-politics': 2})
            heads = [head for _, _, head, _ in architecture.world_field_accesses((land / 'lib.rs').read_text(encoding='utf-8'))]
            self.assertEqual(heads, ['conflicts.border_wars', 'conflicts.border_wars', 'conflicts', 'conflicts'])

    def test_writes_are_counted_through_nested_arguments_closures_and_line_breaks(self):
        def writes(body):
            code = architecture.without_test_modules('pub fn f(w: &mut World) {\n' + body + '\n}\n')
            return [(field, head) for field, _, head, kind in architecture.world_field_accesses(code) if kind == 'write']

        # A call whose arguments hold parentheses, which the old chain regex stopped at.
        self.assertEqual(writes('if let Some(c) = w.pools.convoys.get_mut(owner.index()) {}'), [('pools', 'convoys')])
        self.assertEqual(writes('w.pools.fuel.get_mut(owner.index()).unwrap().0 = 1;'), [('pools', 'fuel')])
        self.assertEqual(writes('w.war.log.get_mut(i(a(b)))?.since = 3;'), [('war', 'log')])
        # A closure in a mutating call, with nested calls, a return type and a comparison inside.
        self.assertEqual(writes('w.war.log.retain(|r| -> bool { w.wars.at_war(r.a, r.b) && r.a < 3 });'), [('war', 'log')])
        self.assertEqual(writes('world.strategic.nuclear_strikes.retain(|s| world.controller.get(s.t as usize) != Some(&c));'),
                         [('strategic', 'nuclear_strikes')])
        # A chain split over lines.
        self.assertEqual(writes('let a = w\n    .people\n    .agency\n    .get_mut(owner.index())\n'
                                '    .and_then(Option::as_mut);'), [('people', 'agency')])
        self.assertEqual(writes('w.experience\n    .unit_mastery_daily\n    .insert(i, Daily { day: w.day, ..Default::default() });'),
                         [('experience', 'unit_mastery_daily')])
        # Parentheses in strings and char literals do not unbalance the arguments.
        self.assertEqual(writes('w.people.names.get_mut(key(")(")).unwrap().push(\'(\');'), [('people', 'names')])
        self.assertEqual(writes("w.people.names.retain(|n| n.chars().all(|c| c != ')' && c != '\\''));"), [('people', 'names')])
        # A turbofish with nested generics, and an index holding brackets.
        self.assertEqual(writes('w.war.log.drain(..).collect::<Vec<Vec<u8>>>().len();'), [('war', 'log')])
        self.assertEqual(writes('w.pools.fuel[order[i.index()]] -= 1;'), [('pools', 'fuel')])
        # Reads stay reads: a mutating call inside the arguments of a read, and the iterator `take(n)`.
        self.assertEqual(writes('let n = w.pools.fuel.get(v.iter_mut().count());'), [])
        self.assertEqual(writes('for (i, &o) in w.state_owner.iter().enumerate().take(w.st.states.len()) {}'), [])
        self.assertEqual(writes('let p = w.politics.pending.take();'), [('politics', 'pending')])
        # A group that never closes ends that chain without swallowing the writes after it.
        self.assertEqual(writes('let x = w.pools.fuel.get(a(;\nw.war.log.clear();'), [('war', 'log')])

    def test_stock_writes_missed_before_wait_in_the_backlog_and_only_fall(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            land = root / 'crates/sim-land/src'
            land.mkdir(parents=True)
            (land / 'lib.rs').write_text(
                'pub fn f(w: &mut World) {\n'
                '    if let Some(c) = w.pools.convoys.get_mut(owner.index()) { *c -= 1; }\n'
                '    w.equipment.named_inventory.divisions.retain(|_, a| !a.lots.is_empty());\n'
                '}\n', encoding='utf-8')
            with mock.patch.dict(architecture.STOCK_LEDGER_BACKLOG, {}, clear=True):
                violations = architecture.stock_ledger_violations(root)
            self.assertEqual([v['file'] for v in violations], ['crates/sim-land/src/lib.rs:2', 'crates/sim-land/src/lib.rs:3'])
            with mock.patch.dict(architecture.STOCK_LEDGER_BACKLOG, {'crates/sim-land/src/lib.rs': 2}, clear=True):
                self.assertEqual(architecture.stock_ledger_violations(root), [])
            with mock.patch.dict(architecture.STOCK_LEDGER_BACKLOG, {'crates/sim-land/src/lib.rs': 1}, clear=True):
                self.assertEqual(len(architecture.stock_ledger_violations(root)), 2)
            with mock.patch.dict(architecture.STOCK_LEDGER_BACKLOG, {'crates/sim-land/src/lib.rs': 3}, clear=True):
                violations = architecture.stock_ledger_violations(root)
            self.assertEqual([v['file'] for v in violations], ['crates/sim-land/src/lib.rs'])
            self.assertIn('lower or remove its entry', violations[0]['rule'])

    def test_stock_ledger_rejects_direct_stock_writes_outside_the_economy(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            land = root / 'crates/sim-land/src'
            economy = root / 'crates/sim-economy/src'
            land.mkdir(parents=True)
            economy.mkdir(parents=True)
            (land / 'lib.rs').write_text(
                'pub fn f(w: &mut World) {\n'
                '    w.pools.debit(Asset::Ships, 0, 1);\n'                       # ledger call
                '    *w.pools.manpower_mut(0).unwrap() = 5;\n'                   # ledger call, then assignment
                '    w.equipment.stock_row_mut(0).and_then(|r| r.get_mut(1));\n'  # ledger call
                '    w.equipment.equipment_deficits.remove(&1);\n'               # not stock
                '    w.pools.fuel[0] -= 1;\n'                                    # direct stock write
                '    w.equipment.named_inventory.stock.get_mut(0);\n'            # direct stock write
                '    let n = w.pools.fuel.len();\n'                              # a read
                '}\n#[cfg(test)]\nmod t { fn g(w: &mut World) { w.pools.fuel.clear(); } }\n', encoding='utf-8')
            (economy / 'lib.rs').write_text('pub fn e(w: &mut World) { w.pools.fuel[0] += 1; }\n', encoding='utf-8')
            self.assertEqual(architecture.cross_domain_writes(root)['sim-land'], {'sim-economy': 3})
            self.assertEqual(architecture.ledger_calls(root)['sim-land'], 3)
            violations = architecture.stock_ledger_violations(root)
            self.assertEqual([v['file'] for v in violations], ['crates/sim-land/src/lib.rs:6', 'crates/sim-land/src/lib.rs:7'])
            self.assertIn('`pools.fuel`', violations[0]['rule'])
            self.assertIn('`equipment.named_inventory`', violations[1]['rule'])

    def test_train_lots_and_deficits_go_through_the_ledger(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            land = root / 'crates/sim-land/src'
            land.mkdir(parents=True)
            (land / 'lib.rs').write_text(
                'pub fn f(w: &mut World) {\n'
                '    w.logistics.train_lots_mut(0);\n'                         # ledger call
                '    w.logistics.replace_train_lots(Vec::new());\n'            # ledger call
                '    w.equipment.set_division_deficit(1, d);\n'                # ledger call
                '    w.equipment.clear_division_deficit(1);\n'                 # ledger call
                '    w.logistics.train_inventory.get_mut(0);\n'                # direct stock write
                '    w.logistics.rail_cache.clear();\n'                        # not stock
                '}\n', encoding='utf-8')
            self.assertEqual(architecture.ledger_calls(root)['sim-land'], 4)
            self.assertEqual(architecture.cross_domain_writes(root)['sim-land'], {'sim-economy': 2})
            violations = architecture.stock_ledger_violations(root)
            self.assertEqual([v['file'] for v in violations], ['crates/sim-land/src/lib.rs:6'])
            self.assertIn('`logistics.train_inventory`', violations[0]['rule'])

    def test_ledger_methods_match_the_ledger_files(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            path = root / architecture.LEDGER_FILES[0]
            path.parent.mkdir(parents=True)
            path.write_text('impl P {\n    pub fn credit(&mut self) {}\n    pub fn sneak(&mut self) {}\n}\n', encoding='utf-8')
            with mock.patch.object(architecture, 'LEDGER_METHODS', frozenset(('credit', 'debit'))):
                rules = [v['rule'] for v in architecture.stock_ledger_violations(root)]
            self.assertEqual(len(rules), 2)
            self.assertIn('`debit` is listed but not defined', rules[0])
            self.assertIn('`sneak` is not in LEDGER_METHODS', rules[1])

    def test_owner_methods_are_counted_apart_from_writes(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            economy = root / 'crates/sim-economy/src'
            politics = root / 'crates/sim-politics/src'
            economy.mkdir(parents=True)
            politics.mkdir(parents=True)
            (economy / 'lib.rs').write_text(
                'pub fn f(w: &mut World) {\n'
                '    w.diplomacy.set_embargo(0, 1, true);\n'                  # owner method
                '    w.war.add_war_contribution(0, 1, 2.0);\n'                # owner method
                '    w.diplomacy.embargoes.clear();\n'                        # direct write
                '    w.equipment.set_embargo(0, 1, true);\n'                  # not an owner method of equipment
                '}\n#[cfg(test)]\nmod t { fn g(w: &mut World) { w.war.add_war_contribution(0, 1, 1.0); } }\n',
                encoding='utf-8')
            (politics / 'lib.rs').write_text('pub fn p(w: &mut World) { w.diplomacy.set_embargo(0, 1, true); }\n',
                                             encoding='utf-8')
            self.assertEqual(architecture.cross_domain_writes(root)['sim-economy'], {'sim-politics': 1})
            calls = architecture.owner_method_calls(root)
            self.assertEqual((calls['sim-economy'], calls['sim-politics']), (2, 0))
            self.assertIn('| sim-economy | 0 | 0 | - | 1 | 0 | 0 | 0 | 1 | - | 2 | 0 |', architecture.domain_table(root))

    def test_a_subfields_owner_methods_are_counted_apart_from_writes(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            naval = root / 'crates/sim-naval-air/src'
            politics = root / 'crates/sim-politics/src'
            naval.mkdir(parents=True)
            politics.mkdir(parents=True)
            (naval / 'lib.rs').write_text(
                'pub fn f(w: &mut World) {\n'
                '    w.strategic.special_projects.wreck_facilities_at(3);\n'    # politics' owner method
                '    w.strategic.special_projects.sp_facilities.clear();\n'     # politics' part of `strategic`
                '    w.strategic.wreck_facilities_at(3);\n'                     # not an owner method of `strategic`
                '    w.strategic.nuclear_strikes.clear();\n'                    # naval-air's own
                '}\n', encoding='utf-8')
            (politics / 'lib.rs').write_text('pub fn p(w: &mut World) { w.strategic.special_projects.sp_support.clear(); }\n',
                                             encoding='utf-8')
            table = architecture.cross_domain_writes(root)
            self.assertEqual(table['sim-naval-air'], {'sim-politics': 1})
            self.assertEqual(table['sim-politics'], {})
            self.assertEqual(architecture.owner_method_calls(root)['sim-naval-air'], 1)

    def test_owner_methods_match_the_owner_methods_file(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            path = root / architecture.OWNER_METHODS_FILES[0]
            path.parent.mkdir(parents=True)
            path.write_text('impl D {\n    pub fn set_embargo(&mut self) {}\n    pub fn sneak(&mut self) {}\n}\n',
                            encoding='utf-8')
            other = root / architecture.OWNER_METHODS_FILES[1]
            other.parent.mkdir(parents=True)
            other.write_text('impl E {\n    pub fn spend(&mut self) {}\n    pub fn hide(&mut self) {}\n}\n', encoding='utf-8')
            with mock.patch.dict(architecture.OWNER_METHODS,
                                 {'diplomacy': ('set_embargo', 'open_market_access'), 'experience': ('spend',)},
                                 clear=True):
                violations = architecture.owner_method_violations(root)
            rules = [v['rule'] for v in violations]
            self.assertEqual(len(rules), 3)
            self.assertIn('`open_market_access` is listed but not defined', rules[0])
            self.assertIn('`hide` is not in OWNER_METHODS', rules[1])
            self.assertEqual(violations[1]['file'], architecture.OWNER_METHODS_FILES[1])
            self.assertIn('`sneak` is not in OWNER_METHODS', rules[2])

    def test_a_trait_declares_the_owner_methods_of_a_type_from_another_crate(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            path = root / architecture.OWNER_METHODS_FILES[-1]
            path.parent.mkdir(parents=True)
            path.write_text(
                'pub trait DivisionOwnerMethods {\n    fn take_division(&mut self, id: u32) -> Option<D>;\n'
                '    fn sneak(&mut self, pick: impl FnMut(&D) -> bool) {}\n}\n'
                'impl DivisionOwnerMethods for Vec<D> {\n    fn take_division(&mut self, id: u32) -> Option<D> { None }\n}\n'
                'fn helper() {}\n', encoding='utf-8')
            land = root / 'crates/sim-ai/src'
            land.mkdir(parents=True)
            (land / 'lib.rs').write_text(
                'pub fn f(w: &mut World) {\n'
                '    w.divisions.take_division(3);\n'            # owner method
                '    w.divisions.push(d);\n'                     # direct write
                '}\n', encoding='utf-8')
            with mock.patch.dict(architecture.OWNER_METHODS, {'divisions': ('take_division',)}, clear=True):
                rules = [v['rule'] for v in architecture.owner_method_violations(root)]
                self.assertEqual(architecture.cross_domain_writes(root)['sim-ai'], {'sim-land': 1})
                self.assertEqual(architecture.owner_method_calls(root)['sim-ai'], 1)
            self.assertEqual(len(rules), 1)
            self.assertIn('`sneak` is not in OWNER_METHODS', rules[0])

    def test_host_traits_count_their_methods_and_cap_growth(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            src = root / 'crates/sim-land/src'
            src.mkdir(parents=True)
            (src / 'lib.rs').write_text(
                'pub trait LandHost {\n    fn a(&self, w: &World);\n    fn b(&self, f: fn(&World) -> u8) -> u8 { 0 }\n}\n'
                'pub trait Other { fn c(&self); }\n', encoding='utf-8')
            self.assertEqual(architecture.host_method_counts(root), {'sim-land': {'LandHost': 2}})
            with mock.patch.dict(architecture.HOST_METHOD_LIMITS, {'sim-land': 2}):
                self.assertEqual(architecture.host_method_ratchet(root), [])
            with mock.patch.dict(architecture.HOST_METHOD_LIMITS, {'sim-land': 1}):
                self.assertEqual(len(architecture.host_method_ratchet(root)), 1)

    def test_every_world_field_needs_an_owning_domain(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / architecture.WORLD_STATE_FILE
            path.parent.mkdir(parents=True)
            path.write_text('pub struct World {\n    pub intel: u8,\n    pub(crate) new_thing: u8,\n}\n', encoding='utf-8')
            violations = architecture.world_field_owner_violations(Path(temp))
            self.assertEqual(len(violations), 1)
            self.assertIn('new_thing', violations[0]['rule'])

    def test_real_workspace_passes_world_split_ratchets(self):
        root = Path(__file__).resolve().parents[1]
        self.assertEqual(architecture.world_field_owner_violations(root), [])
        self.assertEqual(architecture.cross_domain_write_ratchet(root), [])
        self.assertEqual(architecture.stock_ledger_violations(root), [])
        self.assertEqual(architecture.owner_method_violations(root), [])
        self.assertEqual(architecture.host_method_ratchet(root), [])

    def test_real_workspace_draws_only_through_the_shared_rng(self):
        root = Path(__file__).resolve().parents[1]
        self.assertEqual(architecture.rng_source_violations(root), [])

    def test_real_workspace_passes_sim_crate_ratchets(self):
        root = Path(__file__).resolve().parents[1]
        self.assertEqual(architecture.sim_crate_ratchets(root), [])

    def test_real_workspace_passes_phase_zero_ratchets(self):
        root = Path(__file__).resolve().parents[1]
        self.assertEqual(architecture.core_wildcard_import_ratchet(root), [])
        self.assertEqual(architecture.impl_world_method_ratchet(root), [])
        self.assertEqual(architecture.sim_query_view_ratchet(root), [])
        self.assertEqual(architecture.raw_country_param_ratchet(root), [])


if __name__ == '__main__':
    unittest.main()
