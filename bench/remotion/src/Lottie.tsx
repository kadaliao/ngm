import { useLayoutEffect, useRef } from "react";
import { staticFile, useCurrentFrame } from "remotion";
import lottie from "lottie-web/build/player/lottie_svg";

// lottie-web's SVG renderer, driven by the frame: what it builds of the
// DOM (namespaced attributes, mattes as masks, inverted ones through a
// filter that fills its region, pictures it waits to load, text). The
// animation is written here rather than kept as a file: a matte, an
// inverted and a luma matte, masks added and subtracted, gradients, a
// trimmed and dashed stroke, a repeater, a picture and a line of text.

const still = (k: unknown) => ({ a: 0, k });
const moving = (...keys: [number, number[]][]) => ({
  a: 1,
  k: keys.map(([t, s], i) => (i < keys.length - 1 ? { t, s, o: { x: [0.33], y: [0] }, i: { x: [0.67], y: [1] } } : { t, s })),
});
const place = (x: number, y: number, extra: Record<string, unknown> = {}) => ({
  o: still(100),
  r: still(0),
  p: still([x, y, 0]),
  a: still([0, 0, 0]),
  s: still([100, 100, 100]),
  ...extra,
});
const tr = { ty: "tr", p: still([0, 0]), a: still([0, 0]), s: still([100, 100]), r: still(0), o: still(100), sk: still(0), sa: still(0) };
const rgb = (hex: string) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255);
const fill = (hex: string, o = 100) => ({ ty: "fl", c: still([...rgb(hex), 1]), o: still(o), r: 1 });
const rect = (w: number, h: number, r = 0) => ({ ty: "rc", d: 1, s: still([w, h]), p: still([0, 0]), r: still(r) });
const ellipse = (s: unknown) => ({ ty: "el", d: 1, s, p: still([0, 0]) });
const group = (...it: unknown[]) => ({ ty: "gr", it: [...it, tr] });
const gradient = (type: 1 | 2, from: number[], to: number[], stops: [number, string][]) => ({
  ty: "gf",
  o: still(100),
  r: 1,
  t: type,
  s: still(from),
  e: still(to),
  g: { p: stops.length, k: still(stops.flatMap(([at, hex]) => [at, ...rgb(hex)])) },
});
// An ellipse as a closed bezier path, for masks.
const oval = (cx: number, cy: number, rx: number, ry: number) => {
  const k = 0.5523;
  return {
    c: true,
    v: [[cx, cy - ry], [cx + rx, cy], [cx, cy + ry], [cx - rx, cy]],
    i: [[-rx * k, 0], [0, -ry * k], [rx * k, 0], [0, ry * k]],
    o: [[rx * k, 0], [0, ry * k], [-rx * k, 0], [0, -ry * k]],
  };
};

let index = 0;
const layer = (ty: number, ks: unknown, extra: Record<string, unknown>) => ({ ddd: 0, ind: ++index, ty, sr: 1, ks, ao: 0, ip: 0, op: 90, st: 0, bm: 0, ...extra });
const shapes = (x: number, y: number, list: unknown[], extra: Record<string, unknown> = {}) => layer(4, place(x, y), { shapes: list, ...extra });

