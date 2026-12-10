//! The frame's last step on the GPU: the RGBA picture to what an encoder
//! takes (NV12 planes for VideoToolbox's H.264, BGRA for its ProRes,
//! planar I420 bytes for x264), or to RGBA bytes for a still or the
//! preview, with the composition's finish applied to each pixel on the
//! way. The picture's alpha is kept where the output has one: it is 1
//! unless the frame is drawn on nothing (`Meta::transparent`). A grade over the whole picture costs
//! no pass of its own this way.

use vello::wgpu;

use crate::display::Finish;

const COMMON_WGSL: &str = r#"
struct Look {
    // contrast, saturation, vignette, grain
    grade: vec4f,
    // width, height, grain seed, 1 when the grade changes anything
    frame: vec4f,
}

const LUMA = vec3f(0.2126, 0.7152, 0.0722);

fn pcg(v: u32) -> u32 {
    let state = v * 747796405u + 2891336453u;
    let word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
    return (word >> 22u) ^ word;
}

// The finish, on display values: contrast about mid grey, saturation, a
// vignette darkening toward the corners, and grain.
fn finish(c: vec3f, p: vec2u) -> vec3f {
    if look.frame.w < 0.5 { return c; }
    var rgb = (c - 0.5) * look.grade.x + 0.5;
    rgb = mix(vec3f(dot(rgb, LUMA)), rgb, look.grade.y);
    let u = (vec2f(p) + 0.5) / look.frame.xy - 0.5;
    let r = length(u * vec2f(look.frame.x / look.frame.y, 1.0));
    rgb *= 1.0 - look.grade.z * smoothstep(0.25, 1.0, r);
    let n = f32(pcg(p.x ^ pcg(p.y ^ pcg(u32(look.frame.z))))) / 4294967295.0 - 0.5;
    rgb += n * look.grade.w;
    return clamp(rgb, vec3f(0.0), vec3f(1.0));
}

fn chroma(c: vec3f) -> vec2f {
    let y = dot(c, LUMA);
    return vec2f((128.0 + 224.0 * (c.b - y) / 1.8556) / 255.0, (128.0 + 224.0 * (c.r - y) / 1.5748) / 255.0);
}

fn luma(c: vec3f) -> f32 {
    return (16.0 + 219.0 * dot(c, LUMA)) / 255.0;
}
"#;

const NV12_WGSL: &str = r#"
@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var<uniform> look: Look;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4f(p * 2.0 - 1.0, 0.0, 1.0);
}

fn pixel(p: vec2u) -> vec3f {
    return finish(textureLoad(src, p, 0).rgb, p);
}

// Rec. 709, limited range.
@fragment
fn fs_y(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    return vec4f(luma(pixel(vec2u(pos.xy))), 0.0, 0.0, 1.0);
}

// One chroma sample per 2x2 block, from the four finished pixels.
@fragment
fn fs_uv(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let p = vec2u(pos.xy) * 2u;
    let c = (pixel(p) + pixel(p + vec2u(1u, 0u)) + pixel(p + vec2u(0u, 1u)) + pixel(p + vec2u(1u, 1u))) * 0.25;
    return vec4f(chroma(c), 0.0, 1.0);
}

// The finished pixel and its alpha (straight), for a BGRA target.
@fragment
fn fs_bgra(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let p = vec2u(pos.xy);
    return vec4f(pixel(p), textureLoad(src, p, 0).a);
}

// The same, premultiplied.
@fragment
fn fs_bgra_premultiplied(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let p = vec2u(pos.xy);
    let a = textureLoad(src, p, 0).a;
    return vec4f(pixel(p) * a, a);
}
"#;

const I420_WGSL: &str = r#"
@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var<uniform> look: Look;
@group(0) @binding(2) var<storage, read_write> out: array<u32>;

