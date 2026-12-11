//! One frame from its display list to an RGBA texture.
//!
//! A frame costs at most three passes over the GPU, however many effects it
//! has:
//!
//! 1. Vello draws the content of every group with effects into one source
//!    atlas, each group in its own cell. Vello has a fixed cost per render,
//!    about half a millisecond, so the layers share a single one.
//! 2. The effects run on their cells (`effects`), and leave the results in
//!    a result atlas.
//! 3. Vello draws the frame, placing each layer's result as an image.
//!
//! The output conversion (`output`) then turns the frame into what the
//! encoder takes, grading it on the way.

pub mod effects;
pub mod fold;
pub mod made;
pub mod output;

use std::collections::HashMap;
use std::sync::Arc;

use vello::kurbo::{Affine, BezPath, Cap, Circle, Join, Point, Rect, RoundedRect, RoundedRectRadii, Shape, Stroke};
use vello::peniko::{Blob, BlendMode, Brush, Color, ColorStop, Compose, Extend, Fill, Gradient, ImageAlphaType, ImageBrush, ImageData, ImageFormat, ImageQuality, InterpolationAlphaSpace, Mix};
use vello::{AaConfig, AaSupport, RenderParams, Renderer, RendererOptions, Scene, wgpu};

use crate::display::{self, Clip, Effect, Group, Meta, Morph, Node, Paint, Style};
use crate::gpu::Gpu;
use crate::text::Text;
use effects::{Effects, Tex};

const BEHIND: &str = "ngm can't draw a box that passes behind the viewer in perspective yet";

/// Atlas sizes, smallest first. Vello copies the whole result atlas into
/// its own each frame it changes, so a frame uses the smallest that fits;
/// each size is allocated the first time a frame needs it.
const TIERS: [u32; 3] = [1024, 2048, 4096];
/// Pixels between cells, so bilinear reads never cross into a neighbor.
const GAP: u32 = 2;

/// The atlases of one size: Vello draws the layers' content into `source`,
/// the effects write `result`, and Vello draws `result` as `image`.
struct Tier {
    _source: wgpu::Texture,
    source_view: wgpu::TextureView,
    image: ImageData,
}

/// A group with effects, or one seen in perspective, as the first walk
/// found it.
struct Layer {
    /// The pixels it covers in the frame, effects' reach included; None
    /// when nothing of it can be seen.
    area: Option<Rect>,
    /// How much smaller than the frame it is drawn (`effects::prescale`).
    scale: u32,
    cell: (u32, u32),
    /// How many such groups it is inside.
    depth: usize,
    /// For a group in perspective, how it is drawn flat and projected.
    warp: Option<Warp>,
    /// Its effects in the frame's pixels (`in_frame`).
    effects: Vec<Effect>,
    /// They work on linear values (`Group::linear`).
    linear: bool,
    /// Its content reaches out of its area (some of it is out of sight),
    /// so it is clipped to its cell: the cells beside it are other groups'.
    spills: bool,
    /// Its content mirrored past this rectangle of its cell, in texels
    /// from the cell's corner, [x0, y0, x1, y1] (`Group::mirror`).
    mirror: Option<[f32; 4]>,
}

/// A group in perspective is drawn flat into its cell, `size` big, then
/// each pixel of its area in the frame is read from the cell where
/// `matrix` takes it.
struct Warp {
    size: (u32, u32),
    /// A canvas's bitmap: read as a picture is (`Effects::warp`).
    canvas: bool,
    /// Its pixels read unblended (`image-rendering: pixelated`).
    nearest: bool,
    /// A canvas's bitmap read wrapped around (a pattern, `Group::tiles`).
    tiled: bool,
    /// From the group's own units to its cell's pixels (from the cell's corner).
    flat: Affine,
    /// From a pixel of the area (from its corner) to the cell (from its
    /// corner), a 3×3 matrix by rows.
    matrix: [f64; 9],
}

impl Layer {
    /// Its size in the atlases: the flat drawing and the area both fit.
    fn size(&self) -> Option<(u32, u32)> {
        let s = self.scale as f64;
        let (w, h) = self.area.map(|a| ((a.width() / s).ceil() as u32, (a.height() / s).ceil() as u32))?;
        Some(self.warp.as_ref().map_or((w, h), |p| (w.max(p.size.0), h.max(p.size.1))))
    }

    /// The map a displacement reads (its picture and where it is in the
    /// group), drawn in the cell beside the content's.
    fn map(&self) -> Option<(&str, Rect)> {
        self.effects.iter().find_map(display::displacement).map(|d| (d.map.as_str(), Rect::new(d.at[0], d.at[1], d.at[0] + d.at[2], d.at[1] + d.at[3])))
    }

    /// The room it takes in the atlas: its size, twice as wide with a map.
    fn cell_size(&self) -> Option<(u32, u32)> {
        let (w, h) = self.size()?;
        Some(if self.map().is_some() { (2 * w + GAP, h) } else { (w, h) })
    }
}

/// 3×3 matrices by rows, for projections.
type M3 = [f64; 9];

const IDENTITY3: M3 = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];

fn m3(a: Affine) -> M3 {
    let [a, b, c, d, e, f] = a.as_coeffs();
    [a, c, e, b, d, f, 0.0, 0.0, 1.0]
}

fn mul3(a: &M3, b: &M3) -> M3 {
    let mut out = [0.0; 9];
    for r in 0..3 {
        for c in 0..3 {
            out[r * 3 + c] = (0..3).map(|k| a[r * 3 + k] * b[k * 3 + c]).sum();
        }
    }
    out
}

fn inverse3(m: &M3) -> Option<M3> {
    let [a, b, c, d, e, f, g, h, i] = *m;
    let det = a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g);
    if det.abs() < 1e-12 {
        return None;
    }
    let adj = [e * i - f * h, c * h - b * i, b * f - c * e, f * g - d * i, a * i - c * g, c * d - a * f, d * h - e * g, b * g - a * h, a * e - b * d];
    Some(adj.map(|v| v / det))
}

/// Where `m` takes a point, and its W (positive in front of the viewer).
fn apply3(m: &M3, p: Point) -> (Point, f64) {
    let w = m[6] * p.x + m[7] * p.y + m[8];
    (Point::new((m[0] * p.x + m[1] * p.y + m[2]) / w, (m[3] * p.x + m[4] * p.y + m[5]) / w), w)
}

/// The box `m` takes `r` to; None if part of it is behind the viewer.
fn projected(m: &M3, r: Rect) -> Option<Rect> {
    let mut out: Option<Rect> = None;
    for p in [Point::new(r.x0, r.y0), Point::new(r.x1, r.y0), Point::new(r.x0, r.y1), Point::new(r.x1, r.y1)] {
        let (q, w) = apply3(m, p);
        if w <= 1e-6 {
            return None;
        }
        out = Some(out.map_or(Rect::from_points(q, q), |o| o.union_pt(q)));
    }
    out
}

/// How many pixels of the frame a unit of `r` covers at most under `m`
/// (the largest stretch of the projection at its corners).
fn stretch(m: &M3, r: Rect) -> f64 {
    let mut most: f64 = 0.0;
    for p in [Point::new(r.x0, r.y0), Point::new(r.x1, r.y0), Point::new(r.x0, r.y1), Point::new(r.x1, r.y1)] {
        let (q, w) = apply3(m, p);
        // The Jacobian of (X / W, Y / W).
        let j = [(m[0] - q.x * m[6]) / w, (m[1] - q.x * m[7]) / w, (m[3] - q.y * m[6]) / w, (m[4] - q.y * m[7]) / w];
        let (a, b, c, d) = (j[0], j[1], j[2], j[3]);
        let s = a * a + b * b + c * c + d * d;
        let t = ((a * a + b * b - c * c - d * d).powi(2) + 4.0 * (a * c + b * d).powi(2)).sqrt();
        most = most.max(((s + t) / 2.0).sqrt());
    }
    most
}

/// The picture half as wide and high (rounded down, at least 1), each
/// pixel the average of the 2×2 it covers (clamped at the edges), on
/// premultiplied values, rounded down.
fn halved(image: &ImageData) -> ImageData {
    let (w, h) = (image.width as usize, image.height as usize);
    let (w2, h2) = ((w / 2).max(1), (h / 2).max(1));
    let src = image.data.data();
    let straight = image.alpha_type == ImageAlphaType::Alpha;
    let at = |x: usize, y: usize| -> [u32; 4] {
        let i = (y.min(h - 1) * w + x.min(w - 1)) * 4;
        let p = [src[i] as u32, src[i + 1] as u32, src[i + 2] as u32, src[i + 3] as u32];
        if straight { [p[0] * p[3] / 255, p[1] * p[3] / 255, p[2] * p[3] / 255, p[3]] } else { p }
    };
    let mut out = vec![0u8; w2 * h2 * 4];
    for y in 0..h2 {
        for x in 0..w2 {
            let (a, b, c, d) = (at(2 * x, 2 * y), at(2 * x + 1, 2 * y), at(2 * x, 2 * y + 1), at(2 * x + 1, 2 * y + 1));
            let o = (y * w2 + x) * 4;
            for k in 0..4 {
                out[o + k] = ((a[k] + b[k] + c[k] + d[k]) / 4) as u8;
            }
        }
    }
    ImageData { data: Blob::new(Arc::new(out)), format: ImageFormat::Rgba8, alpha_type: ImageAlphaType::AlphaPremultiplied, width: w2 as u32, height: h2 as u32 }
}

