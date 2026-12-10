import React from "react";
import { AbsoluteFill } from "remotion";

// Boxes positioned absolutely inside lines of text: badges, bars under a
// word, highlights. Placed where they would have been in the line when
// they have no insets (a block-level one on the next line), and in a
// relatively positioned inline element, against its box: its first
// line's padding box start to its last line's end, moved with it.

const cell: React.CSSProperties = { position: "relative", width: 600, height: 160, fontFamily: "Arial", fontSize: 32, lineHeight: "44px", color: "#222", background: "#eef" };
const bar = (c: string): React.CSSProperties => ({ position: "absolute", background: c });

const cases: React.ReactNode[] = [
  <p style={{ margin: 0 }}>Hello <span style={bar("rgba(255,0,0,0.6)")}>ABS</span> world after it</p>,
  <p style={{ margin: 0 }}>Hello <span style={{ ...bar("rgba(255,0,0,0.6)"), display: "block" }}>BLK</span> world after it</p>,
  <p style={{ margin: 0 }}>Make <span style={{ position: "relative" }}>videos<span style={{ ...bar("orange"), left: 0, bottom: -4, width: "100%", height: 8 }} /></span> fast</p>,
  <p style={{ margin: 0, width: 300 }}>Some <span style={{ position: "relative", background: "#cfc" }}>words that wrap here<span style={{ ...bar("rgba(255,128,0,0.6)"), left: 0, right: 0, top: 0, bottom: 0 }} /></span> end</p>,
  <p style={{ margin: 0 }}><span style={{ color: "blue" }}>Text <span style={{ ...bar("rgba(0,160,0,0.6)"), right: 10, top: 10 }}>TAG</span> more text</span></p>,
  <p style={{ margin: 0, paddingTop: 60 }}>Go <span style={{ position: "relative", top: 10, left: 20, padding: "0 6px", background: "#fdd" }}>now<span style={{ ...bar("rgba(0,0,255,0.6)"), top: -30, left: 0, fontSize: 16, lineHeight: "20px", color: "white" }}>NEW</span></span> please</p>,
  <p style={{ margin: 0 }}>Here <span style={{ position: "relative", padding: "0 10px", background: "#dfd" }}>is <span style={{ ...bar("rgba(255,0,255,0.6)"), fontSize: 16 }}>auto</span> it</span> ok</p>,
  <p style={{ margin: 0 }}>A <span style={{ position: "relative", fontSize: 48, lineHeight: "60px" }}>big<span style={{ ...bar("rgba(0,128,128,0.6)"), left: "50%", top: "25%", width: "50%", height: "50%" }} /></span> word</p>,
  <p style={{ margin: 0 }}>Price <span style={{ ...bar("rgba(200,100,0,0.6)"), top: 0, fontSize: 18 }}>sup</span> tag and more words here</p>,
  <p style={{ margin: 0 }}>Here <span style={{ position: "relative", top: 20, left: 30, background: "#dfd" }}>is <span style={{ ...bar("rgba(255,0,255,0.6)"), fontSize: 16 }}>auto</span> it</span> ok</p>,
  <p style={{ margin: 0 }}><span style={{ ...bar("rgba(255,0,0,0.6)"), display: "block" }}>BLK</span>Hello world</p>,
  <p style={{ margin: 0, width: 330 }}>Some text here <span style={{ position: "relative", background: "#cfc" }}>wrapping<span style={{ ...bar("rgba(255,128,0,0.6)"), left: 0, right: 0, top: 0, bottom: 0 }} /> on</span> end</p>,
  <p style={{ margin: 0 }}>A <span style={{ position: "relative" }}>marked<span style={{ ...bar("#ffd84a"), left: -4, right: -4, top: "55%", bottom: 2, zIndex: -1 }} /></span> word, <span style={{ position: "relative", zIndex: 0 }}>this<span style={{ ...bar("#ffd84a"), left: -4, right: -4, top: "55%", bottom: 2, zIndex: -1 }} /></span> too</p>,
  <p style={{ margin: 0 }}>It is <span style={{ position: "relative", fontWeight: 700 }}>very <span style={{ fontSize: 48 }}>big</span> news<span style={{ ...bar("rgba(200,0,0,0.7)"), left: 0, right: 0, bottom: -6, height: 4 }} /></span>.</p>,
  <p style={{ margin: 0, textAlign: "center" }}>Centered <span style={{ ...bar("rgba(0,0,200,0.6)"), top: 60, fontSize: 16 }}>tip</span>line</p>,
  <p style={{ margin: 0 }}>Go <span style={{ position: "relative", border: "3px solid #393", padding: "2px 8px" }}>to <b style={{ color: "#a00" }}>the<span style={{ ...bar("rgba(0,0,0,0.5)"), right: 0, bottom: 0, width: 20, height: 20 }} /></b> end</span></p>,
  <div style={{ display: "flex", gap: 10 }}><div style={{ background: "#fee", padding: 10 }}>One <span style={{ position: "relative" }}>two<span style={{ ...bar("rgba(0,150,0,0.6)"), left: 0, top: -12, width: "100%", height: 6 }} /></span></div><div style={{ background: "#eef0ff", padding: 10 }}>three</div></div>,
  <p style={{ margin: 0 }}>Hi <span style={{ ...bar("rgba(120,0,200,0.6)"), marginLeft: 15, marginTop: 30, fontSize: 18 }}>m</span>there</p>,
];

export const Badges: React.FC = () => (
  <AbsoluteFill style={{ background: "white", flexDirection: "row", flexWrap: "wrap", gap: 18, padding: 18, alignContent: "flex-start" }}>
    {cases.map((c, i) => (
      <div key={i} style={cell}>
        {c}
      </div>
    ))}
  </AbsoluteFill>
);
