// SVG's feMorphology: shapes and text made thicker and thinner, each
// channel of a picture, one way only, radii between whole pixels, an
// outline (the alpha made thicker, flooded, under the text), a spread
// glow (made thicker, then blurred), on a box of the page, scaled.

import React from "react";
import { AbsoluteFill, staticFile } from "remotion";

const at = (i: number): React.CSSProperties => ({ position: "absolute", left: (i % 4) * 320 + 20, top: Math.floor(i / 4) * 176 + 20 });

const Shapes: React.FC<{ i: number; filter: string }> = ({ i, filter }) => (
  <svg width={280} height={150} style={at(i)}>
    <g filter={`url(#${filter})`}>
      <rect x={30} y={30} width={80} height={60} rx={8} fill="#2563eb" />
      <circle cx={170} cy={70} r={34} fill="#db2777" fillOpacity={0.7} />
      <path d="M 40 120 L 250 110" stroke="#16a34a" strokeWidth={3} />
      <text x={200} y={135} fontFamily="Helvetica" fontSize={22} fontWeight={700} fill="#111">Ab</text>
    </g>
  </svg>
);

const Word: React.FC<{ i: number; filter: string; color?: string }> = ({ i, filter, color = "#fff" }) => (
  <svg width={280} height={150} style={at(i)}>
    <text x={20} y={95} fontFamily="Helvetica" fontSize={64} fontWeight={700} fill={color} filter={`url(#${filter})`}>
      Wavy
    </text>
  </svg>
);

export const Morphology: React.FC = () => (
  <AbsoluteFill style={{ background: "#f4f1ea" }}>
    <svg width={0} height={0} style={{ position: "absolute" }}>
      <filter id="thick">
        <feMorphology operator="dilate" radius={3} />
      </filter>
      <filter id="thin">
        <feMorphology operator="erode" radius={2} />
      </filter>
      <filter id="across">
        <feMorphology operator="dilate" radius="5 0" />
      </filter>
      <filter id="half">
        <feMorphology operator="dilate" radius={1.5} />
      </filter>
      <filter id="little">
        <feMorphology operator="dilate" radius={0.4} />
      </filter>
      <filter id="outline">
        <feMorphology in="SourceAlpha" operator="dilate" radius={4} result="thick" />
        <feFlood floodColor="#111827" />
        <feComposite in2="thick" operator="in" />
        <feMerge>
          <feMergeNode />
          <feMergeNode in="SourceGraphic" />
        </feMerge>
      </filter>
      <filter id="spread" x="-30%" y="-30%" width="160%" height="160%">
        <feMorphology in="SourceAlpha" operator="dilate" radius={3} />
        <feGaussianBlur stdDeviation={6} result="soft" />
        <feFlood floodColor="#7c3aed" floodOpacity={0.8} />
        <feComposite in2="soft" operator="in" />
        <feMerge>
          <feMergeNode />
          <feMergeNode in="SourceGraphic" />
        </feMerge>
      </filter>
      <filter id="haloed" x="-30%" y="-30%" width="160%" height="160%">
        <feMorphology operator="dilate" radius={2} />
        <feGaussianBlur stdDeviation={4} />
        <feMerge>
          <feMergeNode />
          <feMergeNode in="SourceGraphic" />
        </feMerge>
      </filter>
      <filter id="shadowed" x="-30%" y="-30%" width="160%" height="160%">
        <feMorphology in="SourceAlpha" operator="dilate" radius={3} result="grown" />
        <feGaussianBlur in="grown" stdDeviation={5} />
        <feOffset dx={3} dy={5} result="soft" />
        <feFlood floodColor="#0f766e" />
        <feComposite in2="soft" operator="in" />
        <feMerge>
          <feMergeNode />
          <feMergeNode in="SourceGraphic" />
        </feMerge>
      </filter>
      <filter id="eroded" colorInterpolationFilters="sRGB">
        <feMorphology operator="erode" radius="1 3" />
      </filter>
    </svg>
    <Shapes i={0} filter="thick" />
    <Shapes i={1} filter="thin" />
    <Shapes i={2} filter="across" />
    <Shapes i={3} filter="half" />
    <Shapes i={4} filter="little" />
    <Word i={5} filter="outline" />
    <Word i={6} filter="spread" color="#fde047" />
    <Word i={7} filter="haloed" color="#2563eb" />
    <img src={staticFile("ramps.png")} style={{ ...at(8), width: 256, height: 80, filter: "url(#thin)" }} />
    <img src={staticFile("ramps.png")} style={{ ...at(9), width: 256, height: 80, filter: "url(#eroded)" }} />
    <div style={{ ...at(10), width: 260, fontFamily: "Helvetica", fontSize: 48, fontWeight: 700, color: "#f97316", filter: "url(#shadowed)" }}>Box text</div>
    <div style={{ ...at(11), transform: "scale(2)", transformOrigin: "0 0" }}>
      <svg width={140} height={70}>
        <g filter="url(#outline)">
          <text x={10} y={45} fontFamily="Helvetica" fontSize={32} fontWeight={700} fill="#fff">Big</text>
        </g>
      </svg>
    </div>
  </AbsoluteFill>
);
