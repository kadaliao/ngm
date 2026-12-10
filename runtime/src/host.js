// A React renderer whose host instances are elements (element.js: type,
// live props and inline style, children) and text nodes. Once a
// frame is committed the tree is turned into JSON for the renderer (see
// `serialize`).

import { createContext } from "react";
import Reconciler from "react-reconciler";
import { CanvasElement, ImageElement, SvgImageElement } from "./canvas.js";
import { Element, Root, SheetElement, TextNode, body, changed, deliverResizes, head, laidOut, roots, unmet } from "./element.js";
import { CLOCK } from "./video.js";
import { DefaultEventPriority, LegacyRoot } from "react-reconciler/constants";

const remove = (list, item) => {
  const i = list.indexOf(item);
  if (i >= 0) list.splice(i, 1);
};
const insert = (list, item, before) => {
  remove(list, item);
  const i = list.indexOf(before);
  if (i >= 0) list.splice(i, 0, item);
  else list.push(item);
};

let priority = DefaultEventPriority;

const config = {
  supportsMutation: true,
  supportsPersistence: false,
  supportsHydration: false,
  isPrimaryRenderer: true,
  noTimeout: -1,
  NotPendingTransition: null,
  HostTransitionContext: createContext(null),

  createInstance: (type, props) =>
    type === "canvas" ? new CanvasElement(props) : type === "img" ? new ImageElement(props) : type === "image" ? new SvgImageElement(props) : type === "style" || type === "link" ? new SheetElement(type, props) : new Element(type, props),
  createTextInstance: (text) => new TextNode(text),
  appendInitialChild: (parent, child) => {
    parent.__nodes.push(child);
    child.__parent = parent;
  },
  appendChild: (parent, child) => {
    remove(parent.__nodes, child);
    parent.__nodes.push(child);
    child.__parent = parent;
  },
  appendChildToContainer: (container, child) => {
    remove(container.__nodes, child);
    container.__nodes.push(child);
    child.__parent = container;
  },
  insertBefore: (parent, child, before) => {
    insert(parent.__nodes, child, before);
    child.__parent = parent;
  },
  insertInContainerBefore: (container, child, before) => {
    insert(container.__nodes, child, before);
    child.__parent = container;
  },
  removeChild: (parent, child) => {
    remove(parent.__nodes, child);
    child.__parent = null;
  },
  removeChildFromContainer: (container, child) => {
    remove(container.__nodes, child);
    child.__parent = null;
  },
  commitUpdate: (instance, type, oldProps, newProps) => instance.__update(oldProps, newProps),
  commitTextUpdate: (instance, oldText, newText) => {
    instance.text = newText;
  },
  resetTextContent() {},
  clearContainer: (container) => {
    container.__nodes = [];
  },
  hideInstance: (instance) => {
    instance.hidden = true;
  },
  unhideInstance: (instance) => {
    instance.hidden = false;
  },
  hideTextInstance: (instance) => {
    instance.hidden = true;
  },
  unhideTextInstance: (instance) => {
    instance.hidden = false;
  },

  finalizeInitialChildren: () => false,
  shouldSetTextContent: () => false,
  getRootHostContext: () => null,
  getChildHostContext: (context) => context,
  getPublicInstance: (instance) => instance,
  prepareForCommit: () => null,
  resetAfterCommit: changed,
  preparePortalMount() {},
  detachDeletedInstance() {},
  scheduleTimeout: (f, ms) => setTimeout(f, ms),
  cancelTimeout: (id) => clearTimeout(id),
  getCurrentEventPriority: () => priority,
  setCurrentUpdatePriority: (p) => {
    priority = p;
  },
  getCurrentUpdatePriority: () => priority,
  resolveUpdatePriority: () => priority,
  shouldAttemptEagerTransition: () => false,
  trackSchedulerEvent() {},
  resolveEventType: () => null,
  resolveEventTimeStamp: () => -1.1,
  requestPostPaintCallback() {},
  maySuspendCommit: () => false,
  preloadInstance: () => true,
  startSuspendingCommit() {},
  suspendInstance() {},
  waitForCommitToBeReady: () => null,
  resetFormInstance() {},
};

