// Bundles the same app for React and for Preact (through preact/compat)
import { build } from "esbuild";

const common = { entryPoints: ["app.jsx"], bundle: true, minify: true, format: "esm", target: "es2022", jsx: "automatic", external: ["palmor"], legalComments: "inline", define: { "process.env.NODE_ENV": '"production"' } };
await build({ ...common, outfile: "../ui/react.js" });
await build({
  ...common,
  outfile: "../ui/preact.js",
  alias: { react: "preact/compat", "react-dom/client": "preact/compat/client", "react/jsx-runtime": "preact/jsx-runtime" },
});
