// SVG's feDisplacementMap: text, shapes and a photo moved by noise (a
// ripple, heat haze, a torn edge), by a flood (moved all the same way, its
// color taken into linear light), with each channel selector, a negative
// scale, on a scaled element, on boxes of the page and on turned ones; and
// under the picture: a sticker's torn border (the alpha made thicker,
// displaced, flooded), a rough shadow, and ink bleeding (made thicker,
// displaced, blurred, cut back to all or nothing).

import React from "react";
import { AbsoluteFill, Img, staticFile } from "remotion";

const at = (i: number): React.CSSProperties => ({ position: "absolute", left: (i % 4) * 320 + 20, top: Math.floor(i / 4) * 230 + 20 });

const Word: React.FC<{ i: number; filter: string; style?: React.CSSProperties }> = ({ i, filter, style }) => (
  <svg width={280} height={200} style={{ ...at(i), ...style }}>
    <g filter={`url(#${filter})`}>
      <rect x={20} y={20} width={240} height={160} rx={18} fill="#1d4ed8" />
      <circle cx={90} cy={100} r={44} fill="#facc15" />
      <text x={150} y={118} fontFamily="Arial" fontWeight={700} fontSize={56} fill="#fff">
        Wave
      </text>
    </g>
  </svg>
);

export const Displaced: React.FC = () => (
  <AbsoluteFill style={{ background: "#fff" }}>
    <svg width={0} height={0} style={{ position: "absolute" }}>
      <filter id="ripple">
        <feTurbulence type="turbulence" baseFrequency="0.02 0.06" numOctaves={2} seed={3} result="n" />
        <feDisplacementMap in="SourceGraphic" in2="n" scale={18} xChannelSelector="R" yChannelSelector="G" />
      </filter>
      <filter id="haze" colorInterpolationFilters="sRGB">
        <feTurbulence type="fractalNoise" baseFrequency={0.04} numOctaves={3} seed={8} result="n" />
        <feDisplacementMap in="SourceGraphic" in2="n" scale={30} xChannelSelector="B" yChannelSelector="A" />
      </filter>
      <filter id="torn" x="-10%" y="-10%" width="120%" height="120%">
        <feTurbulence type="fractalNoise" baseFrequency={0.09} numOctaves={4} seed={1} />
        <feDisplacementMap in="SourceGraphic" scale={-14} />
      </filter>
      <filter id="shift">
        <feFlood floodColor="#c88032" result="f" />
        <feDisplacementMap in="SourceGraphic" in2="f" scale={40} xChannelSelector="R" yChannelSelector="B" />
      </filter>
      <filter id="shiftSrgb" colorInterpolationFilters="sRGB">
        <feFlood floodColor="#c88032" result="f" />
        <feDisplacementMap in="SourceGraphic" in2="f" scale={40} xChannelSelector="R" yChannelSelector="B" />
      </filter>
      <filter id="glitch" x="0" y="0" width="100%" height="100%">
        <feTurbulence type="fractalNoise" baseFrequency="0 0.15" numOctaves={1} seed={4} result="n" />
        <feColorMatrix in="n" type="matrix" values="1 0 0 0 0  0 0 0 0 0.5  0 0 0 0 0  0 0 0 0 1" result="m" />
        <feDisplacementMap in="SourceGraphic" in2="m" scale={60} xChannelSelector="R" yChannelSelector="G" />
      </filter>
      <filter id="stickerTorn" x="-15%" y="-15%" width="130%" height="130%">
        <feMorphology in="SourceAlpha" operator="dilate" radius={9} result="d" />
        <feTurbulence type="fractalNoise" baseFrequency={0.045} numOctaves={3} seed={7} result="n" />
        <feDisplacementMap in="d" in2="n" scale={10} xChannelSelector="R" yChannelSelector="G" result="rough" />
        <feFlood floodColor="#F7F4EC" />
        <feComposite in2="rough" operator="in" result="border" />
        <feMerge>
          <feMergeNode in="border" />
          <feMergeNode in="SourceGraphic" />
        </feMerge>
      </filter>
      <filter id="roughShadow" x="-20%" y="-20%" width="140%" height="140%">
        <feMorphology in="SourceAlpha" operator="dilate" radius={4} result="d" />
        <feTurbulence type="fractalNoise" baseFrequency={0.08} numOctaves={2} seed={2} result="n" />
        <feDisplacementMap in="d" in2="n" scale={8} xChannelSelector="R" yChannelSelector="G" />
        <feGaussianBlur stdDeviation={3} />
        <feOffset dx={6} dy={8} />
        <feColorMatrix type="matrix" values="0 0 0 0 0  0 0 0 0 0  0 0 0 0 0  0 0 0 0.6 0" result="s" />
        <feMerge>
          <feMergeNode in="s" />
          <feMergeNode in="SourceGraphic" />
        </feMerge>
      </filter>
      <filter id="inkBleed">
        <feMorphology in="SourceGraphic" operator="dilate" radius={1.2} result="d" />
        <feTurbulence type="fractalNoise" baseFrequency={0.06} numOctaves={2} seed={1} result="n" />
        <feDisplacementMap in="d" in2="n" scale={7} xChannelSelector="R" yChannelSelector="G" />
        <feGaussianBlur stdDeviation={1.2} />
        <feComponentTransfer>
          <feFuncA type="discrete" tableValues="0 1" />
        </feComponentTransfer>
      </filter>
      <filter id="blurred">
        <feGaussianBlur stdDeviation={2} result="b" />
        <feTurbulence type="turbulence" baseFrequency={0.03} numOctaves={2} seed={6} result="n" />
        <feDisplacementMap in="b" in2="n" scale={24} xChannelSelector="R" yChannelSelector="G" />
      </filter>
    </svg>
    <Word i={0} filter="ripple" />
    <Word i={1} filter="haze" />
    <Word i={2} filter="torn" />
    <Word i={3} filter="shift" />
    <Word i={4} filter="shiftSrgb" />
    <Word i={5} filter="glitch" />
    <Word i={6} filter="blurred" />
    {/* Scaled: the amounts go with it. */}
    <Word i={7} filter="ripple" style={{ transform: "scale(0.75)", transformOrigin: "0 0" }} />
    {/* Boxes of the page: a photo, and a heading on a gradient. */}
    <Img src={staticFile("photo.jpg")} style={{ ...at(8), width: 280, height: 200, objectFit: "cover", filter: "url(#ripple)" }} />
    <div
      style={{
        ...at(9),
        width: 280,
        height: 200,
        borderRadius: 16,
        background: "linear-gradient(135deg, #f97316, #db2777)",
        color: "#fff",
        font: "700 44px Arial",
        display: "flex",
        alignItems: "center",
        justifyContent: "center",
        filter: "url(#haze)",
      }}
    >
      Heat haze
    </div>
    {/* Turned: displaced in its own axes, then turned (a torn paper scrap). */}
    <div style={{ ...at(10), width: 240, height: 150, background: "#f5ecd9", transform: "rotate(-8deg)", filter: "url(#torn)", display: "flex", alignItems: "center", justifyContent: "center", font: "700 36px Georgia", color: "#3b2f2f" }}>
      Torn note
    </div>
    <Word i={11} filter="ripple" style={{ transform: "rotate(30deg) scale(0.8)" }} />
    {/* Under the picture. */}
    <Img src={staticFile("photo.jpg")} style={{ ...at(12), left: 50, top: 730, width: 220, height: 150, objectFit: "cover", borderRadius: 75, filter: "url(#stickerTorn)" }} />
    <div style={{ ...at(13), left: 370, top: 740, width: 200, height: 140, background: "#facc15", borderRadius: 12, transform: "rotate(-10deg)", filter: "url(#stickerTorn)" }} />
    <div style={{ ...at(14), left: 680, top: 740, width: 200, height: 140, background: "#38bdf8", borderRadius: 12, filter: "url(#roughShadow)" }} />
    <div style={{ ...at(15), left: 990, top: 760, font: "900 64px Georgia", color: "#1d4ed8", filter: "url(#inkBleed)", transform: "rotate(6deg)" }}>INK</div>
  </AbsoluteFill>
);
