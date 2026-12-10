# Benchmark

**English** · [简体中文](benchmark.zh-CN.md)

How fast ngm renders, what it costs the machine, and how close its picture
is to Remotion's. Every number here was measured on one machine: {MACHINE}.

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

{SPEED}

{RESOURCES}

{QUALITY}

## Beyond speed

| | ngm | Remotion |
|---|---|---|
| What it installs | one 25 MB executable | `node_modules` of over 700 MB, 459 MB of it Chrome Headless Shell |
| One frame | {STILL} (`ngm still`, to PNG) | {REMOTION_STILL} (a one-frame render) |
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
frame: {TESTS} test compositions, each drawing one area (text, borders,
blend modes, 3D, canvas, video…) case by case, rendered by both and
compared pixel by pixel, to catch anything out of place, missing or the
wrong color. Matching Chromium
pixel for pixel isn't the aim: where a level of 255 costs speed, ngm takes
the speed. {PICTURE} The current number for each is in
[the table in DEVELOPING.md](DEVELOPING.md#checking-against-chromium), which
is updated with every change that moves one; [What's supported](support.md#tests)
says which test covers what.

{FIDELITY_SCENES}

## How it was measured

- Wall time of the whole command, from start to the finished MP4, median of
  {RUNS} runs, the configurations interleaved so that a busy moment falls on
  all of them alike.
- The machine was not idle: other work ran during the runs (load average up
  to {LOAD} at the end). That affects both renderers; runs of one
  configuration were within {SPREAD} of each other.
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
