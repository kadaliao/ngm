#!/usr/bin/env python3
"""Render frames of a composition in a Remotion project (bench/remotion
unless --project says otherwise) with ngm and with Remotion, and report how
far apart they are.

    python3 bench/compare.py Features --frames 0 60
    python3 bench/compare.py Cards --frames 120
    python3 bench/compare.py Showcase --project bench/tailwind --frames 30 90
    python3 bench/compare.py Cards --exact     # ngm's --exact too

For each frame: the mean of the largest channel difference per pixel (out
of 255) and the share of pixels more than 16 apart. Text is anti-aliased
differently by the two renderers, so a few percent of pixels on text-heavy
frames always differ; what this catches is layout and styling that don't
match. The frames and a side-by-side image (Remotion on top) go to
out/compare/<composition>/.

Needs ffmpeg, a release build of ngm, and `npm install` in the project.
"""

import argparse
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
NGM = ROOT / "target" / "release" / "ngm"


def rgb(path: Path) -> tuple[int, int, bytes]:
    probe = subprocess.run(
        ["ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height", "-of", "csv=p=0", str(path)],
        check=True, capture_output=True, text=True,
    ).stdout.strip()
    w, h = (int(v) for v in probe.split(",")[:2])
    data = subprocess.run(
        ["ffmpeg", "-v", "error", "-i", str(path), "-f", "rawvideo", "-pix_fmt", "rgb24", "-"],
        check=True, capture_output=True,
    ).stdout
    return w, h, data


def compare(a: Path, b: Path, pair: Path) -> tuple[float, float]:
    w, h, x = rgb(a)
    w2, h2, y = rgb(b)
    if (w, h) != (w2, h2):
        sys.exit(f"{a} is {w}x{h} but {b} is {w2}x{h2}")
    total = 0
    over = 0
    for i in range(0, len(x), 3):
        d = max(abs(x[i] - y[i]), abs(x[i + 1] - y[i + 1]), abs(x[i + 2] - y[i + 2]))
        total += d
        over += d > 16
    n = w * h
    subprocess.run(
        ["ffmpeg", "-v", "error", "-y", "-i", str(b), "-i", str(a), "-filter_complex", f"vstack,scale={w // 2}:{h}", str(pair)],
        check=True,
    )
    return total / n, over / n * 100


def main() -> None:
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("composition")
    p.add_argument("--frames", type=int, nargs="+", default=[0])
    p.add_argument("--project", type=Path, default=ROOT / "bench" / "remotion")
    p.add_argument("--exact", action="store_true", help="also render with ngm's --exact, and report both")
    args = p.parse_args()
    project = args.project.resolve()
    out = ROOT / "out" / "compare" / args.composition
    out.mkdir(parents=True, exist_ok=True)
    entry = project / "src" / "index.ts"
    env = dict(os.environ)
    for frame in args.frames:
        theirs = out / f"remotion-{frame}.png"
        subprocess.run(
            ["npx", "remotion", "still", "src/index.ts", args.composition, str(theirs), f"--frame={frame}", "--gl=angle"],
            check=True, capture_output=True, cwd=project, env=env,
        )
        for mode in ["", "exact"] if args.exact else [""]:
            tag = f"-{mode}" if mode else ""
            ours = out / f"ngm{tag}-{frame}.png"
            flags = [f"--{mode}"] if mode else []
            subprocess.run([str(NGM), "still", str(entry), args.composition, "--frame", str(frame), "-o", str(ours), *flags], check=True, capture_output=True)
            mean, over = compare(ours, theirs, out / f"pair{tag}-{frame}.png")
            said = " --exact" if mode else ""
            print(f"{args.composition} frame {frame}{said}: mean difference {mean:.2f}/255, {over:.2f}% of pixels over 16")


if __name__ == "__main__":
    main()
