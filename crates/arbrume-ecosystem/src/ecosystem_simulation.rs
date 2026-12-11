// Copyright (c) 2026 Arches Research Group (MIT, see THIRD_PARTY.md). Ported from GPUEcosys.
//! The simulation loop (`EcosystemSimulation` of `ecosystem-simulation.h` and
//! `ecosystem-simulation.cpp`).
//!
//! A year runs the passes in the upstream order: canopy height, light field (stamp, then
//! gather), regeneration layers, nine months of mature trees, seeding, seed probability
//! (seed source, then kernel). A [`Backend`] provides the passes; [`EcosystemSimulation`]
//! owns the year, the climate change and the switches, and turns the grids into trees.

use crate::buffers::Buffers;
use crate::data::MAX_SPECIES;
use crate::ecosystem_data::EcosystemData;
use crate::error::EcosystemError;
use crate::include::common::coord;
use crate::include::encoding::{BURNING, decode_species, encode_burn_flag};

/// The timed passes of a year, in the order of `GPUTimer::Pass`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pass {
    /// `compute_canopy.glsl`.
    Canopy,
    /// `compute_stamp.glsl`.
    Stamp,
    /// `compute_lif.glsl`.
    Lif,
    /// `compute_regenLayers.glsl`.
    RegenLayers,
    /// `compute_individuals.glsl`, nine dispatches.
    Individuals,
    /// `compute_seeding.glsl`.
    Seeding,
    /// `compute_seedsource.glsl`.
    SeedSource,
    /// `compute_sprob.glsl`.
    SeedProb,
}

/// Number of timed passes (`GPUTimer::PassCount`).
pub const PASS_COUNT: usize = 8;

impl Pass {
    /// Every pass, in order.
    pub const ALL: [Self; PASS_COUNT] = [
        Self::Canopy,
        Self::Stamp,
        Self::Lif,
        Self::RegenLayers,
        Self::Individuals,
        Self::Seeding,
        Self::SeedSource,
        Self::SeedProb,
    ];

    /// The name of the pass in the upstream timing report.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Canopy => "Canopy",
            Self::Stamp => "Stamp",
            Self::Lif => "LIF",
            Self::RegenLayers => "RegenLayers",
            Self::Individuals => "Individuals",
            Self::Seeding => "Seeding",
            Self::SeedSource => "SeedSource",
            Self::SeedProb => "SeedProb",
        }
    }
}

/// Nanoseconds spent in each pass over one year (`GPUTimer::PassTimes`).
pub type PassTimes = [u64; PASS_COUNT];

/// The year, the climate change, the wind and the switches of a simulation (the protected
/// members of `EcosystemSimulation`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    /// Current year.
    pub year: i32,
    /// Change of temperature in degrees Celsius, added.
    pub temp_change: f32,
    /// Year the temperature starts to change.
    pub temp_change_start: i32,
    /// Year the temperature change is complete; no change unless positive.
    pub temp_change_end: i32,
    /// Change of the moisture index, a factor.
    pub moist_change: f32,
    /// Year the moisture starts to change.
    pub moist_change_start: i32,
    /// Year the moisture change is complete; no change unless positive.
    pub moist_change_end: i32,
    /// Direction the wind blows to, for the fire.
    pub wind_dir: [f32; 2],
    /// Wind speed, for the fire.
    pub wind_speed: f32,
    /// Mature trees may die (`doDeath`).
    pub do_death: bool,
    /// The wind map limits the vigor, when the scene has one (`useWind`).
    pub use_wind: bool,
    /// Height in meters at which a sapling becomes a mature tree (`limit`).
    pub limit: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            year: 0,
            temp_change: 0.0,
            temp_change_start: -1,
            temp_change_end: -1,
            moist_change: 1.0,
            moist_change_start: -1,
            moist_change_end: -1,
            wind_dir: [1.0, 0.0],
            wind_speed: 0.0,
            do_death: true,
            use_wind: false,
            limit: 4.0,
        }
    }
}

