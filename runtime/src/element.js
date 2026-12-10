// What a ref to a host element gets: an element whose attributes and
// inline style are live, as in the DOM. React applies its changes to them
// as React DOM does (only what differs from its last props), and what a
// component sets itself (`ref.current.style.filter = …`, `textContent`,
// `setAttribute`) stays until React changes the same thing. What would
// need the page laid out (sizes, positions) stops the render.

// Properties React writes as bare numbers (no "px"), and so the DOM reads.
const UNITLESS = new Set([
  "animationIterationCount", "aspectRatio", "borderImageOutset", "borderImageSlice", "borderImageWidth", "boxFlex",
  "boxFlexGroup", "boxOrdinalGroup", "columnCount", "columns", "flex", "flexGrow", "flexPositive", "flexShrink",
  "flexNegative", "flexOrder", "gridArea", "gridRow", "gridRowEnd", "gridRowSpan", "gridRowStart", "gridColumn",
  "gridColumnEnd", "gridColumnSpan", "gridColumnStart", "fontWeight", "lineClamp", "lineHeight", "opacity", "order",
  "orphans", "scale", "tabSize", "widows", "zIndex", "zoom", "fillOpacity", "floodOpacity", "stopOpacity",
  "strokeDasharray", "strokeDashoffset", "strokeMiterlimit", "strokeOpacity", "strokeWidth",
]);

const bare = (name) => name.replace(/^(Webkit|Moz|ms|O)(?=[A-Z])/, "").replace(/^./, (c) => c.toLowerCase());

// A CSS name (`background-color`, `-webkit-text-stroke`, `--x`) as React
// names it in a style object, and back.
const camel = (name) => {
  if (name.startsWith("--")) return name;
  const lower = name.toLowerCase();
  if (lower === "float") return "cssFloat";
  return lower.replace(/^-(webkit|moz|o)-/, (_, p) => `${p[0].toUpperCase()}${p.slice(1)}-`).replace(/^-ms-/, "ms-").replace(/-([a-z])/g, (_, c) => c.toUpperCase());
};
const kebab = (name) => {
  if (name.startsWith("--")) return name;
  if (name === "cssFloat") return "float";
  return name.replace(/^(Webkit|Moz|O)(?=[A-Z])/, (p) => `-${p.toLowerCase()}`).replace(/^ms(?=[A-Z])/, "-ms").replace(/[A-Z]/g, (c) => `-${c.toLowerCase()}`);
};

// A value in a style object as the DOM reads it back.
const cssValue = (name, v) => (typeof v === "number" ? (v === 0 || name.startsWith("--") || UNITLESS.has(bare(name)) ? String(v) : `${v}px`) : String(v));

// What `cssText` holds, as declarations: split at semicolons outside
// strings and brackets.
function declarations(text) {
  const out = [];
  let depth = 0, quote = null, start = 0;
  const take = (end) => {
    const d = text.slice(start, end);
    const colon = d.indexOf(":");
    if (colon > 0) out.push([d.slice(0, colon).trim(), d.slice(colon + 1).trim()]);
    start = end + 1;
  };
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (quote) {
      if (c === "\\") i++;
      else if (c === quote) quote = null;
    } else if (c === '"' || c === "'") quote = c;
    else if (c === "(" || c === "[") depth++;
    else if (c === ")" || c === "]") depth--;
    else if (c === ";" && depth <= 0) take(i);
  }
  take(text.length);
  return out;
}

// What ngm can't do, as an error that is kept: code that catches it and
// goes on (lottie-web catches whatever a frame throws) would leave the
// frame drawn without it, so the frame is stopped with it all the same
// (`host.js`, `raise`).
export const unmet = [];
// Elements of other modules that code can make (canvas.js's SVG <image>).
export const made = {};
export const cant = (message) => {
  const e = new Error(message);
  unmet.push(e);
  return e;
};
const notDone = (what) => cant(`ngm can't ${what} on an element yet`);

/**
 * The page as laid out, for what code reads of where elements are and how
 * big (`getBoundingClientRect()`, `offsetWidth`, ResizeObserver). `measure`
 * (host.js) lays out what is rendered and keeps it until `changes` moves:
 * React commits, and code changes styles, attributes, children or fonts.
 */
export const laidOut = { changes: 0, measure: null, styled: false, texts: false };
export const changed = () => {
  laidOut.changes++;
};

const ZERO = { covers: [0, 0, 0, 0], at: [0, 0, 0, 0], border: [0, 0, 0, 0], padding: [0, 0, 0, 0], content: [0, 0], parent: null, none: true };

/** An element's box (paint.rs `Measured`), or ZERO if it has none. */
const boxOf = (element, what) => {
  const page = laidOut.measure?.();
  if (!page) return ZERO;
  const b = page.boxes.get(element);
  if (b) return b;
  if (page.unboxed.has(element) || !page.numbered.has(element)) return ZERO;
  if (page.inSvg.has(element)) throw cant(`ngm can't tell where <${element.type}> in an <svg> is laid out from JavaScript yet (${what}); getBBox() gives a shape's box in its own units, measure the <svg> itself for the page`);
  throw cant(`ngm can't tell where <${element.type}> is laid out from JavaScript yet (${what}): an inline element with no text in it has no box ngm measures; give it some, or make it an inline-block`);
};

const rect = ([left, top, right, bottom]) => {
  const r = { x: left, y: top, width: right - left, height: bottom - top, top, right, bottom, left };
  r.toJSON = () => ({ x: r.x, y: r.y, width: r.width, height: r.height, top, right, bottom, left });
  return r;
};

// Chromium's whole pixels: each length in 1/64 px, rounded half up
// (LayoutUnit::Round).
const round = (v) => Math.floor(Math.round(v * 64) / 64 + 0.5);

/** A box's content box size, and its border box's, as ResizeObserver reports them. */
export const sizesOf = (element) => {
  const b = boxOf(element, "ResizeObserver");
  const [, , w, h] = b.at;
  const [bt, br, bb, bl] = b.border;
  const [pt, pr, pb, pl] = b.padding;
  return { content: [Math.max(0, w - bl - br - pl - pr), Math.max(0, h - bt - bb - pt - pb)], border: [w, h], at: [pl, pt] };
};

