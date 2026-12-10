// <canvas> and its 2D context. Nothing is drawn here: each call is kept as
// the renderer's nodes (a path in a group placed by the transform, inside
// groups for the clip and the compositing), which the frame carries to the
// renderer. It draws them into a picture as big as the canvas's bitmap and
// puts that on the page as Chromium does, scaled bilinearly to the box.
//
// Text is laid out by the renderer's text engine, as the page's text is
// (`__ngm_measure_text` measures it the same way).
//
// Pictures (`drawImage`) are files the renderer reads, placed as Chromium
// places them; a canvas drawn on another is its nodes, read as a picture.
//
// What isn't done throws, saying what: stroked text, SVG filters, reading
// pixels back.

import { Element, SheetElement, cant, changed, made } from "./element.js";
import { getMediaInfo } from "./video.js";

const TAU = Math.PI * 2;
const IDENTITY = [1, 0, 0, 1, 0, 0];

/** m, then n (as transform(n) does to a context whose matrix is m). */
const mul = (m, n) => [
  m[0] * n[0] + m[2] * n[1],
  m[1] * n[0] + m[3] * n[1],
  m[0] * n[2] + m[2] * n[3],
  m[1] * n[2] + m[3] * n[3],
  m[0] * n[4] + m[2] * n[5] + m[4],
  m[1] * n[4] + m[3] * n[5] + m[5],
];
const apply = (m, x, y) => [m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]];
const invert = (m) => {
  const det = m[0] * m[3] - m[1] * m[2];
  if (!det || !Number.isFinite(det)) return null;
  return [m[3] / det, -m[1] / det, -m[2] / det, m[0] / det, (m[2] * m[5] - m[3] * m[4]) / det, (m[1] * m[4] - m[0] * m[5]) / det];
};
const isIdentity = (m) => m[0] === 1 && m[1] === 0 && m[2] === 0 && m[3] === 1 && m[4] === 0 && m[5] === 0;
const finite = (...v) => v.every(Number.isFinite);

const notDone = (what) => cant(`ngm can't ${what} in a <canvas> yet`);
/** A number as WebIDL makes it a `long`: truncated, wrapped to 32 bits. */
const long = (v) => Number(v) | 0;
const domError = (name, message) => {
  const e = new Error(message);
  e.name = name;
  return e;
};

// ---------------------------------------------------------------- colors

/** A CSS color as `#rrggbbaa`, or null where Chromium would ignore it. */
function parseColor(value) {
  if (typeof value !== "string") value = String(value);
  const v = value.trim().toLowerCase();
  if (v === "currentcolor") throw notDone("use currentcolor (the canvas element's color)");
  return globalThis.__ngm_color(v) ?? null;
}

/** As Chromium gives a color back: #rrggbb when opaque, else rgba(). */
function serializeColor(hex) {
  const n = (i) => parseInt(hex.slice(i, i + 2), 16);
  const a = n(7);
  if (a === 255) return hex.slice(0, 7);
  // The shortest decimal that is this alpha in 8 bits.
  let alpha = String(a / 255);
  for (let digits = 1; digits <= 4; digits++) {
    const s = (a / 255).toFixed(digits);
    if (Math.round(Number(s) * 255) === a) {
      alpha = String(Number(s));
      break;
    }
  }
  return `rgba(${n(1)}, ${n(3)}, ${n(5)}, ${alpha})`;
}

const alphaOf = (hex) => parseInt(hex.slice(7, 9), 16) / 255;

// ---------------------------------------------------------------- fonts

// ctx.font is CSS's font shorthand, as Chromium's canvas takes it
// (measured): [style] [variant] [weight] [stretch] size[/line-height]
// family, each at most once; what it doesn't take leaves the font as it
// was. Sizes relative to the canvas element's font (em, %, larger…) and
// bolder/lighter are kept, and stop the render when text is drawn: what
// the element's font is can't be known from here.
const SIZES = { "xx-small": 9, "x-small": 10, small: 13, medium: 16, large: 18, "x-large": 24, "xx-large": 32, "xxx-large": 48 };
const UNITS = { px: 1, pt: 4 / 3, pc: 16, in: 96, cm: 96 / 2.54, mm: 96 / 25.4, q: 96 / 101.6 };
const STRETCHES = new Set(["ultra-condensed", "extra-condensed", "condensed", "semi-condensed", "semi-expanded", "expanded", "extra-expanded", "ultra-expanded"]);
const GENERICS = new Set(["serif", "sans-serif", "monospace", "cursive", "fantasy", "system-ui", "ui-serif", "ui-sans-serif", "ui-monospace", "ui-rounded", "math", "emoji", "fangsong"]);
const WIDE = new Set(["inherit", "initial", "unset", "revert", "revert-layer", "default"]);
const SYSTEM_FONTS = new Set(["caption", "icon", "menu", "message-box", "small-caption", "status-bar"]);
const IDENT = /^-?[_a-zA-Z\u0080-\uffff][-_a-zA-Z0-9\u0080-\uffff]*$/;

