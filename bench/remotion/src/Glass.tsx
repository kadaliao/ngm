import React from "react";
import { AbsoluteFill, Img, staticFile } from "remotion";

// backdrop-filter: frosted glass over a picture, text and shapes.
const glass = (extra: React.CSSProperties): React.CSSProperties => ({
  position: "absolute",
  backdropFilter: "blur(16px)",
  background: "rgba(255,255,255,0.18)",
  border: "1px solid rgba(255,255,255,0.4)",
  borderRadius: 28,
  color: "#fff",
  fontFamily: "Arial",
  fontSize: 34,
  padding: 28,
  ...extra,
});

export const Glass: React.FC = () => (
  <AbsoluteFill style={{ background: "#0b1020" }}>
    <Img src={staticFile("photo.jpg")} style={{ position: "absolute", left: 0, top: 0, width: 1100, height: 700, objectFit: "cover" }} />
    <div style={{ position: "absolute", left: 1150, top: 60, width: 700, fontFamily: "Arial", fontSize: 54, lineHeight: 1.2, color: "#fde047", fontWeight: 700 }}>
      Behind the glass: a headline in large yellow letters over three lines.
    </div>
    <div style={{ position: "absolute", left: 1180, top: 420, width: 260, height: 260, borderRadius: "50%", background: "linear-gradient(135deg, #f43f5e, #8b5cf6)" }} />
    <div style={{ position: "absolute", left: 1500, top: 460, width: 300, height: 180, background: "repeating-linear-gradient(90deg, #22d3ee 0 20px, #0b1020 20px 40px)" }} />
    <div style={{ position: "absolute", left: 60, top: 760, width: 900, fontFamily: "Arial", fontSize: 40, color: "#e2e8f0", lineHeight: 1.4 }}>
      Small print under a card: every word should come out soft where the card covers it and sharp outside it.
    </div>

    <div style={glass({ left: 120, top: 120, width: 420, height: 220 })}>Frosted card<br />with its own text</div>
    <div style={glass({ left: 1100, top: 120, width: 380, height: 200, transform: "rotate(-8deg)" })}>Turned</div>
    <div style={glass({ left: 1450, top: 380, width: 340, height: 220, transform: "scale(1.15)" })}>Scaled</div>
    <div style={glass({ left: 600, top: 380, width: 360, height: 220, backdropFilter: "blur(40px) saturate(1.8)", background: "rgba(15,23,42,0.25)" })}>Strong blur, saturated</div>
    <div style={glass({ left: 760, top: 500, width: 300, height: 160 })}>Over another</div>
    <div style={glass({ left: 40, top: 700, width: 520, height: 200, borderRadius: 0, backdropFilter: "blur(6px) brightness(0.8)" })}>Over text</div>
    <div style={glass({ left: 1700, top: 820, width: 400, height: 200 })}>Off the edge</div>
  </AbsoluteFill>
);
