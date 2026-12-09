import React from "react";
import { AbsoluteFill } from "remotion";

// What videos written by an AI lean on, each measured against Chromium:
// lines drawn on with pathLength and dashes, vignettes and glows from
// radial gradients with two radii, shadows blurred far (alone in their
// layer, so drawn smaller), numbers as JavaScript writes them (1.2e-16),
// an <svg> that glows through its own style, a spaced title of letters
// each in its own box, a terminal's line of spans with white space kept
// and a cursor 1ch wide.

const tile: React.CSSProperties = { position: "absolute", width: 600, height: 330 };
const card: React.CSSProperties = { position: "absolute", width: 380, height: 250, background: "#f4efe6", borderRadius: 24 };
const word: React.CSSProperties = { position: "absolute", fontFamily: "Arial", fontWeight: 800, fontSize: 110, color: "#222" };

export const Motifs: React.FC = () => (
  <AbsoluteFill style={{ background: "#fff" }}>
    <svg width={1280} height={720} viewBox="0 0 1920 1080" fill="none" stroke="#123" strokeWidth={8} style={{ position: "absolute", left: 0, top: 0 }}>
      <circle cx={160} cy={160} r={110} pathLength={120} strokeDasharray="0.1 0.9" strokeLinecap="round" strokeWidth={4} />
      <circle cx={460} cy={160} r={110} pathLength={1} strokeDasharray="0.2 0.05" strokeDashoffset={-0.12} />
      <circle cx={760} cy={160} r={110} pathLength={1} strokeDasharray={1} strokeDashoffset={0.35} />
      <path d="M 920 260 C 1000 20, 1160 20, 1240 260 S 1480 500, 1560 60" pathLength={1} strokeDasharray={1} strokeDashoffset={0.4} />
      <path d="M 1620 60 L 1880 60 L 1880 260 Z M 1640 120 L 1640 260 L 1800 260" pathLength={100} strokeDasharray="10 5" />
      <line x1={60} y1={360} x2={860} y2={360} pathLength={10} strokeDasharray="1 1" />
      <line x1={60} y1={420} x2={860} y2={420} pathLength={1} strokeDasharray="0.5" strokeDashoffset={0.25} strokeLinecap="round" />
      <rect x={60} y={480} width={400} height={200} rx={30} pathLength={100} strokeDasharray="5 5" />
      <rect x={520} y={480} width={400} height={200} pathLength={1} strokeDasharray="0.6 0.4" strokeDashoffset={0.1} />
      <ellipse cx={1180} cy={580} rx={200} ry={100} pathLength={60} strokeDasharray="1 2" />
      <polyline points="1460,480 1560,680 1660,480 1760,680 1860,480" pathLength={1} strokeDasharray={1} strokeDashoffset={0.3} />
      <polygon points="160,760 300,1020 20,1020" pathLength={3} strokeDasharray="0.5 0.5" />
      <circle cx={520} cy={900} r={110} pathLength={0} strokeDasharray="10 10" />
      <circle cx={820} cy={900} r={110} pathLength={-5} strokeDasharray="10 10" />
      <rect x={1000} y={790} width={300} height={220} rx={80} ry={30} strokeDasharray="30 12" />
      <circle cx={1480} cy={900} r={110} pathLength={1} strokeDasharray="0.25 0.75" strokeDashoffset={-0.3} strokeWidth={5} />
      {/* A chart's numbers: figures of one width, in SVG text too. */}
      <text x={920} y={370} stroke="none" fill="#123" fontSize={56} fontWeight={600} style={{ fontFamily: "system-ui", fontVariantNumeric: "tabular-nums" }}>
        1,117,240.11
      </text>
      <text x={920} y={440} stroke="none" fill="#123" fontSize={56} fontWeight={600} style={{ fontFamily: "system-ui" }}>
        1,117,240.11
      </text>
      {/* Math.sin(Math.PI) * r, as JavaScript writes it. */}
      <g transform={`translate(${Math.sin(Math.PI) * 136} 0) rotate(${Math.sin(Math.PI)} 9.429780353434621e-16 -16.52)`}>
        <path d="M 1640 800 h 240 v 200 h -240" pathLength={1} strokeDasharray="0.7 0.3" />
      </g>
    </svg>

    <div style={{ ...tile, left: 1300, top: 20, background: "radial-gradient(ellipse 70% 75% at 50% 46%, #141c48 0%, #0a0e2a 42%, #04050f 100%)" }} />
    <div style={{ ...tile, left: 1300, top: 370, background: "#fff", outline: "1px solid #ccc" }}>
      <div style={{ position: "absolute", inset: 0, background: "radial-gradient(ellipse 75% 75% at 50% 48%, rgba(0, 0, 0, 0) 55%, rgba(0, 0, 0, 0.55) 100%)" }} />
      {/* A title a letter at a time, each in a box of its own to move:
          letter spacing is between characters, not after a box, nor
          after an inline element's padding. */}
      <div style={{ position: "absolute", left: 90, top: 70, fontFamily: "Arial", fontSize: 72, fontWeight: 700, letterSpacing: 14, whiteSpace: "nowrap", color: "#123" }}>
        {"Letters".split("").map((c, i) => (
          <span key={i} style={{ display: "inline-block", transform: `translateY(${(i % 3) * 4}px) rotate(${i * 2 - 6}deg)` }}>
            {c}
          </span>
        ))}
      </div>
      <div style={{ position: "absolute", left: 90, top: 190, fontFamily: "Arial", fontSize: 30, color: "#123" }}>
        a
        <span style={{ letterSpacing: 12, textTransform: "uppercase", padding: "4px 18px", margin: "0 10px", borderRadius: 99, background: "#dbe4ff" }}>tag</span>
        in a line
      </div>
      {/* A terminal's line: spans in a flex row, white space kept, one of
          them only a space. A <br> at the end starts no line; between
          text straight in a flex box it breaks it. */}
      <div style={{ position: "absolute", left: 90, top: 250, display: "flex", alignItems: "center", whiteSpace: "pre", fontFamily: "Menlo", fontSize: 24, color: "#123", background: "#e2e8f0" }}>
        <span style={{ color: "#15803d", fontWeight: 700 }}>dev</span>
        <span> </span>
        <span style={{ color: "#1d4ed8" }}>~/app</span>
        <span> % </span>
        <span>ls</span>
        <span style={{ width: "1ch", height: 26, flexShrink: 0, marginLeft: "0.5ex", background: "#123" }} />
      </div>
      <div style={{ position: "absolute", left: 330, top: 236, fontFamily: "Arial", fontSize: 24, color: "#123", background: "#fde68a" }}>
        one
        <br />
      </div>
      <div style={{ position: "absolute", left: 400, top: 236, display: "flex", fontFamily: "Arial", fontSize: 24, color: "#123", background: "#bbf7d0" }}>
        two
        <br />
        lines
      </div>
    </div>
    <div
      style={{
        ...tile,
        left: 1300,
        top: 720,
        background: [
          "radial-gradient(200px 30% at 30% 40%, rgba(255, 190, 90, 0.9) 0%, rgba(0, 0, 0, 0) 100%)",
          "radial-gradient(ellipse 45% 40% at 50% 44%, rgba(96, 72, 210, 0.6) 0%, rgba(0, 0, 0, 0) 70%)",
          "#0a0e2a",
        ].join(", "),
      }}
    />

    {/* A glowing mark: the <svg>'s own opacity, transform and filters are its
        box's (once), and with overflow visible it isn't cut to its box. */}
    <svg
      width={160}
      height={160}
      style={{
        position: "absolute",
        left: 1690,
        top: 800,
        overflow: "visible",
        opacity: 0.9,
        transform: "rotate(12deg)",
        filter: "drop-shadow(0 0 5px rgba(160, 215, 255, 0.85)) drop-shadow(0 0 18px rgba(130, 140, 255, 0.6)) drop-shadow(0 0 44px rgba(120, 90, 255, 0.45))",
      }}
    >
      <path d="M-10 150 V10 L110 150 V10" fill="none" stroke="#dfe6ff" strokeWidth={13} />
      <circle cx={150} cy={80} r={46} fill="none" stroke="#dfe6ff" strokeWidth={13} />
    </svg>

    <div style={{ ...card, left: 30, top: 780, boxShadow: "inset 0 0 60px rgba(0,0,0,0.6)" }} />
    <div style={{ ...card, left: 440, top: 780, boxShadow: "inset 30px 40px 120px rgba(200,0,0,0.7)" }} />
    <div style={{ ...word, left: 850, top: 760, textShadow: "20px 30px 60px rgba(220,0,0,0.9)" }}>Shade</div>
    <div style={{ ...word, left: 850, top: 910, textShadow: "0 0 120px rgba(0,0,220,1)" }}>Glow</div>
    {/* A shadow whose layer reaches out of the frame, over the others' cells. */}
    <AbsoluteFill style={{ boxShadow: "inset 0 0 220px rgba(120, 90, 50, 0.5)" }} />
  </AbsoluteFill>
);