const reconciler = Reconciler(config);

// React hands a component's error to these and swallows what they throw
// (it rethrows it in a setTimeout), so the error is kept and thrown once
// the render is done: a frame never comes out blank for it.
let failure = null;
const uncaught = (error, info) => {
  if (failure) return;
  failure = error instanceof Error ? error : new Error(String(error));
  const stack = info?.componentStack?.trim();
  // After the error's own stack, so the place it was thrown comes first.
  if (stack) failure.stack = `${failure.stack ?? ""}\n  in the component tree:\n    ${stack.split("\n").slice(0, 8).map((l) => l.trim()).join("\n    ")}`;
};
// An error boundary caught it: the page shows the fallback; say so.
const caught = (error) => console.warn(`an error boundary caught: ${error?.message ?? error}`);
const recoverable = () => {};
const raise = () => {
  if (failure) {
    const e = failure;
    failure = null;
    unmet.length = 0;
    throw e;
  }
  // What ngm can't do, thrown and caught by the code (and so not stopping
  // it): the frame would come out without it.
  if (unmet.length) {
    const e = unmet[0];
    unmet.length = 0;
    e.message += " (the code caught this error and went on, which would leave the frame drawn without what failed)";
    throw e;
  }
};

/** A place to render into, kept across frames like a browser tab. */
export function createRoot() {
  const container = new Root();
  roots.push(container);
  const root = reconciler.createContainer(container, LegacyRoot, null, false, null, "", uncaught, caught, recoverable, null);
  // Updates made since (a state set in an effect, or when data arrived),
  // committed. React schedules them with the scheduler, which runs on
  // timers: those due now run (a few rounds, as each commit may schedule
  // effects), as they would in the browser before its screenshot.
  const flush = () => {
    // Then what observes sizes is told of them, which may change more.
    let resized = 0;
    for (let i = 0; i < 1000; i++) {
      reconciler.flushSyncWork();
      reconciler.flushPassiveEffects();
      if (globalThis.__ngm_run_timer?.(false)) continue;
      if (resized++ < 16 && deliverResizes()) continue;
      break;
    }
    reconciler.flushSyncWork();
    raise();
  };
  return {
    container,
    render(element) {
      reconciler.updateContainerSync(element, root, null, null);
      flush();
    },
    flush,
  };
}

// Props other than style that the renderer may read: every one with a plain
// value (attributes, SVG presentation attributes, className), but not event
// handlers, refs or children.
const SKIPPED = new Set(["children", "style", "key", "ref", "dangerouslySetInnerHTML"]);

// `numbered`, when the page is to be measured: each element is numbered
// (`i`) in document order, `nodes` has it by its number and `ends` the
// number after all it holds.
function serializeNode(node, out, numbered) {
  if (node.hidden) return;
  if (node.text !== undefined) {
    if (node.text !== "") out.push(String(node.text));
    return;
  }
  // A sequence's clock: no element, its time on the elements in it that
  // a clock inside hasn't stamped.
  if (node.type === CLOCK) {
    const start = out.length;
    for (const child of node.__nodes) serializeNode(child, out, numbered);
    for (let i = start; i < out.length; i++) if (typeof out[i] === "object" && out[i].k === undefined) out[i].k = node.props.time;
    return;
  }
  const props = node.props;
  const element = { t: node.type };
  if (numbered) {
    element.i = numbered.nodes.length;
    numbered.nodes.push(node);
  }
  for (const _ in node.__style) {
    element.s = node.__style;
    break;
  }
  let attributes;
  for (const key in props) {
    const v = props[key];
    if (SKIPPED.has(key) || v === undefined || v === null || v === false) continue;
    const type = typeof v;
    if (type !== "string" && type !== "number" && type !== "boolean") continue;
    if (type === "function" || (key.length > 2 && key[0] === "o" && key[1] === "n" && key[2] >= "A" && key[2] <= "Z")) continue;
    (attributes ??= {})[key] = v;
  }
  const html = props.dangerouslySetInnerHTML?.__html;
  if (typeof html === "string") (attributes ??= {}).dangerouslySetInnerHTML = html;
  if (attributes) element.a = attributes;
  // A canvas's bitmap: its size and what is drawn on it.
  if (node instanceof CanvasElement) element.v = node.__serialized;
  const children = [];
  // A <style> whose sheet code has written to is its rules.
  const css = node.__sheetText?.();
  if (typeof css === "string") {
    if (css) children.push(css);
  } else for (const child of node.__nodes) serializeNode(child, children, numbered);
  if (children.length) element.c = children;
  if (numbered) numbered.ends[element.i] = numbered.nodes.length;
  out.push(element);
}

