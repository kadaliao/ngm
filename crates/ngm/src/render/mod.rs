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
pub mod output;

use vello::kurbo::{Affine, BezPath, Circle, Point, Rect, RoundedRect, Shape, Stroke};
use vello::peniko::{Brush, Color, ColorStop, Fill, Gradient, ImageAlphaType, ImageBrush, ImageData, ImageFormat, Mix};
use vello::{AaConfig, AaSupport, RenderParams, Renderer, RendererOptions, Scene, wgpu};

use crate::display::{self, Effect, Group, Meta, Node, Paint, Style};
use crate::gpu::Gpu;
use crate::text::Text;
use effects::{Effects, Tex};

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

/// A group with effects, as the first walk found it.
struct Layer {
    /// The pixels it covers in the frame, effects' reach included; None
    /// when nothing of it can be seen.
    area: Option<Rect>,
    /// How much smaller than the frame it is drawn (`effects::prescale`).
    scale: u32,
    cell: (u32, u32),
}

impl Layer {
    /// Its size in the atlases.
    fn size(&self) -> Option<(u32, u32)> {
        let s = self.scale as f64;
        self.area.map(|a| ((a.width() / s).ceil() as u32, (a.height() / s).ceil() as u32))
    }
}

pub struct Painter {
    pub gpu: Gpu,
    vello: Renderer,
    pub text: Text,
    effects: Effects,
    width: u32,
    height: u32,
    background: Color,
    _frame: wgpu::Texture,
    pub frame_view: wgpu::TextureView,
    tiers: Vec<Option<Tier>>,
    main: Scene,
    atlas: Scene,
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
        stops.iter().map(|(offset, c)| Ok(ColorStop::from((*offset as f32, display::color(c)?)))).collect()
    };
    let brush: Brush = match paint {
        Paint::Color(c) => display::color(c)?.into(),
        Paint::Linear { linear: [x0, y0, x1, y1], stops: s } => Gradient::new_linear((*x0, *y0), (*x1, *y1)).with_stops(stops(s)?.as_slice()).into(),
        Paint::Radial { radial: [cx, cy, r], stops: s } => Gradient::new_radial((*cx, *cy), *r as f32).with_stops(stops(s)?.as_slice()).into(),
    };
    Ok(if opacity < 1.0 { brush.multiply_alpha(opacity.max(0.0) as f32) } else { brush })
}

/// Shelf packing in order; the cells and the extent used, or None when the
/// sizes don't fit `side` by `side`.
fn pack(sizes: &[(u32, u32)], side: u32) -> Option<(Vec<(u32, u32)>, u32, u32)> {
    let (mut x, mut y, mut shelf, mut used_w) = (0u32, 0u32, 0u32, 0u32);
    let mut cells = Vec::with_capacity(sizes.len());
    for &(w, h) in sizes {
        if w > side {
            return None;
        }
        if x + w > side {
            (x, y, shelf) = (0, y + shelf + GAP, 0);
        }
        cells.push((x, y));
        used_w = used_w.max(x + w);
        shelf = shelf.max(h);
        x += w + GAP;
    }
    let used_h = y + shelf;
    (used_h <= side).then_some((cells, used_w, used_h))
}

