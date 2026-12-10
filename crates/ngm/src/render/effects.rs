//! Runs a layer's effects on the GPU: the kernels in `effects.wgsl`, on
//! scratch textures shared by every layer of a drawer.

use std::collections::HashMap;

use vello::peniko::Color;
use vello::wgpu;

use crate::display::{Effect, Morph};

const WGSL: &str = include_str!("effects.wgsl");
/// Bytes per uniform record: one per dispatch, at an offset every backend
/// accepts for dynamic offsets.
const RECORD: u64 = 256;
const RECORDS: u64 = 4096;
/// Bytes of tables (`Effect::Table`'s, 1 KiB each) the buffer starts with;
/// it grows when a frame has more.
const TABLES: u64 = 64 * 1024;
/// The most a blur is reduced: by 16 in each direction.
const LEVELS: usize = 4;
/// Reduce only while this much sigma (in reduced texels) is left; at 3 the
/// result stays within 2/255 of a full-size gaussian.
const MIN_LOW_SIGMA: f64 = 3.0;

/// Names a texture the kernels read or write.
#[derive(Clone, Copy, Hash, PartialEq, Eq, Debug)]
pub enum Tex {
    /// Vello's render of every layer's content, one per atlas size.
    Source(usize),
    A,
    B,
    /// Full-size blur result and its temporary, when a blur isn't reduced.
    Full,
    FullTmp,
    /// Reduced by 2^(n+1), and its temporary.
    Level(usize),
    LevelTmp(usize),
    /// A result atlas Vello draws from.
    Result(usize),
}

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
enum Kernel {
    Load,
    Down,
    Blur,
    /// One axis of a morphology (feMorphology).
    Morph,
    Composite,
    CompositeFinal,
    /// Projects a flat drawing into the result atlas (8-bit, like
    /// CompositeFinal).
    Warp,
}

struct Dispatch {
    kernel: Kernel,
    src: Tex,
    aux: Tex,
    dst: Tex,
    groups: (u32, u32),
    record: u32,
}

pub struct Effects {
    /// Made when a frame first needs them: each is a compile of the whole
    /// of effects.wgsl (seven took 30 ms), and most frames need none.
    pipelines: HashMap<Kernel, wgpu::ComputePipeline>,
    /// effects.wgsl compiled for half floats (false) and 8 bits (true).
    modules: HashMap<bool, wgpu::ShaderModule>,
    layout_f16: wgpu::BindGroupLayout,
    layout_u8: wgpu::BindGroupLayout,
    uniforms: wgpu::Buffer,
    /// The frame's tables, four of 256 bytes for each table effect.
    tables: wgpu::Buffer,
    table_words: Vec<u32>,
    views: HashMap<Tex, wgpu::TextureView>,
    binds: HashMap<(Kernel, Tex, Tex, Tex), wgpu::BindGroup>,
    /// The largest layer supported.
    pub max_size: (u32, u32),
    /// The largest layer the scratch textures hold now; they grow on demand.
    capacity: (u32, u32),
    records: Vec<u8>,
    dispatches: Vec<Dispatch>,
}

fn layout(device: &wgpu::Device, format: wgpu::TextureFormat) -> wgpu::BindGroupLayout {
    let texture = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("effects"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: wgpu::BufferSize::new(96),
                },
                count: None,
            },
            texture(1),
            texture(2),
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::StorageTexture { access: wgpu::StorageTextureAccess::WriteOnly, format, view_dimension: wgpu::TextureViewDimension::D2 },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 4,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: true }, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            },
        ],
    })
}

fn scratch(device: &wgpu::Device, label: &str, w: u32, h: u32) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d { width: w.max(1), height: h.max(1), depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::STORAGE_BINDING,
            view_formats: &[],
        })
        .create_view(&Default::default())
}

/// How far to reduce a blur of `sigma` pixels: a power of two up to 16.
fn factor_for(sigma: f64) -> u32 {
    let mut d = 1;
    while (d as usize) < (1 << LEVELS) && sigma / (2 * d) as f64 >= MIN_LOW_SIGMA {
        d *= 2;
    }
    d
}

