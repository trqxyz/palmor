# Исправления, полезные для Blitz

Ничего не отправлено: для PR в чужие репозитории нужно разрешение заказчика.

## Свои исправления в `engine/`

| Что | Зачем |
|---|---|
| Флажки и переключатели меняются до обработчиков `click` и откатываются при `preventDefault()`, `click()` из скрипта не двигает фокус | Без этого `onChange` в React не срабатывает |
| Раскладка пропускается, если ничего не изменилось; `:hover` обновляется раз в кадр | Скорость: чтение геометрии из скрипта не пересчитывает стили |
| Поля, рамки и фон строчных элементов, их прямоугольники |  |
| Таблицы: `min-width`, `max-width`, высоты, `rowspan`, `caption`, прямоугольники строк, анонимные ячейки, атрибут `border` |  |
| Родной вид полей: меню, списки, ползунки, `progress`, `meter`, `accent-color` |  |
| Container queries, `contain-intrinsic-size`, пересчёт `@keyframes` при смене размера контейнера | Нужны компонентам на Tailwind v4 |
| Motion path (`offset-*`) | Светящиеся рамки |
| Модальный `<dialog>`: `::backdrop`, `:modal`, недоступность остального | Поверх #1997 |
| `position: sticky`, `-webkit-line-clamp`, `tab-size`, все стили списков |  |
| Стили документа внутри SVG, повтор и скругление SVG-картинок |  |
| `text-decoration` для вложенных блоков, базовая линия `inline-flex` |  |
| Позиционированные блоки рисуются внутри своего слоя и по порядку дерева | Абсолютный потомок не получал `opacity` родителя, а фон с `position: absolute` закрывал контент |
| Фоновая картинка `body` и `html` занимает всё окно | Градиент обрывался на высоте `body` |
| `backdrop-filter` поверх любого рендерера с фильтрами, длины в фильтрах с учётом масштаба экрана |  |
| `<picture>` и `<source>`; текст `alt` вместо незагруженной картинки |  |
| Стили анимаций считаются один раз за кадр, слой `opacity` не больше того, что в нём нарисовано | Скорость: кадр 500 анимаций почти втрое быстрее |
| Раскладка ячеек таблицы сохраняется между проходами (вместе с правкой Taffy) | Скорость: щелчок в таблице на 10 000 строк |
| Схлопнутые рамки таблиц выбираются для каждой границы отдельно: ячейки, строки, группы, таблица | Все рамки брали вид верхней рамки первой ячейки, линии под строками пропадали |
| Отметка `checked`, поставленная скриптом до вставки поля в страницу, сохраняется |  |
| У элементов с сотнями детей хранятся общие границы каждых 64 детей | Скорость: рисование и поиск под курсором не трогают невидимое. Прокрутка таблицы на 10 000 строк: 64 % ядра → 11 % |
| Рамки строчных элементов ищутся по индексу | Скорость: рисование длинного абзаца росло квадратично |
| 3D-преобразования целиком: `perspective`, `preserve-3d`, `backface-visibility`, попадание курсора, порядок по глубине | Раньше матрица сплющивалась в плоскую. Прошло ещё 149 тестов css-transforms |
| Проценты в SVG без `viewBox` считаются от показанного размера, и для картинок и фонов тоже | usvg берёт вместо него 100×100 |
| Прямоугольники элементов внутри SVG; картинки вне документа загружаются |  |
| `text-wrap: balance`, вместе с `line-clamp` |  |
| Имена, значения, состояния и границы для экранных дикторов, щелчок и фокус от них |  |
| Фильтры на строчных элементах; фильтр выходит за блок с `overflow: hidden` | Раньше размытие и тень обрезались |
| `position: sticky` у строк и групп строк таблицы; `overflow` обрезает потомков с `z-index` |  |
| Атрибуты `width` и `height` картинки задают её пропорции, пока она не загружена | Страница не прыгает при загрузке картинок |
| `overflow` у `body` переходит к окну, сам `body` не обрезает и не прокручивается | После прокрутки из скрипта страница была пустой |
| SVG с шириной в процентах внутри блока по содержимому считается за 300 px | Значки растягивались на всё окно |

