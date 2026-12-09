// The React authoring API: frames, sequences, timing helpers. Names and
// behavior follow the conventions Remotion made common, so components move
// between the two with their imports changed.

import { createContext, createElement as h, Fragment, useContext, useEffect } from "react";
import { VideoFrameImage } from "./canvas.js";

// ---------------------------------------------------------------- context

/** What a component sees: the composition, and the frame relative to the
 * innermost Sequence. */
export const TimelineContext = createContext(null);

function useTimeline() {
  const timeline = useContext(TimelineContext);
  if (!timeline) throw new Error("useCurrentFrame() and useVideoConfig() work only inside a composition");
  return timeline;
}

/** The current frame, counted from the start of the enclosing Sequence. */
export const useCurrentFrame = () => useTimeline().frame;

/** The composition: width, height, fps, durationInFrames, id, props. */
export const useVideoConfig = () => useTimeline().config;

/** Rendering is never scaled. */
export const useCurrentScale = () => 1;

// ---------------------------------------------------------------- layout

const fill = {
  position: "absolute",
  top: 0,
  left: 0,
  right: 0,
  bottom: 0,
  width: "100%",
  height: "100%",
  display: "flex",
  flexDirection: "column",
};

/** A box covering its parent, laying its children out in a column. */
export function AbsoluteFill({ style, children, ...rest }) {
  return h("div", { ...rest, style: { ...fill, ...style } }, children);
}

// ---------------------------------------------------------------- time

function shifted(timeline, from, durationInFrames) {
  return {
    ...timeline,
    frame: timeline.frame - from,
    config: durationInFrames === Infinity ? timeline.config : { ...timeline.config, durationInFrames },
  };
}

/**
 * Children from frame `from` for `durationInFrames` frames, seeing their
 * own frames counted from 0. Laid out over the whole parent unless
 * `layout` is "none".
 */
export function Sequence({ from = 0, durationInFrames = Infinity, layout = "absolute-fill", style, children, name: _name, ...rest }) {
  const timeline = useTimeline();
  const local = timeline.frame - from;
  if (local < 0 || local >= durationInFrames) return null;
  const inner = h(TimelineContext.Provider, { value: shifted(timeline, from, durationInFrames) }, children);
  return layout === "none" ? inner : h(AbsoluteFill, { ...rest, style }, inner);
}

/** Children shown one after another, each for its `durationInFrames`. */
export function Series({ children }) {
  const out = [];
  let from = 0;
  const list = [];
  const collect = (c) => {
    if (Array.isArray(c)) c.forEach(collect);
    else if (c && c.type === Fragment) collect(c.props.children);
    else if (c) list.push(c);
  };
  collect(children);
  list.forEach((child, i) => {
    if (child.type !== SeriesSequence) throw new Error("<Series> takes only <Series.Sequence> children");
    const { durationInFrames, offset = 0, ...props } = child.props;
    if (durationInFrames === undefined) throw new Error("<Series.Sequence> needs durationInFrames");
    from += offset;
    out.push(h(Sequence, { key: child.key ?? i, ...props, from, durationInFrames }));
    from += durationInFrames;
  });
  return h(Fragment, null, out);
}

function SeriesSequence() {
  throw new Error("<Series.Sequence> must be a direct child of <Series>");
}
Series.Sequence = SeriesSequence;

/** Children repeated every `durationInFrames`, `times` times. */
export function Loop({ durationInFrames, times = Infinity, layout = "absolute-fill", style, children }) {
  const timeline = useTimeline();
  const iteration = Math.floor(timeline.frame / durationInFrames);
  if (iteration < 0 || iteration >= times) return null;
  return h(Sequence, { from: iteration * durationInFrames, durationInFrames, layout, style }, children);
}

/** Children held at `frame`. */
export function Freeze({ frame, active = true, children }) {
  const timeline = useTimeline();
  const on = typeof active === "function" ? active(timeline.frame) : active;
  if (!on) return children;
  return h(TimelineContext.Provider, { value: { ...timeline, frame } }, children);
}

// ---------------------------------------------------------------- media

/** A file in the project's public/ folder. */
export const staticFile = (path) => "ngm-static:" + String(path).replace(/^\/+/, "");