/// How much smaller a layer with `effects` can be drawn in the first place:
/// 1, 2 or 4. Only a layer that is just blurred qualifies, or one that is
/// a shadow alone (an inset shadow, a text shadow): its picture is the
/// blur alone, and a strong blur has no detail a smaller drawing would
/// lose (Vello's area coverage makes the smaller drawing a box filter of
/// the full one). Layers with shadows or glows under their content show
/// it sharp, so they are drawn at full size.
pub fn prescale(effects: &[Effect]) -> u32 {
    let radius = match effects {
        [Effect::Blur { radius }] => radius,
        [Effect::Shadow { blur, only: true, morph: None, .. }] => blur,
        _ => return 1,
    };
    let sigma = radius / 2.0;
    let mut s = 1;
    while s < 4 && sigma / (2 * s) as f64 >= 2.0 * MIN_LOW_SIGMA {
        s *= 2;
    }
    s
}

fn table_buffer(device: &wgpu::Device, size: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor { label: Some("effect tables"), size, usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false })
}

fn straight(c: Color) -> [f32; 4] {
    c.components
}

impl Effects {
    /// Effects on layers up to `max_size`. Scratch textures are allocated
    /// by `reserve`, the atlases attached with `attach`.
    pub fn new(device: &wgpu::Device, max_size: (u32, u32)) -> Effects {
        let layout_f16 = layout(device, wgpu::TextureFormat::Rgba16Float);
        let layout_u8 = layout(device, wgpu::TextureFormat::Rgba8Unorm);
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("effect uniforms"),
            size: RECORD * RECORDS,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Effects {
            pipelines: HashMap::new(),
            modules: HashMap::new(),
            layout_f16,
            layout_u8,
            uniforms,
            tables: table_buffer(device, TABLES),
            table_words: Vec::new(),
            views: HashMap::new(),
            binds: HashMap::new(),
            max_size,
            capacity: (0, 0),
            records: Vec::new(),
            dispatches: Vec::new(),
        }
    }

