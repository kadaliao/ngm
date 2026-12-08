// A compatibility check like Features: text as videos use it (words that
// move on their own, counters, outlined titles, cut-off lines), one case
// per tile, to compare ngm's render with Chromium's
// (`bench/compare.py Typography`).

import type { CSSProperties, ReactNode } from "react";
import { AbsoluteFill, interpolate, spring, useCurrentFrame, useVideoConfig } from "remotion";

const font = "system-ui, 'Helvetica Neue', Helvetica, Arial, sans-serif";

function Tile({ title, children, style }: { title: string; children: ReactNode; style?: CSSProperties }) {
  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 16, padding: 24, borderRadius: 20, background: "#111827", border: "1px solid #ffffff22", minWidth: 0, ...style }}>
      <div style={{ fontSize: 18, fontWeight: 600, color: "#94a3b8", textTransform: "uppercase", letterSpacing: 2 }}>{title}</div>
      {children}
    </div>
  );
}

const sentence = "Every word arrives on its own beat, then settles into the line";

export const Typography = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const count = Math.round(interpolate(frame, [0, 60], [1000, 1871], { extrapolateRight: "clamp" }));
  return (
    <AbsoluteFill style={{ background: "linear-gradient(135deg, #0f172a, #1e1b4b 60%, #172554)", fontFamily: font, color: "#e2e8f0", padding: 48 }}>
      <div style={{ display: "grid", gridTemplateColumns: "repeat(4, 1fr)", gridAutoRows: "1fr", gap: 32, height: "100%" }}>
        <Tile title="Words">
          <div style={{ fontSize: 34, fontWeight: 700, lineHeight: 1.3 }}>
            {sentence.split(" ").map((w, i) => {
              const p = spring({ frame: frame - i * 3, fps, config: { damping: 200 } });
              return (
                <span key={i} style={{ display: "inline-block", marginRight: 10, opacity: p, transform: `translateY(${(1 - p) * 30}px)` }}>
                  {w}
                </span>
              );
            })}
          </div>
        </Tile>
        <Tile title="Counter">
          <div style={{ fontSize: 96, fontWeight: 800, fontVariantNumeric: "tabular-nums", letterSpacing: -2 }}>${count.toLocaleString("en-US")}</div>
          <div style={{ fontSize: 40, fontWeight: 500, fontFeatureSettings: '"tnum" 1, "zero" 1' }}>0110 / 1010</div>
          <div style={{ fontSize: 40, fontWeight: 500 }}>0110 / 1010</div>
        </Tile>
        <Tile title="Outlined">
          <div style={{ fontSize: 110, fontWeight: 900, lineHeight: 1, color: "transparent", WebkitTextStroke: "3px #f472b6" }}>OUT</div>
          <div style={{ fontSize: 110, fontWeight: 900, lineHeight: 1, color: "#fde047", WebkitTextStrokeWidth: 6, WebkitTextStrokeColor: "#7c3aed", paintOrder: "stroke fill" }}>LINE</div>
        </Tile>
        <Tile title="Cut off">
          <div style={{ fontSize: 30, whiteSpace: "nowrap", overflow: "hidden", textOverflow: "ellipsis", background: "#1e293b", padding: "8px 12px", borderRadius: 8 }}>
            A title much too long to fit on its single line
          </div>
          <div
            style={{
              fontSize: 26,
              lineHeight: 1.35,
              display: "-webkit-box",
              WebkitBoxOrient: "vertical",
              WebkitLineClamp: 3,
              overflow: "hidden",
            }}
          >
            A description that goes on and on, far longer than the three lines it is given here, so the rest is cut and marked with an ellipsis at the end.
          </div>
        </Tile>
        <Tile title="Decorations">
          <div style={{ fontSize: 34, lineHeight: 1.6 }}>
            <span style={{ textDecoration: "underline wavy #f43f5e" }}>wavy</span>{" "}
            <span style={{ textDecorationLine: "underline", textDecorationStyle: "double", textDecorationColor: "#22d3ee" }}>double</span>{" "}
            <span style={{ textDecoration: "line-through", textDecorationThickness: 4, textDecorationColor: "#facc15" }}>struck</span>{" "}
            <span style={{ textDecoration: "underline", textUnderlineOffset: 8, textDecorationThickness: 3 }}>offset</span>{" "}
            <span style={{ textDecoration: "underline dotted" }}>dotted</span>{" "}
            <span style={{ textDecoration: "underline dashed #a78bfa" }}>dashed</span>{" "}
            <span style={{ textDecoration: "overline" }}>over</span>
          </div>
        </Tile>
        <Tile title="Long words">
          <div style={{ fontSize: 26, overflowWrap: "anywhere", background: "#1e293b", padding: 12, borderRadius: 8 }}>
            See https://example.com/a/very/long/path/that/never/stops/anywhere
          </div>
          <div style={{ fontSize: 26, wordBreak: "break-all", background: "#1e293b", padding: 12, borderRadius: 8 }}>
            Pneumonoultramicroscopicsilicovolcanoconiosis is long
          </div>
        </Tile>
        <Tile title="Outline">
          <div style={{ display: "flex", gap: 32, padding: 20, alignItems: "center" }}>
            <div style={{ width: 120, height: 120, borderRadius: 24, background: "#334155", outline: "4px solid #22d3ee", outlineOffset: 6 }} />
            <div style={{ width: 120, height: 120, background: "#334155", outline: "3px dashed #f59e0b" }} />
          </div>
        </Tile>
        <Tile title="Inline boxes">
          <div style={{ fontSize: 30, lineHeight: 1.5 }}>
            Status{" "}
            <span style={{ display: "inline-block", padding: "2px 14px", borderRadius: 999, background: "#16a34a", fontSize: 22, fontWeight: 700 }}>LIVE</span>{" "}
            since{" "}
            <span style={{ display: "inline-block", width: 24, height: 24, borderRadius: 12, background: "#f43f5e", verticalAlign: "middle" }} />{" "}
            nine, then{" "}
            <span style={{ display: "inline-flex", alignItems: "center", gap: 6, padding: "0 10px", border: "2px solid #64748b", borderRadius: 8 }}>
              <span style={{ width: 12, height: 12, background: "#facc15" }} />
              two
            </span>{" "}
            more.
          </div>
        </Tile>
      </div>
    </AbsoluteFill>
  );
};
