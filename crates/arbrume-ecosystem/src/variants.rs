//! Arbrume trees for the mature trees of a simulation: a few variants for each group of
//! similar trees, grown in a stand taken from the simulation, then instanced over the
//! whole landscape.
//!
//! The upstream paper (section 7) picks each mature tree from a library of models by age
//! and vigor and scales it; its crown follows the distance to its neighbours. Here:
//!
//! 1. **Groups.** The trees of a species are cut into `age_bands` bands of height and
//!    `vigor_bands` bands of carbon pool, at the quantiles of that species, so that every
//!    band holds as many trees. A group is a species, a height band and a vigor band.
//! 2. **Age.** The Arbrume species of an ecosystem species is its `model`: a preset name
//!    or a species file. It is grown once up to `max_age` cycles; a group's variants are
//!    grown to the cycle at which the Arbrume tree is closest to the median height of the
//!    group, so that it keeps the leaf size and the branching of a tree of that height.
//! 3. **Stand.** Each variant is the tree of the group closest to its median height (ties
//!    broken by a hash of the cell), grown with `arbrume_forest::grow_coupled` among the
//!    mature trees of the simulation within `stand_radius` meters, at their positions and
//!    heights: the crown takes the shape the real neighbours leave it.
//! 4. **Instances.** Every tree takes a variant of its group by a hash of its cell,
//!    scaled to its own height.
//!
//! There are at most `species x age_bands x vigor_bands x variants` meshes, whatever the
//! size of the landscape.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use arbrume_core::graph::{NodeId, PlantGraph};
use arbrume_core::species::Species;
use arbrume_forest::{
    CoupledSettings, Exclusions, Forest, Instance, LibrarySettings, PlaceReport, SpeciesCounts,
    SpeciesRule, SpeciesVariants, Terrain, Variant, VariantSpec, build_library, grow_coupled,
};
use arbrume_gen::{
    GenParams, Generator, ImpostorOptions, TextureCache, TextureOptions, plant_seed, preset,
};
use rayon::prelude::*;

use crate::ecosystem_data::EcosystemData;
use crate::ecosystem_simulation::{TreeInfo, jitter};
use crate::error::EcosystemError;
use crate::saplings::{Sapling, SaplingSettings};
use crate::stand::{StandOptions, ground_position};

/// How the trees are grouped and their variants grown.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GroupSettings {
    /// Bands of height per species.
    pub age_bands: usize,
    /// Bands of carbon pool per species.
    pub vigor_bands: usize,
    /// Variants grown per group.
    pub variants: u16,
    /// Neighbours within this distance of a variant are grown with it, in meters.
    pub stand_radius: f32,
    /// Growth cycles of the calibration of each Arbrume species.
    pub max_age: u16,
    /// Seed of the variants.
    pub seed: u64,
    /// Levels of detail, textures and quality of the meshes.
    pub library: LibrarySettings,
}

impl Default for GroupSettings {
    /// Four height bands, two vigor bands, two variants per group, neighbours within
    /// 6 m, a calibration over 120 cycles, three textured mesh levels and an octahedral
    /// impostor.
    fn default() -> Self {
        let mut library = LibrarySettings {
            quality: 1.0,
            ..LibrarySettings::default()
        };
        library.lod.lod.levels = 3;
        library.lod.impostor = Some(ImpostorOptions::default());
        library.textures = true;
        Self {
            age_bands: 4,
            vigor_bands: 2,
            variants: 2,
            stand_radius: 6.0,
            max_age: 120,
            seed: 1,
            library,
        }
    }
}

/// A group of similar trees.
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    /// Index of the species in the ecosystem.
    pub species: usize,
    /// Height band, from the shortest.
    pub age_band: usize,
    /// Vigor band, from the most stressed.
    pub vigor_band: usize,
    /// Indices of its trees.
    pub trees: Vec<usize>,
    /// Median height of its trees, in meters.
    pub height: f64,
}

impl Group {
    /// Name of the group in the forest files.
    #[must_use]
    pub fn name(&self, ecosystem: &EcosystemData) -> String {
        let species = &ecosystem.plants[self.species].species;
        format!("{species}_h{}_v{}", self.age_band, self.vigor_band)
    }
}

/// Upper edges of `bands` bands of equal count over `values`, the last one excluded.
fn band_edges(mut values: Vec<f64>, bands: usize) -> Vec<f64> {
    values.sort_by(f64::total_cmp);
    let edge = |b: usize| values[(b * values.len() / bands).min(values.len() - 1)];
    (1..bands).map(edge).collect()
}

