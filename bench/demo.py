#!/usr/bin/env python3
"""Record examples/issues as docs/images/demo.gif: drawn by palmor at 20 frames per second of its own clock.

    demo.py    needs target/release/shot (cargo build --release -p shot) and ffmpeg
"""
import json, shutil, subprocess, tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
WIDTH, HEIGHT, FPS = 900, 600, 20
# The mouse pointer is not part of the picture that an app draws, so the recording adds one
POINTER = """
const p = document.createElement("div");
p.innerHTML = '<svg width="20" height="26" viewBox="0 0 20 26"><path d="M2 2v18l5-4 3 7 3-1-3-7h6z" fill="#111" stroke="#fff" stroke-width="1.5"/></svg>';
p.style.cssText = "position:fixed;left:0;top:0;width:20px;height:26px;pointer-events:none;z-index:9";
document.body.append(p);
window.pointer = (x, y) => { p.style.transform = `translate(${x - 2}px, ${y - 2}px)`; };
"""

steps, frames, mouse = [], 0, (560, 420)


def record(seconds=0.0):
    global frames
    for _ in range(max(1, round(seconds * FPS))):
        steps.extend([{"wait": 1000 / FPS}, {"shot": f"{frames:04}"}])
        frames += 1


def move(x, y, seconds=0.45):
    global mouse
    start, n = mouse, round(seconds * FPS)
    for i in range(1, n + 1):
        t = i / n
        t = t * t * (3 - 2 * t)
        mouse = tuple(round(a + (b - a) * t) for a, b in zip(start, (x, y)))
        steps.extend([{"hover": list(mouse)}, {"eval": f"pointer({mouse[0]}, {mouse[1]})"}])
        record()


def click(x, y):
    move(x, y)
    steps.append({"click": [x, y]})


steps.extend([{"eval": POINTER}, {"eval": "pointer(560, 420)"}, {"hover": list(mouse)}])
record(0.6)
for speed in (60, 200, 700, 2000, 5000, 9000, 9000, 5000, 2000, 700, 200, 60):
    steps.append({"wheel": [0, speed]})
    record(0.1)
record(0.4)
click(400, 34)
for letter in "dark mode":
    steps.append({"type": letter})
    record(0.1)
record(0.4)
click(420, 178)
record(1.1)
click(38, 562)
record(0.8)
click(652, 318)
record(1.1)
click(871, 30)
record(0.5)
click(60, 121)
record(1.2)

with tempfile.TemporaryDirectory() as tmp:
    tmp = Path(tmp)
    shutil.copytree(ROOT / "examples/issues/ui", tmp / "ui")
    page = tmp / "ui/index.html"
    page.write_text(page.read_text().replace("</body>", '<script type="module" src="app.js"></script></body>'))
    (tmp / "jobs.json").write_text(json.dumps([dict(
        page="index.html", dir=str(tmp / "ui"), out=str(tmp / "out"), width=WIDTH, height=HEIGHT, steps=steps, measure="0")]))
    subprocess.run([ROOT / "target/release/shot", tmp / "jobs.json"], check=True)
    result = json.loads((tmp / "out/result.json").read_text())
    assert not result.get("failure") and not result.get("errors"), result
    subprocess.run(["ffmpeg", "-loglevel", "error", "-y", "-framerate", str(FPS), "-i", tmp / "out/%04d.png", "-filter_complex",
                    "split[a][b];[a]palettegen=max_colors=96:stats_mode=diff[p];[b][p]paletteuse=dither=none:diff_mode=rectangle",
                    ROOT / "docs/images/demo.gif"], check=True)
print(f"{frames} frames, {(ROOT / 'docs/images/demo.gif').stat().st_size / 1e6:.1f} MB")
