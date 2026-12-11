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

/**
 * Where CSS animations under it start their clock: an element of no box,
 * which host.js leaves out of the page, stamping its time (the frame its
 * children see, in seconds) on the elements in it.
 */
export const CLOCK = "ngm:clock";

/** `element`, on the clock of `timeline`. */
export const clocked = (timeline, element) => h(CLOCK, { time: timeline.frame / timeline.config.fps }, element);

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

const Fill = ({ style, children, ...rest }) => h("div", { ...rest, style: { ...fill, ...style } }, children);

// A Sequence's box is an AbsoluteFill without its direction (measured:
// two boxes straight in a <Sequence> stand side by side, and
// `justifyContent` moves them across): a flex row.
const { flexDirection: _column, ...across } = fill;
const Across = ({ style, children, ...rest }) => h("div", { ...rest, style: { ...across, ...style } }, children);

/** A box covering its parent, laying its children out in a column. It
 * takes the timing props, as a Sequence does. */
export function AbsoluteFill(props) {
  const [timing, crop, { style, children, ...rest }] = split(props);
  const wrap = useTimed(timing, null, "<AbsoluteFill>");
  return wrap && wrap(h(Fill, { ...rest, style: cropped(style, crop) }, children));
}

// ---------------------------------------------------------------- time

// The timing props every component on the timeline takes, and those that
// are only for Remotion's Studio (taken, and nothing done with them).
const TIMING = ["from", "durationInFrames", "trimBefore", "playbackRate", "loop", "freeze", "hidden"];
const STUDIO = ["name", "showInTimeline", "premountFor", "postmountFor", "styleWhilePremounted", "styleWhilePostmounted", "stack", "refForOutline", "outlineRef"];
const CROP = ["cropLeft", "cropRight", "cropTop", "cropBottom"];

/** Props as [timing, crop, the rest]. */
function split(props) {
  const [timing, crop, rest] = [{}, {}, {}];
  for (const k in props) {
    if (TIMING.includes(k)) timing[k] = props[k];
    else if (CROP.includes(k)) crop[k] = props[k];
    else if (!STUDIO.includes(k)) rest[k] = props[k];
  }
  return [timing, crop, rest];
}

/**
 * What the children of something with timing props see: null when it
 * isn't shown at this frame. Their frame is
 * trimBefore + (frame - from) * playbackRate, within durationInFrames of
 * their own frames (again and again with `loop`), or `freeze`.
 */
function timed(timeline, timing, size, who) {
  const { from = 0, durationInFrames = Infinity, trimBefore = 0, playbackRate = 1, loop = false, freeze, hidden = false } = timing;
  if (hidden) return null;
  for (const [key, value] of [["from", from], ["trimBefore", trimBefore]]) {
    if (typeof value !== "number" || !Number.isFinite(value)) throw new Error(`${who}: ${key} must be a number, not ${String(value)}`);
  }
  if (typeof durationInFrames !== "number" || !(durationInFrames > 0)) throw new Error(`${who}: durationInFrames must be a number above 0, not ${String(durationInFrames)}`);
  if (typeof playbackRate !== "number" || !(playbackRate > 0) || !Number.isFinite(playbackRate)) throw new Error(`${who}: playbackRate must be a number above 0, not ${String(playbackRate)}`);
  if (loop && durationInFrames === Infinity) throw new Error(`${who}: loop needs durationInFrames, the length that repeats`);
  const local = timeline.frame - from;
  if (local < 0) return null;
  let played = local * playbackRate;
  if (loop) played %= durationInFrames;
  else if (played >= durationInFrames) return null;
  const frozen = freeze !== null && freeze !== undefined;
  const sized = size && (size.width !== undefined || size.height !== undefined);
  if (from === 0 && durationInFrames === Infinity && trimBefore === 0 && playbackRate === 1 && !frozen && !sized) return timeline;
  const config = { ...timeline.config };
  if (durationInFrames !== Infinity) config.durationInFrames = durationInFrames;
  if (sized && size.width !== undefined) config.width = size.width;
  if (sized && size.height !== undefined) config.height = size.height;
  // Measured: a freeze holds the frame around the element (kept within
  // the composition's, see `held`), and the children's follows from it.
  const frame = frozen ? trimBefore + (held(timeline, from + (freeze - trimBefore) / playbackRate) - from) * playbackRate : trimBefore + played;
  return { ...timeline, frame, rate: (timeline.rate ?? 1) * playbackRate, config };
}