/// Band of `value` under the upper `edges`.
fn band(value: f64, edges: &[f64]) -> usize {
    edges.iter().filter(|edge| value >= **edge).count()
}

/// Cuts `trees` into groups; returns the groups and the group of each tree.
#[must_use]
pub fn group_trees(
    trees: &[TreeInfo],
    nb_species: usize,
    settings: &GroupSettings,
) -> (Vec<Group>, Vec<usize>) {
    let (heights, vigors) = (settings.age_bands.max(1), settings.vigor_bands.max(1));
    let mut keys = vec![0; trees.len()];
    for s in 0..nb_species {
        let members: Vec<usize> = (0..trees.len()).filter(|t| trees[*t].s == s).collect();
        if members.is_empty() {
            continue;
        }
        let height_edges = band_edges(members.iter().map(|t| trees[*t].h).collect(), heights);
        let vigor_edges = band_edges(members.iter().map(|t| trees[*t].c).collect(), vigors);
        for t in members {
            let key = band(trees[t].h, &height_edges) * vigors + band(trees[t].c, &vigor_edges);
            keys[t] = s * heights * vigors + key;
        }
    }
    let mut by_key: HashMap<usize, usize> = HashMap::new();
    let mut groups: Vec<Group> = Vec::new();
    let mut group_of = Vec::with_capacity(trees.len());
    for (t, key) in keys.iter().enumerate() {
        let g = *by_key.entry(*key).or_insert_with(|| {
            let band = key % (heights * vigors);
            groups.push(Group {
                species: key / (heights * vigors),
                age_band: band / vigors,
                vigor_band: band % vigors,
                trees: Vec::new(),
                height: 0.0,
            });
            groups.len() - 1
        });
        groups[g].trees.push(t);
        group_of.push(g);
    }
    for group in &mut groups {
        let mut heights: Vec<f64> = group.trees.iter().map(|t| trees[*t].h).collect();
        heights.sort_by(f64::total_cmp);
        group.height = heights[heights.len() / 2];
    }
    order_groups(groups, &group_of)
}

/// The groups sorted by species and bands, with the indices of `group_of` renumbered.
fn order_groups(mut groups: Vec<Group>, group_of: &[usize]) -> (Vec<Group>, Vec<usize>) {
    let mut order: Vec<usize> = (0..groups.len()).collect();
    order.sort_by_key(|g| {
        (
            groups[*g].species,
            groups[*g].age_band,
            groups[*g].vigor_band,
        )
    });
    let mut rank = vec![0; groups.len()];
    for (new, old) in order.iter().enumerate() {
        rank[*old] = new;
    }
    let mut sorted: Vec<Option<Group>> = groups.drain(..).map(Some).collect();
    let groups = order.iter().filter_map(|old| sorted[*old].take()).collect();
    (groups, group_of.iter().map(|g| rank[*g]).collect())
}

/// The Arbrume species a `model` names: a preset, or a species file relative to `base`.
///
/// # Errors
/// [`EcosystemError::Preset`] when the model is empty, unknown or not a valid species.
pub fn arbrume_species(model: &str, base: &Path) -> Result<Species, EcosystemError> {
    if model.is_empty() {
        let reason = "a species has no `model`: name an Arbrume preset or species file";
        return Err(EcosystemError::Preset(reason.to_owned()));
    }
    if let Some(species) = preset(model) {
        return Ok(species);
    }
    let path = base.join(model);
    Species::from_path(&path).map_err(|e| EcosystemError::Preset(format!("{model}: {e}")))
}

/// Height at scale 1 at the end of each cycle of the first individual of `species` with
/// the seed `seed`: the highest node born by then, the axes keeping their place as they
/// grow.
///
/// # Errors
/// [`EcosystemError::Preset`] when the species cannot be grown.
pub fn height_curve(
    species: &Species,
    seed: u64,
    max_age: u16,
) -> Result<Vec<f32>, EcosystemError> {
    let fail = |e: &dyn std::fmt::Display| EcosystemError::Preset(e.to_string());
    let params = GenParams::new(plant_seed(seed, 0), max_age);
    let individual = species.varied(seed, 0);
    let timeline = Generator::new()
        .timeline(&individual, &params)
        .map_err(|e| fail(&e))?;
    let graph = timeline.record.at_cycle(&individual, 1.0, max_age);
    let mut curve = vec![0.0_f32; usize::from(max_age)];
    for (position, birth) in graph.positions().iter().zip(graph.births()) {
        if let Some(height) = curve.get_mut(usize::from(*birth)) {
            *height = height.max(position.y);
        }
    }
    for cycle in 1..curve.len() {
        curve[cycle] = curve[cycle].max(curve[cycle - 1]);
    }
    Ok(curve)
}

