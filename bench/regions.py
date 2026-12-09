#!/usr/bin/env python3
"""Compare named regions of two pictures: Remotion's and ngm's frame of a
probe, each case drawn in its own place.

    python3 bench/regions.py remotion.png ngm.png a=10,10,310,210 b=330,10,630,210

For each region (x0,y0,x1,y1, x1 and y1 not included): the mean channel
difference (/255), the share of pixels more than 16 apart, and where the
ink is (the centroid of what is darker than the background, taken as
white), which shows text or a shape a fraction of a pixel off.
"""

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from compare import rgb  # noqa: E402  # pyright: ignore[reportMissingImports]


def main():
    if len(sys.argv) < 4:
        sys.exit(__doc__)
    w, h, a = rgb(Path(sys.argv[1]))
    w2, h2, b = rgb(Path(sys.argv[2]))
    if (w, h) != (w2, h2):
        sys.exit(f"{sys.argv[1]} is {w}x{h} but {sys.argv[2]} is {w2}x{h2}")
    for spec in sys.argv[3:]:
        name, box = spec.split("=")
        x0, y0, x1, y1 = map(int, box.split(","))
        total = over = n = 0
        ink = [[0.0, 0.0, 0.0], [0.0, 0.0, 0.0]]
        for y in range(y0, y1):
            for x in range(x0, x1):
                i = (y * w + x) * 3
                d = sum(abs(a[i + k] - b[i + k]) for k in range(3)) / 3
                total += d
                over += d > 16
                n += 1
                for side, px in enumerate((a, b)):
                    k = 1 - px[i] / 255
                    if k > 0.02:
                        ink[side][0] += k
                        ink[side][1] += k * (x + 0.5)
                        ink[side][2] += k * (y + 0.5)
        at = [(s[1] / s[0], s[2] / s[0]) if s[0] else (0.0, 0.0) for s in ink]
        print(
            f"{name:10} mean {total / n:5.2f}  >16 {over / n * 100:5.1f}%  "
            f"ink remotion ({at[0][0]:7.2f},{at[0][1]:7.2f}) ngm ({at[1][0]:7.2f},{at[1][1]:7.2f}) "
            f"d=({at[1][0] - at[0][0]:+.2f},{at[1][1] - at[0][1]:+.2f})"
        )


if __name__ == "__main__":
    main()
