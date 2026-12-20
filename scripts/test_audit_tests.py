import json
from pathlib import Path
import tempfile
import unittest

from audit_tests import included_sources, inline_inventory


class SourceAuditTests(unittest.TestCase):
    def test_inventory_counts_only_production_files_and_sorts_ties(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp).resolve()
            paths = [root / name for name in ("src/z.rs", "crates/core/src/a.rs", "src/b.rs", "target/generated.rs", "src/external_tests.rs")]
            for path in paths:
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text("    #[test]\n// #[test]\n", encoding="utf-8")
            paths[0].write_text("#[test]\n    #[test]\n", encoding="utf-8")
            self.assertEqual(inline_inventory(root, set(paths[:-1])),
                             [(2, "src/z.rs"), (1, "crates/core/src/a.rs"), (1, "src/b.rs")])

    def test_fresh_dependency_rules_exclude_stale_builds(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp).resolve()
            (root / "core-old.d").write_text("src/orphan.rs:\n", encoding="utf-8")
            (root / "core-now.d").write_text(
                "target: src/lib.rs\nsrc/lib.rs:\nsrc/sub/../synthetic\\ test.rs:\n# env-dep:KEY=fake.rs:\n",
                encoding="utf-8")
            event = {"reason": "compiler-artifact", "fresh": True,
                     "target": {"name": "core", "kind": ["lib"], "src_path": str(root / "src/lib.rs")},
                     "filenames": [str(root / "libcore-now.rmeta")]}
            messages = json.dumps(event) + '\n{"reason":"build-finished","success":true}'
            self.assertEqual(included_sources(root, messages), {root / "src/lib.rs", root / "src/synthetic test.rs"})
            with self.assertRaises(ValueError):
                included_sources(root, json.dumps(event))

    def test_missing_evidence_fails(self):
        with self.assertRaises(ValueError):
            included_sources(Path.cwd(), '{"reason":"build-finished","success":true}')
