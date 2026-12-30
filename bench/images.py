#!/usr/bin/env python3
"""Draw the pictures of the README (docs/images) from bench/results/*.json, in a light and a dark version.

    images.py    needs tests/visual/node_modules (Playwright with Chromium)
"""
import re, subprocess, sys, tempfile
from pathlib import Path
from report import (ANIM, COUNTER, LANG_COLUMNS, LANGUAGES, NAMES, ROOT, STYLE, TABLE, Column, frameworks, language_rows, number,
                    packages)

OUT = ROOT / "docs/images"
OURS = ("palmor-js", "palmor-rust")
# Rows of the two pictures; palmor with its logic in Rust is in the report, it differs little
FRAMEWORKS = {k: v for k, v in NAMES.items() if k != "palmor-rust"} | {"palmor-js": "palmor", "blitz": "Blitz"}
HEAVY_NOTE = "palmor, Blitz, Tauri и Electron держат в таблице все 10 000 строк как элементы страницы, остальные создают только видимые."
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


def section(title, rows, columns, names):
    """One table of bars, sorted by its first column. The longest bar of a column is its largest value"""
    data = [c.cells(rows) for c in columns]
    order = sorted((k for k in names if k in rows), key=lambda k: (data[0][k][0] is None, data[0][k][0] or 0))
    out = [f'<section><h2>{title}</h2><div class="grid"><span></span>']
    out += [f'<span class="head">{c.title}, {c.unit}</span>' for c in columns]
    for key in order:
        ours = " ours" if key in OURS else ""
        out.append(f'<span class="name{ours}">{names[key]}</span>')
        for c, cells in zip(columns, data):
            value = cells[key][0]
            largest = max((v for v, _ in cells.values() if v is not None), default=0)
            bar = f'<i style="width:{100 * value / largest:.2f}%"></i>' if value is not None and largest else "<span></span>"
            out.append(f'<span class="cell{ours}"><span>{bar}</span><b>{number(value, c.digits)}</b></span>')
    out.append("</div></section>")
    if any(d[k][0] is None for d in data for k in order):
        print(f"not measured completely, left out: {title}")
        return "", ""
    words = "; ".join(names[k] + " " + ", ".join(number(d[k][0], c.digits) for c, d in zip(columns, data)) for k in order)
    return "".join(out), f"{title} ({', '.join(f'{c.title.lower()}, {c.unit}' for c in columns)}): {words}."


def named(column, title, digits=None):
    return Column(title, column.unit, column.get, column.digits if digits is None else digits)


def main():
    _, rows = frameworks()
    _, languages = language_rows()
    size = Column("Размер с библиотеками", "МБ", lambda r: r["time"]["file_bytes"] / 1e6 + packages(r), 0)
    counter = section("Простое приложение", rows, [named(COUNTER[0], "Память", 0), named(COUNTER[2], "Запуск"), size], FRAMEWORKS)
    heavy = section("Таблица на 10 000 строк и анимация", rows, [
        named(TABLE[0], "Таблица: память", 0), named(TABLE[3], "Таблица: обновление", 0),
        named(ANIM[5], "Анимация: процессор")], FRAMEWORKS)
    speed = section("Скорость вычислений", languages, [named(LANG_COLUMNS[i], LANG_COLUMNS[i].title, 1) for i in (0, 1, 2)],
                    LANGUAGES | {"palmor-js": "JS в palmor", "palmor-rust": "Rust в palmor", "node": "JS в Node"})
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

    readme = ROOT / "README.md"
    text = readme.read_text()
    for name, (_, alt) in pictures.items():
        alt = alt.replace("\u202f", " ")
        block = (f'<picture>\n  <source media="(prefers-color-scheme: dark)" srcset="docs/images/{name}-dark.png">\n'
                 f'  <img alt="{alt}" src="docs/images/{name}-light.png">\n</picture>')
        if name == "stats" and heavy[0]:
            block += f"\n\n{HEAVY_NOTE}\n"
        text = re.sub(rf"(<!-- {name}-picture -->\n).*?(<!-- /{name}-picture -->)", lambda m: f"{m[1]}{block}\n{m[2]}", text, flags=re.S)
    readme.write_text(text)


if __name__ == "__main__":
    sys.exit(main())
