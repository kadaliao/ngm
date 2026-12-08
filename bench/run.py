#!/usr/bin/env python3
"""Times bench/cards.ts in ngm and bench/remotion (the same scene in Remotion).

    python3 bench/run.py [--runs 3] [--only ngm|remotion]

Run from the repository root after `cargo build --release` and
`npm install` in bench/remotion. Each configuration runs `--runs` times,
interleaved, and the median wall time counts; the first Remotion run also
pays for bundling, so a warm-up run comes first and isn't counted.

Quality: every output is compared with a near-lossless render (CRF 1) from
the same renderer, as PSNR over all frames: the two renderers anti-alias
text differently, so their pixels can't be compared with each other.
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

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(ROOT, "out", "bench")
NGM = os.path.join(ROOT, "target", "release", "ngm")
REMOTION = os.path.join(ROOT, "bench", "remotion")

CONFIGS = {
    "ngm": [
        ("ngm, hybrid (hardware + x264)", ["--encoder", "hybrid"]),
        ("ngm, x264 veryfast CRF 18", ["--encoder", "x264"]),
        ("ngm, hardware only", ["--encoder", "hardware"]),
    ],
    "remotion": [
        ("Remotion, defaults (x264 medium CRF 18)", []),
        ("Remotion, x264 veryfast CRF 18", ["--x264-preset=veryfast"]),
    ],
}


def ngm(args, out):
    return [NGM, "render", "bench/cards.ts", "-o", out, *args]


def remotion(args, out):
    return ["npx", "remotion", "render", "src/index.ts", "Cards", out, "--log=error", *args]


def run(kind, args, out):
    cmd, cwd = (ngm(args, out), ROOT) if kind == "ngm" else (remotion(args, out), REMOTION)
    t0 = time.perf_counter()
    subprocess.run(cmd, cwd=cwd, check=True, stdout=subprocess.DEVNULL)
    return time.perf_counter() - t0


def psnr(path, reference):
    r = subprocess.run(["ffmpeg", "-i", path, "-i", reference, "-lavfi", "[0][1]psnr", "-f", "null", "-"], capture_output=True, text=True)
    m = re.search(r"average:([0-9.]+|inf)", r.stderr)
    return float(m.group(1)) if m else float("nan")


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--runs", type=int, default=3)
    p.add_argument("--only", choices=CONFIGS)
    a = p.parse_args()
    os.makedirs(OUT, exist_ok=True)
    kinds = [a.only] if a.only else list(CONFIGS)

    refs = {}
    for kind in kinds:
        refs[kind] = os.path.join(OUT, f"{kind}-reference.mp4")
        args = ["--encoder", "x264", "--crf", "1"] if kind == "ngm" else ["--crf=1"]
        print(f"reference for {kind} …", file=sys.stderr)
        run(kind, args, refs[kind])

    jobs = [(kind, i, label, args) for kind in kinds for i, (label, args) in enumerate(CONFIGS[kind])]
    times = {j[:2]: [] for j in jobs}
    for r in range(a.runs):
        for kind, i, label, args in jobs:
            out = os.path.join(OUT, f"{kind}-{i}.mp4")
            times[(kind, i)].append(run(kind, args, out))
            print(f"run {r + 1}: {label}: {times[(kind, i)][-1]:.2f} s", file=sys.stderr)

    load = os.getloadavg()[0]
    chip = subprocess.run(["sysctl", "-n", "machdep.cpu.brand_string"], capture_output=True, text=True).stdout.strip()
    print(f"\n{chip}, macOS {platform.mac_ver()[0]}, 600 frames of 1920x1080 at 30 fps, median of {a.runs} (load {load:.1f} at the end)\n")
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
    with open(os.path.join(OUT, "results.json"), "w") as f:
        json.dump({"chip": chip, "load": load, "results": results}, f, indent=2)


if __name__ == "__main__":
    main()