export function Img({ src, style, ...rest }) {
  if (!src) throw new Error("<Img> needs src");
  return h("img", { ...rest, src, style });
}

// ---------------------------------------------------------------- media

const mediaInfos = new Map();
/** What a media file holds: { duration (s), width, height, fps }. */
export const getMediaInfo = (src) => {
  const key = String(src);
  let info = mediaInfos.get(key);
  if (!info) {
    info = JSON.parse(globalThis.__ngm_media_info(key));
    mediaInfos.set(key, info);
  }
  return info;
};

// Where in the file a media element is at this frame, and how loud: the
// host draws a video's frame at that time and mixes the sound from it.
function useMedia(kind, props) {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const { src, volume = 1, playbackRate = 1, muted = false, loop = false, loopVolumeCurveBehavior = "repeat" } = props;
  if (!src) throw new Error(`<${kind}> needs src`);
  if (frame < 0) return null;
  const start = props.trimBefore ?? props.startFrom ?? 0;
  const end = props.trimAfter ?? props.endAt;
  // How many of the video's frames it plays, in its own frames.
  let length = end !== undefined ? (end - start) / playbackRate : undefined;
  let f = frame;
  if (loop) {
    length ??= Math.floor((getMediaInfo(src).duration * fps - start) / playbackRate);
    if (length > 0) f = frame % length;
  } else if (length !== undefined && frame >= length) {
    return null;
  }
  const time = (start + f * playbackRate) / fps;
  const at = loop && loopVolumeCurveBehavior === "repeat" ? f : frame;
  const v = muted ? 0 : typeof volume === "function" ? volume(at) : volume;
  return { src, "data-ngm-time": time, "data-ngm-volume": Math.max(0, Number(v) || 0), "data-ngm-rate": playbackRate };
}

const MEDIA_PROPS = ["src", "volume", "playbackRate", "muted", "loop", "loopVolumeCurveBehavior", "trimBefore", "trimAfter", "startFrom", "endAt",
  "toneFrequency", "acceptableTimeShiftInSeconds", "onError", "onVideoFrame", "delayRenderTimeoutInMilliseconds", "delayRenderRetries",
  "transparent", "toneMapped", "pauseWhenBuffering", "showInTimeline", "audioStreamIndex", "useWebAudioApi", "allowAmplificationDuringRender",
  "crossOrigin", "name", "stack", "imageFormat", "onAutoPlayError", "_remotionInternalNativeLoopPassed"];

const own = (props) => {
  const out = {};
  for (const [k, v] of Object.entries(props)) if (!MEDIA_PROPS.includes(k)) out[k] = v;
  return out;
};

/** Sound from a file, mixed into the video's soundtrack. */
export function Audio(props) {
  const m = useMedia("Audio", props);
  return m && h("audio", m);
}

/** A video file's frames, drawn like an <img> (object-fit applies), and its sound. */
export function Video(props) {
  const m = useMedia("Video", props);
  useVideoFrame(props, m, "browser");
  return m && h("video", { ...own(props), ...m });
}

/** As <Video>, its frames made RGB as Remotion's own process makes them
 * (Chromium's <video> does it differently). */
export function OffthreadVideo(props) {
  const m = useMedia("OffthreadVideo", props);
  useVideoFrame(props, m, "offthread");
  return m && h("video", { ...own(props), ...m, "data-ngm-decode": "offthread" });
}

/**
 * `onVideoFrame`: called once the frame shown is ready, with it as a
 * picture a canvas's `drawImage` takes (Remotion's is an <img> for
 * <OffthreadVideo>, the <video> for <Video>).
 */
function useVideoFrame(props, m, decode) {
  const call = props.onVideoFrame;
  const time = m?.["data-ngm-time"];
  useEffect(() => {
    if (typeof call !== "function" || time === undefined) return;
    const t = setTimeout(() => call(new VideoFrameImage(props.src, time, decode)), 0);
    return () => clearTimeout(t);
  }, [call, props.src, time, decode]);
}

export const Html5Video = Video;
export const Html5Audio = Audio;

// ---------------------------------------------------------------- props and loading

let inputProps = {};
export const setInputProps = (props) => {
  inputProps = props ?? {};
};
export const getInputProps = () => inputProps;

