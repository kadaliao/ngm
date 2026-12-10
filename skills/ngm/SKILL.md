---
name: ngm
description: Render, preview and check a Remotion video with ngm, a GPU renderer that needs no browser. Use it when the user asks for ngm, or when `ngm` is installed and a Remotion project is to be rendered, previewed or looked at. Gives the commands that stand in for `npx remotion render`, `still` and `studio`, how to look at a frame 0.2 s after an edit, and what to write instead of the few things ngm stops on.
---

# Rendering a Remotion video with ngm

ngm renders a Remotion project as it is: the same entry file, compositions,
`public/` folder and props. It draws on the GPU with no browser, about twice
as fast as Remotion, and makes one frame in about 0.2 s. It runs on macOS
with Apple silicon and writes H.264 MP4 with AAC sound.

Write the video the way Remotion's own guidance says (its skills, if they are
installed): frames from `useCurrentFrame()`, `interpolate()`, `spring()`,
`<Sequence>`, `Interactive`, `@remotion/transitions`. This skill is about
rendering what you wrote, checking it, and the few things to write
differently.

## Commands

Run them in the project's folder.

| Remotion | ngm |
|---|---|
| `npx remotion render MyComp` | `ngm render MyComp` (to `out/MyComp.mp4`) |
| `npx remotion render MyComp out.mp4 --props='{"title":"Hi"}'` | `ngm render MyComp out.mp4 --props '{"title":"Hi"}'` |
| `npx remotion still MyComp --frame=30` | `ngm still MyComp --frame 30` (to `out/MyComp.png`) |
| `npx remotion studio` | `ngm preview` |

