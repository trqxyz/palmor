#!/usr/bin/env python3
"""Compare JS engines on identical tasks. Writes bench/results/js-engines.json"""
import json, subprocess, sys
from harness import ROOT, machine, write_json
import statistics

BIN = ROOT / "target/bench-bin"
TASKS = ROOT / "bench/js-engines/tasks"
JOBS = [("compute.js", 5, ["loop", "sort", "json", "string", "map", "host"]),
        ("ui-preact.js", 9, ["create", "update", "clear"]),
        ("ui-react.js", 9, ["create", "update", "clear"])]
RUNS = 5

engines = sys.argv[1:] or ["boa", "quickjs", "v8"]
out = dict(machine=machine(), runs=RUNS, engines={})
for name in engines:
    exe = BIN / f"js-{name}"
    rec = out["engines"][name] = dict(binary_bytes=exe.stat().st_size, tasks={})
    for task, iters, fns in JOBS:
        raw = [json.loads(subprocess.run([exe, TASKS / task, str(iters), *fns], check=True,
                                         capture_output=True, text=True, timeout=100).stdout) for _ in range(RUNS)]
        med = lambda get: statistics.median(get(r) for r in raw)
        rec["tasks"][task] = dict(
            start_ms=med(lambda r: r["start_ms"]), load_ms=med(lambda r: r["load_ms"]),
            context_kb=med(lambda r: r["context_kb"]), end_kb=med(lambda r: r["end_kb"]),
            fns={f: dict(ms=med(lambda r: r["fns"][f]["ms"]), result=raw[0]["fns"][f]["result"]) for f in fns})
write_json(ROOT / "bench/results/js-engines.json", out)

rows = [("binary MB", lambda e: e["binary_bytes"] / 1e6)]
for task, _, fns in JOBS:
    for key in ("start_ms", "load_ms", "context_kb", "end_kb"):
        rows.append((f"{task} {key}", lambda e, t=task, k=key: e["tasks"][t][k]))
    for f in fns:
        rows.append((f"{task} {f} ms", lambda e, t=task, f=f: e["tasks"][t]["fns"][f]["ms"]))
        results = {e["tasks"][task]["fns"][f]["result"] for e in out["engines"].values()}
        assert len(results) == 1, f"engines disagree on {task}:{f}: {results}"
print(f"{'':32}" + "".join(f"{n:>12}" for n in engines))
for label, get in rows:
    print(f"{label:32}" + "".join(f"{get(out['engines'][n]):12.2f}" for n in engines))
