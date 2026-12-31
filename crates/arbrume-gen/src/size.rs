//! The size of a plant without meshing it, for choosing a species, an age or a scale
//! that fits a place.
//!
//! The plant is grown as by [`crate::Generator::generate`], its root system included
//! since it lowers the collar, and measured above ground: on the cross-section disc of
//! each live node over the ground plane and on its leaves, placed as the mesh places
//! them (`arbrume_mesh::Mesher::leaf_instances`, the bark left unmeshed). Leaves that
//! hang below the base count. The sizes are those of the mesh within a fraction of a
//! branch radius. The wood ignores `max_cycle` and `min_radius` of the mesh options.
//! Textured leaves are cards: measure `textured_species` of the species for them.

use arbrume_core::graph::PlantGraph;
use arbrume_core::species::Species;
use arbrume_grow::Surroundings;
use arbrume_mesh::{LeafInstances, Mesher};
use glam::Vec3;
use rayon::prelude::*;
use serde::Serialize;

use crate::params::{GenError, GenParams};

/// Size of a grown plant, in meters, its base at the origin, Y up.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Size {
    /// Age of the plant, in growth cycles.
    pub age: u16,
    /// Highest point above the base: wood or leaf tip.
    pub height: f32,
    /// Extent along X and along Z.
    pub width: [f32; 2],
    /// The larger of the two widths.
    pub spread: f32,
    /// Height of the lowest leaf point above the base (negative for leaves that hang
    /// below it), `None` for a plant without leaves.
    pub crown_base: Option<f32>,
}

/// The size of the plant of `species` and `params` (see the module documentation).
///
/// # Errors
///
/// Returns [`GenError::Species`] or [`GenError::InvalidParam`] for an invalid species
/// or parameters.
pub fn size(species: &Species, params: &GenParams) -> Result<Size, GenError> {
    species.validate()?;
    params.validate()?;
    let open = Surroundings::none();
    let surroundings = params.surroundings.as_deref().unwrap_or(&open);
    let (graph, _) = crate::guided::grow(species, params, surroundings);
    let graph = crate::rooted::add(species, params, surroundings, graph);
    let graph = crate::snowed::load(species, params, params.mesh.max_cycle, graph);
    let leaves = Mesher::new().leaf_instances(&graph, species, &params.mesh)?;
    Ok(measure(&graph, &leaves, params.age))
}

/// [`size`] at each age of `ages`, the other parameters those of `params`; the plants
/// are grown in parallel on the `rayon` pool.
///
/// # Errors
///
/// Those of [`size`].
pub fn sizes(species: &Species, params: &GenParams, ages: &[u16]) -> Result<Vec<Size>, GenError> {
    ages.par_iter()
        .map(|&age| {
            let params = GenParams {
                age,
                ..params.clone()
            };
            size(species, &params)
        })
        .collect()
}

/// The size of `graph`, a plant of `species` at `age`, with `leaves` placed on it.
fn measure(graph: &PlantGraph, leaves: &LeafInstances, age: u16) -> Size {
    let wood = graph
        .node_ids()
        .filter(|&node| !graph.is_shed(node) && graph.position(node).y >= 0.0)
        .flat_map(|node| {
            let center = graph.position(node);
            let axis = graph
                .parent(node)
                .map_or(Vec3::Y, |parent| center - graph.position(parent))
                .normalize_or(Vec3::Y);
            let reach = (Vec3::ONE - axis * axis).max(Vec3::ZERO).map(f32::sqrt);
            let disc = reach * graph.radii()[node.index()];
            [center - disc, center + disc]
        });
    let leaf_points: Vec<Vec3> = leaves
        .instances
        .iter()
        .flat_map(|leaf| {
            let template = &leaves.templates[leaf.variant as usize].positions;
            let [forward, across, up] = leaf.axes.map(Vec3::from);
            template.iter().map(move |p| {
                let local = forward * p[0] + across * p[1] + up * p[2];
                Vec3::from(leaf.anchor) + local * leaf.size
            })
        })
        .collect();
    let points = wood.chain(leaf_points.iter().copied());
    let (low, high) = points.fold((Vec3::ZERO, Vec3::ZERO), |(low, high), point| {
        (low.min(point), high.max(point))
    });
    let width = [high.x - low.x, high.z - low.z];
    Size {
        age,
        height: high.y,
        width,
        spread: width[0].max(width[1]),
        crown_base: leaf_points.iter().map(|point| point.y).reduce(f32::min),
    }
}
