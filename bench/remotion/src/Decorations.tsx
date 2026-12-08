// A compatibility check like Borders: text decorations (underline,
// overline, line-through; solid, double, dotted, dashed, wavy) in several
// fonts and sizes, thicknesses and offsets, lines breaking around
// descenders, and lines a box draws across text inside it, to compare
// ngm's render with Chromium's (`bench/compare.py Decorations`).

import type { CSSProperties } from "react";
import { AbsoluteFill } from "remotion";

const FONTS = ["Arial", "Georgia", "Menlo", "Helvetica"];
const STYLES = ["solid", "double", "dotted", "dashed", "wavy"] as const;
const SIZES = [16, 24, 38];

const row: CSSProperties = { display: "flex", gap: 28, alignItems: "baseline", whiteSpace: "nowrap" };

export const Decorations = () => (
  <AbsoluteFill style={{ background: "#f8fafc", color: "#0f172a", padding: 28, display: "flex", flexDirection: "column", gap: 14 }}>
    {FONTS.map((font) =>
      SIZES.map((size) => (
        <div key={font + size} style={{ ...row, fontFamily: font, fontSize: size }}>
          {STYLES.map((style) => (
            <span key={style} style={{ textDecoration: `underline ${style}` }}>
              typography
            </span>
          ))}
          <span style={{ textDecoration: "line-through" }}>struck</span>
          <span style={{ textDecoration: "overline" }}>Over</span>
        </div>
      )),
    )}
    <div style={{ ...row, fontFamily: "Arial", fontSize: 30 }}>
      <span style={{ textDecoration: "underline #e11d48", textDecorationThickness: 4 }}>thick gap</span>
      <span style={{ textDecoration: "underline", textUnderlineOffset: 8, textDecorationThickness: 3 }}>offset</span>
      <span style={{ textDecoration: "underline", textUnderlineOffset: "0.3em" }}>em offset</span>
      <span style={{ textDecoration: "underline", textDecorationThickness: "from-font" }}>from font</span>
      <span style={{ textDecoration: "underline", textDecorationSkipInk: "none" }}>no skip</span>
      <span style={{ textDecoration: "line-through double #0891b2", textDecorationThickness: 2 }}>double</span>
      <span style={{ textDecoration: "overline wavy #7c3aed" }}>wave</span>
      <span
        style={{
          background: "linear-gradient(90deg, #ef4444, #2563eb)",
          WebkitBackgroundClip: "text",
          backgroundClip: "text",
          color: "transparent",
          textDecoration: "underline transparent",
          textDecorationThickness: 5,
        }}
      >
        clipped
      </span>
    </div>
    <div style={{ ...row, fontFamily: "Georgia", fontSize: 28 }}>
      <div style={{ textDecoration: "underline #2563eb", color: "#334155" }}>
        One <span style={{ color: "#dc2626", fontSize: 40 }}>underline</span> across <span style={{ verticalAlign: "super", fontSize: 18 }}>raised</span> spans
      </div>
      <div style={{ textDecoration: "line-through" }}>
        through <span style={{ fontSize: 44 }}>big</span> and <span style={{ fontFamily: "Menlo" }}>mono</span>
      </div>
      <div style={{ textDecoration: "underline #16a34a" }}>
        outer <span style={{ textDecoration: "underline #ea580c", textUnderlineOffset: 7 }}>inner</span>{" "}
        <span style={{ display: "inline-block" }}>block</span>
      </div>
    </div>
    <div style={{ ...row, fontFamily: "Helvetica", fontSize: 32, fontWeight: 700 }}>
      <span style={{ textDecoration: "underline wavy #f43f5e", textShadow: "3px 3px 0 #94a3b8" }}>shadowed</span>
      <a href="#" style={{ color: "#1d4ed8" }}>a link</a>
      <u>u element</u> <s>s element</s> <del>deleted</del> <ins>inserted</ins>
      <span style={{ textDecoration: "underline dashed", fontSize: 12 }}>tiny dashes</span>
      <span style={{ textDecoration: "underline dotted", textDecorationThickness: 6 }}>round dots</span>
    </div>
  </AbsoluteFill>
);
