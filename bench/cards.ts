// The benchmark scene: the card scene from examples/hello.ts, 20 seconds
// long. A title that glows in, three cards with drop shadows and live bar
// charts, a caption, and a finish over all of it (no grain: CSS has none to
// match it with).
//
//   ngm render bench/cards.ts -o out/cards.mp4
//
// bench/remotion draws the same scene with React and CSS.

import { circle, composition, ease, glow, group, interpolate, linear, progress, rect, shadow, spring, text } from "ngm/draw";

const W = 1920;
const H = 1080;

const cards = [
  { title: "Draw", note: "Vello on the GPU", hue: ["#38bdf8", "#0ea5e9"] },
  { title: "Effects", note: "blur at a fraction of the size", hue: ["#a78bfa", "#7c3aed"] },
  { title: "Encode", note: "hardware and x264 at once", hue: ["#f472b6", "#db2777"] },
];

function card(i: number, t: number) {
  const c = cards[i];
  const enter = spring(t - 0.9 - i * 0.18, { stiffness: 120, damping: 14 });
  const x = 180 + i * 540;
  const y = 470 + (1 - enter) * 120;
  const bars = Array.from({ length: 8 }, (_, b) => {
    const h = 40 + 110 * (0.5 + 0.5 * Math.sin(t * 2.2 + b * 0.7 + i));
    return rect({ x: 40 + b * 52, y: 300 - h, width: 34, height: h, radius: 6, fill: linear(0, 300 - h, 0, 300, c.hue) });
  });
  return group({ x, y, opacity: enter, effects: [shadow({ y: 24, blur: 48, color: "#000000b0" })] }, [
    rect({ x: 0, y: 0, width: 480, height: 340, radius: 28, fill: "#0f172a", stroke: "#ffffff1a", strokeWidth: 2 }),
    text(c.title, { x: 40, y: 32, size: 44, weight: 750, color: "#f8fafc" }),
    text(c.note, { x: 40, y: 88, size: 24, weight: 500, color: "#94a3b8" }),
    ...bars,
  ]);
}

function caption(t: number) {
  const u = progress(t, 2.4, 3.2, ease.out);
  return text("Every frame is a function of time", {
    x: W / 2,
    y: 900 + (1 - u) * 30,
    size: 46,
    weight: 500,
    align: "center",
    color: "#e2e8f0",
    opacity: u,
  });
}

export default composition({
  width: W,
  height: H,
  fps: 30,
  duration: 20,
  background: "#05060f",
  finish: { contrast: 1.06, saturation: 0.96, vignette: 0.35, grain: 0 },
  render: (t) => {
    const drift = t * 40;
    const glowing = progress(t, 0.2, 1.4, ease.inOut);
    return [
      rect({ x: 0, y: 0, width: W, height: H, fill: linear(0, 0, W, H, ["#0b1023", "#140a2a"]) }),
      circle({ cx: 380 + drift, cy: 260, r: 420, fill: { radial: [380 + drift, 260, 420], stops: [[0, "#1d4ed855"], [1, "#1d4ed800"]] } }),
      circle({ cx: 1560 - drift, cy: 820, r: 520, fill: { radial: [1560 - drift, 820, 520], stops: [[0, "#9333ea44"], [1, "#9333ea00"]] } }),
      group({ effects: [glow(28 + 10 * Math.sin(t * 3), { color: "#38bdf8", strength: 0.9 * glowing })] }, [
        text("ngm", {
          x: W / 2,
          y: 150 + interpolate(t, [0, 1.2], [40, 0], ease.out),
          size: 200,
          weight: 850,
          align: "center",
          letterSpacing: -6,
          color: "#e0f2fe",
          opacity: progress(t, 0, 0.8),
        }),
      ]),
      [0, 1, 2].map((i) => card(i, t)),
      caption(t),
    ];
  },
});
