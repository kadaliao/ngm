// Scenes in time: every presentation of @remotion/transitions a quarter
// of the way through (frame 15), a scene in two transitions at once, and
// what moves children in time: the timing props, Interactive, Track,
// interpolate() between CSS values, Easing.spring.

import React from "react";
import { AbsoluteFill, Easing, Interactive, Sequence, Track, interpolate, useCurrentFrame, useVideoConfig } from "remotion";
import { TransitionSeries, linearTiming, springTiming, useTransitionProgress } from "@remotion/transitions";
import type { TransitionPresentation, TransitionPresentationComponentProps } from "@remotion/transitions";
import { fade } from "@remotion/transitions/fade";
import { slide } from "@remotion/transitions/slide";
import { wipe } from "@remotion/transitions/wipe";
import { flip } from "@remotion/transitions/flip";
import { clockWipe } from "@remotion/transitions/clock-wipe";
import { iris } from "@remotion/transitions/iris";
import { none } from "@remotion/transitions/none";

const W = 300;
const H = 170;

const First: React.FC = () => (
  <AbsoluteFill style={{ background: "#0b84f3" }}>
    <div style={{ position: "absolute", left: 20, top: 20, width: 60, height: 40, background: "#fff" }} />
    <div style={{ position: "absolute", left: 230, top: 90, width: 40, height: 60, background: "#fd0" }} />
  </AbsoluteFill>
);

// Its marks slide in with the transition into it.
const Second: React.FC<{ clear?: boolean }> = ({ clear }) => {
  const { entering } = useTransitionProgress();
  return (
    <AbsoluteFill style={{ background: clear ? undefined : "#ff7ab6" }}>
      <div style={{ position: "absolute", left: 20, top: 100, width: 80, height: 40, background: "#000", translate: `${(1 - entering) * 40}px 0px` }} />
      <div style={{ position: "absolute", left: 240, top: 20, width: 40, height: 40, background: "#0a0" }} />
    </AbsoluteFill>
  );
};

const Third: React.FC = () => (
  <AbsoluteFill style={{ background: "#333" }}>
    <div style={{ position: "absolute", left: 130, top: 20, width: 40, height: 130, background: "#f80" }} />
  </AbsoluteFill>
);

// A presentation of the project's own: the next scene rises over a
// dimmed, shrinking last one.
const Rise: React.FC<TransitionPresentationComponentProps<{ dim: number }>> = ({ children, presentationDirection, presentationProgress, passedProps }) =>
  presentationDirection === "exiting" ? (
    <AbsoluteFill style={{ scale: String(1 - 0.2 * presentationProgress), opacity: 1 - passedProps.dim * presentationProgress }}>{children}</AbsoluteFill>
  ) : (
    <AbsoluteFill style={{ translate: `0px ${100 * (1 - presentationProgress)}%`, borderRadius: 40 * (1 - presentationProgress), overflow: "hidden" }}>{children}</AbsoluteFill>
  );
const rise = (dim: number): TransitionPresentation<{ dim: number }> => ({ component: Rise, props: { dim } });

const size = { width: W, height: H };
const edges = { outerEnterStyle: { border: "10px solid #0f0" }, innerEnterStyle: { border: "6px solid #00f" }, outerExitStyle: { border: "10px solid #f00" }, innerExitStyle: { border: "6px solid #ff0" } };

type Case = { first?: TransitionPresentation<any>; second?: TransitionPresentation<any>; clear?: boolean };
const CASES: Case[] = [
  { first: fade() },
  { first: fade({ shouldFadeOutExitingScene: true }) },
  { first: slide() },
  { first: slide({ direction: "from-right" }) },
  { first: slide({ direction: "from-top" }) },
  { first: slide({ direction: "from-bottom", enterStyle: { border: "10px solid #0f0" }, exitStyle: { border: "10px solid #f00" } }) },
  { first: wipe() },
  { first: wipe({ direction: "from-top-left" }) },
  { first: wipe({ direction: "from-top" }), clear: true },
  { first: wipe({ direction: "from-top-right" }), clear: true },
  { first: wipe({ direction: "from-right", ...edges }) },
  { first: wipe({ direction: "from-bottom-right" }) },
  { first: wipe({ direction: "from-bottom" }) },
  { first: wipe({ direction: "from-bottom-left" }), clear: true },
  { first: flip() },
  { first: flip({ direction: "from-right" }) },
  { first: flip({ direction: "from-top", ...edges }) },
  { first: flip({ direction: "from-bottom", perspective: 300 }) },
  { first: clockWipe(size) },
  { first: iris({ ...size, ...edges }) },
  { first: none(), clear: true },
  {},
  { first: rise(0.5) },
  { first: slide(), second: slide({ direction: "from-top" }) },
];

