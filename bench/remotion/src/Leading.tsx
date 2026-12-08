// A compatibility check like Features: how tall lines are when the inline
// elements in them have line heights and sizes of their own (a length
// inherited as a length, a number as a number, the block's strut, a span
// with no line height at all, raised and lowered text, in raised text
// too), each case in a box
// drawn with an outline, to compare ngm's render with Chromium's
// (`bench/compare.py Leading`).

import type { CSSProperties, ReactNode } from "react";
import { AbsoluteFill } from "remotion";

const Case = ({ label, style, children }: { label: string; style?: CSSProperties; children: ReactNode }) => (
  <div style={{ display: "flex", flexDirection: "column", gap: 4 }}>
    <div style={{ fontSize: 13, color: "#64748b" }}>{label}</div>
    <div style={{ width: 280, outline: "1px solid #94a3b8", background: "#fff", fontSize: 16, ...style }}>{children}</div>
  </div>
);

const big = { fontSize: 32, color: "#2563eb" };
const mark = { background: "#fde68a" };

export const Leading = () => (
  <AbsoluteFill style={{ background: "#f1f5f9", padding: 28, fontFamily: "Arial, sans-serif", color: "#0f172a", display: "grid", gridTemplateColumns: "repeat(6, 296px)", alignContent: "start", alignItems: "start", gap: "18px 14px" }}>
    <Case label="24px, a 32px span" style={{ lineHeight: "24px" }}>Small <span style={big}>Big</span> small text that wraps onto another line</Case>
    <Case label="1.5, a 32px span" style={{ lineHeight: 1.5 }}>Small <span style={big}>Big</span> small text that wraps onto another line</Case>
    <Case label="150%, a 32px span" style={{ lineHeight: "150%" }}>Small <span style={big}>Big</span> small text that wraps onto another line</Case>
    <Case label="2em, a 32px span" style={{ lineHeight: "2em" }}>Small <span style={big}>Big</span> small text that wraps onto another line</Case>
    <Case label="40px block, a 10px span only" style={{ fontSize: 40 }}><span style={{ fontSize: 10, ...mark }}>tiny text in a big block</span></Case>
    <Case label="span line-height 0, lowered" ><span style={{ fontSize: 40, lineHeight: 0, verticalAlign: -12, color: "#2563eb" }}>{"“"}</span>Said well, said twice over the line</Case>
    <Case label="1.5 block, span line-height 3" style={{ lineHeight: 1.5 }}>Before <span style={{ lineHeight: 3, ...mark }}>tall span</span> after it, and more text</Case>
    <Case label="span 10px line-height, 30px font"><span style={{ lineHeight: "10px", fontSize: 30, ...mark }}>Squeezed</span> normal text after it</Case>
    <Case label="super and sub, smaller"><span>E = mc<sup>2</sup> and H<sub>2</sub>O in a line</span> that wraps once more</Case>
    <Case label="line-height 1, super" style={{ lineHeight: 1 }}>Footnote<span style={{ verticalAlign: "super", fontSize: 10 }}>12</span> text in a tight block that wraps</Case>
    <Case label="big span on the second line" style={{ lineHeight: "20px" }}>First line of small text here, then <span style={{ fontSize: 28 }}>Big</span> on the next</Case>
    <Case label="span line-height normal in 1.2 block" style={{ lineHeight: 1.2 }}>Text <span style={{ lineHeight: "normal", fontSize: 24, ...mark }}>normal</span> mixed in a block</Case>
    <Case label="inline-block, line-height 1" style={{ lineHeight: 1 }}>Text <span style={{ display: "inline-block", padding: 6, background: "#bfdbfe" }}>box</span> text after it here</Case>
    <Case label="nested spans, px then number" style={{ lineHeight: "18px" }}>a <span style={{ fontSize: 24 }}>b <span style={{ lineHeight: 2, fontSize: 12, ...mark }}>c</span> d</span> e text after</Case>
    <Case label="text-top and text-bottom"><span style={{ fontSize: 30 }}>Big <span style={{ fontSize: 12, verticalAlign: "text-top", ...mark }}>top</span> <span style={{ fontSize: 12, verticalAlign: "text-bottom", ...mark }}>bottom</span></span></Case>
    <Case label="middle"><span style={{ fontSize: 30 }}>Big <span style={{ fontSize: 12, verticalAlign: "middle", ...mark }}>middle</span></span> after</Case>
    <Case label="super in a big span (a price)">Now <span style={{ fontSize: 48, fontWeight: 700 }}>$9<sup style={{ fontSize: "0.5em" }}>99</sup></span> only</Case>
    <Case label="super in super">x<sup>2<sup>n</sup></sup> and e<sup>i<sub>k</sub></sup> in text</Case>
  </AbsoluteFill>
);
