#!/usr/bin/env python3
"""Print per-phase median deltas between two mob_tick_bench JSON reports.

Usage: python3 tools/mob_tick_compare.py BASE.json BRANCH.json
Positive % means the branch is slower. Reports come from the
`mob_tick_bench` example (see docs/benchmark.md).
"""

import json
import sys


def main():
    if len(sys.argv) != 3:
        print(__doc__.strip(), file=sys.stderr)
        return 2
    phases = []
    for path in sys.argv[1:]:
        with open(path, encoding="utf-8") as f:
            report = json.load(f)
        if report.get("deterministic") is False:
            print(f"{path}: benchmark repeats diverged", file=sys.stderr)
            return 2
        phases.append(report["phases"])
    base, branch = phases
    print(f"{'phase':<28} {'base ns/tick':>14} {'branch ns/tick':>14} {'delta':>9}")
    for name in sorted(set(base) | set(branch), key=lambda n: -(branch.get(n, {}).get("median_ns_per_tick", 0.0))):
        b = base.get(name, {}).get("median_ns_per_tick")
        c = branch.get(name, {}).get("median_ns_per_tick")
        if b is None or c is None:
            print(f"{name:<28} {b if b is not None else '-':>14} {c if c is not None else '-':>14} {'-':>9}")
            continue
        if b == 0:
            delta = "new" if c else "+0.00%"
        else:
            delta = f"{(c - b) / b * 100.0:+.2f}%"
        print(f"{name:<28} {b:>14,.0f} {c:>14,.0f} {delta:>9}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
