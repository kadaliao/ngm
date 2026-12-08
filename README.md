# ngm

Code-driven video, drawn on the GPU.

A composition is a TypeScript function from time to a picture. ngm runs it
in an embedded JavaScript engine, draws each frame with
[Vello](https://github.com/linebender/vello), and encodes it in the same
process: no browser, no screenshots, no pipe to `ffmpeg`.

```ts
import { composition, group, rect, shadow, spring, text } from "ngm";

export default composition({
  width: 1920,
  height: 1080,
  fps: 30,
  duration: 3,
  background: "#0b1023",
  render: (t) => {
    const s = spring(t - 0.2);
    return group({ y: (1 - s) * 80, opacity: s, effects: [shadow({ y: 20, blur: 40, color: "#000a" })] }, [
      rect({ x: 660, y: 390, width: 600, height: 300, radius: 32, fill: "#1e293b" }),
      text("Hello", { x: 960, y: 480, size: 96, weight: 800, align: "center", color: "#f8fafc" }),
    ]);
  },
});
```

```sh
ngm render hello.ts -o hello.mp4      # the whole video
ngm still hello.ts --time 1.5 -o a.png  # one frame, as the encoder sees it
```

**Status:** early. macOS on Apple silicon only, H.264 MP4 only, no audio
yet. The drawing model and the API will change.

## Why

Browser-based renderers draw every frame by laying out a page in headless
Chromium, screenshotting it, and handing the pixels to an encoder. That
works with everything the web can draw, and it is slow: a large part of
each frame goes to layout, rasterizing on the CPU, and moving screenshots
between processes.

ngm keeps the authoring model (a frame is a pure function of time, written
in TypeScript) and replaces the rest:

- **One GPU pass per frame for drawing.** Vello renders paths, gradients
  and text on the GPU. Groups with effects (blur, drop shadow, glow) are
  drawn into one shared atlas, so a frame with ten shadowed cards still
  costs one atlas render, one effects pass and one final render.
- **Effects at reduced resolution.** Large Gaussian blurs are computed on
  a downsampled copy and sampled back with the size correction folded into
  the kernel; for radii that make the difference invisible (max error
  2/255) this is over 20 times cheaper than a full-resolution blur.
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
./target/release/ngm render examples/hello.ts -o hello.mp4
```

`cargo build --release --no-default-features` builds without x264 (the
hardware encoder only).

Compositions import from `"ngm"`; `types/ngm.d.ts` declares the module for
editors and `tsc`. TypeScript types are stripped when the file is loaded
([oxc](https://oxc.rs)); there is no bundler yet, so a composition is one
file and cannot import npm packages.

| | |
|---|---|
| Shapes | `rect`, `circle`, `path` (SVG path data), `text` |
| Structure | `group` with `x`, `y`, `rotate`, `scale`, `opacity` and `effects` |
| Effects | `blur`, `shadow`, `glow` |
| Paint | colors, `linear` and `radial` gradients |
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

The same 20-second scene in both: a title with an animated glow, three
cards with drop shadows and live bar charts, a caption, and a finish
(contrast, saturation, vignette). [`bench/cards.ts`](bench/cards.ts) is the
ngm version; [`bench/remotion`](bench/remotion) is the
[Remotion](https://www.remotion.dev) version, the same layout, motion and
timing in React and CSS (`box-shadow`, `text-shadow`, CSS gradients and
filters), rendered by Remotion in headless Chromium.

Apple M2 (8 cores, base model), macOS 27.3, Remotion 4.0.549. 600 frames of
1920×1080 at 30 fps; wall time of the whole command, median of three
interleaved runs:

| | time | frames/s | size | PSNR |
|---|---:|---:|---:|---:|
| **ngm**, x264 veryfast CRF 18 | **2.6 s** | **229** | 2.1 MB | 54.3 dB |
| **ngm**, hybrid (VideoToolbox + x264) | 2.7 s | 221 | 5.6 MB | 56.0 dB |
| **ngm**, VideoToolbox only | 3.1 s | 191 | 8.5 MB | 58.6 dB |
| Remotion, x264 veryfast CRF 18 | 11.1 s | 54 | 2.2 MB | 52.1 dB |
| Remotion, defaults (x264 medium CRF 18) | 12.4 s | 48 | 2.4 MB | 54.1 dB |

With the same encoder settings (x264 veryfast, CRF 18), ngm renders this
scene **4.2 times as fast** as Remotion, at about the same size and quality.

- PSNR compares each output with a near-lossless render (CRF 1) from the
  same renderer: ngm and Chromium anti-alias text differently, so their
  pixels can't be compared with each other.
- Both sides are timed end to end: ngm's from process start; Remotion's
  includes starting the browser but not bundling (the bundle is cached by
  a warm-up run).
- The machine was busy with other work during the run (load average 7–11),
  which affects both sides; numbers on an idle machine will differ.
- For a scene this light, x264 alone keeps up with drawing, so the hybrid
  mode doesn't pay off; it helps when x264 is the bottleneck (slower
  presets, heavier scenes, faster GPUs).

To run it: `cargo build --release`, `npm install` in `bench/remotion`, then
`python3 bench/run.py`.

## License

ngm is licensed under either of [Apache License, Version 2.0](LICENSE-APACHE)
or [MIT license](LICENSE-MIT), at your option.

The default build links [x264](https://www.videolan.org/developers/x264.html),
which is GPL-2.0-or-later, so a binary built with the `x264` feature (the
default) is covered by the GPL as a whole. Builds with
`--no-default-features` use only the system's hardware encoder and stay
under MIT or Apache-2.0.
