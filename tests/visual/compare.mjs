// The rules that decide the status of a page. They were written before the first run.
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import pixelmatch from "pixelmatch";
import { PNG } from "pngjs";

const TILE = 40;
const png = (file) => (existsSync(file) ? PNG.sync.read(readFileSync(file)) : null);
const json = (file) => (existsSync(file) ? JSON.parse(readFileSync(file)) : { failure: "no result", rects: {}, checks: [], errors: [] });

/** Share of differing pixels in the picture and in its worst tile. Antialiasing is not counted. */
function pixels(a, b) {
  if (!a || !b || a.width !== b.width || a.height !== b.height) return { share: 100, tile: 100 };
  const { width, height } = a;
  const diff = new PNG({ width, height });
  const count = pixelmatch(a.data, b.data, diff.data, width, height, { threshold: 0.15, diffMask: true });
  const tiles = new Map();
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const i = (y * width + x) * 4;
      if (!diff.data[i + 3] || diff.data[i + 1] !== 0) continue; // red is a difference, yellow antialiasing
      const key = ((y / TILE) | 0) * 1000 + ((x / TILE) | 0);
      tiles.set(key, (tiles.get(key) ?? 0) + 1);
    }
  }
  const [key, worst] = [...tiles].sort((p, q) => q[1] - p[1])[0] ?? [0, 0];
  return { share: (100 * count) / (width * height), tile: (100 * worst) / (TILE * TILE), at: [(key % 1000) * TILE, ((key / 1000) | 0) * TILE] };
}

/** Elements that are more than 2 px away from their place or size in the reference */
function moved(reference, other) {
  if (reference.length !== other.length) return { moved: Math.max(1, Math.abs(reference.length - other.length)), total: reference.length, first: `${other.length} elements instead of ${reference.length}` };
  let count = 0, first;
  reference.forEach((r, i) => {
    const o = other[i];
    if (r[3] === 0 && r[4] === 0 && o[3] === 0 && o[4] === 0) return;
    const off = [1, 2, 3, 4].map((k) => o[k] - r[k]);
    if (off.every((d) => Math.abs(d) <= 2)) return;
    count++;
    first ??= `${r[0]} ${["x", "y", "w", "h"].map((n, k) => (Math.abs(off[k]) > 2 ? `${n}${off[k] > 0 ? "+" : ""}${off[k].toFixed(1)}` : "")).filter(Boolean).join(" ")}`;
  });
  return { moved: count, total: reference.length, first };
}

/** How much is drawn inside a rectangle: the mean distance from its most common brightness */
function ink(img, [, x, y, w, h]) {
  const [x0, y0, x1, y1] = [x, y, x + w, y + h].map(Math.round);
  if (x0 < 0 || y0 < 0 || x1 > img.width || y1 > img.height) return null;
  const histogram = new Uint32Array(256);
  for (let j = y0; j < y1; j++) for (let i = x0; i < x1; i++) {
    const k = (j * img.width + i) * 4;
    histogram[Math.round(0.3 * img.data[k] + 0.59 * img.data[k + 1] + 0.11 * img.data[k + 2])]++;
  }
  const common = histogram.indexOf(Math.max(...histogram));
  return histogram.reduce((sum, count, v) => sum + count * Math.abs(v - common), 0) / ((x1 - x0) * (y1 - y0));
}

/** Small elements (icons, letters, buttons) whose content is missing, or there when it should not be */
function missing(c, o, reference, other) {
  if (!c || !o || reference.length !== other.length) return [];
  return reference.flatMap((r, i) => {
    const small = (e) => e[3] >= 6 && e[4] >= 6 && e[3] * e[4] <= 40000;
    if (!small(r) || !small(other[i])) return [];
    const [a, b] = [ink(c, r), ink(o, other[i])];
    if (a === null || b === null || Math.max(a, b) < 3) return [];
    return b < a / 2 || a < b / 2 ? [r[0]] : [];
  });
}

