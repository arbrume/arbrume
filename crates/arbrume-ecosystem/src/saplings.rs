//! The young plants of a simulation as individual plants: the mean tree of each species
//! and cell turned into the plants it stands for (section 7.2 of the upstream paper,
//! which the upstream code does not include).
//!
//! For every 2 m cell:
//!
//! 1. Each species whose mean tree is at least `min_height` tall (1.5 m, the threshold of
//!    the upstream sapling statistics, `GetSaplings`) stands for
//!    `PlantData::get_num_trees_per_4m2` plants: the self-thinning law of Reineke from the
//!    stand density index and the diameter of the mean tree.
//! 2. The cell holds as many plants as the densest species: the stand density index
//!    assumes one species, so the paper takes the largest count as the count of all
//!    species. A fraction of a plant is a draw, as upstream.
//! 3. Each plant takes a species by a draw weighted by the counts of the species, and the
//!    height of that species' mean tree.
//! 4. Plants are spread over the cell by dart throwing: a candidate closer to a placed
//!    plant than the crown radius of either is rejected; after `attempts` rejections in a
//!    row, the cell is full.
//!
//! Each plant records the light of its cell, the light interference field of the
//! simulation, from which [`crate::young`] grows it under the canopy.
//!
//! Every draw is a hash of the cell and a draw index ([`jitter`]), so a cell whose mean
//! trees do not change keeps its plants, and the result does not depend on the thread
//! count.

use arbrume_core::math::DetMath;
use rayon::prelude::*;

use crate::buffers::Buffers;
use crate::ecosystem_data::EcosystemData;
use crate::ecosystem_simulation::jitter;

/// First draw index of the cell hash used here, above those of the tree jitter.
const FIRST_DRAW: u32 = 16;

/// How the young plants are drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SaplingSettings {
    /// Mean trees under this height, in meters, stand for no plant.
    pub min_height: f64,
    /// Rejected candidates in a row after which a cell is full.
    pub attempts: u32,
    /// Bands of height per species for the variants, between `min_height` and the
    /// height at which a sapling becomes a mature tree.
    pub height_bands: usize,
}

impl Default for SaplingSettings {
    /// Plants from 1.5 m, 30 attempts, three bands of height.
    fn default() -> Self {
        Self {
            min_height: 1.5,
            attempts: 30,
            height_bands: 3,
        }
    }
}

/// One young plant.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sapling {
    /// Index of the species.
    pub species: u16,
    /// Band of height, from the shortest.
    pub band: u16,
    /// Position in meters from the first column and row of the terrain.
    pub position: [f32; 2],
    /// Height, in meters.
    pub height: f32,
    /// Share of the open-sky light that reaches its cell under the crowns of the mature
    /// trees: the light interference field of the last year simulated, in `[0, 1]`.
    pub light: f32,
}

/// A uniform draw in `[0, 1)` of the cell `(cx, cy)`.
fn draw(cx: i32, cy: i32, index: u32) -> f64 {
    f64::midpoint(jitter(cx, cy, FIRST_DRAW + index), 1.0).min(1.0 - f64::EPSILON)
}

/// The mean tree of one species in a cell: its height, crown radius and plant count.
#[derive(Debug, Clone, Copy)]
struct MeanTree {
    species: usize,
    height: f64,
    crown: f64,
    count: f64,
}

/// The mean trees of the cell `cell` tall enough to stand for plants.
fn mean_trees(
    b: &Buffers,
    ecosystem: &EcosystemData,
    cell: usize,
    min_height: f64,
) -> Vec<MeanTree> {
    let layer = b.dims.cells2();
    let plants = ecosystem
        .plants
        .iter()
        .enumerate()
        .filter(|(_, p)| p.enabled);
    let mean = |(s, plant): (usize, &crate::ecosystem_data::PlantData)| {
        let height = plant.growth_function(f64::from(b.regen_layers[s * layer + cell]));
        let dbh = plant.get_dbh(plant.get_allom_age(height));
        let count = plant.get_num_trees_per_4m2(dbh);
        let crown = plant.get_canopy_radius(height);
        (height >= min_height && count.is_finite() && count > 0.0).then_some(MeanTree {
            species: s,
            height,
            crown,
            count,
        })
    };
    plants.filter_map(mean).collect()
}