/** An element's `style`: a CSSStyleDeclaration over its inline style. */
function styleOf(element) {
  const s = element.__style;
  const set = (name, value, priority) => {
    changed();
    if (priority === "important") throw notDone(`set an inline declaration as important (style.setProperty(${JSON.stringify(kebab(name))}, …, "important"))`);
    if (value === null || value === undefined || String(value).trim() === "") {
      delete s[name];
      return;
    }
    // A number where CSS wants a length is dropped, as Chromium (in
    // standards mode) drops `style.width = 100`; the value before stays.
    if (typeof value === "number" && value !== 0 && !name.startsWith("--") && !UNITLESS.has(bare(name))) return;
    s[name] = String(value);
  };
  const api = {
    setProperty: (name, value, priority) => set(camel(String(name)), value, priority),
    getPropertyValue: (name) => {
      const k = camel(String(name));
      return k in s ? cssValue(k, s[k]) : "";
    },
    getPropertyPriority: () => "",
    removeProperty: (name) => {
      changed();
      const k = camel(String(name));
      const old = k in s ? cssValue(k, s[k]) : "";
      delete s[k];
      return old;
    },
    item: (i) => kebab(Object.keys(s)[i] ?? "") || "",
  };
  return new Proxy(api, {
    get(target, key) {
      if (typeof key !== "string") return undefined;
      if (key in target) return target[key];
      if (key === "cssText") return Object.keys(s).map((k) => `${kebab(k)}: ${cssValue(k, s[k])};`).join(" ");
      if (key === "length") return Object.keys(s).length;
      if (/^\d+$/.test(key)) return target.item(Number(key));
      return key in s ? cssValue(key, s[key]) : "";
    },
    set(target, key, value) {
      if (typeof key !== "string") return true;
      if (key === "cssText") {
        for (const k of Object.keys(s)) delete s[k];
        for (const [name, v] of declarations(String(value ?? ""))) {
          const important = /!\s*important\s*$/i.test(v);
          set(camel(name), v.replace(/!\s*important\s*$/i, "").trim(), important ? "important" : "");
        }
      } else set(key, value);
      return true;
    },
    has: (target, key) => key in target || key in s,
  });
}

// An attribute's name as React names the prop.
const PROP = { class: "className", for: "htmlFor", tabindex: "tabIndex", readonly: "readOnly", colspan: "colSpan", rowspan: "rowSpan", crossorigin: "crossOrigin" };
const propName = (name) => {
  if (PROP[name]) return PROP[name];
  if (name.startsWith("data-") || name.startsWith("aria-")) return name;
  // xlink:href, xml:space; stroke-width, font-size.
  return name.replace(/:([a-z])/g, (_, c) => c.toUpperCase()).replace(/-([a-z])/g, (_, c) => c.toUpperCase());
};

// An attribute in a namespace by the name the page has it under:
// xlink's href is xlink:href, whatever prefix it is given.
const qualified = (ns, name) => {
  const local = String(name).replace(/^[^:]*:/, "");
  if (ns === "http://www.w3.org/1999/xlink") return `xlink:${local}`;
  if (ns === "http://www.w3.org/XML/1998/namespace") return `xml:${local}`;
  return local;
};

const text = (node) => (node.text !== undefined ? String(node.text) : (node.__nodes ?? []).map(text).join(""));

export class Element {
  constructor(type, props) {
    this.type = type;
    // Live: what React last set, and what the page set since.
    this.props = {};
    this.__style = {};
    // What it holds: elements and text, in order (`childNodes`).
    this.__nodes = [];
    this.__update({}, props);
  }

  /** React's new props, applied as React DOM applies them: only what changed. */
  __update(old, props) {
    changed();
    for (const key in old) {
      if (key === "children" || key === "style") continue;
      if (!(key in props) || props[key] === undefined) delete this.props[key];
    }
    for (const key in props) {
      if (key === "children" || key === "style") continue;
      if (props[key] !== old[key]) this.props[key] = props[key];
    }
    const was = old.style ?? {};
    const style = props.style ?? {};
    if (was !== style) {
      for (const k in was) if (!Object.hasOwn(style, k)) delete this.__style[k];
      for (const k in style) {
        const v = style[k];
        if (!Object.hasOwn(style, k) || v === was[k]) continue;
        if (v === null || v === undefined || typeof v === "boolean" || v === "") delete this.__style[k];
        else this.__style[k] = v;
      }
    }
  }

  get style() {
    return (this.__styleDeclaration ??= styleOf(this));
  }
  set style(v) {
    this.style.cssText = v;
  }

  get tagName() {
    return /^[a-z]/.test(this.type) && !SVG.has(this.type) ? this.type.toUpperCase() : this.type;
  }
  get nodeName() {
    return this.tagName;
  }
  get localName() {
    return this.type;
  }
  get nodeType() {
    return 1;
  }

  getAttribute(name) {
    name = String(name);
    if (name === "style") return Object.keys(this.__style).length ? this.style.cssText : null;
    const v = this.props[propName(name)];
    return v === undefined || v === null || v === false ? null : v === true ? "" : String(v);
  }
  setAttribute(name, value) {
    name = String(name);
    changed();
    if (name === "style") this.style.cssText = String(value);
    else this.props[propName(name)] = String(value);
  }
  removeAttribute(name) {
    name = String(name);
    changed();
    if (name === "style") this.style.cssText = "";
    else delete this.props[propName(name)];
  }
  hasAttribute(name) {
    return this.getAttribute(name) !== null;
  }
  getAttributeNS(ns, name) {
    return this.getAttribute(qualified(ns, name));
  }
  setAttributeNS(ns, name, value) {
    this.setAttribute(qualified(ns, name), value);
  }
  removeAttributeNS(ns, name) {
    this.removeAttribute(qualified(ns, name));
  }
  hasAttributeNS(ns, name) {
    return this.getAttributeNS(ns, name) !== null;
  }
  toggleAttribute(name, force) {
    const on = force ?? !this.hasAttribute(name);
    if (on) this.setAttribute(name, "");
    else this.removeAttribute(name);
    return on;
  }

  get id() {
    return this.getAttribute("id") ?? "";
  }
  set id(v) {
    this.setAttribute("id", v);
  }
  get className() {
    return this.getAttribute("class") ?? "";
  }
  set className(v) {
    this.setAttribute("class", v);
  }
  get classList() {
    const names = () => this.className.split(/\s+/).filter(Boolean);
    const write = (list) => (this.className = list.join(" "));
    return {
      add: (...cs) => write([...new Set([...names(), ...cs.map(String)])]),
      remove: (...cs) => write(names().filter((c) => !cs.includes(c))),
      toggle: (c, force) => {
        const on = force ?? !names().includes(c);
        write(on ? [...new Set([...names(), c])] : names().filter((x) => x !== c));
        return on;
      },
      contains: (c) => names().includes(c),
      replace: (a, b) => {
        const list = names();
        const i = list.indexOf(a);
        if (i < 0) return false;
        list[i] = b;
        write([...new Set(list)]);
        return true;
      },
      get length() {
        return names().length;
      },
      item: (i) => names()[i] ?? null,
      toString: () => this.className,
      [Symbol.iterator]: () => names()[Symbol.iterator](),
    };
  }
  get dataset() {
    const el = this;
    const attr = (k) => `data-${String(k).replace(/[A-Z]/g, (c) => `-${c.toLowerCase()}`)}`;
    return new Proxy({}, {
      get: (_, k) => (typeof k === "string" ? (el.getAttribute(attr(k)) ?? undefined) : undefined),
      set: (_, k, v) => (el.setAttribute(attr(k), v), true),
      deleteProperty: (_, k) => (el.removeAttribute(attr(k)), true),
    });
  }

