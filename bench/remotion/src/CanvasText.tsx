// Text on a <canvas>: fonts and sizes, textAlign and textBaseline,
// maxWidth, transforms, letterSpacing, and layout from measureText(), to
// compare ngm's render with Chromium's (`bench/compare.py CanvasText`).
import React, { useEffect, useRef } from "react";
import { AbsoluteFill, useCurrentFrame } from "remotion";

type Draw = (ctx: CanvasRenderingContext2D, frame: number) => void;

const Pad: React.FC<{ label: string; draw: Draw; width?: number; height?: number; style?: React.CSSProperties }> = ({
  label,
  draw,
  width = 420,
  height = 220,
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

const fonts: Draw = (c) => {
  const rows: [string, string][] = [
    ["13px Arial", "Arial 13px: The quick brown fox"],
    ["bold 18px Helvetica", "Helvetica bold 18: jumps over"],
    ["italic 22px 'Times New Roman'", "Times italic 22: the lazy dog"],
    ["20px Menlo", "Menlo 20: {code} => 42"],
    ["24.5px serif", "serif 24.5px: Qwerty"],
    ["300 30px sans-serif", "sans 300 30px"],
  ];
  let y = 26;
  for (const [font, text] of rows) {
    c.font = font;
    c.fillStyle = "#0f172a";
    c.fillText(text, 10, y);
    y += 34;
  }
};

const aligns: Draw = (c) => {
  c.strokeStyle = "#e11d48";
  c.lineWidth = 1;
  c.beginPath();
  c.moveTo(210.5, 0);
  c.lineTo(210.5, 220);
  c.stroke();
  c.font = "20px Arial";
  c.fillStyle = "#1d4ed8";
  const aligns: CanvasTextAlign[] = ["left", "center", "right", "start", "end"];
  aligns.forEach((a, i) => {
    c.textAlign = a;
    c.fillText(`align ${a}`, 210, 30 + i * 40);
  });
};

const baselines: Draw = (c) => {
  c.strokeStyle = "#e11d48";
  c.lineWidth = 1;
  c.beginPath();
  c.moveTo(0, 110.5);
  c.lineTo(420, 110.5);
  c.stroke();
  c.font = "26px Helvetica";
  c.fillStyle = "#0f172a";
  const list: CanvasTextBaseline[] = ["top", "hanging", "middle", "alphabetic", "ideographic", "bottom"];
  list.forEach((b, i) => {
    c.textBaseline = b;
    c.fillText(b.slice(0, 4), 6 + i * 68, 110);
  });
};

const squeezed: Draw = (c) => {
  c.font = "28px Arial";
  c.fillStyle = "#047857";
  c.fillText("Squeezed into 200px wide", 10, 40, 200);
  c.textAlign = "center";
  c.fillText("Centered and squeezed", 210, 100, 160);
  c.textAlign = "right";
  c.fillText("Not squeezed", 410, 160, 400);
  c.textAlign = "left";
  c.fillText("Nothing", 10, 200, 0);
};

const transformed: Draw = (c, frame) => {
  c.font = "bold 32px Arial";
  c.fillStyle = "#7c3aed";
  c.save();
  c.translate(210, 110);
  c.rotate(-0.2 + frame * 0.004);
  c.textAlign = "center";
  c.textBaseline = "middle";
  c.fillText("Turned text", 0, 0);
  c.restore();
  c.save();
  c.scale(1.6, 0.8);
  c.font = "20px Times New Roman";
  c.fillStyle = "rgba(220, 38, 38, 0.8)";
  c.fillText("Scaled 1.6 by 0.8", 8, 30);
  c.restore();
  c.globalAlpha = 0.5;
  c.font = "24px Menlo";
  c.fillStyle = "#0f172a";
  c.fillText("half alpha", 10, 200);
};

const measured: Draw = (c) => {
  c.font = "bold 24px Arial";
  const words = ["Measured", "words,", "boxed", "by", "measureText"];
  let x = 10;
  for (const w of words) {
    const m = c.measureText(w);
    c.fillStyle = "#fde68a";
    c.fillRect(x - m.actualBoundingBoxLeft, 60 - m.actualBoundingBoxAscent, m.actualBoundingBoxLeft + m.actualBoundingBoxRight, m.actualBoundingBoxAscent + m.actualBoundingBoxDescent);
    c.fillStyle = "#0f172a";
    c.fillText(w, x, 60);
    x += m.width + 8;
  }
  c.font = "16px Arial";
  const m = c.measureText("fontBoundingBox");
  c.fillStyle = "#bfdbfe";
  c.fillRect(10, 130 - m.fontBoundingBoxAscent, m.width, m.fontBoundingBoxAscent + m.fontBoundingBoxDescent);
  c.fillStyle = "#0f172a";
  c.fillText("fontBoundingBox", 10, 130);
  c.letterSpacing = "4px";
  c.fillText("letterSpacing 4px", 10, 180);
};

export const CanvasText: React.FC = () => (
  <AbsoluteFill style={{ background: "#0f172a", padding: 40, display: "grid", gridTemplateColumns: "repeat(3, 440px)", gap: 28 }}>
    <Pad label="fonts and sizes" draw={fonts} />
    <Pad label="textAlign" draw={aligns} />
    <Pad label="textBaseline" draw={baselines} />
    <Pad label="maxWidth" draw={squeezed} />
    <Pad label="transforms, globalAlpha" draw={transformed} />
    <Pad label="measureText, letterSpacing" draw={measured} />
    <Pad label="at half size" draw={fonts} width={420} height={220} style={{ width: 210, height: 110 }} />
  </AbsoluteFill>
);
