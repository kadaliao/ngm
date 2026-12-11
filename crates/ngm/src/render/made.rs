//! Pictures an SVG filter makes of nothing but its own primitives (noise
//! and what is made of it, `noise::Picture`), made on the GPU: the
//! kernel in `made.wgsl` runs the words `Picture::kernel` compiles, a
//! pixel a thread, into a texture Vello draws as a picture.
//!
//! Made on the CPU, a grain of 1920×1080 with a new seed every frame took
//! the drawing threads' cores and held a render to 30 fps; on the GPU it
//! takes under a millisecond a frame.

use vello::kurbo::Affine;
use vello::wgpu;

use crate::gpu::Gpu;
use crate::noise::Picture;

const WGSL: &str = include_str!("made.wgsl");
/// The kernel's threads go 8 by 8.
const GROUP: u32 = 8;

pub struct Maker {
    /// Made the first time a frame needs it: most frames have no noise.
    kernel: Option<Kernel>,
}

struct Kernel {
    pipeline: wgpu::ComputePipeline,
    layout: wgpu::BindGroupLayout,
}

fn buffer(device: &wgpu::Device, queue: &wgpu::Queue, label: &str, words: &[u32], usage: wgpu::BufferUsages) -> wgpu::Buffer {
    let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
    let b = device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: bytes.len().max(16) as u64, usage: usage | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
    queue.write_buffer(&b, 0, &bytes);
    b
}

fn storage(binding: u32, read_only: bool) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only }, has_dynamic_offset: false, min_binding_size: None },
        count: None,
    }
}

impl Kernel {
    fn new(gpu: &Gpu) -> Kernel {
        let device = &gpu.device;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("made"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: wgpu::BufferSize::new(64) },
                    count: None,
                },
                storage(1, true),
                storage(2, false),
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture { access: wgpu::StorageTextureAccess::WriteOnly, format: wgpu::TextureFormat::Rgba8Unorm, view_dimension: wgpu::TextureViewDimension::D2 },
                    count: None,
                },
            ],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("made"), source: wgpu::ShaderSource::Wgsl(WGSL.into()) });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("made"), bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("made"),
            layout: Some(&pipeline_layout),
            module: &module,
            entry_point: Some("make"),
            compilation_options: Default::default(),
            cache: None,
        });
        Kernel { pipeline, layout }
    }
}

impl Maker {
    pub fn new() -> Maker {
        Maker { kernel: None }
    }

    /// A texture (RGBA, straight) of `picture`'s pixels for the `width` by
    /// `height` pixels from (`x`, `y`) in the frame, each taken where
    /// `to_local` puts its center in the element's space. Its work is
    /// submitted before this returns.
    pub fn make(&mut self, gpu: &Gpu, picture: &Picture, to_local: Affine, x: i32, y: i32, width: u32, height: u32) -> Result<wgpu::Texture, String> {
        let program = picture.kernel(to_local, width, height)?;
        let kernel = self.kernel.get_or_insert_with(|| Kernel::new(gpu));
        let device = &gpu.device;
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("made picture"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            // Vello copies it into its atlas of pictures.
            usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let words = buffer(device, &gpu.queue, "made program", &program.words, wgpu::BufferUsages::STORAGE);
        let heights = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("made heights"),
            size: (program.heights.max(4) * 4) as u64,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        let [a, b, c, d, e, f] = to_local.as_coeffs().map(|v| v as f32);
        let binds: Vec<wgpu::BindGroup> = program
            .passes
            .iter()
            .map(|pass| {
                let job = [x as u32, y as u32, width, height, a.to_bits(), b.to_bits(), c.to_bits(), d.to_bits(), e.to_bits(), f.to_bits(), 0, 0, pass.start, pass.heights.unwrap_or(u32::MAX), pass.encode as u32, 0];
                let uniform = buffer(device, &gpu.queue, "made pass", &job, wgpu::BufferUsages::UNIFORM);
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("made"),
                    layout: &kernel.layout,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() },
                        wgpu::BindGroupEntry { binding: 1, resource: words.as_entire_binding() },
                        wgpu::BindGroupEntry { binding: 2, resource: heights.as_entire_binding() },
                        wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&view) },
                    ],
                })
            })
            .collect();
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("made") });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("made"), timestamp_writes: None });
            pass.set_pipeline(&kernel.pipeline);
            // Each pass reads the heights the ones before it wrote.
            for bind in &binds {
                pass.set_bind_group(0, bind, &[]);
                pass.dispatch_workgroups(width.div_ceil(GROUP), height.div_ceil(GROUP), 1);
            }
        }
        gpu.queue.submit([encoder.finish()]);
        Ok(texture)
    }
}

/// A picture's pixels (straight RGBA) as `Maker::make` makes them, read back.
#[cfg(test)]
pub(crate) fn pixels(picture: &Picture, to_local: Affine, x: i32, y: i32, width: u32, height: u32) -> Vec<u8> {
    static MADE: std::sync::Mutex<Option<(Gpu, Maker)>> = std::sync::Mutex::new(None);
    let mut made = MADE.lock().unwrap_or_else(|e| e.into_inner());
    let (gpu, maker) = made.get_or_insert_with(|| (Gpu::new().expect("a GPU"), Maker::new()));
    let texture = maker.make(gpu, picture, to_local, x, y, width, height).unwrap();
    let row = (width * 4).next_multiple_of(256);
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: (row * height) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo { buffer: &buffer, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None } },
        wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
    );
    let index = gpu.queue.submit([encoder.finish()]);
    buffer.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    gpu.wait(index).unwrap();
    let data = buffer.slice(..).get_mapped_range().unwrap();
    data.chunks(row as usize).flat_map(|r| r[..(width * 4) as usize].to_vec()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::noise::{Made, Turbulence};

    #[test]
    fn each_pixel_is_made_where_it_is() {
        // A part of the frame comes out as that part of a larger area: each
        // pixel is worked out from its own place, turned and scaled too.
        let noise = Made::Noise(Turbulence { fractal: false, frequency: (0.3, 0.2), octaves: 4, seed: 7.0, tile: Some((300.0, 200.0)) });
        let mut alpha = [0.0; 20];
        (alpha[4], alpha[9], alpha[14], alpha[15], alpha[19]) = (1.0, 1.0, 1.0, 2.2, -1.15);
        let picture = Picture { made: Made::Over(vec![Made::Flood([0.1, 0.2, 0.3, 1.0]), Made::Matrix(alpha, Box::new(noise))]), linear: true, raw: false };
        for to_local in [Affine::translate((-13.0, 7.0)), Affine::rotate(0.3).then_scale(1.7)] {
            let whole = pixels(&picture, to_local, 0, 0, 64, 48);
            let part = pixels(&picture, to_local, 20, 10, 30, 20);
            for j in 0..20 {
                let from = ((10 + j) * 64 + 20) * 4;
                assert_eq!(part[j * 30 * 4..(j + 1) * 30 * 4], whole[from..from + 30 * 4], "row {j}");
            }
            assert!(whole.chunks(4).any(|p| p != &whole[..4]), "the noise is there");
        }
    }
}