/// `image` scaled to its size halved `level` times (each side rounded up,
/// as cc's MipMapUtil has it), as Skia's `scalePixels` scales it: each
/// pixel read at its center, bilinearly from premultiplied values and
/// rounded to the nearest; or, `nearest`, the pixel under its center (one
/// whose center is on a pixel's edge takes the pixel before: 1px stripes
/// halved are their even columns, measured).
fn scaled(image: &ImageData, level: u32, nearest: bool) -> ImageData {
    let (w, h) = (image.width as usize, image.height as usize);
    let at_level = |size: usize| ((size + (1 << level) - 1) >> level).max(1);
    let (w2, h2) = (at_level(w), at_level(h));
    let (kx, ky) = (w as f64 / w2 as f64, h as f64 / h2 as f64);
    let src = image.data.data();
    let straight = image.alpha_type == ImageAlphaType::Alpha;
    let at = |x: usize, y: usize| -> [f64; 4] {
        let i = (y.min(h - 1) * w + x.min(w - 1)) * 4;
        let p = [src[i] as f64, src[i + 1] as f64, src[i + 2] as f64, src[i + 3] as f64];
        if straight { [p[0] * p[3] / 255.0, p[1] * p[3] / 255.0, p[2] * p[3] / 255.0, p[3]] } else { p }
    };
    let mut out = vec![0u8; w2 * h2 * 4];
    for y in 0..h2 {
        for x in 0..w2 {
            let (u, v) = ((x as f64 + 0.5) * kx, (y as f64 + 0.5) * ky);
            let p = if nearest {
                at((u.ceil() as usize).saturating_sub(1), (v.ceil() as usize).saturating_sub(1))
            } else {
                let (u, v) = ((u - 0.5).max(0.0), (v - 0.5).max(0.0));
                let (x0, y0) = (u.floor() as usize, v.floor() as usize);
                let (fx, fy) = (u - u.floor(), v - v.floor());
                let (a, b, c, d) = (at(x0, y0), at(x0 + 1, y0), at(x0, y0 + 1), at(x0 + 1, y0 + 1));
                std::array::from_fn(|k| (a[k] * (1.0 - fx) + b[k] * fx) * (1.0 - fy) + (c[k] * (1.0 - fx) + d[k] * fx) * fy)
            };
            let o = (y * w2 + x) * 4;
            for k in 0..4 {
                out[o + k] = p[k].round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    ImageData { data: Blob::new(Arc::new(out)), format: ImageFormat::Rgba8, alpha_type: ImageAlphaType::AlphaPremultiplied, width: w2 as u32, height: h2 as u32 }
}

/// Where `t` puts group `g` in the frame; a canvas that isn't turned,
/// skewed or seen in perspective is put on whole pixels, as Chromium puts
/// a picture's box (each edge rounded).
fn snapped(g: &Group, t: Affine) -> Affine {
    let (Some([w, h]), None, None) = (g.bitmap, g.project, g.tiles) else { return t };
    let [a, b, c, d, e, f] = t.as_coeffs();
    if b.abs() > 1e-9 || c.abs() > 1e-9 || a <= 0.0 || d <= 0.0 || w <= 0.0 || h <= 0.0 {
        return t;
    }
    let (x0, y0, x1, y1) = (e.round(), f.round(), (e + a * w).round(), (f + d * h).round());
    Affine::new([(x1 - x0) / w, 0.0, 0.0, (y1 - y0) / h, x0, y0])
}

/// The area a canvas's pattern covers, in its own units (`Group::tiles`).
fn tiled(g: &Group) -> Option<Rect> {
    g.tiles.map(|[x, y, w, h]| Rect::new(x, y, x + w, y + h))
}

/// The largest side of a group in perspective drawn flat.
const MAX_FLAT: f64 = 2048.0;

pub struct Painter {
    pub gpu: Gpu,
    vello: Renderer,
    pub text: Text,
    effects: Effects,
    width: u32,
    height: u32,
    background: Color,
    pub frame: wgpu::Texture,
    pub frame_view: wgpu::TextureView,
    tiers: Vec<Option<Tier>>,
    /// The frame's scene, then the layers' by depth (see `emit`).
    scenes: Vec<Scene>,
    /// Pictures by file and how many times halved (`image_level`).
    images: HashMap<(String, u32), ImageBrush>,
    /// Pictures made for filters (`noise::Picture`) on the GPU, kept a
    /// while: by what they are of, where, and through which transform.
    made: Vec<(String, ImageBrush)>,
    maker: made::Maker,
    /// Videos being drawn, by file: readers (one for each place the file
    /// plays at once), each with its last frame as a brush.
    videos: HashMap<String, Vec<(crate::media::VideoReader, Option<(usize, ImageBrush)>)>>,
    /// Clips held back while `emit` draws inside them: something under
    /// them blends with what is outside, which a clip layer would hide
    /// from it (Vello's layers all draw on their own). Each is a shape,
    /// its fill rule and where it is.
    held: Vec<(BezPath, Fill, Affine)>,
    /// `Meta::exact`.
    exact: bool,
}

fn texture(gpu: &Gpu, label: &str, w: u32, h: u32, usage: wgpu::TextureUsages) -> wgpu::Texture {
    gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage,
        view_formats: &[],
    })
}

fn brush(paint: &Paint, opacity: f64) -> Result<Brush, String> {
    let stops = |stops: &[(f64, String)]| -> Result<Vec<ColorStop>, String> {
        // The most a ramp holds (`vello_encoding`'s `MAX_STOPS`), less the
        // two ends added below.
        if stops.len() > 168 {
            return Err(format!("ngm can't draw a gradient of more than 168 color stops yet (this one has {})", stops.len()));
        }
        // Chromium keeps a gradient's colors in 8 bits, alpha too
        // (rgba(255, 255, 255, 0.39) is 99/255 opaque, measured); an
        // opacity multiplied in afterwards isn't rounded.
        let eight = |c: Color| {
            let [r, g, b, a] = c.to_rgba8().to_u8_array();
            Color::from_rgba8(r, g, b, a)
        };
        let mut out = stops.iter().map(|(offset, c)| Ok(ColorStop::from((*offset as f32, eight(display::color(c)?))))).collect::<Result<Vec<_>, String>>()?;
        // Vello's ramp starts its first stop at 0 and ends its last at 1
        // wherever they are; a gradient's ends stay their color.
        if let (Some(first), Some(last)) = (out.first().copied(), out.last().copied()) {
            if first.offset > 0.0 {
                out.insert(0, ColorStop { offset: 0.0, ..first });
            }
            if last.offset < 1.0 {
                out.push(ColorStop { offset: 1.0, ..last });
            }
        }
        Ok(out)
    };
    let extend = |repeat: bool| if repeat { Extend::Repeat } else { Extend::Pad };
    let mixed = |g: Gradient, straight: bool| if straight { g.with_interpolation_alpha_space(InterpolationAlphaSpace::Unpremultiplied) } else { g };
    let brush: Brush = match paint {
        Paint::Color(c) => display::color(c)?.into(),
        Paint::Linear { linear: [x0, y0, x1, y1], stops: s, repeat, straight } => {
            mixed(Gradient::new_linear((*x0, *y0), (*x1, *y1)).with_stops(stops(s)?.as_slice()).with_extend(extend(*repeat)), *straight).into()
        }
        Paint::Radial { radial: [cx, cy, r], stops: s, inner, repeat, straight } => {
            let g = if *inner > 0.0 { Gradient::new_two_point_radial((*cx, *cy), *inner as f32, (*cx, *cy), *r as f32) } else { Gradient::new_radial((*cx, *cy), *r as f32) };
            mixed(g.with_stops(stops(s)?.as_slice()).with_extend(extend(*repeat)), *straight).into()
        }
        Paint::Sweep { sweep: [cx, cy, a0, a1], stops: s, repeat, straight } => {
            mixed(Gradient::new_sweep((*cx, *cy), *a0 as f32, *a1 as f32).with_stops(stops(s)?.as_slice()).with_extend(extend(*repeat)), *straight).into()
        }
        Paint::Conical { conical: [x0, y0, r0, x1, y1, r1], stops: s, straight } => {
            mixed(Gradient::new_two_point_radial((*x0, *y0), *r0 as f32, (*x1, *y1), *r1 as f32).with_stops(stops(s)?.as_slice()), *straight).into()
        }
    };
    Ok(if opacity < 1.0 { brush.multiply_alpha(opacity.max(0.0) as f32) } else { brush })
}

/// A group that does nothing but fade what it holds (Chromium's
/// SaveLayerAlpha).
fn only_fades(g: &display::Group) -> bool {
    g.opacity < 1.0 && g.blend.is_none() && g.mask.is_none() && g.effects.is_empty() && g.colors.is_empty() && !g.isolate && g.clip.is_none() && !g.flat()
}

/// What a faded group draws, through groups that do nothing (no transform,
/// as that is ops of its own in Chromium), with how many draws each is in
/// Chromium; None if something in it is a layer or is moved.
fn faded_draws(g: &display::Group) -> Option<Vec<(&Node, usize)>> {
    fn walk<'a>(nodes: &'a [Node], out: &mut Vec<(&'a Node, usize)>) -> Option<()> {
        for n in nodes {
            match n {
                Node::Group(g) => {
                    let still = g.transform().as_coeffs().iter().zip([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]).all(|(a, b)| (a - b).abs() < 1e-9);
                    let nothing = g.opacity >= 1.0 && !g.isolates() && g.clip.is_none() && !g.flat() && g.effects.is_empty();
                    if !(still && nothing) {
                        return None;
                    }
                    walk(&g.children, out)?;
                }
                Node::Rect { style, .. } | Node::Circle { style, .. } | Node::Path { style, .. } => {
                    out.push((n, style.fill.is_some() as usize + style.stroke.is_some() as usize));
                }
                Node::Image { .. } => out.push((n, 1)),
                // Glyph runs and decorations: never one draw alone.
                Node::Text(_) => out.push((n, 2)),
            }
        }
        Some(())
    }
    let mut out = Vec::new();
    walk(&g.children, &mut out)?;
    Some(out)
}

/// `n`, a single draw, with `opacity` on it.
fn faded(n: &Node, opacity: f64) -> Node {
    let mut one = n.clone();
    match &mut one {
        Node::Rect { style, .. } | Node::Circle { style, .. } | Node::Path { style, .. } => style.opacity *= opacity.max(0.0),
        Node::Image { opacity: o, .. } => *o *= opacity.max(0.0),
        Node::Text(_) | Node::Group(_) => unreachable!("one draw is a shape or a picture"),
    }
    one
}

/// Chromium puts the opacity of a faded group that draws one thing on that
/// thing, with no layer (measured: a gradient's dither isn't faded with
/// it): the draw, if `g` is such a group.
fn lone_draw(g: &display::Group) -> Option<Node> {
    if !only_fades(g) {
        return None;
    }
    match faded_draws(g)?.as_slice() {
        [(one, 1)] => Some(faded(one, g.opacity)),
        _ => None,
    }
}

/// Whether a gradient is drawn in `nodes`.
fn has_gradient(nodes: &[&Node]) -> bool {
    let graded = |s: &Style| [&s.fill, &s.stroke].iter().any(|p| matches!(p, Some(p) if !matches!(p, Paint::Color(_))));
    nodes.iter().any(|n| match n {
        Node::Rect { style, .. } | Node::Circle { style, .. } | Node::Path { style, .. } => graded(style),
        _ => false,
    })
}

/// How tall Chromium's raster tiles are on a page `height` tall, measured
/// from where its gradients' dither starts again: a quarter of the height
/// and the two pixels they overlap by, up to a multiple of 32, at least 256.
fn raster_rows(height: u32) -> u32 {
    (height.div_ceil(4) + 2).next_multiple_of(32).max(256)
}

/// Shelf packing in order, each cell on a multiple of 8 (where a dither's
/// 8 by 8 pattern starts again); the cells and the extent used, or None
/// when the sizes don't fit `side` by `side`.
fn pack(sizes: &[(u32, u32)], side: u32) -> Option<(Vec<(u32, u32)>, u32, u32)> {
    let (mut x, mut y, mut shelf, mut used_w) = (0u32, 0u32, 0u32, 0u32);
    let mut cells = Vec::with_capacity(sizes.len());
    for &(w, h) in sizes {
        if w > side {
            return None;
        }
        if x + w > side {
            (x, y, shelf) = (0, (y + shelf + GAP).next_multiple_of(8), 0);
        }
        cells.push((x, y));
        used_w = used_w.max(x + w);
        shelf = shelf.max(h);
        x = (x + w + GAP).next_multiple_of(8);
    }
    let used_h = y + shelf;
    (used_h <= side).then_some((cells, used_w, used_h))
}

/// A Vello renderer on `device`, its shaders made on several threads
/// (Vello's default on macOS is one: 72 ms against 45 on an M2).
pub fn renderer(device: &wgpu::Device) -> Result<Renderer, String> {
    Renderer::new(device, RendererOptions { use_cpu: false, antialiasing_support: AaSupport::area_only(), num_init_threads: None, pipeline_cache: None })
        .map_err(|e| format!("Vello: {e}"))
}

impl Painter {
    pub fn new(gpu: Gpu, meta: &Meta) -> Result<Painter, String> {
        crate::gpu::drawing_on(&gpu);
        let vello = match crate::gpu::spare(&gpu.device) {
            Some(r) => r,
            None => renderer(&gpu.device)?,
        };
        let (width, height) = (meta.width, meta.height);
        let frame = texture(&gpu, "frame", width, height, wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC);
        let frame_view = frame.create_view(&Default::default());
        let max_side = TIERS[TIERS.len() - 1];
        let max_layer = ((width + 512).min(max_side), (height + 512).min(max_side));
        let effects = Effects::new(&gpu.device, max_layer);
        let background = display::color(meta.background.as_deref().unwrap_or("#000000"))?;
        Ok(Painter {
            gpu,
            vello,
            text: Text::default(),
            effects,
            width,
            height,
            background: if meta.transparent { Color::TRANSPARENT } else { background.with_alpha(1.0) },
            frame,
            frame_view,
            tiers: TIERS.iter().map(|_| None).collect(),
            scenes: Vec::new(),
            images: HashMap::new(),
            made: Vec::new(),
            maker: made::Maker::new(),
            videos: HashMap::new(),
            held: Vec::new(),
            exact: meta.exact,
        })
    }

    /// The frame's width and height.
    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// The box `nodes` cover in the frame, under `transform`.
    fn bounds(&mut self, nodes: &[Node], transform: Affine) -> Result<Option<Rect>, String> {
        let mut out: Option<Rect> = None;
        let mut add = |r: Rect| out = Some(out.map_or(r, |o| o.union(r)));
        for node in nodes {
            let pad = |s: &Style| if s.stroke.is_some() { s.stroke_width / 2.0 * if s.join.is_none() { 2.0 } else { 1.0 } } else { 0.0 }.max(3.0 * s.blur);
            match node {
                Node::Rect { x, y, width, height, style, .. } => add(transform.transform_rect_bbox(Rect::new(*x, *y, x + width, y + height).inflate(pad(style), pad(style)))),
                Node::Circle { cx, cy, r, style } => add(transform.transform_rect_bbox(Circle::new((*cx, *cy), *r).bounding_box().inflate(pad(style), pad(style)))),
                Node::Path { d, style } => add(transform.transform_rect_bbox(display::path(d)?.bounds.inflate(pad(style), pad(style)))),
                Node::Text(t) => add(transform.transform_rect_bbox(self.text.ink(t))),
                Node::Image { repeat: Some([x, y, width, height]), .. } | Node::Image { area: Some([x, y, width, height]), .. } | Node::Image { x, y, width, height, .. } => {
                    add(transform.transform_rect_bbox(Rect::new(*x, *y, x + width, y + height)))
                }
                Node::Group(g) if g.flat() => {
                    let m = mul3(&m3(transform * g.transform()), &g.project.unwrap_or(IDENTITY3));
                    if let Some(flat) = self.flat_bounds(g)? {
                        add(projected(&m, tiled(g).unwrap_or(flat)).ok_or(BEHIND)?);
                    }
                }
                Node::Group(g) => {
                    let t = transform * g.transform();
                    let reach: f64 = in_frame(&g.effects, t)?.iter().map(Effect::reach).sum::<f64>().ceil();
                    let mut inner = self.bounds(&g.children, t)?.map(|b| b.inflate(reach, reach));
                    // What a clip keeps out can't be seen.
                    if let (Some(c), Some(b)) = (&g.clip, inner) {
                        if !c.exclude {
                            let kept = t.transform_rect_bbox(Rect::new(c.x, c.y, c.x + c.width, c.y + c.height));
                            inner = Some(b.intersect(kept)).filter(|r| r.width() > 0.0 && r.height() > 0.0);
                        }
                    }
                    if let Some(r) = inner {
                        add(r);
                    }
                }
            }
        }
        Ok(out)
    }

    /// What a group drawn flat covers in its own units: a canvas its
    /// bitmap, whatever is drawn on it.
    fn flat_bounds(&mut self, g: &Group) -> Result<Option<Rect>, String> {
        match g.bitmap {
            Some([w, h]) => Ok((w > 0.0 && h > 0.0).then(|| Rect::new(0.0, 0.0, w, h))),
            None => self.bounds(&g.children, Affine::IDENTITY),
        }
    }

    /// First walk: the area of every group with effects, in drawing order
    /// (a group before the groups inside it), and how deep each is.
    /// `view`: what can be seen of the space `transform` maps into (the
    /// frame, or the flat drawing of a group in perspective).
    fn measure(&mut self, nodes: &[Node], transform: Affine, view: Rect, depth: usize, out: &mut Vec<Layer>) -> Result<(), String> {
        for node in nodes {
            let Node::Group(g) = node else { continue };
            if hidden(g) {
                continue;
            }
            let t = transform * g.transform();
            if g.flat() {
                if !g.effects.is_empty() || g.clip.is_some() || g.mask.is_some() {
                    return Err("a group in perspective or a canvas with effects, a clip or a mask of its own".into());
                }
                let m = mul3(&m3(snapped(g, t)), &g.project.unwrap_or(IDENTITY3));
                let flat = self.flat_bounds(g)?;
                // A pattern covers its tiles; anything else what is drawn flat.
                let area = match flat {
                    Some(f) => projected(&m, tiled(g).unwrap_or(f)).ok_or(BEHIND)?.intersect(view).expand(),
                    None => Rect::ZERO,
                };
                // Seen edge-on (rotateY(90deg), halfway through a flip) it
                // covers nothing, and no pixel leads back into it.
                let (Some(f), Some(back), true) = (flat, inverse3(&m), area.width() >= 1.0 && area.height() >= 1.0) else {
                    out.push(Layer { area: None, scale: 1, cell: (0, 0), depth, warp: None, effects: Vec::new(), linear: false, spills: false, mirror: None });
                    self.measure(&g.children, Affine::IDENTITY, Rect::ZERO, depth + 1, out)?;
                    continue;
                };
                // Drawn flat as finely as the projection shows it at its
                // closest, within an atlas; a canvas, a pixel to a pixel.
                let k = match g.bitmap {
                    Some(_) if f.width().max(f.height()) > TIERS[TIERS.len() - 1] as f64 => {
                        return Err(format!("ngm can't draw a <canvas> over {} pixels on a side yet ({} by {})", TIERS[TIERS.len() - 1], f.width(), f.height()));
                    }
                    Some(_) => 1.0,
                    None => stretch(&m, f).clamp(0.05, MAX_FLAT / f.width().max(f.height()).max(1.0)),
                };
                let flat_at = Affine::scale(k) * Affine::translate((-f.x0, -f.y0));
                let size = ((f.width() * k).ceil().max(1.0) as u32, (f.height() * k).ceil().max(1.0) as u32);
                // A pixel of the area to the frame, to the group's units, to the cell.
                let matrix = mul3(&mul3(&m3(flat_at), &back), &m3(Affine::translate((area.x0, area.y0))));
                out.push(Layer { area: Some(area), scale: 1, cell: (0, 0), depth, warp: Some(Warp { size, canvas: g.bitmap.is_some(), nearest: g.pixelated, tiled: g.tiles.is_some(), flat: flat_at, matrix }), effects: Vec::new(), linear: false, spills: false, mirror: None });
                let inside = Rect::new(0.0, 0.0, size.0 as f64, size.1 as f64);
                self.measure(&g.children, flat_at, inside, depth + 1, out)?;
            } else if !g.effects.is_empty() {
                let effects = in_frame(&g.effects, t)?;
                // One map, drawn beside the layer.
                let mut maps = effects.iter().filter_map(display::displacement);
                if let Some(first) = maps.next() {
                    if maps.any(|d| d.map != first.map || d.at != first.at) {
                        return Err("ngm can't displace by two different maps (feDisplacementMap) in one filter yet".into());
                    }
                }
                let reach: f64 = effects.iter().map(Effect::reach).sum::<f64>().ceil();
                let visible = view.inflate(reach, reach);
                // A backdrop is what is inside its box (with the box's
                // edges mirrored); what it holds reaches further.
                let mirrored = g.mirror.map(|[x0, y0, x1, y1]| t.transform_rect_bbox(Rect::new(x0, y0, x1, y1)).intersect(view));
                let bounds = match mirrored {
                    Some(m) => Some(m),
                    None => self.bounds(&g.children, t)?,
                };
                let area = bounds.map(|b| b.inflate(reach, reach).intersect(visible).expand()).filter(|r| r.width() >= 1.0 && r.height() >= 1.0);
                let spills = mirrored.is_some() || matches!((bounds, area), (Some(b), Some(a)) if b.union(a) != a);
                let scale = effects::prescale(&effects);
                let mirror = mirrored.zip(area).map(|(m, a)| {
                    let s = scale as f64;
                    [((m.x0 - a.x0) / s).round() as f32, ((m.y0 - a.y0) / s).round() as f32, ((m.x1 - a.x0) / s).round() as f32, ((m.y1 - a.y0) / s).round() as f32]
                });
                let layer = Layer { area, scale, cell: (0, 0), depth, warp: None, effects, linear: g.linear, spills, mirror };
                let (most_w, most_h) = self.effects.max_size();
                if let Some((w, h)) = layer.size().filter(|(w, h)| *w > most_w || *h > most_h) {
                    return Err(format!(
                        "ngm can't draw a filter or shadow that reaches {reach}px around something this large yet (a layer of {w}x{h}; up to {most_w}x{most_h} is drawn): blur less, or put it on something smaller"
                    ));
                }
                // Only what is in its cell is drawn: layers inside it
                // that are elsewhere need none.
                let inside = area.unwrap_or(Rect::ZERO);
                out.push(layer);
                self.measure(&g.children, t, inside, depth + 1, out)?;
            } else {
                // A mask is drawn after what it masks, in the same scene.
                self.measure(&g.children, t, view, depth, out)?;
                if let Some(mask) = &g.mask {
                    self.measure(mask, t, view, depth, out)?;
                }
            }
        }
        Ok(())
    }

    /// A picture file, decoded the first time a frame shows it.
    fn image(&mut self, src: &str) -> Result<ImageBrush, String> {
        if let Some(rest) = src.strip_prefix("ngm-video:") {
            let (time, rest) = rest.split_once('|').ok_or("a video source without a time")?;
            let (decode, path) = rest.split_once('|').ok_or("a video source without its decoding")?;
            let time: f64 = time.parse().map_err(|_| format!("video time {time:?}"))?;
            let decode = match decode {
                "offthread" => crate::media::Decode::Offthread,
                "canvas" => crate::media::Decode::Canvas,
                _ => crate::media::Decode::Browser,
            };
            let readers = self.videos.entry(rest.to_string()).or_default();
            // The reader that gets there by reading on; or a new one; past a
            // few, the one used longest ago seeks.
            let i = match readers.iter().position(|(r, _)| r.reaches(time)) {
                Some(i) => i,
                None if readers.len() < 4 => {
                    readers.push((crate::media::VideoReader::open(std::path::Path::new(path), decode)?, None));
                    readers.len() - 1
                }
                None => 0,
            };
            let entry = readers.remove(i);
            readers.push(entry);
            let (reader, last) = readers.last_mut().unwrap();
            let frame = reader.frame_at(time)?;
            // The same frame again (a still, or a slower video): the same
            // brush, so the GPU keeps the upload.
            let key = Arc::as_ptr(&frame.rgba) as *const u8 as usize;
            if let Some((k, b)) = last {
                if *k == key {
                    return Ok(b.clone());
                }
            }
            let data = ImageData {
                data: Blob::new(frame.rgba.clone() as Arc<dyn AsRef<[u8]> + Send + Sync>),
                format: ImageFormat::Rgba8,
                alpha_type: ImageAlphaType::Alpha,
                width: frame.width,
                height: frame.height,
            };
            let brush = ImageBrush::new(data).with_quality(ImageQuality::Medium);
            *last = Some((key, brush.clone()));
            return Ok(brush);
        }
        // Put on a canvas by code: kept by `pixels`, not here.
        if src.starts_with("ngm-pixels:") {
            return Ok(ImageBrush::new(crate::pixels::get(src)?).with_quality(ImageQuality::Medium));
        }
        if let Some(b) = self.images.get(&(src.to_string(), 0)) {
            return Ok(b.clone());
        }
        let decoded = image::ImageReader::open(src)
            .and_then(|r| r.with_guessed_format())
            .map_err(|e| format!("{src}: {e}"))?
            .decode()
            .map_err(|e| format!("{src}: {e}"))?
            .into_rgba8();
        let (width, height) = decoded.dimensions();
        let data = ImageData { data: Blob::new(Arc::new(decoded.into_raw())), format: ImageFormat::Rgba8, alpha_type: ImageAlphaType::Alpha, width, height };
        let brush = ImageBrush::new(data).with_quality(ImageQuality::Medium);
        self.images.insert((src.to_string(), 0), brush.clone());
        Ok(brush)
    }

    /// The picture halved `level` times, each time a 2×2 average of its
    /// premultiplied values, rounded down: what Chromium draws a picture
    /// from when it is drawn at under half its size (its image cache keeps
    /// such levels; measured: 1px stripes come out flat from half size,
    /// 2px stripes from a quarter, never blended between levels).
    fn image_level(&mut self, src: &str, level: u32) -> Result<ImageBrush, String> {
        if level == 0 {
            return self.image(src);
        }
        if let Some(b) = self.images.get(&(src.to_string(), level)) {
            return Ok(b.clone());
        }
        let up = self.image_level(src, level - 1)?;
        let brush = ImageBrush::new(halved(&up.image)).with_quality(ImageQuality::Medium);
        self.images.insert((src.to_string(), level), brush.clone());
        Ok(brush)
    }

    /// A canvas's upload of a picture, halved `level` times, as cc's decode
    /// cache makes it: Skia's mipmaps for `medium` and `high`; scaled from
    /// the picture to the size (each side rounded up), bilinearly and
    /// rounded for `low`, by nearest pixels for `none`.
    fn upload(&mut self, src: &str, level: u32, made: display::Smoothing) -> Result<ImageBrush, String> {
        use display::Smoothing;
        let nearest = match made {
            Smoothing::Medium | Smoothing::High => return self.image_level(src, level),
            Smoothing::Low => false,
            Smoothing::None => true,
        };
        let key = (src.to_string(), level | if nearest { 2 << 16 } else { 1 << 16 });
        if let Some(b) = self.images.get(&key) {
            return Ok(b.clone());
        }
        let base = self.image(src)?;
        let brush = ImageBrush::new(scaled(&base.image, level, nearest)).with_quality(ImageQuality::Medium);
        // A video's frames (an <OffthreadVideo>'s, given by onVideoFrame)
        // and pixels code put aren't kept: each is drawn once.
        if !src.starts_with("ngm-video:") && !src.starts_with("ngm-pixels:") {
            self.images.insert(key, brush.clone());
        }
        Ok(brush)
    }

    /// Lets go of the pictures made for filters but the last few, before
    /// a frame: a still grain is made once, one with a new seed each frame
    /// doesn't pile up. Never while a frame is drawn: its scene may hold
    /// any of them.
    fn forget_made(&mut self) {
        let over = self.made.len().saturating_sub(4);
        for (_, brush) in self.made.drain(..over) {
            self.vello.unregister_texture(brush.image);
        }
    }

    /// A picture a filter makes itself (noise), in `region`: made for the
    /// pixels the region covers here, each worked out where it is in the
    /// element's space, as Chromium does, so it is as fine as the frame
    /// whatever the scale.
    fn made(&mut self, scene: &mut Scene, picture: &crate::noise::Picture, src: &str, region: Rect, opacity: f64, transform: Affine) -> Result<(), String> {
        if transform.determinant().abs() < 1e-12 || region.width() <= 0.0 || region.height() <= 0.0 {
            return Ok(());
        }
        // No further than a GPU's largest texture: the rest isn't in any frame.
        let r = transform.transform_rect_bbox(region).intersect(Rect::new(0.0, 0.0, 16384.0, 16384.0));
        let (x0, y0, x1, y1) = (r.x0.floor(), r.y0.floor(), r.x1.ceil(), r.y1.ceil());
        if x1 <= x0 || y1 <= y0 {
            return Ok(());
        }
        let key = format!("{src}|{:?}|{x0},{y0},{x1},{y1}", transform.as_coeffs());
        let brush = match self.made.iter().position(|(k, _)| *k == key) {
            Some(i) => {
                let entry = self.made.remove(i);
                self.made.push(entry);
                self.made.last().unwrap().1.clone()
            }
            None => {
                let (w, h) = ((x1 - x0) as u32, (y1 - y0) as u32);
                let texture = self.maker.make(&self.gpu, picture, transform.inverse(), x0 as i32, y0 as i32, w, h)?;
                // Straight, as the kernel writes it.
                let brush = ImageBrush::new(self.vello.register_texture(texture)).with_quality(ImageQuality::Low);
                self.made.push((key, brush.clone()));
                brush
            }
        };
        let brush = if opacity < 1.0 { brush.multiply_alpha(opacity.max(0.0) as f32) } else { brush };
        // A pixel of it to a pixel of the frame.
        scene.fill(Fill::NonZero, transform, &brush, Some(transform.inverse() * Affine::translate((x0, y0))), &region);
        Ok(())
    }

    fn shape(&mut self, scene: &mut Scene, node: &Node, transform: Affine) -> Result<(), String> {
        let draw = |scene: &mut Scene, shape: &dyn Fn(&mut Scene, Option<&Brush>, Option<(&Brush, &Stroke)>), style: &Style| -> Result<(), String> {
            let fill = style.fill.as_ref().map(|p| brush(p, style.opacity)).transpose()?;
            let stroke = style.stroke.as_ref().map(|p| brush(p, style.opacity)).transpose()?;
            let line = stroke.as_ref().map(|_| stroke_of(style));
            shape(scene, fill.as_ref(), stroke.as_ref().zip(line.as_ref()));
            Ok(())
        };
        let rule = |style: &Style| if style.even_odd { Fill::EvenOdd } else { Fill::NonZero };
        fn paint(scene: &mut Scene, transform: Affine, shape: &impl Shape, rule: Fill, fill: Option<&Brush>, stroke: Option<(&Brush, &Stroke)>) {
            if let Some(b) = fill {
                scene.fill(rule, transform, b, None, shape);
            }
            if let Some((b, s)) = stroke {
                scene.stroke(s, transform, b, None, shape);
            }
        }
        match node {
            Node::Rect { x, y, width, height, radius, radii, style } => {
                let rect = Rect::new(*x, *y, x + width, y + height);
                let r = rule(style);
                if style.blur > 0.0 {
                    // Worked out per pixel (Vello's blurred rounded rect),
                    // out to three standard deviations.
                    let Some(Paint::Color(c)) = &style.fill else { return Err("a blurred rect is filled with a color".into()) };
                    let radius = match radii {
                        Some([a, b, c, d]) if [b, c, d].iter().all(|v| (*v - a).abs() < 1e-9) => *a,
                        Some(_) => return Err("a blurred rect has one corner radius".into()),
                        None => *radius,
                    };
                    let color = display::color(c)?;
                    let color = color.with_alpha(color.components[3] * style.opacity.clamp(0.0, 1.0) as f32);
                    let reach = 3.0 * style.blur;
                    // Vello's "std_dev" is Raph Levien's σ, of exp(-(x/σ)²):
                    // the standard deviation times √2.
                    let sigma = style.blur * std::f64::consts::SQRT_2;
                    scene.draw_blurred_rounded_rect_in(&rect.inflate(reach, reach), transform, rect, color, radius, sigma, false);
                    return Ok(());
                }
                if let Some([tl, tr, br, bl]) = radii.filter(|r| r.iter().any(|v| *v > 0.0)) {
                    let rounded = RoundedRect::from_rect(rect, RoundedRectRadii::new(tl, tr, br, bl));
                    draw(scene, &|s, f, k| paint(s, transform, &rounded, r, f, k), style)
                } else if *radius > 0.0 {
                    let rounded = RoundedRect::from_rect(rect, *radius);
                    draw(scene, &|s, f, k| paint(s, transform, &rounded, r, f, k), style)
                } else {
                    draw(scene, &|s, f, k| paint(s, transform, &rect, r, f, k), style)
                }
            }
            Node::Circle { cx, cy, r, style } => {
                let c = Circle::new(Point::new(*cx, *cy), *r);
                let r = rule(style);
                draw(scene, &|s, f, k| paint(s, transform, &c, r, f, k), style)
            }
            Node::Path { d, style } => {
                let p = display::path(d)?;
                let r = rule(style);
                draw(scene, &|s, f, k| paint(s, transform, &p.path, r, f, k), style)
            }
            Node::Text(t) => {
                let color = display::color(t.color.as_deref().unwrap_or("white"))?;
                self.text.draw(scene, t, transform, color, t.opacity.clamp(0.0, 1.0) as f32)
            }
            Node::Image { src, x, y, width, height, opacity, .. } if src.starts_with("ngm-noise:") => {
                let picture = crate::noise::Picture::named(src).expect("its prefix")?;
                self.made(scene, &picture, src, Rect::new(*x, *y, x + width, y + height), *opacity, transform)?;
                Ok(())
            }
            Node::Image { src, x, y, width, height, opacity, repeat, pixelated, area, smoothing, upload, snap } => {
                let mut brush = self.image(src)?;
                let (w, h) = (brush.image.width as f64, brush.image.height as f64);
                if w == 0.0 || h == 0.0 || *width <= 0.0 || *height <= 0.0 {
                    return Ok(());
                }
                let nearest = *pixelated || *smoothing == Some(display::Smoothing::None);
                // Drawn at half its size or less (on the axis shrunk
                // least), a picture is drawn from a copy halved as often as
                // fits, as in Chromium; not a video's frame (a <video> in
                // Chromium has no such copies), nor a part of a picture on
                // a canvas (cc's decode cache uploads those whole).
                let c = (transform * Affine::scale_non_uniform(width / w, height / h)).as_coeffs();
                let shrink = 1.0 / c[0].hypot(c[1]).max(c[2].hypot(c[3]));
                if let Some((level, made)) = upload.filter(|(level, _)| *level > 0) {
                    brush = self.upload(src, level, made)?;
                } else if upload.is_none() && shrink >= 2.0 && !nearest && !src.starts_with("ngm-video:") && !src.starts_with("ngm-pixels:") {
                    let level = (shrink.log2().floor() as u32).min((w.min(h) as u32).max(1).ilog2());
                    brush = self.image_level(src, level)?;
                }
                let brush = match smoothing {
                    _ if nearest => brush.with_quality(ImageQuality::Low),
                    Some(display::Smoothing::High) => brush.with_quality(ImageQuality::High),
                    _ => brush,
                };
                let (w, h) = (brush.image.width as f64, brush.image.height as f64);
                let place = Affine::translate((*x, *y)) * Affine::scale_non_uniform(width / w, height / h);
                let brush = if *opacity < 1.0 { brush.multiply_alpha(opacity.max(0.0) as f32) } else { brush };
                let (brush, shape) = match (repeat, area) {
                    (Some([ax, ay, aw, ah]), _) => (brush.with_extend(Extend::Repeat), Rect::new(*ax, *ay, ax + aw, ay + ah)),
                    (None, Some([ax, ay, aw, ah])) => (brush, Rect::new(*ax, *ay, ax + aw, ay + ah)),
                    (None, None) => (brush, Rect::new(*x, *y, x + width, y + height)),
                };
                if let Some(own) = snap {
                    // The pixels whose centers are in it (each edge
                    // rounded, halves up); on the picture's own edges, a
                    // pixel kept is drawn by how much of it is covered.
                    let r = transform.transform_rect_bbox(shape);
                    let round = |v: f64| (v + 0.5).floor();
                    let mut keep = Rect::new(round(r.x0), round(r.y0), round(r.x1), round(r.y1));
                    // Which side of the frame each of its sides is on.
                    let mid = [
                        Point::new(shape.x0, shape.center().y),
                        Point::new(shape.center().x, shape.y0),
                        Point::new(shape.x1, shape.center().y),
                        Point::new(shape.center().x, shape.y1),
                    ];
                    for (side, at) in own.iter().zip(mid) {
                        if !side {
                            continue;
                        }
                        let p = transform * at;
                        let near = |a: f64, b: f64| (a - b).abs() < 1e-6 * (1.0 + a.abs());
                        if near(p.x, r.x0) {
                            keep.x0 = keep.x0.max(r.x0);
                        } else if near(p.x, r.x1) {
                            keep.x1 = keep.x1.min(r.x1);
                        } else if near(p.y, r.y0) {
                            keep.y0 = keep.y0.max(r.y0);
                        } else if near(p.y, r.y1) {
                            keep.y1 = keep.y1.min(r.y1);
                        }
                    }
                    if keep.x1 > keep.x0 && keep.y1 > keep.y0 {
                        scene.fill(Fill::NonZero, Affine::IDENTITY, &brush, Some(transform * place), &keep);
                    }
                } else {
                    scene.fill(Fill::NonZero, transform, &brush, Some(place), &shape);
                }
                Ok(())
            }
            Node::Group(_) => unreachable!("groups are walked, not drawn"),
        }
    }

    /// A faded group in the frame drawn as Chromium's raster draws it, a
    /// tile at a time: a tile plays only the draws whose bounds reach into
    /// it, so where one of the group's does, its opacity is on that draw;
    /// elsewhere the group is a layer. Only gradients come out differently
    /// (they are dithered after fading, or before), so only a group with
    /// one is split; false for any other, and always unless `exact` (only
    /// then are gradients dithered).
    #[allow(clippy::too_many_arguments)]
    fn faded_by_tile(&mut self, scenes: &mut Vec<Scene>, g: &display::Group, t: Affine, layers: &[Layer], next: &mut usize, tier: usize) -> Result<bool, String> {
        if !self.exact {
            return Ok(false);
        }
        let Some(draws) = faded_draws(g) else { return Ok(false) };
        let nodes: Vec<&Node> = draws.iter().map(|(n, _)| *n).collect();
        if draws.len() < 2 || !has_gradient(&nodes) {
            return Ok(false);
        }
        let Some(area) = self.bounds(&g.children, t)? else { return Ok(true) };
        let mut boxes = Vec::new();
        for (n, ops) in &draws {
            boxes.push((self.bounds(std::slice::from_ref(*n), t)?, *ops));
        }
        let rows = raster_rows(self.height) as f64;
        let step = rows - 2.0;
        let corner = (area.x0.floor() as i32, area.y0.floor() as i32);
        let area = area.inflate(1.0, 1.0);
        let mut k = ((area.y0 - 1.0) / step).floor().max(0.0);
        while k * step < area.y1 {
            // The rows tile k is put down on, and the rows it plays.
            let band = Rect::new(area.x0, if k == 0.0 { 0.0 } else { k * step + 1.0 }, area.x1, (k + 1.0) * step + 1.0).intersect(area);
            let plays = |b: &Rect| b.y1 > k * step && b.y0 < k * step + rows;
            let here: Vec<usize> = (0..draws.len()).filter(|&i| boxes[i].0.as_ref().is_some_and(plays)).collect();
            k += 1.0;
            if here.is_empty() || band.is_zero_area() {
                continue;
            }
            scenes[0].push_clip_layer(Fill::NonZero, Affine::IDENTITY, &band);
            if let [i] = here[..]
                && boxes[i].1 == 1
            {
                let one = faded(draws[i].0, g.opacity);
                self.emit(scenes, 0, std::slice::from_ref(&one), t, Affine::IDENTITY, layers, next, tier)?;
            } else {
                scenes[0].push_raster_layer(Fill::NonZero, Mix::Normal, g.opacity.clamp(0.0, 1.0) as f32, Affine::IDENTITY, &area, corner, 0, &[]);
                self.emit(scenes, 0, &g.children, t, Affine::IDENTITY, layers, next, tier)?;
                scenes[0].pop_layer();
            }
            scenes[0].pop_layer();
        }
        Ok(true)
    }

    /// Second walk. `scenes[0]` is the frame; `scenes[d + 1]` holds the
    /// content of the groups with effects `d` deep, each in its cell. The
    /// nodes are drawn into `scenes[at]`, which `base` maps the frame into;
    /// `transform` places them in the frame.
    #[allow(clippy::too_many_arguments)]
    fn emit(&mut self, scenes: &mut Vec<Scene>, at: usize, nodes: &[Node], transform: Affine, base: Affine, layers: &[Layer], next: &mut usize, tier: usize) -> Result<(), String> {
        let mut rest = nodes;
        while let Some(node) = rest.first() {
            if !self.held.is_empty() && !display::blends(std::slice::from_ref(node)) {
                // Under held clips, what doesn't blend is drawn in clip
                // layers as usual, a run at a time.
                let end = rest.iter().position(|n| display::blends(std::slice::from_ref(n))).unwrap_or(rest.len());
                let held = std::mem::take(&mut self.held);
                for (shape, fill, at_) in &held {
                    scenes[at].push_clip_layer(*fill, *at_, shape);
                }
                let drawn = self.emit(scenes, at, &rest[..end], transform, base, layers, next, tier);
                for _ in &held {
                    scenes[at].pop_layer();
                }
                self.held = held;
                drawn?;
                rest = &rest[end..];
                continue;
            }
            rest = &rest[1..];
            let Node::Group(g) = node else {
                self.shape(&mut scenes[at], node, base * transform)?;
                continue;
            };
            if hidden(g) {
                continue;
            }
            let t = transform * g.transform();
            let faded = g.opacity < 1.0;
            let blend = g.blend.as_deref().map(blend_mode).transpose()?;
            if g.flat() {
                // Drawn flat into its cell; the effects pass projects it
                // into the result atlas, which is put down here.
                let layer = &layers[*next];
                *next += 1;
                let (Some(area), Some(warp)) = (layer.area, &layer.warp) else {
                    *next += count_layers(&g.children);
                    continue;
                };
                let (cx, cy) = (layer.cell.0 as f64, layer.cell.1 as f64);
                let flat = warp.flat;
                let outside = std::mem::take(&mut self.held);
                // A canvas draws nothing outside its bitmap.
                let bitmap = g.bitmap.map(|[w, h]| Rect::new(0.0, 0.0, w, h));
                if let Some(r) = bitmap {
                    scenes[at + 1].push_clip_layer(Fill::NonZero, Affine::translate((cx, cy)) * flat, &r);
                }
                let drawn = self.emit(scenes, at + 1, &g.children, flat, Affine::translate((cx, cy)), layers, next, tier);
                if bitmap.is_some() {
                    scenes[at + 1].pop_layer();
                }
                self.held = outside;
                drawn?;
                let held = if blend.is_some() { std::mem::take(&mut self.held) } else { Vec::new() };
                let scene = &mut scenes[at];
                let own = faded || blend.is_some();
                if own {
                    scene.push_layer(Fill::NonZero, blend.unwrap_or(Mix::Normal.into()), g.opacity.max(0.0) as f32, base, &area);
                }
                let image = ImageBrush::new(self.tiers[tier].as_ref().expect("the tier is allocated before drawing").image.clone());
                let from_cell = Affine::translate((area.x0 - cx, area.y0 - cy));
                scene.fill(Fill::NonZero, base, &image, Some(from_cell), &area);
                if own {
                    cut(scene, &held, base, &area);
                    scene.pop_layer();
                }
                if blend.is_some() {
                    self.held = held;
                }
                continue;
            }
            // Chromium puts the opacity of a group that draws one thing on
            // that thing, with no layer (measured: a gradient's dither
            // isn't faded with it).
            if let Some(one) = lone_draw(g) {
                self.emit(scenes, at, std::slice::from_ref(&one), t, base, layers, next, tier)?;
                continue;
            }
            if at == 0 && self.held.is_empty() && only_fades(g) && self.faded_by_tile(scenes, g, t, layers, next, tier)? {
                continue;
            }
            let layered = g.effects.is_empty() && g.isolates();
            // Layers and clips cost Vello in every tile they cover (and
            // its buffers have room for so many): keep them to what the
            // group draws.
            // What it draws, its effects' reach included: a clip is cut
            // down to that, and a blur reaches past what it blurs.
            let area = if layered || g.clip.is_some() {
                let reach = if g.effects.is_empty() { 0.0 } else { in_frame(&g.effects, t)?.iter().map(Effect::reach).sum::<f64>().ceil() };
                self.bounds(&g.children, t)?.map(|b| b.inflate(reach, reach))
            } else {
                None
            };
            if g.effects.is_empty() && (layered || g.clip.is_some()) && area.is_none() {
                *next += count_layers(&g.children);
                continue;
            }
            let clip = match (&g.clip, area) {
                (Some(c), Some(area)) => match needed(c, area, t, base) {
                    Needed::No => None,
                    Needed::Nothing => {
                        *next += count_layers(&g.children);
                        continue;
                    }
                    Needed::Within(r) => Some(clip_shape(&Clip { x: r.x0, y: r.y0, width: r.width(), height: r.height(), ..c.clone() }, None)),
                    Needed::Yes => Some(clip_shape(c, Some(t.inverse().transform_rect_bbox(area)))),
                },
                (Some(c), None) => Some(clip_shape(c, None)),
                _ => None,
            };
            // A clip with something blending under it is held back; so is
            // the clip of a group that blends itself (`clip-path`).
            let hold = clip.is_some() && (blend.is_some() || !g.isolates() && display::blends(&g.children));
            let clipped = clip.is_some();
            if let Some((shape, fill)) = clip {
                if hold {
                    self.held.push((shape, fill, base * t));
                } else {
                    scenes[at].push_clip_layer(fill, base * t, &shape);
                }
            }
            // A blending group under held clips draws its inside without
            // them, and cuts its layer to them before it is put down.
            let held = if blend.is_some() { std::mem::take(&mut self.held) } else { Vec::new() };
            if g.effects.is_empty() {
                if let Some(area) = area.filter(|_| layered) {
                    // With `exact`, or color filters to apply to the whole,
                    // as Chromium's layers (measured): 8-bit, gradients
                    // dithered from the corner of what it holds (or of the
                    // raster tile), a pixel further out with a filter.
                    // Otherwise a plain layer: Vello draws scenes without
                    // raster layers with a leaner shader, about twice as
                    // fast (`Render::exact` in vendor/vello).
                    let corner = base.transform_rect_bbox(area);
                    let corner = (corner.x0.floor() as i32, corner.y0.floor() as i32);
                    let colors: Vec<vello::LayerColor> = g
                        .colors
                        .iter()
                        .map(|s| match s {
                            display::ColorStep::Matrix(m) => vello::LayerColor::Matrix(m.map(|v| v as f32)),
                            display::ColorStep::Table { rgb, alpha } => vello::LayerColor::Table { rgb: *rgb, alpha: *alpha },
                        })
                        .collect();
                    if vello::LayerColor::words(&colors) > vello::LayerColor::MAX_WORDS {
                        return Err(format!("ngm can't apply {} color filters, one after another, to one element or drawing", colors.len()));
                    }
                    let area = area.inflate(1.0, 1.0);
                    if self.exact || !colors.is_empty() {
                        scenes[at].push_raster_layer(Fill::NonZero, blend.unwrap_or(Mix::Normal.into()), g.opacity.clamp(0.0, 1.0) as f32, base, &area, corner, !colors.is_empty() as i32, &colors);
                    } else {
                        scenes[at].push_layer(Fill::NonZero, blend.unwrap_or(Mix::Normal.into()), g.opacity.clamp(0.0, 1.0) as f32, base, &area);
                    }
                    self.emit(scenes, at, &g.children, t, base, layers, next, tier)?;
                    if let Some(mask) = &g.mask {
                        // What the mask covers keeps what is under it.
                        if g.luminance {
                            scenes[at].push_luminance_mask_layer(Fill::NonZero, 1.0, base, &area);
                        } else {
                            scenes[at].push_layer(Fill::NonZero, Compose::DestIn, 1.0, base, &area);
                        }
                        self.emit(scenes, at, mask, t, base, layers, next, tier)?;
                        scenes[at].pop_layer();
                    }
                    cut(&mut scenes[at], &held, base, &area);
                    scenes[at].pop_layer();
                } else {
                    self.emit(scenes, at, &g.children, t, base, layers, next, tier)?;
                }
            } else {
                let layer = &layers[*next];
                *next += 1;
                if let Some(area) = layer.area {
                    let (cx, cy) = (layer.cell.0 as f64, layer.cell.1 as f64);
                    let s = layer.scale as f64;
                    // The children, moved so the layer's area starts at its
                    // cell, and made smaller when the layer is drawn smaller.
                    let into_cell = Affine::translate((cx, cy)) * Affine::scale(1.0 / s) * Affine::translate((-area.x0, -area.y0));
                    // The cell is drawn on its own: clips held for the frame
                    // don't reach into it.
                    let outside = std::mem::take(&mut self.held);
                    let spills = layer.spills;
                    if spills {
                        let (w, h) = layer.size().expect("a layer with an area has a size");
                        scenes[at + 1].push_clip_layer(Fill::NonZero, Affine::IDENTITY, &Rect::new(cx, cy, cx + w as f64, cy + h as f64));
                    }
                    // Glyphs are made as for the frame, whatever the cell's scale.
                    let coarse = std::mem::replace(&mut self.text.coarse, s);
                    let drawn = self.emit(scenes, at + 1, &g.children, t, into_cell, layers, next, tier);
                    self.text.coarse = coarse;
                    if spills {
                        scenes[at + 1].pop_layer();
                    }
                    // A displacement's map, in the cell beside, as the
                    // children are in theirs.
                    if let (Some((src, r)), Some((w, h))) = (layer.map(), layer.size()) {
                        let mx = cx + (w + GAP) as f64;
                        scenes[at + 1].push_clip_layer(Fill::NonZero, Affine::IDENTITY, &Rect::new(mx, cy, mx + w as f64, cy + h as f64));
                        let into_map = Affine::translate((mx, cy)) * Affine::scale(1.0 / s) * Affine::translate((-area.x0, -area.y0));
                        let image = Node::Image { src: src.to_string(), x: r.x0, y: r.y0, width: r.width(), height: r.height(), opacity: 1.0, repeat: None, pixelated: false, area: None, smoothing: None, upload: None, snap: None };
                        let mut none = layers.len();
                        let made = self.emit(scenes, at + 1, std::slice::from_ref(&image), t, into_map, layers, &mut none, tier);
                        scenes[at + 1].pop_layer();
                        made?;
                    }
                    self.held = outside;
                    drawn?;
                    let scene = &mut scenes[at];
                    let own = faded || blend.is_some();
                    if own {
                        scene.push_layer(Fill::NonZero, blend.unwrap_or(Mix::Normal.into()), g.opacity.max(0.0) as f32, base, &area);
                    }
                    let image = ImageBrush::new(self.tiers[tier].as_ref().expect("the tier is allocated before drawing").image.clone());
                    let from_cell = Affine::translate((area.x0, area.y0)) * Affine::scale(s) * Affine::translate((-cx, -cy));
                    scene.fill(Fill::NonZero, base, &image, Some(from_cell), &area);
                    if own {
                        cut(scene, &held, base, &area);
                        scene.pop_layer();
                    }
                } else {
                    // Nothing of it shows; skip the layers inside it too.
                    *next += count_layers(&g.children);
                }
            }
            if blend.is_some() {
                self.held = held;
            }
            if hold {
                self.held.pop();
            } else if clipped {
                scenes[at].pop_layer();
            }
        }
        Ok(())
    }

    /// Allocates the atlases of size `TIERS[i]` if no frame has used them yet.
    fn tier(&mut self, i: usize) {
        if self.tiers[i].is_some() {
            return;
        }
        let side = TIERS[i];
        let usage = wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING;
        let source = texture(&self.gpu, "layer source", side, side, usage);
        let source_view = source.create_view(&Default::default());
        let result = texture(&self.gpu, "layer results", side, side, usage | wgpu::TextureUsages::COPY_SRC);
        self.effects.attach(Tex::Source(i), source_view.clone());
        self.effects.attach(Tex::Result(i), result.create_view(&Default::default()));
        let mut image = self.vello.register_texture(result);
        // The kernels write straight alpha; say so (register_texture assumes it too).
        image.alpha_type = ImageAlphaType::Alpha;
        image.format = ImageFormat::Rgba8;
        self.tiers[i] = Some(Tier { _source: source, source_view, image });
    }

    /// Makes a frame's nodes what is drawn, once before it is drawn (as
    /// often as Vello needs): displacements on turned boxes drawn flat and
    /// warped, color filters folded into the colors where they can be.
    pub fn prepare(&self, nodes: &mut Vec<Node>) -> Result<(), String> {
        // The page's color is under everything a backdrop shows.
        let [r, g, b, a] = self.background.to_rgba8().to_u8_array();
        let page = (a > 0).then(|| Node::Rect {
            x: 0.0,
            y: 0.0,
            width: self.width as f64,
            height: self.height as f64,
            radius: 0.0,
            radii: None,
            style: display::Style {
                fill: Some(display::Paint::Color(format!("#{r:02x}{g:02x}{b:02x}{a:02x}"))),
                stroke: None,
                stroke_width: 1.0,
                opacity: 1.0,
                cap: None,
                join: None,
                miter: None,
                dash: None,
                dash_offset: 0.0,
                even_odd: false,
                blur: 0.0,
            },
        });
        display::backdrops(nodes, page)?;
        if let Some(turned) = turned_displacements(nodes, Affine::IDENTITY) {
            *nodes = turned;
        }
        fold::fold(nodes, self.exact);
        Ok(())
    }

    /// Draws frame `nodes` (`prepare`d) into `frame_view`, waiting for the GPU to see
    /// that Vello had room enough (`verified`).
    pub fn draw(&mut self, nodes: &[Node]) -> Result<(), String> {
        self.forget_made();
        for _ in 0..8 {
            self.draw_unchecked(nodes)?;
            if self.verified()? {
                return Ok(());
            }
        }
        Err("Vello: the frame still needed more room in its working buffers after 8 tries".into())
    }

    /// Whether Vello had room enough in its working buffers for what was
    /// drawn since the last call, once the GPU has done it. Its buffers
    /// are of a set size, and a frame that needs more comes out wrong
    /// (blank, or with shapes missing): if one did, they are made as big
    /// as it was found to need, and it should be drawn again.
    pub fn verified(&mut self) -> Result<bool, String> {
        self.vello.verify(&self.gpu.device).map_err(|e| format!("Vello: {e}"))
    }

    /// Draws frame `nodes` into `frame_view`. Its GPU work is submitted
    /// before this returns; `verified` says whether it came out right.
    ///
    /// Groups with effects inside groups with effects take a round each
    /// level: the innermost layers are drawn and worked on first, and
    /// their results are drawn into the layers around them.
    pub fn draw_unchecked(&mut self, nodes: &[Node]) -> Result<(), String> {
        let mut layers = Vec::new();
        let frame = Rect::new(0.0, 0.0, self.width as f64, self.height as f64);
        self.measure(nodes, Affine::IDENTITY, frame, 0, &mut layers)?;
        let sizes: Vec<(u32, u32)> = layers.iter().filter_map(Layer::cell_size).collect();
        let mut tier = 0;
        let mut extent = (0, 0);
        if !sizes.is_empty() {
            let (i, (cells, w, h)) = TIERS
                .iter()
                .enumerate()
                .find_map(|(i, &side)| pack(&sizes, side).map(|p| (i, p)))
                .ok_or("this frame's effect layers don't fit a 4096x4096 atlas")?;
            tier = i;
            extent = (w, h);
            let mut cells = cells.into_iter();
            for l in layers.iter_mut().filter(|l| l.area.is_some()) {
                l.cell = cells.next().unwrap();
            }
            self.tier(tier);
            let largest = layers.iter().filter_map(Layer::size).fold((0, 0), |(w, h), (a, b)| (w.max(a), h.max(b)));
            self.effects.reserve(&self.gpu.device, largest)?;
        }
        let depths = layers.iter().map(|l| l.depth + 1).max().unwrap_or(0);
        let mut scenes = std::mem::take(&mut self.scenes);
        scenes.resize_with(scenes.len().max(depths + 1), Scene::new);
        for s in &mut scenes {
            s.reset();
        }
        let mut next = 0;
        // A browser blends what is at the top of the page with the page,
        // which is transparent; the background goes under it afterwards.
        let page = display::blends(nodes);
        if page {
            scenes[0].push_layer(Fill::NonZero, Mix::Normal, 1.0, Affine::IDENTITY, &frame);
        }
        let emitted = self.emit(&mut scenes, 0, nodes, Affine::IDENTITY, Affine::IDENTITY, &layers, &mut next, tier);
        if page {
            scenes[0].pop_layer();
        }
        let drawn = emitted.and_then(|()| self.render(&scenes, nodes, &layers, depths, tier, extent));
        self.scenes = scenes;
        drawn
    }

    fn render(&mut self, scenes: &[Scene], nodes: &[Node], layers: &[Layer], depths: usize, tier: usize, extent: (u32, u32)) -> Result<(), String> {
        let gpu = self.gpu.clone();
        let groups = effect_groups(nodes);
        for depth in (0..depths).rev() {
            // Layers that cover nothing (off the frame, or seen edge-on)
            // have no cell, and with none at all there is no atlas.
            if !layers.iter().any(|l| l.depth == depth && l.size().is_some()) {
                continue;
            }
            // Gradients dithered from the atlas's corner: a canvas's cell
            // starts on a multiple of 8, so its dither is from the corner
            // of its bitmap, as Chromium's.
            let params = RenderParams { base_color: Color::TRANSPARENT, width: extent.0, height: extent.1, antialiasing_method: AaConfig::Area, dither: self.exact.then_some(0) };
            let t = self.tiers[tier].as_ref().expect("allocated in draw");
            self.vello.render_to_texture(&gpu.device, &gpu.queue, &scenes[depth + 1], &t.source_view, &params).map_err(|e| format!("Vello: {e}"))?;
            for (_, l) in groups.iter().zip(layers).filter(|(_, l)| l.depth == depth) {
                match (l.size(), &l.warp, l.area) {
                    (Some(_), Some(w), Some(area)) => self.effects.warp(l.cell, w.size, (area.width() as u32, area.height() as u32), &w.matrix, w.canvas, w.nearest, w.tiled, tier)?,
                    (Some(size), None, _) => self.effects.layer(&l.effects, l.cell, size, tier, l.scale, l.linear, l.mirror)?,
                    _ => {}
                }
            }
            let mut encoder = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("effects") });
            self.effects.record(&gpu.device, &gpu.queue, &mut encoder);
            gpu.queue.submit([encoder.finish()]);
            self.vello.mark_override_image_dirty(&self.tiers[tier].as_ref().expect("allocated in draw").image);
        }
        let params = RenderParams { base_color: self.background, width: self.width, height: self.height, antialiasing_method: AaConfig::Area, dither: self.exact.then(|| raster_rows(self.height)) };
        self.vello.render_to_texture(&gpu.device, &gpu.queue, &scenes[0], &self.frame_view, &params).map_err(|e| format!("Vello: {e}"))
    }
}

