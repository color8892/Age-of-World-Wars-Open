use super::*;

struct GpuDeviceContext {
    surface: Option<wgpu::Surface<'static>>,
    adapter: wgpu::Adapter,
    adapter_name: String,
    device: wgpu::Device,
    queue: wgpu::Queue,
    width: u32,
    height: u32,
}

struct RenderTargetContext {
    surface: Option<(wgpu::Surface<'static>, wgpu::SurfaceConfiguration)>,
    offscreen: Option<wgpu::Texture>,
    format: wgpu::TextureFormat,
    sample_counts: Vec<u32>,
    depth: wgpu::TextureView,
}

struct MapResources {
    map_pipeline: SampledPipelines,
    map_bind_group: Vec<wgpu::BindGroup>,
    globals: wgpu::Buffer,
    province_color: wgpu::Buffer,
    controller: wgpu::Buffer,
    stripe_color: wgpu::Buffer,
    flags: wgpu::Buffer,
    heightmap: wgpu::TextureView,
}

struct OverlayResources {
    overlay_layout: wgpu::BindGroupLayout,
    overlay_pipeline: wgpu::RenderPipeline,
    overlay_sampler: wgpu::Sampler,
    ui_batch: UiBatch,
}

struct LabelResources {
    label_pipeline: SampledPipelines,
    label_layout: wgpu::BindGroupLayout,
    label_globals: wgpu::Buffer,
    label_instances: wgpu::Buffer,
    label_capacity: usize,
}

struct SupplyResources {
    supply_layout: wgpu::BindGroupLayout,
    supply_globals: wgpu::Buffer,
    rail_pipeline: SampledPipelines,
    icon_pipeline: SampledPipelines,
    hub_label_pipeline: SampledPipelines,
    rails: Instances,
}

struct BattleResources {
    battle_layout: wgpu::BindGroupLayout,
    battle_globals: wgpu::Buffer,
    battle_pipelines: [SampledPipelines; 3],
    battles: Instances,
    orders: Instances,
    icons: Instances,
}

struct CounterResources {
    counter_pipeline: SampledPipelines,
    counter_layout: wgpu::BindGroupLayout,
    counter_globals: wgpu::Buffer,
    counter_instances: wgpu::Buffer,
    counter_capacity: usize,
}

fn validate_map_and_size(size: (u32, u32), map: &MapTextures, limit: u32) -> Result<(u32, u32), String> {
    let (width, height) = (size.0.max(1), size.1.max(1));
    if width > limit || height > limit || map.width == 0 || map.height == 0 || map.width > limit || map.height > limit {
        return Err(format!("render/map dimensions exceed device 2D limit {limit}"));
    }
    let pixels = map.width as usize * map.height as usize;
    if [map.heightmap.len(), map.terrain.len(), map.rivers.len(), map.provinces.len()].iter().any(|&n| n != pixels) {
        return Err("map scalar texture dimensions disagree".into());
    }
    for image in
        [&map.colormap, &map.watermap, &map.atlas, &map.normals, &map.atlas_normal, &map.water_normal, &map.fow_noise, &map.citylights]
    {
        if image.width == 0
            || image.height == 0
            || image.width > limit
            || image.height > limit
            || image.rgba.len() != image.width as usize * image.height as usize * 4
        {
            return Err("world RGBA texture exceeds device extent/byte contract".into());
        }
    }
    Ok((width, height))
}

async fn init_device(window: Option<Arc<Window>>, size: (u32, u32), map: &MapTextures) -> Result<GpuDeviceContext, String> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let surface = match &window {
        Some(w) => Some(instance.create_surface(w.clone()).map_err(|e| e.to_string())?),
        None => None,
    };
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: surface.as_ref(),
            ..Default::default()
        })
        .await
        .map_err(|e| format!("no GPU adapter: {e}"))?;
    let adapter_name = adapter.get_info().name;
    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor {
            label: Some("aoww"),
            required_features: wgpu::Features::empty(),
            required_limits: adapter.limits(),
            experimental_features: wgpu::ExperimentalFeatures::disabled(),
            memory_hints: wgpu::MemoryHints::Performance,
            trace: wgpu::Trace::Off,
        })
        .await
        .map_err(|e| e.to_string())?;
    let (width, height) = validate_map_and_size(size, map, device.limits().max_texture_dimension_2d)?;
    Ok(GpuDeviceContext { surface, adapter, adapter_name, device, queue, width, height })
}

