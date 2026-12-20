use super::*;

impl Renderer {
    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    pub fn graphics(&self) -> Graphics {
        self.quality
    }
    pub fn supported_samples(&self) -> &[u32] {
        &self.sample_counts
    }
    pub fn graphics_attachment_bytes(&self) -> u64 {
        self.width as u64 * self.height as u64 * 4 * self.quality.samples as u64 * (if self.quality.samples > 1 { 2 } else { 1 })
    }
    fn quality_targets(&self, size: (u32, u32), samples: u32) -> Result<(wgpu::TextureView, Option<wgpu::TextureView>), String> {
        let limit = self.device.limits().max_texture_dimension_2d;
        if size.0 == 0 || size.1 == 0 || size.0 > limit || size.1 > limit {
            return Err(format!("graphics attachment exceeds device {limit}px dimension limit"));
        }
        (size.0 as u64)
            .checked_mul(size.1 as u64)
            .and_then(|n| n.checked_mul(samples as u64))
            .and_then(|n| n.checked_mul(8))
            .ok_or("graphics attachment byte count overflow")?;
        if !self.sample_counts.contains(&samples) {
            return Err(format!("GPU color/depth/resolve supports {:?}x MSAA; requested {samples}x rejected", self.sample_counts));
        }
        let validation = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let oom = self.device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        let depth = create_depth(&self.device, size, samples);
        let color = (samples > 1).then(|| {
            self.device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("world MSAA color"),
                    size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: samples,
                    dimension: wgpu::TextureDimension::D2,
                    format: self.format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                })
                .create_view(&wgpu::TextureViewDescriptor::default())
        });
        let allocation = pollster::block_on(oom.pop());
        let invalid = pollster::block_on(validation.pop());
        if let Some(error) = allocation.or(invalid) {
            return Err(format!("graphics target allocation rejected; previous resources retained: {error}"));
        }
        Ok((depth, color))
    }
    /// Transactional GPU switch. No CPU map/image copies, no UI texture changes.
    pub fn set_graphics(&mut self, quality: Graphics) -> Result<(), String> {
        quality.validate()?;
        let geometry = graphics::geometry(
            (aoww_types::cast::f32_to_u32(self.map_size.0), aoww_types::cast::f32_to_u32(self.map_size.1)),
            quality.step(),
        )?;
        if !self.sample_counts.contains(&quality.samples) {
            return Err(format!("GPU color/depth/resolve supports {:?}x MSAA, not {}x", self.sample_counts, quality.samples));
        }
        if quality.samples != self.quality.samples {
            let (depth, color) = self.quality_targets((self.width, self.height), quality.samples)?;
            self.depth = depth;
            self.msaa_color = color;
        }
        self.quality = quality;
        self.cols = geometry.cols;
        self.rows = geometry.rows;
        Ok(())
    }
    pub fn resize(&mut self, width: u32, height: u32) -> Result<(), String> {
        if width == 0 || height == 0 || (width, height) == (self.width, self.height) {
            return Ok(());
        }
        let (depth, color) = self.quality_targets((width, height), self.quality.samples)?;
        let validation = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let oom = self.device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        let output = if self.surface.is_none() {
            Some(self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("offscreen resized"),
                size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            }))
        } else {
            None
        };
        let next_config = self.surface.as_ref().map(|(_, config)| {
            let mut next = config.clone();
            next.width = width;
            next.height = height;
            next
        });
        if let (Some((surface, _)), Some(config)) = (&self.surface, &next_config) {
            surface.configure(&self.device, config);
        }
        let allocation = pollster::block_on(oom.pop());
        let invalid = pollster::block_on(validation.pop());
        if let Some(e) = allocation.or(invalid) {
            if let Some((surface, config)) = &self.surface {
                surface.configure(&self.device, config);
            }
            return Err(format!("resize output rejected; old resources retained: {e}"));
        }
        if let (Some((_, config)), Some(next)) = (&mut self.surface, next_config) {
            *config = next;
        }
        self.width = width;
        self.height = height;
        self.depth = depth;
        self.msaa_color = color;
        self.overlay = None;
        if self.surface.is_none() {
            self.offscreen = output;
        } else if self.offscreen.is_some() {
            self.enable_capture();
        }
        Ok(())
    }

    /// Turns vsync off or on; takes effect from the next frame.
    pub fn set_vsync(&mut self, on: bool) {
        let Some((surface, config)) = self.surface.as_mut() else { return };
        config.present_mode = if on { wgpu::PresentMode::AutoVsync } else { wgpu::PresentMode::AutoNoVsync };
        surface.configure(&self.device, config);
    }

    /// Window capture is opt-in: one GPU texture, copied only in test sessions.
    pub fn enable_capture(&mut self) {
        if self.surface.as_ref().is_some_and(|(_, config)| config.usage.contains(wgpu::TextureUsages::COPY_SRC)) {
            self.offscreen = Some(self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("desktop-capture"),
                size: wgpu::Extent3d { width: self.width, height: self.height, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.format,
                usage: wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            }));
        }
    }

    /// Reads back the offscreen target after `render` (headless mode only).
    pub fn capture(&self) -> Result<Image, String> {
        if !matches!(
            self.format,
            wgpu::TextureFormat::Rgba8Unorm
                | wgpu::TextureFormat::Rgba8UnormSrgb
                | wgpu::TextureFormat::Bgra8Unorm
                | wgpu::TextureFormat::Bgra8UnormSrgb
        ) {
            return Err("unsupported capture pixel format".into());
        }
        let tex = self.offscreen.as_ref().ok_or("capture needs an offscreen renderer")?;
        let (w, h) = (self.width, self.height);
        let row = (w as u64 * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as u64) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as u64;
        let bytes = row
            .checked_mul(h as u64)
            .filter(|&n| n <= self.device.limits().max_buffer_size)
            .ok_or("capture exceeds device readback buffer limit")?;
        let row_u32 = u32::try_from(row).map_err(|_| "capture row exceeds GPU copy layout")?;
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: bytes,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("readback") });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo { texture: tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row_u32), rows_per_image: Some(h) },
            },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        self.queue.submit([encoder.finish()]);
        buffer.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        self.device.poll(wgpu::PollType::wait_indefinitely()).map_err(|e| e.to_string())?;
        let data = buffer.slice(..).get_mapped_range().map_err(|e| e.to_string())?;
        let mut img = Image::new(w, h);
        let row_bytes = aoww_types::cast::to_usize(row);
        let w_bytes = aoww_types::cast::to_usize(w) * 4;
        for y in 0..aoww_types::cast::to_usize(h) {
            if let (Some(src), Some(dst)) = (
                data.get(y * row_bytes..).and_then(|s| s.get(..w_bytes)),
                img.rgba.get_mut(y * w_bytes..).and_then(|s| s.get_mut(..w_bytes)),
            ) {
                dst.copy_from_slice(src);
            }
        }
        if matches!(self.format, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb) {
            for pixel in img.rgba.as_chunks_mut::<4>().0 {
                pixel.swap(0, 2);
            }
        }
        Ok(img)
    }
}
