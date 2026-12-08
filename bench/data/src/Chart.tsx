import { useEffect, useState } from "react";
import { AbsoluteFill, continueRender, delayRender, interpolate, spring, staticFile, useCurrentFrame, useVideoConfig } from "remotion";

export type ChartProps = { title: string; bars: { label: string; value: number; color: string }[] };

// Data from an effect, the frame held back until it's there.
const useNote = () => {
  const [note, setNote] = useState<string | null>(null);
  const [handle] = useState(() => delayRender("notes.txt"));
  useEffect(() => {
    fetch(staticFile("notes.txt"))
      .then((r) => r.text())
      .then((t) => new Promise<string>((done) => setTimeout(() => done(t.trim()), 200)))
      .then((t) => {
        setNote(t);
        continueRender(handle);
      });
  }, [handle]);
  return note;
};

export const Chart = ({ title, bars }: ChartProps) => {
  const frame = useCurrentFrame();
  const { fps, height } = useVideoConfig();
  const note = useNote();
  const max = Math.max(1, ...bars.map((b) => b.value));
  const bytes = new TextEncoder().encode(title).length;
  return (
    <AbsoluteFill style={{ background: "#0f1218", color: "white", fontFamily: "Helvetica, Arial, sans-serif", padding: height * 0.08 }}>
      <div style={{ fontSize: height * 0.07, fontWeight: 700 }}>{title}</div>
      <div style={{ fontSize: height * 0.03, opacity: 0.6, marginTop: 8 }}>
        {bars.length} quarters · {bytes} bytes of title · {btoa("ngm")}
      </div>
      <div style={{ flex: 1, display: "flex", alignItems: "flex-end", gap: height * 0.04, marginTop: height * 0.05 }}>
        {bars.map((b, i) => {
          const grow = spring({ frame: frame - i * 6, fps, config: { damping: 14 } });
          return (
            <div key={b.label} style={{ flex: 1, display: "flex", flexDirection: "column", alignItems: "center", gap: 10, height: "100%", justifyContent: "flex-end" }}>
              <div style={{ fontSize: height * 0.035, fontWeight: 600, opacity: interpolate(grow, [0.6, 1], [0, 1], { extrapolateLeft: "clamp" }) }}>{b.value}</div>
              <div style={{ width: "100%", height: `${(b.value / max) * 80 * grow}%`, background: b.color, borderRadius: 10 }} />
              <div style={{ fontSize: height * 0.035, opacity: 0.8 }}>{b.label}</div>
            </div>
          );
        })}
      </div>
      <div style={{ fontSize: height * 0.035, marginTop: height * 0.04, color: "#f2a33a" }}>{note}</div>
    </AbsoluteFill>
  );
};
