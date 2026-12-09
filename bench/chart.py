#!/usr/bin/env python3
"""Draws the README's speed chart from the last `bench/run.py` of each scene.

    python3 bench/run.py --scene cards && python3 bench/run.py --scene dense
    python3 bench/chart.py

Reads out/bench/{cards,dense}/results.json and writes docs/images/speed.svg,
speed-dark.svg and their .zh-CN versions (light and dark, for GitHub's
<picture>). Every bar is x264 at CRF 18, the same encoder for all; the
README's tables and docs/benchmark*.md take their numbers from the same
runs.
"""

import json
import os
from typing import Any

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(ROOT, "docs", "images")

# Which rows of run.py's results, in the order drawn.
ROWS = [
    "ngm, the Remotion project, x264 veryfast CRF 18",
    "ngm, x264 veryfast CRF 18",
    "Remotion, tuned, x264 veryfast CRF 18",
    "Remotion, defaults (x264 medium CRF 18, 4 tabs, JPEG frames)",
]

THEMES: dict[str, dict[str, Any]] = {
    # Emphasis: ngm in one hue (the React project full, the drawing API
    # lighter), Remotion in gray. Every bar is labeled, so no legend.
    "light": dict(bars=["#257de0", "#8fbcee", "#8c8c8c", "#8c8c8c"], text="#1f2328", muted="#59636e", rule="#d1d9e0"),
    "dark": dict(bars=["#338ced", "#1f5590", "#6b6b6b", "#6b6b6b"], text="#e6edf3", muted="#9198a1", rule="#3d444d"),
}
TEXT: dict[str, dict[str, Any]] = {
    "en": dict(
        title="Time to render 20 s of 1080p video",
        sub="seconds, lower is better",
        scenes={"cards": "Light scene: three cards with shadows", "dense": "Heavy scene: 24 cards, a full-frame blur, 150 particles"},
        rows=["ngm, your Remotion project", "ngm, its drawing API", "Remotion, tuned", "Remotion, defaults"],
        foot="x264 CRF 18 (Remotion’s defaults: preset medium; the others veryfast) · {chip} · median of {runs} runs",
        unit="s",
        font="-apple-system, BlinkMacSystemFont, 'Segoe UI', Helvetica, Arial, sans-serif",
    ),
    "zh": dict(
        title="渲染 20 秒 1080p 视频的耗时",
        sub="单位秒，越短越好",
        scenes={"cards": "轻场景：三张带阴影的卡片", "dense": "重场景：24 张卡片、全屏模糊、150 个粒子"},
        rows=["ngm，渲染 Remotion 项目", "ngm，用自己的绘图 API", "Remotion（调优）", "Remotion（默认）"],
        foot="x264 CRF 18（Remotion 默认用 medium 预设，其余用 veryfast）· {chip} · {runs} 次取中位数",
        unit="秒",
        font="-apple-system, BlinkMacSystemFont, 'PingFang SC', 'Hiragino Sans GB', 'Microsoft YaHei', 'Noto Sans CJK SC', sans-serif",
    ),
}

W, X0, SPAN, BAR, PITCH = 780, 220, 470, 22, 32


def load():
    data = {}
    for scene in ("cards", "dense"):
        with open(os.path.join(ROOT, "out", "bench", scene, "results.json")) as f:
            r = json.load(f)
        seconds = {row["label"]: row["seconds"] for row in r["results"]}
        missing = [label for label in ROWS if label not in seconds]
        if missing:
            raise SystemExit(f"out/bench/{scene}/results.json has no {missing}: run `python3 bench/run.py --scene {scene}`")
        data[scene] = [seconds[label] for label in ROWS]
        runs = len(r["results"][0]["runs"])
        chip = r["chip"]
    return data, chip, runs


def bar(x, y, w, h, r, fill):
    # Square at the baseline, rounded at the data end.
    r = min(r, w / 2)
    return (f'<path d="M{x},{y} H{x + w - r:.1f} Q{x + w:.1f},{y} {x + w:.1f},{y + r} V{y + h - r} '
            f'Q{x + w:.1f},{y + h} {x + w - r:.1f},{y + h} H{x} Z" fill="{fill}"/>')


def chart(data, chip, runs, theme, lang):
    t, s = THEMES[theme], TEXT[lang]
    top = max(max(v) for v in data.values())
    parts, y = [], 28
    parts.append(f'<text x="0" y="{y}" font-size="18" font-weight="600" fill="{t["text"]}">{s["title"]}</text>')
    y += 22
    parts.append(f'<text x="0" y="{y}" font-size="13" fill="{t["muted"]}">{s["sub"]}</text>')
    y += 22
    for scene, values in data.items():
        y += 20
        parts.append(f'<text x="0" y="{y}" font-size="14" font-weight="600" fill="{t["text"]}">{s["scenes"][scene]}</text>')
        y += 12
        start = y
        for i, v in enumerate(values):
            w = SPAN * v / top
            weight = ' font-weight="700"' if i == 0 else ""
            parts.append(f'<text x="{X0 - 12}" y="{y + 16}" font-size="14" text-anchor="end" fill="{t["text"]}"{weight}>{s["rows"][i]}</text>')
            parts.append(bar(X0, y, w, BAR, 4, t["bars"][i]))
            parts.append(f'<text x="{X0 + w + 8:.1f}" y="{y + 16}" font-size="14" fill="{t["text"]}"{weight}>{v:.1f} {s["unit"]}</text>')
            y += PITCH
        parts.append(f'<line x1="{X0}" y1="{start - 4}" x2="{X0}" y2="{y - PITCH + BAR + 4}" stroke="{t["rule"]}" stroke-width="1"/>')
        y += 6
    y += 14
    parts.append(f'<text x="0" y="{y}" font-size="12" fill="{t["muted"]}">{s["foot"].format(chip=chip, runs=runs)}</text>')
    h = y + 10
    alt = s["title"] + ". " + "; ".join(
        s["scenes"][scene] + ": " + ", ".join(f'{s["rows"][i]} {v:.1f} {s["unit"]}' for i, v in enumerate(values))
        for scene, values in data.items())
    return (f'<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{h}" viewBox="0 0 {W} {h}" '
            f'font-family="{s["font"]}" role="img" aria-label="{alt}">\n<title>{alt}</title>\n'
            + "\n".join(parts) + "\n</svg>\n")


def main():
    data, chip, runs = load()
    os.makedirs(OUT, exist_ok=True)
    for theme in THEMES:
        for lang in TEXT:
            name = "speed" + ("-dark" if theme == "dark" else "") + (".zh-CN" if lang == "zh" else "") + ".svg"
            with open(os.path.join(OUT, name), "w") as f:
                f.write(chart(data, chip, runs, theme, lang))
            print(os.path.join("docs", "images", name))


if __name__ == "__main__":
    main()
