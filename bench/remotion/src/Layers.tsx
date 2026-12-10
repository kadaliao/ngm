import React from "react";
import { AbsoluteFill, staticFile } from "remotion";

// background-blend-mode: each background layer blended with the layers
// and the color under it, not with what is behind the box.
const modes = ["multiply", "screen", "overlay", "darken", "lighten", "color-dodge", "color-burn", "hard-light", "soft-light", "difference", "exclusion", "hue", "saturation", "color", "luminosity"];
const cell = (i: number): React.CSSProperties => ({ position: "absolute", left: 40 + (i % 6) * 300, top: 40 + Math.floor(i / 6) * 250, width: 270, height: 220 });

export const Layers: React.FC = () => (
  <AbsoluteFill style={{ background: "#fff" }}>
    {modes.map((m, i) => (
      <div key={m} style={{ ...cell(i), backgroundImage: `linear-gradient(90deg, #ff3b30, #34c759 50%, #007aff), url(${staticFile("photo.jpg")})`, backgroundSize: "cover", backgroundPosition: "center", backgroundBlendMode: `${m}, normal` }} />
    ))}
    <div style={{ ...cell(15), backgroundColor: "#ff8800", backgroundImage: `url(${staticFile("photo.jpg")})`, backgroundSize: "cover", backgroundBlendMode: "multiply" }} />
    <div style={{ ...cell(16), backgroundColor: "#2040ff", backgroundImage: "radial-gradient(circle, rgba(255,255,255,0.9), transparent 70%), linear-gradient(45deg, #fc0, #f0c)", backgroundBlendMode: "overlay, luminosity" }} />
    <div style={{ ...cell(17), background: "#111" }}>
      <div style={{ position: "absolute", inset: 20, backgroundImage: "linear-gradient(#f00, #00f)", backgroundBlendMode: "screen", borderRadius: 30 }} />
    </div>
    <div style={{ position: "absolute", left: 40, top: 800, width: 1800, fontFamily: "Arial", fontSize: 64, lineHeight: 1.5 }}>
      A line with{" "}
      <span style={{ backgroundColor: "#ffd60a", backgroundImage: "repeating-linear-gradient(45deg, #0a84ff 0 8px, transparent 8px 16px)", backgroundBlendMode: "multiply", padding: "0 12px" }}>a highlighted phrase that breaks across two lines of text</span>
      {" "}after it.
    </div>
  </AbsoluteFill>
);
