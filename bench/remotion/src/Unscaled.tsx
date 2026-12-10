// vector-effect="non-scaling-stroke": strokes as wide in the <svg>'s space
// whatever the viewBox and transforms in it scale them by (a CSS transform
// on the <svg> still scales them), dashed and turned too.

import React from "react";
import { AbsoluteFill } from "remotion";

const cell = (i: number): React.CSSProperties => ({ position: "absolute", left: (i % 3) * 420 + 20, top: Math.floor(i / 3) * 240 + 20, background: "#f8fafc" });
const ns = { vectorEffect: "non-scaling-stroke" } as const;

export const Unscaled: React.FC = () => (
  <AbsoluteFill style={{ background: "#fff" }}>
    <svg width={400} height={200} viewBox="0 0 100 50" style={cell(0)}>
      <path d="M10 10 L90 10 L60 40 Z" fill="#fde68a" stroke="#1d4ed8" strokeWidth={2} {...ns} />
    </svg>
    <svg width={400} height={200} viewBox="0 0 100 50" style={cell(1)}>
      <path d="M10 10 L90 10 L60 40 Z" fill="#fde68a" stroke="#1d4ed8" strokeWidth={2} />
    </svg>
    <svg width={400} height={200} style={cell(2)}>
      <g transform="scale(4 1)">
        <circle cx={50} cy={100} r={40} fill="none" stroke="#dc2626" strokeWidth={3} {...ns} />
        <circle cx={50} cy={100} r={20} fill="none" stroke="#16a34a" strokeWidth={3} />
      </g>
    </svg>
    <svg width={200} height={100} viewBox="0 0 50 25" style={{ ...cell(3), transform: "scale(2)", transformOrigin: "0 0" }}>
      <rect x={5} y={5} width={40} height={15} rx={3} fill="none" stroke="#7c3aed" strokeWidth={1} {...ns} />
    </svg>
    <svg width={400} height={200} viewBox="0 0 40 20" style={cell(4)}>
      <path d="M2 10 C 10 0, 30 20, 38 10" fill="none" stroke="#0f172a" strokeWidth={1.5} strokeDasharray="6 3" strokeLinecap="round" {...ns} />
    </svg>
    <svg width={400} height={200} style={cell(5)}>
      <g transform="translate(200 100) rotate(30) scale(5 2)">
        <line x1={-30} y1={0} x2={30} y2={0} stroke="#ea580c" strokeWidth={4} {...ns} />
        <rect x={-20} y={-20} width={40} height={40} fill="none" stroke="#0891b2" strokeWidth={2} {...ns} />
      </g>
    </svg>
  </AbsoluteFill>
);
