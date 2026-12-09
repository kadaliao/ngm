#!/usr/bin/env python3
"""Times a scene in ngm and in Remotion (bench/remotion draws the same scenes).

    python3 bench/run.py [--scene cards|dense] [--runs 5] [--only ngm|project|remotion]

With --only, the other configurations' rows of the last results.json are
kept (the chart and bench/docs.py read all of them).

Scenes: `cards` is light: three shadowed cards and a glowing title.
`dense` is heavy on effects: a strong full-frame blur, 24 shadowed cards,
150 particles. Each is written twice: with ngm's drawing API
(bench/cards.ts, bench/dense.ts; `ngm`) and as React and CSS in the
Remotion project bench/remotion, which both ngm (`project`) and Remotion
(`remotion`) render.

Run from the repository root after `cargo build --release` and
`npm install` in bench/remotion. Each configuration runs `--runs` times,
interleaved, and the median wall time of the whole command counts. The
references render first and double as a warm-up (Remotion caches its
bundle).

Remotion runs with its defaults, and tuned: the settings that were fastest
on the test machine (8 tabs, `--gl=angle` so Chromium draws on the GPU),
with PNG frames so nothing is lost before encoding, as in ngm (JPEG frames
were no faster). The hardware encoder runs at the same bitrate in both.

Quality: every output is compared with a near-lossless render (CRF 1, PNG
frames for Remotion) from the same renderer, as PSNR over all frames: the
two renderers anti-alias text differently, so their pixels can't be
compared with each other.
"""

import argparse
import json
import os
import platform
import re
import statistics
import subprocess
import sys
import time

# --scene is read before the rest, since the paths below depend on it.
if "--scene" in sys.argv:
    os.environ["NGM_BENCH_SCENE"] = sys.argv[sys.argv.index("--scene") + 1]

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SCENES = {"cards": ("bench/cards.ts", "Cards"), "dense": ("bench/dense.ts", "Dense")}
SCENE = os.environ.get("NGM_BENCH_SCENE", "cards")
OUT = os.path.join(ROOT, "out", "bench", SCENE)
NGM = os.path.join(ROOT, "target", "release", "ngm")
REMOTION = os.path.join(ROOT, "bench", "remotion")

TUNED = ["--concurrency=8", "--gl=angle", "--image-format=png"]
HW_MBPS = 8

CONFIGS = {
    "ngm": [
        ("ngm, x264 veryfast CRF 18", ["--encoder", "x264"]),
        (f"ngm, hybrid (x264 + VideoToolbox {HW_MBPS} Mbit/s)", ["--encoder", "hybrid", "--bitrate", str(HW_MBPS)]),
        (f"ngm, VideoToolbox {HW_MBPS} Mbit/s", ["--encoder", "hardware", "--bitrate", str(HW_MBPS)]),
    ],
    "project": [
        ("ngm, the Remotion project, x264 veryfast CRF 18", ["--encoder", "x264"]),
        (f"ngm, the Remotion project, hybrid (x264 + VideoToolbox {HW_MBPS} Mbit/s)", ["--encoder", "hybrid", "--bitrate", str(HW_MBPS)]),
        (f"ngm, the Remotion project, VideoToolbox {HW_MBPS} Mbit/s", ["--encoder", "hardware", "--bitrate", str(HW_MBPS)]),
        (f"ngm, the Remotion project, --exact, VideoToolbox {HW_MBPS} Mbit/s", ["--encoder", "hardware", "--bitrate", str(HW_MBPS), "--exact"]),
    ],
    "remotion": [
        ("Remotion, defaults (x264 medium CRF 18, 4 tabs, JPEG frames)", []),
        ("Remotion, tuned, x264 veryfast CRF 18", [*TUNED, "--x264-preset=veryfast"]),
        (f"Remotion, tuned, VideoToolbox {HW_MBPS} Mbit/s", [*TUNED, "--hardware-acceleration=required", f"--video-bitrate={HW_MBPS}M"]),
    ],
}
REFERENCE = {
    "ngm": ["--encoder", "x264", "--crf", "1"],
    "project": ["--encoder", "x264", "--crf", "1"],
    "remotion": [*TUNED, "--crf=1"],
}


def ngm(args, out):
    return [NGM, "render", SCENES[SCENE][0], "-o", out, *args]


def remotion(args, out):
    return ["npx", "remotion", "render", "src/index.ts", SCENES[SCENE][1], out, "--log=error", *args]


def project(args, out):
    return [NGM, "render", "src/index.ts", SCENES[SCENE][1], "-o", out, *args]


def command(kind, args, out):
    """The command line for a configuration, and where it runs."""
    if kind == "ngm":
        return ngm(args, out), ROOT
    if kind == "project":
        return project(args, out), REMOTION
    return remotion(args, out), REMOTION


