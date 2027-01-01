//! Stands: several plants grown in one environment, sharing their light.
//!
//! [`grow_together`] grows the plants of a stand in lockstep. Every cycle has three
//! phases, each done for all the plants before the next starts:
//!
//! 1. every self-organizing plant that senses light casts the shadow of its new metamers
//!    into one shared [`ShadowGrid`], with the coefficients of its own species
//!    ([`ShadowGrid::set_coefficients`]), and takes back that of the metamers it shed;
//! 2. every plant senses the grid, which then holds the shade of the whole stand as it
//!    was at the end of the previous cycle;
//! 3. every plant allocates, grows its shoots and sheds, on its own (in parallel on the
//!    `rayon` pool).
//!
//! No plant sees the growth of another within the same cycle, so the order of the
//! entries does not matter. The casts of phase 1 are summed in an order that depends
//! only on the entries (sorted by position, then seed, age, scale and species name),
//! never on the order they are given in, so the result does not change by a single bit
//! when the entries are permuted; entries equal in all these keys keep their order.
//!
//! Going up from the finest voxels, each grid takes the finest plant not yet placed and
//! every plant whose voxels are at most [`LEVEL_RATIO`] times its own, on its voxels.
//! The pyramid of a species with larger voxels is rescaled to them: same depth in
//! meters, same fade per meter ([`crate::ShadowParams::in_cell`]). Plants of very different sizes, trees and herbs,
//! cast into grids of their own voxels instead, since a tree's pyramid rescaled to the
//! voxels of a herb would take millions of voxels per metamer. A bud reads the shadow of
//! its own grid plus that of every other grid at its position, the gradients of the
//! others brought to its own voxel, with the full exposure `C` and the strength `a` of
//! its own species.
//!
//! Phase 1 is the sensing of the [`Competition`] stage, which casts before it reads, so
//! a stand with more than one plant sensing light senses twice per cycle: once to cast,
//! once more, every plant having cast, to read. Sensing is idempotent (the markers taken
//! by the first pass are not there for the second), so this changes the time, not the
//! plant.
//!
//! Climbers, species with a `[climbing]` table, are not grown in lockstep: once the
//! other plants are grown, each climber grows on its own, in parallel with the other
//! climbers, with the wood of every other plant ([`Tubes`]) as one more blocking
//! support that casts no shade.
//!
//! A plant given a target height ([`grow_together_to`]) that is still below it once the
//! stand has grown then grows extra cycles, alone, in the shade the stand casts.
//!
//! Parametric plants are grown as by [`crate::grow`]: they neither cast nor sense
//! shade. Space colonization markers are not shared: each plant scatters its own in its
//! own envelope, the envelope of the surroundings or, when there is none, its default
//! envelope ([`crate::default_envelope`]) moved to its position.

use arbrume_core::graph::PlantGraph;
use arbrume_core::species::{GrowthMode, Sensing, Species};
use glam::Vec3;
use rayon::prelude::*;
use std::sync::Arc;

use crate::climbing;
use crate::competition::{Competition, EngineOptions, default_envelope};
use crate::confine::Confined;
use crate::cycle::{grow_sensed, seed_plant};
use crate::leaf_fit::fit_leaves;
use crate::parametric::TropismBlend;
use crate::plant::Plant;
use crate::roots;
use crate::shadow::{ShadowGrid, ShadowParams};
use crate::shedding::ExposureShedding;
use crate::stage::{Context, Environment, Stages};
use crate::surroundings::{Occluder, Shape, Surroundings};
use crate::tubes::{DEFAULT_CELL, Tubes};
use crate::{GrowParams, ResourceFate, SelfOrganizingStages, finish, grow};

/// Largest ratio of voxel edges of two plants that share a shadow grid.
pub const LEVEL_RATIO: f32 = 2.0;

/// Thinnest wood of a plant of the stand a climber holds, radius in meters.
const HOST_MIN_RADIUS: f32 = 0.01;

/// One plant of a stand grown by [`grow_together`].
#[derive(Debug, Clone, Copy)]
pub struct Standing<'a> {
    /// Its species.
    pub species: &'a Species,
    /// Its seed, age and scale.
    pub params: GrowParams,
    /// Where it stands, in the frame of the surroundings.
    pub position: Vec3,
}

