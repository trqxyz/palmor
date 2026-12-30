#!/usr/bin/env python3
"""Draw the pictures of the README (docs/images) from bench/results/*.json, in a light and a dark version.

    images.py    needs tests/visual/node_modules (Playwright with Chromium)
"""
import re, subprocess, sys, tempfile
from pathlib import Path
from report import (ANIM, COUNTER, LANG_COLUMNS, LANGUAGES, NAMES, ROOT, STYLE, TABLE, Column, frameworks, language_rows,
                    packages)

OUT = ROOT / "docs/images"
OURS = ("palmor-js", "palmor-rust", "palmor-list")
# Rows of the two pictures; palmor with its logic in Rust is in the report, it differs little
FRAMEWORKS = {k: v for k, v in NAMES.items() if k not in ("palmor-rust", "palmor-list", "palmor-rust-list")} | {"palmor-js": "palmor", "blitz": "Blitz"}
TABLES = {k: v for k, v in FRAMEWORKS.items() if k != "palmor-js"} | {"palmor-list": "palmor, list", "palmor-js": "palmor, all rows"}
TASKS = {"loop": "Number loop", "sort": "Sorting", "json": "Parsing JSON"}
HEADLINE = "**{palmor_js[0]} MB of memory and a start in {palmor_js[1]} ms**, next to {tauri[0]} MB and {tauri[1]} ms for Tauri, {electron[0]} MB and {electron[1]} ms for Electron."
HEADLINE_RU = "**{palmor_js[0]} МБ памяти и запуск за {palmor_js[1]} мс**. У Tauri {tauri[0]} МБ и {tauri[1]} мс, у Electron {electron[0]} МБ и {electron[1]} мс."
HEAVY_NOTE = """Lower is better. Blitz, Tauri, Electron and “palmor, all rows” keep all 10,000 rows in the page; the others create only the rows in view. Tauri and Electron can do that too, with a JavaScript library.

Where palmor loses: it draws on the CPU, so 500 animated elements take {palmor_js} % of a core (Tauri {tauri} %, Electron {electron} %)."""
HEAVY_NOTE_RU = """Меньше — лучше. Blitz, Tauri, Electron и «palmor, all rows» держат на странице все 10 000 строк, остальные создают только видимые. В Tauri и Electron это тоже возможно с библиотекой на JavaScript.

Где palmor проигрывает: рисует процессор, поэтому 500 анимированных элементов занимают {palmor_js} % одного ядра (Tauri {tauri} %, Electron {electron} %)."""
CARD = """
*{box-sizing:border-box}
body{margin:0;width:960px;background:var(--bg);color:var(--fg);font:16px/1.3 "Noto Sans",sans-serif}
main{padding:36px 40px 40px}
h2{font-size:22px;margin:0 0 20px;font-weight:600}
section+section{margin-top:44px}
.grid{display:grid;grid-template-columns:max-content repeat(3,1fr);column-gap:32px;row-gap:11px;align-items:center}
.head{color:var(--dim);font-size:14px;padding-bottom:4px}
.name{padding-right:4px}
.cell{display:grid;grid-template-columns:1fr 62px;gap:10px;align-items:center}
.cell i{display:block;height:10px;background:var(--bar);border-radius:2px;min-width:2px}
.cell b{font-weight:400;font-variant-numeric:tabular-nums;text-align:right}
.ours{color:var(--green);font-weight:600}
.ours i{background:var(--green)}
.ours b{font-weight:600}
"""


UNITS = {"МБ": "MB", "мс": "ms", "%": "%"}


def english(value, digits):
    return f"{value:,.{digits}f}"


