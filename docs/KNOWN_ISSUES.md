# Известные проблемы

Что рисуется или работает не так, как в Chromium. Всё найдено сравнением страниц (`node tests/visual/run.mjs`), набором WPT (`tools/wpt.sh`) или глазами. Чего нет в веб-платформе целиком, перечислено в [COMPAT.md](COMPAT.md).

## Не поддерживается

| Что | Что видно |
|---|---|
| WebGL и Canvas 2D | `getContext` возвращает `null`. Из-за этого вне рамок компоненты `globe` и `retro-grid` |
| 3D-преобразования (`perspective`, `rotateX`, `rotateY`) | элемент рисуется плоским |
| `filter` на строчных элементах (`<span>`) | фильтр не действует. `opacity` действует. Обход: `display: inline-block` |
| `visibility: collapse` у строк таблицы | строка остаётся на месте |
| `<input type="file">` | поле не рисуется, выбор файла не работает |
| Стандартное свойство `line-clamp` | работает только `-webkit-line-clamp` |
| `popovertarget`: события `toggle` и закрытие щелчком мимо | из скрипта `showPopover()` и `hidePopover()` работают |
| Картинки, фильтры и переходы у `::backdrop` | рисуется только цвет |
| `calc()` с процентами в высоте строк таблицы | высота считается по содержимому |

## Отличия

**Картинки.** У незагруженной картинки показан `alt`, но нет значка, поэтому текст стоит левее примерно на 16 px. Если для неё заданы `width` и `height`, место остаётся таким, как задано, а Chromium сжимает его до текста.

**Текст.**
- Эмодзи берутся из системного шрифта и могут отличаться размером.
- `ch` в жирном заголовке считается по другой ширине нуля: заголовок в `screens/landing` на 36 px уже.
- Табуляция после автоматического переноса отсчитывается от начала абзаца.
- Управляющие символы зависят от шрифта: у Liberation Serif пустой знак замены (около 60 тестов WPT `control-chars-*`).
- `-webkit-line-clamp` считает строки одного блока текста, а не нескольких вложенных.

**Раскладка.**
- `position: sticky` работает на ячейках, но не на `thead` и `tr`.
- Флажки и ползунки стоят на 2 px иначе относительно строки текста, `inline-table` на 5 px.
- Ширина `<input>` по умолчанию с некоторыми шрифтами отличается.
- `scrollHeight` не включает нижний отступ последнего ребёнка.
- Скрытый текст `sr-only` в диалоге стоит на 8 px левее (на экране не видно).

