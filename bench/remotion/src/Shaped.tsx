// clip-path with a CSS shape on an element in an <svg>: in the stroke's
// tight bounds unless another box is named (fill-box, view-box), turned
// with the element.

import React from "react";
import { AbsoluteFill } from "remotion";

const cell = (i: number): React.CSSProperties => ({ position: "absolute", left: (i % 4) * 300 + 20, top: Math.floor(i / 4) * 220 + 20, background: "#e2e8f0" });
const P: React.FC<{ i: number; clip: string; t?: string }> = ({ i, clip, t }) => (
  <svg width={260} height={180} style={cell(i)}>
    <path d="M40 140 L130 40 L220 140" fill="#fde68a" stroke="#1d4ed8" strokeWidth={24} strokeLinejoin="miter" transform={t} style={{ clipPath: clip }} />
  </svg>
);

export const Shaped: React.FC = () => (
  <AbsoluteFill style={{ background: "#fff" }}>
    <P i={0} clip="inset(0 0 0 0)" />
    <P i={1} clip="inset(0 50% 0 0)" />
    <P i={2} clip="inset(0 50% 0 0) fill-box" />
    <P i={3} clip="inset(0 50% 0 0) stroke-box" />
    <P i={4} clip="circle(40%)" />
    <P i={5} clip="inset(10px) view-box" />
    <P i={6} clip="polygon(0 0, 100% 0, 0 100%)" />
    <P i={7} clip="inset(0 30% 0 0 round 20px)" t="rotate(10 130 90)" />
  </AbsoluteFill>
);
