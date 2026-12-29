#!/usr/bin/env python3
"""Where the memory of a running app goes, from /proc/<pid>/smaps (PSS, kB).

usage: memprofile.py [out.json] -- name=command ...
"""
import json, pathlib, re, subprocess, sys, time
from harness import Compositor, MARKER, ROOT, stop, write_json


def category(path, exe):
    if path == exe:
        return "program"
    if re.search(r"\.(ttf|otf|ttc|woff2?|pfb)$", path, re.I):
        return "fonts"
    if "fontconfig" in path:
        return "font cache"
    if "memfd" in path or "/dev/shm" in path or "wayland" in path.split("/")[-1] and "(deleted)" in path:
        return "window buffers"
    if "/dev/dri" in path or "/dev/nvidia" in path:
        return "GPU mappings"
    if ".so" in path:
        return "GPU drivers" if re.search(r"gallium|mesa|vulkan|LLVM|radeon|drm|libEGL|libGL|glapi", path) else "system libraries"
    if path.startswith("[stack"):
        return "heap and stacks"
    if path in ("", "[heap]") or path.startswith("[anon"):
        return "heap and stacks"
    return "other"


def profile(pid):
    exe = str(pathlib.Path(f"/proc/{pid}/exe").resolve())
    out, current = {}, None
    for line in pathlib.Path(f"/proc/{pid}/smaps").read_text().splitlines():
        m = re.match(r"^[0-9a-f]+-[0-9a-f]+ \S+ \S+ \S+ \S+\s*(.*)$", line)
        if m:
            current = category(m[1].strip(), exe)
        elif line.startswith("Pss:"):
            out[current] = out.get(current, 0) + int(line.split()[1])
    return dict(sorted(out.items(), key=lambda kv: -kv[1]))


def main():
    split = sys.argv.index("--")
    result = {}
    with Compositor() as comp:
        for item in sys.argv[split + 1:]:
            name, command = item.split("=", 1)
            comp.ask(f"wait_color {MARKER} 200 15000")
            proc = subprocess.Popen(command.split(), env=comp.env, start_new_session=True)
            comp.read()
            time.sleep(3)
            result[name] = profile(proc.pid)
            stop(proc)
            total = sum(result[name].values())
            print(f"{name}: {total / 1024:.1f} MB")
            for key, kb in result[name].items():
                print(f"  {key:18} {kb / 1024:6.2f}")
    if split > 1:
        write_json(ROOT / sys.argv[1], result)


if __name__ == "__main__":
    main()
