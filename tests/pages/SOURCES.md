# Откуда взяты страницы

## Компоненты

Демонстрации из открытых библиотек, на которых построены многие компоненты каталога [21st.dev](https://21st.dev). Исходники лежат в `components/src/<библиотека>` вместе с файлом `LICENSE`. Собираются Vite и Tailwind в обычный бандл, как у настоящего приложения (`components/build.mjs`), и одинаковы для Chromium и palmor.

| Библиотека | Автор | Лицензия |
|---|---|---|
| [Magic UI](https://github.com/magicuidesign/magicui) | Magic UI | MIT, [текст](components/src/magicui/LICENSE) |
| [Motion Primitives](https://github.com/ibelick/motion-primitives) | ibelick | MIT, [текст](components/src/motion-primitives/LICENSE) |
| [Eldora UI](https://github.com/karthikmudunuri/eldoraui) | Mudunuri Bhaskara Karthikeya Varma | MIT, [текст](components/src/eldoraui/LICENSE) |

### Рабочие (20)

| Компонент | Библиотека | Файл |
|---|---|---|
| border-beam | Magic UI | [`registry/example/border-beam-demo.tsx`](components/src/magicui/registry/example/border-beam-demo.tsx) |
| shine-border | Magic UI | [`registry/example/shine-border-demo.tsx`](components/src/magicui/registry/example/shine-border-demo.tsx) |
| marquee | Magic UI | [`registry/example/marquee-demo.tsx`](components/src/magicui/registry/example/marquee-demo.tsx) |
| bento | Magic UI | [`registry/example/bento-demo.tsx`](components/src/magicui/registry/example/bento-demo.tsx) |
| dock | Magic UI | [`registry/example/dock-demo.tsx`](components/src/magicui/registry/example/dock-demo.tsx) |
| magic-card | Magic UI | [`registry/example/magic-card-demo.tsx`](components/src/magicui/registry/example/magic-card-demo.tsx) |
| animated-gradient-text | Magic UI | [`registry/example/animated-gradient-text-demo.tsx`](components/src/magicui/registry/example/animated-gradient-text-demo.tsx) |
| retro-grid | Magic UI | [`registry/example/retro-grid-demo.tsx`](components/src/magicui/registry/example/retro-grid-demo.tsx) |
| animated-beam | Magic UI | [`registry/example/animated-beam-demo.tsx`](components/src/magicui/registry/example/animated-beam-demo.tsx) |
| shimmer-button | Magic UI | [`registry/example/shimmer-button-demo.tsx`](components/src/magicui/registry/example/shimmer-button-demo.tsx) |
| animated-circular-progress-bar | Magic UI | [`registry/example/animated-circular-progress-bar-demo.tsx`](components/src/magicui/registry/example/animated-circular-progress-bar-demo.tsx) |
| orbiting-circles | Magic UI | [`registry/example/orbiting-circles-demo.tsx`](components/src/magicui/registry/example/orbiting-circles-demo.tsx) |
| neon-gradient-card | Magic UI | [`registry/example/neon-gradient-card-demo.tsx`](components/src/magicui/registry/example/neon-gradient-card-demo.tsx) |
| globe | Magic UI | [`registry/example/globe-demo.tsx`](components/src/magicui/registry/example/globe-demo.tsx) |
| animated-background | Motion Primitives | [`app/docs/animated-background/animated-tabs.tsx`](components/src/motion-primitives/app/docs/animated-background/animated-tabs.tsx) |
| dialog | Motion Primitives | [`app/docs/dialog/dialog-basic.tsx`](components/src/motion-primitives/app/docs/dialog/dialog-basic.tsx) |
| text-effect | Motion Primitives | [`app/docs/text-effect/text-effect-per-char.tsx`](components/src/motion-primitives/app/docs/text-effect/text-effect-per-char.tsx) |
| tilt | Motion Primitives | [`app/docs/tilt/tilt-card-1.tsx`](components/src/motion-primitives/app/docs/tilt/tilt-card-1.tsx) |
| accordion | Motion Primitives | [`app/docs/accordion/accordion-basic.tsx`](components/src/motion-primitives/app/docs/accordion/accordion-basic.tsx) |
| progressive-blur | Motion Primitives | [`app/docs/progressive-blur/progressive-blur-basic.tsx`](components/src/motion-primitives/app/docs/progressive-blur/progressive-blur-basic.tsx) |

### Отложенные (10)

По ним движок не настраивался: они запускаются только при итоговой проверке. Список выбран до начала исправлений.

| Компонент | Библиотека | Файл |
|---|---|---|
| highlighter | Magic UI | [`registry/example/highlighter-demo.tsx`](components/src/magicui/registry/example/highlighter-demo.tsx) |
| transition-panel | Motion Primitives | [`app/docs/transition-panel/transition-panel-card.tsx`](components/src/motion-primitives/app/docs/transition-panel/transition-panel-card.tsx) |
| striped-pattern | Magic UI | [`registry/example/striped-pattern-demo.tsx`](components/src/magicui/registry/example/striped-pattern-demo.tsx) |
| hacker-background | Eldora UI | [`registry/example/hacker-background-demo.tsx`](components/src/eldoraui/registry/example/hacker-background-demo.tsx) |
| number-ticker | Magic UI | [`registry/example/number-ticker-demo.tsx`](components/src/magicui/registry/example/number-ticker-demo.tsx) |
| grid | Eldora UI | [`registry/example/grid-demo.tsx`](components/src/eldoraui/registry/example/grid-demo.tsx) |
| map | Eldora UI | [`registry/example/map-demo.tsx`](components/src/eldoraui/registry/example/map-demo.tsx) |
| interactive-hover-button | Magic UI | [`registry/example/interactive-hover-button-demo.tsx`](components/src/magicui/registry/example/interactive-hover-button-demo.tsx) |
| logo-timeline | Eldora UI | [`registry/example/logo-timeline-demo.tsx`](components/src/eldoraui/registry/example/logo-timeline-demo.tsx) |
| photon-beam | Eldora UI | [`registry/example/photon-beam-demo.tsx`](components/src/eldoraui/registry/example/photon-beam-demo.tsx) |

`globe` и `retro-grid` рисуют через WebGL. Они остаются в списке и считаются отдельно, как «вне рамок».

## Базовые страницы и экраны

`basic/` и `screens/` написаны для этого проекта. Картинки в `img/` тоже.

## Шрифты

Inter, JetBrains Mono, Noto Sans Arabic, Noto Sans Hebrew и Noto Serif: SIL Open Font License 1.1, тексты лежат в `fonts/OFL-*.txt`. Файлы взяты из пакетов [Fontsource](https://fontsource.org).
