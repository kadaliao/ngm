// Everything ngm embeds, as one module ("ngm:runtime"). The modules a
// composition imports ("ngm", "ngm/draw", "react", "react/jsx-runtime")
// re-export parts of it, so React exists once however it is imported.
//
// The renderer talks to it through two globals:
//   __ngm_meta(id)   the composition to render (by id, or the first): JSON
//   __ngm_frame(i)   frame i: {"nodes": [...]} from the drawing API, or
//                    {"dom": [...]} from React, as JSON

import * as React from "react";
import { createElement as h, Fragment } from "react";
import { jsx, jsxs } from "react/jsx-runtime";
import { createRoot, serialize } from "./host.js";
import { unmet } from "./element.js";
import { newFrame } from "./canvas.js";
import { flat } from "./draw.js";
import { TimelineContext, clocked, setInputProps, pendingRenders } from "./video.js";
import * as video from "./video.js";
import { loadFontFile, googleFont, getAvailableFonts } from "./fonts.js";

export { React, jsx, jsxs, Fragment };
export * from "./video.js";
export * as draw from "./draw.js";
export * as transitions from "./transitions.js";
export * from "./fonts.js";

// ---------------------------------------------------------------- compositions

const compositions = [];

function frameCount(spec) {
  const frames = spec.durationInFrames ?? (spec.duration !== undefined ? Math.round(spec.duration * spec.fps) : undefined);
  if (frames === undefined) throw new Error(`composition ${spec.id ?? ""}: give durationInFrames (or duration in seconds)`);
  return frames;
}

function check(spec) {
  const name = `composition ${spec.id ?? ""}`;
  for (const key of ["width", "height", "fps"]) {
    if (spec[key] === undefined) throw new Error(`${name}: ${key} is required`);
  }
  if (!spec.component && !spec.render) throw new Error(`${name}: give component (React) or render (ngm/draw)`);
  // Whole numbers of pixels and frames; any rate above 0 (29.97 too).
  const positive = (key, value, whole) => {
    if (typeof value !== "number" || !Number.isFinite(value) || value <= 0 || (whole && !Number.isInteger(value))) {
      throw new Error(`${name}: ${key} must be a ${whole ? "whole number" : "number"} above 0, not ${typeof value === "string" ? JSON.stringify(value) : String(value)}`);
    }
  };
  positive("width", spec.width, true);
  positive("height", spec.height, true);
  positive("fps", spec.fps, false);
  positive(spec.durationInFrames === undefined ? "duration" : "durationInFrames", frameCount(spec), true);
}

/**
 * Declares a video in a single file: `export default composition({...})`
 * with `component` (React) or `render` (ngm/draw), width, height, fps and
 * durationInFrames (or duration in seconds).
 */
export function composition(spec) {
  check(spec);
  compositions.push({ id: spec.id ?? "main", ...spec });
  return spec;
}

// Remotion-style registration: registerRoot(Root), where Root renders
// <Composition>s (in <Folder>s). Rendering it once collects them.
let pendingRoot = null;

export function registerRoot(Root) {
  pendingRoot = Root;
}

function collect(spec) {
  const { id, component, lazyComponent, durationInFrames, fps, width, height, defaultProps, calculateMetadata, schema } = spec;
  if (!component && !lazyComponent) throw new Error(`composition ${id}: give component or lazyComponent`);
  const c = { id, component, lazyComponent, durationInFrames, fps, width, height, defaultProps, calculateMetadata, schema };
  // Checked when it is the one picked (calculateMetadata may supply what
  // is missing): one that is wrong doesn't keep the others from rendering.
  compositions.push(c);
  return null;
}

export const Composition = (props) => collect(props);
export const Still = (props) => collect({ durationInFrames: 1, fps: 30, ...props });
export const Folder = ({ children }) => h(Fragment, null, children);

function registered() {
  if (pendingRoot) {
    const root = createRoot();
    root.render(h(pendingRoot));
    pendingRoot = null;
  }
  if (!compositions.length) throw new Error("the module declares no composition: export default composition({...}) or call registerRoot()");
  return compositions;
}

// ---------------------------------------------------------------- frames

let current = null;
let root = null;

// The composition's settings, once known: calculateMetadata() and
// lazyComponent() may return promises; the host runs them out, then asks
// for the result.
let metaResult = null;

const asJson = (v) => {
  try {
    return JSON.parse(JSON.stringify(v ?? {}));
  } catch {
    return null;
  }
};

const describe = (spec, all, props) =>
  JSON.stringify({
    resolvedProps: asJson(props),
    id: spec.id,
    ids: all.map((c) => c.id),
    width: spec.width,
    height: spec.height,
    fps: spec.fps,
    frames: frameCount(spec),
    background: spec.background ?? "#000000",
    finish: spec.finish ?? {},
  });