/// How a style's stroke is drawn: butt caps and miter joins unless it
/// says (SVG's defaults; kurbo's are round).
pub(crate) fn stroke_of(style: &Style) -> Stroke {
    let mut s = Stroke::new(style.stroke_width);
    s = s.with_caps(match style.cap.as_deref() {
        Some("round") => Cap::Round,
        Some("square") => Cap::Square,
        _ => Cap::Butt,
    });
    s = s.with_join(match style.join.as_deref() {
        Some("round") => Join::Round,
        Some("bevel") => Join::Bevel,
        _ => Join::Miter,
    });
    if let Some(m) = style.miter {
        s = s.with_miter_limit(m);
    }
    if let Some(dash) = style.dash.as_ref().filter(|d| d.iter().any(|v| *v > 0.0)) {
        s = s.with_dashes(style.dash_offset, dash.iter().copied());
    }
    s
}

/// Cuts the layer being drawn, over `area`, to the inside of each clip.
fn cut(scene: &mut Scene, clips: &[(BezPath, Fill, Affine)], base: Affine, area: &Rect) {
    for (shape, fill, at) in clips {
        scene.push_layer(Fill::NonZero, Compose::DestIn, 1.0, base, area);
        scene.fill(*fill, *at, Color::BLACK, None, shape);
        scene.pop_layer();
    }
}