// Frames are drawn synchronously; there is nothing to wait for (yet).
// delayRender(): a frame isn't drawn while a handle is open. The host runs
// the work that is waiting (promise callbacks, then timers, in virtual time)
// until every handle is continued; one never continued is an error.
let handles = 0;
const open = new Map();
let cancelled = null;
export const delayRender = (label) => {
  const h = ++handles;
  open.set(h, label ? String(label) : `delayRender() #${h}`);
  return h;
};
export const continueRender = (h) => {
  open.delete(h);
};
export const cancelRender = (error) => {
  cancelled ??= error instanceof Error ? error : new Error(String(error));
  throw cancelled;
};
/** The same three as a hook, as Remotion 4.0.311 has them. */
export const useDelayRender = () => ({ delayRender, continueRender, cancelRender });

// Where the code runs: in a render.
const environment = Object.freeze({ isStudio: false, isRendering: true, isPlayer: false, isReadOnlyStudio: false, isClientSideRendering: false });
export const getRemotionEnvironment = () => environment;
export const useRemotionEnvironment = () => environment;

/** prefetch(): files are read when a frame needs them, so a URL stands for itself. */
export const prefetch = (src) => ({ free() {}, waitUntilDone: () => Promise.resolve(String(src)) });

/** The labels of the handles still open; throws what cancelRender() was given. */
export const pendingRenders = () => {
  if (cancelled) {
    const e = cancelled;
    cancelled = null;
    throw e;
  }
  return [...open.values()];
};

// ---------------------------------------------------------------- interpolation

function extrapolate(value, edge, mode, inputEdge) {
  switch (mode) {
    case "clamp":
      return { done: true, value: edge };
    case "identity":
      return { done: true, value: inputEdge };
    default:
      return { done: false, value };
  }
}

/**
 * Maps `input` through `inputRange` (increasing) onto `outputRange`, piece
 * by piece. Past the ends it extends the nearest piece, unless
 * extrapolateLeft / extrapolateRight say "clamp", "identity" or "wrap".
 */
export function interpolate(input, inputRange, outputRange, options = {}) {
  if (inputRange.length !== outputRange.length) throw new Error("interpolate: inputRange and outputRange differ in length");
  if (inputRange.length < 2) throw new Error("interpolate: give at least two points");
  for (let i = 1; i < inputRange.length; i++) {
    if (!(inputRange[i] > inputRange[i - 1])) throw new Error("interpolate: inputRange must be strictly increasing");
  }
  const { easing = (u) => u, extrapolateLeft = "extend", extrapolateRight = "extend" } = options;
  let x = input;
  const first = inputRange[0];
  const last = inputRange[inputRange.length - 1];
  if (extrapolateLeft === "wrap" && x < first) x = first + ((((x - first) % (last - first)) + (last - first)) % (last - first));
  if (extrapolateRight === "wrap" && x > last) x = first + ((x - first) % (last - first));
  let i = 1;
  while (i < inputRange.length - 1 && x > inputRange[i]) i++;
  const [a, b] = [inputRange[i - 1], inputRange[i]];
  const [va, vb] = [outputRange[i - 1], outputRange[i]];
  if (x < first) {
    const e = extrapolate(x, outputRange[0], extrapolateLeft, x);
    if (e.done) return e.value;
  }
  if (x > last) {
    const e = extrapolate(x, outputRange[outputRange.length - 1], extrapolateRight, x);
    if (e.done) return e.value;
  }
  let u = (x - a) / (b - a);
  // Easing applies within the range; past it the piece extends linearly.
  if (u >= 0 && u <= 1) u = easing(u);
  return va + (vb - va) * u;
}

// Colors for interpolateColors: hex, rgb(), rgba(), hsl(), hsla() and names.
const NAMED = {
  transparent: [0, 0, 0, 0], black: [0, 0, 0, 1], white: [255, 255, 255, 1], red: [255, 0, 0, 1],
  green: [0, 128, 0, 1], blue: [0, 0, 255, 1], yellow: [255, 255, 0, 1], cyan: [0, 255, 255, 1],
  magenta: [255, 0, 255, 1], gray: [128, 128, 128, 1], grey: [128, 128, 128, 1], orange: [255, 165, 0, 1],
  purple: [128, 0, 128, 1], pink: [255, 192, 203, 1],
};