/// A self-organizing plant being grown in a stand.
struct Run<'a> {
    cx: Context<'a>,
    stages: SelfOrganizingStages<'a>,
    plant: Plant,
    /// Its shadow coefficients, when it senses light.
    shadow: Option<ShadowParams>,
    /// Index of the grid it casts into, when it senses light.
    level: usize,
}

impl Run<'_> {
    /// Senses cycle `cycle`, with the grids lent to the plant when it senses light: its
    /// own to cast into and read, the others to read.
    fn sense(&mut self, grids: &mut [Option<ShadowGrid>], cycle: u16) {
        let Some(params) = &self.shadow else {
            self.stages.environment.sense(&mut self.plant, cycle);
            return;
        };
        let environment = &mut self.stages.environment;
        let mut own = grids[self.level].take();
        if let Some(grid) = &mut own {
            grid.set_coefficients(params);
        }
        *environment.shadow_mut() = own;
        let foreign = environment.foreign_mut();
        foreign.extend(grids.iter_mut().filter_map(Option::take));
        environment.sense(&mut self.plant, cycle);
        let mut lent = std::mem::take(environment.foreign_mut()).into_iter();
        for (level, slot) in grids.iter_mut().enumerate() {
            *slot = if level == self.level {
                environment.shadow_mut().take()
            } else {
                lent.next()
            };
        }
    }
}

/// Grows several plants that shade one another. See the [module documentation](self).
///
/// A plant younger than the oldest starts later, so that all end together. Each graph
/// is returned in the frame of its own plant, standing at the origin, in the order of
/// `plants`. A stand of one plant at the origin gives the plant of [`crate::grow_in`].
#[must_use]
pub fn grow_together(plants: &[Standing], surroundings: &Surroundings) -> Vec<PlantGraph> {
    grow_together_with(plants, surroundings, EngineOptions::default())
}

/// Same as [`grow_together`] with explicit engine options, which change the time and
/// memory taken but never the plants.
#[must_use]
pub fn grow_together_with(
    plants: &[Standing],
    surroundings: &Surroundings,
    options: EngineOptions,
) -> Vec<PlantGraph> {
    let targets = vec![None; plants.len()];
    grow_together_to(plants, surroundings, options, &targets)
        .into_iter()
        .map(|(graph, _)| graph)
        .collect()
}

/// Same as [`grow_together_with`], each self-organizing plant with a target height in
/// `targets` (meters above its base, `None` for none, in the order of `plants`): once
/// the stand has grown, a plant whose highest node is still below its target grows on
/// alone, one cycle at a time in the shade of the stand as it stands, until it reaches
/// the target or has grown as many extra cycles as its age. The height is measured
/// before bending under weight and lowering the collar of a rooted plant. Climbers and
/// parametric plants ignore their target. Branches formed in the extra cycles take the
/// aging angle of a plant of the original age. Returns each graph with the number of
/// cycles its plant grew.
///
/// # Panics
///
/// When `targets` and `plants` differ in length.
#[must_use]
pub fn grow_together_to(
    plants: &[Standing],
    surroundings: &Surroundings,
    options: EngineOptions,
    targets: &[Option<f32>],
) -> Vec<(PlantGraph, u16)> {
    assert_eq!(targets.len(), plants.len(), "one target per plant");
    let order = canonical_order(plants);
    let sorted: Vec<&Standing> = order.iter().map(|&index| &plants[index]).collect();
    let own: Vec<Option<Surroundings>> = sorted
        .iter()
        .map(|standing| marker_surroundings(standing, surroundings))
        .collect();
    let mut runs: Vec<Option<Run>> = sorted
        .iter()
        .zip(&own)
        .map(|(standing, own)| start(standing, own.as_ref(), surroundings, options))
        .collect();
    let mut grids = shared_grids(&mut runs, options);
    let oldest = plants.iter().map(|p| p.params.age).max().unwrap_or(0);
    for step in 0..oldest {
        let cycles: Vec<Option<u16>> = runs
            .iter()
            .map(|run| {
                let age = run.as_ref()?.cx.age;
                step.checked_sub(oldest - age)
            })
            .collect();
        sense_all(&mut runs, &mut grids, &cycles);
        runs.par_iter_mut().zip(&cycles).for_each(|(run, cycle)| {
            if let (Some(run), Some(cycle)) = (run, cycle) {
                grow_sensed(&mut run.plant, &run.cx, &mut run.stages, *cycle);
            }
        });
    }
    let sorted_targets: Vec<Option<f32>> = order.iter().map(|&index| targets[index]).collect();
    grow_to_targets(&mut runs, &mut grids, &sorted_targets);
    let ages: Vec<u16> = runs
        .iter()
        .zip(&sorted)
        .map(|(run, standing)| run.as_ref().map_or(standing.params.age, |run| run.cx.age))
        .collect();
    let grown: Vec<Option<PlantGraph>> = runs
        .into_par_iter()
        .zip(sorted.par_iter())
        .map(|(run, standing)| match run {
            Some(run) => {
                let mut graph = finish(run.plant, &run.cx);
                fit_leaves(
                    &mut graph,
                    standing.species,
                    surroundings,
                    standing.position,
                );
                Some(graph)
            }
            None if is_climber(standing.species) => None,
            None => Some(grow(standing.species, &standing.params)),
        })
        .collect();
    let graphs = grow_climbers(grown, &sorted, &own, surroundings, options);
    let mut slots: Vec<Option<(PlantGraph, u16)>> =
        std::iter::repeat_with(|| None).take(plants.len()).collect();
    for ((graph, age), index) in graphs.into_iter().zip(ages).zip(order) {
        slots[index] = Some((graph, age));
    }
    slots.into_iter().flatten().collect()
}

