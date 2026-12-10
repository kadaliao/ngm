// SVG filters on the page's boxes (filter: url(#id)): a blur of its own
// amount each way, the filter's region about the border box, shadows,
// color matrices, noise, filters from an <svg> that isn't shown, boxes
// scaled and turned, words filtered in their line. And text that isn't
// visible: a rolling digit's hidden target, a hidden word in a sentence.

import React from "react";
import { AbsoluteFill } from "remotion";

const Box: React.FC<{ i: number; style?: React.CSSProperties; children?: React.ReactNode }> = ({ i, style, children }) => (
  <div style={{ position: "absolute", left: (i % 6) * 320 + 60, top: Math.floor(i / 6) * 216 + 60, width: 200, height: 96, background: "linear-gradient(90deg, #e11d48 0 25%, #16a34a 25% 50%, #2563eb 50% 75%, #111 75%)", color: "#fff", font: "700 40px Arial", lineHeight: "96px", textAlign: "center", ...style }}>
    {children ?? "Ab 12"}
  </div>
);

const STRIP = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 0];

// A digit rolling by, as a counter draws it: a hidden digit gives the
// column its width, a strip of digits moves behind a clip, blurred down
// the page only.
const Digit: React.FC<{ digit: number; at: number; blur: number; id: string }> = ({ digit, at, blur, id }) => (
  <span style={{ position: "relative", display: "inline-block", height: "1.2em", clipPath: "inset(0 -0.3em)" }}>
    <span style={{ visibility: "hidden" }}>{digit}</span>
    <svg width={0} height={0} style={{ position: "absolute" }} aria-hidden="true">
      <filter id={id} x="-10%" y="-20%" width="120%" height="140%"><feGaussianBlur stdDeviation={`0 ${blur}`} /></filter>
    </svg>
    <span style={{ position: "absolute", top: 0, left: "50%", display: "flex", flexDirection: "column", alignItems: "center", translate: `-50% ${(-at * 1.2).toFixed(4)}em`, filter: `url(#${id})` }}>
      {STRIP.map((d, k) => <span key={k} style={{ display: "block", height: "1.2em" }}>{d}</span>)}
    </span>
  </span>
);

