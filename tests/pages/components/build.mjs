// Builds every component demo into dist/<id>.html with its script and styles.
// `node build.mjs held-out` also builds the held-out group.
import { build } from "vite";
import react from "@vitejs/plugin-react";
import tailwind from "@tailwindcss/vite";
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync, cpSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const all = JSON.parse(readFileSync(join(here, "components.json")));
const group = process.argv[2] === "held-out" ? "heldout" : "working";
const items = all.filter((c) => c.group === group);
const out = join(here, "dist", group);
const entries = join(here, ".entries");
rmSync(entries, { recursive: true, force: true });
mkdirSync(entries, { recursive: true });

const root = (id) => id.match(/\/src\/([^/]+)\//)?.[1];
const plugin = {
  name: "library-sources",
  enforce: "pre",
  resolveId(source, importer) {
    if (source.startsWith("@/") && importer) return this.resolve(join(here, "src", root(importer), source.slice(2)), importer, { skipSelf: true });
    // The demos come from Next.js sites: the few parts they use are replaced by plain elements
    const shim = { "next/link": "link.tsx", "next/image": "image.tsx", "next-themes": "themes.ts" }[source];
    if (shim) return join(here, "shims", shim);
  },
  // No network in the tests: remote pictures become local ones
  transform(code, id) {
    if (!id.includes("/src/") || !/\.tsx?$/.test(id)) return;
    return code
      .replace(/https:\/\/avatar\.vercel\.sh\/[\w./-]+/g, "./avatar.svg")
      .replace(/https?:\/\/[^"'`\s)]+\.(?:jpe?g|png|webp|avif)[^"'`\s)]*|https:\/\/(?:images\.|cdn\.|picsum\.)[^"'`\s)]+/g, "./photo.jpg");
  },
};

for (const c of items) {
  writeFileSync(join(entries, `${c.id}.tsx`), `
import "../src/${c.library}/globals.css";
import { createRoot } from "react-dom/client";
import * as Module from "../src/${c.entry}";
const all = Module as Record<string, any>;
const Demo = all.default ?? Object.values(all).find((v) => typeof v === "function");
createRoot(document.getElementById("root")!).render(<Demo />);
`);
  await build({
    root: here,
    configFile: false,
    logLevel: "error",
    base: "./",
    define: { "process.env.NODE_ENV": '"production"' },
    plugins: [plugin, react(), tailwind()],
    build: {
      outDir: join(out, c.id),
      emptyOutDir: true,
      copyPublicDir: false,
      modulePreload: false,
      chunkSizeWarningLimit: 5000,
      rollupOptions: { input: join(entries, `${c.id}.tsx`), output: { entryFileNames: "app.js", inlineDynamicImports: true, assetFileNames: "[name][extname]" } },
    },
  });
  const css = [c.id, "globals", "style"].map((n) => `${n}.css`).find((n) => existsSync(join(out, c.id, n)));
  cpSync(join(here, "public"), join(out, c.id), { recursive: true });
  writeFileSync(join(out, c.id, "index.html"), `<!doctype html>
<html lang="en">
<meta charset="utf-8">
<title>${c.id}</title>
<link rel="stylesheet" href="${css}">
<style>
  @font-face { font-family: Inter; src: url(inter.woff2); font-weight: 100 900; }
  :root { --font-sans: Inter, sans-serif; --font-geist-sans: Inter, sans-serif; }
  body { margin: 0; font-family: Inter, sans-serif; }
  #root { min-height: 600px; display: flex; align-items: center; justify-content: center; position: relative; padding: 24px; box-sizing: border-box; }
</style>
<div id="root"></div>
<script type="module" src="app.js"></script>
`);
  console.log("built", c.id);
}
rmSync(entries, { recursive: true, force: true });