/// A group's `blend` as Vello's.
fn blend_mode(name: &str) -> Result<BlendMode, String> {
    Ok(match name {
        "normal" => Mix::Normal.into(),
        "multiply" => Mix::Multiply.into(),
        "screen" => Mix::Screen.into(),
        "overlay" => Mix::Overlay.into(),
        "darken" => Mix::Darken.into(),
        "lighten" => Mix::Lighten.into(),
        "color-dodge" => Mix::ColorDodge.into(),
        "color-burn" => Mix::ColorBurn.into(),
        "hard-light" => Mix::HardLight.into(),
        "soft-light" => Mix::SoftLight.into(),
        "difference" => Mix::Difference.into(),
        "exclusion" => Mix::Exclusion.into(),
        "hue" => Mix::Hue.into(),
        "saturation" => Mix::Saturation.into(),
        "color" => Mix::Color.into(),
        "luminosity" => Mix::Luminosity.into(),
        "plus-lighter" => Compose::PlusLighter.into(),
        "source-over" => Compose::SrcOver.into(),
        "source-in" => Compose::SrcIn.into(),
        "source-out" => Compose::SrcOut.into(),
        "source-atop" => Compose::SrcAtop.into(),
        "destination-over" => Compose::DestOver.into(),
        "destination-in" => Compose::DestIn.into(),
        "destination-out" => Compose::DestOut.into(),
        "destination-atop" => Compose::DestAtop.into(),
        "xor" => Compose::Xor.into(),
        "copy" => Compose::Copy.into(),
        "clear" => Compose::Clear.into(),
        _ => return Err(format!("unknown blend mode {name:?}")),
    })
}