/// Height of the highest live node of `plant` above its base.
fn height(plant: &Plant) -> f32 {
    let graph = &plant.graph;
    let live = (0..graph.node_count())
        .filter(|&index| !graph.is_shed(arbrume_core::graph::NodeId(index as u32)));
    live.map(|index| graph.positions()[index].y)
        .fold(0.0, f32::max)
}

/// The extra cycles of the plants of `runs` below their `targets`, in the order of the
/// runs; see [`grow_together_to`].
fn grow_to_targets(
    runs: &mut [Option<Run>],
    grids: &mut [Option<ShadowGrid>],
    targets: &[Option<f32>],
) {
    let limits: Vec<u16> = runs
        .iter()
        .map(|run| run.as_ref().map_or(0, |run| run.cx.age.saturating_mul(2)))
        .collect();
    loop {
        let cycles: Vec<Option<u16>> = runs
            .iter()
            .zip(targets.iter().zip(&limits))
            .map(|(run, (target, limit))| {
                let run = run.as_ref()?;
                let short = height(&run.plant) < (*target)?;
                (short && run.cx.age < *limit).then_some(run.cx.age)
            })
            .collect();
        if cycles.iter().all(Option::is_none) {
            return;
        }
        sense_all(runs, grids, &cycles);
        runs.par_iter_mut().zip(&cycles).for_each(|(run, cycle)| {
            if let (Some(run), Some(cycle)) = (run, cycle) {
                grow_sensed(&mut run.plant, &run.cx, &mut run.stages, *cycle);
                run.cx.age += 1;
            }
        });
    }
}

/// Indices of `plants` sorted by position, seed, age, scale and species name.
fn canonical_order(plants: &[Standing]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..plants.len()).collect();
    order.sort_by(|&a, &b| {
        let (a, b) = (&plants[a], &plants[b]);
        let position = |p: &Standing| p.position.to_array();
        let (pa, pb) = (position(a), position(b));
        (pa[0].total_cmp(&pb[0]))
            .then(pa[2].total_cmp(&pb[2]))
            .then(pa[1].total_cmp(&pb[1]))
            .then(a.params.seed.cmp(&b.params.seed))
            .then(a.params.age.cmp(&b.params.age))
            .then(a.params.scale.total_cmp(&b.params.scale))
            .then(a.species.name.cmp(&b.species.name))
    });
    order
}

/// Surroundings for the environment stage of a plant that scatters markers without an
/// envelope of the surroundings: its default envelope, moved to where it stands, and
/// the occluders of `shared`.
fn marker_surroundings(standing: &Standing, shared: &Surroundings) -> Option<Surroundings> {
    let model = &standing.species.growth.self_organization;
    let needed = standing.species.growth.mode == GrowthMode::SelfOrganizing
        && model.sensing != Sensing::Shadow
        && shared.envelope.is_none()
        && standing.position != Vec3::ZERO;
    needed.then(|| Surroundings {
        envelope: Some(moved(
            default_envelope(standing.species, standing.params.scale),
            standing.position,
        )),
        occluders: shared.occluders.clone(),
        water: None,
        canopy_light: shared.canopy_light,
        soft_envelope: false,
        cut: None,
    })
}