/// The cycle at which `curve` comes closest to `height` meters, and its height there.
///
/// A tree is grown to its own height rather than to a share of the final height of its
/// species: a young tree scaled up keeps the leaf size and the branch count of a small
/// tree. Above the top of the curve, the variant is the tallest form and the instance
/// scales it up.
#[must_use]
pub fn age_for_height(curve: &[f32], height: f64) -> (u16, f32) {
    let target = height as f32;
    let distance = |(_, h): &(usize, &f32)| (**h - target).abs();
    let best = curve
        .iter()
        .enumerate()
        .min_by(|a, b| distance(a).total_cmp(&distance(b)));
    best.map_or((1, 0.0), |(cycle, h)| ((cycle + 1) as u16, *h))
}

/// Largest radius of the first internode of a root axis.
fn trunk_radius(graph: &PlantGraph) -> f32 {
    let parents = graph.parents().iter().zip(graph.radii());
    let roots = parents.filter(|(parent, _)| **parent == NodeId::NONE);
    roots.map(|(_, radius)| *radius).fold(0.0, f32::max)
}

/// The trees of `trees` that best represent `group`, at most `count`: closest to its
/// median height, ties broken by a hash of the cell.
fn representatives(group: &Group, trees: &[TreeInfo], count: usize) -> Vec<usize> {
    let mut members = group.trees.clone();
    let key = |t: &usize| {
        let tree = &trees[*t];
        ((tree.h - group.height).abs(), jitter(tree.cx, tree.cy, 5))
    };
    members.sort_by(|a, b| {
        key(a)
            .partial_cmp(&key(b))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    members.truncate(count);
    members
}

/// The variant specs of the groups: their Arbrume species, grown to their calibrated
/// cycle, and the height at scale 1 they reach there.
struct Calibrated {
    specs: Vec<VariantSpec>,
    heights: Vec<f32>,
    curves: Vec<Vec<f32>>,
}

/// Calibrates the age of every group.
fn calibrate(
    groups: &[Group],
    ecosystem: &EcosystemData,
    species: &[Species],
    settings: &GroupSettings,
) -> Result<Calibrated, EcosystemError> {
    let curves: Vec<Vec<f32>> = species
        .par_iter()
        .enumerate()
        .map(|(s, sp)| height_curve(sp, plant_seed(settings.seed, s as u32), settings.max_age))
        .collect::<Result<_, _>>()?;
    let mut calibrated = Calibrated {
        specs: Vec::new(),
        heights: Vec::new(),
        curves: Vec::new(),
    };
    for group in groups {
        let (age, height) = age_for_height(&curves[group.species], group.height);
        let count = settings
            .variants
            .min(u16::try_from(group.trees.len()).unwrap_or(u16::MAX))
            .max(1);
        calibrated.specs.push(VariantSpec {
            name: group.name(ecosystem),
            species: species[group.species].clone(),
            age,
            count,
            seed: plant_seed(settings.seed, group.species as u32),
        });
        calibrated.heights.push(height.max(f32::EPSILON));
    }
    calibrated.curves = curves;
    Ok(calibrated)
}

/// What [`grow_group_variants`] needs to place a stand.
struct StandInputs<'a> {
    trees: &'a [TreeInfo],
    group_of: &'a [usize],
    cells: HashMap<(i32, i32), usize>,
    terrain: &'a Terrain,
    calibrated: &'a Calibrated,
    settings: &'a GroupSettings,
    /// Textures shared by the variants, when the library has textures.
    textures: Option<Arc<TextureCache>>,
}

impl StandInputs<'_> {
    /// The instance tree `t` is in the stand of a variant: its group, the given variant,
    /// scaled to its height, upright.
    fn instance(&self, t: usize, variant: u16) -> Instance {
        let tree = &self.trees[t];
        let g = self.group_of[t];
        let options = StandOptions {
            jitter: true,
            ..StandOptions::default()
        };
        let [x, z] = ground_position(tree, self.terrain, &options);
        Instance {
            position: [x, self.terrain.height(x, z), z],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: tree.h as f32 / self.calibrated.heights[g],
            species: g as u16,
            variant: variant.min(self.calibrated.specs[g].count - 1),
            tint: [128; 4],
        }
    }

    /// Variant `k` of group `g`: tree `t` grown among its neighbours; and the number of
    /// trees grown in its stand.
    fn grow(&self, t: usize, g: usize, k: u16) -> Result<(Variant, usize), EcosystemError> {
        let start = Instant::now();
        let fail = |e: &dyn std::fmt::Display| EcosystemError::Preset(e.to_string());
        let tree = &self.trees[t];
        let reach = (self.settings.stand_radius / 2.0).ceil() as i32;
        let mut stand = vec![self.instance(t, k)];
        for (dx, dy) in (-reach..=reach).flat_map(|dx| (-reach..=reach).map(move |dy| (dx, dy))) {
            if let Some(neighbour) = self
                .cells
                .get(&(tree.cx + dx, tree.cy + dy))
                .filter(|neighbour| **neighbour != t)
            {
                stand.push(self.instance(*neighbour, 0));
            }
        }
        let base = stand[0].position;
        let coupled = CoupledSettings {
            region: [base[0] - 0.5, base[2] - 0.5, base[0] + 0.5, base[2] + 0.5],
            tile: 1.0,
            halo: self.settings.stand_radius,
            quality: self.settings.library.quality,
        };
        let grown = grow_coupled(&stand, &self.calibrated.specs, &coupled).map_err(|e| fail(&e))?;
        let plant = grown
            .trees
            .into_iter()
            .next()
            .ok_or_else(|| fail(&"no tree grown"))?
            .plant;
        let spec = &self.calibrated.specs[g];
        let individual = spec.species.varied(spec.seed, u32::from(k));
        let mut generator = Generator::new();
        generator.set_textures(self.textures.clone());
        generator.set_texture_base(Some(Arc::new(spec.species.clone())));
        let levels = generator
            .lod_chain(&plant, &individual, &self.settings.library.lod)
            .map_err(|e| fail(&e))?;
        let size = plant.stats.bounds.map_or([0.0; 3], |b| b.size());
        let stand_trees = stand.len();
        let variant = Variant {
            seed: plant_seed(spec.seed, u32::from(k)),
            crown_radius: 0.25 * (size[0] + size[2]),
            trunk_radius: trunk_radius(&plant.graph),
            height: plant.stats.height.max(f32::EPSILON),
            levels,
            individual,
            plant,
            time: start.elapsed(),
        };
        Ok((variant, stand_trees))
    }
}

