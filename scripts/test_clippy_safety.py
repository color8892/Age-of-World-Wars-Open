import json
import unittest

import clippy_safety as c


def message(target, code):
    return json.dumps({"reason": "compiler-message", "target": {"name": target},
                       "message": {"code": {"code": code}}})


class CountTests(unittest.TestCase):
    def test_counts_only_tracked_lints_per_target(self):
        lines = [message("a", "clippy::unwrap_used"), message("a", "clippy::unwrap_used"),
                 message("a", "clippy::needless_range_loop"), message("b", "clippy::panic"),
                 "not json", json.dumps({"reason": "compiler-artifact"})]
        self.assertEqual(c.count_messages(lines), {"a:unwrap_used": 2, "b:panic": 1})

    def test_regressions_ignore_improvements(self):
        self.assertEqual(c.regressions({"a:panic": 3, "b:panic": 1}, {"a:panic": 2, "b:panic": 5}),
                         {"a:panic": (2, 3)})
        self.assertEqual(c.regressions({"new:panic": 1}, {}), {"new:panic": (0, 1)})


if __name__ == "__main__":
    unittest.main()
