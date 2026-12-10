// SVG's lighting primitives (feDiffuseLighting, feSpecularLighting) on
// noise: distant, point and spot lights, diffuse and specular, in linear
// light and in sRGB, a colored light, on a scaled element and on a box of
// the page; crumpled paper (noise lit, softened by a transfer, multiplied
// onto a flood by feBlend) and feBlend's other modes over noise.

import React from "react";
import { AbsoluteFill } from "remotion";

const at = (i: number): React.CSSProperties => ({ position: "absolute", left: (i % 4) * 320 + 20, top: Math.floor(i / 4) * 230 + 20 });

const Lit: React.FC<{ i: number; filter: string; style?: React.CSSProperties }> = ({ i, filter, style }) => (
  <svg width={280} height={200} style={{ ...at(i), ...style }}>
    <rect width="100%" height="100%" filter={`url(#${filter})`} />
  </svg>
);

const noise = (frequency: number, octaves: number, seed: number) => (
  <feTurbulence type="fractalNoise" baseFrequency={frequency} numOctaves={octaves} seed={seed} result="h" />
);

export const Lighting: React.FC = () => (
  <AbsoluteFill style={{ background: "#fff" }}>
    <svg width={0} height={0} style={{ position: "absolute" }}>
      <filter id="paper" x="0" y="0" width="100%" height="100%">
        {noise(0.012, 4, 1)}
        <feDiffuseLighting in="h" surfaceScale={2.2} lightingColor="#ffffff" result="lit">
          <feDistantLight azimuth={225} elevation={52} />
        </feDiffuseLighting>
        <feComponentTransfer in="lit" result="soft">
          <feFuncR type="linear" slope={0.55} intercept={0.45} />
          <feFuncG type="linear" slope={0.55} intercept={0.45} />
          <feFuncB type="linear" slope={0.55} intercept={0.45} />
        </feComponentTransfer>
        <feFlood floodColor="#e8d5b0" result="base" />
        <feBlend in="soft" in2="base" mode="multiply" />
      </filter>
      <filter id="relief" x="0" y="0" width="100%" height="100%">
        {noise(0.02, 5, 11)}
        <feDiffuseLighting in="h" surfaceScale={5} lightingColor="#ffffff">
          <feDistantLight azimuth={315} elevation={38} />
        </feDiffuseLighting>
      </filter>
      <filter id="srgb" x="0" y="0" width="100%" height="100%" colorInterpolationFilters="sRGB">
        {noise(0.03, 3, 4)}
        <feDiffuseLighting in="h" surfaceScale={4} diffuseConstant={1.2} lightingColor="#f59e0b">
          <feDistantLight azimuth={45} elevation={30} />
        </feDiffuseLighting>
      </filter>
      <filter id="point" x="0" y="0" width="100%" height="100%">
        {noise(0.04, 2, 7)}
        <feDiffuseLighting in="h" surfaceScale={3} lightingColor="#93c5fd">
          <fePointLight x={140} y={100} z={60} />
        </feDiffuseLighting>
      </filter>
      <filter id="spot" x="0" y="0" width="100%" height="100%">
        {noise(0.05, 3, 2)}
        <feSpecularLighting in="h" surfaceScale={6} specularConstant={1.5} specularExponent={12} lightingColor="#ffffff" result="s">
          <feSpotLight x={40} y={20} z={120} pointsAtX={160} pointsAtY={120} pointsAtZ={0} limitingConeAngle={30} specularExponent={3} />
        </feSpecularLighting>
        <feFlood floodColor="#1e293b" />
        <feMerge>
          <feMergeNode />
          <feMergeNode in="s" />
        </feMerge>
      </filter>
      <filter id="shine" x="0" y="0" width="100%" height="100%">
        {noise(0.025, 4, 9)}
        <feSpecularLighting in="h" surfaceScale={8} specularConstant={1} specularExponent={20} lightingColor="#fde68a" result="s">
          <feDistantLight azimuth={135} elevation={40} />
        </feSpecularLighting>
        <feFlood floodColor="#0f172a" />
        <feMerge>
          <feMergeNode />
          <feMergeNode in="s" />
        </feMerge>
      </filter>
      <filter id="screen" x="0" y="0" width="100%" height="100%">
        <feTurbulence type="turbulence" baseFrequency={0.03} numOctaves={2} seed={3} result="n" />
        <feFlood floodColor="#7c3aed" result="f" />
        <feBlend in="n" in2="f" mode="screen" />
      </filter>
      <filter id="difference" x="0" y="0" width="100%" height="100%" colorInterpolationFilters="sRGB">
        <feTurbulence type="fractalNoise" baseFrequency={0.02} numOctaves={3} seed={5} result="n" />
        <feFlood floodColor="#22c55e" result="f" />
        <feBlend in="f" in2="n" mode="difference" />
      </filter>
    </svg>
    <Lit i={0} filter="paper" />
    <Lit i={1} filter="relief" />
    <Lit i={2} filter="srgb" />
    <Lit i={3} filter="point" />
    <Lit i={4} filter="spot" />
    <Lit i={5} filter="shine" />
    <Lit i={6} filter="screen" />
    <Lit i={7} filter="difference" />
    {/* Scaled: the surface's depth and the light's height go with it. */}
    <Lit i={8} filter="relief" style={{ transform: "scale(0.75)", transformOrigin: "0 0" }} />
    {/* On a box of the page. */}
    <div style={{ ...at(9), width: 280, height: 200, filter: "url(#paper)" }} />
  </AbsoluteFill>
);