fn init_render_target(
    adapter: &wgpu::Adapter,
    device: &wgpu::Device,
    surface: Option<wgpu::Surface<'static>>,
    width: u32,
    height: u32,
) -> Result<RenderTargetContext, String> {
    let (surface, offscreen, format) = match surface {
        Some(surface) => {
            let mut config = surface.get_default_config(adapter, width, height).ok_or("surface not supported by adapter")?;
            // Shading happens in gamma space, like the textures were authored.
            let caps = surface.get_capabilities(adapter);
            let linear = config.format.remove_srgb_suffix();
            if caps.formats.contains(&linear) {
                config.format = linear;
            }
            if caps.usages.contains(wgpu::TextureUsages::COPY_SRC) {
                config.usage |= wgpu::TextureUsages::COPY_SRC;
            }
            config.present_mode = wgpu::PresentMode::AutoVsync;
            surface.configure(device, &config);
            let format = config.format;
            (Some((surface, config)), None, format)
        }
        None => {
            let format = wgpu::TextureFormat::Rgba8Unorm;
            let tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("offscreen"),
                size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            (None, Some(tex), format)
        }
    };
    let color_flags = adapter.get_texture_format_features(format).flags & format.guaranteed_format_features(device.features()).flags;
    let depth_flags =
        adapter.get_texture_format_features(DEPTH_FORMAT).flags & DEPTH_FORMAT.guaranteed_format_features(device.features()).flags;
    let sample_counts = [1, 2, 4, 8]
        .into_iter()
        .filter(|&n| {
            color_flags.sample_count_supported(n)
                && depth_flags.sample_count_supported(n)
                && (n == 1 || color_flags.contains(wgpu::TextureFormatFeatureFlags::MULTISAMPLE_RESOLVE))
        })
        .collect::<Vec<_>>();
    let depth = create_depth(device, (width, height), 1);
    Ok(RenderTargetContext { surface, offscreen, format, sample_counts, depth })
}

