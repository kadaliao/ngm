<h1 align="center">ngm</h1>

<p align="center">
  <b>Videos in React and CSS, rendered on the GPU. No browser.</b><br>
  Write a video as you write a web page (React components, CSS, SVG, canvas), each frame a function of its number. ngm renders it two to four times as fast as Remotion at its fastest, a frame in 0.1 s, from one 25 MB file. Videos written with Remotion's API render too.
</p>

<p align="center"><b>English</b> · <a href="README.zh-CN.md">简体中文</a></p>

<p align="center">
  <img src="docs/images/hero.png" alt="The same frame rendered by Remotion in headless Chromium (left) and by ngm (right): a dark title slide with three feature cards" width="100%">
</p>
<p align="center"><sub>One frame of a Tailwind 4 project set up from Remotion's template (<a href="bench/tailwind">bench/tailwind</a>).
Left: Remotion, in headless Chromium. Right: ngm.</sub></p>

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

```sh
ngm render title.tsx         # to out/Title.mp4
ngm preview title.tsx        # scrub it in the browser; it redraws when you save
```

## Why ngm

- **Fast.** Whole videos render 2.3 to 3.9× as fast as Remotion tuned to
  its fastest settings, and 7 to 8.5× as fast as its defaults; scenes
  written with ngm's own drawing API, 3.6 to 3.9×.
- **A frame in 0.1 s.** Remotion needs 2.2 s to start its browser. Look at
  any frame right after an edit: quick enough for an AI agent to check
  every scene it writes, or for you to scrub a preview that redraws as you
  save.
- **Written as a web page.** React 19, CSS files and modules, Tailwind 3
  and 4, npm packages, web fonts and Google Fonts, SVG, `<canvas>`, video
  and audio: what you know from the web. Time is a frame number:
  `useCurrentFrame()`, `interpolate()`, `spring()`, `<Sequence>`.
