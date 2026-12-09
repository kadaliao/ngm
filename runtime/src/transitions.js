// "@remotion/transitions": scenes one after another with a transition
// between two, both drawn while it lasts. Written from Remotion's docs;
// what the docs don't say (where a presentation is put, what its progress
// is outside the transition, each presentation's geometry) is measured
// from Remotion's renders.

import { createContext, createElement as h, Fragment, useContext } from "react";
import { AbsoluteFill, Sequence, interpolate, measureSpring, spring, useCurrentFrame, useVideoConfig } from "./video.js";

// ---------------------------------------------------------------- timings

const positive = (who, key, value) => {
  if (typeof value !== "number" || !Number.isFinite(value) || value <= 0) throw new Error(`${who}: ${key} must be a number above 0, not ${String(value)}`);
};

/** A transition of `durationInFrames`, its progress even or shaped by `easing`. */
export function linearTiming(options) {
  const { durationInFrames, easing } = options ?? {};
  positive("linearTiming()", "durationInFrames", durationInFrames);
  return {
    getDurationInFrames: () => durationInFrames,
    getProgress: ({ frame }) => interpolate(frame, [0, durationInFrames], [0, 1], { easing, extrapolateLeft: "clamp", extrapolateRight: "clamp" }),
  };
}

/** A transition that goes as a spring() does, as long as the spring takes
 * (or `durationInFrames`). */
export function springTiming(options = {}) {
  const { config, durationInFrames, durationRestThreshold, reverse = false } = options;
  if (durationInFrames !== undefined) positive("springTiming()", "durationInFrames", durationInFrames);
  return {
    getDurationInFrames: ({ fps }) => durationInFrames ?? measureSpring({ fps, config, threshold: durationRestThreshold }),
    getProgress: ({ frame, fps }) => {
      const at = (f) => spring({ frame: f, fps, config, durationInFrames, durationRestThreshold });
      if (!reverse) return at(frame);
      // The same curve played from its end: fast where it was slow.
      const length = durationInFrames ?? measureSpring({ fps, config, threshold: durationRestThreshold });
      return 1 - at(length - frame);
    },
  };
}

// ---------------------------------------------------------------- the series

const Progress = createContext({ entering: 1, exiting: 0, isInTransitionSeries: false });

/** In a scene of a <TransitionSeries>: how far the transition into it is
 * (`entering`, 1 without one) and the one out of it (`exiting`, 0). */
export const useTransitionProgress = () => useContext(Progress);

function SeriesSequence() {
  throw new Error("<TransitionSeries.Sequence> must be a direct child of <TransitionSeries>");
}
function SeriesTransition() {
  throw new Error("<TransitionSeries.Transition> must be a direct child of <TransitionSeries>");
}
function SeriesOverlay() {
  throw new Error("<TransitionSeries.Overlay> must be a direct child of <TransitionSeries>");
}

/**
 * <TransitionSeries.Sequence>s one after another. A
 * <TransitionSeries.Transition> between two starts the second early, by
 * the transition's length, and both are drawn through its `presentation`;
 * first or last, it brings the first scene in or takes the last out. A
 * <TransitionSeries.Overlay> is drawn over the cut between two.
 */
export function TransitionSeries({ children, ...rest }) {
  if (rest.layout === "none") throw new Error('<TransitionSeries layout="none">: its scenes are laid over each other; leave layout out');
  return h(Sequence, rest, h(Scenes, null, children));
}
TransitionSeries.Sequence = SeriesSequence;
TransitionSeries.Transition = SeriesTransition;
TransitionSeries.Overlay = SeriesOverlay;

