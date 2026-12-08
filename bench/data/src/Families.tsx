import { AbsoluteFill } from "remotion";

// Line boxes of line-height: normal, one family each: Chromium on macOS
// gives Times, Helvetica and Courier (and the generic families that are
// them) a taller ascent than the font says.
const families = ["Times", "Helvetica", "Courier", "serif", "sans-serif", "monospace", "Times New Roman", "Courier New", "Arial", "Georgia"];

export const Families = () => (
  <AbsoluteFill style={{ background: "white", padding: 30, display: "grid", gridTemplateColumns: "1fr 1fr", gap: 16, alignContent: "start" }}>
    {families.map((f, i) => (
      <div key={f} style={{ fontFamily: f, fontSize: 18 + i * 3, background: "#dfe8ff", color: "#111", alignSelf: "start" }}>
        {f} <b>Bold</b> <i>Italic</i> gyp
      </div>
    ))}
  </AbsoluteFill>
);
