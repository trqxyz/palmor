#!/usr/bin/env python3
"""Make report/index.html (English), report/ru.html (Russian) and the tables of docs/PROGRESS.md from bench/results/*.json.

Every number comes from the raw data: nothing is typed in by hand.
    report.py             the report and the tables
    report.py --gallery   also the pictures of the gallery, from tests/out (after tests/visual/run.mjs)
"""
import html, json, re, sys
from harness import ROOT, pct, summary

RESULTS = ROOT / "bench/results"
REPORT = ROOT / "report"
NAMES = {
    "palmor-js": "palmor, логика на JS", "palmor-rust": "palmor, логика на Rust",
    "palmor-list": "palmor, JS, только видимые строки", "palmor-rust-list": "palmor, Rust, только видимые строки", "blitz": "Blitz (исходный)",
    "tauri": "Tauri", "electron": "Electron", "slint": "Slint", "egui": "egui", "qt": "Qt Quick", "gtk": "GTK 4",
    "flutter": "Flutter",
}
LANGUAGES = {
    "palmor-js": "JS в palmor", "palmor-rust": "Rust, вызов из JS в palmor", "rust": "Rust", "cpp": "C++", "go": "Go",
    "node": "JS в Node (V8)", "python": "Python",
}
TASKS = {"loop": "Числовой цикл", "sort": "Сортировка", "json": "Разбор JSON", "strings": "Строки", "map": "Хеш-таблица"}
STEPS = {
    "before": "До оптимизации", "step1": "Слой opacity по размеру содержимого",
    "step2": "Стили анимаций один раз за кадр", "step3": "Меньше обёрток и вызовов при создании DOM",
    "step4": "Кэш раскладки ячеек таблицы", "step5": "Освобождение запаса памяти текста",
    "step6": "Списки детей не пересоздаются", "after": "Индекс строчных элементов",
}

CHOICES = {
    "step6": "Принято: opt-level 3, процессор", "opt-2": "opt-level 2", "opt-s": "opt-level s",
    "panic-abort": "panic = abort", "gpu": "Рисование на видеокарте",
}