/// The variants of every group, grown in their stands.
fn grow_group_variants(
    groups: &[Group],
    inputs: &StandInputs,
) -> Result<(Vec<Vec<Variant>>, usize), EcosystemError> {
    let jobs: Vec<(usize, u16, usize)> = groups
        .iter()
        .enumerate()
        .flat_map(|(g, group)| {
            let count = usize::from(inputs.calibrated.specs[g].count);
            let chosen = representatives(group, inputs.trees, count);
            chosen
                .into_iter()
                .enumerate()
                .map(move |(k, t)| (g, k as u16, t))
        })
        .collect();
    let grown: Vec<(Variant, usize)> = jobs
        .par_iter()
        .map(|&(g, k, t)| inputs.grow(t, g, k))
        .collect::<Result<_, _>>()?;
    let mut variants: Vec<Vec<Variant>> = groups.iter().map(|_| Vec::new()).collect();
    let mut stand_trees = 0;
    for ((g, _, _), (variant, stand)) in jobs.iter().zip(grown) {
        stand_trees += stand;
        variants[*g].push(variant);
    }
    Ok((variants, stand_trees))
}

/// The trees of a simulation as an Arbrume forest: one species of the forest per group,
/// with its variants grown in stands, and one instance per tree.
#[derive(Debug)]
pub struct GroupedForest {
    /// The forest, ready for `arbrume_forest::write_forest`.
    pub forest: Forest,
    /// The groups, in the order of the species of the forest.
    pub groups: Vec<Group>,
    /// Time spent calibrating the ages.
    pub calibration_time: Duration,
    /// Height curve of the Arbrume species of each ecosystem species, from the
    /// calibration.
    pub curves: Vec<Vec<f32>>,
    /// The Arbrume species of each ecosystem species.
    pub species: Vec<Species>,
    /// Groups of young plants added by [`GroupedForest::add_saplings`], after the groups
    /// of mature trees in the library.
    pub sapling_groups: usize,
    /// Trees grown in all the stands, variants included.
    pub stand_trees: usize,
}

