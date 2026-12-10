// Web fonts. The page's API (FontFace, document.fonts) for code that adds
// fonts itself, and ngm's own versions of @remotion/fonts and
// @remotion/google-fonts, written from their documentation. Each face added
// goes to the host (__ngm_fonts), which fetches it and hands it to the
// text engine before the frame is laid out.

import { changed } from "./element.js";

globalThis.__ngm_fonts ??= [];

const unquote = (s) => String(s).trim().replace(/^["']|["']$/g, "");

const addFace = (face) => {
  changed();
  globalThis.__ngm_fonts.push({
    family: unquote(face.family),
    src: face.src,
    weight: String(face.weight ?? "normal"),
    style: String(face.style ?? "normal"),
    stretch: String(face.stretch ?? ""),
    unicodeRange: String(face.unicodeRange ?? "U+0-10FFFF"),
  });
};

// The faces' sources as an @font-face src: a string as written, a URL
// handed over by fetchFontData-style helpers, or the font's bytes.
const sourceOf = (source) => {
  if (typeof source === "string") return /^\s*(url|local)\(/.test(source) ? source : `url(${JSON.stringify(source)})`;
  if (source instanceof ArrayBuffer || ArrayBuffer.isView(source)) {
    const buffer = source instanceof ArrayBuffer ? source : source.buffer.slice(source.byteOffset, source.byteOffset + source.byteLength);
    return `url("${globalThis.__ngm_font_bytes(buffer)}")`;
  }
  throw new TypeError("FontFace: give a URL string or the font's bytes");
};

export class FontFace {
  constructor(family, source, descriptors = {}) {
    this.family = unquote(family);
    this.src = sourceOf(source);
    this.style = descriptors.style ?? "normal";
    this.weight = descriptors.weight ?? "normal";
    this.stretch = descriptors.stretch ?? "normal";
    this.unicodeRange = descriptors.unicodeRange ?? "U+0-10FFFF";
    this.featureSettings = descriptors.featureSettings ?? "normal";
    this.display = descriptors.display ?? "auto";
    this.status = "loaded";
    this.loaded = Promise.resolve(this);
  }
  load() {
    return Promise.resolve(this);
  }
}

const faces = new Set();
export const fontFaceSet = {
  status: "loaded",
  ready: null,
  add(face) {
    if (!faces.has(face)) {
      faces.add(face);
      addFace(face);
    }
    return this;
  },
  delete: (face) => faces.delete(face),
  has: (face) => faces.has(face),
  clear() {},
  check: () => true,
  load: () => Promise.resolve([]),
  forEach: (f) => faces.forEach((x) => f(x, x, fontFaceSet)),
  get size() {
    return faces.size;
  },
  [Symbol.iterator]: () => faces.values(),
  values: () => faces.values(),
  addEventListener() {},
  removeEventListener() {},
};
fontFaceSet.ready = Promise.resolve(fontFaceSet);

globalThis.FontFace ??= FontFace;
globalThis.document ??= {};
globalThis.document.fonts ??= fontFaceSet;

// ---------------------------------------------------------------- @remotion/fonts

/** Loads a font file under a family name: loadFont({ family, url, weight, style, unicodeRange }). */
export const loadFontFile = (options) => {
  if (typeof options !== "object" || options === null) return Promise.reject(new TypeError("loadFont() takes { family, url, … }"));
  const { family, url, weight, style, unicodeRange } = options;
  if (typeof url !== "string") return Promise.reject(new TypeError('loadFont() needs a "url"'));
  addFace({ family, src: `url(${JSON.stringify(url)})`, weight, style, unicodeRange });
  return Promise.resolve();
};

// ---------------------------------------------------------------- @remotion/google-fonts

/** One Google Fonts family, by the name it is imported as ("RobotoMono"). */
export const googleFont = (importName) => {
  const fontFamily = globalThis.__ngm_google_family(importName);
  const load = (variable) => (style, options = {}) => {
    const r = JSON.parse(globalThis.__ngm_google_font(importName, style ?? "", JSON.stringify({ weights: options.weights ?? null, subsets: options.subsets ?? null }), variable, true));
    for (const face of r.faces) globalThis.__ngm_fonts.push(face);
    changed();
    return { fontFamily: r.fontFamily, fonts: r.fonts, unicodeRanges: r.unicodeRanges, waitUntilDone: () => Promise.resolve(undefined) };
  };
  const getInfo = () => {
    const r = JSON.parse(globalThis.__ngm_google_font(importName, "", "{}", false, false));
    return { fontFamily: r.fontFamily, importName, version: "", url: r.url, unicodeRanges: r.unicodeRanges, fonts: r.fonts };
  };
  return { fontFamily, loadFont: load(false), loadVariableFont: load(true), getInfo };
};

/** Every family: { fontFamily, importName, load() }. */
export const getAvailableFonts = () =>
  JSON.parse(globalThis.__ngm_google_list()).map(({ fontFamily, importName }) => ({
    fontFamily,
    importName,
    load: () => Promise.resolve(googleFont(importName)),
  }));