globalThis.__ngm_meta = (id, props) => {
  const all = registered();
  const spec = id ? all.find((c) => c.id === id) : all[0];
  if (!spec) throw new Error(`no composition ${id}; there are: ${all.map((c) => c.id).join(", ")}`);
  const input = props ? JSON.parse(props) : {};
  const merged = { ...(spec.defaultProps ?? {}), ...input };
  metaResult = null;
  const finish = (calculated, component) => {
    const c = { ...spec, ...(calculated ?? {}) };
    for (const k of ["durationInFrames", "fps", "width", "height"]) if (calculated?.[k] !== undefined) c[k] = calculated[k];
    c.component = component ?? spec.component;
    const finalProps = calculated?.props ?? merged;
    setInputProps(input);
    check(c);
    current = { ...c, props: finalProps };
    metaResult = { json: describe(c, all, finalProps) };
  };
  const work = [];
  work.push(
    spec.calculateMetadata
      ? spec.calculateMetadata({ defaultProps: spec.defaultProps ?? {}, props: merged, abortSignal: { aborted: false, addEventListener() {}, removeEventListener() {} }, compositionId: spec.id, isRendering: true })
      : null,
  );
  work.push(spec.lazyComponent ? Promise.resolve(spec.lazyComponent()).then((m) => m?.default ?? m) : null);
  if (work.some((w) => w && typeof w.then === "function")) {
    Promise.all(work).then(
      ([calculated, component]) => {
        try {
          finish(calculated, component);
        } catch (e) {
          metaResult = { error: e };
        }
      },
      (e) => (metaResult = { error: e }),
    );
    return "";
  }
  finish(work[0], work[1]);
  return metaResult.json;
};

globalThis.__ngm_frame = (i) => {
  const c = current;
  if (!c) throw new Error("__ngm_meta() first");
  const frames = frameCount(c);
  if (c.render) {
    const info = { frame: i, fps: c.fps, width: c.width, height: c.height, frames, duration: frames / c.fps };
    return JSON.stringify({ nodes: flat([c.render(i / c.fps, info)]) });
  }
  root ??= createRoot();
  root.container.viewport = [c.width, c.height];
  newFrame();
  unmet.length = 0;
  const config = { id: c.id, width: c.width, height: c.height, fps: c.fps, durationInFrames: frames, defaultProps: c.defaultProps ?? {}, props: c.props };
  const timeline = { frame: i, last: frames - 1, config };
  // As Remotion's own: the composition's children are flex items in a
  // column as big as the video (a root with `flex: 1` fills it).
  const stage = { position: "relative", width: c.width, height: c.height, overflow: "hidden", display: "flex", flexDirection: "column" };
  root.render(h(TimelineContext.Provider, { value: timeline }, clocked(timeline, h("div", { style: stage }, h(c.component, c.props)))));
  return settled();
};

// The frame, if nothing holds it back; "" while a delayRender() is open.
const settled = () => (pendingRenders().length ? "" : '{"dom":' + serialize(root.container) + "}");

globalThis.__ngm_meta_result = () => {
  if (!metaResult) return "";
  if (metaResult.error) throw metaResult.error;
  return metaResult.json;
};
globalThis.__ngm_frame_settle = () => {
  root.flush();
  return settled();
};
globalThis.__ngm_pending = () => pendingRenders().join(", ");

// ---------------------------------------------------------------- builtins

// What react-dom gives code that only needs its helpers: a portal's
// children go into the element given (React's own portals), updates are
// already synchronous.
const PORTAL = Symbol.for("react.portal");
export const reactDom = {
  createPortal: (children, container, key = null) => {
    if (!container || !Array.isArray(container.__nodes)) throw new TypeError("createPortal(): the container must be an element (document.body, or one from a ref or document.createElement())");
    return { $$typeof: PORTAL, key: key === null ? null : String(key), children, containerInfo: container, implementation: null };
  },
  flushSync: (f) => f?.(),
  unstable_batchedUpdates: (f, a) => f(a),
  findDOMNode: () => null,
  preload() {},
  preconnect() {},
  prefetchDNS() {},
  preinit() {},
  version: React.version,
};

// The builtin modules, for CommonJS packages that require() them.
const api = () => {
  const out = {};
  for (const [k, v] of Object.entries(video)) if (k !== "TimelineContext" && k !== "setInputProps") out[k] = v;
  return Object.assign(out, { Composition, Still, Folder, composition, registerRoot });
};
globalThis.__ngm_builtin = (name) => {
  switch (name) {
    case "react":
      return React;
    case "react/jsx-runtime":
    case "react/jsx-dev-runtime":
    case "ngm/jsx-runtime":
      return { jsx, jsxs, jsxDEV: jsx, Fragment };
    case "react-dom":
    case "react-dom/client":
      return reactDom;
    case "ngm":
      return api();
    case "@remotion/fonts":
      return { loadFont: loadFontFile };
    case "@remotion/google-fonts":
      return { getAvailableFonts };
    default:
      if (name.startsWith("@remotion/google-fonts/")) return googleFont(name.slice("@remotion/google-fonts/".length));
      throw new Error(`no builtin ${name}`);
  }
};
