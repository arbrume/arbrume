//! The guests of a plant (`[[guests]]` of its species): where they sit on the branches,
//! how they grow, and how their meshes are added to that of their host.
//!
//! A guest is grown alone from its own preset at the origin and meshed with the options of
//! its host. Its mesh is then turned and moved to its branch and added as parts of its
//! own, with its own material and textures, after the parts of the host. The guests of
//! one entry share their parts. Baked wind data moves a guest with the point of the
//! branch that bears it: only its leaves flutter.

use std::sync::Arc;

use arbrume_core::graph::{ChainId, NodeId, PlantGraph};
use arbrume_core::math::DetMath;
use arbrume_core::mesh::{
    MeshBuffers, MeshPart, MeshProvenance, PartKind, SemanticClass, TreeMesh, VertexRun, WindTable,
    WindVertex,
};
use arbrume_core::rng::{Rng, Stream};
use arbrume_core::species::{Guest, Species, SpeciesError};
use arbrume_grow::{GrowParams, Surroundings};
use arbrume_mesh::{MeshCounts, MeshOptions};
use glam::{Mat3, Vec3};

use crate::batch::Generator;
use crate::params::{GenError, GenParams};
use crate::presets::preset;

/// Draws that place the guests and choose their age and scale.
const PLACING: Stream = Stream::custom(0x6755);

/// Length of branch, in radii on each side of a guest, over which its swelling fades.
const SWELLING_REACH: f32 = 6.0;

/// One plant living on a branch of another.
#[derive(Debug, Clone, PartialEq)]
pub struct PlantGuest {
    /// Index of its entry in the `[[guests]]` of the host species.
    pub entry: usize,
    /// Species of the guest.
    pub species: Arc<Species>,
    /// The guest, grown at the origin.
    pub graph: PlantGraph,
    /// Node of the host that bears it.
    pub node: NodeId,
    /// Directions of the axes of the guest in the frame of the host.
    pub axes: [[f32; 3]; 3],
}

impl PlantGuest {
    /// Moves `buffers` from the frame of the guest to that of the host `graph`.
    fn place(&self, graph: &PlantGraph, buffers: &mut MeshBuffers) {
        let turn = Mat3::from_cols_array_2d(&self.axes);
        let foot = graph.position(self.node);
        for position in &mut buffers.positions {
            *position = (turn * Vec3::from_array(*position) + foot).to_array();
        }
        for normal in &mut buffers.normals {
            *normal = (turn * Vec3::from_array(*normal)).to_array();
        }
    }
}

/// The species of the guests of `species`, one per entry.
///
/// # Errors
///
/// Returns [`GenError::Species`] for an entry that names no preset.
pub fn guest_species(species: &Species) -> Result<Vec<Arc<Species>>, GenError> {
    species
        .guests
        .iter()
        .map(|guest| {
            preset(&guest.species).map(Arc::new).ok_or_else(|| {
                GenError::Species(SpeciesError::Invalid {
                    field: "guests.species",
                    reason: format!("`{}` is not a preset", guest.species),
                })
            })
        })
        .collect()
}

/// Grows the guests of the plant `graph`, grown from `species` and `params`, and widens
/// the branches that bear them. `graph` is unchanged for a plant without guests.
///
/// # Errors
///
/// Those of [`guest_species`].
pub fn settle_guests(
    species: &Species,
    params: &GenParams,
    graph: &mut PlantGraph,
) -> Result<Vec<PlantGuest>, GenError> {
    let mut guests = Vec::new();
    for (entry, own) in guest_species(species)?.into_iter().enumerate() {
        let layer = &species.guests[entry];
        let mut rng = Rng::new(params.seed, entry as u32, PLACING);
        if !rng.chance(layer.probability) {
            continue;
        }
        let [fewest, most] = layer.count.map(u32::from);
        let count = fewest + rng.below(most - fewest + 1);
        let mut sites = sites(graph, layer);
        for _ in 0..count {
            if sites.is_empty() {
                break;
            }
            let node = sites.swap_remove(rng.below(sites.len() as u32) as usize);
            let axes = stance(graph, node, layer.upright, &mut rng);
            let [youngest, oldest] = layer.age.map(u32::from);
            let age = youngest + rng.below(oldest - youngest + 1);
            let grow = GrowParams {
                seed: rng.next_u64(),
                age: (age as u16).min(params.age),
                scale: rng.range(layer.scale[0], layer.scale[1]),
            };
            guests.push(PlantGuest {
                entry,
                species: Arc::clone(&own),
                graph: arbrume_grow::grow_in(&own, &grow, &Surroundings::none()),
                node,
                axes,
            });
        }
    }
    for guest in &guests {
        swell(graph, guest.node, species.guests[guest.entry].swelling);
    }
    Ok(guests)
}

