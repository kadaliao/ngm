// ::first-letter: a big colored letter, through a quote before it, inside
// a span, a child block and a ::before, made a pill, upper-cased, in list
// items; with what Chromium passes over there (display, position) and
// what has no first letter (a flex box, a line starting with an
// inline-block); and text shadows of spans; to compare ngm's render with
// Chromium's (`bench/compare.py FirstLetter`).
import React from "react";
import { AbsoluteFill } from "remotion";

const css = `
.fl { font: 22px/32px Georgia, serif; color: #1f2937; }
.fl p, .fl div { margin: 0; }
.big::first-letter { font-size: 2.6em; color: #c2410c; font-weight: bold; }
.quote::first-letter { font-size: 2em; color: #7c3aed; }
.outer::first-letter { color: #0d9488; font-size: 1.8em; }
.spanned::first-letter { font-size: 2.2em; }
.pre::before { content: "Note: "; color: #475569; }
.pre::first-letter { color: #dc2626; font-size: 1.6em; }
.pill::first-letter { background: #1e293b; color: #fff; padding: 2px 10px; margin-right: 6px; border-radius: 8px; font-family: Arial; }
.upper::first-letter { text-transform: uppercase; color: #2563eb; font-size: 1.5em; text-decoration: underline; }
.ignored::first-letter { display: block; position: absolute; top: 0; color: #16a34a; font-size: 2em; }
.flexy { display: flex; gap: 8px; }
.flexy::first-letter, .boxed::first-letter { color: red; font-size: 3em; }
.items li::first-letter { color: #db2777; font-weight: bold; font-size: 1.3em; }
.shadow::first-letter { font-size: 2.4em; color: #f59e0b; text-shadow: 2px 2px 0 #92400e; letter-spacing: 4px; }
.inl { display: inline-block; width: 26px; height: 18px; background: #94a3b8; }
`;

const Cell: React.FC<{ i: number; children: React.ReactNode }> = ({ i, children }) => (
  <div style={{ position: "absolute", left: 20 + (i % 3) * 420, top: 20 + Math.floor(i / 3) * 175, width: 400, height: 160, background: "#fff", padding: 10, boxSizing: "border-box" }}>
    {children}
  </div>
);

export const FirstLetter: React.FC = () => (
  <AbsoluteFill className="fl" style={{ background: "#e5e7eb" }}>
    <style>{css}</style>
    <Cell i={0}>
      <p className="big">Once upon a time, a letter grew three times its size and took on a color of its own.</p>
    </Cell>
    <Cell i={1}>
      <p className="quote">“Quoted,” she said, and the mark went with the letter.</p>
    </Cell>
    <Cell i={2}>
      <div className="outer">
        <p>The first paragraph in a block takes its letter.</p>
        <p>The second doesn't.</p>
      </div>
    </Cell>
    <Cell i={3}>
      <p className="spanned">
        <span style={{ color: "#0369a1", fontStyle: "italic" }}>Inside</span> a span, the letter keeps the span's color.
      </p>
    </Cell>
    <Cell i={4}>
      <p className="pre">the letter is in what ::before adds.</p>
    </Cell>
    <Cell i={5}>
      <p className="pill">Badge-like, with padding and rounded corners around it.</p>
    </Cell>
    <Cell i={6}>
      <p className="upper">lower case made upper, and underlined.</p>
      <p className="ignored">Display and position pass over it.</p>
    </Cell>
    <Cell i={7}>
      <div className="flexy">
        <span>Flex</span>
        <span>boxes have none.</span>
      </div>
      <p className="boxed">
        <span className="inl" /> Nor after an inline-block.
      </p>
    </Cell>
    <Cell i={8}>
      <ul className="items" style={{ margin: 0, paddingLeft: 24 }}>
        <li>apples</li>
        <li>(bananas)</li>
        <li>cherries</li>
      </ul>
    </Cell>
    <Cell i={9}>
      <p className="shadow">Shadowed and spaced out.</p>
    </Cell>
    {/* Text shadows are each span's own. */}
    <Cell i={10}>
      <p style={{ textShadow: "1px 1px 0" }}>
        Plain, <span style={{ color: "#dc2626" }}>red with a red shadow</span>, and{" "}
        <span style={{ textShadow: "0 0 6px #0ea5e9", color: "#0c4a6e" }}>glowing</span> words.
      </p>
    </Cell>
  </AbsoluteFill>
);
