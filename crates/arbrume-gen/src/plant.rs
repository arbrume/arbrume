//! A generated plant and its summary statistics.

use std::time::Duration;

use arbrume_core::graph::{OrganKind, PlantGraph};
use arbrume_core::mesh::TreeMesh;
use arbrume_grow::GuideReport;
use serde::Serialize;

use crate::guests::PlantGuest;
use crate::params::GenParams;

/// Axis-aligned bounding box, in meters, Y up.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Bounds {
    /// Smallest coordinates.
    pub min: [f32; 3],
    /// Largest coordinates.
    pub max: [f32; 3],
}

impl Bounds {
    /// Size along each axis.
    #[must_use]
    pub fn size(&self) -> [f32; 3] {
        std::array::from_fn(|axis| self.max[axis] - self.min[axis])
    }
}

/// Summary of a generated plant.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize)]
pub struct Stats {
    /// Nodes (metamers) of the graph, those of guests left out.
    pub nodes: usize,
    /// Chains (axes) of the graph.
    pub chains: usize,
    /// Leaf sites of the graph, those of size 0 (fitted out of the surroundings)
    /// included. The mesh may hold fewer leaves (`leaf_fraction`, size 0).
    pub leaf_sites: usize,
    /// Vertices of the mesh, all parts.
    pub vertices: usize,
    /// Triangles of the mesh, all parts.
    pub triangles: usize,
    /// Bounding box of the mesh vertices, `None` for an empty mesh.
    pub bounds: Option<Bounds>,
    /// Vertical extent of the mesh in meters (0 for an empty mesh).
    pub height: f32,
}

impl Stats {
    /// Statistics of a graph and of its mesh.
    #[must_use]
    pub fn of(graph: &PlantGraph, mesh: &TreeMesh) -> Self {
        let mut stats = Self {
            nodes: graph.node_count(),
            chains: graph.chain_count(),
            leaf_sites: graph
                .organs()
                .iter()
                .filter(|site| site.kind == OrganKind::Leaf)
                .count(),
            ..Self::default()
        };
        stats.set_mesh(mesh);
        stats
    }

    /// Replaces the mesh statistics (vertices, triangles, bounds, height) by those of
    /// `mesh`.
    pub fn set_mesh(&mut self, mesh: &TreeMesh) {
        self.vertices = mesh.parts.iter().map(|p| p.buffers.positions.len()).sum();
        self.triangles = mesh.triangle_count();
        self.bounds = mesh_bounds(mesh);
        self.height = self.bounds.map_or(0.0, |b| b.size()[1]);
    }
}

/// Bounding box of every vertex of `mesh`.
fn mesh_bounds(mesh: &TreeMesh) -> Option<Bounds> {
    let mut points = mesh.parts.iter().flat_map(|p| p.buffers.positions.iter());
    let first = *points.next()?;
    let mut bounds = Bounds {
        min: first,
        max: first,
    };
    for point in points {
        for (axis, &value) in point.iter().enumerate() {
            bounds.min[axis] = bounds.min[axis].min(value);
            bounds.max[axis] = bounds.max[axis].max(value);
        }
    }
    Some(bounds)
}

/// A generated plant: its parameters, skeleton, mesh and statistics.
///
/// The graph holds the skeleton (node positions, radii, parents, chains, orders, births)
/// and the organ sites, everything a skeleton or annotation exporter needs.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plant {
    /// Parameters the plant was generated with; `mesh` holds the options of the current
    /// mesh.
    pub params: GenParams,
    /// The grown plant graph.
    pub graph: PlantGraph,
    /// The mesh of the graph.
    pub mesh: TreeMesh,
    /// Statistics of the graph and of the mesh.
    pub stats: Stats,
    /// The plants living on its branches; their meshes are the last parts of `mesh`.
    pub guests: Vec<PlantGuest>,
    /// What the guides of the parameters did, when there are some.
    pub guides: Option<GuideReport>,
    /// For a frame of a growth sequence, the growth cycle it stands at the end of.
    pub frame_cycle: Option<u16>,
}

impl Plant {
    /// The last growth cycle shown: that of a frame, or `max_cycle` of the mesh options;
    /// `None` for a whole plant.
    #[must_use]
    pub fn shown_cycle(&self) -> Option<u16> {
        self.frame_cycle.or(self.params.mesh.max_cycle)
    }
}

/// Wall-clock time of the stages of one generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Timings {
    /// Growth of the graph.
    pub grow: Duration,
    /// Meshing.
    pub mesh: Duration,
}