  get textContent() {
    return text(this);
  }
  set textContent(v) {
    changed();
    delete this.props.dangerouslySetInnerHTML;
    const s = v === null || v === undefined ? "" : String(v);
    this.__clear();
    if (s !== "") this.__adopt(new TextNode(s), null);
  }
  get innerText() {
    return text(this);
  }
  set innerText(v) {
    // Line breaks become <br>s, as the DOM makes them.
    changed();
    delete this.props.dangerouslySetInnerHTML;
    const lines = String(v ?? "").split(/\r\n|\r|\n/);
    this.__clear();
    lines.forEach((line, i) => {
      if (i) this.__adopt(new Element("br", {}), null);
      if (line) this.__adopt(new TextNode(line), null);
    });
  }
  get innerHTML() {
    const html = this.props.dangerouslySetInnerHTML?.__html;
    if (typeof html === "string") return html;
    throw notDone("read innerHTML");
  }
  set innerHTML(v) {
    changed();
    this.__clear();
    this.props.dangerouslySetInnerHTML = { __html: String(v ?? "") };
  }

  // Children put in by code (React moves its own). A string is text.
  appendChild(child) {
    return this.insertBefore(child, null);
  }
  append(...nodes) {
    for (const node of nodes) this.insertBefore(typeof node === "object" && node !== null ? node : new TextNode(String(node)), null);
  }
  insertBefore(child, before) {
    if (typeof child !== "object" || child === null || (child.text === undefined && !(child instanceof Element) && !(child instanceof Fragment))) throw new TypeError("appendChild() and insertBefore() take a node");
    if (before !== null && before !== undefined && !this.__nodes.includes(before)) throw new Error("insertBefore(): the node to put it before isn't a child of this element");
    if (child instanceof Fragment) {
      for (const node of [...child.__nodes]) this.insertBefore(node, before);
      return child;
    }
    if (child === this || (child instanceof Element && child.contains(this))) throw new Error("insertBefore(): an element can't hold itself");
    this.__taking?.(child);
    changed();
    this.__adopt(child, before ?? null);
    child.__placed?.();
    return child;
  }
  /** Takes `child` from where it was and puts it before `before` (null: last). */
  __adopt(child, before) {
    const was = child.__parent;
    if (was) {
      const i = was.__nodes.indexOf(child);
      if (i >= 0) was.__nodes.splice(i, 1);
    }
    const at = before === null ? -1 : this.__nodes.indexOf(before);
    this.__nodes.splice(at < 0 ? this.__nodes.length : at, 0, child);
    child.__parent = this;
  }
  __clear() {
    for (const node of this.__nodes) node.__parent = null;
    this.__nodes = [];
  }
  removeChild(child) {
    const at = this.__nodes.indexOf(child);
    if (at < 0) throw new Error("removeChild(): the node isn't a child of this element");
    changed();
    this.__nodes.splice(at, 1);
    child.__parent = null;
    return child;
  }
  replaceChild(child, old) {
    this.insertBefore(child, old);
    return this.removeChild(old);
  }
  prepend(...nodes) {
    const first = this.__nodes[0] ?? null;
    for (const node of nodes) this.insertBefore(typeof node === "object" && node !== null ? node : new TextNode(String(node)), first);
  }
  replaceChildren(...nodes) {
    changed();
    this.__clear();
    this.append(...nodes);
  }
  remove() {
    this.__parent?.removeChild(this);
  }
  contains(node) {
    return node === this || this.__nodes.some((child) => child === node || (child instanceof Element && child.contains(node)));
  }

  // Events never come in a render.
  addEventListener() {}
  removeEventListener() {}
  dispatchEvent() {
    return true;
  }
  focus() {}
  blur() {}
  getAnimations() {
    return [];
  }
  animate() {
    throw cant("ngm can't run element.animate(): it moves on a clock, not with the frame; animate from useCurrentFrame()");
  }
  scrollTo() {
    throw notDone("scroll (scrollTo)");
  }
  scrollBy() {
    throw notDone("scroll (scrollBy)");
  }
  scrollIntoView() {
    throw notDone("scroll (scrollIntoView)");
  }
  get scrollTop() {
    return 0;
  }
  set scrollTop(_) {
    throw notDone("scroll (scrollTop)");
  }
  get scrollLeft() {
    return 0;
  }
  set scrollLeft(_) {
    throw notDone("scroll (scrollLeft)");
  }

  // Where it is laid out, in the frame's pixels: transforms in.
  getBoundingClientRect() {
    return rect(boxOf(this, "getBoundingClientRect").covers);
  }
  getClientRects() {
    const b = boxOf(this, "getClientRects");
    if (b.none) return [];
    return (b.lines ?? [b.covers]).map(rect);
  }
  // Where and how big, transforms left out, in whole pixels: from its
  // offsetParent's padding box.
  get offsetParent() {
    const b = boxOf(this, "offsetParent");
    if (b.none) return null;
    return b.parent ?? (b.fixed ? null : body);
  }
  get offsetLeft() {
    return round(this.__offset("offsetLeft")[0]);
  }
  get offsetTop() {
    return round(this.__offset("offsetTop")[1]);
  }
  get offsetWidth() {
    return round(boxOf(this, "offsetWidth").at[2]);
  }
  get offsetHeight() {
    return round(boxOf(this, "offsetHeight").at[3]);
  }
  // Its padding box: none for an inline element.
  get clientLeft() {
    return round(boxOf(this, "clientLeft").border[3]);
  }
  get clientTop() {
    return round(boxOf(this, "clientTop").border[0]);
  }
  get clientWidth() {
    const b = boxOf(this, "clientWidth");
    return b.lines ? 0 : round(b.at[2] - b.border[1] - b.border[3]);
  }
  get clientHeight() {
    const b = boxOf(this, "clientHeight");
    return b.lines ? 0 : round(b.at[3] - b.border[0] - b.border[2]);
  }
  // What it holds, as far as it reaches: no less than its padding box.
  get scrollWidth() {
    const b = boxOf(this, "scrollWidth");
    return b.lines ? 0 : round(Math.max(b.at[2] - b.border[1] - b.border[3], b.content[0]));
  }
  get scrollHeight() {
    const b = boxOf(this, "scrollHeight");
    return b.lines ? 0 : round(Math.max(b.at[3] - b.border[0] - b.border[2], b.content[1]));
  }
  /** Where its border box is from its offsetParent's padding box, unrounded. */
  __offset(what) {
    const b = boxOf(this, what);
    if (b.none) return [0, 0];
    const p = b.parent && boxOf(b.parent, what);
    return p ? [b.at[0] - p.at[0] - p.border[3], b.at[1] - p.at[1] - p.border[0]] : [b.at[0], b.at[1]];
  }

