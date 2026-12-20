import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import batch_report
import validation_manifest as manifest


class BatchReportTests(unittest.TestCase):
    def test_overlap_and_failure_keep_evidence(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            data = dict(package="core", target="lib", version="1", base_revision="test", features=[],
                        profile="iterate", data_mode="synthetic", selected_names=["one", "two"],
                        per_filter={"o": {"ignored": ["other"]}}, processes=[{"duration_seconds": 2}])
            for batch, state in enumerate(["PASS", "PASS", "FAIL"]):
                manifest.write_json(root / str(batch) / "selection.json", dict(data, state=state))
            report = batch_report.merge([root, root / "0"])
            self.assertEqual(report["state"], "FAIL")
            self.assertEqual(report["unique_passed"], 2)
            self.assertEqual(len(report["batches"]), 3)
            self.assertIn("other", report["batches"][0]["ignored"])
            self.assertEqual(report["batches"][0]["seconds"], 2)

    def test_windows_sharing_violation_retries_and_preserves_old_on_failure(self):
        with tempfile.TemporaryDirectory() as directory, patch.object(manifest.time, "sleep"):
            path = Path(directory) / "result.json"
            locked = PermissionError("locked")
            locked.winerror = 32
            replace = manifest.os.replace
            attempts = []

            def transient(src, dst):
                attempts.append(src)
                if len(attempts) == 1:
                    raise locked
                replace(src, dst)

            with patch.object(manifest.os, "replace", transient):
                manifest.write_json(path, 1)
            self.assertEqual(len(attempts), 2)
            for error, count in [(locked, 5), (PermissionError("denied"), 1)]:
                with patch.object(manifest.os, "replace", side_effect=error) as publish:
                    with self.assertRaises(PermissionError):
                        manifest.write_json(path, 2)
                    self.assertEqual(publish.call_count, count)
                self.assertEqual(json.loads(path.read_text()), 1)
                self.assertEqual(list(path.parent.iterdir()), [path])
