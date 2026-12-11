// Copyright (c) 2026 Arches Research Group (MIT, see THIRD_PARTY.md). Ported from GPUEcosys.
//! A compute program with what it binds (`gpu-shader.h`, `GLShader`): the pipeline of one
//! upstream shader, its images and buffers bound by name, and its uniforms set by name.

use std::borrow::Cow;
use std::collections::HashMap;

use crate::error::EcosystemError;
use crate::gpu::gpu_texture::GpuTexture;
use crate::gpu::shader::{
    BUFFER_SET, IMAGE_SET, ImageAccess, PassShader, UNIFORM_SET, UniformMember,
};

/// Local size of every upstream compute shader along `x` and `y` (`localSizeX`,
/// `localSizeY`).
pub const LOCAL_SIZE: u32 = 8;

/// A value of `SetUniform`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Uniform {
    /// `uniform int`.
    Int(i32),
    /// `uniform float`.
    Float(f32),
}

/// The resources a program may bind, by their name in the shaders.
#[derive(Debug, Clone, Copy)]
pub struct Resources<'a> {
    /// Images.
    pub textures: &'a HashMap<&'static str, GpuTexture>,
    /// Storage buffers.
    pub buffers: &'a HashMap<&'static str, wgpu::Buffer>,
    /// Compile the shaders with the bounds and loop checks of wgpu.
    pub runtime_checks: bool,
    /// How the images are declared.
    pub access: ImageAccess,
}

/// One set of uniform values of a program, with its bind group.
#[derive(Debug)]
struct UniformSlot {
    buffer: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
}

/// A compiled upstream compute shader.
#[derive(Debug)]
pub struct GpuShader {
    file: &'static str,
    pipeline: wgpu::ComputePipeline,
    images: wgpu::BindGroup,
    buffers: wgpu::BindGroup,
    uniforms: Vec<UniformMember>,
    uniform_span: usize,
    slots: Vec<UniformSlot>,
}

impl GpuShader {
    /// Compiles the upstream shader `file` and binds its resources; `slots` sets of
    /// uniform values can be dispatched within one submission.
    ///
    /// # Errors
    /// [`EcosystemError::Gpu`] when the shader does not validate or names a resource the
    /// simulation does not have.
    pub fn new(
        device: &wgpu::Device,
        file: &'static str,
        nb_species: usize,
        resources: &Resources,
        slots: usize,
    ) -> Result<Self, EcosystemError> {
        let shader = PassShader::new(file, nb_species, resources.access)?;
        let missing =
            |name: &str| EcosystemError::Gpu(format!("{file}: nothing to bind to {name}"));
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let descriptor = wgpu::ShaderModuleDescriptor {
            label: Some(file),
            source: wgpu::ShaderSource::Naga(Cow::Owned(shader.module)),
        };
        let module = if resources.runtime_checks {
            device.create_shader_module(descriptor)
        } else {
            let checks = wgpu::ShaderRuntimeChecks::unchecked();
            // SAFETY: the upstream shaders keep every array and image index within bounds
            // and every loop finite by construction; upstream runs them unchecked too.
            unsafe { device.create_shader_module_trusted(descriptor, checks) }
        };
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some(file),
            layout: None,
            module: &module,
            entry_point: Some("main"),
            compilation_options: wgpu::PipelineCompilationOptions {
                zero_initialize_workgroup_memory: false,
                ..wgpu::PipelineCompilationOptions::default()
            },
            cache: None,
        });
        let mut entries = Vec::new();
        for (name, binding) in &shader.images {
            let texture = resources
                .textures
                .get(name.as_str())
                .ok_or_else(|| missing(name))?;
            let resource = wgpu::BindingResource::TextureView(&texture.view);
            entries.push(wgpu::BindGroupEntry {
                binding: *binding,
                resource,
            });
        }
        let images = bind_group(device, &pipeline, IMAGE_SET, &entries);
        let mut entries = Vec::new();
        for (name, binding) in &shader.buffers {
            let buffer = resources
                .buffers
                .get(name.as_str())
                .ok_or_else(|| missing(name))?;
            let resource = buffer.as_entire_binding();
            entries.push(wgpu::BindGroupEntry {
                binding: *binding,
                resource,
            });
        }
        let buffers = bind_group(device, &pipeline, BUFFER_SET, &entries);
        let uniform_span = (shader.uniform_span as usize).next_multiple_of(16);
        let slots = (0..slots)
            .map(|_| uniform_slot(device, &pipeline, uniform_span))
            .collect();
        if let Some(error) = pollster::block_on(scope.pop()) {
            let info = pollster::block_on(module.get_compilation_info());
            let details: Vec<&str> = info.messages.iter().map(|m| m.message.as_str()).collect();
            let details = details.join("; ");
            return Err(EcosystemError::Gpu(format!("{file}: {error} {details}")));
        }
        Ok(Self {
            file,
            slots,
            pipeline,
            images,
            buffers,
            uniforms: shader.uniforms,
            uniform_span,
        })
    }

    /// Sets the uniforms of `slot` by name (`SetUniform`); a name the shader does not
    /// declare is ignored, a declared one that is not given is 0.
    ///
    /// # Panics
    /// When a value has the wrong type for its uniform.
    pub fn set_uniforms(&self, queue: &wgpu::Queue, slot: usize, values: &[(&str, Uniform)]) {
        let mut bytes = vec![0_u8; self.uniform_span];
        for (name, value) in values {
            let Some(member) = self.uniforms.iter().find(|u| u.name == *name) else {
                continue;
            };
            let raw = match (value, member.is_float) {
                (Uniform::Int(v), false) => v.to_ne_bytes(),
                (Uniform::Float(v), true) => v.to_ne_bytes(),
                _ => panic!("{}: uniform {name} set with the wrong type", self.file),
            };
            let offset = member.offset as usize;
            bytes[offset..offset + 4].copy_from_slice(&raw);
        }
        queue.write_buffer(&self.slots[slot].buffer, 0, &bytes);
    }

    /// Dispatches the program over a grid of `x` by `y` cells with the uniforms of `slot`
    /// (`DispatchCompute`).
    pub fn dispatch(&self, pass: &mut wgpu::ComputePass, slot: usize, x: i32, y: i32) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(IMAGE_SET, &self.images, &[]);
        pass.set_bind_group(BUFFER_SET, &self.buffers, &[]);
        pass.set_bind_group(UNIFORM_SET, &self.slots[slot].bind_group, &[]);
        let groups = |cells: i32| (cells as u32).div_ceil(LOCAL_SIZE);
        pass.dispatch_workgroups(groups(x), groups(y), 1);
    }
}

/// A bind group of `pipeline` for the set `set`.
fn bind_group(
    device: &wgpu::Device,
    pipeline: &wgpu::ComputePipeline,
    set: u32,
    entries: &[wgpu::BindGroupEntry],
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &pipeline.get_bind_group_layout(set),
        entries,
    })
}

/// A uniform buffer of `span` bytes and its bind group.
fn uniform_slot(
    device: &wgpu::Device,
    pipeline: &wgpu::ComputePipeline,
    span: usize,
) -> UniformSlot {
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("uniforms"),
        size: span as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let resource = buffer.as_entire_binding();
    let entries = [wgpu::BindGroupEntry {
        binding: 0,
        resource,
    }];
    let bind_group = bind_group(device, pipeline, UNIFORM_SET, &entries);
    UniformSlot { buffer, bind_group }
}