/// The plants of the cell `(cx, cy)`, appended to `out`.
fn plants_in_cell(
    b: &Buffers,
    ecosystem: &EcosystemData,
    (cx, cy): (i32, i32),
    settings: &SaplingSettings,
    out: &mut Vec<Sapling>,
) {
    let cell = b.cell(cx, cy);
    let trees = mean_trees(b, ecosystem, cell, settings.min_height);
    let light = b.lif[cell].clamp(0.0, 1.0);
    let largest = trees.iter().map(|t| t.count).fold(0.0, f64::max);
    if largest <= 0.0 {
        return;
    }
    let fraction = largest.fract();
    let count = largest.floor() as u32 + u32::from(draw(cx, cy, 0) < fraction);
    let total: f64 = trees.iter().map(|t| t.count).sum();
    let first = out.len();
    let (mut index, mut misses) = (1, 0);
    while (out.len() - first) < count as usize && misses < settings.attempts {
        let pick = draw(cx, cy, index) * total;
        let tree = trees
            .iter()
            .scan(0.0, |sum, t| {
                *sum += t.count;
                Some((*sum, t))
            })
            .find(|(sum, _)| pick < *sum)
            .map_or(&trees[trees.len() - 1], |(_, t)| t);
        let position = [
            (f64::from(cx) + draw(cx, cy, index + 1)) * 2.0,
            (f64::from(cy) + draw(cx, cy, index + 2)) * 2.0,
        ];
        index += 3;
        let crown = |s: &Sapling| {
            ecosystem.plants[usize::from(s.species)].get_canopy_radius(f64::from(s.height))
        };
        let free = out[first..].iter().all(|s| {
            let dx = f64::from(s.position[0]) - position[0];
            let dz = f64::from(s.position[1]) - position[1];
            dx.det_hypot(dz) >= tree.crown.max(crown(s))
        });
        if !free {
            misses += 1;
            continue;
        }
        misses = 0;
        out.push(Sapling {
            species: tree.species as u16,
            band: 0,
            position: [position[0] as f32, position[1] as f32],
            height: tree.height as f32,
            light,
        });
    }
}

/// Band of a plant of `height` meters between `low` and `high` cut into `bands`.
fn height_band(height: f32, low: f64, high: f64, bands: usize) -> u16 {
    let share = (f64::from(height) - low) / (high - low).max(f64::EPSILON);
    ((share * bands as f64).floor().max(0.0) as usize).min(bands.max(1) - 1) as u16
}

/// The young plants of every cell of `buffers`, row by row; `limit` is the height at which
/// a sapling becomes a mature tree.
#[must_use]
pub fn instantiate_saplings(
    buffers: &Buffers,
    ecosystem: &EcosystemData,
    limit: f64,
    settings: &SaplingSettings,
) -> Vec<Sapling> {
    let (nx, ny) = (buffers.dims.nx2, buffers.dims.ny2);
    let rows: Vec<Vec<Sapling>> = (0..ny)
        .into_par_iter()
        .map(|cy| {
            let mut row = Vec::new();
            for cx in 0..nx {
                plants_in_cell(buffers, ecosystem, (cx, cy), settings, &mut row);
            }
            for plant in &mut row {
                plant.band = height_band(
                    plant.height,
                    settings.min_height,
                    limit,
                    settings.height_bands,
                );
            }
            row
        })
        .collect();
    rows.concat()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::example;
    use arbrume_forest::Terrain;

    /// The example grids on flat ground, with the saplings of species `s` at `height` in
    /// every cell.
    fn grids(s: usize, height: f32) -> (Buffers, EcosystemData) {
        let ecosystem = example::ecosystem();
        let terrain = Terrain::flat([0.0, 0.0], [40.0, 40.0], 1300.0);
        let mut b = example::buffers(&terrain).unwrap();
        let age = b.age_for_height(s, height);
        let layer = b.dims.cells2();
        b.regen_layers[s * layer..(s + 1) * layer].fill(age);
        (b, ecosystem)
    }

    #[test]
    fn plants_stay_in_their_cell_apart_and_at_the_mean_height() {
        let (b, ecosystem) = grids(1, 2.5);
        let plants = instantiate_saplings(&b, &ecosystem, 4.0, &SaplingSettings::default());
        assert!(plants.len() >= b.dims.cells2(), "{} plants", plants.len());
        let crown = ecosystem.plants[1].get_canopy_radius(2.5) as f32;
        for pair in plants.windows(2) {
            let cell = |p: [f32; 2]| [(p[0] / 2.0) as i32, (p[1] / 2.0) as i32];
            let same_cell = cell(pair[0].position) == cell(pair[1].position);
            let distance = (pair[0].position[0] - pair[1].position[0])
                .det_hypot(pair[0].position[1] - pair[1].position[1]);
            assert!(!same_cell || distance >= crown * 0.999, "{pair:?}");
        }
        assert!(
            plants
                .iter()
                .all(|p| p.species == 1 && (p.height - 2.5).abs() < 1e-4 && p.band == 1)
        );
        assert_eq!(
            plants,
            instantiate_saplings(&b, &ecosystem, 4.0, &SaplingSettings::default())
        );
    }

    #[test]
    fn short_mean_trees_stand_for_no_plant() {
        let (b, ecosystem) = grids(0, 1.0);
        let plants = instantiate_saplings(&b, &ecosystem, 4.0, &SaplingSettings::default());
        assert_eq!(plants.len(), 0);
    }

    #[test]
    fn bands_cover_the_range_of_saplings() {
        assert_eq!(height_band(1.5, 1.5, 4.0, 3), 0);
        assert_eq!(height_band(2.8, 1.5, 4.0, 3), 1);
        assert_eq!(height_band(3.99, 1.5, 4.0, 3), 2);
        assert_eq!(height_band(9.0, 1.5, 4.0, 3), 2);
    }
}
