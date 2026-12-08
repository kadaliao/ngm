// A compatibility check like Features: border styles (double, groove,
// ridge, inset, outset beside solid, dashed and dotted) in several colors,
// widths and radii, sides of mixed styles, outlines, <hr>, and widths
// Chromium rounds to whole pixels, to compare ngm's render with
// Chromium's (`bench/compare.py Borders`).

import type { CSSProperties } from "react";
import { AbsoluteFill } from "remotion";

const STYLES = ["solid", "double", "groove", "ridge", "inset", "outset", "dashed", "dotted"] as const;
const COLORS = ["#ef4444", "rgb(100,150,200)", "#000000", "#ffffff", "#808080", "rgb(10,20,30)"];
const WIDTHS = [12, 7, 3, 2];

const box = (extra: CSSProperties): CSSProperties => ({ width: 64, height: 40, background: "#22c55e33", ...extra });

export const Borders = () => (
  <AbsoluteFill style={{ background: "#e2e8f0", padding: 32, fontFamily: "Arial, sans-serif", display: "flex", flexDirection: "column", gap: 20 }}>
    {COLORS.map((color, ci) => (
      <div key={color} style={{ display: "flex", gap: 16, alignItems: "center" }}>
        {STYLES.map((style) => (
          <div key={style} style={box({ border: `${WIDTHS[ci % WIDTHS.length]}px ${style} ${color}`, borderRadius: ci % 2 ? 14 : 0 })} />
        ))}
        {STYLES.slice(1, 6).map((style) => (
          <div key={"o" + style} style={box({ outline: `${WIDTHS[(ci + 1) % WIDTHS.length]}px ${style} ${color}`, outlineOffset: 3, marginLeft: 8 })} />
        ))}
      </div>
    ))}
    <div style={{ display: "flex", gap: 24, alignItems: "center" }}>
      <div style={box({ borderStyle: "double groove ridge inset", borderWidth: "9px 6px 12px 4px", borderColor: "#0ea5e9 #f59e0b #a855f7 #14b8a6" })} />
      <div style={box({ borderStyle: "solid double", borderWidth: 9, borderColor: "#334155", borderRadius: "20px 4px" })} />
      <div style={box({ borderStyle: "outset", borderWidth: "10px 4px", borderColor: "#f43f5e", borderRadius: 24 })} />
      <div style={box({ border: "8px groove rgba(239,68,68,0.5)" })} />
      <div style={box({ border: "2.5px solid #0f172a" })} />
      <div style={box({ border: "0.5px solid #0f172a" })} />
      <div style={box({ border: "3.99px double #0f172a", outline: "1.5px solid #ef4444" })} />
      <div style={{ width: 300 }}>
        <hr />
        <hr style={{ borderColor: "#0ea5e9" }} />
      </div>
    </div>
  </AbsoluteFill>
);