/// `shape` moved by `by`; a voxel mask is kept as it is.
fn moved(shape: Shape, by: Vec3) -> Shape {
    match shape {
        Shape::Sphere { center, radius } => Shape::Sphere {
            center: center + by,
            radius,
        },
        Shape::Ellipsoid { center, radii } => Shape::Ellipsoid {
            center: center + by,
            radii,
        },
        Shape::Box { min, max } => Shape::Box {
            min: min + by,
            max: max + by,
        },
        Shape::Cylinder {
            base,
            radius,
            height,
        } => Shape::Cylinder {
            base: base + by,
            radius,
            height,
        },
        Shape::Cone {
            base,
            radius,
            height,
        } => Shape::Cone {
            base: base + by,
            radius,
            height,
        },
        Shape::Hedge {
            base,
            length,
            widths,
            height,
            shoulder,
        } => Shape::Hedge {
            base: base + by,
            length,
            widths,
            height,
            shoulder,
        },
        Shape::Dome {
            base,
            radius,
            height,
            waist,
            square,
        } => Shape::Dome {
            base: base + by,
            radius,
            height,
            waist,
            square,
        },
        Shape::Voxels(mask) => Shape::Voxels(mask),
        Shape::Tubes(tubes) => Shape::Tubes(Arc::new(tubes.mapped(|p| p + by))),
    }
}

/// Whether `species` climbs: it grows after the other plants of the stand, on them.
fn is_climber(species: &Species) -> bool {
    species.climbing.is_some() && species.aquatic.is_none()
}

/// Grows the climbers of the stand, whose slots in `grown` are empty, on the wood of
/// the other plants as grown, and returns every graph. `sorted` and `own` are in the
/// order of `grown`.
fn grow_climbers(
    grown: Vec<Option<PlantGraph>>,
    sorted: &[&Standing],
    own: &[Option<Surroundings>],
    shared: &Surroundings,
    options: EngineOptions,
) -> Vec<PlantGraph> {
    if grown.iter().all(Option::is_some) {
        return grown.into_iter().flatten().collect();
    }
    let hosts = host_wood(&grown, sorted);
    let climbers: Vec<Option<PlantGraph>> = grown
        .par_iter()
        .zip(sorted.par_iter().zip(own.par_iter()))
        .map(|(graph, (standing, own))| {
            if graph.is_some() {
                return None;
            }
            let mut surroundings = own.as_ref().unwrap_or(shared).clone();
            if let Some(hosts) = &hosts {
                surroundings.occluders.push(Occluder {
                    shape: Shape::Tubes(Arc::clone(hosts)),
                    blocks: true,
                    shade: 0.0,
                });
            }
            Some(grow_climber(standing, &surroundings, options))
        })
        .collect();
    grown
        .into_iter()
        .zip(climbers)
        .filter_map(|(graph, climber)| graph.or(climber))
        .collect()
}

/// The wood of the grown plants of the stand, in the frame of the stand; `None` when
/// there is none. A plant with roots is lowered as [`crate::add_roots`] will lower it.
fn host_wood(grown: &[Option<PlantGraph>], sorted: &[&Standing]) -> Option<Arc<Tubes>> {
    let mut capsules = (Vec::new(), Vec::new(), Vec::new());
    for (graph, standing) in grown.iter().zip(sorted) {
        let Some(graph) = graph else {
            continue;
        };
        let lowered = standing
            .species
            .roots
            .as_ref()
            .and_then(|_| roots::collar_height(graph))
            .unwrap_or(0.0);
        let offset = standing.position - Vec3::Y * lowered;
        let wood = Tubes::from_graph(graph, offset, HOST_MIN_RADIUS);
        for (start, end, radii) in wood.capsules() {
            capsules.0.push(start);
            capsules.1.push(end);
            capsules.2.push(radii);
        }
    }
    let (starts, ends, radii) = capsules;
    (!starts.is_empty()).then(|| Arc::new(Tubes::new(starts, ends, radii, DEFAULT_CELL)))
}