/**
 * A frame to freeze at, as Remotion takes it: no earlier than the
 * composition's first frame and no later than its last, counted where the
 * freeze is (in a 60-frame video `freeze={70}` is 59, and 49 on a
 * sequence starting at 10, whatever sequences are around it).
 */
const held = (timeline, frame) => Math.min(Math.max(frame, 0), timeline.last ?? Infinity);

/**
 * `timed` for a component: null when it isn't shown at this frame, else
 * what wraps its element so that its children see their own frames.
 * Outside a composition only what has no timing props can be.
 */
function useTimed(timing, size, who) {
  const timeline = useContext(TimelineContext);
  let any = size && (size.width !== undefined || size.height !== undefined);
  for (const _ in timing) any = true;
  if (!any) return same;
  if (!timeline) throw new Error(`${who} with timing props works only inside a composition`);
  const inner = timed(timeline, timing, size, who);
  if (!inner) return null;
  return inner === timeline ? same : (element) => h(TimelineContext.Provider, { value: inner }, clocked(inner, element));
}

const same = (element) => element;

/**
 * A style cut by the crop props, each a share of the box from its edge
 * (0 to 1; two that overlap meet halfway), with the style's own corner
 * radii.
 */
function cropped(style, crop) {
  let [l, r, t, b] = CROP.map((k) => Math.min(1, Math.max(0, Number(crop[k]) || 0)));
  if (!l && !r && !t && !b) return style;
  if (l + r > 1) [l, r] = [(l + 1 - r) / 2, (r + 1 - l) / 2];
  if (t + b > 1) [t, b] = [(t + 1 - b) / 2, (b + 1 - t) / 2];
  const px = (v) => (typeof v === "number" ? `${v}px` : v);
  const corners = ["borderTopLeftRadius", "borderTopRightRadius", "borderBottomRightRadius", "borderBottomLeftRadius"].map((k) => style?.[k]);
  let round = "";
  if (corners.some((c) => c !== undefined)) round = ` round ${corners.map((c) => px(c ?? style?.borderRadius ?? 0)).join(" ")}`;
  else if (style?.borderRadius !== undefined) round = ` round ${px(style.borderRadius)}`;
  return { ...style, clipPath: `inset(${t * 100}% ${r * 100}% ${b * 100}% ${l * 100}%${round})` };
}

/**
 * Children from frame `from` for `durationInFrames` frames, seeing their
 * own frames counted from 0 (or `trimBefore`, at `playbackRate`). Laid out
 * over the whole parent unless `layout` is "none".
 */
export function Sequence(props) {
  const [timing, crop, { layout = "absolute-fill", width, height, style, children, ...rest }] = split(props);
  const wrap = useTimed(timing, { width, height }, "<Sequence>");
  if (!wrap) return null;
  if (layout === "none") return wrap(children);
  const sized = width === undefined && height === undefined ? style : { ...(width !== undefined && { width }), ...(height !== undefined && { height }), ...style };
  return h(Across, { ...rest, style: cropped(sized, crop) }, wrap(children));
}

/**
 * Children on one row of Remotion's Studio's timeline: no element of its
 * own. It takes the timing props; `width` and `height` are what
 * useVideoConfig() gives inside.
 */
export function Track(props) {
  const [timing, , { width, height, children }] = split(props);
  const wrap = useTimed(timing, { width, height }, "<Track>");
  return wrap && wrap(children);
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
  if (typeof frame !== "number" || !Number.isFinite(frame)) throw new Error(`<Freeze>: frame must be a number, not ${String(frame)}`);
  const value = { ...timeline, frame: held(timeline, frame) };
  return h(TimelineContext.Provider, { value }, clocked(value, children));
}

