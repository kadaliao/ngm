//! The wgpu device, and IOSurface planes wrapped as wgpu textures.

use std::ffi::c_void;

use objc2_io_surface::IOSurfaceRef;
use objc2_metal::{MTLDevice, MTLPixelFormat, MTLStorageMode, MTLTextureDescriptor, MTLTextureType, MTLTextureUsage};
use vello::wgpu;

#[derive(Clone)]
pub struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

/// The GPU and a Vello renderer on it, being made on another thread
/// (`warm`).
type Warm = std::thread::JoinHandle<Result<(Gpu, vello::Renderer), String>>;
static WARM: std::sync::Mutex<Option<Warm>> = std::sync::Mutex::new(None);
/// A renderer for the next painter on a device: made, or being made.
enum Spare {
    Made(wgpu::Device, vello::Renderer),
    Making(wgpu::Device, std::thread::JoinHandle<Result<vello::Renderer, String>>),
}
static SPARE: std::sync::Mutex<Option<Spare>> = std::sync::Mutex::new(None);
/// The GPU the last painter was made on: a canvas's pixels are read back
/// on it (`current`).
static CURRENT: std::sync::Mutex<Option<Gpu>> = std::sync::Mutex::new(None);

/// The GPU frames are drawn on; one of its own if none is yet.
pub fn current() -> Result<Gpu, String> {
    if let Some(gpu) = CURRENT.lock().unwrap().clone() {
        return Ok(gpu);
    }
    let gpu = Gpu::new()?;
    *CURRENT.lock().unwrap() = Some(gpu.clone());
    Ok(gpu)
}

/// Frames are drawn on `gpu` from now on.
pub fn drawing_on(gpu: &Gpu) {
    *CURRENT.lock().unwrap() = Some(gpu.clone());
}

/// Starts making the GPU and a renderer while the code loads: a still
/// is ready sooner by the time that takes (Vello's shaders, about 50 ms).
pub fn warm() {
    let mut warm = WARM.lock().unwrap();
    if warm.is_none() {
        std::thread::spawn(crate::text::warm);
        *warm = Some(std::thread::spawn(|| {
            let gpu = Gpu::made()?;
            let renderer = crate::render::renderer(&gpu.device)?;
            Ok((gpu, renderer))
        }));
    }
}

/// Starts making a renderer on `gpu` for the next painter, unless one is
/// made or being made: the preview, after the code changed, while the
/// code loads again.
pub fn ready(gpu: &Gpu) {
    let mut spare = SPARE.lock().unwrap();
    if spare.is_none() {
        let device = gpu.device.clone();
        *spare = Some(Spare::Making(gpu.device.clone(), std::thread::spawn(move || crate::render::renderer(&device))));
    }
}

/// The renderer `warm` or `ready` made, if it is on `device`.
pub fn spare(device: &wgpu::Device) -> Option<vello::Renderer> {
    let mut spare = SPARE.lock().unwrap();
    match spare.take() {
        Some(Spare::Made(d, r)) if d == *device => Some(r),
        Some(Spare::Making(d, h)) if d == *device => h.join().ok()?.ok(),
        other => {
            *spare = other;
            None
        }
    }
}

impl Gpu {
    /// The GPU `warm` made, else a new one.
    pub fn new() -> Result<Gpu, String> {
        let warm = WARM.lock().unwrap().take();
        match warm {
            Some(w) => {
                let (gpu, renderer) = w.join().map_err(|_| "setting up the GPU panicked".to_string())??;
                *SPARE.lock().unwrap() = Some(Spare::Made(gpu.device.clone(), renderer));
                Ok(gpu)
            }
            None => Gpu::made(),
        }
    }

    fn made() -> Result<Gpu, String> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::METAL,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        }))
        .map_err(|e| format!("no GPU adapter: {e}"))?;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("ngm"),
            required_limits: adapter.limits(),
            ..Default::default()
        }))
        .map_err(|e| format!("no GPU device: {e}"))?;
        Ok(Gpu { device, queue })
    }

    pub fn wait(&self, index: wgpu::SubmissionIndex) -> Result<(), String> {
        self.device
            .poll(wgpu::PollType::Wait { submission_index: Some(index), timeout: None })
            .map(|_| ())
            .map_err(|e| format!("GPU wait: {e}"))
    }
}

/// Wraps one plane of an IOSurface as a wgpu render target, without copying.
///
/// # Safety
/// `surface` must be a live IOSurface whose plane has this size and a layout
/// matching `format`. The returned texture retains the surface.
pub unsafe fn wrap_plane(
    gpu: &Gpu,
    surface: *mut c_void,
    plane: usize,
    format: wgpu::TextureFormat,
    width: u32,
    height: u32,
) -> Result<wgpu::Texture, String> {
    let mtl_format = match format {
        wgpu::TextureFormat::R8Unorm => MTLPixelFormat::R8Unorm,
        wgpu::TextureFormat::Rg8Unorm => MTLPixelFormat::RG8Unorm,
        wgpu::TextureFormat::Bgra8Unorm => MTLPixelFormat::BGRA8Unorm,
        other => return Err(format!("no IOSurface mapping for {other:?}")),
    };
    unsafe {
        let hal_device = gpu
            .device
            .as_hal::<wgpu::hal::api::Metal>()
            .ok_or("the device is not Metal")?;
        let desc = MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(
            mtl_format,
            width as usize,
            height as usize,
            false,
        );
        desc.setUsage(MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead);
        desc.setStorageMode(MTLStorageMode::Shared);
        let surface = &*(surface as *const IOSurfaceRef);
        let raw = hal_device
            .raw_device()
            .newTextureWithDescriptor_iosurface_plane(&desc, surface, plane)
            .ok_or("Metal refused the IOSurface plane")?;
        let hal_texture = wgpu::hal::metal::Device::texture_from_raw(
            raw,
            format,
            MTLTextureType::Type2D,
            1,
            1,
            wgpu::hal::CopyExtent { width, height, depth: 1 },
            None,
        );
        Ok(gpu.device.create_texture_from_hal::<wgpu::hal::api::Metal>(
            hal_texture,
            &wgpu::TextureDescriptor {
                label: Some("iosurface plane"),
                size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            },
            wgpu::TextureUses::UNINITIALIZED,
        ))
    }
}
