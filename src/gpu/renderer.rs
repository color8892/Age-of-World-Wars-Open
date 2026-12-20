//! wgpu device, map textures and pipelines, and the per-frame draw.

use super::battles::{BattleAtlas, BattleInstance};
use super::camera::Camera;
use super::graphics::{self, Graphics};
use super::labels::GlyphInstance;
use super::objects::{ObjectInstance, ObjectSet, ObjectVertex};
use super::supply::{GLYPHS, ICON, ICON_COLS, IconInstance, RailInstance, SupplyAtlas};
use super::ui_batch::UiBatch;
use super::units::{CELL, CounterAtlas, CounterInstance, DigitGlyph};
use crate::assets::image::Image;
use std::sync::Arc;
use wgpu::util::DeviceExt;
use winit::window::Window;

/// CPU-side map data ready for upload.
pub struct MapTextures {
    pub width: u32,
    pub height: u32,
    pub heightmap: Vec<u8>,
    pub terrain: Vec<u8>,
    pub rivers: Vec<u8>,
    pub provinces: Vec<u16>,
    pub colormap: Image,
    pub watermap: Image,
    pub atlas: Image,
    /// Normal maps of the atlas tiles (same layout) and of the sea surface.
    pub atlas_normal: Image,
    pub water_normal: Image,
    /// Cloud / fog noise, and the tiled city-light pattern with the snow mask in alpha.
    pub fow_noise: Image,
    pub citylights: Image,
    pub normals: Image,
    /// terrain.bmp palette index -> atlas tile (255 = none).
    pub tile_of_terrain: [u32; 256],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Globals {
    view_proj: [[f32; 4]; 4],
    map_size: [f32; 2],
    grid_step: f32,
    cols: u32,
    rows: u32,
    selected: u32,
    hovered: u32,
    /// Strength of the map-mode colours (they fade as the camera zooms in).
    overlay: f32,
    /// Seconds, for animated water.
    time: f32,
    /// Map pixels per occupation stripe (about 12 screen pixels at the view centre).
    stripe_period: f32,
    _pad: [f32; 2],
    /// Camera position (xyz), for specular highlights.
    eye: [f32; 4],
    /// Subsolar longitude, declination (degrees), northern and southern winter (0..1).
    sun: [f32; 4],
    /// Cloud opacity, fog of war on, unused, unused.
    misc: [f32; 4],
    quality: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct LabelGlobals {
    view_proj: [[f32; 4]; 4],
    screen: [f32; 2],
    map_size: [f32; 2],
    camera_x: f32,
    fade: f32,
    _pad: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct CounterGlobals {
    view_proj: [[f32; 4]; 4],
    screen: [f32; 2],
    cell: [f32; 2],
    cols: u32,
    scale: f32,
    _pad: [f32; 2],
    digits: [DigitGlyph; 11],
}

/// Counters are hidden when zoomed further out than this (like the game's zoom cut-off).
pub const COUNTER_MAX_DIST: f32 = 460.0;

const GRID_STEP: u32 = 4;

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

struct SampledPipelines(Vec<(u32, wgpu::RenderPipeline)>);
impl SampledPipelines {
    fn new(counts: &[u32], mut build: impl FnMut(u32) -> wgpu::RenderPipeline) -> Self {
        Self(counts.iter().map(|&n| (n, build(n))).collect())
    }
    /// Binds the pipeline built for `samples`; quality is validated against the constructed sample counts.
    fn bind(&self, pass: &mut wgpu::RenderPass<'_>, samples: u32) {
        if let Some((_, pipeline)) = self.0.iter().find(|(n, _)| *n == samples) {
            pass.set_pipeline(pipeline);
        }
    }
}

pub struct Renderer {
    /// Window surface, or `None` when rendering offscreen (screenshots).
    surface: Option<(wgpu::Surface<'static>, wgpu::SurfaceConfiguration)>,
    offscreen: Option<wgpu::Texture>,
    format: wgpu::TextureFormat,
    width: u32,
    height: u32,
    device: wgpu::Device,
    queue: wgpu::Queue,
    depth: wgpu::TextureView,
    msaa_color: Option<wgpu::TextureView>,
    quality: Graphics,
    sample_counts: Vec<u32>,
    map_pipeline: SampledPipelines,
    map_bind_group: Vec<wgpu::BindGroup>,
    globals: wgpu::Buffer,
    province_color: wgpu::Buffer,
    controller: wgpu::Buffer,
    stripe_color: wgpu::Buffer,
    flags: wgpu::Buffer,
    heightmap: wgpu::TextureView,
    /// Game calendar for lighting: day of the year (0..365) and hour (0..24).
    pub clock: (f32, f32),
    /// Fog of war over provinces the player cannot see.
    pub fog: bool,
    /// The map's rivers, and the drifting strategic-view clouds (settings).
    pub rivers: bool,
    pub weather: bool,
    /// Display gamma for the map and its objects (1.0 = as authored).
    pub gamma: f32,
    label_pipeline: SampledPipelines,
    label_layout: wgpu::BindGroupLayout,
    label_globals: wgpu::Buffer,
    label_bind: Option<wgpu::BindGroup>,
    label_instances: wgpu::Buffer,
    label_capacity: usize,
    label_count: u32,
    start: std::time::Instant,
    /// Explicit capture time for reproducible offscreen images; live play uses None.
    pub animation_time: Option<f32>,
    supply_layout: wgpu::BindGroupLayout,
    supply_globals: wgpu::Buffer,
    supply_bind: Option<wgpu::BindGroup>,
    rail_pipeline: SampledPipelines,
    icon_pipeline: SampledPipelines,
    hub_label_pipeline: SampledPipelines,
    /// Hub label background rectangle and glyphs in the supply atlas.
    hub_label: ([f32; 4], [DigitGlyph; GLYPHS]),
    rails: Instances,
    icons: Instances,
    battle_layout: wgpu::BindGroupLayout,
    battle_globals: wgpu::Buffer,
    battle_bind: Option<wgpu::BindGroup>,
    /// Arrow, direction indicator and icon pipelines, drawn in that order.
    battle_pipelines: [SampledPipelines; 3],
    battle_atlas: ([f32; 4], [f32; 4], [DigitGlyph; super::battles::GLYPHS]),
    battles: Instances,
    objects: Option<Objects>,
    /// The player's move orders, drawn with the attack-arrow pipeline.
    orders: Instances,
    /// Supply map mode: railways and hubs drawn prominently.
    pub supply_mode: bool,
    overlay_pipeline: wgpu::RenderPipeline,
    overlay_layout: wgpu::BindGroupLayout,
    overlay_sampler: wgpu::Sampler,
    overlay: Option<(wgpu::Texture, wgpu::BindGroup)>,
    /// Batched UI quads, drawn above the overlay image in the native UI pass.
    ui_batch: UiBatch,
    counter_pipeline: SampledPipelines,
    counter_layout: wgpu::BindGroupLayout,
    counter_globals: wgpu::Buffer,
    counter_atlas: Option<(wgpu::BindGroup, u32, [DigitGlyph; 11])>,
    counter_instances: wgpu::Buffer,
    counter_capacity: usize,
    counter_count: u32,
    cols: u32,
    rows: u32,
    map_size: (f32, f32),
    pub adapter_name: String,
}

/// Box-filtered mip chain for an RGBA8 image, all levels concatenated.
pub(super) fn mip_chain(img: &Image) -> (Vec<u8>, u32) {
    let base_len = img.rgba.len();
    let mut data = Vec::with_capacity(base_len + base_len / 3 + 64);
    data.extend_from_slice(&img.rgba);
    let (mut w, mut h) = (img.width, img.height);
    let mut prev_start = 0usize;
    let mut levels = 1;
    while w > 1 || h > 1 {
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        let prev_end = data.len();
        let next_len = (nw * nh * 4) as usize;
        data.resize(prev_end + next_len, 0);
        let (past, next) = data.split_at_mut(prev_end);
        let level = past.get(prev_start..).unwrap_or(&[]);
        let downsample_row = |y: u32, row: &mut [u8]| {
            for x in 0..nw {
                for c in 0..4 {
                    let mut sum = 0u32;
                    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                        let sx = (x * 2 + dx).min(w - 1);
                        let sy = (y * 2 + dy).min(h - 1);
                        sum += u32::from(level.get(((sy * w + sx) * 4 + c) as usize).copied().unwrap_or(0));
                    }
                    if let Some(dst) = row.get_mut((x * 4 + c) as usize) {
                        *dst = aoww_types::cast::to_u8(sum / 4);
                    }
                }
            }
        };
        if nh >= 64 && nw > 0 {
            use rayon::prelude::{IndexedParallelIterator, ParallelIterator, ParallelSliceMut};
            next.par_chunks_mut((nw * 4) as usize).enumerate().for_each(|(y, row)| downsample_row(aoww_types::cast::to_u32(y), row));
        } else if nw > 0 {
            for (y, row) in next.chunks_mut((nw * 4) as usize).enumerate() {
                downsample_row(aoww_types::cast::to_u32(y), row);
            }
        }
        prev_start = prev_end;
        (w, h) = (nw, nh);
        levels += 1;
    }
    (data, levels)
}

fn upload(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    (w, h): (u32, u32),
    format: wgpu::TextureFormat,
    mips: u32,
    data: &[u8],
) -> wgpu::TextureView {
    let tex = device.create_texture_with_data(
        queue,
        &wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: mips,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        data,
    );
    tex.create_view(&wgpu::TextureViewDescriptor::default())
}

fn tex_entry(binding: u32, sample_type: wgpu::TextureSampleType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty: wgpu::BindingType::Texture { sample_type, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
        count: None,
    }
}

fn buf_entry(binding: u32, ty: wgpu::BufferBindingType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty: wgpu::BindingType::Buffer { ty, has_dynamic_offset: false, min_binding_size: None },
        count: None,
    }
}

fn sampler_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    }
}

