// Copyright (c) 2026 Arches Research Group (MIT, see THIRD_PARTY.md). Ported from GPUEcosys.
//! The simulation on the graphics card (`EcosystemSimulationGPU` of
//! `ecosystem-simulation-gpu.cpp`).
//!
//! Each pass method sets the uniforms the upstream method sets, under the same names, and
//! dispatches over the same grid. A year is recorded into one command encoder, one compute
//! pass per upstream pass, and submitted by [`Backend::sync_end_of_year`], which waits for
//! the device like the upstream `GPUSync`.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use wgpu::util::DeviceExt;

use crate::buffers::{
    Buffers, DIM_LIP, DIM_SEED, Dimensions, END_LGC, END_SGC, SEED_MONTH, START_LGC, START_SGC,
};
use crate::ecosystem_simulation::{Backend, Pass, PassTimes, Settings};
use crate::error::EcosystemError;
use crate::gpu::gpu_shader::{GpuShader, Resources, Uniform};
use crate::gpu::gpu_texture::GpuTexture;
use crate::gpu::gpu_timer::GpuTimer;
use crate::gpu::shader::{ImageAccess, image_accesses};

/// How the graphics backend picks and uses a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GpuOptions {
    /// Graphics interfaces to look for a card on.
    pub backends: wgpu::Backends,
    /// Years that may still be running on the card when a year ends; 0 waits for each
    /// year like upstream. A queue keeps the card busy while the next year is recorded.
    pub years_in_flight: u64,
    /// Compile the shaders with the bounds and loop checks of wgpu. Upstream runs them
    /// unchecked, and so does the default: the light pass is a fifth faster without.
    pub runtime_checks: bool,
    /// Record the time of every pass, when the card has timestamp queries.
    pub timings: bool,
}

impl Default for GpuOptions {
    /// Vulkan, Direct3D 12 or Metal, unless `WGPU_BACKEND` names others; no timings.
    /// A `WGPU_BACKEND` that names none of them makes [`GpuBackend::new`] fail with
    /// [`EcosystemError::Gpu`].
    fn default() -> Self {
        let primary = wgpu::Backends::PRIMARY;
        Self {
            backends: wgpu::Backends::from_env().unwrap_or(primary),
            years_in_flight: 4,
            timings: false,
            runtime_checks: false,
        }
    }
}

/// The compiled passes (`shader_*`).
#[derive(Debug)]
struct Shaders {
    canopy: GpuShader,
    stamp: GpuShader,
    lif: GpuShader,
    regen_layers: GpuShader,
    individuals: GpuShader,
    seeding: GpuShader,
    seed_source: GpuShader,
    s_prob: GpuShader,
    fire: GpuShader,
}

/// The simulation on a graphics card.
#[derive(Debug)]
pub struct GpuBackend {
    device: wgpu::Device,
    queue: wgpu::Queue,
    adapter_info: wgpu::AdapterInfo,
    textures: HashMap<&'static str, GpuTexture>,
    shaders: Shaders,
    timer: Option<GpuTimer>,
    encoder: Option<wgpu::CommandEncoder>,
    /// The grids as last uploaded or read back.
    host: Buffers,
    host_is_current: bool,
    /// Years that may still run on the device when a year ends.
    years_in_flight: u64,
    submitted: u64,
    completed: Arc<AtomicU64>,
    has_wind: bool,
}