export const Filtered: React.FC = () => (
  <AbsoluteFill style={{ background: "#fff" }}>
    <svg width={0} height={0} style={{ position: "absolute" }}>
      <filter id="h0"><feGaussianBlur stdDeviation="0 6" /></filter>
      <filter id="h1" x="-10%" y="-20%" width="120%" height="140%"><feGaussianBlur stdDeviation="0 12" /></filter>
      <filter id="h2"><feGaussianBlur stdDeviation="6 0" /></filter>
      <filter id="h3"><feGaussianBlur stdDeviation="3 9" /></filter>
      <filter id="h4"><feGaussianBlur stdDeviation={4} /></filter>
      <filter id="h6" x="-50%" y="-50%" width="200%" height="200%"><feDropShadow dx={8} dy={10} stdDeviation={4} floodColor="#7c3aed" floodOpacity={0.8} /></filter>
      <filter id="h7"><feColorMatrix type="saturate" values="0.2" /></filter>
      <filter id="h8" filterUnits="userSpaceOnUse" x={20} y={10} width={120} height={60}><feGaussianBlur stdDeviation={3} /></filter>
      <filter id="h9" colorInterpolationFilters="sRGB"><feGaussianBlur stdDeviation="0 6" /></filter>
      <filter id="h11" x="0" y="0" width="100%" height="100%" colorInterpolationFilters="sRGB"><feTurbulence type="fractalNoise" baseFrequency="0.05" numOctaves={1} /></filter>
      <filter id="h12" x="0" y="0" width="100%" height="100%"><feTurbulence type="fractalNoise" baseFrequency="0.8" numOctaves={2} stitchTiles="stitch" /><feColorMatrix type="saturate" values="0" /></filter>
    </svg>
    {/* Filters in an <svg> that isn't shown are applied too, without
        style: in sRGB unless the attribute says otherwise, and not at all
        where a primitive needs a style for its color. */}
    <svg width={10} height={10} style={{ display: "none" }}>
      <filter id="hidden"><feGaussianBlur stdDeviation="6 0" /></filter>
      <filter id="hiddenLin" colorInterpolationFilters="linearRGB"><feGaussianBlur stdDeviation="6 0" /></filter>
      <filter id="hiddenShadow" x="-50%" y="-50%" width="200%" height="200%"><feDropShadow dx={8} dy={10} stdDeviation={4} floodColor="#7c3aed" floodOpacity={0.8} /></filter>
      <filter id="hiddenFlood" x="0" y="0" width="100%" height="100%"><feFlood floodColor="#16a34a" floodOpacity={0.5} result="f" /><feMerge><feMergeNode in="SourceGraphic" /><feMergeNode in="f" /></feMerge></filter>
    </svg>
    <div style={{ display: "none" }}>
      <svg width={10} height={10}><filter id="hiddenIn"><feGaussianBlur stdDeviation="6 0" /></filter></svg>
    </div>
    <svg width={10} height={10} style={{ position: "absolute", visibility: "hidden" }}>
      <filter id="unseen"><feGaussianBlur stdDeviation="6 0" /></filter>
    </svg>

    <Box i={0} style={{ filter: "url(#h0)" }} />
    <Box i={1} style={{ filter: "url(#h1)" }} />
    <Box i={2} style={{ filter: "url(#h2)" }} />
    <Box i={3} style={{ filter: "url(#h3)" }} />
    <Box i={4} style={{ filter: "url(#h4)" }} />
    <Box i={5} style={{ filter: "blur(4px)" }} />
    <Box i={6} style={{ filter: "url(#h6)" }} />
    <Box i={7} style={{ filter: "url(#h7)" }} />
    <Box i={8} style={{ filter: "url(#h8)" }} />
    <Box i={9} style={{ filter: "url(#h9)" }} />
    <Box i={10} style={{ filter: "url(#nope)" }} />
    <Box i={11} style={{ filter: "url(#h11)" }} />
    <Box i={12} style={{ filter: "url(#h12)", opacity: 0.5 }} />
    <Box i={13} style={{ filter: "url(#hidden)" }} />
    <Box i={14} style={{ filter: "url(#h0)", transform: "scale(1.25, 0.8)", borderRadius: 20 }} />
    <Box i={15} style={{ filter: "url(#h3)", transform: "rotate(90deg) scale(0.6)" }} />
    <Box i={16} style={{ filter: "url(#h0)", border: "10px solid #f59e0b", padding: 6, margin: 0, boxSizing: "border-box" }} />
    <Box i={17} style={{ background: "none" }}><span style={{ display: "inline-block", color: "#111", filter: "url(#h1)" }}>7</span><span style={{ color: "#111", filter: "url(#h0)" }}>38</span></Box>
    <svg width={200} height={96} style={{ position: "absolute", left: (18 % 6) * 320 + 60, top: Math.floor(18 / 6) * 216 + 60 }}>
      <filter id="s18"><feGaussianBlur stdDeviation="0 6" /></filter>
      <rect x={20} y={10} width={160} height={70} fill="#e11d48" filter="url(#s18)" />
    </svg>
    <svg width={200} height={96} style={{ position: "absolute", left: (19 % 6) * 320 + 60, top: Math.floor(19 / 6) * 216 + 60 }}>
      <filter id="s19" colorInterpolationFilters="sRGB"><feGaussianBlur stdDeviation="8 2" /></filter>
      <g filter="url(#s19)"><rect x={20} y={10} width={80} height={70} fill="#16a34a" /><rect x={100} y={10} width={80} height={70} fill="#2563eb" /></g>
    </svg>
    <Box i={20} style={{ filter: "url(#hiddenLin)" }} />
    <Box i={21} style={{ filter: "url(#hiddenShadow)" }} />
    <Box i={22} style={{ filter: "url(#hiddenIn)" }} />
    <Box i={23} style={{ filter: "url(#unseen)" }} />
    <Box i={24} style={{ background: "none" }}><span style={{ display: "inline-block", color: "#111", filter: "blur(2px)" }}>7</span><span style={{ color: "#111", filter: "blur(2px)" }}>38</span></Box>
    <Box i={25} style={{ filter: "url(#hiddenFlood)" }} />
    {/* A counter's digits, some rolling. */}
    <Box i={26} style={{ background: "#111", width: 260, font: "600 56px Arial", lineHeight: 1.2, display: "flex", alignItems: "center", justifyContent: "center" }}>
      <span style={{ display: "inline-flex" }}>
        <Digit digit={1} at={1} blur={0.5} id="d0" />
        <span>,</span>
        <Digit digit={2} at={2.3} blur={6} id="d1" />
        <Digit digit={8} at={6.6} blur={14} id="d2" />
        <Digit digit={4} at={3.5} blur={24} id="d3" />
      </span>
    </Box>
    {/* A hidden word keeps its room; a visible one in a hidden block is drawn. */}
    <Box i={27} style={{ background: "none", left: 27 % 6 * 320 + 160, width: 420, color: "#111", font: "400 28px Arial", lineHeight: "40px", textAlign: "left", textShadow: "2px 2px 0 #f59e0b" }}>
      one <span style={{ visibility: "hidden", textDecoration: "underline", background: "#fde68a" }}>hidden</span> three
      <div style={{ visibility: "hidden" }}>gone <span style={{ visibility: "visible" }}>shown</span> gone</div>
    </Box>
  </AbsoluteFill>
);