fn init_map_resources(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    map: &MapTextures,
    n_provinces: usize,
    format: wgpu::TextureFormat,
    sample_counts: &[u32],
) -> MapResources {
    let dims = (map.width, map.height);
    let heightmap = upload(device, queue, "heightmap", dims, wgpu::TextureFormat::R8Unorm, 1, &map.heightmap);
    let provinces = upload(device, queue, "provinces", dims, wgpu::TextureFormat::R16Uint, 1, bytemuck::cast_slice(&map.provinces));
    let terrain = upload(device, queue, "terrain", dims, wgpu::TextureFormat::R8Uint, 1, &map.terrain);
    let rivers = upload(device, queue, "rivers", dims, wgpu::TextureFormat::R8Uint, 1, &map.rivers);
    let ((colormap_mip, watermap_mip), ((atlas_mip, normals_mip), ((atlas_normal_mip, water_normal_mip), (fow_noise_mip, citylights_mip)))) =
        rayon::join(
            || rayon::join(|| mip_chain(&map.colormap), || mip_chain(&map.watermap)),
            || {
                rayon::join(
                    || rayon::join(|| mip_chain(&map.atlas), || mip_chain(&map.normals)),
                    || {
                        rayon::join(
                            || rayon::join(|| mip_chain(&map.atlas_normal), || mip_chain(&map.water_normal)),
                            || rayon::join(|| mip_chain(&map.fow_noise), || mip_chain(&map.citylights)),
                        )
                    },
                )
            },
        );
    let upload_mips = |label, img: &Image, (data, levels): (Vec<u8>, u32)| {
        upload(device, queue, label, (img.width, img.height), wgpu::TextureFormat::Rgba8Unorm, levels, &data)
    };
    let colormap = upload_mips("colormap", &map.colormap, colormap_mip);
    let watermap = upload_mips("watermap", &map.watermap, watermap_mip);
    let atlas = upload_mips("atlas", &map.atlas, atlas_mip);
    let normals = upload_mips("normals", &map.normals, normals_mip);
    let atlas_normal = upload_mips("atlas_normal", &map.atlas_normal, atlas_normal_mip);
    let water_normal = upload_mips("water_normal", &map.water_normal, water_normal_mip);
    let fow_noise = upload_mips("fow_noise", &map.fow_noise, fow_noise_mip);
    let citylights = upload_mips("citylights", &map.citylights, citylights_mip);
    let linear_sampler = |mode, lod| {
        device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: mode,
            address_mode_v: mode,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: 8,
            lod_min_clamp: lod,
            ..Default::default()
        })
    };

    let globals = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("globals"),
        size: std::mem::size_of::<Globals>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    // One extra slot so the "no province" id (and ids past the end) stays in range.
    let n = (n_provinces.max(1) + 1).max(65536);
    let storage = |label| {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: (n * 4) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    };
    let province_color = storage("province_color");
    let controller = storage("controller");
    let stripe_color = storage("stripe_color");
    let flags = storage("province_flags");
    queue.write_buffer(&flags, 0, bytemuck::cast_slice(&vec![1u32; n]));
    queue.write_buffer(&controller, 0, bytemuck::cast_slice(&vec![0xffffu32; n]));
    let tile_table = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("tile_of_terrain"),
        contents: bytemuck::cast_slice(&map.tile_of_terrain),
        usage: wgpu::BufferUsages::STORAGE,
    });

    use wgpu::BufferBindingType::{Storage, Uniform};
    use wgpu::TextureSampleType as T;
    let float = T::Float { filterable: true };
    let map_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("map"),
        entries: &[
            buf_entry(0, Uniform),
            tex_entry(1, float),
            tex_entry(2, T::Uint),
            tex_entry(3, T::Uint),
            tex_entry(4, T::Uint),
            tex_entry(5, float),
            tex_entry(6, float),
            tex_entry(7, float),
            tex_entry(8, float),
            sampler_entry(9),
            sampler_entry(10),
            buf_entry(11, Storage { read_only: true }),
            buf_entry(12, Storage { read_only: true }),
            buf_entry(13, Storage { read_only: true }),
            buf_entry(14, Storage { read_only: true }),
            tex_entry(15, float),
            tex_entry(16, float),
            tex_entry(17, float),
            tex_entry(18, float),
            buf_entry(19, Storage { read_only: true }),
        ],
    });
    let tv = wgpu::BindingResource::TextureView;
    let map_bind_group = (0..=2)
        .map(|lod| {
            let repeat_sampler = linear_sampler(wgpu::AddressMode::Repeat, lod as f32);
            let clamp_sampler = linear_sampler(wgpu::AddressMode::ClampToEdge, lod as f32);
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("map"),
                layout: &map_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: tv(&heightmap) },
                    wgpu::BindGroupEntry { binding: 2, resource: tv(&provinces) },
                    wgpu::BindGroupEntry { binding: 3, resource: tv(&terrain) },
                    wgpu::BindGroupEntry { binding: 4, resource: tv(&rivers) },
                    wgpu::BindGroupEntry { binding: 5, resource: tv(&colormap) },
                    wgpu::BindGroupEntry { binding: 6, resource: tv(&watermap) },
                    wgpu::BindGroupEntry { binding: 7, resource: tv(&atlas) },
                    wgpu::BindGroupEntry { binding: 8, resource: tv(&normals) },
                    wgpu::BindGroupEntry { binding: 9, resource: wgpu::BindingResource::Sampler(&repeat_sampler) },
                    wgpu::BindGroupEntry { binding: 10, resource: wgpu::BindingResource::Sampler(&clamp_sampler) },
                    wgpu::BindGroupEntry { binding: 11, resource: province_color.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 12, resource: controller.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 13, resource: tile_table.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 14, resource: stripe_color.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 15, resource: tv(&atlas_normal) },
                    wgpu::BindGroupEntry { binding: 16, resource: tv(&water_normal) },
                    wgpu::BindGroupEntry { binding: 17, resource: tv(&fow_noise) },
                    wgpu::BindGroupEntry { binding: 18, resource: tv(&citylights) },
                    wgpu::BindGroupEntry { binding: 19, resource: flags.as_entire_binding() },
                ],
            })
        })
        .collect::<Vec<_>>();

    let map_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("map.wgsl"),
        source: wgpu::ShaderSource::Wgsl([include_str!("../shadow.wgsl"), include_str!("../map.wgsl")].join("\n").into()),
    });
    let map_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("map"),
        bind_group_layouts: &[Some(&map_layout)],
        immediate_size: 0,
    });
    let map_pipeline = SampledPipelines::new(sample_counts, |sample_count| {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("map"),
            layout: Some(&map_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &map_shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleStrip, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState { count: sample_count, ..Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: &map_shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            multiview_mask: None,
            cache: None,
        })
    });

    MapResources { map_pipeline, map_bind_group, globals, province_color, controller, stripe_color, flags, heightmap }
}

