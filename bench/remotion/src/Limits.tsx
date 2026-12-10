import React from "react";
import { AbsoluteFill } from "remotion";

// Least and greatest widths sized by what a box holds (min-content,
// max-content, fit-content, stretch), and sizes worked out by min(),
// max() and clamp() of a percentage, on boxes with content and without.

const box: React.CSSProperties = { background: "#8cf", border: "3px solid #036", padding: 6, fontSize: 22, fontFamily: "Helvetica" };
const bar: React.CSSProperties = { background: "#e63", height: 30 };
const cell: React.CSSProperties = { width: 380, height: 150, position: "relative", background: "#f4f4f4", overflow: "hidden" };

const cases: React.ReactNode[] = [
  <div style={{ ...box, maxWidth: "max-content" }}>Short text</div>,
  <div style={{ ...box, maxWidth: "max-content" }}>A long sentence that will not fit in the cell at all</div>,
  <div style={{ width: 50 }}>
    <div style={{ ...box, minWidth: "min-content" }}>Extraordinary words here</div>
  </div>,
  <div style={{ display: "flex", width: 300, gap: 8 }}>
    <div style={{ ...box, minWidth: "max-content" }}>No shrink here</div>
    <div style={{ ...box, flex: 1 }}>Rest of row</div>
  </div>,
  <div style={{ ...box, boxSizing: "content-box", maxWidth: "fit-content", marginLeft: 20 }}>Fit me please</div>,
  <div style={{ display: "flex", width: 260 }}>
    <div style={{ ...box, minWidth: "fit-content", margin: "0 10px" }}>Fit content in a flex row</div>
    <div style={{ ...box, flexShrink: 0, width: 100 }}>B</div>
  </div>,
  <div style={{ ...box, maxWidth: "min-content" }}>Each word alone</div>,
  <div style={{ padding: 10 }}>
    <div style={{ ...box, width: 50, minWidth: "-webkit-fill-available", marginRight: 30 }}>Stretched</div>
  </div>,
  <div style={{ ...box, width: 300, maxWidth: "min-content" }}>Narrow words win</div>,
  <div style={{ display: "flex", flexDirection: "column", width: 340 }}>
    <div style={{ ...box, maxWidth: "fit-content" }}>Tag</div>
    <div style={{ ...box, maxWidth: "fit-content" }}>A longer tag that wraps around inside</div>
  </div>,
  <>
    <div style={{ ...bar, width: "min(100%, 200px)" }} />
    <div style={{ ...bar, width: "clamp(100px, 50%, 150px)", marginTop: 8 }} />
    <div style={{ ...bar, maxWidth: "min(90%, 250px)", marginTop: 8 }} />
  </>,
  <>
    <div style={{ ...bar, marginLeft: "max(10%, 80px)" }} />
    <div style={{ background: "#36c", paddingLeft: "clamp(10px, 40%, 300px)", marginTop: 8 }}>
      <div style={bar} />
    </div>
    <div style={{ ...bar, position: "absolute", width: 40, left: "max(10%, 120px)", top: "min(80%, 110px)" }} />
  </>,
];

export const Limits: React.FC = () => (
  <AbsoluteFill style={{ background: "white", flexDirection: "row", flexWrap: "wrap", gap: 10, padding: 10, alignContent: "flex-start" }}>
    {cases.map((c, i) => (
      <div key={i} style={cell}>
        {c}
      </div>
    ))}
  </AbsoluteFill>
);
