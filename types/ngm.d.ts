// Types for the modules compositions import: "ngm" (React) and "ngm/draw".
// The renderer provides the modules themselves; this file is for editors
// and `tsc`. Put it in the project (or name it in tsconfig.json's "files"),
// with React's types (`npm i -D @types/react`). In a Remotion project the
// "remotion" package's own types serve the same names.

declare module "ngm" {
  import type { ComponentType, CSSProperties, FC, ReactNode, ImgHTMLAttributes, VideoHTMLAttributes, HTMLAttributes, SVGAttributes, Context } from "react";

  // ------------------------------------------------------------ time

  /** The frame being rendered, counted from the start of the enclosing <Sequence> (or the composition). */
  export function useCurrentFrame(): number;
  export interface VideoConfig {
    id: string;
    width: number;
    height: number;
    fps: number;
    durationInFrames: number;
    defaultProps: Record<string, unknown>;
    props: Record<string, unknown>;
  }
  /** The composition's size, rate and length, as given on the <Sequence> or <Track> around it. */
  export function useVideoConfig(): VideoConfig;
  /** Always 1: a frame is rendered at its own size. */
  export function useCurrentScale(): number;

  export type ExtrapolateType = "extend" | "identity" | "clamp" | "wrap";
  export type EasingFunction = (t: number) => number;
  export interface InterpolateOptions {
    easing?: EasingFunction | EasingFunction[];
    extrapolateLeft?: ExtrapolateType;
    extrapolateRight?: ExtrapolateType;
    /** "perceptual-scale" blends the squares, so a scale's area changes evenly. */
    output?: "linear" | "perceptual-scale";
    /** Holds the input for n at a time. */
    posterize?: number;
  }
  /**
   * Maps `input` through `inputRange` (increasing) onto `outputRange`, piece
   * by piece: numbers, tuples of numbers, or CSS `scale`, `translate`,
   * `rotate` and `transform-origin` values. Past the ends it extends the
   * nearest piece unless told otherwise.
   */
  export function interpolate(input: number, inputRange: readonly number[], outputRange: readonly number[], options?: InterpolateOptions): number;
  export function interpolate<T extends readonly number[]>(input: number, inputRange: readonly number[], outputRange: readonly T[], options?: InterpolateOptions): T;
  export function interpolate(input: number, inputRange: readonly number[], outputRange: readonly string[], options?: InterpolateOptions): string;
  /** Colors blended between points, as an `rgba()` string. */
  export function interpolateColors(input: number, inputRange: readonly number[], outputRange: readonly string[]): string;

  export interface SpringConfig {
    damping?: number;
    mass?: number;
    stiffness?: number;
    overshootClamping?: boolean;
  }
  /** A spring from `from` to `to`; with `durationInFrames`, stretched to take that long. */
  export function spring(options: {
    frame: number;
    fps: number;
    config?: SpringConfig;
    from?: number;
    to?: number;
    durationInFrames?: number;
    durationRestThreshold?: number;
    delay?: number;
    reverse?: boolean;
  }): number;
  /** How many frames a spring takes to settle within `threshold`. */
  export function measureSpring(options: { fps: number; config?: SpringConfig; threshold?: number }): number;

  export const Easing: {
    linear: EasingFunction;
    ease: EasingFunction;
    quad: EasingFunction;
    cubic: EasingFunction;
    poly(n: number): EasingFunction;
    sin: EasingFunction;
    circle: EasingFunction;
    exp: EasingFunction;
    elastic(bounciness?: number): EasingFunction;
    back(s?: number): EasingFunction;
    bounce: EasingFunction;
    bezier(x1: number, y1: number, x2: number, y2: number): EasingFunction;
    /** spring() at 30 fps made to take the whole piece. */
    spring(config?: SpringConfig): EasingFunction;
    step0: EasingFunction;
    step1: EasingFunction;
    in(easing: EasingFunction): EasingFunction;
    out(easing: EasingFunction): EasingFunction;
    inOut(easing: EasingFunction): EasingFunction;
  };

  /** A repeatable number in [0, 1) for `seed`; `null` is an error. */
  export function random(seed: number | string | null): number;

  // ------------------------------------------------------------ layout and timing

