// SVG text placed a <tspan> at a time: lines (x and dy), each anchored
// on its own; a raised figure (dy) and what follows it; dx inside a line;
// x and y both; an outer <tspan>'s x with an inner one's dy; a <tspan>
// placed with nothing in it (it places nothing); white space between.

import React from "react";
import { AbsoluteFill } from "remotion";

const at = (i: number): React.CSSProperties => ({ position: "absolute", left: (i % 4) * 320 + 20, top: Math.floor(i / 4) * 230 + 20 });

const Cell: React.FC<{ i: number; children: React.ReactNode }> = ({ i, children }) => (
  <svg width={300} height={210} style={{ ...at(i), background: "#fff" }}>
    <line x1={150} y1={0} x2={150} y2={210} stroke="#e5e7eb" />
    {children}
  </svg>
);

const font = { fontFamily: "Helvetica", fontSize: 22 };

export const Tspans: React.FC = () => (
  <AbsoluteFill style={{ background: "#f3f4f6" }}>
    {(["start", "middle", "end"] as const).map((anchor, i) => (
      <Cell key={anchor} i={i}>
        <text x={150} y={20} textAnchor={anchor} {...font} fill="#111827">
          <tspan x={150} dy="1.2em">Revenue grew</tspan>
          <tspan x={150} dy="1.2em" fontWeight={700} fill="#2563eb">
            by 42%
          </tspan>
          <tspan x={150} dy="1.2em">in the third quarter</tspan>
        </text>
      </Cell>
    ))}
    <Cell i={3}>
      <text x={20} y={60} {...font} fontSize={32}>
        E = mc<tspan dy={-14} fontSize={20}>2</tspan>
      </text>
      <text x={20} y={130} {...font} fontSize={32}>
        x<tspan dy={-12} fontSize={20}>2</tspan> + y<tspan dy={-12} fontSize={20}>2</tspan>
        <tspan dy={24}> = r</tspan>
      </text>
      <text x={20} y={190} {...font}>
        H<tspan dy={6} fontSize={14}>2</tspan>
        <tspan dy={-6}>O and CO</tspan>
        <tspan dy={6} fontSize={14}>2</tspan>
      </text>
    </Cell>
    <Cell i={4}>
      <text x={20} y={50} {...font}>
        A<tspan dx={30} fill="#dc2626">B</tspan>C<tspan dx={-8}>D</tspan>
      </text>
      <text x={150} y={110} {...font} textAnchor="middle">
        left<tspan dx={40} fill="#16a34a">right</tspan>
      </text>
      <text x={150} y={170} {...font} textAnchor="end" letterSpacing={2}>
        <tspan dx={-10}>spaced</tspan> out
      </text>
    </Cell>
    <Cell i={5}>
      <text {...font} fill="#7c3aed">
        <tspan x={30} y={40}>
          top left
        </tspan>
        <tspan x={180} y={100}>
          middle
        </tspan>
        <tspan x={60} y={170} fontStyle="italic">
          below
        </tspan>
      </text>
    </Cell>
    <Cell i={6}>
      <text x={20} y={40} {...font}>
        <tspan x={60}>
          outer <tspan dy={30}>inner</tspan> after
        </tspan>
      </text>
      <text x={20} y={150} {...font}>
        before <tspan x={250}></tspan>after
      </text>
      <text x={20} y={190} {...font}>
        <tspan x={40} dy={-6}>
          <tspan dy={10}>first</tspan>
        </tspan>{" "}
        second
      </text>
    </Cell>
    <Cell i={7}>
      <text x={150} y={50} textAnchor="middle" {...font} fontSize={18}>
        {["Monday", "Tuesday", "Wednesday"].map((d, k) => (
          <tspan key={d} x={150} dy={k === 0 ? 0 : 26}>
            {d}
          </tspan>
        ))}
      </text>
      <text x={150} y={170} textAnchor="middle" {...font} fontSize={18}>
        <tspan>a</tspan> <tspan dx={20}>b</tspan> <tspan textAnchor="end" x={150} dy={24}>end</tspan>
      </text>
    </Cell>
  </AbsoluteFill>
);
