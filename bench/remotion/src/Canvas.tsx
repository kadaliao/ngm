// A compatibility check like Features: drawing on a <canvas> with its 2D
// context (paths, arcs, strokes, transforms, gradients, clips, compositing,
// Path2D), and canvases sized by their bitmap or scaled by CSS, to compare
// ngm's render with Chromium's (`bench/compare.py Canvas`).
import React, { useEffect, useRef } from "react";
import { AbsoluteFill, useCurrentFrame } from "remotion";

type Draw = (ctx: CanvasRenderingContext2D, frame: number) => void;

const Pad: React.FC<{ label: string; draw: Draw; width?: number; height?: number; style?: React.CSSProperties }> = ({
  label,
  draw,
  width = 280,
  height = 200,
  style,
}) => {
  const ref = useRef<HTMLCanvasElement>(null);
  const frame = useCurrentFrame();
  useEffect(() => {
    const canvas = ref.current!;
    const ctx = canvas.getContext("2d")!;
    ctx.save();
    ctx.clearRect(0, 0, canvas.width, canvas.height);
    draw(ctx, frame);
    ctx.restore();
  }, [frame, draw]);
  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
      <div style={{ font: "14px Arial", color: "#94a3b8" }}>{label}</div>
      <canvas ref={ref} width={width} height={height} style={{ background: "#fff", ...style }} />
    </div>
  );
};

const shapes: Draw = (c) => {
  c.fillStyle = "#2563eb";
  c.fillRect(10, 10, 80, 50);
  c.strokeStyle = "#dc2626";
  c.lineWidth = 6;
  c.strokeRect(110, 10, 80, 50);
  c.beginPath();
  c.arc(240, 35, 25, 0, Math.PI * 1.5);
  c.fillStyle = "rgba(22, 163, 74, 0.7)";
  c.fill();
  c.beginPath();
  c.moveTo(10, 90);
  c.bezierCurveTo(60, 60, 90, 160, 140, 110);
  c.quadraticCurveTo(170, 80, 200, 120);
  c.lineWidth = 4;
  c.strokeStyle = "#7c3aed";
  c.stroke();
  c.beginPath();
  c.ellipse(240, 110, 30, 15, Math.PI / 6, 0, Math.PI * 2);
  c.fillStyle = "hsl(30 90% 55%)";
  c.fill();
  c.beginPath();
  c.roundRect(10, 140, 120, 50, [20, 4, 12]);
  c.fillStyle = "#0ea5e9";
  c.fill();
  c.beginPath();
  c.moveTo(150, 190);
  c.arcTo(270, 190, 270, 140, 30);
  c.lineTo(270, 140);
  c.lineWidth = 3;
  c.strokeStyle = "#111";
  c.stroke();
};

const lines: Draw = (c) => {
  c.lineWidth = 14;
  const caps: CanvasLineCap[] = ["butt", "round", "square"];
  caps.forEach((cap, i) => {
    c.lineCap = cap;
    c.beginPath();
    c.moveTo(30, 30 + i * 30);
    c.lineTo(120, 30 + i * 30);
    c.stroke();
  });
  const joins: CanvasLineJoin[] = ["miter", "round", "bevel"];
  joins.forEach((join, i) => {
    c.lineJoin = join;
    c.lineCap = "butt";
    c.beginPath();
    c.moveTo(150 + i * 42, 80);
    c.lineTo(165 + i * 42, 20);
    c.lineTo(180 + i * 42, 80);
    c.strokeStyle = "#0f766e";
    c.stroke();
  });
  c.lineJoin = "miter";
  c.miterLimit = 2;
  c.beginPath();
  c.moveTo(20, 170);
  c.lineTo(50, 120);
  c.lineTo(80, 170);
  c.strokeStyle = "#b45309";
  c.stroke();
  c.setLineDash([12, 6, 3]);
  c.lineDashOffset = 4;
  c.lineWidth = 4;
  c.strokeStyle = "#be185d";
  c.beginPath();
  c.moveTo(110, 120);
  c.lineTo(270, 120);
  c.arc(190, 160, 30, 0, Math.PI * 2);
  c.stroke();
};

