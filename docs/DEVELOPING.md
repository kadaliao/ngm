# Developing ngm

**English** · [简体中文](DEVELOPING.zh-CN.md)

How the code is laid out, how to build and check it, and what has been
learned the hard way. The README and the guides beside this file
(`guide.md`, `support.md`, `benchmark.md`) are for people using ngm; this
is for people changing it.

## Principles

- **A video is written as a web page is**: React components, styled
  with CSS, drawn with SVG and canvas, each frame a function of its
  number. It renders looking as its author meant: layout, text, colors
  and motion as Chromium draws them. That is the bar. Matching Chromium
  pixel for pixel is not a goal (since December 9, 2026);
  `bench/compare.py` is there to catch what is visibly wrong (a box out
  of place, text missing, a wrong color), not to chase the last level of
  255.
- **Remotion's core API, not Remotion** (since December 10, 2026). The
  frame API (`useCurrentFrame`, `interpolate`, `spring`, `<Sequence>`,
  `<Composition>`…) is Remotion's, as it documents it: people and AIs
  already write it, so a video written for Remotion renders when it
  keeps to it. What ngm has of Remotion stays, but ngm doesn't follow it
  further: no more `@remotion/*` packages, no more of its API, its
  behaviors not measured to match. What is new is ngm's own, exported
  from `ngm`. What to do next goes by what someone writing React and
  CSS would use, not by what Remotion projects import.
- **Speed is where the work goes.** Where drawing as Chromium does costs
  time, draw the fast way. `--exact` (`Meta::exact`) keeps Chromium's way
  for what it already covers (color filters as 8-bit layers, gradients
  dithered); nothing new goes into it, and it can go when it is in the
  way.
- **Being good to use comes first**: clear errors, a fast preview and
  fast renders.
- **No Remotion-licensed code runs.** `remotion`, `remotion/*` and
  `@remotion/*` resolve only to ngm's own implementations, written from
  Remotion's public documentation. One that isn't written is an error, even
  when the package is installed. There is no switch to run the originals.
- **Nothing is quietly substituted.** A font that can't be had (download
  failed, file missing), a `delayRender()` never continued, a component
  that throws: each stops the render with an error saying what and where.
  A wrong video is worse than no video.
- **Where the line is: would the frame miss or misdraw something the
  page draws in Chromium?** Only then does ngm stop. So:
  1. CSS that Chromium drops (a misspelled value, a property it doesn't
     know, a selector it can't read) ngm drops the same way: the
     declaration is void and the cascade falls back past it. Never an
     error: what Chromium draws without complaint, ngm must render.
     ngm tells a mistake from something it hasn't done by rules checked
     against Chromium (`CSS.supports`, `dom/css-data.mjs`); what it
     can't tell apart counts as not done.
  2. CSS that changes nothing in a frame (`cursor`, `user-select`,
     `transition`, which only acts when a style changes between frames,
     and Remotion documents that as broken) is let through.
  3. CSS that changes the frame and that ngm can't draw stops the
     render, naming the property, the value and the element. So do
     elements Chromium draws with the system's look (an unstyled
     `<button>`, form controls).
- macOS on Apple silicon only, for now.

## Layout

```
crates/ngm/src/
  main.rs            CLI: render, still, preview
  script/            JavaScript side
    mod.rs           Script (compiles TS/JSX with oxc, keeps source maps,
                     maps errors back), Instance (a QuickJS runtime: PRELUDE,
                     web.js, the runtime, the entry), the settle loop that
                     waits on promises/timers/delayRender, natives (__ngm_*)
    web.js           timers (virtual time), TextEncoder/Decoder, atob/btoa,
                     fetch/Headers/Response, console; include_str!'d
    intl.js          Intl (NumberFormat, DateTimeFormat, PluralRules) and
                     toLocaleString, from intl.data's locale tables
    intl-data.mjs    writes intl.data from Remotion's Chromium and checks
                     intl.js against it (node intl-data.mjs)
    runtime.js       BUILT from runtime/ (committed; do not edit by hand);
                     build.rs compiles it to QuickJS bytecode
    npm.rs           package resolution (exports, browser, module, main),
                     CommonJS detection, path cleaning
    styles.rs        CSS imports, remote sheets
    tailwind.rs      runs the project's own tailwindcss
  dom/               the browser part
    mod.rs           lowering the serialized React tree to boxes; <video>,
                     media cues
    sheet.rs select.rs  style sheets, selectors, the cascade
    animate.rs       CSS animations on the video's clock: timing,
                     easing, values blended
    html.rs          HTML strings (dangerouslySetInnerHTML) parsed into
                     elements (html5ever), before anything reads the page
    generated.rs     ::before and ::after as elements, content, quotes
    list.rs          list markers: counter styles, bullet geometry
    table.rs         tables: rows and cells sorted out, column widths
                     as Chromium shares them, collapsed borders, cells'
                     vertical-align
    columns.rs       multiple columns: the content laid out as one
                     column, cut where Blink breaks it, balanced as it
                     balances columns
    style.rs         computed style; UA defaults; font-family mapping;
                     shorthands and other names to the longhands read
    support.rs       every CSS property Chromium knows: read, inert, or
                     not done (an error unless set to a harmless value);
                     which values Chromium drops, for those
    css-data.mjs     writes css.data: Chromium's CSS.supports() for a pool
                     of values, which support.rs's test checks against
    css.rs           values: lengths, colors, gradients, calc()
    paint.rs         Taffy layout -> display list; inline boxes
    svg.rs           inline <svg>
  text.rs            parley layout; web font registration and lazy loading;
                     Chromium's macOS font metric quirks
  hyphen.rs          where words break (`hyphens: auto`): CoreFoundation's
                     hyphenation, Blink's limits
  fonts.rs google.rs fetch.rs   @font-face, Google Fonts, downloads (curl)
  media.rs           video/audio decoding: AVFoundation (objc2), ffmpeg
  yuv.rs             video samples to RGB as Remotion's process makes them
                     (swscale's tables)
  noise.rs           feTurbulence's noise as Chromium's GPU makes it, and
                     what color matrices and merges make of it, compiled
                     for render/made.wgsl, which makes it on the GPU
  pixels.rs          pixels code puts on a canvas, kept for the renderer
  render/            Vello painter, effect layers (compute), pictures
                     filters make (made.rs), output (YUV)
  encode/            pipeline.rs (threads, chunks, hybrid VT+x264,
                     PNG frames, GIF, Preview), vt.rs (H.264, HEVC,
                     ProRes), x264.rs, mp4.rs (MP4 and QuickTime mux),
                     audio.rs (mix), aac.rs (AudioToolbox)
  preview.rs .html   `ngm preview`: std-only HTTP server and the page
runtime/src/         the embedded JS: host.js (React reconciler host),
                     element.js (the page as code sees it: elements with
                     live attributes and style, the tree, selectors,
                     where things are laid out, getComputedStyle, the
                     head's and body's, style sheets' rules, the window;
                     ResizeObserver),
                     index.js (compositions, frames), video.js (Remotion API),
                     fonts.js, draw.js, canvas.js (<canvas> and its 2D
                     context, kept as the renderer's nodes), transitions.js
                     (@remotion/transitions)
vendor/taffy         Taffy 0.16 with calc() (see vendor/README.md)
vendor/parley*       parley 0.14: lines at fractional positions, Blink's
                     extra ascent
vendor/vello*        Vello 0.12: curves flattened finer, working buffers
                     checked, glyphs grown and bent as Chromium's
                     (vendor/README.md)
bench/               comparison projects (each a Remotion project) and tools
scripts/package.sh   what a release ships (Releasing, below)
docs/                this file; the user guides, each in English (x.md) and
                     Chinese (x.zh-CN.md); images/ for the README
skills/ngm/          the skill AI agents install (npx skills add): the
                     commands, looking at frames, what to write instead of
                     what stops a render
```

### A frame, end to end

1. `Script::load` compiles the entry (more files as they are imported).
2. `Instance::new` evaluates the runtime and the entry in QuickJS;
   `meta()` calls `__ngm_meta` (calculateMetadata, lazyComponent).
3. `frame(i)` calls `__ngm_frame`: React renders into plain objects, which
   are serialized to JSON. If a `delayRender()` is open, `settle()` runs
   promise jobs and timers until it isn't.
4. `dom::lower`: cascade, Taffy layout, text, paint -> a display list.
5. `render::Painter` draws it with Vello (effects as compute passes);
   `render/output.rs` converts to YUV for VideoToolbox and/or x264.
6. After the last frame: `encode/audio.rs` mixes the sounds each frame
   listed, `aac.rs` encodes, `mp4.rs` writes both tracks.

## Building

```sh
brew install x264            # default build links it statically (GPL)
cargo build --release
cargo test --release -p ngm
```

After changing anything in `runtime/src/`, rebuild the bundle, then cargo:

```sh
(cd runtime && npm install && npm run build)   # writes crates/ngm/src/script/runtime.js
cargo build --release
```

`crates/ngm/src/script/web.js` and `src/preview.html` are included by
cargo directly; no npm step.

objc2 checks `msg_send!` type encodings only in debug builds. After
touching `media.rs` (AVFoundation), also run its tests in debug:
`cargo test -p ngm --lib media`.

### Releasing

A release is a tag with the binary on its page, which the Homebrew tap
(kadaliao/homebrew-tap, `Formula/ngm.rb`) installs. The version is the
workspace's, in Cargo.toml.

```sh
./scripts/package.sh    # dist/ngm-v<version>-macos-arm64.tar.gz and x264's source
git tag v<version> && git push origin main v<version>
gh release create v<version> dist/ngm-v<version>-macos-arm64.tar.gz dist/x264-*.tar.bz2
gh workflow run bump.yml -R kadaliao/homebrew-tap   # else the tap follows within 6 hours
```

`package.sh` builds for macOS 26 and later (Homebrew's x264 is built
for 26), without debug info and with `$HOME` taken out of the paths
panic messages carry. The binary links x264, so it goes out under
the GPL: with x264's source beside it, and NOTICE.md in the archive (the
licenses of what it holds: x264, React, the crates).

It signs the binary with the Developer ID (`SIGN_IDENTITY`), hardened
runtime and a timestamp, and has it notarized, so that macOS runs it when
it is downloaded with a browser too (Homebrew's downloads aren't
quarantined, so `brew install` never needed it). Notarizing takes an App
Store Connect API key, `NOTARY_KEY`, `NOTARY_KEY_ID` and `NOTARY_ISSUER`,
read from `~/.appstoreconnect/notary.env` when not set. Signing needs the
login keychain, which a session over SSH can't use (codesign says
`errSecInternalComponent`): run it in Terminal on the Mac itself, or
`open -a Terminal` a `.command` that runs it.

## Checking against Chromium

What Chromium draws is the reference, and Remotion's render is how its
frames are had: a screenshot of the page in headless Chromium. So each
`bench/*` folder with a `package.json` is a Remotion project
(`npm install` in it once). `compare.py` renders frames with both and
reports the mean difference (/255) and the share of pixels more than 16
apart; images go to `out/compare/<id>/` (`pair-N.png`: Remotion on top).

```sh
python3 bench/compare.py Features --frames 60
python3 bench/compare.py Showcase --project bench/tailwind --frames 60
```

Pass the composition and `--project` as separate arguments (quoting them
together makes a folder named after the whole string).

`python3 bench/all.py` runs every row of the table below and marks the
numbers that moved (`bench/all.py Canvas` only those starting so); the
table is its list, so a new bench composition gets a row here. Run it
after changing anything that draws: about ten minutes.

Current numbers (December 2026), ngm as it renders by default and with
`--exact`. They guard against drawing something wrong, not against a
level here and there: a number that jumps (a tenth or more, or many
pixels over 16 in `compare.py`'s other figure) is something drawn wrong
until the pair images show otherwise. Small moves from drawing a faster
way are fine; update the table.

| Composition | Project | Frame | Mean diff | `--exact` |
|---|---|---|---|---|
| Features | bench/remotion | 60 | 0.26 | 0.17 |
| Cards | bench/remotion | 30 | 1.01 | 0.40 |
| Dense | bench/remotion | 30 | 1.07 | 0.57 |
| Showcase | bench/tailwind (v4) | 60 | 0.58 | 0.42 |
| Showcase | bench/tailwind3 | 60 | 0.57 | 0.41 |
| Type | bench/fonts | 60 | 0.27 | 0.27 |
| Media | bench/media | 60 | 0.49 | 0.49 |
| Chart | bench/data | 80 | 0.05 | 0.05 |
| Families | bench/data | 0 | 0.23 | 0.23 |
| Compositing | bench/remotion | 30 | 0.35 | 0.18 |
| Positioning | bench/remotion | 30 | 0.15 | 0.04 |
| Clipping | bench/remotion | 30 | 0.19 | 0.06 |
| Typography | bench/remotion | 60 | 0.54 | 0.43 |
| Transforms | bench/remotion | 60 | 0.21 | 0.10 |
| Borders | bench/remotion | 0 | 0.49 | 0.49 |
| Decorations | bench/remotion | 0 | 0.71 | 0.71 |
| Breaks | bench/remotion | 0 | 0.51 | 0.51 |
| Grids | bench/remotion | 0 | 0.07 | 0.07 |
| Perspective | bench/remotion | 0 | 0.60 | 0.60 |
| Generated | bench/remotion | 0 | 0.09 | 0.09 |
| Leading | bench/remotion | 0 | 0.49 | 0.49 |
| Stage | bench/remotion | 0 | 0.10 | 0.10 |
| Canvas | bench/remotion | 0 | 0.24 | 0.23 |
| CanvasText | bench/remotion | 0 | 0.12 | 0.12 |
| Pictures | bench/remotion | 0 | 0.17 | 0.14 |
| Vectors | bench/remotion | 30 | 0.17 | 0.16 |
| Lists | bench/remotion | 0 | 0.15 | 0.15 |
| Patterns | bench/remotion | 0 | 0.19 | 0.16 |
| Vertical | bench/remotion | 0 | 0.20 | 0.20 |
| Punctuation | bench/remotion | 0 | 0.43 | 0.43 |
| Fallback | bench/remotion | 0 | 0.82 | 0.82 |
| CanvasImages | bench/remotion | 0 | 0.09 | 0.09 |
| Frames | bench/media | 30 | 0.00 | 0.00 |
| CanvasFilters | bench/remotion | 0 | 0.17 | 0.14 |
| CanvasShadows | bench/remotion | 0 | 0.31 | 0.31 |
| CanvasPatterns | bench/remotion | 0 | 0.16 | 0.16 |
| Motifs | bench/remotion | 0 | 1.10 | 1.03 |
| Scenes | bench/remotion | 15 | 0.08 | 0.10 |
| Grain | bench/remotion | 0 | 0.56 | 0.24 |
| Tiles | bench/remotion | 0 | 0.64 | 0.63 |
| Filtered | bench/remotion | 0 | 0.37 | 0.35 |
| Transfers | bench/remotion | 0 | 0.33 | 0.33 |
| Morphology | bench/remotion | 0 | 0.22 | 0.22 |
| Tspans | bench/remotion | 0 | 0.17 | 0.17 |
| Chains | bench/remotion | 0 | 0.20 | 0.18 |
| Stacked | bench/remotion | 0 | 0.24 | 0.24 |
| CanvasStroke | bench/remotion | 0 | 0.63 | 0.63 |
| Counters | bench/remotion | 0 | 0.24 | 0.24 |
| Inner | bench/remotion | 0 | 0.16 | 0.16 |
| Markers | bench/remotion | 0 | 0.19 | 0.20 |
| FirstLetter | bench/remotion | 0 | 0.22 | 0.22 |
| Lighting | bench/remotion | 0 | 0.23 | 0.23 |
| Displaced | bench/remotion | 0 | 0.51 | 0.49 |
| Unscaled | bench/remotion | 0 | 0.19 | 0.19 |
| Blended | bench/remotion | 0 | 0.29 | 0.01 |
| Shaped | bench/remotion | 0 | 0.11 | 0.11 |
| Animations | bench/remotion | 15 | 0.06 | 0.06 |
| Tables | bench/remotion | 0 | 0.42 | 0.42 |
| Limits | bench/remotion | 0 | 0.10 | 0.10 |
| Numbering | bench/remotion | 0 | 0.37 | 0.37 |
| Lottie | bench/remotion | 45 | 0.23 | 0.17 |
| Badges | bench/remotion | 0 | 0.08 | 0.08 |
| Layers | bench/remotion | 0 | 0.62 | 0.55 |
| Glass | bench/remotion | 0 | 0.57 | 0.50 |
| Floats | bench/remotion | 0 | 0.79 | 0.79 |
| CanvasPixels | bench/remotion | 0 | 0.10 | 0.09 |
| Hyphens | bench/remotion | 0 | 0.21 | 0.21 |
| Columns | bench/remotion | 0 | 0.60 | 0.61 |

By default the largest are Motifs, Dense and Cards: a filter over the
whole frame folded into the colors, gradients from samples, the whole
frame dithered and (Dense) box shadows worked out per pixel, each about
a level off. With `--exact`, Motifs, Fallback (Chalkduster's chalk
texture made bold, emoji), Decorations, Tiles and CanvasStroke.

### Measuring something new

How the rules under "Things learned the hard way" were found, and how to
find the next one:

1. A probe: a composition in a scratch Remotion project (a copy of
   `bench/remotion` outside the repo, `npm install` in it) that draws
   each case in its own place, a few hundred pixels apart. Render it
   with both: `npx remotion still src/index.ts Probe p.png --frame=0
   --gl=angle` and `target/release/ngm still src/index.ts Probe n.png
   --frame 0`. `python3 bench/regions.py p.png n.png a=x0,y0,x1,y1 ...`
   gives each case's difference, and where its ink is.
2. Isolate. To learn what an effect does, draw the same thing without it
   too (a second composition) and fit a model of the effect from one to
   the other in Python, counting exact matches per channel. Draw at 1:1
   on whole pixels so nothing is resampled; a picture of every byte value
   (256×256, a channel each way) gives an operation's whole table at
   once. Expect exact matches: a model at 80% is wrong somewhere (single
   against double precision, truncating against rounding, clamping
   between steps), not noisy.
3. Read Chromium's source to know what to model (it is BSD; read it,
   don't copy it): files come as base64 from
   `https://chromium.googlesource.com/chromium/src/+/refs/heads/main/<path>?format=TEXT`.
   Blink is `third_party/blink/renderer/`, the compositor `cc/`, Skia
   `third_party/skia/`. What Remotion's Chromium does is what counts;
   where the source and the measurement disagree, the measurement wins.
4. Then a bench composition from the probe (`bench/remotion/src/`, a row
   in the table) and the rule written up below. `bench/media` needs its files
made first (`./make-assets.sh`, needs ffmpeg). Speed: `python3 bench/run.py`
(Remotion tuned: `--concurrency=8 --gl=angle`) and `bench/resources.py`,
then `bench/chart.py` and `bench/docs.py`, which write the README's chart
and docs/benchmark*.md (their words are in bench/docs/). Timings on a busy
machine are noise: look at `uptime` first.

## Things learned the hard way

- **What an AI writes depends on what it has read.** In December 2026
  two sets of 24 videos were written from the same briefs by agents with
  no context: one with nothing, one with Remotion's official skills
  installed. Without them, 20 of 24 used `spring()` and none used
  `Interactive`; with them every project wrapped its elements in
  `Interactive.Div` or `Interactive.create()`, animated the `scale`,
  `translate` and `rotate` properties with `interpolate()` between
  strings and `Easing.spring()`, and a third used
  `@remotion/transitions`: ngm rendered 0 of them until it had those.
  Agents write the API they have read about, which is why ngm keeps
  Remotion's core API (Principles); since December 10, 2026 it doesn't
  follow Remotion further, and ngm's skill is where agents are steered
  around what ngm doesn't have. With those, noise,
  patterns and SVG filters on boxes, all 48 render, three frames of
  each within 2.3/255 of Remotion's. Rendering wasn't the end of it:
  one came out with a hidden digit drawn over its counters, seen only
  in the picture beside Remotion's, so look at the pairs. The briefs
  allowed no media files: `<Video>` and `<Audio>` weren't tried by
  them. Of 30 existing public projects, 16 render (two frames each);
  most of the others import a `@remotion/*` package ngm doesn't have
  (`paths` above all), which freshly written videos rarely do.
- **A `<Sequence>`'s box is a flex row**, measured: Remotion's is an
  `<AbsoluteFill>` without its direction, so two boxes straight in a
  `<Sequence>` stand side by side, one with no width is as wide as its
  content and as tall as the video, and `justifyContent` moves them
  across. So is the box of a component made by `Interactive.create()`
  with `layout: "absolute-fill"` (it is a sequence) and a scene of a
  `<TransitionSeries>`. ngm had it a column like `<AbsoluteFill>`'s until
  a video centered its scene with `justifyContent` on one: 24/255 off.
- **Timing props, measured** (`video.js`, `timed`): the children's frame
  is `trimBefore + (frame - from) * playbackRate`, and they are shown
  while `(frame - from) * playbackRate` is under `durationInFrames`
  (`trimBefore` takes nothing off that), again and again with `loop`.
  `freeze` holds the frame around the element, not the children's: the
  frame there that would give them the one asked for, kept within the
  composition's frames (0 to its last, counted where the element is,
  whatever sequences are around it), and theirs follows from it as from
  any other. In a 60-frame video `freeze={70}` is 59, on a sequence
  starting at 10 it is 49, with `trimBefore={10}` 69, at twice the rate
  70; `<Freeze frame={70}>` is 59, and in a still every freeze is frame
  0. Whether the element is shown still goes by the real frame. `useVideoConfig()` inside gives
  `durationInFrames` as given, and `width` and `height` as given on a
  `<Sequence>` or `<Track>`. Rates multiply through nested sequences, and
  a `<Video>` or `<Audio>` inside plays that much faster. `<AbsoluteFill>`,
  `<Img>`, `<Track>` (no element of its own) and the `Interactive`
  elements take them too, and so do `<Video>`, `<OffthreadVideo>` and
  `<Audio>` (`useMedia`), all but `freeze`: `durationInFrames` there is
  `trimAfter` less `trimBefore`. Until December 2026 they passed `from`
  and `durationInFrames` to the element, which did nothing with them:
  of 12 videos written by agents with Remotion's skills, a trailer's clip
  played from frame 0, and a montage's 25 cuts of three files all played
  at once, seeking every frame (4 fps, now 77). Crop props are a
  `clip-path: inset()` with the
  style's own corner radii.
