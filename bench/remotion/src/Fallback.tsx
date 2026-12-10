// A compatibility check like Features: the fonts Chromium on macOS uses for
// what a family list lacks (CoreText's, from the list's first font: Songti
// under a serif, PingFang under a sans-serif, PingFang UI under system-ui;
// Times New Roman for a family that isn't there; -apple-system is no
// family to Remotion's Chromium, BlinkMacSystemFont is), and bold and italic made
// up where a font has none (Chalkduster, Chinese, a web font, emoji),
// unless `font-synthesis` says not to; underlines that don't skip ink
// around Chinese (`bench/compare.py Fallback`).

import type { CSSProperties } from "react";
import { AbsoluteFill, staticFile } from "remotion";

const label: CSSProperties = { fontSize: 13, color: "#64748b", fontFamily: "Arial", whiteSpace: "nowrap", width: 150, flexShrink: 0 };

const Row = ({ title, style, text }: { title: string; style: CSSProperties; text: string }) => (
  <div style={{ display: "flex", alignItems: "baseline", gap: 12 }}>
    <div style={label}>{title}</div>
    <div style={{ fontSize: 34, lineHeight: "46px", whiteSpace: "nowrap", ...style }}>{text}</div>
  </div>
);

const zh = "春眠不觉晓，处处闻啼鸟";

export const Fallback = () => (
  <AbsoluteFill style={{ background: "#f8fafc", color: "#0f172a", padding: 40, display: "flex", flexDirection: "row", gap: 40 }}>
    <style>{`@font-face { font-family: "Bangers Web"; src: url("${staticFile("bangers.woff2")}"); }`}</style>
    <div style={{ display: "flex", flexDirection: "column", gap: 4 }}>
      <Row title="serif" style={{ fontFamily: "serif" }} text={`Spring ${zh}`} />
      <Row title="Georgia 700" style={{ fontFamily: "Georgia", fontWeight: 700 }} text={`Spring ${zh}`} />
      <Row title="sans-serif 300" style={{ fontFamily: "sans-serif", fontWeight: 300 }} text={`Spring ${zh}`} />
      <Row title="Helvetica 700" style={{ fontFamily: "Helvetica", fontWeight: 700 }} text={`Spring ${zh}`} />
      <Row title="system-ui" style={{ fontFamily: "system-ui" }} text={`Spring ${zh}`} />
      <Row title="-apple-system 600" style={{ fontFamily: "-apple-system, BlinkMacSystemFont, sans-serif", fontWeight: 600 }} text={`Spring ${zh}`} />
      <Row title="Menlo" style={{ fontFamily: "Menlo" }} text={`Spring ${zh}`} />
      <Row title="not installed" style={{ fontFamily: "Not Installed Sans" }} text={`Spring ${zh}`} />
      <Row title="kana" style={{ fontFamily: "Arial" }} text="こんにちは、カタカナ" />
      <Row title="system-ui kana" style={{ fontFamily: "system-ui" }} text="こんにちは、カタカナ" />
      <Row title="Arial italic" style={{ fontFamily: "Arial", fontStyle: "italic" }} text={`Italic ${zh}`} />
      <Row title="underlined" style={{ fontFamily: "Arial", textDecoration: "underline", textDecorationColor: "#dc2626" }} text={`gypsy jumps ${zh}`} />
      <Row title="-apple-system, PingFang" style={{ fontFamily: "-apple-system, 'PingFang SC'", fontWeight: 600 }} text={`Spring ${zh}`} />
      <Row title="-apple-system alone" style={{ fontFamily: "-apple-system" }} text={`Spring ${zh}`} />
    </div>
    <div style={{ display: "flex", flexDirection: "column", gap: 4 }}>
      <Row title="Chalkduster 700" style={{ fontFamily: "Chalkduster", fontWeight: 700 }} text="Hamburgefonstiv" />
      <Row title="Chalkduster italic" style={{ fontFamily: "Chalkduster", fontStyle: "italic" }} text="Hamburgefonstiv" />
      <Row title="synthesis: none" style={{ fontFamily: "Chalkduster", fontWeight: 700, fontStyle: "italic", fontSynthesis: "none" }} text="Hamburgefonstiv" />
      <Row title="synthesis: style" style={{ fontFamily: "Chalkduster", fontWeight: 700, fontStyle: "italic", fontSynthesis: "style" }} text="Hamburgefonstiv" />
      <Row title="web font 700" style={{ fontFamily: "Bangers Web", fontWeight: 700 }} text="Hamburgefonstiv" />
      <Row title="web font italic" style={{ fontFamily: "Bangers Web", fontStyle: "italic" }} text="Hamburgefonstiv" />
      <Row title="small 700" style={{ fontFamily: "Chalkduster", fontWeight: 700, fontSize: 13, lineHeight: "20px" }} text="Hamburgefonstiv small bold 0123" />
      <Row title="white 700 italic" style={{ fontFamily: "Chalkduster", fontWeight: 700, fontStyle: "italic", color: "#fff", background: "#1e293b" }} text="Hamburg 春眠" />
      <Row title="emoji italic" style={{ fontFamily: "Arial", fontStyle: "italic", fontWeight: 700 }} text="Emoji 😀🎉 ✓★" />
      <div style={{ display: "flex", gap: 30 }}>
        <div style={{ writingMode: "vertical-rl", height: 250, fontFamily: "PingFang SC", fontSize: 30 }}>竖排😀🎉文字</div>
        <div style={{ writingMode: "vertical-rl", height: 250, fontFamily: "PingFang SC", fontSize: 30, fontStyle: "italic" }}>竖排斜体文字</div>
        <div style={{ writingMode: "vertical-rl", height: 250, fontFamily: "system-ui", fontSize: 30 }}>系统字体竖排</div>
      </div>
    </div>
  </AbsoluteFill>
);
