import json
import unittest

import geiger_report as g


def entry(name, version, source, unsafe):
    zero = {"safe": 0, "unsafe_": 0}
    part = {k: dict(zero) for k in ("functions", "exprs", "item_impls", "item_traits", "methods")}
    used = {k: dict(v) for k, v in part.items()}
    used["exprs"]["unsafe_"] = unsafe
    return {"package": {"id": {"name": name, "version": version, "source": source}},
            "unsafety": {"used": used, "unused": part, "forbids_unsafe": False}}


class ReportTests(unittest.TestCase):
    def test_parse_skips_workspace_paths_and_keeps_registry_counts(self):
        report = {"packages": [entry("aoww", "0.1.0", {"Path": "file:///x"}, 9), entry("memchr", "2.8.3", {"Registry": {}}, 7),
                               entry("serde", "1", {"Registry": {}}, 0)]}
        text = "Scanning...\n" + json.dumps(report) + "\n"
        self.assertEqual(g.parse_report(text), {"memchr 2.8.3": 7, "serde 1": 0})

    def test_regressions_flag_new_and_higher_counts_only(self):
        self.assertEqual(g.regressions({"a 1": 3, "b 1": 1, "c 1": 0, "d 1": 5}, {"a 1": 3, "b 1": 2, "d 1": 4}), {"d 1": (4, 5)})
        self.assertEqual(g.regressions({"new 1": 2}, {}), {"new 1": (0, 2)})

    def test_keyword_scan_ignores_comments_and_strings(self):
        self.assertFalse(g.has_unsafe_keyword('// unsafe\nlet s = "unsafe path"; /* unsafe */ let c = \'u\';'))
        self.assertFalse(g.has_unsafe_keyword('let s = r#"unsafe "x" unsafe"#;'))
        self.assertTrue(g.has_unsafe_keyword("fn f() { unsafe { g() } }"))
        self.assertTrue(g.has_unsafe_keyword('let s = "a"; unsafe impl Send for T {}'))

    def test_workspace_has_no_unsafe(self):
        self.assertEqual(g.workspace_findings(g.ROOT), [])


if __name__ == "__main__":
    unittest.main()
