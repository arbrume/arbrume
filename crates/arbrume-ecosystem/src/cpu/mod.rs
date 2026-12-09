// Copyright (c) 2026 Arches Research Group (MIT, see THIRD_PARTY.md). Ported from GPUEcosys.
//! The processor backend: every pass as a function over the shared grids, one module per
//! upstream compute shader, parallel over rows with rayon.
//!
//! A pass reads and writes exactly what its shader does, in the same order of floating
//! point operations. Every pass but the fire writes only the cell it computes, so the row
//! split changes nothing and the result does not depend on the thread count. The fire
//! ignites neighbours: [`compute_fire`] documents how its outcome is made deterministic.

pub mod compute_canopy;
pub mod compute_fire;
pub mod compute_individuals;
pub mod compute_lif;
pub mod compute_regen_layers;
pub mod compute_seeding;
pub mod compute_seedsource;
pub mod compute_sprob;
pub mod compute_stamp;

use std::time::Instant;

use crate::buffers::Buffers;
use crate::ecosystem_simulation::{Backend, Pass, PassTimes, Settings};
use crate::error::EcosystemError;

/// The simulation on the processor.
#[derive(Debug, Clone)]
pub struct CpuBackend {
    /// The grids.
    pub buffers: Buffers,
    history: Vec<PassTimes>,
}

impl CpuBackend {
    /// A backend that owns `buffers`.
    #[must_use]
    pub fn new(buffers: Buffers) -> Self {
        let history = Vec::new();
        Self { buffers, history }
    }

    /// Runs `pass` and adds its duration to the current year.
    fn timed(&mut self, pass: Pass, run: impl FnOnce(&mut Buffers)) {
        let start = Instant::now();
        run(&mut self.buffers);
        if let Some(year) = self.history.last_mut() {
            year[pass as usize] += start.elapsed().as_nanos() as u64;
        }
    }
}

/// The inputs of `ComputeVigor` borrowed from the grids a pass does not write.
macro_rules! abiotics {
    ($buffers:expr, $settings:expr) => {
        Abiotics {
            dims: $buffers.dims,
            ressources: &$buffers.resources,
            boost: &$buffers.boost,
            canopy: &$buffers.canopy,
            temp_bounds: &$buffers.temp_bounds,
            s_params: &$buffers.s_params,
            settings: $settings,
            use_wind: $settings.use_wind && $buffers.resource_layers > 12,
        }
    };
}
pub(crate) use abiotics;

/// The pattern texture borrowed from the grids.
macro_rules! lips {
    ($buffers:expr) => {
        crate::include::lip::Lips {
            texels: &$buffers.lips,
            height: crate::buffers::DIM_LIP * $buffers.max_lips.max(1),
        }
    };
}
pub(crate) use lips;

/// The rows of a layered map: for each row, its slice in every layer.
fn layer_rows(data: &mut [f32], layers: usize, nx: usize, ny: usize) -> Vec<Vec<&mut [f32]>> {
    let mut rows: Vec<Vec<&mut [f32]>> = (0..ny).map(|_| Vec::with_capacity(layers)).collect();
    for layer in data.chunks_exact_mut(nx * ny).take(layers) {
        for (row, slice) in rows.iter_mut().zip(layer.chunks_exact_mut(nx)) {
            row.push(slice);
        }
    }
    rows
}

impl Backend for CpuBackend {
    fn begin_year(&mut self) {
        self.history.push(PassTimes::default());
    }

    fn compute_canopy_height(&mut self, _settings: &Settings) {
        self.timed(Pass::Canopy, compute_canopy::compute_canopy);
    }

    fn compute_lif(&mut self, _settings: &Settings) {
        self.timed(Pass::Stamp, compute_stamp::compute_stamp);
        self.timed(Pass::Lif, compute_lif::compute_lif);
    }

    fn step_regen_layers(&mut self, settings: &Settings) {
        self.timed(Pass::RegenLayers, |b| {
            compute_regen_layers::compute_regen_layers(b, settings);
        });
    }

    fn step_individuals(&mut self, settings: &Settings) {
        self.timed(Pass::Individuals, |b| {
            for month_index in 0..9 {
                compute_individuals::compute_individuals(b, settings, month_index);
            }
        });
    }

    fn seeding(&mut self, settings: &Settings) {
        self.timed(Pass::Seeding, |b| {
            compute_seeding::compute_seeding(b, settings);
        });
    }

    fn compute_seed_prob(&mut self, _settings: &Settings) {
        self.timed(Pass::SeedSource, compute_seedsource::compute_seedsource);
        self.timed(Pass::SeedProb, compute_sprob::compute_sprob);
    }

    fn step_fire(&mut self, settings: &Settings) {
        compute_fire::compute_fire(&mut self.buffers, settings);
    }

    fn sync_end_of_year(&mut self) -> Result<(), EcosystemError> {
        Ok(())
    }

    fn sync(&mut self) -> Result<(), EcosystemError> {
        Ok(())
    }

    fn state(&mut self) -> Result<&Buffers, EcosystemError> {
        Ok(&self.buffers)
    }

    fn load_state(&mut self, buffers: &Buffers) -> Result<(), EcosystemError> {
        self.buffers = buffers.clone();
        Ok(())
    }

    fn collect_timings(&mut self) -> Result<Vec<PassTimes>, EcosystemError> {
        Ok(std::mem::take(&mut self.history))
    }
}