const transforms: Draw = (c, frame) => {
  c.translate(140, 100);
  for (let i = 0; i < 8; i++) {
    c.save();
    c.rotate((i * Math.PI) / 4 + frame / 30);
    c.fillStyle = `hsl(${i * 45} 80% 50%)`;
    c.fillRect(20, -8, 60, 16);
    c.restore();
  }
  c.save();
  c.scale(3, 1);
  c.beginPath();
  c.arc(0, 0, 14, 0, Math.PI * 2);
  c.lineWidth = 4;
  c.strokeStyle = "#111";
  c.stroke();
  c.restore();
  c.setTransform(1, 0.3, -0.2, 1, 20, 150);
  c.fillStyle = "#334155";
  c.fillRect(0, 0, 50, 30);
  const m = c.getTransform();
  c.setTransform(m.a, 0, 0, m.d, 200, 150);
  c.strokeRect(0, 0, 50, 30);
};

const gradients: Draw = (c) => {
  const l = c.createLinearGradient(10, 0, 130, 0);
  l.addColorStop(0, "#ef4444");
  l.addColorStop(0.5, "rgba(59, 130, 246, 0)");
  l.addColorStop(1, "#22c55e");
  c.fillStyle = l;
  c.fillRect(10, 10, 120, 80);
  const r = c.createRadialGradient(200, 50, 5, 215, 55, 45);
  r.addColorStop(0, "#fde047");
  r.addColorStop(0.6, "#f97316");
  r.addColorStop(1, "rgba(124, 58, 237, 0)");
  c.fillStyle = r;
  c.fillRect(150, 5, 120, 90);
  const k = c.createConicGradient(Math.PI / 4, 70, 150);
  k.addColorStop(0, "#06b6d4");
  k.addColorStop(0.5, "#a855f7");
  k.addColorStop(0.5, "#facc15");
  k.addColorStop(1, "#06b6d4");
  c.fillStyle = k;
  c.beginPath();
  c.arc(70, 150, 40, 0, Math.PI * 2);
  c.fill();
  c.save();
  c.translate(150, 110);
  c.scale(1.5, 0.75);
  const s = c.createLinearGradient(0, 0, 80, 0);
  s.addColorStop(0, "#0f172a");
  s.addColorStop(1, "#e2e8f0");
  c.strokeStyle = s;
  c.lineWidth = 10;
  c.strokeRect(10, 10, 60, 90);
  c.restore();
};

const clipping: Draw = (c) => {
  c.save();
  c.beginPath();
  c.arc(80, 100, 70, 0, Math.PI * 2);
  c.clip();
  for (let i = 0; i < 10; i++) {
    c.fillStyle = i % 2 ? "#1d4ed8" : "#93c5fd";
    c.fillRect(i * 16, 0, 16, 200);
  }
  c.beginPath();
  c.rect(60, 0, 200, 120);
  c.clip();
  c.fillStyle = "rgba(220, 38, 38, 0.6)";
  c.fillRect(0, 0, 280, 200);
  c.restore();
  const ring = new Path2D();
  ring.arc(210, 100, 55, 0, Math.PI * 2);
  ring.arc(210, 100, 30, 0, Math.PI * 2);
  c.save();
  c.clip(ring, "evenodd");
  c.fillStyle = "#16a34a";
  c.fillRect(140, 30, 140, 140);
  c.restore();
};

const compositing: Draw = (c) => {
  const ops: GlobalCompositeOperation[] = ["multiply", "destination-out", "destination-in", "lighter", "xor", "source-atop"];
  ops.forEach((op, i) => {
    const x = (i % 3) * 92 + 6;
    const y = Math.floor(i / 3) * 98 + 8;
    c.save();
    c.beginPath();
    c.rect(x, y, 86, 90);
    c.clip();
    c.fillStyle = "#3b82f6";
    c.fillRect(x + 6, y + 6, 50, 50);
    c.globalCompositeOperation = op;
    c.fillStyle = "#f59e0b";
    c.beginPath();
    c.arc(x + 54, y + 54, 28, 0, Math.PI * 2);
    c.fill();
    c.restore();
  });
};

