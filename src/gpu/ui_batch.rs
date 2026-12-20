//! Batched UI quads drawn in one instanced call: rounded rectangles with
//! optional two-colour gradient and border, and tinted atlas icons/glyphs.
//! The UI submits a small instance list instead of a full-screen image.

/// What a quad's fragment colour comes from.
#[cfg_attr(not(test), expect(dead_code, reason = "first consumer is the new layout (GUI plan step 4)"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuadMode {
    /// Fill gradient only.
    Fill = 0,
    /// Atlas alpha as coverage, tinted by the fill (icons, glyphs).
    Mask = 1,
    /// Atlas RGBA multiplied by the fill.
    Image = 2,
}

/// One instance. Positions are physical pixels from the top-left; colours are
/// straight (not premultiplied) RGBA.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct UiQuad {
    pub rect: [f32; 4],
    /// Atlas rectangle in normalised coordinates (x, y, w, h).
    pub uv: [f32; 4],
    pub top: [u8; 4],
    pub bottom: [u8; 4],
    pub border: [u8; 4],
    /// Corner radius, border width, mode, unused.
    pub params: [f32; 4],
}

#[cfg_attr(not(test), expect(dead_code, reason = "first consumer is the new layout (GUI plan step 4)"))]
impl UiQuad {
    pub fn fill(rect: [f32; 4], color: [u8; 4]) -> Self {
        Self { rect, top: color, bottom: color, ..Default::default() }
    }
    pub fn radius(mut self, r: f32) -> Self {
        self.params[0] = r;
        self
    }
    pub fn border(mut self, width: f32, color: [u8; 4]) -> Self {
        self.params[1] = width;
        self.border = color;
        self
    }
    pub fn atlas(mut self, uv: [f32; 4], mode: QuadMode) -> Self {
        self.uv = uv;
        self.params[2] = mode as u32 as f32;
        self
    }
}

pub const ATLAS_SIZE: u32 = 2048;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Globals {
    screen: [f32; 2],
    _pad: [f32; 2],
}

pub(super) struct UiBatch {
    pipeline: wgpu::RenderPipeline,
    globals: wgpu::Buffer,
    bind: wgpu::BindGroup,
    instances: wgpu::Buffer,
    count: u32,
}

impl UiBatch {
    pub(super) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ui_batch"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ui_batch.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("ui_batch.wgsl").into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ui_batch"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let attributes = wgpu::vertex_attr_array![
            0 => Float32x4, 1 => Float32x4, 2 => Unorm8x4, 3 => Unorm8x4, 4 => Unorm8x4, 5 => Float32x4
        ];
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("ui_batch"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<UiQuad>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &attributes,
                })],
            },
            primitive: Default::default(),
            // Drawn in the native 1x UI pass, which has no depth attachment.
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ui_batch_globals"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let atlas = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ui_atlas"),
            size: wgpu::Extent3d { width: ATLAS_SIZE, height: ATLAS_SIZE, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("ui_atlas"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let view = atlas.create_view(&wgpu::TextureViewDescriptor::default());
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ui_batch"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&sampler) },
            ],
        });
        let capacity = 1024;
        let instances = Self::buffer(device, capacity);
        Self { pipeline, globals, bind, instances, count: 0 }
    }

    fn buffer(device: &wgpu::Device, capacity: usize) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ui_batch_instances"),
            size: (capacity * std::mem::size_of::<UiQuad>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    pub(super) fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// Records the draw; `screen` is the target size in physical pixels.
    pub(super) fn draw(&self, queue: &wgpu::Queue, pass: &mut wgpu::RenderPass<'_>, screen: (u32, u32)) {
        if self.count == 0 {
            return;
        }
        let g = Globals { screen: [screen.0 as f32, screen.1 as f32], _pad: [0.0; 2] };
        queue.write_buffer(&self.globals, 0, bytemuck::bytes_of(&g));
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind, &[]);
        pass.set_vertex_buffer(0, self.instances.slice(..));
        pass.draw(0..6, 0..self.count);
    }
}

#[cfg(test)]
#[path = "ui_batch_unit_tests.rs"]
mod tests;
