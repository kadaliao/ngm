// A compatibility check rather than a benchmark: one frame of each CSS
// feature ngm claims, to compare ngm's render with Chromium's
// (`bench/compare.py`).

import type { CSSProperties, ReactNode } from "react";
import { AbsoluteFill, Img, interpolate, staticFile, useCurrentFrame } from "remotion";

const font = "system-ui, 'Helvetica Neue', Helvetica, Arial, sans-serif";

function Tile({ title, children, style }: { title: string; children: ReactNode; style?: CSSProperties }) {
  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 16, padding: 24, borderRadius: 20, background: "#111827", border: "1px solid #ffffff22", ...style }}>
      <div style={{ fontSize: 18, fontWeight: 600, color: "#94a3b8", textTransform: "uppercase", letterSpacing: 2 }}>{title}</div>
      {children}
    </div>
  );
}

const Check = ({ size = 48 }: { size?: number }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={2} strokeLinecap="round" strokeLinejoin="round">
    <circle cx="12" cy="12" r="10" />
    <path d="m9 12 2 2 4-4" />
  </svg>
);

export const Features = () => {
  const frame = useCurrentFrame();
  const spin = interpolate(frame, [0, 60], [0, 30], { extrapolateRight: "clamp" });
  return (
    <AbsoluteFill style={{ background: "radial-gradient(ellipse at 30% 20%, #1e1b4b, #020617 70%)", fontFamily: font, color: "#e2e8f0", padding: 48 }}>
      <div style={{ display: "grid", gridTemplateColumns: "repeat(4, 1fr)", gap: 32, height: "100%" }}>
        <Tile title="Flex wrap">
          <div style={{ display: "flex", flexWrap: "wrap", gap: 12 }}>
            {["Layout", "Flexbox", "Grid", "Text", "SVG", "Shadows", "Gradients"].map((w, i) => (
              <span key={w} style={{ padding: "8px 18px", borderRadius: 999, background: `hsl(${i * 45}, 70%, 45%)`, fontSize: 22, fontWeight: 600 }}>
                {w}
              </span>
            ))}
          </div>
        </Tile>
        <Tile title="Inline text">
          <p style={{ margin: 0, fontSize: 26, lineHeight: 1.4 }}>
            Text with <b>bold</b>, <i>italic</i>, <span style={{ color: "#f472b6" }}>colored</span> and{" "}
            <u>underlined</u> words, wrapped across lines like a browser would.
          </p>
        </Tile>
        <Tile title="Gradient text">
          <div
            style={{
              fontSize: 84,
              fontWeight: 900,
              backgroundImage: "linear-gradient(90deg, #22d3ee, #a78bfa, #f472b6)",
              WebkitBackgroundClip: "text",
              color: "transparent",
              textAlign: "center",
            }}
          >
            ngm
          </div>
        </Tile>
        <Tile title="Borders">
          <div style={{ display: "flex", gap: 20, justifyContent: "center" }}>
            <div style={{ width: 110, height: 110, border: "4px dashed #38bdf8", borderRadius: 16 }} />
            <div style={{ width: 110, height: 110, borderStyle: "solid", borderWidth: 6, borderColor: "#f43f5e #22c55e #eab308 #6366f1" }} />
            <div style={{ width: 110, height: 110, background: "#a78bfa", borderRadius: "50% / 30%" }} />
          </div>
        </Tile>
        <Tile title="Shadows">
          <div style={{ display: "flex", gap: 28, justifyContent: "center", padding: 12 }}>
            <div style={{ width: 120, height: 120, borderRadius: 24, background: "#1e293b", boxShadow: "0 16px 32px #000c, 0 0 0 4px #38bdf855" }} />
            <div style={{ width: 120, height: 120, borderRadius: 24, background: "#1e293b", boxShadow: "inset 0 8px 24px #000, inset 0 0 0 2px #f472b6" }} />
          </div>
        </Tile>
        <Tile title="Picture">
          <Img src={staticFile("photo.jpg")} style={{ width: "100%", height: 170, objectFit: "cover", borderRadius: 16, filter: "grayscale(0.6) contrast(1.2)" }} />
        </Tile>
        <Tile title="SVG">
          <div style={{ display: "flex", gap: 24, alignItems: "center", justifyContent: "center", color: "#34d399" }}>
            <Check size={96} />
            <svg width={120} height={120} viewBox="0 0 100 100">
              <defs>
                <linearGradient id="g" x1="0" y1="0" x2="1" y2="1">
                  <stop offset="0%" stopColor="#f59e0b" />
                  <stop offset="100%" stopColor="#ef4444" />
                </linearGradient>
              </defs>
              <polygon points="50,5 61,38 95,38 67,58 78,92 50,72 22,92 33,58 5,38 39,38" fill="url(#g)" />
            </svg>
          </div>
        </Tile>
        <Tile title="Transforms">
          <div style={{ display: "flex", gap: 40, justifyContent: "center", alignItems: "center", height: 160 }}>
            <div style={{ width: 90, height: 90, background: "oklch(70% 0.15 160)", transform: `rotate(${spin}deg)` }} />
            <div style={{ width: 90, height: 90, background: "#f472b6", transform: "skewX(-15deg) scale(0.9)", transformOrigin: "0 0" }} />
            <div style={{ width: 90, height: 90, background: "#fbbf24", borderRadius: 12, opacity: 0.6, filter: "blur(4px)" }} />
          </div>
        </Tile>
        <Tile title="Default font" style={{ gridColumn: "span 2" }}>
          <div style={{ fontFamily: "initial" }}>
            <h1 style={{ margin: 0 }}>A heading in the browser's font</h1>
            <div style={{ fontSize: 22 }}>and body text under it, in a block.</div>
          </div>
        </Tile>
        <Tile title="Grid placement" style={{ gridColumn: "3 / 5" }}>
          <div style={{ display: "grid", gridTemplateColumns: "repeat(6, 1fr)", gridAutoRows: 36, gap: 8 }}>
            <div style={{ gridColumn: "span 4", background: "#0ea5e9", borderRadius: 6 }} />
            <div style={{ gridColumn: "span 2", gridRow: "span 2", background: "#8b5cf6", borderRadius: 6 }} />
            <div style={{ gridColumn: "1 / 3", background: "#ec4899", borderRadius: 6 }} />
            <div style={{ gridColumn: "3 / 5", background: "#f97316", borderRadius: 6 }} />
          </div>
        </Tile>
      </div>
    </AbsoluteFill>
  );
};
