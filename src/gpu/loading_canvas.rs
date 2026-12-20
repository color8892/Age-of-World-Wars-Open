//! World-independent loading canvas. All native/GPU ownership stays on the
//! event-loop thread. Glyph data is shared with our generated placeholder art.
use crate::assets::{art::glyph, image::Image};
use std::sync::{Arc, Mutex};
use winit::window::Window;

const MAX_CANVAS_SIDE: u32 = 2048;
// Material 3 roles of docs/ui-style.md: background #1D1B16, on surface #E8E2D4.
const BACKGROUND: [u8; 4] = [29, 27, 22, 255];
const FOREGROUND: [u8; 4] = [232, 226, 212, 255];
const SHADER: &str = r#"
@group(0) @binding(0) var picture: texture_2d<f32>;
struct Vertex { @builtin(position) position:vec4f, @location(0) uv:vec2f };
@vertex fn vs_main(@builtin(vertex_index) index:u32)->Vertex {
    let points=array<vec2f,3>(vec2f(-1.0,-1.0),vec2f(3.0,-1.0),vec2f(-1.0,3.0));
    var out:Vertex; let p=points[index];
    out.position=vec4f(p,0.0,1.0); out.uv=vec2f((p.x+1.0)*0.5,(1.0-p.y)*0.5); return out;
}
@fragment fn fs_main(in:Vertex)->@location(0) vec4f {
    let size=textureDimensions(picture);
    let xy=min(vec2u(max(in.uv,vec2f(0.0))*vec2f(size)),size-vec2u(1u));
    return textureLoad(picture,vec2i(xy),0);
}
"#;

pub(super) struct LoadingCanvas {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    surface: Option<wgpu::Surface<'static>>,
    window: Arc<Window>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    configured: bool,
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
    picture: Option<Picture>,
    gpu_error: Arc<Mutex<Option<String>>>,
}
struct Picture {
    texture: wgpu::Texture,
    bind: wgpu::BindGroup,
    width: u32,
    height: u32,
}

impl LoadingCanvas {
    pub(super) fn new(window: Arc<Window>) -> Result<Self, String> {
        pollster::block_on(Self::initialize(window))
    }
    async fn initialize(window: Arc<Window>) -> Result<Self, String> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let surface = instance.create_surface(window.clone()).map_err(|e| e.to_string())?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                compatible_surface: Some(&surface),
                power_preference: wgpu::PowerPreference::LowPower,
                ..Default::default()
            })
            .await
            .map_err(|e| format!("loading GPU adapter: {e}"))?;
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("independent loading canvas"),
                required_features: wgpu::Features::empty(),
                required_limits: adapter.limits(),
                experimental_features: wgpu::ExperimentalFeatures::disabled(),
                memory_hints: wgpu::MemoryHints::MemoryUsage,
                trace: wgpu::Trace::Off,
            })
            .await
            .map_err(|e| format!("loading GPU device: {e}"))?;
        let gpu_error = Arc::new(Mutex::new(None));
        let errors = gpu_error.clone();
        device.on_uncaptured_error(Arc::new(move |error: wgpu::Error| {
            *errors.lock().unwrap_or_else(|e| e.into_inner()) = Some(format!("loading GPU error: {error}"));
        }));
        let errors = gpu_error.clone();
        device.set_device_lost_callback(move |reason, message| {
            *errors.lock().unwrap_or_else(|e| e.into_inner()) = Some(format!("loading GPU device lost ({reason:?}): {message}"));
        });
        let mut config = surface.get_default_config(&adapter, 1, 1).ok_or("loading surface unsupported")?;
        let caps = surface.get_capabilities(&adapter);
        let linear = config.format.remove_srgb_suffix();
        if caps.formats.contains(&linear) {
            config.format = linear;
        }
        config.present_mode = wgpu::PresentMode::AutoVsync;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("loading picture"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("loading picture"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("loading picture"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("loading picture"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format: config.format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        });
        eprintln!("loading GPU backend: {}", adapter.get_info().name);
        let mut canvas = Self {
            instance,
            adapter,
            surface: Some(surface),
            window,
            device,
            queue,
            config,
            configured: false,
            layout,
            pipeline,
            picture: None,
            gpu_error,
        };
        // Zero-size windows are never configured; first usable draw configures.
        canvas.resize()?;
        canvas.check_error()?;
        Ok(canvas)
    }
    fn check_error(&self) -> Result<(), String> {
        match self.gpu_error.lock().unwrap_or_else(|e| e.into_inner()).take() {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }
    fn resize(&mut self) -> Result<bool, String> {
        let size = self.window.inner_size();
        if size.width == 0 || size.height == 0 {
            return Ok(false);
        }
        if size.width > self.device.limits().max_texture_dimension_2d || size.height > self.device.limits().max_texture_dimension_2d {
            return Err("loading window size exceeds GPU texture limit".into());
        }
        self.config.width = size.width;
        self.config.height = size.height;
        self.surface.as_ref().ok_or("loading surface unavailable")?.configure(&self.device, &self.config);
        self.configured = true;
        Ok(true)
    }
    pub(super) fn draw(&mut self, text: &str) -> Result<bool, String> {
        self.check_error()?;
        let size = self.window.inner_size();
        if size.width == 0 || size.height == 0 {
            return Ok(false);
        }
        if (!self.configured || self.config.width != size.width || self.config.height != size.height) && !self.resize()? {
            return Ok(false);
        }
        let current = self.surface.as_ref().ok_or("loading surface unavailable")?.get_current_texture();
        let frame = match current {
            wgpu::CurrentSurfaceTexture::Success(frame) => frame,
            wgpu::CurrentSurfaceTexture::Suboptimal(frame) => {
                self.configured = false;
                frame
            }
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => return Ok(false),
            wgpu::CurrentSurfaceTexture::Outdated => {
                self.resize()?;
                return Ok(false);
            }
            wgpu::CurrentSurfaceTexture::Lost => {
                // Release the old surface before creating another on the same
                // native window; there is no acquired frame in this branch.
                self.surface = None;
                self.configured = false;
                let surface = self.instance.create_surface(self.window.clone()).map_err(|e| format!("loading surface recreation: {e}"))?;
                if !surface.get_capabilities(&self.adapter).formats.contains(&self.config.format) {
                    return Err("loading surface format changed".into());
                }
                self.surface = Some(surface);
                self.resize()?;
                return Ok(false);
            }
            wgpu::CurrentSurfaceTexture::Validation => {
                self.check_error()?;
                return Err("loading surface validation failed".into());
            }
        };
        let image = raster_text(text, size.width, size.height, self.device.limits().max_texture_dimension_2d.min(MAX_CANVAS_SIDE));
        if self.picture.as_ref().is_none_or(|p| p.width != image.width || p.height != image.height) {
            let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("loading bitmap"),
                size: wgpu::Extent3d { width: image.width, height: image.height, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let view = texture.create_view(&Default::default());
            let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("loading bitmap"),
                layout: &self.layout,
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) }],
            });
            self.picture = Some(Picture { texture, bind, width: image.width, height: image.height });
        }
        let picture = self.picture.as_ref().ok_or("loading bitmap unavailable")?;
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &picture.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &image.rgba,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(image.width * 4), rows_per_image: Some(image.height) },
            wgpu::Extent3d { width: image.width, height: image.height, depth_or_array_layers: 1 },
        );
        let view = frame.texture.create_view(&Default::default());
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("loading canvas"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.02, g: 0.02, b: 0.03, a: 1.0 }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &picture.bind, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit([encoder.finish()]);
        self.window.pre_present_notify();
        self.queue.present(frame);
        self.check_error()?;
        Ok(true)
    }
    /// Drain boundedly, then consume/drop all loading handles before the caller
    /// creates a game surface on the same native window. Never wait indefinitely.
    pub(super) fn finish(self) -> Result<(), String> {
        self.device
            .poll(wgpu::PollType::Wait { submission_index: None, timeout: Some(std::time::Duration::from_secs(2)) })
            .map_err(|e| format!("loading GPU handoff: {e}"))?;
        self.check_error()
    }
}

