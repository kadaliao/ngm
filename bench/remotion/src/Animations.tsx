// CSS animations, on ngm's clock: the seconds since the sequence started.
// Chromium's runs from page load, so each is paused at a moment given by
// a negative delay that follows the frame; a paused animation's time is
// its delay's in ngm too.

import React from "react";
import { AbsoluteFill, useCurrentFrame, useVideoConfig } from "remotion";

const css = `
@keyframes a-spin { to { transform: rotate(360deg) } }
@keyframes a-pulse { 50% { opacity: .5 } }
@keyframes a-ping { 75%, 100% { transform: scale(2); opacity: 0 } }
@keyframes a-bounce {
  0%, 100% { transform: translateY(-25%); animation-timing-function: cubic-bezier(0.8, 0, 1, 1) }
  50% { transform: none; animation-timing-function: cubic-bezier(0, 0, 0.2, 1) }
}
@keyframes a-colors { from { background-color: #ef4444 } to { background-color: #3b82f6 } }
@keyframes a-oklch { from { background-color: oklch(0.7 0.2 30) } to { background-color: oklch(0.6 0.2 250) } }
@keyframes a-grow { from { width: 20px } to { width: 150px } }
@keyframes a-morph { from { transform: rotate(45deg) } to { transform: scale(1.5) translateX(20px) } }
@keyframes a-glow { to { box-shadow: 0 0 30px 10px #f0f } }
@keyframes a-blur { from { filter: blur(0) } to { filter: blur(8px) } }
@keyframes a-bright { to { filter: brightness(1.5) saturate(2) } }
@keyframes a-step { from { transform: translateX(0) } to { transform: translateX(120px) } }
@keyframes a-wipe { from { clip-path: inset(0 100% 0 0) } to { clip-path: inset(0 0 0 0) } }
@keyframes a-draw { from { stroke-dashoffset: 300 } to { stroke-dashoffset: 0 } }
@keyframes a-type { from { letter-spacing: 0px; font-size: 30px } to { letter-spacing: 12px; font-size: 60px } }
@keyframes a-round { to { border-radius: 50% } }
@keyframes a-move { to { translate: 40px 20px; rotate: 30deg } }
@keyframes a-slide { from { transform: translateX(-100%) } to { transform: translateX(0) } }
@keyframes a-rise { from { opacity: 0; transform: translateY(40px) } to { opacity: 1; transform: translateY(0) } }
@keyframes a-var { from { background-color: var(--from) } to { background-color: var(--to) } }
@keyframes a-dot { from { transform: scale(0.2) } to { transform: scale(1) } }
.a-pseudo::before { content: ""; position: absolute; inset: 30px; border-radius: 50%; background: #f59e0b; animation: a-dot 1s ease-in-out var(--d) infinite alternate paused }
`;

const cases: string[] = [
  "a-spin 1s linear infinite",
  "a-pulse 2s cubic-bezier(0.4, 0, 0.6, 1) infinite",
  "a-ping 1s cubic-bezier(0, 0, 0.2, 1) infinite",
  "a-bounce 1s infinite",
  "a-colors 2s linear infinite alternate",
  "a-oklch 2s linear infinite",
  "a-grow 1.5s ease-in-out infinite alternate",
  "a-morph 2s linear infinite",
  "a-glow 1s linear infinite alternate",
  "a-blur 2s linear infinite",
  "a-bright 2s linear infinite",
  "a-step 1s steps(4) infinite",
  "a-step 1s linear 3 alternate-reverse both",
  "a-wipe 1.5s linear infinite",
  "draw",
  "a-type 2s linear infinite alternate",
  "a-round 1s linear infinite alternate",
  "a-move 1s linear infinite",
  "a-slide 1s ease-out infinite",
  "a-rise 1s ease-out both, a-colors 3s linear infinite",
  "a-slide 1s linear(0, 0.25 75%, 1) infinite",
  "a-var 1s linear infinite",
  "pseudo",
  "a-colors 1s linear 10s backwards",
];

export const Animations: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  return (
    <AbsoluteFill style={{ background: "#0f172a" }}>
      <style>{css}</style>
      {cases.map((animation, i) => {
        const x = (i % 6) * 205 + 40;
        const y = Math.floor(i / 6) * 170 + 35;
        // Each case a different moment, all moving with the frame.
        const delay = `${-(0.13 * i + 0.21 + frame / fps).toFixed(4)}s`;
        const box: React.CSSProperties = { position: "absolute", left: x, top: y, width: 100, height: 100, background: "#22c55e", animation, animationPlayState: "paused", animationDelay: animation.includes(",") ? `${delay}, ${delay}` : animation.includes("10s") ? undefined : delay };
        if (animation === "draw")
          return (
            <svg key={i} style={{ position: "absolute", left: x, top: y }} width={100} height={100}>
              <circle cx={50} cy={50} r={40} fill="none" stroke="#38bdf8" strokeWidth={10} strokeDasharray={260} style={{ animation: `a-draw 1s linear ${delay} infinite paused` }} />
            </svg>
          );
        if (animation === "pseudo") return <div key={i} className="a-pseudo" style={{ ...box, animation: undefined, background: "#334155", ["--d" as string]: delay }} />;
        if (animation.startsWith("a-type"))
          return <div key={i} style={{ ...box, background: undefined, width: undefined, height: undefined, left: x - 20, color: "white", fontFamily: "Helvetica", fontWeight: 700 }}>Abc</div>;
        if (animation.startsWith("a-var")) return <div key={i} style={{ ...box, ["--from" as string]: "#a855f7", ["--to" as string]: "#facc15" }} />;
        return <div key={i} style={box} />;
      })}
    </AbsoluteFill>
  );
};
