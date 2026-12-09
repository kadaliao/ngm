#!/usr/bin/env python3
"""Run every comparison in the table in docs/DEVELOPING.md and say which
numbers moved.

    python3 bench/all.py               # all of them
    python3 bench/all.py Canvas Frames # those whose name starts so

The table is the list: a row added there is run here. A number more than
0.005 from the table's is marked; one higher is a regression until
explained (then the table is updated). Takes about ten minutes for all
of them; look at `uptime` first, a busy machine slows Remotion down but
doesn't change the numbers.
"""

import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ROW = re.compile(r"^\| (\w+) \| (bench/[\w-]+)[^|]* \| (\d+) \| ([\d.]+) \|$")


def rows():
    for line in (ROOT / "docs" / "DEVELOPING.md").read_text().splitlines():
        m = ROW.match(line)
        if m:
            yield m.group(1), m.group(2), m.group(3), float(m.group(4))


def main():
    wanted = sys.argv[1:]
    moved = 0
    for name, project, frame, before in rows():
        if wanted and not any(name.startswith(w) for w in wanted):
            continue
        out = subprocess.run(
            [sys.executable, str(ROOT / "bench" / "compare.py"), name, "--project", project, "--frames", frame],
            cwd=ROOT, capture_output=True, text=True,
        )
        found = re.search(r"mean difference ([\d.]+)/255", out.stdout)
        if not found:
            print(f"{name:14} {project:16} failed:\n{out.stdout[-800:]}{out.stderr[-800:]}")
            moved += 1
            continue
        now = float(found.group(1))
        mark = "" if abs(now - before) <= 0.005 else ("  HIGHER" if now > before else "  lower")
        moved += bool(mark)
        print(f"{name:14} {project:16} {before:5.2f} -> {now:5.2f}{mark}", flush=True)
    sys.exit(1 if moved else 0)


if __name__ == "__main__":
    main()