  getBBox() {
    if (!GEOMETRY.has(this.type)) throw cant(`ngm can't tell how big <${this.type}> is from JavaScript yet (getBBox); getBBox() is measured for SVG shapes (path, rect, circle…), and getBoundingClientRect() for any element`);
    const [, , , x, y, width, height] = this.__shape("getBBox");
    return { x, y, width, height };
  }
  /**
   * The advance of a <text>'s characters, as laid out in the page (in a
   * <defs> too); 0 for one not in the page or not shown, as in Chromium.
   */
  getComputedTextLength() {
    if (this.type !== "text") throw cant(`ngm can't measure the text of <${this.type}> from JavaScript yet (getComputedTextLength); measure the <text> it is in`);
    if (!laidOut.texts) laidOut.texts = true;
    const page = laidOut.measure?.();
    return page?.texts?.get(this) ?? 0;
  }
  getTotalLength() {
    return this.__shape("getTotalLength")[0];
  }
  getPointAtLength(distance) {
    const [, x, y] = this.__shape("getPointAtLength", Number(distance));
    return { x, y, z: 0, w: 1 };
  }

  /** A shape's geometry from its props: its length, a point `at` along it, its box. */
  __shape(what, at = 0) {
    if (!GEOMETRY.has(this.type)) throw new TypeError(`${what}() is an SVG shape's (path, rect, circle…), not <${this.type}>'s`);
    const props = {};
    for (const [k, v] of Object.entries(this.props)) {
      if (typeof v === "string" || typeof v === "number") props[k] = v;
    }
    const style = {};
    for (const [k, v] of Object.entries(this.__style)) {
      if (typeof v === "string" || typeof v === "number") style[k] = v;
    }
    props.style = style;
    const got = globalThis.__ngm_shape(this.type, JSON.stringify(props), Number.isFinite(at) ? at : 0);
    if (got[0] !== "[") throw new Error(got);
    return JSON.parse(got);
  }
}

// What getTotalLength(), getPointAtLength() and getBBox() measure.
const GEOMETRY = new Set(["path", "rect", "circle", "ellipse", "line", "polyline", "polygon"]);

// SVG's elements keep their names' case (tagName "path", "linearGradient").
const SVG = new Set([
  "svg", "g", "path", "rect", "circle", "ellipse", "line", "polyline", "polygon", "text", "tspan", "textPath", "defs",
  "use", "symbol", "image", "clipPath", "mask", "pattern", "marker", "linearGradient", "radialGradient", "stop",
  "filter", "foreignObject", "title", "desc", "switch", "metadata",
]);

// ---------------------------------------------------------------- the document

/**
 * A `<link>` or `<style>` made by code. What is set on it is an attribute,
 * and once it is in the document it says it has loaded, on the next turn:
 * the renderer reads the sheet when it lays the frame out, and a sheet
 * that can't be had stops the render there.
 */
export class SheetElement extends Element {
  setAttribute(name, value) {
    super.setAttribute(name, value);
    if (String(name).toLowerCase() === "href") this.__placed();
  }
  get sheet() {
    return null;
  }
  __placed() {
    if (!(this.__parent instanceof Outside) || (this.type === "link" && !(/\bstylesheet\b/i.test(this.rel) && this.href))) return;
    const href = this.href;
    setTimeout(() => {
      if (!(this.__parent instanceof Outside) || this.href !== href) return;
      const event = { type: "load", target: this, currentTarget: this, bubbles: false, cancelable: false, preventDefault() {}, stopPropagation() {} };
      this.onload?.call(this, event);
      for (const [type, f] of this.__listeners ?? []) if (type === "load") (typeof f === "function" ? f : f.handleEvent).call(this, event);
    }, 0);
  }
  addEventListener(type, f) {
    if (typeof f === "function" || typeof f?.handleEvent === "function") (this.__listeners ??= []).push([String(type), f]);
  }
  removeEventListener(type, f) {
    if (this.__listeners) this.__listeners = this.__listeners.filter(([t, g]) => t !== String(type) || g !== f);
  }
}
// Not `type`: that is where an element keeps its tag.
for (const name of ["rel", "href", "media", "crossOrigin", "as", "title"]) {
  Object.defineProperty(SheetElement.prototype, name, {
    get() {
      return this.getAttribute(name) ?? "";
    },
    set(v) {
      this.setAttribute(name, v);
    },
    configurable: true,
  });
}

/**
 * The document's head or body: the page outside the composition. Code puts
 * style sheets in either (web fonts, mostly), which go with every frame.
 * What it adds to the body is laid out after the composition, as in the
 * page: an element to measure text with, off the frame, or a portal's
 * content, drawn where it is placed.
 */
class Outside extends Element {
  __taking(child) {
    const tag = child.type;
    if (child.text !== undefined || child instanceof CommentNode || tag === "style" || tag === "link" || tag === "meta" || tag === "title") return;
    if (tag === "script") {
      const src = child.src ?? child.props?.src;
      throw cant(`ngm can't run a <script> added to the page${src ? ` (${src})` : ""}; install the package and import it instead`);
    }
    if (this.type === "body") return;
    throw new Error(`a <${tag}> added to document.head from code isn't drawn; put it in document.body, or render it from a component`);
  }
}

export const head = new Outside("head", {});
export const body = new Outside("body", {});
/** What React renders into, to find elements in by id. */
export const roots = [];

const byId = (node, id) => {
  for (const child of node.__nodes ?? []) {
    if (!(child instanceof Element)) continue;
    if (child.props.id === id) return child;
    const inside = byId(child, id);
    if (inside) return inside;
  }
  return null;
};

// ---------------------------------------------------------------- ResizeObserver

const observers = new Set();

/**
 * Told the sizes of what it observes once they are laid out, and again
 * when they change: before the frame is drawn, as often as what it does
 * changes them (`deliverResizes`, from host.js's flush).
 */
class ResizeObserver {
  constructor(callback) {
    if (typeof callback !== "function") throw new TypeError("ResizeObserver: give it a function");
    this.__callback = callback;
    this.__targets = new Map();
  }
  observe(target, options) {
    if (!(target instanceof Element)) throw new TypeError("ResizeObserver.observe(): give it an element");
    const box = options?.box ?? "content-box";
    if (!["content-box", "border-box", "device-pixel-content-box"].includes(box)) throw new TypeError(`ResizeObserver.observe(): no box ${JSON.stringify(box)}`);
    this.__targets.set(target, { box, last: null });
    observers.add(this);
  }
  unobserve(target) {
    this.__targets.delete(target);
  }
  disconnect() {
    this.__targets.clear();
    observers.delete(this);
  }
}
globalThis.ResizeObserver ??= ResizeObserver;

/** Tells observers of the sizes that changed; whether any were told. */
export const deliverResizes = () => {
  let told = false;
  for (const observer of [...observers]) {
    const entries = [];
    for (const [target, t] of observer.__targets) {
      const s = sizesOf(target);
      const size = t.box === "border-box" ? s.border : s.content;
      if (t.last && t.last[0] === size[0] && t.last[1] === size[1]) continue;
      t.last = size;
      const [w, h] = s.content;
      const contentRect = rect([s.at[0], s.at[1], s.at[0] + w, s.at[1] + h]);
      const content = [{ inlineSize: w, blockSize: h }];
      entries.push({ target, contentRect, contentBoxSize: content, devicePixelContentBoxSize: content, borderBoxSize: [{ inlineSize: s.border[0], blockSize: s.border[1] }] });
    }
    if (entries.length) {
      told = true;
      observer.__callback.call(observer, entries, observer);
    }
  }
  return told;
};