// ---------------------------------------------------------------- media

/** A file in the project's public/ folder. */
export const staticFile = (path) => "ngm-static:" + String(path).replace(/^\/+/, "");

export function Img(props) {
  const [timing, crop, { src, style, ...rest }] = split(props);
  if (!src) throw new Error("<Img> needs src");
  const wrap = useTimed(timing, null, "<Img>");
  return wrap && wrap(h("img", { ...rest, src, style: cropped(style, crop) }));
}

// ---------------------------------------------------------------- interactive

const HTML = ["a", "article", "aside", "button", "code", "div", "em", "footer", "h1", "h2", "h3", "h4", "h5", "h6", "header", "label", "li", "main", "nav",
  "ol", "p", "pre", "section", "small", "span", "strong", "ul"];
const SVG = ["circle", "ellipse", "g", "line", "path", "rect", "svg", "text"];

// A schema is what Remotion's Studio shows controls for; ngm renders, so
// the fragments only name their fields.
const fields = (type, ...keys) => Object.fromEntries(keys.map((k) => [k, { type }]));
const timingFields = { ...fields("number", "durationInFrames", "from", "trimBefore", "playbackRate", "freeze"), ...fields("boolean", "hidden", "showInTimeline"), ...fields("string", "name") };
const transformFields = { "style.transformOrigin": { type: "transform-origin" }, "style.translate": { type: "translate" }, "style.scale": { type: "scale" }, "style.rotate": { type: "rotation-css" }, "style.opacity": { type: "number" } };
const cropFields = fields("number", ...CROP);
const backgroundFields = fields("color", "style.backgroundColor");
const borderFields = { ...fields("number", "style.borderWidth"), ...fields("string", "style.borderStyle"), ...fields("color", "style.borderColor") };
const radiusFields = fields("number", "style.borderRadius", "style.borderTopLeftRadius", "style.borderTopRightRadius", "style.borderBottomRightRadius", "style.borderBottomLeftRadius");

/**
 * Remotion's `Interactive`: HTML and SVG elements (`Interactive.Div`,
 * `Interactive.Path`…) and components (`Interactive.create()`) that its
 * Studio can edit. Rendered, each is the element or component itself,
 * with the timing and crop props.
 */
export const Interactive = {
  baseSchema: timingFields,
  transformSchema: transformFields,
  cropSchema: cropFields,
  textSchema: {
    ...fields("color", "style.color"), ...fields("font-family", "style.fontFamily"), ...fields("number", "style.fontSize", "style.lineHeight", "style.letterSpacing"),
    ...fields("font-weight", "style.fontWeight"), ...fields("string", "style.fontStyle", "style.textAlign"),
  },
  childrenSchema: { children: { type: "string", default: "" } },
  backgroundSchema: backgroundFields,
  borderSchema: borderFields,
  borderRadiusSchema: radiusFields,
  svgPaintSchema: { ...fields("color", "fill", "stroke", "color"), ...fields("number", "strokeWidth") },
  svgStrokeSchema: { ...fields("color", "stroke", "color"), ...fields("number", "strokeWidth") },
  premountSchema: fields("number", "premountFor", "postmountFor"),
  sequenceSchema: { ...timingFields, ...fields("string", "layout"), ...cropFields, ...transformFields, ...backgroundFields, ...borderFields, ...radiusFields },
  captionsSchema: { captions: { type: "remotion-captions" } },

  /**
   * A component with the timing and crop props. With layout "none" its
   * `style` (cut by the crop) goes to the component, which puts it on its
   * root; with "absolute-fill" it is in a box over the whole parent that
   * clips (a Sequence's box: a flex row), and the style is the box's.
   */
  create(options) {
    const { Component, componentName, layout = "none" } = options ?? {};
    if (typeof Component !== "function" && (typeof Component !== "object" || Component === null)) throw new Error("Interactive.create() takes { Component }: the component to wrap");
    if (layout !== "none" && layout !== "absolute-fill") throw new Error(`Interactive.create(): layout is "none" or "absolute-fill", not ${JSON.stringify(layout)}`);
    const name = componentName ?? (String(Component.displayName ?? Component.name ?? "").replace(/Inner$/, "") || "Component");
    const Created = (props) => {
      const [timing, crop, own] = split(props);
      if (layout === "none") {
        const wrap = useTimed(timing, null, `<${name}>`);
        const style = cropped(own.style, crop);
        return wrap && wrap(h(Component, style === own.style ? own : { ...own, style }));
      }
      // Measured: the box takes style, width and height (which are the
      // config's inside); everything else is the component's, className too.
      const { style, width, height, ref, ...inner } = own;
      const wrap = useTimed(timing, { width, height }, `<${name}>`);
      const sized = { overflow: "hidden", ...(width !== undefined && { width }), ...(height !== undefined && { height }), ...style };
      return wrap && h(Across, { ref, style: cropped(sized, crop) }, wrap(h(Component, inner)));
    };
    Created.displayName = name;
    return Created;
  },

  withSchema() {
    throw new Error("Interactive.withSchema() is deprecated in Remotion and ngm doesn't have it: use Interactive.create({ Component, schema })");
  },
};

