// What compositions and packages expect of a browser page, beyond the DOM:
// timers, text encoding, base64 and fetch(). Time is virtual: a timer runs
// when the frame is waiting for it (on delayRender()), at once, so a render
// never sleeps.

{
  // ------------------------------------------------------------ timers
  const timers = new Map();
  let nextId = 1;
  let now = 0;
  const add = (f, ms, args, every) => {
    const id = nextId++;
    if (typeof f !== "function") return id;
    const delay = Math.max(0, Number(ms) || 0);
    timers.set(id, { f, args, at: now + delay, every: every ? Math.max(1, delay) : 0 });
    return id;
  };
  globalThis.setTimeout = (f, ms, ...args) => add(f, ms, args, false);
  globalThis.setInterval = (f, ms, ...args) => add(f, ms, args, true);
  globalThis.clearTimeout = globalThis.clearInterval = (id) => void timers.delete(id);
  globalThis.requestAnimationFrame = (f) => add(() => f(now), 16, [], false);
  globalThis.cancelAnimationFrame = globalThis.clearTimeout;
  // Runs the earliest timer (only those due now unless `advance`); false
  // if there was none to run.
  globalThis.__ngm_run_timer = (advance) => {
    let first = null;
    for (const [id, t] of timers) if (!first || t.at < first[1].at) first = [id, t];
    if (!first || (!advance && first[1].at > now)) return false;
    const [id, t] = first;
    now = Math.max(now, t.at);
    if (t.every) t.at = now + t.every;
    else timers.delete(id);
    t.f(...t.args);
    return true;
  };

  // ------------------------------------------------------------ text
  class TextEncoder {
    get encoding() {
      return "utf-8";
    }
    encode(s = "") {
      const out = [];
      for (const ch of String(s)) {
        let c = ch.codePointAt(0);
        if (c < 0x80) out.push(c);
        else if (c < 0x800) out.push(0xc0 | (c >> 6), 0x80 | (c & 63));
        else if (c < 0x10000) out.push(0xe0 | (c >> 12), 0x80 | ((c >> 6) & 63), 0x80 | (c & 63));
        else out.push(0xf0 | (c >> 18), 0x80 | ((c >> 12) & 63), 0x80 | ((c >> 6) & 63), 0x80 | (c & 63));
      }
      return new Uint8Array(out);
    }
  }
  class TextDecoder {
    constructor(label = "utf-8") {
      this.encoding = String(label).toLowerCase();
    }
    decode(input) {
      if (input === undefined) return "";
      const b = input instanceof ArrayBuffer ? new Uint8Array(input) : new Uint8Array(input.buffer, input.byteOffset, input.byteLength);
      let s = "";
      for (let i = 0; i < b.length; ) {
        const c = b[i++];
        let cp;
        if (c < 0x80) cp = c;
        else if (c < 0xe0) cp = ((c & 31) << 6) | (b[i++] & 63);
        else if (c < 0xf0) cp = ((c & 15) << 12) | ((b[i++] & 63) << 6) | (b[i++] & 63);
        else cp = ((c & 7) << 18) | ((b[i++] & 63) << 12) | ((b[i++] & 63) << 6) | (b[i++] & 63);
        s += String.fromCodePoint(cp);
      }
      return s.charCodeAt(0) === 0xfeff ? s.slice(1) : s;
    }
  }
  globalThis.TextEncoder ??= TextEncoder;
  globalThis.TextDecoder ??= TextDecoder;

  const B64 = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
  globalThis.btoa ??= (s) => {
    s = String(s);
    let out = "";
    for (let i = 0; i < s.length; i += 3) {
      const [a, b, c] = [s.charCodeAt(i), s.charCodeAt(i + 1), s.charCodeAt(i + 2)];
      const n = (a << 16) | ((b || 0) << 8) | (c || 0);
      out += B64[n >> 18] + B64[(n >> 12) & 63] + (i + 1 < s.length ? B64[(n >> 6) & 63] : "=") + (i + 2 < s.length ? B64[n & 63] : "=");
    }
    return out;
  };
  globalThis.atob ??= (s) => {
    s = String(s).replace(/[\s=]/g, "");
    let out = "";
    for (let i = 0; i < s.length; i += 4) {
      const n = (B64.indexOf(s[i]) << 18) | (B64.indexOf(s[i + 1]) << 12) | ((B64.indexOf(s[i + 2]) & 63) << 6) | (B64.indexOf(s[i + 3]) & 63);
      out += String.fromCharCode(n >> 16);
      if (i + 2 < s.length) out += String.fromCharCode((n >> 8) & 255);
      if (i + 3 < s.length) out += String.fromCharCode(n & 255);
    }
    return out;
  };

  // ------------------------------------------------------------ fetch
  class Headers {
    constructor(init) {
      this.map = new Map();
      if (init instanceof Headers) init.forEach((v, k) => this.map.set(k, v));
      else if (Array.isArray(init)) for (const [k, v] of init) this.map.set(String(k).toLowerCase(), String(v));
      else if (init) for (const k of Object.keys(init)) this.map.set(k.toLowerCase(), String(init[k]));
    }
    get(k) {
      return this.map.get(String(k).toLowerCase()) ?? null;
    }
    has(k) {
      return this.map.has(String(k).toLowerCase());
    }
    set(k, v) {
      this.map.set(String(k).toLowerCase(), String(v));
    }
    append(k, v) {
      const key = String(k).toLowerCase();
      this.map.set(key, this.map.has(key) ? this.map.get(key) + ", " + v : String(v));
    }
    delete(k) {
      this.map.delete(String(k).toLowerCase());
    }
    forEach(f) {
      this.map.forEach((v, k) => f(v, k, this));
    }
    entries() {
      return this.map.entries();
    }
    keys() {
      return this.map.keys();
    }
    values() {
      return this.map.values();
    }
    [Symbol.iterator]() {
      return this.map.entries();
    }
  }
  class Response {
    constructor(body, init = {}) {
      this._body = body ?? new ArrayBuffer(0);
      if (typeof this._body === "string") this._body = new TextEncoder().encode(this._body).buffer;
      this.status = init.status ?? 200;
      this.statusText = init.statusText ?? "";
      this.headers = new Headers(init.headers);
      this.url = init.url ?? "";
      this.ok = this.status >= 200 && this.status < 300;
      this.bodyUsed = false;
      this.redirected = false;
      this.type = "basic";
    }
    arrayBuffer() {
      this.bodyUsed = true;
      return Promise.resolve(this._body.slice(0));
    }
    text() {
      this.bodyUsed = true;
      return Promise.resolve(new TextDecoder().decode(this._body));
    }
    json() {
      return this.text().then((t) => JSON.parse(t));
    }
    bytes() {
      return this.arrayBuffer().then((b) => new Uint8Array(b));
    }
    blob() {
      return Promise.reject(new Error("Response.blob() isn't supported in ngm; use arrayBuffer()"));
    }
    clone() {
      return new Response(this._body.slice(0), { status: this.status, statusText: this.statusText, headers: this.headers, url: this.url });
    }
  }
  globalThis.Headers ??= Headers;
  globalThis.Response ??= Response;
  globalThis.fetch = (input, init = {}) => {
    try {
      const url = typeof input === "string" ? input : (input?.url ?? String(input));
      const method = String(init.method ?? input?.method ?? "GET").toUpperCase();
      const headers = {};
      new Headers(init.headers ?? input?.headers).forEach((v, k) => (headers[k] = v));
      let body = init.body;
      if (body !== undefined && body !== null && typeof body !== "string") {
        body = body instanceof ArrayBuffer || ArrayBuffer.isView(body) ? new TextDecoder().decode(body) : String(body);
      }
      const r = globalThis.__ngm_fetch(url, method, JSON.stringify(headers), body ?? null);
      return Promise.resolve(new Response(r.body, { status: r.status, statusText: r.statusText, headers: JSON.parse(r.headers), url }));
    } catch (e) {
      return Promise.reject(new TypeError(`fetch ${input}: ${e?.message ?? e}`));
    }
  };

  // ------------------------------------------------------------ XMLHttpRequest
  // What older code and libraries load data with (lottie-web's footage,
  // axios), on the same requests as fetch(): the response comes on the
  // next turn, or at once when asked to wait for it.
  class XMLHttpRequest {
    constructor() {
      this.readyState = 0;
      this.status = 0;
      this.statusText = "";
      this.response = null;
      this.responseText = "";
      this.responseType = "";
      this.responseURL = "";
      this.timeout = 0;
      this.withCredentials = false;
      this.upload = { addEventListener() {}, removeEventListener() {} };
      this._sent = {};
      this._got = new Headers();
      this._on = [];
    }
    open(method, url, async = true) {
      this._method = String(method).toUpperCase();
      this._url = String(url);
      this._async = async !== false;
      this._sent = {};
      this._state(1);
    }
    setRequestHeader(k, v) {
      const key = String(k).toLowerCase();
      this._sent[key] = key in this._sent ? `${this._sent[key]}, ${v}` : String(v);
    }
    overrideMimeType() {}
    send(body = null) {
      if (this.readyState !== 1) throw new Error("XMLHttpRequest.send(): open() it first");
      const type = this.responseType;
      if (type !== "" && type !== "text" && type !== "json" && type !== "arraybuffer") {
        throw new Error(`ngm's XMLHttpRequest can't give a response as "${type}" yet; ask for "arraybuffer", "json" or "text"`);
      }
      if (body !== null && body !== undefined && typeof body !== "string") {
        body = body instanceof ArrayBuffer || ArrayBuffer.isView(body) ? new TextDecoder().decode(body) : String(body);
      }
      const run = () => {
        let r;
        try {
          r = globalThis.__ngm_fetch(this._url, this._method, JSON.stringify(this._sent), body ?? null);
        } catch (e) {
          this._failed = e;
          this._state(4);
          this._fire("error");
          this._fire("loadend");
          return;
        }
        this.status = r.status;
        this.statusText = r.statusText;
        this.responseURL = this._url;
        this._got = new Headers(JSON.parse(r.headers));
        const bytes = typeof r.body === "string" ? new TextEncoder().encode(r.body).buffer : (r.body ?? new ArrayBuffer(0));
        this._state(2);
        this._state(3);
        if (type === "arraybuffer") this.response = bytes;
        else {
          this.responseText = new TextDecoder().decode(bytes);
          if (type === "json") {
            try {
              this.response = JSON.parse(this.responseText);
            } catch {
              this.response = null;
            }
          } else this.response = this.responseText;
        }
        this._state(4);
        this._fire("load");
        this._fire("loadend");
      };
      if (this._async) setTimeout(run, 0);
      else run();
    }
    abort() {}
    getResponseHeader(k) {
      return this.readyState >= 2 ? this._got.get(k) : null;
    }
    getAllResponseHeaders() {
      let out = "";
      if (this.readyState >= 2) this._got.forEach((v, k) => (out += `${k}: ${v}\r\n`));
      return out;
    }
    addEventListener(type, f) {
      if (typeof f === "function" || typeof f?.handleEvent === "function") this._on.push([String(type), f]);
    }
    removeEventListener(type, f) {
      this._on = this._on.filter(([t, g]) => t !== String(type) || g !== f);
    }
    _state(n) {
      this.readyState = n;
      this._fire("readystatechange");
    }
    _fire(type) {
      const e = { type, target: this, currentTarget: this, loaded: 0, total: 0, lengthComputable: false, preventDefault() {}, stopPropagation() {} };
      this[`on${type}`]?.call(this, e);
      for (const [t, f] of this._on) if (t === type) (typeof f === "function" ? f : f.handleEvent).call(this, e);
    }
  }
  Object.assign(XMLHttpRequest, { UNSENT: 0, OPENED: 1, HEADERS_RECEIVED: 2, LOADING: 3, DONE: 4 });
  globalThis.XMLHttpRequest ??= XMLHttpRequest;
}