# The report exists in two languages. The texts are in report-text.*.html, the labels are translated here
LANG = "ru"
ENGLISH = {
    "Blitz (исходный)": "Blitz (original)",
    "JS в Node (V8)": "JS in Node (V8)",
    "JS в palmor": "JS in palmor",
    "Rust, вызов из JS в palmor": "Rust, called from JS in palmor",
    "TodoMVC, 12 задач": "TodoMVC, 12 tasks",
    "palmor, JS, только видимые строки": "palmor, JS, only visible rows",
    "palmor, Rust, только видимые строки": "palmor, Rust, only visible rows",
    "palmor, логика на JS": "palmor, logic in JS",
    "palmor, логика на Rust": "palmor, logic in Rust",
    "ГБ памяти": "GB of memory",
    "Chromium, palmor и разница": "Chromium, palmor and the difference",
    "Абзац с 8000 ссылок, кадр p50": "Paragraph with 8,000 links, frame p50",
    "Анимация 500 элементов": "Animation of 500 elements",
    "Анимация p50": "Animation p50",
    "Анимация p95": "Animation p95",
    "Анимация, кадр p50": "Animation, frame p50",
    "Базовые": "Basic",
    "Вариант": "Variant",
    "Варианты сборки (после шага «Списки детей не пересоздаются»)": "Build variants (after the step “Child lists are not made again”)",
    "Видеопамять": "Video memory",
    "Длинная страница, память": "Long page, memory",
    "До": "Before",
    "До оптимизации": "Before the optimisation",
    "Индекс строчных элементов": "Index of inline elements",
    "Кадр p50": "Frame p50",
    "Кадр p95": "Frame p95",
    "Кадр p99": "Frame p99",
    "Компоненты": "Components",
    "Компоненты, отложенные": "Components, held out",
    "Кэш раскладки ячеек таблицы": "Layout cache for table cells",
    "МБ": "MB",
    "Меньше обёрток и вызовов при создании DOM": "Fewer wrappers and calls when creating DOM",
    "Нужно в системе": "Needed in the system",
    "Обновить 1000 строк": "Update 1,000 rows",
    "Освобождение запаса памяти текста": "Spare text memory is freed",
    "Ответ на щелчок": "Answer to a click",
    "Отметить всё": "Check all",
    "Память": "Memory",
    "Память счётчика": "Memory of the counter",
    "Первый кадр": "First frame",
    "После": "After",
    "После шага": "After the step",
    "Принято: opt-level 3, процессор": "Chosen: opt-level 3, CPU",
    "Прокрутка p50": "Scrolling p50",
    "Прокрутка p95": "Scrolling p95",
    "Процессор": "CPU",
    "Процессор в покое": "CPU when idle",
    "Пять задач на разных языках": "Five tasks in different languages",
    "Разбор JSON": "Parsing JSON",
    "Размер приложения": "App size",
    "Рисование на видеокарте": "Drawing on the GPU",
    "Светлая тема": "Light theme",
    "Слой opacity по размеру содержимого": "Opacity layer as large as its content",
    "Сортировка": "Sorting",
    "Списки детей не пересоздаются": "Child lists are not made again",
    "Стили анимаций один раз за кадр": "Animation styles once per frame",
    "Строки": "Strings",
    "Счётчик": "Counter",
    "Таблица на 10&nbsp;000 строк: кадры во время прокрутки": "Table of 10,000 rows: frames while scrolling",
    "Таблица, обновление": "Table, update",
    "Таблица, память": "Table, memory",
    "Таблица, первый кадр": "Table, first frame",
    "Таблица, прокрутка p95": "Table, scrolling p95",
    "Типичные экраны": "Typical screens",
    "Тёмная тема": "Dark theme",
    "Файл": "File",
    "Фреймворк": "Framework",
    "Хеш-таблица": "Hash map",
    "Холодный старт": "Cold start",
    "Цели этапа": "Before and after",
    "Числовой цикл": "Number loop",
    "Шаги по порядку, каждый включает предыдущие": "The steps in order, each includes the ones before",
    "Щелчок p95": "Click p95",
    "Язык": "Language",
    "верно": "correct",
    "вне рамок": "out of scope",
    "мелкие отличия": "small differences",
    "меньше — лучше": "lower is better",
    "мс": "ms",
    "н/д": "n/a",
    "сломано": "broken",
    "Страницы, сравнённые с Chromium": "Pages compared with Chromium",
    "Набор": "Set",
}


def tr(text):
    return ENGLISH.get(text, text) if LANG == "en" else text


def load(name):
    path = RESULTS / name
    return json.loads(path.read_text()) if path.exists() else None


def median(values):
    s = summary(values or [])
    return s and s["median"]


def number(value, digits=1):
    if value is None:
        return tr("н/д")
    if LANG == "en":
        return f"{value:,.{digits}f}"
    text = f"{value:,.{digits}f}".replace(",", "\u202f").replace(".", ",")
    return text


class Column:
    """One column: how to get the raw values of a row, and how to show them"""

    def __init__(self, title, unit, get, digits=1, spread=False, bar=False, note="меньше — лучше"):
        self.title, self.unit, self.get = title, unit, get
        self.digits, self.spread, self.bar, self.note = digits, spread, bar, note

    def cells(self, rows):
        out = {}
        for key, row in rows.items():
            try:
                value = self.get(row)
            except (KeyError, TypeError, IndexError):
                value = None
            values = value if isinstance(value, list) else None
            out[key] = (median(value) if values is not None else value, values)
        return out