/// The passes of the simulation on some device (the virtual methods of
/// `EcosystemSimulation`, implemented upstream by `EcosystemSimulationGPU`).
pub trait Backend {
    /// Starts the timing of a year (`BeginGPUTimingFrame`).
    fn begin_year(&mut self);
    /// `ComputeCanopyHeight`.
    fn compute_canopy_height(&mut self, settings: &Settings);
    /// `ComputeLIF`: the stamp, then the gather.
    fn compute_lif(&mut self, settings: &Settings);
    /// `StepRegenLayers`.
    fn step_regen_layers(&mut self, settings: &Settings);
    /// `StepIndividuals`: the whole growth season.
    fn step_individuals(&mut self, settings: &Settings);
    /// `Seeding`.
    fn seeding(&mut self, settings: &Settings);
    /// `ComputeSeedProb`: the seed source, then the kernel.
    fn compute_seed_prob(&mut self, settings: &Settings);
    /// `StepFire`.
    fn step_fire(&mut self, settings: &Settings);
    /// Ends a year (`SyncEndOfYear`): a device may wait for it, or let a bounded number
    /// of years queue up.
    ///
    /// # Errors
    /// [`EcosystemError::Gpu`] when the device failed.
    fn sync_end_of_year(&mut self) -> Result<(), EcosystemError>;
    /// Waits until everything asked of the device is done (`GPUSync`).
    ///
    /// # Errors
    /// [`EcosystemError::Gpu`] when the device failed.
    fn sync(&mut self) -> Result<(), EcosystemError>;
    /// The grids as they are now; a graphics backend reads them back.
    ///
    /// # Errors
    /// [`EcosystemError::Gpu`] when the readback failed.
    fn state(&mut self) -> Result<&Buffers, EcosystemError>;
    /// Replaces the grids.
    ///
    /// # Errors
    /// [`EcosystemError::Scene`] when the sizes differ from the current grids.
    fn load_state(&mut self, buffers: &Buffers) -> Result<(), EcosystemError>;
    /// The time of every pass for each year since the last call (`CollectGPUTimings`).
    ///
    /// # Errors
    /// [`EcosystemError::Gpu`] when the readback failed.
    fn collect_timings(&mut self) -> Result<Vec<PassTimes>, EcosystemError>;
}

/// A mature tree (`TreeInfo`, with the diameter and the age the upstream statistics
/// derive).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TreeInfo {
    /// Index of the species.
    pub s: usize,
    /// Height, in meters.
    pub h: f64,
    /// Column of the 2 m cell.
    pub cx: i32,
    /// Row of the 2 m cell.
    pub cy: i32,
    /// Center of the cell along `x`, in meters from the first column of the terrain.
    pub x: f64,
    /// Center of the cell along `y`, in meters from the first row of the terrain.
    pub y: f64,
    /// Carbon pool, at most 1: below 0 the tree is under stress.
    pub c: f64,
    /// Nominal age: the argument of the growth function that gives [`Self::h`].
    pub age: f64,
    /// Diameter at breast height, in meters.
    pub dbh: f64,
}

/// The mature trees of `buffers` (`EcosystemSimulation::ComputeTreeInstances`).
#[must_use]
pub fn compute_tree_instances(buffers: &Buffers, ecosystem: &EcosystemData) -> Vec<TreeInfo> {
    let nx = buffers.dims.nx2;
    let mut instances = Vec::new();
    for (i, byte) in buffers.species.iter().enumerate() {
        let s = decode_species(*byte) as usize;
        let a = f64::from(buffers.age[i]);
        let Some(plant) = ecosystem.plants.get(s).filter(|_| a >= 0.0) else {
            continue;
        };
        let h = plant.growth_function(a);
        let (cx, cy) = (coord(i) % nx, coord(i) / nx);
        instances.push(TreeInfo {
            s,
            h,
            cx,
            cy,
            x: f64::from(cx) * 2.0 + 1.0,
            y: f64::from(cy) * 2.0 + 1.0,
            c: f64::from(buffers.carbon_pool[i]),
            age: a,
            dbh: plant.get_dbh(plant.get_allom_age(h)),
        });
    }
    instances
}

/// Number of mature trees of `buffers` (`EcosystemSimulation::GetNbTrees`).
#[must_use]
pub fn get_nb_trees(buffers: &Buffers) -> usize {
    let cells = buffers.species.iter().zip(&buffers.age);
    let alive = cells.filter(|(s, a)| decode_species(**s) < MAX_SPECIES && **a >= 0.0);
    alive.count()
}

