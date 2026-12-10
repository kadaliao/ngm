// Writes css.data: which values Remotion's Chromium takes for the
// properties ngm judges itself (dom/support.rs: those it would stop the
// render for), from CSS.supports() in that Chromium. A Rust test
// (`support::tests::chromium_drops_what_ngm_drops`) checks ngm's rules
// against it: a value Chromium drops must be dropped by ngm too, never
// stop the render.
//
//   node crates/ngm/src/dom/css-data.mjs
//
// Run it after changing the properties or the values below. The
// Chromium is the one bench/remotion's npm install brought (or
// NGM_CHROME).

import { spawn } from "node:child_process";
import { globSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = join(HERE, "../../../..");

// The properties, as CSS writes them.
const PROPERTIES = `
display position float direction writing-mode -webkit-writing-mode unicode-bidi hyphens -webkit-hyphens hyphenate-character -webkit-hyphenate-character line-break
word-break overflow-wrap word-wrap text-align-last text-wrap-style text-wrap transform-style transform-box
content-visibility box-decoration-break -webkit-box-decoration-break image-rendering image-orientation column-span
text-decoration-line text-decoration-style text-decoration-color text-decoration-thickness text-underline-offset text-underline-position
text-decoration-inset text-decoration -webkit-text-decoration text-indent word-spacing font-stretch font-optical-sizing
font-synthesis-weight font-synthesis-style font-synthesis-small-caps font-synthesis font-variant-emoji
font-variant-alternates font-variation-settings font-palette font-size-adjust font-language-override zoom order
column-count column-width columns column-rule-style row-rule-style rule-style background-blend-mode
background-attachment baseline-source border-image-source border-image clip margin-trim object-view-box offset-path
overflow-clip-margin text-box-trim text-box-edge text-emphasis-style -webkit-box-align -webkit-box-direction
-webkit-box-flex -webkit-box-ordinal-group -webkit-box-pack -webkit-box-reflect -webkit-text-security
-webkit-mask-box-image-source corner-shape corner-top-left-shape animation animation-name color-scheme contain
container-type container content font initial-letter grid-template-areas transform translate rotate scale
counter-reset counter-increment counter-set
`.trim().split(/\s+/);

// Every property is tried with every one of these.
const VALUES = [
  // CSS-wide.
  "inherit", "initial", "unset", "revert", "revert-layer",
  // Keywords.
  "none", "auto", "normal", "left", "right", "top", "bottom", "center", "start", "end", "inline-start", "inline-end",
  "ltr", "rtl", "horizontal-tb", "vertical-rl", "vertical-lr", "sideways-rl", "sideways-lr", "lr", "lr-tb", "rl",
  "rl-tb", "tb", "tb-rl", "embed", "isolate", "bidi-override", "isolate-override", "plaintext", "manual", "loose",
  "strict", "anywhere", "break-all", "keep-all", "break-word", "auto-phrase", "justify", "match-parent", "balance",
  "stable", "pretty", "avoid-orphans", "wrap", "nowrap", "flat", "preserve-3d", "content-box", "border-box",
  "padding-box", "fill-box", "stroke-box", "view-box", "visible", "hidden", "slice", "clone", "smooth",
  "high-quality", "pixelated", "crisp-edges", "-webkit-optimize-contrast", "from-image", "all", "solid", "double",
  "dotted", "dashed", "wavy", "groove", "ridge", "inset", "outset", "from-font", "under", "hanging", "each-line",
  "ultra-condensed", "condensed", "semi-expanded", "ultra-expanded", "weight", "style", "small-caps", "text",
  "emoji", "unicode", "historical-forms", "light", "dark", "reset", "scroll", "fixed", "local", "multiply", "screen",
  "color-dodge", "plus-lighter", "first", "last", "block", "inline", "block-start", "inline-end", "trim-start",
  "trim-both", "cap", "alphabetic", "ideographic", "filled", "open", "dot", "sesame", "stretch", "baseline",
  "reverse", "disc", "circle", "square", "above", "below", "round", "scoop", "bevel", "notch", "squircle",
  "infinite", "linear", "ease-in", "forwards", "paused", "alternate", "only", "size", "inline-size", "layout",
  "paint", "content", "scroll-state", "open-quote", "contents", "flow", "flow-root", "flex", "inline-flex", "grid",
  "inline-grid", "inline-block", "list-item", "table", "inline-table", "table-cell", "table-row", "ruby", "ruby-text",
  "math", "-webkit-box", "-webkit-inline-box", "-webkit-flex", "-webkit-inline-flex", "static", "relative",
  "absolute", "sticky", "-webkit-sticky", "caption", "menu", "icon", "status-bar", "bold", "italic",
  // Mistakes.
  "lefft", "flexx", "wavvy", "foo", "foo bar", "10qq", "px", "#ggg", "rgb(", "solid solid", "auto auto auto",
  // Numbers, lengths, percentages, angles, times.
  "0", "1", "2", "3", "-1", "1.5", "0.5", "-2.5", "1e1", "+4", "10px", "-3px", "0px", "1.5em", "2rem", "3lh",
  "4cqw", "5dvh", "1vmin", "2q", "1in", "50%", "-10%", "150%", "0%", "calc(10px + 5%)", "calc(2 * 3)",
  "calc(10px)", "min(10px, 5%)", "clamp(1px, 2vw, 3px)", "45deg", "0.25turn", "1s", "200ms",
  // Colors, images, strings, idents.
  "red", "#f00", "#ff000080", "rgb(1 2 3)", "rgba(0,0,0,.5)", "oklch(70% 0.1 200)", "color-mix(in srgb, red, blue)",
  "currentcolor", "currentColor", "transparent", "Canvas", "ButtonFace", "url(a.png)", "linear-gradient(red, blue)",
  "radial-gradient(circle, red, blue)", "image-set(url(a.png) 1x)", "\"x\"", "'abc'", "--my-ident", "spin",
  // More than one word.
  "auto auto", "auto 3", "3 auto", "10px 3", "3 10px", "200px 2", "none none", "10px 20px", "10px 20px 30px",
  "underline wavy red", "underline wavvy", "underline red 2px", "line-through dotted", "overline blue from-font",
  "underline 2px 3px", "underline overline", "underline underline", "italic bold 20px/1.5 Georgia, serif",
  "20px", "12px/30px a", "bold 1.2em", "small-caps 700 condensed 16px 'Fira Sans', sans-serif", "20px serif",
  "bold 20px", "spin 1s linear infinite", "1s ease-in 2 reverse", "none 0s", "spin, fade 2s", "1s 2s 3s",
  "spin 1s, none", "rect(1px, 2px, 3px, 4px)", "rect(1px 2px 3px 4px)", "rect(auto, auto, auto, auto)",
  "light dark", "only light", "only dark", "dark light", "light only", "layout paint", "size layout",
  "card / inline-size", "card / size", "card", "a b / normal", "\"tnum\" 1", "\"wght\" 500, \"wdth\" 80",
  "'wght' 500", "\"wght\"", "ex-height 0.5", "cap-height from-font", "10px hanging each-line", "hanging 5%",
  "block flow", "inline flex", "inline flow-root", "block flow-root", "list-item block", "block list-item",
  "inline list-item", "flow-root list-item", "block flow list-item", "block grid", "inline grid", "block ruby",
  "wrap balance", "nowrap pretty", "pretty nowrap", "balance balance", "above 10px", "below 5px linear-gradient(red, blue)",
  "superellipse(2)", "superellipse(infinity)", "round bevel", "round bevel scoop notch", "under left",
  "from-font under", "under from-font", "weight style", "weight style small-caps", "style weight", "position",
  "multiply, screen", "multiply screen", "scroll, fixed", "trim-both cap alphabetic", "cap alphabetic", "text text",
  "filled dot", "open circle", "dot filled", "\"*\"", "path('M0 0L10 10')", "ray(45deg)", "circle(50%)",
  "padding-box 10px", "10px content-box", "inset(10px)", "xywh(0 0 10px 10px)", "block-start inline-end",
  "url(a.png) 30 round", "linear-gradient(red, blue) 1", "url(a.png) 10% / 2px / 1px stretch", "1.5 2", "2 drop",
  "\"a b\" \"c d\"", "\"a b\" \"c\"", "\"a .\"", "\"a\"", "palette-mix(in lch, light, dark)", "--pal",
  "historical-forms stylistic(x)", "stylistic(x)", "translate(10px)", "rotate(10deg)", "url(a.png) / \"alt\"",
  "\"a\" counter(x)", "attr(title)", "1px 2px", "auto 10px",
  // Harder cases: words twice, numbers out of range, shapes that don't fit.
  "block inline", "flex flex", "inline-block list-item", "list-item list-item", "flow flex", "inline table",
  "underline 2px red solid", "red red", "solid dotted", "none underline", "underline none",
  "blink", "spelling-error", "grammar-error", "underline spelling-error", "line-through overline underline", "UNDERLINE",
  "spin 1s 2s 3s", "1s none none", "none none none", "spin spin", "none 1s forwards", "auto 1s",
  "bold bold 12px a", "1000 12px a", "1001 12px a", "0 12px a", "12px inherit", "12px default", "12px a, , b",
  "12px/normal a", "12px / 2 a", "-12px a", "italic 50% a", "normal normal normal normal 12px a",
  "condensed italic 12px \"A B\", serif", "12px a b c", "12px 'a' b",
  "only", "normal light", "light light", "size inline-size", "layout layout", "strict layout",
  "size scroll-state", "a / size scroll-state", "none / size", "a none", "a / normal",
  "counter(x) / 'alt'", "'a' / 'b' 'c'", "'a' / attr(x)", "\"a b\" \"a b\"", "\"a b a\"", "\"a ...\"",
  "\"a. b\"", "\"a\" \"b c\"", "\"a a\" \"b a\"", "hanging", "10px 10px", "each-line hanging 3em",
  "0 0", "0 3", "3 0", "auto auto 3", "left under", "under under", "above 10px url(a.png)", "3 1", "3 0",
  "ic-width 1", "ex-height -1", "triangle open", "filled filled", "calc(1px + 2px)", "calc(5% + 5%)",
  "calc(1 + 2)", "calc(1deg)", "min(1, 2)", "max(10px, 2em)", "-0", "1.", ".5", "5e-1", "1e", "1px2",
  "#abc", "#abcd", "#abcde", "rgb(1,2,3)", "hsl(1 2% 3%)", "lightgoldenrodyellow", "rebeccapurple",
  "redd", "-webkit-link", "accentcolor", "superellipse(-1)", "dark only", "only light dark",
  // Transforms.
  "translate(10px)", "translate(10px, 20%)", "translate(10px 20px)", "translateX(5%)", "translateZ(5%)",
  "translateZ(5px)", "translate3d(1px, 2px, 3px)", "translate3d(1px, 2px)", "translate3d(1px, 2%, 3px)", "scale(2)",
  "scale(2, 50%)", "scale(1 2)", "scaleX(-1)", "scale3d(1, 2, 3)", "rotate(10)", "rotate(0)", "rotate(1turn)",
  "rotateX(30deg)", "rotate3d(1, 1, 0, 45deg)", "rotate3d(1, 1, 45deg)", "skew(10deg, 5deg)", "skewX(10deg)",
  "skew(10deg 5deg)", "skewY(0)", "matrix(1, 0, 0, 1, 10, 20)", "matrix(1 0 0 1 10 20)", "matrix(1, 0, 0, 1, 10px, 20)",
  "matrix3d(1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1)", "matrix3d(1,0,0,0,0,1,0,0,0,0,1,0,0,0,0)", "perspective(500px)",
  "perspective(none)", "perspective(-5px)", "perspective(0)", "perspective(5)", "rotate(10deg)scale(2)",
  "rotate(10deg) scale(2)", "rotate(10deg), scale(2)", "wobble(2)", "translateX(calc(10px + 5%))",
  "rotate(calc(10deg * 2))", "scale(calc(2 * 2))", "scale(calc(50% + 10%))", "TRANSLATEX(10px)", "Rotate(5deg)",
  "x 10deg", "10deg z", "1 1 0 45deg", "45deg 1 1 0", "10px 20px 30px", "10px 20% 30%", "10px 20px 30%", "1 2 3",
  "50% 2", "x", "y y 10deg", "rotate(10deg", "translate()", "scale(2,)", "rotate(0.5turn) translate(-10px, 0)",
  "translate(10px, 20px, 30px)", "scale(1, 2, 3)", "rotateZ(-0.25turn)", "translate(0)", "translate(1em, -50%)",
  "scale(-1, 1) rotate(90deg)", "none rotate(1deg)", "rotate(1deg) none",
  // Counters.
  "list-item 2", "list-item -1", "list-item +3", "a 1 b", "a b 2", "list-item 2 3", "list-item 2.5", "list-item 1e1",
  "list-item calc(1 + 1)", "list-item calc(1.5)", "reversed(list-item)", "reversed(list-item) 3", "reversed(a) b",
  "reversed(none)", "reversed()", "reversed(a b)", "a none", "none a", "default", "a default", "a inherit", "A 1 a 2",
  "\\61 1", "-a 1", "--a 1", "-1a", "_a", "a1", "LIST-ITEM", "\u00e9 2", "a 2147483648",
];

async function chromium() {
  const path = process.env.NGM_CHROME ?? globSync(join(ROOT, "bench/*/node_modules/.remotion/chrome-headless-shell/*/*/*/chrome-headless-shell"))[0];
  if (!path) throw new Error("No Chromium: run `npm install` and `npx remotion browser ensure` in bench/remotion, or set NGM_CHROME");
  const dir = mkdtempSync(join(tmpdir(), "ngm-css-"));
  const child = spawn(path, ["--headless", "--disable-gpu", "--remote-debugging-port=0", `--user-data-dir=${dir}`, "about:blank"], { stdio: ["ignore", "ignore", "pipe"] });
  const browser = await new Promise((resolve, reject) => {
    let err = "";
    child.stderr.on("data", (d) => {
      err += d;
      const m = /DevTools listening on (ws:\S+)/.exec(err);
      if (m) resolve(m[1]);
    });
    child.on("exit", () => reject(new Error(`Chromium exited: ${err}`)));
  });
  const list = await (await fetch(`http://${new URL(browser).host}/json/list`)).json();
  const ws = new WebSocket(list.find((t) => t.type === "page").webSocketDebuggerUrl);
  await new Promise((resolve) => ws.addEventListener("open", resolve));
  const waiting = new Map();
  ws.addEventListener("message", (e) => {
    const m = JSON.parse(e.data);
    waiting.get(m.id)?.(m);
    waiting.delete(m.id);
  });
  let id = 0;
  const evaluate = (expression) =>
    new Promise((resolve, reject) => {
      waiting.set(++id, (m) => {
        if (m.error) reject(new Error(m.error.message));
        else if (m.result.exceptionDetails) reject(new Error(m.result.exceptionDetails.text));
        else resolve(m.result.result.value);
      });
      ws.send(JSON.stringify({ id, method: "Runtime.evaluate", params: { expression, returnByValue: true } }));
    });
  const close = () => {
    ws.close();
    child.kill("SIGKILL");
    rmSync(dir, { recursive: true, force: true });
  };
  return { evaluate, close };
}

const { evaluate, close } = await chromium();
try {
  const taken = await evaluate(`(${JSON.stringify(PROPERTIES)}).map(p => (${JSON.stringify(VALUES)}).map((v, i) => CSS.supports(p, v) ? i : -1).filter(i => i >= 0))`);
  let out = "# Written by css-data.mjs from Remotion's Chromium: the values, then for\n# each property the ones it takes (by number). Don't edit.\n";
  out += VALUES.join("\t") + "\n";
  PROPERTIES.forEach((p, i) => (out += `${p}\t${taken[i].join(" ")}\n`));
  writeFileSync(join(HERE, "css.data"), out);
  console.log(`css.data: ${PROPERTIES.length} properties × ${VALUES.length} values`);
} finally {
  close();
}