// What holds no laid-out content of its own: what is in it isn't drawn.
const REPLACED = new Set(["canvas", "video", "audio", "img", "iframe", "object", "embed", "select", "textarea"]);

/**
 * The page laid out (`__ngm_layout`): each rendered element's box, by
 * element, kept until something changes (`laidOut.changes`).
 */
let measured = null;
laidOut.measure = () => {
  if (measured?.changes === laidOut.changes && measured.styled === laidOut.styled && measured.measuresTexts === laidOut.texts) return measured;
  const page = { changes: laidOut.changes, styled: laidOut.styled, measuresTexts: laidOut.texts, boxes: new Map(), numbered: new Set(), unboxed: new Set(), inSvg: new Set(), texts: new Map() };
  for (const container of roots) {
    if (!container.viewport) continue;
    const out = [];
    for (const place of [head, body]) {
      for (const child of place.__nodes) if (SHEETS.has(child.type)) serializeNode(child, out);
    }
    const numbered = { nodes: [], ends: [] };
    for (const child of container.__nodes) serializeNode(child, out, numbered);
    for (const child of body.__nodes) if (!SHEETS.has(child.type)) serializeNode(child, out, numbered);
    const { nodes, ends } = numbered;
    const laid = JSON.parse(globalThis.__ngm_layout(JSON.stringify(out), container.viewport[0], container.viewport[1], laidOut.styled, laidOut.texts));
    for (const [i, length] of laid.texts ?? []) page.texts.set(nodes[i], length);
    for (const node of nodes) page.numbered.add(node);
    const inside = (i, set) => {
      for (let k = i + 1; k < ends[i]; k++) set.add(nodes[k]);
    };
    for (const i of laid.none) {
      page.unboxed.add(nodes[i]);
      inside(i, page.unboxed);
    }
    for (const i of laid.contents) page.unboxed.add(nodes[i]);
    for (const b of laid.boxes) {
      const node = nodes[b.i];
      b.parent = b.parent === null || b.parent === undefined ? null : nodes[b.parent];
      page.boxes.set(node, b);
      if (node.type === "svg") inside(b.i, page.inSvg);
      else if (REPLACED.has(node.type)) inside(b.i, page.unboxed);
    }
  }
  measured = page;
  return page;
};

/**
 * The committed tree under `container`, as JSON, after the sheets code
 * put in the document's head or body.
 */
export function serialize(container) {
  const out = [];
  for (const place of [head, body]) {
    for (const child of place.__nodes) if (SHEETS.has(child.type)) serializeNode(child, out);
  }
  for (const child of container.__nodes) serializeNode(child, out);
  // What code added to the body comes after the composition.
  for (const child of body.__nodes) if (!SHEETS.has(child.type)) serializeNode(child, out);
  return JSON.stringify(out);
}

const SHEETS = new Set(["style", "link"]);
