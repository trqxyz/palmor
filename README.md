# palmor

Lightweight desktop apps with HTML and CSS. The logic is JavaScript, Rust, or both. No WebView and no bundled Chromium: pages are drawn by our own engine, based on [Blitz](https://github.com/DioxusLabs/blitz).

## Quick start

Tested on Linux with Wayland. You need Rust 1.96 or newer, a C compiler, `pkg-config`, `fontconfig` and `libxkbcommon`.

```sh
git clone https://github.com/trqxyz/palmor
cd palmor
cargo run --release -p counter --bin counter-js     # logic in JavaScript
cargo run --release -p counter --bin counter-rust   # the same page, logic in Rust
```

The first build takes a few minutes. For development, `cargo run` without `--release` is handier: the page is read from disk, and the window reloads by itself when you edit files in `ui/`.

More examples: [`examples/todomvc`](examples/todomvc) (one app in three versions), [`examples/frameworks`](examples/frameworks) (React and other libraries), [`examples/page`](examples/page) (open any HTML file: `cargo run --release -p page -- file.html`).

## What the code looks like

The page, `ui/index.html`:

```html
<output id="value">0</output>
<button id="add">Add one</button>
```

**Logic in JavaScript**, `ui/counter.js`:

```js
let n = 0;
document.querySelector("#add").addEventListener("click", () => {
  document.querySelector("#value").textContent = ++n;
});
```

```rust
use palmor::{App, Window, assets};

fn main() -> Result<(), palmor::Error> {
    App::new("com.example.counter")
        .window(Window::new("Counter").size(420, 300))
        .assets(assets!("ui"))
        .script("counter.js")
        .run()
}
```

**Logic in Rust**, without JavaScript:

```rust
use palmor::{App, Window, assets};

fn main() -> Result<(), palmor::Error> {
    let mut n = 0;
    App::new("com.example.counter")
        .window(Window::new("Counter").size(420, 300))
        .assets(assets!("ui"))
        .on("#add", "click", move |cx| {
            n += 1;
            cx.query("#value").set_text(n);
        })
        .run()
}
```

**Both**: a Rust function that the page calls.

```rust
#[palmor::command]
fn add(a: f64, b: f64) -> f64 {
    a + b
}
// App::new(…).commands(palmor::commands![add])
```

```js
import { invoke } from "palmor";
const sum = await invoke("add", { a: 1, b: 2 });
```

Commands run on other threads and do not block the window. The page has no access to files, the network or other programs until `App::permissions` allows it.

### Long lists

`list` creates only the rows in view, so 10,000 rows cost about as much as 30. All rows must have the same height.

```js
import { list } from "palmor";

const rows = list(document.querySelector("#rows"), {
  count: items.length,
  row(i, el = document.createElement("li")) { // `el` is a row that went out of view
    el.textContent = items[i].name;
    return el;
  },
});
rows.refresh(); // after the data has changed
```

In Rust: `cx.query("#rows").list(10_000, |i| format!("<li>Item {i}</li>"))`.

### Your own app

The simplest way is a new folder in `examples/`: it becomes part of the build at once. For a separate project, point to `crates/palmor` and copy the `[patch.crates-io]` section of this repository's [`Cargo.toml`](Cargo.toml) into yours: palmor uses fixed versions of several libraries from `vendor/`.

### Cargo features

| Feature | Default | What it does |
|---|:-:|---|
| `js` | yes | JavaScript. Without it there is no JS engine in the binary at all |
| `cpu` | yes | Drawing on the CPU: less memory, faster start |
| `gpu` | no | Drawing on the GPU |
| `accessibility` | yes | Screen readers |
| `http` | no | `fetch`, images and styles from the network |

## Benchmarks

Lower is better. palmor is green.

<!-- stats-picture -->
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/stats-dark.png">
  <img alt="Simple app (memory, MB, start, ms, size with libraries, MB): palmor 24, 31, 22; Blitz 30, 37, 29; egui 34, 29, 9; GTK 4 37, 107, 60; Slint 39, 54, 20; Qt Quick 42, 69, 217; Flutter 68, 88, 80; Tauri 207, 170, 206; Electron 226, 175, 286. 10,000-row table and animation (table: memory, MB, table: update, ms, animation: cpu, %): egui 35, 4, 7; Slint 43, 4, 30; GTK 4 49, 4, 8; Qt Quick 53, 4, 58; Flutter 73, 11, 7; palmor 243, 78, 100; Blitz 248, 375, 100; Tauri 363, 48, 10; Electron 394, 54, 26." src="docs/images/stats-light.png">
</picture>

In the table, palmor, Blitz, Tauri and Electron keep all 10,000 rows in the page; the others create only the rows in view.

<!-- /stats-picture -->

### JavaScript and Rust

JavaScript runs in QuickJS, an interpreter without a JIT: it saves memory but computes much slower than V8 and Rust. That is enough for a user interface; move heavy computation into Rust commands.

<!-- languages-picture -->
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/languages-dark.png">
  <img alt="Computing speed (number loop, ms, sorting, ms, parsing json, ms): Go 12.4, 9.4, 1.0; C++ 12.4, 7.1, 1.5; JS in Node 12.9, 7.4, 0.7; Rust 13.9, 1.8, 0.3; Rust in palmor 13.9, 1.9, 0.3; JS in palmor 142.4, 12.6, 1.1; Python 180.2, 26.1, 0.8." src="docs/images/languages-light.png">
</picture>
<!-- /languages-picture -->

Detailed tables, the method, and what each optimisation gave (in Russian): [`report/index.html`](report/index.html). Open the report in a browser or in palmor itself: `cargo run --release -p page -- report/index.html`.

To repeat the measurements: `bench/run.sh`. The raw data is in [`bench/results`](bench/results), and `bench/images.py` draws the pictures from it.

## Limits

- Tested only on Linux with Wayland. Windows and macOS have not been tried.
- No Canvas 2D, WebGL, video, audio, Shadow DOM, Web Workers, 3D transforms or file inputs. Full list (in Russian): [docs/COMPAT.md](docs/COMPAT.md).
- Some pages look slightly different than in Chromium: [docs/KNOWN_ISSUES.md](docs/KNOWN_ISSUES.md) (in Russian).
- Bundle npm packages into one file, for example with Vite or esbuild.
- Large tables with every row in the page are heavy: 10,000 rows take more than 200 MB. Use `list` for them.
- The project is young and its API may change.

## Tests

```sh
cargo test --workspace                                   # palmor
cd engine && cargo test -p blitz-tests                   # the engine
cd tests/visual && npm ci && npx playwright install chromium firefox && node run.mjs   # pictures
tools/wpt.sh engine                                      # Web Platform Tests
```

## Thanks and licences

palmor stands on the work of the authors of [Blitz](https://github.com/DioxusLabs/blitz) (DioxusLabs), and of [Stylo](https://github.com/servo/stylo) (Servo and Mozilla), [Taffy](https://github.com/DioxusLabs/taffy), [Parley and Vello](https://github.com/linebender) (Linebender) and [QuickJS](https://bellard.org/quickjs/). The `engine/` folder contains Blitz with its full history and with ported pull requests; the list with their authors is in [docs/UPSTREAM.md](docs/UPSTREAM.md).

palmor's code: MIT or Apache-2.0, at your choice. Stylo and `selectors` are under MPL-2.0. Details: [docs/LICENSES.md](docs/LICENSES.md).