/// A climber of the stand grown in `surroundings`, the frame of the stand, returned in
/// its own frame.
fn grow_climber(
    standing: &Standing,
    surroundings: &Surroundings,
    options: EngineOptions,
) -> PlantGraph {
    let cx = standing.params.context(standing.species);
    let both = [surroundings, surroundings];
    let plant = climbing::grow_climber_at(&cx, both, options, standing.position);
    let mut graph = finish(plant, &cx);
    climbing::dress(&mut graph, &cx, surroundings, standing.position);
    fit_leaves(
        &mut graph,
        standing.species,
        surroundings,
        standing.position,
    );
    graph
}

/// The run of a self-organizing plant before its first cycle, its environment stage
/// in `own` (surroundings with its default envelope) or else `surroundings`, its other
/// stages in `surroundings`; `None` for a parametric plant.
fn start<'a>(
    standing: &Standing<'a>,
    own: Option<&'a Surroundings>,
    surroundings: &'a Surroundings,
    options: EngineOptions,
) -> Option<Run<'a>> {
    if standing.species.growth.mode != GrowthMode::SelfOrganizing || is_climber(standing.species) {
        return None;
    }
    let default_envelope = own.is_some();
    let sensed = own.unwrap_or(surroundings);
    let cx = standing.params.context(standing.species);
    let mut stages = Stages {
        environment: if default_envelope {
            Competition::new(&cx, sensed, options)
                .at(standing.position)
                .without_approach()
        } else {
            Competition::new(&cx, sensed, options).at(standing.position)
        },
        fate: ResourceFate::new(cx, surroundings).at(standing.position),
        orientation: Confined::new(TropismBlend::new(cx), &cx, surroundings).at(standing.position),
        shedding: ExposureShedding::new(&cx).cut_in(&cx, surroundings, standing.position),
    };
    let shadow = stages
        .environment
        .shadow_mut()
        .take()
        .map(|grid| *grid.params());
    let plant = seed_plant(&cx, &mut stages.fate);
    Some(Run {
        cx,
        stages,
        plant,
        shadow,
        level: 0,
    })
}

/// The grids of the plants that sense light, finest first: each holds the plants whose
/// voxels are at most [`LEVEL_RATIO`] times its own, which are those of the finest of
/// them. Sets the level of every run.
fn shared_grids(runs: &mut [Option<Run>], options: EngineOptions) -> Vec<Option<ShadowGrid>> {
    let mut params: Vec<ShadowParams> =
        runs.iter().filter_map(|run| run.as_ref()?.shadow).collect();
    params.sort_by(|a, b| a.cell.total_cmp(&b.cell));
    let mut finest: Vec<ShadowParams> = Vec::new();
    for candidate in params {
        if finest
            .last()
            .is_none_or(|level| candidate.cell > level.cell * LEVEL_RATIO)
        {
            finest.push(candidate);
        }
    }
    for run in runs.iter_mut().flatten() {
        if let Some(own) = &run.shadow {
            let above = finest.iter().filter(|level| level.cell <= own.cell).count();
            run.level = above.saturating_sub(1);
        }
    }
    finest
        .into_iter()
        .map(|level| Some(ShadowGrid::new(level, options.storage)))
        .collect()
}

/// Phases 1 and 2 of a cycle: the plants growing this cycle (`cycles`) cast, then
/// read. One pass does both when at most one of them senses light.
fn sense_all(runs: &mut [Option<Run>], grids: &mut [Option<ShadowGrid>], cycles: &[Option<u16>]) {
    let growing = || {
        runs.iter()
            .zip(cycles)
            .filter(|(run, cycle)| run.is_some() && cycle.is_some())
    };
    let lit = growing()
        .filter(|(run, _)| run.as_ref().is_some_and(|run| run.shadow.is_some()))
        .count();
    for (run, cycle) in runs.iter_mut().zip(cycles) {
        if let (Some(run), Some(cycle)) = (run, cycle) {
            run.sense(grids, *cycle);
        }
    }
    if lit < 2 {
        return;
    }
    for (run, cycle) in runs.iter_mut().zip(cycles) {
        if let (Some(run), Some(cycle)) = (run, cycle)
            && run.shadow.is_some()
        {
            run.sense(grids, *cycle);
        }
    }
}
