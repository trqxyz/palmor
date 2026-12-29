#!/usr/bin/env python3
"""Reduce wptreport.json to one line per test, or compare two such files.

    wpt_summary.py wptreport.json out.json
    wpt_summary.py --diff before.json after.json
"""
import json, sys


def load(path):
    with open(path) as f:
        return json.load(f)


if sys.argv[1] == "--diff":
    before, after = load(sys.argv[2])["tests"], load(sys.argv[3])["tests"]
    worse = [t for t in before if t in after and after[t][0] < before[t][0]]
    better = [t for t in before if t in after and after[t][0] > before[t][0]]
    for name, tests in (("worse", worse), ("better", better)):
        print(f"{name}: {len(tests)}")
        for t in tests[:40]:
            print("  ", t, before[t], "->", after[t])
    sys.exit(1 if worse else 0)

tests = {}
for r in load(sys.argv[1])["results"]:
    subs = r.get("subtests") or []
    ok = sum(s["status"] == "PASS" for s in subs)
    if subs:
        tests[r["test"]] = [ok, len(subs)]
    else:
        tests[r["test"]] = [int(r["status"] in ("PASS", "OK")), 1]
out = {
    "passed": sum(a == b for a, b in tests.values()),
    "total": len(tests),
    "subtests_passed": sum(a for a, _ in tests.values()),
    "subtests": sum(b for _, b in tests.values()),
    "tests": dict(sorted(tests.items())),
}
with open(sys.argv[2], "w") as f:
    json.dump(out, f, separators=(",", ":"))
print({k: v for k, v in out.items() if k != "tests"})
