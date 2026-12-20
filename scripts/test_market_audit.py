import contextlib
import io
from pathlib import Path
import tempfile
import unittest

import market_audit


def sample() -> list[str]:
    return [
        "irrelevant data load output",
        "MARKET_DEAL,3,1,steel,0,1,true,false,8,5",
        "MARKET_LINE,3,1,steel,22,0,6,3,700,2100,9",
        "MARKET_ACCOUNT,3,0,steel,10,0,0,0,0,0,0,0,5,0,0,None",
        "MARKET_ACCOUNT,3,1,steel,0,1,0,9,-2,0,8,5,0,3,3,Some(Shipment)",
        "WORLD_MARKET,3,steel,10,8,5,5,3,0,3",
        *(f"WORLD_MARKET,3,{r},0,0,0,0,0,0,0" for r in market_audit.RESOURCES if r != "steel"),
    ]


class AuditTests(unittest.TestCase):
    def test_partial_receipts_keep_global_gap_and_domestic_shortage_separate(self):
        rows = market_audit.audit(reversed(sample()), {3})
        self.assertEqual(len(rows), 7)
        steel = next(r for r in rows if r.resource == "steel")
        self.assertEqual((steel.shortage, steel.physical_gap, steel.undelivered, steel.sea_imports), (3, 0, 3, 5))
        self.assertEqual(steel.reasons, {"Shipment": 1})

    def test_unbalanced_or_unexplained_records_fail_even_if_world_total_is_unchanged(self):
        for i, old, new in [
            (1, "8,5", "8,4"), (1, "true", "false"), (1, "8,5", "4,5"),
            (2, "2100,9", "2100,8"), (4, "-2", "-1"), (4, "Some(Shipment)", "None"),
            (3, ",5,0,0,None", ",4,0,0,None"), (5, "3,0,3", "3,3,3"),
        ]:
            with self.subTest(index=i, before=old, after=new):
                lines = sample()
                self.assertIn(old, lines[i])
                lines[i] = lines[i].replace(old, new)
                with self.assertRaises(ValueError):
                    market_audit.audit(lines)

    def test_incomplete_traces_and_interleaved_runs_are_rejected(self):
        data = sample()
        for rows in ([], data[:-1], data * 2, data + ["MARKET_ERROR,3,1,steel,missing receipt 0"],
                     data[1:3] + data[4:], data + ["MARKET_DEAL,3,1,steel,0"]):
            with self.assertRaises(ValueError):
                market_audit.audit(rows)
        with self.assertRaisesRegex(ValueError, "expected days"):
            market_audit.audit(data, {1, 3})

    def test_compare_ignores_run_metadata_and_checks_each_detail_in_order(self):
        left = sample()
        right = ["loading another run", "checkpoint threads=8"] + left[1:]
        self.assertEqual(market_audit.audit(market_audit.matching_rows(left, right), {3}), market_audit.audit(left))
        changed = list(right)
        # The same totals may hide a different manual contract.
        changed[2] = changed[2].replace(",false,", ",true,")
        self.assertEqual(market_audit.audit(left), market_audit.audit(changed))
        for other, row in [(changed, 1), (right[:-1], 11), (right + [left[-1]], 12), (list(reversed(right)), 1)]:
            with self.subTest(row=row), self.assertRaisesRegex(ValueError, f"market row {row} "):
                market_audit.audit(market_audit.matching_rows(left, other))

    def test_compare_cli_checks_expected_days_and_fails_closed_on_shared_bad_totals(self):
        with tempfile.TemporaryDirectory() as tmp:
            first, second = Path(tmp) / "one.log", Path(tmp) / "eight.log"
            args = [str(first), "--compare", str(second), "--days", "3", "--json"]
            for records, code in [(sample(), 0), (sample()[:-1], 1)]:
                first.write_text("\n".join(records), encoding="utf-8")
                second.write_text("\r\n".join(records), encoding="utf-8-sig", newline="")
                with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
                    self.assertEqual(market_audit.main(args), code)
                    self.assertEqual(market_audit.main([*args, "--days", "1,3"]), 1)
