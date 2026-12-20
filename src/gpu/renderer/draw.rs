use super::*;

impl Renderer {
    pub fn render(&mut self, cam: &Camera, selected: u32, hovered: u32) -> bool {
        let frame = match &self.surface {
            Some((surface, config)) => match surface.get_current_texture() {
                wgpu::CurrentSurfaceTexture::Success(t) | wgpu::CurrentSurfaceTexture::Suboptimal(t) => Some(t),
                wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                    surface.configure(&self.device, config);
                    return false;
                }
                _ => return false,
            },
            None => None,
        };
        let g = Globals {
            view_proj: cam.view_proj().to_cols_array_2d(),
            map_size: [self.map_size.0, self.map_size.1],
            grid_step: self.quality.step() as f32,
            cols: self.cols,
            rows: self.rows,
            selected,
            hovered,
            // Strong colours from afar, the terrain showing through up close.
            overlay: 0.42 + 0.4 * smoothstep(250.0, 1600.0, cam.dist),
            time: self.animation_time.unwrap_or_else(|| self.start.elapsed().as_secs_f32()),
            // Map pixels per screen pixel at the centre, snapped to powers of two
            // so the stripes do not crawl while zooming.
            stripe_period: {
                let per_px = cam.dist * 2.0 * (0.3f32).tan() / self.height.max(1) as f32;
                (12.0 * per_px).max(3.0).log2().round().exp2()
            },
            _pad: [0.0; 2],
            eye: cam.eye().extend(1.0).to_array(),
            sun: {
                let (doy, hour) = self.clock;
                let tau = std::f32::consts::TAU;
                [
                    (12.0 - hour) * 15.0,
                    23.44 * (tau * (doy - 80.0) / 365.0).sin(),
                    (tau * (doy - 15.0) / 365.0).cos().max(0.0),
                    (tau * (doy - 197.0) / 365.0).cos().max(0.0),
                ]
            },
            misc: [
                0.7 * smoothstep(1300.0, 2400.0, cam.dist) * self.weather as u32 as f32,
                self.fog as u32 as f32,
                self.rivers as u32 as f32,
                self.gamma,
            ],
            quality: self.quality.uniform(),
        };
        self.queue.write_buffer(&self.globals, 0, bytemuck::bytes_of(&g));

