#!/usr/bin/env python3
"""Run every comparison in the table in docs/DEVELOPING.md and say which
numbers moved.

    python3 bench/all.py               # all of them
    python3 bench/all.py Canvas Frames # those whose name starts so

The table is the list: a row added there is run here, with ngm as it
renders by default and with --exact. A number more than 0.005 from the
table's is marked; one higher is a regression until explained (then the
table is updated). Takes about ten minutes for all
of them; look at `uptime` first, a busy machine slows Remotion down but
doesn't change the numbers.
"""

import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ROW = re.compile(r"^\| (\w+) \| (bench/[\w-]+)[^|]* \| (\d+) \| ([\d.]+) \| ([\d.]+) \|$")


def rows():
    for line in (ROOT / "docs" / "DEVELOPING.md").read_text().splitlines():
        m = ROW.match(line)
        if m:
            yield m.group(1), m.group(2), m.group(3), float(m.group(4)), float(m.group(5))


def main():
    wanted = sys.argv[1:]
    moved = 0
    for name, project, frame, before, before_exact in rows():
        if wanted and not any(name.startswith(w) for w in wanted):
            continue
        out = subprocess.run(
            [sys.executable, str(ROOT / "bench" / "compare.py"), name, "--project", project, "--frames", frame, "--exact"],
            cwd=ROOT, capture_output=True, text=True,
        )
        found = re.findall(r"frame \d+( --exact)?: mean difference ([\d.]+)/255", out.stdout)
        if len(found) != 2:
            print(f"{name:14} {project:16} failed:\n{out.stdout[-800:]}{out.stderr[-800:]}")
            moved += 1
            continue
        said = []
        for (_, now), was in zip(found, [before, before_exact]):
            now = float(now)
            mark = "" if abs(now - was) <= 0.005 else ("  HIGHER" if now > was else "  lower")
            moved += bool(mark)
            said.append(f"{was:5.2f} -> {now:5.2f}{mark:8}")
        print(f"{name:14} {project:16} {'   exact '.join(said)}", flush=True)
    sys.exit(1 if moved else 0)


if __name__ == "__main__":
    main()
