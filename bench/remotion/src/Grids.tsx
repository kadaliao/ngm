// A compatibility check like Features: grids placed by name
// (grid-template-areas, named lines, the grid-template and grid
// shorthands) and `order` in flex and grid boxes, each case in a box
// drawn with an outline, to compare ngm's render with Chromium's
// (`bench/compare.py Grids`).

import type { CSSProperties, ReactNode } from "react";
import { AbsoluteFill } from "remotion";

const COLORS = ["#2563eb", "#16a34a", "#dc2626", "#d97706", "#7c3aed", "#0891b2", "#db2777", "#4b5563"];

const Cell = ({ n, style }: { n: number; style?: CSSProperties }) => (
  <div style={{ background: COLORS[n % COLORS.length], color: "#fff", fontSize: 16, padding: 4, minHeight: 20, ...style }}>{n}</div>
);

const Case = ({ label, style, children }: { label: string; style: CSSProperties; children: ReactNode }) => (
  <div style={{ display: "flex", flexDirection: "column", gap: 4 }}>
    <div style={{ fontSize: 13, color: "#64748b" }}>{label}</div>
    <div style={{ width: 280, minHeight: 60, outline: "1px solid #94a3b8", background: "#fff", gap: 4, ...style }}>{children}</div>
  </div>
);

