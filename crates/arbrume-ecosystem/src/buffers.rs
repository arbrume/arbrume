// Copyright (c) 2026 Arches Research Group (MIT, see THIRD_PARTY.md). Ported from GPUEcosys.
//! The grids of a simulation, in the layout of the upstream textures and storage buffers
//! (`EcosystemSimulationGPU` members and `Init`, `LoadParams`, `LoadResources` of
//! `ecosystem-simulation-gpu.cpp`).
//!
//! Both backends use these layouts: the processor backend computes on them directly, the
//! graphics backend uploads them texel for texel and downloads them the same way, so two
//! states can be compared cell by cell. A map is row-major (`x + nx * y`); a map with layers
//! stores them one after the other. Maps the textures hold as 16-bit floats (`R16F`:
//! resources, boost, mask) are rounded to that precision here, once, for both backends.

use arbrume_core::math::DetMath;
use half::f16;

use crate::data::{MAX_SPECIES, SpeciesParams};
use crate::ecosystem_data::EcosystemData;
use crate::error::EcosystemError;
use crate::include::common::coord;
use crate::include::encoding::encode_species;
use crate::resource_map::{ResourceData, ScalarField2};

/// Width of a slot of a light interference pattern, in 2 m cells (`dimLIP`).
pub const DIM_LIP: i32 = 41;
/// Width of the seed dispersal kernel, in 20 m cells (`dimSeed`).
pub const DIM_SEED: i32 = 25;
/// First month of the long growth cycle (`start_lgc`).
pub const START_LGC: i32 = 2;
/// Last month of the long growth cycle (`end_lgc`).
pub const END_LGC: i32 = 10;
/// First month of the short growth cycle (`start_sgc`).
pub const START_SGC: i32 = 3;
/// Last month of the short growth cycle (`end_sgc`).
pub const END_SGC: i32 = 8;
/// Month of the seeding (`seedMonth`).
pub const SEED_MONTH: i32 = 3;
/// Layer of the moisture in the resources.
pub const LAYER_MOISTURE: usize = 9;
/// Layer of the temperature in the resources.
pub const LAYER_TEMPERATURE: usize = 10;
/// Layer of the slope in the resources.
pub const LAYER_SLOPE: usize = 11;
/// Layer of the wind in the resources, when the scene has one.
pub const LAYER_WIND: usize = 12;
/// Seed probability before the first year (`sp_default` of `Init`).
const DEFAULT_SEED_PROB: f32 = 0.1;

/// Grid sizes in cells (`nx2` to `ny20` of `EcosystemSimulation`).
///
/// The coarse grids are rounded up so that the `uv / 5` and `uv / 10` conversions of the
/// passes stay inside them when the terrain is not a multiple of 20 m.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dimensions {
    /// 2 m cells along `x`: species, age, light, regeneration layers, resources.
    pub nx2: i32,
    /// 2 m cells along `y`.
    pub ny2: i32,
    /// 10 m cells along `x`: canopy, boost.
    pub nx10: i32,
    /// 10 m cells along `y`.
    pub ny10: i32,
    /// 20 m cells along `x`: seed probabilities and counts.
    pub nx20: i32,
    /// 20 m cells along `y`.
    pub ny20: i32,
}

impl Dimensions {
    /// The grids of a terrain of `size_x` by `size_y` meters.
    #[must_use]
    pub fn new(size_x: i32, size_y: i32) -> Self {
        let (nx2, ny2) = (size_x / 2, size_y / 2);
        Self {
            nx2,
            ny2,
            nx10: (nx2 + 4) / 5,
            ny10: (ny2 + 4) / 5,
            nx20: (nx2 + 9) / 10,
            ny20: (ny2 + 9) / 10,
        }
    }

    /// Number of 2 m cells.
    #[must_use]
    pub fn cells2(&self) -> usize {
        self.nx2 as usize * self.ny2 as usize
    }