function hsl(hue, s, l) {
  const k = (n) => (n + hue / 30) % 12;
  const a = s * Math.min(l, 1 - l);
  const f = (n) => l - a * Math.max(-1, Math.min(k(n) - 3, 9 - k(n), 1));
  return [f(0) * 255, f(8) * 255, f(4) * 255];
}

function parseColor(color) {
  const c = String(color).trim().toLowerCase();
  if (NAMED[c]) return NAMED[c];
  if (c[0] === "#") {
    let hex = c.slice(1);
    if (hex.length === 3 || hex.length === 4) hex = [...hex].map((x) => x + x).join("");
    const n = (i) => parseInt(hex.slice(i, i + 2), 16);
    if (hex.length === 6) return [n(0), n(2), n(4), 1];
    if (hex.length === 8) return [n(0), n(2), n(4), n(6) / 255];
  }
  const m = c.match(/^(rgba?|hsla?)\(([^)]*)\)$/);
  if (m) {
    const parts = m[2].split(/[\s,/]+/).filter(Boolean);
    const num = (p, scale) => (p.endsWith("%") ? (parseFloat(p) / 100) * scale : parseFloat(p));
    const alpha = parts[3] === undefined ? 1 : num(parts[3], 1);
    if (m[1].startsWith("rgb")) return [num(parts[0], 255), num(parts[1], 255), num(parts[2], 255), alpha];
    return [...hsl(parseFloat(parts[0]), num(parts[1], 1), num(parts[2], 1)), alpha];
  }
  throw new Error(`interpolateColors: can't read the color ${color}`);
}

/** Like interpolate, between colors; returns "rgba(r, g, b, a)". */
export function interpolateColors(input, inputRange, outputRange) {
  const colors = outputRange.map(parseColor);
  const channel = (k) => interpolate(input, inputRange, colors.map((c) => c[k]), { extrapolateLeft: "clamp", extrapolateRight: "clamp" });
  const [r, g, b] = [0, 1, 2].map((k) => Math.round(channel(k)));
  const a = Math.round(channel(3) * 1000) / 1000;
  return `rgba(${r}, ${g}, ${b}, ${a})`;
}

// ---------------------------------------------------------------- easing

function bezier(x1, y1, x2, y2) {
  const a = (p1, p2) => 1 - 3 * p2 + 3 * p1;
  const b = (p1, p2) => 3 * p2 - 6 * p1;
  const c = (p1) => 3 * p1;
  const at = (t, p1, p2) => ((a(p1, p2) * t + b(p1, p2)) * t + c(p1)) * t;
  const slope = (t, p1, p2) => 3 * a(p1, p2) * t * t + 2 * b(p1, p2) * t + c(p1);
  return (x) => {
    if (x <= 0) return 0;
    if (x >= 1) return 1;
    let t = x;
    for (let i = 0; i < 8; i++) {
      const s = slope(t, x1, x2);
      if (Math.abs(s) < 1e-6) break;
      t -= (at(t, x1, x2) - x) / s;
    }
    let lo = 0;
    let hi = 1;
    for (let i = 0; i < 30 && Math.abs(at(t, x1, x2) - x) > 1e-7; i++) {
      if (at(t, x1, x2) < x) lo = t;
      else hi = t;
      t = (lo + hi) / 2;
    }
    return at(t, y1, y2);
  };
}