**Порядок слоёв.**
- Если у элемента с `opacity` или фильтром есть своя прокрутка, абсолютно позиционированный потомок, привязанный к предку выше, обрезается вместе с ней.
- Фон следующего блока может закрыть текст, вылезающий из предыдущего (PR Blitz #1767 не перенесён).
- Анимация `transform`, которая ещё не началась, не создаёт новый слой (WPT `stacking-context-001`).

**`backdrop-filter`.** Фон рисуется второй раз через фильтр, поэтому каждый такой элемент стоит времени. Вложенность учитывается до двух уровней. У края элемента в размытие попадает соседний фон, а Chromium отражает фон самого элемента.

**Таблицы.** В режиме `border-collapse` между всеми строками оставлено одинаковое место по самой широкой рамке, поэтому таблица с одной толстой линией выше, чем в Chromium, на несколько пикселей. Рамки `<col>` не рисуются. Штрихи пунктирных рамок чуть другой длины.

**Рамки.** Оттенки `inset` и `outset` для чёрного и серого темнее, чем в Chromium. Атрибут `bordercolor` не действует. У `textarea` нет ручки изменения размера.

## Скорость и память

- Каждая ячейка таблицы хранит свою копию стиля раскладки, около 400 байт. На 10 000 строк по 4 ячейки это 16 МБ.
- У каждого элемента, до которого дотронулся скрипт, есть обёртка в JavaScript, около 700 байт.
- При рисовании и при поиске элемента под указателем просматриваются все дети большой таблицы, даже невидимые.
- В таблице больше 32 767 строк номера строк переполняются.
- Слой элемента с `filter` занимает всё окно, а не только сам элемент (у `opacity` это исправлено).
- Не проверено, освобождает ли свёрнутое окно свои буферы.

## Тесты WPT, которые стали хуже, чем в исходном Blitz

Пройдено 9104 теста из 13306 против 8795 у исходного Blitz: 507 новых проходят, 198 прежних нет.

Список получен сравнением `bench/results/wpt-baseline.json` и `bench/results/wpt.json`.

- **css/css-grid/grid-lanes**: 89 тестов на `subgrid` внутри `display: grid-lanes`. Их задела поддержка обычного `subgrid` (PR Blitz #2053). `grid-lanes` пока черновик стандарта, в Chromium он выключен.
- **css/css-backgrounds**: `background-attachment-fixed-inline-scrolled`, `background-image-first-letter`, `box-shadow-041`
- **css/css-backgrounds/background-clip**: `clip-border-area-box-decoration-break`, `clip-text-text-decorations`
- **css/css-flexbox**: `table-as-item-percent-width-cell-001`, `table-as-item-specified-height-002`, `table-as-item-specified-height-003`
- **css/css-grid/grid-items**: `grid-size-with-orthogonal-child-dynamic`
- **css/css-grid/layout-algorithm**: `grid-intrinsic-size-dynamic-block-size`, `grid-intrinsic-size-with-orthogonal-items`
- **css/css-grid/subgrid**: `subgrid-baseline-011`
- **css/css-overflow**: `clip-003`, `clip-005`, `scrollable-overflow-input-002`
- **css/css-overflow/line-clamp**: `line-clamp-018`, `line-clamp-form-select-001.tentative`, `webkit-line-clamp-048`
- **css/css-sizing/aspect-ratio**: `select-element-001`
- **css/css-tables**: `baseline-empty-cell-001`, `col-definite-min-size-001`, `visibility-collapse-rowspan-003-border-separate`, `visibility-collapse-rowspan-003`
- **css/css-text/hanging-punctuation**: `hanging-punctuation-variable-font-size`
- **css/css-text/text-align**: `text-align-justify-tabs-001`
- **css/css-text/text-autospace**: `text-autospace-001`, `text-autospace-002`, `text-autospace-003`, `text-autospace-004`, `text-autospace-combining-marks`, `text-autospace-elements-001`, `text-autospace-elements-003`, `text-autospace-elements-005`, `text-autospace-elements-005b`, `text-autospace-ideogram-alpha-001`, `text-autospace-ideograph-numeric-001`, `text-autospace-ligature-001`, `text-autospace-mixed-001`, `text-autospace-size-001`, `text-autospace-supplementary-ideograph`, `text-autospace-vs-001`, `text-autospace-zh-001`
- **css/css-text/white-space**: `control-chars-*` (60), `tab-bidi-001`
- **css/css-text/wrap-inside**: `wrap-inside-avoid-inline-table-child`
- **css/css-transforms/individual-transform**: `stacking-context-001`
- **css/css-ui**: `appearance-invalidate-author-styling-001`, `appearance-revert-001.tentative`, `compute-kind-widget-no-fallback-props-001`
- **css/css-values**: `attr-pseudo-element-placeholder`

## Настоящие сайты

79 сохранённых сайтов открыты без сети и без скриптов в palmor и в Chromium (окно 1280×800, два экрана). Ни один не уронил движок. Найдено и ещё не исправлено:

- `color-scheme: dark` не красит фон пустой страницы в тёмный;
- `<svg>` без размеров внутри кнопки или flex-элемента растягивается, в Chromium он сжимается до нуля;
- `text-wrap: balance` и `hyphens: auto` не действуют, строки ломаются в других местах;
- размытие (`filter: blur`) у повёрнутой картинки обрезается;
- `scrollHeight` страницы бывает меньше высоты окна;
- `getBoundingClientRect` у фигур внутри `<svg>` возвращает нули;
- `<noscript>` виден при работающих скриптах, `onerror` у `<script>` не приходит;
- вместо видео не показывается его `poster`.
