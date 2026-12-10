#!/usr/bin/env python3
"""Writes docs/benchmark.md and docs/benchmark.zh-CN.md from the last runs.

    python3 bench/docs.py

Run after bench/run.py and bench/resources.py on both scenes (their
out/bench/<scene>/results.json and resources.json), and after
bench/all.py has brought the table in docs/DEVELOPING.md up to date: the
pages' numbers come from those, their words from bench/docs/ (one
template a language; change the two together). Every measured number is
filled in here; the templates keep only what a run doesn't change (what
each installs).
"""
import json
import os
import re
import statistics

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
HERE = os.path.join(ROOT, "bench")


def load(scene, name):
    path = os.path.join(ROOT, "out", "bench", scene, name)
    if not os.path.exists(path):
        raise SystemExit(f"no {os.path.relpath(path, ROOT)}: run bench/run.py and bench/resources.py with --scene {scene} first")
    with open(path) as f:
        return json.load(f)


res = {s: load(s, "results.json") for s in ("cards", "dense")}
rows = {s: {r["label"]: r for r in res[s]["results"]} for s in res}
resources = {s: {r["label"]: (r["mb"], r["cpu"]) for r in load(s, "resources.json")["results"]} for s in res}

# The comparisons: the table in DEVELOPING.md, ngm's default and --exact.
TABLE = re.compile(r"^\| (\w+) \| (bench/[\w-]+)[^|]* \| (\d+) \| ([\d.]+) \| ([\d.]+) \|$", re.M)
with open(os.path.join(ROOT, "docs", "DEVELOPING.md")) as f:
    table = [(m.group(1), m.group(2), float(m.group(4)), float(m.group(5))) for m in TABLE.finditer(f.read())]
scene_diff = {name: (d, e) for name, project, d, e in table if project == "bench/remotion" and name in ("Cards", "Dense")}
remotion_version = json.load(open(os.path.join(ROOT, "bench", "remotion", "node_modules", "remotion", "package.json")))["version"]

P = "ngm, the Remotion project, "
L = {
    "px": P + "x264 veryfast CRF 18", "ph": P + "hybrid (x264 + VideoToolbox 8 Mbit/s)", "pv": P + "VideoToolbox 8 Mbit/s",
    "pe": P + "--exact, VideoToolbox 8 Mbit/s",
    "dx": "ngm, x264 veryfast CRF 18", "dh": "ngm, hybrid (x264 + VideoToolbox 8 Mbit/s)", "dv": "ngm, VideoToolbox 8 Mbit/s",
    "tx": "Remotion, tuned, x264 veryfast CRF 18", "tv": "Remotion, tuned, VideoToolbox 8 Mbit/s",
    "rd": "Remotion, defaults (x264 medium CRF 18, 4 tabs, JPEG frames)",
}
t = {s: {k: rows[s][v]["seconds"] for k, v in L.items()} for s in rows}
mb = {s: {k: rows[s][v]["mb"] for k, v in L.items()} for s in rows}
q = {s: {k: rows[s][v]["psnr"] for k, v in L.items()} for s in rows}
spread = max((max(r["runs"]) - min(r["runs"])) / statistics.median(r["runs"]) for s in rows for r in rows[s].values())
load = max(res[s]["load"] for s in res)
startup = res["cards"]["remotion_startup"] or res["dense"]["remotion_startup"]
ratio = lambda a, b: b / a

def f1(x): return f"{x:.1f}"

