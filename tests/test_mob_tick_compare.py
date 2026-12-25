import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


class MobTickCompareTests(unittest.TestCase):
    def test_comparison_rejects_reports_with_divergent_repeats(self):
        script = Path(__file__).resolve().parents[1] / "tools" / "mob_tick_compare.py"
        with tempfile.TemporaryDirectory() as directory:
            reports = [Path(directory) / "base.json", Path(directory) / "branch.json"]
            command = [sys.executable, "-X", "utf8", "-B", str(script), *map(str, reports)]
            for flags, invalid in (((False, True), 0), ((True, False), 1),
                                   ((True, True), None), ((None, None), None)):
                with self.subTest(deterministic=flags):
                    for path, deterministic, median in zip(reports, flags, (100, 75)):
                        report = {"phases": {"total": {"median_ns_per_tick": median}}}
                        if deterministic is not None:
                            report["deterministic"] = deterministic
                        path.write_text(json.dumps(report), encoding="utf-8")
                    result = subprocess.run(command, capture_output=True, encoding="utf-8", timeout=15)
                    if invalid is None:
                        self.assertEqual(result.returncode, 0, result.stderr)
                        self.assertIn("-25.00%", result.stdout)
                    else:
                        self.assertEqual(result.returncode, 2, result.stdout + result.stderr)
                        self.assertEqual(result.stdout, "")
                        self.assertIn(str(reports[invalid]), result.stderr)
                        self.assertIn("repeats diverged", result.stderr)

    def test_zero_baseline_distinguishes_new_cost_from_unchanged(self):
        script = Path(__file__).resolve().parents[1] / "tools" / "mob_tick_compare.py"
        with tempfile.TemporaryDirectory() as directory:
            reports = [Path(directory) / "base.json", Path(directory) / "branch.json"]
            for path, median in zip(reports, (0, 75)):
                report = {"phases": {"idle": {"median_ns_per_tick": 0},
                                     "active": {"median_ns_per_tick": median}}}
                path.write_text(json.dumps(report), encoding="utf-8")
            result = subprocess.run([sys.executable, str(script), *reports],
                                    capture_output=True, encoding="utf-8", timeout=15)
            self.assertEqual(result.returncode, 0, result.stderr)
            rows = [line.split() for line in result.stdout.splitlines()[1:]]
            self.assertEqual(rows, [["active", "0", "75", "new"], ["idle", "0", "0", "+0.00%"]])