def run(kind, args, out):
    cmd, cwd = command(kind, args, out)
    t0 = time.perf_counter()
    subprocess.run(cmd, cwd=cwd, check=True, stdout=subprocess.DEVNULL)
    return time.perf_counter() - t0


def still():
    """ngm's one frame of the Remotion project to PNG (`ngm still`), whole
    command: the counterpart of Remotion's one-frame render."""
    cmd = [NGM, "still", "src/index.ts", SCENES[SCENE][1], "-o", os.path.join(OUT, "still.png")]
    t0 = time.perf_counter()
    subprocess.run(cmd, cwd=REMOTION, check=True, stdout=subprocess.DEVNULL)
    return time.perf_counter() - t0


def merged(path, kinds, rows, keep):
    """`rows` (by label) over the last ones in `path` for the configurations
    not run, in CONFIGS order, and the last values of `keep` where now None."""
    if not os.path.exists(path) or set(kinds) == set(CONFIGS):
        return rows, keep
    with open(path) as f:
        last = json.load(f)
    mine = {r["label"]: r for r in rows}
    kept = {r["label"]: r for r in last["results"]}
    order = [label for kind in CONFIGS for label, _ in CONFIGS[kind]]
    rows = [mine.get(label) or kept[label] for label in order if label in mine or label in kept]
    return rows, {k: v if v is not None else last.get(k) for k, v in keep.items()}


def machine():
    chip = subprocess.run(["sysctl", "-n", "machdep.cpu.brand_string"], capture_output=True, text=True).stdout.strip()
    return {"chip": chip, "cores": os.cpu_count(), "macos": platform.mac_ver()[0], "date": time.strftime("%Y-%m-%d")}


def psnr(path, reference):
    r = subprocess.run(["ffmpeg", "-i", path, "-i", reference, "-lavfi", "[0][1]psnr", "-f", "null", "-"], capture_output=True, text=True)
    m = re.search(r"average:([0-9.]+|inf)", r.stderr)
    return float(m.group(1)) if m else float("nan")


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--runs", type=int, default=5)
    p.add_argument("--only", choices=CONFIGS)
    p.add_argument("--scene", choices=SCENES, default="cards")
    a = p.parse_args()
    os.makedirs(OUT, exist_ok=True)
    kinds = [a.only] if a.only else list(CONFIGS)

    refs = {}
    for kind in kinds:
        refs[kind] = os.path.join(OUT, f"{kind}-reference.mp4")
        print(f"reference for {kind} …", file=sys.stderr)
        run(kind, REFERENCE[kind], refs[kind])

    jobs = [(kind, i, label, args) for kind in kinds for i, (label, args) in enumerate(CONFIGS[kind])]
    times = {j[:2]: [] for j in jobs}
    for r in range(a.runs):
        for kind, i, label, args in jobs:
            out = os.path.join(OUT, f"{kind}-{i}.mp4")
            times[(kind, i)].append(run(kind, args, out))
            print(f"run {r + 1}: {label}: {times[(kind, i)][-1]:.2f} s", file=sys.stderr)

    load = os.getloadavg()[0]
    m = machine()
    startup = ngm_still = None
    if "remotion" in kinds:
        # Remotion's fixed cost: one frame, tuned.
        startup = statistics.median(run("remotion", [*TUNED, "--frames=0-0"], os.path.join(OUT, "one.mp4")) for _ in range(3))
        print(f"\nRemotion, one frame (startup): {startup:.2f} s")
    if "project" in kinds:
        ngm_still = statistics.median(still() for _ in range(3))
        print(f"\nngm still, one frame: {ngm_still:.2f} s")
    print(f"\n{SCENE}: {m['chip']}, macOS {m['macos']}, 600 frames of 1920x1080 at 30 fps, median of {a.runs} (load {load:.1f} at the end)\n")
    print("| | time | fps | size | PSNR vs. CRF 1 |")
    print("|---|---:|---:|---:|---:|")
    results = []
    for kind, i, label, _ in jobs:
        out = os.path.join(OUT, f"{kind}-{i}.mp4")
        t = statistics.median(times[(kind, i)])
        q = psnr(out, refs[kind])
        size = os.path.getsize(out) / 1e6
        results.append({"label": label, "seconds": t, "runs": times[(kind, i)], "mb": size, "psnr": q})
        print(f"| {label} | {t:.1f} s | {600 / t:.0f} | {size:.1f} MB | {q:.1f} dB |")
    path = os.path.join(OUT, "results.json")
    results, kept = merged(path, kinds, results, {"remotion_startup": startup, "ngm_still": ngm_still})
    with open(path, "w") as f:
        json.dump({"scene": SCENE, **m, "load": load, **kept, "results": results}, f, indent=2)


if __name__ == "__main__":
    main()
