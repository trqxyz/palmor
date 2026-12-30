#!/usr/bin/env python3
"""Stage 5: the same four apps in every framework, the same five tasks in every language.

compare.py build            build everything
compare.py time [name...]   start, clicks, frames, CPU  -> bench/results/frameworks-time.json
compare.py memory [name...] [--alone]  PSS and VRAM after 10 s idle -> bench/results/frameworks-memory.json
compare.py lang             the languages               -> bench/results/languages.json
compare.py shots            a picture of every app      -> target/compare-shots
"""
import json, os, pathlib, re, subprocess, sys, threading, time
from harness import Compositor, ROOT, machine, pct, run_app, stop, summary, tree, wait_quiet, write_json

TARGET = ROOT / "target"
BIN = TARGET / "bench-bin"
APPS = ROOT / "bench/apps"
RESULTS = ROOT / "bench/results"
RUNS = 20
ALL = ["counter", "todo", "table", "anim"]
BUTTON = (400, 30)  # the green button at the top of every app
BELOW = 70  # everything under it

ELECTRON = APPS / "electron/node_modules/electron/dist"
FLUTTER = APPS / "flutter/build/linux/x64/release/bundle"


def page(app):
    return APPS / f"web/{app}.html"


# How to start an app, the files it is installed with, and the packages it needs from the system
FRAMEWORKS = {
    "palmor-js": dict(cmd=lambda a: [BIN / "compare-js", a], files=[BIN / "compare-js"]),
    # The same table with only the rows in view, made with palmor's own list
    "palmor-list": dict(cmd=lambda a: [BIN / "compare-js", a + "-list"], files=[BIN / "compare-js"], apps=["table"]),
    "palmor-rust-list": dict(cmd=lambda a: [BIN / "compare-rust", a + "-list"], files=[BIN / "compare-rust"], apps=["table"]),
    "palmor-rust": dict(cmd=lambda a: [BIN / "compare-rust", a], files=[BIN / "compare-rust"]),
    "blitz": dict(cmd=lambda a: [BIN / "blitz-vello-cpu-softbuffer-js", page(a)],
                  files=[BIN / "blitz-vello-cpu-softbuffer-js"]),
    "tauri": dict(cmd=lambda a: [TARGET / "compare-tauri/release/compare-tauri", a],
                  files=[TARGET / "compare-tauri/release/compare-tauri"], packages=["webkit2gtk-4.1", "gtk3"]),
    "electron": dict(cmd=lambda a: [ELECTRON / "electron", APPS / "electron", a], files=[ELECTRON]),
    "slint": dict(cmd=lambda a: [TARGET / "compare-slint/release/compare-slint", a],
                  files=[TARGET / "compare-slint/release/compare-slint"]),
    "egui": dict(cmd=lambda a: [TARGET / "compare-egui/release/compare-egui", a],
                 files=[TARGET / "compare-egui/release/compare-egui"]),
    "qt": dict(cmd=lambda a: [TARGET / "compare-qt/compare-qt", a], files=[TARGET / "compare-qt/compare-qt"],
               packages=["qt6-base", "qt6-declarative"]),
    "gtk": dict(cmd=lambda a: [BIN / "compare-gtk", a], files=[BIN / "compare-gtk"], packages=["gtk4"]),
    "flutter": dict(cmd=lambda a: [FLUTTER / "compare_flutter", a], files=[FLUTTER], packages=["gtk3"]),
}
# Each list is measured one after the other, the lists at the same time. The frameworks of
# different lists have no big libraries in common, because PSS divides a shared page between its users
LANES = [["palmor-js", "palmor-list"], ["palmor-rust", "palmor-rust-list"], ["blitz", "gtk"], ["tauri", "flutter"], ["qt", "egui"],
         ["electron", "slint"]]


def size(path):
    path = pathlib.Path(path)
    if path.is_file():
        return path.stat().st_size
    return sum(p.stat().st_size for p in path.rglob("*") if p.is_file() and not p.is_symlink())


def package_bytes(name):
    text = subprocess.run(["pacman", "-Qi", name], capture_output=True, text=True, env={**os.environ, "LC_ALL": "C"}).stdout
    number, unit = re.search(r"Installed Size\s*:\s*([\d.]+) (\w+)", text).groups()
    return int(float(number) * {"KiB": 2**10, "MiB": 2**20, "GiB": 2**30}[unit])


