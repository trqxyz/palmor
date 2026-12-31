// The constants of WebGL as a browser has them -> crates/palmor-js/src/js/webgl-constants.json
// node tools/webgl-constants.mjs   (needs the Playwright of tests/visual)
import { createRequire } from "node:module";
import { writeFileSync } from "node:fs";
const root = new URL("..", import.meta.url);
const { chromium } = createRequire(new URL("tests/visual/run.mjs", root))("playwright");
const browser = await chromium.launch();
const page = await browser.newPage();
const found = await page.evaluate(() => {
    const numbers = (c) => Object.fromEntries(Object.entries(Object.getOwnPropertyDescriptors(c)).filter(([k, d]) => typeof d.value === "number" && /^[A-Z]/.test(k)).map(([k, d]) => [k, d.value]));
    const methods = (c) => Object.entries(Object.getOwnPropertyDescriptors(c.prototype)).filter(([k, d]) => typeof d.value === "function" && k !== "constructor").map(([k]) => k).sort();
    const one = numbers(WebGLRenderingContext), two = numbers(WebGL2RenderingContext);
    for (const k in one) delete two[k];
    return { one, two, methods: [methods(WebGLRenderingContext), methods(WebGL2RenderingContext)] };
});
await browser.close();
if (process.argv[2] === "methods") console.log(JSON.stringify(found.methods));
else writeFileSync(new URL("crates/palmor-js/src/js/webgl-constants.json", root), JSON.stringify({ one: found.one, two: found.two }));
