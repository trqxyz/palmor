#!/usr/bin/env python3
"""Make the site: python3 site/build.py [folder, target/site by default]

The pages are in index.*.html and docs/*.html, the numbers come from bench/results through
bench/report.py, and the report itself becomes /report/."""
import html
import re
import shutil
import sys
from pathlib import Path

SITE = Path(__file__).resolve().parent
ROOT = SITE.parent
sys.path.insert(0, str(ROOT / "bench"))
import report  # noqa: E402

GITHUB = "https://github.com/trqxyz/palmor"
DOCS = [
    ("index", "Getting started"), ("app", "App and window"), ("javascript", "Logic in JavaScript"), ("rust", "Logic in Rust"),
    ("commands", "Commands and events"), ("lists", "Long lists"), ("system", "Files, dialogs, permissions"),
    ("media", "Canvas, media, WebAssembly"), ("packaging", "Packaging"), ("features", "Cargo features"), ("limits", "What is missing"),
]
WORDS = {
    "en": dict(docs="Documentation", report="Measurements", dark="Dark theme", light="Light theme", other="Русский",
               footer=f'palmor is open source, MIT or Apache-2.0. <a href="{GITHUB}">Source code on GitHub</a>'),
    "ru": dict(docs="Документация", report="Измерения", dark="Тёмная тема", light="Светлая тема", other="English",
               footer=f'palmor — открытый проект, MIT или Apache-2.0. <a href="{GITHUB}">Исходный код на GitHub</a>'),
}
CHARTS = [
    ("counter", report.COUNTER[0], {"en": "Memory of a simple app, MB", "ru": "Память простого приложения, МБ"}),
    ("counter", report.COUNTER[2], {"en": "Start until the first frame, ms", "ru": "Запуск до первого кадра, мс"}),
]
APPS = {"palmor-js": "palmor", "egui": "egui", "gtk": "GTK 4", "slint": "Slint", "qt": "Qt Quick", "flutter": "Flutter", "tauri": "Tauri",
        "electron": "Electron"}


def number(rows, app, name, column):
    return column.cells({app: rows[app]})[app][0]


def chart(rows, name, column, title):
    values = sorted((number(rows, app, name, column), app) for app in APPS)
    top = values[-1][0]
    lines = "".join(
        f'<div class="row{" ours" if app == "palmor-js" else ""}"><span>{APPS[app]}</span>'
        f'<div style="width:{100 * value / top:.1f}%"></div><span>{value:.0f}</span></div>' for value, app in values)
    return f"<section><h3>{title}</h3>{lines}</section>"


def colour(match):
    """Comments and strings of an example"""
    token = r"(//[^\n]*|&lt;!--.*?--&gt;|(?<=\s)#(?= )[^\n]*|^# [^\n]*)|(&quot;[^\n]*?&quot;|`[^`]*`)"
    text = html.escape(html.unescape(match[1]).strip("\n"))
    return "<pre><code>" + re.sub(token, lambda m: f"<i>{m[1]}</i>" if m[1] else f"<b>{m[2]}</b>", text, flags=re.M) + "</code></pre>"


def page(lang, title, description, body, base, here="", other=""):
    w = WORDS[lang]
    link = lambda path, text, key: f'<a href="{base}{path}"{" aria-current=page" if key == here else ""}>{text}</a>'
    script = report.SCRIPT.replace("@light", w["light"]).replace("@dark", w["dark"])
    return f"""<!doctype html>
<html lang="{lang}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title}</title>
<meta name="description" content="{description}">
<meta property="og:title" content="{title}">
<meta property="og:description" content="{description}">
<meta property="og:image" content="https://raw.githubusercontent.com/trqxyz/palmor/main/docs/images/stats-light.png">
<link rel="icon" href="{base}favicon.svg" type="image/svg+xml">
<link rel="stylesheet" href="{base}style.css">
</head>
<body>
<header class="top">
<a class="logo" href="{base}{"ru.html" if lang == "ru" else "index.html"}"><img src="{base}favicon.svg" alt="">palmor</a>
{link("docs/index.html", w["docs"], "docs")}
{link("report/ru.html" if lang == "ru" else "report/index.html", w["report"], "report")}
<a href="{GITHUB}">GitHub</a>
{other}
<button id="theme" type="button">{w["dark"]}</button>
</header>
{re.sub(r"<pre>(.*?)</pre>", colour, body, flags=re.S)}
<footer>{w["footer"]}</footer>
<script>{script}</script>
</body>
</html>
"""


def main():
    out = Path(sys.argv[1]) if len(sys.argv) > 1 else ROOT / "target/site"
    (out / "docs").mkdir(parents=True, exist_ok=True)
    _, rows = report.frameworks()
    values = {f"{app}.{key}": f"{number(rows, app, 'counter', column):.0f}" for app in ("palmor-js", "tauri", "electron")
              for key, column in (("memory", report.COUNTER[0]), ("start", report.COUNTER[2]))}
    for lang, name, other in (("en", "index.html", "ru.html"), ("ru", "ru.html", "index.html")):
        report.LANG = lang
        source = (SITE / f"index.{lang}.html").read_text()
        head, body = source.split("\n", 2)[:2], source.split("\n", 2)[2]
        body = body.replace("{{charts}}", "".join(chart(rows, n, c, t[lang]) for n, c, t in CHARTS))
        body = re.sub(r"\{\{([\w.-]+)\}\}", lambda m: values[m[1]], body)
        switch = f'<a href="{other}" lang="{"ru" if lang == "en" else "en"}">{WORDS[lang]["other"]}</a>'
        (out / name).write_text(page(lang, head[0], head[1], body, "", other=switch))
    for at, (name, title) in enumerate(DOCS):
        side = "".join(f'<a href="{n}.html"{" aria-current=page" if n == name else ""}>{t}</a>' for n, t in DOCS)
        after = f'<a href="{DOCS[at + 1][0]}.html">{DOCS[at + 1][1]} →</a>' if at + 1 < len(DOCS) else ""
        before = f'<a href="{DOCS[at - 1][0]}.html">← {DOCS[at - 1][1]}</a>' if at else "<span></span>"
        text = (SITE / f"docs/{name}.html").read_text()
        body = (f'<div class="docs"><aside>{side}</aside><main><h1>{title}</h1>\n{text}\n'
                f'<div class="next">{before}{after}</div></main></div>')
        (out / f"docs/{name}.html").write_text(page("en", f"{title} · palmor", f"palmor documentation: {title}", body, "../", "docs"))
    for name in ("style.css", "favicon.svg"):
        shutil.copy(SITE / name, out / name)
    shutil.copy(ROOT / "docs/images/demo.gif", out / "demo.gif")
    shutil.copytree(ROOT / "report", out / "report", dirs_exist_ok=True)
    print(f"{out}: {len(DOCS) + 2} pages and the report")


if __name__ == "__main__":
    main()
