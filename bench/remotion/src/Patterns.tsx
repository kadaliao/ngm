// SVG files as background and mask pictures: tiled patterns (with shapes
// reaching out of their tile), files sized by their own width and height,
// by proportions only or by nothing, `contain` and `cover`, icons drawn
// through a mask in the text's color; to compare ngm's render with
// Chromium's (`bench/compare.py Patterns`).

import type { CSSProperties, ReactNode } from "react";
import { AbsoluteFill, staticFile } from "remotion";

const svg = (body: string) => `url("data:image/svg+xml,${encodeURIComponent(body)}")`;

// Dots at the tile's corners: each tile shows a quarter of four.
const dots = svg(`<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><circle cx="0" cy="0" r="5" fill="#6366f1"/><circle cx="24" cy="24" r="5" fill="#6366f1"/><circle cx="0" cy="24" r="5" fill="#6366f1"/><circle cx="24" cy="0" r="5" fill="#6366f1"/><circle cx="12" cy="12" r="3" fill="#f59e0b" fill-opacity="0.7"/></svg>`);
// A hero-pattern-like path, viewBox only.
const waves = svg(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 40 20"><path d="M0 10 Q10 0 20 10 T40 10" fill="none" stroke="#0ea5e9" stroke-width="2"/></svg>`);
// A grid of lines, as Tailwind backgrounds draw them.
const grid = svg(`<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32" fill="none" stroke="rgb(148 163 184 / 0.5)"><path d="M0 .5H31.5V32"/></svg>`);
// Neither size nor proportions.
const bare = svg(`<svg xmlns="http://www.w3.org/2000/svg"><rect x="10" y="10" width="60" height="30" rx="6" fill="#10b981"/></svg>`);
// An icon (Iconify's way: the icon as a mask, the color as the background).
const check = svg(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="none" stroke="#000" stroke-linecap="round" stroke-linejoin="round" stroke-width="2.5" d="M5 12l5 5L20 7"/></svg>`);
const heart = svg(`<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path d="M12 21s-7-4.5-9.5-9A5.5 5.5 0 0 1 12 6a5.5 5.5 0 0 1 9.5 6C19 16.5 12 21 12 21z"/></svg>`);

const Case = ({ label, style, children }: { label: string; style: CSSProperties; children?: ReactNode }) => (
  <div style={{ display: "flex", flexDirection: "column", gap: 4 }}>
    <div style={{ fontSize: 13, color: "#64748b" }}>{label}</div>
    <div style={{ width: 280, height: 150, outline: "1px solid #94a3b8", background: "#fff", ...style }}>{children}</div>
  </div>
);

export const Patterns = () => (
  <AbsoluteFill style={{ background: "#f1f5f9", padding: 28, fontFamily: "Arial, sans-serif", color: "#0f172a", display: "grid", gridTemplateColumns: "repeat(6, 296px)", alignContent: "start", alignItems: "start", gap: "18px 14px" }}>
    <Case label="dots at the corners, 24px tiles" style={{ backgroundImage: dots }} />
    <Case label="viewBox only, sized 40px" style={{ backgroundImage: waves, backgroundSize: "40px" }} />
    <Case label="a grid of lines" style={{ backgroundImage: grid, backgroundColor: "#0f172a" }} />
    <Case label="neither: the area's size" style={{ backgroundImage: bare, backgroundRepeat: "no-repeat" }} />
    <Case label="viewBox only, auto: contained" style={{ backgroundImage: waves, backgroundRepeat: "no-repeat", backgroundPosition: "center" }} />
    <Case label="a file: contain, centered" style={{ backgroundImage: `url(${staticFile("logo.svg")})`, backgroundSize: "contain", backgroundRepeat: "no-repeat", backgroundPosition: "center" }} />
    <Case label="a file: cover" style={{ backgroundImage: `url(${staticFile("logo.svg")})`, backgroundSize: "cover", backgroundPosition: "center" }} />
    <Case label="width and height: repeat-x" style={{ backgroundImage: `url(${staticFile("badge.svg")})`, backgroundRepeat: "repeat-x", backgroundPosition: "0 20px" }} />
    <Case label="over a gradient, scaled up" style={{ backgroundImage: `${dots}, linear-gradient(135deg, #fef3c7, #e0e7ff)`, backgroundSize: "48px 48px, auto" }} />
    <Case label="icons through a mask" style={{ display: "flex", gap: 16, alignItems: "center", justifyContent: "center" }}>
      <span style={{ width: 48, height: 48, backgroundColor: "#16a34a", maskImage: check, maskSize: "100% 100%", maskRepeat: "no-repeat" }} />
      <span style={{ width: 64, height: 64, backgroundColor: "#e11d48", WebkitMaskImage: heart, WebkitMaskSize: "contain", WebkitMaskRepeat: "no-repeat", WebkitMaskPosition: "center" }} />
      <span style={{ display: "inline-block", width: 24, height: 24, color: "#2563eb", backgroundColor: "currentColor", maskImage: heart }} />
    </Case>
    <Case label="a mask pattern over a gradient" style={{ backgroundImage: "linear-gradient(90deg, #8b5cf6, #ec4899)", maskImage: dots, maskSize: "30px 30px" }} />
    <Case label="inline, on its text" style={{ padding: 12, fontSize: 28, lineHeight: 1.6 }}>
      Some <span style={{ backgroundImage: grid, backgroundSize: "8px 8px", padding: "2px 4px" }}>gridded</span> words.
    </Case>
  </AbsoluteFill>
);