  /** When children are shown, and which of their frames: what <Sequence> and many others take. */
  export interface TimingProps {
    from?: number;
    durationInFrames?: number;
    trimBefore?: number;
    playbackRate?: number;
    loop?: boolean;
    /** Holds the frame here; the children's follows from it. */
    freeze?: number | null;
    hidden?: boolean;
    /** Taken and ignored: nothing is mounted early. */
    premountFor?: number;
    postmountFor?: number;
    name?: string;
    showInTimeline?: boolean;
  }
  /** Shares of the box (0 to 1) cut off from each edge, as a `clip-path: inset()`. */
  export interface CropProps {
    cropLeft?: number;
    cropRight?: number;
    cropTop?: number;
    cropBottom?: number;
  }
  type Box = Omit<HTMLAttributes<HTMLDivElement>, "hidden">;

  /** A box covering its parent, its children in a column. */
  export const AbsoluteFill: FC<Box & TimingProps & CropProps & { children?: ReactNode }>;
  /**
   * Children from frame `from` for `durationInFrames` frames, seeing their own
   * frames from 0. Over the whole parent, in a flex row, unless `layout` is "none".
   */
  export const Sequence: FC<Box & TimingProps & CropProps & { layout?: "absolute-fill" | "none"; width?: number; height?: number; children?: ReactNode }>;
  /** Children with timing and no element of their own. */
  export const Track: FC<TimingProps & { width?: number; height?: number; children?: ReactNode }>;
  /** Children shown one after another. */
  export const Series: FC<{ children?: ReactNode }> & {
    Sequence: FC<Box & Omit<TimingProps, "from"> & CropProps & { durationInFrames: number; offset?: number; layout?: "absolute-fill" | "none"; children?: ReactNode }>;
  };
  /** Children repeated every `durationInFrames`, `times` times. */
  export const Loop: FC<{ durationInFrames: number; times?: number; layout?: "absolute-fill" | "none"; style?: CSSProperties; children?: ReactNode }>;
  /** Children held at `frame`. */
  export const Freeze: FC<{ frame: number; active?: boolean | ((frame: number) => boolean); children?: ReactNode }>;

  type Interactive<P> = FC<P & TimingProps & CropProps>;
  /** HTML and SVG elements that take the timing and crop props, and `create()` for components. */
  export const Interactive: {
    create<P extends object>(options: { Component: ComponentType<P>; componentName?: string; layout?: "none" | "absolute-fill"; schema?: Record<string, unknown> }): Interactive<P & { width?: number; height?: number }>;
    [element: string]: unknown;
  } & {
    [K in "A" | "Article" | "Aside" | "Button" | "Code" | "Div" | "Em" | "Footer" | "H1" | "H2" | "H3" | "H4" | "H5" | "H6" | "Header" | "Label" | "Li" | "Main" | "Nav" | "Ol" | "P" | "Pre" | "Section" | "Small" | "Span" | "Strong" | "Ul"]: Interactive<Omit<HTMLAttributes<HTMLElement>, "hidden">>;
  } & {
    [K in "Circle" | "Ellipse" | "G" | "Line" | "Path" | "Rect" | "Svg" | "Text"]: Interactive<SVGAttributes<SVGElement>>;
  };

  // ------------------------------------------------------------ files and media

  /** A file in the project's public/ folder. */
  export function staticFile(path: string): string;
  export const Img: FC<Omit<ImgHTMLAttributes<HTMLImageElement>, "src" | "hidden"> & TimingProps & CropProps & { src: string }>;

  export interface MediaProps {
    src: string;
    /** A number, or one a frame (counted from where the media starts). */
    volume?: number | ((frame: number) => number);
    playbackRate?: number;
    muted?: boolean;
    loop?: boolean;
    loopVolumeCurveBehavior?: "repeat" | "extend";
    /** Frames cut from the file's start and end. */
    trimBefore?: number;
    trimAfter?: number;
  }
  /** Sound from a file, mixed into the soundtrack. */
  export const Audio: FC<MediaProps>;
  export const Html5Audio: FC<MediaProps>;
  type VideoProps = MediaProps & Omit<VideoHTMLAttributes<HTMLVideoElement>, "src" | "loop" | "muted" | "playbackRate" | "onError"> & {
    /** The frame shown, as a picture a canvas's drawImage() takes. */
    onVideoFrame?: (frame: CanvasImageSource) => void;
  };
  /** A video's frames, drawn like an <img>, and its sound. */
  export const Video: FC<VideoProps>;
  export const Html5Video: FC<VideoProps>;
  /** As <Video>, its frames made RGB as ffmpeg's swscale makes them. */
  export const OffthreadVideo: FC<VideoProps>;
  /** What a media file holds. */
  export function getMediaInfo(src: string): { duration: number; width?: number; height?: number; fps?: number };