// One invocation per 8x2 block: four words of Y, one of U, one of V.
// Rows are `stride` bytes (the width, up to a multiple of 8); past the
// width, the last column is repeated.
@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3u) {
    let dims = textureDimensions(src);
    let stride = (dims.x + 7u) / 8u * 8u;
    if (id.x >= stride / 8u || id.y >= dims.y / 2u) { return; }
    let x0 = id.x * 8u;
    let y0 = id.y * 2u;
    var px: array<vec3f, 16>;
    for (var r = 0u; r < 2u; r++) {
        for (var k = 0u; k < 8u; k++) {
            let p = vec2u(min(x0 + k, dims.x - 1u), y0 + r);
            px[r * 8u + k] = finish(textureLoad(src, p, 0).rgb, p);
        }
    }
    for (var r = 0u; r < 2u; r++) {
        for (var w = 0u; w < 2u; w++) {
            let b = r * 8u + w * 4u;
            let word = pack4x8unorm(vec4f(luma(px[b]), luma(px[b + 1u]), luma(px[b + 2u]), luma(px[b + 3u])));
            out[((y0 + r) * stride + x0 + w * 4u) / 4u] = word;
        }
    }
    var u: vec4f;
    var v: vec4f;
    for (var k = 0u; k < 4u; k++) {
        let c = (px[k * 2u] + px[k * 2u + 1u] + px[8u + k * 2u] + px[8u + k * 2u + 1u]) * 0.25;
        let uv = chroma(c);
        u[k] = uv.x;
        v[k] = uv.y;
    }
    let luma_words = stride * dims.y / 4u;
    let chroma_words = stride * dims.y / 16u;
    let at = (id.y * (stride / 2u) + id.x * 4u) / 4u;
    out[luma_words + at] = pack4x8unorm(u);
    out[luma_words + chroma_words + at] = pack4x8unorm(v);
}
"#;

const RGBA_WGSL: &str = r#"
@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var<uniform> look: Look;
@group(0) @binding(2) var<storage, read_write> out: array<u32>;

// One invocation a pixel, finished, its alpha straight.
@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3u) {
    let dims = textureDimensions(src);
    if (id.x >= dims.x || id.y >= dims.y) { return; }
    let c = textureLoad(src, id.xy, 0);
    out[id.y * dims.x + id.x] = pack4x8unorm(vec4f(finish(c.rgb, id.xy), c.a));
}
"#;

/// The conversion passes for one drawer's frame texture.
pub struct Output {
    width: u32,
    height: u32,
    finish: Finish,
    look: wgpu::Buffer,
    nv12_bind: wgpu::BindGroup,
    y: wgpu::RenderPipeline,
    uv: wgpu::RenderPipeline,
    bgra: wgpu::RenderPipeline,
    bgra_premultiplied: wgpu::RenderPipeline,
    i420: wgpu::ComputePipeline,
    i420_bind: wgpu::BindGroup,
    /// Planar I420 bytes, for copying into a readback buffer.
    pub i420_buffer: wgpu::Buffer,
    rgba: wgpu::ComputePipeline,
    rgba_bind: wgpu::BindGroup,
    /// RGBA bytes, row after row, for copying into a readback buffer.
    pub rgba_buffer: wgpu::Buffer,
}