fn init_overlay_resources(device: &wgpu::Device, format: wgpu::TextureFormat) -> OverlayResources {
    let float = wgpu::TextureSampleType::Float { filterable: true };
    let overlay_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("overlay"),
        entries: &[tex_entry(0, float), sampler_entry(1)],
    });
    let overlay_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("overlay.wgsl"),
        source: wgpu::ShaderSource::Wgsl(include_str!("../overlay.wgsl").into()),
    });
    let overlay_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("overlay"),
        bind_group_layouts: &[Some(&overlay_layout)],
        immediate_size: 0,
    });
    let overlay_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("overlay"),
        layout: Some(&overlay_pipeline_layout),
        vertex: wgpu::VertexState {
            module: &overlay_shader,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: Default::default(),
        // Native 1x UI pass has no depth attachment.
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: &overlay_shader,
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
    let overlay_sampler = device.create_sampler(&wgpu::SamplerDescriptor::default());
    let ui_batch = UiBatch::new(device, format);
    OverlayResources { overlay_layout, overlay_pipeline, overlay_sampler, ui_batch }
}

fn init_label_resources(device: &wgpu::Device, format: wgpu::TextureFormat, sample_counts: &[u32]) -> LabelResources {
    let float = wgpu::TextureSampleType::Float { filterable: true };
    let label_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("labels"),
        entries: &[buf_entry(0, wgpu::BufferBindingType::Uniform), tex_entry(1, float), sampler_entry(2), tex_entry(3, float)],
    });
    let label_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("labels.wgsl"),
        source: wgpu::ShaderSource::Wgsl(include_str!("../labels.wgsl").into()),
    });
    let label_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("labels"),
        bind_group_layouts: &[Some(&label_layout)],
        immediate_size: 0,
    });
    let label_attributes = wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x2, 3 => Float32x4];
    let label_pipeline = SampledPipelines::new(sample_counts, |sample_count| {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("labels"),
            layout: Some(&label_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &label_shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<GlyphInstance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &label_attributes,
                })],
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
                module: &label_shader,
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
        })
    });
    let label_globals = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("label_globals"),
        size: std::mem::size_of::<LabelGlobals>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let label_capacity = 4096;
    let label_instances = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("label_instances"),
        size: (label_capacity * std::mem::size_of::<GlyphInstance>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    LabelResources { label_pipeline, label_layout, label_globals, label_instances, label_capacity }
}

