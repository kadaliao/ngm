// A compatibility check like Features: list items' markers (shapes and
// numbers, outside and inside, `::marker` styles, numbering with `start`,
// `value` and `reversed`, nested lists), each case in a box drawn with an
// outline, to compare ngm's render with Chromium's
// (`bench/compare.py Lists`).

import type { ReactNode } from "react";
import { AbsoluteFill } from "remotion";

const css = `
.red li::marker { color: #e11d48; font-size: 26px; }
.blue li::marker { color: #2563eb; font-weight: bold; }
.arrow li::marker { content: "\\2192  "; color: #16a34a; }
.shadow li::marker { text-shadow: 2px 2px 0 #f59e0b; letter-spacing: 3px; }
.tall li::marker { line-height: 40px; }
.sky ::marker { color: #0ea5e9; }
`;

const Case = ({ label, children }: { label: string; children: ReactNode }) => (
  <div style={{ display: "flex", flexDirection: "column", gap: 4 }}>
    <div style={{ fontSize: 13, color: "#64748b" }}>{label}</div>
    <div style={{ width: 280, minHeight: 60, outline: "1px solid #94a3b8", background: "#fff", padding: 6, fontSize: 18 }}>{children}</div>
  </div>
);

const flat = { margin: 0 };

export const Lists = () => (
  <AbsoluteFill style={{ background: "#f1f5f9", padding: 28, fontFamily: "Arial, sans-serif", color: "#0f172a", display: "grid", gridTemplateColumns: "repeat(6, 296px)", alignContent: "start", alignItems: "start", gap: "18px 14px" }}>
    <style>{css}</style>
    <Case label="discs">
      <ul style={flat}><li>Apples</li><li>Pears, which wrap onto a second line here</li><li>Plums</li></ul>
    </Case>
    <Case label="numbers, start and value">
      <ol start={7} style={flat}><li>seven</li><li value={20}>twenty</li><li>twenty-one</li></ol>
    </Case>
    <Case label="nested lists">
      <ul style={flat}><li>one<ul><li>circle<ul><li>square</li></ul></li></ul></li><li>two</li></ul>
    </Case>
    <Case label="reversed">
      <ol reversed style={flat}><li>three</li><li>two</li><li>one</li></ol>
    </Case>
    <Case label="::marker color and size">
      <ol className="red" style={{ ...flat, listStyleType: "decimal-leading-zero" }}><li>red</li><li>big</li></ol>
    </Case>
    <Case label="inside: square, circle, greek">
      <ul className="blue" style={{ ...flat, listStyle: "inside square" }}><li>square in</li><li style={{ listStyleType: "circle" }}>circle in</li><li style={{ listStyleType: "lower-greek" }}>greek</li></ul>
    </Case>
    <Case label="padded, bordered, centered">
      <ul style={flat}><li style={{ paddingLeft: 20, background: "#e0e7ff" }}>padded</li><li style={{ borderLeft: "4px solid #f43f5e" }}>bordered</li><li style={{ textAlign: "center" }}>centered</li></ul>
    </Case>
    <Case label="a paragraph first">
      <ol style={flat}><li><p style={{ margin: 0, fontSize: 26 }}>Big para</p>then text</li><li><div style={{ height: 14, background: "#fde68a" }} />after a block</li></ol>
    </Case>
    <Case label="roman, alpha, type">
      <ol style={{ ...flat, listStyleType: "upper-roman" }}><li>one</li><li>two</li></ol>
      <ol type="a" style={flat}><li>alpha</li><li>beta</li></ol>
    </Case>
    <Case label="strings">
      <ul style={{ ...flat, listStyleType: "'\\2605  '" }}><li>a star</li></ul>
      <ul className="arrow" style={flat}><li>an arrow</li></ul>
    </Case>
    <Case label="an empty item">
      <ol style={{ ...flat, background: "#f1f5f9" }}><li /><li>after it</li></ol>
    </Case>
    <Case label="sizes">
      <ul style={{ ...flat, fontSize: 13 }}><li>13px</li></ul>
      <ul style={{ ...flat, fontSize: 24 }}><li>24px</li></ul>
      <ul style={{ ...flat, fontSize: 32, listStylePosition: "inside" }}><li>32px in</li></ul>
    </Case>
    <Case label="marker: (Tailwind's variant)">
      <ul className="sky" style={{ ...flat, listStyleType: "disc", paddingLeft: 20 }}><li>sky dots</li><li>and more</li></ul>
    </Case>
    <Case label="underlined, outside and inside">
      <ol style={{ ...flat, textDecoration: "underline" }}><li>outside</li></ol>
      <ol style={{ ...flat, textDecoration: "underline", listStylePosition: "inside" }}><li>inside</li></ol>
    </Case>
    <Case label="serif and monospace">
      <ol style={{ ...flat, fontFamily: "Georgia, serif" }}><li>Georgia</li></ol>
      <ul style={{ ...flat, fontFamily: "serif" }}><li>Times</li></ul>
      <ol style={{ ...flat, fontFamily: "monospace" }}><li>Menlo</li></ol>
    </Case>
    <Case label="line height, shadows">
      <ul style={{ ...flat, lineHeight: 1.7 }}><li>roomy</li><li>lines</li></ul>
      <ol className="shadow" style={flat}><li>shadowed</li></ol>
      <ol className="tall" style={flat}><li>tall marker</li></ol>
    </Case>
    <Case label="in a flex row">
      <ul style={{ ...flat, display: "flex", gap: 36, paddingLeft: 24 }}><li>one</li><li>two</li><li>three</li></ul>
    </Case>
    <Case label="inline-block first, none">
      <ul style={flat}><li><span style={{ display: "inline-block", padding: "2px 6px", background: "#dcfce7" }}>tag</span> text</li><li style={{ listStyleType: "none" }}>no marker</li><li>back</li></ul>
    </Case>
  </AbsoluteFill>
);