function parseFont(text) {
  const s = String(text).trim();
  if (/!\s*important|var\(|env\(|attr\(/i.test(s)) return null;
  if (SYSTEM_FONTS.has(s.toLowerCase())) return { system: s.toLowerCase() };
  let i = 0;
  const space = () => {
    while (i < s.length && /\s/.test(s[i])) i++;
  };
  const token = () => {
    space();
    const start = i;
    if (/^calc\(/i.test(s.slice(i))) {
      let depth = 0;
      for (; i < s.length; i++) {
        if (s[i] === "(") depth++;
        else if (s[i] === ")" && --depth === 0) {
          i++;
          break;
        }
      }
    } else while (i < s.length && !/[\s/,]/.test(s[i])) i++;
    return s.slice(start, i);
  };
  const font = { style: "normal", variant: "normal", weight: 400, stretch: "normal", size: 0, relative: null, family: [] };
  const seen = new Set();
  let normals = 0;
  let size = null;
  for (;;) {
    const t = token();
    if (!t) return null;
    const l = t.toLowerCase();
    const once = (k) => {
      if (seen.has(k)) throw null;
      seen.add(k);
    };
    try {
      if (l === "normal") normals++;
      else if (l === "italic" || l === "oblique") {
        once("style");
        font.style = "italic";
        if (l === "oblique") {
          const at = i;
          const angle = token();
          if (/^[-+]?[\d.]+(deg|grad|rad|turn)$/i.test(angle)) font.oblique = angle;
          else i = at;
        }
      } else if (l === "small-caps") {
        once("variant");
        font.variant = "small-caps";
      } else if (l === "bold" || l === "bolder" || l === "lighter" || /^\d+(\.\d+)?$/.test(l)) {
        once("weight");
        if (l === "bold") font.weight = 700;
        else if (l === "bolder" || l === "lighter") font.weight = l;
        else {
          const w = Number(l);
          if (!(w >= 1 && w <= 1000)) return null;
          font.weight = w;
        }
      } else if (STRETCHES.has(l)) {
        once("stretch");
        font.stretch = l;
      } else {
        size = t;
        break;
      }
    } catch {
      return null;
    }
    if (normals + seen.size > 4) return null;
  }
  const l = size.toLowerCase();
  const m = /^([-+]?(?:\d+\.?\d*|\.\d+)(?:e[-+]?\d+)?)([a-z%]*)$/.exec(l);
  if (SIZES[l] !== undefined) font.size = SIZES[l];
  else if (l === "larger" || l === "smaller" || l.startsWith("calc(")) font.relative = size;
  else if (m) {
    const v = Number(m[1]);
    if (v < 0) return null;
    if (UNITS[m[2]] !== undefined) font.size = v * UNITS[m[2]];
    else if (["em", "rem", "%", "ex", "ch", "cap", "ic", "lh", "rlh", "vw", "vh", "vmin", "vmax"].includes(m[2])) font.relative = size;
    else return null;
  } else return null;
  // A line height after a slash is taken and dropped.
  space();
  if (s[i] === "/") {
    i++;
    if (!token()) return null;
  }
  // The families: quoted, or words, separated by commas.
  space();
  const rest = s.slice(i);
  if (!rest) return null;
  for (const part of splitFamilies(rest)) {
    const f = part.trim();
    if (!f) return null;
    const quoted = /^(["'])(.*)\1$/s.exec(f);
    if (quoted) font.family.push({ name: quoted[2], quoted: true });
    else {
      const words = f.split(/\s+/);
      if (!words.every((w) => IDENT.test(w))) return null;
      const name = words.join(" ");
      if (words.length === 1 && WIDE.has(name.toLowerCase())) return null;
      font.family.push({ name, quoted: false });
    }
  }
  return font;
}

function splitFamilies(text) {
  const out = [];
  let quote = null, start = 0;
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (quote) {
      if (c === quote) quote = null;
    } else if (c === '"' || c === "'") quote = c;
    else if (c === ",") {
      out.push(text.slice(start, i));
      start = i + 1;
    }
  }
  out.push(text.slice(start));
  return out;
}

const familyName = ({ name, quoted }) => {
  // Generic families stay words; other names one word unless they need quotes.
  if (!quoted && GENERICS.has(name.toLowerCase())) return name.toLowerCase();
  return IDENT.test(name) && !GENERICS.has(name.toLowerCase()) && !WIDE.has(name.toLowerCase()) ? name : JSON.stringify(name);
};

/** ctx.font as Chromium writes it back: style, weight, variant, size, families. */
function serializeFont(font) {
  if (font.system) return font.system;
  const parts = [];
  if (font.style !== "normal") parts.push(font.style);
  const w = font.weight;
  if (w === 700 || w === "bolder") parts.push("bold");
  else if (w === "lighter") parts.push("100");
  else if (w !== 400) parts.push(String(w));
  if (font.variant !== "normal") parts.push(font.variant);
  parts.push(font.relative ?? `${Number(font.size.toPrecision(6))}px`);
  return `${parts.join(" ")} ${font.family.map(familyName).join(", ")}`;
}

// ---------------------------------------------------------------- gradients

export class CanvasGradient {
  #kind;
  #at;
  #stops = [];
  constructor(kind, at) {
    this.#kind = kind;
    this.#at = at;
  }
  addColorStop(offset, color) {
    offset = Number(offset);
    if (!Number.isFinite(offset)) throw new TypeError("addColorStop: the offset is not a finite number");
    if (offset < 0 || offset > 1) throw domError("IndexSizeError", `addColorStop: the offset ${offset} is outside 0 to 1`);
    const c = parseColor(color);
    if (c === null) throw domError("SyntaxError", `addColorStop: ${JSON.stringify(String(color))} is not a color`);
    // In order of offset; at one offset, in the order added.
    let i = this.#stops.length;
    while (i > 0 && this.#stops[i - 1][0] > offset) i--;
    this.#stops.splice(i, 0, [offset, c]);
  }
  /** The renderer's paint; colors between stops are mixed unpremultiplied. */
  get __paint() {
    const a = this.#at;
    const none = "#00000000";
    if (this.#stops.length === 0) return none;
    const stops = this.#stops.map((s) => [s[0], s[1]]);
    switch (this.#kind) {
      case "linear":
        if (a[0] === a[2] && a[1] === a[3]) return none;
        return { linear: a, stops, straight: true };
      case "radial":
        if (a[0] === a[3] && a[1] === a[4] && a[2] === a[5]) return none;
        return { conical: a, stops, straight: true };
      default:
        return { sweep: [a[1], a[2], a[0], a[0] + TAU], stops, straight: true };
    }
  }
}

// ---------------------------------------------------------------- patterns

const MADE = Symbol("pattern");
const REPETITIONS = new Set(["repeat", "repeat-x", "repeat-y", "no-repeat"]);

/**
 * A picture or a canvas repeated, in the user's space where it is drawn
 * (then through its own `setTransform`). A canvas is taken as it is when
 * the pattern is made. It is drawn as the renderer's nodes: a picture
 * repeated (Vello reads it wrapped around), a canvas's nodes as a bitmap
 * read wrapped around (`Group::tiles`); on the axes that don't repeat,
 * cut to the picture.
 */
export class CanvasPattern {
  #from;
  #repeat;
  #m = IDENTITY;
  constructor(key, from, repeat) {
    if (key !== MADE) throw new TypeError("Illegal constructor");
    this.#from = from;
    this.#repeat = repeat;
  }
  setTransform(m) {
    const v = m === undefined ? IDENTITY : matrixOf(m);
    if (finite(...v)) this.#m = v;
  }
  /**
   * The nodes that cover `box` ([x0, y0, x1, y1], in the user's space)
   * with the pattern, faded by `alpha`, read with `smoothing`.
   */
  __nodes(box, alpha, smoothing) {
    const { w, h } = this.#from;
    const inv = invert(this.#m);
    if (!inv) return [];
    // The box in the pattern's own space, and the tiles over it.
    const corners = [[box[0], box[1]], [box[2], box[1]], [box[0], box[3]], [box[2], box[3]]].map(([x, y]) => apply(inv, x, y));
    const xs = corners.map((c) => c[0]);
    const ys = corners.map((c) => c[1]);
    const rx = this.#repeat === "repeat" || this.#repeat === "repeat-x";
    const ry = this.#repeat === "repeat" || this.#repeat === "repeat-y";
    let [x0, x1] = rx ? [Math.floor(Math.min(...xs)) - 1, Math.ceil(Math.max(...xs)) + 1] : [0, w];
    let [y0, y1] = ry ? [Math.floor(Math.min(...ys)) - 1, Math.ceil(Math.max(...ys)) + 1] : [0, h];
    if (x1 <= x0 || y1 <= y0) return [];
    const tiles = rx || ry;
    let node;
    if (this.#from.path) {
      node = { k: "image", src: this.#from.path, x: 0, y: 0, width: w, height: h, smoothing, opacity: alpha };
      if (tiles) node.repeat = [x0, y0, x1 - x0, y1 - y0];
    } else {
      node = { k: "group", bitmap: [w, h], pixelated: smoothing === "none", children: JSON.parse(JSON.stringify(this.#from.nodes)) };
      if (tiles) node.tiles = [x0, y0, x1 - x0, y1 - y0];
      if (alpha < 1) node = { k: "group", opacity: alpha, children: [node] };
    }
    // A canvas repeated one way only is cut to its height (or width) the other.
    if (!this.#from.path && tiles && !(rx && ry)) node = { k: "group", clip: { x: x0, y: y0, width: x1 - x0, height: y1 - y0 }, children: [node] };
    return [placed(node, this.#m)];
  }
}

// ---------------------------------------------------------------- paths

/**
 * Path data, kept as SVG path commands with absolute coordinates in the
 * space it is built in (a context's own path: the canvas's pixels, each
 * point placed by the transform when it was added).
 */
class Builder {
  d = [];
  // The current subpath's first point, its last, and whether a closed
  // subpath left the next one to start at its first point.
  start = null;
  last = null;
  reopen = false;

  clear() {
    this.d = [];
    this.start = this.last = null;
    this.reopen = false;
  }
  copy() {
    const b = new Builder();
    b.d = this.d.slice();
    b.start = this.start;
    b.last = this.last;
    b.reopen = this.reopen;
    return b;
  }
  get empty() {
    return this.last === null;
  }
  #open() {
    if (this.reopen) {
      this.d.push("M", this.start[0], this.start[1]);
      this.reopen = false;
    }
  }
  moveTo(p) {
    this.d.push("M", p[0], p[1]);
    this.start = this.last = p;
    this.reopen = false;
  }
  /** Canvas's "ensure there is a subpath". */
  ensure(p) {
    if (this.last === null) this.moveTo(p);
  }
  lineTo(p) {
    if (this.last === null) return this.moveTo(p);
    this.#open();
    this.d.push("L", p[0], p[1]);
    this.last = p;
  }
  quadTo(c, p) {
    this.ensure(c);
    this.#open();
    this.d.push("Q", c[0], c[1], p[0], p[1]);
    this.last = p;
  }
  cubicTo(c1, c2, p) {
    this.ensure(c1);
    this.#open();
    this.d.push("C", c1[0], c1[1], c2[0], c2[1], p[0], p[1]);
    this.last = p;
  }
  close() {
    if (this.last === null) return;
    this.d.push("Z");
    this.last = this.start;
    this.reopen = true;
  }
  /** Another path's commands, each point through `m`. */
  append(other, m) {
    const d = other.d;
    for (let i = 0; i < d.length; ) {
      const op = d[i++];
      const pt = () => {
        const p = apply(m, d[i], d[i + 1]);
        i += 2;
        return p;
      };
      if (op === "M") this.moveTo(pt());
      else if (op === "L") this.lineTo(pt());
      else if (op === "Q") {
        const c = pt();
        this.quadTo(c, pt());
      } else if (op === "C") {
        const c1 = pt();
        const c2 = pt();
        this.cubicTo(c1, c2, pt());
      } else this.close();
    }
  }
  /** The SVG path data, each point through `m` if given. */
  svg(m) {
    if (!m || isIdentity(m)) return this.d.join(" ");
    const out = [];
    const d = this.d;
    for (let i = 0; i < d.length; ) {
      const op = d[i++];
      out.push(op);
      const n = op === "M" || op === "L" ? 1 : op === "Q" ? 2 : op === "C" ? 3 : 0;
      for (let k = 0; k < n; k++) {
        const p = apply(m, d[i], d[i + 1]);
        out.push(p[0], p[1]);
        i += 2;
      }
    }
    return out.join(" ");
  }
  /** The box the points (control points too) are in. */
  bounds() {
    let [x0, y0, x1, y1] = [Infinity, Infinity, -Infinity, -Infinity];
    for (let i = 0; i < this.d.length; i++) {
      if (typeof this.d[i] !== "number") continue;
      const x = this.d[i];
      const y = this.d[++i];
      x0 = Math.min(x0, x);
      y0 = Math.min(y0, y);
      x1 = Math.max(x1, x);
      y1 = Math.max(y1, y);
    }
    return x0 <= x1 ? [x0, y0, x1 - x0, y1 - y0] : [0, 0, 0, 0];
  }
}

/**
 * An arc of the ellipse about (x, y) with radii rx, ry turned by `rot`,
 * from angle a0 through `sweep` (radians, clockwise on the screen), as
 * cubics of at most a quarter turn each, through `m`: joined to the path
 * by a line, or starting it.
 */
function arcInto(b, m, x, y, rx, ry, rot, a0, sweep) {
  const cos = Math.cos(rot);
  const sin = Math.sin(rot);
  const at = (a) => {
    const ex = rx * Math.cos(a);
    const ey = ry * Math.sin(a);
    return [x + ex * cos - ey * sin, y + ex * sin + ey * cos];
  };
  const tangent = (a) => {
    const dx = -rx * Math.sin(a);
    const dy = ry * Math.cos(a);
    return [dx * cos - dy * sin, dx * sin + dy * cos];
  };
  const p0 = apply(m, ...at(a0));
  // Joined by a line, unless it would be no line at all.
  if (b.last === null || Math.abs(b.last[0] - p0[0]) > 1e-9 || Math.abs(b.last[1] - p0[1]) > 1e-9) b.lineTo(p0);
  if (sweep === 0 || (rx === 0 && ry === 0)) return;
  const n = Math.max(1, Math.ceil(Math.abs(sweep) / (Math.PI / 2) - 1e-9));
  const step = sweep / n;
  const k = (4 / 3) * Math.tan(step / 4);
  let a = a0;
  for (let i = 0; i < n; i++) {
    const a1 = i === n - 1 ? a0 + sweep : a + step;
    const s = at(a);
    const e = at(a1);
    const t0 = tangent(a);
    const t1 = tangent(a1);
    b.cubicTo(
      apply(m, s[0] + k * t0[0], s[1] + k * t0[1]),
      apply(m, e[0] - k * t1[0], e[1] - k * t1[1]),
      apply(m, e[0], e[1]),
    );
    a = a1;
  }
}

/** How far an arc from `start` to `end` turns, as canvas has it. */
function sweepOf(start, end, ccw) {
  if (!ccw) {
    const d = end - start;
    if (d >= TAU) return TAU;
    return ((d % TAU) + TAU) % TAU;
  }
  const d = start - end;
  if (d >= TAU) return -TAU;
  return -(((d % TAU) + TAU) % TAU);
}

/** The path commands both Path2D and the context take. */
const PathMethods = (Base) =>
  class extends Base {
    // Subclasses give `__path` (a Builder) and `__m` (the matrix points
    // go through as they are added).
    closePath() {
      this.__path.close();
    }
    moveTo(x, y) {
      if (finite(x, y)) this.__path.moveTo(apply(this.__m, +x, +y));
    }
    lineTo(x, y) {
      if (finite(x, y)) this.__path.lineTo(apply(this.__m, +x, +y));
    }
    quadraticCurveTo(cx, cy, x, y) {
      if (finite(cx, cy, x, y)) this.__path.quadTo(apply(this.__m, +cx, +cy), apply(this.__m, +x, +y));
    }
    bezierCurveTo(c1x, c1y, c2x, c2y, x, y) {
      if (finite(c1x, c1y, c2x, c2y, x, y)) this.__path.cubicTo(apply(this.__m, +c1x, +c1y), apply(this.__m, +c2x, +c2y), apply(this.__m, +x, +y));
    }
    arc(x, y, r, start, end, ccw = false) {
      this.ellipse(x, y, r, r, 0, start, end, ccw);
    }
    ellipse(x, y, rx, ry, rot, start, end, ccw = false) {
      if (!finite(x, y, rx, ry, rot, start, end)) return;
      if (rx < 0 || ry < 0) throw domError("IndexSizeError", `the radius ${rx < 0 ? rx : ry} is negative`);
      const sweep = sweepOf(+start, +end, !!ccw);
      arcInto(this.__path, this.__m, +x, +y, +rx, +ry, +rot, +start, sweep);
    }
    arcTo(x1, y1, x2, y2, r) {
      if (!finite(x1, y1, x2, y2, r)) return;
      if (r < 0) throw domError("IndexSizeError", `the radius ${r} is negative`);
      const m = this.__m;
      const b = this.__path;
      b.ensure(apply(m, x1, y1));
      // The last point, back in the space the arguments are in.
      const inv = invert(m);
      if (!inv) return;
      const [x0, y0] = apply(inv, b.last[0], b.last[1]);
      const same = (ax, ay, bx, by) => Math.abs(ax - bx) < 1e-9 && Math.abs(ay - by) < 1e-9;
      const cross = (x1 - x0) * (y2 - y1) - (y1 - y0) * (x2 - x1);
      if (same(x0, y0, x1, y1) || same(x1, y1, x2, y2) || r === 0 || Math.abs(cross) < 1e-9) {
        b.lineTo(apply(m, x1, y1));
        return;
      }
      // The circle of radius r touching both lines, and where it touches.
      const l0 = Math.hypot(x0 - x1, y0 - y1);
      const l2 = Math.hypot(x2 - x1, y2 - y1);
      const u0 = [(x0 - x1) / l0, (y0 - y1) / l0];
      const u2 = [(x2 - x1) / l2, (y2 - y1) / l2];
      const angle = Math.acos(Math.max(-1, Math.min(1, u0[0] * u2[0] + u0[1] * u2[1])));
      const t = r / Math.tan(angle / 2);
      const t0 = [x1 + u0[0] * t, y1 + u0[1] * t];
      const t2 = [x1 + u2[0] * t, y1 + u2[1] * t];
      const bis = [u0[0] + u2[0], u0[1] + u2[1]];
      const bl = Math.hypot(bis[0], bis[1]);
      const h = r / Math.sin(angle / 2);
      const c = [x1 + (bis[0] / bl) * h, y1 + (bis[1] / bl) * h];
      const a0 = Math.atan2(t0[1] - c[1], t0[0] - c[0]);
      const a2 = Math.atan2(t2[1] - c[1], t2[0] - c[0]);
      let sweep = a2 - a0;
      while (sweep > Math.PI) sweep -= TAU;
      while (sweep < -Math.PI) sweep += TAU;
      arcInto(b, m, c[0], c[1], r, r, 0, a0, sweep);
    }
    rect(x, y, w, h) {
      if (!finite(x, y, w, h)) return;
      [x, y, w, h] = [+x, +y, +w, +h];
      const m = this.__m;
      this.__path.moveTo(apply(m, x, y));
      this.__path.lineTo(apply(m, x + w, y));
      this.__path.lineTo(apply(m, x + w, y + h));
      this.__path.lineTo(apply(m, x, y + h));
      this.__path.close();
    }
    roundRect(x, y, w, h, radii = 0) {
      if (!finite(x, y, w, h)) return;
      [x, y, w, h] = [+x, +y, +w, +h];
      const list = Array.isArray(radii) ? radii : [radii];
      if (list.length < 1 || list.length > 4) throw new RangeError(`roundRect: ${list.length} radii; give 1 to 4`);
      const corners = [];
      for (const r of list) {
        if (typeof r === "object" && r !== null) {
          const rx = Number(r.x ?? 0);
          const ry = Number(r.y ?? 0);
          if (!finite(rx, ry)) return;
          if (rx < 0 || ry < 0) throw new RangeError("roundRect: a radius is negative");
          corners.push([rx, ry]);
        } else {
          const v = Number(r);
          if (!Number.isFinite(v)) return;
          if (v < 0) throw new RangeError("roundRect: a radius is negative");
          corners.push([v, v]);
        }
      }
      let [ul, ur, lr, ll] =
        corners.length === 4
          ? corners
          : corners.length === 3
            ? [corners[0], corners[1], corners[2], corners[1]]
            : corners.length === 2
              ? [corners[0], corners[1], corners[0], corners[1]]
              : [corners[0], corners[0], corners[0], corners[0]];
      // Drawn the other way round when w or h is negative.
      if (w < 0) {
        x += w;
        w = -w;
        [ul, ur, lr, ll] = [ur, ul, ll, lr];
      }
      if (h < 0) {
        y += h;
        h = -h;
        [ul, ur, lr, ll] = [ll, lr, ur, ul];
      }
      const scale = Math.min(w / (ul[0] + ur[0]), h / (ur[1] + lr[1]), w / (lr[0] + ll[0]), h / (ul[1] + ll[1]));
      if (scale < 1) [ul, ur, lr, ll] = [ul, ur, lr, ll].map(([a, b]) => [a * scale, b * scale]);
      const m = this.__m;
      const b = this.__path;
      b.moveTo(apply(m, x + ul[0], y));
      b.lineTo(apply(m, x + w - ur[0], y));
      arcInto(b, m, x + w - ur[0], y + ur[1], ur[0], ur[1], 0, -Math.PI / 2, Math.PI / 2);
      b.lineTo(apply(m, x + w, y + h - lr[1]));
      arcInto(b, m, x + w - lr[0], y + h - lr[1], lr[0], lr[1], 0, 0, Math.PI / 2);
      b.lineTo(apply(m, x + ll[0], y + h));
      arcInto(b, m, x + ll[0], y + h - ll[1], ll[0], ll[1], 0, Math.PI / 2, Math.PI / 2);
      b.lineTo(apply(m, x, y + ul[1]));
      arcInto(b, m, x + ul[0], y + ul[1], ul[0], ul[1], 0, Math.PI, Math.PI / 2);
      b.close();
      b.moveTo(apply(m, x, y));
    }
  };

export class Path2D extends PathMethods(Object) {
  constructor(path) {
    super();
    Object.defineProperty(this, "__path", { value: new Builder() });
    Object.defineProperty(this, "__m", { value: IDENTITY });
    if (path instanceof Path2D) this.__path.append(path.__path, IDENTITY);
    else if (path !== undefined) {
      // SVG path data, made absolute and its arcs cubics; up to the first
      // error, as a browser reads it.
      const d = globalThis.__ngm_svg_path(String(path));
      const parsed = new Builder();
      const t = d.split(" ").filter(Boolean);
      for (let i = 0; i < t.length; ) {
        const op = t[i++];
        const n = op === "M" || op === "L" ? 1 : op === "Q" ? 2 : op === "C" ? 3 : 0;
        const pts = [];
        for (let k = 0; k < n; k++, i += 2) pts.push([Number(t[i]), Number(t[i + 1])]);
        if (op === "M") parsed.moveTo(pts[0]);
        else if (op === "L") parsed.lineTo(pts[0]);
        else if (op === "Q") parsed.quadTo(pts[0], pts[1]);
        else if (op === "C") parsed.cubicTo(pts[0], pts[1], pts[2]);
        else parsed.close();
      }
      this.__path.append(parsed, IDENTITY);
    }
  }
  addPath(path, transform) {
    if (!(path instanceof Path2D)) throw new TypeError("addPath: not a Path2D");
    const m = transform ? matrixOf(transform) : IDENTITY;
    if (m && finite(...m)) this.__path.append(path.__path, m);
  }
}

/** A DOMMatrix2DInit's six numbers. */
function matrixOf(t) {
  if (Array.isArray(t)) return t.map(Number);
  return [t.a ?? t.m11 ?? 1, t.b ?? t.m12 ?? 0, t.c ?? t.m21 ?? 0, t.d ?? t.m22 ?? 1, t.e ?? t.m41 ?? 0, t.f ?? t.m42 ?? 0].map(Number);
}

/** What getTransform() gives: enough of a DOMMatrix to read and use. */
export class DOMMatrix {
  constructor(init) {
    const [a, b, c, d, e, f] = init === undefined ? IDENTITY : Array.isArray(init) ? init.map(Number) : matrixOf(init);
    Object.assign(this, { a, b, c, d, e, f, m11: a, m12: b, m21: c, m22: d, m41: e, m42: f });
    Object.assign(this, { m13: 0, m14: 0, m23: 0, m24: 0, m31: 0, m32: 0, m33: 1, m34: 0, m43: 0, m44: 1 });
  }
  get is2D() {
    return true;
  }
  get isIdentity() {
    return isIdentity([this.a, this.b, this.c, this.d, this.e, this.f]);
  }
  #six() {
    return [this.a, this.b, this.c, this.d, this.e, this.f];
  }
  multiply(other) {
    return new DOMMatrix(mul(this.#six(), matrixOf(other)));
  }
  inverse() {
    return new DOMMatrix(invert(this.#six()) ?? [NaN, NaN, NaN, NaN, NaN, NaN]);
  }
  translate(x = 0, y = 0) {
    return new DOMMatrix(mul(this.#six(), [1, 0, 0, 1, x, y]));
  }
  scale(sx = 1, sy = sx) {
    return new DOMMatrix(mul(this.#six(), [sx, 0, 0, sy, 0, 0]));
  }
  rotate(deg = 0) {
    const r = (deg * Math.PI) / 180;
    return new DOMMatrix(mul(this.#six(), [Math.cos(r), Math.sin(r), -Math.sin(r), Math.cos(r), 0, 0]));
  }
  transformPoint(p = {}) {
    const [x, y] = apply(this.#six(), p.x ?? 0, p.y ?? 0);
    return { x, y, z: p.z ?? 0, w: p.w ?? 1 };
  }
}

// ---------------------------------------------------------------- the context

const OPERATIONS = new Set([
  "source-over", "source-in", "source-out", "source-atop", "destination-over", "destination-in", "destination-out",
  "destination-atop", "lighter", "copy", "xor", "multiply", "screen", "overlay", "darken", "lighten", "color-dodge",
  "color-burn", "hard-light", "soft-light", "difference", "exclusion", "hue", "saturation", "color", "luminosity",
]);
// These change the canvas outside what is drawn too (clear it there).
const UNBOUNDED = new Set(["source-in", "source-out", "destination-in", "destination-atop", "copy"]);

const defaults = () => ({
  m: IDENTITY,
  fill: "#000000ff",
  stroke: "#000000ff",
  lineWidth: 1,
  lineCap: "butt",
  lineJoin: "miter",
  miterLimit: 10,
  dash: [],
  dashOffset: 0,
  alpha: 1,
  op: "source-over",
  shadowBlur: 0,
  shadowColor: "#00000000",
  shadowOffsetX: 0,
  shadowOffsetY: 0,
  filter: "none",
  filterFx: null,
  font: parseFont("10px sans-serif"),
  textAlign: "start",
  textBaseline: "alphabetic",
  direction: "inherit",
  letterSpacing: "0px",
  wordSpacing: "0px",
  fontKerning: "auto",
  fontStretch: "normal",
  fontVariantCaps: "normal",
  textRendering: "auto",
  smoothing: true,
  smoothingQuality: "low",
  // The clip, as the clips intersected, outermost first: { d, rule, box }.
  clips: [],
});

/** A keyword property: values outside `allowed` are ignored, as Chromium does. */
const keyword = (key, allowed) => ({
  get() {
    return this.__s[key];
  },
  set(v) {
    if (allowed.includes(String(v))) this.__s[key] = String(v);
  },
});
const number = (key, ok) => ({
  get() {
    return this.__s[key];
  },
  set(v) {
    v = Number(v);
    if (Number.isFinite(v) && ok(v)) this.__s[key] = v;
  },
});

export class CanvasRenderingContext2D extends PathMethods(Object) {
  constructor(canvas) {
    super();
    Object.defineProperty(this, "canvas", { value: canvas, enumerable: true });
    Object.defineProperty(this, "__path", { value: new Builder() });
    this.__s = defaults();
    this.__stack = [];
    this.__reset();
  }
  get __m() {
    return this.__s.m;
  }
  /** Empties the bitmap. */
  __reset() {
    this.__nodes = [];
    this.__tail = null;
    this.__count = 0;
  }

  // ------------------------------------------------ state

  save() {
    this.__stack.push({ ...this.__s, dash: this.__s.dash.slice(), clips: this.__s.clips.slice() });
  }
  restore() {
    if (this.__stack.length) this.__s = this.__stack.pop();
  }
  reset() {
    this.__s = defaults();
    this.__stack = [];
    this.__path.clear();
    this.__reset();
  }
  getContextAttributes() {
    return { alpha: true, colorSpace: "srgb", desynchronized: false, willReadFrequently: false, colorType: "unorm8" };
  }
  isContextLost() {
    return false;
  }

  // ------------------------------------------------ transforms

  scale(x, y) {
    if (finite(x, y)) this.__s.m = mul(this.__s.m, [+x, 0, 0, +y, 0, 0]);
  }
  rotate(a) {
    if (finite(a)) this.__s.m = mul(this.__s.m, [Math.cos(a), Math.sin(a), -Math.sin(a), Math.cos(a), 0, 0]);
  }
  translate(x, y) {
    if (finite(x, y)) this.__s.m = mul(this.__s.m, [1, 0, 0, 1, +x, +y]);
  }
  transform(a, b, c, d, e, f) {
    if (finite(a, b, c, d, e, f)) this.__s.m = mul(this.__s.m, [+a, +b, +c, +d, +e, +f]);
  }
  setTransform(...args) {
    const m = args.length === 0 ? IDENTITY : args.length === 1 ? matrixOf(args[0]) : args.slice(0, 6).map(Number);
    if (finite(...m)) this.__s.m = m;
  }
  resetTransform() {
    this.__s.m = IDENTITY;
  }
  getTransform() {
    return new DOMMatrix(this.__s.m);
  }

  // ------------------------------------------------ paths

  beginPath() {
    this.__path.clear();
  }
  fill(a, b) {
    const [path, rule] = a instanceof Path2D ? [a, b] : [null, a];
    this.__fill(path, rule);
  }
  stroke(path) {
    if (path !== undefined && !(path instanceof Path2D)) throw new TypeError("stroke: not a Path2D");
    const s = this.__s;
    const shape = this.__shape(path);
    if (!shape) return;
    if (s.stroke instanceof CanvasPattern) return this.__strokeWith(shape.d, shape.m);
    this.__draw({
      k: "path",
      d: shape.d,
      ...this.__line(),
      stroke: this.__paint(s.stroke),
      opacity: s.alpha,
    }, shape.m);
  }
  /** A stroke of `d` (in the space `m` places) with a pattern. */
  __strokeWith(d, m) {
    const s = this.__s;
    const inv = invert(s.m);
    if (!inv) return;
    // The stroke in the user's space of the moment, as the pattern is.
    const node = placed({ k: "path", d, ...this.__line(), stroke: "#000000ff" }, mul(inv, m));
    this.__masked(node, s.stroke);
  }
  clip(a, b) {
    const [path, rule] = a instanceof Path2D ? [a, b] : [null, a];
    const s = this.__s;
    // Kept in the canvas's pixels: a Path2D through the transform now.
    let built = this.__path;
    if (path) {
      built = new Builder();
      built.append(path.__path, s.m);
    }
    s.clips = [...s.clips, { d: built.svg(), rule: rule === "evenodd" ? "evenodd" : "nonzero", box: built.bounds() }];
  }
  isPointInPath() {
    throw notDone("tell whether a point is in a path (isPointInPath)");
  }
  isPointInStroke() {
    throw notDone("tell whether a point is in a stroke (isPointInStroke)");
  }
  drawFocusIfNeeded() {}
  scrollPathIntoView() {}

  // ------------------------------------------------ rectangles

  fillRect(x, y, w, h) {
    if (!finite(x, y, w, h) || !w || !h) return;
    const s = this.__s;
    if (s.fill instanceof CanvasPattern) {
      const r = box(+x, +y, +w, +h);
      const d = `M ${r.x} ${r.y} L ${r.x + r.width} ${r.y} L ${r.x + r.width} ${r.y + r.height} L ${r.x} ${r.y + r.height} Z`;
      const clip = { ...r, path: d, even_odd: false };
      return this.__draw({ k: "group", clip, children: s.fill.__nodes([r.x, r.y, r.x + r.width, r.y + r.height], s.alpha, this.__smoothing()) }, s.m);
    }
    const rect = { k: "rect", ...box(+x, +y, +w, +h), fill: this.__paint(s.fill), opacity: s.alpha };
    // Opaque over the whole canvas: what was drawn before can't show.
    if (s.op === "source-over" && s.alpha === 1 && typeof s.fill === "string" && alphaOf(s.fill) === 1 && this.__covers(x, y, w, h)) this.__reset();
    this.__draw(rect, s.m);
  }
  strokeRect(x, y, w, h) {
    if (!finite(x, y, w, h)) return;
    [x, y, w, h] = [+x, +y, +w, +h];
    if (!w && !h) return;
    const s = this.__s;
    const d = w && h ? `M ${x} ${y} L ${x + w} ${y} L ${x + w} ${y + h} L ${x} ${y + h} Z` : `M ${x} ${y} L ${x + w} ${y + h}`;
    if (s.stroke instanceof CanvasPattern) return this.__strokeWith(d, s.m);
    this.__draw({ k: "path", d, ...this.__line(), stroke: this.__paint(s.stroke), opacity: s.alpha }, s.m);
  }
  clearRect(x, y, w, h) {
    if (!finite(x, y, w, h) || !w || !h) return;
    const s = this.__s;
    if (!s.clips.length && this.__covers(x, y, w, h)) {
      this.__reset();
      return;
    }
    const rect = { k: "rect", ...box(+x, +y, +w, +h), fill: "#000000ff" };
    // Shadows, globalAlpha, the operation and the filter don't apply; the
    // clip does.
    this.__emit({ k: "group", blend: "destination-out", children: [placed(rect, s.m)] }, true);
  }

  // ------------------------------------------------ paints

  createLinearGradient(x0, y0, x1, y1) {
    if (!finite(x0, y0, x1, y1)) throw new TypeError("createLinearGradient: the coordinates must be finite");
    return new CanvasGradient("linear", [+x0, +y0, +x1, +y1]);
  }
  createRadialGradient(x0, y0, r0, x1, y1, r1) {
    if (!finite(x0, y0, r0, x1, y1, r1)) throw new TypeError("createRadialGradient: the arguments must be finite");
    if (r0 < 0 || r1 < 0) throw domError("IndexSizeError", `createRadialGradient: the radius ${r0 < 0 ? r0 : r1} is negative`);
    return new CanvasGradient("radial", [+x0, +y0, +r0, +x1, +y1, +r1]);
  }
  createConicGradient(angle, x, y) {
    if (!finite(angle, x, y)) throw new TypeError("createConicGradient: the arguments must be finite");
    return new CanvasGradient("conic", [+angle, +x, +y]);
  }
  createPattern(image, repetition) {
    const rep = repetition === null || repetition === undefined || repetition === "" ? "repeat" : String(repetition);
    if (!REPETITIONS.has(rep)) throw domError("SyntaxError", `createPattern: ${JSON.stringify(rep)} is not repeat, repeat-x, repeat-y or no-repeat`);
    // A picture not loaded yet makes no pattern.
    if (image instanceof ImageElement && !image.complete) return null;
    const from = sourceOf(image);
    if (!from) return null;
    if (from.canvas) return new CanvasPattern(MADE, { nodes: from.canvas.__context?.__nodes ?? [], w: from.w, h: from.h }, rep);
    return new CanvasPattern(MADE, { path: from.path, w: from.w, h: from.h }, rep);
  }
  setLineDash(segments) {
    const list = Array.from(segments ?? [], Number);
    if (list.some((v) => !Number.isFinite(v) || v < 0)) return;
    this.__s.dash = list.length % 2 ? [...list, ...list] : list;
  }
  getLineDash() {
    return this.__s.dash.slice();
  }

  // ------------------------------------------------ text

  measureText(text) {
    const m = this.__measure(this.__textNode(text));
    const { dx, dy } = this.__anchor(m, m.width);
    return new TextMetrics({
      width: m.width,
      actualBoundingBoxLeft: -m.ink[0] + dx,
      actualBoundingBoxRight: m.ink[1] - dx,
      actualBoundingBoxAscent: m.ink[2] - dy,
      actualBoundingBoxDescent: m.ink[3] + dy,
      fontBoundingBoxAscent: m.ascent - dy,
      fontBoundingBoxDescent: m.descent + dy,
      hangingBaseline: Math.fround(0.8 * m.ascent) - dy,
      alphabeticBaseline: -dy,
      ideographicBaseline: -m.descent - dy,
    });
  }
  fillText(text, x, y, maxWidth) {
    this.__text(text, x, y, maxWidth, false);
  }
  /**
   * The glyphs' outlines stroked as a path is (lineWidth in the user's
   * space, lineJoin, miterLimit), and nothing filled.
   */
  strokeText(text, x, y, maxWidth) {
    this.__text(text, x, y, maxWidth, true);
  }
  __text(text, x, y, maxWidth, stroked) {
    if (!finite(x, y)) return;
    const limited = maxWidth !== undefined;
    // A maxWidth that is no number or not above 0 draws nothing.
    if (limited && !(Number(maxWidth) > 0)) return;
    const s = this.__s;
    const node = this.__textNode(text);
    if (!(node.spans?.[0]?.text ?? node.text)) return;
    if (stroked && s.dash.length) throw notDone("draw text stroked with a line dash (strokeText after setLineDash)");
    const m = this.__measure(node);
    // Wider than maxWidth: squeezed across to fit, from where it starts.
    const squeezed = limited && Number(maxWidth) < m.width;
    const width = squeezed ? Number(maxWidth) : m.width;
    const { dx, dy } = this.__anchor(m, width);
    const at = [+x - dx, +y + dy];
    // A gradient or a pattern is painted where the text covers.
    const paint = stroked ? s.stroke : s.fill;
    const plain = typeof paint === "string";
    let drawn = { k: "text", ...node, font: m.font, color: plain ? paint : "#000000ff", opacity: plain ? s.alpha : 1 };
    if (stroked) {
      const stroke = { width: s.lineWidth, color: drawn.color, join: s.lineJoin, miter: s.miterLimit };
      const spans = (node.spans ?? [{ text: node.text }]).map((span) => ({ ...span, stroke }));
      drawn = { ...drawn, text: "", color: "#00000000", spans };
    }
    if (!squeezed) {
      const line = { ...drawn, x: at[0], y: at[1] - m.baseline };
      return plain ? this.__draw(line, s.m) : this.__masked(line, paint);
    }
    const squeeze = mul([1, 0, 0, 1, at[0], at[1]], [m.width > 0 ? width / m.width : 0, 0, 0, 1, 0, 0]);
    const line = { ...drawn, x: 0, y: -m.baseline };
    if (plain) return this.__draw(line, mul(s.m, squeeze));
    this.__masked(placed(line, squeeze), paint);
  }
  /** A line of text in the state's font, as the renderer takes it. */
  __textNode(text) {
    const s = this.__s;
    const f = s.font;
    if (f.system) throw notDone(`draw text in a system font (ctx.font = "${f.system}")`);
    if (f.relative) throw notDone(`draw text sized from the canvas element's font (ctx.font's ${f.relative}); give the size in px`);
    if (typeof f.weight === "string") throw notDone(`draw text ${f.weight} than the canvas element's font (ctx.font); give the weight`);
    if (f.oblique) throw notDone(`draw text oblique at an angle (ctx.font's oblique ${f.oblique})`);
    if (f.variant !== "normal" || s.fontVariantCaps !== "normal") throw notDone(`draw ${f.variant !== "normal" ? f.variant : s.fontVariantCaps} text`);
    if (f.stretch !== "normal" || s.fontStretch !== "normal") throw notDone(`draw ${f.stretch !== "normal" ? f.stretch : s.fontStretch} text (font-stretch)`);
    if (s.direction === "rtl") throw notDone('draw right-to-left text (direction = "rtl")');
    if (s.fontKerning === "none") throw notDone('draw text without kerning (fontKerning = "none")');
    if (s.textRendering !== "auto") throw notDone(`draw text with textRendering = "${s.textRendering}"`);
    const spacing = (key) => {
      const v = s[key];
      const m = /^(-?[\d.]+)px$/.exec(v);
      if (m) return Number(m[1]);
      if (/^-?0*\.?0*$/.test(v)) return 0;
      throw notDone(`draw text with ${key} = "${v}"; give it in px`);
    };
    // Canvas text is one line: its white space breaks nothing.
    const line = String(text).replace(/[\t\n\f\r]/g, " ");
    // Chromium shapes a canvas's text a word at a time (`words`).
    const node = { text: line, size: f.size, weight: f.weight, italic: f.style === "italic", font: f.family.map(familyName).join(", "), letterSpacing: spacing("letterSpacing"), words: true };
    const word = spacing("wordSpacing");
    if (word) Object.assign(node, { text: "", spans: [{ text: line, wordSpacing: word }] });
    return node;
  }
  /** The line measured by the renderer's text engine (`Text::line_metrics`). */
  __measure(node) {
    const key = JSON.stringify(node);
    const fonts = globalThis.__ngm_fonts?.length ?? 0;
    if (measured.fonts !== fonts) {
      measured.clear();
      measured.fonts = fonts;
    }
    let m = measured.get(key);
    if (!m) {
      m = JSON.parse(globalThis.__ngm_measure_text(key));
      if (measured.size > 2000) measured.clear();
      measured.set(key, m);
    }
    return m;
  }
  /**
   * Where the text goes from x and y: dx back to where it starts
   * (textAlign), dy down to its alphabetic baseline (textBaseline), as
   * Chromium places it (measured; em ascent and descent from the font's
   * OS/2 table, made to add up to the size).
   */
  __anchor(m, width) {
    const s = this.__s;
    const rtl = s.direction === "rtl";
    const align = s.textAlign;
    const k = align === "center" ? 0.5 : align === "right" || (align === "end" && !rtl) || (align === "start" && rtl) ? 1 : 0;
    const dy = {
      alphabetic: 0,
      top: m.emAscent,
      hanging: Math.fround(0.8 * m.ascent),
      middle: (m.emAscent - m.emDescent) / 2,
      ideographic: -m.descent,
      bottom: -m.emDescent,
    }[s.textBaseline];
    return { dx: k * width, dy };
  }

  // ------------------------------------------------ pictures

  drawImage(source, ...args) {
    if (args.length !== 2 && args.length !== 4 && args.length !== 8) throw new TypeError(`drawImage: ${args.length + 1} arguments; it takes 3, 5 or 9`);
    const from = sourceOf(source);
    if (!from) return;
    const { w, h } = from;
    let [sx, sy, sw, sh, dx, dy, dw, dh] = (args.length === 2 ? [0, 0, w, h, args[0], args[1], w, h] : args.length === 4 ? [0, 0, w, h, ...args] : args).map(Number);
    if (!finite(sx, sy, sw, sh, dx, dy, dw, dh)) return;
    // Rectangles of negative size are the same rectangles the right way
    // round (the picture isn't flipped).
    if (sw < 0) [sx, sw] = [sx + sw, -sw];
    if (sh < 0) [sy, sh] = [sy + sh, -sh];
    if (dw < 0) [dx, dw] = [dx + dw, -dw];
    if (dh < 0) [dy, dh] = [dy + dh, -dh];
    if (!dw || !dh || !sw || !sh) return;
    // Where the picture goes: the part asked for fills the destination.
    const kx = dw / sw;
    const ky = dh / sh;
    const ox = dx - sx * kx;
    const oy = dy - sy * ky;
    // A part reaching out of the picture is cut to it, the destination in
    // proportion.
    if (sx < 0 || sy < 0 || sx + sw > w || sy + sh > h) {
      const x0 = Math.max(sx, 0), y0 = Math.max(sy, 0), x1 = Math.min(sx + sw, w), y1 = Math.min(sy + sh, h);
      if (x1 <= x0 || y1 <= y0) return;
      [sx, sy, sw, sh] = [x0, y0, x1 - x0, y1 - y0];
      [dx, dy, dw, dh] = [ox + sx * kx, oy + sy * ky, sw * kx, sh * ky];
    }
    const s = this.__s;
    const smoothing = s.smoothing ? s.smoothingQuality : "none";
    // Which sides are the picture's own (not cut by the part).
    const same = (a, b) => Math.abs(a - b) <= 1e-9 * Math.max(1, Math.abs(b));
    const own = [same(sx, 0), same(sy, 0), same(sx + sw, w), same(sy + sh, h)];
    const whole = own.every(Boolean);
    if (from.path) {
      // Chromium reads around the part too (it doesn't clamp to it), and
      // draws without anti-aliasing unless the picture is turned or under
      // a pixel across, but for the picture's own edges.
      const node = { k: "image", src: from.path, x: ox, y: oy, width: w * kx, height: h * ky, smoothing, opacity: s.alpha };
      node.upload = from.unscaled ? [0, smoothing === "high" ? "medium" : smoothing] : uploadFor(from.path, w, h, whole, s.m, kx, ky, smoothing);
      if (!antialiased(s.m, dw, dh)) node.snap = own;
      if (!whole) node.area = [dx, dy, dw, dh];
      return this.__draw(node, s.m);
    }
    // A canvas: what is on it now, as a picture of its bitmap.
    const nodes = from.canvas.__context?.__nodes ?? [];
    if (!nodes.length) return;
    let node = { k: "group", bitmap: [w, h], pixelated: smoothing === "none", matrix: [kx, 0, 0, ky, ox, oy], children: JSON.parse(JSON.stringify(nodes)) };
    if (!whole) node = { k: "group", clip: { x: dx, y: dy, width: dw, height: dh }, children: [node] };
    if (s.alpha < 1) node = { k: "group", opacity: s.alpha, children: [node] };
    this.__draw(node, s.m);
  }

  // ------------------------------------------------ pixels

  createImageData(a, b) {
    if (a instanceof ImageData) return new ImageData(a.width, a.height);
    const [w, h] = [long(a), long(b)];
    if (!w || !h) throw domError("IndexSizeError", `createImageData: the ${w ? "height" : "width"} is 0`);
    return new ImageData(Math.abs(w), Math.abs(h));
  }
  /**
   * The canvas's pixels in a rectangle, as Chromium gives them: alpha not
   * multiplied in, transparent outside the bitmap. What is drawn is drawn
   * on the GPU and read back.
   */
  getImageData(sx, sy, sw, sh) {
    if (arguments.length < 4) throw new TypeError(`getImageData: ${arguments.length} arguments; it takes 4`);
    [sx, sy, sw, sh] = [long(sx), long(sy), long(sw), long(sh)];
    if (!sw || !sh) throw domError("IndexSizeError", `getImageData: the ${sw ? "height" : "width"} is 0`);
    if (sw < 0) [sx, sw] = [sx + sw, -sw];
    if (sh < 0) [sy, sh] = [sy + sh, -sh];
    const out = new ImageData(sw, sh);
    if (!this.__nodes.length) return out;
    const { w, h } = this.canvas.__size();
    if (sx >= w || sy >= h || sx + sw <= 0 || sy + sh <= 0) return out;
    const bytes = globalThis.__ngm_canvas_pixels(this.__bitmap(w, h), w, h, [sx, sy, sw, sh]);
    out.data.set(new Uint8Array(bytes));
    return out;
  }
  /**
   * Pixels written into the bitmap where they go, as they are: no
   * transform, clip, alpha, shadow or operation, and what was there
   * replaced (transparent pixels clear it).
   */
  putImageData(image, dx, dy, dirtyX, dirtyY, dirtyW, dirtyH) {
    if (arguments.length !== 3 && arguments.length !== 7) throw new TypeError(`putImageData: ${arguments.length} arguments; it takes 3 or 7`);
    if (!(image instanceof ImageData)) throw new TypeError("putImageData: the first argument is not an ImageData");
    [dx, dy] = [long(dx), long(dy)];
    let [x, y, w, h] = arguments.length === 7 ? [long(dirtyX), long(dirtyY), long(dirtyW), long(dirtyH)] : [0, 0, image.width, image.height];
    if (w < 0) [x, w] = [x + w, -w];
    if (h < 0) [y, h] = [y + h, -h];
    // Within the picture, and within the bitmap.
    const { w: W, h: H } = this.canvas.__size();
    const x0 = Math.max(x, 0, -dx);
    const y0 = Math.max(y, 0, -dy);
    const x1 = Math.min(x + w, image.width, W - dx);
    const y1 = Math.min(y + h, image.height, H - dy);
    if (x1 <= x0 || y1 <= y0) return;
    const [pw, ph] = [x1 - x0, y1 - y0];
    let bytes;
    if (pw === image.width && ph === image.height) {
      const d = image.data;
      bytes = d.byteOffset === 0 && d.byteLength === d.buffer.byteLength ? d.buffer : d.slice().buffer;
    } else {
      const part = new Uint8ClampedArray(pw * ph * 4);
      for (let row = 0; row < ph; row++) {
        const from = ((y0 + row) * image.width + x0) * 4;
        part.set(image.data.subarray(from, from + pw * 4), row * pw * 4);
      }
      bytes = part.buffer;
    }
    const src = globalThis.__ngm_pixels(bytes, pw, ph);
    const at = { x: dx + x0, y: dy + y0, width: pw, height: ph };
    if (at.x <= 0 && at.y <= 0 && at.x + pw >= W && at.y + ph >= H) this.__reset();
    else this.__emit({ k: "group", blend: "destination-out", children: [{ k: "rect", ...at, fill: "#000000ff" }] }, false);
    this.__emit({ k: "image", src, ...at, smoothing: "none", opacity: 1, snap: [true, true, true, true] }, false);
  }
  /** What is drawn, as the renderer reads a canvas: a group of its bitmap's size. */
  __bitmap(w, h) {
    return JSON.stringify([{ k: "group", bitmap: [w, h], children: this.__nodes }]);
  }

  // ------------------------------------------------ drawing

  /** The path to draw: in the user's space, and the matrix that places it. */
  __shape(path) {
    const s = this.__s;
    if (path) return path.__path.empty ? null : { d: path.__path.svg(), m: s.m };
    if (this.__path.empty) return null;
    const inv = invert(s.m);
    if (!inv) return null;
    return { d: this.__path.svg(inv), m: s.m };
  }
  __fill(path, rule) {
    const s = this.__s;
    const shape = this.__shape(path);
    if (!shape) return;
    const evenOdd = rule === "evenodd";
    if (s.fill instanceof CanvasPattern) {
      // The pattern over the shape's box, cut to the shape.
      const box = path ? corners(path.__path.bounds()) : spanned(this.__path.bounds(), invert(s.m));
      const clip = { x: box[0], y: box[1], width: box[2] - box[0], height: box[3] - box[1], path: shape.d, even_odd: evenOdd };
      return this.__draw({ k: "group", clip, children: s.fill.__nodes(box, s.alpha, this.__smoothing()) }, shape.m);
    }
    this.__draw({ k: "path", d: shape.d, fill: this.__paint(s.fill), opacity: s.alpha, evenOdd }, shape.m);
  }
  /**
   * `node` (a stroke, or text) drawn with a pattern, or text with a
   * gradient: the paint over the canvas, where `node` covers it.
   */
  __masked(node, paint) {
    const s = this.__s;
    const { w, h } = this.canvas.__size();
    const inv = invert(s.m);
    if (!inv) return;
    const box = spanned([0, 0, w, h], inv);
    const children = paint instanceof CanvasPattern
      ? paint.__nodes(box, s.alpha, this.__smoothing())
      : [{ k: "rect", x: box[0], y: box[1], width: box[2] - box[0], height: box[3] - box[1], fill: paint.__paint, opacity: s.alpha }];
    this.__draw({ k: "group", mask: [node], children }, s.m);
  }
  __smoothing() {
    return this.__s.smoothing ? this.__s.smoothingQuality : "none";
  }
  __line() {
    const s = this.__s;
    const line = { strokeWidth: s.lineWidth, cap: s.lineCap, join: s.lineJoin, miter: s.miterLimit };
    if (s.dash.length) Object.assign(line, { dash: s.dash, dashOffset: s.dashOffset });
    return line;
  }
  __paint(p) {
    return typeof p === "string" ? p : p.__paint;
  }
  /** Whether a rectangle in the user's space covers the whole bitmap, unclipped. */
  __covers(x, y, w, h) {
    const s = this.__s;
    const m = s.m;
    if (s.clips.length || m[1] !== 0 || m[2] !== 0) return false;
    const [ax, ay] = apply(m, +x, +y);
    const [bx, by] = apply(m, +x + +w, +y + +h);
    const { w: W, h: H } = this.canvas.__size();
    return Math.min(ax, bx) <= 0 && Math.min(ay, by) <= 0 && Math.max(ax, bx) >= W && Math.max(ay, by) >= H;
  }
  /**
   * A shape, with the state's shadow, filter and compositing, as Chromium
   * draws it (`Canvas2DRecorderContext::Draw`): the filter first, then
   * the shadow of what it makes, in the canvas's pixels whatever the
   * transform (σ half of shadowBlur; the offset not turned or scaled), as
   * the shadow color times the shape's alpha (globalAlpha too). With
   * source-over, source-atop and destination-out the shape is drawn on
   * its shadow and the two composited at once; with any other operation
   * the shadow is composited first, then the shape; with copy there is
   * no shadow.
   */
  __draw(node, m) {
    const s = this.__s;
    if (s.filterFx?.error) throw new Error(s.filterFx.error);
    if (!invert(m)) return;
    node = placed(node, m);
    // A filter is in the canvas's pixels, whatever the transform: the
    // shape is drawn in a layer of its own, which each step changes (a
    // run of color filters in one layer, as Skia puts them together).
    if (s.filterFx) {
      let run = null;
      for (const e of s.filterFx.effects) {
        const color = e.k === "color" || e.k === "table";
        if (color && run) run.push(e);
        else {
          node = { k: "group", effects: [e], children: [node] };
          run = color ? node.effects : null;
        }
      }
    }
    const op = s.op;
    const shadow = op !== "copy" && alphaOf(s.shadowColor) > 0 && (s.shadowBlur > 0 || s.shadowOffsetX !== 0 || s.shadowOffsetY !== 0);
    if (shadow) {
      const effect = { k: "shadow", x: s.shadowOffsetX, y: s.shadowOffsetY, blur: s.shadowBlur, color: s.shadowColor };
      if (op === "source-over" || op === "source-atop" || op === "destination-out") node = { k: "group", effects: [effect], children: [node] };
      else this.__compose({ k: "group", effects: [{ ...effect, only: true }], children: [node] });
    }
    this.__compose(node);
  }
  /** A node drawn with the state's compositing, inside its clip. */
  __compose(node) {
    const s = this.__s;
    const op = s.op;
    if (op === "source-over") return this.__emit(node, true);
    const blend = op === "lighter" ? "plus-lighter" : op;
    if (!UNBOUNDED.has(op)) return this.__emit({ k: "group", blend, children: [node] }, true);
    // These change the canvas outside the shape too (in the clip). The
    // renderer can't keep a layer of them to a clip's shape, so those it
    // can are made of operations that change nothing where they draw
    // nothing.
    const { w, h } = this.canvas.__size();
    const all = (fill) => ({ k: "rect", x: 0, y: 0, width: w, height: h, fill });
    if (op === "copy") {
      // The clip cleared, then the shape drawn.
      if (s.clips.length === 0) this.__reset();
      else this.__emit({ k: "group", blend: "destination-out", children: [all("#000000ff")] }, true);
      return this.__emit(node, true);
    }
    if (op === "destination-in") {
      // What isn't under the shape, taken out.
      return this.__emit({ k: "group", blend: "destination-out", children: [all("#000000ff"), { k: "group", blend: "destination-out", children: [node] }] }, true);
    }
    if (s.clips.length) throw notDone(`draw with globalCompositeOperation = "${op}" inside a clip()`);
    // A layer as big as the canvas: outside the shape, it is clear.
    this.__emit({ k: "group", blend, children: [all("#00000000"), node] }, true);
  }
  /** Adds a node to the bitmap, inside the clip if `clipped`. */
  __emit(node, clipped) {
    if (++this.__count > 200000) {
      throw new Error(
        "a <canvas> has had over 200,000 shapes drawn on it without being cleared; ngm keeps them all. " +
          "Clear it at the start of each frame (ctx.clearRect(0, 0, canvas.width, canvas.height)): " +
          "frames are drawn in any order, so each must draw the whole canvas",
      );
    }
    const clips = this.__s.clips;
    if (!clipped || clips.length === 0) {
      this.__nodes.push(node);
      this.__tail = null;
      return;
    }
    // Shapes drawn one after another in the same clip share its groups.
    if (this.__tail && this.__tail.clips === clips) {
      this.__tail.children.push(node);
      return;
    }
    const root = { k: "group", clip: clipOf(clips[0]), children: [] };
    let inner = root;
    for (const c of clips.slice(1)) {
      const g = { k: "group", clip: clipOf(c), children: [] };
      inner.children.push(g);
      inner = g;
    }
    inner.children.push(node);
    this.__nodes.push(root);
    this.__tail = { clips, children: inner.children };
  }
}

const box = (x, y, w, h) => ({ x: Math.min(x, x + w), y: Math.min(y, y + h), width: Math.abs(w), height: Math.abs(h) });
/** A box [x, y, w, h] as [x0, y0, x1, y1]. */
const corners = (b) => [b[0], b[1], b[0] + b[2], b[1] + b[3]];
/** What box [x, y, w, h] spans through `m`, as [x0, y0, x1, y1]. */
function spanned(b, m) {
  if (!m) return [0, 0, 0, 0];
  const [x0, y0, x1, y1] = corners(b);
  const p = [[x0, y0], [x1, y0], [x0, y1], [x1, y1]].map(([x, y]) => apply(m, x, y));
  const xs = p.map((q) => q[0]);
  const ys = p.map((q) => q[1]);
  return [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)];
}

/**
 * Whether Chromium draws a picture `dw` by `dh` with anti-aliasing under
 * the transform `m`: when it is turned or skewed, or less than a pixel
 * across (`ShouldDrawImageAntialiased`).
 */
function antialiased(m, dw, dh) {
  const [a, b, c, d] = m;
  const level = b === 0 && c === 0;
  const quarter = a === 0 && d === 0;
  if (!level && !quarter) return true;
  const [ex, ey] = level ? [a, d] : [b, c];
  return dw * Math.abs(ex) < 1 || dh * Math.abs(ey) < 1;
}

/**
 * What `drawImage` draws from: a picture's file and size, or a canvas and
 * its size; null when there is nothing to draw (no src yet, a canvas with
 * no size). What it can't draw throws.
 */
function sourceOf(source) {
  if (source instanceof VideoFrameImage) return frameOf(source.__video.src, source.__video.time, source.__video.decode);
  if (source instanceof ImageElement) {
    const src = source.getAttribute("src");
    if (src === null || src === "") return null;
    const p = pictureOf(src);
    if (p.svg) throw notDone(`draw an SVG picture (${src.length > 60 ? src.slice(0, 60) + "…" : src}); draw it as an <img> or <svg>`);
    return { path: p.path, w: p.width, h: p.height };
  }
  if (source instanceof CanvasElement || source instanceof OffscreenCanvas) {
    const { w, h } = source.__size();
    if (!w || !h) {
      const e = new Error("drawImage: the canvas drawn from has a width or height of 0");
      e.name = "InvalidStateError";
      throw e;
    }
    return { canvas: source, w, h };
  }
  if (source instanceof Element && source.type === "video") {
    // Remotion's <Video> and <OffthreadVideo> (a ref): the frame they show.
    const time = source.props["data-ngm-time"];
    if (time === undefined) throw notDone("draw a <video> of the page's own (drawImage); use Remotion's <OffthreadVideo> or <Video>");
    return frameOf(source.props.src, time, source.props["data-ngm-decode"] === "offthread" ? "offthread" : "browser");
  }
  const name = source?.constructor?.name;
  if (source instanceof ImageData) throw new TypeError("drawImage: an ImageData isn't a picture; put it on with putImageData");
  if (name === "ImageBitmap" || name === "VideoFrame" || name === "SVGImageElement") throw notDone(`draw from an ${name}`);
  throw new TypeError("drawImage: the first argument is not a picture, canvas or video");
}

/** A video's frame at `time` (s) as `sourceOf` gives it: the renderer decodes it. */
function frameOf(src, time, decode) {
  const info = getMediaInfo(src);
  if (!info.width || !info.height) throw new Error(`drawImage: ${src} has no video`);
  // Chromium draws a <video>'s frame itself, its colors not managed; an
  // <OffthreadVideo>'s is a picture.
  const browser = decode === "browser";
  return { path: `ngm-video:${time}|${browser ? "canvas" : decode}|${info.path}`, w: info.width, h: info.height, unscaled: browser };
}

// ---------------------------------------------------------------- uploads

// Chromium's canvas draws a picture from an upload of it that cc's decode
// cache keeps, one per picture: shrunk by halves as far as the draw allows
// (`CalculateUploadScaleMipLevel`), whole for a part of it. A later draw
// uses the upload there is if it can (an upload of the whole picture
// always; a smaller one if the draw is as small and asks for no more
// smoothing, and no nearest pixels of a smoothed one), else replaces it
// (`IsCompatible`). So what a draw looks like depends on the draws of the
// picture before it; here, those of the same frame (Chromium's cache
// outlives frames, which Remotion renders in no set order).
const uploads = new Map();
const QUALITY = { none: 0, low: 1, medium: 2, high: 2 };

/** Starts a frame: no picture has been uploaded. */
export const newFrame = () => uploads.clear();

/** Halvings of a picture w by h for a draw at the scale sx by sy (cc's MipMapUtil::GetLevelForSize, sizes rounded up). */
function levelFor(w, h, sx, sy) {
  const tw = Math.ceil(Math.fround(w * Math.abs(sx)));
  const th = Math.ceil(Math.fround(h * Math.abs(sy)));
  if (!(tw > 0 && th > 0)) return 0;
  const at = (size, level) => Math.max(1, (size + (1 << level) - 1) >> level);
  for (let level = 0; level < 31; level++) {
    if (at(w, level + 1) < tw || at(h, level + 1) < th) return level;
    if (at(w, level) === 1 && at(h, level) === 1) return level;
  }
  return 0;
}

/** The upload a draw is made from: [halvings, how it was made]. */
function uploadFor(path, w, h, whole, m, kx, ky, smoothing) {
  // The draw's scale: the transform's (its columns' lengths if it turns),
  // times the destination's over the source's.
  const [a, b, c, d] = m;
  const [mx, my] = b === 0 && c === 0 ? [a, d] : [Math.hypot(a, b), Math.hypot(c, d)];
  const level = whole ? levelFor(w, h, mx * kx, my * ky) : 0;
  const quality = smoothing === "high" ? "medium" : smoothing;
  const had = uploads.get(path);
  if (had) {
    const [hl, hq] = had;
    const fits = level >= hl && QUALITY[quality] <= QUALITY[hq] && !(quality === "none" && hq !== "none");
    if (hl === 0 || fits) return had;
  }
  const made = [level, quality];
  uploads.set(path, made);
  return made;
}

// ---------------------------------------------------------------- pictures

// Pictures found, by src: { path, width, height } (`__ngm_image`).
const pictures = new Map();
const pictureOf = (src) => {
  let p = pictures.get(src);
  if (!p) {
    p = JSON.parse(globalThis.__ngm_image(String(src)));
    pictures.set(src, p);
  }
  return p;
};

const eventOf = (type, target) => ({
  type,
  target,
  currentTarget: target,
  bubbles: false,
  cancelable: false,
  defaultPrevented: false,
  timeStamp: 0,
  nativeEvent: { type, target },
  preventDefault() {},
  stopPropagation() {},
  persist() {},
  isDefaultPrevented: () => false,
  isPropagationStopped: () => false,
});

/**
 * An <img> (a React element's, or `new Image()`): its picture is read when
 * its src is set, and `load` fires on the next turn, as Chromium fires it
 * once the picture is decoded; one that can't be had stops the render.
 */
export class ImageElement extends Element {
  constructor(props = {}) {
    super("img", props);
  }
  /** React set new props: a new src loads, and `onLoad` is called (the page reads the picture). */
  __update(old, props) {
    super.__update(old, props);
    if (props.src !== old.src && props.src) this.__load(false);
  }
  /** Fires `load` on the next turn; set by code, the picture is read now (and stops the render if it can't be had). */
  __load(read = true) {
    const src = this.getAttribute("src");
    if (!src) return;
    if (read) pictureOf(src);
    setTimeout(() => {
      if (this.getAttribute("src") !== src) return;
      const e = eventOf("load", this);
      this.props.onLoad?.(e);
      this.onload?.call(this, e);
      for (const [type, f] of this.__listeners ?? []) if (type === "load") (typeof f === "function" ? f : f.handleEvent).call(this, e);
    }, 0);
  }
  get src() {
    return this.getAttribute("src") ?? "";
  }
  set src(v) {
    this.setAttribute("src", v);
  }
  setAttribute(name, value) {
    super.setAttribute(name, value);
    if (String(name).toLowerCase() === "src") this.__load();
  }
  get currentSrc() {
    return this.src;
  }
  get complete() {
    return true;
  }
  get naturalWidth() {
    const src = this.getAttribute("src");
    return src ? pictureOf(src).width : 0;
  }
  get naturalHeight() {
    const src = this.getAttribute("src");
    return src ? pictureOf(src).height : 0;
  }
  get width() {
    const w = this.getAttribute("width");
    return w !== null ? dimension(w, 0) : this.naturalWidth;
  }
  set width(v) {
    this.setAttribute("width", Math.max(0, Math.trunc(Number(v)) || 0));
  }
  get height() {
    const h = this.getAttribute("height");
    return h !== null ? dimension(h, 0) : this.naturalHeight;
  }
  set height(v) {
    this.setAttribute("height", Math.max(0, Math.trunc(Number(v)) || 0));
  }
  get crossOrigin() {
    return this.getAttribute("crossorigin");
  }
  set crossOrigin(v) {
    if (v === null) this.removeAttribute("crossorigin");
    else this.setAttribute("crossorigin", v);
  }
  decode() {
    try {
      const src = this.getAttribute("src");
      if (src) pictureOf(src);
      return Promise.resolve();
    } catch (e) {
      return Promise.reject(e);
    }
  }
  addEventListener(type, f) {
    if (typeof f === "function" || typeof f?.handleEvent === "function") (this.__listeners ??= []).push([String(type), f]);
  }
  removeEventListener(type, f) {
    if (this.__listeners) this.__listeners = this.__listeners.filter(([t, g]) => t !== String(type) || g !== f);
  }
}

/** A video's frame, as `onVideoFrame` is given it. */
export class VideoFrameImage extends ImageElement {
  constructor(src, time, decode) {
    super({});
    this.__video = { src: String(src), time, decode };
  }
  get src() {
    return this.__video.src;
  }
  set src(_) {}
  get naturalWidth() {
    return getMediaInfo(this.__video.src).width;
  }
  get naturalHeight() {
    return getMediaInfo(this.__video.src).height;
  }
  get videoWidth() {
    return this.naturalWidth;
  }
  get videoHeight() {
    return this.naturalHeight;
  }
}

/** `new Image(width, height)`. */
export class Image extends ImageElement {
  constructor(width, height) {
    super({});
    if (width !== undefined) this.width = width;
    if (height !== undefined) this.height = height;
  }
}
const placed = (node, m) => (isIdentity(m) ? node : { k: "group", matrix: m, children: [node] });
const clipOf = (c) => ({ x: c.box[0], y: c.box[1], width: c.box[2], height: c.box[3], path: c.d || "M 0 0", even_odd: c.rule === "evenodd" });

Object.defineProperties(CanvasRenderingContext2D.prototype, {
  fillStyle: {
    get() {
      const f = this.__s.fill;
      return typeof f === "string" ? serializeColor(f) : f;
    },
    set(v) {
      if (v instanceof CanvasGradient || v instanceof CanvasPattern) this.__s.fill = v;
      else {
        const c = parseColor(v);
        if (c !== null) this.__s.fill = c;
      }
    },
  },
  strokeStyle: {
    get() {
      const f = this.__s.stroke;
      return typeof f === "string" ? serializeColor(f) : f;
    },
    set(v) {
      if (v instanceof CanvasGradient || v instanceof CanvasPattern) this.__s.stroke = v;
      else {
        const c = parseColor(v);
        if (c !== null) this.__s.stroke = c;
      }
    },
  },
  shadowColor: {
    get() {
      return serializeColor(this.__s.shadowColor);
    },
    set(v) {
      const c = parseColor(v);
      if (c !== null) this.__s.shadowColor = c;
    },
  },
  lineWidth: number("lineWidth", (v) => v > 0),
  miterLimit: number("miterLimit", (v) => v > 0),
  lineDashOffset: number("dashOffset", () => true),
  globalAlpha: number("alpha", (v) => v >= 0 && v <= 1),
  shadowBlur: number("shadowBlur", (v) => v >= 0),
  shadowOffsetX: number("shadowOffsetX", () => true),
  shadowOffsetY: number("shadowOffsetY", () => true),
  lineCap: keyword("lineCap", ["butt", "round", "square"]),
  lineJoin: keyword("lineJoin", ["round", "bevel", "miter"]),
  globalCompositeOperation: keyword("op", [...OPERATIONS]),
  textAlign: keyword("textAlign", ["start", "end", "left", "right", "center"]),
  textBaseline: keyword("textBaseline", ["top", "hanging", "middle", "alphabetic", "ideographic", "bottom"]),
  direction: keyword("direction", ["ltr", "rtl", "inherit"]),
  fontKerning: keyword("fontKerning", ["auto", "normal", "none"]),
  fontStretch: keyword("fontStretch", ["ultra-condensed", "extra-condensed", "condensed", "semi-condensed", "normal", "semi-expanded", "expanded", "extra-expanded", "ultra-expanded"]),
  fontVariantCaps: keyword("fontVariantCaps", ["normal", "small-caps", "all-small-caps", "petite-caps", "all-petite-caps", "unicase", "titling-caps"]),
  textRendering: keyword("textRendering", ["auto", "optimizeSpeed", "optimizeLegibility", "geometricPrecision"]),
  imageSmoothingQuality: keyword("smoothingQuality", ["low", "medium", "high"]),
  imageSmoothingEnabled: {
    get() {
      return this.__s.smoothing;
    },
    set(v) {
      this.__s.smoothing = !!v;
    },
  },
  filter: {
    get() {
      return this.__s.filter;
    },
    set(v) {
      // A value Chromium doesn't take leaves the filter as it was.
      const text = String(v);
      const read = JSON.parse(__ngm_canvas_filter(text));
      if (!read) return;
      this.__s.filter = text;
      this.__s.filterFx = read.error ? read : read.effects.length ? read : null;
    },
  },
  font: {
    get() {
      return serializeFont(this.__s.font);
    },
    set(v) {
      const font = parseFont(v);
      if (font) this.__s.font = font;
    },
  },
  letterSpacing: {
    get() {
      return this.__s.letterSpacing;
    },
    set(v) {
      this.__s.letterSpacing = String(v);
    },
  },
  wordSpacing: {
    get() {
      return this.__s.wordSpacing;
    },
    set(v) {
      this.__s.wordSpacing = String(v);
    },
  },
});

/** What measureText() gives. */
class TextMetrics {
  constructor(values) {
    Object.assign(this, values);
  }
}

// Lines measured, by what was asked; forgotten when fonts are added.
const measured = new Map();

// ---------------------------------------------------------------- the element

/** HTML's rules for parsing non-negative integers; `fallback` when it fails. */
function dimension(v, fallback) {
  if (v === undefined || v === null || v === false) return fallback;
  const m = /^[\t\n\f\r ]*\+?(\d+)/.exec(String(v));
  return m ? Math.min(Number(m[1]), 2147483647) : fallback;
}

/** A canvas that is no element (`new OffscreenCanvas(w, h)`): drawn on, and drawn from. */
export class OffscreenCanvas {
  constructor(width, height) {
    this.__w = Math.max(0, Math.trunc(Number(width)) || 0);
    this.__h = Math.max(0, Math.trunc(Number(height)) || 0);
    this.__context = null;
  }
  __size() {
    return { w: this.__w, h: this.__h };
  }
  get width() {
    return this.__w;
  }
  set width(v) {
    this.__w = Math.max(0, Math.trunc(Number(v)) || 0);
    this.__context?.reset();
  }
  get height() {
    return this.__h;
  }
  set height(v) {
    this.__h = Math.max(0, Math.trunc(Number(v)) || 0);
    this.__context?.reset();
  }
  getContext(kind, options) {
    if (kind === "2d") {
      if (options?.alpha === false) throw notDone("draw on an opaque 2D context ({ alpha: false })");
      return (this.__context ??= new CanvasRenderingContext2D(this));
    }
    throw cant(`ngm can't draw an OffscreenCanvas with "${kind}"; it takes only the "2d" context`);
  }
  convertToBlob() {
    throw notDone("read the picture back (convertToBlob)");
  }
  transferToImageBitmap() {
    throw notDone("make an ImageBitmap (transferToImageBitmap)");
  }
}

/** A <canvas> host instance: an element the renderer serializes, and what a ref gets. */
export class CanvasElement extends Element {
  constructor(props) {
    super("canvas", props);
    this.__w = dimension(props.width, 300);
    this.__h = dimension(props.height, 150);
    this.__context = null;
  }
  __size() {
    return { w: this.__w, h: this.__h };
  }
  /** React set new props: a changed width or height resets the bitmap. */
  __update(old, props) {
    super.__update(old, props);
    if (this.__context === undefined) return;
    if (props.width !== old.width) this.width = dimension(props.width, 300);
    if (props.height !== old.height) this.height = dimension(props.height, 150);
  }
  /** Setting width or height, even to what it is, empties the bitmap. */
  #resize() {
    changed();
    const c = this.__context;
    if (c) {
      c.__s = defaults();
      c.__stack = [];
      c.__path.clear();
      c.__reset();
    }
  }
  get width() {
    return this.__w;
  }
  set width(v) {
    this.__w = Math.max(0, Math.trunc(Number(v)) || 0);
    this.#resize();
  }
  get height() {
    return this.__h;
  }
  set height(v) {
    this.__h = Math.max(0, Math.trunc(Number(v)) || 0);
    this.#resize();
  }
  getContext(kind, options) {
    if (kind === "2d") {
      if (options?.alpha === false) throw notDone("draw on an opaque 2D context ({ alpha: false })");
      return (this.__context ??= new CanvasRenderingContext2D(this));
    }
    if (kind === "webgl" || kind === "webgl2" || kind === "experimental-webgl") throw cant("ngm can't draw WebGL; a <canvas> takes only the \"2d\" context");
    if (kind === "webgpu") throw cant("ngm can't draw WebGPU; a <canvas> takes only the \"2d\" context");
    if (kind === "bitmaprenderer") throw notDone("show an ImageBitmap (\"bitmaprenderer\")");
    return null;
  }
  /** The bitmap as a PNG (or a JPEG), drawn on the GPU and read back. */
  toDataURL(type, quality) {
    const { w, h } = this.__size();
    if (!w || !h) return "data:,";
    const nodes = this.__context ? this.__context.__nodes : [];
    const kind = String(type ?? "image/png").toLowerCase() === "image/jpeg" ? "image/jpeg" : "image/png";
    return globalThis.__ngm_canvas_png(JSON.stringify([{ k: "group", bitmap: [w, h], children: nodes }]), w, h, kind, typeof quality === "number" ? quality : -1);
  }
  toBlob() {
    throw notDone("read the picture back (toBlob)");
  }
  transferControlToOffscreen() {
    throw notDone("draw from a worker (transferControlToOffscreen)");
  }
  captureStream() {
    throw notDone("record a stream (captureStream)");
  }
  /** For the frame: the bitmap's size and what is drawn on it. */
  get __serialized() {
    return { w: this.__w, h: this.__h, n: this.__context ? this.__context.__nodes : [] };
  }
}

/**
 * Pixels: rows of RGBA, alpha not multiplied in (`new ImageData(w, h)`,
 * or of the bytes given, `new ImageData(data, w, h?)`).
 */
export class ImageData {
  constructor(a, b, c) {
    let data, w, h;
    const size = (v, what) => {
      const n = Number(v);
      if (!Number.isFinite(n)) throw new TypeError(`ImageData: the ${what} isn't a number`);
      const t = Math.trunc(n);
      if (t < 0 || t > 0xffffffff) throw new TypeError(`ImageData: the ${what} is out of range`);
      if (t === 0) throw domError("IndexSizeError", `ImageData: the ${what} is 0`);
      return t;
    };
    if (a instanceof Uint8ClampedArray) {
      data = a;
      const n = data.length;
      if (!n || n % 4) throw domError("InvalidStateError", "ImageData: the data's length isn't a non-zero multiple of 4");
      w = size(b, "width");
      if ((n / 4) % w) throw domError("IndexSizeError", "ImageData: the data's length isn't a multiple of 4 times the width");
      h = n / 4 / w;
      if (c !== undefined && size(c, "height") !== h) throw domError("IndexSizeError", "ImageData: the data's length isn't 4 times the width times the height");
    } else {
      if (arguments.length < 2) throw new TypeError(`ImageData: ${arguments.length} arguments; it takes 2 or more`);
      w = size(a, "width");
      h = size(b, "height");
      if (w * h > 2 ** 28) throw domError("IndexSizeError", `ImageData: ${w}x${h} is too large`);
      data = new Uint8ClampedArray(w * h * 4);
    }
    Object.defineProperty(this, "width", { value: w, enumerable: true });
    Object.defineProperty(this, "height", { value: h, enumerable: true });
    Object.defineProperty(this, "data", { value: data, enumerable: true });
    Object.defineProperty(this, "colorSpace", { value: "srgb", enumerable: true });
    Object.defineProperty(this, "pixelFormat", { value: "rgba-unorm8", enumerable: true });
  }
}

// What a page has as globals, for code that makes its own paths or checks
// what it was given.
globalThis.Path2D ??= Path2D;
globalThis.ImageData ??= ImageData;
globalThis.CanvasGradient ??= CanvasGradient;
globalThis.CanvasPattern ??= CanvasPattern;
globalThis.CanvasRenderingContext2D ??= CanvasRenderingContext2D;
globalThis.HTMLCanvasElement ??= CanvasElement;
globalThis.DOMMatrix ??= DOMMatrix;
/**
 * An SVG <image>: as an <img>, its picture is read when its href is set
 * and `load` fires on the next turn (lottie-web waits for it before it
 * draws anything); one that can't be had stops the render.
 */
export class SvgImageElement extends Element {
  constructor(props = {}) {
    super("image", props);
  }
  __href() {
    return this.props.href ?? this.props.xlinkHref ?? null;
  }
  __update(old, props) {
    super.__update(old, props);
    const was = old.href ?? old.xlinkHref;
    const now = props.href ?? props.xlinkHref;
    if (now && now !== was) this.__load(false);
  }
  __load(read = true) {
    const src = this.__href();
    if (!src) return;
    if (read) pictureOf(String(src));
    setTimeout(() => {
      if (this.__href() !== src) return;
      const e = eventOf("load", this);
      this.props.onLoad?.(e);
      this.onload?.call(this, e);
      for (const [type, f] of this.__listeners ?? []) if (type === "load") (typeof f === "function" ? f : f.handleEvent).call(this, e);
    }, 0);
  }
  setAttribute(name, value) {
    super.setAttribute(name, value);
    const n = String(name).toLowerCase();
    if (n === "href" || n === "xlink:href") this.__load();
  }
  addEventListener(type, f) {
    if (typeof f === "function" || typeof f?.handleEvent === "function") (this.__listeners ??= []).push([String(type), f]);
  }
  removeEventListener(type, f) {
    if (this.__listeners) this.__listeners = this.__listeners.filter(([t, g]) => t !== String(type) || g !== f);
  }
}

made.image = () => new SvgImageElement({});
globalThis.Image ??= Image;
globalThis.HTMLImageElement ??= ImageElement;
globalThis.OffscreenCanvas ??= OffscreenCanvas;
globalThis.document ??= {};
// Elements made by code, outside the page: a canvas or a picture to draw
// from; others only hold what is set on them.
globalThis.document.createElement ??= (tag) => {
  const t = String(tag).toLowerCase();
  if (t === "canvas") return new CanvasElement({});
  if (t === "img") return new ImageElement({});
  if (t === "link" || t === "style") return new SheetElement(t, {});
  return new Element(t, {});
};
