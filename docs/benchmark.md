# Benchmark

**English** · [简体中文](benchmark.zh-CN.md)

How fast ngm renders, what it costs the machine, and how close its picture
is to Remotion's. Every number here was measured on one machine: Apple M2 (8 cores), macOS 27.3, Remotion 4.0.549, December 2026.

- [The scenes](#the-scenes)
- [Speed](#speed)
- [CPU and memory](#cpu-and-memory)
- [Size and quality](#size-and-quality)
- [Beyond speed](#beyond-speed)
- [The picture](#the-picture)
- [How it was measured](#how-it-was-measured)
- [Run it yourself](#run-it-yourself)

## The scenes

Two scenes, 20 seconds of 1920×1080 at 30 fps each, with a finish over the
whole frame (contrast, saturation, vignette):

- **cards** (light): a title with an animated glow, three cards with drop
  shadows and live bar charts, a caption.
- **dense** (heavy): five large color fields under one strong blur, 24
  pulsing cards with drop shadows, live numbers and progress bars, 150
  particles, a glowing title.

Each is written twice, with the same layout, motion and timing:

- as React and CSS in a Remotion project,
  [`bench/remotion`](../bench/remotion) (`Cards.tsx`, `Dense.tsx`:
  `box-shadow`, `text-shadow`, `filter: blur()`, CSS gradients). Remotion
  renders it, and so does ngm, unchanged: that is the comparison that
  matters if you have a Remotion project.
- with ngm's own drawing API, `ngm/draw`
  ([`bench/cards.ts`](../bench/cards.ts),
  [`bench/dense.ts`](../bench/dense.ts)): no React and no layout, so it
  shows what the renderer itself costs.

Remotion runs twice: with its **defaults**, and **tuned**: on this machine
its fastest settings were 8 tabs and `--gl=angle` (Chromium draws on the
GPU), which halved its time or better. Tuned runs also capture PNG frames
instead of JPEG, so neither renderer loses anything before encoding (it
costs Remotion no time). ngm runs with its defaults.

## Speed

Wall time for 20 s of 1080p (600 frames), median of 5 runs:

| | encoder | cards | dense |
|---|---|---:|---:|
| **ngm, the Remotion project** | x264 veryfast, CRF 18 | **4.3 s** | **5.7 s** |
|  | VideoToolbox, 8 Mbit/s | **4.0 s** | **5.3 s** |
|  | hybrid (both at once) | **4.2 s** | **5.5 s** |
| ngm, its drawing API | x264 veryfast, CRF 18 | 3.2 s | 4.1 s |
|  | VideoToolbox, 8 Mbit/s | 3.2 s | 3.9 s |
|  | hybrid (both at once) | 3.1 s | 4.0 s |
| Remotion, tuned | x264 veryfast, CRF 18 | 8.1 s | 11.3 s |
|  | VideoToolbox, 8 Mbit/s | 7.1 s | 10.8 s |
| Remotion, defaults | x264 medium, CRF 18 | 14.8 s | 34.9 s |

Rendering the same Remotion project with the same encoder, ngm is
1.9× and 2.0× as fast as tuned Remotion with x264 (cards, dense), and
1.8× and 2.0× with VideoToolbox. Against Remotion's defaults it is
3.5× and 6.1× as fast. Scenes written with ngm's drawing API render
2.6× and 2.8× as fast as tuned Remotion.

Part of every Remotion time is a fixed cost: starting it (the browser and its
tabs) took 2.2 s, measured by rendering a single frame; ngm's still of a
frame took 0.2 s, start to finish. On long videos, expect the ratios to
move toward the frames-per-second ones.

These are ngm's defaults. With `--exact`, which draws color filters and
gradients exactly as Chromium does (each a level or so of 255 apart
otherwise; see [The picture](#the-picture)), the Remotion project took
6.4 s and 7.6 s with VideoToolbox, against 4.0 s and 5.3 s: both
scenes put a color filter over the whole frame, which is where it costs most.

## CPU and memory

Measured with [`bench/resources.py`](../bench/resources.py) on the dense scene, one run each:

| | encoder | CPU time | peak memory |
|---|---|---:|---:|
| **ngm, the Remotion project** | x264 | 26.4 s | 1.0 GB |
|  | VideoToolbox | 10.1 s | 0.7 GB |
| ngm, its drawing API | x264 | 19.2 s | 1.1 GB |
|  | VideoToolbox | 3.0 s | 0.8 GB |
| Remotion, tuned | x264 | 47.8 s | 3.5 GB |
|  | VideoToolbox | 30.1 s | 3.3 GB |
| Remotion, defaults | x264 | 149.7 s | 2.8 GB |

On cards, the Remotion project: CPU time 11.3 s and 3.1 s against
29.2 s and 22.8 s for tuned Remotion; peak memory 1.0 GB and 0.6 GB against
2.4 GB and 2.0 GB.

- **CPU.** Drawing, effects and color conversion run on the GPU, and frames
  go to the encoder without copies; with the hardware encoder, what is left
  for the CPU is mostly React and the page's layout. On the heavy scene that
  keeps about two of the eight cores busy, so you can keep working while it
  renders, or render several videos at once.
- **Memory** is peak `phys_footprint`, which on Apple silicon includes GPU
  memory. Most of ngm's is fixed: each drawing thread's Vello renderer
  reserves about 165 MB of buffers whatever the scene.

## Size and quality

File size and PSNR (against a near-lossless render from the same renderer, see [How it was measured](#how-it-was-measured)):

| | encoder | cards | dense |
|---|---|---:|---:|
| ngm, the Remotion project | x264 veryfast, CRF 18 | 1.8 MB, 54.8 dB | 11.4 MB, 47.5 dB |
|  | VideoToolbox, 8 Mbit/s | 5.4 MB, 57.7 dB | 19.0 MB, 49.0 dB |
|  | hybrid | 4.1 MB, 56.3 dB | 16.5 MB, 48.4 dB |
| ngm, its drawing API | x264 veryfast, CRF 18 | 2.0 MB, 54.5 dB | 11.6 MB, 47.3 dB |
|  | VideoToolbox, 8 Mbit/s | 6.2 MB, 57.5 dB | 19.0 MB, 48.4 dB |
|  | hybrid | 4.2 MB, 55.7 dB | 15.6 MB, 47.8 dB |
| Remotion, tuned | x264 veryfast, CRF 18 | 1.9 MB, 52.5 dB | 11.5 MB, 46.8 dB |
|  | VideoToolbox, 8 Mbit/s | 14.1 MB, 55.6 dB | 19.9 MB, 48.1 dB |
| Remotion, defaults | x264 medium, CRF 18 | 2.4 MB, 49.7 dB | 11.1 MB, 47.2 dB |

## Beyond speed

| | ngm | Remotion |
|---|---|---|
| What it installs | one 25 MB executable | `node_modules` of over 700 MB, 459 MB of it Chrome Headless Shell |
| One frame | 0.2 s (`ngm still`, to PNG) | about 2.2 s (a one-frame render) |
| Color tags | BT.709, the standard for HD video | none by default (`--color-space=bt709` adds them) |
| License | MIT or Apache-2.0, for everyone | source-available: free for individuals, non-profits and companies of up to three people; larger for-profit companies need a paid company license |

What Remotion has that ngm doesn't: the whole web platform (all of CSS,
packages that need the DOM, patterns and shadows on a `<canvas>`, Lottie,
WebGL), its other `@remotion/*` packages, a full studio, cloud rendering,
other platforms and codecs, and years of use in production. ngm draws the
part of the web listed in [What's supported](support.md), and stops with
an error at anything else.

## The picture

ngm is checked against Chromium (the one Remotion renders with) frame by
frame: 41 test compositions, each drawing one area (text, borders,
blend modes, 3D, canvas, video…) case by case, rendered by both and
compared pixel by pixel, to catch anything out of place, missing or the
wrong color. Matching Chromium
pixel for pixel isn't the aim: where a level of 255 costs speed, ngm takes
the speed. All 41 are within 1.4/255 on average (1.1 with `--exact`), most within 0.3. The current number for each is in
[the table in DEVELOPING.md](DEVELOPING.md#checking-against-chromium), which
is updated with every change that moves one; [What's supported](support.md#tests)
says which test covers what.

The two speed scenes themselves: ngm's render of the Cards project is within 1.01/255 of Remotion's on average, Dense within 1.34/255; with `--exact`, 0.41 and 0.92.

## How it was measured

- Wall time of the whole command, from start to the finished MP4, median of
  5 runs, the configurations interleaved so that a busy moment falls on
  all of them alike.
- The machine was not idle: other work ran during the runs (load average up
  to 9 at the end). That affects both renderers; runs of one
  configuration were within 35% of each other.
- PSNR compares each output with a near-lossless render (CRF 1; PNG frames
  for Remotion) from the same renderer: ngm and Chromium anti-alias text
  differently, so their pixels can't be compared with each other for
  encoding quality. Remotion's defaults score lower on cards mainly because
  of JPEG frames.
- Both hardware rows ask VideoToolbox for 8 Mbit/s; compare them by size
  and PSNR together.
- Peak memory is the largest total `phys_footprint` of the process tree
  (Remotion's includes Node, every Chromium process and ffmpeg), which on
  Apple silicon includes GPU memory; CPU time is the sum over the tree.
  Both are sampled every 30 ms, so they are lower bounds.
- The scenes have no film grain, which CSS can't do; grain makes video much
  harder to encode, and leaving it out of one side would be unfair.

## Run it yourself

```sh
cargo build --release
(cd bench/remotion && npm install)
python3 bench/run.py --scene cards          # or dense; --runs N, --only ngm|project|remotion
python3 bench/resources.py --scene cards    # CPU time and peak memory; dense too
python3 bench/chart.py                      # the README's chart, from the last runs
python3 bench/docs.py                       # this page and its Chinese one
```

`run.py` and `resources.py` print tables like the ones above and keep the
details in `out/bench/<scene>/`; with `--only`, they keep the other
configurations' last rows. `docs.py` writes this page from those and from
the table in DEVELOPING.md, its words from `bench/docs/`.
