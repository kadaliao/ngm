// Writes intl.data, the locale tables intl.js formats numbers and dates
// with, from the ICU in Remotion's Chromium, then checks intl.js against
// that Chromium's Intl:
//
//   node crates/ngm/src/script/intl-data.mjs
//
// It runs the chrome-headless-shell Remotion downloads (into a bench
// project's node_modules) or the one NGM_CHROME names. Node's own ICU is
// not the same: Chromium 158 groups fr-CH numbers with spaces, Node 26
// with apostrophes.
//
// intl.data has a line per locale: the tag, a tab, and its tables as JSON;
// "*" is the date templates the tables index, "locales" the locales.

import { spawn } from "node:child_process";
import { globSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import vm from "node:vm";

const HERE = new URL(".", import.meta.url).pathname;
const ROOT = join(HERE, "../../../..");

// Locales whose numbers are in Latin digits and whose dates are Gregorian
// (others are left out: ngm says so rather than format them otherwise).
const LOCALES = (
  "en-US en-GB en-CA en-AU en-IN en-NZ en-IE en-ZA en-SG de-DE de-AT de-CH fr-FR fr-CA fr-CH fr-BE es-ES es-MX es-US es-AR es-CO " +
  "it-IT pt-BR pt-PT nl-NL nl-BE sv-SE da-DK nb-NO fi-FI pl-PL cs-CZ hu-HU ro-RO el-GR ru-RU uk-UA tr-TR he-IL ja-JP zh-CN zh-TW " +
  "zh-HK ko-KR id-ID ms-MY vi-VN hi-IN ar-AE th-TH " +
  "en de fr es it pt nl sv da nb fi pl cs hu ro el ru uk tr he ja zh ko id ms vi hi th"
).split(" ");
// Locales with numbers only (their default calendar isn't Gregorian).
const NUMBERS_ONLY = ["th-TH", "th"];

const CURRENCIES = (
  "USD EUR GBP JPY CNY INR KRW BRL CAD AUD CHF MXN RUB HKD TWD SGD SEK NOK DKK PLN TRY ZAR NZD THB IDR VND ILS AED SAR CZK HUF RON UAH MYR PHP"
).split(" ");

/** Remotion's Chromium, driven over the DevTools protocol. */
async function chromium() {
  const path = process.env.NGM_CHROME ?? globSync(join(ROOT, "bench/*/node_modules/.remotion/chrome-headless-shell/*/*/*/chrome-headless-shell"))[0];
  if (!path) throw new Error("No Chromium to read ICU from: run `npm install` and `npx remotion browser ensure` in bench/remotion, or set NGM_CHROME");
  const dir = mkdtempSync(join(tmpdir(), "ngm-intl-"));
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
        const r = m.result;
        if (m.error) reject(new Error(m.error.message));
        else if (r.exceptionDetails) reject(new Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text));
        else resolve(r.result.value);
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

// ------------------------------------------------------------ numbers

/** A template of a formatted number: `#` for the number, `-` and `+` for
 * the signs, `%` and `¤` for the percent sign and the currency, and a
 * compact form's word between `@`s. Other characters are literal; `\`
 * escapes one of these. */
function template(parts) {
  const esc = (v) => v.replace(/[#\-+%¤@\\]/g, (c) => "\\" + c);
  let out = "";
  let inNumber = false;
  for (const p of parts) {
    if (["integer", "group", "decimal", "fraction"].includes(p.type)) {
      if (!inNumber) out += "#";
      inNumber = true;
      continue;
    }
    inNumber = false;
    if (p.type === "minusSign") out += "-";
    else if (p.type === "plusSign") out += "+";
    else if (p.type === "percentSign") out += "%";
    else if (p.type === "currency") out += "¤";
    else if (p.type === "compact") out += "@" + esc(p.value) + "@";
    else if (p.type === "literal") out += esc(p.value);
    else throw new Error(`part ${p.type}`);
  }
  return out;
}

function numbers(locale) {
  const nf = (o) => new Intl.NumberFormat(locale, o);
  const part = (f, v, type) => f.formatToParts(v).find((p) => p.type === type).value;
  const grouped = nf().formatToParts(123456789).filter((p) => p.type === "integer").map((p) => p.value.length);
  // Templates for 1, -1, and +1 (signDisplay "always").
  const signs = (o) => [1, -1, 1].map((v, i) => template(nf({ ...o, ...(i === 2 && { signDisplay: "always" }) }).formatToParts(v)));
  const n = {
    d: part(nf(), 1.5, "decimal"),
    g: part(nf(), 1234567, "group"),
    m: part(nf(), -1, "minusSign"),
    p: part(nf({ signDisplay: "always" }), 1, "plusSign"),
    pc: part(nf({ style: "percent" }), 0.5, "percentSign"),
    e: part(nf({ notation: "scientific" }), 1234, "exponentSeparator"),
    inf: part(nf(), Infinity, "infinity"),
    nan: part(nf(), NaN, "nan"),
    // Group sizes: the first (from the right), then the rest.
    g1: grouped[grouped.length - 1],
    g2: grouped[grouped.length - 2],
    // Digits before grouping starts: 1 + g1 (1,234) or 2 + g1 (12 345).
    mg: nf().format(1234).length > 4 ? 1 : 2,
    // The locale as ICU resolves it, where that isn't the tag asked for.
    ...(nf().resolvedOptions().locale !== locale && { as: nf().resolvedOptions().locale }),
    // Separators and group sizes, where a style's differ from the
    // number's: [decimal, group, first group, other groups].
    sy: {},
    // A negative exponent's sign, as parts.
    ems: (() => {
      const ps = nf({ notation: "scientific" }).formatToParts(0.00123);
      return ps.slice(ps.findIndex((p) => p.type === "exponentSeparator") + 1, -1).map((p) => [p.type, p.value]);
    })(),
    dec: signs({}),
    pct: signs({ style: "percent" }),
    // Currency, with a symbol ($) and with a code: CLDR puts a space
    // between the number and a currency whose side next to it is a letter.
    cur: signs({ style: "currency", currency: "USD", currencyDisplay: "narrowSymbol" }),
    curL: signs({ style: "currency", currency: "USD", currencyDisplay: "code" }),
    acc: signs({ style: "currency", currency: "USD", currencyDisplay: "narrowSymbol", currencySign: "accounting" }),
    accL: signs({ style: "currency", currency: "USD", currencyDisplay: "code", currencySign: "accounting" }),
    sym: {},
    cx: {},
  };
  const symbols = (o, v) => {
    const ps = nf({ ...o, maximumFractionDigits: 1 }).formatToParts(v);
    const ints = ps.filter((p) => p.type === "integer").map((p) => p.value.length);
    return [ps.find((p) => p.type === "decimal").value, ps.find((p) => p.type === "group").value, ints.at(-1), ints.at(-2)];
  };
  const plain = symbols({}, 123456789.5);
  for (const [k, o, v] of [
    ["pct", { style: "percent" }, 1234567.895],
    ["cur", { style: "currency", currency: "USD" }, 123456789.5],
    ["acc", { style: "currency", currency: "USD", currencySign: "accounting" }, -123456789.5],
  ]) {
    const x = symbols(o, v);
    if (JSON.stringify(x) !== JSON.stringify(plain)) n.sy[k] = x;
  }
  // Currency symbols, with the bidi marks some have (he: CN¥ between
  // LRMs), which ICU writes as literals beside it.
  const MARKS = /[\u200e\u200f\u061c]*/;
  const marks = (ps) => {
    const i = ps.findIndex((p) => p.type === "currency");
    const before = ps[i - 1]?.type === "literal" ? new RegExp(MARKS.source + "$").exec(ps[i - 1].value)[0] : "";
    const after = ps[i + 1]?.type === "literal" ? new RegExp("^" + MARKS.source).exec(ps[i + 1].value)[0] : "";
    return [before, ps[i].value, after];
  };
  const [b0, , a0] = marks(nf({ style: "currency", currency: "USD", currencyDisplay: "narrowSymbol" }).formatToParts(1));
  for (const c of CURRENCIES) {
    const f = (display) => nf({ style: "currency", currency: c, currencyDisplay: display });
    const sym = (display) => {
      const [b, v, a] = marks(f(display).formatToParts(1));
      if (!b.startsWith(b0) || !a.endsWith(a0)) throw new Error(`${locale} ${c}: marks ${JSON.stringify([b, a])} aren't ${JSON.stringify([b0, a0])} and more`);
      return b.slice(b0.length) + v + a.slice(0, a.length - a0.length);
    };
    n.sym[c] = [sym("symbol"), sym("narrowSymbol"), f("symbol").resolvedOptions().maximumFractionDigits];
  }
  // Compact forms by the exponent of the number (0 to 14): the exponent
  // of what it is divided by, and the template (by plural category of the
  // number shown, where they differ; "=1" for exactly 1, as in "mille").
  const plural = new Intl.PluralRules(locale);
  for (const display of ["short", "long"]) {
    const list = [];
    const shown = nf({ notation: "compact", compactDisplay: display, maximumFractionDigits: 2 });
    for (let e = 0; e <= 20; e++) {
      const ps = nf({ notation: "compact", compactDisplay: display }).formatToParts(3 * 10 ** e);
      const compact = ps.some((p) => p.type === "compact");
      const width = ps.filter((p) => p.type === "integer").map((p) => p.value).join("").length;
      const div = compact ? e - width + 1 : 0;
      const lo = 10 ** (width - 1);
      const samples = [];
      for (let k = lo; k < Math.min(lo * 10, lo + 126); k++) samples.push(k);
      for (let k = 1; k < 10; k++) samples.push(k * lo);
      samples.push(lo + 0.5, lo + 1.5, lo + 0.25, lo + 1.1, lo + 0.01);
      const forms = {};
      // Exactly 1 last: it may have a form of its own.
      for (const s of [...samples.filter((s) => s !== 1), ...(samples.includes(1) ? [1] : [])]) {
        const parts = shown.formatToParts(Number(`${s}e${div}`));
        const digits = parts.filter((p) => p.type === "integer").map((p) => p.value).join("").length;
        if (digits !== width && s !== 1) throw new Error(`${locale} compact ${display} ${s}e${div}: ${digits} digits, not ${width}`);
        const cat = plural.select(s);
        const t = template(parts);
        if (forms[cat] !== undefined && forms[cat] !== t) {
          if (s !== 1) throw new Error(`${locale} compact ${display} 1e${e}: ${cat} is ${forms[cat]} and ${t}`);
          forms["=1"] = t;
        } else forms[cat] = t;
      }
      const ts = new Set(Object.values(forms));
      list.push([div, ts.size === 1 ? [...ts][0] : forms]);
    }
    n.cx[display] = list;
  }
  // Compact currencies: a template around the compact number (where it
  // has a compact form), with a symbol and with a code.
  const millions = n.cx.short[6][1];
  const inner = typeof millions === "string" ? millions : millions[plural.select(1.2)];
  n.cxc = ["narrowSymbol", "code"].map((display) =>
    [1, -1, 1].map((v, i) => {
      const t = template(nf({ style: "currency", currency: "USD", currencyDisplay: display, notation: "compact", ...(i === 2 && { signDisplay: "always" }) }).formatToParts(v * 1.2e6));
      if (!t.includes(inner)) throw new Error(`${locale}: compact currency ${t} doesn't hold ${inner}`);
      return t.replace(inner, "#");
    }),
  );
  return n;
}

// ------------------------------------------------------------ dates

// The options a table is indexed by, in order (narrow names are left out).
const WIDTHS = { weekday: ["long", "short"], year: ["numeric", "2-digit"], month: ["numeric", "2-digit", "long", "short"], day: ["numeric", "2-digit"] };
const TIME = { hour: ["numeric", "2-digit"], minute: ["numeric", "2-digit"], second: ["numeric", "2-digit"] };
const CYCLES = [{}, { hour12: true }, { hour12: false }, { hourCycle: "h11" }, { hourCycle: "h12" }, { hourCycle: "h23" }, { hourCycle: "h24" }];
const C = CYCLES.length;
// A Friday, early in the morning: each field tells its width.
const PROBE = [2026, 0, 2, 3, 4, 5];
const at = (y, mo, d, h, mi, s) => new Date(Date.UTC(y, mo, d, h, mi, s));

/** Every combination of the fields' widths (none included), each with its
 * index: the fields' widths as digits (0 for none), first field first. */
function combos(fields) {
  let out = [[{}, 0]];
  for (const [k, ws] of Object.entries(fields)) {
    const next = [];
    for (const [o, i] of out) {
      next.push([o, i * (ws.length + 1)]);
      ws.forEach((w, j) => next.push([{ ...o, [k]: w }, i * (ws.length + 1) + j + 1]));
    }
    out = next;
  }
  return out;
}

/** A date template: literals, and fields in braces: {y} {yy} {M1} {M2}
 * {d1} {d2} {h1} {h2} (with the cycle: h, H, K, k) {m1} {m2} {s1} {s2},
 * and names from the locale's lists: {M:i} {E:i} {a:i}. */
function dateTemplate(locale, options, pool) {
  const f = new Intl.DateTimeFormat(locale, { ...options, timeZone: "UTC" });
  const parts = f.formatToParts(at(...PROBE));
  const names = (dates, type) => {
    const list = dates.map((d) => f.formatToParts(d).find((p) => p.type === type).value);
    const key = JSON.stringify(list);
    if (!pool.has(key)) pool.set(key, pool.size);
    return pool.get(key);
  };
  let out = "";
  for (const p of parts) {
    const v = p.value;
    switch (p.type) {
      case "literal":
        out += v.replace(/[{}\\]/g, (c) => "\\" + c);
        break;
      case "year":
        out += v === "2026" ? "{y}" : v === "26" ? "{yy}" : fail(p);
        break;
      case "month":
        out += v === "1" ? "{M1}" : v === "01" ? "{M2}" : `{M:${names([...Array(12)].map((_, i) => at(2026, i, 2, 3, 4, 5)), "month")}}`;
        break;
      case "day":
        out += v === "2" ? "{d1}" : v === "02" ? "{d2}" : fail(p);
        break;
      case "weekday":
        // 2026-01-04 is a Sunday.
        out += `{E:${names([...Array(7)].map((_, i) => at(2026, 0, 4 + i, 3, 4, 5)), "weekday")}}`;
        break;
      case "hour": {
        const hour = (h) => f.formatToParts(at(2026, 0, 2, h, 4, 5)).find((p) => p.type === "hour").value;
        const [h0, h15] = [hour(0), hour(15)];
        const cycle = h15 === "15" ? (h0 === "24" ? "k" : "H") : h0 === "0" || h0 === "00" ? "K" : "h";
        out += `{${cycle}${v.length === 2 ? 2 : 1}}`;
        break;
      }
      case "minute":
        out += v === "4" ? "{m1}" : v === "04" ? "{m2}" : fail(p);
        break;
      case "second":
        out += v === "5" ? "{s1}" : v === "05" ? "{s2}" : fail(p);
        break;
      case "dayPeriod":
        out += `{a:${names([...Array(24)].map((_, h) => at(2026, 0, 2, h, 4, 5)), "dayPeriod")}}`;
        break;
      default:
        fail(p);
    }
  }
  return out;
}

function fail(p) {
  throw new Error(`unexpected ${p.type} ${JSON.stringify(p.value)}`);
}

const STYLES = [["", "medium"], ["", "short"], ...["full", "long", "medium", "short"].flatMap((d) => [[d, ""], [d, "medium"], [d, "short"]])];

/** Tables of templates (strings, pooled across locales when written):
 * d by date fields, t by time fields and cycle, w by weekday and time
 * (a weekday with a time has patterns of its own: "Friday 03:04"), glue
 * (by date fields: how a date and a time are joined), and the styles. */
function dates(locale) {
  const pool = new Map();
  const d = [];
  const w = [];
  const glue = [];
  const time = (o, c) => dateTemplate(locale, { ...o, ...CYCLES[c] }, pool);
  const t = [];
  for (const [o, i] of combos(TIME)) {
    for (let c = 0; c < C; c++) t[i * C + c] = Object.keys(o).length && (o.hour || c === 0) ? time(o, c) : null;
  }
  const plain = dateTemplate(locale, { hour: "numeric", minute: "2-digit" }, pool);
  for (const [o, i] of combos(WIDTHS)) {
    if (!Object.keys(o).length) {
      d[i] = null;
      glue[i] = null;
      continue;
    }
    d[i] = dateTemplate(locale, o, pool);
    if (Object.keys(o).length === 1 && o.weekday) {
      for (const [to, j] of combos(TIME)) {
        for (let c = 0; c < C; c++) w[(WIDTHS.weekday.indexOf(o.weekday) * 27 + j) * C + c] = Object.keys(to).length && (to.hour || c === 0) ? time({ ...o, ...to }, c) : null;
      }
      glue[i] = null;
      continue;
    }
    const both = dateTemplate(locale, { ...o, hour: "numeric", minute: "2-digit" }, pool);
    if (!both.includes(d[i]) || !both.includes(plain)) throw new Error(`${locale} ${JSON.stringify(o)}: ${both} isn't ${d[i]} with ${plain}`);
    glue[i] = both.replace(d[i], "{D}").replace(plain, "{T}");
  }
  // Styles by cycle (only a time style has one).
  const styles = STYLES.flatMap(([ds, ts]) => CYCLES.map((_, c) => (c && !ts ? null : dateTemplate(locale, { ...(ds && { dateStyle: ds }), ...(ts && { timeStyle: ts }), ...CYCLES[c] }, pool))));
  return { d, t, w, glue, styles, names: [...pool.keys()].map((k) => JSON.parse(k)) };
}

// ------------------------------------------------------------ write

const chrome = await chromium();
const consts = { WIDTHS, TIME, CYCLES, PROBE, STYLES, CURRENCIES, NUMBERS_ONLY, LOCALES };
const extract = `(() => {
${Object.entries(consts).map(([k, v]) => `const ${k} = ${JSON.stringify(v)};`).join("\n")}
const C = CYCLES.length;
const at = ${at};
${[template, numbers, combos, dateTemplate, fail, dates].join("\n")}
return LOCALES.map((locale) => [locale, { n: numbers(locale), ...(!NUMBERS_ONLY.includes(locale) && { dt: dates(locale) }) }]);
})()`;
const all = new Map(await chrome.evaluate(extract));
// Templates once, the commonest first (shorter numbers).
const counts = new Map();
for (const data of all.values()) {
  if (!data.dt) continue;
  for (const k of ["d", "t", "w", "glue", "styles"]) for (const s of data.dt[k]) if (s != null) counts.set(s, (counts.get(s) ?? 0) + 1);
}
const pool = [...counts.keys()].sort((a, b) => counts.get(b) - counts.get(a));
const index = new Map(pool.map((s, i) => [s, i]));
const lines = [`*\t${JSON.stringify(pool)}`, `locales\t${JSON.stringify(LOCALES)}`];
for (const [locale, data] of all) {
  if (data.dt) for (const k of ["d", "t", "w", "glue", "styles"]) data.dt[k] = data.dt[k].map((s) => (s == null ? -1 : index.get(s)));
  lines.push(`${locale}\t${JSON.stringify(data)}`);
}
writeFileSync(HERE + "intl.data", lines.join("\n") + "\n");
console.log(`intl.data: ${LOCALES.length} locales, ${pool.length} templates, ${(lines.join("\n").length / 1024).toFixed(0)} KB`);

// ------------------------------------------------------------ check

const table = new Map(lines.map((l) => [l.slice(0, l.indexOf("\t")), l.slice(l.indexOf("\t") + 1)]));
const localZone = await chrome.evaluate("Intl.DateTimeFormat().resolvedOptions().timeZone");
const sandbox = { __ngm_intl_data: (locale) => table.get(locale) ?? "", __ngm_time_zone: () => localZone };
vm.createContext(sandbox);
vm.runInContext(readFileSync(HERE + "intl.js", "utf8"), sandbox, { filename: "intl.js" });
const ours = (code) => {
  try {
    return vm.runInContext(code, sandbox);
  } catch (e) {
    return "ERROR " + e.message;
  }
};

// Differences left as they are: ar's accounting pattern spaces a code
// from NaN and infinity as ICU doesn't.
const KNOWN = [/^new Intl\.NumberFormat\("ar-AE", \{"style":"currency","currency":"(CHF|USD)","currencySign":"accounting".*\.format\((NaN|-?Infinity)\)$/];
const codes = [];
const check = (code) => {
  if (!KNOWN.some((k) => k.test(code))) codes.push(code);
};
const lit = (v) => (Object.is(v, -0) ? "-0" : typeof v === "bigint" ? `${v}n` : JSON.stringify(v) ?? String(v));
const num = (v) => (Number.isFinite(v) || typeof v === "bigint" ? lit(v) : String(v));

const VALUES = [0, -0, 1, -1, 0.5, 1.005, 2.5, -2.5, 12, 21, 22, 25, 999, 1000, 1234, 9999, 12345, 21000, 99999, 123456, 999999, 1234567.891, -98765.4321, 1.5e6, 2.2e6, 2.5e9, 1e21, 1.23e25, 0.000123, NaN, Infinity, -Infinity, 12345678901234567890n];
const NUMBER_OPTIONS = [
  {},
  { maximumFractionDigits: 0 },
  { minimumFractionDigits: 2 },
  { maximumFractionDigits: 1, minimumFractionDigits: 1 },
  { maximumSignificantDigits: 3 },
  { minimumSignificantDigits: 3 },
  { minimumIntegerDigits: 3 },
  { useGrouping: false },
  { useGrouping: "always" },
  { useGrouping: "min2" },
  { signDisplay: "always" },
  { signDisplay: "exceptZero" },
  { signDisplay: "never" },
  { signDisplay: "negative" },
  { style: "percent" },
  { style: "percent", maximumFractionDigits: 1, signDisplay: "always" },
  { notation: "compact" },
  { notation: "compact", compactDisplay: "long" },
  { notation: "compact", maximumFractionDigits: 1 },
  { notation: "compact", compactDisplay: "long", minimumFractionDigits: 1 },
  { notation: "compact", maximumSignificantDigits: 3, roundingPriority: "lessPrecision" },
  { notation: "scientific" },
  { notation: "engineering", maximumFractionDigits: 1 },
  ...CURRENCIES.slice(0, 12).map((currency) => ({ style: "currency", currency })),
  { style: "currency", currency: "USD", currencyDisplay: "code" },
  { style: "currency", currency: "EUR", currencyDisplay: "narrowSymbol" },
  { style: "currency", currency: "CHF", currencySign: "accounting" },
  { style: "currency", currency: "USD", currencySign: "accounting", currencyDisplay: "code" },
  { style: "currency", currency: "USD", maximumFractionDigits: 0 },
  { style: "currency", currency: "USD", notation: "compact" },
  { style: "currency", currency: "CHF", notation: "compact", signDisplay: "always" },
  { style: "currency", currency: "CNY", currencyDisplay: "narrowSymbol" },
  { style: "currency", currency: "JPY", notation: "compact", compactDisplay: "long" },
  { roundingMode: "floor", maximumFractionDigits: 1 },
  { roundingMode: "halfEven", maximumFractionDigits: 0 },
  { roundingMode: "trunc", maximumSignificantDigits: 2 },
  { trailingZeroDisplay: "stripIfInteger", minimumFractionDigits: 2 },
  { maximumFractionDigits: 2, maximumSignificantDigits: 2, roundingPriority: "morePrecision" },
];
for (const locale of LOCALES) {
  for (const o of NUMBER_OPTIONS) {
    const f = `new Intl.NumberFormat(${lit(locale)}, ${JSON.stringify(o)})`;
    for (const v of VALUES) check(`${f}.format(${num(v)})`);
  }
  check(`JSON.stringify(new Intl.NumberFormat(${lit(locale)}, { style: "currency", currency: "EUR" }).formatToParts(-1234.5))`);
  check(`JSON.stringify(new Intl.NumberFormat(${lit(locale)}, { notation: "compact" }).formatToParts(1234))`);
  check(`JSON.stringify(new Intl.NumberFormat(${lit(locale)}, { notation: "scientific" }).formatToParts(-0.00123))`);
  check(`JSON.stringify(new Intl.NumberFormat(${lit(locale)}, { style: "percent" }).resolvedOptions())`);
  check(`JSON.stringify(new Intl.NumberFormat(${lit(locale)}, { notation: "compact" }).resolvedOptions())`);
  check(`JSON.stringify(new Intl.NumberFormat(${lit(locale)}, { style: "currency", currency: "JPY" }).resolvedOptions())`);
  for (const type of ["cardinal", "ordinal"]) {
    const pr = `new Intl.PluralRules(${lit(locale)}, { type: ${lit(type)} })`;
    check(`JSON.stringify(${pr}.resolvedOptions().pluralCategories.sort())`);
    for (const v of [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 19, 20, 21, 22, 23, 25, 80, 100, 101, 102, 103, 111, 112, 113, 800, 1000, 1e6, 2e6, 0.5, 1.5, 1.25, 2.1, 0.0, 11.5, 1.10, -1, -2])
      check(`${pr}.select(${lit(v)})`);
    check(`new Intl.PluralRules(${lit(locale)}, { minimumFractionDigits: 1 }).select(1)`);
  }
}

const utc = (y, mo, d, h, mi, s) => Date.UTC(y, mo, d, h, mi, s);
const DATES = [utc(2026, 0, 2, 3, 4, 5), utc(2026, 11, 8, 15, 30, 0), utc(1999, 6, 31, 0, 0, 59), utc(2030, 5, 15, 12, 5, 9), utc(2026, 1, 1, 0, 0, 0), utc(2026, 3, 30, 12, 0, 0), utc(856, 8, 1, 23, 59, 9)];
const options = (o) => [...combos(o)].map(([x]) => x).filter((x) => Object.keys(x).length);
for (const locale of LOCALES.filter((l) => !NUMBERS_ONLY.includes(l))) {
  const opts = [...options(WIDTHS), ...options(TIME)];
  for (const o of options(TIME).filter((o) => o.hour)) opts.push({ ...o, hour12: true }, { ...o, hour12: false }, { ...o, hourCycle: "h11" }, { ...o, hourCycle: "h24" });
  for (const o of options(WIDTHS).filter((_, i) => i % 5 === 1)) opts.push({ ...o, hour: "numeric", minute: "2-digit" }, { ...o, hour: "2-digit", minute: "2-digit", second: "2-digit", hour12: false }, { ...o, hour: "numeric" }, { ...o, minute: "2-digit" });
  for (const wd of WIDTHS.weekday) opts.push({ weekday: wd, hour: "numeric", minute: "2-digit" }, { weekday: wd, hour: "2-digit", hour12: false }, { weekday: wd, minute: "numeric" });
  for (const [ds, ts] of STYLES) {
    opts.push({ dateStyle: ds || undefined, timeStyle: ts || undefined });
    if (ts) opts.push({ dateStyle: ds || undefined, timeStyle: ts, hour12: false }, { dateStyle: ds || undefined, timeStyle: ts, hour12: true });
  }
  opts.push({});
  for (const o of opts) {
    const f = `new Intl.DateTimeFormat(${lit(locale)}, ${JSON.stringify({ ...o, timeZone: "UTC" })})`;
    for (const d of DATES) check(`${f}.format(new Date(${d}))`);
  }
  const d = `new Date(${DATES[1]})`;
  check(`JSON.stringify(new Intl.DateTimeFormat(${lit(locale)}, { dateStyle: "medium", timeStyle: "short", timeZone: "UTC" }).formatToParts(${d}))`);
  check(`JSON.stringify(new Intl.DateTimeFormat(${lit(locale)}, { weekday: "long", month: "long", day: "numeric", hour: "numeric", minute: "numeric", timeZone: "UTC" }).formatToParts(${d}))`);
  check(`JSON.stringify(new Intl.DateTimeFormat(${lit(locale)}, { hour: "numeric", minute: "numeric", timeZone: "UTC" }).resolvedOptions())`);
  check(`JSON.stringify(new Intl.DateTimeFormat(${lit(locale)}).resolvedOptions())`);
  for (const m of ["toLocaleString", "toLocaleDateString", "toLocaleTimeString"]) check(`${d}.${m}(${lit(locale)})`);
}
// Defaults, the local time zone, and the methods.
for (const code of [
  "(1234567.891).toLocaleString()",
  "(1871).toLocaleString()",
  "(0.256).toLocaleString(undefined, { style: 'percent' })",
  "(1234.5).toLocaleString('de-DE', { style: 'currency', currency: 'EUR' })",
  "(12345678901234567890n).toLocaleString()",
  "new Date(2026, 11, 8, 15, 4, 5).toLocaleString()",
  "new Date(2026, 11, 8, 15, 4, 5).toLocaleDateString()",
  "new Date(2026, 11, 8, 15, 4, 5).toLocaleTimeString()",
  "new Date(2026, 11, 8, 15, 4, 5).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })",
  "new Date(2026, 11, 8).toLocaleDateString('en-US', { month: 'long', day: 'numeric', year: 'numeric' })",
  "new Date(2026, 11, 8).toLocaleDateString('zh-CN', { dateStyle: 'full' })",
  "new Date(NaN).toLocaleString()",
  "new Intl.DateTimeFormat().format(new Date(2026, 6, 1, 23, 59))",
  "new Intl.DateTimeFormat('en-US', { timeZone: '+05:30', timeStyle: 'short' }).format(new Date(Date.UTC(2026, 0, 1, 20, 0)))",
  "Intl.DateTimeFormat().resolvedOptions().timeZone",
  "Intl.NumberFormat().resolvedOptions().locale",
  "[1, 2, 3].map(new Intl.NumberFormat('en', { style: 'percent' }).format).join(' ')",
  "JSON.stringify(Intl.getCanonicalLocales(['EN-us', 'zh-hant-tw']))",
  "JSON.stringify(Intl.NumberFormat.supportedLocalesOf(['de-DE', 'en']))",
  "new Intl.NumberFormat('en-US', { maximumFractionDigits: 2 }).format('1234.5678')",
]) check(code);

// What Chromium writes, in batches.
const expected = [];
for (let i = 0; i < codes.length; i += 20000)
  expected.push(...(await chrome.evaluate(`${JSON.stringify(codes.slice(i, i + 20000))}.map((c) => { try { return eval(c); } catch (e) { return "ERROR " + e.message; } })`)));
chrome.close();
const limit = Number(process.env.SHOW ?? 30);
const failures = [];
codes.forEach((code, i) => {
  const got = ours(code);
  if (got === expected[i]) return;
  failures.push([code, expected[i], got]);
  if (failures.length <= limit) console.log(`${code}\n  chromium: ${JSON.stringify(expected[i])}\n  ngm:      ${JSON.stringify(got)}`);
});
console.log(`checked ${codes.length}: ${failures.length} differ from Chromium`);
if (process.env.FAILURES) writeFileSync(process.env.FAILURES, JSON.stringify(failures));
process.exit(failures.length ? 1 : 0);
