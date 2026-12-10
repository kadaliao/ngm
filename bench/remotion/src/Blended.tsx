// mix-blend-mode on elements in an <svg>: with what is under them there,
// and through the <svg> with the page (it is not isolated), up to a
// group that isolates (a clip path, opacity, isolation: isolate).

import React from "react";
import { AbsoluteFill } from "remotion";

const cell = (i: number): React.CSSProperties => ({ position: "absolute", left: (i % 4) * 300 + 20, top: Math.floor(i / 4) * 220 + 20 });
const bg: React.CSSProperties = { position: "absolute", width: 260, height: 180, background: "linear-gradient(90deg, #ef4444, #3b82f6)" };

export const Blended: React.FC = () => (
  <AbsoluteFill style={{ background: "#fff" }}>
    {/* 0: straight in the svg, over the page */}
    <div style={cell(0)}><div style={bg} /><svg width={260} height={180} style={{ position: "absolute" }}>
      <rect x={20} y={20} width={220} height={140} fill="#16a34a" style={{ mixBlendMode: "difference" }} />
    </svg></div>
    {/* 1: in a <g clip-path> */}
    <div style={cell(1)}><div style={bg} /><svg width={260} height={180} style={{ position: "absolute" }}>
      <defs><clipPath id="blended-c1"><circle cx={130} cy={90} r={80} /></clipPath></defs>
      <g clipPath="url(#blended-c1)"><rect x={20} y={20} width={220} height={140} fill="#16a34a" style={{ mixBlendMode: "difference" }} /></g>
    </svg></div>
    {/* 2: in a <g opacity> */}
    <div style={cell(2)}><div style={bg} /><svg width={260} height={180} style={{ position: "absolute" }}>
      <g opacity={0.9}><rect x={20} y={20} width={220} height={140} fill="#16a34a" style={{ mixBlendMode: "difference" }} /></g>
    </svg></div>
    {/* 3: over a sibling, soft-light with opacity */}
    <div style={cell(3)}><svg width={260} height={180} style={{ position: "absolute" }}>
      <rect width={260} height={180} fill="#2d343c" />
      <circle cx={130} cy={90} r={70} fill="#fef3c7" opacity={0.85} style={{ mixBlendMode: "soft-light" }} />
      <circle cx={60} cy={60} r={40} fill="#f97316" style={{ mixBlendMode: "screen" }} />
    </svg></div>
    {/* 4: in a <g transform> */}
    <div style={cell(4)}><div style={bg} /><svg width={260} height={180} style={{ position: "absolute" }}>
      <g transform="rotate(10 130 90)"><rect x={20} y={20} width={220} height={140} fill="#16a34a" style={{ mixBlendMode: "multiply" }} /></g>
    </svg></div>
    {/* 5: on a <g> */}
    <div style={cell(5)}><div style={bg} /><svg width={260} height={180} style={{ position: "absolute" }}>
      <g style={{ mixBlendMode: "screen" }}><rect x={20} y={20} width={110} height={140} fill="#16a34a" /><rect x={100} y={60} width={120} height={80} fill="#a855f7" /></g>
    </svg></div>
    {/* 6: isolation on the svg */}
    <div style={cell(6)}><div style={bg} /><svg width={260} height={180} style={{ position: "absolute", isolation: "isolate" }}>
      <rect x={20} y={20} width={220} height={140} fill="#16a34a" style={{ mixBlendMode: "difference" }} />
    </svg></div>
    {/* 7: color-burn */}
    <div style={cell(7)}><div style={bg} /><svg width={260} height={180} style={{ position: "absolute" }}>
      <rect x={20} y={20} width={220} height={140} fill="#facc15" style={{ mixBlendMode: "color-burn" }} />
    </svg></div>
  </AbsoluteFill>
);