/// Nodes of the branches of `graph` that can bear a guest of `layer`.
fn sites(graph: &PlantGraph, layer: &Guest) -> Vec<NodeId> {
    let top = graph.bounds().map_or(0.0, |bounds| bounds.max.y);
    let [low, high] = layer.height.map(|part| part * top);
    let [near, far] = layer.along;
    graph
        .node_ids()
        .filter(|&node| {
            let index = node.index();
            let height = graph.positions()[index].y;
            graph.orders()[index] > 0
                && !graph.is_shed(node)
                && !graph.flags()[index].is_root()
                && graph.radii()[index] >= layer.branch_radius
                && (low..=high).contains(&height)
                && (near..=far).contains(&along(graph, node))
        })
        .collect()
}

/// Axes of a guest at `node`: its upward axis between the vertical and the direction away
/// from the trunk, turned about it at random.
fn stance(graph: &PlantGraph, node: NodeId, upright: f32, rng: &mut Rng) -> [[f32; 3]; 3] {
    let point = graph.position(node);
    let away = Vec3::new(point.x, 0.0, point.z).normalize_or_zero();
    let up = Vec3::Y
        .lerp(away, 1.0 - upright)
        .try_normalize()
        .unwrap_or(Vec3::Y);
    let side = up.any_orthonormal_vector();
    let angle = rng.angle();
    let across = side * angle.det_cos() + up.cross(side) * angle.det_sin();
    [across, up, across.cross(up)].map(|axis| axis.to_array())
}

/// Widens the branch of `node` around it by the fraction `swelling` of its radius.
fn swell(graph: &mut PlantGraph, node: NodeId, swelling: f32) {
    let center = graph.position(node);
    let reach = SWELLING_REACH * graph.radii()[node.index()];
    let nodes: Vec<NodeId> = graph.chain_nodes_rev(graph.chain_of(node)).collect();
    for near in nodes {
        let away = graph.position(near).distance(center) / reach.max(f32::MIN_POSITIVE);
        if away < 1.0 {
            let rise = 1.0 - away * away;
            graph.radii_mut()[near.index()] *= 1.0 + swelling * rise * rise;
        }
    }
}

/// Position of `node` along its branch, from 0 at the base to 1 at the tip.
fn along(graph: &PlantGraph, node: NodeId) -> f32 {
    let chain = graph.chain_of(node);
    let length: f32 = graph
        .chain_nodes_rev(chain)
        .skip_while(|other| *other != node)
        .map(|other| graph.internode_length(other))
        .sum();
    (length / graph.chain_length(chain).max(1e-6)).clamp(0.0, 1.0)
}

/// Wind data of the point `node` of the host `graph` whose branches are `table`: that of
/// the nearest branch below it that is meshed.
fn wind_at(table: &WindTable, graph: &PlantGraph, mut node: NodeId) -> WindVertex {
    loop {
        let chain: ChainId = graph.chain_of(node);
        let own = table
            .branches
            .iter()
            .position(|branch| branch.chain == chain.0);
        if let Some(index) = own {
            let branch = &table.branches[index];
            let [mut x0, mut x1, mut x2, mut x3] = branch.lineage_x;
            let x = along(graph, node);
            match branch.level {
                0 => x0 = x,
                1 => x1 = x,
                2 => x2 = x,
                _ => x3 = x,
            }
            return [x0, x1, x2, x3, index as f32, 0.0];
        }
        let attach = graph.chain(chain).attach;
        if !attach.is_some() {
            return [0.0; 6];
        }
        node = attach;
    }
}

/// Moves every vertex of `wind` with the point `site`, each keeping its flutter.
fn hold(wind: &mut [WindVertex], site: &WindVertex) {
    for vertex in wind {
        vertex[..5].copy_from_slice(&site[..5]);
    }
}

/// Appends `runs`, the runs of another mesh, to `before` when their vertices are appended.
fn continue_runs(before: &mut Vec<VertexRun>, runs: Vec<VertexRun>) {
    let first = before.last().map_or(0, |run| run.start + run.len);
    before.extend(runs.into_iter().map(|run| VertexRun {
        start: run.start + first,
        ..run
    }));
}

/// Whether two parts are the same part of two guests of one species.
fn same_part(a: &MeshPart, b: &MeshPart) -> bool {
    a.kind == b.kind && a.is_flowers() == b.is_flowers()
}

/// Whether `runs` are those of a flower part.
fn of_flowers(runs: &[VertexRun]) -> bool {
    let first = runs.first();
    first.is_some_and(|run| run.class == SemanticClass::Flower)
}