def table(caption, rows, columns, names, ours=(), best=True, first="Фреймворк"):
    """An HTML table: the best value of a column is bold, our rows are green"""
    data = [c.cells(rows) for c in columns]
    out = [f'<div class="scroll"><table><caption>{tr(caption)}</caption><thead><tr><th scope="col">{tr(first)}</th>']
    for c in columns:
        unit = f", {tr(c.unit)}" if c.unit else ""
        out.append(f'<th scope="col" class="n">{tr(c.title)}{unit}<small>{tr(c.note)}</small></th>')
    out.append("</tr></thead><tbody>")
    for key in rows:
        out.append(f'<tr{" class=ours" if key in ours else ""}><th scope="row">{tr(names[key])}</th>')
        for c, cells in zip(columns, data):
            value, values = cells[key]
            shown = number(value, c.digits)
            known = [v for v, _ in cells.values() if v is not None]
            is_best = best and known and value is not None and shown == number(min(known), c.digits)
            text = f"<b>{shown}</b>" if is_best else shown
            if c.spread and values and value is not None:
                s = summary(values)
                text += f'<small>{number(s["min"], c.digits)}–{number(s["max"], c.digits)}</small>'
            if c.bar and value is not None and max(known) > 0:
                text += f'<i style="width:{max(100 * value / max(known), 0.5):.1f}%"></i>'
            out.append(f'<td class="n">{text}</td>')
        out.append("</tr>")
    out.append("</tbody></table></div>")
    return "".join(out)


def markdown(rows, columns, names, first, best=True):
    data = [c.cells(rows) for c in columns]
    lines = ["| " + " | ".join([first] + [f"{c.title}, {c.unit}" if c.unit else c.title for c in columns]) + " |",
             "|---|" + "--:|" * len(columns)]
    for key in rows:
        cells = []
        for c, col in zip(columns, data):
            shown = number(col[key][0], c.digits)
            known = [v for v, _ in col.values() if v is not None]
            is_best = best and known and col[key][0] is not None and shown == number(min(known), c.digits)
            cells.append(f"**{shown}**" if is_best else shown)
        lines.append("| " + " | ".join([names[key]] + cells) + " |")
    return "\n".join(lines)


def frameworks():
    times, memory = load("frameworks-time.json"), load("frameworks-memory.json")
    rows = {}
    for key in NAMES:
        t = (times or {}).get("frameworks", {}).get(key)
        m = (memory or {}).get("frameworks", {}).get(key)
        if t or m:
            rows[key] = {"time": t, "memory": m}
    return times or {}, rows


def having(rows, app):
    """The rows of the frameworks that were measured with this app"""
    return {k: r for k, r in rows.items() if app in ((r["time"] or {}).get("apps") or r["memory"] or {})}


def pss(app):
    return lambda r: [x["memory_kb"]["pss"] / 1024 for x in r["memory"][app]]


def vram(app):
    return lambda r: [x["memory_kb"]["vram"] / 1024 for x in r["memory"][app]]


def idle(app):
    return lambda r: [x["idle_cpu_pct"] for x in r["memory"][app]]


def start(app, key="first_frame_ms"):
    return lambda r: r["time"]["apps"][app][key]


def click(app):
    return lambda r: r["time"]["apps"][app]["click_ms"]


def frame(app, q):
    return lambda r: pct([x for run in r["time"]["apps"][app]["frame_ms"] for x in run], q)


def cpu(app):
    return lambda r: r["time"]["apps"][app]["cpu_pct"]


def packages(r):
    return sum(r["time"]["packages"].values()) / 1e6


FRAMES = lambda app: [Column(f"Кадр p{q}", "мс", frame(app, q)) for q in (50, 95, 99)]
COUNTER = [
    Column("Память", "МБ", pss("counter"), spread=True, bar=True),
    Column("Видеопамять", "МБ", vram("counter")),
    Column("Первый кадр", "мс", start("counter"), 0, spread=True, bar=True),
    Column("Холодный старт", "мс", start("counter", "cold_ms"), 0, spread=True),
    Column("Ответ на щелчок", "мс", click("counter")),
    Column("Процессор в покое", "%", idle("counter")),
    Column("Размер приложения", "МБ", lambda r: r["time"]["file_bytes"] / 1e6, bar=True),
    Column("Нужно в системе", "МБ", packages, 0),
]
TODO = [Column("Память", "МБ", pss("todo"), spread=True, bar=True), Column("Видеопамять", "МБ", vram("todo")),
        Column("Первый кадр", "мс", start("todo"), 0, spread=True, bar=True),
        Column("Отметить всё", "мс", click("todo"), spread=True)]
