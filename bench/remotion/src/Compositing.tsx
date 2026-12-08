// A compatibility check like Features: how elements are put onto what is
// under them (blend modes, isolation, masks), one case per tile, to compare
// ngm's render with Chromium's (`bench/compare.py Compositing`).

import type { CSSProperties, ReactNode } from "react";
import { AbsoluteFill, Img, interpolate, staticFile, useCurrentFrame } from "remotion";

const font = "system-ui, 'Helvetica Neue', Helvetica, Arial, sans-serif";

function Tile({ title, children, style }: { title: string; children: ReactNode; style?: CSSProperties }) {
  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 16, padding: 24, borderRadius: 20, background: "#111827", border: "1px solid #ffffff22", ...style }}>
      <div style={{ fontSize: 18, fontWeight: 600, color: "#94a3b8", textTransform: "uppercase", letterSpacing: 2 }}>{title}</div>
      {children}
    </div>
  );
}

const disc = (color: string, x: number, y: number, mode: CSSProperties["mixBlendMode"]): CSSProperties => ({
  position: "absolute",
  left: x,
  top: y,
  width: 110,
  height: 110,
  borderRadius: "50%",
  background: color,
  mixBlendMode: mode,
});

export const Compositing = () => {
  const frame = useCurrentFrame();
  const sweep = interpolate(frame, [0, 60], [0, 100], { extrapolateRight: "clamp" });
  return (
    <AbsoluteFill style={{ background: "linear-gradient(135deg, #0f172a, #1e1b4b 60%, #172554)", fontFamily: font, color: "#e2e8f0", padding: 48 }}>
      <div style={{ display: "grid", gridTemplateColumns: "repeat(4, 1fr)", gridAutoRows: "1fr", gap: 32, height: "100%" }}>
        <Tile title="Screen">
          <div style={{ position: "relative", height: 200, background: "#000", borderRadius: 12 }}>
            <div style={disc("#ff0000", 60, 20, "screen")} />
            <div style={disc("#00ff00", 120, 20, "screen")} />
            <div style={disc("#0000ff", 90, 75, "screen")} />
          </div>
        </Tile>
        <Tile title="Multiply">
          <div style={{ position: "relative", height: 200, background: "#fff", borderRadius: 12 }}>
            <div style={disc("#00ffff", 60, 20, "multiply")} />
            <div style={disc("#ff00ff", 120, 20, "multiply")} />
            <div style={disc("#ffff00", 90, 75, "multiply")} />
          </div>
        </Tile>
        <Tile title="Difference">
          <div style={{ position: "relative", height: 200, borderRadius: 12, overflow: "hidden", background: `linear-gradient(90deg, #f8fafc ${sweep}%, #0f172a ${sweep}%)` }}>
            <div style={{ position: "absolute", inset: 0, display: "flex", alignItems: "center", justifyContent: "center", fontSize: 72, fontWeight: 900, color: "#fff", mixBlendMode: "difference" }}>
              BLEND
            </div>
          </div>
        </Tile>
        <Tile title="On a picture">
          <div style={{ position: "relative", height: 200, borderRadius: 12, overflow: "hidden" }}>
            <Img src={staticFile("photo.jpg")} style={{ width: "100%", height: "100%", objectFit: "cover" }} />
            <div style={{ position: "absolute", inset: 0, background: "linear-gradient(90deg, #f43f5e, #6366f1)", mixBlendMode: "overlay" }} />
            <div style={{ position: "absolute", left: 0, right: 0, bottom: 0, height: 60, background: "#22d3ee", mixBlendMode: "color" }} />
          </div>
        </Tile>
        <Tile title="Isolation">
          <div style={{ display: "flex", gap: 20, height: 200, alignItems: "center", justifyContent: "center", background: "#facc15", borderRadius: 12 }}>
            <div style={{ position: "relative", width: 140, height: 140 }}>
              <div style={disc("#2563eb", 0, 0, "multiply")} />
              <div style={disc("#dc2626", 30, 30, "multiply")} />
            </div>
            <div style={{ position: "relative", width: 140, height: 140, isolation: "isolate" }}>
              <div style={disc("#2563eb", 0, 0, "multiply")} />
              <div style={disc("#dc2626", 30, 30, "multiply")} />
            </div>
          </div>
        </Tile>
        <Tile title="Fade mask">
          <Img
            src={staticFile("photo.jpg")}
            style={{ width: "100%", height: 200, objectFit: "cover", borderRadius: 12, maskImage: "linear-gradient(to bottom, black 30%, transparent)" }}
          />
        </Tile>
        <Tile title="Spotlight">
          <div style={{ height: 200, borderRadius: 12, background: "#0b1023", display: "flex", alignItems: "center", justifyContent: "center" }}>
            <div
              style={{
                fontSize: 64,
                fontWeight: 900,
                color: "#fbbf24",
                textShadow: "0 0 20px #f59e0b",
                WebkitMaskImage: `radial-gradient(circle at ${sweep}% 50%, black 60px, transparent 120px)`,
              }}
            >
              SPOTLIGHT
            </div>
          </div>
        </Tile>
        <Tile title="Mask layers">
          <div style={{ display: "flex", gap: 16, height: 200, alignItems: "center", justifyContent: "center" }}>
            <div
              style={{
                width: 130,
                height: 130,
                background: "linear-gradient(135deg, #22d3ee, #a855f7)",
                maskImage: "linear-gradient(to right, transparent, black 40%), linear-gradient(to bottom, black 60%, transparent)",
                maskComposite: "intersect",
              }}
            />
            <div
              style={{
                width: 130,
                height: 130,
                background: "#f472b6",
                mask: "radial-gradient(circle, black 45%, transparent 47%) 0 0 / 26px 26px",
              }}
            />
            <div
              style={{
                width: 130,
                height: 130,
                background: "#34d399",
                filter: "drop-shadow(0 0 12px #34d399)",
                maskImage: "linear-gradient(white, black)",
                maskMode: "luminance",
              }}
            />
          </div>
        </Tile>
        <Tile title="Conic">
          <div style={{ display: "flex", gap: 20, height: 200, alignItems: "center", justifyContent: "center" }}>
            <div style={{ width: 150, height: 150, borderRadius: "50%", background: "conic-gradient(from 90deg, #f43f5e, #f59e0b, #84cc16, #06b6d4, #8b5cf6, #f43f5e)" }} />
            <div
              style={{
                width: 150,
                height: 150,
                borderRadius: "50%",
                background: `conic-gradient(#22d3ee ${sweep}%, #1e293b ${sweep}% 100%)`,
                display: "flex",
                alignItems: "center",
                justifyContent: "center",
              }}
            >
              <div style={{ width: 110, height: 110, borderRadius: "50%", background: "#111827" }} />
            </div>
          </div>
        </Tile>
        <Tile title="Repeating">
          <div style={{ display: "flex", gap: 16, height: 200 }}>
            <div style={{ flex: 1, borderRadius: 12, background: "repeating-linear-gradient(45deg, #fbbf24 0 12px, #1f2937 12px 24px)" }} />
            <div style={{ flex: 1, borderRadius: 12, background: "repeating-radial-gradient(circle at 30% 40%, #a78bfa 0 8px, #312e81 8px 16px)" }} />
            <div style={{ flex: 1, borderRadius: 12, background: "repeating-conic-gradient(#f8fafc 0 25%, #0f172a 0 50%) 0 0 / 32px 32px" }} />
          </div>
        </Tile>
        <Tile title="Tiled">
          <div
            style={{
              height: 200,
              borderRadius: 12,
              backgroundColor: "#0b1023",
              backgroundImage: "radial-gradient(#38bdf8 1.5px, transparent 2px), linear-gradient(#ffffff14 1px, transparent 1px), linear-gradient(90deg, #ffffff14 1px, transparent 1px)",
              backgroundSize: "20px 20px, 40px 40px, 40px 40px",
              backgroundPosition: "10px 10px, 0 0, 0 0",
            }}
          />
        </Tile>
        <Tile title="Hints">
          <div style={{ display: "flex", flexDirection: "column", gap: 12, height: 200, color: "#f472b6" }}>
            <div style={{ flex: 1, borderRadius: 10, background: "linear-gradient(90deg, #0ea5e9, 20%, #f43f5e)" }} />
            <div style={{ flex: 1, borderRadius: 10, background: "linear-gradient(90deg, currentcolor, 80%, #1e293b)" }} />
            <div style={{ flex: 1, borderRadius: 10, border: "6px solid #ffffff30", background: "linear-gradient(#22c55e, #14532d)" }} />
          </div>
        </Tile>
      </div>
    </AbsoluteFill>
  );
};
