#!/usr/bin/env python3
"""Stage 1: unmodified Blitz, every backend that builds. Writes bench/results/baseline.json.

Build the binaries first: bench/apps/blitz/build.sh vello-cpu-softbuffer vello-cpu-softbuffer,js ...
"""
import pathlib, sys, tempfile
from harness import Compositor, ROOT, machine, pct, run_app, summary, write_json

BIN = ROOT / "target/bench-bin"
PAGES = ROOT / "bench/pages"
STARTS = 7
IDLE = 4  # seconds; memory is read at the end, CPU is measured over the second half


def frame_times(path):
    """Milliseconds of work per redraw: style, layout, paint and present"""
    path = pathlib.Path(path)
    values = [int(x) / 1000 for x in path.read_text().split()] if path.exists() else []
    return values[5:]  # the first frames warm caches


def measure(comp, binary, tmp):
    js = binary.name.endswith("-js")
    out = {"binary_bytes": binary.stat().st_size}
    starts = [run_app(comp, [binary, PAGES / "counter.html"]) for _ in range(STARTS)]
    if any("error" in s for s in starts):
        return out | {"error": "no first frame"}
    # The very first start is cold for the font and shader caches: keep it apart
    out["first_frame_cold_ms"] = starts[0]["first_frame_ms"]
    out["first_frame_ms"] = [s["first_frame_ms"] for s in starts[1:]]
    out["empty"] = run_app(comp, [binary, PAGES / "empty.html"], idle=IDLE)
    out["counter"] = run_app(comp, [binary, PAGES / "counter.html"], idle=IDLE,
                             click=(400, 340), clicks=30 if js else 0)
    frames = f"{tmp}/{binary.name}"
    out["long"] = run_app(comp, [binary, PAGES / "long.html"], idle=IDLE, scroll=3000,
                          env={"BENCH_FRAMES": frames + "-long"})
    out["long"]["frame_ms"] = frame_times(frames + "-long")
    out["anim500"] = run_app(comp, [binary, PAGES / "anim500.html"], animate=3000,
                             env={"BENCH_FRAMES": frames + "-anim"})
    out["anim500"]["frame_ms"] = frame_times(frames + "-anim")
    return out


def main():
    names = sys.argv[1:] or sorted(p.name for p in BIN.glob("blitz-*"))
    data = {"machine": machine(), "blitz": "b439e7440eabbc74e69a6ec311c3311ba12943ee", "backends": {}}
    with tempfile.TemporaryDirectory() as tmp, Compositor() as comp:
        for name in names:
            r = data["backends"][name] = measure(comp, BIN / name, tmp)
            write_json(ROOT / "bench/results/baseline.json", data)
            if "error" in r:
                print(f"{name:32} {r['error']}", flush=True)
                continue
            mem = lambda page: r[page]["memory_kb"]["pss"] / 1024
            clicks = summary(r["counter"].get("click_ms", []))
            print(f"{name:32} start {summary(r['first_frame_ms'])['median']:6.1f} ms"
                  f"  PSS empty/counter/long {mem('empty'):5.1f}/{mem('counter'):5.1f}/{mem('long'):5.1f} MB"
                  f"  VRAM {r['counter']['memory_kb']['vram'] / 1024:5.1f}"
                  f"  scroll p95 {pct(r['long']['frame_ms'], 95) or 0:5.2f} ms"
                  f"  anim p95 {pct(r['anim500']['frame_ms'], 95) or 0:5.2f} ms"
                  f"  click p95 {clicks['p95'] if clicks else 0:5.2f} ms"
                  f"  idle {r['counter']['idle_cpu_pct']:.1f}%", flush=True)


if __name__ == "__main__":
    main()
