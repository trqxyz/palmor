# Лицензии

| Часть | Лицензия | Примечание |
|---|---|---|
| Код palmor (`crates/`, `tools/`, `bench/`) | MIT OR Apache-2.0 | |
| `engine/` (Blitz, DioxusLabs) | MIT OR Apache-2.0 | файлы `engine/LICENSE-*` сохранены, авторство сохранено в истории git |
| `engine/packages/stylo_taffy` | MIT OR Apache-2.0 OR MPL-2.0 | |
| `vendor/stylo` (Servo / Mozilla), изменён | MPL-2.0 | исходники изменённых файлов открыты в этом репозитории |
| остальные `stylo*`, `selectors` | MPL-2.0 | без изменений, проверено по `Cargo.toml` версий 0.26.0 и 0.44.0 |
| `vendor/taffy` (DioxusLabs), изменён | MIT | |
| `vendor/parley`, `vendor/fontique` (Linebender), изменены | Apache-2.0 OR MIT | |
| `vendor/vello_cpu`, `vendor/anyrender_vello_cpu`, изменены | Apache-2.0 OR MIT | у второго в пакете нет файла лицензии, она указана в `Cargo.toml` |
| `vendor/softbuffer_window_renderer`, изменён | MIT OR Apache-2.0 | |
| `rfd`, `tauri-winrt-notification` (окна выбора и уведомления) | MIT; MIT OR Apache-2.0 | только macOS и Windows |
| `symphonia` (звук) | MPL-2.0 | только с возможностью `media`, без изменений |
| `cpal` (вывод звука) | Apache-2.0 | только с `media` |
| `openh264` и OpenH264 от Cisco (видео) | BSD-2-Clause | только с `media`. Собирается из исходников, поэтому патентная лицензия Cisco на готовые файлы не действует: распространяя программу с H.264, проверьте патентные условия своей страны |
| `re_mp4` | MIT | только с `media` |
| `libloading` | ISC | возможность `webgl` на Linux: загрузка системной `libEGL` |
| `wasmtime` | Apache-2.0 WITH LLVM-exception | только с возможностью `wasm` |
| `ureq`, `rustls`, `base64`, `getrandom` | MIT | только с возможностью `http` |
| `ring`, `rustls-webpki`, `untrusted` | ISC (`ring` ещё и Apache-2.0) | только с возможностью `http` |
| `sha1_smol`, `subtle` | BSD-3-Clause | только с возможностью `http` |
| `webpki-roots` | CDLA-Permissive-2.0 | только с возможностью `http`: список корневых сертификатов |
| Данные о языках для `Intl` (`crates/palmor-js/src/js/intl-data.json`) | Unicode License v3 | из Unicode CLDR, создаёт `tools/intl-data.mjs` |
| Компоненты для тестов (`tests/pages/components/src`) | MIT | в программы не попадают, список в [SOURCES.md](../tests/pages/SOURCES.md) |
| Шрифты для тестов (`tests/pages/fonts`) | OFL-1.1 | в программы не попадают |

MPL-2.0 разрешает закрытые приложения и статическую линковку. Если вы меняете сами файлы под MPL и распространяете программу, исходники этих файлов нужно открыть. palmor меняет Stylo, изменённые исходники лежат в `vendor/stylo`: их нужно сохранять доступными вместе с программой (достаточно ссылки на репозиторий с ними). Подробный обзор зависимостей от авторов Blitz: `engine/docs/licensing.md`.