export const Grids = () => (
  <AbsoluteFill style={{ background: "#f1f5f9", padding: 28, fontFamily: "Arial, sans-serif", color: "#0f172a", display: "grid", gridTemplateColumns: "repeat(6, 296px)", alignContent: "start", alignItems: "start", gap: "18px 14px" }}>
    <Case label="grid-template-areas" style={{ display: "grid", gridTemplateAreas: '"head head" "side main" "foot foot"', gridTemplateColumns: "80px 1fr", gridTemplateRows: "auto 90px auto" }}>
      <Cell n={0} style={{ gridArea: "head" }} />
      <Cell n={1} style={{ gridArea: "main" }} />
      <Cell n={2} style={{ gridArea: "side" }} />
      <Cell n={3} style={{ gridArea: "foot" }} />
    </Case>
    <Case label="areas with dots, auto-placed too" style={{ display: "grid", gridTemplateAreas: '"a . b" "a c c"', gridTemplateColumns: "repeat(3, 1fr)" }}>
      <Cell n={4} />
      <Cell n={0} style={{ gridArea: "c" }} />
      <Cell n={1} style={{ gridArea: "a" }} />
      <Cell n={2} style={{ gridArea: "b" }} />
      <Cell n={5} />
    </Case>
    <Case label="area edges as lines" style={{ display: "grid", gridTemplateAreas: '"x x y" "z z y"', gridTemplateColumns: "60px 60px 1fr" }}>
      <Cell n={0} style={{ gridColumn: "x-start / y-end", gridRow: "x" }} />
      <Cell n={1} style={{ gridColumn: "x-end / span 1", gridRow: "z-start" }} />
      <Cell n={2} style={{ gridRowStart: "y", gridColumnStart: "z" }} />
    </Case>
    <Case label="named lines" style={{ display: "grid", gridTemplateColumns: "[full-start] 30px [content-start] 1fr [content-end] 30px [full-end]" }}>
      <Cell n={0} style={{ gridColumn: "full" }} />
      <Cell n={1} style={{ gridColumn: "content" }} />
      <Cell n={2} style={{ gridColumn: "full-start / content-end" }} />
      <Cell n={3} style={{ gridColumn: "content-start / full-end" }} />
    </Case>
    <Case label="names in repeat()" style={{ display: "grid", gridTemplateColumns: "repeat(4, [col] 1fr)" }}>
      <Cell n={0} style={{ gridColumn: "col 2 / span 2" }} />
      <Cell n={1} style={{ gridColumn: "col / col 2" }} />
      <Cell n={2} style={{ gridColumn: "col -1" }} />
      <Cell n={3} style={{ gridColumn: "span col 2 / col 5" }} />
    </Case>
    <Case label="row names, two per line" style={{ display: "grid", gridTemplateRows: "[top a] 30px [mid] 40px [bottom b]", gridTemplateColumns: "1fr 1fr" }}>
      <Cell n={0} style={{ gridRow: "a / mid" }} />
      <Cell n={1} style={{ gridRow: "mid / b" }} />
      <Cell n={2} style={{ gridRow: "top / bottom", gridColumn: 2 }} />
    </Case>
    <Case label="grid-template: areas" style={{ display: "grid", gridTemplate: '"a a a" 40px "b c c" 60px / 1fr 2fr 1fr' }}>
      <Cell n={0} style={{ gridArea: "a" }} />
      <Cell n={1} style={{ gridArea: "b" }} />
      <Cell n={2} style={{ gridArea: "c" }} />
    </Case>
    <Case label="grid-template: rows / columns" style={{ display: "grid", gridTemplate: "30px 50px / 100px 1fr" }}>
      <Cell n={0} /><Cell n={1} /><Cell n={2} /><Cell n={3} />
    </Case>
    <Case label="grid-template, names around strings" style={{ display: "grid", gridTemplate: '[t] "p q" 36px [m] "r r" [b] / [l] 1fr [c] 2fr [r]' }}>
      <Cell n={0} style={{ gridArea: "q" }} />
      <Cell n={1} style={{ gridRow: "m / b", gridColumn: "l / r" }} />
      <Cell n={2} style={{ gridArea: "p" }} />
    </Case>
    <Case label="grid: auto-flow / columns" style={{ display: "grid", grid: "auto-flow / 1fr 1fr 1fr" }}>
      <Cell n={0} /><Cell n={1} /><Cell n={2} /><Cell n={3} /><Cell n={4} />
    </Case>
    <Case label="grid: rows / auto-flow dense 60px" style={{ display: "grid", grid: "30px 30px / auto-flow dense 60px" }}>
      <Cell n={0} /><Cell n={1} style={{ gridColumn: "span 2" }} /><Cell n={2} /><Cell n={3} />
    </Case>
    <Case label="grid: areas" style={{ display: "grid", grid: '"m s" 50px "f f" / 2fr 1fr' }}>
      <Cell n={0} style={{ gridArea: "f" }} />
      <Cell n={1} style={{ gridArea: "s" }} />
      <Cell n={2} style={{ gridArea: "m" }} />
    </Case>
    <Case label="order in a flex row" style={{ display: "flex" }}>
      <Cell n={0} style={{ order: 2 }} />
      <Cell n={1} />
      <Cell n={2} style={{ order: -1 }} />
      <Cell n={3} style={{ order: 2 }} />
      <Cell n={4} />
    </Case>
    <Case label="order, column-reverse" style={{ display: "flex", flexDirection: "column-reverse" }}>
      <Cell n={0} style={{ order: 1 }} />
      <Cell n={1} />
      <Cell n={2} style={{ order: -3 }} />
    </Case>
    <Case label="order in grid auto-placement" style={{ display: "grid", gridTemplateColumns: "repeat(3, 1fr)" }}>
      <Cell n={0} style={{ order: 3 }} />
      <Cell n={1} style={{ order: 1 }} />
      <Cell n={2} />
      <Cell n={3} style={{ order: 1, gridColumn: "span 2" }} />
      <Cell n={4} />
    </Case>
    <Case label="order sets paint order" style={{ display: "flex", padding: 8 }}>
      <Cell n={0} style={{ order: 1, width: 80, height: 40 }} />
      <Cell n={1} style={{ width: 80, height: 40, marginRight: -40 }} />
      <Cell n={2} style={{ order: 1, width: 80, height: 40, marginLeft: -40 }} />
    </Case>
    <Case label="order, positioned items" style={{ display: "flex", padding: 8 }}>
      <Cell n={3} style={{ position: "relative", order: 1, width: 80, height: 40 }} />
      <Cell n={4} style={{ position: "relative", width: 80, height: 40, marginRight: -40 }} />
      <Cell n={5} style={{ position: "relative", order: 1, width: 80, height: 40, marginLeft: -40 }} />
    </Case>
    <Case label="order with text and absolute" style={{ display: "flex", position: "relative", fontSize: 18 }}>
      <Cell n={6} style={{ order: 1 }} />
      loose text
      <Cell n={7} style={{ position: "absolute", order: -5, right: 0, bottom: 0 }} />
      <Cell n={1} style={{ order: -1 }} />
    </Case>
  </AbsoluteFill>
);
