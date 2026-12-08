// The authoring library a composition imports as "ngm". Everything here
// builds plain objects; the renderer reads them as JSON once per frame.
// A frame must depend only on its time: no state carried between frames,
// since frames are drawn in parallel and out of order.

const flat = (items, out = []) => {
  for (const item of items) {
    if (Array.isArray(item)) flat(item, out);
    else if (item !== null && item !== undefined && item !== false) out.push(item);
  }
  return out;
};

/** Declares the video this module renders. */
export function composition(spec) {
  for (const key of ["width", "height", "fps", "render"]) {
    if (spec[key] === undefined) throw new Error(`composition: ${key} is required`);
  }
  if (spec.duration === undefined && spec.durationInFrames === undefined) {
    throw new Error("composition: give duration (seconds) or durationInFrames");
  }
  globalThis.__ngm = spec;
  return spec;
}

globalThis.__ngm_meta = () => {
  const c = globalThis.__ngm;
  if (!c) throw new Error("the module never called composition()");
  const frames = c.durationInFrames ?? Math.round(c.duration * c.fps);
  return JSON.stringify({
    width: c.width,
    height: c.height,
    fps: c.fps,
    frames,
    background: c.background ?? "#000000",
    finish: c.finish ?? {},
  });
};

globalThis.__ngm_frame = (i) => {
  const c = globalThis.__ngm;
  const frames = c.durationInFrames ?? Math.round(c.duration * c.fps);
  const info = { frame: i, fps: c.fps, width: c.width, height: c.height, frames, duration: frames / c.fps };
  return JSON.stringify(flat([c.render(i / c.fps, info)]));
};

// ---------------------------------------------------------------- nodes

export const rect = (props) => ({ k: "rect", ...props });
export const circle = (props) => ({ k: "circle", ...props });
export const path = (d, props = {}) => ({ k: "path", d, ...props });
export const text = (content, props = {}) => ({ k: "text", text: String(content), ...props });

/** group(props, children) or group(children). */
export function group(props, children) {
  if (Array.isArray(props)) [props, children] = [{}, props];
  return { k: "group", ...props, children: flat(children ?? []) };
}

// ---------------------------------------------------------------- effects

/** A gaussian blur; `radius` is about two standard deviations. */
export const blur = (radius) => ({ k: "blur", radius });
export const shadow = ({ x = 0, y = 0, blur = 24, color = "#00000080" } = {}) => ({ k: "shadow", x, y, blur, color });
/** A soft halo under the content, in `color` or the content's own colors. */
export const glow = (radius, { color, strength = 1 } = {}) => ({ k: "glow", radius, color, strength });

// ---------------------------------------------------------------- paints

const stopsOf = (stops) =>
  stops.map((s, i) => (Array.isArray(s) ? s : [stops.length === 1 ? 0 : i / (stops.length - 1), s]));
export const linear = (x0, y0, x1, y1, stops) => ({ linear: [x0, y0, x1, y1], stops: stopsOf(stops) });
export const radial = (cx, cy, r, stops) => ({ radial: [cx, cy, r], stops: stopsOf(stops) });

// ---------------------------------------------------------------- time

export const clamp = (v, lo = 0, hi = 1) => Math.min(hi, Math.max(lo, v));
export const mix = (a, b, u) => a + (b - a) * u;

export const ease = {
  linear: (u) => u,
  in: (u) => u * u * u,
  out: (u) => 1 - (1 - u) ** 3,
  inOut: (u) => (u < 0.5 ? 4 * u * u * u : 1 - (-2 * u + 2) ** 3 / 2),
  outBack: (u) => 1 + 2.70158 * (u - 1) ** 3 + 1.70158 * (u - 1) ** 2,
  outExpo: (u) => (u >= 1 ? 1 : 1 - 2 ** (-10 * u)),
};

/** 0 before `start`, 1 after `end` (seconds), eased between. */
export const progress = (t, start, end, easing = ease.linear) => easing(clamp((t - start) / (end - start)));

/** Maps `t` from [t0, t1] onto [v0, v1], clamped, eased. */
export const interpolate = (t, [t0, t1], [v0, v1], easing = ease.linear) => mix(v0, v1, progress(t, t0, t1, easing));

/** A damped spring from 0 to 1, `t` seconds after it starts; 0 before. */
export function spring(t, { stiffness = 170, damping = 26, mass = 1 } = {}) {
  if (t <= 0) return 0;
  const w0 = Math.sqrt(stiffness / mass);
  const zeta = damping / (2 * Math.sqrt(stiffness * mass));
  if (zeta < 1) {
    const wd = w0 * Math.sqrt(1 - zeta * zeta);
    return 1 - Math.exp(-zeta * w0 * t) * (Math.cos(wd * t) + ((zeta * w0) / wd) * Math.sin(wd * t));
  }
  return 1 - Math.exp(-w0 * t) * (1 + w0 * t);
}

/** A repeatable random number in [0, 1) for `seed`. */
export function random(seed) {
  let a = (seed * 2654435761) >>> 0;
  a = (a + 0x6d2b79f5) >>> 0;
  let x = Math.imul(a ^ (a >>> 15), 1 | a);
  x = (x + Math.imul(x ^ (x >>> 7), 61 | x)) ^ x;
  return ((x ^ (x >>> 14)) >>> 0) / 4294967296;
}