// ---------------------------------------------------------------- the tree

/** Text: what React makes of a string, and document.createTextNode(). */
export class TextNode {
  constructor(text) {
    this.text = text;
  }
  get nodeType() {
    return 3;
  }
  get nodeName() {
    return "#text";
  }
  get data() {
    return String(this.text);
  }
  set data(v) {
    changed();
    this.text = String(v ?? "");
  }
  get nodeValue() {
    return this.data;
  }
  set nodeValue(v) {
    this.data = v;
  }
  get textContent() {
    return this.data;
  }
  set textContent(v) {
    this.data = v;
  }
  get wholeText() {
    return this.data;
  }
  get length() {
    return this.data.length;
  }
  remove() {
    this.__parent?.removeChild?.(this);
  }
}

/** A comment: in the tree, never drawn. */
class CommentNode {
  constructor(data) {
    this.data = String(data ?? "");
    this.hidden = true;
  }
  get nodeType() {
    return 8;
  }
  get nodeName() {
    return "#comment";
  }
  get textContent() {
    return this.data;
  }
  remove() {
    this.__parent?.removeChild?.(this);
  }
}

/** document.createDocumentFragment(): nodes to put somewhere at once. */
export class Fragment extends Element {
  constructor() {
    super("#document-fragment", {});
  }
  get nodeType() {
    return 11;
  }
  get nodeName() {
    return "#document-fragment";
  }
}

/** What React renders a composition into. */
export class Root {
  constructor() {
    this.__nodes = [];
  }
}

const isElement = (n) => n instanceof Element && !(n instanceof Fragment);
const elementParent = (n) => (isElement(n.__parent) ? n.__parent : null);
const siblings = (n) => n.__parent?.__nodes ?? null;
const connected = (n) => {
  for (let at = n; at; at = at.__parent) if (at instanceof Root || at === head || at === body) return true;
  return false;
};

// Where a node is among others: for elements, text and comments alike.
const placement = {
  parentNode: {
    get() {
      return this.__parent instanceof Element ? this.__parent : null;
    },
  },
  parentElement: {
    get() {
      return elementParent(this);
    },
  },
  nextSibling: {
    get() {
      const list = siblings(this);
      return list ? (list[list.indexOf(this) + 1] ?? null) : null;
    },
  },
  previousSibling: {
    get() {
      const list = siblings(this);
      const i = list ? list.indexOf(this) : -1;
      return i > 0 ? list[i - 1] : null;
    },
  },
  nextElementSibling: {
    get() {
      const list = siblings(this);
      return list ? (list.slice(list.indexOf(this) + 1).find(isElement) ?? null) : null;
    },
  },
  previousElementSibling: {
    get() {
      const list = siblings(this);
      return list ? (list.slice(0, list.indexOf(this)).findLast(isElement) ?? null) : null;
    },
  },
  isConnected: {
    get() {
      return connected(this);
    },
  },
  ownerDocument: {
    get() {
      return globalThis.document;
    },
  },
  getRootNode: {
    value() {
      if (connected(this)) return globalThis.document;
      let at = this;
      while (at.__parent) at = at.__parent;
      return at;
    },
  },
  before: {
    value(...nodes) {
      const parent = this.__parent;
      if (!(parent instanceof Element)) return;
      for (const node of nodes) parent.insertBefore(typeof node === "object" && node !== null ? node : new TextNode(String(node)), this);
    },
  },
  after: {
    value(...nodes) {
      const parent = this.__parent;
      if (!(parent instanceof Element)) return;
      const next = this.nextSibling;
      for (const node of nodes) parent.insertBefore(typeof node === "object" && node !== null ? node : new TextNode(String(node)), next);
    },
  },
  replaceWith: {
    value(...nodes) {
      const parent = this.__parent;
      if (!(parent instanceof Element)) return;
      this.before(...nodes);
      parent.removeChild(this);
    },
  },
};
for (const kind of [Element, TextNode, CommentNode]) Object.defineProperties(kind.prototype, placement);

// What an element holds.
Object.defineProperties(Element.prototype, {
  childNodes: {
    get() {
      return this.__nodes;
    },
  },
  children: {
    get() {
      return this.__nodes.filter(isElement);
    },
  },
  firstChild: {
    get() {
      return this.__nodes[0] ?? null;
    },
  },
  lastChild: {
    get() {
      return this.__nodes[this.__nodes.length - 1] ?? null;
    },
  },
  firstElementChild: {
    get() {
      return this.__nodes.find(isElement) ?? null;
    },
  },
  lastElementChild: {
    get() {
      return this.__nodes.findLast(isElement) ?? null;
    },
  },
  childElementCount: {
    get() {
      return this.__nodes.filter(isElement).length;
    },
  },
  hasChildNodes: {
    value() {
      return this.__nodes.length > 0;
    },
  },
  querySelector: {
    value(selector) {
      return select(this, selector, true)[0] ?? null;
    },
  },
  querySelectorAll: {
    value(selector) {
      return select(this, selector, false);
    },
  },
  matches: {
    value(selector) {
      return selectors(selector).some((c) => matchComplex(this, c, null));
    },
  },
  closest: {
    value(selector) {
      const list = selectors(selector);
      for (let at = this; at; at = elementParent(at)) if (list.some((c) => matchComplex(at, c, null))) return at;
      return null;
    },
  },
  getElementsByClassName: {
    value(names) {
      const want = String(names).split(/\s+/).filter(Boolean);
      return descendants(this).filter((el) => want.length && want.every((n) => classesOf(el).includes(n)));
    },
  },
  getElementsByTagName: {
    value(tag) {
      const t = String(tag).toLowerCase();
      return descendants(this).filter((el) => t === "*" || el.type.toLowerCase() === t);
    },
  },
});

// ---------------------------------------------------------------- selectors

const descendants = (node, out = []) => {
  for (const child of node.__nodes ?? []) {
    if (!isElement(child)) continue;
    out.push(child);
    descendants(child, out);
  }
  return out;
};

const select = (scope, selector, first) => {
  const list = selectors(selector);
  const found = [];
  const places = scope === globalThis.document ? [head, body, ...roots] : [scope];
  for (const place of places) {
    for (const el of descendants(place)) {
      if (list.some((c) => matchComplex(el, c, scope === globalThis.document ? null : scope))) {
        found.push(el);
        if (first) return found;
      }
    }
  }
  return found;
};

const classesOf = (el) => String(el.props.className ?? el.props.class ?? "").split(/\s+/).filter(Boolean);

const parsed = new Map();

/**
 * A selector list, each complex selector as its compounds (lists of
 * tests) with the combinators between: what querySelector() and
 * matches() take. What Chromium can't read is a SyntaxError, as there.
 */