        let target = match (&frame, &self.offscreen) {
            (Some(f), _) => &f.texture,
            (None, Some(t)) => t,
            (None, None) => return false,
        };
        let view = target.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("frame") });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("map"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: self.msaa_color.as_ref().unwrap_or(&view),
                    depth_slice: None,
                    resolve_target: self.msaa_color.as_ref().map(|_| &view),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.03, g: 0.05, b: 0.08, a: 1.0 }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            self.map_pipeline.bind(&mut pass, self.quality.samples);
            if let Some(bg) = self.map_bind_group.get(self.quality.texture as usize) {
                pass.set_bind_group(0, bg, &[]);
            }
            // Draw only the copies of the map (west, centre, east) near the view, for wrapping.
            let span = cam.dist * 2.5 + 300.0;
            let verts = (self.cols + 1) * 2;
            for copy in 0..3u32 {
                let x0 = (copy as f32 - 1.0) * self.map_size.0;
                if cam.target.x + span < x0 || cam.target.x - span > x0 + self.map_size.0 {
                    continue;
                }
                if self.quality.full_map_res {
                    for first in (0..self.rows).step_by(128) {
                        pass.draw(0..verts, copy * self.rows + first..copy * self.rows + (first + 128).min(self.rows));
                    }
                } else {
                    pass.draw(0..verts, copy * self.rows..(copy + 1) * self.rows);
                }
            }
            // 3D objects (trees, cities), fading in as the camera comes close.
            if let Some(o) = self.objects.as_ref().filter(|o| !o.ranges.is_empty() && cam.dist < OBJECT_MAX_DIST) {
                let og = ObjectGlobals {
                    view_proj: g.view_proj,
                    map_size: [self.map_size.0, self.map_size.1],
                    camera_x: cam.target.x,
                    alpha: 1.0 - smoothstep(OBJECT_MAX_DIST * 0.75, OBJECT_MAX_DIST, cam.dist),
                    // The map shader's gamma rides in `misc.w`; the objects'
                    // sun vector's fourth slot is free.
                    sun: [g.sun[0], g.sun[1], g.sun[2], self.gamma],
                    quality: self.quality.uniform(),
                };
                self.queue.write_buffer(&o.globals, 0, bytemuck::bytes_of(&og));
                o.pipeline.bind(&mut pass, self.quality.samples);
                if let Some(bg) = o.bind.get(self.quality.texture as usize) {
                    pass.set_bind_group(0, bg, &[]);
                }
                pass.set_vertex_buffer(0, o.vertices.slice(..));
                pass.set_vertex_buffer(1, o.instances.buffer.slice(..));
                pass.set_index_buffer(o.indices.slice(..), wgpu::IndexFormat::Uint32);
                for &(m, start, count) in &o.ranges {
                    for &(first, n, base, tex) in o.parts.get(m).map_or(&[][..], Vec::as_slice) {
                        if let Some(tex_bg) = o.textures.get(tex) {
                            pass.set_bind_group(1, tex_bg, &[]);
                            pass.draw_indexed(first..first + n, base, start..start + count);
                        }
                    }
                }
            }
            // Railways: always on the supply map; in other modes only up close,
            // faint, standing in for the game's 3D tracks.
            let (rail_alpha, icon_alpha, label_alpha) = if self.supply_mode {
                (
                    1.0 - 0.5 * smoothstep(1400.0, 2400.0, cam.dist),
                    1.0 - smoothstep(1300.0, 1800.0, cam.dist),
                    // Values only once the hubs are far enough apart to read them.
                    1.0 - smoothstep(550.0, 750.0, cam.dist),
                )
            } else {
                (0.45 * (1.0 - smoothstep(220.0, 420.0, cam.dist)), 0.0, 0.0)
            };
            if let Some(bind) = &self.supply_bind
                && (rail_alpha > 0.0 || icon_alpha > 0.0)
            {
                let sg = SupplyGlobals {
                    view_proj: g.view_proj,
                    screen: [self.width as f32, self.height as f32],
                    map_size: [self.map_size.0, self.map_size.1],
                    camera_x: cam.target.x,
                    rail_alpha,
                    icon_alpha,
                    // Icons shrink a little when zoomed far out.
                    icon_scale: 0.8 - 0.25 * smoothstep(400.0, 1600.0, cam.dist),
                    icon_cell: [ICON.0 as f32, ICON.1 as f32],
                    icon_cols: ICON_COLS as f32,
                    label_alpha,
                    label_bg: self.hub_label.0,
                    glyphs: self.hub_label.1,
                };
                self.queue.write_buffer(&self.supply_globals, 0, bytemuck::bytes_of(&sg));
                pass.set_bind_group(0, bind, &[]);
                if rail_alpha > 0.0 && self.rails.count > 0 {
                    self.rail_pipeline.bind(&mut pass, self.quality.samples);
                    pass.set_vertex_buffer(0, self.rails.buffer.slice(..));
                    pass.draw(0..6, 0..self.rails.count);
                }
                if icon_alpha > 0.0 && self.icons.count > 0 {
                    self.icon_pipeline.bind(&mut pass, self.quality.samples);
                    pass.set_vertex_buffer(0, self.icons.buffer.slice(..));
                    pass.draw(0..6, 0..self.icons.count);
                }
                if label_alpha > 0.0 && self.icons.count > 0 {
                    self.hub_label_pipeline.bind(&mut pass, self.quality.samples);
                    pass.set_vertex_buffer(0, self.icons.buffer.slice(..));
                    pass.draw(0..6, 0..self.icons.count);
                }
            }
            let name_fade = smoothstep(260.0, 520.0, cam.dist);
            if let Some(bind) = &self.label_bind
                && self.label_count > 0
                && name_fade > 0.0
            {
                let lg = LabelGlobals {
                    view_proj: g.view_proj,
                    screen: [self.width as f32, self.height as f32],
                    map_size: [self.map_size.0, self.map_size.1],
                    camera_x: cam.target.x,
                    fade: name_fade,
                    _pad: [0.0; 2],
                };
                self.queue.write_buffer(&self.label_globals, 0, bytemuck::bytes_of(&lg));
                self.label_pipeline.bind(&mut pass, self.quality.samples);
                pass.set_bind_group(0, bind, &[]);
                pass.set_vertex_buffer(0, self.label_instances.slice(..));
                pass.draw(0..6, 0..self.label_count);
            }
            // Attack and order arrows share one fade; kept out to a far zoom so the
            // player's orders stay visible.
            let arrow_alpha = 1.0 - smoothstep(1800.0, 2600.0, cam.dist);
            let battle_icon_alpha = 1.0 - smoothstep(600.0, 900.0, cam.dist);
            let battle_bind = self.battle_bind.as_ref().filter(|_| self.battles.count > 0 && arrow_alpha > 0.0);
            let any_arrows = self.battles.count > 0 || self.orders.count > 0;
            if let Some(bind) = self.battle_bind.as_ref().filter(|_| any_arrows) {
                let bgl = BattleGlobals {
                    view_proj: g.view_proj,
                    screen: [self.width as f32, self.height as f32],
                    map_size: [self.map_size.0, self.map_size.1],
                    camera_x: cam.target.x,
                    time: g.time,
                    arrow_alpha,
                    icon_alpha: battle_icon_alpha,
                    icon: self.battle_atlas.0,
                    indicator: self.battle_atlas.1,
                    glyphs: self.battle_atlas.2,
                };
                self.queue.write_buffer(&self.battle_globals, 0, bytemuck::bytes_of(&bgl));
                pass.set_bind_group(0, bind, &[]);
                self.battle_pipelines[0].bind(&mut pass, self.quality.samples);
                if self.orders.count > 0 {
                    pass.set_vertex_buffer(0, self.orders.buffer.slice(..));
                    pass.draw(0..6, 0..self.orders.count);
                }
                if arrow_alpha > 0.0 && self.battles.count > 0 {
                    pass.set_vertex_buffer(0, self.battles.buffer.slice(..));
                    pass.draw(0..6, 0..self.battles.count);
                }
                if battle_icon_alpha > 0.0 && self.battles.count > 0 {
                    self.battle_pipelines[1].bind(&mut pass, self.quality.samples);
                    pass.draw(0..6, 0..self.battles.count);
                }
            }
            if let Some((bind, cols, digits)) = &self.counter_atlas
                && self.counter_count > 0
                && cam.dist < COUNTER_MAX_DIST
            {
                let cg = CounterGlobals {
                    view_proj: g.view_proj,
                    screen: [self.width as f32, self.height as f32],
                    cell: [CELL.0 as f32, CELL.1 as f32],
                    cols: *cols,
                    scale: 1.0,
                    _pad: [0.0; 2],
                    digits: *digits,
                };
                self.queue.write_buffer(&self.counter_globals, 0, bytemuck::bytes_of(&cg));
                self.counter_pipeline.bind(&mut pass, self.quality.samples);
                pass.set_bind_group(0, bind, &[]);
                pass.set_vertex_buffer(0, self.counter_instances.slice(..));
                pass.draw(0..6, 0..self.counter_count);
            }
            // Combat icons over the unit counters.
            if let Some(bind) = battle_bind.filter(|_| battle_icon_alpha > 0.0) {
                pass.set_bind_group(0, bind, &[]);
                pass.set_vertex_buffer(0, self.battles.buffer.slice(..));
                self.battle_pipelines[2].bind(&mut pass, self.quality.samples);
                pass.draw(0..6, 0..self.battles.count);
            }
        }
        // HUD/UI always compose at physical 1x after world MSAA resolve. Its
        // textures, glyphs, alpha/hit masks and UI-scale viewport stay native.
        if self.overlay.is_some() || !self.ui_batch.is_empty() {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("native UI"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            if let Some((_, bind)) = &self.overlay {
                pass.set_pipeline(&self.overlay_pipeline);
                pass.set_bind_group(0, bind, &[]);
                pass.draw(0..3, 0..1);
            }
            self.ui_batch.draw(&self.queue, &mut pass, (self.width, self.height));
        }

        if let (Some(frame), Some(capture)) = (&frame, &self.offscreen) {
            encoder.copy_texture_to_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &frame.texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyTextureInfo {
                    texture: capture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::Extent3d { width: self.width, height: self.height, depth_or_array_layers: 1 },
            );
        }
        self.queue.submit([encoder.finish()]);
        if let Some(frame) = frame {
            self.queue.present(frame);
        }
        true
    }
}
