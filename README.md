# palmor

Лёгкий движок для десктопных приложений: интерфейс на HTML и CSS, логика на JS, Rust или на обоих сразу. Без WebView: окно рисует движок на основе [Blitz](https://github.com/DioxusLabs/blitz).

Проект в разработке. Текущее состояние и план: [docs/PROGRESS.md](docs/PROGRESS.md).

## Сборка

Нужны Rust 1.96+, `pkg-config`, `fontconfig` и `libxkbcommon` (Linux, Wayland).

```sh
cargo build --release
```

## Лицензии

Код palmor: MIT или Apache-2.0 на выбор. `engine/` содержит Blitz (DioxusLabs, MIT / Apache-2.0) с полной историей коммитов. Движок стилей Stylo и крейт `selectors` распространяются по MPL-2.0. Подробности: [docs/LICENSES.md](docs/LICENSES.md).