/// The textures of `buffers`: name in the shaders, format, size and whether it is an array.
fn texture_table(b: &Buffers) -> [(&'static str, wgpu::TextureFormat, [u32; 3], bool); 14] {
    use wgpu::TextureFormat::{R8Uint, R16Float, R32Float, Rg32Float};
    let d = b.dims;
    let nb = b.nb_species as u32;
    let (g2, g10, g20) = (
        [d.nx2 as u32, d.ny2 as u32],
        [d.nx10 as u32, d.ny10 as u32],
        [d.nx20 as u32, d.ny20 as u32],
    );
    let size = |grid: [u32; 2], layers: u32| [grid[0], grid[1], layers];
    let lips = [DIM_LIP as u32, b.lips_height() as u32, nb];
    [
        (
            "ressources",
            R16Float,
            size(g2, b.resource_layers as u32),
            true,
        ),
        ("boost", R16Float, size(g10, nb), true),
        ("mask", R16Float, size(g2, 1), false),
        ("regenLayers", R32Float, size(g2, nb), true),
        ("species", R8Uint, size(g2, 1), false),
        ("age", R32Float, size(g2, 1), false),
        ("carbonPool", R32Float, size(g2, 1), false),
        ("sProbs", R32Float, size(g20, nb), true),
        ("seedCount", R32Float, size(g20, nb), true),
        ("seedHeight", R32Float, size(g20, nb), true),
        ("canopy", Rg32Float, size(g10, 1), false),
        ("lif", R32Float, size(g2, 1), false),
        ("stamp", Rg32Float, size(g2, 1), false),
        ("lips", R32Float, lips, true),
    ]
}

/// How the passes declare their images on `backend`: read-write on Direct3D 12, for the
/// barriers between passes (see [`ImageAccess`]).
fn image_access(backend: wgpu::Backend) -> ImageAccess {
    if backend == wgpu::Backend::Dx12 {
        ImageAccess::ReadWrite
    } else {
        ImageAccess::Declared
    }
}

/// The storage feature a texture needs for the accesses of the passes.
fn storage_flags(access: wgpu::naga::StorageAccess) -> wgpu::TextureFormatFeatureFlags {
    use wgpu::TextureFormatFeatureFlags as F;
    use wgpu::naga::StorageAccess as A;
    match (access.contains(A::LOAD), access.contains(A::STORE)) {
        (true, true) => F::STORAGE_READ_WRITE,
        (true, false) => F::STORAGE_READ_ONLY,
        (false, true) => F::STORAGE_WRITE_ONLY,
        (false, false) => F::empty(),
    }
}

/// The first texture of `buffers` that `adapter` cannot bind with every access a pass
/// binds it with on its backend (read-only, write-only or read-write), with its format.
///
/// Upstream declares `species`, `age`, `carbonPool` and `regenLayers` without a qualifier,
/// that is read-write, so the check matters on every backend: a Metal card of read-write
/// tier 1 cannot run the passes, and is reported as [`EcosystemError::NoGpu`].
///
/// # Errors
/// [`EcosystemError::Gpu`] when a pass does not parse or validate.
fn unsupported_texture(
    adapter: &wgpu::Adapter,
    buffers: &Buffers,
) -> Result<Option<String>, EcosystemError> {
    let access = image_access(adapter.get_info().backend);
    let accesses = image_accesses(buffers.nb_species, access)?;
    for (name, format, _, _) in texture_table(buffers) {
        let needed = accesses
            .get(name)
            .into_iter()
            .flatten()
            .fold(wgpu::TextureFormatFeatureFlags::empty(), |all, a| {
                all | storage_flags(*a)
            });
        let flags = adapter.get_texture_format_features(format).flags;
        if !flags.contains(needed) {
            return Ok(Some(format!("{name} ({format:?}, {needed:?})")));
        }
    }
    Ok(None)
}

/// `options.backends` restricted to the interfaces this build has.
///
/// # Errors
/// [`EcosystemError::Gpu`] when none is left, which an unknown or unbuilt name in
/// `WGPU_BACKEND` gives.
fn usable_backends(options: &GpuOptions) -> Result<wgpu::Backends, EcosystemError> {
    let backends = options.backends & wgpu::Instance::enabled_backend_features();
    if backends.is_empty() {
        let named = std::env::var("WGPU_BACKEND")
            .map(|v| format!(" (WGPU_BACKEND={v})"))
            .unwrap_or_default();
        return Err(EcosystemError::Gpu(format!(
            "no graphics interface of this build is selected{named}: use vulkan, dx12 or metal"
        )));
    }
    Ok(backends)
}

/// A device of the first card of `options.backends` that can run the passes on `buffers`.
fn request_device(
    options: &GpuOptions,
    buffers: &Buffers,
) -> Result<(wgpu::Device, wgpu::Queue, wgpu::AdapterInfo), EcosystemError> {
    let fail = |e: &dyn std::fmt::Display| EcosystemError::NoGpu(e.to_string());
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle_from_env();
    descriptor.backends = usable_backends(options)?;
    let instance = wgpu::Instance::new(descriptor);
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        ..wgpu::RequestAdapterOptions::default()
    }))
    .map_err(|e| fail(&e))?;
    let formats = wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES;
    if !adapter.features().contains(formats) {
        return Err(fail(
            &"the card cannot use the storage formats of the simulation",
        ));
    }
    if let Some(texture) = unsupported_texture(&adapter, buffers)? {
        return Err(fail(&format!("the card cannot bind the image {texture}")));
    }
    let timestamps = adapter.features() & wgpu::Features::TIMESTAMP_QUERY;
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("arbrume ecosystem"),
        required_features: formats | timestamps,
        required_limits: adapter.limits(),
        ..wgpu::DeviceDescriptor::default()
    }))
    .map_err(|e| fail(&e))?;
    Ok((device, queue, adapter.get_info()))
}

