// SVG markers: arrowheads and dots at a shape's vertices, turned with
// the path (orient auto, auto-start-reverse, an angle), scaled by the
// stroke or not, in the shape's colors (context-fill, context-stroke),
// cut to their box or not; on straight lines, curves, arcs, polylines,
// closed polygons and paths of several pieces; to compare ngm's render
// with Chromium's (`bench/compare.py Markers`).
import React from "react";
import { AbsoluteFill } from "remotion";

const Cell: React.FC<{ i: number; children: React.ReactNode }> = ({ i, children }) => (
  <svg
    width={300}
    height={220}
    style={{ position: "absolute", left: 10 + (i % 4) * 318, top: 10 + Math.floor(i / 4) * 236, background: "#fff" }}
  >
    {children}
  </svg>
);

export const Markers: React.FC = () => (
  <AbsoluteFill style={{ background: "#e5e7eb" }}>
    {/* Definitions in an <svg> of their own, as icon sets keep them. */}
    <svg width={0} height={0} style={{ position: "absolute" }}>
      <defs>
        <marker id="arrow" viewBox="0 0 10 10" refX={10} refY={5} markerWidth={6} markerHeight={6} orient="auto-start-reverse">
          <path d="M 0 0 L 10 5 L 0 10 z" fill="context-stroke" />
        </marker>
        <marker id="red" viewBox="0 0 10 10" refX={8} refY={5} markerWidth={5} markerHeight={5} orient="auto">
          <path d="M 0 0 L 10 5 L 0 10 L 3 5 z" fill="#e11d48" />
        </marker>
        <marker id="dot" markerWidth={12} markerHeight={12} refX={6} refY={6} markerUnits="userSpaceOnUse">
          <circle cx={6} cy={6} r={5} fill="#f59e0b" stroke="#78350f" strokeWidth={1.5} />
        </marker>
        <marker id="tri" viewBox="-5 -5 10 10" markerWidth={4} markerHeight={4} orient="auto">
          <path d="M -4 -4 L 4 0 L -4 4 z" fill="context-fill" />
        </marker>
        <marker id="chevron" viewBox="0 0 10 10" refX={7} refY={5} markerWidth={4} markerHeight={4} orient="auto">
          <path d="M 2 1 L 8 5 L 2 9" fill="none" stroke="context-stroke" strokeWidth={1.5} strokeLinecap="round" strokeLinejoin="round" />
        </marker>
        <marker id="wide" viewBox="0 0 20 10" refX={10} refY={5} markerWidth={8} markerHeight={8} orient="auto">
          <rect x={-5} y={-5} width={30} height={20} fill="#10b981" />
          <path d="M 0 0 L 20 5 L 0 10 z" fill="#065f46" />
        </marker>
        <marker id="open" viewBox="0 0 10 10" refX={5} refY={5} markerWidth={6} markerHeight={6} overflow="visible" orient="auto">
          <path d="M -6 -2 L 5 5 L -6 12" fill="none" stroke="#7c3aed" strokeWidth={1.5} />
        </marker>
        <marker id="cut" viewBox="0 0 10 10" refX={5} refY={5} markerWidth={6} markerHeight={6} orient="auto">
          <path d="M -6 -2 L 5 5 L -6 12" fill="none" stroke="#7c3aed" strokeWidth={1.5} />
        </marker>
        <marker id="tilted" viewBox="0 0 10 10" refX={5} refY={5} markerWidth={5} markerHeight={5} orient="30deg">
          <rect x={1} y={1} width={8} height={8} fill="#0ea5e9" />
        </marker>
        <marker id="big" viewBox="0 0 10 10" refX={5} refY={5} markerWidth={8} markerHeight={8}>
          <circle cx={5} cy={5} r={5} fill="#facc15" />
        </marker>
        <marker id="bar" viewBox="0 0 2 10" refX={1} refY={5} markerWidth={1} markerHeight={5} orient="auto">
          <rect width={2} height={10} fill="#111827" />
        </marker>
      </defs>
    </svg>

    {/* Arrows both ends of a line, in the stroke's color. */}
    <Cell i={0}>
      <path d="M 40 170 L 250 50" stroke="#2563eb" strokeWidth={3} markerStart="url(#arrow)" markerEnd="url(#arrow)" />
      <line x1={40} y1={200} x2={260} y2={200} stroke="#16a34a" strokeWidth={2} markerEnd="url(#arrow)" />
    </Cell>
    {/* Curves: a cubic, a quadratic, smooth ones, an arc. */}
    <Cell i={1}>
      <path d="M 30 180 C 60 40 200 40 240 120" fill="none" stroke="#334155" strokeWidth={2} markerEnd="url(#red)" markerStart="url(#red)" />
      <path d="M 30 60 Q 120 0 160 60 T 270 60" fill="none" stroke="#9333ea" strokeWidth={2} markerEnd="url(#arrow)" markerMid="url(#bar)" />
      <path d="M 120 200 a 60 40 0 0 1 120 -20" fill="none" stroke="#ea580c" strokeWidth={2.5} markerEnd="url(#arrow)" markerStart="url(#arrow)" />
    </Cell>
    {/* Dots at every vertex of a polyline, in user units. */}
    <Cell i={2}>
      <polyline points="20,180 70,60 120,140 170,40 220,150 280,90" fill="none" stroke="#64748b" strokeWidth={4} markerStart="url(#dot)" markerMid="url(#dot)" markerEnd="url(#dot)" />
    </Cell>
    {/* A closed polygon: the marker shorthand, in the fill's color. */}
    <Cell i={3}>
      <polygon points="60,40 240,60 200,180 80,170" fill="#fde68a" stroke="#b45309" strokeWidth={3} style={{ marker: "url(#tri)" }} />
    </Cell>
    {/* Stroked chevrons, scaled by thicker strokes; a <g> passes them on. */}
    <Cell i={4}>
      <g markerEnd="url(#chevron)" stroke="#0f766e" fill="none">
        <line x1={30} y1={40} x2={250} y2={40} strokeWidth={2} />
        <line x1={30} y1={100} x2={250} y2={100} strokeWidth={4} />
        <path d="M 30 190 h 80 v -50 h 80 V 190 H 260" strokeWidth={3} markerMid="url(#bar)" />
      </g>
    </Cell>
    {/* A wide viewBox fitted in a square box, and cut to it. */}
    <Cell i={5}>
      <path d="M 30 60 L 250 60" stroke="#065f46" strokeWidth={3} markerEnd="url(#wide)" markerStart="url(#wide)" />
      <path d="M 40 180 L 140 110 L 250 180" fill="none" stroke="#065f46" strokeWidth={2} markerMid="url(#wide)" />
    </Cell>
    {/* overflow: visible, and the same cut. */}
    <Cell i={6}>
      <path d="M 30 60 L 250 80" stroke="#7c3aed" strokeWidth={2} markerEnd="url(#open)" />
      <path d="M 30 160 L 250 180" stroke="#7c3aed" strokeWidth={2} markerEnd="url(#cut)" />
    </Cell>
    {/* A fixed angle; a path of several pieces. */}
    <Cell i={7}>
      <path d="M 30 50 L 130 50 L 130 110 M 170 50 L 270 110 Z" fill="none" stroke="#0369a1" strokeWidth={2} markerStart="url(#tilted)" markerMid="url(#tilted)" markerEnd="url(#tilted)" />
      <path d="M 30 180 l 60 -30 l 60 30 l 60 -30 l 60 30" fill="none" stroke="#be123c" strokeWidth={2} markerMid="url(#red)" />
    </Cell>
    {/* Markers under the stroke (paint-order), and on a faded line. */}
    <Cell i={8}>
      <path d="M 40 60 L 260 60" stroke="#1e3a8a" strokeWidth={6} markerStart="url(#big)" markerEnd="url(#big)" paintOrder="markers" />
      <path d="M 40 150 L 260 150" stroke="#1e3a8a" strokeWidth={6} markerStart="url(#big)" markerEnd="url(#big)" opacity={0.5} />
    </Cell>
    {/* Shapes Chromium puts no markers on. */}
    <Cell i={9}>
      <rect x={40} y={40} width={100} height={60} fill="#cbd5e1" stroke="#475569" strokeWidth={3} markerStart="url(#big)" />
      <circle cx={210} cy={150} r={40} fill="#cbd5e1" stroke="#475569" strokeWidth={3} markerEnd="url(#big)" />
    </Cell>
    {/* Inside its own <svg>, turned with the drawing. */}
    <Cell i={10}>
      <defs>
        <marker id="local" viewBox="0 0 10 10" refX={5} refY={5} markerWidth={4} markerHeight={4} orient="auto">
          <path d="M 0 0 L 10 5 L 0 10 z" fill="#dc2626" />
        </marker>
      </defs>
      <g transform="translate(150 110) rotate(-25) scale(1.4)">
        <path d="M -80 0 C -40 -60 40 60 80 0" fill="none" stroke="#111" strokeWidth={1.5} markerEnd="url(#local)" markerMid="url(#local)" markerStart="url(#local)" />
      </g>
    </Cell>
    {/* Closing a path back where it started; a zero-length piece. */}
    <Cell i={11}>
      <path d="M 60 60 L 240 60 L 150 180 Z" fill="none" stroke="#0891b2" strokeWidth={2} markerStart="url(#red)" markerMid="url(#red)" markerEnd="url(#red)" />
      <path d="M 40 200 L 40 200" stroke="#000" strokeWidth={2} markerEnd="url(#arrow)" />
    </Cell>
  </AbsoluteFill>
);
