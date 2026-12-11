// Copyright (c) 2026 Arches Research Group (MIT, see THIRD_PARTY.md). Ported from GPUEcosys.
//! Textures of the simulation (`gpu-texture.h`, `gpu-texture.cpp`): storage images with
//! their upload and readback in the layouts of [`crate::buffers`].

use half::f16;

/// A 2D texture or an array of them, bound as a storage image.
#[derive(Debug)]
pub struct GpuTexture {
    /// The texture.
    pub texture: wgpu::Texture,
    /// The view the passes bind.
    pub view: wgpu::TextureView,
    width: u32,
    height: u32,
    layers: u32,
}

/// Bytes of a texel of `format`, for the formats of the simulation.
fn texel_bytes(format: wgpu::TextureFormat) -> u32 {
    format.block_copy_size(None).unwrap_or(4)
}

impl GpuTexture {
    /// A texture of `layers` layers (`Generate`); `arrayed` textures bind as `image2DArray`
    /// even with one layer.
    #[must_use]
    pub fn generate(
        device: &wgpu::Device,
        label: &str,
        format: wgpu::TextureFormat,
        size: [u32; 3],
        arrayed: bool,
    ) -> Self {
        let [width, height, layers] = size;
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: layers,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let dimension = if arrayed {
            wgpu::TextureViewDimension::D2Array
        } else {
            wgpu::TextureViewDimension::D2
        };
        let view = texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(dimension),
            ..wgpu::TextureViewDescriptor::default()
        });
        Self {
            texture,
            view,
            width,
            height,
            layers,
        }
    }

    /// Bytes of one layer, rows packed.
    fn layer_bytes(&self) -> usize {
        (self.width * self.height * texel_bytes(self.texture.format())) as usize
    }

    /// Uploads every layer from packed texels (`SetData`).
    pub fn set_data(&self, queue: &wgpu::Queue, data: &[u8]) {
        let bytes_per_row = self.width * texel_bytes(self.texture.format());
        for (layer, texels) in data.chunks_exact(self.layer_bytes()).enumerate() {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d {
                        x: 0,
                        y: 0,
                        z: layer as u32,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                texels,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(bytes_per_row),
                    rows_per_image: Some(self.height),
                },
                wgpu::Extent3d {
                    width: self.width,
                    height: self.height,
                    depth_or_array_layers: 1,
                },
            );
        }
    }

    /// Uploads `f32` values to an `R16F` texture.
    pub fn set_data_r16f(&self, queue: &wgpu::Queue, data: &[f32]) {
        let halves: Vec<f16> = data.iter().map(|v| f16::from_f32(*v)).collect();
        self.set_data(queue, bytemuck::cast_slice(&halves));
    }

    /// Reads every layer back as packed texels (`GetData`); blocks until the device is done.
    ///
    /// # Errors
    /// The message of the device when the copy or the mapping failed.
    pub fn get_data(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> Result<Vec<u8>, String> {
        let row = (self.width * texel_bytes(self.texture.format())) as usize;
        let padded = row.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as usize);
        let layer = padded * self.height as usize;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: (layer * self.layers as usize) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        encoder.copy_texture_to_buffer(
            self.texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded as u32),
                    rows_per_image: Some(self.height),
                },
            },
            self.texture.size(),
        );
        queue.submit([encoder.finish()]);
        let bytes = read_buffer(device, &buffer)?;
        let rows = bytes.chunks_exact(padded).flat_map(|r| &r[..row]);
        Ok(rows.copied().collect())
    }
}

/// The contents of a mappable buffer; blocks until the device is done.
///
/// # Errors
/// The message of the device when the mapping failed.
pub fn read_buffer(device: &wgpu::Device, buffer: &wgpu::Buffer) -> Result<Vec<u8>, String> {
    buffer.map_async(wgpu::MapMode::Read, .., |_| {});
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .map_err(|e| e.to_string())?;
    let bytes = buffer
        .get_mapped_range(..)
        .map_err(|e| e.to_string())?
        .to_vec();
    buffer.unmap();
    Ok(bytes)
}