fn init_supply_resources(device: &wgpu::Device, format: wgpu::TextureFormat, sample_counts: &[u32]) -> SupplyResources {
    let float = wgpu::TextureSampleType::Float { filterable: true };
    let supply_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("supply"),
        entries: &[buf_entry(0, wgpu::BufferBindingType::Uniform), tex_entry(1, float), tex_entry(2, float)],
    });
    let supply_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("supply.wgsl"),
        source: wgpu::ShaderSource::Wgsl(include_str!("../supply.wgsl").into()),
    });
    let rail_attributes = wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32, 3 => Float32, 4 => Float32, 5 => Float32];
    let rail_pipeline = instanced_pipeline(
        device,
        &supply_layout,
        &supply_shader,
        ("vs_rail", "fs_rail"),
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<RailInstance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &rail_attributes,
        },
        format,
        sample_counts,
    );
    let icon_attributes = wgpu::vertex_attr_array![0 => Float32x2, 1 => Uint32, 2 => Uint32, 3 => Uint32];
    let icon_pipeline = instanced_pipeline(
        device,
        &supply_layout,
        &supply_shader,
        ("vs_icon", "fs_icon"),
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<IconInstance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &icon_attributes,
        },
        format,
        sample_counts,
    );
    let hub_label_pipeline = instanced_pipeline(
        device,
        &supply_layout,
        &supply_shader,
        ("vs_label", "fs_label"),
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<IconInstance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &icon_attributes,
        },
        format,
        sample_counts,
    );
    let supply_globals = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("supply_globals"),
        size: std::mem::size_of::<SupplyGlobals>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let rails = Instances::new(device, "rails");
    SupplyResources { supply_layout, supply_globals, rail_pipeline, icon_pipeline, hub_label_pipeline, rails }
}

fn init_battle_resources(device: &wgpu::Device, format: wgpu::TextureFormat, sample_counts: &[u32]) -> BattleResources {
    let float = wgpu::TextureSampleType::Float { filterable: true };
    let battle_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("battles"),
        entries: &[buf_entry(0, wgpu::BufferBindingType::Uniform), tex_entry(1, float), tex_entry(2, float)],
    });
    let battle_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("battles.wgsl"),
        source: wgpu::ShaderSource::Wgsl(include_str!("../battles.wgsl").into()),
    });
    let battle_attributes = wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Uint32, 3 => Uint32];
    let battle_pipeline = |entries: (&str, &str)| {
        instanced_pipeline(
            device,
            &battle_layout,
            &battle_shader,
            entries,
            wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<BattleInstance>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &battle_attributes,
            },
            format,
            sample_counts,
        )
    };
    let battle_pipelines = [
        battle_pipeline(("vs_arrow", "fs_arrow")),
        battle_pipeline(("vs_indicator", "fs_indicator")),
        battle_pipeline(("vs_icon", "fs_icon")),
    ];
    let battle_globals = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("battle_globals"),
        size: std::mem::size_of::<BattleGlobals>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let battles = Instances::new(device, "battles");
    let orders = Instances::new(device, "order_arrows");
    let icons = Instances::new(device, "hub_icons");
    BattleResources { battle_layout, battle_globals, battle_pipelines, battles, orders, icons }
}

fn init_counter_resources(device: &wgpu::Device, format: wgpu::TextureFormat, sample_counts: &[u32]) -> CounterResources {
    let float = wgpu::TextureSampleType::Float { filterable: true };
    let counter_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("counters"),
        entries: &[buf_entry(0, wgpu::BufferBindingType::Uniform), tex_entry(1, float)],
    });
    let counter_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("counters.wgsl"),
        source: wgpu::ShaderSource::Wgsl(include_str!("../counters.wgsl").into()),
    });
    let counter_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("counters"),
        bind_group_layouts: &[Some(&counter_layout)],
        immediate_size: 0,
    });
    let counter_attributes = wgpu::vertex_attr_array![
        0 => Float32x3, 1 => Uint32, 2 => Uint32, 3 => Float32, 4 => Float32, 5 => Uint32, 6 => Uint32
    ];
    let counter_pipeline = SampledPipelines::new(sample_counts, |sample_count| {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("counters"),
            layout: Some(&counter_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &counter_shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<CounterInstance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &counter_attributes,
                })],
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
                module: &counter_shader,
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
        })
    });
    let counter_globals = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("counter_globals"),
        size: std::mem::size_of::<CounterGlobals>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let counter_capacity = 4096;
    let counter_instances = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("counter_instances"),
        size: (counter_capacity * std::mem::size_of::<CounterInstance>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    CounterResources { counter_pipeline, counter_layout, counter_globals, counter_instances, counter_capacity }
}