- **`Interactive.create()`, measured**: a schema's defaults are not
  given to the component (its own defaults are what it gets); `name`,
  `from`, `durationInFrames` and the other timing props never reach it;
  with `layout: "none"` it gets `style` (cut by the crop); with
  `"absolute-fill"` the box takes `style`, `width` and `height` (the
  config's inside) and clips, and the component gets the rest,
  `className` too.
- **`interpolate()` eases past its ends too**, measured: extended, a
  cubic goes on as a cubic (1.5 gives 3.375), a bezier or a spring stays
  at its end. ngm eased only inside the range until December 2026.
  Strings are CSS values blended part by part (`cssValue`, `outputs`): a
  scale's missing parts are its first, a translation's 0, an origin's
  keywords percentages. `Easing.spring(config)` is `spring()` at 30 fps
  made to take 30 frames, and exactly 1 at the end; `spring()` with
  `durationInFrames` is exactly `to` from the frame after it (the spring
  itself is still the threshold short), reversed and delayed too.
- **`@remotion/transitions`, measured** (`transitions.js`; probes that
  show each scene's frame and progress as the color of a cell). A scene
  after a transition starts that transition's length early. A scene is
  inside its presentations for its whole life, not only while they run:
  the one into it inside the one out of it, both inside its own
  `<Sequence>` (a presentation's `useCurrentFrame()` is the scene's).
  Progress is the timing's `getProgress` at the series' frame less the
  scene's start (entering) or less its end minus the length (exiting),
  whatever the scene's own frames are (`trimBefore`, `playbackRate`):
  linear is 0 before and 1 after, a spring goes on settling after its
  length (0.9959 at frame 23 of 23, then 0.9970), and reversed
  (`springTiming({ reverse })`) it is 1 less the spring at the length
  less the frame. An overlay starts `floor(durationInFrames / 2)` before
  the cut, plus its offset. The presentations: `fade` is the entering
  scene's opacity (the exiting one's too with
  `shouldFadeOutExitingScene`); `slide` moves both by percentages;
  `wipe` clips both, the entering scene to a polygon growing from the
  side (from a corner, a triangle with legs of twice the progress) and
  the exiting one to the rest of the box; `flip` turns the exiting scene
  progress × 180° and the entering one from 180° back, backs hidden,
  under `perspective` on a box outside (edge-on halfway: a box seen
  edge-on covers nothing, `render::measure`); `clockWipe` and `iris`
  clip only the entering scene, to a pie from twelve o'clock and to a
  circle, each of the half diagonal of the `width` and `height` given,
  in pixels from the box's corner; `none` puts the next scene on top.
  The outer and inner styles they take are a box around the one the
  effect is on.
- **The document outside the composition is its style sheets**
  (`element.js`, `Outside`): a `<style>` or `<link rel="stylesheet">`
  that code puts in `document.head` or `document.body` (how a project
  loads Google Fonts without `@remotion/google-fonts`) is sent at the
  top of every frame, and its `load` event fires on the next turn, so a
  `delayRender()` waiting on it goes on. A `<link>` is a sheet that
  imports what it names (`collect_style_elements`), and the page's
  sheets fetch what they import (`Assets::sheet`): until December 2026
  an `@import` in a `<style>` element was passed over, and the text was
  in the fallback font without a word. One that can't be had stops the
  frame. Anything else added there (a `<div>`, a `<script>`) is an
  error: it isn't part of what is drawn.
- **CSS animations run on the video's clock** (`dom/animate.rs`;
  `video.js` `clocked`, `host.js`). Where a timeline starts (a
  `<Sequence>`, `<Freeze>`, the composition), what it holds is wrapped
  in an `ngm:clock` element, which `serializeNode` leaves out, stamping
  its time (the frame its children see over the fps, in seconds) as `k`
  on the elements in it that a clock inside hasn't stamped; an
  element's clock is the nearest `k` up the tree (`Tree::clock`), a
  pseudo-element's its element's. Each animation's progress is the Web
  Animations model's (phases, fill, iterations, direction; `paused`
  holds the time at 0, so a negative delay is a moment in it, which is
  how they were checked against Chromium, whose clock starts with the
  page), each keyframe interval eased by its own
  `animation-timing-function` or else the animation's. Values are
  blended as CSS blends them: numbers, lengths, percentages and colors
  in place in values of one shape (a length of 0 takes the other's
  unit, different units meet in `calc()`), transform lists function by
  function where they match and as decomposed 2D matrices where they
  don't, filters and shadows as lists padded with their identities,
  anything else switching halfway. What comes out goes into the cascade
  after the author's declarations and before `!important` ones
  (`Styles::cascade_split`), so the rest of ngm sees declarations and
  checks them as any others. An animation used to stop the render, and
  Tailwind's `animate-spin` on a loader was among the first things an
  agent's video ran into. 24 cases against Chromium, each paused at a
  delay that follows the frame: within 0.6/255 each (Animations).
- **The page is a DOM, with a window** (`runtime/src/element.js`).
  Libraries ask `typeof window !== "undefined"` before they do anything
  a browser would, and until December 2026 ngm had no `window`: they
  quietly took their server paths. A project's web font loaded behind
  that test was never loaded (its titles in Times, in December 2026's
  corpus run), styled-components kept its rules in memory and drew
  nothing, emotion's cache was null. Now the window is a page the
  video's size, light mode, never resized, scrolled or clicked
  (listeners are kept and never called; `matchMedia` asks the cascade's
  `sheet::media`), and elements are nodes in a tree: React's host
  instances keep their children in `__nodes` and their parent in
  `__parent`; `children` is the elements, `childNodes` all; text is a
  `TextNode`. Selectors from code (`querySelector`, `matches`,
  `closest`) are matched in JS: what they're used for (a class, an
  attribute, `:nth-child`, combinators) is cheap there, and `:has()`
  stops. A `<style>`'s `sheet` keeps the rules code inserts
  (`insertRule`, what CSS-in-JS does in production) and the page's
  sheets get them in place of its text (`__sheetText`). Portals go into
  the element given; what code adds to the body is serialized after the
  composition, laid out and drawn as the page has it (recharts measures
  its labels in a span 20,000px up). `getComputedStyle()` reads the
  box as laid out, and the rest from the page measured with each box's
  style (`STYLED`, `Computed::resolved`: keywords, numbers, colors as
  `rgb()`, lengths made px, custom properties), asked for once code
  reads a property other than a size; `box-sizing` is `border-box`
  unless set, as ngm lays boxes out (and Remotion's page has them), so
  `width` is the border box's. A value it can't give (a transform, a
  percentage) stops.
- **HTML given as a string is parsed as Chromium parses it**
  (`dom/html.rs`): html5ever's tree builder, in the context of the
  element it is given to (`<tr>` in a `<tbody>`, SVG in an `<svg>`),
  into the elements React would make (`class` as `className`, `style`
  as declarations, SVG's attributes camel-cased), before anything reads
  the page; each string's elements are kept, as a formula or a block of
  highlighted code is the same every frame. Until December 2026 it was
  passed over without a word, and KaTeX's and shiki's output was blank.
- **A box clipped to nothing isn't there** (`style.rs`, `clipped_away`,
  `inset_away`): an absolutely positioned box whose `clip` is a rect of
  no area, or whose `clip-path: inset()` in percentages leaves none
  (how screen-reader-only text and KaTeX's MathML are hidden), is
  `display: none`; out of the flow it moves nothing else either.
- **What a library catches still stops the frame** (`element.js`
  `cant`, `unmet`; `host.js` `raise`). lottie-web runs each frame in a
  `try`, and its catch only reports to listeners: until December 2026
  an inverted matte's `setAttributeNS`, which ngm's elements didn't
  have, left every layer of a Lottie hidden, a blank frame and no
  error. Now every error ngm makes for what it can't do is also kept,
  and a frame that ends with one kept is stopped with it, whoever
  caught it. Only ngm's own (`cant`): a `TypeError` a library catches
  is often its feature test. The quiet ways a page waits were the rest
  of it, each a blank frame without a word: lottie-web holds the
  animation until every picture's `load` (an SVG `<image>`'s, which
  ngm fired for `<img>` only) and loads expression data with
  `XMLHttpRequest` (`web.js`, on `__ngm_fetch`, its synchronous form
  too). It measures its fonts with `getComputedTextLength()` of a
  `<text>` in a `<defs>`, which Chromium lays out though it isn't
  drawn: `svg::text_lengths`, asked for as `getComputedStyle()`'s
  styles are (`TEXTS`), each piece's advance rounded up to 1/64 px
  (322.3633 is 322.375, Blink's LayoutUnit). Its text keeps white space
  (`xml:space="preserve"`, which Blink takes only on text's own
  elements, as `white-space-collapse: preserve-spaces`). And the
  renderer's first walk (`measure`, `count_layers`, `effect_groups`)
  went into groups' children but not their masks, where emit draws
  too: a matte whose mask holds a filter panicked. 14 of lottie-web's
  own test animations render within 0.2/255 of Chromium (Lottie: one
  written for the bench). Its canvas renderer works as well; Chromium
  draws it squeezed in Remotion's page (the size lottie-web reads for
  the bitmap isn't the box's), ngm as the animation is.
- **React 19's reconciler has no synchronous legacy roots.** A state set in
  a promise callback goes to the scheduler, which runs on `setTimeout`.
  `host.js` `flush()` runs the timers that are due before a waiting frame
  is read.
- **A ref is an element whose attributes and inline style are live**
  (`runtime/src/element.js`). React's new props are applied as React DOM
  applies them, only what differs from its last props (a style key it
  drops is removed), so what an effect set (`style.filter`, `textContent`)
  stays until React changes the same property; Remotion's projects set
  styles that way. A number where CSS wants a length is ignored, as
  Chromium ignores `style.width = 100` (the value before stays). After a
  render, the timers due now run until none are left (`host.js` `flush`):
  React schedules a state set in an effect on one, and Chromium has run it
  before Remotion's screenshot.
- **Code measures the page as laid out** (`element.js` `boxOf`;
  `host.js` `laidOut.measure`; `__ngm_layout`; `dom::measure`,
  `Lowering::measure`). A read serializes what is rendered with each
  element numbered (`Element::i`) and lays it out as a frame is, without
  painting, with a text engine of its own (the one `measureText` uses);
  what comes back is kept until something changes (`laidOut.changes`: a
  commit, or a style, attribute, child or font set from code). Elements
  not shown (`display: none` and what is in it, `contents`, what a
  canvas or a video holds) have a box of nothing; one in an `<svg>`, or
  inline with no text, stops. Measured against Chromium, every number
  to 0.03px: Blink rounds each of `offsetWidth`, `clientWidth`,
  `scrollWidth`, `offsetLeft` on its own (`LayoutUnit::Round`, halves
  up; it no longer snaps a size by where the box starts: a box at 633.5
  by 33.5 is 34 wide); `offsetParent` is the nearest box that would
  hold an absolutely positioned one, a transformed one too; an inline
  element's offsets are its first line's and its size its lines'
  union, each line as tall as its font's ascent and descent, each
  rounded, with padding and borders, and not over the space at a break.
  Painted inline backgrounds were taller by those fractions and reached
  over that space until December 2026. A `ResizeObserver` is told after
  React's work and the timers due are done (`flush`), up to 16 rounds a
  frame, the first time whatever the size. Remotion holds the
  composition 999999px up while its first layout effects run, so a
  probe compares x and sizes, or y with that taken off.
- **React swallows what `onUncaughtError` throws** (it rethrows it in a
  `setTimeout`). `host.js` keeps the error and throws it after the render;
  without that, a throwing component gives a blank frame and no error.
- **Timers are virtual.** `web.js` keeps its own clock; the settle loop in
  `script/mod.rs` advances it only while a frame waits (30 s real-time cap).
- **Remotion renders with headless Chromium, whose generic fonts are not
  Chrome's:** serif and cursive are Times New Roman, sans-serif Arial,
  monospace Menlo, fantasy Impact (`dom/style.rs`). `-apple-system` is
  no family to it, measured: alone, the text is in the standard font,
  and before `'PingFang SC'` it is PingFang; `BlinkMacSystemFont` and
  `system-ui` are the system font. ngm took `-apple-system` for the
  system font until December 2026: a chart whose list was
  `-apple-system, 'PingFang SC'` was 3.8/255 off, its numbers of
  another weight and width. Blink on macOS also
  gives Times, Helvetica and Courier more ascent: 15% of the ascent and
  descent at the size, each rounded, rounded. Whole pixels at each size,
  so it can't be in the font: copies of the three are marked in `hhea`
  (`text.rs`, `mark_ascent`) and the vendored parley_engine adds it
  (`blink_raised`). Added once in font units, as it was before, a third of
  sizes had lines 1px taller than Chromium's (Helvetica at 16px: 19, not
  18), and everything below them moved.
- **Chromium rounds with `roundf`** (halves away from zero); Python's
  `round` doesn't. Check font metric arithmetic with that in mind.
- **Sound as Remotion's render has it:** mono goes to both sides at -3 dB;
  AAC priming and MP3 encoder delay/padding (LAME header) are cut.
- **A file playing in two places at once** needs a decoder for each, or
  every frame seeks (`render/mod.rs` keeps up to four per file).
- **ffmpeg is started where the frame on screen starts** (`ff::Reader`),
  a hair before: given `-ss`, it drops every frame that starts before
  that time, the one on screen then too. Until December 2026 a time
  inside a frame showed the next one, in stills and wherever a render
  started reading (a 25 fps WebM in a 30 fps video: 14 of 18 probes a
  frame late), and a time inside the last frame had none, which stopped
  the render. AVFoundation's reader was right.
