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

const layout = (what) => new Error(`ngm can't tell where or how big an element is laid out from JavaScript yet (${what}); size it with CSS, or from the composition's width and height`);
const notDone = (what) => new Error(`ngm can't ${what} on an element yet`);

/** An element's `style`: a CSSStyleDeclaration over its inline style. */
function styleOf(element) {
  const s = element.__style;
  const set = (name, value, priority) => {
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

const text = (node) => (node.text !== undefined ? String(node.text) : (node.children ?? []).map(text).join(""));

export class Element {
  constructor(type, props) {
    this.type = type;
    // Live: what React last set, and what the page set since.
    this.props = {};
    this.__style = {};
    this.children = [];
    this.__update({}, props);
  }

  /** React's new props, applied as React DOM applies them: only what changed. */
  __update(old, props) {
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
    if (name === "style") this.style.cssText = String(value);
    else this.props[propName(name)] = String(value);
  }
  removeAttribute(name) {
    name = String(name);
    if (name === "style") this.style.cssText = "";
    else delete this.props[propName(name)];
  }
  hasAttribute(name) {
    return this.getAttribute(name) !== null;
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
    delete this.props.dangerouslySetInnerHTML;
    const s = v === null || v === undefined ? "" : String(v);
    this.children = s === "" ? [] : [{ text: s }];
  }
  get innerText() {
    return text(this);
  }
  set innerText(v) {
    // Line breaks become <br>s, as the DOM makes them.
    delete this.props.dangerouslySetInnerHTML;
    const lines = String(v ?? "").split(/\r\n|\r|\n/);
    this.children = lines.flatMap((line, i) => [...(i ? [new Element("br", {})] : []), ...(line ? [{ text: line }] : [])]);
  }
  get innerHTML() {
    const html = this.props.dangerouslySetInnerHTML?.__html;
    if (typeof html === "string") return html;
    throw notDone("read innerHTML");
  }
  set innerHTML(v) {
    this.children = [];
    this.props.dangerouslySetInnerHTML = { __html: String(v ?? "") };
  }

  // Children put in by code (React moves its own). A string is text.
  appendChild(child) {
    return this.insertBefore(child, null);
  }
  append(...nodes) {
    for (const node of nodes) this.insertBefore(typeof node === "object" && node !== null ? node : { text: String(node) }, null);
  }
  insertBefore(child, before) {
    if (typeof child !== "object" || child === null || (child.text === undefined && !(child instanceof Element))) throw new TypeError("appendChild() and insertBefore() take a node");
    const at = before === null || before === undefined ? -1 : this.children.indexOf(before);
    if (before && at < 0) throw new Error("insertBefore(): the node to put it before isn't a child of this element");
    this.__taking?.(child);
    child.__parent?.removeChild(child);
    this.children.splice(at < 0 ? this.children.length : at, 0, child);
    child.__parent = this;
    child.__placed?.();
    return child;
  }
  removeChild(child) {
    const at = this.children.indexOf(child);
    if (at < 0) throw new Error("removeChild(): the node isn't a child of this element");
    this.children.splice(at, 1);
    child.__parent = null;
    return child;
  }
  remove() {
    this.__parent?.removeChild(this);
  }
  contains(node) {
    return node === this || this.children.some((child) => child === node || (child instanceof Element && child.contains(node)));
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
    throw new Error("ngm can't run element.animate(): it moves on a clock, not with the frame; animate from useCurrentFrame()");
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
  set scrollTop(_) {
    throw notDone("scroll (scrollTop)");
  }
  set scrollLeft(_) {
    throw notDone("scroll (scrollLeft)");
  }

  getBoundingClientRect() {
    throw layout("getBoundingClientRect");
  }
  getClientRects() {
    throw layout("getClientRects");
  }
  getBBox() {
    if (!GEOMETRY.has(this.type)) throw layout(`getBBox on <${this.type}>`);
    const [, , , x, y, width, height] = this.__shape("getBBox");
    return { x, y, width, height };
  }
  getComputedTextLength() {
    throw layout("getComputedTextLength");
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

for (const name of ["offsetWidth", "offsetHeight", "offsetTop", "offsetLeft", "clientWidth", "clientHeight", "clientTop", "clientLeft", "scrollWidth", "scrollHeight", "scrollTop", "scrollLeft"]) {
  const own = Object.getOwnPropertyDescriptor(Element.prototype, name);
  Object.defineProperty(Element.prototype, name, {
    get() {
      throw layout(name);
    },
    set: own?.set,
    configurable: true,
  });
}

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
 * style sheets there (web fonts, mostly), which go with every frame; what
 * would be drawn there isn't part of the video.
 */
class Outside extends Element {
  __taking(child) {
    const tag = child.type;
    if (child.text !== undefined || tag === "style" || tag === "link" || tag === "meta" || tag === "title") return;
    if (tag === "script") {
      const src = child.src ?? child.props?.src;
      throw new Error(`ngm can't run a <script> added to the page${src ? ` (${src})` : ""}; install the package and import it instead`);
    }
    throw new Error(`ngm draws what the composition renders: a <${tag}> added to document.${this.type} from code isn't part of it. Render it from a component`);
  }
}

export const head = new Outside("head", {});
export const body = new Outside("body", {});
/** What React renders into, to find elements in by id. */
export const roots = [];

const byId = (node, id) => {
  for (const child of node.children ?? []) {
    if (!(child instanceof Element)) continue;
    if (child.props.id === id) return child;
    const inside = byId(child, id);
    if (inside) return inside;
  }
  return null;
};

globalThis.document ??= {};
globalThis.document.head ??= head;
globalThis.document.body ??= body;
globalThis.document.createTextNode ??= (text) => ({ text: String(text) });
globalThis.document.getElementById ??= (id) => {
  for (const place of [head, body, ...roots]) {
    const found = byId(place, String(id));
    if (found) return found;
  }
  return null;
};