TABLE = [Column("Память", "МБ", pss("table"), spread=True, bar=True), Column("Видеопамять", "МБ", vram("table")),
         Column("Первый кадр", "мс", start("table"), 0, spread=True, bar=True),
         Column("Обновить 1000 строк", "мс", click("table"), spread=True), *FRAMES("table"),
         Column("Процессор", "%", cpu("table"), 0)]
ANIM = [Column("Память", "МБ", pss("anim"), spread=True, bar=True), Column("Видеопамять", "МБ", vram("anim")),
        *FRAMES("anim"), Column("Процессор", "%", cpu("anim"), 0, bar=True)]


def language_rows():
    data = load("languages.json")
    if not data:
        return {}, {}
    rows = {k: data["languages"][k] for k in LANGUAGES if k in data["languages"]}
    return data, rows


LANG_COLUMNS = [Column(title, "мс", lambda r, t=task: [x for run in r[t] for x in run], 2, spread=True, bar=True)
                for task, title in TASKS.items()]


def page_frame(page, q):
    return lambda r: pct(r["large"][page]["frame_ms"], q)


STEP_COLUMNS = [
    Column("Анимация, кадр p50", "мс", lambda r: pct(r["anim500"]["frame_ms"], 50), 2),
    Column("Таблица, первый кадр", "мс", lambda r: r["large"]["table"]["first_frame_ms"], 0),
    Column("Таблица, обновление", "мс", lambda r: r["large"]["table"]["click_ms"], 0),
    Column("Таблица, прокрутка p95", "мс", page_frame("table", 95), 2),
    Column("Таблица, память", "МБ", lambda r: r["large"]["table"]["memory_kb"]["pss"] / 1024, 0),
    Column("Длинная страница, память", "МБ", lambda r: r["long"]["memory_kb"]["pss"] / 1024),
    Column("Абзац с 8000 ссылок, кадр p50", "мс", page_frame("inline", 50), 1),
]
TARGET_COLUMNS = [
    Column("Память счётчика", "МБ", lambda r: r["counter"]["memory_kb"]["pss"] / 1024),
    Column("Первый кадр", "мс", lambda r: r["first_frame_ms"], 0),
    Column("Прокрутка p95", "мс", lambda r: pct(r["long"]["frame_ms"], 95), 2),
    Column("Щелчок p95", "мс", lambda r: pct(r["counter"]["click_ms"], 95)),
    Column("Процессор в покое", "%", lambda r: r["counter"]["idle_cpu_pct"]),
    Column("Файл", "МБ", lambda r: r["binary_bytes"] / 1e6),
]
CHOICE_COLUMNS = [
    Column("Файл", "МБ", lambda r: r["binary_bytes"] / 1e6),
    Column("Первый кадр", "мс", lambda r: r["first_frame_ms"], 0),
    Column("Память счётчика", "МБ", lambda r: r["counter"]["memory_kb"]["pss"] / 1024),
    Column("Видеопамять", "МБ", lambda r: r["counter"]["memory_kb"]["vram"] / 1024),
    Column("Прокрутка p50", "мс", lambda r: pct(r["long"]["frame_ms"], 50), 2),
    Column("Прокрутка p95", "мс", lambda r: pct(r["long"]["frame_ms"], 95), 2),
    Column("Анимация p50", "мс", lambda r: pct(r["anim500"]["frame_ms"], 50), 2),
    Column("Анимация p95", "мс", lambda r: pct(r["anim500"]["frame_ms"], 95), 2),
]

