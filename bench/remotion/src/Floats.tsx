import React from "react";
import { AbsoluteFill, Img, staticFile } from "remotion";

// Floats: text wrapping around boxes floated left and right, clearing
// them, drop caps, and the boxes that hold them.
const T = "The quick brown fox jumps over the lazy dog while the five boxing wizards jump quickly, and a wizard's job is to vex chumps quickly in fog.";
const box = (w: number | string, h: number, c: string, side: "left" | "right", extra: React.CSSProperties = {}): React.CSSProperties => ({ float: side, width: w, height: h, background: c, ...extra });
const cell = (k: number, extra: React.CSSProperties = {}): React.CSSProperties => ({
  position: "absolute",
  left: 20 + (k % 6) * 316,
  top: 20 + Math.floor(k / 6) * 265,
  width: 290,
  fontFamily: "Helvetica",
  fontSize: 15,
  lineHeight: "20px",
  color: "#111",
  ...extra,
});

export const Floats: React.FC = () => (
  <AbsoluteFill style={{ background: "white" }}>
    <style>{`.drop::first-letter { float: left; font-size: 54px; line-height: 46px; margin: 2px 6px 0 0; color: #c22; }
.mark::before { content: ""; float: right; width: 40px; height: 40px; margin-left: 8px; background: #f90; border-radius: 50%; }`}</style>
    <div style={cell(0)}><div style={box(110, 70, "#4a8", "left", { marginRight: 10 })} />{T}</div>
    <div style={cell(1)}><div style={box(90, 90, "#48c", "right", { marginLeft: 12 })} />{T}</div>
    <div style={cell(2)}><p style={{ margin: 0 }}><span style={box(80, 140, "#c84", "left", { marginRight: 8 })} />Short paragraph.</p><p style={{ margin: "8px 0 0" }}>{T}</p></div>
    <div style={cell(3)}><div style={box(70, 60, "#a4c", "left")} /><div style={box(60, 100, "#4ac", "right")} />Beside.<div style={{ clear: "both", background: "#eee" }}>Cleared below both floats.</div></div>
    <div style={cell(4)}><div style={box(50, 50, "#e55", "left", { marginRight: 6 })} /><div style={box(50, 80, "#5e5", "left", { marginRight: 6 })} />{T}</div>
    <div style={cell(5, { textAlign: "center" })}><div style={box(100, 70, "#c4a", "left")} />{T}</div>
    <div style={cell(6)}><p className="drop" style={{ margin: 0 }}>{T} {T}</p></div>
    <div style={cell(7)}><div style={box(240, 50, "#888", "left")} />Supercalifragilistic words follow here after.</div>
    <div style={cell(8)}><div style={{ float: "left", background: "#fd8", padding: 6, marginRight: 8 }}>Note: fit</div>{T}</div>
    <div style={cell(9, { overflow: "hidden", background: "#def" })}><div style={box(80, 120, "#36a", "right")} />A container that holds its float.</div>
    <div style={cell(10)}><div style={box(90, 60, "#6a6", "left", { marginRight: 10 })} />Some <span style={{ background: "#fe9" }}>highlighted words that run on across lines</span> and <u>underlined text too</u> here.</div>
    <div style={cell(11)}><div style={box(120, 90, "linear-gradient(#f80, #08f)", "right", { borderRadius: 12, margin: "0 0 6px 10px" })} />{T}</div>
    <div style={cell(12)}><div style={box(80, 120, "#e74", "left", { marginRight: 8 })} />One line.<div style={{ background: "#cde", padding: "4px 0" }}>{T}</div></div>
    <div style={cell(13, { textIndent: 24 })}><div style={box(90, 60, "#4a8", "left")} />{T}</div>
    <div style={cell(14)}><div style={box(90, 70, "#48c", "left", { marginRight: 8 })} />Words <span style={{ display: "inline-block", width: 40, height: 28, background: "#fc4", verticalAlign: "middle" }} /> after a box in the line and more words to wrap around.</div>
    <div style={cell(15)}><div style={box("30%", 80, "#a4c", "right", { marginLeft: 8 })} />{T}</div>
    <div style={cell(16)}><div><div style={box(100, 130, "#c84", "left", { marginRight: 10 })} /></div><p style={{ margin: 0, background: "#eee" }}>{T}</p></div>
    <div style={cell(17)}><div style={box(90, 64, "#6a6", "left", { marginRight: 8 })} />Small text then <span style={{ fontSize: 32, lineHeight: "38px" }}>BIG</span> words that run on past the float below it.</div>
    <div style={cell(18)}><div style={box(70, 90, "#e55", "left", { marginRight: 8 })} /><p style={{ margin: 0 }}>Beside it.</p><p style={{ margin: "6px 0 0", clear: "left" }}>{T}</p></div>
    <ul style={cell(19, { margin: 0, paddingLeft: 24 })}><li><div style={box(56, 44, "#5ae", "left", { marginRight: 6 })} />A list item beside a float, with text that wraps on.</li><li>Second item.</li></ul>
    <div style={cell(20)}><Img src={staticFile("photo.jpg")} style={{ float: "left", width: 120, height: 90, objectFit: "cover", marginRight: 10, borderRadius: 8 }} />{T}</div>
    <div style={cell(21, { textAlign: "justify" })}><div style={box(100, 70, "#4ac", "right", { marginLeft: 8 })} />{T}</div>
    <div style={cell(22)}><div style={box(90, 110, "#36a", "left", { marginRight: 8 })} /><div style={{ display: "flow-root", background: "#fde" }}>A flow root beside the float, narrowed whole.</div>{T.slice(0, 60)}</div>
    <div style={cell(23)}><p className="mark" style={{ margin: 0 }}>{T}</p><div style={{ width: 160, background: "#f4f4f4", marginTop: 10 }}><div style={box(200, 30, "#888", "left")} />After a float too wide.</div></div>
  </AbsoluteFill>
);