const alphaAndCopy: Draw = (c) => {
  c.fillStyle = "#0f172a";
  c.fillRect(0, 0, 280, 200);
  c.globalAlpha = 0.5;
  c.fillStyle = "#f43f5e";
  c.fillRect(20, 20, 120, 80);
  c.fillStyle = "#38bdf8";
  c.fillRect(80, 60, 120, 80);
  c.globalAlpha = 1;
  c.save();
  c.beginPath();
  c.rect(160, 100, 110, 90);
  c.clip();
  c.globalCompositeOperation = "copy";
  c.fillStyle = "rgba(250, 204, 21, 0.8)";
  c.beginPath();
  c.arc(215, 145, 35, 0, Math.PI * 2);
  c.fill();
  c.restore();
  c.clearRect(20, 130, 60, 40);
};

const unclipped: Draw = (c) => {
  c.fillStyle = "#1e293b";
  c.beginPath();
  c.arc(80, 100, 60, 0, Math.PI * 2);
  c.fill();
  c.font = "bold 10px Arial";
  c.globalCompositeOperation = "source-in";
  const g = c.createLinearGradient(20, 0, 140, 0);
  g.addColorStop(0, "#f43f5e");
  g.addColorStop(1, "#8b5cf6");
  c.fillStyle = g;
  c.fillRect(0, 0, 140, 200);
  c.globalCompositeOperation = "destination-atop";
  c.fillStyle = "#22c55e";
  c.fillRect(110, 60, 140, 100);
};

const paths: Draw = (c) => {
  const heart = new Path2D("M 70 40 a 25 25 0 0 1 50 0 a 25 25 0 0 1 50 0 q 0 40 -50 80 q -50 -40 -50 -80 z");
  c.fillStyle = "#e11d48";
  c.fill(heart);
  const both = new Path2D();
  both.addPath(heart, { a: 0.5, b: 0, c: 0, d: 0.5, e: 150, f: 110 });
  c.lineWidth = 3;
  c.strokeStyle = "#1e293b";
  c.stroke(both);
  c.beginPath();
  c.moveTo(20, 150);
  c.lineTo(60, 190);
  c.lineTo(100, 150);
  c.closePath();
  c.lineTo(20, 110);
  c.lineWidth = 2;
  c.stroke();
};

const scaled: Draw = (c) => {
  c.fillStyle = "#f8fafc";
  c.fillRect(0, 0, 70, 50);
  c.strokeStyle = "#0f172a";
  c.lineWidth = 1;
  c.beginPath();
  c.moveTo(5, 45);
  c.lineTo(35, 5);
  c.lineTo(65, 45);
  c.stroke();
  c.fillStyle = "#dc2626";
  c.beginPath();
  c.arc(35, 30, 8, 0, Math.PI * 2);
  c.fill();
};

export const Canvas: React.FC = () => (
  <AbsoluteFill style={{ background: "#0f172a", padding: 40, display: "grid", gridTemplateColumns: "repeat(5, 300px)", gap: 28 }}>
    <Pad label="shapes, arcs, curves" draw={shapes} />
    <Pad label="caps, joins, miters, dashes" draw={lines} />
    <Pad label="transforms" draw={transforms} />
    <Pad label="gradients" draw={gradients} />
    <Pad label="clip, nested, even-odd" draw={clipping} />
    <Pad label="composite operations in clips" draw={compositing} />
    <Pad label="globalAlpha, copy, clearRect" draw={alphaAndCopy} />
    <Pad label="Path2D, addPath, closePath" draw={paths} />
    <Pad label="70x50 bitmap at 280x200" draw={scaled} width={70} height={50} style={{ width: 280, height: 200 }} />
    <Pad label="object-fit: contain" draw={scaled} width={70} height={50} style={{ width: 280, height: 120, objectFit: "contain" }} />
    <Pad label="turned 8 degrees" draw={gradients} style={{ transform: "rotate(8deg)" }} />
    <Pad label="source-in, destination-atop" draw={unclipped} />
    <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
      <div style={{ font: "14px Arial", color: "#94a3b8" }}>no size: 300 by 150</div>
      <canvas style={{ background: "#475569" }} />
    </div>
  </AbsoluteFill>
);
