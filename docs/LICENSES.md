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
| Компоненты для тестов (`tests/pages/components/src`) | MIT | в программы не попадают, список в [SOURCES.md](../tests/pages/SOURCES.md) |
| Шрифты для тестов (`tests/pages/fonts`) | OFL-1.1 | в программы не попадают |

MPL-2.0 разрешает закрытые приложения и статическую линковку. Если вы меняете сами файлы под MPL и распространяете программу, исходники этих файлов нужно открыть. palmor меняет Stylo, изменённые исходники лежат в `vendor/stylo`: их нужно сохранять доступными вместе с программой (достаточно ссылки на репозиторий с ними). Подробный обзор зависимостей от авторов Blitz: `engine/docs/licensing.md`.
