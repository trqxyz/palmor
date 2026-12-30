# palmor

Лёгкие десктопные приложения на HTML и CSS. Логика на JavaScript, на Rust или на обоих сразу. Без WebView и без встроенного Chromium: страницу рисует собственный движок на основе [Blitz](https://github.com/DioxusLabs/blitz).

Проект в разработке, этот текст — черновик. Состояние и план: [docs/PROGRESS.md](docs/PROGRESS.md).

<!-- SUMMARY -->

## Быстрый старт

Проверено на Linux с Wayland. Нужны Rust 1.96 или новее, компилятор C, `pkg-config`, `fontconfig` и `libxkbcommon`.

```sh
git clone https://github.com/trqxyz/palmor
cd palmor
cargo run --release -p counter --bin counter-js     # логика на JavaScript
cargo run --release -p counter --bin counter-rust   # та же страница, логика на Rust
```

Первая сборка занимает несколько минут. Для разработки удобнее `cargo run` без `--release`: страница читается с диска, и после правки файлов в `ui/` окно обновляется само.

Другие примеры: [`examples/todomvc`](examples/todomvc) (три варианта одного приложения), [`examples/frameworks`](examples/frameworks) (React и другие библиотеки), [`examples/page`](examples/page) (открыть любой HTML-файл: `cargo run --release -p page -- файл.html`).

## Как это выглядит в коде

Страница `ui/index.html`:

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

Команды работают в отдельных потоках и не тормозят окно. Доступ страницы к файлам, сети и программам закрыт, пока его не разрешит `App::permissions`.

### Своё приложение

Проще всего создать папку в `examples/`: она сразу входит в сборку. Для отдельного проекта укажите путь к `crates/palmor` и скопируйте в свой `Cargo.toml` раздел `[patch.crates-io]` из [`Cargo.toml`](Cargo.toml) этого репозитория: palmor использует исправленные версии нескольких библиотек из `vendor/`.

### Возможности сборки

| Возможность | По умолчанию | Что даёт |
|---|:-:|---|
| `js` | да | JavaScript. Без неё движка JS в файле нет совсем |
| `cpu` | да | Рисование на процессоре: меньше памяти, быстрее запуск |
| `gpu` | нет | Рисование на видеокарте |
| `accessibility` | да | Программы чтения с экрана |
| `http` | нет | `fetch`, картинки и стили из сети |

## Замеры

Меньше — лучше. Зелёным выделен palmor.

<!-- stats-picture -->
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/stats-dark.png">
  <img alt="Простое приложение (память, МБ, запуск, мс, размер с библиотеками, МБ): palmor 24, 31, 22; Blitz 30, 37, 29; egui 34, 29, 9; GTK 4 37, 107, 60; Slint 39, 54, 20; Qt Quick 42, 69, 217; Flutter 68, 88, 80; Tauri 207, 170, 206; Electron 226, 175, 286. Таблица на 10 000 строк и анимация (таблица: память, МБ, таблица: обновление, мс, анимация: процессор, %): egui 35, 4, 7; Slint 43, 4, 30; GTK 4 49, 4, 8; Qt Quick 53, 4, 58; Flutter 73, 11, 7; palmor 243, 78, 100; Blitz 248, 375, 100; Tauri 363, 48, 10; Electron 394, 54, 26." src="docs/images/stats-light.png">
</picture>

palmor, Blitz, Tauri и Electron держат в таблице все 10 000 строк как элементы страницы, остальные создают только видимые.

<!-- /stats-picture -->

### JavaScript и Rust

JavaScript выполняет QuickJS. Это интерпретатор без JIT: он экономит память, но считает намного медленнее V8 и Rust. Для интерфейса этого хватает, а тяжёлые вычисления стоит выносить в команды на Rust.

<!-- languages-picture -->
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/languages-dark.png">
  <img alt="Скорость вычислений (числовой цикл, мс, сортировка, мс, разбор json, мс): Go 12,4, 9,4, 1,0; C++ 12,4, 7,1, 1,5; JS в Node 12,9, 7,4, 0,7; Rust 13,9, 1,8, 0,3; Rust в palmor 13,9, 1,9, 0,3; JS в palmor 142,4, 12,6, 1,1; Python 180,2, 26,1, 0,8." src="docs/images/languages-light.png">
</picture>
<!-- /languages-picture -->

Подробные таблицы, методика и то, что дала каждая оптимизация: [`report/index.html`](report/index.html). Откройте отчёт в браузере или в самом palmor: `cargo run --release -p page -- report/index.html`.

Повторить: `bench/run.sh`. Сырые данные лежат в [`bench/results`](bench/results), картинки собирает `bench/images.py`.

## Ограничения

- Проверено только на Linux и Wayland. Windows и macOS не проверялись.
- Нет Canvas 2D, WebGL, видео, звука, Shadow DOM, Web Workers, 3D-преобразований и поля выбора файла. Полный список: [docs/COMPAT.md](docs/COMPAT.md).
- Некоторые страницы рисуются с мелкими отличиями от Chromium: [docs/KNOWN_ISSUES.md](docs/KNOWN_ISSUES.md).
- Npm-пакеты нужно собрать в один файл, например с помощью Vite или esbuild.
- В больших списках создавайте только видимые строки: 10 000 строк таблицы занимают больше 200 МБ.
- Проект молодой, интерфейс программиста может меняться.

## Тесты

```sh
cargo test --workspace                                   # palmor
cd engine && cargo test -p blitz-tests                   # движок
cd tests/visual && npm ci && npx playwright install chromium firefox && node run.mjs   # картинки
tools/wpt.sh engine                                      # Web Platform Tests
```

## Благодарности и лицензии

palmor стоит на работе авторов [Blitz](https://github.com/DioxusLabs/blitz) (DioxusLabs), а также [Stylo](https://github.com/servo/stylo) (Servo и Mozilla), [Taffy](https://github.com/DioxusLabs/taffy), [Parley и Vello](https://github.com/linebender) (Linebender) и [QuickJS](https://bellard.org/quickjs/). Папка `engine/` содержит Blitz с полной историей и с перенесёнными pull request, список с авторами: [docs/UPSTREAM.md](docs/UPSTREAM.md).

Код palmor: MIT или Apache-2.0 на выбор. Stylo и `selectors` распространяются по MPL-2.0. Подробности: [docs/LICENSES.md](docs/LICENSES.md).
