#!/usr/bin/env python3
"""Memory and CPU of each benchmark configuration (see run.py).

    python3 bench/resources.py [--scene cards|dense] [--only ngm|remotion]

Runs each configuration once and samples its whole process tree (for
Remotion: Node, Chromium and its helpers, ffmpeg) about every 100 ms. Peak
memory is the largest total `phys_footprint` seen at once (from
`footprint`; unlike the resident size it includes GPU memory, which on
Apple silicon is the same memory). CPU time is the sum, over every process
seen, of the most CPU time it had used (from `ps`). A process that lives
less than a sample apart can be missed, so both are lower bounds.
"""

import argparse
import os
import subprocess
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from run import CONFIGS, OUT, REMOTION, ROOT, SCENE, SCENES, ngm, remotion  # noqa: E402


def seconds(t):
    # ps time: [[dd-]hh:]mm:ss.cc
    days, _, t = t.rpartition("-")
    parts = [float(p) for p in t.split(":")]
    s = 0.0
    for p in parts:
        s = s * 60 + p
    return s + (float(days) * 86400 if days else 0)


def tree(root):
    out = subprocess.run(["ps", "-A", "-o", "pid=,ppid=,rss=,time="], capture_output=True, text=True).stdout
    rows = {}
    for line in out.splitlines():
        pid, ppid, rss, cpu = line.split()
        rows[int(pid)] = (int(ppid), int(rss), seconds(cpu))
    keep = {root}
    changed = True
    while changed:
        changed = False
        for pid, (ppid, _, _) in rows.items():
            if ppid in keep and pid not in keep:
                keep.add(pid)
                changed = True
    return {pid: rows[pid] for pid in keep if pid in rows}


def footprint(pids):
    out = subprocess.run(["footprint", "--noCategories", "-f", "bytes", *map(str, pids)], capture_output=True, text=True).stdout
    for line in out.splitlines():
        if line.startswith("Summary Footprint:"):
            return int(line.split()[2])
    # One process: no summary line.
    for line in out.splitlines():
        if "phys_footprint:" in line:
            return int(line.split()[1])
    return 0


def measure(cmd, cwd):
    t0 = time.perf_counter()
    p = subprocess.Popen(cmd, cwd=cwd, stdout=subprocess.DEVNULL)
    peak, cpu = 0, {}
    while p.poll() is None:
        procs = tree(p.pid)
        peak = max(peak, footprint(procs))
        for pid, (_, _, c) in procs.items():
            cpu[pid] = max(cpu.get(pid, 0.0), c)
        time.sleep(0.03)
    if p.returncode:
        raise SystemExit(f"{cmd[0]} failed")
    return time.perf_counter() - t0, peak / 1e6, sum(cpu.values())


def main():
    a = argparse.ArgumentParser()
    a.add_argument("--only", choices=CONFIGS)
    a.add_argument("--scene", choices=SCENES, default="cards")
    args = a.parse_args()
    kinds = [args.only] if args.only else list(CONFIGS)
    print(f"{SCENE}:")
    os.makedirs(OUT, exist_ok=True)
    print("| | time | peak memory | CPU time |")
    print("|---|---:|---:|---:|")
    for kind in kinds:
        for i, (label, args) in enumerate(CONFIGS[kind]):
            out = os.path.join(OUT, f"res-{kind}-{i}.mp4")
            cmd, cwd = (ngm(args, out), ROOT) if kind == "ngm" else (remotion(args, out), REMOTION)
            t, mb, cpu = measure(cmd, cwd)
            print(f"| {label} | {t:.1f} s | {mb:.0f} MB | {cpu:.1f} s |", flush=True)


if __name__ == "__main__":
    main()