/// Whether nothing of a group can show: fully transparent, or scaled to
/// nothing. The walks skip such groups, and all of them alike.
/// A group's effects, given in its own units, in the frame's pixels:
/// `t` takes its units to the frame. Filters work in the element's space
/// (Chromium's, as Skia runs them: scaled, then turned with it), so a
/// blur grows with the scale and a shadow's offset turns with the box.
fn in_frame(effects: &[Effect], t: Affine) -> Result<Vec<Effect>, String> {
    let [a, b, c, d, _, _] = t.as_coeffs();
    let (sx, sy) = (a.hypot(b), c.hypot(d));
    let s = (sx * sy).sqrt();
    // Whether the box's sides are along the frame's: upright (Some(false))
    // or on its side (Some(true)). Then a blur can have its own amount
    // each way; turned otherwise, it would be a blur along a slant.
    let along = if b.abs() <= 1e-9 * sx && c.abs() <= 1e-9 * sy {
        Some(false)
    } else if a.abs() <= 1e-9 * sx && d.abs() <= 1e-9 * sy {
        Some(true)
    } else {
        None
    };
    let even = (sx - sy).abs() <= 0.1 * sx.max(sy);
    // What has one amount of blur both ways in the frame.
    let round = effects.iter().any(|e| match e {
        Effect::Blur { radius } => *radius > 0.0 && along.is_none(),
        Effect::Glow { radius, .. } => *radius > 0.0,
        Effect::Shadow { blur, .. } => *blur > 0.0,
        Effect::BlurBy { .. } | Effect::Color { .. } | Effect::Table { .. } | Effect::Morph(_) | Effect::Displace(_) => false,
    });
    // A displacement is along the box's own sides: in the frame's only
    // where those are the frame's.
    if along != Some(false) && effects.iter().any(|e| display::displacement(e).is_some()) {
        return Err("ngm can't displace (feDisplacementMap) a box turned other than upright yet".into());
    }
    // Blurred with the mean of the two: an edge's value moves by at most
    // 0.242 Δσ/σ (at a σ from it), so scales 10% apart (each σ 5% off the
    // mean) are within 3/255 of Chromium's blur, which has one σ each
    // way: a blur a little rounder than it should be, where the look of
    // it is the same. Further apart it would show.
    if round && !even {
        return Err(format!(
            "ngm can't blur a box scaled this much more one way than the other yet ({:.3} across, {:.3} down; up to a tenth apart is drawn, \
             and any amount for a blur alone on a box that isn't turned): scale it evenly, or blur an element inside or outside the scaled one",
            sx, sy
        ));
    }
    if along.is_none() && effects.iter().any(|e| matches!(e, Effect::BlurBy { x, y } if x != y)) {
        return Err("ngm can't blur more one way than the other on a box turned other than by quarter turns yet".into());
    }
    // A morphology's box in the frame: its sides each way, on a box
    // upright or on its side; turned otherwise, the box is the frame's
    // (Chromium's turns with the element), as big as the mean scale makes it.
    let morphed = |m: Morph| match along {
        Some(false) => Morph { x: m.x * sx, y: m.y * sy, ..m },
        Some(true) => Morph { x: m.y * sy, y: m.x * sx, ..m },
        None => Morph { x: m.x * s, y: m.y * s, ..m },
    };
    // Its amounts in the frame's pixels; its map stays where it is in the
    // group, drawn with it.
    let displaced = |m: &display::Displacement| display::Displacement { x: a * m.x, y: d * m.y, ..m.clone() };
    // Each way in the frame: across, down.
    let each = |x: f64, y: f64| if along == Some(true) { Effect::BlurBy { x: y * sy, y: x * sx } } else { Effect::BlurBy { x: x * sx, y: y * sy } };
    Ok(effects
        .iter()
        .map(|e| match e {
            Effect::Blur { radius } if !even && along.is_some() => each(*radius, *radius),
            Effect::BlurBy { x, y } if x == y => Effect::Blur { radius: x * s },
            Effect::BlurBy { x, y } => each(*x, *y),
            Effect::Blur { radius } => Effect::Blur { radius: radius * s },
            Effect::Glow { radius, color, strength, morph, source } => Effect::Glow { radius: radius * s, color: color.clone(), strength: *strength, morph: morph.map(morphed), source: *source },
            Effect::Shadow { x, y, blur, color, only, cut, morph, source, inner, hard, displace } => Effect::Shadow {
                x: a * x + c * y,
                y: b * x + d * y,
                blur: blur * s,
                color: color.clone(),
                only: *only,
                cut: *cut,
                morph: morph.map(morphed),
                source: *source,
                inner: *inner,
                hard: *hard,
                displace: displace.as_ref().map(|d| Box::new(displaced(d))),
            },
            Effect::Morph(m) => Effect::Morph(morphed(*m)),
            // Its amounts in the frame's pixels; its map stays where it is
            // in the group, drawn with it.
            Effect::Displace(m) => Effect::Displace(displaced(m)),
            Effect::Color { .. } | Effect::Table { .. } => e.clone(),
        })
        .collect())
}