- **Imports resolve as a bundler for the browser would**, with what
  projects lean on beyond `exports` (`npm.rs`): a package's `browser`
  field as an object swaps its files and the modules its files import
  for others, or for nothing (`false`: `ngm:empty`, an ES module with an
  empty default; `require()` gets `{}`); mediabunny blanks out its Node
  file that way. A package's own imports (`#minpath` in vfile, which
  react-markdown brings in) come from its package.json's `imports`,
  matched as `exports` are, the browser's file. A CommonJS module's
  properties are exported by name, those named by reserved words too
  (zod's `enum`), from variables of other names. The project's
  tsconfig.json (or jsconfig.json) `paths` are followed, `extends` too; where none of an alias's places exists,
  the name is looked up as usual, as TypeScript does (a `"*"` pattern
  relies on it); `baseUrl` alone only when no package has the name. The
  entry, when not given, is the one package.json's scripts give
  `remotion`, else remotion.config's `setEntryPoint`, else the usual.
- **Module paths are cleaned** (`npm::clean`) so a file imported two ways
  is one module.
- **Names imported from a package's index load only their modules**
  (`script/barrel.rs`), as bundlers do where the package says
  `"sideEffects": false`: the project's own `import { Check } from
  "lucide-react"` becomes an import of a module that re-exports `Check`
  from the file the index has it from. QuickJS loads what it is given,
  and lucide's index is 3,700 modules, loaded by every instance (the
  metadata's, then each drawing thread's): a still of bench/tailwind
  took 0.9 s, 0.7 of it that; now 0.13. Only the files of the names
  imported are looked for: finding all 3,700 took 0.1 s. A name the
  index gets only
  through `export *`, a default or namespace import, a package with
  side effects or one that is CommonJS load the index as written.
- **Remotion's chrome-headless-shell has no `--screenshot`.** To look at
  the preview page headlessly, use the DevTools protocol
  (`--remote-debugging-port`, `Page.captureScreenshot`).
- A browser opens connections ahead and sends nothing on them: the preview
  server reads each on its own thread.
- **Vello's gradient ramp starts at its first stop and ends at its last**,
  wherever their offsets are; `render::brush` adds copies of the end colors
  at 0 and 1. Without them a hard stop at 50% came out as a soft ramp.
- **Chromium blends the top of the page with a transparent page**, then
  puts it on the background: `multiply` over nothing keeps its color.
  `Painter::draw` wraps the frame in a layer when something at the top
  level blends (`display::blends`).
- **`background-blend-mode` blends a box's background with itself**
  (`Lowering::item`, the background): each layer with the layers and
  the color under it, the whole in an isolated group, so nothing behind
  the box shows through the blend (a `screen` gradient over a dark page
  stays as it is). The modes are listed as the layers are, repeated
  when fewer. The same for an inline element's background on each of
  its lines, which until then gave every layer the whole list of sizes,
  positions and repeats. Layers: within 0.45/255 a mode.
- **`backdrop-filter` is what was drawn before the box, filtered**
  (`paint.rs` puts a marker group, `Group::backdrop`, first in the box's
  group, inside its opacity, clips and mask; `display::backdrops` fills
  it in, in `Painter::prepare`), measured. What is behind is what was
  drawn before it within its backdrop root: the nearest group around
  the box (not its own) with opacity, effects, a mask, blending, a
  `clip-path`, in perspective, or holding a backdrop itself; else the
  frame, the page's color under it. That is copied into the marker,
  under the inverse of the transforms on the way down, without earlier
  backdrops that draw nowhere near it (each holds a copy of what is
  before it: seven overlapping cards held 2⁷ layers). It is cut to the
  box: a bar 5px outside doesn't reach in. Past the box's edges the
  effects read it mirrored (Skia's mirror tiling: a 10px bar on the
  inside of an edge is 85 where it meets it, 81 by the model, about 40
  clamped or transparent): `Group::mirror`, which the Load pass folds
  (`fold` in effects.wgsl); a box turned other than upright is drawn
  flat and warped as a displacement is, so it mirrors in its own axes
  (in the frame's, a turned card read what was beside it in its
  corners: 98 where Chromium has 157). The blur scales with the box;
  the result is cut to the rounded border box, faded with the box. An
  effect group with a clip had the clip cut down to what its children
  cover, not their reach: a blur inside a faded root stopped a pixel
  past the bar it blurred. Glass: seven cards, within 0.6/255.
- **Every Vello layer isolates, clip layers too**, but CSS's `overflow`
  clip doesn't: something blending inside it blends with what is under
  the clipping box. `emit` holds such clips back (`Painter::held`): what
  doesn't blend is drawn in clip layers a run at a time, and a blending
  group cuts its own layer to the held clips (DestIn) before it is put
  down.
- **Floats are Taffy's, and text wraps around them in parley**
  (`vendor/taffy`'s `float_layout`, `BlockContext::float_bands`;
  `text.rs` `break_around`), measured. A float is a block (CSS's
  blockification) that Taffy's float context places in its block
  formatting context. A run of text is a leaf with `display: block`, so
  it is in that context too, and Taffy hands the measure function the
  context, from which it takes the room the floats leave, band by band
  (`TextNode::around`, kept on the item for painting). Each line is
  broken in the room beside all of its height (first the room at its
  top, then again if the line came out taller), from where the room
  starts; a line whose first piece doesn't fit goes down to where the
  floats end. A leaf in a context with floats isn't cached: what it
  measures depends on the floats beside it. At its final layout Taffy
  gives the measure function no known width, only the room; until that
  was taken as the width, the text was laid out without the floats there
  and its block was a line short. A float is painted by its stacking
  context, or the positioned box it is in (painted as one), after the
  flow: a block after it draws its background under it, as in Chromium.
  Text after a float in a block is laid out beside it; a float after
  text in its line would have to be placed from that line, and stops the
  render. Floats: 24 cases, each as Chromium lays it out (0.79/255 at
  15px Helvetica, which is what the same text is off by without floats).
- **Taffy lays out an absolutely positioned box in its parent.** The
  builder moves its node to its containing block (`Builder::cbs`), leaves a
  zero-size stand-in in the parent for axes with no inset (the static
  position), and `places` works out where the box is from its parent.
- **Positioned boxes are painted by their stacking context**, not their
  parent: `Lowering::item` hands them up (`paint::Layered`) through boxes
  that aren't stacking contexts, which only move them, and clip them only
  from their containing block up; `stack` puts a context's boxes in paint
  order (negative z-index, flow, the rest by z-index and document order).
- **Chromium draws a transition hint as nine stops on its curve** with
  straight lines between (`paint::hinted`); the exact curve was up to 7/255
  off.
- **Taffy as published let an aspect ratio beat a given height**: an
  `<img>` in a block with `width` and `height` came out as tall as its own
  proportions. Patched in `vendor/taffy` (see vendor/README.md).
- **A picture with `width: 100%` adds no width to a box sized to its
  content** (in Chromium; css-sizing-3 "compressible" replaced elements).
  Taffy carried its `height` across by the aspect ratio first, which made
  a `1fr` grid column holding one wider than the rest. Patched in grid,
  flex and block layout (vendor/README.md); a test covers each
  (`percentage_sized_pictures_dont_widen_columns`).
- **Text tells Taffy its baselines** (`leaf`, when laying out for real):
  without them a flex or grid line aligned text by its bottom edge, which
  is the baseline only while every line is as tall as its font's. A
  bigger span or a padded inline-block in the first line put the text
  3 to 6px off the others.
- **A box in a line of text** (inline-block, inline-flex, a picture) is
  laid out on its own before the page, as a Taffy root, innermost first
  (`lower`, `lay_atomic`); its span in the text is a U+FFFC with a parley
  `InlineBox` of its margin box, with its baseline (its last line's, or
  its first for flex and grid; a picture's bottom) and `vertical-align`.
  It is drawn as a child of the text item, where parley put it
  (`places`). A percentage width is of the line, known only after the
  page is laid out: such boxes, and any wider than their line, are laid
  out again within it and the page once more. At min-content, the text
  counts each box at its narrowest (0 for a percentage).
- **Remotion's `spring()` from critical damping up is a critically damped
  spring**: `damping: 200` settles as fast as `damping: 20`. Measured
  from Remotion's render (bars as wide as springs); solving the
  overdamped equation instead made `damping: 200` take seconds.
- **QuickJS has no `Intl`**, and `toLocaleString()` there gives "1871"
  where Chromium gives "1,871". `intl.js` formats from tables that
  `intl-data.mjs` reads out of Remotion's Chromium (over the DevTools
  protocol) and then checks it against that Chromium, case by case (about
  337,000; all must match). Node's ICU won't do for either: Chromium 158
  groups fr-CH numbers with spaces where Node 26 has apostrophes, and puts
  a plain space before "PM" where Node has U+202F. Run it after changing
  `intl.js` or the locales.
- **`clip-path` is a clip with a path** (`display::Clip::path`, SVG path
  data in the box's own coordinates), so the renderer treats it like
  `overflow`: on an element that blends too, it is held and cut inside the
  blend layer, or the blend would see nothing under it.

- **Nothing drawn differently goes unnoticed.** `support.rs` sorts all of
  Chromium 158's properties into read, inert and not done; a declaration
  on a shown element that ngm can't draw stops the frame. A shorthand
  `style.rs` can't take apart stays under its own name, so the check
  names it too (`font: menu`). When a property gets done, take it off
  the list. The bench projects double as the test that nothing is
  flagged that shouldn't be: render them all after changing the lists.
- **A typo isn't a thing not done.** Before the check, `support::valid`
  drops what Chromium would (`display: flexx`, `transform: wobble(2)`),
  for every property the check could stop on; `css.data` holds
  Chromium's verdict on about 520 values for each, and a test holds
  `valid` to all of them. Grammar alone isn't enough, Chromium has its
  own: `rotate: 0` is dropped but `rotate(0)` taken, `calc(10px)` is no
  `overflow-clip-margin`, a value with a `(` left open is closed and
  taken. Adding a property to the check means adding it (and values
  that probe it) to `css-data.mjs` and running it. A value made wrong
  by `var()` becomes `unset`, as CSS has it. Boolean attributes
  (`hidden={true}`) arrive as JSON `true`; `attr()` reads them as "".

- **A transform list is multiplied out in 3D, then flattened** (`css::matrix4`,
  `css::project`). Flattening each function on its own is wrong:
  `rotateY(60deg) rotateX(60deg)` shears. What is left after flattening
  is affine unless something puts the box in perspective (the parent's
  `perspective`, about its `perspective-origin`, or `perspective()`).
  Whether a back faces the viewer comes from the 4×4 matrix too
  (`css::faces_back`, as Chromium does it): `rotateY(180deg)` does,
  `scaleX(-1)` doesn't, though both flatten to the same mirror.

- **Border styles, measured from Chromium** (`paint::shades`, `bands`,
  `rings`). inset, outset, groove and ridge shade the color: each
  channel times (v - 0.33) / v to darken, min(1, v + 0.33) / v to
  lighten (v the largest channel, ×256 and floored); a color no
  brighter than rgb(32, 32, 32) (relative luminance) is lightened once
  and twice instead. A side whose color is the text's (`currentcolor`,
  or none given, as on `<hr>`) is shaded #9a9a9a / #eeeeee whatever the
  text's color; outlines don't do that. double is thirds (round(w / 3)
  each line, solid under 3px), groove's outer half is ceil(w / 2),
  groove and ridge under 2px are solid. Each band is a ring drawn a
  side at a time, cut to the ring (even-odd), the sides meeting on the
  line from the outer corner through the inner one, carried on to take
  in the inner corner's curve. Border and outline widths are whole
  pixels: under 1 is 1, above it floored.
- **Text decorations, measured from Chromium** (`text.rs`, `Decorated`,
  `DecoLine`). A box's lines are drawn across the in-flow text inside it
  (not into inline-blocks or what is positioned absolutely), in its
  color, thickness and offset (`style.rs` `Decoration`). Thickness
  `auto` is size / 10 (at least 1), drawn floored; `from-font` is the
  font's, floored; a length is rounded. An underline's top is the
  box's baseline (on its line; raised text inside doesn't move it) plus
  ceil(thickness / 2), or plus the offset given. An overline sits on
  the top of the text's own font (its rounded ascent); a line-through
  starts round(2 × box ascent / 3 − thickness / 2) below that top. Lines
  snap to whole pixels in the page. double: the second line
  floor(thickness + 1.5) further out (up for an overline). dotted and
  dashed are a stroke as thick as given, on the rows of a line the
  rounded width (w) would fill; dots w square up to 3px, round beyond and
  spaced to end on a dot; dashes 3w long with 2w gaps under 3px, 2w and w
  from there, spaced to end on a dash. wavy: a run of S-shaped cubics
  2 × floor(2 × thickness) + 3 long, swinging 0.866 × that / 4 − 0.35,
  centered thickness + 1 below an underline's top (above an overline's,
  on a line-through's), starting down where the box's lines start on
  the line. Underlines and overlines break around glyphs (from their
  outlines, skrifa) by min(thickness, 13) either side, and go under the
  text; line-throughs over it.
- **Lines break where Chromium breaks them.** parley's
  `CHROMIUM_LINE_BREAK_OVERRIDE` is Chromium's table for ASCII pairs (no
  break after the `/` of a URL, always after a run of spaces); between
  two letters or digits `text.rs` leaves it to the line breaker, whose
  `break-all` the table would undo. Chromium's `line-break: auto` lets
  small kana start a line, as parley's `Normal` does (parley's default is
  `Strict`).
- **text-wrap, measured from Chromium** (`text.rs`, `break_lines`).
  `balance`: only the first paragraph (up to a forced break), only if
  it is 2 to 6 lines, none of which overflows or breaks inside a word;
  as many lines, chosen for the least sum of the squares of the room
  left on each, the last too. `pretty`: each paragraph whose last line
  is one word on less than a third of the width; its last 4 lines,
  chosen for the least sum of squares on all but the last, a one-word
  last line costing more than any of that, ties to the earlier break.
  Balanced lines are aligned in the whole width, and the box is as wide
  as it would be otherwise. Where a line can break is found by asking
  parley's line breaker (one long line, then shorter ones), so the
  choice sees the same opportunities parley does.
- **Hyphenation is Blink's on macOS** (`hyphen.rs`, `dom::hyphenate`;
  the vendored parley's `HyphenPoint`, `hyphen_overflows`), from its
  source and measured. A line broken at a soft hyphen ends with a hyphen
  (U+2010 where the font has it, else `-`), which counts in its width: a
  line that fits only without it is broken again in the width less the
  hyphen. `hyphens: auto` puts soft hyphens in each word (from one break
  opportunity to the next, less the spaces after it) where
  CoreFoundation breaks it (`CFStringGetHyphenationLocationBeforeIndex`)
  in the element's `lang`, `en-US` without one: words of 5 characters or
  more, 2 kept either side, or what `hyphenate-limit-chars` says (the
  after defaults to the before, the word to at least both); in English,
  capitalized words not at all. Two rules are Blink's, not the
  dictionary's. A line starting inside a word hyphenates what is left as
  a word of its own (`ShapingLineBreaker::Hyphenate` takes the line's
  start for the word's), which CoreFoundation breaks elsewhere:
  photosynthesis is pho-to-syn-the-sis, and after pho- what is left is
  tosyn-the-sis, so Chromium draws "tosyn-" over the edge of a 48px box.
  Each place's remainder is hyphenated beforehand, and the line breaker
  picks the places by where the line starts. And a paragraph's last word
  is hyphenated only on a line it starts, unless it is the only one
  (`ShouldHyphenate`). At min-content every word is broken at all its
  places, the hyphen counted (`AddHyphenated`). `text-wrap: balance` and
  `pretty` cost a break at a hyphen twice the width times the font size
  (half when justified), and the paragraph's last break, with the
  hyphens before it in its last word, 10000 more (`ScoreLineBreaker`):
  balanced, "of" goes down with "hyphenation." rather than leaving it
  alone. Until December 2026 both stopped the render. Hyphens: 32 cases,
  each within 0.44/255. A word with its hyphen that is under 0.02px
  wider than the widest word still fits at min-content in ngm, not in
  Chromium, which rounds widths up to 1/64 px; not chased.
- **text-indent is an element's first line**: the first run of text in
  a block (not one after a block in it, even an empty one; positioned
  boxes don't count), every run in a flex or grid box, and every block
  that inherits it. A percentage is of the width the text wraps in, and
  counts as 0 when the box is sized by its content. Centered text is
  centered in what the indent leaves; right-aligned text doesn't move.
- **`order` is the order items are laid out and painted in**, positioned
  ones too (Chromium paints a `position: relative` flex item by its
  order, not where it is in the document). `element` sorts a flex or
  grid box's children; the paint order of positioned boxes comes from
  `sequence`, which puts each child's run of items (from its index to
  its `end`) in that order. Text and what is positioned absolutely
  count as 0.
- **A box in perspective is drawn flat, then projected**, as a
  compositor does it. `paint::placement` gives its group a 3×3
  `project` matrix (the 4×4's x, y and w rows and columns); opacity
  and blending go on that group, clips, masks and filters on one
  inside it. The renderer treats it like a group with effects: its
  content goes into a cell, as finely as the projection shows it where
  it is largest, and the `warp` kernel reads each pixel of its area in
  the frame from there through the inverse, bilinearly on premultiplied
  sRGB values (as Chromium's compositor filters). Groups in
  perspective inside it take a round each, as effects do.
- **Monospace text sized by keywords is smaller** (`style.rs`,
  `KEYWORD_SIZES`), measured from Chromium: where the family is
  `monospace` and nothing else (not `monospace, monospace`), a keyword
  size is 9, 10, 12, 13, 16, 20, 26 or 39px; a size that is a multiple
  of a keyword's (`em`, `%`, `calc()` of a percentage alone, `smaller`,
  `larger`) is 13/16 of what it is in other families. px, rem and
  calc() of lengths aren't touched: `<code>` in 40px text stays 40px,
  in an `<h1>` of the default 2em it is 26px, at the default 13px.
- **`preserve-3d` makes planes** (`paint::Context3`, `draw_planes`): a
  box that keeps 3D (nothing flattens it: opacity, filters, clips,
  masks, blending, isolation, overflow) collects each child that is a
  box of its own (positioned, a stacking context, or with its back
  hidden) as a plane with a 4×4 matrix in its space, and its own
  content as another; at the context's root they are multiplied into
  the root's parent's space, those turned away with hidden backs left
  out, and drawn back to front. One plane is behind another when its
  corners are all on the far side of the other's plane, after
  perspective (z / w grows toward the viewer); planes in one plane go
  in paint order. Planes that cut through each other where they
  overlap would need splitting (Chromium splits them): an error.
- **`::before` and `::after` are elements made before layout**
  (`generated.rs`): each element's are cascaded (rules whose selector
  ends in the pseudo-element, `Complex::matches_pseudo`) and, when they
  give `content`, made into elements of their own (tag `::before`,
  declarations already cascaded, `Element::pseudo`), which `kids` puts
  first and last among the element's children; whether one is a box
  shows only in its computed style (`content: none`, `display: none`),
  and only then is it checked. Quotation marks are counted beforehand,
  in document order (`<q>`'s from the browser's sheet); through `var()`
  they can't be, and stop the render. `quotes: auto` gives the marks of
  the element's language (`lang`, inherited), as Chromium has them from
  its ICU's CLDR data (`language_quotes`): the tag, then without its
  last subtag, and so on, else English. Chromium's ICU has few of
  CLDR's locales, so `zh-TW` is `zh`'s “”, and only `zh-Hant` is 「」.
  The table was read out of Remotion's Chromium: a `<q>` three deep in
  each of CLDR's 657 locales, its marks from the accessibility tree
  (`Accessibility.getFullAXTree` has generated text). Chromium makes none on pictures,
  `<br>`, form controls or `<svg>`. Nothing may follow a pseudo-element in
  a selector (Chromium drops `div::before:hover` and the rule with it),
  except pseudo-classes after `::selection` and the `-webkit-` ones;
  inside `:is()` one is dropped. Sheets keep white space inside strings
  (`"\2605  "`: one space ends the escape, the next is text).
- **Counters are counted on the walk that makes `::before` and
  `::after`** (`generated.rs`, `Counters`), as CSS Lists 3 has it,
  measured: an element's counter-reset, -increment and -set in that
  order, then its pseudo-elements', each `::before`, `::after` and
  `::marker` keeping what it can read (`Scope`) for `counter()` and
  `counters()` when its text is made. A counter an element makes reaches
  it, what it holds and the siblings after it; a reset takes the place
  of one a sibling before it made; an increment or a read with none in
  scope makes one at 0 there, so `p::before { counter-increment: n }`
  with no reset above is 1 in every paragraph (each `::before` makes
  its own). What isn't shown (`display: none`, the `hidden` attribute)
  counts nothing; `visibility: hidden` counts. Lists keep the list-item
  counter: a list resets it (an `<ol>` to before its `start`, past its
  last item if `reversed`) whatever its own counter-reset says, each
  list item adds one (takes one off, reversed), and an `<li value>` is
  its value in a counter of its own, which what it holds reads and the
  items after it don't (Chromium: 4, 9, 5 for `start={4}` and a
  `value={9}` in the middle; its markers say 4, 9, 10). Only pages whose
  sheets name counters are counted: it takes a cascade of each element.
- **`::first-letter` is found as Blink finds it** (`generated.rs`
  `letter_length`; `Builder::seek`, `text_child`), from its source
  (`FirstLetterPseudoElement`) and measured. An element with a rule for
  it gets a `::first-letter` element (`Generated::letters`) of only the
  properties Chromium applies there (`valid_for_first_letter`: fonts,
  colors, backgrounds, borders, margins, padding, decorations, shadows,
  `float`…; `display` and `position` are passed over). When a block or
  inline-block with one lays out its children, the letter is looked for
  through its first in-flow content: into inline elements and, while
  nothing inline came before, into the first block (unless it has a
  first letter of its own); past what isn't shown or is out of the flow;
  none past a picture, an inline-block, a `<br>`, a flex or grid box. In
  the first text there (a `::before`'s too) it is the spaces before it,
  punctuation before it with spaces between, a character and what
  combines with it, and punctuation after it other than opening brackets
  and dashes; that much of the text goes into the element, in the place
  of the text it came from, inheriting from what holds that text (a
  span's color). Text that is only punctuation leaves the letter alone,
  to Blink: it is that punctuation.
- **Text shadows are each span's** (`Kind::Text`'s span styles,
  `paint.rs` `text_shadows`): spans whose shadows aren't the block's are
  shadowed in groups, each a copy of the text with the others hidden, in
  the span's color for `currentcolor` and by its font's size. They were
  the block's alone, so a glow on one word wasn't drawn.
- **Line heights are inherited as CSS has them** (`style.rs`, `Leading`):
  a length, percentage or `em` as the length in pixels, a number as the
  number. Kept as a multiple, `line-height: 24px` became 48px in a 32px
  span. Each span hands parley its own line height where it isn't the
  text's at its size (`text.rs`, `own_leading`); parley makes each
  span's box from it (CSS's inline box, half-leading above and below
  its font) and the line holds them all, with the block's strut.
- **Lines are where Blink's are**, measured: in 1/64 px, not on whole
  pixels. A line starts where the one above ends (with `line-height:
  27.5px`, at 27.5, 55, 82.5); its baseline is the font's rounded ascent
  plus the leading above it, floored, below that; only the glyphs are
  put on whole pixels, where they are in the page (the vendored parley,
  `line_break.rs`; it rounded each line's top, which put every other
  line 1px low in a box starting on a half pixel: Breaks 1.36 to 0.51).
  A line height is in 1/64 px too (`text.rs`, `times`, `sixty_fourths`):
  a length rounded to it, a number times the font size floored to it
  (1.061 at 22px is 1493/64, not 1494), a percentage made a whole one
  first (107.5% is 107%).
- **Inline elements are nested in parley as in the page**
  (`TextNode::inlines`, parley's `StyleRunBuilder` with parents): a
  span's style is its element's, inside the style of the element that
  one is in, so `vertical-align` is against that element (a `<sup>` in a
  48px span rises by that span's measure, `text-top` meets its top, a
  `<sup>` in a `<sup>` rises twice) and each element's box counts in the
  line's height. A box standing in the line is aligned against the
  element it is in. `Span::valign` (the raise as accumulated) is kept for
  decorations.
- **Letter spacing is after characters, not after boxes**, measured
  (`text.rs`, `runs`, the `bare` style): a box standing in the line (an
  inline-block, a picture) gets none after it, nor does the room an
  inline element's padding, border and margin take, which parley is
  given as boxes too. With it, a title set a letter at a time (each in
  an inline-block of its own, to move it: what an AI writes for every
  title that animates in) was spaced twice, once in each box and once
  after it: 6px of spacing at 160px came out 36px wider over four
  characters.
- **A line break at the end of a block starts no line**, measured
  (`dom/mod.rs`, `spans`, `Builder::run`): `x<br>` is one line, `<br>`
  alone one, `<br><br>` two, and so for a newline where `white-space`
  keeps them. parley, given the text with its last break, made a line
  after it: every block ending in a `<br>` was a line too tall. White
  space that is kept (`pre`, `pre-wrap`) is a line even when it is all
  there is (a terminal's prompt written as spans in a flex row lost the
  space between two of them: `<span> </span>` was no item); straight in
  a flex or grid box it is nothing, as CSS has it, but a `<br>` there is
  text: it breaks the text around it, in one item, and alone it is an
  item a line tall.
- **`ch` and `ex`, measured from Chromium** (`style.rs` `font_relative`,
  `text.rs` `font_units`): `ch` is the advance of the 0 of the element's
  first font that there is, unrounded and unshaped (the system font's
  tracking isn't in it; at its optical size, so it isn't a multiple of
  the size), half the size without one; `ex` is how far that font's x
  rises (its outline's top, not emboldened), else its x-height, else
  0.56 of its ascent. 119 of 120 probed (12 fonts; sizes, bold, italic)
  come out to the pixel over ten of them; Monaco made bold gets 0.56 of
  its ascent in Chromium. A style is made without the text engine, so
  its `ch` and `ex` lengths are made px when it is computed
  (`Computed::made`, from the font its font properties alone give), from
  what is known of fonts (`FONT_UNITS`); a font not met before is noted,
  and `dom::lower` has the text engine measure it and lowers the page
  again, once per font and size in a render. Until then both were half
  the size inside `calc()`, and outside it the declaration was dropped
  without a word, as were `vmin`, `vmax`, `in`, `cm`, `mm` and `pc`: a
  terminal's cursor `1ch` wide wasn't there. Units still not worked out
  (`lh`, `cap`, `ic`, `cqw`…) stop the render (`support::unit_not_done`).
- **An inline element's background is as tall as its own text**: the
  ascent and descent of the fonts of the spans directly in it, of its
  size (`Text::fragments`, `inline_boxes`), whatever the line's height
  or the sizes of other text on the line.
- **A box's own opacity is its group's**: text takes only the opacity of
  the inline elements it is in (`Piece::alpha`). Text straight in a faded
  box was faded twice.
- **A composition's children are flex items in a column** as big as
  the video (`runtime/src/index.js`, the stage), as in Remotion: text
  straight in it is an item of its own line, a `<div>` with no width is
  the video's width, a `<span>` too, and `flex: 1` takes the height
  left. As a plain block, a span was as narrow as its text, text and
  spans ran together on one line, and `flex: 1` was nothing.
- **A canvas is kept as the renderer's nodes** (`runtime/src/canvas.js`).
  A path is kept in the bitmap's pixels (each point through the transform
  when it is added) and drawn as a path in the user's space (through the
  inverse) in a group with the transform, so a stroke's width and a
  gradient are the user's; `clip()` is a group with a clip, a composite
  operation a group with a blend. Path2D's SVG data is made absolute by
  kurbo (`__ngm_svg_path`), colors read by `css::color` (`__ngm_color`).
  Canvas gradients mix colors unpremultiplied (Chromium does; CSS's are
  premultiplied): `Paint`'s `straight`. A canvas cleared whole, or
  filled whole with an opaque color, drops what was drawn before; inside
  a `clip()`, `clearRect` clears only what the clip lets through.
- **Canvas text, measured from Chromium** (`canvas.js` `measureText`,
  `fillText`; `Text::line_metrics`). `ctx.font` is CSS's shorthand as
  the canvas takes it: style, variant, weight, stretch (taken, never
  written back), size (pt, in… made px), a line height dropped,
  families re-quoted; 700 is written `bold`, oblique `italic`; anything
  else it can't read (`inherit`, a duplicate, no family) leaves the font
  as it was. A line is laid out by the renderer's text engine, so it is
  the text that will be drawn. fontBoundingBox is the font's rounded
  ascent and descent (Blink's extra ascent too); actualBoundingBox the
  glyphs' outlines bounded tightly in font units (CoreText's, for Skia:
  the glyf table's boxes take in off-curve points, 4 units wider on
  Times' italic y; bounded at the size, skrifa's 26.6 points put them
  on 1/64 px); the hanging baseline 0.8 of the ascent (a float);
  ideographic, the descent. textBaseline moves the alphabetic baseline
  by: top, the em ascent; hanging, 0.8 ascent; middle, half of em
  ascent less em descent; ideographic, −descent; bottom, −em descent
  (the em ascent and descent are the OS/2 table's typographic ones made
  to add up to the size, the ascent in 1/64 px). Text wider than
  `maxWidth` is squeezed across, from where it starts. `strokeText` is
  the line placed the same way, its glyphs' outlines stroked as Skia
  strokes a path (`lineWidth` in the user's space, `lineJoin`,
  `miterLimit`; `TextStroke::style`) and nothing filled: Skia makes a
  stroked glyph's mask from its path, not CoreGraphics', so the outline
  isn't grown (as `-webkit-text-stroke`'s isn't), and it goes through
  the table for the stroke's color.
- **Pictures on a canvas, measured from Chromium** (`canvas.js`
  `drawImage`, `uploadFor`; `render::Painter::upload`, `scaled`). A
  picture is a file the renderer reads (`__ngm_image` finds it as an
  `<img>`'s and gives its size; `new Image()` reads it when `src` is set,
  and `load` fires on the next turn, as does a React `<img>`'s `onLoad`).
  A part of it is drawn by placing the whole so the part fills the
  destination, cut to that (Chromium reads past the part's edges); a part
  reaching out of the picture is cut to it first, the destination in
  proportion. Drawn without anti-aliasing unless turned or under a pixel:
  the pixels whose centers are inside, and on the picture's own edges
  (not a part's cut ones) each such pixel by how much is covered (0.7
  stays 0.7, 0.3 isn't drawn; `snap`). It is drawn from what cc's decode
  cache uploads: the picture halved as often as the draw's scale allows
  (each side rounded up), the whole picture for a part; made bilinearly
  and rounded at `low` (1px stripes halve to 128), as Skia's mipmaps at
  `medium` and `high` (127), by nearest pixels without smoothing (the even
  ones). One upload per picture: a later draw uses it if it is the whole
  picture, or as small and smoothed enough (never nearest from a smoothed
  one), else replaces it, so a part drawn first leaves later shrunk draws
  unhalved. Sampled bilinearly, nearest, or bicubically at `high`
  (Vello's); a GPU sampler takes coordinates in 1/256 texel, so nearest
  sampling rounds there first (`fine.wgsl`). Another canvas is its nodes
  as a bitmap group, read bilinearly as the page reads a canvas.
- **A video's frame on a canvas** (`onVideoFrame`, or a `<Video>`'s ref
  given to `drawImage`): `video.js` calls `onVideoFrame` on the next
  turn after the frame renders, with a picture of the frame shown
  (`ngm-video:` source, as the page's). An `<OffthreadVideo>`'s is a
  picture like any other (swscale's colors, uploads halved). A
  `<Video>`'s Chromium makes RGB as for the page, but leaves its colors
  unmanaged (`Decode::Canvas`, `Shown::unmanaged`: the matrix only, as
  if it were sRGB; measured with H.264, HEVC and VP9, tagged or not,
  either range: every pixel the same), and draws it unhalved.
- **A canvas's pixels are put and read back** (`canvas.js`
  `putImageData`, `getImageData`, `toDataURL`; `pixels.rs`; `script`
  `Readback`). Pixels put are a picture the renderer reads from
  `pixels`, kept on the thread (an instance and the painter that draws
  what it makes share one) by what they hold, so a picture put each
  frame is uploaded once; a canvas keeps its nodes from frame to frame,
  so they are let go of only past 512 MB, those used longest ago first.
  They are drawn 1:1 by the nearest pixel after the rectangle they
  cover is cleared, outside the transform and the clip. Reading back
  draws what the canvas holds with a painter of the instance's own (on
  the GPU frames are drawn on, as big as the largest canvas read, with
  the page's fonts) and reads its pixels with the alpha divided out.
  Chromium's bitmap is 8 bits premultiplied, so a see-through pixel
  loses a little there that ngm keeps; not chased. CanvasPixels:
  0.10/255, what is put exactly.
- **A canvas is drawn as Chromium composites it**: a group with `bitmap`
  goes the way of a group in perspective, into a cell a pixel to a pixel
  and clipped to the bitmap, then `warp` reads it into place bilinearly,
  clamped to its edges, covering the pixels whose centers it is over (no
  edge anti-aliasing: a turned canvas has stepped edges in Chromium). Put
  on the page without turning, its box is snapped to whole pixels, each
  edge rounded, as Chromium snaps a picture's.
- **Vello applies a layer that doesn't blend over (`Compose` other than
  `SrcOver`) to every 16px tile its clip touches**, not just inside the
  clip's shape. Operations that change nothing where their source is
  transparent don't mind; `copy`, `source-in`, `source-out`,
  `destination-in` and `destination-atop` do. So a canvas's `copy` is a
  clearing `destination-out` and a normal draw, its `destination-in` a
  `destination-out` of the canvas less the shape; the others are a layer
  as big as the canvas, and inside a `clip()` an error.
- **A canvas's `width` and `height` attributes are its bitmap's size**,
  its natural size, not CSS sizes as an `<img>`'s are. A picture with no
  size across a flex line is stretched over it, and its other size
  follows its proportions where that stretched size is known before the
  line is laid out: the container is single-line and its size across is
  given. Otherwise (a wrapping row, a row of no height) it is its
  natural size along the line, then stretched across without changing
  that (`vendor/taffy`, measured: until December 2026 the room the
  container had was taken as known, and a 400×200 canvas in a wrapping
  row 300px tall was 600 wide). In a grid it keeps its own.
- **Chromium paints boxes snapped to pixels**: a background, border,
  shadow, outline, overflow clip, picture, `<svg>`, canvas, and an inline
  element's background have each edge rounded (halves away from zero)
  where it is in the page, transforms left out (`paint::snapped`, from
  `Lowering::origin`); a transform then moves the snapped box, so
  `translateX(0.5px)` leaves it between pixels. The padding box is the
  snapped border box less the borders; the content box is snapped on its
  own. Text, clip paths and masks aren't snapped. Drawn as laid out, a
  box at 10.5 had soft edges where Chromium's are hard: Compositing fell
  from 1.36 to 0.84, Chart from 1.13 to 0.82.
- **Any even size renders** (1080×1920, 1366×768). The x264 path packs
  I420 rows in 8-pixel blocks of whole words, so its rows are the width
  up to a multiple of 8 (`Output::i420_stride`, the last column repeated)
  and x264 is given the stride; VideoToolbox's NV12 surfaces take any even
  width. An odd size stops the render: H.264's 4:2:0 can't hold it.
- **A frame rate is the number the composition gives** (`Meta::fps`,
  29.97 too); the container and encoders take it as a ratio
  (`Meta::rate`: 2997/100, 30000/1001 kept as that), the track's time
  scale its first number and each frame lasting the second. A
  composition is checked when it is the one picked, so one with a wrong
  value (a width of `"1080"`, `fps: 0`) names itself and doesn't stop
  the others.
- **Pictures are read as Chromium reads them**, measured: scaled up,
  bilinearly (Vello's `ImageQuality::Medium`; bicubic made a 4px checker
  at 64px a curve where Chromium's is a straight ramp). With
  `image-rendering: pixelated` or `crisp-edges` (inherited;
  `-webkit-optimize-contrast` is `auto`), the nearest pixel: pictures and
  backgrounds through `ImageQuality::Low`, a canvas through the warp
  kernel (`color.y`). Shrunk to half or less (on the axis shrunk least,
  through every transform), a picture is drawn from a copy halved as
  often as fits (`Painter::image_level`, 2×2 averages of premultiplied
  values, rounded down): measured in Chromium, 1px stripes come out flat
  from half size and 2px stripes from a quarter. Drawn from the whole
  picture, a photo at 1/2.5 shimmered (Pictures: 0.55 to 0.24). With
  `--gl=angle` Chromium leaves a faint ripple (±16) at 1/2.56 that ngm
  doesn't have. A `<video>`'s frames aren't halved (Chromium's aren't).
- **The elements in an `<svg>` are cascaded too** (`Builder::svg_styled`):
  each gets its style sheet and inline declarations, `var()` filled in,
  in a copy of the SVG that svg.rs reads, the style before the attribute
  (a presentation attribute is the weakest author style). Without it a
  Tailwind `fill-sky-500` or `rotate-45` on a `<path>` did nothing, and
  `animate-spin` on one wasn't caught. CSS animations there run as
  anywhere else. A CSS transform on an element in an SVG is about
  `transform-origin`, 0 0 unless given (Chromium's sheet), in the view box
  or, with `transform-box: fill-box`, the element's bounding box; the
  `translate`, `rotate` and `scale` properties go before `transform`.
  A radial gradient in bounding-box units on a shape that isn't square
  is a circle in its own space, an ellipse on the shape: the fill is
  drawn in a group with that transform, the path taken into it. A
  linear one's lines of one color are straight across its vector in its
  own space, not on the shape (corner to corner of a wide box, they run
  along the other diagonal); it is still a linear gradient on the shape,
  from where its start goes, along how its position grows there
  (`Lower::paint`). Drawn from the ends mapped, Pictures' logo was up to
  25/255 off toward its corners.
  What svg.rs doesn't draw (`<textPath>`, `<foreignObject>`,
  `<animate>`, clipping with text) stops the render;
  what Chromium doesn't draw either (`<defs>`, `<title>`, unknown
  elements) is passed over.
- **`pathLength` scales a shape's dashes** (`svg.rs` `dash_scale`, as
  Blink's `PathLengthScaleFactor`): the dash array and the offset times
  the path's real length over the one given, every subpath added up, a
  closed one with its closing line; a negative length is as none given,
  0 leaves no dashes (a solid line). It is how a line is made to draw
  itself (`pathLength={1} strokeDasharray={1} strokeDashoffset={1 - t}`):
  9 of 24 videos written by an AI in December 2026 had it, and until then
  it was passed over without a word, the line drawn whole or dotted.
  A dash covering a whole closed path (a circle whose dash is its
  circumference or more, as a line drawn on starts and ends) had a chord
  across it, also until December 2026: kurbo's `dash` closes the path
  before its last segment (`closed_in_order`, vendor/README.md).
  Dashes start where SVG says a shape's path starts: a rounded rect's on
  its top edge after the corner (kurbo's starts a corner earlier, so its
  path is written out), a circle's at three o'clock.
- **Markers are placed as Blink places them** (`marker.rs`; `svg.rs`
  `Lower::markers`), from its source (`SVGMarkerDataBuilder`) and
  measured. One goes at every vertex of a path, line, polyline or
  polygon (Chromium puts none on rects, circles or ellipses): the first a
  start marker, the last an end marker, the rest mid markers, a `Z` a
  vertex where its subpath began. Path data is read as Blink normalizes
  it for them: an arc is one piece with its tangents at its ends (kurbo
  draws it in several, whose joints would be vertices). With
  `orient="auto"` a marker points the way out at a subpath's start, the
  way in at its end and halfway between elsewhere, a closed subpath's
  first and last bisected with its closing side; a piece of no length
  points along x. The content is placed so its reference point (refX,
  refY through the viewBox's fit) is on the vertex, turned, scaled by
  the stroke's width (with no stroke too; not in `userSpaceOnUse`), and
  cut to markerWidth by markerHeight (3 unless given: the box, not the
  viewBox) unless its overflow is `visible` (`auto` cuts too); with a
  box of no area the viewBox isn't fitted. It inherits from the
  `<marker>`, not the shape, and `context-fill` and `context-stroke` in
  it are the shape's paints (in what a `<use>` draws, the `<use>`'s;
  elsewhere none; a gradient or pattern there stops the render).
  `marker` is CSS's shorthand only: as an attribute it is nothing. A
  marker from an `<svg>` that isn't shown, or on a shape that isn't
  visible, isn't drawn. Markers go after the stroke, or where
  `paint-order` puts them, inside the shape's opacity, clip and filter.
- **`vector-effect="non-scaling-stroke"` is stroked in the `<svg>`'s
  space** (`svg.rs`, `Lower::ctm`), as Blink's
  `ComputeNonScalingStrokeTransform`, measured: the path is taken by
  what is between it and the `<svg>` (its own transform, the groups',
  the viewBox's fit; translation left out), stroked there, dashes too,
  and brought back. A CSS transform on the `<svg>` or a box around it
  still scales the stroke. A map's borders and rivers are drawn so, a
  hair wide at any zoom. Kept only in an `<svg>` that has one.
- **A CSS shape as an SVG element's clip-path, measured**
  (`Lower::clip`, `paint::clip_path`): `inset()`, `circle()` and the
  rest are in the element's stroke box by default (Blink's
  `ReferenceBoxForEffects`: border and margin boxes are the stroke box,
  content and padding the fill box, `view-box` the viewport), the
  stroke's tight bounds (a miter's tip too, kurbo's stroked outline),
  and turn with the element. A line drawn on by `inset(0 X% 0 0)` keeps
  its stroke's edges at X = 0.
- **`mix-blend-mode` in an SVG, measured**: an element blends with what
  is under it in the `<svg>` and, the `<svg>` not being isolated, with
  the page under that; a group with a clip path isolates (measured; a
  clip of the page doesn't), as do opacity, masks, filters and
  `isolation: isolate`. A transform doesn't.
- **Numbers in an SVG are read as CSS reads them, exponents too**
  (`svg.rs` `number`): JavaScript writes `Math.sin(Math.PI) * r` as
  `1.2246467991473532e-16`, and a transform holding it stopped the
  render (3 of those 24 videos), the `e` taken for a unit.
- **A radial gradient with two radii is an ellipse** (`RadialSize::Radii`:
  `ellipse 70% 75% at 50% 46%`, the first of the box's width, the second
  of its height). It was drawn as a circle of the last radius, of the
  width: a vignette that should darken the top and bottom didn't reach
  them. One length is a circle's; a circle with two radii or a
  percentage, or an ellipse with one, is no gradient (Chromium drops the
  declaration).
- **An `<svg>`'s own style is its box's, the page's to apply**
  (`svg::lower`): its opacity, transform, filter functions, clip and
  blending are put on the box by `paint.rs`, as on any element, and
  taken off the copy svg.rs draws from. They were read there a second
  time: `<svg style={{ opacity: 0.5 }}>` came out at a quarter,
  `rotate(20deg)` turned 40, and a `drop-shadow()` glow was the glow of
  a glow (three in a row: 26/255 off). Only attributes had been taken
  off; React writes these as style. An SVG `<filter>`, mask or clip
  path the `<svg>` names (`url()`) is still svg.rs's. The `<svg>` is a
  viewport: what is in it is cut to its content box (inside padding and
  border), unless its `overflow` is `visible` (Chromium's sheet says
  `hidden`), when a stroke or a glow reaches out; it was always cut, to
  the padding box.
- **SVG clip paths and masks are the group's** (`Lower::clip`, `mask`):
  a `<clipPath>` of one shape is a `Clip` with its path (its own
  transform and `clipPathUnits` taken into it); of more, a mask (by
  alpha) of all of them filled, which covers their union whatever way
  each path winds. A `<mask>` is a luminance mask (alpha with
  `mask-type: alpha`) of its content, painted from the `<svg>`'s
  properties down, cut to its region (-10%, -10%, 120%, 120% of the
  element's box unless given). Both are in the element's own space,
  inside its transform. A url() naming nothing, or something else, is as
  if not given (CSS Masking); one with nothing in it hides the element.
  `<use>` draws what it names inheriting from itself, moved by x and y
  (a `<symbol>` as a viewport of the `<use>`'s size), wherever in the
  page that is (below); one naming another file's stops the render. `<image>`
  is found and measured in the cascade (`ngm:src`, `ngm:size`), as an
  `<img>` is, and fitted by preserveAspectRatio.
- **An SVG file as a picture is a document of its own** (`svg::parse`,
  `Builder::svg_picture`, `Kind::Picture`): read with roxmltree into the
  elements React would make (`strokeWidth`, `className`, `xlinkHref`,
  `style` as declarations), cascaded with its own `<style>` sheets only
  (the page's rules, color and fonts don't reach it), drawn by svg.rs.
  Measured in Chromium: its natural size is its `width` and `height`
  when absolute, its proportions its viewBox's; `object-fit` gives the
  box it is laid out in (its own viewport, which clips), and its viewBox
  fits in that by preserveAspectRatio, so `fill` letterboxes; with no
  viewBox but a width and height, one of those is made, fitted with
  `none` (it stretches); with neither, it is 300 by 150 and drawn
  unscaled. Chromium loads nothing for a picture: `<image>` other than
  data: URLs draws nothing. Text stops the render (Chromium draws it
  without the page's web fonts), as does a picture with only a viewBox
  and no CSS size (it would fill its containing block). Read once per
  file (`Assets::svg`, by what the file holds), styled once a frame
  (`Builder::svg_doc`). As a background or mask picture
  (`Builder::svg_backgrounds`, `paint::Source`), its size is CSS's
  default sizing (`tile_size`): `auto` is its width and height, what
  it lacks from its proportions, and with proportions only it is
  contained in the area; with nothing, the area's size. It is drawn at
  that size once and copied (`background_image`), each copy cut to its
  tile only when the drawing reaches out of it (`covered`): a pattern
  of dots on the tile's corners shows a quarter of each.
- **An SVG filter is read as what its primitives make** (`svg.rs`, `Fx`),
  then matched to the effects the renderer has (`effects_of`,
  `under_of`): a blur, a color matrix (rows that don't read alpha, alpha
  scaled), a component transfer and a morphology (below), and under the picture a glow (it, blurred) or a shadow (its
  alpha, or that made all or nothing as Figma's `hardAlpha`, moved,
  blurred, colored by a flood or a matrix, cut out under it by `out`),
  or several, each under the ones merged after it (Figma's stacked
  shadows: a shadow of a card's edge and a soft one far below it). The
  last is put on the picture as one shadow is; each before it is cast
  by the layer as it was, loaded again (`source`), and goes under what
  is there. Its cut is left out: it would cut away the shadows above
  it, and under them the picture covers where it would cut. Inner
  shadows over the picture (Figma's: the alpha made all or nothing, less
  itself moved and blurred, `feComposite operator="arithmetic" k2="-1"
  k3="1"`, in a color) are a shadow with `inner` (kind 7 in
  `effects.wgsl`); over being associative, they go on the picture
  first and the shadows under it after, each of those cast by the
  picture as it was.
  feBlend normal, feComposite over and feMerge are one merge; transparent
  floods in one are nothing. What matches none of these stops the render
  with the primitives' names, as does any primitive outside the list.
  Measured in Chromium: σ is the effect's `radius` / 2, as CSS's
  `blur()`; the work is in linear light unless the filter or primitive
  says `sRGB` or `auto` (`Group::linear`); the result and its input are
  cut to the region (-10%, -10%, 120%, 120% of the box unless given);
  a url() naming nothing is no filter, a filter with no primitives hides
  the element, and so does a box with no width or height (a horizontal
  line) in bounding-box units. On the `<svg>` itself, bounding-box units
  are its own box (`Lower::outer`). A shadow from `hardAlpha` is cast
  by the layer loaded again with its alpha made all or nothing
  (`Shadow::hard`), so translucent content and the soft edges of text
  cast as in Chromium (until December 2026 they stopped the render);
  a cut is that alpha too. Only more than one shadow cut out of what
  isn't known to be opaque (`opaque`) stops: the cut of those under the
  first would need the picture's alpha, which is under the first
  shadow by then. Color matrices that work in display
  values are put on the group's layer (`fold.rs`); in linear light they
  go through the effects pass.
- **feComponentTransfer is four tables of bytes**, from Blink's source
  and measured (`svg.rs` `transfer_function`, `display::Transfer`,
  `tables`; kind 6 in `effects.wgsl`). Each channel's function is made
  256 bytes as Blink makes them: `linear` in single precision, `table`
  and `gamma` in double, `discrete` picks its value at i × n / 255 in
  double and scales it in single; each clamped and truncated. The last
  `feFuncX` of a channel counts; `identity`, or none, is none. Skia looks
  a pixel up unpremultiplied, at 255 × v + 0.5 in a texture of the
  tables by the nearest texel, and the GPU, on a texel's edge, takes the
  one before: a value half a level from two bytes reads the lower one.
  With nearest bytes, noise through `discrete "0 1"` flipped 1.5% of
  its pixels between black and white; what is left (0.9%) is the
  noise's own level here and there, which a step at its middle makes
  255. The tables go through the effects pass, in linear light or not
  as the filter says (an SVG filter's tables are rarely in display
  values, so they aren't folded); in noise, they are steps of the
  picture made (`noise::Program::Transfer`). A function that makes the
  transparent visible (`feFuncA` above 0 at 0) fills the filter's whole
  region in Chromium: the group is given a rect of no paint over the
  region (`region_rect`), so the effects pass works on every pixel of
  it (lottie-web's inverted mattes are a mask of alpha turned inside
  out, `tableValues="1 0"`). After a blur, a move or a shadow it stops
  the render: their edge would have to be filled too. What it is used for: the
  "gooey" look (a blur whose alpha a steep table cuts back to a shape),
  posterizing, duotones, a grain made all or nothing. The gooey look is
  as often an feColorMatrix whose alpha row is a line of alpha
  (`0 0 0 255 -140`): where the colors don't read alpha, that row is a
  table too (`alpha_line`, each byte the line's value rounded, as a
  matrix's result is held), after the color rows as a matrix.
- **SVG attributes are read as SVG writes them too**: React passes
  `flood-opacity` and `stroke-width` on to the DOM as they are, and
  Chromium reads them, so `svg_cascade` gives them React's names
  (`floodOpacity`) in the copy svg.rs reads. A project written with
  Figma's export had a flood of `flood-opacity="0"` taken as opaque
  black.
- **feMorphology, from Skia's source and measured** (`svg.rs`
  `Fx::Morph`, `display::Morph`, `morph` in `effects.wgsl`). Each
  channel, premultiplied, is the most (`dilate`) or the least (`erode`,
  the default) of itself within the radius either way, a box: two
  passes, across and down. The radius is in the frame's pixels, the
  element's scale taken in, then rounded (halves up, Skia's `round()`)
  and at most 256; a negative one is 0, and none either way is no
  filter. Outside the layer is transparent, so erosion eats in from its
  edges too. It goes on the picture, or under it inside a shadow or a
  glow, made thicker before the blur: an outline (the alpha made
  thicker, flooded, put under the text), a glow with a spread. Made
  thicker after a blur, it stops the render. On a box turned other than
  by quarter turns the box is the frame's, not turned with the element
  as Skia's is: at the radii outlines have, a corner a fraction of a
  pixel out.
- **What `url(#id)` and `<use>` name is the page's first element with
  that id**, whatever `<svg>` it is in (`dom::defs`, `Lower::find`),
  measured with the defs in an `<svg>` of their own (as icon sets and
  design tools put them: a 0×0 `<svg>` of gradients and filters, the
  shapes in others). Until December 2026 a name was looked for in its
  own `<svg>` alone: a gradient from another painted the fallback
  (black, or nothing) and a filter wasn't applied, without a word. From
  an `<svg>` that is shown, all is as from the element's own, styled in
  that one (a stop's color from a class, a pattern's content inheriting
  from its `<svg>`). From one that isn't (`display: none`, or in
  something that is): a gradient or pattern is as if it named nothing
  (the fallback, else none), a clip path or mask as if not given; a
  `<use>` draws (what it draws isn't styled by the sheets there, so a
  class in it stops the render); a filter is applied unstyled, in sRGB
  unless its attribute says otherwise, its primitives that take a color
  from style (`feFlood`, `feDropShadow`, lighting) left out, as if not
  there (a name they would have made is the result before), and one
  left with nothing hides the element (on a box of the page, leaves it
  as it is). In a `visibility: hidden` `<svg>`, gradients, `<use>` and
  filters work, and what masks and patterns hold is hidden, as it
  inherits that.
- **feTurbulence is a picture made a pixel at a time**, measured from
  Chromium (`noise.rs`; `svg.rs` `Fx::Noise`, `Fx::made`;
  `Painter::made`, `render/made.rs`). Of 48 videos written by an AI in
  December 2026, 6 had it, each as film grain or paper: a rect as big
  as the frame whose filter is noise through an feColorMatrix or two,
  under `opacity` or a blend mode. Such a filter takes nothing from
  its element, so the element is replaced by a picture of the filter's
  region, named by what it is made of (`ngm-noise:` and JSON: noise,
  floods, whole color matrices, merges, `in` and `out`), and the
  renderer makes its pixels where it is drawn: each pixel's center
  taken into the element's space, so the noise is as fine as the frame
  at any scale, as Chromium's is. Noise blurred, moved or put together
  with the element's own picture stops the render. The noise is the
  SVG specification's, with what Skia's GPU code does to it: a point
  is its place plus half a unit, times the frequency (the pixel in the
  `<svg>`'s corner is at (1, 1) times it), from the space's origin
  wherever the region is; the gradients are kept in 16 bits and read
  as two bytes of a texture, (high + low / 256) / 255 × 2 − 1 (read as
  the CPU code reads them, 90% of channels matched; so, 99.9%); the
  lattice is read from bytes too, each a 255th, times 256, so its 255
  is 256 and wraps to 0: one lattice line in 256 has another's
  gradients (whole columns up to 99/255 off, 301px apart at a
  frequency of 0.85, until that was found); at most 9 octaves; a
  negative frequency is none, and no frequency or no octaves is every
  channel at a half (fractalNoise) or nothing; the seed is truncated,
  and one of 0 or less is 1 less it (−3.7 is 4, by C's `%`). Stitched,
  the frequency is fitted to the tile, which is the region's size in
  whole pixels as Blink's single precision has it (120% of 1920 is
  2304; a hair under in double, and every pixel differed). The type is
  `turbulence` unless given, the work in linear light unless the
  filter says `sRGB`: the result is encoded at the end. Chromium keeps
  each primitive's result premultiplied in 8 bits, which shows where a
  matrix makes alpha out of little (`0 0 0 1.6 -0.72`): a matrix's
  input is rounded so (`held` in `made.wgsl`), and so is the result
  before it is encoded (a dark flood in linear light: #1e293b comes
  out 28, 42, 59; Grain 0.28 to 0.24 with `--exact`). The picture is
  made on the GPU, as Chromium makes it: `Picture::kernel` compiles
  what it is made of to words (each noise's lattice and gradients, a
  program for a stack of colors, a pass before it for each light's
  heights), and `made.wgsl` runs them a pixel a thread into a texture
  Vello draws (`register_texture`). Made on the CPU, until December
  2026, a grain with a new seed every frame (as an AI writes film
  grain: `seed={frame}`) held a render to 30 fps, the drawing threads'
  cores all on it, and a product launch with one was only twice as
  fast as Remotion; on the GPU the same grain renders at 182 fps,
  which is what VideoToolbox takes, and the launch in 3 s to
  Remotion's 24. The GPU's single precision puts a channel in a
  thousand a level off where the CPU's double did, a few by 3 on a
  turned box at a lattice line (as Chromium's GPU would). The last
  four pictures are kept, so a still grain is made once.
- **feDiffuseLighting and feSpecularLighting, from Skia's source and
  measured** (`noise.rs` `Lit`; `svg.rs` `lighting`). They light what
  noise and floods make (paper, stone, relief: noise for heights), so
  they are a step of that picture: its input is made first over the
  whole area, and each pixel's normal comes from the alpha around it
  (Sobel's kernel, a quarter of it, the area's edge carried on outside),
  times −surfaceScale, with z 1. Skia works in the layer's pixels, the
  element's space scaled: a light's place and way are taken there, its
  height and the surface's by the average of the scales (`ZValue`).
  Diffuse is the color times N·L, opaque; specular the color times
  (N·H)^exponent, H halfway between L and straight up, its alpha the
  largest channel. A spot light is scaled by cos^falloff inside its cone,
  faded over the cone's last 0.016 of cosine; a cone of 0 or beyond 90°
  is 90°. The light's color is taken into the filter's space in 8 bits
  and multiplied by the constant; Blink lights specularly only with a
  specular constant above 0 (else diffusely, by nothing), clamps
  exponents to 1 to 128, and draws transparent black without a light.
  feBlend's separable modes go into the same picture (Compositing and
  Blending's formulas, each input held in 8 bits): what paper is lit
  onto (`multiply` over a flood). Lighting the element's own picture (a
  bevel on text) stops the render. A box with nothing in it is drawn
  when its filter is an SVG one: a flood, noise or light needs no
  content (an empty `<div>` with paper on it was passed over).
- **feDisplacementMap, from Skia's source and measured** (`svg.rs`
  `Fx::Displace`, `display::Effect::Displace`; kind 8 in
  `effects.wgsl`). Each pixel is the input's at the pixel plus the
  scale times the map's chosen channels less a half, read from the
  nearest pixel (no filtering: ripples have stepped edges in Chromium
  too). The map is read unpremultiplied and in no color space: Skia
  takes its values as numbers, so in linear light noise isn't encoded
  and a flood is its linear value (#c88032 moves by 40 × (0.578 −
  0.5) across, not 40 × (0.784 − 0.5)): `noise::Picture::raw`. A
  channel selector that isn't one of R, G, B, A is blue, none is A.
  The scale is in the element's units, made the frame's by its scale
  each way. Skia runs it in the box's own axes, scaled only, and draws
  what it makes turned: on a box turned other than upright (a torn
  scrap of paper at -8°), the group is drawn flat with its effects and
  warped into place as a group in perspective is
  (`turned_displacements`), read bilinearly. The map is
  what noise and floods make (heat haze, ripples, torn edges, a
  glitch's bands), drawn in the cell beside the layer's in the atlas
  (`Layer::map`), where the kernel reads it; one made of the element's
  own picture stops the render. Displaced content reaches half the
  scale past the box. Under the picture, what casts a shadow can be
  displaced after it is made thicker and before it is blurred
  (`Shadow::displace`, into the blur's scratch texture): a sticker's
  torn white border is the alpha dilated, displaced and flooded, merged
  under the picture. One map a layer: two different ones stop.
- **A `<pattern>` is its tile's content copied** (`svg.rs`
  `Lower::pattern`): over the tiles the shape's box reaches, in the
  pattern's space (the tile at x, y, the content drawn from its corner,
  through `patternTransform`), in a group cut to the shape. Chromium
  draws the tile into a bitmap and repeats that, so its copies are a
  little soft where the tile isn't a whole number of pixels or is
  turned; ngm's are the shapes themselves. Where the content stays in
  its tile and is shapes in plain colors (a map's dots, a grid), every
  copy of a shape goes into one path, written out once and kept
  (`TILED`): 25,000 dots as a group each were out of the question, and
  as one path written and read again each frame they took most of the
  frame (7 fps, then 58). Content that reaches out of its tile is a
  group a tile, each cut to it (to 20,000 tiles; more stops the
  render). A stroke or text filled with a pattern, and a pattern taking
  after another (`href`), stop the render.
- **Long paths are read once** (`display::path`): a path's data is text
  in the display list, and a frame read it three times (its group's
  bounds, its clip's, to draw it). A coastline or a pattern's copies
  are megabytes of numbers, the same in every frame, so data of a
  kilobyte or more is kept as read, by its hash, on each thread.
- **SVG text is lines of spans placed as SVG 2 places characters**
  (`svg.rs`, `Lower::text`, `Piece`): the
  `<text>`'s own text and its `<tspan>`s' (each with its font from the
  cascade, which `svg_styled` puts in `ngm:font`, and its fill and
  stroke), white space collapsed across them, laid out by parley like
  any text, then moved so its baseline is at x and y. A `<tspan>`'s x,
  y, dx and dy go to its first character, and the text from there is a
  piece laid out on its own (an inner `<tspan>`'s over an outer one's
  where they place the same character; one with no character places
  nothing): x and y put it there, dx and dy move it from where the text
  before ended, and what follows it, after the `<tspan>` too, follows on
  from it (`E = mc<tspan dy="-14">2</tspan>`, then text after it stays
  raised, as in Chromium). A chunk runs from a piece placed by x or y to
  the next, and `text-anchor` (of the element its first character is in)
  moves each chunk on its own: the lines a `<tspan x dy>` each makes are
  each centered. Kerning across pieces is lost, as nowhere it shows.
  Font presentation attributes
  (`fontSize={12}`, as d3's axes set on a `<g>`) are declarations of the
  lowest rank, px when a number. A span has its font's features and
  variation settings as text in the page does (`tabular-nums` on a
  chart's numbers; `ngm:font` carries them). `dominant-baseline`, measured from
  Chromium with the text's own font, its ascent A and descent D rounded:
  `central` (A − D) / 2 down, `middle` half the x-height, `hanging`
  0.8 A, `mathematical` A / 2, `text-before-edge` A, `text-after-edge`
  and `ideographic` −D. Per-character positions (`x="1 2 3"`),
  `rotate`, `textLength`, `<textPath>`, gradients on text, decorations
  and vertical writing stop the render.
- **Glyphs go where Skia puts them** (`text.rs`, `draw`), in the page's
  pixels: on quarter pixels along the line (halves up: a stem at
  x + 0.125 is drawn at x + 0.25), the baseline on whole pixels (halves
  down the page; SVG text at y = 40.49 is drawn at 40, at 40.5 at 41)
  where the text isn't turned or skewed, and on quarter pixels both ways
  where it is. Text moved by a fractional transform does the same
  (Chart: 0.82 to 0.65). Glyphs Skia fills as paths (over 256px) only
  have their baseline rounded, where the text is only moved.
- **Glyphs are rasterized as Chromium's Skia does on macOS**, measured
  (`text.rs`, `Raster`; `vendor/README.md`). Up to 256px on either axis
  (the font size times the transform's scale there; Skia's
  `ShouldDrawAsPath`) a glyph is a mask CoreGraphics draws smoothed,
  which grows the outline by a box in the page's pixels: d = 0.0062 of
  the size, at most 0.312px, each way across and 2d at the top (the
  glyph's middle is d higher). A turned stem's sides move by
  d·(|cos θ| + |sin θ|), and the size is the font size times
  √|ad + bc| of the transform: none at 45°. Over 256px, glyphs are
  filled as paths, as they are. The mask's coverage is then bent
  (`bend` in vello's fine.wgsl): CoreGraphics' black text is
  c − 0.2·c(1 − c) of the grown outline's coverage, and other colors go
  through Skia's sRGB table for their luminance (one of four: each
  channel halved, made one of 8 levels, `SkComputeLuminance`, made a
  level again; all 512 colors of 8 levels a channel agree): white text
  is near 1 − (1 − c)², a bolder look than black's at the same weight.
  A blurred text shadow's mask has no table (a mask filter drops it); a
  `-webkit-text-stroke` is drawn from the outline (no growing), through
  the table. Without any of it, text was lighter and thinner than
  Chromium's everywhere: Typography went from 1.46 to 0.55.
- **Filters work in the element's space** (`render::in_frame`): a group's
  effects are given in its own units and the renderer runs them in the
  frame's pixels, so each is taken there by the group's transform: a blur
  grows with the scale, a shadow's offset turns and scales with the box
  (as Skia runs a filter: scaled, then turned). Drawn in the frame's
  pixels as given, `blur(4px)` on a box at `scale(2)` was half as soft as
  Chromium's. Under an uneven scale a blur alone has its own amount
  each way, as Chromium's (`Effect::BlurBy`, below), where the box is
  upright or on its side. A shadow or a glow there, or a blur on a box
  turned otherwise, stops the render, unless the two scales are within
  a tenth of each other (a box turned a little in perspective, or
  squashed a little as it moves): then it is blurred with their
  geometric mean, as an edge moves by at most 0.242·Δσ/σ, 3/255 at a
  tenth apart (1% until December 2026; a real project stopped at 0.808
  by 0.831). `drop-shadow()`'s blur length is the standard deviation
  (measured: σ ≈ 8 for 8px), twice a box or text shadow's.
- **An SVG filter on a box of the page, measured from Chromium**
  (`filter: url(#id)`; `paint::filter_named`, `svg::filter_on_box`). It
  is read as on an element in an `<svg>`: the box's border box is its
  bounding box, user space starts at that box's corner, and what the
  primitives come to goes on a group inside the box's own (so opacity
  and blending are outside it). The region cuts what comes out, not
  what goes in: a blur at the region's edge takes in the box beyond it
  (in an `<svg>` ngm cuts both). A name with no filter leaves the box
  as it is. A filter in an `<svg>` that isn't shown is applied as an
  element in an `<svg>` gets it from there (above): unstyled, in sRGB
  unless the attribute says `linearRGB`, without the primitives that
  take a color from style; with none left, the box is drawn as it is. `stdDeviation="0 6"` is a blur down the page
  only (`Effect::BlurBy`: the two passes of the blur each take their own
  σ, drawn smaller by the lesser), how a counter's rolling digits are
  given motion blur: the one video of 48 written by an AI that still
  stopped in December 2026. An inline element with a filter stands in
  its line as an inline-block would (it was laid out as a block, on a
  line by itself). Chromium keeps a filter's linear-light work in 8
  bits, so `#111` comes back 13: a level of mean on a dark box, not
  chased. In a list with filter functions (`url(#a) blur(2px)`), each
  is applied to what the ones before it made (`Lowering::svg_filter`,
  a group each), and, as Blink's compositor has it
  (`FilterEffectBuilder::BuildFilterOperations`, which has a TODO for
  it), what an SVG filter makes is left in the space its last primitive
  works in: the functions after one in linear light work on linear
  values (`saturate(2)` after a duotone: 2.3/255 off as sRGB), a
  shadow's color taken as linear and made lighter at the end, when the
  whole is made sRGB. A name with no filter is passed over and the rest
  applied (measured). A blur of two amounts as a shadow's or on a box
  turned other than by quarter turns, and `feOffset` alone, stop the
  render.
- **Visibility is each span's** (`display::Span::hidden`): a word with
  `visibility: hidden` in a line keeps its room and nothing of it is
  drawn (no shadow, decoration line or background either), and a
  visible one in a hidden block is. It went by the block's alone, so
  the hidden digit that gives a rolling counter's column its width was
  drawn over the strip rolling behind it.
- **A box shadow with one radius all round is worked out per pixel**
  (`outer_shadows`, `Style::blur`): Vello's blurred rounded rect
  (Raph Levien's approximation of the gaussian), out to 3σ, no layer
  and no blur pass. Blurred in a layer, each shadow was its box drawn
  into the effects atlas, blurred there and drawn back as a picture: in
  Dense, 24 cards' shadows were most of the effects work and a quarter
  of the page's. Vello's `std_dev` there is Raph Levien's σ, of
  exp(−(x/σ)²): the standard deviation times √2. Given the standard
  deviation, as until December 2026, every such shadow was √2 too tight
  (a glow 15 levels short at 2σ out; Dense 1.34, now 1.07). The
  approximation is still a level or so off in places; corners of
  different radii go through the effects pass.
- **A layer that is only a blur, or only a shadow, is drawn smaller**
  (`effects::prescale`: at half size from a σ of 12px, a quarter from
  24): an inset shadow, a text shadow, a box shadow whose corners
  differ. A strong blur has no detail to lose, and a full-frame
  `inset 0 0 220px` no longer needs a layer bigger than the effects
  pass takes (the frame and 512px). Two things go with that: the
  atlas's cells lie side by side, so a layer whose content reaches out
  of its area (an inset shadow's caster goes on past what can be seen)
  is clipped to its cell (`Layer::spills`); unclipped, it was drawn over
  the cells beside it, as gray bars across other boxes' shadows. And
  glyphs in a smaller cell are grown as for the frame (`Text::coarse`):
  by the cell's pixels, a 140px word at a quarter size came out 0.87px
  bolder each way, its shadow 3/255 denser. Gradients are sampled at
  the cell's pixel centers, so hard-edged stripes a few cell pixels
  wide gain or lose a pixel of a color by where they fall: under a
  strong blur their average is a few levels off (Chromium's downsampled
  blur aliases them too, its own way).
- **Gradients, measured from Chromium** (`vendor/vello_shaders`,
  `render::raster_rows`). A pixel's color is mixed from the two stops
  around it at its center, unrounded, the stops held in 8 bits first
  (`rgba(255,255,255,0.39)` has alpha 99/255); then, with `--exact`
  (it costs 7 to 9% of a render's time), it is dithered as Skia dithers: an 8×8 ordered matrix, (2m − 63) / 128 of a level on
  each channel, kept within the alpha. By default the color is mixed
  from 2048 samples of the stops instead (a third of Dense's GPU time
  went to finding the stops), and a frame with a gradient is dithered
  once with the same matrix from its corner as it is written: without
  it, a slow gradient on a dark page banded, in the video too. The matrix starts where what it
  is drawn into starts. On the page that is Chromium's raster tile: a
  band as wide as the page, max(256, ⌈H/4⌉ + 2 up to a multiple of 32)
  rows tall (256 at 720, 288 at 1080, 512 at 1920), overlapping the next
  by a pixel, so the second starts at row T − 2. In a canvas it is the
  bitmap's corner. In a layer it is the corner of what the layer holds or
  of the tile, whichever is further in; a pixel further out for a filter's
  layer. Chromium's layers are 8-bit: an element with color filters is
  drawn into one, which is held in 8 bits, filtered, and held again
  (with `--exact`, `fold.rs` puts the filters in `Group::colors`, drawn by
  Vello's raster layers, vendor/README.md; by default, where nothing in
  the element is a picture or blends, it multiplies them into the colors
  drawn, as a filter over the whole frame took more GPU time than
  everything under it: Cards took two and a half times as long). A color
  taken past white or black is clamped there before it is mixed, where
  Chromium mixes and then clamps: a gradient gets a stop where each of
  its channels leaves the range, at the place its color does (worked out
  for premultiplied mixing), which makes the two the same; a plain color
  that goes out of range keeps the layer, unless it is only by a tenth of
  a level (on an opaque color's edges) or two (where it is faded or
  blurred, mixed over an area). Clamped per stop, `brightness(1.3)` on a
  blue gradient was 12/255 off, 32 levels where it passed white, until
  December 2026. By default a layer is 8-bit only to carry color
  filters that couldn't be folded; any other (opacity, blending, a mask)
  is Vello's own, and only a frame with a raster layer is drawn with the
  heavier `fine_exact` shader (vendor/README.md). The filters are applied one after another,
  in floating point, clamped after each, as Skia composes them; `fold.rs`
  multiplies a matrix into the one before only where that one keeps every
  color in range. Multiplied out, `saturate(3) hue-rotate(45deg)` was
  20/255 off, `brightness(1.5) contrast(0.6)` 7. An element with opacity whose
  content is one draw (a shape filled or stroked, or a picture; through
  boxes that don't move it) has no layer: the opacity is on the draw,
  before the dither (`lone_draw`). Chromium decides that tile by tile,
  from the draws whose bounds reach into each, so a faded box whose text
  is in one tile is a layer there and one draw in the others
  (`faded_by_tile`). Undithered, every gradient was a level off on half
  its pixels (Compositing 0.62 to 0.18); folded into the colors drawn, a
  filter over a gradient was rounded once where Chromium rounds twice
  (Cards 0.85 to 0.38). Composited layers (`will-change: transform`)
  start the matrix at their own corner and are tiled by their own height;
  ngm draws them as part of the page, a level off on a third of their
  gradients' pixels. A gradient in another space than sRGB (`in oklab`)
  is drawn as sRGB segments between stops placed along it.
- **A canvas's `filter`, measured from Chromium** (`canvas.js` `__draw`,
  `paint::canvas_filter`). It goes through Blink's FilterEffects, not
  the compositor's filters: each draw is filtered in a layer of its own
  (a run of color filters in one), in the canvas's pixels whatever the
  transform (`blur(4px)` under `scale(2)` is 4 canvas pixels).
  brightness, contrast, invert and opacity are tables of 256 bytes
  (`display::Transfer`, as feComponentTransfer's): a line worked out in
  single precision (1.3f × 10 is 13.0f; in double it truncated to 12, a
  level off on a fifth of the channels), each value truncated; grayscale
  (Rec. 709's coefficients), sepia, saturate and hue-rotate are matrices.
  Measured on a picture of every byte value, every channel is the same.
  A value Chromium drops (`blur(-1px)`, `wobble()`) leaves the filter as
  it was; `url()`, lengths from the font (`em`) and a `drop-shadow()`
  with no color stop the draw.
- **A canvas's shadows, from Chromium's source and measured**
  (`canvas.js` `__draw`; `Canvas2DRecorderContext::Draw`,
  `CompositedDraw`). σ is half of `shadowBlur`, and the blur and the
  offset are in the canvas's pixels whatever the transform (Skia's draw
  looper translates after the matrix). The shadow is the shadow color
  times what the draw covers, alpha and `globalAlpha` too, of what the
  filter makes when there is one. With source-over, source-atop and
  destination-out the shape is drawn on its shadow and the two are put
  down at once (an `Effect::Shadow` on the draw's group); with the
  other operations the shadow is composited first, then the shape; with
  `copy` there is none. A transparent color, or no blur and no offset,
  draws none. 300 glowing dots a frame, each its own effects layer,
  render at 69 fps at 1080p.
- **A canvas's patterns** (`canvas.js` `CanvasPattern`; `Group::tiles`).
  The pattern is in the user's space where it is drawn, then through
  its own `setTransform`; a canvas is taken as it is when the pattern is
  made. A picture is an image node repeated (Vello's brush reads it
  wrapped around); a canvas is its nodes as a bitmap group with `tiles`,
  the area it covers, which the `warp` kernel reads wrapped around both
  ways (bilinearly across the seam, or the nearest pixel without
  smoothing) instead of clamped. A fill is that cut to the shape (a
  clip with its path); a stroke, or text with a pattern or a gradient,
  is the paint over the canvas in a group masked by the stroke or the
  text. On an axis that doesn't repeat, a picture is cut to itself and
  a canvas to its tile; Chromium's edge there is read half from
  nothing (Skia's decal), ngm's is cut.
- **CSS filters work on sRGB-encoded values** in Chromium, not linear
  light: a blur from red to green passes through (122, 133, 0), not
  (184, 191, 0). The effects pass (`effects.wgsl`) works on what the
  source holds unless a group says `linear` (an SVG filter's
  `color-interpolation-filters: linearRGB`). Blurring in linear light
  made Dense's soft cards 1/255 off all over (2.52 to 1.44).
- **Curves are flattened to 0.05px** (`vendor/vello_shaders`, Vello's
  0.25px as published). Line segments lie inside a convex curve, so the
  coarser tolerance left every curved edge, glyphs' too, lighter than
  its coverage; the finer one took 0.02 to 0.06 off most numbers above
  (December 2026), at no measurable cost. Chromium's own circles and
  rounded corners are a little fuller still (Skia covers by distance
  from pixel centers).
- **Code the GPU doesn't run still costs.** Vello's fine shader is one
  loop over every command a tile has; a branch no pixel takes still
  takes registers and room. With pictures, blend modes and sweep
  gradients in it, a frame of gradients, text and shadows took 75%
  longer. So the fine shader is built in permutations by what a scene
  draws (`Render::fine`, vendor/README.md): measured over whole renders,
  the GPU's time fell by 18 to 28% with text, gradients, shadows,
  pictures or video, by 2 to 15% with blend modes. At the defaults that
  shows little in a render's time (Cards 9%, Dense 1%): the CPU is
  what they wait on now. Effects cells are drawn back as pictures, so
  a page with a blur or a glow needs the picture code.
- **Vello's working buffers are of a set size and it doesn't check them**
  (2M tiles, 2M line segments, 8M words of tile commands…): a frame
  that needs more comes out black or with shapes missing. Its counters
  come back with each frame (`vendor/vello`, `Renderer::verify`), and a
  frame that ran out is drawn again with the room it was found to need.
  So they start small (about 22 MB a renderer at 1080p; Vello's sizes
  were 165 MB, three drawing threads half a gigabyte), but the tile
  commands can't run out quietly: coarse, out of room, jumps to word 0,
  and fine went round that for ever, holding the GPU at 100% past the
  process being killed (macOS kept it for over ten minutes). Fine now
  stops a tile where the commands can't be followed (vendor/README.md).
  In a render the frame drawn last is held while the next is run and
  laid out, then checked and sent (`Held` in `pipeline.rs`); waiting for
  the GPU after each frame cost Dense a fifth of its speed, holding costs
  about 1%. A thread holding a frame only tries the work queue's lock:
  waiting for it behind a thread waiting for work stopped renders with
  four threads (the encoders take frames in order, and work comes only as
  they do). What fills them is mostly what clips and layers cover, every
  tile of it: a clip as big as the frame around each positioned box made
  230 lines of text in a 1100×2140 frame come out black. So a clip that
  cuts nothing its content touches is left out, one that does is cut
  down to the content (`render::needed`, the same pixels either way),
  and layers are as big as their content's ink (`Text::ink`: the glyphs
  by their font's bounding box, decorations, strokes; the layout box
  cut the tops of faded text whose line height was smaller than its
  glyphs).
- **Styles are kept from frame to frame** (`dom::Memo`): an element whose
  tag, declarations (inline and from the sheets) and viewport are as in
  the frame before, in the same place (its parent's place, which child
  it is), under a parent whose style is alike for it
  (`Computed::inherits_alike`: what it inherits, and `display`, which
  the checks read; not the parent's transform, opacity or other
  declarations of its own), gets the style it had. Keyed by the
  parent's style itself, a box that moved or faded each frame had all
  in it styled again, and nothing was kept in Dense; now its cards'
  insides are (6% of its CPU time). Single stills can't show it wrong:
  it was checked by rendering every bench composition whole, with and
  without it, every frame's display list the same, then (December 2026)
  every frame within what two runs of one build differ by (the GPU's
  atomics put a few pixels a level or more off); a test lowers frames
  in turn.
- **`<OffthreadVideo>`'s frames are swscale's**, measured: Remotion's
  process makes them RGB as ffmpeg's swscale does with nearest chroma and
  accurate rounding (`flags=neighbor+accurate_rnd`), and Chromium draws
  them as pictures. `yuv.rs` makes swscale's tables (a luma ramp; chroma
  moves the index by whole steps, so white is 253) and is checked against
  ffmpeg on all 16.7M samples, for each matrix and range (an ignored
  test). The matrix and range are the stream's tags; with no matrix,
  BT.709 from 720 rows up, BT.601 below. AVFoundation hands over its
  4:2:0 planes (`420v`, `420f`) untouched; ffmpeg is given the same scale
  filter. Every pixel of every probe matched (H.264, HEVC, VP9, tagged or
  not, either range). Videos with more bits or other chroma are made RGB
  by AVFoundation or ffmpeg. A video is letterboxed in its box
  (`object-fit: contain`, Chromium's sheet), `<OffthreadVideo>` too:
  stretched to fill, the clip in Media was 8/255 off. Media went from
  4.45 to 0.49.
- **`<Video>`'s frames are Chromium's** (`<Html5Video>`; `yuv::Browser`),
  measured: chroma interpolated bilinearly between the samples' centers
  (though streams say it is sited left), the matrix in floating point,
  then the colors managed: clamped, made linear by the video's transfer,
  into sRGB's primaries, encoded as sRGB. On macOS Chromium takes BT.709's
  transfer as Apple's, a gamma of 1.961: a gray of 63 is drawn 72, one of
  4 drawn 1. sRGB's passes through. What a frame's colors are is what
  VideoToolbox attaches to it (`CVBufferCopyAttachment`), and ngm decodes
  with the same VideoToolbox: an untagged stream gets its guess (BT.601
  in SMPTE C primaries at 640×360, BT.709 from 960×540; not Remotion's
  720 rows), a matrix tag alone leaves the rest out, which Chromium takes
  as sRGB's transfer and, for BT.601, SMPTE C. Full range comes from it
  narrowed to video range (chroma filtered down the frame), so ngm asks
  for video range too. VP8, VP9 and AV1 Chromium decodes itself: their
  tags, untagged as BT.709, full range narrowed in 8 bits. Where sRGB's
  encoding takes a power, the GPU's result is a little over the exact one
  (t · (1 + 5.67e-5) + 0.0096 of a level). Of the probes' channels 99.99%
  match for BT.709, 98.7% through SMPTE C, none more than a level off but
  full-range VP9 (3). HDR, wide gamut, more bits, other chroma and VP9 with
  alpha (Chromium shows those darker in the mid-tones; not measured) are
  made RGB by AVFoundation or ffmpeg.
- **Variable fonts as Chromium sets them**, measured with Inter and
  Noto Sans. `font-variation-settings` goes after what `font-weight` and
  the size (`opsz`) set, so it wins; a font without the axis is drawn as
  it is. `font-stretch` picks a face by its `font-stretch` descriptor
  (fontique's `width`) and sets a variable font's `wdth`; the block's
  strut and inline boxes are of that width too (Helvetica Neue's
  condensed face is a pixel taller). Advances are kept fractional:
  harfrust rounded HVAR's to whole font units, Chromium doesn't (its
  normalized coordinates are F2Dot14), so text is shaped in 64ths of a
  unit (vendor/README.md). Lines at an interpolated width drifted up to
  half a pixel (1.78 to 0.75/255 on a 40px line).
- **Vertical text is a block of text turned a quarter**, measured
  (`Builder::vertical`, `measure_vertical`, `Lowering::vertical_text`).
  Its box keeps its own (physical) sides; its text is laid out across,
  as long as the box is tall, and drawn turned clockwise (vertical-rl
  and sideways-rl: the first line rightmost) or counter-clockwise
  (sideways-lr), its start on a whole pixel of the page (a label at
  y = 420.3 is drawn as at 420). Its glyphs are on quarter pixels down
  the line and whole ones across (Skia's subpixel axis turns with the
  text). The box's height, where none is given, is the text's length
  rounded up to 1/64 px within the room there is: its containing
  block's height, or a stretched flex line's, else the viewport's (an
  orthogonal flow's fallback); its width how far the lines stack, at
  their narrowest too (Chromium's min- and max-content widths of it are
  the same). In a block it is as wide as that (`fit-content`), not as the
  block. What would be set otherwise stops: boxes, flex or grid inside,
  decorations, more than one line of vertical-lr (its lines stack the
  other way), an inline element of another writing mode (an
  inline-block, by CSS) or another `text-orientation`.
- **Characters stand upright in vertical text as Blink sets them**,
  measured (`text.rs` `stands`, `marks`; parley_engine's `Vertical`).
  With `text-orientation: mixed` those whose Vertical_Orientation isn't
  R (CJK, kana, full-width forms) stand, with `upright` all; each run of
  them is shaped top to bottom (so the font's `vert` forms are used),
  advancing by its vertical advance, unrounded (`vmtx`; 20 characters
  of PingFang SC at 23.3px are 466px), placed from its vertical origin
  (`VORG`, else the top side bearing above its box) and turned back
  upright when drawn. A font without vertical metrics advances each by
  its ascent and descent, each rounded (Helvetica upright at 40px: 46,
  with Blink's extra ascent), its origin that ascent down. The line is
  about the central baseline (`dominant-baseline` is `central` there):
  every font's ascent and descent are half its height (each rounded,
  added), unrounded (a 33px font is centered 16.5px in). Blink draws a
  span from its own font's alphabetic baseline: sideways glyphs sit on
  it, and upright glyphs of a font are centered by that font's ascent
  less half its height, so CJK falling back from Arial is centered half
  a pixel off the line's middle (`shifted`). Glyphs upright are on
  quarter pixels across and whole ones down, as horizontal text is.
- **Fullwidth punctuation is trimmed as Blink trims it**
  (`text-spacing-trim`, Blink's `HanKerning`), measured with PingFang
  SC, Hiragino Sans GB, Hiragino Sans and Mincho, across and upright
  (the vendored parley_engine's `han.rs`, parley's `trimmed_end`).
  What a font's brackets, quotes and dots are is read from their ink
  (shaped as Han: ink in one half is closing or opening, in the middle
  a middle dot), and only a font with `halt` (`vhal` upright) is
  trimmed: PingFang has no `vhal`, so its upright punctuation stays
  whole; Songti has neither. With `normal`, an opening bracket is
  trimmed after another, a middle dot or a closing one, and a closing
  one before another or a middle dot (in a Chinese font `。` counts as
  closing); a line's first character isn't trimmed against the line
  above; a closing bracket or quote (not a dot) that overflows a line
  fits in trimmed where the line can end after it. `space-all` trims
  nothing; `space-first` and `trim-start`, which trim an opening one at
  a line's start, stop the render. A canvas's text Blink shapes a word
  at a time (`PlainTextNode`), its words ending between a CJK
  character and one that isn't (a curly quote isn't), so `“你` is
  trimmed on the page but not in a canvas. Chromium's ICU breaks lines
  by Unicode 17's rules, where a quotation mark between Chinese
  characters is a break opportunity (`晓”|夜`); parley's were older.
- **Fonts fall back as Chromium's do on macOS** (`coretext.rs`; the
  vendored parley's `Platform`). A character no font of the family list
  has is in the font CoreText gives for it from the list's first font
  (`CTFontCreateForString`), asked for with that font's traits and
  weight (Blink's `ToCTFontWeight` steps; the family's face with the
  bold or italic trait, when it has the character): Chinese under a
  serif is Songti, under Arial PingFang, of the weight. A list with no
  font there is the standard font, Times New Roman, for the line's strut
  too. `system-ui` is the system's UI font
  (`CTFontCreateUIFontForLanguage`, weight and width as variations),
  which falls back to PingFang UI for Chinese and kana to CJK Symbols:
  PingFang UI's glyphs are Apple's `hvgl`, which skrifa can't read, so
  CoreText gives their outlines (`vello::set_outline_source`), and its
  faces are found from its file (CoreText makes none from its data).
  fontique's own fallback goes by script alone, whatever the list.
- **Bold and italic are made up where a font has none**, as Chromium
  does (`coretext.rs` `synthetic`): a face without the bold trait at a
  weight above 500 is emboldened, one without the italic trait slanted
  in `italic` or `oblique`; a web font by its declared descriptors (its
  weights ending below 600 with 600 up asked for, its style under 14deg
  with 14 up); a fallback font where the font it stands in for asked for
  what it lacks. `font-synthesis` turns either off (`ngmB` and `ngmI`
  marks in a run's features), and a font whose `wght` or `slnt`/`ital`
  axis is set gets none. Skia's slant is a skew of a quarter about the
  glyph's origin (x + 0.25y; color emoji too); its bold strokes the
  outline size × (1/24 up to 9px, 1/32 from 36px, between in
  proportion) wide, miter-joined, and fills it (emoji aren't), with the
  advances as they were, and draws it from that path, through the table
  but not grown as CoreGraphics grows glyphs (`Raster::from_path`). At
  300px the outlines are Chromium's; at 12 to 40px bold text is 2 to
  3/255 off (Skia's rasterizer's edges; stroking and filling as Skia
  does was worse in Vello, which adds the coverage of overlapping
  edges). `measureText` takes both into its bounds. Underlines don't
  skip ink around Chinese and Japanese, `/`, `\` or `_` (Blink's
  `CanTextDecorationSkipInk`).
- **A transformed box starts on a whole pixel** when its transform is
  more than a move: Chromium drops the fraction of its place, which the
  transform couldn't carry, and turns it about its own size's origin
  (`Lowering::item`). `rotate(180deg)` on a box at y = 506.09, 87.81
  tall, covers 505.81 to 593.81: its edges soft, not where they were.
- **A still is mostly getting ready**, not drawing: of 0.35 s for a
  1080p frame (December 2026), the PNG took 170 ms at the png crate's
  default level (zlib 2 now: 35 ms, a quarter larger), Vello's shaders
  72 (made on one thread, Vello's default on macOS; on several, 45),
  finding the system's fonts 27, the effects' seven pipelines 30, and
  QuickJS's runtime 28 twice (once for the metadata, once to draw). Now
  the GPU, a Vello renderer and the fonts are made on other threads
  while the code loads (`gpu::warm`), the effects' pipelines when a
  frame first needs one, every `Text` copies one collection of fonts
  (`base_fonts`: the system's index is shared), and the still draws
  with the instance that gave the metadata: 0.09 to 0.12 s. Renders
  start sooner by some of it too, and the tests run in a fifth of the
  time. The preview keeps its GPU from one version of the code to the
  next, has a renderer made while the code loads again (`gpu::ready`),
  and draws with the instance that gave the metadata (it made three a
  save): a save is redrawn in 0.1 s of work, not 0.16 to 0.18, and the
  page asks every 200 ms whether the code changed (500 before). The
  runtime is compiled to QuickJS's bytecode when ngm is built
  (`build.rs`, `RUNTIME_BYTECODE`): an instance loads it in 1 to 2 ms,
  where parsing it took 12 to 17.
- **Transparent output is the frame drawn on nothing** (`Meta::transparent`,
  `--transparent`): Vello's base color transparent instead of the
  background, and the output passes keep the alpha Vello writes, which is
  straight (it divides by alpha at the end). ProRes 4444 and HEVC with
  alpha are fed BGRA from the same IOSurface path as H.264's NV12
  (`Target::Bgra`). VideoToolbox takes a pixel buffer's alpha as
  premultiplied unless told otherwise
  (`kVTCompressionPropertyKey_AlphaChannelMode`, and the buffers tagged
  so); the file says which, and AVFoundation reads it back so (a test
  reads both back through `media.rs`, which makes premultiplied frames
  straight: it took them all as straight before). ProRes 4444 is straight;
  HEVC's is premultiplied, as its 4:2:0 shares chroma between four
  pixels: straight, a transparent pixel's color (black) went into its
  neighbors', and the edge of a red glow came out 103 levels off, dark
  and grey. Sample descriptions other than H.264's are CoreMedia's own
  (`CMVideoFormatDescriptionCopyAsBigEndianImageDescriptionBlockBuffer`,
  ISO's for an MP4, QuickTime's for a `.mov`; the data reference index set
  to 1), with the codec's configuration and color, field and aspect
  extensions. A `.mov`'s AAC needs QuickTime's version 1 sound
  description with the `esds` in a `wave` box: in an ISO entry, as in an
  MP4, AVFoundation found the track and couldn't open it. A GIF's frames
  are made 256 colors on as many threads as there are cores (the `gif`
  crate's NeuQuant), written in order; its alpha is cut at a half (the
  crate makes anything not 0 opaque, a faint shadow solid black).
- **A still is the picture, not a video frame.** `ngm still` and the
  preview read the frame back as RGBA with the finish applied
  (`Output::rgba`); only videos go through NV12/I420, whose 4:2:0 chroma
  averages a 1px colored line with its neighbor. Remotion's still is the
  screenshot, so comparing I420 stills cost 1 to 1.5/255 of nothing but
  that (the numbers above fell by it in December 2026).

- **Tables are grids whose columns are given** (`dom/table.rs`;
  `vendor/taffy`, `TableColumns`), from Blink's LayoutNG table code and
  measured. The builder sorts a table's children into its sections (the
  first `<thead>` first, the first `<tfoot>` last), rows and cells, makes
  anonymous rows and a body for cells and rows that are loose, and
  places each cell on a grid (`rowspan` 0 reaching to its group's end,
  `colspan` at most 1000). Each cell is measured at its narrowest and
  widest; the columns take them as Blink's `ComputeColumnInlineConstraints`
  does (a `<col>`'s or a first-row cell's width, a percentage, colspans
  spread over the columns they cover by what each has), and the width
  the table is given is shared out as `DistributeInlineSizeToComputedInlineSizeAuto`
  shares it: up to the widest of each, percentages first, then fixed,
  then auto, the rest by the widest. `table-layout: fixed` with a width
  reads the first row only. Taffy lays the grid out with those columns
  (a function of the width it settles on); rows are grid rows, as tall
  as their tallest cell or their own height, row groups and rows are
  boxes of no content spanning all columns (their backgrounds are cut
  to their cells). `border-spacing` is the grid's gap and the table's
  padding; collapsed borders are each edge's winner (hidden, then the
  widest, then the style, the first on ties: cells, rows, groups, the
  table), half on each side in layout, drawn by the table as rects.
  A cell's content is moved down by its `vertical-align` (middle: half
  the room; baseline: to the row's baseline, its cells' first lines'),
  after layout (`aligned`). A table's baseline is its first row's.
  Until December 2026 a table stopped the render, and KaTeX, which
  lays out every fraction, matrix and root with `display: table` and
  `inline-table`, rendered nothing. Tables: 0.42/255.
- **Columns are one column cut up** (`dom/columns.rs`; `paint::split`,
  `column_rules`), from Blink's `ColumnLayoutAlgorithm` and measured. A
  block with `column-count` or `column-width` (a flex or grid box has
  none) is a block formatting context whose content is laid out once,
  as wide as a column: the box keeps its width and its right padding
  takes the rest, so Taffy lays it all out as any block. N is the
  count, or as many columns of the width as fit with the gaps
  (`normal` is 1em), the fewer of the two; a column is the room less
  the gaps over N, in 64ths of a pixel. Then the content is cut. Lines,
  and boxes that aren't broken (pictures, flex and grid boxes, tables,
  boxes that clip), are pieces; the places to break are between them,
  each with Blink's appeal: perfect; before a line that leaves fewer
  than `orphans` in its column (`orphans` or `widows`, the more, after
  a break in the paragraph); inside `break-inside: avoid` or at a
  `break-before`/`-after: avoid`; and last, before a box's first
  content with nothing of the box before it (`has_container_separation`).
  Too few widows isn't a violation: Blink breaks earlier, leaving
  `widows` lines or `orphans` before, whichever is later, and only
  there. The columns start as tall as the content over N, rounded up to
  1/64 px (its last margin counts; a margin at a column's end is cut
  off), or as the tallest piece, and are filled in turn, each to the
  latest place of the best appeal before what doesn't fit; when that
  takes more than N columns or a place less than perfect, they grow by
  the least that would fit one more piece, until it fits or they can't
  (a `height` or `max-height`; past it, columns go on beyond the box).
  `column-fill: auto` with a height fills them to it. Painted, what each
  child of the box paints goes to the column its box is in, whole (a
  faded or turned box reaching out of its column isn't cut), or, broken,
  once in each column it reaches, cut to what that column holds: sliced.
  Boxes handed up (positioned, stacking contexts) go by their own box;
  one positioned against the multi-column box itself is in no column.
  Code measuring a box (`getBoundingClientRect()`) finds it in its
  column too (`measure_item`), to the pixel of Chromium's.
  Rules go in the middle of each gap between columns with content, as
  tall as the columns, a box's side as Blink draws one
  (`DrawLineWithStyle`): dashes spaced to end on one; dots up to 3px
  square, with whole dots made at the ends (`EnforceDotsAtEndpoints`: a
  3px rule 142px long has 4px after its first dot, 3 after the rest),
  wider ones round and spaced to fit; inset and outset as ridge and
  groove; `currentcolor` as it is, not a border's grays. A multi-column
  box sized by its content (positioned absolutely without both insets,
  a float, a flex item in a row) is as wide as Blink makes it
  (`ComputeMinMaxSizes`: a column's content times the count, with the
  gaps; with a column width, the narrowest no wider than it); laid out
  as one column, a short list in two came out half as wide as
  Chromium's. Columns: 18 cases, each within 1.2/255, what 16px
  Helvetica is off by without columns.
- **A relatively positioned inline element stays in its line**
  (`InlineEl::moved`, `Span::moved`): its text is drawn moved by its
  offset as a copy with the other spans hidden, its background and
  borders moved with it, and a box standing in it moved too. Being
  positioned, it is painted with the positioned boxes, not with the
  text around it (`Span::layer`): its copy is handed up to the stacking
  context after the box before it in the document, by its z-index. An
  outline drawn as absolutely positioned copies of a title, under the
  title in a `position: relative` span, is how an AI wrote a sale
  banner's lettering; painted with the line, the title was under its
  outline, black (17/255). It was a block on a line of its own, as was
  one with a transform (which Chromium ignores on an inline element) or
  a `box-shadow` (now an error). KaTeX moves its accents and limits so. An inline element's
  margins count in the line whether it draws a box or not; they were
  dropped unless it had a background, border or padding, so KaTeX's
  spaces (`margin-right: 0.2778em` on an operator's span) were gone.
- **A box positioned absolutely in a line is placed from the line**, as
  Blink places one (`Piece::away`, `Text::caret`,
  `out_of_flow_in_lines`; Blink's `PlaceOutOfFlowObjects` and
  `ComputeInlineContainerGeometry`), measured. With no inset on an
  axis it is where it would have been: an inline-level one where the
  text after it starts, at the top of its line; a block-level one at
  the start of the next line, or of its own when nothing comes before
  it there. In a relatively positioned inline element it is placed in
  that element's box: from its first line's padding box start to its
  last line's end (no room if that end is before the start), each line
  as tall as the element's own font, with its padding, and moved by the
  element's offset as what is in it is (a node of that size, laid out
  once the lines are). With a z-index the element is a stacking
  context: a highlight in it with `z-index: -1` is drawn behind its
  text (`Item::context`), not behind the boxes under the line. Until
  December 2026 such a box made the inline element around it a block,
  on a line of its own, and one in a relatively positioned span (a bar
  under a word, a badge on it) stopped the render. Spaces collapse
  across an inline box's edges whatever its padding or margins (`a
  <span style="padding: 0 10px"></span> b` has one space): ngm kept a
  run of spaces going past a padded span's start, and broke one after
  its first piece. 18 cases, each within 0.17/255 of Chromium (Badges).
- **A box standing in a line has the line height of the element it is
  in**, not the block's: its span in parley stands for that element's
  box, so `line-height: 1.2` on a span around an inline-block with
  `vertical-align: -17px` gave a line 2px taller than Chromium's
  (KaTeX's struts in its `.base` spans: every formula 2px low).
- **`inherit` on a property not inherited takes the parent's value**
  (`style.rs`, `made`): its declared value, `em` made px at the
  parent's size. It was taken as the initial value, and KaTeX's root
  sign (an `<svg>` with `height: inherit`) was as tall as its own
  content. A style using it is kept from the frame before only if its
  parent's declarations are as they were.
- **Least and greatest widths sized by content are lengths by the time
  Taffy sees them** (`Builder::size_limits`): before the page, as tables
  and boxes in lines are, a box whose `min-width` or `max-width` is
  `min-content`, `max-content`, `fit-content` or `stretch` is measured
  at its narrowest and widest with no width of its own, and they are
  given as lengths; `fit-content` as `clamp(narrowest, 100% − margins,
  widest)` and `stretch` as `calc(100% − margins)`, which Taffy works
  out against the containing block as it does a percentage. Ten cases,
  within 0.22/255 of Chromium each (Limits).
- **min(), max() and clamp() of a percentage aren't a line**
  (`Length::split`, `Expr::linear`). A size was made a length plus a
  percentage by reading it at 0 and at 100; `width: min(100%, 600px)`
  read as 100%, `clamp(100px, 50%, 150px)` as something else again, until
  December 2026. Now they go to Taffy as calc(), worked out where the
  basis is known. And a box with nothing in it works calc() out too
  (`paint::calc_value`): Taffy lays it out through ngm's measure
  function, which had no tree to ask and made every calc() 0, so a bar
  with `max-width: calc(100% - 40px)` was 0 wide.
- **List markers, measured from Chromium** (`Builder::marker`,
  `list.rs`, `Lowering::marker`). A list item's number is its `value`,
  or one on from the item before in its list (the nearest `<ol>`,
  `<ul>` or `<menu>`, else its parent; one back if `reversed`), or the
  list's `start` (reversed: as many as its `<li>`s). The marker is
  styled by `::marker` (the browser's `tabular-nums`, `white-space:
  pre`, `text-transform: none`, then the sheets', only fonts, color,
  text spacing, `line-height`, `text-shadow`, `text-transform` and
  `content`: Chromium ignores boxes, backgrounds, opacity, `text-indent`
  and `vertical-align` there). Outside, it is a box of no width at the
  start of the item's first line (passed down to the first block that
  has a line, and back if that has none; an empty item gets a line of
  its own): it raises the line by its ascent and half-leading, not its
  descent (a 26px marker in 18px text: 29px lines, not 31), and its text
  ends where the item's border box starts, padding and borders between
  them. Its underline isn't the item's; an inside marker's is. Inside, a
  number is text in the line, a shape a box of bullet + 2px with -1px
  and 1em margins; white space after either collapses as at the line's
  start. Shapes, from A, the marker font's rounded ascent: a square of
  side (A·2/3 + 1) / 2 (integers), A − 3(A − A·2/3)/2 above the
  baseline, outside 1px into a box starting A·2/3 + 8 before the item;
  on whole pixels; a disc filled, a circle stroked 1px on its edge. A
  `<ul>` in one list has circles, in two squares; lists in lists have no
  margins above and below. Skia's anti-aliasing (by distance from pixel
  centers) makes a 5px disc a little fuller than Vello's.
- **Counter styles are Chromium's predefined ones** (`list.rs`, from
  Blink's `ua_counter_style_map.cc` and `counter_style.cc`): each style's
  symbols, range, suffix (`、` for the Chinese and Japanese ones and
  kana, `, ` for Korean, `/ ` for Ethiopic) and fallback (cjk-decimal for
  the CJK ones, then decimal). The Chinese and Korean longhand numbers
  go past the spec's ±9999 to all of an int, in groups of four digits
  (万, 亿); Chromium writes a 零 after the marker of a group of whole
  thousands (10003189 is 一千万零三千一百八十九, where the spec has no
  零), and drops every 1 before a marker in Korean informal (百十一, the
  spec keeps the group's first). Hebrew goes to 999999 and Armenian to
  99999999 in Chromium's own ways. Checked against a transliteration of
  Blink's algorithms on about 23,500 numbers a style, every one the
  same, and drawn as markers and `counter()` (Numbering). A name no
  style has is decimal, as Chromium has it; one the page's
  `@counter-style` defines stops. Text is laid out left to right
  whatever it holds (parley's base direction was its first strong
  character's): a Hebrew number in a marker was a right-to-left line,
  its suffix's dot before it.

## Not done yet

- SVG filters: a shadow or glow cast by another, `arithmetic` other
  than an inner shadow's, `feTurbulence`'s noise
  blurred, moved or put together with the element's picture (noise cut
  to the element's shape), lighting the element's own picture (a
  bevel), displacement by the element's own picture, by two maps in
  one filter, or under a glow, blends
  other than normal with the element's picture, the non-separable
  blends (hue, saturation, color, luminosity), subregions, `feOffset` alone, an `feFuncA` that makes the transparent
  visible after a blur, a move or a shadow; on an element in an `<svg>`, an SVG filter chained with
  others (`filter: url(#a) blur(2px)`); a blur of two amounts (`stdDeviation="2 6"`) as a shadow's, or on a
  box turned other than by quarter turns; a shadow or a glow on a box
  scaled more one way than the other. All stop the render.
- A box that fills its clip, between pixels (an `<svg>` moved by
  `translate(0.5px)`, a rect or a filter's picture as big as it): its
  edge pixels are covered twice, by the clip and by the fill (a quarter
  where Chromium has a half). `render::needed` keeps a clip that its
  content touches.

- On a `<canvas>`: `strokeText` with a line dash (Vello doesn't dash
  glyphs), text in a font sized or weighted from
  the canvas element's (`em`, `%`, `larger`, `bolder`) or with
  small-caps, stretch, right to left; an SVG picture or an ImageBitmap
  drawn on it (`drawImage`), SVG filters (`url()`),
  `isPointInPath`, and `source-in`, `source-out` or `destination-atop`
  inside a `clip()`; all stop the render. Chromium's decode cache keeps a picture's upload from frame to
  frame (`canvas.js` `uploadFor`); ngm forgets it at each frame, so a
  draw that in Chromium reuses an upload from an earlier frame comes out
  as the frame's first draw of it.
- Not planned (Principles: ngm doesn't follow Remotion further): the
  rest of Remotion's API, such as `Easing.spring({ allowTail })`,
  `motionBlur` on a transition, presentations beyond the seven of
  `@remotion/transitions`, `Interactive.withSchema()`, and `@remotion/*`
  packages other than the three ngm has; all stop the render.
  `premountFor` and its like are taken and do nothing: ngm has nothing
  to mount early.
- `counter-reset`, `-increment` or `-set` of `list-item` (which would
  renumber list items), `@counter-style`, pictures in
  `content`, `::first-line`, `initial-letter`: all stop the render.
  So do list markers that are pictures (`list-style-image`) or
  disclosure triangles, right to left, on a pseudo-element,
  or outside an item whose first line can't be found (one that starts
  with a flex box or a picture, or has only empty blocks).
- In tables: captions, column and column-group backgrounds, collapsed
  borders other than solid or hidden, percentage heights on rows and
  cells, `empty-cells: hide`; they stop the render. A cell spanning rows
  that is taller than they are has the room shared among them as Taffy's
  grid shares it, not measured against Chromium.
- A block inside an inline element isn't split around: the inline
  element is laid out as a block. A box positioned absolutely in
  vertical text is laid out after the text, not where it would have
  been in its line.
- `subgrid` and `masonry` (Taffy has neither); they stop the render.
- In columns: `column-span: all`, forced breaks, `column-height` and
  `column-wrap` (Multicol 2), columns in columns or in a box standing in
  a line, vertical writing, right to left; they stop the render. Flex
  boxes, grids and tables aren't broken between columns (Blink breaks
  them): one taller than its column stops. A box broken across columns
  ends its background where the column's content does (Chromium's goes
  on to the column's end), and what a line draws outside its line box
  (a tall glyph, a shadow) is cut where its column ends.
- A gradient of more than 168 color stops (a ramp row holds the stops);
  it stops the render.
- `text-spacing-trim: space-first` and `trim-start` (an opening bracket
  or quote trimmed at a line's start); they stop the render.
- `hyphenate-character` other than `auto`; `min-content` and the other
  keywords in `min-height` and `max-height` (they would need the width
  the box gets). Both stop the render.
- `word-break: keep-all` in Japanese: ICU4X breaks between 々 and a
  small kana, Chromium doesn't.
- Boxes in `preserve-3d` that cut through each other, a box in
  perspective that passes behind the viewer.
- A float after text in its line (Chromium places it from that line),
  inside an inline element, or in vertical text; `shape-outside`. All
  stop the render. Floats are painted after the whole flow of their
  stacking context, so text pulled over one (a negative margin) is under
  it; Chromium paints floats before text.
- In a stacking context, the flow is painted box by box (background, then
  its text); Chromium paints all block backgrounds first, then all text.
  They differ only where a later block overlaps earlier text.
- Effect layers of a kind aren't batched into one dispatch.
- Other platforms.