- The entry file is found as Remotion finds it (`package.json`'s scripts,
  `remotion.config.ts`'s `setEntryPoint`, `src/index.ts`); name it first to
  use another: `ngm render src/index.ts MyComp`. Without an id, the first
  composition is rendered.
- `ngm still` also takes `--time SECONDS`, and `-o PATH` for where the
  picture goes.
- `remotion`, `@remotion/transitions`, `@remotion/google-fonts`,
  `@remotion/fonts` and `react` are built into ngm. Other npm packages come
  from the project's `node_modules`, so install the project's dependencies
  if it imports any (Tailwind counts).
- `remotion.config.ts` is read only for `setEntryPoint`. Webpack overrides
  aren't needed: Tailwind 3 and 4, CSS modules and `tsconfig.json` paths
  work without them.

If `ngm` isn't installed, say so and point to
https://github.com/kadaliao/ngm#quick-start. Don't fall back to
`npx remotion` without telling the user.

## Look at frames as you go

A frame takes about 0.2 s, so look at your work instead of guessing:

```sh
ngm still MyComp --frame 45 -o out/check.png
```

Then read the PNG. After writing or changing a scene, look at a frame in the
middle of it, the frame where its animation has settled, and the video's
last frame. Fix what is visibly wrong (text that overflows or overlaps, an
element off the frame, a color with no contrast) before going on. When the
frames look right, `ngm render MyComp` makes the video; `ngm preview` opens
a page where the user can scrub it, and redraws when a file is saved.

## Errors

ngm doesn't quietly draw something differently from Remotion. What it can't
draw stops the render with an error naming the property, the value and the
element, or the file and line:

```
ngm can't do `float: left` yet (use flex or grid), on <div class="card">
```

Change that one thing (the table below says to what) and render again.
CSS that Chromium ignores, such as a misspelled value, is ignored the same
way, and `cursor`, `transition` and the like are let through: they do
nothing in a video.

## What to write instead

| Stops the render | Write |
|---|---|
| CSS animations (`@keyframes`, `animation`) | values from `useCurrentFrame()` through `interpolate()` or `spring()`, which Remotion needs too |
| `@remotion/*` packages other than `transitions`, `google-fonts` and `fonts` (`paths`, `shapes`, `noise`, `media-utils`, `motion-blur`, `three`, `lottie`…) | the SVG or the arithmetic in the project's own code (next section) |
| `getBoundingClientRect`, `offsetWidth`, `getBBox`, `getTotalLength` | sizes from constants and `useVideoConfig()`; flex or grid to place things |
| Floats, multi-column layout, `subgrid` | flex or grid |
| Form controls; a `<button>` with no background or border of its own | a `<div>` styled as the control, or the button with its own background or border |
| `font-family: -apple-system` alone | `system-ui` (Remotion's Chromium doesn't know `-apple-system` either) |
| CSS counters, `::first-letter`, `::first-line`, `hyphens: auto` | the number as text, a `<span>` around the letter |
| SVG `<textPath>`, a `<tspan>` with its own `x` or `y`, `<foreignObject>`, markers, `<animate>` | a `<text>` for each line, HTML placed over the `<svg>`, arrowheads as `<path>`s, attributes from the frame |
| SVG filters with `feMorphology`, `feComponentTransfer`, lighting or displacement; `filter: url(#a) blur(2px)` | blurs, `feDropShadow`, `feColorMatrix`, `feTurbulence`; one filter on the element and the other on a wrapper |
| Canvas `shadowBlur`, `createPattern`, `strokeText`, `getImageData`, `toDataURL` | `ctx.filter = "drop-shadow(0 4px 8px #0008)"`, the tile drawn in a loop, text as paths or in HTML |
| WebGL, three.js, Lottie | not in ngm: tell the user, and render that video with Remotion |
| A `<TransitionSeries>` presentation other than fade, slide, wipe, flip, clock-wipe, iris and none; `motionBlur` on a transition | a presentation of your own (`{ component, props }`) |
| An odd width or height | even numbers (H.264) |
| Elements added to `document.body` | elements in the composition |

A font that can't be loaded is an error, never another font. Fonts from the
network (Google Fonts, `@remotion/google-fonts`) need the network on the
first render and are cached after that.

### Without the packages ngm doesn't have

- **A line that draws itself** (for `evolvePath` or `getTotalLength`):
  `<path pathLength={1} strokeDasharray={1} strokeDashoffset={1 - progress} />`.
- **Shapes** (for `@remotion/shapes`): `<circle>`, `<rect>`, `<polygon>` and
  `<path>` written out; a pie slice is an arc in a path, or a circle's
  stroke with `strokeDasharray`.
- **Grain and paper** (for `@remotion/noise` as texture): an `<svg>` over
  the frame whose `<rect>` has a filter of `<feTurbulence>`, alone or
  through `<feColorMatrix>`, under `opacity` or `mix-blend-mode`; give
  `seed` the frame number for grain that moves.
- **Wobble and drift** (for `noise2D` and its like): sums of sines of the
  frame, or `random(seed)` from `remotion` eased between frames.
- **Motion blur on a moving digit or object**: `<feGaussianBlur
  stdDeviation="0 8" />` blurs down the page only (`"8 0"` across), applied
  with `filter: url(#id)`.
- **Sound that drives the picture** (`@remotion/media-utils`): there is no
  audio analysis; compute the numbers beforehand and import them as JSON.

## What works as in Remotion

So you don't steer around what is fine: React 19; Tailwind 3 and 4, CSS
files and modules, inline styles; npm packages of components and helpers
(lucide-react, clsx…); `<Img>`, `<Video>`, `<OffthreadVideo>`, `<Audio>`,
`staticFile()`; `calculateMetadata`, `delayRender()`, `fetch`; flexbox,
grid, positioning; 2D and 3D transforms, filters, blend modes, `clip-path`,
masks, gradients, shadows; inline SVG with gradients, masks, clip paths,
patterns and text; `<canvas>` 2D; web fonts and Google Fonts; Chinese and
Japanese text, vertical writing. The full list and what stops a render:
https://github.com/kadaliao/ngm/blob/main/docs/support.md