impl GroupedForest {
    /// Number of meshes the forest instances (variants, each with its levels of detail).
    #[must_use]
    pub fn unique_meshes(&self) -> usize {
        self.forest.library.iter().map(|s| s.variants.len()).sum()
    }
}

/// Groups `trees`, grows the variants of each group and instances every tree.
///
/// # Errors
/// [`EcosystemError::Preset`] when a species has no usable `model`, or a variant cannot
/// be grown or meshed.
pub fn grouped_forest(
    trees: &[TreeInfo],
    ecosystem: &EcosystemData,
    terrain: &Terrain,
    base: &Path,
    settings: &GroupSettings,
) -> Result<GroupedForest, EcosystemError> {
    let start = Instant::now();
    let species: Vec<Species> = ecosystem
        .plants
        .iter()
        .map(|plant| arbrume_species(&plant.model, base))
        .collect::<Result<_, _>>()?;
    let (groups, group_of) = group_trees(trees, ecosystem.size(), settings);
    let calibrated = calibrate(&groups, ecosystem, &species, settings)?;
    let calibration_time = start.elapsed();
    let inputs = StandInputs {
        trees,
        group_of: &group_of,
        cells: trees
            .iter()
            .enumerate()
            .map(|(t, tree)| ((tree.cx, tree.cy), t))
            .collect(),
        terrain,
        calibrated: &calibrated,
        settings,
        textures: settings
            .library
            .textures
            .then(|| Arc::new(TextureCache::new(TextureOptions::default()))),
    };
    if let Some(cache) = &inputs.textures {
        // Synthesize the textures before the parallel growth, which would otherwise wait on
        // the cache from the thread that synthesizes them.
        for s in &species {
            drop(cache.get(s));
        }
    }
    let library_start = Instant::now();
    let (variants, stand_trees) = grow_group_variants(&groups, &inputs)?;
    let library = calibrated
        .specs
        .iter()
        .zip(variants)
        .map(|(spec, variants)| SpeciesVariants {
            name: spec.name.clone(),
            species: spec.species.clone(),
            variants,
        })
        .collect();
    let forest = Forest {
        name: "forest".to_owned(),
        seed: settings.seed,
        terrain: terrain.clone(),
        exclusions: Exclusions::default(),
        rules: vec![SpeciesRule::default(); groups.len()],
        instances: Vec::new(),
        placement: PlaceReport {
            species: groups
                .iter()
                .map(|g| SpeciesCounts {
                    kept: g.trees.len(),
                    ..SpeciesCounts::default()
                })
                .collect(),
            ..PlaceReport::default()
        },
        coupled: None,
        library_time: library_start.elapsed(),
        specs: calibrated.specs.clone(),
        library,
    };
    let mut grouped = GroupedForest {
        forest,
        groups,
        calibration_time,
        stand_trees,
        curves: Vec::new(),
        species,
        sapling_groups: 0,
    };
    grouped.forest.instances = place(trees, &group_of, &grouped.forest, terrain);
    grouped.curves = calibrated.curves;
    Ok(grouped)
}

/// One instance per tree: a variant of its group by a hash of its cell, scaled to the
/// tree's height, turned by another hash.
fn place(
    trees: &[TreeInfo],
    group_of: &[usize],
    forest: &Forest,
    terrain: &Terrain,
) -> Vec<Instance> {
    let options = StandOptions::default();
    let instance = |(tree, g): (&TreeInfo, &usize)| {
        let variants = &forest.library[*g].variants;
        let unit = f64::midpoint(jitter(tree.cx, tree.cy, 3), 1.0);
        let k = ((unit * variants.len() as f64) as usize).min(variants.len() - 1);
        let half_yaw = jitter(tree.cx, tree.cy, 2) * std::f64::consts::FRAC_PI_2;
        let [x, z] = ground_position(tree, terrain, &options);
        Instance {
            position: [x, terrain.height(x, z), z],
            rotation: [0.0, half_yaw.sin() as f32, 0.0, half_yaw.cos() as f32],
            scale: tree.h as f32 / variants[k].height,
            species: *g as u16,
            variant: k as u16,
            tint: [128; 4],
        }
    };
    trees.iter().zip(group_of).map(instance).collect()
}

