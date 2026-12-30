#!/usr/bin/env python3
"""Stage 4: measure builds of examples/page the way bench/baseline.py measures Blitz.

usage: variants.py label=binary [label=binary ...]
Each result is stored under its label in bench/results/optimisation.json.
"""
import json, pathlib, sys, tempfile, time
from baseline import measure
from harness import Compositor, ROOT, machine, pct, summary, write_json

OUT = ROOT / "bench/results/optimisation.json"


def row(r):
    if "error" in r:
        return r["error"]
    mem = lambda page: r[page]["memory_kb"]["pss"] / 1024
    clicks = summary(r["counter"].get("click_ms", []))
    return (f"file {r['binary_bytes'] / 1e6:5.1f} MB  start {summary(r['first_frame_ms'])['median']:5.1f} ms"
            f"  PSS empty/counter/long {mem('empty'):5.1f}/{mem('counter'):5.1f}/{mem('long'):5.1f} MB"
            f"  scroll p50/p95 {pct(r['long']['frame_ms'], 50) or 0:5.2f}/{pct(r['long']['frame_ms'], 95) or 0:5.2f} ms"
            f"  anim p50/p95 {pct(r['anim500']['frame_ms'], 50) or 0:5.2f}/{pct(r['anim500']['frame_ms'], 95) or 0:5.2f} ms"
            f"  click p95 {clicks['p95'] if clicks else 0:5.2f} ms  idle {r['counter']['idle_cpu_pct']:.1f}%")


def main():
    data = json.loads(OUT.read_text()) if OUT.exists() else {"variants": {}}
    data["machine"] = machine()
    with tempfile.TemporaryDirectory() as tmp, Compositor() as comp:
        for arg in sys.argv[1:]:
            label, binary = arg.split("=", 1)
            path = pathlib.Path(binary).resolve()
            js = tmp + "/" + label + ("-js" if "no-js" not in label else "")
            pathlib.Path(js).symlink_to(path)  # measure() clicks when the name ends in -js
            r = data["variants"][label] = measure(comp, pathlib.Path(js), tmp)
            r["measured"] = time.strftime("%Y-%m-%d %H:%M")
            write_json(OUT, data)
            print(f"{label:28} {row(r)}", flush=True)


if __name__ == "__main__":
    main()
