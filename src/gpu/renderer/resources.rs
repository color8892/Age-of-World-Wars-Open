use super::*;

impl Renderer {
    pub fn set_counter_atlas(&mut self, atlas: &CounterAtlas) {
        let view = upload(
            &self.device,
            &self.queue,
            "counter_atlas",
            (atlas.image.width, atlas.image.height),
            wgpu::TextureFormat::Rgba8Unorm,
            1,
            &atlas.image.rgba,
        );
        let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("counters"),
            layout: &self.counter_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: self.counter_globals.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
            ],
        });
        self.counter_atlas = Some((bind, atlas.cols, atlas.digits));
    }

    pub fn set_counters(&mut self, counters: &[CounterInstance]) {
        if counters.len() > self.counter_capacity {
            self.counter_capacity = counters.len().next_power_of_two();
            self.counter_instances = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("counter_instances"),
                size: (self.counter_capacity * std::mem::size_of::<CounterInstance>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        self.queue.write_buffer(&self.counter_instances, 0, bytemuck::cast_slice(counters));
        self.counter_count = aoww_types::cast::to_u32(counters.len());
    }

    /// `colors` are packed RGBA (R in the low byte, A = overlay strength);
    /// `stripes` likewise, the occupier's colour drawn as diagonal stripes (A = 0: none).
    /// `flags`: per province, bit 0 visible to the player, bit 1 on a front line.
    pub fn update_provinces(&self, colors: &[u32], controller: &[u32], stripes: &[u32], flags: &[u32]) {
        self.queue.write_buffer(&self.flags, 0, bytemuck::cast_slice(flags));
        self.queue.write_buffer(&self.province_color, 0, bytemuck::cast_slice(colors));
        self.queue.write_buffer(&self.controller, 0, bytemuck::cast_slice(controller));
        self.queue.write_buffer(&self.stripe_color, 0, bytemuck::cast_slice(stripes));
    }

    /// The packed map-font atlas the country names are drawn from.
    pub fn set_label_atlas(&mut self, atlas: &Image) {
        let (data, levels) = mip_chain(atlas);
        let view =
            upload(&self.device, &self.queue, "label_atlas", (atlas.width, atlas.height), wgpu::TextureFormat::Rgba8Unorm, levels, &data);
        let sampler = self.device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: 8,
            ..Default::default()
        });
        self.label_bind = Some(self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("labels"),
            layout: &self.label_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: self.label_globals.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&sampler) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&self.heightmap) },
            ],
        }));
    }

    /// Hub icon and label atlas (straight alpha), see `supply::build_atlas`.
    pub fn set_supply_atlas(&mut self, supply: &SupplyAtlas) {
        let atlas = &supply.image;
        self.hub_label = (supply.label_bg, supply.glyphs);
        let view =
            upload(&self.device, &self.queue, "hub_atlas", (atlas.width, atlas.height), wgpu::TextureFormat::Rgba8Unorm, 1, &atlas.rgba);
        self.supply_bind = Some(self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("supply"),
            layout: &self.supply_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: self.supply_globals.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&self.heightmap) },
            ],
        }));
    }

    pub fn set_supply(&mut self, rails: &[RailInstance], hubs: &[IconInstance]) {
        self.rails.write(&self.device, &self.queue, rails);
        self.icons.write(&self.device, &self.queue, hubs);
    }

    /// Combat icon atlas (straight alpha), see `battles::build_atlas`.
    pub fn set_battle_atlas(&mut self, a: &BattleAtlas) {
        let view = upload(
            &self.device,
            &self.queue,
            "battle_atlas",
            (a.image.width, a.image.height),
            wgpu::TextureFormat::Rgba8Unorm,
            1,
            &a.image.rgba,
        );
        self.battle_atlas = (a.icon, a.indicator, a.glyphs);
        self.battle_bind = Some(self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("battles"),
            layout: &self.battle_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: self.battle_globals.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&self.heightmap) },
            ],
        }));
    }

    pub fn set_battles(&mut self, battles: &[BattleInstance]) {
        self.battles.write(&self.device, &self.queue, battles);
    }

    /// Uploads the 3D objects' geometry and textures (once).
    pub fn set_objects(&mut self, set: &ObjectSet) -> Result<(), String> {
        use wgpu::util::DeviceExt;
        let d = &self.device;
        if set.vertices.is_empty() {
            return Ok(());
        }
        if set.vertices.len() as u64 * std::mem::size_of::<ObjectVertex>() as u64 > d.limits().max_buffer_size
            || set.indices.len() as u64 * 4 > d.limits().max_buffer_size
        {
            return Err("3D object geometry exceeds device buffer size".into());
        }
        let validation = d.push_error_scope(wgpu::ErrorFilter::Validation);
        let oom = d.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        let layout0 = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("objects"),
            entries: &[
                buf_entry(0, wgpu::BufferBindingType::Uniform),
                tex_entry(1, wgpu::TextureSampleType::Float { filterable: true }),
                sampler_entry(2),
            ],
        });
        let layout1 = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("object_texture"),
            entries: &[tex_entry(0, wgpu::TextureSampleType::Float { filterable: true })],
        });
        let shader = d.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("objects.wgsl"),
            source: wgpu::ShaderSource::Wgsl([include_str!("../shadow.wgsl"), include_str!("../objects.wgsl")].join("\n").into()),
        });
        let pipeline_layout = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("objects"),
            bind_group_layouts: &[Some(&layout0), Some(&layout1)],
            immediate_size: 0,
        });
        let vattrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2];
        let iattrs = wgpu::vertex_attr_array![3 => Float32x2, 4 => Float32, 5 => Float32];
        let pipeline = SampledPipelines::new(&self.sample_counts, |sample_count| {
            d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("objects"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[
                        Some(wgpu::VertexBufferLayout {
                            array_stride: std::mem::size_of::<ObjectVertex>() as u64,
                            step_mode: wgpu::VertexStepMode::Vertex,
                            attributes: &vattrs,
                        }),
                        Some(wgpu::VertexBufferLayout {
                            array_stride: std::mem::size_of::<ObjectInstance>() as u64,
                            step_mode: wgpu::VertexStepMode::Instance,
                            attributes: &iattrs,
                        }),
                    ],
                },
                primitive: Default::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::Less),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState { count: sample_count, ..Default::default() },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(self.format.into())],
                }),
                multiview_mask: None,
                cache: None,
            })
        });
        let globals = d.create_buffer(&wgpu::BufferDescriptor {
            label: Some("object_globals"),
            size: std::mem::size_of::<ObjectGlobals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind = (0..=2)
            .map(|lod| {
                let sampler = d.create_sampler(&wgpu::SamplerDescriptor {
                    address_mode_u: wgpu::AddressMode::Repeat,
                    address_mode_v: wgpu::AddressMode::Repeat,
                    mag_filter: wgpu::FilterMode::Linear,
                    min_filter: wgpu::FilterMode::Linear,
                    mipmap_filter: wgpu::MipmapFilterMode::Linear,
                    anisotropy_clamp: 8,
                    lod_min_clamp: lod as f32,
                    ..Default::default()
                });
                d.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("objects"),
                    layout: &layout0,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() },
                        wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&self.heightmap) },
                        wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&sampler) },
                    ],
                })
            })
            .collect::<Vec<_>>();
        let object_mips: Vec<(Vec<u8>, u32)> = {
            use rayon::prelude::{IntoParallelRefIterator, ParallelIterator};
            set.textures.par_iter().map(mip_chain).collect()
        };
        let textures = set
            .textures
            .iter()
            .zip(object_mips)
            .map(|(img, (data, levels))| {
                let view =
                    upload(d, &self.queue, "object_texture", (img.width, img.height), wgpu::TextureFormat::Rgba8Unorm, levels, &data);
                d.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("object_texture"),
                    layout: &layout1,
                    entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) }],
                })
            })
            .collect();
        let vertices = d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("object_vertices"),
            contents: bytemuck::cast_slice(&set.vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let indices = d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("object_indices"),
            contents: bytemuck::cast_slice(&set.indices),
            usage: wgpu::BufferUsages::INDEX,
        });
        let parts =
            set.models.iter().map(|m| m.iter().map(|p| (p.first_index, p.index_count, p.base_vertex, p.texture)).collect()).collect();
        let objects = Objects {
            pipeline,
            globals,
            bind,
            vertices,
            indices,
            textures,
            parts,
            instances: Instances::new(d, "object_instances"),
            ranges: Vec::new(),
        };
        let allocation = pollster::block_on(oom.pop());
        let invalid = pollster::block_on(validation.pop());
        if let Some(error) = allocation.or(invalid) {
            return Err(format!("object resources rejected: {error}"));
        }
        self.objects = Some(objects);
        Ok(())
    }

    /// The objects near the camera this frame (see `ObjectSet::visible`).
    pub fn set_object_instances(&mut self, instances: &[ObjectInstance], ranges: &[(usize, u32, u32)]) {
        if let Some(o) = &mut self.objects {
            o.instances.write(&self.device, &self.queue, instances);
            o.ranges.clear();
            o.ranges.extend_from_slice(ranges);
        }
    }

    pub fn set_orders(&mut self, orders: &[BattleInstance]) {
        self.orders.write(&self.device, &self.queue, orders);
    }

    pub fn set_labels(&mut self, glyphs: &[GlyphInstance]) {
        if glyphs.len() > self.label_capacity {
            self.label_capacity = glyphs.len().next_power_of_two();
            self.label_instances = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("label_instances"),
                size: (self.label_capacity * std::mem::size_of::<GlyphInstance>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        self.queue.write_buffer(&self.label_instances, 0, bytemuck::cast_slice(glyphs));
        self.label_count = aoww_types::cast::to_u32(glyphs.len());
    }

    /// Replaces the UI overlay with a premultiplied RGBA image of the window size.
    /// The texture is reused while the size is unchanged, so a redraw is one
    /// upload rather than a new allocation and bind group.
    pub fn set_overlay(&mut self, img: &Image) {
        if let Some((tex, _)) = &self.overlay
            && tex.width() == img.width
            && tex.height() == img.height
        {
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                &img.rgba,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(img.width * 4), rows_per_image: Some(img.height) },
                wgpu::Extent3d { width: img.width, height: img.height, depth_or_array_layers: 1 },
            );
            return;
        }
        let tex = self.device.create_texture_with_data(
            &self.queue,
            &wgpu::TextureDescriptor {
                label: Some("ui"),
                size: wgpu::Extent3d { width: img.width, height: img.height, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &img.rgba,
        );
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ui"),
            layout: &self.overlay_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.overlay_sampler) },
            ],
        });
        self.overlay = Some((tex, bind));
    }
}
