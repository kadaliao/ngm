// bench/cards.ts, drawn the way a Remotion composition would draw it: the
// same layout, motion and timing, with CSS doing the gradients, the
// title's glow (text-shadow), the cards' drop shadows (box-shadow) and the
// finish (a filter on the whole frame, then the same vignette curve as an
// overlay; no grain).

import type { CSSProperties } from "react";
import { AbsoluteFill, useCurrentFrame, useVideoConfig } from "remotion";

const W = 1920;
const H = 1080;

const clamp = (v: number) => Math.min(1, Math.max(0, v));
const easeOut = (u: number) => 1 - (1 - u) ** 3;
const easeInOut = (u: number) => (u < 0.5 ? 4 * u * u * u : 1 - (-2 * u + 2) ** 3 / 2);
const progress = (t: number, a: number, b: number, e = (u: number) => u) => e(clamp((t - a) / (b - a)));

// The same closed-form spring as ngm's, so both move alike.
function spring(t: number, stiffness: number, damping: number) {
  if (t <= 0) return 0;
  const w0 = Math.sqrt(stiffness);
  const zeta = damping / (2 * Math.sqrt(stiffness));
  const wd = w0 * Math.sqrt(1 - zeta * zeta);
  return 1 - Math.exp(-zeta * w0 * t) * (Math.cos(wd * t) + ((zeta * w0) / wd) * Math.sin(wd * t));
}

const cards = [
  { title: "Draw", note: "Vello on the GPU", hue: ["#38bdf8", "#0ea5e9"] },
  { title: "Effects", note: "blur at a fraction of the size", hue: ["#a78bfa", "#7c3aed"] },
  { title: "Encode", note: "hardware and x264 at once", hue: ["#f472b6", "#db2777"] },
];

// ngm's vignette: color × (1 − 0.35·smoothstep(0.25, 1, r)), r the distance
// from the center in frame heights. Black at that alpha over the frame is
// the same multiplication; CSS joins the stops linearly.
const vignette = (strength: number) => {
  const stops = Array.from({ length: 13 }, (_, i) => {
    const r = 0.25 + (0.75 * i) / 12;
    const u = (r - 0.25) / 0.75;
    return `rgba(0, 0, 0, ${(strength * u * u * (3 - 2 * u)).toFixed(4)}) ${(r * H).toFixed(1)}px`;
  });
  return `radial-gradient(circle ${2 * H}px at center, ${stops.join(", ")})`;
};

const font = "system-ui, 'Helvetica Neue', Helvetica, Arial, sans-serif";
const at = (x: number, y: number): CSSProperties => ({ position: "absolute", left: x, top: y });

function Card({ i, t }: { i: number; t: number }) {
  const c = cards[i];
  const enter = spring(t - 0.9 - i * 0.18, 120, 14);
  return (
    <div
      style={{
        ...at(180 + i * 540, 470 + (1 - enter) * 120),
        width: 480,
        height: 340,
        opacity: enter,
        borderRadius: 28,
        background: "#0f172a",
        border: "2px solid #ffffff1a",
        boxSizing: "border-box",
        boxShadow: "0 24px 48px #000000b0",
        fontFamily: font,
      }}
    >
      <div style={{ ...at(40, 32), fontSize: 44, fontWeight: 750, color: "#f8fafc" }}>{c.title}</div>
      <div style={{ ...at(40, 88), fontSize: 24, fontWeight: 500, color: "#94a3b8" }}>{c.note}</div>
      {Array.from({ length: 8 }, (_, b) => {
        const h = 40 + 110 * (0.5 + 0.5 * Math.sin(t * 2.2 + b * 0.7 + i));
        return (
          <div
            key={b}
            style={{ ...at(40 + b * 52, 300 - h), width: 34, height: h, borderRadius: 6, background: `linear-gradient(${c.hue[0]}, ${c.hue[1]})` }}
          />
        );
      })}
    </div>
  );
}

function Blob({ cx, cy, r, color }: { cx: number; cy: number; r: number; color: string }) {
  return (
    <div
      style={{
        ...at(cx - r, cy - r),
        width: 2 * r,
        height: 2 * r,
        borderRadius: "50%",
        background: `radial-gradient(circle closest-side, ${color}, transparent)`,
      }}
    />
  );
}

export const Cards = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const t = frame / fps;
  const drift = t * 40;
  const glowing = progress(t, 0.2, 1.4, easeInOut);
  const glow = 28 + 10 * Math.sin(t * 3);
  const caption = progress(t, 2.4, 3.2, easeOut);
  return (
    <AbsoluteFill>
      <AbsoluteFill style={{ background: "#05060f", filter: "contrast(1.06) saturate(0.96)" }}>
        <AbsoluteFill style={{ background: "linear-gradient(to bottom right, #0b1023, #140a2a)" }} />
        <Blob cx={380 + drift} cy={260} r={420} color="#1d4ed855" />
        <Blob cx={1560 - drift} cy={820} r={520} color="#9333ea44" />
        <div
          style={{
            ...at(0, 150 + 40 * (1 - progress(t, 0, 1.2, easeOut))),
            width: W,
            textAlign: "center",
            fontFamily: font,
            fontSize: 200,
            fontWeight: 850,
            letterSpacing: -6,
            color: "#e0f2fe",
            opacity: progress(t, 0, 0.8),
            textShadow: `0 0 ${glow}px rgba(56, 189, 248, ${0.9 * glowing})`,
          }}
        >
          ngm
        </div>
        {[0, 1, 2].map((i) => (
          <Card key={i} i={i} t={t} />
        ))}
        <div
          style={{
            ...at(0, 900 + (1 - caption) * 30),
            width: W,
            textAlign: "center",
            fontFamily: font,
            fontSize: 46,
            fontWeight: 500,
            color: "#e2e8f0",
            opacity: caption,
          }}
        >
          Every frame is a function of time
        </div>
      </AbsoluteFill>
      <AbsoluteFill style={{ background: vignette(0.35) }} />
    </AbsoluteFill>
  );
};