// ------------------------------------------------------------ console
{
  const show = (v, depth = 0, seen = new Set()) => {
    if (typeof v === "string") return depth ? JSON.stringify(v) : v;
    if (v === null || typeof v !== "object") {
      if (typeof v === "function") return `[Function ${v.name || "anonymous"}]`;
      if (typeof v === "symbol" || typeof v === "bigint") return v.toString() + (typeof v === "bigint" ? "n" : "");
      return String(v);
    }
    if (v instanceof Error) return v.stack ? `${v.name}: ${v.message}\n${v.stack}` : `${v.name}: ${v.message}`;
    if (seen.has(v)) return "[Circular]";
    if (depth > 3) return Array.isArray(v) ? "[Array]" : "[Object]";
    seen.add(v);
    let out;
    if (Array.isArray(v)) out = `[ ${v.map((x) => show(x, depth + 1, seen)).join(", ")} ]`;
    else if (v instanceof Map) out = `Map(${v.size}) { ${[...v].map(([k, x]) => `${show(k, depth + 1, seen)} => ${show(x, depth + 1, seen)}`).join(", ")} }`;
    else if (v instanceof Set) out = `Set(${v.size}) { ${[...v].map((x) => show(x, depth + 1, seen)).join(", ")} }`;
    else if (ArrayBuffer.isView(v)) out = `${v.constructor.name}(${v.length}) [ ${Array.from(v.slice(0, 32)).join(", ")}${v.length > 32 ? ", …" : ""} ]`;
    else if (v?.$$typeof) out = `<${typeof v.type === "string" ? v.type : (v.type?.displayName ?? v.type?.name ?? "Component")} />`;
    else {
      const keys = Object.keys(v);
      const name = v.constructor && v.constructor !== Object ? v.constructor.name + " " : "";
      out = keys.length ? `${name}{ ${keys.map((k) => `${/^[A-Za-z_$][\w$]*$/.test(k) ? k : JSON.stringify(k)}: ${show(v[k], depth + 1, seen)}`).join(", ")} }` : `${name}{}`;
    }
    seen.delete(v);
    return out;
  };
  const format = (args) => {
    let first = args[0];
    let rest = args.slice(1);
    if (typeof first === "string" && /%[sdifoOjc%]/.test(first)) {
      first = first.replace(/%([sdifoOjc%])/g, (m, c) => {
        if (c === "%") return "%";
        if (!rest.length) return m;
        const a = rest.shift();
        if (c === "c") return "";
        if (c === "d" || c === "i") return String(parseInt(a, 10));
        if (c === "f") return String(Number(a));
        if (c === "s") return typeof a === "string" ? a : show(a, 1);
        return show(a, 1);
      });
      args = [first, ...rest];
    }
    return args.map((a) => show(a)).join(" ");
  };
  const counts = new Map();
  const timers = new Map();
  let indent = "";
  const out = (level) => (...args) => globalThis.__ngm_log(level, indent + format(args).replace(/\n/g, "\n" + indent));
  const c = {
    log: out("log"),
    info: out("info"),
    debug: out("debug"),
    warn: out("warn"),
    error: out("error"),
    trace: out("trace"),
    dir: (v) => out("log")(show(v, 1)),
    table: (v) => out("log")(show(v, 1)),
    assert: (ok, ...args) => {
      if (!ok) out("error")("Assertion failed" + (args.length ? ": " + format(args) : ""));
    },
    count: (label = "default") => {
      counts.set(label, (counts.get(label) ?? 0) + 1);
      out("log")(`${label}: ${counts.get(label)}`);
    },
    countReset: (label = "default") => counts.delete(label),
    time: (label = "default") => timers.set(label, Date.now()),
    timeLog: (label = "default", ...args) => out("log")(`${label}: ${Date.now() - (timers.get(label) ?? Date.now())} ms`, ...args),
    timeEnd: (label = "default") => {
      out("log")(`${label}: ${Date.now() - (timers.get(label) ?? Date.now())} ms`);
      timers.delete(label);
    },
    group: (...args) => {
      if (args.length) out("log")(...args);
      indent += "  ";
    },
    groupEnd: () => {
      indent = indent.slice(2);
    },
  };
  c.groupCollapsed = c.group;
  globalThis.console = c;
}
