// A compatibility check like Features: boxes turned in 3D and seen in
// perspective (the parent's `perspective`, `perspective()` in a
// transform, `perspective-origin`, flip cards with hidden backs, boxes
// sharing one 3D space with `transform-style: preserve-3d`), to
// compare ngm's render with Chromium's (`bench/compare.py Perspective`).

import type { CSSProperties, ReactNode } from "react";
import { AbsoluteFill, Img, staticFile } from "remotion";

const card: CSSProperties = {
  width: 220,
  height: 140,
  borderRadius: 16,
  background: "linear-gradient(135deg, #2563eb, #7c3aed)",
  color: "white",
  fontSize: 26,
  fontWeight: 700,
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  boxShadow: "0 0 0 3px #0f172a",
};

const Stage = ({ label, style, children }: { label: string; style?: CSSProperties; children: ReactNode }) => (
  <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
    <div style={{ fontSize: 14, color: "#64748b" }}>{label}</div>
    <div style={{ width: 280, height: 200, background: "#fff", outline: "1px solid #cbd5e1", display: "flex", alignItems: "center", justifyContent: "center", ...style }}>{children}</div>
  </div>
);

export const Perspective = () => (
  <AbsoluteFill style={{ background: "#f1f5f9", padding: 32, fontFamily: "Arial, sans-serif", display: "grid", gridTemplateColumns: "repeat(5, 300px)", gap: "24px 50px", alignContent: "start" }}>
    <Stage label="rotateY(35deg), perspective 800px" style={{ perspective: 800 }}>
      <div style={{ ...card, transform: "rotateY(35deg)" }}>Hello</div>
    </Stage>
    <Stage label="rotateX(50deg), origin at the top" style={{ perspective: 500, perspectiveOrigin: "50% 0%" }}>
      <div style={{ ...card, transform: "rotateX(50deg)" }}>Tilted</div>
    </Stage>
    <Stage label="perspective(600px) rotateY(-40deg)">
      <div style={{ ...card, transform: "perspective(600px) rotateY(-40deg)" }}>Own</div>
    </Stage>
    <Stage label="translateZ(80px)" style={{ perspective: 600 }}>
      <div style={{ ...card, width: 160, height: 100, transform: "translateZ(80px)" }}>Near</div>
    </Stage>
    <Stage label="rotate3d and origin" style={{ perspective: 700 }}>
      <div style={{ ...card, transform: "rotate3d(1, 1, 0, 40deg)", transformOrigin: "0 0" }}>3D</div>
    </Stage>
    <Stage label="flip card at 150deg" style={{ perspective: 900 }}>
      <div style={{ position: "relative", width: 220, height: 140 }}>
        <div style={{ ...card, position: "absolute", inset: 0, backfaceVisibility: "hidden", transform: "rotateY(150deg)" }}>Front</div>
        <div style={{ ...card, position: "absolute", inset: 0, background: "#16a34a", backfaceVisibility: "hidden", transform: "rotateY(-30deg)" }}>Back</div>
      </div>
    </Stage>
    <Stage label="small text, rotateY(-25deg)" style={{ perspective: 400 }}>
      <div style={{ ...card, background: "#fff", color: "#0f172a", fontSize: 15, fontWeight: 400, padding: 12, lineHeight: 1.3, textAlign: "left", transform: "rotateY(-25deg)" }}>
        The quick brown fox jumps over the lazy dog while the band plays on.
      </div>
    </Stage>
    <Stage label="nested, each in perspective" style={{ perspective: 800 }}>
      <div style={{ ...card, background: "#e2e8f0", perspective: 300, transform: "rotateY(25deg)" }}>
        <div style={{ ...card, width: 120, height: 80, transform: "rotateX(45deg)" }}>In</div>
      </div>
    </Stage>
    <Stage label="opacity 0.6 and a shadow" style={{ perspective: 600 }}>
      <div style={{ ...card, opacity: 0.6, filter: "drop-shadow(8px 8px 6px rgba(0,0,0,0.5))", transform: "rotateX(-30deg) rotateY(20deg)" }}>Faded</div>
    </Stage>
    <Stage label="a picture" style={{ perspective: 500 }}>
      <Img src={staticFile("photo.jpg")} style={{ width: 220, height: 140, objectFit: "cover", borderRadius: 8, transform: "rotateY(-45deg)" }} />
    </Stage>
    <Stage label="clipped content" style={{ perspective: 600 }}>
      <div style={{ ...card, overflow: "hidden", transform: "rotateY(40deg) rotateZ(10deg)" }}>
        <div style={{ width: 300, height: 40, background: "#f59e0b", transform: "rotate(-20deg)" }} />
      </div>
    </Stage>
    <Stage label="perspective with a 2D turn only" style={{ perspective: 300 }}>
      <div style={{ ...card, transform: "rotate(15deg) scale(0.9)" }}>Flat</div>
    </Stage>
    <Stage label="preserve-3d flip at 150deg" style={{ perspective: 1000 }}>
      <div style={{ position: "relative", width: 220, height: 140, transformStyle: "preserve-3d", transform: "rotateY(150deg)" }}>
        <div style={{ ...card, position: "absolute", inset: 0, backfaceVisibility: "hidden" }}>Front</div>
        <div style={{ ...card, position: "absolute", inset: 0, background: "#16a34a", backfaceVisibility: "hidden", transform: "rotateY(180deg)" }}>Back</div>
      </div>
    </Stage>
    <Stage label="preserve-3d flip at 40deg" style={{ perspective: 1000 }}>
      <div style={{ position: "relative", width: 220, height: 140, transformStyle: "preserve-3d", transform: "rotateY(40deg)" }}>
        <div style={{ ...card, position: "absolute", inset: 0, backfaceVisibility: "hidden" }}>Front</div>
        <div style={{ ...card, position: "absolute", inset: 0, background: "#16a34a", backfaceVisibility: "hidden", transform: "rotateY(180deg)" }}>Back</div>
      </div>
    </Stage>
    <Stage label="a cube" style={{ perspective: 600 }}>
      <div style={{ position: "relative", width: 100, height: 100, transformStyle: "preserve-3d", transform: "rotateX(-25deg) rotateY(35deg)" }}>
        {[["#2563eb", "translateZ(50px)"], ["#16a34a", "rotateY(180deg) translateZ(50px)"], ["#dc2626", "rotateY(90deg) translateZ(50px)"], ["#d97706", "rotateY(-90deg) translateZ(50px)"], ["#7c3aed", "rotateX(90deg) translateZ(50px)"], ["#0891b2", "rotateX(-90deg) translateZ(50px)"]].map(([c, t], i) => (
          <div key={i} style={{ position: "absolute", inset: 0, background: c, border: "2px solid #0f172a", color: "white", fontSize: 28, fontWeight: 700, display: "flex", alignItems: "center", justifyContent: "center", transform: t }}>{i + 1}</div>
        ))}
      </div>
    </Stage>
    <Stage label="depth over document order" style={{ perspective: 800 }}>
      <div style={{ position: "relative", width: 200, height: 120, transformStyle: "preserve-3d", transform: "rotateY(25deg)" }}>
        <div style={{ ...card, position: "absolute", left: 0, top: 0, width: 140, height: 90, transform: "translateZ(40px)" }}>Near</div>
        <div style={{ ...card, position: "absolute", left: 60, top: 30, width: 140, height: 90, background: "#d97706", transform: "translateZ(-40px)" }}>Far</div>
      </div>
    </Stage>
    <Stage label="nested preserve-3d" style={{ perspective: 700 }}>
      <div style={{ position: "relative", width: 200, height: 120, background: "#cbd5e1", transformStyle: "preserve-3d", transform: "rotateX(30deg)" }}>
        <div style={{ position: "absolute", left: 30, top: 20, width: 140, height: 80, background: "#f59e0b", transformStyle: "preserve-3d", transform: "translateZ(50px) rotateY(30deg)" }}>
          <div style={{ ...card, position: "absolute", left: 20, top: 10, width: 100, height: 60, transform: "translateZ(30px)" }}>Up</div>
        </div>
      </div>
    </Stage>
    <Stage label="preserve-3d flattened by opacity" style={{ perspective: 800 }}>
      <div style={{ position: "relative", width: 200, height: 120, opacity: 0.8, transformStyle: "preserve-3d", transform: "rotateY(20deg)" }}>
        <div style={{ ...card, position: "absolute", left: 0, top: 0, width: 140, height: 90, transform: "translateZ(40px)" }}>Near</div>
        <div style={{ ...card, position: "absolute", left: 60, top: 30, width: 140, height: 90, background: "#d97706", transform: "translateZ(-40px)" }}>Far</div>
      </div>
    </Stage>
  </AbsoluteFill>
);