impl Painter {
    pub fn new(gpu: Gpu, meta: &Meta) -> Result<Painter, String> {
        let vello = Renderer::new(
            &gpu.device,
            RendererOptions { use_cpu: false, antialiasing_support: AaSupport::area_only(), num_init_threads: std::num::NonZeroUsize::new(1), pipeline_cache: None },
        )
        .map_err(|e| format!("Vello: {e}"))?;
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
            background: background.with_alpha(1.0),
            _frame: frame,
            frame_view,
            tiers: TIERS.iter().map(|_| None).collect(),
            main: Scene::new(),
            atlas: Scene::new(),
        })
    }

    /// The box `nodes` cover in the frame, under `transform`.
    fn bounds(&mut self, nodes: &[Node], transform: Affine) -> Result<Option<Rect>, String> {
        let mut out: Option<Rect> = None;
        let mut add = |r: Rect| out = Some(out.map_or(r, |o| o.union(r)));
        for node in nodes {
            let pad = |s: &Style| if s.stroke.is_some() { s.stroke_width / 2.0 } else { 0.0 };
            match node {
                Node::Rect { x, y, width, height, style, .. } => add(transform.transform_rect_bbox(Rect::new(*x, *y, x + width, y + height).inflate(pad(style), pad(style)))),
                Node::Circle { cx, cy, r, style } => add(transform.transform_rect_bbox(Circle::new((*cx, *cy), *r).bounding_box().inflate(pad(style), pad(style)))),
                Node::Path { d, style } => {
                    let path = BezPath::from_svg(d).map_err(|e| format!("path {d:?}: {e}"))?;
                    add((transform * path).bounding_box().inflate(pad(style) * transform.as_coeffs()[0].abs().max(1.0), pad(style)));
                }
                Node::Text(t) => add(transform.transform_rect_bbox(self.text.bounds(t))),
                Node::Group(g) => {
                    if !g.effects.is_empty() {
                        return Err("an effect group inside another isn't supported yet".into());
                    }
                    if let Some(r) = self.bounds(&g.children, transform * g.transform())? {
                        add(r);
                    }
                }
            }
        }
        Ok(out)
    }

    /// First walk: the area of every group with effects, in drawing order.
    fn measure(&mut self, nodes: &[Node], transform: Affine, out: &mut Vec<Layer>) -> Result<(), String> {
        for node in nodes {
            let Node::Group(g) = node else { continue };
            let t = transform * g.transform();
            if g.effects.is_empty() {
                self.measure(&g.children, t, out)?;
                continue;
            }
            let reach: f64 = g.effects.iter().map(Effect::reach).sum::<f64>().ceil();
            let visible = Rect::new(-reach, -reach, self.width as f64 + reach, self.height as f64 + reach);
            let area = self.bounds(&g.children, t)?.map(|b| b.inflate(reach, reach).intersect(visible).expand()).filter(|r| r.width() >= 1.0 && r.height() >= 1.0);
            out.push(Layer { area, scale: effects::prescale(&g.effects), cell: (0, 0) });
        }
        Ok(())
    }

    fn shape(&mut self, scene: &mut Scene, node: &Node, transform: Affine) -> Result<(), String> {
        let draw = |scene: &mut Scene, shape: &dyn Fn(&mut Scene, Option<&Brush>, Option<(&Brush, f64)>), style: &Style| -> Result<(), String> {
            let fill = style.fill.as_ref().map(|p| brush(p, style.opacity)).transpose()?;
            let stroke = style.stroke.as_ref().map(|p| brush(p, style.opacity)).transpose()?;
            shape(scene, fill.as_ref(), stroke.as_ref().map(|b| (b, style.stroke_width)));
            Ok(())
        };
        fn paint(scene: &mut Scene, transform: Affine, shape: &impl Shape, fill: Option<&Brush>, stroke: Option<(&Brush, f64)>) {
            if let Some(b) = fill {
                scene.fill(Fill::NonZero, transform, b, None, shape);
            }
            if let Some((b, w)) = stroke {
                scene.stroke(&Stroke::new(w), transform, b, None, shape);
            }
        }
        match node {
            Node::Rect { x, y, width, height, radius, style } => {
                let rect = Rect::new(*x, *y, x + width, y + height);
                if *radius > 0.0 {
                    let r = RoundedRect::from_rect(rect, *radius);
                    draw(scene, &|s, f, k| paint(s, transform, &r, f, k), style)
                } else {
                    draw(scene, &|s, f, k| paint(s, transform, &rect, f, k), style)
                }
            }
            Node::Circle { cx, cy, r, style } => {
                let c = Circle::new(Point::new(*cx, *cy), *r);
                draw(scene, &|s, f, k| paint(s, transform, &c, f, k), style)
            }
            Node::Path { d, style } => {
                let p = BezPath::from_svg(d).map_err(|e| format!("path {d:?}: {e}"))?;
                draw(scene, &|s, f, k| paint(s, transform, &p, f, k), style)
            }
            Node::Text(t) => {
                let color = display::color(t.color.as_deref().unwrap_or("white"))?;
                let color = color.multiply_alpha(t.opacity.clamp(0.0, 1.0) as f32);
                self.text.draw(scene, t, transform, color);
                Ok(())
            }
            Node::Group(_) => unreachable!("groups are walked, not drawn"),
        }
    }

    /// Second walk: content into `scene`; the children of groups with
    /// effects into the source atlas, and their results back into `scene`.
    fn emit(&mut self, scene: &mut Scene, nodes: &[Node], transform: Affine, layers: &[Layer], next: &mut usize, tier: usize) -> Result<(), String> {
        for node in nodes {
            let Node::Group(g) = node else {
                self.shape(scene, node, transform)?;
                continue;
            };
            let t = transform * g.transform();
            let faded = g.opacity < 1.0;
            let whole = Rect::new(0.0, 0.0, self.width as f64, self.height as f64);
            if g.effects.is_empty() {
                if faded {
                    scene.push_layer(Fill::NonZero, Mix::Normal, g.opacity.max(0.0) as f32, Affine::IDENTITY, &whole);
                }
                self.emit(scene, &g.children, t, layers, next, tier)?;
                if faded {
                    scene.pop_layer();
                }
                continue;
            }
            let layer = &layers[*next];
            *next += 1;
            let Some(area) = layer.area else { continue };
            let (cx, cy) = (layer.cell.0 as f64, layer.cell.1 as f64);
            let s = layer.scale as f64;
            // The children, moved so the layer's area starts at its cell, and
            // made smaller when the layer is drawn smaller.
            let into_cell = Affine::translate((cx, cy)) * Affine::scale(1.0 / s) * Affine::translate((-area.x0, -area.y0)) * t;
            let mut atlas = std::mem::take(&mut self.atlas);
            let drawn = self.draw_children(&mut atlas, &g.children, into_cell);
            self.atlas = atlas;
            drawn?;
            if faded {
                scene.push_layer(Fill::NonZero, Mix::Normal, g.opacity.max(0.0) as f32, Affine::IDENTITY, &area);
            }
            let image = ImageBrush::new(self.tiers[tier].as_ref().expect("the tier is allocated before drawing").image.clone());
            let from_cell = Affine::translate((area.x0, area.y0)) * Affine::scale(s) * Affine::translate((-cx, -cy));
            scene.fill(Fill::NonZero, Affine::IDENTITY, &image, Some(from_cell), &area);
            if faded {
                scene.pop_layer();
            }
        }
        Ok(())
    }

    fn draw_children(&mut self, scene: &mut Scene, nodes: &[Node], transform: Affine) -> Result<(), String> {
        let mut none = 0;
        self.emit(scene, nodes, transform, &[], &mut none, 0)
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

    /// Draws frame `nodes` into `frame_view`. Its GPU work is submitted
    /// before this returns.
    pub fn draw(&mut self, nodes: &[Node]) -> Result<(), String> {
        let mut layers = Vec::new();
        self.measure(nodes, Affine::IDENTITY, &mut layers)?;
        let sizes: Vec<(u32, u32)> = layers.iter().filter_map(Layer::size).collect();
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
            let largest = sizes.iter().fold((0, 0), |(w, h), &(a, b)| (w.max(a), h.max(b)));
            self.effects.reserve(&self.gpu.device, largest)?;
        }
        self.atlas.reset();
        let mut main = std::mem::take(&mut self.main);
        main.reset();
        let mut next = 0;
        let emitted = self.emit(&mut main, nodes, Affine::IDENTITY, &layers, &mut next, tier);
        self.main = main;
        emitted?;

        let gpu = self.gpu.clone();
        if !sizes.is_empty() {
            let params = RenderParams { base_color: Color::TRANSPARENT, width: extent.0, height: extent.1, antialiasing_method: AaConfig::Area };
            let t = self.tiers[tier].as_ref().expect("allocated above");
            self.vello.render_to_texture(&gpu.device, &gpu.queue, &self.atlas, &t.source_view, &params).map_err(|e| format!("Vello: {e}"))?;
            for (g, l) in effect_groups(nodes).into_iter().zip(&layers) {
                if let Some(size) = l.size() {
                    self.effects.layer(&g.effects, l.cell, size, tier, l.scale)?;
                }
            }
            let mut encoder = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("effects") });
            self.effects.record(&gpu.device, &gpu.queue, &mut encoder);
            gpu.queue.submit([encoder.finish()]);
            self.vello.mark_override_image_dirty(&self.tiers[tier].as_ref().expect("allocated above").image);
        }
        let params = RenderParams { base_color: self.background, width: self.width, height: self.height, antialiasing_method: AaConfig::Area };
        self.vello.render_to_texture(&gpu.device, &gpu.queue, &self.main, &self.frame_view, &params).map_err(|e| format!("Vello: {e}"))
    }
}

/// Every group with effects, in drawing order (the order `measure` finds them).
fn effect_groups(nodes: &[Node]) -> Vec<&Group> {
    let mut out = Vec::new();
    fn walk<'a>(nodes: &'a [Node], out: &mut Vec<&'a Group>) {
        for node in nodes {
            if let Node::Group(g) = node {
                if g.effects.is_empty() {
                    walk(&g.children, out);
                } else {
                    out.push(g);
                }
            }
        }
    }
    walk(nodes, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::pack;

    #[test]
    fn packs_in_shelves() {
        let (cells, w, h) = pack(&[(600, 400), (600, 300), (600, 100)], 1024).unwrap();
        assert_eq!(cells, vec![(0, 0), (0, 402), (0, 704)]);
        assert_eq!((w, h), (600, 804));
        assert!(pack(&[(600, 600), (600, 600)], 1024).is_none());
    }
}