/// Groups displaced (feDisplacementMap) on a box turned other than
/// upright, made groups drawn flat: Skia runs a displacement in the box's
/// own axes (scaled only) and draws what it makes turned, read
/// bilinearly. So the group's effects, clip and mask go on a group inside
/// one that is drawn flat (as a group in perspective is) and warped into
/// place, its opacity and blending on that one. None when there are none.
/// The same for a turned box's backdrop: Chromium mirrors its edges in
/// the box's own axes (measured), not the frame's.
fn turned_displacements(nodes: &[Node], transform: Affine) -> Option<Vec<Node>> {
    fn displaces(g: &Group) -> bool {
        g.effects.iter().any(|e| display::displacement(e).is_some()) || (g.mirror.is_some() && !g.effects.is_empty())
    }
    fn any(nodes: &[Node]) -> bool {
        nodes.iter().any(|n| matches!(n, Node::Group(g) if displaces(g) || any(&g.children)))
    }
    if !any(nodes) {
        return None;
    }
    let mut out = Vec::with_capacity(nodes.len());
    for n in nodes {
        let Node::Group(g) = n else {
            out.push(n.clone());
            continue;
        };
        let t = transform * g.transform();
        let [_, b, c, ..] = t.as_coeffs();
        if displaces(g) && !g.flat() && (b.abs() > 1e-9 || c.abs() > 1e-9) {
            // Inside, it is upright: what it holds needs nothing more.
            let mut inner = g.clone();
            (inner.x, inner.y, inner.rotate, inner.scale, inner.origin_x, inner.origin_y, inner.matrix) = (0.0, 0.0, 0.0, 1.0, 0.0, 0.0, None);
            (inner.opacity, inner.blend, inner.isolate) = (1.0, None, false);
            let mut outer = Group::of(vec![Node::Group(inner)]);
            outer.matrix = Some(g.transform().as_coeffs());
            outer.project = Some(IDENTITY3);
            (outer.opacity, outer.blend, outer.isolate) = (g.opacity, g.blend.clone(), g.isolate);
            out.push(Node::Group(outer));
        } else {
            let mut g = g.clone();
            // What is drawn flat is drawn in its own axes.
            let inside = if g.flat() { Affine::IDENTITY } else { t };
            if let Some(children) = turned_displacements(&g.children, inside) {
                g.children = children;
            }
            out.push(Node::Group(g));
        }
    }
    Some(out)
}

