// A compatibility check like Features: transforms in three dimensions as
// Chromium flattens them onto the page (no perspective), the rotate,
// translate and scale properties, and backface-visibility, to compare
// ngm's render with Chromium's (`bench/compare.py Transforms`).

import type { CSSProperties, ReactNode } from "react";
import { AbsoluteFill, interpolate, useCurrentFrame } from "remotion";

const font = "system-ui, 'Helvetica Neue', Helvetica, Arial, sans-serif";

function Tile({ title, children }: { title: string; children: ReactNode }) {
  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 16, padding: 24, borderRadius: 20, background: "#111827", border: "1px solid #ffffff22" }}>
      <div style={{ fontSize: 18, fontWeight: 600, color: "#94a3b8", textTransform: "uppercase", letterSpacing: 2 }}>{title}</div>
      <div style={{ flex: 1, display: "flex", alignItems: "center", justifyContent: "center", gap: 24 }}>{children}</div>
    </div>
  );
}

const card = (background: string): CSSProperties => ({
  width: 140,
  height: 180,
  borderRadius: 16,
  background,
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  fontSize: 40,
  fontWeight: 800,
  color: "white",
});

export const Transforms = () => {
  const frame = useCurrentFrame();
  const t = interpolate(frame, [0, 90], [0, 1]);
  const flip = t * 360;
  return (
    <AbsoluteFill style={{ background: "linear-gradient(135deg, #0f172a, #1e1b4b 60%, #172554)", fontFamily: font, color: "#e2e8f0", padding: 48 }}>
      <div style={{ display: "grid", gridTemplateColumns: "repeat(4, 1fr)", gridAutoRows: "1fr", gap: 32, height: "100%" }}>
        <Tile title="Two turns">
          <div style={{ ...card("linear-gradient(135deg, #f43f5e, #8b5cf6)"), transform: `rotateY(${40 + t * 30}deg) rotateX(50deg)` }}>A</div>
        </Tile>
        <Tile title="rotate3d">
          <div style={{ ...card("linear-gradient(135deg, #22d3ee, #3b82f6)"), transform: `rotate3d(1, 1, 0, ${30 + t * 60}deg)` }}>B</div>
        </Tile>
        <Tile title="Origin in depth">
          <div style={{ ...card("#f59e0b"), transformOrigin: "50% 50% -80px", transform: `rotateY(${t * 80}deg)` }}>C</div>
        </Tile>
        <Tile title="matrix3d">
          <div style={{ ...card("#10b981"), transform: "matrix3d(0.9, 0.2, 0.3, 0, -0.3, 0.8, 0.4, 0, 0.1, -0.5, 0.8, 0, 20, -10, 5, 1)" }}>D</div>
        </Tile>
        <Tile title="Properties">
          <div style={{ ...card("#ec4899"), rotate: `x ${t * 70}deg` }}>E</div>
          <div style={{ ...card("#6366f1"), rotate: `1 1 1 ${20 + t * 40}deg`, scale: "0.9 1.1", translate: "10px 0 40px" }}>F</div>
        </Tile>
        <Tile title="Flip card">
          <div style={{ position: "relative", width: 140, height: 180 }}>
            <div style={{ ...card("#0ea5e9"), position: "absolute", backfaceVisibility: "hidden", transform: `rotateY(${flip}deg)` }}>Front</div>
            <div style={{ ...card("#e11d48"), position: "absolute", backfaceVisibility: "hidden", transform: `rotateY(${flip + 180}deg)` }}>Back</div>
          </div>
        </Tile>
        <Tile title="Mirrored">
          <div style={{ ...card("#84cc16"), backfaceVisibility: "hidden", transform: "scaleX(-1)" }}>G</div>
          <div style={{ ...card("#a855f7"), backfaceVisibility: "hidden", transform: "rotateX(120deg)" }}>H</div>
        </Tile>
        <Tile title="Skew and scale">
          <div style={{ ...card("#f97316"), transform: `skew(${10 + t * 10}deg, -8deg) scale(90%, 1.05) translateZ(60px)` }}>I</div>
        </Tile>
      </div>
    </AbsoluteFill>
  );
};