fn raster_text(text: &str, width: u32, height: u32, limit: u32) -> Image {
    let divisor = width.max(height).div_ceil(limit.max(1)).max(1);
    let (width, height) = ((width / divisor).max(1), (height / divisor).max(1));
    let mut image = Image::new(width, height);
    for pixel in image.rgba.as_chunks_mut::<4>().0 {
        pixel.copy_from_slice(&BACKGROUND);
    }
    let scale = if width >= 640 && height >= 320 {
        3
    } else if width >= 240 && height >= 120 {
        2
    } else {
        1
    };
    let margin = 24.min(width / 8).min(height / 8);
    let (mut x, mut y) = (margin, margin);
    let line_height = 6 * scale;
    let bottom = height.saturating_sub(line_height + margin * 2);
    for ch in text.chars() {
        if ch == '\r' {
            continue;
        }
        if ch == '\n' || x + 3 * scale > width.saturating_sub(margin) {
            x = margin;
            y = y.saturating_add(line_height);
        }
        if ch == '\n' {
            continue;
        }
        if y + 5 * scale > bottom {
            break;
        }
        paint_glyph(&mut image, ch, x, y, scale);
        x = x.saturating_add(4 * scale);
    }
    let mut x = margin;
    let y = height.saturating_sub(5 * scale + margin);
    for ch in "ESC OR CLOSE TO EXIT".chars() {
        paint_glyph(&mut image, ch, x, y, scale);
        x = x.saturating_add(4 * scale);
    }
    image
}
fn paint_glyph(image: &mut Image, ch: char, x: u32, y: u32, scale: u32) {
    for (row, bits) in glyph(ch.to_ascii_uppercase()).into_iter().enumerate() {
        for col in 0..3 {
            if bits & (1 << (2 - col)) == 0 {
                continue;
            }
            for dy in 0..scale {
                for dx in 0..scale {
                    let (xx, yy) = (x.saturating_add(col * scale + dx), y.saturating_add(aoww_types::cast::to_u32(row) * scale + dy));
                    if xx < image.width && yy < image.height {
                        let offset = ((yy * image.width + xx) * 4) as usize;
                        if let Some(dst) = image.rgba.get_mut(offset..offset + 4) {
                            dst.copy_from_slice(&FOREGROUND);
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "loading_canvas_unit_tests.rs"]
mod tests;
