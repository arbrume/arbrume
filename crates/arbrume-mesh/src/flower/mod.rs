//! The flowers of a plant: a few variants of its inflorescence, instanced at the flower
//! sites of the graph.
//!
//! **Variants.** [`FlowerSet`] draws `flowers.variants` inflorescences (`head`) made of
//! flowers (`bloom`) with a number of triangles each that depends on the tolerance of the
//! mesh and on how many flowers the plant bears, so that a coarser mesh has flowers of the
//! same size and colour with fewer triangles. Far enough, an inflorescence is one tapered
//! body of its mean colour, or a dome of rays for an umbel.
//!
//! **Sites.** Every site of the plant keeps its inflorescence at every level of detail, up to
//! [`ALWAYS`] of them; beyond, `leaf_fraction` thins the rest and the others grow to make up
//! for it. An inflorescence whose axis is not meshed stays where it is.
//!
//! **Colours.** The material carries the largest value of each channel over the flowers, and
//! the vertex colours the ratio to it, so they stay in `[0, 1]`.

mod bloom;
mod draft;
mod head;

use crate::axes::{Mount, Mounting};
use crate::{DEFAULT_TOLERANCE, MeshOptions};
use arbrume_core::graph::{OrganKind, OrganSite, PlantGraph};
use arbrume_core::math::DetMath;
use arbrume_core::mesh::{MeshBuffers, WindVertex};
use arbrume_core::rng::{Rng, Stream, mix64};
use arbrume_core::species::Flowers;
use draft::Draft;
use glam::Vec3;

/// Triangles of all the flowers of a plant at the default tolerance. Chosen by eye.
const BUDGET: f32 = 4200.0;
/// Fewest triangles of a flower at the default tolerance, whatever their number.
const LEAST: f32 = 3.0;
/// Fewest triangles of an inflorescence.
const LEAST_HEAD: f32 = 4.0;
/// Inflorescences a plant keeps at every level of detail.
const ALWAYS: usize = 300;
/// Largest factor on the size of an inflorescence that stands for others.
const MAX_ENLARGEMENT: f32 = 1.6;
/// Counter of the draws of an instance, far from those of the grower on the same stream.
const PLACE_DRAW: u64 = 1 << 32;
/// Largest corner of the box of a template, from its attachment, below which its flutter is
/// not normalized.
const MIN_REACH: f32 = 1e-6;

/// The inflorescences of one mesh: their geometry and their sites.
#[derive(Debug, Clone, Default)]
pub(crate) struct FlowerSet {
    templates: Vec<Draft>,
    /// Organ index of each inflorescence, in the order of the part.
    pub organs: Vec<u32>,
    /// Template of each inflorescence.
    picks: Vec<u32>,
    /// Where each is attached for the wind: on its own axis or on a kept ancestor.
    pub mounts: Vec<Mount>,
    /// Factor on the size of all of them.
    enlargement: f32,
    /// Base colour of the material.
    pub base_color: [f32; 3],
}

impl FlowerSet {
    /// Chooses the sites of `mounting.graph` that bear an inflorescence and draws the
    /// templates.
    pub(crate) fn plan(
        &mut self,
        mounting: &Mounting,
        flowers: Option<&Flowers>,
        options: &MeshOptions,
    ) {
        *self = Self::default();
        let Some(flowers) = flowers.filter(|_| options.leaf_fraction > 0.0) else {
            return;
        };
        let graph = mounting.graph;
        let mut sites: Vec<u32> = (0..graph.organs().len() as u32)
            .filter(|&organ| {
                let site = &graph.organs()[organ as usize];
                let born = options.max_cycle.is_none_or(|cycle| site.birth <= cycle);
                site.kind == OrganKind::Flower && site.scale > 0.0 && born
            })
            .filter(|&organ| !graph.is_shed(graph.organs()[organ as usize].node))
            .collect();
        if sites.is_empty() {
            return;
        }
        let all = sites.len();
        let kept = ((options.leaf_fraction * all as f32).ceil() as usize)
            .max(ALWAYS)
            .min(all);
        if kept < all {
            sites.sort_by_key(|&organ| {
                let node = graph.organs()[organ as usize].node.index() as u64;
                (mix64(options.seed ^ node), node)
            });
            sites.truncate(kept);
        }
        self.enlargement = (all as f32 / kept as f32).sqrt().min(MAX_ENLARGEMENT);
        let quality = (DEFAULT_TOLERANCE / options.tolerance).min(4.0);
        let each = flowers.inflorescence.flowers() as f32;
        let budget = (BUDGET / (all as f32 * each)).max(LEAST) * quality;
        let triangles = (budget * each).max(LEAST_HEAD);
        self.templates = (0..flowers.variants)
            .map(|variant| {
                let rng = Rng::new(options.seed, variant, Stream::FLOWER);
                head::draw(flowers, rng, triangles)
            })
            .collect();
        self.picks = sites
            .iter()
            .map(|&organ| {
                place_rng(options.seed, &graph.organs()[organ as usize]).below(flowers.variants)
            })
            .collect();
        if options.wind {
            let mount = |&organ: &u32| {
                let node = graph.organs()[organ as usize].node;
                mounting
                    .mount(node)
                    .unwrap_or_else(|| mounting.on_node(node, graph.chain_of(node)))
            };
            self.mounts = sites.iter().map(mount).collect();
        }
        self.organs = sites;
        self.factor_colors();
    }

