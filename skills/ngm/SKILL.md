---
name: ngm
description: Write, render and check videos with ngm, a GPU renderer that needs no browser. A video is React components styled with CSS, SVG and canvas, each frame a function of its number (the frame API is Remotion's core API). Use it when the user asks for ngm, when a video is to be made in React and CSS and `ngm` is installed, or when a Remotion project is to be rendered, previewed or looked at with ngm. Gives the commands, how to look at a frame 0.1 s after an edit, and what to write instead of the few things ngm stops on.
---

# Making videos with ngm

ngm renders videos written as web pages are: React components, styled with
CSS, drawn with SVG and `<canvas>`, each frame a function of its number. It
draws on the GPU with no browser, two to four times as fast as Remotion,
and makes one frame in about 0.1 s. It runs on macOS with Apple silicon and
writes H.264 MP4 with AAC sound.

The frame API is Remotion's core API, imported from `ngm` (`remotion` is
the same module): `useCurrentFrame()`, `useVideoConfig()`, `interpolate()`,
`spring()`, `<Sequence>`, `<AbsoluteFill>`, `<Img>`, `<Video>`, `<Audio>`,
`staticFile()`, `<Composition>` and `registerRoot()`. If Remotion's skills
are installed, what they teach (`Interactive`, timing props,
`@remotion/transitions`) renders too; Remotion's other packages don't (see
below). A Remotion project renders as it is when it keeps to that.

CSS animations (`@keyframes`, `animation`, Tailwind's `animate-spin` and
the like) run on the video's clock: an animation's time is the seconds
since the start of the `<Sequence>` it is in (the video's start outside
one), so it moves the same in every render. They suit what depends only
on time (a loader turning, a badge pulsing, an entrance); a value that
depends on anything else is `interpolate()`'s.

Code can measure the page as in a browser: `getBoundingClientRect()`,
`offsetWidth` and the like give Chromium's numbers, and a
`ResizeObserver` is told sizes before the frame is drawn. Sizes worked
out from `useVideoConfig()` are still simpler.

A new video needs no project: one `.tsx` file is enough (React is built
in), and `public/` beside it holds its files.

```tsx
import { AbsoluteFill, Composition, interpolate, registerRoot, useCurrentFrame } from "ngm";

const Title = () => {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ background: "#0b1023", justifyContent: "center", alignItems: "center" }}>
      <h1 style={{ color: "white", font: "800 120px system-ui", opacity: interpolate(frame, [0, 30], [0, 1]) }}>
        Hello
      </h1>
    </AbsoluteFill>
  );
};

registerRoot(() => <Composition id="Title" component={Title} width={1920} height={1080} fps={30} durationInFrames={90} />);
```

This skill is about rendering what you wrote, checking it, and the few
things to write differently.

## Commands

Run them in the video's folder.

```sh
ngm render video.tsx                          # the first composition, to out/<id>.mp4
ngm render video.tsx Title out.mp4 --props '{"title":"Hi"}'
ngm still video.tsx Title --frame 30          # one frame, to out/Title.png
ngm preview video.tsx                         # a page to scrub and play it
```

In a Remotion project, the entry can be left out:

| Instead of | Run |
|---|---|
| `npx remotion render MyComp` | `ngm render MyComp` (to `out/MyComp.mp4`) |
| `npx remotion render MyComp out.mp4 --props='{"title":"Hi"}'` | `ngm render MyComp out.mp4 --props '{"title":"Hi"}'` |
| `npx remotion still MyComp --frame=30` | `ngm still MyComp --frame 30` (to `out/MyComp.png`) |
| `npx remotion render MyComp out.mov --codec=prores --prores-profile=4444 --pixel-format=yuva444p10le --image-format=png` (transparent) | `ngm render MyComp out.mov --transparent` |
| `npx remotion render MyComp frames --sequence` | `ngm render MyComp frames/` (a PNG a frame) |
| `npx remotion render MyComp out.gif --codec=gif` | `ngm render MyComp out.gif` |
| `npx remotion studio` | `ngm preview` |

- The entry file is named first: `ngm render video.tsx` or `ngm render
  src/index.ts MyComp`. Without one, it is found as Remotion finds it
  (`package.json`'s scripts, `remotion.config.ts`'s `setEntryPoint`,
  `src/index.ts`). Without an id, the first composition is rendered.
- `ngm still` also takes `--time SECONDS`, and `-o PATH` for where the
  picture goes.
- The output's path says what it is: `.mp4` is H.264 (HEVC with
  `--codec hevc`), `.mov` ProRes, `.gif` a GIF, a path ending in `/` a
  folder of PNG frames. For an overlay (a lower third, a title over
  footage), leave the background out of the composition and render with
  `--transparent`: to a `.mov` (ProRes 4444) for editing, an `.mp4` with
  `--codec hevc` for Safari, or PNG frames. Not WebM: render PNG frames
  and convert them if the user needs one.
- `ngm` (and `remotion`, the same), `@remotion/transitions`,
  `@remotion/google-fonts`, `@remotion/fonts` and `react` are built into
  ngm. Other npm packages come
  from the project's `node_modules`, so install the project's dependencies
  if it imports any (Tailwind counts).
- `remotion.config.ts` is read only for `setEntryPoint`. Webpack overrides
  aren't needed: Tailwind 3 and 4, CSS modules and `tsconfig.json` paths
  work without them.