    /// Number of 10 m cells.
    #[must_use]
    pub fn cells10(&self) -> usize {
        self.nx10 as usize * self.ny10 as usize
    }

    /// Number of 20 m cells.
    #[must_use]
    pub fn cells20(&self) -> usize {
        self.nx20 as usize * self.ny20 as usize
    }
}

/// Every grid and table of a simulation.
#[derive(Debug, Clone, PartialEq)]
pub struct Buffers {
    /// Grid sizes.
    pub dims: Dimensions,
    /// Number of species (`nbSpecies`).
    pub nb_species: usize,
    /// Most patterns a species has (`maxLips`).
    pub max_lips: i32,
    /// Largest offset at which a pattern is not zero, in cells (`maxLipRadius`).
    pub max_lip_radius: i32,
    /// Lowest and highest point of the terrain, in meters (`minH`, `maxH` of the fire).
    pub height_range: [f32; 2],
    /// Layers of [`Self::resources`]: 12, or 13 with a wind map.
    pub resource_layers: usize,

    /// Species parameters (`gpu_sParams`).
    pub s_params: Vec<SpeciesParams>,
    /// Coldest and warmest temperature of the nine months of growth (`gpu_tempBounds`).
    pub temp_bounds: Vec<f32>,
    /// Largest offset of a pattern per height bucket, as a prefix maximum (`gpu_lipRadius`).
    pub lip_radius: Vec<i32>,

    /// Sunlight of months 2 to 10, moisture, temperature, slope and wind, 2 m cells, `R16F`
    /// (`gpu_resources`).
    pub resources: Vec<f32>,
    /// Vigor boost per species, 10 m cells, `R16F` (`gpu_boost`).
    pub boost: Vec<f32>,
    /// Cells where nothing may be seeded, 2 m cells, `R16F` (`gpu_mask`).
    pub mask: Vec<f32>,

    /// Nominal age of the mean sapling per species, 2 m cells (`gpu_regenLayers`).
    pub regen_layers: Vec<f32>,
    /// Species in the low 6 bits and burn state in the high 2, 2 m cells (`gpu_species`).
    pub species: Vec<u8>,
    /// Nominal age of the mature tree, 2 m cells (`gpu_age`).
    pub age: Vec<f32>,
    /// Carbon pool of the mature tree, 2 m cells (`gpu_carbonPool`).
    pub carbon_pool: Vec<f32>,

    /// Seed probability per species, 20 m cells (`gpu_sProbs`).
    pub s_probs: Vec<f32>,
    /// Mature trees per species, 20 m cells (`gpu_seedCount`).
    pub seed_count: Vec<f32>,
    /// Sum of their heights per species, 20 m cells (`gpu_seedHeight`).
    pub seed_height: Vec<f32>,
    /// Tallest and mean tree height, 10 m cells (`gpu_canopy`).
    pub canopy: Vec<[f32; 2]>,
    /// Light interference field, 2 m cells (`gpu_lif`).
    pub lif: Vec<f32>,
    /// Shade scale and height bucket of the tree of the cell, 2 m cells (`gpu_stamp`).
    pub stamp: Vec<[f32; 2]>,
    /// Patterns per species: `DIM_LIP` wide, one `DIM_LIP` slot per bucket down the rows
    /// (`gpu_lips`).
    pub lips: Vec<f32>,
}

/// `value` as the nearest 16-bit float.
#[must_use]
pub fn r16f(value: f32) -> f32 {
    f16::from_f32(value).to_f32()
}

