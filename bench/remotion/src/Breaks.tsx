// A compatibility check like Features: where lines break and how wide
// text is (overflow-wrap, word-break, line-break, word-spacing,
// text-wrap, text-indent, hyphens: none; and monospace text at sizes from
// keywords, which Chromium makes smaller), each case in a narrow box drawn
// with an outline, to compare ngm's render with Chromium's
// (`bench/compare.py Breaks`).

import type { CSSProperties, ReactNode } from "react";
import { AbsoluteFill } from "remotion";

const URL = "See https://example.com/a/very/long/path/that/never/stops/anywhere";
const LONG = "Pneumonoultramicroscopicsilicovolcanoconiosis is a long word";
const JA = "日本語のテキストを、ちょっと狭い箱の中で折り返す。ラーメンやっぱり々ぁ「かっこ」です。";
const KO = "한국어 텍스트를 좁은 상자 안에서 줄바꿈합니다";
const PROSE = "The quick brown fox jumps over the lazy dog while the band plays on.";

const Case = ({ label, style, children, width = 200 }: { label: string; style: CSSProperties; children: ReactNode; width?: number | string }) => (
  <div style={{ display: "flex", flexDirection: "column", gap: 4, alignItems: "flex-start" }}>
    <div style={{ fontSize: 13, color: "#64748b" }}>{label}</div>
    <div style={{ width, fontSize: 22, lineHeight: 1.25, outline: "1px solid #94a3b8", background: "#fff", ...style }}>{children}</div>
  </div>
);

export const Breaks = () => (
  <AbsoluteFill style={{ background: "#f1f5f9", padding: 28, fontFamily: "Arial, sans-serif", color: "#0f172a", display: "grid", gridTemplateColumns: "repeat(8, 222px)", alignContent: "start", alignItems: "start", gap: "18px 12px" }}>
    <Case label="overflow-wrap: normal" style={{}}>{URL}</Case>
    <Case label="overflow-wrap: anywhere" style={{ overflowWrap: "anywhere" }}>{URL}</Case>
    <Case label="overflow-wrap: break-word" style={{ overflowWrap: "break-word" }}>{URL}</Case>
    <Case label="word-wrap: break-word" style={{ wordWrap: "break-word" }}>{LONG}</Case>
    <Case label="anywhere, min-content" width="min-content" style={{ overflowWrap: "anywhere", fontSize: 12 }}>Tiny Supercalifragil</Case>
    <Case label="break-word, min-content" width="min-content" style={{ overflowWrap: "break-word" }}>Tiny words and Supercalifragilistic</Case>
    <Case label="word-break: break-all" style={{ wordBreak: "break-all" }}>{LONG}</Case>
    <Case label="word-break: break-word" style={{ wordBreak: "break-word" }}>{URL}</Case>
    <Case label="break-all, min-content" width="min-content" style={{ wordBreak: "break-all", fontSize: 12 }}>Tiny wordsilli</Case>
    <Case label="break-word in a span" style={{}}>
      Before <span style={{ overflowWrap: "anywhere", color: "#2563eb" }}>Pneumonoultramicroscopicsilicovolcanoconiosis</span> after
    </Case>
    <Case label="word-spacing: 12px" style={{ wordSpacing: 12 }}>{PROSE}</Case>
    <Case label="word-spacing: 0.4em" style={{ wordSpacing: "0.4em" }}>{PROSE}</Case>
    <Case label="word-spacing: -3px" style={{ wordSpacing: -3 }}>{PROSE}</Case>
    <Case label="word-spacing span" style={{}}>
      The quick <span style={{ wordSpacing: 20, color: "#2563eb" }}>brown fox jumps</span> over the lazy dog
    </Case>
    <Case label="word-spacing nbsp, centered" style={{ wordSpacing: 10, textAlign: "center" }}>{"one two three four five"}</Case>
    <Case label="text-wrap: balance" width={210} style={{ textWrap: "balance" }}>{PROSE}</Case>
    <Case label="text-wrap: pretty" width={210} style={{ textWrap: "pretty" }}>{PROSE + " " + PROSE}</Case>
    <Case label="shrink-to-fit, wrapped" style={{}}>
      <span style={{ display: "inline-block", background: "#fde68a" }}>{PROSE}</span>
    </Case>
    <Case label="balance, shrink-to-fit" style={{}}>
      <span style={{ display: "inline-block", background: "#fde68a", textWrap: "balance" }}>{PROSE}</span>
    </Case>
    <Case label="balance, centered" width={210} style={{ textWrap: "balance", textAlign: "center" }}>{PROSE}</Case>
    <Case label="text-indent: 30px" style={{ textIndent: 30 }}>{PROSE}</Case>
    <Case label="text-indent: 2em, 10%, -20px" style={{}}>
      <div style={{ textIndent: "2em" }}>Indented by two em here.</div>
      <div style={{ textIndent: "10%" }}>Indented by a tenth here.</div>
      <div style={{ textIndent: -20, paddingLeft: 20 }}>Hanging back twenty pixels.</div>
    </Case>
    <Case label="text-indent centered" style={{ textIndent: 40, textAlign: "center" }}>{PROSE}</Case>
    <Case label="hyphens: none" width={150} style={{ hyphens: "none" }}>{"Extra­ordinary in­com­pre­hen­si­bil­i­ties"}</Case>
    <Case label="ja: line-break auto" width={150} style={{}}>{JA}</Case>
    <Case label="ja: line-break loose" width={150} style={{ lineBreak: "loose" }}>{JA}</Case>
    <Case label="ja: line-break normal" width={150} style={{ lineBreak: "normal" }}>{JA}</Case>
    <Case label="ja: line-break strict" width={150} style={{ lineBreak: "strict" }}>{JA}</Case>
    <Case label="ja: line-break anywhere" width={150} style={{ lineBreak: "anywhere" }}>{JA}</Case>
    <Case label="ko: word-break normal" width={150} style={{}}>{KO}</Case>
    <Case label="ko: word-break keep-all" width={150} style={{ wordBreak: "keep-all" }}>{KO}</Case>
    <Case label="ja: keep-all" width={150} style={{ wordBreak: "keep-all" }}>{JA}</Case>
    <Case label="ja: break-all" width={150} style={{ wordBreak: "break-all" }}>{JA}</Case>
    <Case label="<code>, default size" style={{ fontSize: "medium" }}>Call <code>render()</code>, press <kbd>K</kbd></Case>
    <Case label="<pre>, default size" style={{ fontSize: "medium" }}><pre style={{ margin: 0 }}>{"fn main() {\n  go();\n}"}</pre></Case>
    <Case label="<code> in 1.5em" style={{ fontSize: "1.5em" }}>Size <code>x + y</code></Case>
    <Case label="monospace, monospace" style={{ fontSize: "medium", fontFamily: "monospace, monospace" }}>Both 16px</Case>
    <Case label="<code> in 22px" style={{}}>Stays <code>22px</code></Case>
  </AbsoluteFill>
);