export function compare(page, dirs, note = {}) {
  const result = Object.fromEntries(Object.entries(dirs).map(([k, d]) => [k, json(join(d, "result.json"))]));
  const out = { id: page.id, group: page.group, status: "correct", pixels: 0, noise: 0, tile: 0, tileNoise: 0, moved: 0, movedNoise: 0, elements: 0, checks: 0, checksPassed: 0, reasons: [] };
  let broken = false, minor = false;
  for (const step of page.steps.filter((s) => s.shot)) {
    const [c, f, p] = ["chromium", "firefox", "palmor"].map((e) => png(join(dirs[e], `${step.shot}.png`)));
    const ours = pixels(c, p), noise = pixels(c, f);
    const geometry = moved(result.chromium.rects?.[step.shot] ?? [], result.palmor.rects?.[step.shot] ?? []);
    const geometryNoise = moved(result.chromium.rects?.[step.shot] ?? [], result.firefox.rects?.[step.shot] ?? []);
    if (ours.share > out.pixels) [out.pixels, out.noise] = [ours.share, noise.share];
    if (ours.tile > out.tile) [out.tile, out.tileNoise] = [ours.tile, noise.tile];
    const lost = missing(c, p, result.chromium.rects?.[step.shot] ?? [], result.palmor.rects?.[step.shot] ?? []);
    const lostNoise = missing(c, f, result.chromium.rects?.[step.shot] ?? [], result.firefox.rects?.[step.shot] ?? []);
    if (lost.length > lostNoise.length) { minor = true; if (lost.length > 0.2 * (result.chromium.rects?.[step.shot]?.length ?? 0)) broken = true; out.reasons.push(`${step.shot}: content differs in ${lost.length}: ${[...new Set(lost)].slice(0, 3)}`); }
    if (geometry.moved >= out.moved) [out.moved, out.movedNoise, out.elements] = [geometry.moved, geometryNoise.moved, geometry.total];
    if (ours.share > Math.max(10, 3 * noise.share)) { broken = true; out.reasons.push(`${step.shot}: ${ours.share.toFixed(1)}% of pixels differ`); }
    else if (ours.share > Math.max(1, 1.5 * noise.share)) { minor = true; out.reasons.push(`${step.shot}: ${ours.share.toFixed(1)}% of pixels differ`); }
    if (ours.tile > Math.max(35, 1.2 * noise.tile)) { minor = true; out.reasons.push(`${step.shot}: spot at ${ours.at}`); }
    if (geometry.moved > Math.max(0.2 * geometry.total, 2 * geometryNoise.moved)) { broken = true; out.reasons.push(`${step.shot}: ${geometry.moved} moved, first ${geometry.first}`); }
    else if (geometry.moved > geometryNoise.moved) { minor = true; out.reasons.push(`${step.shot}: ${geometry.moved} moved, first ${geometry.first}`); }
  }
  // The expected value is confirmed by Chromium: a check that fails there is a wrong check
  page.steps.filter((s) => "expect" in s).forEach((step, i) => {
    const want = JSON.stringify(step.is), got = result.palmor.checks?.[i];
    out.checks++;
    if (JSON.stringify(result.chromium.checks?.[i]?.got) !== want) out.reasons.push(`WRONG TEST ${step.expect}: Chromium gives ${JSON.stringify(result.chromium.checks?.[i]?.got)}`);
    if (got && JSON.stringify(got.got) === want) out.checksPassed++;
    else { broken = true; out.reasons.push(`${step.expect} is ${JSON.stringify(got?.got ?? got?.error)}, not ${want}`); }
  });
  if (result.palmor.failure) { broken = true; out.reasons.unshift(result.palmor.failure); }
  if (result.palmor.errors?.length && !result.chromium.errors?.length) { broken = true; out.reasons.unshift(result.palmor.errors[0].split("\n")[0]); }
  if (result.chromium.failure) out.reasons.unshift(`WRONG TEST: ${result.chromium.failure}`);
  out.status = broken ? "broken" : minor ? "minor" : "correct";
  // notes.json explains a page. It can only make the status worse, or mark WebGL as out of scope.
  if (note.status === "broken" || note.status === "out-of-scope" || (note.status === "minor" && out.status === "correct")) out.status = note.status;
  if (note.reason) out.note = note.reason;
  return out;
}

/** One picture per page: reference | palmor | difference, a row for every shot */
export function sheet(page, dirs, outDir) {
  const rows = page.steps.filter((s) => s.shot).map((s) => {
    const c = png(join(dirs.chromium, `${s.shot}.png`)), p = png(join(dirs.palmor, `${s.shot}.png`));
    if (!c || !p) return null;
    const d = new PNG({ width: c.width, height: c.height });
    pixelmatch(c.data, p.data, d.data, c.width, c.height, { threshold: 0.15, alpha: 0.15 });
    return [c, p, d];
  }).filter(Boolean);
  if (!rows.length) return;
  const gap = 8, { width: w, height: h } = rows[0][0];
  const out = new PNG({ width: 3 * w + 2 * gap, height: rows.length * (h + gap) - gap });
  out.data.fill(120);
  for (let i = 3; i < out.data.length; i += 4) out.data[i] = 255;
  rows.forEach((row, y) => row.forEach((img, x) => PNG.bitblt(img, out, 0, 0, w, h, x * (w + gap), y * (h + gap))));
  const file = join(outDir, `${page.id}.png`);
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(file, PNG.sync.write(out, { deflateLevel: 3 }));
}