- **Looks as a browser draws it.** Layout, text, fonts, colors, video and
  motion come out as Chromium draws them, checked against Chromium's
  render (Remotion's) on 41 test compositions for anything out of place,
  missing or the wrong color. Not pixel for pixel: where a level of 255
  costs speed, ngm takes the speed.
- **What an AI writes, renders.** Agents already know this way of writing
  a video: 48 written from scratch by an AI, each from a brief of a few
  lines, all render as written and look right. ngm comes with
  [a skill](#with-an-ai-agent) that tells an agent how to render and
  check its work.
- **Remotion's API works.** ngm's frame API is Remotion's core API, and
  `import { … } from "remotion"` gets it too, so a video written for
  Remotion renders as it is when it keeps to that. ngm doesn't follow
  Remotion further: of its other packages it has three
  ([Not yet](#not-yet)).
- **Light on the machine.** Drawing, effects and color conversion run on the
  GPU, and frames go to the hardware encoder without copies. With that
  encoder, 20 s of 1080p costs 2 to 7 s of CPU time where tuned Remotion
  takes 23 to 30 s, and a third to a seventh of the memory: keep working
  while it renders, or render several videos at once.
- **One file.** A 25 MB executable, against over 700 MB of `node_modules`
  with a browser in it.
- **Never quietly wrong.** What ngm can't draw yet stops the render with an
  error that names the property, the value and the element. A missing font
  is an error, not another font.
- **Open source.** MIT or Apache-2.0, for everyone.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/speed-dark.svg">
    <img src="docs/images/speed.svg" alt="Time to render 20 seconds of 1080p video with x264. Light scene: ngm rendering the Remotion project 2.1 s, ngm's drawing API 2.1 s, Remotion tuned 8.1 s, Remotion defaults 14.8 s. Heavy scene: 4.1 s, 3.1 s, 11.3 s and 34.9 s." width="760">
  </picture>
</p>

| Heavy scene, 20 s of 1080p | ngm | Remotion, tuned |
|---|---:|---:|
| Render time, x264 | **4.1 s** | 11.3 s |
| CPU time, hardware encoder | **6.6 s** | 30.1 s |
| Peak memory, hardware encoder | **0.4 GB** | 3.3 GB |
| One frame | **0.1 s** | 2.2 s |
| What it installs | **one 25 MB file** | over 700 MB |

Both render the same project here, unchanged. Apple M2, base model; how
it was measured, and every number: [docs/benchmark.md](docs/benchmark.md).

## What it draws

<p align="center">
  <img src="docs/images/gallery.jpg" alt="Nine frames rendered by ngm: a Tailwind slide; 24 shadowed cards under a full-frame blur; Google Fonts with Chinese; blend modes, masks and gradients; boxes in 3D perspective; text effects; canvas drawing; vertical Chinese and Japanese; a bar chart from data" width="100%">
</p>
<p align="center"><sub>Rendered by ngm from the Remotion projects in <a href="bench">bench/</a>, each checked against Remotion's render.
Left to right: Tailwind 4 with lucide-react · shadows under a full-frame blur · Google Fonts and Chinese · blend modes, masks, gradients ·
3D perspective · text effects · canvas · vertical Chinese and Japanese · a chart from data.</sub></p>

| | |
|---|---|
| **Frames and time** | `useCurrentFrame`, `useVideoConfig`, `interpolate`, `spring`, `Sequence`, `Series`, `Loop`, `AbsoluteFill`, `Interactive`, `Track`, `TransitionSeries`, `Img`, `Video`, `OffthreadVideo`, `Audio`, `staticFile`, `Composition` with `calculateMetadata`, `delayRender`, and more, as Remotion has them ([the list](docs/guide.md#what-you-can-import)) |
| **Styles** | CSS files and CSS modules, inline styles, Tailwind 3 and 4 (the project's own), selectors, `@layer`, `@media`, nesting, custom properties |
| **Layout** | block, flexbox, grid (named areas too), positioning and `z-index`, floats, multiple columns, boxes in lines of text, vertical writing |
| **Text** | web fonts, Google Fonts, `@remotion/google-fonts`, font fallback and line breaking as Chromium does them, `text-wrap: balance`, decorations, shadows, variable fonts, Chinese and Japanese (punctuation trimming, vertical text) |
| **Effects** | 2D and 3D transforms, perspective and `preserve-3d`, filters and backdrop filters, blend modes, `clip-path`, masks, gradients in any color space, shadows |
| **Pictures and media** | PNG, JPEG, WebP, GIF, AVIF, SVG files; video (H.264, HEVC, ProRes, VP8, VP9, AV1) in Remotion's colors; sound mixed to AAC |
| **Output** | H.264 and HEVC MP4, ProRes MOV, GIF, PNG frames; transparent as ProRes 4444, HEVC with alpha, GIF or PNG (`--transparent`) ([which](docs/guide.md#output)) |
| **Graphics** | inline SVG (gradients, patterns, clip paths, masks, filters, noise, text), `<canvas>` 2D (paths, text, pictures, video frames, filters, shadows, patterns) |
| **Code and data** | TypeScript, npm packages, `tsconfig` paths, `fetch`, timers, `Intl` in 78 locales |

All of it in detail, with the test for each: [docs/support.md](docs/support.md).

## Quick start

You need a Mac with Apple silicon and macOS 26 or later.

```sh
brew install kadaliao/tap/ngm
```

Building it yourself is in the [guide](docs/guide.md#install). Try it:

```sh
curl -O https://raw.githubusercontent.com/kadaliao/ngm/main/examples/hello.tsx
ngm render hello.tsx -o hello.mp4         # 3 s of 1080p, in about a second
ngm still hello.tsx --time 1.5 -o hello.png
```

Already have a Remotion project? After `npm install`, use `ngm` where you
used `npx remotion`:

| Remotion | ngm |
|---|---|
| `npx remotion studio` | `ngm preview` |
| `npx remotion render MyComp` | `ngm render MyComp` (to `out/MyComp.mp4`) |
| `npx remotion render MyComp out.mp4 --props='{"title":"Hi"}'` | `ngm render MyComp out.mp4 --props '{"title":"Hi"}'` |
| `npx remotion still MyComp --frame=30` | `ngm still MyComp --frame 30` (to `out/MyComp.png`) |

ngm finds the entry file as Remotion does (`package.json`'s scripts,
`remotion.config.ts`'s `setEntryPoint`, or `src/index.ts`), and the first
composition when none is named.

`ngm preview` opens a page in your browser: pick a composition, scrub and
play it, edit its props, render it. It redraws when you save a file, and
shows errors with the lines of code they came from.

<details>
<summary><b>Render options</b></summary>

| Option | |
|---|---|
| `--encoder hybrid\|hardware\|x264` | who encodes: both at once (default), VideoToolbox, or x264 |
| `--crf N`, `--preset NAME` | x264 quality (default 18) and speed (default `veryfast`) |
| `--bitrate MBPS` | the hardware encoder's bitrate (default 12 at 1080p30, scaled to size and rate) |
| `--workers N` | drawing threads (default 3) |
| `--chunk N` | frames per chunk, each starting on a keyframe (default 60) |
| `--props JSON\|FILE` | input props, over the composition's `defaultProps` |
| `--exact` | draw color filters and gradients as Chromium does, a little closer to Remotion's picture and slower ([guide](docs/guide.md#commands)) |
| `-o PATH` | where the video or picture goes |

</details>

The [guide](docs/guide.md) has the rest: assets, fonts, video, data, and
ngm's own drawing API.

## With an AI agent

```sh
npx skills add kadaliao/ngm
```

installs [the ngm skill](skills/ngm/SKILL.md) for Claude Code, Codex,
Cursor and other agents. The agent writes the video in React and CSS with
the frame API it already knows, and the skill tells it the rest: the
commands, to render a frame of each scene and look at it (0.1 s) before
going on, and what to write instead of the few things ngm stops on. An error names the property,
the value and the element, so the agent can fix it on its own.

## Not yet

- **macOS on Apple silicon only.** No WebM (VP8, VP9) or AV1 output.
- Not drawn yet, so the render stops with an error: `subgrid`; WebGL
  and three.js.
  Lottie plays through lottie-web (see the [guide](docs/guide.md#lottie)).
- ngm keeps Remotion's core API, not the rest of Remotion: of the
  `@remotion/*` packages it has `@remotion/transitions`,
  `@remotion/google-fonts` and `@remotion/fonts` (its own versions, see
  below), and won't add others. Importing another is an error. That is
  what stops most existing Remotion projects: of 30 public ones tried in
  December 2026 (two frames of each), 16 render as they are, and most of
  the rest import `paths`, `three`, `media-utils`, `noise` or another
  package ngm doesn't have.
- WebM, MKV, Ogg, Opus and FLAC files need ffmpeg (`brew install ffmpeg`).
  MP4, MOV, M4A, MP3, WAV and AAC don't.

ngm never runs Remotion's code. Remotion and its `@remotion/*` packages are
under the Remotion License, which isn't open source; `"remotion"` and the three
packages above resolve to ngm's own implementations, written from Remotion's
public documentation, even when the originals are installed.

## How it works

A browser-based renderer lays out a page in headless Chromium for every
frame, screenshots it, and sends the pixels to an encoder in another
process. ngm keeps the way you write a video (React components, each frame a
function of its number) and does the rest in one process:

```
your .tsx ─► QuickJS + React 19 ─► elements ─► CSS cascade, layout (Taffy), text (parley)
          ─► display list ─► Vello on the GPU, effects as compute passes
          ─► NV12 / I420 on the GPU ─► VideoToolbox + x264 at once ─► MP4
```

- Frames are drawn in parallel, each thread with its own copy of the
  composition (a QuickJS instance starts in about 2 ms).
- Drawing, effects and color conversion run on the GPU, and frames go to the
  hardware encoder's surfaces without copies: the CPU stays nearly idle.
- The video is cut into chunks that the hardware encoder and x264 take as
  they free up.
- Large blurs and shadows are computed at reduced resolution, with the size
  correction folded into the kernel (at most 2/255 off): over 20 times
  cheaper than at full size.
- Where Chromium does something particular (how it rounds a line's height,
  rasterizes a glyph, dithers a gradient, converts a video's colors), ngm
  was measured against it and does the same.

## Documentation

| | |
|---|---|
| [Guide](docs/guide.md) | Installing, commands, finding the entry, preview, assets, fonts, video, data, the `ngm/draw` API |
| [Skill for AI agents](skills/ngm/SKILL.md) | Rendering and checking a video with ngm, and what to write instead of what stops a render |
| [What's supported](docs/support.md) | CSS, SVG, canvas and media in detail, with the test for each and what stops a render |
| [Benchmark](docs/benchmark.md) | Speed, CPU, memory and quality against Remotion; how it was measured; how to run it |
| [Developing](docs/DEVELOPING.md) | Code layout, building, checking against Chromium, and what was learned the hard way |

Each is also in Chinese: [指南](docs/guide.zh-CN.md) ·
[支持范围](docs/support.zh-CN.md) · [性能对比](docs/benchmark.zh-CN.md) ·
[开发说明](docs/DEVELOPING.zh-CN.md).

## License

ngm is licensed under either of [Apache License, Version 2.0](LICENSE-APACHE)
or [MIT license](LICENSE-MIT), at your option.

The runtime embeds [React](https://react.dev) and react-reconciler (MIT,
Copyright (c) Meta Platforms, Inc. and affiliates); their license notice is
kept in the bundled runtime (`crates/ngm/src/script/runtime.js`).

The default build links [x264](https://www.videolan.org/developers/x264.html),
which is GPL-2.0-or-later, so a binary built with the `x264` feature (the
default) is covered by the GPL as a whole. The binary of a release, which
Homebrew installs, is one; x264's source is beside it on the release page,
and its licenses in NOTICE.md. `cargo build --release
--no-default-features` uses only the system's hardware encoder and stays
under MIT or Apache-2.0.
