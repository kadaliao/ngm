# ngm

Code-driven video, drawn on the GPU.

Compositions are React components, written the way
[Remotion](https://www.remotion.dev) writes them: ngm runs them in an
embedded JavaScript engine, lays out their elements as a browser would
(CSS boxes, flexbox, grid, text), draws each frame with
[Vello](https://github.com/linebender/vello), and encodes it in the same
process: no browser, no screenshots, no pipe to `ffmpeg`. (ffmpeg comes
in only to decode video and sound formats macOS can't, such as WebM; see
below.)

```tsx
import { AbsoluteFill, Composition, registerRoot, spring, useCurrentFrame, useVideoConfig } from "remotion";

const Hello = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const s = spring({ frame, fps });
  return (
    <AbsoluteFill style={{ background: "#0b1023", justifyContent: "center", alignItems: "center" }}>
      <div style={{ padding: "48px 96px", borderRadius: 32, background: "#1e293b", boxShadow: "0 20px 40px #000a",
                    transform: `translateY(${(1 - s) * 80}px)`, opacity: s,
                    fontFamily: "system-ui", fontSize: 96, fontWeight: 800, color: "#f8fafc" }}>
        Hello
      </div>
    </AbsoluteFill>
  );
};

registerRoot(() => <Composition id="Hello" component={Hello} width={1920} height={1080} fps={30} durationInFrames={90} />);
```

```sh
ngm render hello.tsx -o hello.mp4            # the whole video
ngm still hello.tsx --time 1.5 -o a.png      # one frame, as a PNG
ngm render Cards                             # in a Remotion project: src/index.ts, to out/Cards.mp4
ngm preview                                  # a page to look at it while writing it
```

"remotion" is an alias of "ngm", so components written for Remotion run
with their imports unchanged, as long as they keep to what ngm supports
(below). There is also a lower-level drawing API, "ngm/draw", a function
from time to shapes.

**Status:** early. macOS on Apple silicon only, H.264 MP4 (with AAC sound)
only. Stylesheets, Tailwind, npm packages, web fonts, video and audio work.
The API will change.

**ngm and Remotion's code.** ngm never runs Remotion's code. Remotion and
its `@remotion/*` packages are under the Remotion License, not an open
source one, so running them would bring that license along. ngm has its own
versions instead, written from Remotion's public documentation:
`"remotion"` itself, `@remotion/google-fonts` and `@remotion/fonts`. An
import of any other `remotion/…` or `@remotion/…` package is an error,
even when the package is installed. ngm aims to be good to use in its own
right rather than to cover every Remotion package.

## Why

Browser-based renderers draw every frame by laying out a page in headless
Chromium, screenshotting it, and handing the pixels to an encoder. That
works with everything the web can draw, and it is slow: a large part of
each frame goes to style and layout, capturing a screenshot, and moving
it between processes on its way to the encoder.

ngm keeps the authoring model (React components, a frame a pure function
of its number) and replaces the rest:

- **One GPU pass per frame for drawing.** Vello renders paths, gradients
  and text on the GPU. Groups with effects (blur, drop shadow, glow) are
  drawn into one shared atlas, so a frame with ten shadowed cards still
  costs one atlas render, one compute pass for all the effects and one
  final render.
- **Effects at reduced resolution.** Large Gaussian blurs are computed on
  a downsampled copy and sampled back with the size correction folded into
  the kernel; for radii that make the difference invisible (max error
  2/255) this is over 20 times cheaper than a full-resolution blur. A
  layer that is only blurred is drawn up to four times smaller in the
  first place, since the blur would remove the detail anyway.
- **No copies to the encoder.** Frames are converted to NV12 on the GPU
  straight into the hardware encoder's IOSurfaces (VideoToolbox), or to
  I420 for libx264, running in the same process. The finish (contrast,
  saturation, vignette, grain) is part of that conversion.
- **Both encoders at once.** The timeline is cut into chunks that each
  start on a keyframe; the hardware encoder and x264 take whole chunks as
  they free up, and the MP4 writer puts them back in order.
- **Frames in parallel.** Each drawing thread runs its own copy of the
  composition (QuickJS, so starting one costs about 2 ms), so frames are
  computed out of order across threads.

## Using it

Requirements: macOS on Apple silicon (developed on macOS 27; older versions
are untested), a recent stable Rust, and x264 for the default build:

```sh
brew install x264
cargo build --release
./target/release/ngm render examples/hello.tsx -o hello.mp4
```

`cargo build --release --no-default-features` builds without x264 (the
hardware encoder only).

ffmpeg is not needed to render, and isn't bundled. Only a composition that
uses WebM, MKV, Ogg, Opus or FLAC files needs it installed (`brew install
ffmpeg`, or `$NGM_FFMPEG` set to an ffmpeg binary); without it, such a render
stops with an error that says so. MP4, MOV, M4A, MP3, WAV and AAC are
decoded by macOS.

An entry file either registers compositions, as a Remotion project's does
(`registerRoot` with `<Composition>`, `<Still>`, `<Folder>`), or exports
one. `ngm render [entry] [id] [out.mp4]` renders the composition with that
id (the first without one) to `out/<id>.mp4` unless told where (or `-o`);
without an entry, it is the one the project's package.json scripts give
Remotion (`remotion studio src/video/index.ts`), else the one its
`remotion.config.ts` sets (`Config.setEntryPoint`), else `src/index.ts`
(or `.tsx`, `.js`, `.jsx`; or in `src/remotion/` or `remotion/`), where
Remotion looks, so a Remotion command line works with `ngm` for `npx
remotion`.
`--props '{"title": "Hi"}'` (or a JSON file) overrides its `defaultProps`;
options take `--name value` or `--name=value`. On a terminal, it shows how
many frames are done and how long is left. Any even size works (1080×1920
too), and any frame rate (29.97 too).

`ngm preview [entry]` opens a page in the browser (on 127.0.0.1, port 3100
or the next free one; `--open no` to only print the address) with the
entry's compositions: pick one, scrub or step through its frames (arrow
keys, Shift for ten), play it (Space), edit its props as JSON, and render
it to `out/<id>.mp4` in the project. Frames are drawn by the same code as
a render, one at a time on the GPU (about 10 ms for a 720p frame); when a
file the code read, a style sheet, `public/` or the Tailwind settings
change, the page shows the new code's frame. An error is shown on the page
with the lines of code it came from.

An entry imports its own files by relative path, and these modules:

| | |
|---|---|
| `"ngm"`, `"remotion"` | `useCurrentFrame`, `useVideoConfig`, `interpolate`, `interpolateColors`, `spring`, `measureSpring`, `Easing`, `random`, `AbsoluteFill`, `Sequence`, `Series`, `Loop`, `Freeze`, `Img`, `Video`, `OffthreadVideo`, `Audio`, `staticFile` (files in `public/`), `registerRoot`, `Composition` (with `calculateMetadata` and `lazyComponent`), `Still`, `Folder`, `getInputProps`, `delayRender`, `continueRender`, `cancelRender`, `useDelayRender`, `getRemotionEnvironment`, `useRemotionEnvironment`, `prefetch`, `VERSION` (of the `remotion` installed) |
| `"react"` | React 19, as the runtime embeds it |
| `"ngm/draw"` | the drawing API (below) |

A name imported from `"remotion"` that isn't in that list stops the render
with the file and line that imports it. Files are imported as TypeScript
has them: `./util.js` is `util.ts` where that is the file.

Data works as on a page. `fetch()` reads the project's files (`staticFile()`
names) and URLs (each GET is made once per render); `calculateMetadata()` can
set the length, size and props from it, and a component can load it in an
effect under `delayRender()`. Time in timers is virtual: a frame waiting on
`delayRender()` runs its promise callbacks and timers (`setTimeout`,
`setInterval`) in order at once, so a 2-second `setTimeout` costs nothing.
A handle never continued, after 30 s or with nothing left to run, stops the
render with its label. `console.log` and the rest print to the terminal;
`TextEncoder`, `TextDecoder`, `atob` and `btoa` are there too.
[`bench/data`](bench/data) is the test.