function Scenes({ children }) {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const list = [];
  const collect = (c) => {
    if (Array.isArray(c)) c.forEach(collect);
    else if (c && c.type === Fragment) collect(c.props.children);
    else if (c !== null && c !== undefined && typeof c !== "boolean") list.push(c);
  };
  collect(children);
  const kind = (c) => (c?.type === SeriesSequence ? "sequence" : c?.type === SeriesTransition ? "transition" : c?.type === SeriesOverlay ? "overlay" : null);
  list.forEach((c) => {
    if (!kind(c)) {
      const what = typeof c === "object" ? `<${typeof c.type === "string" ? c.type : c.type?.displayName ?? c.type?.name ?? "…"}>` : JSON.stringify(String(c));
      throw new Error(`<TransitionSeries> takes only <TransitionSeries.Sequence>, <TransitionSeries.Transition> and <TransitionSeries.Overlay> children, not ${what}`);
    }
  });
  if (!list.some((c) => kind(c) === "sequence")) throw new Error("<TransitionSeries> needs at least one <TransitionSeries.Sequence>");
  const timing = (c) => {
    const t = c.props.timing;
    if (typeof t?.getDurationInFrames !== "function" || typeof t?.getProgress !== "function") {
      throw new Error("<TransitionSeries.Transition> needs timing: linearTiming({ durationInFrames }), springTiming() or an object with getDurationInFrames and getProgress");
    }
    return t;
  };

  // Where each scene starts and how long it is, with the transition into
  // it and the one out of it.
  const scenes = [];
  const overlays = [];
  let end = 0;
  list.forEach((c, i) => {
    const before = list[i - 1];
    const k = kind(c);
    if (k !== "sequence") {
      if (before && kind(before) !== "sequence") {
        const two = kind(before) === k ? `two ${k}s` : "a transition and an overlay";
        throw new Error(`<TransitionSeries>: ${two} one after the other; put a <TransitionSeries.Sequence> between them`);
      }
      return;
    }
    const { durationInFrames, offset = 0, children: content, ...props } = c.props;
    positive("<TransitionSeries.Sequence>", "durationInFrames", durationInFrames);
    if (props.layout === "none") throw new Error('<TransitionSeries.Sequence layout="none">: scenes are laid over each other; leave layout out');
    const length = durationInFrames / (props.playbackRate ?? 1);
    const into = kind(before) === "transition" ? before : null;
    const after = list[i + 1];
    const out = kind(after) === "transition" ? after : null;
    const lead = into ? timing(into).getDurationInFrames({ fps }) : 0;
    const tail = out ? timing(out).getDurationInFrames({ fps }) : 0;
    for (const [t, where] of [[lead, "before"], [tail, "after"]]) {
      if (t > length) throw new Error(`<TransitionSeries>: a transition of ${t} frames ${where} a scene of ${length}; a transition can't be longer than the scenes it is between`);
    }
    // A transition between two scenes starts the second that much early.
    const start = end - (into && scenes.length ? lead : 0) + offset;
    if (kind(before) === "overlay") {
      const { durationInFrames: d, offset: shift = 0, children: over, ...more } = before.props;
      if (!Number.isInteger(d) || d <= 0) throw new Error(`<TransitionSeries.Overlay>: durationInFrames must be a whole number above 0, not ${String(d)}`);
      if (!scenes.length) throw new Error("<TransitionSeries.Overlay> goes between two scenes; there is none before this one");
      const from = start - Math.floor(d / 2) + shift;
      const last = scenes[scenes.length - 1];
      if (from < last.start || from + d > start + length) {
        throw new Error(`<TransitionSeries.Overlay>: its ${d} frames from ${from} reach out of the scenes it is between (${last.start} to ${start + length})`);
      }
      overlays.push(h(Sequence, { key: `overlay-${i}`, ...more, from, durationInFrames: d }, over));
    }
    scenes.push({ key: c.key ?? i, props, content, start, durationInFrames, length, into, out, lead, tail });
    end = start + length;
  });
  if (kind(list[list.length - 1]) === "overlay") throw new Error("<TransitionSeries.Overlay> goes between two scenes; there is none after this one");

  const present = (transition, direction, progress, duration, content) => {
    if (transition.props.motionBlur) throw new Error("<TransitionSeries.Transition motionBlur>: ngm can't blur a transition's motion yet; leave motionBlur out");
    const { component, props } = transition.props.presentation ?? slide();
    if (typeof component !== "function" && typeof component !== "object") throw new Error("<TransitionSeries.Transition>: presentation is what fade(), slide()… return, or { component, props }");
    return h(component, { passedProps: props ?? {}, presentationDirection: direction, presentationProgress: progress, presentationDurationInFrames: duration }, content);
  };
  const out = scenes.map((s) => {
    // Progress is the timing's own, before the transition and after it too
    // (a spring goes on settling), as Remotion has it.
    const entering = s.into ? timing(s.into).getProgress({ frame: frame - s.start, fps }) : 1;
    const exiting = s.out ? timing(s.out).getProgress({ frame: frame - (s.start + s.length - s.tail), fps }) : 0;
    let content = h(Progress.Provider, { value: { entering, exiting, isInTransitionSeries: true } }, s.content);
    // The presentation out of a scene is outside the one into it.
    if (s.into) content = present(s.into, "entering", entering, s.lead, content);
    if (s.out) content = present(s.out, "exiting", exiting, s.tail, content);
    return h(Sequence, { key: s.key, ...s.props, from: s.start, durationInFrames: s.durationInFrames }, content);
  });
  return h(Fragment, null, out, overlays);
}

