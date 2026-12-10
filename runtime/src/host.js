// A React renderer whose host instances are elements (element.js: type,
// live props and inline style, children) and { text } for text. Once a
// frame is committed the tree is turned into JSON for the renderer (see
// `serialize`).

import { createContext } from "react";
import Reconciler from "react-reconciler";
import { CanvasElement, ImageElement } from "./canvas.js";
import { Element, body, head, roots } from "./element.js";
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

  createInstance: (type, props) => (type === "canvas" ? new CanvasElement(props) : type === "img" ? new ImageElement(props) : new Element(type, props)),
  createTextInstance: (text) => ({ text }),
  appendInitialChild: (parent, child) => parent.children.push(child),
  appendChild: (parent, child) => {
    remove(parent.children, child);
    parent.children.push(child);
  },
  appendChildToContainer: (container, child) => {
    remove(container.children, child);
    container.children.push(child);
  },
  insertBefore: (parent, child, before) => insert(parent.children, child, before),
  insertInContainerBefore: (container, child, before) => insert(container.children, child, before),
  removeChild: (parent, child) => remove(parent.children, child),
  removeChildFromContainer: (container, child) => remove(container.children, child),
  commitUpdate: (instance, type, oldProps, newProps) => instance.__update(oldProps, newProps),
  commitTextUpdate: (instance, oldText, newText) => {
    instance.text = newText;
  },
  resetTextContent() {},
  clearContainer: (container) => {
    container.children = [];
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
  resetAfterCommit() {},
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
    throw e;
  }
};

/** A place to render into, kept across frames like a browser tab. */
export function createRoot() {
  const container = { children: [] };
  roots.push(container);
  const root = reconciler.createContainer(container, LegacyRoot, null, false, null, "", uncaught, caught, recoverable, null);
  // Updates made since (a state set in an effect, or when data arrived),
  // committed. React schedules them with the scheduler, which runs on
  // timers: those due now run (a few rounds, as each commit may schedule
  // effects), as they would in the browser before its screenshot.
  const flush = () => {
    for (let i = 0; i < 1000; i++) {
      reconciler.flushSyncWork();
      reconciler.flushPassiveEffects();
      if (!globalThis.__ngm_run_timer?.(false)) break;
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

function serializeNode(node, out) {
  if (node.hidden) return;
  if (node.text !== undefined) {
    if (node.text !== "") out.push(String(node.text));
    return;
  }
  // A sequence's clock: no element, its time on the elements in it that
  // a clock inside hasn't stamped.
  if (node.type === CLOCK) {
    const start = out.length;
    for (const child of node.children) serializeNode(child, out);
    for (let i = start; i < out.length; i++) if (typeof out[i] === "object" && out[i].k === undefined) out[i].k = node.props.time;
    return;
  }
  const props = node.props;
  const element = { t: node.type };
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
  for (const child of node.children) serializeNode(child, children);
  if (children.length) element.c = children;
  out.push(element);
}

/**
 * The committed tree under `container`, as JSON, after the sheets code
 * put in the document's head or body.
 */
export function serialize(container) {
  const out = [];
  for (const place of [head, body]) {
    for (const child of place.children) if (child.type === "style" || child.type === "link") serializeNode(child, out);
  }
  for (const child of container.children) serializeNode(child, out);
  return JSON.stringify(out);
}