    /// Splits the colours of the templates into the base colour and factors of it.
    fn factor_colors(&mut self) {
        let largest = self
            .templates
            .iter()
            .flat_map(|template| &template.colors)
            .fold(Vec3::ZERO, |most, &color| most.max(color))
            .clamp(Vec3::splat(1e-4), Vec3::ONE);
        for color in self.templates.iter_mut().flat_map(|t| &mut t.colors) {
            *color = (*color / largest).clamp(Vec3::ZERO, Vec3::ONE);
        }
        self.base_color = largest.to_array();
    }

    /// Number of vertices of each inflorescence, in the order of the part.
    pub(crate) fn vertex_runs(&self) -> impl Iterator<Item = usize> {
        self.picks
            .iter()
            .map(|&pick| self.templates[pick as usize].positions.len())
    }

    /// Number of vertices and of indices of the part.
    pub(crate) fn counts(&self) -> (usize, usize) {
        let indices = |&pick: &u32| self.templates[pick as usize].indices.len();
        (
            self.vertex_runs().sum(),
            self.picks.iter().map(indices).sum(),
        )
    }

    /// Fills `buffers` with every inflorescence of `graph`; `wind` holds the wind data of
    /// each attachment, or nothing.
    pub(crate) fn fill(
        &self,
        graph: &PlantGraph,
        flowers: &Flowers,
        seed: u64,
        wind: &[WindVertex],
        buffers: &mut MeshBuffers,
    ) {
        let (vertices, indices) = self.counts();
        *buffers = MeshBuffers {
            positions: Vec::with_capacity(vertices),
            normals: Vec::with_capacity(vertices),
            uvs: Vec::with_capacity(vertices),
            colors: Vec::with_capacity(vertices),
            wind: Vec::new(),
            indices: Vec::with_capacity(indices),
        };
        let bent = |plan: &arbrume_core::species::Inflorescence| {
            plan.bend_deg.abs() > 0.5 || plan.one_sided > 0.0
        };
        let turns = !bent(&flowers.inflorescence);
        for (slot, (&organ, &pick)) in self.organs.iter().zip(&self.picks).enumerate() {
            let template = &self.templates[pick as usize];
            let site = &graph.organs()[organ as usize];
            let mut rng = place_rng(seed, site);
            rng.next_u32();
            let size =
                site.scale * self.enlargement * flowers.size_variation.mul_add(rng.signed(), 1.0);
            let tilt = flowers.orientation_variation_deg.to_radians().max(1e-4);
            let forward = rng.unit_cone(site.direction, tilt);
            let up = site.normal.reject_from_normalized(forward);
            let up = up.normalize_or(forward.any_orthonormal_vector());
            let (sin, cos) = (rng.angle() * f32::from(u8::from(turns))).det_sin_cos();
            let up = up * cos + up.cross(forward) * sin;
            let across = up.cross(forward);
            let turned = |v: &Vec3| forward * v.x + across * v.y + up * v.z;
            let (base, origin) = (buffers.positions.len() as u32, graph.position(site.node));
            let points = template.positions.iter();
            buffers
                .positions
                .extend(points.map(|p| (origin + turned(p) * size).to_array()));
            let normals = template.normals.iter();
            buffers
                .normals
                .extend(normals.map(|n| turned(n).to_array()));
            buffers.uvs.extend(&template.uvs);
            let colors = template.colors.iter();
            buffers.colors.extend(colors.map(|c| [c.x, c.y, c.z, 1.0]));
            buffers
                .indices
                .extend(template.indices.iter().map(|i| base + i));
            if let Some(value) = wind.get(slot) {
                let lengths = template.positions.iter().map(|p| p.length());
                let reach = lengths.clone().fold(MIN_REACH, f32::max);
                buffers.wind.extend(lengths.map(|length| {
                    let mut vertex = *value;
                    vertex[5] = length / reach;
                    vertex
                }));
            }
        }
    }
}

/// Generator of the draws of the inflorescence at `site`, keyed on its node: the index of
/// a flower site can differ between the frames of a growth sequence.
fn place_rng(seed: u64, site: &OrganSite) -> Rng {
    Rng::at(seed, site.node.index() as u32, Stream::FLOWER, PLACE_DRAW)
}
