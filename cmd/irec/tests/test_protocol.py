import unittest

from tools.recovery_protocol import classify, summarize


def control(index, outputs, *, expected="00ff", status="OK"):
    stages = {s: dict(hex=v, result=classify(v, expected)) for s, v in zip("ABC", outputs, strict=True)}
    return dict(part_id=str(index), defect="scratch", expected_hex=expected,
                status=status, mask_status="OK", **stages)


class ProtocolTest(unittest.TestCase):
    def test_grid_contribution_excludes_technical_losses(self):
        rows = [control(0, [None, None, "00ff"]), control(1, [None, "00ff", None]),
                control(2, [None, "00ff", None], status="UNAVAILABLE")]
        result = summarize(rows)
        self.assertEqual(result["main"], 3)
        self.assertEqual(result["technical_failures"], 1)
        self.assertEqual(result["grid_delta"], -1)
        self.assertEqual((result["gained"], result["lost"]), (1, 1))
        self.assertFalse(result["complete_series"])

    def test_wrong_bytes_and_negative_read(self):
        rows = [control(1, [None, "ff", None]),
                control(2, [None, None, "00ff"], expected=None)]
        result = summarize(rows)
        self.assertEqual(result["mismatched_samples"], 2)
        self.assertEqual(result["negative_reads"], 1)
        self.assertEqual(result["exact"]["C"], 0)

    def test_duplicate_parts_are_not_independent(self):
        rows = [control(i, [None] * 3) for i in range(100)]
        rows += [control(i, [None] * 3, expected=None) for i in range(20)]
        self.assertTrue(summarize(rows)["complete_series"])
        rows[1]["part_id"] = rows[0]["part_id"]
        self.assertFalse(summarize(rows)["complete_series"])