// ---------------------------------------------------------------- presentations

const entering = (p) => p.presentationDirection === "entering";

function oneOf(who, key, value, among) {
  if (!among.includes(value)) throw new Error(`${who}: ${key} is one of ${among.map((a) => `"${a}"`).join(", ")}, not ${JSON.stringify(value)}`);
}

/** No effect: the next scene is over the last one from the start. For
 * scenes that move themselves by useTransitionProgress(). */
export const none = (props = {}) => ({ component: None, props });
const None = (p) => h(AbsoluteFill, { style: entering(p) ? p.passedProps.enterStyle : p.passedProps.exitStyle }, p.children);

/** The next scene fades in over the last one (which fades out too with
 * `shouldFadeOutExitingScene`). */
export const fade = (props = {}) => ({ component: Fade, props });
const Fade = (p) => {
  const { enterStyle, exitStyle, shouldFadeOutExitingScene = false } = p.passedProps;
  const opacity = entering(p) ? p.presentationProgress : shouldFadeOutExitingScene ? 1 - p.presentationProgress : 1;
  return h(AbsoluteFill, { style: { opacity, ...(entering(p) ? enterStyle : exitStyle) } }, p.children);
};

const SIDES = ["from-left", "from-right", "from-top", "from-bottom"];

/** The next scene pushes the last one out, from `direction`. */
export const slide = (props = {}) => {
  oneOf("slide()", "direction", props.direction ?? "from-left", SIDES);
  return { component: Slide, props };
};
const Slide = (p) => {
  const { direction = "from-left", enterStyle, exitStyle } = p.passedProps;
  const sign = direction === "from-left" || direction === "from-top" ? 1 : -1;
  // Entering, from a whole size away; exiting, away by as much as came in.
  const by = (entering(p) ? p.presentationProgress - 1 : p.presentationProgress) * sign * 100;
  const axis = direction === "from-left" || direction === "from-right" ? "X" : "Y";
  return h(AbsoluteFill, { style: { transform: `translate${axis}(${by}%)`, ...(entering(p) ? enterStyle : exitStyle) } }, p.children);
};

// An outer box with the styles given for it, and an inner one the effect is on.
const boxes = (p, inner) => {
  const { outerEnterStyle, outerExitStyle, innerEnterStyle, innerExitStyle } = p.passedProps;
  return h(AbsoluteFill, { style: entering(p) ? outerEnterStyle : outerExitStyle },
    h(AbsoluteFill, { style: { ...inner, ...(entering(p) ? innerEnterStyle : innerExitStyle) } }, p.children));
};

const CORNERS = ["from-left", "from-top-left", "from-top", "from-top-right", "from-right", "from-bottom-right", "from-bottom", "from-bottom-left"];