# ---------------------------------------------------------------- tables
def speed(lang):
    en = lang == "en"
    def r(k, s): return f1(t[s][k]) + (" s" if en else " 秒")
    def b(k, s): return f"**{r(k, s)}**"
    if en:
        head = "## Speed\n\nWall time for 20 s of 1080p (600 frames), median of {n} runs:\n\n| | encoder | cards | dense |\n|---|---|---:|---:|\n".format(n=RUNS)
        names = ["**ngm, the Remotion project**", "", "", "ngm, its drawing API", "", "", "Remotion, tuned", "", "Remotion, defaults"]
        encs = ["x264 veryfast, CRF 18", "VideoToolbox, 8 Mbit/s", "hybrid (both at once)"] * 2 + ["x264 veryfast, CRF 18", "VideoToolbox, 8 Mbit/s", "x264 medium, CRF 18"]
    else:
        head = "## 速度\n\n渲染 20 秒 1080p（600 帧）的实际耗时，{n} 次取中位数：\n\n| | 编码器 | cards | dense |\n|---|---|---:|---:|\n".format(n=RUNS)
        names = ["**ngm，渲染 Remotion 项目**", "", "", "ngm，用绘图 API", "", "", "Remotion（调优）", "", "Remotion（默认）"]
        encs = ["x264 veryfast，CRF 18", "VideoToolbox，8 Mbit/s", "hybrid（两者同时）"] * 2 + ["x264 veryfast，CRF 18", "VideoToolbox，8 Mbit/s", "x264 medium，CRF 18"]
    keys = ["px", "pv", "ph", "dx", "dv", "dh", "tx", "tv", "rd"]
    body = ""
    for i, k in enumerate(keys):
        c, d = (b(k, "cards"), b(k, "dense")) if i < 3 else (r(k, "cards"), r(k, "dense"))
        body += f"| {names[i]} | {encs[i]} | {c} | {d} |\n"
    px = {s: ratio(t[s]["px"], t[s]["tx"]) for s in t}
    pv = {s: ratio(t[s]["pv"], t[s]["tv"]) for s in t}
    pd = {s: ratio(t[s]["px"], t[s]["rd"]) for s in t}
    dx = {s: ratio(t[s]["dx"], t[s]["tx"]) for s in t}
    if en:
        text = f"""
Rendering the same Remotion project with the same encoder, ngm is
{f1(px['cards'])}× and {f1(px['dense'])}× as fast as tuned Remotion with x264 (cards, dense), and
{f1(pv['cards'])}× and {f1(pv['dense'])}× with VideoToolbox. Against Remotion's defaults it is
{f1(pd['cards'])}× and {f1(pd['dense'])}× as fast. Scenes written with ngm's drawing API render
{f1(dx['cards'])}× and {f1(dx['dense'])}× as fast as tuned Remotion.

Part of every Remotion time is a fixed cost: starting it (the browser and its
tabs) took {f1(startup)} s, measured by rendering a single frame; ngm's still of a
frame took {STILL:.1f} s, start to finish. On long videos, expect the ratios to
move toward the frames-per-second ones.

These are ngm's defaults. With `--exact`, which draws color filters and
gradients exactly as Chromium does (each a level or so of 255 apart
otherwise; see [The picture](#the-picture)), the Remotion project took
{f1(t['cards']['pe'])} s and {f1(t['dense']['pe'])} s with VideoToolbox, against {f1(t['cards']['pv'])} s and {f1(t['dense']['pv'])} s: both
scenes put a color filter over the whole frame, which is where it costs most.
"""
    else:
        text = f"""
用同一个编码器渲染同一个 Remotion 项目，用 x264 时 ngm 的速度是调优后 Remotion 的 {f1(px['cards'])} 倍和 {f1(px['dense'])} 倍（cards、dense），用 VideoToolbox 时是 {f1(pv['cards'])} 倍和 {f1(pv['dense'])} 倍。和 Remotion 的默认设置比，是 {f1(pd['cards'])} 倍和 {f1(pd['dense'])} 倍。用 ngm 绘图 API 写的场景，速度是调优后 Remotion 的 {f1(dx['cards'])} 倍和 {f1(dx['dense'])} 倍。

Remotion 的每个耗时里都有一笔固定开销：启动（打开浏览器和标签页）要 {f1(startup)} 秒，这是渲染单独一帧测得的；ngm 存一帧静帧从头到尾只要 {STILL:.1f} 秒。视频越长，倍数越接近按每秒帧数算的倍数。

以上是 ngm 的默认设置。加上 `--exact` 时，颜色滤镜和渐变完全照 Chromium 的画法画（不加时这些地方差一个色阶左右，满分 255，见[画面](#画面)），用 VideoToolbox 渲染 Remotion 项目要 {f1(t['cards']['pe'])} 秒和 {f1(t['dense']['pe'])} 秒，默认是 {f1(t['cards']['pv'])} 秒和 {f1(t['dense']['pv'])} 秒。两个场景都在整帧上加了颜色滤镜，这正是精确模式最费时间的地方。
"""
    return head + body + text