def mapped_files(cmd, comp):
    """The files a running app has mapped"""
    seen = set()
    proc = subprocess.Popen(cmd, env=comp.env, start_new_session=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    time.sleep(2)
    for pid in tree(proc.pid):
        try:
            seen |= set(re.findall(r" (/(?:usr|home|opt)\S+)$", pathlib.Path(f"/proc/{pid}/maps").read_text(), re.M))
        except OSError:
            pass
    stop(proc)
    return [p for p in seen if os.path.isfile(p)]


def evict(paths):
    """Drop files from the page cache. Files the desktop is using at the moment stay in memory"""
    for path in paths:
        fd = os.open(path, os.O_RDONLY)
        os.posix_fadvise(fd, 0, 0, os.POSIX_FADV_DONTNEED)
        os.close(fd)


def measure_time(comp, name):
    f = FRAMEWORKS[name]
    out = {"file_bytes": sum(size(p) for p in f["files"]),
           "packages": {p: package_bytes(p) for p in f.get("packages", [])}, "apps": {}}
    for app in f.get("apps", ALL):
        cmd, r = f["cmd"](app), out["apps"].setdefault(app, {"busy_before_pct": wait_quiet()})
        first = run_app(comp, cmd, min_px=60)  # warms the caches, not counted
        if "error" in first:
            r["error"] = first["error"]
            continue
        starts = [run_app(comp, cmd, min_px=60).get("first_frame_ms") for _ in range(RUNS)]
        r["first_frame_ms"] = starts
        if app == "counter":
            files = mapped_files(cmd, comp)
            r["cold_ms"] = []
            for _ in range(RUNS):
                evict(files)
                r["cold_ms"].append(run_app(comp, cmd, min_px=60).get("first_frame_ms"))
        if app == "anim":
            runs = [run_app(comp, cmd, min_px=60, animate=2000) for _ in range(5)]
            r["frame_ms"] = [x["anim_interval_ms"] for x in runs]
            r["cpu_pct"] = [x["anim_cpu_pct"] for x in runs]
        else:
            clicks = run_app(comp, cmd, click=BUTTON, clicks=RUNS + 1, below=BELOW)
            r["click_ms"] = clicks["click_ms"][1:]
        if app == "table":
            runs = [run_app(comp, cmd, scroll=2000) for _ in range(5)]
            r["frame_ms"] = [x["scroll_interval_ms"] for x in runs]
            r["cpu_pct"] = [x["scroll_cpu_pct"] for x in runs]
    return out


def show_time(name, r):
    print(f"{name:12} {r['file_bytes'] / 1e6:6.1f} MB", end="")
    for app, a in r["apps"].items():
        if "error" in a:
            print(f" | {app}: {a['error']}", end="")
            continue
        print(f" | {app} {summary(a['first_frame_ms'])['median']:.0f}", end="")
        if "cold_ms" in a:
            print(f" cold {summary(a['cold_ms'])['median']:.0f}", end="")
        if summary(a.get("click_ms", [])):
            print(f" click {summary(a['click_ms'])['median']:.1f}", end="")
        if "frame_ms" in a:
            frames = [x for run in a["frame_ms"] for x in run]
            print(" frame " + "/".join(f"{pct(frames, q) or 0:.1f}" for q in (50, 95, 99))
                  + f" cpu {summary(a['cpu_pct'])['median']:.0f}%", end="")
    print(flush=True)


def previous(path):
    return json.loads(path.read_text())["frameworks"] if path.exists() else {}


def time_all(names):
    path = RESULTS / "frameworks-time.json"
    data = {"machine": machine(), "runs": RUNS, "frameworks": previous(path)}
    with Compositor() as comp:
        for name in names:
            r = data["frameworks"][name] = measure_time(comp, name)
            r["measured"] = time.strftime("%Y-%m-%d %H:%M")
            write_json(path, data)
            show_time(name, r)


def memory_all(names, alone=False):
    """`alone`: one app at a time, to check that measuring in parallel does not change the result"""
    path = RESULTS / ("frameworks-memory-alone.json" if alone else "frameworks-memory.json")
    runs_each, all_lanes = (3, [names]) if alone else (RUNS, LANES)
    data = {"machine": machine(), "runs": runs_each, "idle_seconds": 10, "frameworks": previous(path)}
    lock = threading.Lock()

    def lane(names):
        with Compositor() as comp:
            for name in names:
                apps = {}
                for app in FRAMEWORKS[name].get("apps", ALL):
                    runs = [run_app(comp, FRAMEWORKS[name]["cmd"](app), min_px=60, idle=10) for _ in range(runs_each)]
                    apps[app] = [{k: r.get(k) for k in ("memory_kb", "idle_cpu_pct", "processes")} for r in runs
                                 if "error" not in r]
                    with lock:
                        data["frameworks"][name] = apps
                        write_json(path, data)
                    pss = summary([r["memory_kb"]["pss"] / 1024 for r in apps[app]])
                    if pss:
                        print(f"{name:12} {app:8} PSS {pss['median']:6.1f} MB ({pss['min']:.1f}-{pss['max']:.1f})"
                              f"  VRAM {summary([r['memory_kb']['vram'] / 1024 for r in apps[app]])['median']:6.1f} MB"
                              f"  CPU {summary([r['idle_cpu_pct'] for r in apps[app]])['median']:.1f}%", flush=True)

    lanes = [threading.Thread(target=lane, args=([n for n in one if n in names],)) for one in all_lanes]
    for t in lanes:
        t.start()
    for t in lanes:
        t.join()


def shots(names):
    with Compositor() as comp:
        for name in names:
            for app in FRAMEWORKS[name].get("apps", ALL):
                r = run_app(comp, FRAMEWORKS[name]["cmd"](app), min_px=60, click=BUTTON, below=BELOW,
                            clicks=0 if app == "anim" else 1, shot=TARGET / f"compare-shots/{name}-{app}.png")
                print(name, app, r, flush=True)


LANG = TARGET / "bench-lang"
LANGUAGES = {
    "rust": [LANG / "tasks-rust"], "cpp": [LANG / "tasks-cpp"], "go": [LANG / "tasks-go"],
    "node": ["node", ROOT / "bench/lang/tasks.js"], "python": ["python3", ROOT / "bench/lang/tasks.py"],
}


def languages():
    data = {"machine": machine(), "runs": RUNS, "warmup": 2, "languages": {}, "versions": {
        "cpp": first_line("g++ --version"), "go": first_line("go version"), "node": first_line("node --version"),
        "python": first_line("python3 --version"), "rust": first_line("rustc --version")}}
    out, expected = data["languages"], {}

    def add(name, result):
        for task, t in result.items():
            assert expected.setdefault(task, t["result"]) == t["result"], f"{name}: another result of {task}"
            # The first rounds warm the JIT compilers and the caches of all languages
            out.setdefault(name, {}).setdefault(task, []).append(t["ms"][data["warmup"]:])

    def run(cmd, env=None):
        return json.loads(subprocess.run(cmd, check=True, capture_output=True, text=True, env=env, timeout=120).stdout)

    with Compositor() as comp:
        for _ in range(RUNS):
            data.setdefault("busy_before_pct", []).append(wait_quiet())
            for name, cmd in LANGUAGES.items():
                add(name, run(cmd))
            r = run([BIN / "compare-lang"], comp.env)
            add("palmor-js", r["js"])
            add("palmor-rust", r["rust"])
            data.setdefault("palmor_call_us", []).append(r["call_us"])
    write_json(RESULTS / "languages.json", data)
    tasks = list(expected)
    print(f"{'':12}" + "".join(f"{t:>10}" for t in tasks))
    for name, r in out.items():
        print(f"{name:12}" + "".join(f"{summary([x for run in r[t] for x in run])['median']:10.2f}" for t in tasks))
    print("call:", summary([x for run in data["palmor_call_us"] for x in run])["median"], "us")


def first_line(cmd):
    return subprocess.run(cmd, shell=True, capture_output=True, text=True).stdout.split("\n")[0]


def main():
    what, names = (sys.argv[1] if len(sys.argv) > 1 else ""), [a for a in sys.argv[2:] if a != "--alone"]
    installed = [n for n, f in FRAMEWORKS.items() if all(pathlib.Path(p).exists() for p in f["files"])]
    names = names or installed
    match what:
        case "build":
            subprocess.run([ROOT / "bench/build-compare.sh"], check=True)
        case "time":
            time_all(names)
        case "memory":
            memory_all(names, "--alone" in sys.argv)
        case "shots":
            shots(names)
        case "lang":
            languages()
        case _:
            sys.exit(__doc__)


if __name__ == "__main__":
    main()