/// A position in `[-1, 1]` from a cell and an axis: the jitter of the upstream tree
/// drawings (`EcosystemSimulation::Hash` and `DrawSymbolicDisk`).
#[must_use]
pub fn jitter(cx: i32, cy: i32, axis: u32) -> f64 {
    let (x, y) = (cx as u32, cy as u32);
    let mut h = x
        .wrapping_mul(374_761_393)
        .wrapping_add(y.wrapping_mul(668_265_263))
        .wrapping_add(axis.wrapping_mul(1_446_648_777));
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    f64::from(h ^ (h >> 16)) / 4_294_967_295.0 * 2.0 - 1.0
}

/// A simulation on a backend.
#[derive(Debug)]
pub struct EcosystemSimulation<B: Backend> {
    /// The passes.
    pub backend: B,
    /// Year, climate change and switches.
    pub settings: Settings,
}

impl<B: Backend> EcosystemSimulation<B> {
    /// A simulation at year 0 with the default settings.
    pub fn new(backend: B) -> Self {
        let settings = Settings::default();
        Self { backend, settings }
    }

    /// Simulates `nb` years (`SimulateYear`).
    ///
    /// # Errors
    /// [`EcosystemError::Gpu`] when the device failed.
    pub fn simulate_year(&mut self, nb: usize) -> Result<(), EcosystemError> {
        for _ in 0..nb {
            let st = self.settings;
            self.backend.begin_year();
            if st.limit <= 100.0 {
                self.backend.compute_canopy_height(&st);
                self.backend.compute_lif(&st);
            }
            self.backend.step_regen_layers(&st);
            if st.limit <= 100.0 {
                self.backend.step_individuals(&st);
            }
            self.backend.seeding(&st);
            self.backend.compute_seed_prob(&st);
            self.backend.sync_end_of_year()?;
            self.settings.year += 1;
        }
        self.backend.sync()
    }

    /// Advances the fire by `iterations` steps (`SimulateFire`).
    ///
    /// # Errors
    /// [`EcosystemError::Gpu`] when the device failed.
    pub fn simulate_fire(&mut self, iterations: usize) -> Result<(), EcosystemError> {
        for _ in 0..iterations {
            self.backend.step_fire(&self.settings);
        }
        self.backend.sync()
    }

    /// Sets the 2 m cell `(x, y)` on fire (`StartFire`).
    ///
    /// # Errors
    /// [`EcosystemError::Scene`] when the cell is outside the grid, [`EcosystemError::Gpu`]
    /// when the device failed.
    pub fn start_fire(&mut self, x: i32, y: i32) -> Result<(), EcosystemError> {
        let mut buffers = self.backend.state()?.clone();
        let d = buffers.dims;
        if x < 0 || y < 0 || x >= d.nx2 || y >= d.ny2 {
            return Err(EcosystemError::Scene(format!(
                "no cell ({x}, {y}) to set on fire"
            )));
        }
        let cell = (x + d.nx2 * y) as usize;
        buffers.species[cell] = encode_burn_flag(buffers.species[cell], BURNING);
        self.backend.load_state(&buffers)
    }

    /// `SetTempChange`: `change` degrees Celsius more between the years `start` and `end`.
    pub fn set_temp_change(&mut self, change: f32, start: i32, end: i32) {
        self.settings.temp_change = change;
        self.settings.temp_change_start = start;
        self.settings.temp_change_end = end;
    }

    /// `SetMoistChange`: the moisture times `change` between the years `start` and `end`.
    pub fn set_moist_change(&mut self, change: f32, start: i32, end: i32) {
        self.settings.moist_change = change;
        self.settings.moist_change_start = start;
        self.settings.moist_change_end = end;
    }

    /// The mature trees (`GetTreeInstances`).
    ///
    /// # Errors
    /// [`EcosystemError::Gpu`] when the readback failed.
    pub fn get_tree_instances(
        &mut self,
        ecosystem: &EcosystemData,
    ) -> Result<Vec<TreeInfo>, EcosystemError> {
        Ok(compute_tree_instances(self.backend.state()?, ecosystem))
    }

    /// Number of mature trees (`GetNbTrees`).
    ///
    /// # Errors
    /// [`EcosystemError::Gpu`] when the readback failed.
    pub fn get_nb_trees(&mut self) -> Result<usize, EcosystemError> {
        Ok(get_nb_trees(self.backend.state()?))
    }
}