Каждое исправление отдельным коммитом: `git log b439e744..HEAD -- engine`.

## Исправления в зависимостях (`vendor/`)

Первым коммитом каждая библиотека добавлена без изменений, правки идут следом.

| Библиотека | Что изменено |
|---|---|
| vello_cpu, anyrender_vello_cpu | Цветовые фильтры (`grayscale`, `brightness`, `hue-rotate` и другие) и цепочки фильтров. Обрезка слоя с фильтром строится в координатах родителя |
| taffy | Поперечный размер flex-элемента с `aspect-ratio` считается после растяжения. Кэш раскладки хранит измерения «по содержимому» и «со стилями» рядом, а не вытесняет одни другими. Измерения помнят базовую линию: без неё строка с `inline-block` внутри flex становилась выше после любой новой раскладки. Сетка с колонками `fr`, которая меряется по содержимому, не шире доступного места. Колонка с переносом меряется по полной высоте. `min-width` и `max-width` блока принимают `min-content`, `max-content` и `fit-content`. Собственные тесты Taffy проходят (7448) |
| parley | Пробелы на краях строчных элементов, позиции табуляции, сдвиг `sub` и `sup` как в браузерах, цветные шрифты для эмодзи. Готовая разметка текста отдаёт неиспользуемую память |
| fontique | Замены для Arial, Times и других с теми же размерами букв, запоминание найденных замен |
| stylo | Включены container queries, motion path, `accent-color`, `contain-intrinsic-size`, `-webkit-line-clamp`; жёлтый цвет `Mark` |

## Перенесённые PR (71)

Авторы сохранены в истории git, ссылка на PR есть в сообщении коммита. Часть изменений подогнана под соседние.