for (const tag of [...HTML, ...SVG]) {
  const name = tag[0].toUpperCase() + tag.slice(1);
  const Element = (props) => {
    const [timing, crop, { style, children, ...rest }] = split(props);
    const wrap = useTimed(timing, null, `<Interactive.${name}>`);
    const cut = cropped(style, crop);
    return wrap && wrap(h(tag, cut === undefined ? rest : { ...rest, style: cut }, children));
  };
  Element.displayName = `Interactive.${name}`;
  Interactive[name] = Element;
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
  const timeline = useTimeline();
  const { fps } = timeline.config;
  const { src, volume = 1, playbackRate = 1, muted = false, loop = false, loopVolumeCurveBehavior = "repeat", from = 0, durationInFrames, hidden = false } = props;
  if (!src) throw new Error(`<${kind}> needs src`);
  if (props.freeze !== undefined && props.freeze !== null) throw new Error(`<${kind}>: freeze isn't taken on media; put it in <Freeze frame={...}> instead`);
  if (typeof from !== "number" || !Number.isFinite(from)) throw new Error(`<${kind}>: from must be a number, not ${String(from)}`);
  if (hidden) return null;
  // As on any element (`timed`): `from` is where it starts in the
  // timeline around it, `durationInFrames` how many of its own frames
  // play from `trimBefore` on, which is what `trimAfter` says.
  const frame = timeline.frame - from;
  if (frame < 0) return null;
  const start = props.trimBefore ?? props.startFrom ?? 0;
  let end = props.trimAfter ?? props.endAt;
  if (durationInFrames !== undefined) {
    if (typeof durationInFrames !== "number" || !(durationInFrames > 0)) throw new Error(`<${kind}>: durationInFrames must be a number above 0, not ${String(durationInFrames)}`);
    if (end !== undefined) throw new Error(`<${kind}>: durationInFrames and trimAfter both say where it ends; give one`);
    if (durationInFrames !== Infinity) end = start + durationInFrames;
  }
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
  // A sequence around it that plays faster plays its sound faster too.
  const rate = playbackRate * (timeline.rate ?? 1);
  return { src, "data-ngm-time": time, "data-ngm-volume": Math.max(0, Number(v) || 0), "data-ngm-rate": rate };
}

