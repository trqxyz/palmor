# palmor

English · [Русский](README.ru.md)

Lightweight desktop apps with HTML and CSS. The logic is JavaScript, Rust, or both. No WebView and no bundled Chromium: pages are drawn by our own engine, based on [Blitz](https://github.com/DioxusLabs/blitz).

<!-- headline -->
**24 MB of memory and a start in 32 ms**, next to 207 MB and 170 ms for Tauri, 226 MB and 175 ms for Electron.
<!-- /headline -->

<!-- stats -->
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/stats-dark.png">
  <img alt="Simple app (memory, MB, start, ms, size with libraries, MB): palmor 24, 32, 23; Blitz 30, 37, 29; egui 34, 29, 9; GTK 4 37, 107, 60; Slint 39, 54, 20; Qt Quick 42, 69, 217; Flutter 68, 88, 80; Tauri 207, 170, 206; Electron 226, 175, 286. Table of 10,000 rows (memory, MB, start, ms, update, ms): palmor, list 27, 40, 4; egui 35, 31, 4; Slint 43, 60, 4; GTK 4 49, 139, 4; Qt Quick 53, 78, 4; Flutter 73, 94, 11; palmor, all rows 243, 688, 78; Blitz 248, 663, 375; Tauri 363, 511, 48; Electron 394, 428, 54." src="docs/images/stats-light.png">
</picture>
<!-- /stats -->

<!-- note -->
Lower is better. Blitz, Tauri, Electron and “palmor, all rows” keep all 10,000 rows in the page; the others create only the rows in view. Tauri and Electron can do that too, with a JavaScript library.

Where palmor loses: it draws on the CPU, so 500 animated elements take 44 % of a core (Tauri 10 %, Electron 26 %).
<!-- /note -->

[Website and documentation](https://trqxyz.github.io/palmor/) · [All measurements and how they were made](https://trqxyz.github.io/palmor/report/)

![An issue tracker with 10,000 entries: scrolling, searching, opening an issue, switching to the dark theme](docs/images/demo.gif)

This is [`examples/issues`](examples/issues), about 100 lines of JavaScript, recorded in palmor.

**Early alpha for Linux with Wayland, macOS and Windows.** HTML and CSS with flexbox, grid, animations and transitions work, and so do forms, Canvas 2D, React and Preact, Rust commands, file dialogs, and hot reload. Sound, video and WebAssembly are optional. [What does not work yet](#limits).

[![CI](https://github.com/trqxyz/palmor/actions/workflows/ci.yml/badge.svg)](https://github.com/trqxyz/palmor/actions/workflows/ci.yml)

## Quick start

You need Rust 1.96 or newer and a C compiler. Linux also needs Wayland, `pkg-config`, `fontconfig` and `libxkbcommon`.

Make your own app:

```sh
cargo install --git https://github.com/trqxyz/palmor palmor-cli
palmor new my-app        # with --rust: no JavaScript
cd my-app
cargo run
```

Or try the examples. They are also ready to run in the [releases](https://github.com/trqxyz/palmor/releases).

```sh
git clone https://github.com/trqxyz/palmor
cd palmor
cargo run --release -p issues                       # the app in the picture
cargo run --release -p counter --bin counter-js     # the smallest app, logic in JavaScript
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

### Package it

`palmor build` makes the program as small as possible and puts packages into `dist/`: a `.deb` and a `.tar.gz` on Linux, an `.app` in a `.zip` on macOS, a `.zip` on Windows. The macOS app is not signed. `palmor check` runs the app without a window and reports errors.

If you do not start with `palmor new`, copy the `[patch.crates-io]` section of a new app into your `Cargo.toml`: palmor uses fixed versions of several libraries.

### Cargo features

| Feature | Default | What it does |
|---|:-:|---|
| `js` | yes | JavaScript. Without it there is no JS engine in the binary at all |
| `cpu` | yes | Drawing on the CPU: less memory, faster start |
| `gpu` | no | Drawing on the GPU |
| `accessibility` | yes | Screen readers. On Linux it adds about 3 MB to the program |
| `http` | no | `fetch`, `WebSocket`, `EventSource`, images and styles from the network |
| `media` | no | `<audio>` and `<video>`: MP3, AAC, FLAC, Vorbis, WAV, H.264 in MP4. Linux needs `libasound2-dev` or `alsa-lib` to build it |
| `webgl` | yes | WebGL 1 and 2 in `<canvas>`, drawn by the graphics card. Linux only, `getContext` returns `null` elsewhere |
| `wasm` | no | `WebAssembly`, compiled to machine code. Adds about 14 MB |

## JavaScript and Rust

JavaScript runs in QuickJS, an interpreter without a JIT: it saves memory but computes much slower than V8 and Rust. That is enough for a user interface; move heavy computation into Rust commands or WebAssembly.

<!-- languages -->
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/languages-dark.png">
  <img alt="Computing speed (number loop, ms, sorting, ms, parsing json, ms): Go 12.4, 9.4, 1.0; C++ 12.4, 7.1, 1.5; JS in Node 12.9, 7.4, 0.7; Rust 13.9, 1.8, 0.3; Rust in palmor 13.9, 1.9, 0.3; JS in palmor 142.4, 12.6, 1.1; Python 180.2, 26.1, 0.8." src="docs/images/languages-light.png">
</picture>
<!-- /languages -->

To repeat the measurements: `bench/run.sh`. The raw data is in [`bench/results`](bench/results), and `bench/images.py` draws the pictures from it.

## Limits

- No Shadow DOM or Web Workers. With `perspective`, 3D transforms keep parallel edges parallel. WebGL works on Linux only. Video has no built-in controls. Full list (in Russian): [docs/COMPAT.md](docs/COMPAT.md).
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
