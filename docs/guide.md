# Guide

**English** · [简体中文](guide.zh-CN.md)

How to install ngm, run it, and what a composition can use. For the CSS,
SVG and canvas features in detail, see [What's supported](support.md).

A video is React components, styled with CSS and drawn with SVG and
canvas as on a web page, each frame a function of its number. The frame
API (`useCurrentFrame`, `interpolate`, `spring`, `<Sequence>`,
`<Composition>`…) is Remotion's core API, imported from `"ngm"` (or
`"remotion"`, the same module): people and agents already know it. ngm
doesn't follow Remotion beyond it.

- [Install](#install)
- [Commands](#commands)
- [Coming from Remotion](#coming-from-remotion)
- [With an AI agent](#with-an-ai-agent)
- [What you can import](#what-you-can-import)
- [Files, packages and styles](#files-packages-and-styles)
- [Fonts](#fonts)
- [Pictures](#pictures)
- [Video and sound](#video-and-sound)
- [Data, timers and fetch](#data-timers-and-fetch)
- [Numbers and dates](#numbers-and-dates)
- [CSS animations](#css-animations)
- [Refs and effects](#refs-and-effects)
- [When something isn't supported](#when-something-isnt-supported)
- [The drawing API: ngm/draw](#the-drawing-api-ngmdraw)
- [Environment variables](#environment-variables)

## Install

You need a Mac with Apple silicon and macOS 26 or later.

```sh
brew install kadaliao/tap/ngm
```

Homebrew installs the release's binary: one file, `ngm`, that needs
nothing else. `brew upgrade ngm` gets the next release.

To build it yourself, with a recent stable [Rust](https://rustup.rs):

```sh
brew install x264
git clone https://github.com/kadaliao/ngm && cd ngm
cargo build --release
```

The program is `target/release/ngm`: one file that needs nothing else. Put
it in a folder on your PATH, for example `sudo cp target/release/ngm
/usr/local/bin/`.

`cargo build --release --no-default-features` builds without x264, with the
hardware encoder only (and without x264's GPL, see the
[README](../README.md#license)).

ffmpeg is not needed to render and isn't bundled. Only a composition that
uses WebM, MKV, Ogg, Opus or FLAC files needs it (`brew install ffmpeg`, or
`$NGM_FFMPEG` set to an ffmpeg binary); without it, such a render stops with
an error that says which file and how to install it. MP4, MOV, M4A, MP3, WAV
and AAC are decoded by macOS.

## Commands

```
ngm render  [entry.tsx] [composition-id] [out.mp4 | .mov | .gif | frames/] [options]
ngm still   [entry.tsx] [composition-id] [out.png] [--frame N | --time SECONDS]
ngm preview [entry.tsx] [composition-id] [--port N] [--open no]
```

Each part is optional:

- **The entry** is a file that registers compositions, as a Remotion
  project's does (`registerRoot` with `<Composition>`, `<Still>`,
  `<Folder>`), or that exports one. Without it, ngm looks where Remotion
  looks: the entry `package.json`'s scripts give `remotion` (`remotion
  studio src/video/index.ts`), else the one `remotion.config.ts` sets
  (`Config.setEntryPoint`), else `src/index.ts` (or `.tsx`, `.js`, `.jsx`;
  or in `src/remotion/` or `remotion/`).
- **The composition id** picks one; without it, the first is rendered.
- **The output** is `out/<id>.mp4` (or `out/<id>.png` for a still) in the
  project, unless given, as a third argument or with `-o PATH`. What a
  video is follows from its path ([Output](#output)).

```sh
ngm render                                   # the first composition, to out/<id>.mp4
ngm render Intro                             # the composition "Intro"
ngm render src/index.ts Intro intro.mp4      # all three given
ngm render Intro --props '{"title": "Hi"}'   # props as JSON...
ngm render Intro --props props.json          # ...or from a file
ngm still Intro --frame 30                   # one frame, as a PNG
ngm still Intro --time 1.5 -o cover.png
ngm render Title title.mov --transparent     # ProRes 4444 with alpha
ngm render Intro intro.gif                   # a GIF
ngm render Intro frames/                     # a PNG for each frame
ngm preview                                  # a page in the browser
```

Options take `--name value` or `--name=value`.

| Option | Commands | |
|---|---|---|
| `--props JSON\|FILE` | all | input props, over the composition's `defaultProps` |
| `-o PATH` | render, still | where the video or picture goes |
| `--frame N`, `--time SECONDS` | still | which frame (default 0) |
| `--exact` | all | draw color filters and gradients as Chromium does, slower (below) |
| `--transparent` | render, still | draw on nothing: no background, the alpha kept ([Output](#output)) |
| `--codec h264\|hevc\|prores` | render | what the video is, where its path allows more than one ([Output](#output)) |
| `--encoder hybrid\|hardware\|x264` | render (H.264) | who encodes: both at once (default), VideoToolbox, or x264 |
| `--crf N` | render (H.264) | x264 quality (default 18; lower is better) |
| `--preset NAME` | render (H.264) | x264 speed (default `veryfast`) |
| `--bitrate MBPS` | render (H.264, HEVC) | the hardware encoder's bitrate (default 12 at 1080p30 for H.264, 8 for HEVC, scaled to size and frame rate) |
| `--workers N` | render | drawing threads (default 3) |
| `--chunk N` | render (H.264, HEVC) | frames per chunk, each starting on a keyframe (default 60) |
| `--port N` | preview | the port (default 3100, or the next free one) |
| `--open no` | preview | only print the address, don't open a browser |

On a terminal, `render` shows how many frames are done and how long is
left. Any even size renders (1080×1920 too) at any frame rate (29.97 too);
an odd size stops with an error, since H.264's 4:2:0 color can't hold it.

`--encoder hybrid` cuts the video into chunks that each start on a
keyframe; the hardware encoder and x264 take whole chunks as they free up,
and the MP4 writer puts them back in order. It is usually the fastest.
`hardware` leaves the CPU nearly idle; `x264` gives the smallest file for
its quality.

`--exact` draws two things the slower way Chromium does. An element with a
color filter (`filter: contrast(1.1)`, `saturate()`, `brightness()` and the
like) is drawn into an 8-bit layer of its own and filtered there, and
each gradient is mixed from its stops and dithered as Skia does. By
default ngm multiplies a color filter into the colors the element draws,
draws gradients from colors sampled along them, and dithers a frame that
has a gradient once, as it is written: a level or so of 255 off where
those are, nothing moved or missing, and much faster where a filter or
gradients cover the whole frame ([Benchmark](benchmark.md#speed)). ngm
doesn't aim to match Remotion pixel for pixel, with or without it; it is
there for the rare frame where that level matters.

### Output

What `render` writes follows from the path, and `--codec` where a
container takes more than one:

| Path | What it is |
|---|---|
| `.mp4` (the default) | H.264, tagged as BT.709, with an AAC track when the composition has sound; HEVC with `--codec hevc` (a third smaller for the same look) |
| `.mov` | ProRes 422 HQ with AAC sound, for editing in Final Cut, Premiere, DaVinci Resolve; HEVC with `--codec hevc` |
| `.gif` | an animated GIF that loops, no sound |
| a folder (a path ending in `/`) | a PNG for each frame, `0000.png` on, no sound |

`--transparent` draws the frames on nothing: the composition's background
(black unless it gives one) is left out, and what the page doesn't cover
stays see-through. A lower third or a title to put over footage is
written as any composition is, without a background of its own, then:

| | For | |
|---|---|---|
| `ngm render Title title.mov --transparent` | editing | ProRes 4444, its alpha straight (where an editor asks, as After Effects and DaVinci Resolve can) |
| `ngm render Title title.mp4 --codec hevc --transparent` | Safari, Apple's apps | HEVC with alpha, its colors premultiplied (as Apple's tools write it) |
| `ngm render Title frames/ --transparent` | anything | PNGs, straight alpha |
| `ngm render Title title.gif --transparent` | | a GIF, whose pixels are there or not: those more than half covered are drawn |
| `ngm still Title --transparent` | | a PNG still |

H.264 has no alpha: `--transparent` with an `.mp4` of it is an error.
Chrome and Firefox play transparent video as WebM (VP9), which ngm
doesn't write.

HEVC and ProRes are VideoToolbox's (in hardware, ProRes from M1 Pro and
M2 up). ProRes is large: a minute of 1080p30 is about 1.7 GB as 422 HQ,
2.5 GB as 4444. A GIF has 256 colors a frame (made for each frame, so
gradients band) and at most 50 frames a second: above that it takes every
second frame (or third…), and it is slow to make, as are PNG frames:
making the colors or compressing takes the CPU most of the time.
`--codec h264`, `hevc` and `prores` are taken where the path agrees, as
Remotion's commands have them.

### Preview

`ngm preview` opens a page in the browser (on 127.0.0.1, port 3100 or the
next free one) with the entry's compositions:

- pick one, scrub or step through its frames (arrow keys, Shift for ten),
  play it (Space);
- edit its props as JSON;
- render it to `out/<id>.mp4` in the project.

Frames are drawn by the same code as a render, one at a time on the GPU
(about 10 ms for a 720p frame). When a file the code read, a style sheet,
`public/` or the Tailwind settings change, the page shows the new code's
frame. An error is shown on the page with the lines of code it came from.

## Coming from Remotion

A Remotion project renders with ngm as it is, as long as it keeps to what
ngm supports. What to know:

- **Same commands, same places.** `ngm render`, `ngm still` and `ngm
  preview` take what `npx remotion render`, `still` and `studio` take: the
  entry, the composition id, the output, `--props`. Files in `public/` are
  `staticFile()`s, as in Remotion.
- **`remotion.config.ts` is read only for `setEntryPoint`.** Its other
  settings (codec, concurrency, image format, webpack overrides) are
  Remotion's and don't apply. You don't need the webpack overrides:
  Tailwind and `tsconfig.json` paths work without them.
- **`remotion` is ngm's own.** ngm never runs Remotion's code (the Remotion
  License isn't open source). `"remotion"`, `@remotion/transitions`,
  `@remotion/google-fonts` and `@remotion/fonts` resolve to ngm's versions,
  written from Remotion's public documentation, even when the originals are
  installed. ngm keeps Remotion's core API and doesn't follow it further:
  any other `@remotion/*` package (`media-utils`, `paths`, `shapes`,
  `three`, `lottie`…) is an error, and won't be added, as is a name from
  `"remotion"` that ngm doesn't have ([the list](#what-you-can-import)).
- **The page is Remotion's page.** A composition's children are laid out as
  in Remotion: flex items in a column as big as the video (a `<Sequence>`'s
  are in a row, as Remotion has them). Boxes are
  `border-box`, as Remotion's page makes them. Generic fonts are those of
  Remotion's headless Chromium (sans-serif is Arial, serif Times New Roman,
  monospace Menlo), not Chrome's. It doesn't know `-apple-system` either,
  and goes on to the next family: for the system font write `system-ui`
  or `BlinkMacSystemFont`.
- **Errors instead of a wrong video.** Where Remotion would draw something
  ngm can't yet, ngm stops and says what (see
  [below](#when-something-isnt-supported)).

## With an AI agent

An agent can write videos for ngm and render and check them.
[The ngm skill](../skills/ngm/SKILL.md) tells it how:

```sh
npx skills add kadaliao/ngm     # for Claude Code, Codex, Cursor and others
```

It has the commands, the habit that makes ngm worth it to an agent (render
a frame of each scene with `ngm still`, 0.1 s, and look at the picture
before going on), and what to write instead of the things that
[stop a render](support.md#what-stops-a-render). The video itself is React
and CSS with the frame API agents already know; what Remotion's official
skills have an agent write (`Interactive`, timing props, `interpolate()`
between CSS values, `@remotion/transitions`) renders in ngm too.

## What you can import

| Module | |
|---|---|
| `"ngm"` (or `"remotion"`, the same) | `useCurrentFrame`, `useVideoConfig`, `interpolate`, `interpolateColors`, `spring`, `measureSpring`, `Easing`, `random`, `AbsoluteFill`, `Sequence`, `Series`, `Loop`, `Freeze`, `Track`, `Interactive`, `Img`, `Video`, `OffthreadVideo`, `Audio`, `staticFile` (files in `public/`), `registerRoot`, `Composition` (with `calculateMetadata` and `lazyComponent`), `Still`, `Folder`, `getInputProps`, `delayRender`, `continueRender`, `cancelRender`, `useDelayRender`, `getRemotionEnvironment`, `useRemotionEnvironment`, `prefetch`, `VERSION` (of the `remotion` installed) |
| `"@remotion/transitions"` | `TransitionSeries` (`.Sequence`, `.Transition`, `.Overlay`), `linearTiming`, `springTiming`, `useTransitionProgress`; timings and presentations of your own |
| `"@remotion/transitions/<name>"` | the presentations `fade`, `slide`, `wipe`, `flip`, `clock-wipe` (`clockWipe`), `iris`, `none` |
| `"@remotion/google-fonts/<Name>"` | `loadFont`, `loadVariableFont`, `fontFamily`, `getInfo`; `getAvailableFonts` from `"@remotion/google-fonts"` |
| `"@remotion/fonts"` | `loadFont` |
| `"react"` | React 19, as the runtime embeds it |
| `"ngm/draw"` | the drawing API ([below](#the-drawing-api-ngmdraw)) |
| your files | `.ts`, `.tsx`, `.js`, `.jsx`, CSS, pictures, video, sound, fonts, JSON |
| npm packages | from the project's `node_modules` ([below](#files-packages-and-styles)) |

A name imported from `"remotion"` that isn't in the list stops the render
with the file and line that imports it.

What these take, as Remotion documents them:

- **Timing props** on `<Sequence>`, `<AbsoluteFill>`, `<Img>`, `<Track>`,
  the `Interactive` elements and components made by `Interactive.create()`:
  `from`, `durationInFrames`, `trimBefore`, `playbackRate`, `loop`, `freeze`,
  `hidden`; `width` and `height` on a `<Sequence>` or `<Track>` (what
  `useVideoConfig()` gives inside); `cropLeft`, `cropRight`, `cropTop`,
  `cropBottom`. `name`, `showInTimeline` and the premount props are for
  Remotion's Studio and do nothing in a render.
- **`Interactive`**: the HTML and SVG elements (`Interactive.Div`,
  `Interactive.Svg`, `Interactive.Path`…), `Interactive.create()` with
  `layout: "none"` or `"absolute-fill"`, and the schema fragments
  (`Interactive.baseSchema`, `transformSchema`…). A schema is for the
  Studio's controls; a render only needs it to be there.
- **`interpolate()`**: numbers, tuples of numbers, and CSS values for
  `scale`, `translate`, `rotate` and `transform-origin` (`"0px 40px"`,
  `"1.2 1"`, `"45deg"`, `"left top"`); `output: "perceptual-scale"`,
  `outputType`, an easing for each piece, `posterize`, `"wrap"`, and values
  that can't be blended (other strings, booleans) held with `Easing.step1`.
  `Easing.spring()` is there, without `allowTail`.
- **Transitions**: `<TransitionSeries.Transition motionBlur>` and
  presentations other than those listed stop the render. A presentation of
  your own (`{ component, props }`) works as in Remotion.

For your editor and `tsc`, copy [`types/ngm.d.ts`](../types/ngm.d.ts) into
the project: it declares `"ngm"` and `"ngm/draw"` (with React's types,
`npm i -D @types/react`). In a Remotion project the `remotion` package's
own types serve.

## Files, packages and styles

**TypeScript and JSX** are compiled when a file is loaded
([oxc](https://oxc.rs)). Files are imported as TypeScript has them:
`./util.js` is `util.ts` where that is the file. Errors point at your
source, line and column, with the code around them.

**npm packages** in the project's `node_modules` are imported as a bundler
for the browser would: `exports` conditions, then `browser`, `module`,
`main`, the files and modules a package's `browser` field swaps for
others (or for nothing), and a package's own `#name` imports (its
`imports`). ES modules load as they are; CommonJS ones through
`require()`. Packages of components and helpers (lucide-react, clsx,
tailwind-merge, …) work unchanged; packages that need the DOM's layout,
Node or WebGL don't.

**Aliases** in `tsconfig.json` (or `jsconfig.json`) are followed: `paths`
(`"@/*": ["./src/*"]`, which in Remotion takes a webpack override),
`extends`, and `baseUrl`.

**CSS files** are imported the way Remotion's webpack does it: `import
"./index.css"` applies the sheet, `import styles from "./x.module.css"`
gives the class names. `<style>` elements count too, and so do inline
styles.

**Tailwind**: with `@import "tailwindcss"` in a sheet (version 4) or a
`tailwind.config.js` (version 3), the project's own `tailwindcss` builds the
sheet from the class names in the composition's files, as
`@remotion/tailwind-v4` or `@remotion/tailwind` would. Version 4 runs inside
ngm; version 3 needs Node.

What the cascade and the drawing understand is in
[What's supported](support.md).

## Fonts

Fonts load the way a browser loads them:

- `@font-face` in a sheet or a `<style>` element, with files next to it, in
  `public/`, or on the network;
- `FontFace` and `document.fonts.add()` in code;
- Google Fonts' CSS, `@import`ed in a sheet or a `<style>` element, or
  linked: `<link rel="stylesheet" href="…">` in a component, or one that
  code adds to `document.head` (its `load` event fires, so a
  `delayRender()` waiting for it goes on);
- `@remotion/google-fonts/<Name>` and `@remotion/fonts` (ngm's versions).

WOFF2, WOFF, TTF and OTF; `unicode-range` too, and a face for only part of
Unicode is downloaded only once text uses a character in it (Chinese from
Google Fonts: a few files, not a hundred).

The first render that uses a font from the network needs the network; the
files are kept in `~/Library/Caches/ngm` (or `$NGM_CACHE`), and later
renders work offline. **A font that can't be had stops the render** with an
error, rather than letting the video come out in another font.

A character no font in the list has comes from the font macOS gives
Chromium for it (Chinese under a serif font in Songti, under a sans-serif in
PingFang, under `system-ui` in PingFang UI); a family that isn't installed
is Times New Roman, as in Remotion's Chromium. Where a font has no bold or
italic, it is made bold or slanted as Chromium makes it (`font-synthesis`
turns that off).

## Pictures

PNG, JPEG, WebP, GIF and AVIF, from `staticFile()`, from URLs (downloaded
once and kept, as fonts are), from `data:` URLs, or imported as files:
`import logo from "./logo.png"` gives its path. They are scaled as Chromium
scales them: up, bilinearly; shrunk to half or less, from copies halved as
often as fits, so a large photo shown small doesn't shimmer; with
`image-rendering: pixelated`, each pixel a square.

An SVG file in an `<img>` is drawn as vectors, sharp at any size: a document
of its own, styled only by its own `<style>` sheets, sized by its `width`
and `height`, fitted by `object-fit` and its viewBox, as Chromium does. As a
CSS background or mask picture (a file, or a `data:image/svg+xml` URL, as
patterns and Iconify-style icons are) it is drawn at the size
`background-size` or `mask-size` gives, copy by copy. Text in an SVG file,
and one with only a viewBox in an `<img>` given no size, stop the render.

## Video and sound

`<Video>` and `<OffthreadVideo>` draw the file's frame at the time the frame
calls for, laid out like an `<img>` (`object-fit` and the rest apply),
letterboxed unless told otherwise, as in a browser. Frames are exact: the
frame shown is the one that starts at or before the time.

- `<OffthreadVideo>`'s frames have the colors Remotion's own process gives
  them, pixel for pixel; `<Video>`'s have Chromium's, color management
  included, within a level (8-bit 4:2:0 video: H.264, HEVC, VP9). Videos
  with more bits, alpha or HDR come close.
- `<Audio>` and the videos' sound are mixed into an AAC track, as Remotion
  mixes them (mono to both sides at -3 dB).
- `trimBefore` / `trimAfter` (and the older `startFrom` / `endAt`),
  `playbackRate`, `loop`, `muted` and `volume` (a number or a function of
  the frame) work as Remotion documents them. Playback rates other than 1
  change pitch with speed.
- `from`, `durationInFrames` and `hidden` place a video or a sound as they
  place any element: `<Video from={30} trimBefore={60} durationInFrames={90}>`
  starts at frame 30 and plays the file's frames 60 to 150. To hold a
  frame, put it in `<Freeze>`. Past its file's end, a video shows its last
  frame.
- Files come from `staticFile()`, imports or URLs (downloaded once, like
  fonts).
- MP4, MOV, M4A, MP3, WAV and AAC are decoded by macOS (in hardware for
  H.264, HEVC and ProRes); WebM (VP8, VP9 and AV1, with alpha), MKV, Ogg,
  Opus and FLAC by ffmpeg, which you install yourself for those.

A video's frame can also be drawn on a `<canvas>` (`onVideoFrame`, or the
video's ref given to `drawImage`); see [What's supported](support.md#canvas).

## Data, timers and fetch

Data works as on a page:

- `fetch()` reads the project's files (`staticFile()` names) and URLs; each
  GET is made once per render.
- `calculateMetadata()` can set the length, size and props from it.
- A component can load it in an effect under `delayRender()`; the frame
  waits until `continueRender()`.

Time in timers is virtual: a frame waiting on `delayRender()` runs its
promise callbacks and timers (`setTimeout`, `setInterval`) in order at once,
so a 2-second `setTimeout` costs nothing. A handle never continued, after
30 s or with nothing left to run, stops the render with its label.

`console.log` and the rest print to the terminal. `TextEncoder`,
`TextDecoder`, `atob` and `btoa` are there too.

## Numbers and dates

Numbers and dates are written as Chromium writes them: `toLocaleString()`
(on numbers and dates), `toLocaleDateString()`, `toLocaleTimeString()`,
`Intl.NumberFormat` (decimal, percent and currency; compact, scientific and
engineering notation; digits, rounding, grouping and signs),
`Intl.DateTimeFormat` (the fields, `dateStyle`, `timeStyle`, 12- and 24-hour
clocks, in the computer's time zone, UTC or a fixed offset) and
`Intl.PluralRules`.

78 locales: English, German, French, Spanish, Italian, Portuguese, Dutch,
the Nordic languages, Polish, Czech, Hungarian, Romanian, Greek, Russian,
Ukrainian, Turkish, Hebrew, Japanese, Chinese, Korean, Indonesian, Malay,
Vietnamese, Hindi and Arabic (Latin digits), and Thai numbers, with their
common regions. A locale, option or time zone that isn't there stops the
render and says so, rather than writing the number some other way.

## CSS animations

`@keyframes` and `animation` run on the video's clock. An animation's time
is the seconds since the start of the `<Sequence>` its element is in, or
of the video outside one: at 30 fps, frame 45 is 1.5 s into it, in every
render and in the preview. So Tailwind's `animate-spin` turns, and a
`<Sequence from>` starts an animation later:

```tsx
<Loader2 className="animate-spin" />    {/* turning from frame 0 */}
<Sequence from={30} layout="none">
  <Badge className="animate-pulse" />  {/* pulsing from frame 30 */}
</Sequence>
```

Everything a browser has of the timing is there (delays, counts,
`alternate`, fill modes, `steps()` and `linear()`, a timing function per
keyframe), and values are interpolated as CSS interpolates them. `paused`
holds an animation at its delay, so `animation-delay: -0.4s` with it
shows the moment 0.4 s in; `<Freeze>` holds it with the frame. Use them
for what depends only on time; a value that depends on anything else
(the props, data, another element) is `interpolate()`'s.

`transition` does nothing in a video: it acts when a style changes,
between frames. `animation-timeline` (scroll and view timelines) and
`element.animate()` stop the render.

## Refs and effects

A ref to an element is an element, as on a page: what an effect sets on it
(`ref.current.style.filter = …`, `style.setProperty()`, `textContent`,
`setAttribute()`, `classList`) is drawn, and stays until React changes the
same thing. A state set in an effect is drawn in the same frame, as in
Chromium's screenshot.

Where an element is and how big can be read as on a page, measured as
Chromium measures it: `getBoundingClientRect()` and `getClientRects()`
(in the frame's pixels, transforms in; an inline element's lines),
`offsetLeft`, `offsetTop`, `offsetWidth`, `offsetHeight`, `offsetParent`,
`clientWidth`, `clientHeight`, `scrollWidth`, `scrollHeight`. An element
that isn't shown has a box of nothing. A `ResizeObserver` is told the
sizes of what it observes before the frame is drawn, and again when they
change, so a chart that sizes itself to its box works:

```tsx
const ref = useRef<HTMLDivElement>(null);
const [width, setWidth] = useState(0);
useEffect(() => {
  const observer = new ResizeObserver(([entry]) => setWidth(entry.contentRect.width));
  observer.observe(ref.current!);
  return () => observer.disconnect();
}, []);
return <div ref={ref} style={{ width: "60%" }}><Chart width={width} /></div>;
```

Each read lays the page out once while nothing has changed since; set
sizes from the video's width and height where you can.

The rest of the page is there for code too, as libraries expect it: the
tree (`children`, `parentNode`, `querySelector()`, `closest()`),
`getComputedStyle()`, a `window` the video's size with `matchMedia()`,
portals, and rules that CSS-in-JS writes into a sheet, so
styled-components and emotion work. HTML given as a string
(`dangerouslySetInnerHTML`) is parsed as a browser parses it. The
details are in [What's supported](support.md#the-page-from-code).

An SVG shape (`<path>`, `<circle>`, `<rect>`, `<line>`, `<polyline>`,
`<polygon>`, `<ellipse>`) is measured from its own geometry:
`getTotalLength()`, `getPointAtLength()` and `getBBox()` work, so a line
can be drawn on with `strokeDasharray` set to its length. What stops the
render: an element inside an `<svg>` measured in the page
(`getBoundingClientRect()` of a `<rect>`; measure the `<svg>`), `getBBox`
of a group or text, an inline element with no text in it, a shape whose
sizes are percentages or `em`, `element.animate()` and scrolling.

## Lottie

Lottie animations (After Effects exports, LottieFiles) play through
lottie-web, held at the frame:

```tsx
import lottie, { type AnimationItem } from "lottie-web";
import { useLayoutEffect, useRef } from "react";
import { staticFile, useCurrentFrame, useVideoConfig } from "remotion";
import data from "./confetti.json";

export const Confetti = () => {
  const ref = useRef<HTMLDivElement>(null);
  const anim = useRef<AnimationItem | null>(null);
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  useLayoutEffect(() => {
    anim.current = lottie.loadAnimation({
      container: ref.current!,
      renderer: "svg",
      autoplay: false,
      loop: false,
      animationData: data,
      assetsPath: staticFile("confetti/"), // where its pictures are
    });
    return () => anim.current?.destroy();
  }, []);
  useLayoutEffect(() => {
    // In milliseconds, so the animation keeps its own frame rate.
    anim.current?.goToAndStop((frame / fps) * 1000);
  }, [frame, fps]);
  return <div ref={ref} style={{ width: 800, height: 600 }} />;
};
```

Shapes, gradients, trim paths, repeaters, masks, mattes (inverted and
luma too), pictures, text and expressions are drawn as lottie-web builds
them. Its canvas renderer works too, except for mattes it draws with
`source-out` inside a clip, which stop the render. Fonts the animation
names are the system's, or ones you load (see Fonts).

## When something isn't supported

ngm would rather stop than give you a video that differs from Remotion's.
The rule is: **would Remotion's Chromium draw this frame differently?**

- CSS that Chromium throws away (a misspelled value such as `display:
  flexx`, a function it doesn't know) is thrown away the same way, never an
  error: a project that renders in Remotion renders in ngm.
- CSS that changes nothing in a video (`cursor`, `user-select`,
  `transition`) is let through.
- CSS that changes the frame and that ngm can't draw yet stops the render,
  naming the property, the value and the element:

  ```
  ngm can't do `grid-template-columns: subgrid` yet, on <div class="card">
  ```

  So do elements Chromium draws with the system's look (form controls, a
  `<button>` with no background or border of its own).
- A font that can't be had, a picture or video that can't be read, a
  `delayRender()` never continued, a component that throws: each stops the
  render with what and where, mapped back to your source.

## The drawing API: ngm/draw

For when there is no layout to do, `"ngm/draw"` is a function from time to
shapes (`types/ngm.d.ts` declares it too):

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

[`examples/hello.ts`](../examples/hello.ts) is a longer example, and
[`examples/hello.tsx`](../examples/hello.tsx) the same idea in React.

## Environment variables

| | |
|---|---|
| `NGM_CACHE` | where downloaded fonts, pictures and videos are kept (default `~/Library/Caches/ngm`) |
| `NGM_FFMPEG` | the ffmpeg to use for WebM, MKV, Ogg, Opus and FLAC (default: on PATH, then Homebrew's) |
| `NGM_FFPROBE` | the ffprobe to use (default: beside `NGM_FFMPEG`, then on PATH) |