STYLE = """
:root{color-scheme:light;--bg:#fff;--fg:#111;--dim:#595959;--line:#d9d9d9;--bar:#bdbdbd;--green:#00703a}
@media (prefers-color-scheme:dark){:root:not([data-theme=light]){color-scheme:dark;--bg:#111;--fg:#f2f2f2;--dim:#a8a8a8;--line:#333;--bar:#5c5c5c;--green:#3ddc84}}
:root[data-theme=dark]{color-scheme:dark;--bg:#111;--fg:#f2f2f2;--dim:#a8a8a8;--line:#333;--bar:#5c5c5c;--green:#3ddc84}
*{box-sizing:border-box}
body{margin:0;background:var(--bg);color:var(--fg);font:16px/1.55 "Noto Sans",system-ui,sans-serif}
main,header{max-width:1180px;margin:0 auto;padding:0 24px}
header{display:flex;justify-content:space-between;align-items:baseline;gap:24px;padding-top:40px}
h1{font-size:32px;line-height:1.2;margin:0}
h2{font-size:23px;margin:56px 0 12px}
h3{font-size:17px;margin:32px 0 8px}
p,ul{max-width:760px}
li{margin:4px 0}
a{color:var(--green)}
code{font:14px "Noto Sans Mono",ui-monospace,monospace}
nav{display:flex;flex-wrap:wrap;gap:4px 20px;margin-top:20px}
button{font:inherit;font-size:14px;color:var(--fg);background:none;border:1px solid var(--dim);border-radius:4px;padding:4px 12px;white-space:nowrap}
.dim,small,caption{color:var(--dim)}
.scroll{overflow-x:auto;margin:16px 0 28px}
table{border-collapse:collapse;width:100%;font-size:14px}
caption{text-align:left;padding-bottom:8px}
th,td{padding:7px 10px;border-bottom:1px solid var(--line);text-align:left;vertical-align:top;font-weight:400}
thead th{vertical-align:bottom;border-bottom:1px solid var(--dim);font-weight:600;line-height:1.3}
tbody th{white-space:nowrap}
.n{text-align:right;font-variant-numeric:tabular-nums}
small{display:block;font-size:11.5px;font-weight:400;white-space:nowrap}
b{font-weight:700}
.ours th,.ours td{color:var(--green)}
.ours th{font-weight:600}
td i{display:block;height:3px;margin:4px 0 0 auto;background:var(--bar)}
.ours i{background:var(--green)}
.gallery{display:grid;gap:28px;margin-top:20px}
figure{margin:0}
figure img{display:block;width:100%;height:auto;border:1px solid var(--line)}
figcaption{font-size:14px;margin-bottom:6px}
footer{margin:64px 0 40px;color:var(--dim);font-size:14px}
"""
SCRIPT = """
const root = document.documentElement, button = document.querySelector("#theme");
const dark = () => root.dataset.theme ? root.dataset.theme === "dark" : matchMedia("(prefers-color-scheme: dark)").matches;
const label = () => { button.textContent = dark() ? "@light" : "@dark"; };
button.addEventListener("click", () => { root.dataset.theme = dark() ? "light" : "dark"; label(); });
label();
"""
STATUS = {"correct": "верно", "minor": "мелкие отличия", "broken": "сломано", "out-of-scope": "вне рамок"}
GROUPS = {"basic": "Базовые", "screens": "Типичные экраны", "components": "Компоненты", "heldout": "Компоненты, отложенные"}


def gallery_images():
    from PIL import Image
    for kind in ("working", "held-out"):
        for sheet in sorted((ROOT / "tests/out" / kind / "sheets").glob("*/*.png")):
            image = Image.open(sheet).convert("RGB")
            # The first picture of the page: reference, palmor, difference
            image = image.crop((0, 0, image.width, min(700, image.height)))
            image = image.resize((1508, round(image.height * 1508 / image.width)), Image.LANCZOS)
            path = REPORT / "gallery" / sheet.parent.name / (sheet.stem + ".jpg")
            path.parent.mkdir(parents=True, exist_ok=True)
            image.save(path, quality=82, optimize=True)


