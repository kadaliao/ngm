// Intl for QuickJS, which has none: NumberFormat, PluralRules and
// DateTimeFormat, and the toLocaleString methods that use them. The
// locale tables (intl.data) are made from ICU by intl-data.mjs, which also
// checks this file against ICU; run it after changing either:
//
//   node crates/ngm/src/script/intl-data.mjs
//
// What isn't here throws an error saying so: a number or a date written
// otherwise than Chromium writes it is worse than no video.
{
  const DEFAULT_LOCALE = "en-US";
  const notYet = (what) => {
    throw new Error(`ngm can't do ${what} yet`);
  };

  // ------------------------------------------------------------ locales

  const tables = new Map();
  const table = (locale) => {
    if (!tables.has(locale)) {
      const text = __ngm_intl_data(locale);
      tables.set(locale, text ? JSON.parse(text) : null);
    }
    return tables.get(locale);
  };
  let pool;
  const pooled = (i) => (pool ??= JSON.parse(__ngm_intl_data("*")))[i];

  const canonical = (tag) => {
    if (typeof tag !== "string" && (typeof tag !== "object" || tag === null)) throw new TypeError("Language ID should be string or object.");
    tag = String(tag);
    if (!/^[A-Za-z]{2,3}(-[A-Za-z0-9]{1,8})*$/.test(tag)) throw new RangeError(`Incorrect locale information provided: ${JSON.stringify(tag)}`);
    const parts = tag.split("-");
    const out = [parts[0].toLowerCase()];
    for (let i = 1; i < parts.length; i++) {
      const p = parts[i];
      if (p.length === 1) {
        out.push(...parts.slice(i).map((x) => x.toLowerCase()));
        break;
      }
      if (i === 1 && /^[A-Za-z]{4}$/.test(p)) out.push(p[0].toUpperCase() + p.slice(1).toLowerCase());
      else if (/^[A-Za-z]{2}$/.test(p)) out.push(p.toUpperCase());
      else out.push(p.toLowerCase());
    }
    return out.join("-");
  };
  const getCanonicalLocales = (locales) => {
    if (locales === undefined) return [];
    const list = typeof locales === "string" ? [locales] : Array.from(Object(locales));
    const out = [];
    for (const l of list) {
      const c = canonical(l);
      if (!out.includes(c)) out.push(c);
    }
    return out;
  };
  // Tags whose data is another's.
  const ALIASES = { "zh-Hans": "zh", "zh-Hans-CN": "zh-CN", "zh-Hant-TW": "zh-TW", "zh-Hant-HK": "zh-HK", no: "nb", "no-NO": "nb-NO" };
  const dataOf = (tag) => table(ALIASES[tag] ?? tag);

  /** The locale asked for (the first), with its tables. */
  const resolve = (locales) => {
    const tag = getCanonicalLocales(locales)[0] ?? DEFAULT_LOCALE;
    if (tag.includes("-u-")) notYet(`Unicode extensions in locales (${tag})`);
    const data = dataOf(tag);
    if (!data) throw new RangeError(`ngm can't format for the locale "${tag}": it has data for ${JSON.parse(__ngm_intl_data("locales")).join(", ")}`);
    return { tag: data.n.as ?? tag, data };
  };
  const supportedLocalesOf = (locales) => getCanonicalLocales(locales).filter((t) => !t.includes("-u-") && dataOf(t));

  // ------------------------------------------------------------ options

  const get = (o, name, values, fallback) => {
    const v = o[name];
    if (v === undefined) return fallback;
    const s = String(v);
    if (values && !values.includes(s)) throw new RangeError(`Value ${s} out of range for options property ${name}`);
    return s;
  };
  const getNumber = (o, name, min, max, fallback) => {
    const v = o[name];
    if (v === undefined) return fallback;
    const n = Number(v);
    if (!Number.isFinite(n) || n < min || n > max) throw new RangeError(`${name} value is out of range.`);
    return Math.floor(n);
  };
  const ROUNDING_MODES = ["ceil", "floor", "expand", "trunc", "halfCeil", "halfFloor", "halfExpand", "halfTrunc", "halfEven"];

  /** Digit options (ECMA-402 SetNumberFormatDigitOptions). */
  const digitOptions = (o, mnfdDefault, mxfdDefault, notation) => {
    const r = { minimumIntegerDigits: getNumber(o, "minimumIntegerDigits", 1, 21, 1) };
    let mnfd = o.minimumFractionDigits;
    let mxfd = o.maximumFractionDigits;
    let mnsd = o.minimumSignificantDigits;
    let mxsd = o.maximumSignificantDigits;
    const increment = getNumber(o, "roundingIncrement", 1, 5000, 1);
    if (increment !== 1) notYet("roundingIncrement");
    r.roundingMode = get(o, "roundingMode", ROUNDING_MODES, "halfExpand");
    const priority = get(o, "roundingPriority", ["auto", "morePrecision", "lessPrecision"], "auto");
    r.trailingZeroDisplay = get(o, "trailingZeroDisplay", ["auto", "stripIfInteger"], "auto");
    const hasSd = mnsd !== undefined || mxsd !== undefined;
    const hasFd = mnfd !== undefined || mxfd !== undefined;
    let needSd = true;
    let needFd = true;
    if (priority === "auto") {
      needSd = hasSd;
      if (needSd || (!hasFd && notation === "compact")) needFd = false;
    }
    if (needSd) {
      if (hasSd) {
        mnsd = getNumber({ mnsd }, "mnsd", 1, 21, 1);
        mxsd = getNumber({ mxsd }, "mxsd", mnsd, 21, 21);
      } else [mnsd, mxsd] = [1, 21];
      r.minimumSignificantDigits = mnsd;
      r.maximumSignificantDigits = mxsd;
    }
    if (needFd) {
      if (hasFd) {
        mnfd = getNumber({ mnfd }, "mnfd", 0, 100, undefined);
        mxfd = getNumber({ mxfd }, "mxfd", 0, 100, undefined);
        if (mnfd === undefined) mnfd = Math.min(mnfdDefault, mxfd);
        else if (mxfd === undefined) mxfd = Math.max(mxfdDefault, mnfd);
        else if (mnfd > mxfd) throw new RangeError("maximumFractionDigits value is out of range.");
      } else [mnfd, mxfd] = [mnfdDefault, mxfdDefault];
      r.minimumFractionDigits = mnfd;
      r.maximumFractionDigits = mxfd;
    }
    if (!needSd && !needFd) {
      Object.assign(r, { minimumFractionDigits: 0, maximumFractionDigits: 0, minimumSignificantDigits: 1, maximumSignificantDigits: 2 });
      r.rounding = "morePrecision";
      r.roundingPriority = "morePrecision";
    } else {
      r.rounding = priority === "auto" ? (needSd ? "significant" : "fraction") : priority;
      r.roundingPriority = priority;
    }
    r.roundingIncrement = increment;
    return r;
  };

  // ------------------------------------------------------------ decimals

  // A number as decimal digits: 0.D × 10^exp, D without trailing zeros
  // (zero is D = ""). Numbers are taken at their shortest decimal, as ICU
  // takes them (1.005 rounds up).
  const decimal = (s) => {
    const m = /^(\d*)(?:\.(\d*))?(?:e([+-]?\d+))?$/i.exec(s);
    const int = m[1];
    const all = int + (m[2] ?? "");
    const lead = all.length - all.replace(/^0+/, "").length;
    const digits = all.slice(lead).replace(/0+$/, "");
    return digits ? { digits, exp: int.length + Number(m[3] ?? 0) - lead } : { digits: "", exp: 0 };
  };
  /** { negative, nan, inf, dec } of a Number, BigInt or numeric string. */
  const toValue = (x) => {
    if (typeof x === "bigint") return { negative: x < 0n, dec: decimal(String(x < 0n ? -x : x)) };
    if (typeof x === "string") {
      const s = x.trim();
      if (/^[+-]?(\d+\.?\d*|\.\d+)(e[+-]?\d+)?$/i.test(s)) {
        const negative = s[0] === "-";
        return { negative, dec: decimal(s.replace(/^[+-]/, "")) };
      }
    }
    const n = Number(x);
    if (Number.isNaN(n)) return { nan: true, negative: false };
    const negative = n < 0 || Object.is(n, -0);
    if (!Number.isFinite(n)) return { inf: true, negative };
    return { negative, dec: decimal(String(Math.abs(n))) };
  };
  const scale = (dec, by) => (dec.digits ? { digits: dec.digits, exp: dec.exp + by } : dec);
  const magnitude = (dec) => dec.exp - 1;

  /** Rounds to a multiple of 10^p. */
  const roundAt = (dec, p, mode, negative) => {
    let { digits, exp } = dec;
    let keep = exp - p;
    if (keep >= digits.length) return dec;
    if (keep < 0) {
      digits = "0".repeat(-keep) + digits;
      exp -= keep;
      keep = 0;
    }
    const head = digits.slice(0, keep);
    const rest = digits.slice(keep);
    const first = rest.charCodeAt(0) - 48;
    const half = first > 5 || (first === 5 && /[1-9]/.test(rest.slice(1))) ? 1 : first === 5 ? 0 : -1;
    const odd = head ? (head.charCodeAt(head.length - 1) - 48) % 2 === 1 : false;
    const up = {
      ceil: !negative,
      floor: negative,
      expand: true,
      trunc: false,
      halfCeil: half > 0 || (half === 0 && !negative),
      halfFloor: half > 0 || (half === 0 && negative),
      halfExpand: half >= 0,
      halfTrunc: half > 0,
      halfEven: half > 0 || (half === 0 && odd),
    }[mode];
    if (!up) {
      const d = head.replace(/0+$/, "");
      return d ? { digits: d, exp } : { digits: "", exp: 0 };
    }
    let i = head.length - 1;
    while (i >= 0 && head[i] === "9") i--;
    if (i < 0) return { digits: "1", exp: exp + 1 };
    return { digits: head.slice(0, i) + String.fromCharCode(head.charCodeAt(i) + 1), exp };
  };

  /** Rounds by the digit options: { dec, frac } (frac: fraction digits to
   * show, at least), and the rounding magnitude. */
  const rawFixed = (dec, mn, mx, mode, negative) => {
    const r = roundAt(dec, -mx, mode, negative);
    return { dec: r, frac: mn, at: -mx };
  };
  const rawPrecision = (dec, mn, mx, mode, negative) => {
    if (!dec.digits) return { dec, frac: mn - 1, at: 1 - mx };
    const r = roundAt(dec, magnitude(dec) - mx + 1, mode, negative);
    return { dec: r, frac: mn - 1 - magnitude(r), at: magnitude(r) - mx + 1 };
  };
  const rounded = (o, dec, negative) => {
    const fixed = () => rawFixed(dec, o.minimumFractionDigits, o.maximumFractionDigits, o.roundingMode, negative);
    const precise = () => rawPrecision(dec, o.minimumSignificantDigits, o.maximumSignificantDigits, o.roundingMode, negative);
    let r;
    if (o.rounding === "fraction") r = fixed();
    else if (o.rounding === "significant") r = precise();
    else {
      const [s, f] = [precise(), fixed()];
      if (o.rounding === "morePrecision") r = s.at <= f.at ? s : f;
      else r = s.at <= f.at ? f : s;
    }
    let frac = Math.max(r.frac, r.dec.digits.length - r.dec.exp, 0);
    if (o.trailingZeroDisplay === "stripIfInteger" && r.dec.digits.length <= r.dec.exp) frac = 0;
    return { dec: r.dec, frac };
  };
  /** Integer and fraction digits of a rounded decimal. */
  const digitStrings = ({ dec, frac }, minInt) => {
    const { digits, exp } = dec;
    let int = exp > 0 ? digits.slice(0, exp).padEnd(exp, "0") : "";
    let f = exp >= 0 ? digits.slice(exp) : "0".repeat(-exp) + digits;
    f = f.padEnd(frac, "0");
    int = int.replace(/^0+/, "").padStart(minInt, "0");
    return [int, f];
  };

  // ------------------------------------------------------------ plurals

  const millions = ({ i, v }) => i !== 0 && i % 1000000 === 0 && v === 0;
  const oneI1V0 = ({ i, v }) => (i === 1 && v === 0 ? "one" : "other");
  const oneN1 = ({ n }) => (n === 1 ? "one" : "other");
  const otherOnly = () => "other";
  const slavic = ({ i, v }) =>
    v !== 0 ? "other" : i % 10 === 1 && i % 100 !== 11 ? "one" : i % 10 >= 2 && i % 10 <= 4 && !(i % 100 >= 12 && i % 100 <= 14) ? "few" : "many";
  // CLDR's rules, and their categories.
  const CARDINAL = {
    en: [oneI1V0, "one other"],
    de: [oneI1V0, "one other"],
    nl: [oneI1V0, "one other"],
    sv: [oneI1V0, "one other"],
    fi: [oneI1V0, "one other"],
    el: [oneN1, "one other"],
    hu: [oneN1, "one other"],
    tr: [oneN1, "one other"],
    nb: [oneN1, "one other"],
    es: [(o) => (o.n === 1 ? "one" : millions(o) ? "many" : "other"), "one many other"],
    it: [(o) => (o.i === 1 && o.v === 0 ? "one" : millions(o) ? "many" : "other"), "one many other"],
    fr: [(o) => (o.i <= 1 ? "one" : millions(o) ? "many" : "other"), "one many other"],
    pt: [(o) => (o.i <= 1 ? "one" : millions(o) ? "many" : "other"), "one many other"],
    "pt-PT": [(o) => (o.i === 1 && o.v === 0 ? "one" : millions(o) ? "many" : "other"), "one many other"],
    da: [({ n, i, t }) => (n === 1 || (t !== 0 && i <= 1) ? "one" : "other"), "one other"],
    pl: [({ i, v }) => (v !== 0 ? "other" : i === 1 ? "one" : i % 10 >= 2 && i % 10 <= 4 && !(i % 100 >= 12 && i % 100 <= 14) ? "few" : "many"), "one few many other"],
    cs: [({ i, v }) => (v !== 0 ? "many" : i === 1 ? "one" : i >= 2 && i <= 4 ? "few" : "other"), "one few many other"],
    ro: [({ i, v, n }) => (i === 1 && v === 0 ? "one" : v !== 0 || n === 0 || (n !== 1 && n % 100 >= 1 && n % 100 <= 19) ? "few" : "other"), "one few other"],
    ru: [slavic, "one few many other"],
    uk: [slavic, "one few many other"],
    he: [({ i, v }) => ((i === 1 && v === 0) || (i === 0 && v !== 0) ? "one" : i === 2 && v === 0 ? "two" : "other"), "one two other"],
    hi: [({ i, n }) => (i === 0 || n === 1 ? "one" : "other"), "one other"],
    ar: [
      ({ n }) => (n === 0 ? "zero" : n === 1 ? "one" : n === 2 ? "two" : Number.isInteger(n) && n % 100 >= 3 && n % 100 <= 10 ? "few" : Number.isInteger(n) && n % 100 >= 11 ? "many" : "other"),
      "zero one two few many other",
    ],
    ja: [otherOnly, "other"],
    zh: [otherOnly, "other"],
    ko: [otherOnly, "other"],
    id: [otherOnly, "other"],
    ms: [otherOnly, "other"],
    vi: [otherOnly, "other"],
    th: [otherOnly, "other"],
  };
  const ORDINAL = {
    en: [({ n }) => (n % 10 === 1 && n % 100 !== 11 ? "one" : n % 10 === 2 && n % 100 !== 12 ? "two" : n % 10 === 3 && n % 100 !== 13 ? "few" : "other"), "one two few other"],
    fr: [oneN1, "one other"],
    ms: [oneN1, "one other"],
    vi: [oneN1, "one other"],
    ro: [oneN1, "one other"],
    it: [({ n }) => ([11, 8, 80, 800].includes(n) ? "many" : "other"), "many other"],
    sv: [({ n }) => ((n % 10 === 1 || n % 10 === 2) && n % 100 !== 11 && n % 100 !== 12 ? "one" : "other"), "one other"],
    hu: [({ n }) => (n === 1 || n === 5 ? "one" : "other"), "one other"],
    hi: [({ n }) => (n === 1 ? "one" : n === 2 || n === 3 ? "two" : n === 4 ? "few" : n === 6 ? "many" : "other"), "one two few many other"],
    uk: [({ n }) => (n % 10 === 3 && n % 100 !== 13 ? "few" : "other"), "few other"],
  };
  const rules = (tag, type) => {
    const lang = tag.split("-")[0];
    const set = type === "ordinal" ? ORDINAL : CARDINAL;
    const r = set[tag] ?? set[lang] ?? (type === "ordinal" && CARDINAL[lang] ? [otherOnly, "other"] : undefined);
    if (!r) notYet(`plural rules for "${tag}"`);
    return r;
  };
  /** CLDR's operands of a number as written. */
  const operands = (int, frac) => {
    const t = frac.replace(/0+$/, "");
    return { n: Number(`${int}.${frac || 0}`), i: Number(int), v: frac.length, w: t.length, f: Number(frac || 0), t: Number(t || 0) };
  };

  function PluralRules(locales, options) {
    if (!new.target) throw new TypeError("Constructor Intl.PluralRules requires 'new'");
    const o = options === undefined ? {} : Object(options);
    const { tag } = resolve(locales);
    this._locale = tag;
    this._type = get(o, "type", ["cardinal", "ordinal"], "cardinal");
    if (get(o, "notation", ["standard", "scientific", "engineering", "compact"], "standard") !== "standard") notYet("Intl.PluralRules with a notation");
    this._digits = digitOptions(o, 0, 3, "standard");
    this._rules = rules(tag, this._type);
  }
  PluralRules.prototype.select = function (n) {
    const v = toValue(Number(n));
    if (v.nan || v.inf) return "other";
    const [int, frac] = digitStrings(rounded(this._digits, v.dec, false), this._digits.minimumIntegerDigits);
    return this._rules[0](operands(int || "0", frac));
  };
  PluralRules.prototype.resolvedOptions = function () {
    const d = this._digits;
    const r = { locale: this._locale, type: this._type, minimumIntegerDigits: d.minimumIntegerDigits };
    if (d.minimumFractionDigits !== undefined) Object.assign(r, { minimumFractionDigits: d.minimumFractionDigits, maximumFractionDigits: d.maximumFractionDigits });
    if (d.minimumSignificantDigits !== undefined) Object.assign(r, { minimumSignificantDigits: d.minimumSignificantDigits, maximumSignificantDigits: d.maximumSignificantDigits });
    return Object.assign(r, {
      pluralCategories: this._rules[1].split(" "),
      roundingIncrement: d.roundingIncrement,
      roundingMode: d.roundingMode,
      roundingPriority: d.roundingPriority,
      trailingZeroDisplay: d.trailingZeroDisplay,
    });
  };
  PluralRules.prototype.selectRange = () => notYet("Intl.PluralRules selectRange()");
  PluralRules.supportedLocalesOf = supportedLocalesOf;
  Object.defineProperty(PluralRules.prototype, Symbol.toStringTag, { value: "Intl.PluralRules", configurable: true });

  // ------------------------------------------------------------ numbers

  /** A number template as tokens: strings are literal; "#" the number,
   * "-" "+" "%" "¤" the signs, the percent sign and the currency, and
   * { compact } a compact form's word. */
  const parsed = new Map();
  const tokens = (t) => {
    let out = parsed.get(t);
    if (out) return out;
    out = [];
    let lit = "";
    const flush = () => {
      if (lit) out.push(lit);
      lit = "";
    };
    for (let i = 0; i < t.length; i++) {
      const c = t[i];
      if (c === "\\") lit += t[++i];
      else if (c === "@") {
        flush();
        let word = "";
        for (i++; t[i] !== "@"; i++) word += t[i] === "\\" ? t[++i] : t[i];
        out.push({ compact: word });
      } else if ("#-+%¤".includes(c)) {
        flush();
        out.push(c);
      } else lit += c;
    }
    flush();
    parsed.set(t, out);
    return out;
  };

  function NumberFormat(locales, options) {
    if (!new.target) return new NumberFormat(locales, options);
    const o = options === undefined ? {} : Object(options);
    const { tag, data } = resolve(locales);
    const n = data.n;
    this._locale = tag;
    this._n = n;
    const nu = get(o, "numberingSystem", undefined, "latn");
    if (nu !== "latn") notYet(`numbering system "${nu}"`);
    const style = get(o, "style", ["decimal", "percent", "currency", "unit"], "decimal");
    if (style === "unit") notYet('Intl.NumberFormat style "unit"');
    this._style = style;
    let currency = o.currency;
    if (currency !== undefined) {
      currency = String(currency);
      if (!/^[A-Za-z]{3}$/.test(currency)) throw new RangeError(`Invalid currency code : ${currency}`);
      currency = currency.toUpperCase();
    }
    const currencyDisplay = get(o, "currencyDisplay", ["code", "symbol", "narrowSymbol", "name"], "symbol");
    const currencySign = get(o, "currencySign", ["standard", "accounting"], "standard");
    if (style === "currency") {
      if (currency === undefined) throw new TypeError("Currency code is required with currency style.");
      if (!n.sym[currency]) notYet(`the currency ${currency} (it knows ${Object.keys(n.sym).join(" ")})`);
      if (currencyDisplay === "name") notYet('currencyDisplay "name"');
      Object.assign(this, { _currency: currency, _currencyDisplay: currencyDisplay, _currencySign: currencySign });
    }
    const notation = get(o, "notation", ["standard", "scientific", "engineering", "compact"], "standard");
    this._notation = notation;
    const cd = style === "currency" ? n.sym[currency][2] : 0;
    const [mnfd, mxfd] = style === "currency" && notation === "standard" ? [cd, cd] : [0, style === "percent" ? 0 : 3];
    this._digits = digitOptions(o, mnfd, mxfd, notation);
    const sy = style === "percent" ? "pct" : style !== "currency" ? "dec" : currencySign === "accounting" ? "acc" : "cur";
    this._symbols = n.sy[sy] ?? [n.d, n.g, n.g1, n.g2];
    this._compactDisplay = get(o, "compactDisplay", ["short", "long"], "short");
    const grouping = o.useGrouping;
    const groupingDefault = notation === "compact" ? "min2" : "auto";
    if (grouping === undefined || grouping === "true" || grouping === "false") this._grouping = groupingDefault;
    else if (grouping === true) this._grouping = "always";
    else if (!grouping) this._grouping = false;
    else this._grouping = get({ g: grouping }, "g", ["min2", "auto", "always"]);
    this._signDisplay = get(o, "signDisplay", ["auto", "never", "always", "exceptZero", "negative"], "auto");
  }

  const proto = NumberFormat.prototype;

  /** Integer, group, decimal and fraction parts of a rounded number. */
  proto._numberParts = function (r) {
    const [d, sep, g1, g2] = this._symbols;
    const [int, frac] = digitStrings(r, this._digits.minimumIntegerDigits);
    const out = [];
    const g = this._grouping;
    const min = g === "always" ? 1 : g === "min2" ? Math.max(2, this._n.mg) : this._n.mg;
    const whole = int || "0";
    if (g && whole.length - g1 >= min) {
      const groups = [whole.slice(-g1)];
      let rest = whole.slice(0, -g1);
      while (rest.length > g2) {
        groups.unshift(rest.slice(-g2));
        rest = rest.slice(0, -g2);
      }
      groups.unshift(rest);
      groups.forEach((x, i) => {
        if (i) out.push({ type: "group", value: sep });
        out.push({ type: "integer", value: x });
      });
    } else out.push({ type: "integer", value: whole });
    if (frac) out.push({ type: "decimal", value: d }, { type: "fraction", value: frac });
    return { parts: out, int: whole, frac };
  };

  /** Rounds x scaled down by an exponent chosen for its magnitude, again
   * with the next if rounding carried it into another (ECMA-402
   * ComputeExponent). */
  proto._exponent = function (dec, negative, choose) {
    if (!dec.digits) return { exponent: 0, r: rounded(this._digits, dec, negative) };
    const m = magnitude(dec);
    let exponent = choose(m);
    let r = rounded(this._digits, scale(dec, -exponent), negative);
    if (r.dec.digits && magnitude(r.dec) !== m - exponent) {
      const next = choose(m + 1);
      if (next !== exponent) {
        exponent = next;
        r = rounded(this._digits, scale(dec, -exponent), negative);
      }
    }
    return { exponent, r };
  };

  proto.formatToParts = function (x) {
    const n = this._n;
    const v = toValue(x);
    let number;
    let compact;
    let zero = false;
    let exponentParts = [];
    if (v.nan) number = [{ type: "nan", value: n.nan }];
    else if (v.inf) number = [{ type: "infinity", value: n.inf }];
    else {
      let dec = this._style === "percent" ? scale(v.dec, 2) : v.dec;
      let r;
      if (this._notation === "scientific" || this._notation === "engineering") {
        const step = this._notation === "engineering" ? 3 : 1;
        const e = this._exponent(dec, v.negative, (m) => Math.floor(m / step) * step);
        r = e.r;
        exponentParts = [{ type: "exponentSeparator", value: n.e }];
        if (e.exponent < 0) for (const [type, value] of n.ems) exponentParts.push({ type, value });
        exponentParts.push({ type: "exponentInteger", value: String(Math.abs(e.exponent)) });
      } else if (this._notation === "compact") {
        // Currencies have short forms only.
        const list = n.cx[this._style === "currency" ? "short" : this._compactDisplay];
        const e = this._exponent(dec, v.negative, (m) => (m < 0 ? 0 : list[Math.min(m, list.length - 1)][0]));
        r = e.r;
        const m = r.dec.digits ? magnitude(r.dec) + e.exponent : 0;
        compact = list[Math.max(0, Math.min(m, list.length - 1))][1];
      } else r = rounded(this._digits, dec, v.negative);
      zero = !r.dec.digits;
      const p = this._numberParts(r);
      number = p.parts;
      if (compact !== undefined && typeof compact !== "string") {
        const one = p.int === "1" && !/[1-9]/.test(p.frac);
        const cat = one && compact["=1"] !== undefined ? "=1" : rules(this._locale, "cardinal")[0](operands(p.int, p.frac));
        compact = compact[cat] ?? notYet(`the compact form for ${cat} in ${this._locale}`);
      }
    }
    // The sign (ECMA-402 GetNumberFormatPattern).
    const negative = v.negative && !v.nan;
    let sign;
    switch (this._signDisplay) {
      case "never":
        sign = 0;
        break;
      case "auto":
        sign = negative ? 1 : 0;
        break;
      case "always":
        sign = negative ? 1 : 2;
        break;
      case "exceptZero":
        sign = v.nan || zero ? 0 : negative ? 1 : 2;
        break;
      case "negative":
        sign = negative && !zero ? 1 : 0;
        break;
    }
    let currency;
    let t;
    if (this._style === "currency") {
      const [symbol, narrow] = n.sym[this._currency];
      currency = this._currencyDisplay === "code" ? this._currency : this._currencyDisplay === "narrowSymbol" ? narrow : symbol;
      // A space between a digit and a currency that ends (or starts) with
      // a letter at the number's side.
      const before = n.cur[0].indexOf("¤") < n.cur[0].indexOf("#");
      const bare = currency.replace(/^[\u200e\u200f\u061c]+|[\u200e\u200f\u061c]+$/g, "");
      const edge = before ? bare.at(-1) : bare[0];
      const letter = !v.nan && !v.inf && !/[\p{S}\p{Z}]/u.test(edge);
      if (this._currencySign === "accounting") {
        if (compact !== undefined) notYet("compact accounting");
        t = (letter ? n.accL : n.acc)[sign];
      } else if (compact !== undefined && compact.includes("@")) {
        t = n.cxc[letter ? 1 : 0][sign];
      } else t = (letter ? n.curL : n.cur)[sign];
    } else t = (this._style === "percent" ? n.pct : n.dec)[sign];
    const out = [];
    const literal = (s) => {
      if (out.length && out.at(-1).type === "literal") out.at(-1).value += s;
      else out.push({ type: "literal", value: s });
    };
    const emit = (tok, inner) => {
      if (typeof tok === "string" && tok.length > 1) return literal(tok);
      if (typeof tok === "object") return out.push({ type: "compact", value: tok.compact });
      switch (tok) {
        case "#":
          if (inner) for (const x of tokens(inner)) emit(x);
          else out.push(...number, ...exponentParts);
          return;
        case "-":
          return out.push({ type: "minusSign", value: n.m });
        case "+":
          return out.push({ type: "plusSign", value: n.p });
        case "%":
          return out.push({ type: "percentSign", value: n.pc });
        case "¤": {
          // Bidi marks around a symbol are literals.
          const [, b, c, a] = /^([\u200e\u200f\u061c]*)(.*?)([\u200e\u200f\u061c]*)$/su.exec(currency);
          if (b) literal(b);
          out.push({ type: "currency", value: c });
          if (a) literal(a);
          return;
        }
        default:
          literal(tok);
      }
    };
    for (const tok of tokens(t)) emit(tok, tok === "#" ? compact : undefined);
    return out;
  };
  proto._format = function (x) {
    return this.formatToParts(x)
      .map((p) => p.value)
      .join("");
  };
  Object.defineProperty(proto, "format", {
    get() {
      return (this._bound ??= (x) => this._format(x));
    },
    configurable: true,
  });
  proto.formatRange = proto.formatRangeToParts = () => notYet("Intl.NumberFormat formatRange()");
  proto.resolvedOptions = function () {
    const d = this._digits;
    const r = { locale: this._locale, numberingSystem: "latn", style: this._style };
    if (this._style === "currency") Object.assign(r, { currency: this._currency, currencyDisplay: this._currencyDisplay, currencySign: this._currencySign });
    r.minimumIntegerDigits = d.minimumIntegerDigits;
    if (d.minimumFractionDigits !== undefined) Object.assign(r, { minimumFractionDigits: d.minimumFractionDigits, maximumFractionDigits: d.maximumFractionDigits });
    if (d.minimumSignificantDigits !== undefined) Object.assign(r, { minimumSignificantDigits: d.minimumSignificantDigits, maximumSignificantDigits: d.maximumSignificantDigits });
    r.useGrouping = this._grouping;
    r.notation = this._notation;
    if (this._notation === "compact") r.compactDisplay = this._compactDisplay;
    return Object.assign(r, {
      signDisplay: this._signDisplay,
      roundingIncrement: d.roundingIncrement,
      roundingMode: d.roundingMode,
      roundingPriority: d.roundingPriority,
      trailingZeroDisplay: d.trailingZeroDisplay,
    });
  };
  NumberFormat.supportedLocalesOf = supportedLocalesOf;
  Object.defineProperty(proto, Symbol.toStringTag, { value: "Intl.NumberFormat", configurable: true });

  // ------------------------------------------------------------ dates

  const WEEKDAYS = ["long", "short"];
  const YEARS = ["numeric", "2-digit"];
  const MONTHS = ["numeric", "2-digit", "long", "short"];
  const DAYS = ["numeric", "2-digit"];
  const TIMES = ["numeric", "2-digit"];
  const STYLES = ["full", "long", "medium", "short"];
  // intl-data.mjs's STYLES: [date, time] pairs.
  const STYLE_INDEX = ["/medium", "/short", ...STYLES.flatMap((d) => [`${d}/`, `${d}/medium`, `${d}/short`])];

  const localZone = () => __ngm_time_zone();
  /** The time zone: { name, offset (minutes; undefined for the local zone) }. */
  const zone = (tz) => {
    if (tz === undefined) return { name: localZone() };
    const s = String(tz);
    if (/^(etc\/)?(utc|gmt|uct|zulu|universal|greenwich)$/i.test(s)) return { name: "UTC", offset: 0 };
    const m = /^([+-])(\d{2}):?(\d{2})$/.exec(s);
    if (m) return { name: `${m[1]}${m[2]}:${m[3]}`, offset: (m[1] === "-" ? -1 : 1) * (Number(m[2]) * 60 + Number(m[3])) };
    const local = localZone();
    if (local && s.toLowerCase() === local.toLowerCase()) return { name: local };
    notYet(`dates in the time zone "${s}": ngm writes them in UTC, a fixed offset like "+08:00", or this computer's zone${local ? ` (${local})` : ""}`);
  };

  const DATE_FIELDS = ["weekday", "era", "year", "month", "day"];
  const TIME_FIELDS = ["dayPeriod", "hour", "minute", "second", "fractionalSecondDigits"];

  function DateTimeFormat(locales, options) {
    if (!new.target) return new DateTimeFormat(locales, options);
    this._init(locales, options, "any", "date");
  }
  const dproto = DateTimeFormat.prototype;

  dproto._init = function (locales, options, required, defaults) {
    const o = options === undefined ? {} : Object(options);
    const { tag, data } = resolve(locales);
    if (!data.dt) notYet(`dates in the locale "${tag}" (its calendar isn't the Gregorian)`);
    const dt = data.dt;
    this._locale = tag;
    const calendar = get(o, "calendar", undefined, "gregory");
    if (calendar !== "gregory" && calendar !== "gregorian") notYet(`the calendar "${calendar}"`);
    const nu = get(o, "numberingSystem", undefined, "latn");
    if (nu !== "latn") notYet(`numbering system "${nu}"`);
    const hour12 = o.hour12 === undefined ? undefined : Boolean(o.hour12);
    const hourCycle = get(o, "hourCycle", ["h11", "h12", "h23", "h24"], undefined);
    this._zone = zone(o.timeZone);
    const f = {};
    const widths = {
      weekday: ["narrow", "short", "long"],
      era: ["narrow", "short", "long"],
      year: ["2-digit", "numeric"],
      month: ["2-digit", "numeric", "narrow", "short", "long"],
      day: ["2-digit", "numeric"],
      dayPeriod: ["narrow", "short", "long"],
      hour: ["2-digit", "numeric"],
      minute: ["2-digit", "numeric"],
      second: ["2-digit", "numeric"],
      fractionalSecondDigits: undefined,
      timeZoneName: ["short", "long", "shortOffset", "longOffset", "shortGeneric", "longGeneric"],
    };
    for (const [k, values] of Object.entries(widths)) {
      const v = k === "fractionalSecondDigits" ? getNumber(o, k, 1, 3, undefined) : get(o, k, values, undefined);
      if (v !== undefined) f[k] = v;
    }
    get(o, "formatMatcher", ["basic", "best fit"], "best fit");
    const dateStyle = get(o, "dateStyle", STYLES, undefined);
    const timeStyle = get(o, "timeStyle", STYLES, undefined);
    for (const k of ["era", "dayPeriod", "fractionalSecondDigits", "timeZoneName"]) if (f[k] !== undefined) notYet(`dates with ${k}`);
    if (f.weekday === "narrow" || f.month === "narrow") notYet("narrow weekday and month names");
    let t;
    if (dateStyle || timeStyle) {
      const field = Object.keys(f)[0];
      if (field) throw new TypeError(`Can't set option ${field} when ${dateStyle ? "dateStyle" : "timeStyle"} is used`);
      if (required === "date" && timeStyle) throw new TypeError("Invalid option : timeStyle");
      if (required === "time" && dateStyle) throw new TypeError("Invalid option : dateStyle");
      if (timeStyle === "full" || timeStyle === "long") notYet(`timeStyle "${timeStyle}" (it names the time zone)`);
      const i = STYLE_INDEX.indexOf(`${dateStyle ?? ""}/${timeStyle ?? ""}`);
      t = pooled(dt.styles[i * CYCLES + (timeStyle ? cycle(hour12, hourCycle) : 0)]);
      this._styles = { dateStyle, timeStyle };
    } else {
      const has = (list) => list.some((k) => f[k] !== undefined);
      let need = true;
      if (required !== "time" && has(DATE_FIELDS)) need = false;
      if (required !== "date" && has(TIME_FIELDS)) need = false;
      if (need && (defaults === "date" || defaults === "all")) Object.assign(f, { year: "numeric", month: "numeric", day: "numeric" });
      if (need && (defaults === "time" || defaults === "all")) Object.assign(f, { hour: "numeric", minute: "numeric", second: "numeric" });
      const idx = (v, list) => (v === undefined ? 0 : list.indexOf(v) + 1);
      const date = ((idx(f.weekday, WEEKDAYS) * 3 + idx(f.year, YEARS)) * 5 + idx(f.month, MONTHS)) * 3 + idx(f.day, DAYS);
      const time = (idx(f.hour, TIMES) * 3 + idx(f.minute, TIMES)) * 3 + idx(f.second, TIMES);
      const c = f.hour === undefined ? 0 : cycle(hour12, hourCycle);
      const at = (list, i) => {
        const k = list[i];
        if (k === undefined || k < 0) notYet(`dates with ${JSON.stringify(f)}`);
        return pooled(k);
      };
      if (!time) t = at(dt.d, date);
      else if (!date) t = at(dt.t, time * CYCLES + c);
      else if (date === idx(f.weekday, WEEKDAYS) * 45) t = at(dt.w, (WEEKDAYS.indexOf(f.weekday) * 27 + time) * CYCLES + c);
      else
        t = at(dt.glue, date)
          .replace("{D}", () => at(dt.d, date))
          .replace("{T}", () => at(dt.t, time * CYCLES + c));
      this._fields = f;
    }
    this._tokens = dateTokens(t);
    this._names = dt.names;
  };

  /** The tables' cycle: the locale's, hour12 true or false, or an hourCycle. */
  const CYCLES = 7;
  const cycle = (hour12, hourCycle) => (hour12 !== undefined ? (hour12 ? 1 : 2) : hourCycle ? 3 + ["h11", "h12", "h23", "h24"].indexOf(hourCycle) : 0);

  /** A date template as tokens: strings, and fields { f, w } or { f, names }. */
  const dateTokens = (t) => {
    const out = [];
    let lit = "";
    for (let i = 0; i < t.length; i++) {
      const c = t[i];
      if (c === "\\") lit += t[++i];
      else if (c === "{") {
        if (lit) out.push(lit);
        lit = "";
        const end = t.indexOf("}", i);
        const body = t.slice(i + 1, end);
        i = end;
        const colon = body.indexOf(":");
        if (colon > 0) out.push({ f: body[0], names: Number(body.slice(colon + 1)) });
        else if (body === "yy") out.push({ f: "y", w: 2 });
        else out.push({ f: body[0], w: body[0] === "y" ? 0 : Number(body[1]) });
      } else lit += c;
    }
    if (lit) out.push(lit);
    return out;
  };
  const TYPES = { y: "year", M: "month", d: "day", E: "weekday", a: "dayPeriod", h: "hour", H: "hour", K: "hour", k: "hour", m: "minute", s: "second" };

  dproto.formatToParts = function (date) {
    const time = date === undefined ? Date.now() : Number(date);
    if (!Number.isFinite(time) || Math.abs(time) > 8.64e15) throw new RangeError("Invalid time value");
    const z = this._zone;
    const d = new Date(z.offset === undefined ? time : time + z.offset * 60000);
    const local = z.offset === undefined;
    const v = {
      y: local ? d.getFullYear() : d.getUTCFullYear(),
      M: local ? d.getMonth() : d.getUTCMonth(),
      d: local ? d.getDate() : d.getUTCDate(),
      E: local ? d.getDay() : d.getUTCDay(),
      H: local ? d.getHours() : d.getUTCHours(),
      m: local ? d.getMinutes() : d.getUTCMinutes(),
      s: local ? d.getSeconds() : d.getUTCSeconds(),
    };
    const pad = (n, w) => String(n).padStart(w, "0");
    const out = [];
    for (const tok of this._tokens) {
      if (typeof tok === "string") {
        if (out.length && out.at(-1).type === "literal") out.at(-1).value += tok;
        else out.push({ type: "literal", value: tok });
        continue;
      }
      let value;
      switch (tok.f) {
        case "y":
          if (v.y < 1) notYet("dates before the year 1");
          value = tok.w === 2 ? pad(v.y % 100, 2) : String(v.y);
          break;
        case "M":
          value = tok.names !== undefined ? this._names[tok.names][v.M] : pad(v.M + 1, tok.w);
          break;
        case "d":
          value = pad(v.d, tok.w);
          break;
        case "E":
          value = this._names[tok.names][v.E];
          break;
        case "a":
          value = this._names[tok.names][v.H];
          break;
        case "h":
          value = pad(v.H % 12 || 12, tok.w);
          break;
        case "K":
          value = pad(v.H % 12, tok.w);
          break;
        case "H":
          value = pad(v.H, tok.w);
          break;
        case "k":
          value = pad(v.H || 24, tok.w);
          break;
        case "m":
          value = pad(v.m, tok.w);
          break;
        case "s":
          value = pad(v.s, tok.w);
          break;
      }
      out.push({ type: TYPES[tok.f], value });
    }
    return out;
  };
  dproto._format = function (date) {
    return this.formatToParts(date)
      .map((p) => p.value)
      .join("");
  };
  Object.defineProperty(dproto, "format", {
    get() {
      return (this._bound ??= (date) => this._format(date));
    },
    configurable: true,
  });
  dproto.formatRange = dproto.formatRangeToParts = () => notYet("Intl.DateTimeFormat formatRange()");
  dproto.resolvedOptions = function () {
    const r = { locale: this._locale, calendar: "gregory", numberingSystem: "latn" };
    if (this._zone.name === undefined) notYet("naming this computer's time zone (TZ isn't set and /etc/localtime isn't a link)");
    r.timeZone = this._zone.name;
    const hour = this._tokens.find((t) => t.f && "hHKk".includes(t.f));
    if (hour) {
      r.hourCycle = { h: "h12", K: "h11", H: "h23", k: "h24" }[hour.f];
      r.hour12 = r.hourCycle === "h12" || r.hourCycle === "h11";
    }
    if (this._styles) {
      if (this._styles.dateStyle) r.dateStyle = this._styles.dateStyle;
      if (this._styles.timeStyle) r.timeStyle = this._styles.timeStyle;
      return r;
    }
    // The fields as written.
    const width = (f) => {
      const tok = this._tokens.find((t) => t.f && TYPES[t.f] === f);
      if (!tok) return undefined;
      if (tok.names !== undefined) return this._fields[f];
      return f === "year" ? (tok.w === 2 ? "2-digit" : "numeric") : tok.w === 2 ? "2-digit" : "numeric";
    };
    for (const f of ["weekday", "year", "month", "day", "hour", "minute", "second"]) {
      const w = width(f);
      if (w !== undefined) r[f] = w;
    }
    return r;
  };
  DateTimeFormat.supportedLocalesOf = (locales) => supportedLocalesOf(locales).filter((t) => dataOf(t).dt);
  Object.defineProperty(dproto, Symbol.toStringTag, { value: "Intl.DateTimeFormat", configurable: true });

  // ------------------------------------------------------------ methods

  const method = (target, name, f) => Object.defineProperty(target, name, { value: f, writable: true, configurable: true });
  method(Number.prototype, "toLocaleString", function toLocaleString(locales, options) {
    return new NumberFormat(locales, options).format(Number.prototype.valueOf.call(this));
  });
  if (typeof BigInt !== "undefined")
    method(BigInt.prototype, "toLocaleString", function toLocaleString(locales, options) {
      return new NumberFormat(locales, options).format(BigInt.prototype.valueOf.call(this));
    });
  const dateMethod = (name, required, defaults) =>
    method(Date.prototype, name, {
      [name](locales, options) {
        const t = Date.prototype.getTime.call(this);
        if (Number.isNaN(t)) return "Invalid Date";
        const f = Object.create(dproto);
        f._init(locales, options, required, defaults);
        return f._format(t);
      },
    }[name]);
  dateMethod("toLocaleString", "any", "all");
  dateMethod("toLocaleDateString", "date", "date");
  dateMethod("toLocaleTimeString", "time", "time");

  const Intl = { getCanonicalLocales, NumberFormat, PluralRules, DateTimeFormat };
  Object.defineProperty(Intl, Symbol.toStringTag, { value: "Intl", configurable: true });
  Object.defineProperty(globalThis, "Intl", { value: Intl, writable: true, configurable: true });
}