// Later through its transition than the others, so a flip shows its other side.
const LATE = [15, 17, 19];

const Bar: React.FC<{ color: string; top: number; what?: "frame" | "length" }> = ({ color, top, what = "frame" }) => {
  const frame = useCurrentFrame();
  const { durationInFrames } = useVideoConfig();
  return <div style={{ position: "absolute", left: 0, top, height: 14, width: (what === "frame" ? frame : durationInFrames) * 3, background: color }} />;
};

const BadgeInner: React.FC<{ color: string; style?: React.CSSProperties }> = ({ color, style }) => (
  <div style={{ width: 90, height: 50, background: color, borderRadius: 12, ...style }} />
);
const Badge = Interactive.create({ Component: BadgeInner, schema: { color: { type: "color", default: "#888", description: "Its color" } } });
const PanelInner: React.FC<{ color: string }> = ({ color }) => (
  <>
    <div style={{ width: 60, height: 60, background: color }} />
    <div style={{ width: 30, height: 90, background: "#222" }} />
  </>
);
const Panel = Interactive.create({ Component: PanelInner, layout: "absolute-fill" });

const box = (i: number): React.CSSProperties => ({ position: "absolute", left: (i % 6) * 320 + 10, top: Math.floor(i / 6) * 216 + 23, width: W, height: H, overflow: "hidden", background: "#ccc" });