const selectors = (text) => {
  text = String(text);
  let list = parsed.get(text);
  if (list) return list;
  let i = 0;
  const src = text;
  const fail = () => {
    throw new SyntaxError(`'${src}' is not a valid selector`);
  };
  const ws = () => {
    while (/\s/.test(src[i] ?? "")) i++;
  };
  const ident = () => {
    const m = /^-?(?:[_a-zA-Z\u00a0-\uffff]|\\.)(?:[-\w\u00a0-\uffff]|\\.)*|^--[-\w\u00a0-\uffff]*/.exec(src.slice(i));
    if (!m) fail();
    i += m[0].length;
    return m[0].replace(/\\(.)/g, "$1");
  };
  const string = () => {
    const q = src[i++];
    let out = "";
    while (i < src.length && src[i] !== q) {
      if (src[i] === "\\") i++;
      out += src[i++];
    }
    if (src[i] !== q) fail();
    i++;
    return out;
  };
  const until = (end) => {
    const start = i;
    while (i < src.length && src[i] !== end) i++;
    if (src[i] !== end) fail();
    return src.slice(start, i++).trim();
  };
  const listOf = (end) => {
    const out = [complex()];
    ws();
    while (src[i] === ",") {
      i++;
      out.push(complex());
      ws();
    }
    if (end) {
      if (src[i] !== end) fail();
      i++;
    }
    return out;
  };
  const nth = (arg) => {
    const [, formula, of] = /^(.*?)(?:\s+of\s+(.*))?$/i.exec(arg);
    const f = formula.replace(/\s+/g, "").toLowerCase();
    let a = 0;
    let b = 0;
    if (f === "odd") [a, b] = [2, 1];
    else if (f === "even") [a, b] = [2, 0];
    else {
      const m = /^([+-]?\d*)n([+-]\d+)?$|^([+-]?\d+)$/.exec(f);
      if (!m) fail();
      if (m[3] !== undefined) b = Number(m[3]);
      else {
        a = m[1] === "" || m[1] === "+" ? 1 : m[1] === "-" ? -1 : Number(m[1]);
        b = Number(m[2] ?? 0);
      }
    }
    return { a, b, of: of ? selectors(of) : null };
  };
  const compound = () => {
    const tests = [];
    let any = false;
    if (src[i] === "*") {
      i++;
      any = true;
    } else if (/[-_a-zA-Z\u00a0-\uffff\\]/.test(src[i] ?? "")) tests.push({ tag: ident().toLowerCase() });
    for (;;) {
      const c = src[i];
      if (c === "#") {
        i++;
        tests.push({ id: ident() });
      } else if (c === ".") {
        i++;
        tests.push({ cls: ident() });
      } else if (c === "[") {
        i++;
        ws();
        const attr = ident();
        ws();
        const t = { attr, op: null, value: null, folded: false };
        const m = /^[~|^$*]?=/.exec(src.slice(i));
        if (m) {
          t.op = m[0];
          i += m[0].length;
          ws();
          t.value = src[i] === '"' || src[i] === "'" ? string() : ident();
          ws();
          if (/[iIsS]/.test(src[i] ?? "")) {
            t.folded = /[iI]/.test(src[i++]);
            ws();
          }
        }
        if (src[i++] !== "]") fail();
        tests.push(t);
      } else if (c === ":") {
        i++;
        // A pseudo-element is never an element found.
        if (src[i] === ":") {
          i++;
          ident();
          if (src[i] === "(") until(")");
          tests.push({ never: true });
          continue;
        }
        const name = ident().toLowerCase();
        if (src[i] === "(") {
          i++;
          ws();
          if (["not", "is", "where", "matches", "-webkit-any"].includes(name)) tests.push({ pseudo: name, list: listOf(")") });
          else if (["nth-child", "nth-last-child", "nth-of-type", "nth-last-of-type"].includes(name)) tests.push({ pseudo: name, nth: nth(until(")")) });
          else if (name === "has") throw cant("ngm can't match :has() from code yet");
          else tests.push({ pseudo: name, arg: until(")") });
        } else tests.push({ pseudo: name });
      } else break;
    }
    if (!any && !tests.length) fail();
    return tests;
  };
  const complex = () => {
    ws();
    const parts = [compound()];
    for (;;) {
      const before = i;
      ws();
      const c = src[i];
      if (c === ">" || c === "+" || c === "~") {
        i++;
        ws();
        parts.push(c, compound());
      } else if (i > before && c !== undefined && c !== "," && c !== ")") parts.push(" ", compound());
      else {
        i = before;
        return parts;
      }
    }
  };
  list = listOf(null);
  ws();
  if (i < src.length) fail();
  parsed.set(text, list);
  return list;
};

const ofType = (el) => (siblings(el) ?? [el]).filter((n) => isElement(n) && n.type === el.type);
const position = (el, among, last) => {
  const list = last ? [...among].reverse() : among;
  return list.indexOf(el) + 1;
};
const fits = ({ a, b }, n) => (a === 0 ? n === b : (n - b) / a >= 0 && Number.isInteger((n - b) / a));

const DYNAMIC = new Set(["hover", "active", "focus", "focus-visible", "focus-within", "visited", "target", "target-within", "user-invalid", "autofill", "fullscreen", "modal", "picture-in-picture", "playing", "paused", "popover-open"]);

const test = (el, t, scope) => {
  if (t.never) return false;
  if (t.tag !== undefined) return el.type.toLowerCase() === t.tag;
  if (t.id !== undefined) return el.props.id !== undefined && el.props.id !== null && String(el.props.id) === t.id;
  if (t.cls !== undefined) return classesOf(el).includes(t.cls);
  if (t.attr !== undefined) {
    const got = el.getAttribute(SVG.has(el.type) ? t.attr : t.attr.toLowerCase());
    if (got === null) return false;
    if (t.op === null) return true;
    const [v, w] = t.folded ? [got.toLowerCase(), t.value.toLowerCase()] : [got, t.value];
    switch (t.op) {
      case "=":
        return v === w;
      case "~=":
        return w !== "" && v.split(/\s+/).includes(w);
      case "|=":
        return v === w || v.startsWith(`${w}-`);
      case "^=":
        return w !== "" && v.startsWith(w);
      case "$=":
        return w !== "" && v.endsWith(w);
      case "*=":
        return w !== "" && v.includes(w);
    }
    return false;
  }
  const kids = () => (siblings(el) ?? [el]).filter(isElement);
  switch (t.pseudo) {
    case "not":
      return !t.list.some((c) => matchComplex(el, c, scope));
    case "is":
    case "where":
    case "matches":
    case "-webkit-any":
      return t.list.some((c) => matchComplex(el, c, scope));
    case "first-child":
      return kids()[0] === el;
    case "last-child":
      return kids().at(-1) === el;
    case "only-child":
      return kids().length === 1;
    case "first-of-type":
      return ofType(el)[0] === el;
    case "last-of-type":
      return ofType(el).at(-1) === el;
    case "only-of-type":
      return ofType(el).length === 1;
    case "nth-child":
    case "nth-last-child": {
      const among = t.nth.of ? kids().filter((k) => t.nth.of.some((c) => matchComplex(k, c, scope))) : kids();
      return among.includes(el) && fits(t.nth, position(el, among, t.pseudo === "nth-last-child"));
    }
    case "nth-of-type":
    case "nth-last-of-type":
      return fits(t.nth, position(el, ofType(el), t.pseudo === "nth-last-of-type"));
    case "empty":
      return el.__nodes.every((n) => n instanceof CommentNode || (n instanceof TextNode && n.data === ""));
    case "root":
      return false;
    case "scope":
      return scope ? el === scope : false;
    case "link":
    case "any-link":
      return (el.type === "a" || el.type === "area") && el.getAttribute("href") !== null;
    case "checked":
      return !!(el.props.checked || el.props.selected);
    case "disabled":
      return !!el.props.disabled;
    case "enabled":
      return !el.props.disabled;
    case "defined":
      return true;
  }
  if (DYNAMIC.has(t.pseudo)) return false;
  throw cant(`ngm can't match :${t.pseudo}${t.arg !== undefined ? `(${t.arg})` : ""} from code yet`);
};

