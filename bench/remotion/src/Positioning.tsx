// A compatibility check like Features: where positioned boxes go and in
// what order they are painted (containing blocks, static positions,
// z-index across parents, clipping), one case per tile, to compare ngm's
// render with Chromium's (`bench/compare.py Positioning`).

import type { CSSProperties, ReactNode } from "react";
import { AbsoluteFill, interpolate, useCurrentFrame } from "remotion";

const font = "system-ui, 'Helvetica Neue', Helvetica, Arial, sans-serif";

function Tile({ title, children, style }: { title: string; children: ReactNode; style?: CSSProperties }) {
  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 16, padding: 24, borderRadius: 20, background: "#111827", border: "1px solid #ffffff22", ...style }}>
      <div style={{ fontSize: 18, fontWeight: 600, color: "#94a3b8", textTransform: "uppercase", letterSpacing: 2 }}>{title}</div>
      {children}
    </div>
  );
}

const box = (background: string, style?: CSSProperties): CSSProperties => ({ width: 80, height: 80, borderRadius: 12, background, ...style });

export const Positioning = () => {
  const frame = useCurrentFrame();
  const slide = interpolate(frame, [0, 60], [0, 120], { extrapolateRight: "clamp" });
  return (
    <AbsoluteFill style={{ background: "linear-gradient(135deg, #0f172a, #1e1b4b 60%, #172554)", fontFamily: font, color: "#e2e8f0", padding: 48 }}>
      <div style={{ display: "grid", gridTemplateColumns: "repeat(4, 1fr)", gridAutoRows: "1fr", gap: 32, height: "100%" }}>
        <Tile title="Containing block">
          <div style={{ position: "relative", height: 300, background: "#1e293b", borderRadius: 12 }}>
            <div style={{ margin: 40, padding: 20, height: 100, background: "#334155", borderRadius: 8 }}>
              <div style={box("#38bdf8", { position: "absolute", right: 12, bottom: 12 })} />
              <div style={box("#f472b6", { position: "absolute", left: "10%", top: 12, width: "50%", height: 40 })} />
            </div>
          </div>
        </Tile>
        <Tile title="Static position">
          <div style={{ position: "relative", height: 300, background: "#1e293b", borderRadius: 12 }}>
            <div style={{ padding: "30px 50px" }}>
              <div style={{ height: 60, background: "#334155", borderRadius: 8 }} />
              <div style={box("#a78bfa", { position: "absolute", top: 160 })} />
              <div style={box("#fbbf24", { position: "absolute", left: 160 })} />
            </div>
          </div>
        </Tile>
        <Tile title="Z-index across parents">
          <div style={{ position: "relative", height: 300, background: "#1e293b", borderRadius: 12 }}>
            <AbsoluteFill>
              <div style={box("#22c55e", { position: "absolute", left: 40, top: 60, width: 160, height: 160, zIndex: 2 })} />
              <div style={box("#0ea5e9", { position: "absolute", left: 120, top: 40, width: 160, height: 120 })} />
            </AbsoluteFill>
            <AbsoluteFill>
              <div style={box("#f43f5e", { position: "absolute", left: 100 + slide / 2, top: 100, width: 160, height: 160, zIndex: 1 })} />
            </AbsoluteFill>
          </div>
        </Tile>
        <Tile title="Negative z-index">
          <div style={{ display: "flex", gap: 20, height: 300, alignItems: "center", justifyContent: "center" }}>
            <div style={{ position: "relative", zIndex: 0, width: 160, height: 160, background: "#334155", borderRadius: 12, padding: 20, fontSize: 28, fontWeight: 800 }}>
              Above
              <div style={box("#f59e0b", { position: "absolute", left: -20, top: 60, width: 200, zIndex: -1 })} />
            </div>
            <div style={{ position: "relative", width: 160, height: 160, background: "#334155", borderRadius: 12, padding: 20, fontSize: 28, fontWeight: 800 }}>
              Under
              <div style={box("#f59e0b", { position: "absolute", left: -20, top: 60, width: 200, zIndex: -1 })} />
            </div>
          </div>
        </Tile>
        <Tile title="Clipping">
          <div style={{ display: "flex", gap: 24, height: 300, alignItems: "center", justifyContent: "center" }}>
            <div style={{ position: "relative", width: 150, height: 150, background: "#1e293b", borderRadius: 12 }}>
              <div style={{ overflow: "hidden", width: 100, height: 100, background: "#334155", borderRadius: 12 }}>
                <div style={box("#22d3ee", { position: "absolute", left: 60, top: 60, width: 110, height: 110 })} />
              </div>
            </div>
            <div style={{ position: "relative", overflow: "hidden", width: 150, height: 150, background: "#1e293b", borderRadius: 12 }}>
              <div style={box("#22d3ee", { position: "absolute", left: 60, top: 60, width: 110, height: 110 })} />
            </div>
          </div>
        </Tile>
        <Tile title="Fixed">
          <div style={{ position: "relative", height: 300, background: "#1e293b", borderRadius: 12 }}>
            <div style={{ transform: `translateX(${slide / 4}px)`, margin: 30, height: 160, background: "#334155", borderRadius: 8 }}>
              <div style={box("#34d399", { position: "fixed", right: 10, top: 10 })} />
            </div>
            <div style={{ position: "fixed", right: 20, bottom: 20, padding: "10px 20px", borderRadius: 999, background: "#e11d48", fontSize: 24, fontWeight: 700 }}>LIVE</div>
          </div>
        </Tile>
        <Tile title="Out of a line">
          <p style={{ position: "relative", margin: 0, height: 300, fontSize: 30, lineHeight: 1.4 }}>
            Words before
            <span style={{ position: "absolute", right: 0, bottom: 0, padding: 12, background: "#7c3aed", borderRadius: 8 }}>badge</span> and words after, on the line.
          </p>
        </Tile>
        <Tile title="Flex z-index">
          <div style={{ display: "flex", height: 300, alignItems: "center", justifyContent: "center" }}>
            {["#f43f5e", "#f59e0b", "#22c55e", "#3b82f6"].map((c, i) => (
              <div key={c} style={box(c, { width: 110, height: 110, marginLeft: i ? -40 : 0, zIndex: i === 1 ? 3 : 0, border: "4px solid #0f172a" })} />
            ))}
          </div>
        </Tile>
      </div>
    </AbsoluteFill>
  );
};