const data = (photo: string) => {
  index = 0;
  return {
    v: "5.7.4",
    fr: 30,
    ip: 0,
    op: 90,
    w: 1280,
    h: 720,
    nm: "Lottie",
    ddd: 0,
    assets: [{ id: "photo", w: 800, h: 500, u: "", p: photo, e: 1 }],
    fonts: { list: [{ fName: "Helvetica-Bold", fFamily: "Helvetica", fStyle: "Bold", ascent: 75 }] },
    layers: [
      // A line of text.
      layer(5, place(80, 680), {
        t: {
          d: { k: [{ s: { s: 44, f: "Helvetica-Bold", t: "mattes, masks and gradients", j: 0, tr: 0, lh: 52, ls: 0, fc: rgb("#f8fafc") }, t: 0 }] },
          p: {},
          m: { g: 1, a: still([0, 0]) },
          a: [],
        },
      }),
      // An alpha matte: a gradient seen through a growing ellipse.
      shapes(220, 220, [group(ellipse(moving([0, [80, 80]], [60, [300, 220]])), fill("#ffffff"))], { td: 1 }),
      shapes(220, 220, [group(rect(320, 240), gradient(1, [-160, 0], [160, 0], [[0, "#f97316"], [0.5, "#ec4899"], [1, "#6366f1"]]))], { tt: 1 }),
      // An inverted matte: a card with a star cut out of it.
      shapes(640, 220, [{ ty: "sr", sy: 1, d: 1, pt: still(5), p: still([0, 0]), r: moving([0, [0]], [90, [72]]), ir: still(40), is: still(0), or: still(95), os: still(0) }, fill("#ffffff")], { td: 1 }),
      shapes(640, 220, [group(rect(300, 240, 24), fill("#22c55e"))], { tt: 2 }),
      // A luma matte: a radial gradient from white to black.
      shapes(1060, 220, [group(ellipse(still([280, 280])), gradient(2, [0, 0], [140, 0], [[0, "#ffffff"], [1, "#000000"]]))], { td: 1 }),
      shapes(1060, 220, [group(rect(300, 240), fill("#38bdf8"))], { tt: 3 }),
      // Masks: an ellipse added, a smaller one taken away, half opaque.
      shapes(220, 500, [group(rect(320, 200), gradient(1, [0, -100], [0, 100], [[0, "#facc15"], [1, "#dc2626"]]))], {
        hasMask: true,
        masksProperties: [
          { inv: false, mode: "a", pt: still(oval(0, 0, 150, 95)), o: still(100), x: still(0), nm: "outer" },
          { inv: false, mode: "s", pt: still(oval(30, 0, 60, 40)), o: still(70), x: still(0), nm: "hole" },
        ],
      }),
      // A stroke drawn on (trim path), dashed, round-cornered.
      shapes(640, 500, [
        group(
          rect(300, 180, 0),
          { ty: "rd", r: still(30) },
          { ty: "st", c: still([...rgb("#a78bfa"), 1]), o: still(100), w: still(10), lc: 2, lj: 2, d: [{ n: "d", nm: "dash", v: still(36) }, { n: "g", nm: "gap", v: still(14) }] },
          { ty: "tm", s: still(0), e: moving([0, [0]], [75, [100]]), o: still(0), m: 1 },
        ),
      ]),
      // A repeater: copies turning and fading.
      shapes(1060, 500, [
        group(
          { ...group(rect(36, 120, 8), fill("#f472b6")), it: [rect(36, 120, 8), fill("#f472b6"), { ...tr, p: still([0, -60]) }] },
          { ty: "rp", c: still(10), o: still(0), m: 1, tr: { ty: "tr", p: still([0, 0]), a: still([0, 0]), s: still([100, 100]), r: moving([0, [20]], [90, [36]]), so: still(100), eo: still(15) } },
        ),
      ]),
      // A picture, a quarter of its size, under the others.
      layer(2, place(1080, 610, { s: still([25, 25, 100]), a: still([400, 250, 0]) }), { refId: "photo" }),
      // The background.
      layer(1, place(640, 360, { a: still([640, 360, 0]) }), { sc: "#101828", sw: 1280, sh: 720 }),
    ],
  };
};

export const Lottie = () => {
  const ref = useRef<HTMLDivElement>(null);
  const anim = useRef<ReturnType<typeof lottie.loadAnimation> | null>(null);
  const frame = useCurrentFrame();
  useLayoutEffect(() => {
    anim.current = lottie.loadAnimation({ container: ref.current!, renderer: "svg", loop: false, autoplay: false, animationData: data(staticFile("photo.jpg")) });
    return () => anim.current?.destroy();
  }, []);
  useLayoutEffect(() => {
    anim.current?.goToAndStop(frame, true);
  }, [frame]);
  return <div ref={ref} style={{ width: 1280, height: 720 }} />;
};
