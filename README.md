# palmor

Лёгкие десктопные приложения на HTML и CSS. Логика на JavaScript, на Rust или на обоих сразу. Без WebView и без встроенного Chromium: страницу рисует собственный движок на основе [Blitz](https://github.com/DioxusLabs/blitz).

Проект в разработке, этот текст — черновик: таблицы ниже ещё не заполнены. Состояние и план: [docs/PROGRESS.md](docs/PROGRESS.md).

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

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/report-dark.png">
  <img alt="Начало отчёта с таблицей фреймворков" src="docs/images/report-light.png">
</picture>

Полный отчёт с методикой, разбросом и картинками: [`report/index.html`](report/index.html). Откройте его в браузере или в самом palmor: `cargo run --release -p page -- report/index.html`.

Все столбцы: меньше — лучше. Жирным выделено лучшее значение.

<!-- counter -->

| Счётчик | Память, МБ | Видеопамять, МБ | Первый кадр, мс | Ответ на щелчок, мс | Размер приложения, МБ |
|---|--:|--:|--:|--:|--:|
| palmor, логика на JS | **24,1** | **0,0** | н/д | н/д | н/д |
| Blitz (исходный) | 30,0 | **0,0** | н/д | н/д | н/д |
| Tauri | 206,8 | 57,1 | н/д | н/д | н/д |
| Electron | 225,9 | 26,7 | н/д | н/д | н/д |
| Qt Quick | 41,7 | 27,6 | н/д | н/д | н/д |

<!-- /counter -->

<!-- heavy -->

| Тяжёлые экраны | Таблица: память, МБ | Таблица: первый кадр, мс | Таблица: обновление, мс | Таблица: прокрутка p95, мс | Анимация: кадр p95, мс | Анимация: процессор, % |
|---|--:|--:|--:|--:|--:|--:|
| palmor, логика на JS | 243,7 | н/д | н/д | н/д | н/д | н/д |
| Blitz (исходный) | 247,9 | н/д | н/д | н/д | н/д | н/д |
| Tauri | 363,4 | н/д | н/д | н/д | н/д | н/д |
| Electron | н/д | н/д | н/д | н/д | н/д | н/д |
| Qt Quick | **52,6** | н/д | н/д | н/д | н/д | н/д |

<!-- /heavy -->

palmor, Blitz, Tauri и Electron держат в таблице все 10 000 строк как элементы страницы, остальные создают только видимые.

### JavaScript и Rust

JavaScript выполняет QuickJS. Это интерпретатор без JIT: он экономит память, но считает намного медленнее V8 и Rust. Для интерфейса этого хватает, а тяжёлые вычисления стоит выносить в команды на Rust. Время пяти задач:

<!-- languages -->

| Язык | Числовой цикл, мс | Сортировка, мс | Разбор JSON, мс | Строки, мс | Хеш-таблица, мс |
|---|--:|--:|--:|--:|--:|

<!-- /languages -->

### Что дала оптимизация

<!-- steps -->

| После шага | Анимация, кадр p50, мс | Таблица, первый кадр, мс | Таблица, обновление, мс | Таблица, прокрутка p95, мс | Таблица, память, МБ | Длинная страница, память, МБ | Абзац с 8000 ссылок, кадр p50, мс |
|---|--:|--:|--:|--:|--:|--:|--:|
| До оптимизации | **20,88** | **1 882** | **384** | **15,77** | **310** | **41,0** | н/д |

<!-- /steps -->

Повторить: `bench/run.sh`. Сырые данные лежат в [`bench/results`](bench/results), таблицы собирает `bench/report.py`.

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