/// A pipeline drawn over the map within its pass: instanced quads, no depth
/// test, premultiplied-alpha blending.
fn instanced_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    shader: &wgpu::ShaderModule,
    (vs, fs): (&str, &str),
    instance: wgpu::VertexBufferLayout,
    format: wgpu::TextureFormat,
    sample_counts: &[u32],
) -> SampledPipelines {
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(vs),
        bind_group_layouts: &[Some(layout)],
        immediate_size: 0,
    });
    SampledPipelines::new(sample_counts, |sample_count| {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(vs),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: shader,
                entry_point: Some(vs),
                compilation_options: Default::default(),
                buffers: &[Some(instance.clone())],
            },
            primitive: Default::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState { count: sample_count, ..Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: shader,
                entry_point: Some(fs),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        })
    })
}

/// A growable instance buffer.
struct Instances {
    buffer: wgpu::Buffer,
    capacity: usize,
    count: u32,
    label: &'static str,
}

impl Instances {
    fn new(device: &wgpu::Device, label: &'static str) -> Instances {
        Instances { buffer: Self::alloc(device, label, 256), capacity: 256, count: 0, label }
    }
    fn alloc(device: &wgpu::Device, label: &str, bytes: usize) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: bytes as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }
    fn write<T: bytemuck::Pod>(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, items: &[T]) {
        let bytes = std::mem::size_of_val(items);
        if bytes > self.capacity {
            self.capacity = bytes.next_power_of_two();
            self.buffer = Self::alloc(device, self.label, self.capacity);
        }
        queue.write_buffer(&self.buffer, 0, bytemuck::cast_slice(items));
        self.count = aoww_types::cast::to_u32(items.len());
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct SupplyGlobals {
    view_proj: [[f32; 4]; 4],
    screen: [f32; 2],
    map_size: [f32; 2],
    camera_x: f32,
    rail_alpha: f32,
    icon_alpha: f32,
    icon_scale: f32,
    icon_cell: [f32; 2],
    icon_cols: f32,
    label_alpha: f32,
    label_bg: [f32; 4],
    glyphs: [DigitGlyph; GLYPHS],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct BattleGlobals {
    view_proj: [[f32; 4]; 4],
    screen: [f32; 2],
    map_size: [f32; 2],
    camera_x: f32,
    time: f32,
    arrow_alpha: f32,
    icon_alpha: f32,
    icon: [f32; 4],
    indicator: [f32; 4],
    glyphs: [DigitGlyph; super::battles::GLYPHS],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ObjectGlobals {
    view_proj: [[f32; 4]; 4],
    map_size: [f32; 2],
    camera_x: f32,
    alpha: f32,
    sun: [f32; 4],
    quality: [f32; 4],
}

/// 3D objects (trees, buildings) show only this close, like the game's.
pub const OBJECT_MAX_DIST: f32 = 420.0;

/// GPU side of the 3D map objects.
struct Objects {
    pipeline: SampledPipelines,
    globals: wgpu::Buffer,
    bind: Vec<wgpu::BindGroup>,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    textures: Vec<wgpu::BindGroup>,
    /// Per model: (first index, index count, base vertex, texture).
    parts: Vec<Vec<(u32, u32, i32, usize)>>,
    instances: Instances,
    /// Visible instances per model: (model, first instance, count).
    ranges: Vec<(usize, u32, u32)>,
}

fn create_depth(device: &wgpu::Device, (width, height): (u32, u32), samples: u32) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("depth"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: samples,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        })
        .create_view(&wgpu::TextureViewDescriptor::default())
}

mod draw;
mod init;
mod resources;
mod surface;

#[cfg(all(test, feature = "real-data-tests"))]
#[path = "graphics_gpu_tests.rs"]
mod graphics_gpu_tests;

#[cfg(test)]
#[path = "renderer_graphics_uniform_layout_tests.rs"]
mod graphics_uniform_layout_tests;