impl GpuBackend {
    /// Uploads `buffers` to a graphics card and compiles the passes (`Init`, `LoadParams`,
    /// `LoadResources` and `CompileShaders`).
    ///
    /// # Errors
    /// [`EcosystemError::Gpu`] without a suitable card, or when a shader is rejected.
    pub fn new(buffers: Buffers, options: &GpuOptions) -> Result<Self, EcosystemError> {
        let (device, queue, adapter_info) = request_device(options, &buffers)?;
        let mut textures = HashMap::new();
        for (name, format, size, arrayed) in texture_table(&buffers) {
            let texture = GpuTexture::generate(&device, name, format, size, arrayed);
            textures.insert(name, texture);
        }
        let storage = |label, contents: &[u8]| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents,
                usage: wgpu::BufferUsages::STORAGE,
            })
        };
        let gpu_buffers = HashMap::from([
            (
                "sParams",
                storage("sParams", bytemuck::cast_slice(&buffers.s_params)),
            ),
            (
                "tempBounds",
                storage("tempBounds", bytemuck::cast_slice(&buffers.temp_bounds)),
            ),
            (
                "lipRadius",
                storage("lipRadius", bytemuck::cast_slice(&buffers.lip_radius)),
            ),
        ]);
        let resources = Resources {
            textures: &textures,
            buffers: &gpu_buffers,
            runtime_checks: options.runtime_checks,
            access: image_access(adapter_info.backend),
        };
        let nb = buffers.nb_species;
        let compile = |file, slots| GpuShader::new(&device, file, nb, &resources, slots);
        let shaders = Shaders {
            canopy: compile("compute_canopy.glsl", 1)?,
            stamp: compile("compute_stamp.glsl", 1)?,
            lif: compile("compute_lif.glsl", 1)?,
            regen_layers: compile("compute_regenLayers.glsl", 1)?,
            individuals: compile("compute_individuals.glsl", 9)?,
            seeding: compile("compute_seeding.glsl", 1)?,
            seed_source: compile("compute_seedsource.glsl", 1)?,
            s_prob: compile("compute_sprob.glsl", 1)?,
            fire: compile("compute_fire.glsl", 1)?,
        };
        let timestamps = device.features().contains(wgpu::Features::TIMESTAMP_QUERY);
        let timer = (options.timings && timestamps).then(|| GpuTimer::new(&device, &queue));
        let mut backend = Self {
            has_wind: buffers.resource_layers > 12,
            host: buffers,
            host_is_current: true,
            years_in_flight: options.years_in_flight,
            submitted: 0,
            completed: Arc::new(AtomicU64::new(0)),
            device,
            queue,
            adapter_info,
            textures,
            shaders,
            timer,
            encoder: None,
        };
        backend.upload();
        Ok(backend)
    }

    /// Name of the card and of the interface the simulation runs on.
    #[must_use]
    pub fn adapter(&self) -> String {
        let info = &self.adapter_info;
        format!(
            "{} ({:?}, driver {})",
            info.name, info.backend, info.driver_info
        )
    }

    /// Whether the time of the passes is recorded.
    #[must_use]
    pub fn has_timings(&self) -> bool {
        self.timer.is_some()
    }

    /// Sends every grid of the host copy to the card.
    fn upload(&mut self) {
        let (b, q) = (&self.host, &self.queue);
        let texture = |name: &str| &self.textures[name];
        texture("ressources").set_data_r16f(q, &b.resources);
        texture("boost").set_data_r16f(q, &b.boost);
        texture("mask").set_data_r16f(q, &b.mask);
        texture("species").set_data(q, &b.species);
        let floats: [(&str, &[f32]); 8] = [
            ("regenLayers", &b.regen_layers),
            ("age", &b.age),
            ("carbonPool", &b.carbon_pool),
            ("sProbs", &b.s_probs),
            ("seedCount", &b.seed_count),
            ("seedHeight", &b.seed_height),
            ("lif", &b.lif),
            ("lips", &b.lips),
        ];
        for (name, data) in floats {
            texture(name).set_data(q, bytemuck::cast_slice(data));
        }
        texture("canopy").set_data(q, bytemuck::cast_slice(&b.canopy));
        texture("stamp").set_data(q, bytemuck::cast_slice(&b.stamp));
        self.host_is_current = true;
    }

    /// Reads the grids the passes write into the host copy.
    fn download(&mut self) -> Result<(), EcosystemError> {
        self.submit(0)?;
        let (device, queue) = (&self.device, &self.queue);
        let read = |name: &str| {
            let data = self.textures[name].get_data(device, queue);
            data.map_err(EcosystemError::Gpu)
        };
        let floats = |name: &str| read(name).map(|bytes| bytemuck::pod_collect_to_vec(&bytes));
        let pairs = |name: &str| read(name).map(|bytes| bytemuck::pod_collect_to_vec(&bytes));
        let b = &mut self.host;
        b.species = read("species")?;
        b.regen_layers = floats("regenLayers")?;
        b.age = floats("age")?;
        b.carbon_pool = floats("carbonPool")?;
        b.s_probs = floats("sProbs")?;
        b.seed_count = floats("seedCount")?;
        b.seed_height = floats("seedHeight")?;
        b.lif = floats("lif")?;
        b.canopy = pairs("canopy")?;
        b.stamp = pairs("stamp")?;
        self.host_is_current = true;
        Ok(())
    }

    /// Records one compute pass into the encoder of the year, timed as `pass`.
    fn record(&mut self, pass: Option<Pass>, run: impl FnOnce(&Shaders, &mut wgpu::ComputePass)) {
        let device = &self.device;
        let encoder = self.encoder.get_or_insert_with(|| {
            device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default())
        });
        let timer = self.timer.as_ref();
        let mut compute = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: pass.map(Pass::name),
            timestamp_writes: pass.and_then(|p| timer.map(|t| t.writes(p))),
        });
        run(&self.shaders, &mut compute);
        self.host_is_current = false;
    }

    /// Submits what is recorded, then waits until at most `in_flight` submissions are
    /// still running on the device.
    ///
    /// The wait polls instead of blocking: a blocking wait sleeps in steps of the system
    /// timer, which on some drivers is several times the few milliseconds a year takes.
    fn submit(&mut self, in_flight: u64) -> Result<(), EcosystemError> {
        if let Some(encoder) = self.encoder.take() {
            self.queue.submit([encoder.finish()]);
            self.submitted += 1;
            let completed = Arc::clone(&self.completed);
            self.queue.on_submitted_work_done(move || {
                completed.fetch_add(1, Ordering::Release);
            });
        }
        while self.submitted - self.completed.load(Ordering::Acquire) > in_flight {
            let status = self.device.poll(wgpu::PollType::Poll);
            status.map_err(|e| EcosystemError::Gpu(e.to_string()))?;
            std::hint::spin_loop();
        }
        Ok(())
    }

    /// The uniforms of the climate change and the wind, shared by three passes.
    fn climate_uniforms(&self, st: &Settings) -> [(&'static str, Uniform); 7] {
        [
            ("tempChange", Uniform::Float(st.temp_change)),
            ("moistChange", Uniform::Float(st.moist_change)),
            ("tempChangeEnd", Uniform::Int(st.temp_change_end)),
            ("tempChangeStart", Uniform::Int(st.temp_change_start)),
            ("moistChangeEnd", Uniform::Int(st.moist_change_end)),
            ("moistChangeStart", Uniform::Int(st.moist_change_start)),
            (
                "useWind",
                Uniform::Int(i32::from(self.has_wind && st.use_wind)),
            ),
        ]
    }

    /// `ComputeStamp`.
    fn compute_stamp(&mut self) {
        let d = self.host.dims;
        let uniforms = grid_uniforms(d.nx2, d.ny2);
        self.shaders.stamp.set_uniforms(&self.queue, 0, &uniforms);
        self.record(Some(Pass::Stamp), |s, pass| {
            s.stamp.dispatch(pass, 0, d.nx2, d.ny2);
        });
    }

    /// `ComputeSeedSource`.
    fn compute_seed_source(&mut self) {
        let d = self.host.dims;
        let mut uniforms = grid_uniforms(d.nx20, d.ny20).to_vec();
        uniforms.extend([("gx", Uniform::Int(d.nx2)), ("gy", Uniform::Int(d.ny2))]);
        self.shaders
            .seed_source
            .set_uniforms(&self.queue, 0, &uniforms);
        self.record(Some(Pass::SeedSource), |s, pass| {
            s.seed_source.dispatch(pass, 0, d.nx20, d.ny20);
        });
    }
}