impl Buffers {
    /// The grids of a scene before the first year (`EcosystemSimulation::Load`, then
    /// `Init`, `LoadParams` and `LoadResources`).
    ///
    /// # Errors
    /// [`EcosystemError::Scene`] without species, with more than [`MAX_SPECIES`], with a
    /// pattern wider than [`DIM_LIP`]; [`EcosystemError::Environment`] when a map has the
    /// wrong size.
    pub fn new(
        resources: &ResourceData,
        ecosystem: &EcosystemData,
    ) -> Result<Self, EcosystemError> {
        resources.validate()?;
        let nb_species = ecosystem.size();
        if nb_species == 0 || nb_species > MAX_SPECIES as usize {
            return Err(EcosystemError::Scene(format!(
                "{nb_species} species, the simulation takes 1 to {MAX_SPECIES}"
            )));
        }
        let dims = Dimensions::new(resources.size[0] as i32, resources.size[1] as i32);
        let radii = LipRadii::new(ecosystem)?;
        let mut buffers = Self {
            dims,
            nb_species,
            max_lips: radii.max_lips,
            max_lip_radius: radii.max_radius,
            height_range: resources.height_field.get_range().into(),
            resource_layers: 12 + usize::from(resources.wind_map.is_some()),
            s_params: ecosystem.plants.iter().map(SpeciesParams::from).collect(),
            temp_bounds: Vec::new(),
            lip_radius: radii.per_bucket,
            resources: Vec::new(),
            boost: vec![0.0; nb_species * dims.cells10()],
            mask: resources.mask_map.field.iter().map(|v| r16f(*v)).collect(),
            regen_layers: vec![0.0; nb_species * dims.cells2()],
            species: vec![MAX_SPECIES as u8; dims.cells2()],
            age: vec![0.0; dims.cells2()],
            carbon_pool: vec![0.0; dims.cells2()],
            s_probs: vec![DEFAULT_SEED_PROB; nb_species * dims.cells20()],
            seed_count: vec![0.0; nb_species * dims.cells20()],
            seed_height: vec![0.0; nb_species * dims.cells20()],
            canopy: vec![[0.0; 2]; dims.cells10()],
            lif: vec![1.0; dims.cells2()],
            stamp: vec![[0.0; 2]; dims.cells2()],
            lips: Vec::new(),
        };
        buffers.load_lips(ecosystem);
        buffers.load_resources(resources);
        Ok(buffers)
    }

    /// Height of the pattern texture: one slot per bucket.
    #[must_use]
    pub fn lips_height(&self) -> usize {
        (DIM_LIP * self.max_lips.max(1)) as usize
    }

    /// Fills [`Self::lips`]: each pattern centered in its slot (the loop of `Init`).
    fn load_lips(&mut self, ecosystem: &EcosystemData) {
        let (width, layer) = (DIM_LIP as usize, DIM_LIP as usize * self.lips_height());
        self.lips = vec![0.0; self.nb_species * layer];
        for (s, plant) in ecosystem.plants.iter().enumerate() {
            for (j, lip) in plant.lips.iter().enumerate() {
                let t = (width - lip.size) / 2;
                for (row, values) in lip.values.chunks_exact(lip.size).enumerate() {
                    let start = s * layer + (t + j * width + row) * width + t;
                    self.lips[start..start + lip.size].copy_from_slice(values);
                }
            }
        }
    }

    /// Fills [`Self::resources`] and [`Self::temp_bounds`] (`LoadResources`).
    pub fn load_resources(&mut self, resources: &ResourceData) {
        let slope = resources.slope();
        let temps = &resources.temp_map;
        let mut layers: Vec<&ScalarField2> = Vec::with_capacity(self.resource_layers);
        self.temp_bounds.clear();
        for i in 0..9 {
            let m = i + START_LGC as usize;
            layers.push(&resources.sun_map[m]);
            self.temp_bounds.push(temps.min_temps[m] as f32);
            self.temp_bounds.push(temps.max_temps[m] as f32);
        }
        layers.extend([&resources.moist_map, &temps.map, &slope]);
        layers.extend(resources.wind_map.as_ref());
        let values = layers.iter().flat_map(|map| map.field.iter());
        self.resources = values.map(|v| r16f(*v)).collect();
        self.mask = resources.mask_map.field.iter().map(|v| r16f(*v)).collect();
    }

