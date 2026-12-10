import React from "react";
import { AbsoluteFill } from "remotion";

// Lines broken at soft hyphens (U+00AD), drawn with a hyphen, and words
// hyphenated by hyphens: auto in the language of the element (macOS's
// dictionaries, as Chromium has them): what is left of a word on a line
// starting inside it hyphenated as a word of its own, a paragraph's last
// word only on a line it starts, capitalized English words not at all;
// at min-content, in flex items and table cells, with limits, letter
// spacing, justified, balanced.

const S = "­";
const soft = `Extra${S}ordi${S}nary ex${S}am${S}ples of hy${S}phen${S}ation in nar${S}row col${S}umns of text.`;
const plain = "Extraordinary examples of hyphenation in narrow columns of typographically demanding text.";
const short = "Extraordinary examples of hyphenation in narrow columns.";
const de = "Donaudampfschifffahrtsgesellschaft und Rechtsschutzversicherungsgesellschaften sind lange Wörter.";

const cell = (k: number, extra: React.CSSProperties = {}): React.CSSProperties => ({
  position: "absolute",
  left: 20 + (k % 8) * 238,
  top: 20 + Math.floor(k / 8) * 335,
  width: 150,
  fontFamily: "Helvetica",
  fontSize: 20,
  lineHeight: "26px",
  color: "#111",
  background: "#f4f4f4",
  ...extra,
});

export const Hyphens: React.FC = () => (
  <AbsoluteFill style={{ background: "white" }}>
    <div style={cell(0)}>{soft}</div>
    <div style={cell(1, { textAlign: "right" })}>{soft}</div>
    <div style={cell(2, { textDecoration: "underline", color: "#a22" })}>{soft}</div>
    <div style={cell(3, { hyphens: "none" })}>{soft}</div>
    <div lang="en" style={cell(4, { hyphens: "auto" })}>{plain}</div>
    <div style={cell(5, { hyphens: "auto" })}>{plain}</div>
    <div lang="de" style={cell(6, { hyphens: "auto" })}>{de}</div>
    <div lang="en" style={cell(7, { hyphens: "auto" })}>Typographically Extraordinary Hyphenation Demonstrations everywhere.</div>
    <div lang="en" style={cell(8, { hyphens: "auto", textAlign: "justify" })}>{plain}</div>
    <div lang="en" style={cell(9, { hyphens: "auto" })}>Short words then incomprehensibilities</div>
    <div lang="en" style={cell(10, { hyphens: "auto" })}>incomprehensibilities</div>
    <div style={cell(11, { width: 118 })}>{`aaaa bbbbbbb${S}cc dd`}</div>
    <div lang="en" style={cell(12, { hyphens: "auto", fontFamily: "Georgia", fontSize: 24, lineHeight: "30px" })}>{plain}</div>
    <div lang="fr" style={cell(13, { hyphens: "auto" })}>Anticonstitutionnellement, la typographie extraordinairement compliquée.</div>
    <div lang="en" style={cell(14, { hyphens: "auto" })}>Some <b>extraordinary</b> and <span style={{ color: "#26a" }}>multicultural</span> words.</div>
    <div lang="en" style={cell(15, { hyphens: "auto", width: 80 })}>photosynthesis</div>
    <div style={cell(16, { fontFamily: "Arial" })}>{soft}</div>
    <div lang="en-US" style={cell(17, { hyphens: "auto", fontFamily: "PingFang SC" })}>{plain}</div>
    <div lang="en" style={cell(18, { width: "min-content", hyphens: "auto" })}>Extraordinary hyphenation</div>
    <div lang="en" style={cell(19, { display: "flex", width: 120, gap: 4 })}>
      <div style={{ hyphens: "auto", background: "#cde" }}>incomprehensibilities</div>
      <div style={{ hyphens: "auto", background: "#edc" }}>photosynthesis</div>
    </div>
    <table lang="en" style={cell(20, { width: 60, hyphens: "auto", borderCollapse: "collapse" })}>
      <tbody>
        <tr>
          <td style={{ border: "1px solid #888" }}>extraordinary</td>
        </tr>
      </tbody>
    </table>
    <div lang="en" style={cell(21, { hyphens: "auto", hyphenateLimitChars: "8 4 4" } as React.CSSProperties)}>{short}</div>
    <div lang="en" style={cell(22, { hyphens: "auto" })}>
      Long <span style={{ padding: "0 6px", background: "#fd8" }}>extraordinary</span> words in <i>hyphenated</i> text.
    </div>
    <div lang="en" style={cell(23, { hyphens: "auto", letterSpacing: 2 })}>{short}</div>
    <div lang="en" style={cell(24, { hyphens: "auto", fontSize: 26, lineHeight: "32px", fontFamily: "Times" })}>{short}</div>
    <div lang="en" style={cell(25, { hyphens: "auto", textTransform: "uppercase" })}>Extraordinary examples of hyphenation.</div>
    <div lang="en" style={cell(26, { hyphens: "auto", whiteSpace: "pre-wrap" })}>{"Extraordinary  examples of\nhyphenation in narrow columns."}</div>
    <div lang="en" style={cell(27, { hyphens: "auto", textAlign: "center", textIndent: 20 })}>{short}</div>
    <div lang="en" style={cell(28, { hyphens: "auto", textWrap: "balance" } as React.CSSProperties)}>Extraordinary examples of hyphenation.</div>
    <div lang="en" style={cell(29, { hyphens: "auto", width: 70 })}>a photosynthesis</div>
    <div lang="en" style={cell(30, { hyphens: "auto", width: 48 })}>photosynthesis</div>
    <div lang="en" style={cell(31, { hyphens: "auto", textWrap: "pretty", width: 200 } as React.CSSProperties)}>Hyphenation keeps the last line from holding a lonely word.</div>
  </AbsoluteFill>
);
