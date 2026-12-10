// SVG's feComponentTransfer: each channel through a function (table,
// discrete, linear, gamma), in linear light and in sRGB, on a picture of
// every byte value of each channel and of alpha; after a blur (gooey
// shapes), on noise, on text in an <svg>, and a canvas's filter whose
// tables follow a blur.

import React, { useEffect, useRef } from "react";
import { AbsoluteFill, staticFile } from "remotion";

const at = (i: number): React.CSSProperties => ({ position: "absolute", left: (i % 4) * 320 + 20, top: Math.floor(i / 4) * 176 + 20 });

const Ramps: React.FC<{ i: number; filter: string }> = ({ i, filter }) => (
  <img src={staticFile("ramps.png")} style={{ ...at(i), width: 256, height: 80, filter: `url(#${filter})` }} />
);

const Blobs: React.FC<{ i: number; filter: string }> = ({ i, filter }) => (
  <svg width={280} height={150} style={at(i)}>
    <g filter={`url(#${filter})`}>
      <circle cx={80} cy={75} r={40} fill="#2563eb" />
      <circle cx={150} cy={70} r={34} fill="#7c3aed" />
      <circle cx={205} cy={85} r={28} fill="#db2777" />
    </g>
  </svg>
);

const Canvas: React.FC<{ i: number }> = ({ i }) => {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const ctx = ref.current!.getContext("2d")!;
    ctx.filter = "blur(3px) brightness(1.4)";
    ctx.fillStyle = "#2563eb";
    ctx.fillRect(30, 30, 100, 80);
    ctx.fillStyle = "#16a34a";
    ctx.fillRect(150, 30, 100, 80);
  }, []);
  return <canvas ref={ref} width={280} height={140} style={at(i)} />;
};

export const Transfers: React.FC = () => (
  <AbsoluteFill style={{ background: "#fff" }}>
    <svg width={0} height={0} style={{ position: "absolute" }}>
      <filter id="duo">
        <feColorMatrix type="saturate" values="0" />
        <feComponentTransfer>
          <feFuncR type="table" tableValues="0.1 0.9" />
          <feFuncG type="table" tableValues="0.2 0.4" />
          <feFuncB type="table" tableValues="0.6 0.1" />
        </feComponentTransfer>
      </filter>
      <filter id="duoSrgb" colorInterpolationFilters="sRGB">
        <feColorMatrix type="saturate" values="0" />
        <feComponentTransfer>
          <feFuncR type="table" tableValues="0.1 0.9" />
          <feFuncG type="table" tableValues="0.2 0.4" />
          <feFuncB type="table" tableValues="0.6 0.1" />
        </feComponentTransfer>
      </filter>
      <filter id="poster">
        <feComponentTransfer>
          <feFuncR type="discrete" tableValues="0 0.25 0.5 0.75 1" />
          <feFuncG type="discrete" tableValues="0 0.25 0.5 0.75 1" />
          <feFuncB type="discrete" tableValues="0 0.25 0.5 0.75 1" />
        </feComponentTransfer>
      </filter>
      <filter id="gamma">
        <feComponentTransfer>
          <feFuncR type="gamma" amplitude="1.2" exponent="0.6" offset="-0.05" />
          <feFuncG type="gamma" amplitude="0.9" exponent="2.2" offset="0.1" />
          <feFuncB type="gamma" exponent="0.4" />
        </feComponentTransfer>
      </filter>
      <filter id="line" colorInterpolationFilters="sRGB">
        <feComponentTransfer>
          <feFuncR type="linear" slope="1.5" intercept="-0.2" />
          <feFuncG type="linear" slope="0.7" intercept="0.15" />
          <feFuncB type="linear" slope="-1" intercept="1" />
        </feComponentTransfer>
      </filter>
      <filter id="alpha">
        <feComponentTransfer>
          <feFuncA type="discrete" tableValues="0 0.3 0.6 1" />
        </feComponentTransfer>
      </filter>
      <filter id="gooTable" x="-20%" y="-20%" width="140%" height="140%">
        <feGaussianBlur stdDeviation="8" />
        <feComponentTransfer>
          <feFuncA type="table" tableValues="0 0 1 1" />
        </feComponentTransfer>
      </filter>
      <filter id="gooStep" x="-20%" y="-20%" width="140%" height="140%">
        <feGaussianBlur stdDeviation="8" />
        <feComponentTransfer>
          <feFuncA type="discrete" tableValues="0 1" />
        </feComponentTransfer>
      </filter>
      <filter id="text">
        <feComponentTransfer>
          <feFuncR type="table" tableValues="1 0.2" />
          <feFuncA type="linear" slope="0.5" />
        </feComponentTransfer>
      </filter>
      <filter id="grain" x="0" y="0" width="100%" height="100%">
        <feTurbulence type="fractalNoise" baseFrequency="0.7" numOctaves={2} stitchTiles="stitch" />
        <feComponentTransfer>
          <feFuncR type="discrete" tableValues="0 1" />
          <feFuncG type="discrete" tableValues="0 1" />
          <feFuncB type="discrete" tableValues="0 1" />
          <feFuncA type="table" tableValues="0 1 1" />
        </feComponentTransfer>
      </filter>
      <filter id="chain" x="-20%" y="-20%" width="140%" height="140%">
        <feGaussianBlur stdDeviation="3" />
        <feComponentTransfer>
          <feFuncR type="gamma" exponent="0.5" />
          <feFuncB type="discrete" tableValues="0 0.5 1" />
        </feComponentTransfer>
        <feColorMatrix type="hueRotate" values="40" />
      </filter>
      <filter id="empty">
        <feComponentTransfer>
          <feFuncR type="table" />
          <feFuncG type="identity" />
          <feFuncB type="discrete" tableValues="" />
        </feComponentTransfer>
      </filter>
      <filter id="last">
        <feComponentTransfer>
          <feFuncR type="linear" slope="0" intercept="1" />
          <feFuncR type="table" tableValues="0 0.5" />
        </feComponentTransfer>
      </filter>
      <filter id="boxGamma">
        <feComponentTransfer>
          <feFuncR type="gamma" exponent="2" />
          <feFuncG type="gamma" exponent="0.5" />
          <feFuncB type="gamma" amplitude="0.5" />
        </feComponentTransfer>
      </filter>
    </svg>
    <Ramps i={0} filter="duo" />
    <Ramps i={1} filter="duoSrgb" />
    <Ramps i={2} filter="poster" />
    <Ramps i={3} filter="gamma" />
    <Ramps i={4} filter="line" />
    <Ramps i={5} filter="alpha" />
    <Blobs i={6} filter="gooTable" />
    <Blobs i={7} filter="gooStep" />
    <svg width={280} height={140} style={at(8)}>
      <text x={10} y={90} filter="url(#text)" style={{ font: "800 72px Arial", fill: "#0ea5e9" }}>Ab 12</text>
    </svg>
    <svg width={280} height={140} style={at(9)}>
      <rect width={280} height={140} filter="url(#grain)" />
    </svg>
    <Blobs i={10} filter="chain" />
    <Canvas i={11} />
    <div style={{ ...at(12), width: 260, height: 120, background: "linear-gradient(90deg, #e11d48, #facc15, #16a34a, #2563eb)", color: "#fff", font: "700 44px Arial", lineHeight: "120px", textAlign: "center", filter: "url(#boxGamma)" }}>Ab 12</div>
    <Ramps i={13} filter="empty" />
    <Ramps i={14} filter="last" />
  </AbsoluteFill>
);