If `ngm` isn't installed, say so: `brew install kadaliao/tap/ngm`
installs it (https://github.com/kadaliao/ngm#quick-start). Don't fall
back to `npx remotion` without telling the user.

## Look at frames as you go

A frame takes about 0.1 s, so look at your work instead of guessing:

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

ngm doesn't quietly draw something differently from a browser. What it can't
draw stops the render with an error naming the property, the value and the
element, or the file and line:

```
ngm can't do `grid-template-columns: subgrid` yet, on <div class="card">
```

Change that one thing (the table below says to what) and render again.
CSS that Chromium ignores, such as a misspelled value, is ignored the same
way, and `cursor`, `transition` and the like are let through: they do
nothing in a video.

## What to write instead

| Stops the render | Write |
|---|---|
| `@remotion/*` packages other than `transitions`, `google-fonts` and `fonts` (`paths`, `shapes`, `noise`, `media-utils`, `motion-blur`, `three`…) | the SVG or the arithmetic in the project's own code (next section) |
| `@remotion/media` (`Video`, `Audio`) | `<Video>`, `<OffthreadVideo>` and `<Audio>` from `remotion`, with the same props (`objectFit` in `style`; `freeze` as a `<Freeze>` around it) |
| `@remotion/media-parser` (`parseMedia`) | each file's length and size as numbers in the project |
| `@remotion/captions` | the captions as an array of `{ text, startMs, endMs }` in the project, the one for the frame shown |
| `@remotion/lottie` | lottie-web held at the frame: `lottie.loadAnimation({ container, renderer: "svg", autoplay: false, animationData })` in a layout effect, then `anim.goToAndStop((frame / fps) * 1000)` in one that depends on the frame |
| `getBBox` of a group or text, `getBoundingClientRect()` of an element inside an `<svg>` | `getBoundingClientRect()` of the `<svg>`, or of an HTML element holding the text; a shape's own `getBBox()`; sizes from constants and `useVideoConfig()` |
| `subgrid` | a grid in the item with the same `grid-template-columns` |
| In columns (`columns`, `column-count`): `column-span: all`, `break-before: column`, columns in columns or in an inline-block; a flex box, grid or table taller than its column | a heading above the multi-column box, outside it; one multi-column box with blocks in it; a shorter box, or a grid instead of columns |
| A float after text in its line, or inside an inline element (`<span>`) | the float first in its block, before the text |
| A table's `<caption>`, column backgrounds, collapsed borders other than solid, percentage heights on rows or cells | a heading above the table, the background on the cells, `border-collapse: separate` or solid borders, heights in px |
| `box-shadow` or `backdrop-filter` on an inline element (`<span>`) | the span as `inline-block` |
| `backdrop-filter` on a box turned in 3D (`rotateY`, `perspective`) | a 2D turn (`rotate()`, `scale()`), or no backdrop filter while it turns |
| Form controls; a `<button>` with no background or border of its own | a `<div>` styled as the control, or the button with its own background or border |
| `font-family: -apple-system` alone | `system-ui` (headless Chromium doesn't know `-apple-system` either) |
| `counter-reset` of `list-item`, `@counter-style`, `::first-line`, `initial-letter` | a counter of your own, a predefined counter style (`simp-chinese-informal`, `cjk-decimal`…) or the number as text; a floated `::first-letter` for a drop cap |
| `hyphenate-character` other than `auto` | `hyphens: auto` with the font's own hyphen |
| SVG `<textPath>`, a position for each character (`x="1 2 3"`, `rotate`), `textLength`, `<foreignObject>`, `<animate>`; `context-fill` from a gradient | a `<tspan>` (or `<text>`) for each piece, HTML placed over the `<svg>`, attributes from the frame; the marker's own gradient |
| SVG filters displacing by the element's own picture, or lighting it (a bevel); `filter: url(#a) blur(2px)` on an element inside an `<svg>` | blurs, `feDropShadow`, `feColorMatrix`, `feComponentTransfer`, `feMorphology`, `feTurbulence` (lit by `feDiffuseLighting` too, for paper; `feDisplacementMap` by noise for ripples); one filter on the element and the other on a wrapper |
| Canvas `strokeText` after `setLineDash` | a solid stroke, or text in HTML with `-webkit-text-stroke` |
| WebGL, three.js | not in ngm: tell the user; such a video needs a renderer with a browser, such as Remotion |
| A `<TransitionSeries>` presentation other than fade, slide, wipe, flip, clock-wipe, iris and none; `motionBlur` on a transition | a presentation of your own (`{ component, props }`) |
| An odd width or height | even numbers (H.264) |
| Elements added to `document.head` | elements in the composition, or `document.body` |
| `getComputedStyle()` of a transform, a shadow or a percentage | the value from the code that set it |

A font that can't be loaded is an error, never another font. Fonts from the
network (Google Fonts, `@remotion/google-fonts`) need the network on the
first render and are cached after that.

### Without the packages ngm doesn't have

- **A line that draws itself** (for `evolvePath`):
  `<path pathLength={1} strokeDasharray={1} strokeDashoffset={1 - progress} />`,
  or a ref's `getTotalLength()` as the dash.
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

## What works

So you don't steer around what is fine: React 19; Tailwind 3 and 4, CSS
files and modules, inline styles; npm packages of components and helpers
(lucide-react, clsx…); styled-components and emotion; HTML strings
(`dangerouslySetInnerHTML`); the DOM from refs (`querySelector`,
`getComputedStyle`, `matchMedia`); portals; `<Img>`, `<Video>`, `<OffthreadVideo>`, `<Audio>`,
`staticFile()`; `calculateMetadata`, `delayRender()`, `fetch`; flexbox,
grid, positioning; 2D and 3D transforms, filters, blend modes, `clip-path`,
masks, gradients, shadows; inline SVG with gradients, masks, clip paths,
patterns and text; `<canvas>` 2D; web fonts and Google Fonts; Chinese and
Japanese text, vertical writing. The full list and what stops a render:
https://github.com/kadaliao/ngm/blob/main/docs/support.md
