// SVG <pattern> fills: dots and grids in user units, tiles in bounding-box
// units, a viewBox, patternTransform, content that reaches out of its
// tile, gradients in a tile, shapes that aren't boxes.

import React from "react";
import { AbsoluteFill } from "remotion";

const W = 440;
const H = 320;

const Case: React.FC<{ i: number; children: React.ReactNode; svg?: React.SVGProps<SVGSVGElement> }> = ({ i, children, svg }) => (
  <svg width={W} height={H} style={{ position: "absolute", left: (i % 4) * 470 + 25, top: Math.floor(i / 4) * 350 + 20 }} {...svg}>
    {children}
  </svg>
);

export const Tiles: React.FC = () => (
  <AbsoluteFill style={{ background: "#f6f3ea" }}>
    {/* Dots on a map's land: the tile in user units. */}
    <Case i={0}>
      <pattern id="t0" width={9} height={9} patternUnits="userSpaceOnUse"><circle cx={4.5} cy={4.5} r={1.7} fill="#3b6fb6" /></pattern>
      <path d="M20 40 C120 -20 300 20 420 60 S380 260 300 300 S60 300 20 200 Z" fill="#dbe7f7" />
      <path d="M20 40 C120 -20 300 20 420 60 S380 260 300 300 S60 300 20 200 Z" fill="url(#t0)" />
    </Case>
    {/* A grid: lines on the tile's edges, half of each cut off. */}
    <Case i={1}>
      <pattern id="t1" width={40} height={40} patternUnits="userSpaceOnUse"><path d="M40 0H0V40" fill="none" stroke="#1f2937" strokeWidth={2} /></pattern>
      <rect width={W} height={H} fill="#fff" />
      <rect width={W} height={H} fill="url(#t1)" />
    </Case>
    {/* Bounding-box units for the tile and its content. */}
    <Case i={2}>
      <pattern id="t2" width={0.25} height={0.25} patternContentUnits="objectBoundingBox"><circle cx={0.125} cy={0.125} r={0.1} fill="#e4572e" /></pattern>
      <rect x={20} y={20} width={400} height={280} fill="url(#t2)" stroke="#111" />
    </Case>
    {/* A viewBox fitted into the tile. */}
    <Case i={3}>
      <pattern id="t3" width="20%" height="25%" viewBox="0 0 10 10"><rect width={10} height={10} fill="#17bebb" /><path d="M0 10L5 0L10 10Z" fill="#2e282a" /></pattern>
      <rect x={20} y={20} width={400} height={280} fill="url(#t3)" />
    </Case>
    {/* Turned: hatching. */}
    <Case i={4}>
      <pattern id="t4" width={12} height={12} patternUnits="userSpaceOnUse" patternTransform="rotate(45)"><rect width={12} height={4} fill="#6a4c93" /></pattern>
      <circle cx={220} cy={160} r={140} fill="url(#t4)" stroke="#6a4c93" strokeWidth={3} />
    </Case>
    {/* The tile moved, scaled and skewed. */}
    <Case i={5}>
      <pattern id="t5" x={7} y={11} width={30} height={20} patternUnits="userSpaceOnUse" patternTransform="translate(5 3) scale(1.5 1) skewX(20)"><rect x={2} y={2} width={26} height={16} rx={4} fill="#ffca3a" stroke="#8a5a00" /></pattern>
      <rect x={10} y={10} width={420} height={300} rx={30} fill="url(#t5)" />
    </Case>
    {/* Content that reaches out of its tile is cut to it. */}
    <Case i={6}>
      <pattern id="t6" width={50} height={50} patternUnits="userSpaceOnUse"><circle cx={0} cy={0} r={30} fill="#8ac926" /><circle cx={50} cy={50} r={14} fill="#1982c4" /></pattern>
      <rect x={10} y={10} width={420} height={300} fill="url(#t6)" />
    </Case>
    {/* A gradient in the tile; the fill faded. */}
    <Case i={7}>
      <linearGradient id="t7g" x1={0} y1={0} x2={1} y2={1}><stop offset={0} stopColor="#ff595e" /><stop offset={1} stopColor="#1982c4" /></linearGradient>
      <pattern id="t7" width={60} height={60} patternUnits="userSpaceOnUse"><rect x={5} y={5} width={50} height={50} fill="url(#t7g)" /></pattern>
      <rect x={10} y={10} width={420} height={300} fill="url(#t7)" fillOpacity={0.6} stroke="#333" strokeWidth={4} />
    </Case>
    {/* A shape with a hole, filled even-odd; the stroke under the fill. */}
    <Case i={8}>
      <pattern id="t8" width={16} height={16} patternUnits="userSpaceOnUse"><rect width={8} height={8} fill="#222" /><rect x={8} y={8} width={8} height={8} fill="#222" /></pattern>
      <path d="M20 20H420V300H20Z M120 90H320V230H120Z" fill="url(#t8)" fillRule="evenodd" stroke="#e4572e" strokeWidth={10} paintOrder="stroke" />
    </Case>
    {/* In an <svg> scaled up, and one scaled down. */}
    <Case i={9} svg={{ viewBox: "0 0 110 80" }}>
      <pattern id="t9" width={10} height={10} patternUnits="userSpaceOnUse"><circle cx={5} cy={5} r={3} fill="#3b6fb6" /><path d="M0 0H10" stroke="#111" strokeWidth={0.5} /></pattern>
      <rect x={5} y={5} width={100} height={70} fill="url(#t9)" />
    </Case>
    <Case i={10} svg={{ viewBox: "0 0 1760 1280" }}>
      <pattern id="t10" width={64} height={64} patternUnits="userSpaceOnUse"><path d="M32 4L60 32L32 60L4 32Z" fill="#f4a259" stroke="#5b8e7d" strokeWidth={6} /></pattern>
      <rect x={40} y={40} width={1680} height={1200} fill="url(#t10)" />
    </Case>
    {/* Inherited by a group's shapes; a tile of no size paints nothing. */}
    <Case i={11}>
      <pattern id="t11" width={24} height={24} patternUnits="userSpaceOnUse"><circle cx={12} cy={12} r={9} fill="none" stroke="#bc4749" strokeWidth={3} /></pattern>
      <pattern id="t11none" width={0} height={24} patternUnits="userSpaceOnUse"><rect width={24} height={24} fill="red" /></pattern>
      <g fill="url(#t11)">
        <rect x={10} y={10} width={200} height={300} />
        <ellipse cx={330} cy={90} rx={90} ry={70} />
      </g>
      <rect x={240} y={190} width={180} height={110} fill="url(#t11none)" stroke="#386641" strokeWidth={4} />
    </Case>
  </AbsoluteFill>
);
