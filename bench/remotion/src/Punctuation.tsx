// A compatibility check like Features: fullwidth punctuation trimmed as
// Chromium trims it (`text-spacing-trim`): brackets, quotes and dots next
// to each other, at a line's start and end (a closing one that overflows
// fits in trimmed), across and upright, in fonts that can (PingFang SC,
// Hiragino) and one that can't (Songti), `space-all`, and a canvas, which
// Chromium shapes a word at a time (`bench/compare.py Punctuation`).

import type { CSSProperties } from "react";
import { useEffect, useRef } from "react";
import { AbsoluteFill } from "remotion";

const label: CSSProperties = { fontSize: 13, color: "#64748b", fontFamily: "Arial", whiteSpace: "nowrap", marginBottom: 6 };

const Box = ({ title, font, text, width, style = {} }: { title: string; font: string; text: string; width: number; style?: CSSProperties }) => (
  <div>
    <div style={label}>{title}</div>
    <div style={{ width, fontFamily: font, fontSize: 40, lineHeight: "56px", background: "#fff", outline: "1px solid #94a3b8", ...style }}>{text}</div>
  </div>
);

const Col = ({ title, font, text, height = 520, style = {} }: { title: string; font: string; text: string; height?: number; style?: CSSProperties }) => (
  <div>
    <div style={label}>{title}</div>
    <div style={{ writingMode: "vertical-rl", height, fontFamily: font, fontSize: 40, lineHeight: "60px", background: "#fff", outline: "1px solid #94a3b8", ...style }}>{text}</div>
  </div>
);

const Canvas = () => {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const ctx = ref.current!.getContext("2d")!;
    ctx.fillStyle = "#0f172a";
    ctx.font = "40px 'PingFang SC'";
    ctx.fillText("「你好」，（世界）。", 10, 50);
    ctx.font = "40px 'Hiragino Sans GB'";
    ctx.fillText("他说：“你好。”（好）", 10, 110);
  }, []);
  return (
    <div>
      <div style={label}>canvas</div>
      <canvas ref={ref} width={440} height={140} style={{ display: "block", background: "#fff", outline: "1px solid #94a3b8" }} />
    </div>
  );
};

export const Punctuation = () => (
  <AbsoluteFill style={{ background: "#f1f5f9", padding: 28, color: "#0f172a", display: "flex", flexDirection: "column", gap: 24 }}>
    <div style={{ display: "flex", flexWrap: "wrap", alignItems: "flex-start", gap: "20px 28px" }}>
      <Box title="PingFang SC" font="PingFang SC" text="春眠不觉晓。「处处闻啼鸟」夜来风雨声。" width={240} />
      <Box title="line end 」" font="PingFang SC" text="春眠不觉晓」夜来风雨声" width={220} />
      <Box title="line end ”" font="Hiragino Sans GB" text="春眠不觉晓”夜来风雨声" width={220} />
      <Box title="Hiragino Sans GB" font="Hiragino Sans GB" text="他说：“你好。”我们走吧，“好的。”" width={240} />
      <Box title="Hiragino Sans" font="Hiragino Sans" text="これは「テスト」です。「次」の行" width={300} />
      <Box title="space-all" font="PingFang SC" text="春眠不觉晓）。夜来风雨声" width={220} style={{ textSpacingTrim: "space-all" }} />
      <Box title="normal" font="PingFang SC" text="春眠不觉晓）。夜来风雨声" width={220} />
      <Box title="Songti SC (no halt)" font="Songti SC" text="（「你」）、【好】" width={380} />
      <Box title="pairs" font="PingFang SC" text="（「你」）、【好】・《吗》" width={380} />
      <Canvas />
    </div>
    <div style={{ display: "flex", alignItems: "flex-start", gap: 28 }}>
      <Col title="Hiragino Sans" font="Hiragino Sans" text="「ラー」（あ）。「い」" />
      <Col title="Hiragino Sans GB" font="Hiragino Sans GB" text="春眠，「处处」。（鸟）" />
      <Col title="space-all" font="Hiragino Sans GB" text="春眠，「处处」。（鸟）" style={{ textSpacingTrim: "space-all" }} />
      <Col title="PingFang (no vhal)" font="PingFang SC" text="春眠，「处处」。（鸟）" />
      <Col title="Hiragino Mincho" font="Hiragino Mincho ProN" text="「ラー」（あ）。「い」" />
      <Col title="line end" font="Hiragino Sans" text="春眠不觉晓」夜来风雨声" height={220} />
      <Col title="line start" font="Hiragino Sans" text="春眠不觉晓。「处处」" height={240} />
    </div>
  </AbsoluteFill>
);
