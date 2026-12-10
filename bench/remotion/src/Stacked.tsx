// Several shadows under one picture in an SVG filter, as Figma exports
// them (each from the alpha made all or nothing, moved, blurred, cut out
// under the shape, tinted, blended over the ones before), and the same
// without the cut, in colors, with a glow among them, on a box too.

import React from "react";
import { AbsoluteFill } from "remotion";

const figma = (id: string, shadows: { dy: number; blur: number; color: string }[]) => (
  <filter id={id} x="-50%" y="-50%" width="200%" height="200%" filterUnits="objectBoundingBox" colorInterpolationFilters="sRGB">
    <feFlood floodOpacity="0" result="BackgroundImageFix" />
    {shadows.map((s, i) => (
      <React.Fragment key={i}>
        <feColorMatrix in="SourceAlpha" type="matrix" values="0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 127 0" result="hardAlpha" />
        <feOffset dy={s.dy} />
        <feGaussianBlur stdDeviation={s.blur} />
        <feComposite in2="hardAlpha" operator="out" />
        <feColorMatrix type="matrix" values={s.color} />
        <feBlend mode="normal" in2={i === 0 ? "BackgroundImageFix" : `effect${i}_dropShadow`} result={`effect${i + 1}_dropShadow`} />
      </React.Fragment>
    ))}
    <feBlend mode="normal" in="SourceGraphic" in2={`effect${shadows.length}_dropShadow`} result="shape" />
  </filter>
);

export const Stacked: React.FC = () => (
  <AbsoluteFill style={{ background: "#eef2f7" }}>
    <svg width={1280} height={720} style={{ position: "absolute" }}>
      {figma("two", [
        { dy: 4, blur: 2, color: "0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0.25 0" },
        { dy: 16, blur: 12, color: "0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0.15 0" },
      ])}
      {figma("three", [
        { dy: 2, blur: 1, color: "0 0 0 0 0.1 0 0 0 0 0.1 0 0 0 0 0.4 0 0 0 0.3 0" },
        { dy: 10, blur: 8, color: "0 0 0 0 0.2 0 0 0 0 0.1 0 0 0 0 0.6 0 0 0 0.25 0" },
        { dy: 30, blur: 24, color: "0 0 0 0 0.5 0 0 0 0 0.1 0 0 0 0 0.7 0 0 0 0.2 0" },
      ])}
      <filter id="soft" x="-50%" y="-50%" width="200%" height="200%">
        <feDropShadow dx={0} dy={2} stdDeviation={2} floodColor="#0f172a" floodOpacity={0.3} result="a" />
        <feGaussianBlur in="SourceAlpha" stdDeviation={14} result="b0" />
        <feOffset in="b0" dx={10} dy={20} result="b1" />
        <feFlood floodColor="#2563eb" floodOpacity={0.35} />
        <feComposite in2="b1" operator="in" result="b" />
        <feGaussianBlur in="SourceGraphic" stdDeviation={10} result="g" />
        <feMerge>
          <feMergeNode in="g" />
          <feMergeNode in="b" />
          <feMergeNode in="SourceGraphic" />
        </feMerge>
      </filter>
      <rect x={60} y={60} width={300} height={180} rx={20} fill="#ffffff" filter="url(#two)" />
      <rect x={480} y={60} width={300} height={180} rx={20} fill="#f8fafc" filter="url(#three)" />
      <g filter="url(#soft)">
        <rect x={900} y={60} width={300} height={180} rx={20} fill="#fde047" />
      </g>
      <circle cx={210} cy={460} r={90} fill="#22c55e" filter="url(#three)" />
    </svg>
    <div style={{ position: "absolute", left: 480, top: 380, width: 300, height: 180, borderRadius: 24, background: "#ffffff", filter: "url(#two)" }} />
    <div style={{ position: "absolute", left: 900, top: 380, width: 300, height: 180, borderRadius: 24, background: "#a78bfa", filter: "url(#three)" }} />
  </AbsoluteFill>
);