def compatibility():
    held_out = [{**p, "group": "heldout"} for p in load("visual-heldout.json") or []]
    pages = (load("visual.json") or []) + held_out
    wpt, base = load("wpt.json"), load("wpt-baseline.json")
    counts = {}
    for p in pages:
        counts.setdefault(p["group"], {}).setdefault(p["status"], []).append(p["id"])
    rows = "".join(
        f'<tr><th scope="row">{tr(GROUPS.get(g, g))}</th>' + "".join(f'<td class="n">{len(c.get(s, []))}</td>' for s in STATUS) + "</tr>"
        for g, c in counts.items())
    out = (f'<div class="scroll"><table><caption>{tr("Страницы, сравнённые с Chromium")}</caption><thead><tr><th scope="col">{tr("Набор")}</th>'
           + "".join(f'<th scope="col" class="n">{tr(s)}</th>' for s in STATUS.values()) + f"</tr></thead><tbody>{rows}</tbody></table></div>")
    if wpt and base:
        done, total, percent, old = (number(x, 0) for x in (
            wpt["passed"], wpt["total"], 100 * wpt["passed"] / wpt["total"], base["passed"]))
        if LANG == "en":
            out += (f"<p>Web Platform Tests, the part about CSS: palmor passes {done} of {total} ({percent}&nbsp;%), "
                    f"the original Blitz {old}.</p>")
        else:
            out += (f"<p>Web Platform Tests, часть про CSS: проходит {done} из {total} ({percent}&nbsp;%), "
                    f"у исходного Blitz {old}.</p>")
    figures = []
    for p in pages:
        image = REPORT / "gallery" / f"{p['id']}.jpg"
        if image.exists():
            name = html.escape(p["id"])
            figures.append(f'<figure><figcaption>{name} <span class="dim">— {tr(STATUS[p["status"]])}</span></figcaption>'
                           f'<img src="gallery/{name}.jpg" alt="{name}: {tr("Chromium, palmor и разница")}" width="1508" height="350" loading="lazy"></figure>')
    return out, "".join(figures), counts


def ratio(a, b):
    return number(a / b, 1 if a / b < 10 else 0)


