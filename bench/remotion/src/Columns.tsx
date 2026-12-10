import React from "react";
import { AbsoluteFill, Img, staticFile } from "remotion";

// Multi-column layout: the content broken into columns between lines and
// boxes and balanced as Blink balances them (orphans, widows,
// break-inside: avoid, a margin cut off at a column's end), or filled to
// a height; rules between columns of every style; boxes broken across
// columns sliced; positioned boxes, faded and turned ones in the column
// their box is in; boxes sized by their content as Blink sizes columns.

const words = "Lorem ipsum dolor sit amet consectetur adipiscing elit sed do eiusmod tempor incididunt ut labore et dolore magna aliqua Ut enim ad minim veniam quis nostrud exercitation ullamco laboris nisi ut aliquip ex ea commodo consequat".split(" ");
const text = (n: number, from = 0) => Array.from({ length: n }, (_, i) => words[(from + i) % words.length]).join(" ") + ".";
const at = (k: number): React.CSSProperties => ({ position: "absolute", left: 20 + (k % 3) * 630, top: 20 + Math.floor(k / 3) * 350 });
const cell = (k: number, extra: React.CSSProperties = {}): React.CSSProperties => ({
  ...at(k),
  width: 600,
  fontFamily: "Helvetica",
  fontSize: 16,
  lineHeight: "22px",
  color: "#111",
  background: "#f4f4f4",
  ...extra,
});
const p: React.CSSProperties = { margin: "0 0 10px" };
const card = (h: number, c: string): React.CSSProperties => ({ breakInside: "avoid", marginBottom: 12, height: h, background: c, borderRadius: 8, padding: 8, color: "white" });

export const Columns: React.FC = () => (
  <AbsoluteFill style={{ background: "white" }}>
    <div style={cell(0, { columnCount: 2 })}>
      <p style={p}>{text(30)}</p>
      <p style={p}>{text(22, 5)}</p>
      <p style={p}>{text(18, 9)}</p>
    </div>
    <div style={cell(1, { columnCount: 3, columnGap: 30, columnRule: "2px solid #c33" })}>{text(90)}</div>
    <div style={cell(2, { columnWidth: 160, columnRule: "4px dashed #36c", padding: 10 })}>
      <h3 style={{ margin: "0 0 8px", fontSize: 20 }}>A heading</h3>
      <p style={p}>{text(25)}</p>
      <h3 style={{ margin: "12px 0 8px", fontSize: 20 }}>Another</h3>
      <p style={p}>{text(20, 3)}</p>
    </div>
    <div style={cell(3, { columnCount: 3, height: 200 })}>{text(40)}</div>
    <div style={cell(4, { columnCount: 3, height: 140, columnFill: "auto" })}>{text(60)}</div>
    <div style={cell(5, { columns: 3, columnGap: 12 })}>
      <div style={card(60, "#e55")}>One</div>
      <div style={card(110, "#5a5")}>Two</div>
      <div style={card(40, "#55e")}>Three</div>
      <div style={card(90, "#c5c")}>Four</div>
      <div style={card(70, "#5cc")}>Five</div>
      <div style={card(50, "#cc5")}>Six</div>
      <div style={card(80, "#888")}>Seven</div>
    </div>
    <div style={cell(6, { columnCount: 2, columnRule: "6px double #393" })}>
      <p style={p}>{text(12)}</p>
      <Img src={staticFile("photo.jpg")} style={{ width: "100%", display: "block", marginBottom: 10 }} />
      <p style={p}>{text(30, 4)}</p>
    </div>
    <div style={cell(7, { columnCount: 2 })}>
      <div style={{ background: "#fd8", padding: 10, border: "3px solid #a80", borderRadius: 10 }}>{text(60)}</div>
    </div>
    <div style={cell(8, { columnCount: 3, columnRule: "3px dotted #555", columnGap: 40 })}>
      <p style={p}>{text(9)}</p>
      <p style={p}>{text(14, 2)}</p>
      <p style={p}>{text(7, 6)}</p>
      <p style={p}>{text(16, 1)}</p>
    </div>
    <div style={cell(9, { columnCount: 3, columnRule: "6px dotted #c33", columnGap: 40 })}>{text(50)}</div>
    <div style={cell(10, { columnCount: 2, columnRule: "6px groove #3a6", columnGap: 30 })}>{text(40)}</div>
    <div style={cell(11, { columnCount: 4, columnRule: "1px dashed #333", columnGap: "5%" })}>{text(50)}</div>
    <div style={{ ...cell(12), width: undefined, columnCount: 2, columnRule: "4px inset #888" }}>
      <div>Alpha</div><div>Beta</div><div>Gamma</div><div>Delta</div><div>Epsilon</div>
    </div>
    <div style={{ ...at(13), display: "flex", gap: 10, width: 600, fontFamily: "Helvetica", fontSize: 16, lineHeight: "22px", background: "#eef" }}>
      <div style={{ columnCount: 2, background: "#fde" }}><div>One</div><div>Two</div><div>Three</div><div>Four</div></div>
      <div style={{ flex: 1, background: "#dfe" }}>{text(12)}</div>
    </div>
    <div style={cell(14, { columnCount: 3, maxHeight: 100 })}>{text(60)}</div>
    <div style={cell(15, { columnCount: 2, orphans: 3, widows: 3 })}>
      <p style={p}>{text(14)}</p>
      <p style={p}>{text(40, 4)}</p>
    </div>
    <div style={cell(16, { columnCount: 3 })}>
      <p style={p}>{text(16)}</p>
      <p style={{ ...p, opacity: 0.5, background: "#8cf" }}>{text(20, 2)}</p>
      <p style={{ ...p, transform: "rotate(-3deg)", background: "#c8f" }}>{text(10, 5)}</p>
    </div>
    <div style={cell(17, { columnCount: 2 })}>
      <p style={p}>{text(24)}</p>
      <div style={{ position: "relative", background: "#efe", padding: 6 }}>
        {text(30, 4)}
        <span style={{ position: "absolute", left: 4, top: 4, width: 14, height: 14, background: "#3a3", borderRadius: 7 }} />
      </div>
    </div>
  </AbsoluteFill>
);
