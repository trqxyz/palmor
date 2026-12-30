#!/usr/bin/env python3
"""Stage 4: measure builds of examples/page the way bench/baseline.py measures Blitz.

usage: variants.py label=binary [label=binary ...]
Each result is stored under its label in bench/results/optimisation.json.
"""
import json, pathlib, sys, tempfile, time
from baseline import PAGES, frame_times, measure
from harness import Compositor, ROOT, machine, pct, run_app, summary, wait_quiet, write_json

OUT = ROOT / "bench/results/optimisation.json"


def large(comp, binary, tmp):
    """A table of 10,000 rows made by a script, and a paragraph with 8,000 links"""
    out = {}
    frames = pathlib.Path(tmp) / "large"
    for page, clicks in (("table", 25), ("inline", 0)):
        cmd = [str(binary), str(PAGES / f"{page}.html")]
        starts = [run_app(comp, cmd).get("first_frame_ms") for _ in range(5)]
        r = run_app(comp, cmd, idle=2, click=(400, 30), clicks=clicks)
        frames.write_text("")
        run_app(comp, cmd, scroll=1500, env={"BENCH_FRAMES": str(frames)})
        out[page] = dict(first_frame_ms=starts, memory_kb=r["memory_kb"], click_ms=r.get("click_ms", []),
                         frame_ms=frame_times(frames))
    return out


def large_row(name, r):
    clicks = summary(r["click_ms"])
    return (f"  {name:6} start {summary(r['first_frame_ms'])['median']:6.1f} ms  PSS {r['memory_kb']['pss'] / 1024:5.1f} MB"
            f"  scroll p50/p95 {pct(r['frame_ms'], 50):5.2f}/{pct(r['frame_ms'], 95):5.2f} ms"
            + (f"  click p50/p95 {clicks['median']:5.1f}/{clicks['p95']:5.1f} ms" if clicks else ""))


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
            busy = wait_quiet()
            r = data["variants"][label] = measure(comp, pathlib.Path(js), tmp)
            if "error" not in r and "no-js" not in label:
                r["large"] = large(comp, path, tmp)
            r["busy_before_pct"] = busy
            r["measured"] = time.strftime("%Y-%m-%d %H:%M")
            write_json(OUT, data)
            print(f"{label:28} {row(r)}", flush=True)
            for name, page in r.get("large", {}).items():
                print(large_row(name, page), flush=True)


if __name__ == "__main__":
    main()
