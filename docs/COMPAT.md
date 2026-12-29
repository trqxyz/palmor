# Что из веб-платформы есть в palmor

Движок не браузер. Здесь перечислено, чего нет или что работает иначе. Остальное описано тестами `crates/palmor-js/tests/dom.rs`.

## Работает

DOM и события (захват, всплытие, делегирование, `AbortSignal`), формы, `classList`, `dataset`, `style`, CSSOM, `getComputedStyle`, геометрия и прокрутка, `MutationObserver`, `ResizeObserver`, `IntersectionObserver`, `matchMedia`, Custom Elements без Shadow DOM, модули ES, таймеры, `requestAnimationFrame`, `fetch` (с разрешением), `URL`, `TextEncoder`, `Blob`, `FormData`, `structuredClone`, `crypto.getRandomValues`, `localStorage`, `history` и `location.hash`.

## Нет

| Чего нет | Что происходит | Чем заменить |
|---|---|---|
| Shadow DOM | `attachShadow` отсутствует | обычные элементы |
| Canvas 2D, WebGL, видео и звук | элементы есть, рисования и проигрывания нет | SVG, CSS |
| Web Animations (`element.animate`) | метода нет | CSS-анимации и переходы, `requestAnimationFrame` |
| `Intl`, `toLocaleString` с языком | `Intl` не определён | команда на Rust |
| Web Workers, Service Workers | не определены | команды на Rust: они и так выполняются в отдельных потоках |
| WebSocket, EventSource | не определены | команда на Rust и события `emit` |
| `import "react"` без пути | понятная ошибка | сборщик (Vite, esbuild) |
| `contenteditable` | атрибут не даёт правки | `<textarea>` |

## Работает иначе

- `querySelectorAll`, `children`, `childNodes` возвращают снимок, а не живую коллекцию.
- `alert`, `confirm`, `prompt` пишут предупреждение в журнал и ничего не показывают.
- `MutationObserver` не видит изменений, сделанных из Rust.
- `navigator.clipboard.writeText` работает, `readText` отклоняется: текст приходит только с событием `paste`.
- `document.cookie` всегда пуст.
- `form.submit()` не отправляет форму: обрабатывайте событие `submit`.
- `document.startViewTransition` сразу вызывает функцию, без анимации.
- `Range.getClientRects` возвращает прямоугольники содержащих элементов, а не отдельных символов.
- `fetch` не следует перенаправлениям: они могут увести на неразрешённый адрес.