const matchCompound = (el, tests, scope) => tests.every((t) => test(el, t, scope));

const matchComplex = (el, parts, scope) => {
  const at = (node, k) => {
    if (!matchCompound(node, parts[k], scope)) return false;
    if (k === 0) return true;
    const combinator = parts[k - 1];
    if (combinator === ">") {
      const p = elementParent(node);
      return !!p && at(p, k - 2);
    }
    if (combinator === " ") {
      for (let p = elementParent(node); p; p = elementParent(p)) if (at(p, k - 2)) return true;
      return false;
    }
    const before = (n) => {
      const list = siblings(n);
      return list ? list.slice(0, list.indexOf(n)).filter(isElement).reverse() : [];
    };
    if (combinator === "+") {
      const s = before(node)[0];
      return !!s && at(s, k - 2);
    }
    return before(node).some((s) => at(s, k - 2));
  };
  return at(el, parts.length - 1);
};

// ---------------------------------------------------------------- style sheets from code

/** The rules of a sheet's text, each whole: what cssRules lists. */
const splitRules = (css) => {
  const rules = [];
  let depth = 0;
  let start = 0;
  for (let i = 0; i < css.length; i++) {
    const c = css[i];
    if (c === "/" && css[i + 1] === "*") {
      const end = css.indexOf("*/", i + 2);
      i = end < 0 ? css.length : end + 1;
    } else if (c === '"' || c === "'") {
      for (i++; i < css.length && css[i] !== c; i++) if (css[i] === "\\") i++;
    } else if (c === "{") depth++;
    else if (c === "}" || (c === ";" && depth === 0)) {
      if (c === "}") depth = Math.max(0, depth - 1);
      if (depth === 0) {
        const rule = css.slice(start, i + 1).trim();
        if (rule && rule !== ";") rules.push(rule);
        start = i + 1;
      }
    }
  }
  const rest = css.slice(start).trim();
  if (rest) rules.push(rest);
  return rules;
};

/**
 * A `<style>`'s sheet, as CSS-in-JS libraries write to it (styled-components,
 * emotion): rules inserted and deleted one at a time. What it holds is
 * what the page's sheets get (`__sheetText`).
 */
class CSSStyleSheet {
  constructor(owner, text) {
    this.ownerNode = owner;
    this.__from = text;
    this.__rules = splitRules(text);
    this.__list = null;
    this.disabled = false;
  }
  get cssRules() {
    return (this.__list ??= this.__rules.map((cssText) => ({ cssText, parentStyleSheet: this })));
  }
  get rules() {
    return this.cssRules;
  }
  get type() {
    return "text/css";
  }
  get href() {
    return null;
  }
  get media() {
    const mediaText = this.ownerNode?.getAttribute("media") ?? "";
    return { mediaText, length: mediaText ? 1 : 0 };
  }
  insertRule(rule, index = 0) {
    index = Number(index) || 0;
    if (index < 0 || index > this.__rules.length) throw new RangeError(`insertRule(): index ${index} is past the sheet's ${this.__rules.length} rules`);
    const text = String(rule).trim();
    if (!text) throw new SyntaxError("insertRule(): no rule given");
    this.__rules.splice(index, 0, text);
    this.__list = null;
    changed();
    return index;
  }
  deleteRule(index) {
    index = Number(index) || 0;
    if (index < 0 || index >= this.__rules.length) throw new RangeError(`deleteRule(): no rule ${index}`);
    this.__rules.splice(index, 1);
    this.__list = null;
    changed();
  }
  addRule(selector, style, index = this.__rules.length) {
    this.insertRule(`${selector} { ${style} }`, index);
    return -1;
  }
  removeRule(index = 0) {
    this.deleteRule(index);
  }
}

Object.defineProperty(SheetElement.prototype, "sheet", {
  get() {
    if (this.type !== "style" || !connected(this)) return null;
    const css = text(this);
    if (!this.__sheet || this.__sheet.__from !== css) this.__sheet = new CSSStyleSheet(this, css);
    return this.__sheet;
  },
  configurable: true,
});
/** What the page's sheets get from a `<style>`: its rules, once code has its sheet. */
SheetElement.prototype.__sheetText = function () {
  const sheet = this.__sheet;
  return sheet && sheet.__from === text(this) ? sheet.__rules.join("\n") : null;
};

// ---------------------------------------------------------------- getComputedStyle

const SIDES = ["Top", "Right", "Bottom", "Left"];

// What a property not set anywhere computes to, for those that aren't
// inherited (an inherited one is in each element's style).
const INITIAL = {
  // The page's boxes are sized by their borders (as Remotion's page has them).
  boxSizing: "border-box",
  position: "static",
  float: "none",
  cssFloat: "none",
  zIndex: "auto",
  overflow: "visible",
  overflowX: "visible",
  overflowY: "visible",
  transform: "none",
  filter: "none",
  backdropFilter: "none",
  mixBlendMode: "normal",
  isolation: "auto",
  clipPath: "none",
  maskImage: "none",
  backgroundImage: "none",
  backgroundColor: "rgba(0, 0, 0, 0)",
  boxShadow: "none",
  textShadow: "none",
  borderTopStyle: "none",
  borderRightStyle: "none",
  borderBottomStyle: "none",
  borderLeftStyle: "none",
  outlineStyle: "none",
  marginTop: "0px",
  marginRight: "0px",
  marginBottom: "0px",
  marginLeft: "0px",
  flexDirection: "row",
  flexWrap: "nowrap",
  flexGrow: "0",
  flexShrink: "1",
  flexBasis: "auto",
  justifyContent: "normal",
  alignItems: "normal",
  alignSelf: "auto",
  alignContent: "normal",
  order: "0",
  gap: "normal",
  rowGap: "normal",
  columnGap: "normal",
  objectFit: "fill",
  willChange: "auto",
  pointerEvents: "auto",
  userSelect: "auto",
  cursor: "auto",
  writingMode: "horizontal-tb",
  direction: "ltr",
  whiteSpace: "normal",
  fontVariant: "normal",
  textDecorationLine: "none",
  verticalAlign: "baseline",
  animationName: "none",
  transitionProperty: "all",
};

/**
 * getComputedStyle(): sizes as the page was laid out (width, height,
 * padding, border widths) and the rest as the renderer's cascade has it
 * (`Computed::resolved`): keywords, numbers, colors as rgb(), lengths in
 * px, custom properties. What it can't give back yet stops the render.
 */
