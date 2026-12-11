//! Arbrume plants for the young plants of [`crate::saplings`], grown in the light their
//! cells receive under the canopy.
//!
//! The simulation knows how much light reaches every 2 m cell under the crowns of the
//! mature trees: the light interference field (`compute_lif`), the product over the trees
//! around the cell of the share of light each lets through. Each young plant records it
//! ([`Sapling::light`]), and its variants are grown in that light:
//!
//! 1. **Light bands.** The plants of a species are cut into `light_bands` bands at the
//!    quantiles of their light, as the mature trees are cut by vigor, and each band is
//!    grown under the median light `I` of its plants. A group is a species, a band of
//!    height and a band of light.
//! 2. **Light.** A variant grows with `Surroundings::canopy_light` set to `I`: the
//!    exposure of every bud of the self-organizing model is multiplied by a factor, so
//!    the plant gathers less resource, makes fewer and shorter shoots and sheds the
//!    branches whose light falls under the shedding threshold of its species. The factor
//!    is not `I` itself: the model grows nothing at all under half the open light with
//!    its usual coefficients, where the simulation keeps saplings alive at a few percent.
//!    It shares the light above the compensation point of the model instead
//!    (`arbrume_grow::surroundings`, "Light under a canopy").
//! 3. **Age.** The height curve of the species is grown again under the light of the
//!    band, and the variant is grown to the cycle at which that curve comes closest to
//!    the middle of the height band: a shaded plant is older than an open-grown plant of
//!    the same height and keeps the leaf size of a plant that tall. A plant that stops
//!    under the bottom of its height band under its light (growth near the compensation
//!    point is irregular) is grown in the open instead, rather than scaled up from a
//!    stalled seedling.
//!
//! The canopy is not grown with the young plant, as the mature trees are with their
//! neighbours (`grow_coupled`): in the shadow model of Palubicki et al. (2009) a metamer
//! shades `shadow_depth` voxels of `shadow_cell` internodes below it, at scale 1 about
//! 1.8 m for `forest_grown_broadleaf`, 1.0 m for `excurrent_conifer` and 0.7 m for
//! `thicket_shrub`. Crowns several meters above a plant under 4 m would cast it no shade,
//! and growing them for every variant would cost that of the stands of the mature trees.
//! The light field is the simulation's own answer to how much light gets through.
//!
//! A species in the parametric mode does not read the exposure of its buds: its plants
//! form one light band, grown in the open. With `light_bands` 0 every species is grown
//! in the open. There are at most `species x height bands x light bands x variants`
//! meshes. Bands, medians and seeds depend on the plants only, not on the thread count.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;

use arbrume_core::species::{GrowthMode, Species};
use arbrume_forest::{
    Forest, Instance, LibrarySettings, SpeciesCounts, SpeciesRule, Terrain, VariantSpec,
    build_library_in,
};
use arbrume_gen::{Surroundings, plant_seed};
use rayon::prelude::*;

use crate::ecosystem_data::EcosystemData;
use crate::ecosystem_simulation::jitter;
use crate::error::EcosystemError;
use crate::saplings::{Sapling, SaplingSettings};
use crate::variants::{GroupedForest, age_for_height, band, band_edges, height_curve};

/// How the young plants of [`crate::saplings`] are grown and instanced.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SaplingGrowth {
    /// The settings the plants were drawn with: their bands of height.
    pub saplings: SaplingSettings,
    /// Height at which a sapling becomes a mature tree, in meters (`limit`).
    pub limit: f64,
    /// Bands of light per species; 0 grows every plant in the open.
    pub light_bands: usize,
    /// Variants per group.
    pub variants: u16,
    /// Seed of the variants.
    pub seed: u64,
    /// Levels of detail, textures and quality of their meshes.
    pub library: LibrarySettings,
}

/// A group of young plants: species, band of height, band of light.
type Key = (usize, usize, usize);

/// The light bands of every species.
#[derive(Debug, Clone, PartialEq)]
pub struct LightBands {
    /// Upper edges of the bands of each species, the last one excluded; empty for one band.
    pub edges: Vec<Vec<f64>>,
    /// Light each band of each species is grown under; `None` for the open.
    pub light: Vec<Vec<Option<f32>>>,
}

impl LightBands {
    /// The bands of `saplings` for the species of `species`: `bands` per species at the
    /// quantiles of their light, one in the open for a species that does not read light.
    #[must_use]
    pub fn new(saplings: &[Sapling], species: &[Species], bands: usize) -> Self {
        let mut edges = vec![Vec::new(); species.len()];
        let mut light = vec![vec![None]; species.len()];
        for (s, sp) in species.iter().enumerate() {
            let values: Vec<f64> = saplings
                .iter()
                .filter(|p| usize::from(p.species) == s)
                .map(|p| f64::from(p.light))
                .collect();
            if bands == 0 || values.is_empty() || !reads_light(sp) {
                continue;
            }
            edges[s] = band_edges(values.clone(), bands);
            let mut members = vec![Vec::new(); bands];
            for value in values {
                members[band(value, &edges[s])].push(value);
            }
            light[s] = members.into_iter().map(median_light).collect();
        }
        Self { edges, light }
    }