| PR | Автор | Что | Коммит |
|---|---|---|---|
| [#1562](https://github.com/DioxusLabs/blitz/pull/1562) | GoCoder | Paint outlines and outset box shadows inside effect layers | `e76193af` |
| [#1564](https://github.com/DioxusLabs/blitz/pull/1564) | Ardeshir Javaherchi | Skip painting lines of a paragraph that are outside the clip rect | `cbf4701d` |
| [#1567](https://github.com/DioxusLabs/blitz/pull/1567) | GoCoder | Implement :focus-visible modality tracking and FocusOptions | `90f6b4e1` |
| [#1586](https://github.com/DioxusLabs/blitz/pull/1586) | Nico Burns | Let usvg resolve currentColor against the element that uses it | `45780f40` |
| [#1612](https://github.com/DioxusLabs/blitz/pull/1612) | Nico Burns | Fix repeating gradient radial phase and zero-length period | `1660d0a9` |
| [#1620](https://github.com/DioxusLabs/blitz/pull/1620) | GoCoder | inherit ancestor cursor over anonymous blocks and restyled controls | `a3b723d5` |
| [#1651](https://github.com/DioxusLabs/blitz/pull/1651) | Petra | Don't move a scroll container's client rect by its own scroll offset | `02be3cec` |
| [#1652](https://github.com/DioxusLabs/blitz/pull/1652) | Petra | Apply a scroll container's scroll offset inside its transform | `2e4b5200` |
| [#1657](https://github.com/DioxusLabs/blitz/pull/1657) | GoCoder | Delegate label hover and active state to controls | `14a03f89` |
| [#1663](https://github.com/DioxusLabs/blitz/pull/1663) | Bernardo Pereira | Resolve percentage heights through inline flow wrappers | `f9dd5ae1` |
| [#1665](https://github.com/DioxusLabs/blitz/pull/1665) | Bahadır | Never serialize empty HTML elements with self-closing syntax | `9f4f0e09` |
| [#1668](https://github.com/DioxusLabs/blitz/pull/1668) | Luís Duarte | Clear layout_parent on nodes that outlive their layout parent | `70d486ce` |
| [#1669](https://github.com/DioxusLabs/blitz/pull/1669) | Rui Figueira | Apply the opacity of inline boxes to their text | `c0cf043c` |
| [#1673](https://github.com/DioxusLabs/blitz/pull/1673) | Carl | Select a word on double click and a paragraph on triple click in page text | `bc5bfdef` |
| [#1685](https://github.com/DioxusLabs/blitz/pull/1685) | Noir-Lime | Support background-blend-mode | `857975c7` |
| [#1698](https://github.com/DioxusLabs/blitz/pull/1698) | zhangzhaohong-dev | Honor CSS gradient color interpolation in blitz-paint | `4037537f` |
| [#1700](https://github.com/DioxusLabs/blitz/pull/1700) | Bahadır | Size auto-layout table columns as Chromium does | `2bbc292a` |
| [#1701](https://github.com/DioxusLabs/blitz/pull/1701) | Bahadır | Do not apply an inline root's own vertical-align to its text | `52349005` |
| [#1702](https://github.com/DioxusLabs/blitz/pull/1702) | Bahadır | Do not count collapsed table cell borders twice | `f5d93421` |
| [#1705](https://github.com/DioxusLabs/blitz/pull/1705) | GoCoder | latch wheel and trackpad scroll gestures to target scroller | `1ebbacd0` |
| [#1713](https://github.com/DioxusLabs/blitz/pull/1713) | GoCoder | implement default keyboard scrolling | `832201f3` |
| [#1723](https://github.com/DioxusLabs/blitz/pull/1723) | zhangzhaohong-dev | Paint CSS image-set background and mask layers | `5a131cd9` |
| [#1724](https://github.com/DioxusLabs/blitz/pull/1724) | zhangzhaohong-dev | Handle zero and negative ordered-list start values | `d1a88afa` |
| [#1725](https://github.com/DioxusLabs/blitz/pull/1725) | zhangzhaohong-dev | Support decimal-leading-zero list markers | `34190928` |
| [#1726](https://github.com/DioxusLabs/blitz/pull/1726) | zhangzhaohong-dev | Use the rounded margin box for CSS clip-path | `defca698` |
| [#1727](https://github.com/DioxusLabs/blitz/pull/1727) | zhangzhaohong-dev | Establish stacking contexts for will-change hints | `b783ceb8` |
| [#1756](https://github.com/DioxusLabs/blitz/pull/1756) | zhangzhaohong-dev | Honor transform contexts for fixed backgrounds | `258164f1` |
| [#1759](https://github.com/DioxusLabs/blitz/pull/1759) | zhangzhaohong-dev | Clip the document canvas with the root element | `77d118ac` |
| [#1777](https://github.com/DioxusLabs/blitz/pull/1777) | zhangzhaohong-dev | Preserve inline static positions across hidden blocks | `c96480b7` |
| [#1784](https://github.com/DioxusLabs/blitz/pull/1784) | GoCoder | honor root/body viewport overflow and containing-block scroll chaining | `d19860b2` |
| [#1798](https://github.com/DioxusLabs/blitz/pull/1798) | zhangzhaohong-dev | Apply CSS transforms to DOM client rectangles | `fd2e3ae2` |
| [#1804](https://github.com/DioxusLabs/blitz/pull/1804) | zhangzhaohong-dev | Resolve inline CSSOM margin and padding against the containing block | `07624a65` |
| [#1805](https://github.com/DioxusLabs/blitz/pull/1805) | zhangzhaohong-dev | Preserve image aspect ratio with one-axis round repeats | `e22a9168` |
| [#1806](https://github.com/DioxusLabs/blitz/pull/1806) | zhangzhaohong-dev | Extend spaced background repeats to the painting area | `27c27d39` |
| [#1808](https://github.com/DioxusLabs/blitz/pull/1808) | Devah Schaefers | Don't split inline content around a display: none box | `39c77c1f` |
| [#1810](https://github.com/DioxusLabs/blitz/pull/1810) | Devah Schaefers | Don't make a table shorter than its rows | `3bfeedbd` |
| [#1811](https://github.com/DioxusLabs/blitz/pull/1811) | Devah Schaefers | Fixed table layout: scale percentages that add up to more than 100% | `511cefd5` |
| [#1815](https://github.com/DioxusLabs/blitz/pull/1815) | Danila Poyarkov | Draw a text input's placeholder in the style of its ::placeholder | `e3bcccdf` |
| [#1822](https://github.com/DioxusLabs/blitz/pull/1822) | GoCoder | decouple dispatched hover boundary target from CSS hover state | `11e0b802` |
| [#1826](https://github.com/DioxusLabs/blitz/pull/1826) | MHHukiewitz | Enable the `:has()` selector, with invalidation | `31e755b4` |
| [#1835](https://github.com/DioxusLabs/blitz/pull/1835) | Netix6 | Activate focused buttons and controls with Enter and Space | `93bf582a` |
| [#1846](https://github.com/DioxusLabs/blitz/pull/1846) | Adrià | Select all page text with Ctrl+A | `d3d1ecfd` |
| [#1861](https://github.com/DioxusLabs/blitz/pull/1861) | Nico Burns | Stop retaining unused decoded images in Blitz DOM | `0df8339e` |
| [#1902](https://github.com/DioxusLabs/blitz/pull/1902) | Nico Burns | Apply text-align to single-line inputs | `33a65bc2` |
| [#1933](https://github.com/DioxusLabs/blitz/pull/1933) | GoCoder | Dispatch click to the common ancestor of pointerdown and pointerup | `a44bbc8b` |
| [#1938](https://github.com/DioxusLabs/blitz/pull/1938) | Nico Burns | Fix shrink-to-fit width for inline-flex and inline-grid | `272e5e9c` |
| [#1942](https://github.com/DioxusLabs/blitz/pull/1942) | Augusto Amaral | serialize currentColor in legacy rgb() syntax for usvg | `4d0af634` |
| [#1949](https://github.com/DioxusLabs/blitz/pull/1949) | GoCoder | evaluate CSS counter()/counters() and counter-reset/set/increment in pseudo-elements | `bc02dd99` |
| [#1973](https://github.com/DioxusLabs/blitz/pull/1973) | Nico Burns | Respect overflow clipping when hit testing descendants | `e5b8c16e` |
| [#1978](https://github.com/DioxusLabs/blitz/pull/1978) | Phoenix | Recollect inline boxes when the baseline shift changes | `7a7afad4` |
| [#1979](https://github.com/DioxusLabs/blitz/pull/1979) | Phoenix | Clear :hover and :active on elements in a removed subtree | `688097ae` |
| [#1984](https://github.com/DioxusLabs/blitz/pull/1984) | GoCoder | resolve circle() percentage radius per CSS Shapes L1 and cull zero-area clip-path | `07e145da` |
| [#1992](https://github.com/DioxusLabs/blitz/pull/1992) | Nico Burns | Isolate mix-blend-mode inside stacking contexts | `79b7a174` |
| [#1997](https://github.com/DioxusLabs/blitz/pull/1997) | Phoenix | Add a top layer for popovers | `c9134639` |
| [#2006](https://github.com/DioxusLabs/blitz/pull/2006) | zhangzhaohong-dev | Support the indeterminate state on native checkboxes | `67ffa35e` |
| [#2015](https://github.com/DioxusLabs/blitz/pull/2015) | Nico Burns | Paint box-shadow on fragmented inline spans | `b8fac894` |
| [#2016](https://github.com/DioxusLabs/blitz/pull/2016) | GoCoder | parse innerHTML fragments inside a detached root | `0a4274d2` |
| [#2018](https://github.com/DioxusLabs/blitz/pull/2018) | Turbolet85 | sync <textarea> editor on reactive text and value mutations | `bb326062` |
| [#2032](https://github.com/DioxusLabs/blitz/pull/2032) | Nico Burns | Add text-overflow support to parley_web | `f921940d` |
| [#2033](https://github.com/DioxusLabs/blitz/pull/2033) | Nico Burns | Implement text-overflow using parley_web | `8b821ec8` |
| [#2048](https://github.com/DioxusLabs/blitz/pull/2048) | bogdan.vakulenko | Paint borrowed textarea layouts and skip offscreen lines | `28614655` |
| [#2050](https://github.com/DioxusLabs/blitz/pull/2050) | Matthew Hall | Paint gradient backgrounds of up to 50,000 tiles | `7a5d65bb` |
| [#2051](https://github.com/DioxusLabs/blitz/pull/2051) | Matthew Hall | Don't clip an unclipped opacity or filter layer to the border box | `c5fe6549` |
| [#2053](https://github.com/DioxusLabs/blitz/pull/2053) | Nico Burns | Support CSS subgrid | `a95583e2` |
| [#2060](https://github.com/DioxusLabs/blitz/pull/2060) | Alex | Try the next @font-face source when one fails to load | `5edc8793` |
| [#2061](https://github.com/DioxusLabs/blitz/pull/2061) | Ali-Karaki | Rebuild tables when border-spacing, border-collapse or table-layout changes | `ac41daa6` |
| [#2067](https://github.com/DioxusLabs/blitz/pull/2067) | Justin Walsh | Size buttons and selects by their border box | `04612ff6` |
| [#2070](https://github.com/DioxusLabs/blitz/pull/2070) | GoCoder | add anonymous fieldset-content box layout | `677313b8` |
| [#2078](https://github.com/DioxusLabs/blitz/pull/2078) | Rothy | Give text fields their own text color | `92e95778` |
| [#2081](https://github.com/DioxusLabs/blitz/pull/2081) | Rothy | Support srcset and sizes on img | `d0b560c9` |
| [#2093](https://github.com/DioxusLabs/blitz/pull/2093) | Rothy | Press the default button when Enter submits a form | `3977ece6` |

## Рассмотренные и не перенесённые (15)

| PR | Что | Почему нет |
|---|---|---|
| [#2066](https://github.com/DioxusLabs/blitz/pull/2066) | Isolate stacked clipped outset box shadows | Лишний слой на каждую тень: заметно медленнее |
| [#2089](https://github.com/DioxusLabs/blitz/pull/2089) | Toggle checkboxes before the listeners of a click | Уже сделано у нас раньше (`ClickActivation`) |
| [#1619](https://github.com/DioxusLabs/blitz/pull/1619) | Conform `<label>` control resolution | То же |
| [#1622](https://github.com/DioxusLabs/blitz/pull/1622) | DOM `change` event for checkbox and radio | То же |
| [#1887](https://github.com/DioxusLabs/blitz/pull/1887) | Paint outlines after element content | Сделано своё: учитывает слои эффектов |
| [#1660](https://github.com/DioxusLabs/blitz/pull/1660) | Propagate text decorations into block children | Сделано своё, шире |
| [#2068](https://github.com/DioxusLabs/blitz/pull/2068) | Deterministic caret blinking | Конфликтует с нашими полями ввода, пользы для приложений мало |
| [#1730](https://github.com/DioxusLabs/blitz/pull/1730) | Defer propagated body overflow clipping | Покрыто перенесённым #1784 |
| [#1767](https://github.com/DioxusLabs/blitz/pull/1767) | Paint block backgrounds before sibling inline content | Правильно по стандарту, но удваивает обход блоков. Записано в известные проблемы |
| [#1717](https://github.com/DioxusLabs/blitz/pull/1717) | Fractional CSS viewport size | Не нужно: размер окна в целых пикселях |
| [#1598](https://github.com/DioxusLabs/blitz/pull/1598) | Parse stylesheets against their response URL | Важно только при перенаправлениях HTTP, а `fetch` в palmor их не выполняет |
| [#1729](https://github.com/DioxusLabs/blitz/pull/1729) | Honor visible overflow on raster images | Редкий случай (`overflow: visible` на картинке) |
| [#2027](https://github.com/DioxusLabs/blitz/pull/2027) | Multi-row selects as list boxes in AccessKit | Полезно для экранных дикторов. Кандидат на следующий перенос |
| [#1627](https://github.com/DioxusLabs/blitz/pull/1627) | Drain font requests from each font context | Большая перестройка загрузки шрифтов, у приложений шрифты внутри программы |
| [#1929](https://github.com/DioxusLabs/blitz/pull/1929) | Border model of table cells | 22 файла поверх уже переписанных у нас таблиц |

## Замеченные ошибки, обойдённые в `crates/`

- Содержимое `<template>` не освобождается вместе с элементом.
