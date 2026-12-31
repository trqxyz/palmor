// Compares palmor with Chromium (the reference) and Firefox (the natural noise).
//
//   node tests/visual/run.mjs [--only text] [--held-out] [--fresh] [--no-build]
//
// Steps of a page (page.json next to page.html): wait ms, hover/click selector or [x, y], down, up,
// type, press, wheel [dx, dy], eval, shot name, and { expect: code, is: value }.
// Pictures of the browsers are cached in .cache/visual until the page changes.
import { chromium, firefox } from "playwright";
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { basename, dirname, extname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";
import { compare, sheet } from "./compare.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, "../..");
const pagesDir = join(root, "tests/pages");
const args = process.argv.slice(2);
const flag = (name) => args.includes(name);
const only = args.includes("--only") ? args[args.indexOf("--only") + 1] : "";
const heldOut = flag("--held-out");
const outDir = join(root, "tests/out", heldOut ? "held-out" : "working");
const WIDTH = 1000, HEIGHT = 700;

// All visible elements in document order. Runs in all three engines.
const measure = `Array.from(document.body.querySelectorAll("*")).filter((e) => !/^(SCRIPT|STYLE|OPTION|BR|WBR|SOURCE|COL|COLGROUP)$/i.test(e.tagName) && !e.parentElement.closest("svg")).map((e) => {
  const r = e.getBoundingClientRect(), c = typeof e.className === "string" ? e.className.split(" ")[0] : "";
  return [e.tagName.toLowerCase() + (e.id ? "#" + e.id : c ? "." + c : ""), r.x, r.y, r.width, r.height];
}).filter((r) => r[2] < 1400 && r[2] > -700).slice(0, 3000)`;

function pages() {
  const list = [];
  if (!heldOut) {
    for (const group of ["basic", "screens"]) {
      for (const file of readdirSync(join(pagesDir, group)).filter((f) => f.endsWith(".html")).sort()) {
        const json = join(pagesDir, group, file.replace(".html", ".json"));
        const steps = existsSync(json) ? JSON.parse(readFileSync(json)).steps : [{ wait: 100 }, { shot: "page" }];
        list.push({ id: `${group}/${basename(file, ".html")}`, group, dir: pagesDir, page: `${group}/${file}`, steps });
      }
    }
  }
  const group = heldOut ? "heldout" : "working";
  for (const c of JSON.parse(readFileSync(join(pagesDir, "components/components.json"))).filter((c) => c.group === group)) {
    const dir = join(pagesDir, "components/dist", group, c.id);
    // Not a whole second: timers and animations of the page change at such moments
    list.push({ id: `components/${c.id}`, group: "components", library: c.library, dir, page: "index.html", steps: c.steps ?? [{ wait: 900 }, { shot: "page" }] });
  }
  return list.filter((p) => p.id.includes(only));
}

const types = { ".html": "text/html", ".css": "text/css", ".js": "text/javascript", ".svg": "image/svg+xml", ".png": "image/png", ".jpg": "image/jpeg", ".webp": "image/webp", ".woff2": "font/woff2" };
function serve(list) {
  const dirs = new Map(list.map((p) => [p.id.replaceAll("/", "_"), p.dir]));
  const server = createServer((req, res) => {
    const [, id, ...rest] = decodeURIComponent(new URL(req.url, "http://x").pathname).split("/");
    const file = join(dirs.get(id) ?? "/nonexistent", rest.join("/"));
    if (!existsSync(file) || !statSync(file).isFile()) return res.writeHead(404).end();
    res.writeHead(200, { "content-type": types[extname(file)] ?? "application/octet-stream" }).end(readFileSync(file));
  });
  return new Promise((ok) => server.listen(0, "127.0.0.1", () => ok(server)));
}

// Moves timers, requestAnimationFrame (page.clock) and CSS animations by the same time
const advance = `(ms) => { for (const a of document.getAnimations()) {
  if (a.__t === undefined) { a.pause(); a.__t = 0; }
  a.__t += ms; const end = a.effect.getComputedTiming().endTime;
  if (a.__t >= end) a.finish(); else a.currentTime = a.__t; } }`;

async function runInBrowser(browser, p, origin, out) {
  const page = await browser.newPage({ viewport: { width: WIDTH, height: HEIGHT }, deviceScaleFactor: 1, reducedMotion: "no-preference", colorScheme: "light" });
  const result = { rects: {}, checks: [], errors: [], failure: null };
  page.on("pageerror", (e) => result.errors.push(String(e)));
  let mouse = [0, 0];
  const point = async (v) => {
    if (typeof v !== "string") return v;
    const e = page.locator(v).first();
    await e.evaluate((n) => n.scrollIntoViewIfNeeded?.());
    return e.evaluate((n) => { const r = n.getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; });
  };
  const wait = async (ms) => {
    // In frames, so that animations started by timers begin at the right moment
    for (let left = ms; left > 0; left -= 50) {
      const step = Math.min(left, 50);
      await page.evaluate(`(${advance})(${step})`);
      await page.clock.runFor(step);
    }
  };
  try {
    // The clock stands still while the page loads, or a slow start would run timers too early
    await page.clock.install({ time: new Date("2026-01-01T12:00:00") });
    await page.clock.pauseAt(new Date("2026-01-01T12:00:01"));
    await page.goto(`${origin}/${p.id.replaceAll("/", "_")}/${p.page}`);
    await page.evaluate(() => document.fonts.ready.then(() => 0));
    await page.evaluate(`document.getAnimations().forEach((a) => { a.pause(); a.currentTime = 0; a.__t = 0; })`);
    await wait(50);
    for (const step of p.steps) {
      const [name, value] = Object.entries(step)[0];
      if (name === "wait") await wait(value);
      else if (name === "hover") await page.mouse.move(...(mouse = await point(value)));
      else if (name === "click") await page.mouse.click(...(mouse = await point(value)));
      else if (name === "down") await page.mouse.down();
      else if (name === "up") await page.mouse.up();
      else if (name === "type") await page.keyboard.type(value);
      else if (name === "press") await page.keyboard.press(value);
      else if (name === "wheel") { await page.mouse.wheel(...value); await new Promise((r) => setTimeout(r, 400)); }
      else if (name === "eval") await page.evaluate(`${value}; 0`);
      else if (name === "expect") result.checks.push({ code: value, got: await page.evaluate(value).catch((e) => String(e)) });
      else if (name === "shot") {
        await page.screenshot({ path: join(out, `${value}.png`), caret: "hide", animations: "allow" });
        result.rects[value] = await page.evaluate(measure);
      } else throw new Error(`unknown step ${name}`);
      await page.evaluate(`(${advance})(0)`);
    }
  } catch (e) {
    result.failure = String(e);
  }
  await page.close();
  writeFileSync(join(out, "result.json"), JSON.stringify(result));
}

function hash(p) {
  const h = createHash("sha256").update(JSON.stringify([p.steps, measure, advance, WIDTH, HEIGHT]) + readFileSync(join(p.dir, p.page)));
  const extra = p.group === "components" ? [...readdirSync(p.dir).map((f) => join(p.dir, f)), fileURLToPath(import.meta.url)] : [join(pagesDir, "base.css"), fileURLToPath(import.meta.url)];
  for (const f of extra) h.update(readFileSync(f));
  return h.digest("hex").slice(0, 16);
}

const read = (file) => (existsSync(file) ? JSON.parse(readFileSync(file)) : { failure: "no result" });

async function main() {
  const list = pages();
  const dirFor = (engine, p) => join(engine === "palmor" ? outDir : join(root, ".cache/visual"), engine === "palmor" ? "palmor" : engine, p.id);

  // Browsers, only for pages that changed
  const server = await serve(list);
  const origin = `http://127.0.0.1:${server.address().port}`;
  const launch = {
    chromium: () => chromium.launch({ args: ["--disable-lcd-text", "--font-render-hinting=none", "--force-color-profile=srgb"] }),
    firefox: () => firefox.launch({ firefoxUserPrefs: { "gfx.text.disable-aa": false, "layout.css.devPixelsPerPx": "1.0" } }),
  };
  await Promise.all(Object.entries(launch).map(async ([name, start]) => {
    const todo = list.filter((p) => {
      const stamp = join(dirFor(name, p), "hash");
      return flag("--fresh") || !existsSync(stamp) || readFileSync(stamp, "utf8") !== hash(p);
    });
    if (!todo.length) return;
    const browser = await start();
    await Promise.all(Array.from({ length: 3 }, async () => {
      for (let p; (p = todo.shift()); ) {
        const out = dirFor(name, p);
        rmSync(out, { recursive: true, force: true });
        mkdirSync(out, { recursive: true });
        await runInBrowser(browser, p, origin, out);
        writeFileSync(join(out, "hash"), hash(p));
      }
    }));
    await browser.close();
  }));
  server.close();

  // palmor
  if (!flag("--no-build")) execFileSync("cargo", ["build", "-q", "--profile", "quick", "-p", "shot", "--features", "palmor/webgl"], { cwd: root, stdio: "inherit" });
  const jobs = list.map((p) => ({ page: p.page, dir: p.dir, out: dirFor("palmor", p), width: WIDTH, height: HEIGHT, steps: p.steps, measure }));
  for (const job of jobs) rmSync(job.out, { recursive: true, force: true });
  mkdirSync(outDir, { recursive: true });
  writeFileSync(join(outDir, "jobs.json"), JSON.stringify(jobs));
  execFileSync(join(root, "target/quick/shot"), [join(outDir, "jobs.json")], { stdio: ["ignore", "ignore", heldOut ? "ignore" : "inherit"] });

  // Compare
  const notes = read(join(here, "notes.json"));
  const results = list.map((p) => {
    const dirs = { chromium: dirFor("chromium", p), firefox: dirFor("firefox", p), palmor: dirFor("palmor", p) };
    const r = compare(p, dirs, notes[p.id]);
    sheet(p, dirs, join(outDir, "sheets"));
    return r;
  });
  if (!only) writeFileSync(join(root, "bench/results", heldOut ? "visual-heldout.json" : "visual.json"), JSON.stringify(results, null, 1));
  const mark = { correct: "✓", minor: "~", broken: "✗", "out-of-scope": "-" };
  for (const r of results) {
    console.log(`${mark[r.status]} ${r.id.padEnd(44)} pixels ${r.pixels.toFixed(2).padStart(6)}% (noise ${r.noise.toFixed(2).padStart(5)}%)  tile ${String(Math.round(r.tile)).padStart(3)}% (${Math.round(r.tileNoise)})  moved ${r.moved}/${r.elements} (${r.movedNoise})  ${r.reasons.join("; ")}`.slice(0, 330));
  }
  for (const group of ["basic", "screens", "components"]) {
    const of = results.filter((r) => r.group === group);
    const n = (s) => of.filter((r) => r.status === s).length;
    if (of.length) console.log(`${group}: ${of.length} pages, correct ${n("correct")}, minor ${n("minor")}, broken ${n("broken")}, out of scope ${n("out-of-scope")}`);
  }
  console.log(`pictures: ${relative(process.cwd(), join(outDir, "sheets"))}`);
}
await main();