    /// Makes `kernel`'s pipeline if it isn't made.
    fn pipeline(&mut self, device: &wgpu::Device, kernel: Kernel) {
        if self.pipelines.contains_key(&kernel) {
            return;
        }
        // The kernels writing the frame's atlas write 8 bits; the rest
        // work in half floats.
        let last = matches!(kernel, Kernel::CompositeFinal | Kernel::Warp);
        let module = self.modules.entry(last).or_insert_with(|| {
            let format = if last { "rgba8unorm" } else { "rgba16float" };
            let source = format!("const FINAL = {last};\n{}", WGSL.replace("<DST,", &format!("<{format},")));
            device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("effects"), source: wgpu::ShaderSource::Wgsl(source.into()) })
        });
        let entry = match kernel {
            Kernel::Load => "load_layer",
            Kernel::Down => "down",
            Kernel::Blur => "blur",
            Kernel::Morph => "morph",
            Kernel::Composite | Kernel::CompositeFinal => "composite",
            Kernel::Warp => "warp",
        };
        let layout = if last { &self.layout_u8 } else { &self.layout_f16 };
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some(entry), bind_group_layouts: &[Some(layout)], immediate_size: 0 });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some(entry),
            layout: Some(&pipeline_layout),
            module,
            entry_point: Some(entry),
            compilation_options: Default::default(),
            cache: None,
        });
        self.pipelines.insert(kernel, pipeline);
    }

    /// The largest layer effects are run on.
    pub fn max_size(&self) -> (u32, u32) {
        self.max_size
    }

    /// Uses `view` as `tex` (a source or result atlas) from now on.
    pub fn attach(&mut self, tex: Tex, view: wgpu::TextureView) {
        self.views.insert(tex, view);
        self.binds.clear();
    }

    /// Makes the scratch textures hold layers up to `size`. They start
    /// empty and grow in steps of 256 pixels, so a composition pays only
    /// for the largest layer it has.
    pub fn reserve(&mut self, device: &wgpu::Device, size: (u32, u32)) -> Result<(), String> {
        if size.0 > self.max_size.0 || size.1 > self.max_size.1 {
            return Err(format!("an effect layer of {}x{} is larger than the {}x{} supported", size.0, size.1, self.max_size.0, self.max_size.1));
        }
        if size.0 <= self.capacity.0 && size.1 <= self.capacity.1 {
            return Ok(());
        }
        let grow = |want: u32, have: u32, max: u32| want.next_multiple_of(256).max(have).min(max);
        let (w, h) = (grow(size.0, self.capacity.0, self.max_size.0), grow(size.1, self.capacity.1, self.max_size.1));
        for t in [Tex::A, Tex::B, Tex::Full, Tex::FullTmp] {
            self.views.insert(t, scratch(device, "effect scratch", w, h));
        }
        for n in 0..LEVELS {
            let d = 2u32 << n;
            self.views.insert(Tex::Level(n), scratch(device, "effect level", w.div_ceil(d), h.div_ceil(d)));
            self.views.insert(Tex::LevelTmp(n), scratch(device, "effect level", w.div_ceil(d), h.div_ceil(d)));
        }
        self.capacity = (w, h);
        self.binds.clear();
        Ok(())
    }

    /// Queues a morphology of `from` (a layer `w` by `h`) into `Tex::Full`:
    /// across into `FullTmp`, then down. Its box in whole pixels, as Skia
    /// rounds it, at most 256 each way.
    fn morph(&mut self, from: Tex, m: Morph, w: f32, h: f32) -> Result<Tex, String> {
        let pixels = |r: f64| (r.max(0.0) + 0.5).floor().min(256.0) as f32;
        let dilate = if m.dilate { 1.0 } else { 0.0 };
        let zero = [0.0; 4];
        self.push(Kernel::Morph, from, from, Tex::FullTmp, [[w, h, w, h], zero, zero, [pixels(m.x), 0.0, dilate, 0.0], zero, zero])?;
        self.push(Kernel::Morph, Tex::FullTmp, Tex::FullTmp, Tex::Full, [[w, h, w, h], zero, zero, [pixels(m.y), 1.0, dilate, 0.0], zero, zero])?;
        Ok(Tex::Full)
    }

    fn push(&mut self, kernel: Kernel, src: Tex, aux: Tex, dst: Tex, k: [[f32; 4]; 6]) -> Result<(), String> {
        let record = (self.records.len() as u64 / RECORD) as u32;
        if record as u64 >= RECORDS {
            return Err("too many effect passes in one frame".into());
        }
        let mut bytes = [0u8; RECORD as usize];
        for (i, v) in k.iter().flatten().enumerate() {
            bytes[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
        self.records.extend_from_slice(&bytes);
        let groups = ((k[0][0] as u32).div_ceil(16), (k[0][1] as u32).div_ceil(16));
        self.dispatches.push(Dispatch { kernel, src, aux, dst, groups, record });
        Ok(())
    }

    /// Queues the effects of a layer `w` by `h` whose content is at `source`
    /// in the source atlas, drawn `scale` times smaller than the frame (see
    /// `prescale`); its result goes to the same place in result atlas
    /// `result`, to be drawn back `scale` times larger.
    /// `linear`: the effects work on linear values (an SVG filter's), not
    /// on sRGB-encoded ones (CSS's, as in Chromium).
    /// `mirror`: the content past this rectangle (in texels from the
    /// cell's corner) is read as what is inside it, mirrored.
    pub fn layer(&mut self, effects: &[Effect], source: (u32, u32), size: (u32, u32), result: usize, scale: u32, linear: bool, mirror: Option<[f32; 4]>) -> Result<(), String> {
        let lin = if linear { 16.0 } else { 0.0 };
        let (w, h) = (size.0 as f32, size.1 as f32);
        if size.0 > self.capacity.0 || size.1 > self.capacity.1 {
            return Err(format!("an effect layer of {}x{} needs `reserve` first", size.0, size.1));
        }
        let (sx, sy) = (source.0 as f32, source.1 as f32);
        let zero = [0.0; 4];
        let (mirrored, inside) = match mirror {
            Some(m) => (1.0, m),
            None => (0.0, zero),
        };
        self.push(Kernel::Load, Tex::Source(result), Tex::Source(result), Tex::A, [[w, h, w, h], [sx, sy, 0.0, 0.0], inside, [0.0, mirrored, 0.0, lin], zero, zero])?;
        let (mut cur, mut other) = (Tex::A, Tex::B);
        for (i, effect) in effects.iter().enumerate() {
            let last = i + 1 == effects.len();
            let (dst, kernel, dst_origin) = if last { (Tex::Result(result), Kernel::CompositeFinal, (sx, sy)) } else { (other, Kernel::Composite, (0.0, 0.0)) };
            if let Effect::Color { matrix: m, opacity } = effect {
                let row = |r: usize| [m[r * 4] as f32, m[r * 4 + 1] as f32, m[r * 4 + 2] as f32, m[r * 4 + 3] as f32];
                self.push(
                    kernel,
                    cur,
                    cur,
                    dst,
                    [[w, h, w, h], [0.0, 0.0, dst_origin.0, dst_origin.1], row(0), [0.0, *opacity as f32, 1.0, 4.0 + lin], row(2), row(1)],
                )?;
                if !last {
                    std::mem::swap(&mut cur, &mut other);
                }
                continue;
            }
            // The map is in the cell beside the content's, in the source atlas.
            let map = (sx + w + super::GAP as f32, sy);
            let displace = |d: &crate::display::Displacement| {
                let select = |c: u8| std::array::from_fn::<f32, 4, _>(|i| if i == c.min(3) as usize { 1.0 } else { 0.0 });
                let s = scale as f32;
                ([d.x as f32 / s, d.y as f32 / s, map.0, map.1], select(d.channels[0]), select(d.channels[1]))
            };
            if let Effect::Displace(d) = effect {
                let (amounts, x, y) = displace(d);
                self.push(kernel, cur, Tex::Source(result), dst, [[w, h, w, h], [0.0, 0.0, dst_origin.0, dst_origin.1], amounts, [0.0, 0.0, 1.0, 8.0 + lin], x, y])?;
                if !last {
                    std::mem::swap(&mut cur, &mut other);
                }
                continue;
            }
            if let Effect::Morph(m) = effect {
                // Read back as a blur of none would be: factor 1, texel for pixel.
                let morphed = self.morph(cur, *m, w, h)?;
                self.push(kernel, cur, morphed, dst, [[w, h, w, h], [0.0, 0.0, dst_origin.0, dst_origin.1], [w, h, 0.0, 0.0], [0.0, 0.0, 1.0, lin], zero, zero])?;
                if !last {
                    std::mem::swap(&mut cur, &mut other);
                }
                continue;
            }
            if let Some(tables) = crate::display::tables(effect) {
                // Four tables of 64 words, each word four bytes, lowest first.
                let base = self.table_words.len() as f32;
                for t in &tables {
                    self.table_words.extend(t.chunks(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])));
                }
                self.push(kernel, cur, cur, dst, [[w, h, w, h], [0.0, 0.0, dst_origin.0, dst_origin.1], zero, [0.0, base, 1.0, 6.0 + lin], zero, zero])?;
                if !last {
                    std::mem::swap(&mut cur, &mut other);
                }
                continue;
            }
            let (radius, kind, offset, color, strength, morph, source, hard) = match effect {
                Effect::Blur { radius } => (*radius, 0.0, (0.0, 0.0), None, 1.0, None, false, false),
                Effect::BlurBy { x, y } => (x.max(*y), 0.0, (0.0, 0.0), None, 1.0, None, false, false),
                Effect::Shadow { x, y, blur, color, only, cut, morph, source, inner, hard, .. } => {
                    let kind = match (*only, *cut) {
                        _ if *inner => 7.0,
                        (true, _) => 3.0,
                        (false, true) => 5.0,
                        (false, false) => 1.0,
                    };
                    (*blur, kind, (*x, *y), Some(crate::display::color(color)?), 1.0, *morph, *source, *hard)
                }
                Effect::Glow { radius, color, strength, morph, source } => {
                    let c = color.as_deref().map(crate::display::color).transpose()?;
                    (*radius, 2.0, (0.0, 0.0), c, *strength, *morph, *source, false)
                }
                Effect::Color { .. } | Effect::Table { .. } | Effect::Morph(_) | Effect::Displace(_) => unreachable!("handled above"),
            };
            // What casts it: what the effects before made, or the layer
            // as it was (loaded again; its alpha made all or nothing for
            // a hard one); made thicker or thinner first.
            let cast = if source || hard {
                let harden = if hard { 1.0 } else { 0.0 };
                self.push(Kernel::Load, Tex::Source(result), Tex::Source(result), Tex::Full, [[w, h, w, h], [sx, sy, 0.0, 0.0], inside, [harden, mirrored, 0.0, lin], zero, zero])?;
                Tex::Full
            } else {
                cur
            };
            let caster = match morph {
                Some(m) => self.morph(cast, m, w, h)?,
                None => cast,
            };
            // Then displaced, into FullTmp (the blur goes around it).
            let caster = match crate::display::displacement(effect) {
                Some(d) => {
                    let (amounts, x, y) = displace(d);
                    self.push(Kernel::Composite, caster, Tex::Source(result), Tex::FullTmp, [[w, h, w, h], zero, amounts, [0.0, 0.0, 1.0, 8.0 + lin], x, y])?;
                    Tex::FullTmp
                }
                None => caster,
            };
            let (tmp, full) = if caster == Tex::FullTmp { (Tex::Full, Tex::FullTmp) } else { (Tex::FullTmp, Tex::Full) };
            let s = scale as f64;
            let sigma = radius.max(0.0) / 2.0 / s;
            // Across and down: the same, but for a blur by its own amount each way.
            let (across, down) = match effect {
                Effect::BlurBy { x, y } => (x.max(0.0) / 2.0 / s, y.max(0.0) / 2.0 / s),
                _ => (sigma, sigma),
            };
            let offset = (offset.0 / s, offset.1 / s);
            // Drawing smaller boxes the content, and drawing the result back
            // larger (bilinear) blurs it: both spend some of the blur, in
            // this layer's pixels.
            let prescaled = if scale > 1 { (1.0 - 1.0 / (s * s)) / 12.0 + 1.0 / 6.0 } else { 0.0 };
            // The blur of `cur`: which texture, its region, how reduced.
            let (blurred, region, factor) = if sigma < 0.3 {
                (caster, (w, h), 1u32)
            } else {
                // Reduced only as far as the lesser way allows: reducing
                // blurs both ways.
                let d = factor_for(across.min(down));
                let df = d as f64;
                // The box averages and the bilinear way back up blur a little already.
                let spent = prescaled + if d > 1 { (df * df - 1.0) / 12.0 + df * df / 6.0 } else { 0.0 };
                let low = |sigma: f64| ((sigma * sigma - spent).max(0.0).sqrt() / df) as f32;
                if d == 1 {
                    self.push(Kernel::Blur, caster, caster, tmp, [[w, h, w, h], zero, zero, [low(across), 0.0, 1.0, 0.0], zero, zero])?;
                    self.push(Kernel::Blur, tmp, tmp, full, [[w, h, w, h], zero, zero, [low(down), 1.0, 1.0, 0.0], zero, zero])?;
                    (full, (w, h), 1)
                } else {
                    let (mut from, mut fw, mut fh) = (caster, w, h);
                    let mut n = 0;
                    while (2u32 << n) <= d {
                        let (nw, nh) = ((fw / 2.0).ceil(), (fh / 2.0).ceil());
                        self.push(Kernel::Down, from, from, Tex::Level(n), [[nw, nh, fw, fh], zero, zero, zero, zero, zero])?;
                        (from, fw, fh) = (Tex::Level(n), nw, nh);
                        n += 1;
                    }
                    let level = n - 1;
                    self.push(Kernel::Blur, Tex::Level(level), Tex::Level(level), Tex::LevelTmp(level), [[fw, fh, fw, fh], zero, zero, [low(across), 0.0, 1.0, 0.0], zero, zero])?;
                    self.push(Kernel::Blur, Tex::LevelTmp(level), Tex::LevelTmp(level), Tex::Level(level), [[fw, fh, fw, fh], zero, zero, [low(down), 1.0, 1.0, 0.0], zero, zero])?;
                    (Tex::Level(level), (fw, fh), d)
                }
            };
            let tint = color.map(straight).unwrap_or([0.0; 4]);
            self.push(
                kernel,
                cur,
                blurred,
                dst,
                [
                    [w, h, w, h],
                    [0.0, 0.0, dst_origin.0, dst_origin.1],
                    [region.0, region.1, offset.0 as f32, offset.1 as f32],
                    [sigma as f32, 0.0, factor as f32, kind + lin],
                    [strength as f32, if color.is_some() { 1.0 } else { 0.0 }, 0.0, 0.0],
                    tint,
                ],
            )?;
            if !last {
                std::mem::swap(&mut cur, &mut other);
            }
        }
        Ok(())
    }

    /// Queues the projection of a flat drawing `flat` big, at `cell` in
    /// source atlas `tier`, into an area `size` big at the same place in
    /// the result atlas: `matrix` (3×3, by rows) takes each pixel center of
    /// the area to where it is read from in the drawing, bilinearly.
    /// `canvas`: read clamped to its edges, covering the pixels whose
    /// centers it is over (a composited layer), instead of reading what is
    /// around it; `nearest`: a canvas's pixels unblended
    /// (`image-rendering: pixelated`); `tiled`: a canvas's pixels read
    /// wrapped around both ways, covering the whole area (a pattern).
    #[allow(clippy::too_many_arguments)]
    pub fn warp(&mut self, cell: (u32, u32), flat: (u32, u32), size: (u32, u32), matrix: &[f64; 9], canvas: bool, nearest: bool, tiled: bool, tier: usize) -> Result<(), String> {
        let (cx, cy) = (cell.0 as f32, cell.1 as f32);
        let row = |r: usize| [matrix[r * 3] as f32, matrix[r * 3 + 1] as f32, matrix[r * 3 + 2] as f32, 0.0];
        let sizes = [size.0 as f32, size.1 as f32, flat.0 as f32, flat.1 as f32];
        let flags = [if canvas { 1.0 } else { 0.0 }, if nearest { 1.0 } else { 0.0 }, if tiled { 1.0 } else { 0.0 }, 0.0];
        self.push(Kernel::Warp, Tex::Source(tier), Tex::Source(tier), Tex::Result(tier), [sizes, [cx, cy, cx, cy], row(0), row(1), row(2), flags])
    }

    fn bind(&mut self, device: &wgpu::Device, d: &Dispatch) -> wgpu::BindGroup {
        let eight = matches!(d.kernel, Kernel::CompositeFinal | Kernel::Warp);
        let key = (if eight { Kernel::CompositeFinal } else { Kernel::Load }, d.src, d.aux, d.dst);
        if let Some(b) = self.binds.get(&key) {
            return b.clone();
        }
        let layout = if eight { &self.layout_u8 } else { &self.layout_f16 };
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("effects"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: &self.uniforms, offset: 0, size: wgpu::BufferSize::new(96) }),
                },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&self.views[&d.src]) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&self.views[&d.aux]) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&self.views[&d.dst]) },
                wgpu::BindGroupEntry { binding: 4, resource: self.tables.as_entire_binding() },
            ],
        });
        self.binds.insert(key, bind.clone());
        bind
    }

    /// Records every queued dispatch and clears the queue; nothing to do
    /// when no layer was queued.
    pub fn record(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder) {
        if self.dispatches.is_empty() {
            return;
        }
        for i in 0..self.dispatches.len() {
            self.pipeline(device, self.dispatches[i].kernel);
        }
        queue.write_buffer(&self.uniforms, 0, &self.records);
        if !self.table_words.is_empty() {
            let bytes: Vec<u8> = self.table_words.iter().flat_map(|w| w.to_le_bytes()).collect();
            if bytes.len() as u64 > self.tables.size() {
                self.tables = table_buffer(device, (bytes.len() as u64).next_power_of_two());
                self.binds.clear();
            }
            queue.write_buffer(&self.tables, 0, &bytes);
            self.table_words.clear();
        }
        let dispatches = std::mem::take(&mut self.dispatches);
        let binds: Vec<wgpu::BindGroup> = dispatches.iter().map(|d| self.bind(device, d)).collect();
        // One pass for all: wgpu orders the dispatches, and a pass each
        // costs more than a small layer's kernels.
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("effects"), timestamp_writes: None });
        for (d, bind) in dispatches.iter().zip(&binds) {
            pass.set_pipeline(&self.pipelines[&d.kernel]);
            pass.set_bind_group(0, bind, &[d.record * RECORD as u32]);
            pass.dispatch_workgroups(d.groups.0, d.groups.1, 1);
        }
        drop(pass);
        self.records.clear();
    }
}
