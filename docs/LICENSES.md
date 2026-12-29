# Лицензии

| Часть | Лицензия | Примечание |
|---|---|---|
| Код palmor (`crates/`, `tools/`, `bench/`) | MIT OR Apache-2.0 | |
| `engine/` (Blitz, DioxusLabs) | MIT OR Apache-2.0 | файлы `engine/LICENSE-*` сохранены, авторство сохранено в истории git |
| `engine/packages/stylo_taffy` | MIT OR Apache-2.0 OR MPL-2.0 | |
| `stylo*`, `selectors` (Servo / Mozilla) | MPL-2.0 | проверено по `Cargo.toml` версий 0.26.0 и 0.44.0 |

MPL-2.0 разрешает закрытые приложения и статическую линковку. Если вы меняете сами файлы под MPL и распространяете программу, исходники этих файлов нужно открыть. palmor файлы Stylo не меняет. Подробный обзор зависимостей от авторов Blitz: `engine/docs/licensing.md`.