export const Scenes: React.FC = () => {
  const frame = useCurrentFrame();
  const grow = { extrapolateLeft: "clamp", extrapolateRight: "clamp" } as const;
  return (
    <AbsoluteFill style={{ background: "#fff" }}>
      {CASES.map(({ first, second, clear }, i) => (
        <div key={i} style={box(i)}>
          <TransitionSeries from={LATE.includes(i) ? -10 : 0}>
            <TransitionSeries.Sequence durationInFrames={30}>
              <First />
            </TransitionSeries.Sequence>
            <TransitionSeries.Transition presentation={first} timing={i % 6 === 5 ? springTiming({ config: { damping: 200 }, durationInFrames: 20 }) : linearTiming({ durationInFrames: 20 })} />
            <TransitionSeries.Sequence durationInFrames={30}>
              <Second clear={clear} />
            </TransitionSeries.Sequence>
            {second ? <TransitionSeries.Transition presentation={second} timing={linearTiming({ durationInFrames: 28 })} /> : null}
            {second ? (
              <TransitionSeries.Sequence durationInFrames={40}>
                <Third />
              </TransitionSeries.Sequence>
            ) : null}
          </TransitionSeries>
        </div>
      ))}

      {/* Children's own frames: trimmed, faster, looped, frozen, on a Track. */}
      <div style={box(24)}>
        <Sequence from={5} trimBefore={20}><Bar color="#e11d48" top={10} /></Sequence>
        <Sequence from={5} durationInFrames={60} playbackRate={2}><Bar color="#2563eb" top={34} /><Bar color="#93c5fd" top={58} what="length" /></Sequence>
        <Sequence from={3} durationInFrames={8} loop><Bar color="#16a34a" top={82} /></Sequence>
        <Sequence freeze={70}><Bar color="#9333ea" top={106} /></Sequence>
        <Track from={-40}><Bar color="#ea580c" top={130} /></Track>
        <Sequence from={16}><Bar color="#000" top={150} /></Sequence>
        <Sequence hidden><AbsoluteFill style={{ background: "#000" }} /></Sequence>
      </div>

      {/* A Sequence's box is a row; Interactive elements, cropped. */}
      <div style={box(25)}>
        <Sequence style={{ justifyContent: "center", alignItems: "flex-end", gap: 10 }}>
          <div style={{ width: 50, height: 50, background: "#e11d48" }} />
          <div style={{ width: 30, alignSelf: "stretch", background: "#2563eb" }} />
          <Interactive.Div name="Cropped" cropRight={0.4} cropTop={0.2} style={{ width: 100, height: 100, background: "#16a34a", borderRadius: 30 }} />
        </Sequence>
        <Interactive.Svg name="Ring" from={10} width={80} height={80} style={{ position: "absolute", left: 10, top: 10 }}>
          <Interactive.Circle cx={40} cy={40} r={30} fill="none" stroke="#9333ea" strokeWidth={10} />
          <Interactive.Path from={20} d="M0 0L80 80" stroke="#000" strokeWidth={10} />
        </Interactive.Svg>
      </div>

      {/* Created components: the style to the component, or to its box. */}
      <div style={box(26)}>
        <Badge color="#2563eb" style={{ margin: 10 }} />
        <Badge color="#e11d48" style={{ margin: 10, rotate: "12deg" }} cropLeft={0.3} />
        <Badge color="#000" from={20} />
        <Panel color="#f59e0b" style={{ left: 140, width: 150, justifyContent: "center", alignItems: "center", gap: 8, background: "#fef3c7", borderRadius: 24 }} cropBottom={0.15} />
      </div>

      {/* interpolate() between CSS values, as the scale, translate and rotate properties. */}
      <div style={box(27)}>
        <div style={{ position: "absolute", left: 20, top: 20, width: 40, height: 40, background: "#e11d48", scale: interpolate(frame, [0, 30], ["1", "2.5 1.5"], grow), transformOrigin: "0 0" }} />
        <div style={{ position: "absolute", left: 140, top: 20, width: 40, height: 40, background: "#2563eb", translate: interpolate(frame, [0, 30], ["0px 0px", "120px 60px"], { ...grow, easing: Easing.out(Easing.cubic) }) }} />
        <div style={{ position: "absolute", left: 30, top: 110, width: 100, height: 20, background: "#16a34a", rotate: interpolate(frame, [0, 60], ["0deg", "-90deg"], grow), transformOrigin: interpolate(frame, [0, 30], ["left center", "right center"], grow) }} />
        <div style={{ position: "absolute", left: 200, top: 100, width: 60, height: 60, borderRadius: 30, background: "#9333ea", scale: interpolate(frame, [0, 30], [0.2, 1], { ...grow, output: "perceptual-scale" }) }} />
      </div>

      {/* Easing.spring, eased piece by piece, values held and posterized. */}
      <div style={box(28)}>
        {[{ damping: 200 }, { damping: 12 }, { damping: 6, mass: 0.6 }].map((config, k) => (
          <div key={k} style={{ position: "absolute", left: 0, top: 10 + k * 24, height: 14, width: interpolate(frame, [5, 25], [0, 200], { ...grow, easing: Easing.spring(config) }), background: "#2563eb" }} />
        ))}
        <div style={{ position: "absolute", left: 0, top: 82, height: 14, width: interpolate(frame, [0, 10, 30], [0, 250, 50], { easing: [Easing.out(Easing.cubic), Easing.inOut(Easing.quad)] }), background: "#e11d48" }} />
        <div style={{ position: "absolute", left: 0, top: 106, height: 14, width: interpolate(frame, [0, 30], [0, 280], { posterize: 4 }), background: "#16a34a" }} />
        <div style={{ position: "absolute", left: 0, top: 130, height: 14, width: 120, background: "#9333ea", borderStyle: interpolate(frame, [0, 10, 20], ["none", "solid", "none"], { ...grow, easing: Easing.step1 }), borderWidth: 4, borderColor: "#000" }} />
        <div style={{ position: "absolute", left: 0, top: 150, height: 14, width: interpolate(frame, [0, 10], [0, 100], { easing: Easing.cubic }), background: "#000" }} />
      </div>

      {/* An overlay over the cut between two scenes. */}
      <div style={box(29)}>
        <TransitionSeries from={-12}>
          <TransitionSeries.Sequence durationInFrames={30}>
            <First />
          </TransitionSeries.Sequence>
          <TransitionSeries.Overlay durationInFrames={10} offset={-2}>
            <AbsoluteFill style={{ background: "rgba(255, 255, 255, 0.6)", clipPath: "circle(60px at 50% 50%)" }} />
          </TransitionSeries.Overlay>
          <TransitionSeries.Sequence durationInFrames={30}>
            <Second />
          </TransitionSeries.Sequence>
        </TransitionSeries>
      </div>
    </AbsoluteFill>
  );
};
