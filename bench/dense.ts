// A heavier benchmark scene, 20 seconds: five large color fields under one
// strong blur, 24 cards with drop shadows, each pulsing, with a live value
// and a progress bar, 150 drifting particles, and a glowing title.
//
//   ngm render bench/dense.ts -o out/dense.mp4
//
// bench/remotion/src/Dense.tsx draws the same scene with React and CSS.

import { blur, circle, composition, glow, group, linear, progress, rect, shadow, text } from "ngm/draw";

const W = 1920;
const H = 1080;
const COLS = 6;
const ROWS = 4;

// The same hash as the Remotion version, so both place things alike.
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

function card(i: number, t: number) {
  const col = i % COLS;
  const row = Math.floor(i / COLS);
  const enter = progress(t, 0.3 + i * 0.05, 0.9 + i * 0.05, (u) => 1 - (1 - u) ** 3);
  const value = Math.floor(500 + 499 * Math.sin(t * 0.7 + i * 1.3));
  const fill = 0.5 + 0.5 * Math.sin(t * 1.1 + i * 0.8);
  const hue = ["#38bdf8", "#a78bfa", "#f472b6", "#34d399", "#fbbf24", "#fb7185"][i % 6];
  return group(
    {
      x: 135 + col * 280,
      y: 270 + row * 190 + (1 - enter) * 40,
      scale: 1 + 0.03 * Math.sin(t * 2 + i),
      originX: 130,
      originY: 75,
      opacity: enter,
      effects: [shadow({ y: 12, blur: 30, color: "#000000a0" })],
    },
    [
      rect({ x: 0, y: 0, width: 260, height: 150, radius: 18, fill: "#111827", stroke: "#ffffff1f", strokeWidth: 1.5 }),
      text(`Metric ${String(i + 1).padStart(2, "0")}`, { x: 20, y: 16, size: 20, weight: 500, color: "#9ca3af" }),
      text(String(value), { x: 20, y: 46, size: 44, weight: 750, color: "#f9fafb" }),
      rect({ x: 20, y: 118, width: 220, height: 10, radius: 5, fill: "#1f2937" }),
      rect({ x: 20, y: 118, width: 220 * fill, height: 10, radius: 5, fill: hue }),
    ],
  );
}

function particle(i: number, t: number) {
  const x = (hash(i) * W + t * (20 + 40 * hash(i + 500))) % W;
  const y = (hash(i + 1000) * H - t * (10 + 30 * hash(i + 1500)) + H * 4) % H;
  const r = 1.5 + 3 * hash(i + 2000);
  return circle({ cx: x, cy: y, r, fill: "#ffffff", opacity: 0.25 + 0.5 * hash(i + 2500) });
}

export default composition({
  width: W,
  height: H,
  fps: 30,
  duration: 20,
  background: "#05060f",
  finish: { contrast: 1.06, saturation: 0.96, vignette: 0.35, grain: 0 },
  render: (t) => [
    rect({ x: 0, y: 0, width: W, height: H, fill: linear(0, 0, W, H, ["#0b1023", "#140a2a"]) }),
    group(
      { effects: [blur(120)] },
      fields.map((f) =>
        circle({ cx: f.cx + f.ax * Math.sin(t * f.f * 6.28), cy: f.cy + f.ay * Math.cos(t * f.f * 5.1), r: f.r, fill: f.color }),
      ),
    ),
    Array.from({ length: 150 }, (_, i) => particle(i, t)),
    group({ effects: [glow(30, { color: "#38bdf8", strength: 0.8 })] }, [
      text("Dense", { x: W / 2, y: 70, size: 130, weight: 850, align: "center", letterSpacing: -4, color: "#e0f2fe" }),
    ]),
    Array.from({ length: COLS * ROWS }, (_, i) => card(i, t)),
  ],
});
