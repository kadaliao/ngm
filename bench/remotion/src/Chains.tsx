// SVG filters in a CSS filter list on boxes of the page, each on what the
// list before it made: after and before blurs and color functions, two
// SVG filters in a row, a drop shadow after one, and a name with no
// filter in a list.

import React from "react";
import { AbsoluteFill, staticFile } from "remotion";

const at = (i: number): React.CSSProperties => ({ position: "absolute", left: (i % 4) * 320 + 30, top: Math.floor(i / 4) * 230 + 30 });

const Card: React.FC<{ i: number; filter: string }> = ({ i, filter }) => (
  <div style={{ ...at(i), width: 240, height: 150, filter }}>
    <div style={{ position: "absolute", left: 0, top: 0, width: 150, height: 100, borderRadius: 16, background: "linear-gradient(135deg, #2563eb, #db2777)" }} />
    <div style={{ position: "absolute", left: 110, top: 50, width: 110, height: 90, borderRadius: 55, background: "#16a34a" }} />
    <div style={{ position: "absolute", left: 14, top: 110, fontFamily: "Helvetica", fontSize: 30, fontWeight: 700, color: "#f59e0b" }}>Chain</div>
  </div>
);

export const Chains: React.FC = () => (
  <AbsoluteFill style={{ background: "#f8fafc" }}>
    <svg width={0} height={0} style={{ position: "absolute" }}>
      <filter id="poster" colorInterpolationFilters="sRGB">
        <feComponentTransfer>
          <feFuncR type="discrete" tableValues="0 0.5 1" />
          <feFuncG type="discrete" tableValues="0 0.5 1" />
          <feFuncB type="discrete" tableValues="0 0.5 1" />
        </feComponentTransfer>
      </filter>
      <filter id="glow" x="-20%" y="-20%" width="140%" height="140%">
        <feGaussianBlur stdDeviation={5} />
        <feMerge>
          <feMergeNode />
          <feMergeNode in="SourceGraphic" />
        </feMerge>
      </filter>
      <filter id="thick">
        <feMorphology operator="dilate" radius={3} />
      </filter>
      <filter id="duo">
        <feColorMatrix type="saturate" values="0" />
        <feComponentTransfer>
          <feFuncR type="table" tableValues="0.1 1" />
          <feFuncG type="table" tableValues="0.1 0.6" />
          <feFuncB type="table" tableValues="0.4 0.1" />
        </feComponentTransfer>
      </filter>
    </svg>
    <Card i={0} filter="url(#poster) blur(2px)" />
    <Card i={1} filter="blur(3px) url(#poster)" />
    <Card i={2} filter="brightness(1.3) url(#duo) opacity(0.8)" />
    <Card i={3} filter="url(#thick) url(#duo)" />
    <Card i={4} filter="url(#glow) drop-shadow(6px 8px 4px rgba(0, 0, 0, 0.5))" />
    <Card i={5} filter="grayscale(1) url(#glow) hue-rotate(90deg)" />
    <Card i={6} filter="url(#missing) blur(4px)" />
    <Card i={7} filter="sepia(1) url(#missing)" />
    <img src={staticFile("ramps.png")} style={{ ...at(8), width: 256, height: 80, filter: "contrast(1.5) url(#poster)" }} />
    <img src={staticFile("ramps.png")} style={{ ...at(9), width: 256, height: 80, filter: "url(#duo) saturate(2)" }} />
  </AbsoluteFill>
);