/// The options guests are meshed with on a plant meshed with `options`: a guest has its own
/// age, which the last cycle of its host does not bound.
const fn guest_options(options: &MeshOptions) -> MeshOptions {
    MeshOptions {
        max_cycle: None,
        ..*options
    }
}

/// Appends the vertices and triangles of `from` to `to`.
fn append(to: &mut MeshBuffers, from: MeshBuffers) {
    let first = to.positions.len() as u32;
    to.positions.extend(from.positions);
    to.normals.extend(from.normals);
    to.uvs.extend(from.uvs);
    to.colors.extend(from.colors);
    to.wind.extend(from.wind);
    to.indices
        .extend(from.indices.into_iter().map(|index| index + first));
}

impl Generator {
    /// Adds the meshes of `guests`, borne by the plant `graph`, to its mesh `mesh`, built
    /// with `options`.
    pub(crate) fn mesh_guests(
        &mut self,
        graph: &PlantGraph,
        guests: &[PlantGuest],
        options: &MeshOptions,
        mesh: &mut TreeMesh,
    ) -> Result<(), GenError> {
        let options = guest_options(options);
        let mut added: Vec<(usize, MeshPart)> = Vec::new();
        for guest in guests {
            let meshed = self.meshed(&guest.species);
            let mut own = self.mesher.mesh(&guest.graph, &meshed, &options)?;
            if let Some(cache) = self.textures() {
                cache.get(&guest.species)?.apply(&mut own, &guest.species);
            }
            let wind = mesh
                .wind
                .as_ref()
                .map(|table| wind_at(table, graph, guest.node));
            for mut part in own.parts {
                guest.place(graph, &mut part.buffers);
                if let Some(site) = wind {
                    hold(&mut part.buffers.wind, &site);
                }
                let same = added
                    .iter_mut()
                    .find(|(entry, other)| *entry == guest.entry && same_part(other, &part));
                match same {
                    Some((_, other)) => append(&mut other.buffers, part.buffers),
                    None => added.push((guest.entry, part)),
                }
            }
        }
        mesh.parts.extend(added.into_iter().map(|(_, part)| part));
        Ok(())
    }

    /// Adds the vertices and triangles of the meshes of `guests` to `counts`.
    pub(crate) fn count_guests(
        &mut self,
        guests: &[PlantGuest],
        options: &MeshOptions,
        counts: &mut MeshCounts,
    ) -> Result<(), GenError> {
        let options = guest_options(options);
        for guest in guests {
            let meshed = self.meshed(&guest.species);
            let own = self.mesher.counts(&guest.graph, &meshed, &options)?;
            counts.bark_vertices += own.bark_vertices;
            counts.bark_triangles += own.bark_triangles;
            counts.leaves += own.leaves;
            counts.leaf_vertices += own.leaf_vertices;
            counts.leaf_triangles += own.leaf_triangles;
            counts.flower_vertices += own.flower_vertices;
            counts.flower_triangles += own.flower_triangles;
        }
        Ok(())
    }

    /// Adds the provenance of the parts of [`Generator::mesh_guests`] to that of the host
    /// `graph`: chains and organs of the guests are numbered on from those of the host.
    pub(crate) fn guest_provenance(
        &mut self,
        graph: &PlantGraph,
        guests: &[PlantGuest],
        options: &MeshOptions,
        provenance: &mut MeshProvenance,
    ) -> Result<(), GenError> {
        let options = guest_options(options);
        let mut added: Vec<(usize, PartKind, Vec<VertexRun>)> = Vec::new();
        let (mut chains, mut organs) = (graph.chain_count() as u32, graph.organs().len() as u32);
        for guest in guests {
            let meshed = self.meshed(&guest.species);
            let own = self.mesher.provenance(&guest.graph, &meshed, &options)?;
            for (kind, mut runs) in own.parts {
                let shift = if kind == PartKind::Bark {
                    chains
                } else {
                    organs
                };
                for run in &mut runs {
                    run.instance += shift;
                }
                let same = added.iter_mut().find(|(entry, other, before)| {
                    *entry == guest.entry
                        && *other == kind
                        && of_flowers(before) == of_flowers(&runs)
                });
                if let Some((_, _, before)) = same {
                    continue_runs(before, runs);
                } else {
                    added.push((guest.entry, kind, runs));
                }
            }
            chains += guest.graph.chain_count() as u32;
            organs += guest.graph.organs().len() as u32;
        }
        let parts = added.into_iter().map(|(_, kind, runs)| (kind, runs));
        provenance.parts.extend(parts);
        Ok(())
    }
}