def resources_section(lang):
    en = lang == "en"
    R = {s: {k: resources[s].get(L[k]) for k in L} for s in resources}
    def cell(s, k, i):
        v = R[s][k]
        if v is None: return "–"
        return (f"{v[0]/1000:.1f} GB" if i == 0 else f"{v[1]:.1f} s") if en else (f"{v[0]/1000:.1f} GB" if i == 0 else f"{v[1]:.1f} 秒")
    if en:
        head = "## CPU and memory\n\nMeasured with [`bench/resources.py`](../bench/resources.py) on the dense scene, one run each:\n\n| | encoder | CPU time | peak memory |\n|---|---|---:|---:|\n"
        names = {"px": "**ngm, the Remotion project**", "pv": "", "dx": "ngm, its drawing API", "dv": "", "tx": "Remotion, tuned", "tv": "", "rd": "Remotion, defaults"}
        encs = {"px": "x264", "pv": "VideoToolbox", "dx": "x264", "dv": "VideoToolbox", "tx": "x264", "tv": "VideoToolbox", "rd": "x264"}
    else:
        head = "## CPU 和内存\n\n用 [`bench/resources.py`](../bench/resources.py) 在 dense 场景上测，每种配置跑一次：\n\n| | 编码器 | CPU 时间 | 内存峰值 |\n|---|---|---:|---:|\n"
        names = {"px": "**ngm，渲染 Remotion 项目**", "pv": "", "dx": "ngm，用绘图 API", "dv": "", "tx": "Remotion（调优）", "tv": "", "rd": "Remotion（默认）"}
        encs = {"px": "x264", "pv": "VideoToolbox", "dx": "x264", "dv": "VideoToolbox", "tx": "x264", "tv": "VideoToolbox", "rd": "x264"}
    body = ""
    for k in ["px", "pv", "dx", "dv", "tx", "tv", "rd"]:
        body += f"| {names[k]} | {encs[k]} | {cell('dense', k, 1)} | {cell('dense', k, 0)} |\n"
    c = R["cards"]
    if en:
        text = f"""
On cards, the Remotion project: CPU time {c['px'][1]:.1f} s and {c['pv'][1]:.1f} s against
{c['tx'][1]:.1f} s and {c['tv'][1]:.1f} s for tuned Remotion; peak memory {c['px'][0]/1000:.1f} GB and {c['pv'][0]/1000:.1f} GB against
{c['tx'][0]/1000:.1f} GB and {c['tv'][0]/1000:.1f} GB.

- **CPU.** Drawing, effects and color conversion run on the GPU, and frames
  go to the encoder without copies; with the hardware encoder, what is left
  for the CPU is mostly React and the page's layout. On the heavy scene that
  keeps about two of the eight cores busy, so you can keep working while it
  renders, or render several videos at once.
- **Memory** is peak `phys_footprint`, which on Apple silicon includes GPU
  memory. Most of ngm's is the GPU's (520 of 625 MB, midway through a
  cards render): each of its three drawing threads has its frame, the
  textures its effect layers are drawn and blurred in, and Vello's
  working buffers, which start at about 22 MB and grow only for a frame
  that needs more.
"""
    else:
        text = f"""
cards 场景上渲染 Remotion 项目：ngm 的 CPU 时间是 {c['px'][1]:.1f} 秒和 {c['pv'][1]:.1f} 秒（x264、VideoToolbox），调优后的 Remotion 是 {c['tx'][1]:.1f} 秒和 {c['tv'][1]:.1f} 秒；内存峰值 {c['px'][0]/1000:.1f} GB 和 {c['pv'][0]/1000:.1f} GB，Remotion 是 {c['tx'][0]/1000:.1f} GB 和 {c['tv'][0]/1000:.1f} GB。

- **CPU。** 绘制、特效和颜色转换都在 GPU 上做，帧不经拷贝直接交给编码器；用硬件编码器时，留给 CPU 的主要是 React 和页面排版。在重场景上大约只占八个核心里的两个，渲染的同时可以照常干别的，也可以同时渲染好几个视频。
- **内存**是 `phys_footprint` 的峰值，在 Apple 芯片上包含 GPU 内存。ngm 的内存大部分是 GPU 的（渲染 cards 到一半时，625 MB 里有 520 MB）。三个画帧线程各有一份：帧本身、绘制和模糊特效图层用的纹理，以及 Vello 的工作缓冲区。缓冲区起步约 22 MB，只有某一帧需要更多时才会变大。
"""
    return head + body + text