/// How the young plants of [`crate::saplings`] are grown and instanced.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SaplingGrowth {
    /// The settings the plants were drawn with: their bands of height.
    pub saplings: SaplingSettings,
    /// Height at which a sapling becomes a mature tree, in meters (`limit`).
    pub limit: f64,
    /// Variants per species and band.
    pub variants: u16,
    /// Seed of the variants.
    pub seed: u64,
    /// Levels of detail, textures and quality of their meshes.
    pub library: LibrarySettings,
}

impl GroupedForest {
    /// Adds the young plants: one species of the forest per species and band of height,
    /// whose variants are grown in the open to the calibrated age of the middle of the
    /// band, and one instance per plant, scaled to its height.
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
        let bands = growth.saplings.height_bands.max(1);
        let (low, high) = (growth.saplings.min_height, growth.limit);
        let mut keys: Vec<(usize, usize)> = saplings
            .iter()
            .map(|s| (usize::from(s.species), usize::from(s.band)))
            .collect();
        keys.sort_unstable();
        keys.dedup();
        let specs: Vec<VariantSpec> = keys
            .iter()
            .map(|&(s, band)| {
                let middle = low + (band as f64 + 0.5) * (high - low) / bands as f64;
                let (age, _) = age_for_height(&self.curves[s], middle);
                VariantSpec {
                    name: format!("{}_young{band}", ecosystem.plants[s].species),
                    species: self.species[s].clone(),
                    age,
                    count: growth.variants.max(1),
                    seed: plant_seed(growth.seed, (s * bands + band) as u32),
                }
            })
            .collect();
        let start = Instant::now();
        let library = build_library(&specs, &growth.library)
            .map_err(|e| EcosystemError::Preset(e.to_string()))?;
        let first = self.forest.library.len();
        let index = |s: &Sapling| {
            first
                + keys
                    .binary_search(&(usize::from(s.species), usize::from(s.band)))
                    .unwrap_or(0)
        };
        let mut counts = vec![0; keys.len()];
        for plant in saplings {
            counts[index(plant) - first] += 1;
        }
        self.forest.library.extend(library);
        self.forest.library_time += start.elapsed();
        let instances: Vec<Instance> = saplings
            .par_iter()
            .map(|s| sapling_instance(s, index(s), &self.forest, terrain))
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
        Ok(())
    }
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

    fn tree(s: usize, h: f64, c: f64, cx: i32) -> TreeInfo {
        let x = f64::from(cx) * 2.0 + 1.0;
        TreeInfo {
            s,
            h,
            cx,
            cy: 0,
            x,
            y: 1.0,
            c,
            age: 10.0,
            dbh: 0.1,
        }
    }

    #[test]
    fn bands_hold_as_many_trees_each() {
        let trees: Vec<TreeInfo> = (0..40)
            .map(|k: i32| {
                tree(
                    (k % 2) as usize,
                    f64::from(k),
                    1.0 - f64::from(k % 5) * 0.1,
                    k,
                )
            })
            .collect();
        let settings = GroupSettings {
            age_bands: 4,
            vigor_bands: 1,
            ..GroupSettings::default()
        };
        let (groups, group_of) = group_trees(&trees, 2, &settings);
        assert_eq!(groups.len(), 8);
        assert!(groups.iter().all(|g| g.trees.len() == 5));
        for (t, g) in group_of.iter().enumerate() {
            assert_eq!(groups[*g].species, trees[t].s);
            assert!(groups[*g].trees.contains(&t));
        }
        let first = &groups[0];
        assert_eq!((first.species, first.age_band), (0, 0));
        assert!(groups[1].height > first.height);
    }

    #[test]
    fn the_age_matches_the_height_of_the_tree() {
        let curve = [1.0, 2.0, 4.0, 7.0, 9.0, 10.0];
        assert_eq!(age_for_height(&curve, 7.2), (4, 7.0));
        assert_eq!(age_for_height(&curve, 40.0), (6, 10.0));
        assert_eq!(age_for_height(&curve, 0.0).0, 1);
    }

    #[test]
    fn a_model_must_name_a_species() {
        assert!(arbrume_species("", Path::new(".")).is_err());
        assert!(arbrume_species("no_such_preset", Path::new(".")).is_err());
        assert!(arbrume_species("spruce_like", Path::new(".")).is_ok());
    }
}
