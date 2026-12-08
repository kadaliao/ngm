// Types for the "ngm" module that compositions import. The renderer
// provides the module itself; this file is for editors and `tsc`.

declare module "ngm/draw" {
  /** `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`, `white`, `black` or `transparent`. */
  export type Color = string;
  export type Stop = Color | [offset: number, color: Color];
  export type Gradient =
    | { linear: [x0: number, y0: number, x1: number, y1: number]; stops: [number, Color][] }
    | { radial: [cx: number, cy: number, r: number]; stops: [number, Color][] };
  export type Paint = Color | Gradient;

  export interface Style {
    fill?: Paint;
    stroke?: Paint;
    strokeWidth?: number;
    /** 0 to 1. */
    opacity?: number;
  }

  export type Effect =
    | { k: "blur"; radius: number }
    | { k: "shadow"; x: number; y: number; blur: number; color: Color }
    | { k: "glow"; radius: number; color?: Color; strength: number };

  export interface RectNode extends Style { k: "rect"; x: number; y: number; width: number; height: number; radius?: number }
  export interface CircleNode extends Style { k: "circle"; cx: number; cy: number; r: number }
  export interface PathNode extends Style { k: "path"; d: string }
  export interface TextProps {
    x?: number;
    /** The top of the text box. */
    y?: number;
    size?: number;
    weight?: number;
    /** A CSS-style font family list. */
    font?: string;
    color?: Color;
    /** Which edge `x` names. */
    align?: "left" | "center" | "right";
    maxWidth?: number;
    letterSpacing?: number;
    opacity?: number;
  }
  export interface TextNode extends TextProps { k: "text"; text: string }
  export interface GroupProps {
    x?: number;
    y?: number;
    /** Degrees, clockwise, about (originX, originY). */
    rotate?: number;
    scale?: number;
    originX?: number;
    originY?: number;
    opacity?: number;
    /** Applied in order to the group's children as one picture. */
    effects?: Effect[];
  }
  export interface GroupNode extends GroupProps { k: "group"; children: Node[] }
  export type Node = RectNode | CircleNode | PathNode | TextNode | GroupNode;
  /** What `render` may return: nodes, nested arrays, and falsy values (skipped). */
  export type Child = Node | Child[] | null | undefined | false;

  export interface FrameInfo {
    frame: number;
    fps: number;
    width: number;
    height: number;
    frames: number;
    duration: number;
  }

  export interface Finish {
    contrast?: number;
    saturation?: number;
    /** 0 to 1: how much the corners darken. */
    vignette?: number;
    /** Grain amplitude; it changes 24 times a second. */
    grain?: number;
  }

  export interface Composition {
    width: number;
    height: number;
    fps: number;
    /** Seconds; or give durationInFrames. */
    duration?: number;
    durationInFrames?: number;
    background?: Color;
    /** A grade over the whole picture, applied as the frame is encoded. */
    finish?: Finish;
    /** The frame at `t` seconds. Must depend only on `t`: frames are drawn in parallel and out of order. */
    render: (t: number, info: FrameInfo) => Child;
  }

  export function composition(spec: Composition): Composition;

  export function rect(props: Omit<RectNode, "k">): RectNode;
  export function circle(props: Omit<CircleNode, "k">): CircleNode;
  export function path(d: string, props?: Style): PathNode;
  export function text(content: string | number, props?: TextProps): TextNode;
  export function group(props: GroupProps, children: Child[]): GroupNode;
  export function group(children: Child[]): GroupNode;

  /** A gaussian blur; `radius` is about two standard deviations, as with CSS shadows. */
  export function blur(radius: number): Effect;
  export function shadow(props?: { x?: number; y?: number; blur?: number; color?: Color }): Effect;
  /** A soft halo under the content, in `color` or the content's own colors. */
  export function glow(radius: number, options?: { color?: Color; strength?: number }): Effect;

  /** Stops spread evenly, or given as [offset, color]. */
  export function linear(x0: number, y0: number, x1: number, y1: number, stops: Stop[]): Gradient;
  export function radial(cx: number, cy: number, r: number, stops: Stop[]): Gradient;

  export type Easing = (u: number) => number;
  export const ease: { linear: Easing; in: Easing; out: Easing; inOut: Easing; outBack: Easing; outExpo: Easing };
  export function clamp(v: number, lo?: number, hi?: number): number;
  export function mix(a: number, b: number, u: number): number;
  /** 0 before `start`, 1 after `end` (seconds), eased between. */
  export function progress(t: number, start: number, end: number, easing?: Easing): number;
  /** Maps `t` from [t0, t1] onto [v0, v1], clamped, eased. */
  export function interpolate(t: number, from: [number, number], to: [number, number], easing?: Easing): number;
  /** A damped spring from 0 to 1, `t` seconds after it starts; 0 before. */
  export function spring(t: number, options?: { stiffness?: number; damping?: number; mass?: number }): number;
  /** A repeatable random number in [0, 1) for `seed`. */
  export function random(seed: number): number;
}