/** The next scene is uncovered from `direction` (a side or a corner). */
export const wipe = (props = {}) => {
  oneOf("wipe()", "direction", props.direction ?? "from-left", CORNERS);
  return { component: Wipe, props };
};
const Wipe = (p) => {
  const a = Math.min(100, Math.max(0, p.presentationProgress * 100));
  const b = 100 - a;
  // What the next scene has uncovered so far, in percent of the box; the
  // last scene is cut to the rest (measured: Remotion clips both).
  const corner = a * 2 <= 100 ? [[0, 0], [a * 2, 0], [0, a * 2]] : [[0, 0], [100, 0], [100, a * 2 - 100], [a * 2 - 100, 100], [0, 100]];
  const rest = a * 2 <= 100 ? [[a * 2, 0], [100, 0], [100, 100], [0, 100], [0, a * 2]] : [[100, a * 2 - 100], [100, 100], [a * 2 - 100, 100]];
  const flipX = (points) => points.map(([x, y]) => [100 - x, y]);
  const flipY = (points) => points.map(([x, y]) => [x, 100 - y]);
  const [shown, left] = {
    "from-left": [[[0, 0], [a, 0], [a, 100], [0, 100]], [[a, 0], [100, 0], [100, 100], [a, 100]]],
    "from-right": [[[b, 0], [100, 0], [100, 100], [b, 100]], [[0, 0], [b, 0], [b, 100], [0, 100]]],
    "from-top": [[[0, 0], [100, 0], [100, a], [0, a]], [[0, a], [100, a], [100, 100], [0, 100]]],
    "from-bottom": [[[0, b], [100, b], [100, 100], [0, 100]], [[0, 0], [100, 0], [100, b], [0, b]]],
    "from-top-left": [corner, rest],
    "from-top-right": [flipX(corner), flipX(rest)],
    "from-bottom-right": [flipY(flipX(corner)), flipY(flipX(rest))],
    "from-bottom-left": [flipY(corner), flipY(rest)],
  }[p.passedProps.direction ?? "from-left"];
  return boxes(p, { clipPath: `polygon(${(entering(p) ? shown : left).map(([x, y]) => `${x}% ${y}%`).join(", ")})` });
};

/** The last scene turns over and the next is on its back, seen from
 * `perspective` away. */
export const flip = (props = {}) => {
  oneOf("flip()", "direction", props.direction ?? "from-left", SIDES);
  return { component: Flip, props };
};
const Flip = (p) => {
  const { direction = "from-left", perspective = 1000 } = p.passedProps;
  const sign = direction === "from-left" || direction === "from-bottom" ? 1 : -1;
  const turn = (entering(p) ? p.presentationProgress - 1 : p.presentationProgress) * sign * 180;
  const axis = direction === "from-left" || direction === "from-right" ? "Y" : "X";
  const { outerEnterStyle, outerExitStyle, innerEnterStyle, innerExitStyle } = p.passedProps;
  return h(AbsoluteFill, { style: { perspective, ...(entering(p) ? outerEnterStyle : outerExitStyle) } },
    h(AbsoluteFill, { style: { transform: `rotate${axis}(${turn}deg)`, backfaceVisibility: "hidden", WebkitBackfaceVisibility: "hidden", ...(entering(p) ? innerEnterStyle : innerExitStyle) } }, p.children));
};

const sized = (who, props) => {
  positive(who, "width", props?.width);
  positive(who, "height", props?.height);
};

/** The next scene is uncovered as by a clock's hand, from twelve round. */
export const clockWipe = (props) => {
  sized("clockWipe({ width, height })", props);
  return { component: ClockWipe, props };
};
const ClockWipe = (p) => {
  if (!entering(p)) return boxes(p, undefined);
  const { width, height } = p.passedProps;
  const [cx, cy, r] = [width / 2, height / 2, Math.hypot(width, height) / 2];
  const t = Math.min(1, Math.max(0, p.presentationProgress));
  const at = (turn) => `${cx + r * Math.sin(turn * 2 * Math.PI)} ${cy - r * Math.cos(turn * 2 * Math.PI)}`;
  // Two arcs at most half a turn each, so the whole turn is a whole circle.
  const path = t <= 0 ? "M 0 0" : `M ${cx} ${cy} L ${at(0)} A ${r} ${r} 0 0 1 ${at(t / 2)} A ${r} ${r} 0 0 1 ${at(t)} Z`;
  return boxes(p, { clipPath: `path("${path}")` });
};

/** The next scene is uncovered in a circle growing from the middle. */
export const iris = (props) => {
  sized("iris({ width, height })", props);
  return { component: Iris, props };
};
const Iris = (p) => {
  if (!entering(p)) return boxes(p, undefined);
  const { width, height } = p.passedProps;
  const r = Math.max(0, p.presentationProgress) * Math.hypot(width, height) / 2;
  return boxes(p, { clipPath: `circle(${r}px at ${width / 2}px ${height / 2}px)` });
};