fn hidden(g: &Group) -> bool {
    g.opacity <= 0.0 || g.transform().determinant().abs() < 1e-12
}

/// How many groups with effects or in perspective `nodes` hold, at any
/// depth.
fn count_layers(nodes: &[Node]) -> usize {
    nodes
        .iter()
        .map(|n| match n {
            Node::Group(g) => usize::from(!g.effects.is_empty() || g.flat()) + count_layers(&g.children) + g.mask.as_deref().map_or(0, count_layers),
            _ => 0,
        })
        .sum()
}

/// A clip's outline, and the fill rule that makes it one: a group with an
/// `exclude` clip draws everywhere but inside the shape; everywhere means
/// `reach`, what the group's content covers in its own units.
/// What a clip does to what a group draws (within `area` in the frame,
/// the group placed by `t`, the frame by `base` in the scene).
enum Needed {
    /// Nothing: every pixel the content touches is wholly inside it.
    No,
    /// It hides all of it.
    Nothing,
    /// It cuts the content: as this part of its box (in the group's
    /// units), which makes the same pixels.
    Within(Rect),
    Yes,
}

fn needed(c: &Clip, area: Rect, t: Affine, base: Affine) -> Needed {
    if c.exclude || c.path.is_some() {
        return Needed::Yes;
    }
    // A pixel of the scene in the frame's units, for a cell drawn smaller.
    let k = base.as_coeffs();
    let px = 1.0 / k[0].hypot(k[1]).min(k[2].hypot(k[3])).clamp(1e-6, 1.0);
    let inv = t.inverse();
    let rect = Rect::new(c.x, c.y, c.x + c.width, c.y + c.height);
    // The pixels the content touches, in the group's units.
    let touched = inv.transform_rect_bbox(area.inflate(px, px));
    let r = c.radii.iter().copied().fold(0.0, f64::max);
    if rect.inset(-r).contains_rect(touched) {
        return Needed::No;
    }
    if r > 0.0 {
        return Needed::Yes;
    }
    let kept = rect.intersect(inv.transform_rect_bbox(area.inflate(2.0 * px, 2.0 * px)));
    if kept.width() <= 0.0 || kept.height() <= 0.0 {
        return Needed::Nothing;
    }
    Needed::Within(kept)
}

