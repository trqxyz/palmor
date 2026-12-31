# palmor

[English](README.md) · Русский

Лёгкие приложения для компьютера на HTML и CSS. Логика на JavaScript, Rust или на обоих сразу. Без WebView и встроенного Chromium: страницы рисует собственный движок на основе [Blitz](https://github.com/DioxusLabs/blitz).

<!-- headline -->
**24 МБ памяти и запуск за 32 мс**. У Tauri 207 МБ и 170 мс, у Electron 226 МБ и 175 мс.
<!-- /headline -->

<!-- stats -->
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/stats-dark.png">
  <img alt="Simple app (memory, MB, start, ms, size with libraries, MB): palmor 24, 32, 23; Blitz 30, 37, 29; egui 34, 29, 9; GTK 4 37, 107, 60; Slint 39, 54, 20; Qt Quick 42, 69, 217; Flutter 68, 88, 80; Tauri 207, 170, 206; Electron 226, 175, 286. Table of 10,000 rows (memory, MB, start, ms, update, ms): palmor, list 27, 40, 4; egui 35, 31, 4; Slint 43, 60, 4; GTK 4 49, 139, 4; Qt Quick 53, 78, 4; Flutter 73, 94, 11; palmor, all rows 243, 688, 78; Blitz 248, 663, 375; Tauri 363, 511, 48; Electron 394, 428, 54." src="docs/images/stats-light.png">
</picture>
<!-- /stats -->

<!-- note -->
Меньше — лучше. Blitz, Tauri, Electron и «palmor, all rows» держат на странице все 10 000 строк, остальные создают только видимые. В Tauri и Electron это тоже возможно с библиотекой на JavaScript.

Где palmor проигрывает: рисует процессор, поэтому 500 анимированных элементов занимают 44 % одного ядра (Tauri 10 %, Electron 26 %).
<!-- /note -->

[Сайт и документация](https://trqxyz.github.io/palmor/ru.html) · [Все замеры и как они сделаны](https://trqxyz.github.io/palmor/report/ru.html)

![Список из 10 000 задач: прокрутка, поиск, просмотр задачи, переход на тёмную тему](docs/images/demo.gif)

Это [`examples/issues`](examples/issues): около 100 строк на JavaScript, запись сделана в palmor.

**Ранняя версия для Linux с Wayland, macOS и Windows.** Работают HTML и CSS с flexbox, grid, анимациями и переходами, формы, Canvas 2D, React и Preact, команды на Rust, окна выбора файлов, обновление окна при правке файлов. Звук, видео и WebAssembly включаются отдельно. [Что пока не работает](#ограничения).

## Быстрый старт

Нужны Rust 1.96 или новее и компилятор C. Для Linux ещё нужны Wayland, `pkg-config`, `fontconfig` и `libxkbcommon`.

Создать своё приложение:

```sh
cargo install --git https://github.com/trqxyz/palmor palmor-cli
palmor new my-app        # с --rust: без JavaScript
cd my-app
cargo run
```

Или посмотреть примеры. Готовые программы лежат в [релизах](https://github.com/trqxyz/palmor/releases).

```sh
git clone https://github.com/trqxyz/palmor
cd palmor
cargo run --release -p issues                       # приложение с картинки
cargo run --release -p counter --bin counter-js     # самое маленькое приложение, логика на JavaScript
cargo run --release -p counter --bin counter-rust   # та же страница, логика на Rust
```

Первая сборка занимает несколько минут. При разработке удобнее `cargo run` без `--release`: страница читается с диска, и окно обновляется само, когда вы меняете файлы в `ui/`.

Другие примеры: [`examples/todomvc`](examples/todomvc) (одно приложение в трёх вариантах), [`examples/frameworks`](examples/frameworks) (React и Preact), [`examples/page`](examples/page) (открыть любой файл HTML: `cargo run --release -p page -- file.html`).

## Как выглядит код

Страница, `ui/index.html`:

```html
<output id="value">0</output>
<button id="add">Add one</button>
```

**Логика на JavaScript**, `ui/counter.js`:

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

**Логика на Rust**, без JavaScript:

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

**Вместе**: функция на Rust, которую вызывает страница.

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

Команды работают в других потоках и не останавливают окно. Доступа к файлам, сети и другим программам у страницы нет, пока его не разрешит `App::permissions`.

### Длинные списки

`list` создаёт только видимые строки, поэтому 10 000 строк обходятся почти как 30. Высота всех строк должна быть одинаковой.

```js
import { list } from "palmor";

const rows = list(document.querySelector("#rows"), {
  count: items.length,
  row(i, el = document.createElement("li")) { // `el` — строка, ушедшая из вида
    el.textContent = items[i].name;
    return el;
  },
});
rows.refresh(); // после изменения данных
```

На Rust: `cx.query("#rows").list(10_000, |i| format!("<li>Строка {i}</li>"))`.

### Сборка пакета

`palmor build` делает программу как можно меньше и складывает пакеты в `dist/`: `.deb` и `.tar.gz` на Linux, `.app` в `.zip` на macOS, `.zip` на Windows. Приложение для macOS не подписано. `palmor check` запускает приложение без окна и сообщает об ошибках.

Если вы начинаете не с `palmor new`, скопируйте в свой `Cargo.toml` раздел `[patch.crates-io]` из нового приложения: palmor использует исправленные версии нескольких библиотек.

### Возможности Cargo

| Возможность | Включена | Что делает |
|---|:-:|---|
| `js` | да | JavaScript. Без неё движка JS в программе нет совсем |
| `cpu` | да | Рисование процессором: меньше памяти, быстрее запуск |
| `gpu` | нет | Рисование видеокартой |
| `accessibility` | да | Программы чтения с экрана. На Linux прибавляет к программе около 3 МБ |
| `http` | нет | `fetch`, `WebSocket`, `EventSource`, картинки и стили из сети |
| `media` | нет | `<audio>` и `<video>`: MP3, AAC, FLAC, Vorbis, WAV, H.264 в MP4. Для сборки на Linux нужен `libasound2-dev` или `alsa-lib` |
| `webgl` | да | WebGL 1 и 2 в `<canvas>`, рисует видеокарта. Только Linux, на других системах `getContext` возвращает `null` |
| `wasm` | нет | `WebAssembly`, переводится в машинный код. Добавляет около 14 МБ |

## JavaScript и Rust

JavaScript работает в QuickJS, это интерпретатор без JIT: он экономит память, но считает намного медленнее, чем V8 и Rust. Для интерфейса этого хватает, а тяжёлые вычисления лучше перенести в команды на Rust или в WebAssembly.

<!-- languages -->
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/languages-dark.png">
  <img alt="Computing speed (number loop, ms, sorting, ms, parsing json, ms): Go 12.4, 9.4, 1.0; C++ 12.4, 7.1, 1.5; JS in Node 12.9, 7.4, 0.7; Rust 13.9, 1.8, 0.3; Rust in palmor 13.9, 1.9, 0.3; JS in palmor 142.4, 12.6, 1.1; Python 180.2, 26.1, 0.8." src="docs/images/languages-light.png">
</picture>
<!-- /languages -->

Повторить замеры: `bench/run.sh`. Исходные данные лежат в [`bench/results`](bench/results), картинки по ним рисует `bench/images.py`.

## Ограничения

- Нет Shadow DOM и Web Workers. В 3D-преобразованиях с `perspective` параллельные стороны остаются параллельными. WebGL работает только на Linux. У видео нет встроенных кнопок. Полный список: [docs/COMPAT.md](docs/COMPAT.md).
- Некоторые страницы немного отличаются от Chromium: [docs/KNOWN_ISSUES.md](docs/KNOWN_ISSUES.md).
- Пакеты npm нужно собрать в один файл, например с Vite или esbuild.
- Большие таблицы, где на странице все строки, тяжёлые: 10 000 строк занимают больше 200 МБ. Для них есть `list`.
- Проект молодой, его интерфейс может меняться.

## Проверки

```sh
cargo test --workspace                                   # palmor
cd engine && cargo test -p blitz-tests                   # движок
cd tests/visual && npm ci && npx playwright install chromium firefox && node run.mjs   # картинки
tools/wpt.sh engine                                      # Web Platform Tests
```

## Благодарности и лицензии

palmor держится на работе авторов [Blitz](https://github.com/DioxusLabs/blitz) (DioxusLabs), [Stylo](https://github.com/servo/stylo) (Servo и Mozilla), [Taffy](https://github.com/DioxusLabs/taffy), [Parley и Vello](https://github.com/linebender) (Linebender) и [QuickJS](https://bellard.org/quickjs/). В папке `engine/` лежит Blitz со всей историей и с перенесёнными правками из его pull request; список с авторами: [docs/UPSTREAM.md](docs/UPSTREAM.md).

Код palmor: MIT или Apache-2.0, на выбор. Stylo и `selectors` под лицензией MPL-2.0. Подробно: [docs/LICENSES.md](docs/LICENSES.md).