Numbers and dates are written as Chromium writes them: `toLocaleString()`
(on numbers and dates), `toLocaleDateString()`, `toLocaleTimeString()`,
`Intl.NumberFormat` (decimal, percent and currency; compact, scientific and
engineering notation; digits, rounding, grouping and signs),
`Intl.DateTimeFormat` (the fields, `dateStyle`, `timeStyle`, 12- and 24-hour
clocks, in the computer's time zone, UTC or a fixed offset) and
`Intl.PluralRules`, in 78 locales: English, German, French, Spanish,
Italian, Portuguese, Dutch, the Nordic languages, Polish, Czech, Hungarian,
Romanian, Greek, Russian, Ukrainian, Turkish, Hebrew, Japanese, Chinese,
Korean, Indonesian, Malay, Vietnamese, Hindi and Arabic (Latin digits), and
Thai numbers, with their common regions. A locale, option or time zone that
isn't there stops the render and says so, rather than writing the number
some other way.

Pictures (PNG, JPEG, WebP, GIF, AVIF) come from `staticFile()`, from
URLs (downloaded once and kept, as fonts are), from `data:` URLs, or
imported as files: `import logo from "./logo.png"` gives its path. An
SVG file in an `<img>` is drawn as vectors, sharp at any size: a
document of its own, styled only by its own `<style>` sheets, sized by
its `width` and `height`, fitted by `object-fit` and its viewBox, as
Chromium does. As a CSS background or mask picture (a file, or a
`data:image/svg+xml` URL, as patterns and Iconify-style icons are) it is
drawn the same way at the size `background-size` or `mask-size` gives,
copy by copy. Text in one, and one with only a viewBox in an `<img>`
given no size, stop the render.
TypeScript and JSX are compiled when a file is loaded
([oxc](https://oxc.rs)).

npm packages in the project's `node_modules` are imported as a bundler for
the browser would: `exports` conditions, then `browser`, `module`, `main`,
and the files and modules a package's `browser` field swaps for others
(or for nothing). The project's own aliases in `tsconfig.json` (or
`jsconfig.json`) are followed: `paths` (`"@/*": ["./src/*"]`, which in
Remotion takes a webpack override) and `baseUrl`.
ES modules load as they are; CommonJS ones through `require()`. Packages of
components and helpers (lucide-react, clsx, tailwind-merge, …) work
unchanged; packages that need the DOM, Node or the network don't.

CSS files are imported the way Remotion's webpack does it: `import
"./index.css"` applies the sheet, `import styles from "./x.module.css"`
gives the class names. With Tailwind (`@import "tailwindcss"` in the sheet,
or a `tailwind.config.js` for version 3), the project's own `tailwindcss`
builds it from the class names in the composition's files, as
`@remotion/tailwind-v4` / `@remotion/tailwind` would. Version 4 runs inside
ngm; version 3 needs Node. Sheets are cascaded as in Chromium: selectors
(`:is`, `:where`, `:not`, `:has`, `:nth-child`, attributes, combinators),
specificity, `@layer`, `!important`, nesting, `@media` (against the
video's size), `@supports`, `@import`, `@property`; `<style>` elements
count too. `::before` and `::after` make boxes as in Chromium (`content`
with strings, `attr()` and quotation marks, `<q>`'s too, laid out like any
element: inline, as blocks, flex or grid items, positioned overlays).
List items have their markers, placed and sized as Chromium draws them:
discs, circles and squares, numbers (decimal, with a leading zero,
roman, alphabetic, Greek) and strings, outside or inside the item,
numbered by the list's `start` and `reversed` and the items' `value`,
styled by `::marker` (Tailwind's `marker:`). Counters and pictures in
`content`, other counter styles, `list-style-image`, `counter-reset`
of `list-item`, `::first-line` and `::first-letter` stop the render with
an error, for now.

Fonts load the way a browser loads them: `@font-face` in a sheet or a
`<style>` element (files
next to it, in `public/`, or on the network), `FontFace` and
`document.fonts.add()` in code, Google Fonts' CSS `@import`ed in a sheet,
and ngm's versions of `@remotion/google-fonts/<Name>` (`loadFont`,
`loadVariableFont`, `fontFamily`, `getInfo`, `getAvailableFonts`) and
`@remotion/fonts` (`loadFont`). WOFF2, WOFF, TTF and OTF; `unicode-range`
too, and a face for only part of Unicode is downloaded only once text
uses a character in it (Chinese from Google Fonts: a few files, not a
hundred). The first render that uses a font from the network needs the
network; after that the files are kept in `~/Library/Caches/ngm` (or
`$NGM_CACHE`), and rendering works offline. A font that can't be had
stops the render with an error, rather than letting the video come out in
another font. A character no font in the list has comes from the font
macOS gives Chromium for it from the list's first font (Chinese under a
serif font in Songti, under a sans-serif in PingFang, under `system-ui`
in the system's PingFang UI); a family that isn't installed is Times New
Roman, as in Remotion's Chromium. Where a font has no bold or italic,
it is made bold or slanted as Chromium makes it (`font-synthesis` turns
that off).
[`bench/fonts`](bench/fonts) is the test: about 2.5/255 from Chromium.

What the layout and drawing understand, from stylesheets and inline
styles:

| | |
|---|---|
| Layout | block, flexbox and grid ([Taffy](https://github.com/DioxusLabs/taffy)), grids placed by name (`grid-template-areas`, named lines, the `grid` and `grid-template` shorthands), `order`; `position` relative, absolute and fixed, each placed in its containing block as in a browser; margins, padding, borders, `box-sizing`, sizes by content (`min-content`, `max-content`, `fit-content`, `stretch`), `min-`/`max-` sizes, `aspect-ratio`, `display: none`/`contents`; `inline-block`, `inline-flex` and pictures standing in lines of text, with `vertical-align`; `z-index` and stacking contexts, painted in a browser's order |
| Boxes | background colors, gradients (linear, radial and conic, repeating or not, with transition hints) and pictures, sized, placed and tiled (`background-size`, `-position`, `-repeat`); borders of every style (solid, dashed, dotted, double, groove, ridge, inset, outset, shaded as Chromium shades them), per-side colors and styles, widths in whole pixels as Chromium has them; `border-radius` (elliptical too); `box-shadow` (inset too); `outline` (every style) and `outline-offset`; `overflow: hidden` |
| Text | runs of text with inline elements (`<b>`, `<span style>`…) in one paragraph, those with backgrounds, borders or padding too; font family, size, weight, style; `line-height`, `letter-spacing`, `word-spacing`, `text-align`, `text-indent`, `text-transform`, `white-space`; lines broken where Chromium breaks them (not after the `/` of a URL), with `word-break`, `overflow-wrap`, `line-break` and `text-wrap: balance` or `pretty` (as Chromium evens them out); `text-decoration` (underline, overline and line-through; solid, double, dotted, dashed and wavy; color, thickness and `text-underline-offset`; drawn across what an element holds, and broken around descenders, as Chromium places them), `text-shadow`, `-webkit-text-stroke` (with `paint-order`); `text-overflow: ellipsis` and `-webkit-line-clamp`; `background-clip: text`; vertical text (`writing-mode: vertical-rl`, `sideways-rl`, `sideways-lr`, and `vertical-lr` in one line): a block of text turned, sized as Chromium sizes it, Chinese and Japanese set upright (`text-orientation: mixed` or `upright`, with the fonts' vertical forms and metrics); fullwidth punctuation trimmed as Chromium trims it (`text-spacing-trim`: `normal` or `space-all`; brackets and quotes next to each other, and a closing one fitted in at a line's end); OpenType features: `font-variant-numeric` (`tabular-nums`…), `font-variant-ligatures`, `font-kerning`, `font-feature-settings`; `font-stretch` (a face of that width, or a variable font's `wdth`); variable fonts' axes: `font-variation-settings` (over `font-weight`, as in Chromium; a font without the axis is left as it is) |
| Effects | `opacity`, `transform` (3D functions too: flattened onto the page as Chromium does, or seen in perspective, from the parent's `perspective` and `perspective-origin` or `perspective()`; boxes sharing one 3D space with `transform-style: preserve-3d`, drawn back to front; `translate`, `rotate` and `scale` too, with their axes) with `transform-origin`; `backface-visibility`; `filter`: `blur`, `drop-shadow`, `brightness`, `contrast`, `saturate`, `grayscale`, `sepia`, `invert`, `hue-rotate`, `opacity`; `mix-blend-mode` (every mode) and `isolation`; `clip-path` with `inset()`, `rect()`, `xywh()`, `circle()`, `ellipse()`, `polygon()`, `path()` and boxes; masks: `mask-image` with gradients or pictures, `mask-size`, `-position`, `-repeat`, `-origin`, `-clip`, `-composite` and `-mode`, the `mask` shorthand, and the `-webkit-` names |
| Other | `<img>` with `object-fit`, `object-position` and `image-rendering: pixelated`; inline `<svg>` (shapes, paths, groups, nested viewports, transforms, strokes with caps, joins, miters and dashes, `paint-order`, linear and radial gradients with focal points, text with `<tspan>`s, `text-anchor` and `dominant-baseline`, clip paths, masks, `<use>`, `<symbol>` and `<image>`, filters (blurs, glows, shadows: `feDropShadow`, the same made of primitives, Figma's; color matrices; CSS's filter functions); style sheet rules and Tailwind classes on the elements in it, CSS transforms about `transform-origin`); CSS colors including `hsl()`, `oklch()`, `color-mix()` and names; gradients in any color space (`in oklab`); `calc()`, `min()`, `max()`, `clamp()`; custom properties and `var()` |

To check the CSS against Chromium, [`bench/remotion/src/Features.tsx`](bench/remotion/src/Features.tsx)
has a tile for each feature above; `python3 bench/compare.py Features`
renders it with both and reports the difference (now 0.7/255 on average,
nearly all of it text anti-aliasing). [`bench/tailwind`](bench/tailwind) is
a Tailwind 4 project set up as Remotion's template does, with lucide-react,
clsx and tailwind-merge: `python3 bench/compare.py Showcase --project
bench/tailwind` (about 1.4/255).
[`Compositing.tsx`](bench/remotion/src/Compositing.tsx) does the same for
blend modes, masks and gradients (`python3 bench/compare.py Compositing`,
about 0.8/255), and [`Positioning.tsx`](bench/remotion/src/Positioning.tsx)
for containing blocks, z-index and clipping (about 0.4/255);
[`Borders.tsx`](bench/remotion/src/Borders.tsx) for border and outline
styles (about 0.5/255);
[`Decorations.tsx`](bench/remotion/src/Decorations.tsx) for text
decorations (about 3.4/255, nearly all of it the text itself);
[`Breaks.tsx`](bench/remotion/src/Breaks.tsx) for where lines break
(about 2.7/255); [`Grids.tsx`](bench/remotion/src/Grids.tsx) for grids
placed by name and `order` (about 0.2/255);
[`Perspective.tsx`](bench/remotion/src/Perspective.tsx) for boxes turned
in perspective and in `preserve-3d` (about 0.8/255);
[`Clipping.tsx`](bench/remotion/src/Clipping.tsx) for `clip-path` (about
0.3/255); [`Generated.tsx`](bench/remotion/src/Generated.tsx) for
`::before` and `::after` (about 0.3/255);
[`Patterns.tsx`](bench/remotion/src/Patterns.tsx) for SVG files as
background and mask pictures (about 0.3/255);
[`Lists.tsx`](bench/remotion/src/Lists.tsx) for list markers (about
0.4/255);
[`Leading.tsx`](bench/remotion/src/Leading.tsx) for the height of lines
whose inline elements have sizes and line heights of their own, raised
text in raised text too (about 0.8/255);
[`Stage.tsx`](bench/remotion/src/Stage.tsx) for what a composition's own
children are laid out in, a column of flex items as big as the video, as
in Remotion (about 1.0/255);
[`Vectors.tsx`](bench/remotion/src/Vectors.tsx) for inline SVG styled by
style sheets, transformed by CSS, with gradients, text, clip paths,
masks and filters (about 0.5/255). A
background or mask image ngm can't draw, such as
`image-set()` or `cross-fade()`, stops the render with an error saying so;
so does a `clip-path: url(#…)` or `filter: url(#…)` outside an `<svg>`.
Inside an `<svg>`, `<textPath>`, a `<tspan>` placed on its own,
`<foreignObject>`, markers, patterns, filter primitives ngm doesn't draw
(`feTurbulence`, `feMorphology`, lighting…) or combines differently, and
SVG's own animations (`<animate>`) stop the render, naming the element.

Video and sound: `<Video>` and `<OffthreadVideo>` draw the file's frame
at the time the frame calls for, laid out like an `<img>` (`object-fit`
and the rest apply), letterboxed unless told otherwise, as in a browser.
`<OffthreadVideo>`'s frames have the colors Remotion's own process gives
them, pixel for pixel, and `<Video>`'s Chromium's, color management
included, within a level (8-bit 4:2:0 video: H.264, HEVC, VP9); videos
with more bits, alpha or HDR come close. `<Audio>` and the videos' sound
are mixed into an AAC track. `trimBefore`/`trimAfter` (and the older
`startFrom`/`endAt`), `playbackRate`, `loop`, `muted` and `volume` (a number
or a function of the frame) work as Remotion documents them. Files come from
`staticFile()`, imports or URLs (downloaded once, like fonts). MP4, MOV,
M4A, MP3, WAV and AAC are decoded by macOS (in hardware for H.264, HEVC and
ProRes); WebM (VP8, VP9 and AV1, with alpha), MKV, Ogg, Opus and FLAC by
ffmpeg, which you install yourself for those (`brew install ffmpeg`;
Remotion bundles its own, ngm doesn't). Frames are exact: the frame shown is the one that starts at
or before the time, where a browser's video element may land a frame off.
Playback rates other than 1 change pitch with speed. [`bench/media`](bench/media)
is the test (`./make-assets.sh` makes its files).

`<canvas>` with its 2D context: paths (arcs, curves, `roundRect`,
`Path2D`, SVG path data too), fills and strokes (caps, joins, miters,
dashes), transforms, linear, radial and conic gradients, clips,
`globalAlpha` and the composite operations, and text: `fillText` (with
`textAlign`, `textBaseline`, `maxWidth`, `letterSpacing`) and
`measureText`, whose numbers are Chromium's to the font unit; pictures
(`drawImage` of a `new Image()`, an `<img>`, another canvas or an
`OffscreenCanvas`; whole or in part, with `imageSmoothingEnabled` and
`imageSmoothingQuality`), sampled, shrunk and edged as Chromium draws
them, and video frames (`onVideoFrame` of `<OffthreadVideo>` and
`<Video>`, in Chromium's colors for each); `filter`, with every CSS filter
function. A picture set as `src` is read at once (one that can't be had
stops the render) and its `load` fires on the next turn, an `<img>`'s
`onLoad` too. What is drawn is kept as shapes, and drawn into a picture as
big as the canvas's bitmap, which goes in the canvas's box as Chromium
puts it there (scaled bilinearly, `object-fit` applies). `strokeText`, a
font sized from the canvas element's (`2em`, `larger`), an SVG picture
drawn on a canvas, patterns, shadows and SVG filters
(`filter = "url(#…)"`) on a canvas aren't done yet and stop the render;
so does reading its pixels back (`getImageData`, `toDataURL`), which ngm
can't do: it draws on the GPU after the frame is made. WebGL is an error.
[`Canvas.tsx`](bench/remotion/src/Canvas.tsx),
[`CanvasImages.tsx`](bench/remotion/src/CanvasImages.tsx),
[`CanvasFilters.tsx`](bench/remotion/src/CanvasFilters.tsx) and
[`Frames.tsx`](bench/media/src/Frames.tsx) are the tests (about 0.2/255,
0.1/255, 0.1/255 and 0).

A ref to an element is an element, as on a page: what an effect sets on
it (`ref.current.style.filter = …`, `style.setProperty()`, `textContent`,
`setAttribute()`, `classList`) is drawn, and stays until React changes the
same thing. A state set in an effect is drawn in the same frame, as in
Chromium's screenshot. What needs the page laid out (`getBoundingClientRect`,
`offsetWidth`, `getBBox`, `getTotalLength`), `element.animate()` and
scrolling stop the render.

Pictures are scaled as Chromium scales them: up, bilinearly; shrunk to
half or less, from copies halved as often as fits, so a large photo
shown small or zooming doesn't shimmer; with `image-rendering:
pixelated` (or `crisp-edges`), each pixel a square.
[`Pictures.tsx`](bench/remotion/src/Pictures.tsx) is the test (about
0.2/255).

CSS ngm can't draw yet stops the render with an error that names the
property, the value and the element (`ngm can't do \`float: left\` yet (use
flex or grid), on <div class="card">`), rather than leaving it out of the
picture. Every property Remotion's Chromium knows is accounted for: drawn,
without effect in a video (`cursor`, `transition`, `user-select`…), or not
done yet, in which case a value that looks the same as leaving it out
(`float: none`) is let through. CSS animations (an `animation` with
`@keyframes` of its name) are an error too: they run on a clock, not the
frame. So are elements Chromium draws with the system's look: form
controls, and a `<button>` with no background or border of its own.

CSS that Chromium itself throws away, such as a misspelled value
(`display: flexx`) or a function it doesn't know, is thrown away the
same way and never an error: a project that renders in Remotion renders
in ngm. Which values Chromium takes is checked against Chromium itself
(`crates/ngm/src/dom/css-data.mjs`).

Not yet: boxes in `preserve-3d` that cut through each other, a box in perspective passing behind the viewer, floats, more of vertical writing (boxes, flex and grid, or decorations inside vertical text; lines of `vertical-lr` stacked; `text-combine-upright`), multi-column layout, hyphenation (a line broken at a soft hyphen, `hyphens: auto`), and
`:hover`-style states (a video has none).

The drawing API, `"ngm/draw"`, is a function from time to shapes, for when
there is no layout to do (`types/ngm.d.ts` declares it):

```ts
import { composition, group, rect, shadow, spring, text } from "ngm/draw";

export default composition({
  width: 1920, height: 1080, fps: 30, duration: 3, background: "#0b1023",
  render: (t) => {
    const s = spring(t - 0.2);
    return group({ y: (1 - s) * 80, opacity: s, effects: [shadow({ y: 20, blur: 40, color: "#000a" })] }, [
      rect({ x: 660, y: 390, width: 600, height: 300, radius: 32, fill: "#1e293b" }),
      text("Hello", { x: 960, y: 480, size: 96, weight: 800, align: "center", color: "#f8fafc" }),
    ]);
  },
});
```

| | |
|---|---|
| Shapes | `rect`, `circle`, `path` (SVG path data), `text` |
| Structure | `group` with `x`, `y`, `rotate`, `scale`, `opacity`, `effects`, `blend` (CSS's blend modes), `isolate` and `mask` |
| Effects | `blur`, `shadow`, `glow` |
| Paint | colors; `linear`, `radial` and `sweep` gradients, repeating or not |
| Motion | `progress`, `interpolate`, `spring`, `ease.*`, `mix`, `clamp`, `random(seed)` |
| Finish | `contrast`, `saturation`, `vignette`, `grain` on the composition |

`ngm render` options: `--encoder hybrid|hardware|x264` (default hybrid),
`--workers N` drawing threads, `--preset` and `--crf` for x264,
`--bitrate` (Mbit/s) for the hardware encoder, `--chunk N` frames per
chunk.

## How a frame is made

```
composition(t)  ──►  display list (JSON)  ──►  measure effect groups, pack them into an atlas
                                                     │
               ┌─────────────────────────────────────┘
               ▼
   Vello: effect-group contents into the atlas       (1 render)
   effects: blur / shadow / glow on each cell         (compute, reduced resolution)
   Vello: the frame, with the atlas cells as images   (1 render)
   finish + color conversion ──► IOSurface (NV12) ──► VideoToolbox ─┐
                             └─► I420 readback   ──► libx264 ──────┴─► chunked MP4
```

## Benchmark

Two scenes, each drawn the same way in ngm and in
[Remotion](https://www.remotion.dev) (React and CSS in headless Chromium:
`box-shadow`, `text-shadow`, `filter: blur()`, CSS gradients), with the
same layout, motion and timing:

- **cards** ([`bench/cards.ts`](bench/cards.ts)): a title with an animated
  glow, three cards with drop shadows and live bar charts, a caption.
- **dense** ([`bench/dense.ts`](bench/dense.ts)): five large color fields
  under one strong blur, 24 pulsing cards with drop shadows, live numbers
  and progress bars, 150 particles, a glowing title.

Both have a finish (contrast, saturation, vignette) and are 20 seconds of
1920×1080 at 30 fps. The Remotion versions are in
[`bench/remotion`](bench/remotion).

Remotion runs with its defaults and **tuned**: on this machine its fastest
settings were 8 tabs and `--gl=angle` (Chromium draws on the GPU), which
cut its time by half (cards) to two thirds (dense). Tuned runs also capture
PNG frames instead of JPEG, so neither renderer loses anything before
encoding (it costs Remotion no time). ngm runs with its defaults.

Apple M2 (8 cores, base model), macOS 27.3, Remotion 4.0.549. Wall time of
the whole command, median of five interleaved runs:

| | encoder | cards | dense |
|---|---|---:|---:|
| **ngm** | x264 veryfast, CRF 18 | **2.4 s** | **3.6 s** |
| Remotion, tuned | x264 veryfast, CRF 18 | 7.0 s | 10.5 s |
| **ngm** | VideoToolbox, 8 Mbit/s | **3.1 s** | **3.1 s** |
| Remotion, tuned | VideoToolbox, 8 Mbit/s | 6.6 s | 10.4 s |
| **ngm** | hybrid (both above at once) | **2.3 s** | **3.2 s** |
| Remotion, defaults | x264 medium, CRF 18 | 12.4 s | 30.9 s |

With the same encoder and settings, ngm is **2.9 times as fast** as tuned
Remotion with x264 on both scenes, and **2.1 (cards) to 3.4 times (dense)**
with VideoToolbox. Against Remotion's defaults it is 5 to 10 times as fast.

Part of the gap is a fixed cost: starting Remotion (opening the browser and
its tabs) took 2.0 s, measured by rendering a single frame, against about
0.1 s for ngm. Leaving startup out, ngm drew and encoded about 2.2 (cards)
and 2.4 times (dense) as many frames per second as Remotion with x264, so
on long videos expect a smaller gap than the table shows.

Size and quality, same order (PSNR against a near-lossless render from the
same renderer, see below):

| | encoder | cards | dense |
|---|---|---:|---:|
| ngm | x264 veryfast, CRF 18 | 2.1 MB, 54.3 dB | 11.5 MB, 47.4 dB |
| Remotion, tuned | x264 veryfast, CRF 18 | 1.9 MB, 52.5 dB | 11.5 MB, 46.8 dB |
| ngm | VideoToolbox, 8 Mbit/s | 7.1 MB, 57.3 dB | 19.4 MB, 48.3 dB |
| Remotion, tuned | VideoToolbox, 8 Mbit/s | 14.1 MB, 55.6 dB | 19.9 MB, 48.1 dB |
| ngm | hybrid | 4.7 MB, 55.5 dB | 16.1 MB, 47.9 dB |
| Remotion, defaults | x264 medium, CRF 18 | 2.4 MB, 49.7 dB | 11.1 MB, 47.2 dB |

How it was measured:

- PSNR compares each output with a near-lossless render (CRF 1; PNG frames
  for Remotion) from the same renderer: ngm and Chromium anti-alias text
  differently, so their pixels can't be compared with each other.
  Remotion's defaults score lower on cards mainly because of JPEG frames.
- Both hardware rows ask VideoToolbox for 8 Mbit/s; compare them by size
  and PSNR together.
- ngm's VideoToolbox rows are the same 3.1 s (191 frames/s) on both scenes:
  that is the hardware encoder's own limit on this chip, not drawing.
- The scenes have no film grain, which CSS can't do; grain makes video
  much harder to encode, and leaving it out of one side would be unfair.
- The machine was busy with other work during the runs (load average 4 to
  19). That affects both renderers, but numbers on an idle machine will
  differ. Runs of one configuration were within 15% of each other.

The scenes above use ngm's drawing API. ngm also renders the Remotion
project itself, unchanged (`ngm render bench/remotion/src/index.ts Cards`):
the frames come out within 1/255 on average of Remotion's own (cards; 2.6/255
for dense, where text is anti-aliased differently), and the times, medians
of three runs on the same machine, are:

| | encoder | cards | dense |
|---|---|---:|---:|
| ngm, the Remotion project | x264 veryfast, CRF 18 | 2.9 s | 4.3 s |
| ngm, the Remotion project | VideoToolbox, 8 Mbit/s | 3.0 s | 3.7 s |

So for these scenes, keeping the React code costs between nothing and a
fifth of ngm's time, and leaves it 2.4 to 2.8 times as fast as tuned
Remotion. Running React and laying out the page takes about 1 ms a frame on
cards and 5 ms on dense (350 elements), on each drawing thread.

To run it: `cargo build --release`, `npm install` in `bench/remotion`, then
`python3 bench/run.py --scene cards` (or `dense`; also `--runs`,
`--only ngm|remotion`).

## Beyond speed

Measured with [`bench/resources.py`](bench/resources.py), which samples the
whole process tree (Remotion's includes Node, every Chromium process and
ffmpeg), on the dense scene:

| | ngm | Remotion, tuned |
|---|---:|---:|
| CPU time, x264 | 20.0 s | 46.3 s |
| CPU time, VideoToolbox | **2.2 s** | 28.1 s |
| Peak memory, x264 | 1.0 GB | 3.5 GB |
| Peak memory, VideoToolbox | 0.7 GB | 3.1 GB |
| What it installs | one 14 MB executable | 977 MB of `node_modules`, 459 MB of it Chrome Headless Shell |
| Startup | 0.1 s | 2.0 s |

(On cards: CPU time 10.4 s and 1.5 s against 31.0 s and 21.0 s; peak memory
1.0 GB and 0.7 GB against 2.4 GB and 2.0 GB.)

- **CPU.** With the hardware encoder, ngm leaves the CPU almost idle (about
  2 s of CPU time for 20 s of video), because drawing, effects and color
  conversion all run on the GPU and frames go to the encoder without
  copies. You can render while doing other work, or render several videos
  at once.
- **Memory** is peak `phys_footprint`, which on Apple silicon includes GPU
  memory. Most of ngm's is fixed: each drawing thread's Vello renderer
  reserves about 165 MB of buffers whatever the scene.
- **Startup** matters for previews: `ngm still` renders a single frame to
  PNG in about 0.15 s, start to finish.
- **Color.** ngm tags its output as BT.709, the standard for HD video;
  Remotion's default output carries no color tags (its
  `--color-space=bt709` adds them).
- **License.** ngm is MIT or Apache-2.0 for everyone. Remotion is
  source-available: free for individuals, non-profits and companies of up
  to three people; larger for-profit companies need a paid company license.

What Remotion has that ngm doesn't: the whole web platform (all of CSS,
packages that need the DOM, patterns and shadows on a `<canvas>`, Lottie,
WebGL), its other
`@remotion/*` packages, a preview studio, cloud rendering, and years of use
in production. ngm draws the part of CSS listed under "Using it", and nothing
else yet.

## License

ngm is licensed under either of [Apache License, Version 2.0](LICENSE-APACHE)
or [MIT license](LICENSE-MIT), at your option.

The runtime embeds [React](https://react.dev) and react-reconciler
(MIT, Copyright (c) Meta Platforms, Inc. and affiliates); their license
notice is kept in the bundled runtime (`crates/ngm/src/script/runtime.js`).

The default build links [x264](https://www.videolan.org/developers/x264.html),
which is GPL-2.0-or-later, so a binary built with the `x264` feature (the
default) is covered by the GPL as a whole. Builds with
`--no-default-features` use only the system's hardware encoder and stay
under MIT or Apache-2.0.