  // ------------------------------------------------------------ compositions

  export interface CalculateMetadataResult<P> {
    durationInFrames?: number;
    width?: number;
    height?: number;
    fps?: number;
    props?: P;
  }
  export type CalculateMetadataFunction<P> = (options: {
    defaultProps: P;
    props: P;
    abortSignal: AbortSignal;
    compositionId: string;
    isRendering: boolean;
  }) => CalculateMetadataResult<P> | Promise<CalculateMetadataResult<P>>;

  export interface CompositionProps<P extends Record<string, unknown>> {
    id: string;
    component?: ComponentType<P>;
    lazyComponent?: () => Promise<{ default: ComponentType<P> }>;
    width?: number;
    height?: number;
    fps?: number;
    durationInFrames?: number;
    defaultProps?: P;
    calculateMetadata?: CalculateMetadataFunction<P>;
    schema?: unknown;
  }
  /** Declares a video; rendered by registerRoot()'s component. */
  export function Composition<P extends Record<string, unknown>>(props: CompositionProps<P>): null;
  /** A one-frame composition. */
  export function Still<P extends Record<string, unknown>>(props: Omit<CompositionProps<P>, "fps" | "durationInFrames">): null;
  export const Folder: FC<{ name?: string; children?: ReactNode }>;
  /** The component that renders the project's <Composition>s. */
  export function registerRoot(root: ComponentType): void;
  /**
   * A video in a single file: `export default composition({...})`, with a
   * React `component` (or `render` from "ngm/draw"), width, height, fps and
   * durationInFrames (or duration in seconds).
   */
  export function composition<P extends Record<string, unknown>>(spec: {
    id?: string;
    component: ComponentType<P>;
    width: number;
    height: number;
    fps: number;
    durationInFrames?: number;
    duration?: number;
    defaultProps?: P;
  }): unknown;

  /** The props given on the command line (`--props`). */
  export function getInputProps<P = Record<string, unknown>>(): P;

  // ------------------------------------------------------------ waiting

  /** Holds the frame until continueRender() is called with the handle. */
  export function delayRender(label?: string): number;
  export function continueRender(handle: number): void;
  /** Stops the render with this error. */
  export function cancelRender(error: unknown): never;
  export function useDelayRender(): { delayRender: typeof delayRender; continueRender: typeof continueRender; cancelRender: typeof cancelRender };
  /** Files are read when a frame needs them: the URL stands for itself. */
  export function prefetch(src: string): { free(): void; waitUntilDone(): Promise<string> };

  export interface Environment {
    isStudio: false;
    isRendering: true;
    isPlayer: false;
    isReadOnlyStudio: false;
    isClientSideRendering: false;
  }
  export function getRemotionEnvironment(): Environment;
  export function useRemotionEnvironment(): Environment;
}

declare module "ngm/draw" {
  /** `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`, `white`, `black` or `transparent`. */
  export type Color = string;
  export type Stop = Color | [offset: number, color: Color];
  /** Stops go from 0 to 1; with `repeat`, they start over past the end. */
  export type Gradient =
    | { linear: [x0: number, y0: number, x1: number, y1: number]; stops: [number, Color][]; repeat?: boolean }
    | { radial: [cx: number, cy: number, r: number]; inner?: number; stops: [number, Color][]; repeat?: boolean }
    /** Angles in radians, clockwise from three o'clock. */
    | { sweep: [cx: number, cy: number, start: number, end: number]; stops: [number, Color][]; repeat?: boolean };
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
    /** How the group goes onto what is under it, as CSS's `mix-blend-mode` names it. */
    blend?: "multiply" | "screen" | "overlay" | "darken" | "lighten" | "color-dodge" | "color-burn" | "hard-light"
      | "soft-light" | "difference" | "exclusion" | "hue" | "saturation" | "color" | "luminosity" | "plus-lighter";
    /** Blending inside the group sees only what is inside it. */
    isolate?: boolean;
    /** The children show only where these nodes cover: by their alpha, or with `luminance`, by how light they are. */
    mask?: Node[];
    luminance?: boolean;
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
