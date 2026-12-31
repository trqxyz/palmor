# Что из веб-платформы есть в palmor

Движок не браузер. Здесь перечислено, чего нет или что работает иначе. Отличия в отрисовке и мелкие ошибки собраны в [KNOWN_ISSUES.md](KNOWN_ISSUES.md). Проверки: `crates/palmor-js/tests/dom.rs`, `engine/tests/blitz-tests` и страницы в `tests/pages`.

## Работает

DOM и события (захват, всплытие, делегирование, `AbortSignal`), формы, `classList`, `dataset`, `style`, CSSOM, `getComputedStyle`, геометрия и прокрутка, `MutationObserver`, `ResizeObserver`, `IntersectionObserver`, `matchMedia`, Custom Elements без Shadow DOM, модули ES, таймеры, `requestAnimationFrame`, `fetch` (с разрешением), `URL`, `TextEncoder`, `Blob`, `FormData`, `structuredClone`, `crypto.getRandomValues`, `localStorage`, `history` и `location.hash`.

Коллекции `children`, `childNodes`, `getElementsBy…` живые, как в браузере, `querySelectorAll` возвращает снимок.

**Формы и поля.** `<input type="file">` с системным окном выбора. Родной вид кнопок, флажков, переключателей, списков, ползунков, `progress` и `meter`; `accent-color`; отправка по Enter; `checkValidity`; управление с клавиатуры; `label`.

**Окна поверх страницы.** `<dialog>` с `showModal()`, `::backdrop` и недоступностью остальной страницы; `popover`.

**CSS.** Flexbox, Grid с `subgrid`, таблицы (`caption`, `rowspan`, схлопнутые рамки), `position: sticky`, container queries, `:has()`, `:focus-visible`, счётчики, `-webkit-line-clamp`, `text-overflow`, `tab-size`, все встроенные стили списков, `filter` и `backdrop-filter`, маски, `clip-path`, режимы смешивания, motion path (`offset-*`), 2D-преобразования, переходы и анимации, SVG внутри страницы со стилями документа.

**Canvas 2D.** Контуры, текст, картинки, градиенты, узоры, тени, режимы смешивания, пиксели, `Path2D`, `ImageData`, `OffscreenCanvas`, `toDataURL`, `toBlob`.

**Звук и видео** (возможность `media`). MP3, AAC, FLAC, Vorbis, WAV, H.264 в MP4; `play`, `pause`, `currentTime`, `volume`, `playbackRate`, `loop`, `autoplay` и события.

**WebAssembly** (возможность `wasm`). `Module`, `Instance`, `Memory`, `Table`, `Global`, `instantiateStreaming`. Общая для потоков память не поддерживается.

**Картинки.** PNG, JPEG, GIF, WebP, SVG; `srcset`, `sizes`, `<picture>`; текст `alt`, если картинка не загрузилась.

## Нет

| Чего нет | Что происходит | Чем заменить |
|---|---|---|
| Shadow DOM | `attachShadow` отсутствует | обычные элементы |
| WebGL, WebGPU | `getContext` возвращает `null` | Canvas 2D, SVG, CSS |
| Кнопки видео (`controls`), `poster`, WebM, HEVC | видео без кнопок; файл не проигрывается, приходит `error` | свои кнопки, H.264 в MP4 |
| `ctx.filter`, SVG в `drawImage` | ничего не делают | CSS-фильтр на `<canvas>`, PNG |
| Web Animations (`element.animate`) | метода нет | CSS-анимации и переходы, `requestAnimationFrame` |
| `Intl`, `toLocaleString` с языком | `Intl` не определён | команда на Rust |
| Web Workers, Service Workers | не определены | команды на Rust: они и так выполняются в отдельных потоках |
| WebSocket, EventSource | не определены | команда на Rust и события `emit` |
| `import "react"` без пути | понятная ошибка | сборщик (Vite, esbuild) |
| 3D-преобразования | элемент рисуется плоским | 2D-преобразования |
| `contenteditable` | атрибут не даёт правки | `<textarea>` |

## Работает иначе

- `alert`, `confirm`, `prompt` пишут предупреждение в журнал и ничего не показывают.
- `MutationObserver` не видит изменений, сделанных из Rust.
- `navigator.clipboard.writeText` работает, `readText` отклоняется: текст приходит только с событием `paste`.
- `document.cookie` всегда пуст.
- `form.submit()` не отправляет форму: обрабатывайте событие `submit`.
- `document.startViewTransition` сразу вызывает функцию, без анимации.
- `Range.getClientRects` возвращает прямоугольники содержащих элементов, а не отдельных символов.
- `fetch` не следует перенаправлениям: они могут увести на неразрешённый адрес.
