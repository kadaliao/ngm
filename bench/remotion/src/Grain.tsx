// feTurbulence: noise as it is, and as videos use it: a still or changing
// grain over the page (gray, faded, blended), paper's mottle made by a
// color matrix, light and dark specks merged; stitched, scaled, and in
// regions of their own.

import React from "react";
import { AbsoluteFill } from "remotion";

const W = 290;
const H = 190;

const Case: React.FC<{ i: number; id: string; children: React.ReactNode; region?: boolean; linear?: boolean; svg?: React.SVGProps<SVGSVGElement>; rect?: React.SVGProps<SVGRectElement>; style?: React.CSSProperties }> = ({ i, id, children, region = true, linear, svg, rect, style }) => (
  <svg width={W} height={H} style={{ position: "absolute", left: (i % 6) * 316 + 21, top: Math.floor(i / 6) * 212 + 23, ...style }} {...svg}>
    <filter id={id} colorInterpolationFilters={linear ? undefined : "sRGB"} {...(region ? { filterUnits: "userSpaceOnUse", x: 0, y: 0, width: W, height: H } : {})}>
      {children}
    </filter>
    <rect width={W} height={H} filter={`url(#${id})`} {...rect} />
  </svg>
);

const gray = <feColorMatrix type="saturate" values="0" />;