const MEDIA_PROPS = ["src", "from", "durationInFrames", "hidden", "freeze", "volume", "playbackRate", "muted", "loop", "loopVolumeCurveBehavior", "trimBefore", "trimAfter", "startFrom", "endAt",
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

const ANGLES = ["deg", "rad", "grad", "turn"];
const ORIGIN_X = { left: 0, center: 50, right: 100 };
const ORIGIN_Y = { top: 0, center: 50, bottom: 100 };
const FONT_WEIGHTS = { normal: 400, bold: 700 };

/**
 * A CSS value of a kind interpolate() blends (`scale`, `translate`,
 * `rotate`, `transform-origin`: up to three numbers with units, or the
 * origin's keywords) as { kind, parts: [[number, unit]…] }; null for any
 * other string.
 */
function cssValue(value, type) {
  const words = value.trim().split(/\s+/);
  if (words.length < 1 || words.length > 3 || words[0] === "") return null;
  const keyed = words.some((w) => w.toLowerCase() in ORIGIN_X || w.toLowerCase() in ORIGIN_Y);
  if (keyed || type === "transform-origin") {
    // Keywords name their axis; `top left` is `left top`.
    const lower = words.map((w) => w.toLowerCase());
    if (lower.length >= 2 && (lower[0] in ORIGIN_Y && lower[0] !== "center") && !(lower[1] in ORIGIN_Y && lower[1] !== "center")) [lower[0], lower[1]] = [lower[1], lower[0]];
    const parts = [];
    for (let i = 0; i < lower.length; i++) {
      const table = i === 0 ? ORIGIN_X : i === 1 ? ORIGIN_Y : {};
      if (lower[i] in table) parts.push([table[lower[i]], "%"]);
      else {
        const m = lower[i].match(/^([+-]?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?)(%|[a-z]+)$/);
        if (!m || (i === 2 && m[2] === "%")) return null;
        parts.push([Number(m[1]), m[2]]);
      }
    }
    return { kind: "transform-origin", parts };
  }
  const parts = [];
  for (const w of words) {
    const m = w.match(/^([+-]?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?)(%|[a-zA-Z]*)$/);
    if (!m) return null;
    parts.push([Number(m[1]), m[2].toLowerCase()]);
  }
  const units = parts.map((p) => p[1]);
  const kind = units.every((u) => u === "") ? "scale" : units.every((u) => ANGLES.includes(u)) ? "rotate" : units.every((u) => u !== "" && !ANGLES.includes(u)) ? "translate" : null;
  return kind && { kind, parts };
}

/**
 * The output range as rows of numbers to blend, and how a blended row is
 * written back: numbers, tuples of numbers, CSS values (strings), or
 * `discrete` values that can only be held (other strings, booleans).
 */
function outputs(range, type) {
  const what = (v) => (typeof v === "string" ? JSON.stringify(v) : String(v));
  if (type !== undefined && !["font-weight", "scale", "translate", "rotate", "transform-origin"].includes(type)) {
    throw new Error(`interpolate: outputType is "font-weight", "scale", "translate", "rotate" or "transform-origin", not ${what(type)}`);
  }
  if (type === "font-weight") {
    const rows = range.map((v) => {
      const n = typeof v === "string" && v.toLowerCase() in FONT_WEIGHTS ? FONT_WEIGHTS[v.toLowerCase()] : Number(v);
      if (!Number.isFinite(n)) throw new Error(`interpolate: ${what(v)} is no font weight`);
      return [n];
    });
    return { rows, write: (r) => r[0] };
  }
  if (range.every((v) => typeof v === "number")) {
    if (type !== undefined && type !== "scale") throw new Error(`interpolate: outputType "${type}" takes strings with units (${what(range[0])} is a number)`);
    return { rows: range.map((v) => [v]), write: (r) => r[0], scale: true };
  }
  if (range.every((v) => Array.isArray(v) && v.every((n) => typeof n === "number"))) {
    if (range.some((v) => v.length !== range[0].length)) throw new Error("interpolate: the tuples in outputRange differ in length");
    return { rows: range, write: (r) => r };
  }
  if (range.every((v) => typeof v === "boolean")) return { discrete: true };
  if (!range.every((v) => typeof v === "string")) {
    throw new Error(`interpolate: outputRange holds numbers, strings, booleans or tuples of numbers, all of one kind (it has ${range.map(what).join(", ")})`);
  }
  const values = range.map((v) => cssValue(v, type));
  if (values.some((v) => !v)) {
    if (type !== undefined) throw new Error(`interpolate: ${what(range[values.findIndex((v) => !v)])} is no "${type}" value`);
    return { discrete: true };
  }
  const kind = type ?? values[0].kind;
  if (values.some((v) => v.kind !== kind && !(kind === "transform-origin" && v.kind === "translate"))) {
    throw new Error(`interpolate: the values in outputRange are of different kinds (${range.map(what).join(", ")})`);
  }
  // Missing parts are CSS's: a scale of one number is that number both
  // ways, a translation's y and z are 0, an origin's are 50% and 0.
  const count = Math.max(...values.map((v) => v.parts.length));
  const units = [];
  for (let i = 0; i < count; i++) {
    const given = values.map((v) => v.parts[i]).filter(Boolean);
    const unit = given.find((p) => p[0] !== 0 || p[1] !== "")?.[1] ?? given[0][1];
    for (const p of given) {
      if (p[1] !== unit && !(p[0] === 0 && p[1] === "")) throw new Error(`interpolate: the units in outputRange differ (${range.map(what).join(", ")})`);
    }
    units.push(unit);
  }
  const missing = (v, i) => (kind === "scale" ? (i === 2 ? 1 : v.parts[0][0]) : kind === "transform-origin" && i < 2 ? 50 : 0);
  const rows = values.map((v) => units.map((_, i) => (v.parts[i] ? v.parts[i][0] : missing(v, i))));
  for (let i = 0; i < count; i++) if (units[i] === "" && kind !== "scale") units[i] = kind === "rotate" ? "deg" : kind === "transform-origin" && i < 2 ? "%" : "px";
  return { rows, write: (r) => r.map((n, i) => `${n}${units[i]}`).join(" "), scale: kind === "scale" };
}

/**
 * Maps `input` through `inputRange` (increasing) onto `outputRange`, piece
 * by piece: numbers, tuples of numbers, or CSS `scale`, `translate`,
 * `rotate` and `transform-origin` values. Past the ends it extends the
 * nearest piece, unless extrapolateLeft / extrapolateRight say "clamp",
 * "identity" or "wrap". `easing` shapes each piece (one function, or one a
 * piece); `output: "perceptual-scale"` blends the squares, so a scale's
 * area changes evenly; `posterize: n` holds the input for n at a time.
 * Strings that can't be blended, and booleans, are held until the next
 * point (with `Easing.step1`).
 */
export function interpolate(input, inputRange, outputRange, options = {}) {
  if (!Array.isArray(inputRange) || !Array.isArray(outputRange)) throw new Error("interpolate: inputRange and outputRange are arrays");
  if (inputRange.length !== outputRange.length) throw new Error("interpolate: inputRange and outputRange differ in length");
  if (inputRange.length < 1) throw new Error("interpolate: give at least one point");
  if (typeof input !== "number" || Number.isNaN(input)) throw new Error(`interpolate: the input must be a number, not ${String(input)}`);
  for (let i = 1; i < inputRange.length; i++) {
    if (!(inputRange[i] > inputRange[i - 1])) throw new Error("interpolate: inputRange must be strictly increasing");
  }
  const { easing, extrapolateLeft = "extend", extrapolateRight = "extend", output = "linear", outputType, posterize } = options;
  if (output !== "linear" && output !== "perceptual-scale") throw new Error(`interpolate: output is "linear" or "perceptual-scale", not ${JSON.stringify(output)}`);
  const pieces = inputRange.length - 1;
  if (Array.isArray(easing) && easing.length !== pieces) throw new Error(`interpolate: ${easing.length} easings for ${pieces} pieces (one between each two points)`);
  const easingOf = (i) => (Array.isArray(easing) ? easing[i] : easing);
  const out = outputs(outputRange, outputType);
  if (out.discrete) {
    for (let i = 0; i < pieces; i++) {
      if (easingOf(i) !== Easing.step1) throw new Error(`interpolate: ${JSON.stringify(outputRange[i])} and ${JSON.stringify(outputRange[i + 1])} can't be blended; hold each until the next with easing: Easing.step1`);
    }
  }
  if (output === "perceptual-scale" && out.discrete) throw new Error('interpolate: output: "perceptual-scale" is for numbers');
  if (pieces === 0) return outputRange[0];
  let x = input;
  if (posterize !== undefined) {
    if (typeof posterize !== "number" || !(posterize > 0) || !Number.isFinite(posterize)) throw new Error(`interpolate: posterize must be a number above 0, not ${String(posterize)}`);
    x = Math.floor(x / posterize) * posterize;
  }
  const first = inputRange[0];
  const last = inputRange[pieces];
  if (extrapolateLeft === "wrap" && x < first) x = first + ((((x - first) % (last - first)) + (last - first)) % (last - first));
  if (extrapolateRight === "wrap" && x > last) x = first + ((x - first) % (last - first));
  const outside = x < first ? extrapolateLeft : x > last ? extrapolateRight : null;
  if (outside === "identity") {
    if (out.discrete || !out.scale || out.rows[0].length !== 1 || typeof outputRange[0] !== "number") throw new Error('interpolate: "identity" gives the input back, a number; the output range isn\'t numbers');
    return x;
  }
  if (outside === "clamp") return out.discrete ? outputRange[x < first ? 0 : pieces] : out.write(out.rows[x < first ? 0 : pieces].slice());
  let i = 1;
  while (i < pieces && x > inputRange[i]) i++;
  let u = (x - inputRange[i - 1]) / (inputRange[i] - inputRange[i - 1]);
  const ease = easingOf(i - 1);
  if (ease !== undefined && typeof ease !== "function") throw new Error("interpolate: easing is a function, or an array of one a piece");
  if (ease?.allowTail) throw new Error("ngm's interpolate() doesn't carry a spring's tail past its piece yet (Easing.spring({allowTail: true})); leave allowTail out");
  // Past the ends too, as Remotion has it (measured): an extended cubic
  // goes on as a cubic, a bezier or a spring stays at its end.
  if (ease) u = ease(u);
  if (out.discrete) return outputRange[u >= 1 ? i : i - 1];
  const [from, to] = [out.rows[i - 1], out.rows[i]];
  const area = (v) => Math.sign(v) * v * v;
  const mix = (a, b) => {
    if (output !== "perceptual-scale") return a + (b - a) * u;
    const mixed = area(a) + (area(b) - area(a)) * u;
    return Math.sign(mixed) * Math.sqrt(Math.abs(mixed));
  };
  return out.write(from.map((a, k) => mix(a, to[k])));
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
  /**
   * A spring as a curve from 0 to 1 over a piece of interpolate(): the
   * spring() of `config` (damping, mass, stiffness, overshootClamping)
   * made to take the piece, to within `durationRestThreshold` of its end.
   */
  spring: (config = {}) => {
    const { durationRestThreshold, allowTail = false, ...rest } = config;
    for (const key in rest) {
      if (!["damping", "mass", "stiffness", "overshootClamping"].includes(key)) throw new Error(`Easing.spring: it takes damping, mass, stiffness, overshootClamping, durationRestThreshold and allowTail, not ${key}`);
    }
    // It ends at 1 (measured against Remotion's), where the spring itself
    // is still the threshold short.
    const curve = (t) => (t >= 1 ? 1 : spring({ frame: t * 30, fps: 30, config: rest, durationInFrames: 30, durationRestThreshold }));
    curve.allowTail = Boolean(allowTail);
    return curve;
  },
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
  // Given a length, it is at its end from there on (measured: Remotion's
  // is exactly `to` a frame past it, the spring still a little short).
  if (durationInFrames !== undefined && f > durationInFrames) return to;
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