fn clip_shape(c: &Clip, reach: Option<Rect>) -> (BezPath, Fill) {
    if let Some(d) = &c.path {
        // Checked when the clip was made.
        let path = display::path(d).map_or_else(|_| BezPath::new(), |p| p.path.clone());
        return (path, if c.even_odd { Fill::EvenOdd } else { Fill::NonZero });
    }
    let [tl, tr, br, bl] = c.radii;
    let rect = Rect::new(c.x, c.y, c.x + c.width, c.y + c.height);
    let inner = RoundedRect::from_rect(rect, RoundedRectRadii::new(tl, tr, br, bl));
    if !c.exclude {
        return (inner.to_path(0.1), Fill::NonZero);
    }
    let outer = reach.map_or(Rect::new(-1e5, -1e5, 1e5, 1e5), |r| r.union(rect).inflate(2.0, 2.0));
    let mut path = outer.to_path(0.1);
    path.extend(inner.path_elements(0.1));
    (path, Fill::EvenOdd)
}

/// Every group with effects or in perspective, in drawing order, a group
/// before those inside it (the order `measure` finds them).
fn effect_groups(nodes: &[Node]) -> Vec<&Group> {
    let mut out = Vec::new();
    fn walk<'a>(nodes: &'a [Node], out: &mut Vec<&'a Group>) {
        for node in nodes {
            if let Node::Group(g) = node {
                if hidden(g) {
                    continue;
                }
                if !g.effects.is_empty() || g.flat() {
                    out.push(g);
                }
                walk(&g.children, out);
                if let Some(mask) = &g.mask {
                    walk(mask, out);
                }
            }
        }
    }
    walk(nodes, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::{halved, in_frame, needed, pack, raster_rows, scaled, Affine, Arc, Blob, Clip, Effect, ImageAlphaType, ImageData, ImageFormat, Needed, Rect};

    #[test]
    fn canvas_uploads_are_made_as_cc_makes_them() {
        // 1px stripes, black first, 4 by 2.
        let px: Vec<u8> = (0..8).flat_map(|i| if i % 2 == 0 { [0, 0, 0, 255] } else { [255, 255, 255, 255] }).collect();
        let image = ImageData { data: Blob::new(Arc::new(px)), format: ImageFormat::Rgba8, alpha_type: ImageAlphaType::Alpha, width: 4, height: 2 };
        let row = |d: &ImageData| d.data.data().chunks(4).map(|p| p[0]).collect::<Vec<_>>();
        // Bilinearly: gray, rounded up (Chromium's 128); Skia's mipmaps round down.
        assert_eq!(row(&scaled(&image, 1, false)), [128, 128]);
        assert_eq!(row(&halved(&image)), [127, 127]);
        // Nearest: the even columns.
        assert_eq!(row(&scaled(&image, 1, true)), [0, 0]);
        // Sides rounded up: 4 by 2 halved twice is 1 by 1.
        let twice = scaled(&image, 2, false);
        assert_eq!((twice.width, twice.height), (1, 1));
    }

    #[test]
    fn clips_only_where_they_cut() {
        let clip = |x: f64, y: f64, w: f64, h: f64| Clip { x, y, width: w, height: h, radii: [0.0; 4], exclude: false, path: None, even_odd: false };
        let frame = clip(0.0, 0.0, 1920.0, 1080.0);
        let at = Affine::translate((100.0, 50.0));
        let one = Affine::IDENTITY;
        // A box well inside the frame needs no clip.
        assert!(matches!(needed(&frame, Rect::new(200.0, 200.0, 300.0, 240.0), one, one), Needed::No));
        // One a pixel from the edge does (its edge pixel is partly out).
        assert!(matches!(needed(&frame, Rect::new(0.5, 200.0, 300.0, 240.0), one, one), Needed::Within(_)));
        // Cut down to what the content reaches, in the group's units.
        let Needed::Within(r) = needed(&clip(0.0, 0.0, 400.0, 400.0), Rect::new(450.0, 100.0, 600.0, 200.0), at, one) else { panic!() };
        assert_eq!((r.x0, r.y0, r.x1, r.y1), (348.0, 48.0, 400.0, 152.0));
        // Nothing of it in the clip: nothing to draw.
        assert!(matches!(needed(&clip(0.0, 0.0, 100.0, 100.0), Rect::new(500.0, 500.0, 600.0, 600.0), one, one), Needed::Nothing));
        // Round corners are kept whole, unless clear of the content.
        let round = Clip { radii: [20.0; 4], ..clip(0.0, 0.0, 400.0, 400.0) };
        assert!(matches!(needed(&round, Rect::new(5.0, 5.0, 100.0, 100.0), one, one), Needed::Yes));
        assert!(matches!(needed(&round, Rect::new(30.0, 30.0, 100.0, 100.0), one, one), Needed::No));
        // In a cell drawn at a quarter size, a pixel there is 4 of the frame's.
        assert!(matches!(needed(&frame, Rect::new(2.0, 200.0, 300.0, 240.0), one, Affine::scale(0.25)), Needed::Within(_)));
    }

    #[test]
    fn effects_scale_and_turn_with_their_group() {
        let e = [Effect::Blur { radius: 8.0 }, Effect::Shadow { x: 6.0, y: 0.0, blur: 4.0, color: "#fff".into(), only: false, cut: false, morph: None, source: false, inner: false, hard: false, displace: None }];
        let out = in_frame(&e, Affine::scale(2.0)).unwrap();
        assert!(matches!(out[0], Effect::Blur { radius } if radius == 16.0));
        assert!(matches!(out[1], Effect::Shadow { x, y, blur, .. } if x == 12.0 && y == 0.0 && blur == 8.0));
        // Turned a quarter: the shadow's offset turns too.
        let out = in_frame(&e, Affine::rotate(std::f64::consts::FRAC_PI_2)).unwrap();
        assert!(matches!(out[1], Effect::Shadow { x, y, .. } if x.abs() < 1e-9 && (y - 6.0).abs() < 1e-9));
        // A shadow under an uneven scale can't be drawn yet; scales up to
        // a tenth apart are blurred with their mean.
        assert!(in_frame(&e, Affine::scale_non_uniform(2.0, 1.0)).is_err());
        assert!(in_frame(&e, Affine::scale_non_uniform(1.0, 0.88)).is_err());
        let out = in_frame(&e, Affine::scale_non_uniform(0.808, 0.831)).unwrap();
        assert!(matches!(out[0], Effect::Blur { radius } if (radius - 8.0 * (0.808f64 * 0.831).sqrt()).abs() < 1e-9));
        // A blur alone has its own amount each way, on a box that is
        // upright or on its side.
        let blur = [Effect::Blur { radius: 8.0 }];
        let out = in_frame(&blur, Affine::scale_non_uniform(2.0, 1.0)).unwrap();
        assert!(matches!(out[0], Effect::BlurBy { x, y } if x == 16.0 && y == 8.0));
        let down = [Effect::BlurBy { x: 0.0, y: 6.0 }];
        let out = in_frame(&down, Affine::scale_non_uniform(1.25, 0.5)).unwrap();
        assert!(matches!(out[0], Effect::BlurBy { x, y } if x == 0.0 && y == 3.0));
        let out = in_frame(&down, Affine::rotate(std::f64::consts::FRAC_PI_2) * Affine::scale(2.0)).unwrap();
        assert!(matches!(out[0], Effect::BlurBy { x, y } if x == 12.0 && y == 0.0));
        // Turned otherwise, only where it is the same both ways.
        assert!(in_frame(&down, Affine::rotate(0.5)).unwrap_err().contains("quarter turns"));
        assert!(in_frame(&blur, Affine::rotate(0.5) * Affine::scale_non_uniform(2.0, 1.0)).is_err());
        let out = in_frame(&[Effect::BlurBy { x: 4.0, y: 4.0 }], Affine::rotate(0.5) * Affine::scale(2.0)).unwrap();
        assert!(matches!(out[0], Effect::Blur { radius } if (radius - 8.0).abs() < 1e-9));
    }

    #[test]
    fn packs_in_shelves() {
        let (cells, w, h) = pack(&[(600, 400), (600, 300), (600, 100)], 1024).unwrap();
        assert_eq!(cells, vec![(0, 0), (0, 408), (0, 712)]);
        assert_eq!((w, h), (600, 812));
        assert!(pack(&[(600, 600), (600, 600)], 1024).is_none());
        let (cells, _, _) = pack(&[(13, 5), (7, 5)], 1024).unwrap();
        assert_eq!(cells, vec![(0, 0), (16, 0)]);
    }

    #[test]
    fn raster_tiles_are_as_tall_as_chromiums() {
        // Measured from where the dither starts again in Remotion's render.
        for (height, rows) in [(720, 256), (1080, 288), (1152, 320), (1200, 320), (1920, 512), (2160, 544)] {
            assert_eq!(raster_rows(height), rows, "{height}");
        }
    }
}