def section(title, rows, columns, names):
    """One table of bars, sorted by its first column. The longest bar of a column is its largest value"""
    data = [c.cells(rows) for c in columns]
    order = sorted((k for k in names if k in rows), key=lambda k: (data[0][k][0] is None, data[0][k][0] or 0))
    if any(d[k][0] is None for d in data for k in order):
        print(f"not measured completely, left out: {title}")
        return "", ""
    out = [f'<section><h2>{title}</h2><div class="grid"><span></span>']
    out += [f'<span class="head">{c.title}, {c.unit}</span>' for c in columns]
    for key in order:
        ours = " ours" if key in OURS else ""
        out.append(f'<span class="name{ours}">{names[key]}</span>')
        for c, cells in zip(columns, data):
            value = cells[key][0]
            largest = max((v for v, _ in cells.values() if v is not None), default=0)
            bar = f'<i style="width:{100 * value / largest:.2f}%"></i>' if value is not None and largest else "<span></span>"
            out.append(f'<span class="cell{ours}"><span>{bar}</span><b>{english(value, c.digits)}</b></span>')
    out.append("</div></section>")
    words = "; ".join(names[k] + " " + ", ".join(english(d[k][0], c.digits) for c, d in zip(columns, data)) for k in order)
    return "".join(out), f"{title} ({', '.join(f'{c.title.lower()}, {c.unit}' for c in columns)}): {words}."


def named(column, title, digits=None):
    return Column(title, UNITS[column.unit], column.get, column.digits if digits is None else digits)


def main():
    _, rows = frameworks()
    _, languages = language_rows()
    size = Column("Size with libraries", "MB", lambda r: r["time"]["file_bytes"] / 1e6 + packages(r), 0)
    counter = section("Simple app", rows, [named(COUNTER[0], "Memory", 0), named(COUNTER[2], "Start"), size], FRAMEWORKS)
    heavy = section("Table of 10,000 rows", rows, [
        named(TABLE[0], "Memory", 0), named(TABLE[2], "Start"), named(TABLE[3], "Update", 0)], TABLES)
    busy = {k: english(ANIM[5].cells(rows)[k][0], 0) for k in ("palmor-js", "tauri", "electron")}
    first = {k: [english(c.cells(rows)[k][0], 0) for c in (COUNTER[0], COUNTER[2])] for k in busy}
    speed = section("Computing speed", languages, [named(LANG_COLUMNS[i], title, 1) for i, title in enumerate(TASKS.values())],
                    LANGUAGES | {"palmor-js": "JS in palmor", "palmor-rust": "Rust in palmor", "node": "JS in Node"})
    pictures = {"stats": (counter[0] + heavy[0], (counter[1] + " " + heavy[1]).strip()), "languages": speed}

    OUT.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as tmp:
        jobs = []
        for name, (body, _) in pictures.items():
            for theme in ("light", "dark"):
                page = Path(tmp) / f"{name}-{theme}.html"
                page.write_text(f'<!doctype html><html data-theme="{theme}"><meta charset="utf-8">'
                                f"<style>{STYLE.split('*{')[0]}{CARD}</style><main>{body}</main>")
                jobs += [page.as_uri(), str(OUT / f"{name}-{theme}.png")]
        script = """
import { chromium } from "playwright";
const b = await chromium.launch(), p = await b.newPage({ viewport: { width: 960, height: 100 }, deviceScaleFactor: 2 });
const jobs = process.argv.slice(1);
for (let i = 0; i < jobs.length; i += 2) { await p.goto(jobs[i]); await p.screenshot({ path: jobs[i + 1], fullPage: true }); }
await b.close();"""
        subprocess.run(["node", "--input-type=module", "-e", script, *jobs], cwd=ROOT / "tests/visual", check=True)

    names = lambda values: {k.replace("-", "_"): v for k, v in values.items()}
    for file, headline, note in (("README.md", HEADLINE, HEAVY_NOTE), ("README.ru.md", HEADLINE_RU, HEAVY_NOTE_RU)):
        parts = {name: (f'<picture>\n  <source media="(prefers-color-scheme: dark)" srcset="docs/images/{name}-dark.png">\n'
                        f'  <img alt="{alt}" src="docs/images/{name}-light.png">\n</picture>') for name, (_, alt) in pictures.items()}
        parts["headline"] = headline.format(**names(first))
        parts["note"] = note.format(**names(busy))
        text = (ROOT / file).read_text()
        for name, part in parts.items():
            text, n = re.subn(rf"(<!-- {name} -->\n).*?(<!-- /{name} -->)", lambda m: f"{m[1]}{part}\n{m[2]}", text, flags=re.S)
            assert n == 1, f"{file}: no place for {name}"
        (ROOT / file).write_text(text)


if __name__ == "__main__":
    sys.exit(main())