    /// Sets the boost of species `s` from a map on the 10 m grid, in `[-1, 1]`.
    ///
    /// # Errors
    /// [`EcosystemError::Scene`] when the species or the size of the map is wrong.
    pub fn set_boost(&mut self, s: usize, map: &ScalarField2) -> Result<(), EcosystemError> {
        let cells = self.dims.cells10();
        let fits = map.nx == self.dims.nx10 as usize && map.field.len() == cells;
        if s >= self.nb_species || !fits {
            return Err(EcosystemError::Scene(format!(
                "boost of species {s}: {} x {} instead of {} x {}",
                map.nx, map.ny, self.dims.nx10, self.dims.ny10
            )));
        }
        let layer = &mut self.boost[s * cells..(s + 1) * cells];
        layer
            .iter_mut()
            .zip(&map.field)
            .for_each(|(b, v)| *b = r16f(*v));
        Ok(())
    }
}

/// Pattern counts and radii of an ecosystem (the loop of `EcosystemSimulation::Load`).
struct LipRadii {
    max_lips: i32,
    max_radius: i32,
    per_bucket: Vec<i32>,
}

impl LipRadii {
    fn new(ecosystem: &EcosystemData) -> Result<Self, EcosystemError> {
        let lip_center = DIM_LIP / 2;
        let mut radii = Self {
            max_lips: 0,
            max_radius: 0,
            per_bucket: Vec::new(),
        };
        for plant in &ecosystem.plants {
            radii.max_lips = radii.max_lips.max(coord(plant.lips.len()));
            if radii.per_bucket.len() < plant.lips.len() {
                radii.per_bucket.resize(plant.lips.len(), 0);
            }
            for (j, lip) in plant.lips.iter().enumerate() {
                let s = coord(lip.size);
                if s > DIM_LIP || lip.values.len() != lip.size * lip.size {
                    return Err(EcosystemError::Scene(format!(
                        "{}: a light pattern of {s} cells, the limit is {DIM_LIP}",
                        plant.name
                    )));
                }
                let t = (DIM_LIP - s) / 2;
                let r = (lip_center - t)
                    .max(t + s - 1 - lip_center)
                    .clamp(0, lip_center);
                radii.per_bucket[j] = radii.per_bucket[j].max(r);
                radii.max_radius = radii.max_radius.max(r);
            }
        }
        for j in 1..radii.per_bucket.len() {
            radii.per_bucket[j] = radii.per_bucket[j].max(radii.per_bucket[j - 1]);
        }
        if radii.per_bucket.is_empty() {
            radii.per_bucket.push(radii.max_radius);
        }
        Ok(radii)
    }
}

impl Buffers {
    /// Index of the 2 m cell `(x, y)` in a map of one layer.
    #[must_use]
    pub fn cell(&self, x: i32, y: i32) -> usize {
        (x + self.dims.nx2 * y) as usize
    }

    /// Nominal age at which species `s` is `height` meters tall: the inverse of the growth
    /// function (`EcosystemData::SyncMatureTrees`).
    #[must_use]
    pub fn age_for_height(&self, s: usize, height: f32) -> f32 {
        let sp = &self.s_params[s];
        (sp.a_max / sp.q) * (2.0 / (height / sp.hmax + 1.0) - 1.0).det_ln()
    }

    /// Puts a mature tree of species `s` and `height` meters in the 2 m cell `(x, y)`, with
    /// a full carbon pool: how an initial forest is loaded (`LoadEcosystem`).
    pub fn set_tree(&mut self, x: i32, y: i32, s: usize, height: f32) {
        let cell = self.cell(x, y);
        self.species[cell] = encode_species(self.species[cell], s as u32);
        self.age[cell] = self.age_for_height(s, height);
        self.carbon_pool[cell] = 1.0;
    }
}
