// Inner shadows in SVG filters, as Figma exports them (the alpha made all
// or nothing, less itself moved and blurred: feComposite arithmetic),
// alone, two of them, with drop shadows under the picture, on shapes, on
// text and on a box of the page; to compare ngm's render with Chromium's
// (`bench/compare.py Inner`).
import React from "react";
import { AbsoluteFill } from "remotion";

type Fx = { kind: "drop" | "inner"; dx?: number; dy: number; blur: number; color: string };

const HARD = "0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 127 0";

// Figma's order: drop shadows over a transparent flood, the shape over
// them, inner shadows over that.
const figma = (id: string, effects: Fx[]) => {
  const out: React.ReactNode[] = [<feFlood key="f" floodOpacity="0" result="BackgroundImageFix" />];
  let last = "BackgroundImageFix";
  let n = 0;
  const drops = effects.filter((e) => e.kind === "drop");
  const inners = effects.filter((e) => e.kind === "inner");
  for (const e of drops) {
    n += 1;
    out.push(
      <React.Fragment key={`d${n}`}>
        <feColorMatrix in="SourceAlpha" type="matrix" values={HARD} result="hardAlpha" />
        <feOffset dx={e.dx ?? 0} dy={e.dy} />
        <feGaussianBlur stdDeviation={e.blur} />
        <feComposite in2="hardAlpha" operator="out" />
        <feColorMatrix type="matrix" values={e.color} />
        <feBlend mode="normal" in2={last} result={`effect${n}`} />
      </React.Fragment>,
    );
    last = `effect${n}`;
  }
  out.push(<feBlend key="s" mode="normal" in="SourceGraphic" in2={last} result="shape" />);
  last = "shape";
  for (const e of inners) {
    n += 1;
    out.push(
      <React.Fragment key={`i${n}`}>
        <feColorMatrix in="SourceAlpha" type="matrix" values={HARD} result="hardAlpha" />
        <feOffset dx={e.dx ?? 0} dy={e.dy} />
        <feGaussianBlur stdDeviation={e.blur} />
        <feComposite in2="hardAlpha" operator="arithmetic" k2="-1" k3="1" />
        <feColorMatrix type="matrix" values={e.color} />
        <feBlend mode="normal" in2={last} result={`effect${n}`} />
      </React.Fragment>,
    );
    last = `effect${n}`;
  }
  return (
    <filter id={id} x="-50%" y="-50%" width="200%" height="200%" filterUnits="objectBoundingBox" colorInterpolationFilters="sRGB">
      {out}
    </filter>
  );
};

const black = (a: number) => `0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 ${a} 0`;
const white = (a: number) => `0 0 0 0 1 0 0 0 0 1 0 0 0 0 1 0 0 0 ${a} 0`;
const tint = (r: number, g: number, b: number, a: number) => `0 0 0 0 ${r} 0 0 0 0 ${g} 0 0 0 0 ${b} 0 0 0 ${a} 0`;

export const Inner: React.FC = () => (
  <AbsoluteFill style={{ background: "#e5e7eb" }}>
    <svg width={1280} height={720} style={{ position: "absolute" }}>
      {figma("pressed", [{ kind: "inner", dy: 4, blur: 4, color: black(0.35) }])}
      {figma("bevel", [
        { kind: "inner", dy: 3, blur: 1.5, color: white(0.7) },
        { kind: "inner", dy: -4, blur: 3, color: black(0.3) },
      ])}
      {figma("card", [
        { kind: "drop", dy: 8, blur: 12, color: black(0.2) },
        { kind: "inner", dy: -2, blur: 0, color: tint(0.2, 0.3, 0.9, 0.6) },
      ])}
      {figma("both", [
        { kind: "drop", dy: 2, blur: 2, color: black(0.3) },
        { kind: "drop", dx: 6, dy: 16, blur: 18, color: tint(0.5, 0.1, 0.6, 0.3) },
        { kind: "inner", dx: 3, dy: 3, blur: 6, color: white(0.8) },
        { kind: "inner", dx: -3, dy: -3, blur: 6, color: tint(0.4, 0, 0.3, 0.5) },
      ])}
      <rect x={60} y={60} width={300} height={170} rx={24} fill="#f3f4f6" filter="url(#pressed)" />
      <rect x={480} y={60} width={300} height={170} rx={24} fill="#60a5fa" filter="url(#bevel)" />
      <rect x={900} y={60} width={300} height={170} rx={24} fill="#ffffff" filter="url(#card)" />
      <circle cx={210} cy={430} r={100} fill="#f472b6" filter="url(#both)" />
      <text x={480} y={470} fontFamily="Arial" fontWeight="bold" fontSize={110} fill="#fbbf24" filter="url(#bevel)">
        Inset
      </text>
    </svg>
    <div style={{ position: "absolute", left: 900, top: 340, width: 300, height: 180, borderRadius: 30, background: "#34d399", filter: "url(#both)" }} />
  </AbsoluteFill>
);