    /// Band of light of `plant`.
    #[must_use]
    pub fn band_of(&self, plant: &Sapling) -> usize {
        band(
            f64::from(plant.light),
            &self.edges[usize::from(plant.species)],
        )
    }
}

/// Whether the growth of `species` depends on the light of its buds.
fn reads_light(species: &Species) -> bool {
    species.growth.mode == GrowthMode::SelfOrganizing
}

/// Median of `values`, `None` for no value.
fn median_light(mut values: Vec<f64>) -> Option<f32> {
    values.sort_by(f64::total_cmp);
    let median = values.get(values.len() / 2)?;
    Some((*median as f32).clamp(0.0, 1.0))
}

/// The surroundings of a plant that receives the share `light` of the open-sky light;
/// `None` for the open.
fn under(light: Option<f32>) -> Option<Arc<Surroundings>> {
    light.map(|light| {
        Arc::new(Surroundings {
            canopy_light: Some(light),
            ..Surroundings::none()
        })
    })
}

impl GroupedForest {
    /// Adds the young plants: one species of the forest per species, band of height and
    /// band of light, whose variants are grown under the light of their band (see the
    /// [module documentation](self)), and one instance per plant, scaled to its height.
    ///
    /// # Errors
    /// [`EcosystemError::Preset`] when a variant cannot be grown or meshed.
    pub fn add_saplings(
        &mut self,
        saplings: &[Sapling],
        ecosystem: &EcosystemData,
        terrain: &Terrain,
        growth: &SaplingGrowth,
    ) -> Result<(), EcosystemError> {
        let bands = LightBands::new(saplings, &self.species, growth.light_bands);
        let key = |p: &Sapling| {
            let s = usize::from(p.species);
            (s, usize::from(p.band), bands.band_of(p))
        };
        let mut keys: Vec<Key> = saplings.iter().map(key).collect();
        keys.sort_unstable();
        keys.dedup();
        let curves = self.shaded_curves(&keys, &bands, growth)?;
        let (specs, lights) = self.young_specs(&keys, &bands, &curves, ecosystem, growth);
        let around: Vec<Option<Arc<Surroundings>>> = lights.iter().map(|l| under(*l)).collect();
        let start = Instant::now();
        let library = build_library_in(&specs, &around, &growth.library)
            .map_err(|e| EcosystemError::Preset(e.to_string()))?;
        let first = self.forest.library.len();
        let index = |p: &Sapling| first + keys.binary_search(&key(p)).unwrap_or(0);
        let mut counts = vec![0; keys.len()];
        for plant in saplings {
            counts[index(plant) - first] += 1;
        }
        self.forest.library.extend(library);
        self.forest.library_time += start.elapsed();
        let instances: Vec<Instance> = saplings
            .par_iter()
            .map(|p| sapling_instance(p, index(p), &self.forest, terrain))
            .collect();
        self.forest.instances.extend(instances);
        self.forest
            .rules
            .extend(specs.iter().map(|_| SpeciesRule::default()));
        let placed = counts.iter().map(|kept| SpeciesCounts {
            kept: *kept,
            ..SpeciesCounts::default()
        });
        self.forest.placement.species.extend(placed);
        self.forest.specs.extend(specs);
        self.sapling_groups = keys.len();
        self.sapling_light = lights;
        Ok(())
    }

    /// Height curve of every species and band of light of `keys` grown under shade, in
    /// parallel; the open curves of the calibration serve the bands in the open.
    fn shaded_curves(
        &self,
        keys: &[Key],
        bands: &LightBands,
        growth: &SaplingGrowth,
    ) -> Result<BTreeMap<(usize, usize), Vec<f32>>, EcosystemError> {
        let mut shaded: Vec<(usize, usize)> = keys
            .iter()
            .filter(|k| bands.light[k.0][k.2].is_some())
            .map(|k| (k.0, k.2))
            .collect();
        shaded.sort_unstable();
        shaded.dedup();
        let grown: Vec<Vec<f32>> = shaded
            .par_iter()
            .map(|&(s, l)| {
                let max_age = u16::try_from(self.curves[s].len()).unwrap_or(u16::MAX);
                let seed = plant_seed(growth.seed, s as u32);
                let around = under(bands.light[s][l]);
                height_curve(&self.species[s], seed, max_age, around)
            })
            .collect::<Result<_, _>>()?;
        Ok(shaded.into_iter().zip(grown).collect())
    }

