// A compatibility check like Features: vertical text (`writing-mode`),
// Chinese and Japanese set upright with Latin turned sideways among them,
// `text-orientation: upright`, fonts without vertical metrics, fallback
// fonts, lines of fractional heights, each in a box drawn with an outline,
// to compare ngm's render with Chromium's (`bench/compare.py Vertical`).

import type { CSSProperties } from "react";
import { AbsoluteFill } from "remotion";

const Col = ({ label, font, text, style = {} }: { label: string; font: string; text: string; style?: CSSProperties }) => (
  <div style={{ display: "flex", flexDirection: "column", gap: 6, alignItems: "flex-start" }}>
    <div style={{ fontSize: 13, color: "#64748b", fontFamily: "Arial", whiteSpace: "nowrap" }}>{label}</div>
    <div style={{ writingMode: "vertical-rl", height: 560, fontFamily: font, fontSize: 40, lineHeight: "60px", background: "#fff", outline: "1px solid #94a3b8", ...style }}>{text}</div>
  </div>
);

export const Vertical = () => (
  <AbsoluteFill style={{ background: "#f1f5f9", padding: 28, color: "#0f172a", display: "flex", flexDirection: "row", flexWrap: "wrap", alignItems: "flex-start", alignContent: "flex-start", gap: "24px 30px" }}>
    <Col label="PingFang SC" font="PingFang SC" text="春眠不觉晓，处处闻啼鸟。夜来风雨声，花落知多少" />
    <Col label="Hiragino Sans GB" font="Hiragino Sans GB" text="春眠不觉晓，处处闻啼鸟。" />
    <Col label="Hiragino Sans" font="Hiragino Sans" text="「こんにちは」ラーメン、ね。" />
    <Col label="Latin sideways" font="PingFang SC" text="第2章 Remotion入门" />
    <Col label="upright" font="PingFang SC" text="AB12gy永口" style={{ textOrientation: "upright" }} />
    <Col label="no vmtx" font="Helvetica" text="AB12" style={{ textOrientation: "upright" }} />
    <Col label="23.3px, normal" font="PingFang SC" text="一二三四五六七八九十一二三四五六七八九十" style={{ fontSize: 23.3, lineHeight: "normal" }} />
    <Col label="fallback" font="sans-serif" text="春眠不觉晓 Hi" style={{ fontSize: 41, lineHeight: 1.5 }} />
    <Col label="37px in 47px" font="PingFang SC" text="永口！？" style={{ fontSize: 37, lineHeight: "47px", color: "#be123c" }} />
    <Col label="two lines" font="PingFang SC" text="两行的竖排文字测试" style={{ fontSize: 30, lineHeight: 1.6, height: 200 }} />
    <Col label="auto height" font="PingFang SC" text="竖排标题" style={{ height: "auto", fontSize: 64, lineHeight: 1.2, padding: 10, background: "#fde047" }} />
    <Col label="sideways-lr" font="Arial" text="Sideways label" style={{ writingMode: "sideways-lr", fontSize: 28, lineHeight: "40px" }} />
  </AbsoluteFill>
);