/** Easing curves; combine with Easing.in, Easing.out, Easing.inOut. */
export const Easing = {
  step0: (n) => (n > 0 ? 1 : 0),
  step1: (n) => (n >= 1 ? 1 : 0),
  linear: (t) => t,
  ease: bezier(0.42, 0, 1, 1),
  quad: (t) => t * t,
  cubic: (t) => t * t * t,
  poly: (n) => (t) => t ** n,
  sin: (t) => 1 - Math.cos((t * Math.PI) / 2),
  circle: (t) => 1 - Math.sqrt(1 - t * t),
  exp: (t) => 2 ** (10 * (t - 1)),
  elastic: (bounciness = 1) => {
    const p = bounciness * Math.PI;
    return (t) => 1 - Math.cos((t * Math.PI) / 2) ** 3 * Math.cos(t * p);
  },
  back: (s = 1.70158) => (t) => t * t * ((s + 1) * t - s),
  bounce: (t) => {
    if (t < 1 / 2.75) return 7.5625 * t * t;
    if (t < 2 / 2.75) return 7.5625 * (t -= 1.5 / 2.75) * t + 0.75;
    if (t < 2.5 / 2.75) return 7.5625 * (t -= 2.25 / 2.75) * t + 0.9375;
    return 7.5625 * (t -= 2.625 / 2.75) * t + 0.984375;
  },
  bezier,
  in: (easing) => easing,
  out: (easing) => (t) => 1 - easing(1 - t),
  inOut: (easing) => (t) => (t < 0.5 ? easing(t * 2) / 2 : 1 - easing((1 - t) * 2) / 2),
};

// ---------------------------------------------------------------- springs

const SPRING = { damping: 10, mass: 1, stiffness: 100, overshootClamping: false };

/** A damped spring released from 0 toward 1, `t` seconds later. */
function springAt(t, { damping, mass, stiffness }) {
  if (t <= 0) return 0;
  const w0 = Math.sqrt(stiffness / mass);
  const zeta = damping / (2 * Math.sqrt(stiffness * mass));
  if (zeta < 1) {
    const wd = w0 * Math.sqrt(1 - zeta * zeta);
    return 1 - Math.exp(-zeta * w0 * t) * (Math.cos(wd * t) + ((zeta * w0) / wd) * Math.sin(wd * t));
  }
  // From critical damping up, Remotion's spring moves as a critically
  // damped one: more damping doesn't slow it (measured against Remotion's
  // render, bench/remotion; `damping: 200` is the usual no-bounce spring).
  return 1 - Math.exp(-w0 * t) * (1 + w0 * t);
}

/** Frames until a spring stays within `threshold` of where it ends. */
export function measureSpring({ fps, config = {}, threshold = 0.005 }) {
  const c = { ...SPRING, ...config };
  let last = 0;
  const limit = fps * 600;
  for (let f = 0, calm = 0; f < limit && calm < fps * 2; f++) {
    if (Math.abs(1 - springAt(f / fps, c)) >= threshold) {
      last = f;
      calm = 0;
    } else calm++;
  }
  return last + 1;
}

/**
 * A spring's value at `frame`: from `from` (0) toward `to` (1). With
 * durationInFrames it is stretched to settle in that many frames; `delay`
 * holds it back; `reverse` plays it backward.
 */
export function spring({ frame, fps, config = {}, from = 0, to = 1, durationInFrames, durationRestThreshold, delay = 0, reverse = false }) {
  if (fps === undefined) throw new Error("spring: fps is required (from useVideoConfig())");
  if (frame === undefined) throw new Error("spring: frame is required");
  const c = { ...SPRING, ...config };
  let f = frame - delay;
  let scale = 1;
  if (durationInFrames !== undefined) {
    const natural = measureSpring({ fps, config: c, threshold: durationRestThreshold });
    scale = natural / durationInFrames;
  }
  if (reverse) f = (durationInFrames ?? measureSpring({ fps, config: c, threshold: durationRestThreshold })) - f;
  let u = springAt((f * scale) / fps, c);
  if (c.overshootClamping) u = Math.min(u, 1);
  return from + (to - from) * u;
}

// ---------------------------------------------------------------- random

function mulberry32(seed) {
  let t = (seed + 0x6d2b79f5) | 0;
  t = Math.imul(t ^ (t >>> 15), t | 1);
  t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
}

function hashString(s) {
  let hash = 0;
  for (let i = 0; i < s.length; i++) hash = ((hash << 5) - hash + s.charCodeAt(i)) | 0;
  return hash;
}

/** A repeatable number in [0, 1) for `seed` (a string or a number). */
export function random(seed) {
  if (seed === null || seed === undefined) throw new Error("random: give a seed; frames must be repeatable");
  if (typeof seed === "number") return mulberry32(Math.floor(seed * 10000000000) | 0);
  return mulberry32(hashString(String(seed)));
}