    /// The variant spec of every group of `keys`, grown to the cycle at which its curve
    /// reaches the middle of its band of height, and the light it is grown under: that of
    /// its band, or the open when the plant stops below the bottom of its band of height
    /// under that light.
    fn young_specs(
        &self,
        keys: &[Key],
        bands: &LightBands,
        curves: &BTreeMap<(usize, usize), Vec<f32>>,
        ecosystem: &EcosystemData,
        growth: &SaplingGrowth,
    ) -> (Vec<VariantSpec>, Vec<Option<f32>>) {
        let heights = growth.saplings.height_bands.max(1);
        let (low, high) = (growth.saplings.min_height, growth.limit);
        let spec = |&(s, band, l): &Key| {
            let step = (high - low) / heights as f64;
            let middle = low + (band as f64 + 0.5) * step;
            let shaded = curves
                .get(&(s, l))
                .filter(|curve| reaches(curve, low + band as f64 * step));
            let light = shaded.and(bands.light[s][l]);
            let (age, _) = age_for_height(shaded.unwrap_or(&self.curves[s]), middle);
            let suffix = bands.light[s][l].map_or(String::new(), |_| format!("_l{l}"));
            let group = (s * heights + band) * bands.light[s].len() + l;
            let spec = VariantSpec {
                name: format!("{}_young{band}{suffix}", ecosystem.plants[s].species),
                species: self.species[s].clone(),
                age,
                count: growth.variants.max(1),
                seed: plant_seed(growth.seed, group as u32),
            };
            (spec, light)
        };
        keys.iter().map(spec).unzip()
    }
}

/// Whether the height `curve` reaches `height` meters.
fn reaches(curve: &[f32], height: f64) -> bool {
    curve.last().is_some_and(|top| f64::from(*top) >= height)
}

/// The instance of a young plant: a variant of its group by a hash of its position,
/// turned by another, scaled to its height.
fn sapling_instance(plant: &Sapling, group: usize, forest: &Forest, terrain: &Terrain) -> Instance {
    let (cx, cy) = (
        (plant.position[0] * 100.0) as i32,
        (plant.position[1] * 100.0) as i32,
    );
    let variants = &forest.library[group].variants;
    let unit = f64::midpoint(jitter(cx, cy, 3), 1.0);
    let k = ((unit * variants.len() as f64) as usize).min(variants.len() - 1);
    let half_yaw = jitter(cx, cy, 2) * std::f64::consts::FRAC_PI_2;
    let [ox, oz] = terrain.origin();
    let (x, z) = (ox + plant.position[0], oz + plant.position[1]);
    Instance {
        position: [x, terrain.height(x, z), z],
        rotation: [0.0, half_yaw.sin() as f32, 0.0, half_yaw.cos() as f32],
        scale: plant.height / variants[k].height,
        species: group as u16,
        variant: k as u16,
        tint: [128; 4],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arbrume_gen::preset;

    fn plant(species: u16, light: f32) -> Sapling {
        Sapling {
            species,
            band: 0,
            position: [light * 10.0, 0.0],
            height: 2.0,
            light,
        }
    }

    #[test]
    fn light_bands_split_the_plants_of_a_species_that_reads_light() {
        let species = [
            preset("forest_grown_broadleaf").unwrap(),
            preset("pine_like").unwrap(),
        ];
        let light = |k: i32| 0.1_f32 * k as f32;
        let plants: Vec<Sapling> = (0..10)
            .flat_map(|k| [plant(0, light(k)), plant(1, light(k))])
            .collect();
        let bands = LightBands::new(&plants, &species, 2);
        assert_eq!(bands.edges[0].len(), 1);
        assert_eq!(bands.light[0], vec![Some(light(2)), Some(light(7))]);
        assert_eq!(bands.light[1], vec![None]);
        assert_eq!(bands.band_of(&plant(0, 0.05)), 0);
        assert_eq!(bands.band_of(&plant(0, 0.95)), 1);
        assert_eq!(bands.band_of(&plant(1, 0.05)), 0);
        let open = LightBands::new(&plants, &species, 0);
        assert_eq!(open.light, vec![vec![None], vec![None]]);
    }

    #[test]
    fn a_band_keeps_the_median_light_of_its_plants() {
        assert_eq!(median_light(vec![0.3, 0.0, 0.0]), Some(0.0));
        assert_eq!(median_light(vec![0.3, 0.1, 0.9, 0.2]), Some(0.3));
        assert_eq!(median_light(Vec::new()), None);
    }

    #[test]
    fn a_stalled_curve_does_not_reach_its_band() {
        assert!(reaches(&[0.2, 0.5, 0.5], 0.5));
        assert!(!reaches(&[0.2, 0.5, 0.5], 0.6));
        assert!(!reaches(&[], 0.1));
    }
}
