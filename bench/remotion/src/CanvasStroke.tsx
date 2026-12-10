// Stroked text on a <canvas> (strokeText): widths, joins and miter
// limits, a stroke over a fill and under one, a gradient's stroke,
// globalAlpha, a shadow, a transform, maxWidth, and a synthetic bold; to
// compare ngm's render with Chromium's (`bench/compare.py CanvasStroke`).
import React, { useEffect, useRef } from "react";
import { AbsoluteFill } from "remotion";

type Draw = (ctx: CanvasRenderingContext2D) => void;

const Pad: React.FC<{ draw: Draw }> = ({ draw }) => {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const canvas = ref.current!;
    const ctx = canvas.getContext("2d")!;
    ctx.clearRect(0, 0, canvas.width, canvas.height);
    draw(ctx);
  }, [draw]);
  return <canvas ref={ref} width={400} height={200} style={{ background: "#fff" }} />;
};

const pads: Draw[] = [
  // Thin and thick.
  (c) => {
    c.font = "bold 48px Arial";
    c.strokeStyle = "#0f172a";
    c.strokeText("Outline 1px", 20, 70);
    c.lineWidth = 4;
    c.strokeStyle = "#2563eb";
    c.strokeText("Thick 4px", 20, 150);
  },
  // Joins.
  (c) => {
    c.font = "900 64px Helvetica";
    c.lineWidth = 8;
    c.strokeStyle = "#16a34a";
    c.lineJoin = "round";
    c.strokeText("MVW", 20, 80);
    c.lineJoin = "bevel";
    c.strokeStyle = "#dc2626";
    c.strokeText("MVW", 210, 80);
    c.lineJoin = "miter";
    c.miterLimit = 2;
    c.strokeStyle = "#9333ea";
    c.strokeText("MVW", 20, 170);
    c.miterLimit = 10;
    c.strokeStyle = "#ea580c";
    c.strokeText("MVW", 210, 170);
  },
  // Stroke over a fill, and under one.
  (c) => {
    c.font = "bold 60px 'Times New Roman'";
    c.fillStyle = "#facc15";
    c.lineWidth = 3;
    c.strokeStyle = "#78350f";
    c.fillText("Over", 20, 80);
    c.strokeText("Over", 20, 80);
    c.lineWidth = 10;
    c.lineJoin = "round";
    c.strokeStyle = "#1e3a8a";
    c.strokeText("Under", 20, 170);
    c.fillText("Under", 20, 170);
  },
  // A gradient's stroke, globalAlpha.
  (c) => {
    c.font = "bold 72px Arial";
    const g = c.createLinearGradient(20, 0, 380, 0);
    g.addColorStop(0, "#ec4899");
    g.addColorStop(1, "#6366f1");
    c.lineWidth = 3;
    c.strokeStyle = g;
    c.strokeText("Gradient", 20, 90);
    c.globalAlpha = 0.5;
    c.lineWidth = 2;
    c.strokeStyle = "#000";
    c.strokeText("Faded", 20, 175);
  },
  // A shadow, a transform.
  (c) => {
    c.font = "bold 50px Arial";
    c.shadowColor = "rgba(37, 99, 235, 0.8)";
    c.shadowBlur = 8;
    c.lineWidth = 2;
    c.strokeStyle = "#1d4ed8";
    c.strokeText("Glow", 20, 70);
    c.shadowColor = "transparent";
    c.translate(220, 150);
    c.rotate(-0.2);
    c.scale(1.5, 1);
    c.lineWidth = 1.5;
    c.strokeStyle = "#be123c";
    c.strokeText("Turned", -60, 0);
  },
  // maxWidth, centered, a synthetic bold, letter spacing.
  (c) => {
    c.font = "bold 40px 'Hiragino Sans GB'";
    c.lineWidth = 1;
    c.strokeStyle = "#0f766e";
    c.textAlign = "center";
    c.strokeText("Squeezed into 200 pixels", 200, 60, 200);
    c.font = "bold 44px Menlo";
    c.textAlign = "left";
    c.letterSpacing = "6px";
    c.strokeStyle = "#7c2d12";
    c.lineWidth = 1.5;
    c.strokeText("{ mono }", 20, 150);
  },
];

export const CanvasStroke: React.FC = () => (
  <AbsoluteFill style={{ background: "#e2e8f0", padding: 30, flexDirection: "row", flexWrap: "wrap", gap: 20, alignContent: "flex-start" }}>
    {pads.map((d, i) => (
      <Pad key={i} draw={d} />
    ))}
  </AbsoluteFill>
);
