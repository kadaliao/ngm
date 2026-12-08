// bench/dense.ts in React and CSS: the same layout, motion and timing. The
// color fields are blurred with `filter: blur()` (whose radius is one
// standard deviation, half of ngm's blur radius), the cards' shadows are
// `box-shadow`, the title's glow is `text-shadow`.

import type { CSSProperties } from "react";
import { AbsoluteFill, useCurrentFrame, useVideoConfig } from "remotion";
import { vignette } from "./finish";

const W = 1920;
const H = 1080;
const COLS = 6;
const ROWS = 4;
const font = "system-ui, 'Helvetica Neue', Helvetica, Arial, sans-serif";
const at = (x: number, y: number): CSSProperties => ({ position: "absolute", left: x, top: y });
const clamp = (v: number) => Math.min(1, Math.max(0, v));

const hash = (n: number) => {
  const x = Math.sin(n * 12.9898) * 43758.5453;
  return x - Math.floor(x);
};

const fields = [
  { color: "#2563eb88", r: 380, cx: 420, cy: 360, ax: 220, ay: 120, f: 0.21 },
  { color: "#9333ea77", r: 340, cx: 1500, cy: 300, ax: 180, ay: 160, f: 0.17 },
  { color: "#db277766", r: 300, cx: 1200, cy: 820, ax: 260, ay: 100, f: 0.25 },
  { color: "#0891b277", r: 320, cx: 500, cy: 880, ax: 200, ay: 140, f: 0.19 },
  { color: "#f59e0b55", r: 260, cx: 960, cy: 540, ax: 300, ay: 180, f: 0.13 },
];
const hues = ["#38bdf8", "#a78bfa", "#f472b6", "#34d399", "#fbbf24", "#fb7185"];

function Card({ i, t }: { i: number; t: number }) {
  const col = i % COLS;
  const row = Math.floor(i / COLS);
  const u = clamp((t - (0.3 + i * 0.05)) / 0.6);
  const enter = 1 - (1 - u) ** 3;
  const value = Math.floor(500 + 499 * Math.sin(t * 0.7 + i * 1.3));
  const fill = 0.5 + 0.5 * Math.sin(t * 1.1 + i * 0.8);
  return (
    <div
      style={{
        ...at(135 + col * 280, 270 + row * 190 + (1 - enter) * 40),
        width: 260,
        height: 150,
        transform: `scale(${1 + 0.03 * Math.sin(t * 2 + i)})`,
        opacity: enter,
        borderRadius: 18,
        background: "#111827",
        border: "1.5px solid #ffffff1f",
        boxSizing: "border-box",
        boxShadow: "0 12px 30px #000000a0",
        fontFamily: font,
      }}
    >
      <div style={{ ...at(20, 16), fontSize: 20, fontWeight: 500, color: "#9ca3af" }}>Metric {String(i + 1).padStart(2, "0")}</div>
      <div style={{ ...at(20, 46), fontSize: 44, fontWeight: 750, color: "#f9fafb" }}>{value}</div>
      <div style={{ ...at(20, 118), width: 220, height: 10, borderRadius: 5, background: "#1f2937" }} />
      <div style={{ ...at(20, 118), width: 220 * fill, height: 10, borderRadius: 5, background: hues[i % 6] }} />
    </div>
  );
}

export const Dense = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const t = frame / fps;
  return (
    <AbsoluteFill>
      <AbsoluteFill style={{ background: "#05060f", filter: "contrast(1.06) saturate(0.96)" }}>
        <AbsoluteFill style={{ background: "linear-gradient(to bottom right, #0b1023, #140a2a)" }} />
        <AbsoluteFill style={{ filter: "blur(60px)" }}>
          {fields.map((f, k) => {
            const cx = f.cx + f.ax * Math.sin(t * f.f * 6.28);
            const cy = f.cy + f.ay * Math.cos(t * f.f * 5.1);
            return <div key={k} style={{ ...at(cx - f.r, cy - f.r), width: 2 * f.r, height: 2 * f.r, borderRadius: "50%", background: f.color }} />;
          })}
        </AbsoluteFill>
        {Array.from({ length: 150 }, (_, i) => {
          const x = (hash(i) * W + t * (20 + 40 * hash(i + 500))) % W;
          const y = (hash(i + 1000) * H - t * (10 + 30 * hash(i + 1500)) + H * 4) % H;
          const r = 1.5 + 3 * hash(i + 2000);
          return <div key={i} style={{ ...at(x - r, y - r), width: 2 * r, height: 2 * r, borderRadius: "50%", background: "#ffffff", opacity: 0.25 + 0.5 * hash(i + 2500) }} />;
        })}
        <div
          style={{
            ...at(0, 70),
            width: W,
            textAlign: "center",
            fontFamily: font,
            fontSize: 130,
            fontWeight: 850,
            letterSpacing: -4,
            color: "#e0f2fe",
            textShadow: "0 0 30px rgba(56, 189, 248, 0.8)",
          }}
        >
          Dense
        </div>
        {Array.from({ length: COLS * ROWS }, (_, i) => (
          <Card key={i} i={i} t={t} />
        ))}
      </AbsoluteFill>
      <AbsoluteFill style={{ background: vignette(0.35) }} />
    </AbsoluteFill>
  );
};
