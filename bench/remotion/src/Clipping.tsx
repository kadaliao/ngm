// A compatibility check like Features: clip-path, one shape per tile, to
// compare ngm's render with Chromium's (`bench/compare.py Clipping`).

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

const photo: CSSProperties = { width: "100%", height: 300, objectFit: "cover", borderRadius: 12 };

export const Clipping = () => {
  const frame = useCurrentFrame();
  const t = interpolate(frame, [0, 60], [0, 1], { extrapolateRight: "clamp" });
  return (
    <AbsoluteFill style={{ background: "linear-gradient(135deg, #0f172a, #1e1b4b 60%, #172554)", fontFamily: font, color: "#e2e8f0", padding: 48 }}>
      <div style={{ display: "grid", gridTemplateColumns: "repeat(4, 1fr)", gridAutoRows: "1fr", gap: 32, height: "100%" }}>
        <Tile title="Circle reveal">
          <Img src={staticFile("photo.jpg")} style={{ ...photo, clipPath: `circle(${20 + t * 30}% at 40% 50%)` }} />
        </Tile>
        <Tile title="Inset wipe">
          <Img src={staticFile("photo.jpg")} style={{ ...photo, clipPath: `inset(10% ${(1 - t) * 60 + 5}% 10% 5% round 24px)` }} />
        </Tile>
        <Tile title="Ellipse">
          <div style={{ height: 300, borderRadius: 12, background: "linear-gradient(90deg, #f43f5e, #8b5cf6)", clipPath: "ellipse(40% 30% at 50% 60%)" }} />
        </Tile>
        <Tile title="Polygon">
          <div
            style={{
              height: 300,
              background: "conic-gradient(#fbbf24, #f97316, #ec4899, #fbbf24)",
              clipPath: "polygon(50% 0%, 61% 35%, 98% 35%, 68% 57%, 79% 91%, 50% 70%, 21% 91%, 32% 57%, 2% 35%, 39% 35%)",
            }}
          />
        </Tile>
        <Tile title="Path, blended">
          <div style={{ position: "relative", height: 300, borderRadius: 12, background: "repeating-linear-gradient(45deg, #f59e0b 0 20px, #7c3aed 20px 40px)" }}>
            <div
              style={{
                position: "absolute",
                inset: 0,
                background: "#22d3ee",
                mixBlendMode: "difference",
                clipPath: "path(evenodd, 'M 40 40 H 340 V 260 H 40 Z M 120 100 H 260 V 200 H 120 Z')",
              }}
            />
          </div>
        </Tile>
        <Tile title="Boxes">
          <div style={{ display: "flex", gap: 20, height: 300, alignItems: "center", justifyContent: "center" }}>
            <div style={{ width: 140, height: 140, padding: 20, border: "16px solid #a78bfa", borderRadius: 40, background: "#f472b6", clipPath: "padding-box" }} />
            <div style={{ width: 140, height: 140, padding: 20, border: "16px solid #a78bfa", borderRadius: 40, background: "#f472b6", clipPath: "circle(50% at 50% 50%) content-box" }} />
          </div>
        </Tile>
        <Tile title="After filters">
          <div style={{ display: "flex", height: 300, alignItems: "center", justifyContent: "center" }}>
            <div
              style={{
                width: 200,
                height: 200,
                borderRadius: 24,
                background: "#34d399",
                boxShadow: "0 0 40px 10px #34d399",
                filter: "blur(6px)",
                clipPath: "inset(-20px 50% -20px -20px)",
              }}
            />
          </div>
        </Tile>
        <Tile title="Text and children">
          <div style={{ position: "relative", height: 300, clipPath: `polygon(0 0, ${40 + t * 60}% 0, ${t * 60}% 100%, 0 100%)` }}>
            <div style={{ fontSize: 72, fontWeight: 900, lineHeight: 1, color: "#fde047" }}>CLIP PATH</div>
            <div style={{ position: "absolute", left: 20, top: 150, width: 300, height: 100, borderRadius: 16, background: "#6366f1" }} />
          </div>
        </Tile>
      </div>
    </AbsoluteFill>
  );
};