impl Output {
    pub fn new(device: &wgpu::Device, frame: &wgpu::TextureView, width: u32, height: u32, finish: Finish) -> Output {
        let look = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("look"),
            size: 32,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let nv12 = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("nv12"),
            source: wgpu::ShaderSource::Wgsl(format!("{COMMON_WGSL}{NV12_WGSL}").into()),
        });
        let nv12_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("nv12"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("nv12"), bind_group_layouts: &[Some(&nv12_layout)], immediate_size: 0 });
        let pipeline = |entry: &str, format: wgpu::TextureFormat| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(entry),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState { module: &nv12, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
                fragment: Some(wgpu::FragmentState {
                    module: &nv12,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &[Some(format.into())],
                }),
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let y = pipeline("fs_y", wgpu::TextureFormat::R8Unorm);
        let uv = pipeline("fs_uv", wgpu::TextureFormat::Rg8Unorm);
        let bgra = pipeline("fs_bgra", wgpu::TextureFormat::Bgra8Unorm);
        let bgra_premultiplied = pipeline("fs_bgra_premultiplied", wgpu::TextureFormat::Bgra8Unorm);
        let nv12_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("nv12"),
            layout: &nv12_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(frame) },
                wgpu::BindGroupEntry { binding: 1, resource: look.as_entire_binding() },
            ],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("i420"),
            source: wgpu::ShaderSource::Wgsl(format!("{COMMON_WGSL}{I420_WGSL}").into()),
        });
        let i420 = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("i420"),
            layout: None,
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
        let i420_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("i420"),
            size: Self::i420_bytes(width, height),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let i420_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("i420"),
            layout: &i420.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(frame) },
                wgpu::BindGroupEntry { binding: 1, resource: look.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: i420_buffer.as_entire_binding() },
            ],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rgba"),
            source: wgpu::ShaderSource::Wgsl(format!("{COMMON_WGSL}{RGBA_WGSL}").into()),
        });
        let rgba = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("rgba"),
            layout: None,
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
        let rgba_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("rgba"),
            size: width as u64 * height as u64 * 4,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let rgba_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rgba"),
            layout: &rgba.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(frame) },
                wgpu::BindGroupEntry { binding: 1, resource: look.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: rgba_buffer.as_entire_binding() },
            ],
        });
        Output { width, height, finish, look, nv12_bind, y, uv, bgra, bgra_premultiplied, i420, i420_bind, i420_buffer, rgba, rgba_bind, rgba_buffer }
    }

    /// The bytes of an I420 frame's rows: the width up to a multiple of 8,
    /// so that its chroma rows are whole words.
    pub fn i420_stride(width: u32) -> u32 {
        width.div_ceil(8) * 8
    }

    pub fn i420_bytes(width: u32, height: u32) -> u64 {
        Self::i420_stride(width) as u64 * height as u64 * 3 / 2
    }

    /// Sets the finish for frame `index` (its grain changes 24 times a second).
    /// Takes effect at the next submission.
    pub fn prepare(&self, queue: &wgpu::Queue, index: u64, fps: f64) {
        let f = self.finish;
        let active = f.contrast != 1.0 || f.saturation != 1.0 || f.vignette != 0.0 || f.grain != 0.0;
        let seed = (index as f64 * 24.0 / fps).floor() as f32;
        let values = [f.contrast, f.saturation, f.vignette, f.grain, self.width as f32, self.height as f32, seed, if active { 1.0 } else { 0.0 }];
        queue.write_buffer(&self.look, 0, &values.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>());
    }

    pub fn nv12(&self, encoder: &mut wgpu::CommandEncoder, y: &wgpu::TextureView, uv: &wgpu::TextureView) {
        self.passes(encoder, &[(&self.y, y), (&self.uv, uv)]);
    }

    /// The finished frame into a BGRA texture, alpha and all, its colors
    /// straight or `premultiplied`.
    pub fn bgra(&self, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView, premultiplied: bool) {
        self.passes(encoder, &[(if premultiplied { &self.bgra_premultiplied } else { &self.bgra }, target)]);
    }

    fn passes(&self, encoder: &mut wgpu::CommandEncoder, passes: &[(&wgpu::RenderPipeline, &wgpu::TextureView)]) {
        for &(pipeline, target) in passes {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("nv12"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::DontCare(unsafe { wgpu::LoadOpDontCare::enabled() }), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &self.nv12_bind, &[]);
            pass.draw(0..3, 0..1);
        }
    }

    /// The finished frame as RGBA bytes, into `rgba_buffer`.
    pub fn rgba(&self, encoder: &mut wgpu::CommandEncoder) {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("rgba"), timestamp_writes: None });
        pass.set_pipeline(&self.rgba);
        pass.set_bind_group(0, &self.rgba_bind, &[]);
        pass.dispatch_workgroups(self.width.div_ceil(8), self.height.div_ceil(8), 1);
    }

    pub fn i420(&self, encoder: &mut wgpu::CommandEncoder) {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("i420"), timestamp_writes: None });
        pass.set_pipeline(&self.i420);
        pass.set_bind_group(0, &self.i420_bind, &[]);
        pass.dispatch_workgroups((Self::i420_stride(self.width) / 8).div_ceil(8), (self.height / 2).div_ceil(8), 1);
    }
}