impl Renderer {
    /// With a window, renders to it; without, renders to an offscreen texture of `size`.
    pub async fn new(window: Option<Arc<Window>>, size: (u32, u32), map: &MapTextures, n_provinces: usize) -> Result<Renderer, String> {
        let GpuDeviceContext { surface, adapter, adapter_name, device, queue, width, height } = init_device(window, size, map).await?;
        let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let oom = device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        let RenderTargetContext { surface, offscreen, format, sample_counts, depth } =
            init_render_target(&adapter, &device, surface, width, height)?;

        let map_res = init_map_resources(&device, &queue, map, n_provinces, format, &sample_counts);
        let overlay_res = init_overlay_resources(&device, format);
        let label_res = init_label_resources(&device, format, &sample_counts);
        let supply_res = init_supply_resources(&device, format, &sample_counts);
        let battle_res = init_battle_resources(&device, format, &sample_counts);
        let counter_res = init_counter_resources(&device, format, &sample_counts);

        let allocation = oom.pop().await;
        let invalid = validation.pop().await;
        if let Some(error) = allocation.or(invalid) {
            return Err(format!("graphics resource/pipeline creation rejected: {error}"));
        }
        Ok(Renderer {
            surface,
            offscreen,
            format,
            width,
            height,
            device,
            queue,
            depth,
            msaa_color: None,
            quality: Graphics::default(),
            sample_counts,
            map_pipeline: map_res.map_pipeline,
            map_bind_group: map_res.map_bind_group,
            globals: map_res.globals,
            province_color: map_res.province_color,
            controller: map_res.controller,
            stripe_color: map_res.stripe_color,
            flags: map_res.flags,
            heightmap: map_res.heightmap,
            clock: (0.0, 12.0),
            fog: false,
            rivers: true,
            weather: true,
            gamma: 1.0,
            label_pipeline: label_res.label_pipeline,
            label_layout: label_res.label_layout,
            label_globals: label_res.label_globals,
            label_bind: None,
            label_instances: label_res.label_instances,
            label_capacity: label_res.label_capacity,
            label_count: 0,
            start: std::time::Instant::now(),
            animation_time: None,
            supply_layout: supply_res.supply_layout,
            supply_globals: supply_res.supply_globals,
            supply_bind: None,
            rail_pipeline: supply_res.rail_pipeline,
            icon_pipeline: supply_res.icon_pipeline,
            hub_label_pipeline: supply_res.hub_label_pipeline,
            hub_label: ([0.0; 4], [DigitGlyph::default(); GLYPHS]),
            rails: supply_res.rails,
            icons: battle_res.icons,
            battle_layout: battle_res.battle_layout,
            battle_globals: battle_res.battle_globals,
            battle_bind: None,
            battle_pipelines: battle_res.battle_pipelines,
            battle_atlas: ([0.0; 4], [0.0; 4], [DigitGlyph::default(); crate::gpu::battles::GLYPHS]),
            battles: battle_res.battles,
            orders: battle_res.orders,
            objects: None,
            supply_mode: false,
            overlay_pipeline: overlay_res.overlay_pipeline,
            overlay_layout: overlay_res.overlay_layout,
            overlay_sampler: overlay_res.overlay_sampler,
            overlay: None,
            ui_batch: overlay_res.ui_batch,
            counter_pipeline: counter_res.counter_pipeline,
            counter_layout: counter_res.counter_layout,
            counter_globals: counter_res.counter_globals,
            counter_atlas: None,
            counter_instances: counter_res.counter_instances,
            counter_capacity: counter_res.counter_capacity,
            counter_count: 0,
            cols: map.width / GRID_STEP,
            rows: map.height / GRID_STEP,
            map_size: (map.width as f32, map.height as f32),
            adapter_name,
        })
    }
}