def quality(lang):
    en = lang == "en"
    if en:
        head = "## Size and quality\n\nFile size and PSNR (against a near-lossless render from the same renderer, see [How it was measured](#how-it-was-measured)):\n\n| | encoder | cards | dense |\n|---|---|---:|---:|\n"
        names = ["ngm, the Remotion project", "", "", "ngm, its drawing API", "", "", "Remotion, tuned", "", "Remotion, defaults"]
        encs = ["x264 veryfast, CRF 18", "VideoToolbox, 8 Mbit/s", "hybrid"] * 2 + ["x264 veryfast, CRF 18", "VideoToolbox, 8 Mbit/s", "x264 medium, CRF 18"]
    else:
        head = "## 文件大小和画质\n\n文件大小和 PSNR（和同一渲染器的近无损渲染比，见[测法](#测法)）：\n\n| | 编码器 | cards | dense |\n|---|---|---:|---:|\n"
        names = ["ngm，渲染 Remotion 项目", "", "", "ngm，用绘图 API", "", "", "Remotion（调优）", "", "Remotion（默认）"]
        encs = ["x264 veryfast，CRF 18", "VideoToolbox，8 Mbit/s", "hybrid"] * 2 + ["x264 veryfast，CRF 18", "VideoToolbox，8 Mbit/s", "x264 medium，CRF 18"]
    keys = ["px", "pv", "ph", "dx", "dv", "dh", "tx", "tv", "rd"]
    body = ""
    for i, k in enumerate(keys):
        body += f"| {names[i]} | {encs[i]} | {mb['cards'][k]:.1f} MB, {q['cards'][k]:.1f} dB | {mb['dense'][k]:.1f} MB, {q['dense'][k]:.1f} dB |\n"
    return head + body

RUNS = len(next(iter(rows["cards"].values()))["runs"])
# Both one-frame times on the light scene, where Remotion's was measured.
STILL = res["cards"]["ngm_still"]
up = lambda v: f"{-(-v * 10 // 1) / 10:g}"  # rounded up to a tenth
within = {"en": up(max(d for *_, d, _ in table)), "exact": up(max(e for *_, e in table))}
most = sum(d <= 0.3 for *_, d, _ in table) > len(table) / 2
(cd, ce), (dd, de) = scene_diff["Cards"], scene_diff["Dense"]
fid = {
    "en": f"The two speed scenes themselves: ngm's render of the Cards project is within {cd:.2f}/255 of Remotion's on average, Dense within {dd:.2f}/255; with `--exact`, {ce:.2f} and {de:.2f}.",
    "zh": f"两个测速场景本身：ngm 渲染 Cards 项目和 Remotion 的平均差是 {cd:.2f}/255，Dense 是 {dd:.2f}/255；用 `--exact` 时是 {ce:.2f} 和 {de:.2f}。",
}
most_en = ", most within 0.3" if most else ""
most_zh = "，多数在 0.3 以内" if most else ""
picture = {
    "en": f"All {len(table)} are within {within['en']}/255 on average ({within['exact']} with `--exact`){most_en}.",
    "zh": f"所有 {len(table)} 个合成的平均差都在 {within['en']}/255 以内（用 `--exact` 时在 {within['exact']} 以内）{most_zh}。",
}
when = res["cards"]["date"]
year, month = when[:4], int(when[5:7])
MONTHS = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"]
m = res["cards"]
machine = {
    "en": f"{m['chip']} ({m['cores']} cores), macOS {m['macos']}, Remotion {remotion_version}, {MONTHS[month - 1]} {year}",
    "zh": f"{m['chip']}（{m['cores']} 核），macOS {m['macos']}，Remotion {remotion_version}，{year} 年 {month} 月",
}
for lang, name in (("en", "benchmark.md"), ("zh", "benchmark.zh-CN.md")):
    s = open(os.path.join(HERE, "docs", name)).read()
    sec = "秒" if lang == "zh" else "s"
    rep = {
        "{SPEED}": speed(lang).strip(), "{RESOURCES}": resources_section(lang).strip(), "{QUALITY}": quality(lang).strip(),
        "{MACHINE}": machine[lang], "{PICTURE}": picture[lang], "{TESTS}": str(len(table)),
        "{STILL}": f"{STILL:.1f} {sec}", "{REMOTION_STILL}": (f"about {startup:.1f} s" if lang == "en" else f"约 {startup:.1f} 秒"),
        "{FIDELITY_SCENES}": fid[lang], "{RUNS}": str(RUNS), "{LOAD}": f"{load:.0f}",
        "{SPREAD}": f"{int(-(-spread * 100 // 5) * 5)}%",
    }
    for a, b in rep.items():
        assert a in s, (lang, a)
        s = s.replace(a, b)
    left = re.findall(r"\{[A-Z_]+\}", s)
    assert not left, (name, left)
    with open(os.path.join(ROOT, "docs", name), "w") as f:
        f.write(s)
    print("wrote", f"docs/{name}")
