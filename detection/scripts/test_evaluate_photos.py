import unittest

from evaluate_photos import proportion, summarize


def prediction(iou, **fields):
    return dict(dict(iou=iou, invalid_geometry=False, wrong=False, retried=False, wrong_recovery=False,
                     recovered=False, exact=False, corner_error=0.1), **fields)


def frame(*regions):
    return dict(regions=regions, ms=10, reference_exact=True)


class MetricsTest(unittest.TestCase):
    def test_duplicates_and_misses(self):
        rows = [frame(prediction(0.5, exact=True), prediction(0.8)),
                frame(prediction(0.49, invalid_geometry=True)), frame()]
        stats = summarize(rows)
        self.assertEqual(stats["invalid_geometry"], 1)
        self.assertEqual(stats["reference_exact_without_match"], 2)
        self.assertEqual(stats["reference_exact_failed_on_match"], 1)
        self.assertEqual(stats["precision"], proportion(1, 3))
        self.assertEqual(stats["recall"], proportion(1, 3))
        self.assertEqual(stats["combined_exact"], proportion(0, 3))

    def test_recovery_at_iou_boundary(self):
        stats = summarize([frame(prediction(0.5, retried=True, recovered=True)),
                           frame(prediction(0.9, retried=True, wrong_recovery=True))])
        self.assertEqual(stats["recovery_calls"], 2)
        self.assertEqual(stats["wrong_recovery"], 1)
        self.assertEqual(stats["additional_exact"], 1)
        self.assertEqual(stats["exact_on_matching_region"], proportion(0, 2))
        self.assertEqual(stats["combined_exact"], proportion(1, 2))

    def test_recovery_denominator_excludes_background_and_duplicate_crops(self):
        stats = summarize([frame(prediction(0.9, retried=True, recovered=True),
                                 prediction(0.8, retried=True)),
                           frame(prediction(0.1, retried=True)),
                           frame(prediction(0.7, exact=True))])
        self.assertEqual(stats["recovery_calls"], 3)
        self.assertEqual(stats["recovery_calls_without_match"], 2)
        self.assertEqual(stats["recovery_on_matched_crops"], proportion(1, 1))

    def test_rejected_duplicates_and_invalid_contours_keep_distinct_denominators(self):
        rows = [dict(frame(prediction(0.7)), rejected_iou=[0.6, 0.1]),
                dict(frame(), rejected_iou=[0.8]), frame(prediction(0.1, invalid_geometry=True))]
        stats = summarize(rows)
        self.assertEqual(stats["rejected_by_edges"], 3)
        self.assertEqual(stats["precision_before_edges"], proportion(2, 5))
        self.assertEqual(stats["recall_before_edges"], proportion(2, 3))
        self.assertEqual(stats["precision"], proportion(1, 2))
        self.assertEqual(stats["precision_valid_only"], proportion(1, 1))
        self.assertEqual(stats["recall_valid_only"], proportion(1, 3))

    def test_no_detections(self):
        stats = summarize([frame()])
        self.assertIsNone(stats["precision"])
        self.assertIsNone(stats["mean_corner_error"])
        self.assertAlmostEqual(stats["recall"]["wilson95"][1], 0.79345, places=5)


if __name__ == "__main__":
    unittest.main()
