// A compatibility check like Features: boxes and text made by `::before`
// and `::after` (strings, escapes, `attr()`, quotation marks and `<q>`,
// boxes laid out as blocks, flex items and positioned overlays), each case
// in a box drawn with an outline, to compare ngm's render with Chromium's
// (`bench/compare.py Generated`).

import type { ReactNode } from "react";
import { AbsoluteFill } from "remotion";

const css = `
.star::before { content: "\\2605  "; color: #d97706; }
.big-quote::before { content: "\\201C"; font-size: 40px; line-height: 0; vertical-align: -12px; color: #2563eb; }
.big-quote::after { content: "\\201D"; font-size: 40px; line-height: 0; vertical-align: -12px; color: #2563eb; }
.overlay { position: relative; height: 70px; background: #2563eb; color: white; padding: 8px; }
.overlay::after { content: ""; position: absolute; inset: 0; background: linear-gradient(90deg, transparent, rgba(0, 0, 0, 0.6)); }
.note::after { content: " (" attr(data-note) ")"; color: #64748b; }
.missing::after { content: "[" attr(data-none) "]"; }
.label::before { content: "NEW"; display: block; width: fit-content; background: #16a34a; color: white; padding: 2px 6px; border-radius: 4px; margin-bottom: 4px; font-size: 12px; font-weight: 700; }
.row { display: flex; gap: 8px; align-items: center; }
.row::before, .row::after { content: ""; width: 20px; height: 20px; background: #dc2626; }
.row::after { background: #7c3aed; border-radius: 50%; }
.vars { --arrow: "\\2192  "; }
.vars::before { content: var(--arrow); color: #db2777; }
.custom q { quotes: "\\AB" "\\BB" "\\2039" "\\203A"; }
.lines::after { content: "one\\A two"; white-space: pre; color: #0891b2; }
.gone::before { content: "never"; }
.gone.off::before { content: none; }
.hidden::before { content: "hidden"; display: none; }
.dot::before { content: ""; display: inline-block; width: 10px; height: 10px; border-radius: 50%; background: #16a34a; margin-right: 6px; vertical-align: middle; }
.hover:hover::before { content: "hovered"; }
.counter-free::before { content: "1. "; font-weight: 700; }
.both::before { content: "<"; } .both::after { content: ">"; } .both { color: #4b5563; }
.layered { position: relative; height: 70px; }
.layered::before { content: ""; position: absolute; left: 10px; top: 10px; width: 50px; height: 50px; background: #d97706; z-index: -1; }
.layered::after { content: "on top"; position: absolute; left: 30px; top: 30px; background: #0f172a; color: white; padding: 2px 4px; }
.ctx { isolation: isolate; }
.grid { display: grid; grid-template-columns: 1fr 1fr; gap: 4px; }
.grid::before { content: "before"; background: #e2e8f0; }
.grid::after { content: "after"; background: #cbd5e1; }
.contents::before { content: "in "; display: contents; color: #2563eb; }
`;

const Case = ({ label, children }: { label: string; children: ReactNode }) => (
  <div style={{ display: "flex", flexDirection: "column", gap: 4 }}>
    <div style={{ fontSize: 13, color: "#64748b" }}>{label}</div>
    <div style={{ width: 280, minHeight: 60, outline: "1px solid #94a3b8", background: "#fff", padding: 6, fontSize: 18 }}>{children}</div>
  </div>
);

export const Generated = () => (
  <AbsoluteFill style={{ background: "#f1f5f9", padding: 28, fontFamily: "Arial, sans-serif", color: "#0f172a", display: "grid", gridTemplateColumns: "repeat(6, 296px)", alignContent: "start", alignItems: "start", gap: "18px 14px" }}>
    <style>{css}</style>
    <Case label="a string with an escape"><span className="star">Starred</span></Case>
    <Case label="big quotation marks"><div className="big-quote">Said well</div></Case>
    <Case label="an overlay (position: absolute)"><div className="overlay">Shaded</div></Case>
    <Case label="attr()"><span className="note" data-note="see below">Text</span></Case>
    <Case label="attr() of nothing"><span className="missing">Text</span></Case>
    <Case label="a block before"><div className="label">Headline</div></Case>
    <Case label="flex items"><div className="row">middle</div></Case>
    <Case label="content through var()"><div className="vars">Next</div></Case>
    <Case label="<q> nested"><q>Outer <q>inner</q> again</q></Case>
    <Case label="quotes given"><div className="custom"><q>Outer <q>inner</q> again</q></div></Case>
    <Case label="a line break (\A, pre)"><div className="lines">Lines: </div></Case>
    <Case label="content: none, display: none"><div className="gone off">no before</div><div className="hidden">nor here</div></Case>
    <Case label="an inline-block dot"><div className="dot">Online</div></Case>
    <Case label=":hover never applies"><div className="hover">plain</div></Case>
    <Case label="bold number"><div className="counter-free">First step</div></Case>
    <Case label="both sides"><span className="both">tag</span></Case>
    <Case label="z-index -1 and on top"><div className="layered ctx">base text</div></Case>
    <Case label="grid items"><div className="grid"><div>one</div><div>two</div></div></Case>
    <Case label="display: contents"><div className="contents">line</div></Case>
  </AbsoluteFill>
);