const computedStyle = (element) => {
  if (!(element instanceof Element)) throw new TypeError("getComputedStyle(): give it an element");
  const value = (name) => {
    const b = () => boxOf(element, "getComputedStyle");
    if (name === "width" || name === "height") {
      const box = b();
      if (box.none || box.lines) return "auto";
      // As the box is sized: its border box unless content-box is asked for.
      if (!laidOut.styled) laidOut.styled = true;
      const sizes = sizesOf(element);
      const [w, h] = boxOf(element, "getComputedStyle").style?.boxSizing === "content-box" ? sizes.content : sizes.border;
      return `${name === "width" ? w : h}px`;
    }
    const side = SIDES.findIndex((s) => name === `padding${s}` || name === `border${s}Width`);
    if (side >= 0 && !b().none) return `${(name.startsWith("padding") ? b().padding : b().border)[side]}px`;
    if (!laidOut.styled) laidOut.styled = true;
    const box = b();
    if (box.none) {
      if (name === "display") return "none";
      throw cant(`ngm can't read getComputedStyle().${name} of <${element.type}>, which isn't shown, yet`);
    }
    const style = box.style ?? {};
    if (Object.hasOwn(style, name)) return style[name];
    if (name.startsWith("--")) return "";
    if (Object.hasOwn(INITIAL, name)) return INITIAL[name];
    throw cant(`ngm can't read getComputedStyle().${name} of <${element.type}> yet: it gives sizes, keywords, numbers, colors, lengths in px and custom properties`);
  };
  return new Proxy(
    {},
    {
      get(_, key) {
        if (typeof key !== "string") return undefined;
        if (key === "getPropertyValue") return (name) => (String(name).startsWith("--") ? value(String(name).trim()) : value(camel(String(name))));
        if (key === "getPropertyPriority") return () => "";
        if (key === "toJSON" || key === "then") return undefined;
        return value(key);
      },
    },
  );
};

// ---------------------------------------------------------------- the document and the window

const viewport = () => roots.find((r) => r.viewport)?.viewport ?? [0, 0];
const html = new Element("html", {});
for (const place of [head, body]) place.__parent = html;
html.__nodes = [head, body];
const ignored = () => {};

const document = (globalThis.document ??= {});
Object.assign(document, {
  head,
  body,
  documentElement: html,
  nodeType: 9,
  nodeName: "#document",
  readyState: "complete",
  visibilityState: "visible",
  hidden: false,
  title: "",
  cookie: "",
  characterSet: "UTF-8",
  compatMode: "CSS1Compat",
  createTextNode: (data) => new TextNode(String(data)),
  createComment: (data) => new CommentNode(data),
  createDocumentFragment: () => new Fragment(),
  createElementNS: (ns, tag) => (String(ns).endsWith("/svg") ? (String(tag) === "image" && made.image ? made.image() : new Element(String(tag), {})) : document.createElement(tag)),
  getElementById(id) {
    for (const place of [head, body, ...roots]) {
      const found = byId(place, String(id));
      if (found) return found;
    }
    return null;
  },
  querySelector: (selector) => select(document, selector, true)[0] ?? null,
  querySelectorAll: (selector) => select(document, selector, false),
  getElementsByClassName: (names) => [head, body, ...roots].flatMap((place) => Element.prototype.getElementsByClassName.call(place, names)),
  getElementsByTagName: (tag) => [head, body, ...roots].flatMap((place) => Element.prototype.getElementsByTagName.call(place, tag)),
  contains: (node) => connected(node),
  addEventListener: ignored,
  removeEventListener: ignored,
  dispatchEvent: () => true,
  hasFocus: () => false,
});
Object.defineProperties(document, {
  styleSheets: {
    get: () => [...head.__nodes, ...body.__nodes].map((n) => (n instanceof SheetElement ? n.sheet : null)).filter(Boolean),
    configurable: true,
  },
  activeElement: { get: () => body, configurable: true },
  defaultView: { get: () => globalThis, configurable: true },
});

// The window: a page the video's size that is never scrolled, resized or
// clicked, in light mode, as Remotion's headless Chromium is.
globalThis.window ??= globalThis;
globalThis.self ??= globalThis;
globalThis.devicePixelRatio ??= 1;
for (const [name, i] of [["innerWidth", 0], ["innerHeight", 1], ["outerWidth", 0], ["outerHeight", 1]]) {
  if (!(name in globalThis)) Object.defineProperty(globalThis, name, { get: () => viewport()[i], configurable: true });
}
for (const name of ["scrollX", "scrollY", "pageXOffset", "pageYOffset"]) globalThis[name] ??= 0;
globalThis.screen ??= {
  get width() {
    return viewport()[0];
  },
  get height() {
    return viewport()[1];
  },
  get availWidth() {
    return viewport()[0];
  },
  get availHeight() {
    return viewport()[1];
  },
  colorDepth: 24,
  pixelDepth: 24,
};
globalThis.addEventListener ??= ignored;
globalThis.removeEventListener ??= ignored;
globalThis.dispatchEvent ??= () => true;
globalThis.scrollTo ??= ignored;
globalThis.scrollBy ??= ignored;
globalThis.scroll ??= ignored;
globalThis.getComputedStyle ??= computedStyle;
globalThis.matchMedia ??= (query) => {
  const media = String(query);
  const [w, h] = viewport();
  return { matches: globalThis.__ngm_media(media, w, h), media, onchange: null, addListener: ignored, removeListener: ignored, addEventListener: ignored, removeEventListener: ignored, dispatchEvent: () => true };
};
globalThis.location ??= {
  href: "http://localhost:3000/",
  origin: "http://localhost:3000",
  protocol: "http:",
  host: "localhost:3000",
  hostname: "localhost",
  port: "3000",
  pathname: "/",
  search: "",
  hash: "",
  assign: ignored,
  replace: ignored,
  reload: ignored,
  toString: () => "http://localhost:3000/",
};
globalThis.navigator ??= {
  userAgent: "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) HeadlessChrome/140.0.0.0 Safari/537.36",
  language: "en-US",
  languages: ["en-US"],
  platform: "MacIntel",
  vendor: "Google Inc.",
  hardwareConcurrency: 8,
  maxTouchPoints: 0,
  onLine: true,
  cookieEnabled: false,
  webdriver: false,
};
const kind = (test) =>
  class {
    static [Symbol.hasInstance](x) {
      return test(x);
    }
  };
globalThis.Node ??= kind((x) => x instanceof Element || x instanceof TextNode || x instanceof CommentNode);
globalThis.Element ??= kind(isElement);
globalThis.HTMLElement ??= kind((x) => isElement(x) && !SVG.has(x.type));
globalThis.SVGElement ??= kind((x) => isElement(x) && SVG.has(x.type));
globalThis.Text ??= TextNode;
globalThis.Comment ??= CommentNode;
globalThis.DocumentFragment ??= Fragment;
globalThis.CSSStyleSheet ??= CSSStyleSheet;