/// The `nx` and `ny` uniforms.
fn grid_uniforms(nx: i32, ny: i32) -> [(&'static str, Uniform); 2] {
    [("nx", Uniform::Int(nx)), ("ny", Uniform::Int(ny))]
}

/// The growth cycle uniforms.
fn cycle_uniforms() -> [(&'static str, Uniform); 4] {
    [
        ("start_lgc", Uniform::Int(START_LGC)),
        ("end_lgc", Uniform::Int(END_LGC)),
        ("start_sgc", Uniform::Int(START_SGC)),
        ("end_sgc", Uniform::Int(END_SGC)),
    ]
}

impl Backend for GpuBackend {
    fn begin_year(&mut self) {}

    fn compute_canopy_height(&mut self, _settings: &Settings) {
        let d = self.host.dims;
        let mut uniforms = grid_uniforms(d.nx2, d.ny2).to_vec();
        uniforms.extend([("cx", Uniform::Int(d.nx10)), ("cy", Uniform::Int(d.ny10))]);
        self.shaders.canopy.set_uniforms(&self.queue, 0, &uniforms);
        self.record(Some(Pass::Canopy), |s, pass| {
            s.canopy.dispatch(pass, 0, d.nx10, d.ny10);
        });
    }

    fn compute_lif(&mut self, _settings: &Settings) {
        self.compute_stamp();
        let d = self.host.dims;
        let mut uniforms = grid_uniforms(d.nx2, d.ny2).to_vec();
        uniforms.extend([
            ("N", Uniform::Int(DIM_LIP)),
            ("R", Uniform::Int(self.host.max_lip_radius)),
            ("nbLips", Uniform::Int(self.host.max_lips)),
        ]);
        self.shaders.lif.set_uniforms(&self.queue, 0, &uniforms);
        self.record(Some(Pass::Lif), |s, pass| {
            s.lif.dispatch(pass, 0, d.nx2, d.ny2);
        });
    }

    fn step_regen_layers(&mut self, st: &Settings) {
        let d = self.host.dims;
        let mut uniforms = grid_uniforms(d.nx2, d.ny2).to_vec();
        uniforms.extend(cycle_uniforms());
        uniforms.extend(self.climate_uniforms(st));
        uniforms.extend([
            ("year", Uniform::Int(st.year)),
            ("limit", Uniform::Float(st.limit)),
        ]);
        self.shaders
            .regen_layers
            .set_uniforms(&self.queue, 0, &uniforms);
        self.record(Some(Pass::RegenLayers), |s, pass| {
            s.regen_layers.dispatch(pass, 0, d.nx2, d.ny2);
        });
    }

    fn step_individuals(&mut self, st: &Settings) {
        let d = self.host.dims;
        let mut uniforms = grid_uniforms(d.nx2, d.ny2).to_vec();
        uniforms.extend(cycle_uniforms());
        uniforms.extend(self.climate_uniforms(st));
        uniforms.extend([
            ("year", Uniform::Int(st.year)),
            ("N", Uniform::Int(DIM_LIP)),
            ("checkDeath", Uniform::Int(i32::from(st.do_death))),
            ("nbLips", Uniform::Int(self.host.max_lips)),
            ("monthIndex", Uniform::Int(0)),
        ]);
        for i in 0..9 {
            uniforms.last_mut().expect("monthIndex").1 = Uniform::Int(i);
            self.shaders
                .individuals
                .set_uniforms(&self.queue, i as usize, &uniforms);
        }
        self.record(Some(Pass::Individuals), |s, pass| {
            for i in 0..9 {
                s.individuals.dispatch(pass, i, d.nx2, d.ny2);
            }
        });
    }

    fn seeding(&mut self, st: &Settings) {
        let d = self.host.dims;
        let mut uniforms = grid_uniforms(d.nx2, d.ny2).to_vec();
        uniforms.extend(self.climate_uniforms(st));
        uniforms.extend([
            ("year", Uniform::Int(st.year)),
            ("seedMonth", Uniform::Int(SEED_MONTH - START_LGC)),
        ]);
        self.shaders.seeding.set_uniforms(&self.queue, 0, &uniforms);
        self.record(Some(Pass::Seeding), |s, pass| {
            s.seeding.dispatch(pass, 0, d.nx2, d.ny2);
        });
    }

    fn compute_seed_prob(&mut self, _settings: &Settings) {
        self.compute_seed_source();
        let d = self.host.dims;
        let mut uniforms = grid_uniforms(d.nx20, d.ny20).to_vec();
        uniforms.push(("N", Uniform::Int(DIM_SEED)));
        self.shaders.s_prob.set_uniforms(&self.queue, 0, &uniforms);
        self.record(Some(Pass::SeedProb), |s, pass| {
            s.s_prob.dispatch(pass, 0, d.nx20, d.ny20);
        });
    }

    fn step_fire(&mut self, st: &Settings) {
        let d: Dimensions = self.host.dims;
        let [min_h, max_h] = self.host.height_range;
        let mut uniforms = grid_uniforms(d.nx2, d.ny2).to_vec();
        uniforms.extend([
            ("year", Uniform::Int(st.year)),
            ("minH", Uniform::Float(min_h)),
            ("maxH", Uniform::Float(max_h)),
            ("windDirX", Uniform::Float(st.wind_dir[0])),
            ("windDirY", Uniform::Float(st.wind_dir[1])),
            ("windSpeed", Uniform::Float(st.wind_speed)),
            (
                "useWind",
                Uniform::Int(i32::from(self.has_wind && st.use_wind)),
            ),
        ]);
        self.shaders.fire.set_uniforms(&self.queue, 0, &uniforms);
        self.record(None, |s, pass| s.fire.dispatch(pass, 0, d.nx2, d.ny2));
    }

    fn sync_end_of_year(&mut self) -> Result<(), EcosystemError> {
        let mut full = false;
        if let (Some(timer), Some(encoder)) = (self.timer.as_mut(), self.encoder.as_mut()) {
            full = timer.end_year(encoder);
        }
        self.submit(self.years_in_flight)?;
        if let Some(timer) = self.timer.as_mut().filter(|_| full) {
            timer
                .flush(&self.device, &self.queue)
                .map_err(EcosystemError::Gpu)?;
        }
        Ok(())
    }

    fn sync(&mut self) -> Result<(), EcosystemError> {
        self.submit(0)
    }

    fn state(&mut self) -> Result<&Buffers, EcosystemError> {
        if !self.host_is_current {
            self.download()?;
        }
        Ok(&self.host)
    }

    fn load_state(&mut self, buffers: &Buffers) -> Result<(), EcosystemError> {
        let same = buffers.dims == self.host.dims
            && buffers.nb_species == self.host.nb_species
            && buffers.resource_layers == self.host.resource_layers
            && buffers.lips.len() == self.host.lips.len();
        if !same {
            let reason = "the grids to load have another size than those of the card";
            return Err(EcosystemError::Scene(reason.to_owned()));
        }
        self.submit(0)?;
        self.host = buffers.clone();
        self.upload();
        Ok(())
    }

    fn collect_timings(&mut self) -> Result<Vec<PassTimes>, EcosystemError> {
        let Some(timer) = self.timer.as_mut() else {
            return Ok(Vec::new());
        };
        timer
            .flush(&self.device, &self.queue)
            .map_err(EcosystemError::Gpu)?;
        Ok(timer.take_history())
    }
}