export const Grain: React.FC = () => (
  <AbsoluteFill style={{ background: "linear-gradient(120deg, #f4ead8, #d9c7a3 45%, #5b6c8f)" }}>
    {/* The noise itself. */}
    <Case i={0} id="g0"><feTurbulence type="fractalNoise" baseFrequency="0.05" numOctaves={1} /></Case>
    <Case i={1} id="g1"><feTurbulence type="fractalNoise" baseFrequency="0.05" numOctaves={3} seed={7} /></Case>
    <Case i={2} id="g2"><feTurbulence type="turbulence" baseFrequency="0.02" numOctaves={2} seed={5} /></Case>
    <Case i={3} id="g3"><feTurbulence type="turbulence" baseFrequency="0.03 0.09" numOctaves={4} seed={2.9} stitchTiles="stitch" /></Case>
    <Case i={4} id="g4"><feTurbulence baseFrequency="0.04" /></Case>
    <Case i={5} id="g5" linear><feTurbulence type="fractalNoise" baseFrequency="0.05" numOctaves={2} seed={3} /></Case>

    {/* Grain: fine noise made gray, over the page; faded, blended. */}
    <Case i={6} id="g6" linear><feTurbulence type="fractalNoise" baseFrequency="0.8" numOctaves={3} seed={7} stitchTiles="stitch" />{gray}</Case>
    <Case i={7} id="g7" linear style={{ opacity: 0.3 }}><feTurbulence type="fractalNoise" baseFrequency="0.85" numOctaves={2} stitchTiles="stitch" />{gray}</Case>
    <Case i={8} id="g8" linear style={{ mixBlendMode: "multiply", opacity: 0.5 }}><feTurbulence type="fractalNoise" baseFrequency="0.9" numOctaves={3} seed={7} stitchTiles="stitch" />{gray}</Case>
    <Case i={9} id="g9" linear style={{ mixBlendMode: "overlay", opacity: 0.6 }}><feTurbulence type="fractalNoise" baseFrequency="0.85" numOctaves={2} stitchTiles="stitch" />{gray}</Case>
    <Case i={10} id="g10" rect={{ opacity: 0.5 }}><feTurbulence type="fractalNoise" baseFrequency="0.4" numOctaves={2} seed={11} />{gray}</Case>
    <Case i={11} id="g11"><feTurbulence type="fractalNoise" baseFrequency="0.2" numOctaves={1} seed={9} /><feColorMatrix type="hueRotate" values="120" /></Case>

    {/* Matrices that make alpha: paper's mottle, light and dark specks. */}
    <Case i={12} id="g12" linear><feTurbulence type="fractalNoise" baseFrequency="0.0035" numOctaves={3} seed={3} /><feColorMatrix type="matrix" values="0 0 0 0 0.52  0 0 0 0 0.38  0 0 0 0 0.2  0 0 0 1.6 -0.72" /></Case>
    <Case i={13} id="g13"><feTurbulence type="fractalNoise" baseFrequency="0.02" numOctaves={2} seed={8} /><feColorMatrix type="matrix" values="0 0 0 0 0.1  0 0 0 0 0.2  0 0 0 0 0.5  0 0 0 3 -1.2" /></Case>
    <Case i={14} id="g14">
      <feTurbulence type="fractalNoise" baseFrequency={0.1} numOctaves={2} seed={4} result="noise" />
      <feColorMatrix in="noise" type="matrix" values="0 0 0 0 1  0 0 0 0 1  0 0 0 0 1  2.2 0 0 0 -1.15" result="light" />
      <feColorMatrix in="noise" type="matrix" values="0 0 0 0 0  0 0 0 0 0  0 0 0 0 0  -2.2 0 0 0 1.05" result="dark" />
      <feMerge><feMergeNode in="dark" /><feMergeNode in="light" /></feMerge>
    </Case>
    <Case i={15} id="g15"><feTurbulence type="fractalNoise" baseFrequency="0.05" numOctaves={1} /><feColorMatrix type="luminanceToAlpha" /></Case>
    <Case i={16} id="g16">
      <feFlood floodColor="#0b84f3" result="blue" />
      <feTurbulence type="fractalNoise" baseFrequency="0.03" numOctaves={2} seed={6} />
      <feColorMatrix type="matrix" values="0 0 0 0 1  0 0 0 0 0.8  0 0 0 0 0  0 0 0 4 -1.8" result="spots" />
      <feMerge><feMergeNode in="blue" /><feMergeNode in="spots" /></feMerge>
    </Case>
    <Case i={17} id="g17">
      <feTurbulence type="fractalNoise" baseFrequency="0.04" numOctaves={1} seed={2} result="a" />
      <feTurbulence type="turbulence" baseFrequency="0.06" numOctaves={1} seed={3} result="b" />
      <feComposite in="a" in2="b" operator="in" />
    </Case>

    {/* Where it is: the default region, a box away from the corner, a region moved, scaled. */}
    <Case i={18} id="g18" region={false}><feTurbulence type="fractalNoise" baseFrequency="0.05" numOctaves={1} /></Case>
    <Case i={19} id="g19" region={false} rect={{ x: 40, y: 30, width: 150, height: 70 }}><feTurbulence type="fractalNoise" baseFrequency="0.05" numOctaves={2} stitchTiles="stitch" /></Case>
    <svg width={W} height={H} style={{ position: "absolute", left: 2 * 316 + 21, top: 3 * 212 + 23 }}>
      <filter id="g20" colorInterpolationFilters="sRGB" filterUnits="userSpaceOnUse" x={33} y={17} width={200} height={100}>
        <feTurbulence type="fractalNoise" baseFrequency="0.05" numOctaves={2} stitchTiles="stitch" />
      </filter>
      <circle cx={130} cy={70} r={20} filter="url(#g20)" />
    </svg>
    <svg width={W} height={H} viewBox={`0 0 ${W / 2} ${H / 2}`} style={{ position: "absolute", left: 3 * 316 + 21, top: 3 * 212 + 23 }}>
      <filter id="g21" colorInterpolationFilters="sRGB" filterUnits="userSpaceOnUse" x={0} y={0} width={W / 2} height={H / 2}>
        <feTurbulence type="fractalNoise" baseFrequency="0.05" numOctaves={1} />
      </filter>
      <rect width={W / 2} height={H / 2} filter="url(#g21)" />
    </svg>
    <Case i={22} id="g22" style={{ transform: "scale(0.5)", transformOrigin: "0 0" }}><feTurbulence type="fractalNoise" baseFrequency="0.05" numOctaves={2} /></Case>
    <Case i={23} id="g23"><feTurbulence type="fractalNoise" baseFrequency="0.01" numOctaves={12} seed={-3.7} /></Case>
  </AbsoluteFill>
);
