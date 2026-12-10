// A compatibility check like Features: list markers and counters in
// CSS's other predefined counter styles (Chinese, Japanese and Korean
// numbers with their suffixes, other scripts' digits, additive and
// fixed styles, Hebrew, Armenian, Ethiopic), outside and inside, and
// `<q>`'s quotation marks by language, to compare ngm's render with
// Chromium's (`bench/compare.py Numbering`).

import type { CSSProperties, ReactNode } from "react";
import { AbsoluteFill } from "remotion";

const css = `
.count { counter-reset: n -3; }
.count p::before { counter-increment: n; content: counter(n, simp-chinese-informal) "|" counter(n, cjk-earthly-branch) "|" counter(n, square) " "; color: #2563eb; }
.big ol li::marker { color: #e11d48; }
`;

const Case = ({ label, children }: { label: string; children: ReactNode }) => (
  <div style={{ display: "flex", flexDirection: "column", gap: 4 }}>
    <div style={{ fontSize: 13, color: "#64748b" }}>{label}</div>
    <div style={{ width: 250, minHeight: 60, outline: "1px solid #94a3b8", background: "#fff", padding: 6, fontSize: 18 }}>{children}</div>
  </div>
);

const List = ({ type, start, items = 3, style }: { type: string; start?: number; items?: number; style?: CSSProperties }) => (
  <ol start={start} style={{ margin: 0, paddingLeft: 70, listStyleType: type, ...style }}>
    {Array.from({ length: items }, (_, i) => <li key={i}>item</li>)}
  </ol>
);

export const Numbering = () => (
  <AbsoluteFill style={{ background: "#f1f5f9", padding: 24, fontFamily: "Arial, sans-serif", color: "#0f172a", display: "grid", gridTemplateColumns: "repeat(6, 266px)", alignContent: "start", alignItems: "start", gap: "16px 12px" }}>
    <style>{css}</style>
    <Case label="simp-chinese-informal"><List type="simp-chinese-informal" start={9} /></Case>
    <Case label="simp-chinese-formal"><List type="simp-chinese-formal" start={1234} items={2} /></Case>
    <Case label="trad-chinese-informal"><List type="trad-chinese-informal" start={10010} items={2} /></Case>
    <Case label="cjk-decimal"><List type="cjk-decimal" start={2026} items={2} /></Case>
    <Case label="cjk-heavenly-stem, past 10"><List type="cjk-heavenly-stem" start={9} /></Case>
    <Case label="hiragana, katakana-iroha"><List type="hiragana" start={46} items={2} /><List type="katakana-iroha" items={2} /></Case>
    <Case label="japanese-informal, formal"><List type="japanese-informal" start={2026} items={1} /><List type="japanese-formal" start={1111} items={1} /></Case>
    <Case label="korean-hangul-formal"><List type="korean-hangul-formal" start={10101} items={2} /></Case>
    <Case label="korean-hanja-informal"><List type="korean-hanja-informal" start={110} items={2} /></Case>
    <Case label="arabic-indic, persian"><List type="arabic-indic" start={19} items={2} /><List type="persian" start={7} items={1} /></Case>
    <Case label="devanagari, thai, bengali"><List type="devanagari" start={42} items={1} /><List type="thai" start={12} items={1} /><List type="bengali" start={3} items={1} /></Case>
    <Case label="armenian, georgian"><List type="armenian" start={1994} items={1} /><List type="lower-armenian" start={12} items={1} /><List type="georgian" start={2026} items={1} /></Case>
    <Case label="hebrew"><List type="hebrew" start={14} /></Case>
    <Case label="ethiopic-numeric"><List type="ethiopic-numeric" start={99} /></Case>
    <Case label="inside"><List type="simp-chinese-informal" start={11} items={2} style={{ listStylePosition: "inside", paddingLeft: 0 }} /></Case>
    <Case label="counter() in content, from -2"><div className="count"><p style={{ margin: 0 }}>a</p><p style={{ margin: 0 }}>b</p><p style={{ margin: 0 }}>c</p><p style={{ margin: 0 }}>d</p></div></Case>
    <Case label="colored, larger"><div className="big" style={{ fontSize: 26 }}><List type="trad-chinese-formal" start={20} items={2} /></div></Case>
    <Case label="quotes by lang">
      {["zh-Hant", "ja", "fr", "de", "ru", "pl"].map((l) => <div key={l} lang={l}>{l} <q>a <q>b</q></q></div>)}
    </Case>
    <Case label="out of range"><List type="lower-roman" start={3999} items={2} /><List type="cjk-decimal" start={-1} items={1} /></Case>
  </AbsoluteFill>
);