def build(lang):
    global LANG
    LANG = lang
    times, rows = frameworks()
    raw, languages = language_rows()
    optimisation = (load("optimisation.json") or {"variants": {}})["variants"]
    steps = {k: optimisation[k] for k in STEPS if k in optimisation}
    choices = {k: optimisation[k] for k in CHOICES if k in optimisation}
    ours = ("palmor-js", "palmor-rust", "palmor-list", "palmor-rust-list")
    compat, gallery, counts = compatibility()
    text = (ROOT / f"bench/report-text.{LANG}.html").read_text()

    def value(column, key, source=None):
        return column.cells({key: (source or rows)[key]})[key][0]

    machine = times.get("machine", {})
    calls = [x for run in raw.get("palmor_call_us", []) for x in run]
    parts = {
        "style": STYLE, "script": SCRIPT.replace("@light", tr("Светлая тема")).replace("@dark", tr("Тёмная тема")),
        "counter": table("Счётчик", having(rows, "counter"), COUNTER, NAMES, ours),
        "todo": table("TodoMVC, 12 задач", having(rows, "todo"), TODO, NAMES, ours),
        "table": table("Таблица на 10&nbsp;000 строк: кадры во время прокрутки", having(rows, "table"), TABLE, NAMES, ours),
        "anim": table("Анимация 500 элементов", having(rows, "anim"), ANIM, NAMES, ours),
        "languages": table("Пять задач на разных языках", languages, LANG_COLUMNS, LANGUAGES, ours, first="Язык"),
        "steps": table("Шаги по порядку, каждый включает предыдущие", steps, STEP_COLUMNS, STEPS, ("after",), first="После шага"),
        "targets": table("Цели этапа", {k: steps[k] for k in ("before", "after") if k in steps}, TARGET_COLUMNS,
                         {"before": "До", "after": "После"}, ("after",), first=""),
        "choices": table("Варианты сборки (после шага «Списки детей не пересоздаются»)", choices, CHOICE_COLUMNS, CHOICES,
                         ("step6",), first="Вариант"),
        "compat": compat, "gallery": gallery,
        "call": number(median(calls), 1),
        "machine": html.escape("; ".join(filter(None, [
            machine.get("cpu"), f"{machine.get('ram_kb', 0) / 2**20:.0f} {tr('ГБ памяти')}", machine.get("gpu"), machine.get("os"),
            "Linux " + machine.get("kernel", ""), "Mesa " + machine.get("mesa", ""), machine.get("rustc")]))),
        "versions": html.escape("; ".join((raw.get("versions") or {}).values())),
        "date": machine.get("date", ""),
        "runs": str(times.get("runs", "")),
    }

    # {{ratio:anim.cpu:tauri/palmor-js}}, {{value:counter.0:palmor-js}}: numbers inside the text
    tables = {"counter": COUNTER, "todo": TODO, "table": TABLE, "anim": ANIM}

    def inline(match):
        kind, where, keys = match[1], match[2], match[3]
        name, index = where.split(".")
        if name == "steps":
            get = lambda key: value(STEP_COLUMNS[int(index)], key, steps)
            column = STEP_COLUMNS[int(index)]
        elif name == "lang":
            get = lambda key: value(LANG_COLUMNS[int(index)], key, languages)
            column = LANG_COLUMNS[int(index)]
        else:
            get = lambda key: value(tables[name][int(index)], key)
            column = tables[name][int(index)]
        if kind == "ratio":
            a, b = keys.split("/")
            return ratio(get(a), get(b))
        return number(get(keys), column.digits)

    def fill(source):
        source = re.sub(r"\{\{(ratio|value):([\w.]+):([\w/-]+)\}\}", inline, source)
        return re.sub(r"\{\{(\w+)\}\}", lambda m: parts[m[1]], source)

    REPORT.mkdir(exist_ok=True)
    page = fill(text)
    if LANG == "en":
        assert not (left := re.findall(r"[а-яА-ЯёЁ][^<]*", page.replace("Русский", ""))), f"not translated: {left[:5]}"
        (REPORT / "index.html").write_text(page)
        return
    (REPORT / "ru.html").write_text(page)

    # README: the parts between <!-- name --> and <!-- /name -->
    short = [COUNTER[i] for i in (0, 1, 2, 4, 6)]
    heavy = [TABLE[0], TABLE[2], TABLE[3], TABLE[5], ANIM[3], ANIM[5]]
    heavy = [Column(t, c.unit, c.get, c.digits) for t, c in zip(
        ["Таблица: память", "Таблица: первый кадр", "Таблица: обновление", "Таблица: прокрутка p95", "Анимация: кадр p95",
         "Анимация: процессор"], heavy)]
    blocks = {
        "counter": markdown(having(rows, "counter"), short, NAMES, "Счётчик"),
        "heavy": markdown(rows, heavy, NAMES, "Тяжёлые экраны"),
        "languages": markdown(languages, LANG_COLUMNS, LANGUAGES, "Язык"),
        "steps": markdown(steps, STEP_COLUMNS, STEPS, "После шага"),
        "choices": markdown(choices, CHOICE_COLUMNS, CHOICES, "Вариант"),
    }
    for path in (ROOT / "docs/PROGRESS.md",):
        text = path.read_text()
        for name, block in blocks.items():
            text = re.sub(rf"(<!-- {name} -->\n).*?(<!-- /{name} -->)", lambda m: f"{m[1]}\n{block}\n\n{m[2]}", text, flags=re.S)
        for m in set(re.findall(r"<!-- = (.*?) -->", text)):
            shown = re.sub(r"(ratio|value):([\w.]+):([\w/-]+)", inline, m)
            text = re.sub(rf"<!-- = {re.escape(m)} -->[^<]*<!-- / -->", f"<!-- = {m} -->{shown}<!-- / -->", text)
        path.write_text(text)


if __name__ == "__main__":
    if "--gallery" in sys.argv:
        gallery_images()
    build("en")
    build("ru")
