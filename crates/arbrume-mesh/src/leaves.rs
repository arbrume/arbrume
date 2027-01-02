//! Leaf instancing: which organ sites get a leaf, in what order, and the leaf part of
//! the mesh.
//!
//! **Selection.** A site gets a leaf when its kind is `Leaf`, its size factor is positive
//! (a leaf fitted out of its surroundings has 0) and its node is not shed.
//! With an age cut at cycle `c`, the site and its node must be born by `c`, and the leaf
//! must not be older than the retention of the species (`c - birth < retention_cycles`).
//!
//! **Order and level of detail.** Leaves are stored in a random order so that any prefix
//! of the leaf buffer is an unbiased sample of the crown (the stochastic simplification
//! of Cook et al. 2007, used for foliage by Livny et al. 2011 and Pirk et al. 2012). Each
//! site draws a key from the random stream of its organ index; sites are sorted by the
//! top bits of the key with a counting sort, sites sharing a bucket staying in organ
//! order. The order of a site therefore depends on the seed and on its own index only: it
//! does not change when other sites appear, when the plant is cut at an earlier age, or
//! with the thread count. A fraction `f` keeps the first `ceil(f n)` leaves and
//! multiplies their size by `sqrt(n / kept)`, which preserves the total leaf area.
//!
//! **Bounded enlargement.** The few leaves left of a small plant would reach far out of
//! it. An enlarged leaf or twig is therefore at most [`REACH_SHARE`] of the size of the
//! plant long, or a little longer than it was ([`GROWTH_SHARE`]) when it already was that
//! long, as a blade of grass is. A single leaf that would grow longer is widened instead,
//! by at most [`GROWTH_SHARE`] of the size of the plant (the geometric mean of its height
//! and width, so that a carpet of grass counts as small); when that does not make up the
//! area, more leaves than the fraction asks for are kept. With an age cut, the size is
//! that of the plant at that age. A twig counts with all its leaves, so that how many are
//! kept does not depend on `twig_leaf_fraction` and a coarser level never has more twigs;
//! the enlarged leaves of a thinned twig may reach a little farther.
//!
//! **Clumps and shade.** A site is also dropped by the clumping of the species, and the
//! colour of a kept leaf darkened by its inner shade ([`crate::crown`]); the shade is
//! measured over the eligible leaves before `leaf_fraction` keeps a fraction of them.
//! Bare twigs (`foliage.bare`) are neither clumped nor shaded.
//!
//! **Instance.** A leaf is a template of the species (a single leaf, or one of the
//! variants of its twig, see [`crate::twig`]) placed in the frame of its site:
//! `direction`, `normal x direction` and `normal`. The site is on the centerline of the
//! axis, so the leaf is moved out by the radius of its node along the part of
//! `direction` that is orthogonal to the internode. Size, attitude and colour vary from
//! leaf to leaf by the amounts of the species; the draws come from the stream of the
//! organ index, as does the choice of the variant. Colour variation is written as a
//! vertex colour, at most 1 per channel, which multiplies the base colour of the
//! material; the template adds its own tint per vertex (the shade of each leaf of a twig
//! and the colour of its stem).
//!
//! Every instance has the same number of vertices and indices, so instance `k` owns a
//! fixed range of the buffers, and blocks of instances are filled independently.

use crate::axes::{Mount, Mounting};
use crate::crown;
use crate::twig::TemplateSet;
use crate::{MeshOptions, OrphanLeaves};
use arbrume_core::graph::{Aabb, OrganKind, OrganSite, PlantGraph};
use arbrume_core::math::DetMath;
use arbrume_core::mesh::{MeshBuffers, WindVertex};
use arbrume_core::rng::{Rng, Stream};
use arbrume_core::species::Foliage;
use glam::Vec3;
use rayon::prelude::*;

/// Number of bits of the random key used to order leaves.
const ORDER_BITS: u32 = 12;

/// Longest an enlarged leaf or twig may be, as a share of the size of the plant. Chosen by
/// eye on the presets.
const REACH_SHARE: f32 = 0.35;

/// Share of its length that a leaf already longer than [`REACH_SHARE`] may gain, and share of
/// the size of the plant that a single leaf may gain in width. Chosen by eye on the presets.
const GROWTH_SHARE: f32 = 0.15;

/// Leaves per independently filled block.
const BLOCK: usize = 256;

/// The leaves of one mesh: organ indices in buffer order, and their enlargement. Kept
/// between meshes so that its buffers are reused.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct LeafSet {
    /// Organ index of each kept leaf, in buffer order.
    pub organs: Vec<u32>,
    /// Factor applied to the size of every kept leaf.
    pub enlargement: f32,
    /// Factor applied to the width of every kept leaf on top of `enlargement`.
    pub widening: f32,
    /// Fraction of the leaves under which no more are left out; 0 without leaves.
    pub fewest: f32,
    /// Where each kept leaf is attached, in buffer order, when some leaves were moved
    /// to an ancestor of their axis ([`OrphanLeaves::Reattach`]); empty otherwise, every
    /// leaf then being attached at its own node.
    pub mounts: Vec<Mount>,
    /// Colour factor per channel of the inner shade and the winter colour of each kept leaf,
    /// in buffer order; empty without them.
    pub shades: Vec<[f32; 3]>,
    /// Scratch of the counting sort: where the next leaf of each bucket goes.
    starts: Vec<u32>,
}

/// Bucket of the random order the organ `organ` falls in.
fn order_key(seed: u64, organ: usize) -> usize {
    (Rng::new(seed, organ as u32, Stream::FOLIAGE).next_u32() >> (32 - ORDER_BITS)) as usize
}

/// `true` when `site` bears a leaf under `options`.
fn bears_leaf(graph: &PlantGraph, site: &OrganSite, options: &MeshOptions, retention: u16) -> bool {
    let live = site.kind == OrganKind::Leaf && site.scale > 0.0 && !graph.is_shed(site.node);
    let Some(cycle) = options.max_cycle else {
        return live;
    };
    let born = site.birth <= cycle && graph.births()[site.node.index()] <= cycle;
    live && born && cycle - site.birth < retention
}

/// How much longer and wider the leaves of a plant may be drawn.
#[derive(Debug, Clone, Copy)]
struct Room {
    /// Largest factor on the length, at least 1.
    length: f32,
    /// Largest factor on the width, at least 1.
    width: f32,
}

impl Room {
    /// The room of `foliage` on `graph`, as it was at `max_cycle` if given.
    fn new(graph: &PlantGraph, foliage: &Foliage, max_cycle: Option<u16>) -> Self {
        let twig = &foliage.twig;
        let stem = if twig.enabled() { twig.length } else { 0.0 };
        let largest = foliage.size_along_axis.bounds().1 * foliage.size_with_age.bounds().1;
        let reach = largest * (stem + foliage.length);
        let bounds = graph.bounds_at_cycle(max_cycle.unwrap_or(u16::MAX));
        let spread = bounds.map_or(Vec3::ZERO, Aabb::size);
        let (height, width) = (spread.y.max(reach), spread.x.max(spread.z).max(reach));
        let plant = (height * width).sqrt();
        let longest = (REACH_SHARE * plant).max((1.0 + GROWTH_SHARE) * reach);
        let length = longest / reach;
        let width = if twig.enabled() {
            length
        } else {
            1.0 + GROWTH_SHARE * plant / (reach * foliage.width_ratio)
        };
        Self { length, width }
    }

    /// Fewest leaves, at least `kept`, that can stand for `all` of them.
    fn fewest(self, all: usize, kept: usize) -> usize {
        kept.max((all as f32 / (self.length * self.width)).ceil() as usize)
    }

    /// Length and width factors whose product is `area`, equal when the room allows it.
    fn split(self, area: f32) -> (f32, f32) {
        let even = area.sqrt();
        if even <= self.length.min(self.width) {
            return (even, even);
        }
        let length = even.max(area / self.width).min(self.length);
        (length, (area / length).min(self.width))
    }
}

/// Chooses and orders the leaves of `graph` into `set`. `mounting` says which axes are
/// meshed; it decides, with `options.orphan_leaves`, what happens to the leaves of the
/// others.
pub(crate) fn select_leaves(
    set: &mut LeafSet,
    mounting: &Mounting,
    foliage: &Foliage,
    options: &MeshOptions,
) {
    set.organs.clear();
    set.mounts.clear();
    set.shades.clear();
    (set.enlargement, set.widening, set.fewest) = (1.0, 1.0, 0.0);
    let no_stem = !foliage.twig.enabled() || foliage.twig.stem_radius <= 0.0;
    if !foliage.enabled || options.leaf_fraction <= 0.0 || (foliage.bare && no_stem) {
        return;
    }
    let graph = mounting.graph;
    let retention = foliage.retention_cycles;
    let drop = options.orphan_leaves == OrphanLeaves::Drop;
    let own_kept = |site: &OrganSite| mounting.kept[graph.chain_of(site.node).index()];
    let clumped = |organ: usize, site: &OrganSite| {
        crown::kept(foliage, options.seed, organ, graph.position(site.node))
    };
    let live = |(organ, site): (usize, &OrganSite)| {
        bears_leaf(graph, site, options, retention) && clumped(organ, site)
    };
    let eligible = |(organ, site): (usize, &OrganSite)| {
        (live((organ, site)) && (!drop || own_kept(site)))
            .then(|| (organ, order_key(options.seed, organ)))
    };
    let starts = &mut set.starts;
    starts.clear();
    starts.resize((1 << ORDER_BITS) + 1, 0);
    for (_, key) in graph.organs().iter().enumerate().filter_map(eligible) {
        starts[key + 1] += 1;
    }
    for key in 0..1 << ORDER_BITS {
        starts[key + 1] += starts[key];
    }
    let total = starts[1 << ORDER_BITS] as usize;
    if total == 0 {
        return;
    }
    set.organs.resize(total, 0);
    for (organ, key) in graph.organs().iter().enumerate().filter_map(eligible) {
        set.organs[starts[key] as usize] = organ as u32;
        starts[key] += 1;
    }
    set.shades = crown::shades(graph, foliage, options.seed, &set.organs);
    let all = if drop {
        graph
            .organs()
            .iter()
            .enumerate()
            .filter(|&leaf| live(leaf))
            .count()
    } else {
        total
    };
    let wanted = (options.leaf_fraction * total as f32).ceil() as usize;
    let room = Room::new(graph, foliage, options.max_cycle);
    let kept = room.fewest(all, wanted).clamp(1, total);
    set.fewest = room.fewest(all, 1) as f32 / total as f32;
    set.organs.truncate(kept);
    set.shades.truncate(kept);
    let (length, width) = room.split(all as f32 / kept as f32);
    (set.enlargement, set.widening) = (length, width / length);
    let sites = graph.organs();
    let orphans = |&organ: &u32| !own_kept(&sites[organ as usize]);
    if options.orphan_leaves == OrphanLeaves::Reattach && set.organs.iter().any(orphans) {
        let mount = |&organ: &u32| {
            let node = sites[organ as usize].node;
            mounting
                .mount(node)
                .unwrap_or_else(|| mounting.on_node(node, graph.chain_of(node)))
        };
        set.mounts.extend(set.organs.iter().map(mount));
    }
}

/// One leaf (or twig) of the leaf part: the template variant and the transform that
/// place it, as [`crate::Mesher::leaf_instances`] returns them.
///
/// A vertex `p` of the template becomes `anchor + size * (p.x axes[0] + p.y axes[1] +
/// p.z axes[2])`, and its normal `n` becomes `n.x axes[0] + n.y axes[1] + n.z axes[2]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LeafInstance {
    /// Organ index of the site in the graph.
    pub organ: u32,
    /// Chain id of the axis the leaf is attached to: its own, or the kept ancestor it
    /// was moved to.
    pub chain: u32,
    /// Point of the bark surface the leaf is attached at.
    pub anchor: [f32; 3],
    /// Unit axes of the leaf frame: forward (base to tip), across, up.
    pub axes: [[f32; 3]; 3],
    /// Uniform scale of the template.
    pub size: f32,
    /// Colour factor of the leaf, multiplied with the tints of the template.
    pub color: [f32; 3],
    /// Template variant.
    pub variant: u32,
}

/// The part of the leaf buffers owned by a run of leaves.
struct LeafOut<'a> {
    positions: &'a mut [[f32; 3]],
    normals: &'a mut [[f32; 3]],
    uvs: &'a mut [[f32; 2]],
    colors: &'a mut [[f32; 4]],
    /// Empty without wind data.
    wind: &'a mut [WindVertex],
    indices: &'a mut [u32],
    /// Index of the first vertex of the run in the whole buffer.
    base: u32,
}

/// Everything needed to write any leaf of one mesh.
struct Instancer<'a> {
    graph: &'a PlantGraph,
    foliage: &'a Foliage,
    templates: &'a TemplateSet,
    seed: u64,
    /// Nominal leaf length times the enlargement of the level of detail.
    length: f32,
    /// Tangent of the largest random rotation about each axis.
    turn: f32,
    /// Mount of each leaf in buffer order, or empty when every leaf is on its node.
    mounts: &'a [Mount],
    /// Wind data of each leaf in buffer order, with a zero flutter, or empty.
    wind: &'a [WindVertex],
    /// Colour factor of each leaf from its place in the crown, in buffer order, or empty.
    shades: &'a [[f32; 3]],
}

/// Normal of the leaf of `site`, turned about the direction of the leaf by the share `amount`
/// of the way to a blade that stands in a vertical plane. A blade that is `hanging` has its left
/// edge (`+y` of its template) above the other.
fn on_edge(site: &OrganSite, amount: f32, hanging: bool) -> Vec3 {
    let level = site.direction.cross(Vec3::Y);
    if amount <= 0.0 || level.length_squared() < 1e-4 {
        return site.normal;
    }
    let level = level.normalize();
    let turned = level.dot(site.normal) < 0.0;
    if hanging {
        let normal = if turned { -site.normal } else { site.normal };
        return normal.lerp(level, amount).normalize_or(level);
    }
    let near = if turned { -level } else { level };
    site.normal.lerp(near, amount).normalize_or(near)
}

impl Instancer<'_> {
    /// Point of the bark surface where the leaf of `site` is attached: on its node, or
    /// on `mount` when it was moved.
    fn anchor(&self, site: &OrganSite, mount: Option<&Mount>) -> Vec3 {
        let graph = self.graph;
        let (node, axis, radius) = mount.map_or_else(
            || {
                let node = graph.position(site.node);
                let axis = (node - graph.proximal(site.node)).normalize_or_zero();
                (node, axis, graph.radii()[site.node.index()])
            },
            |mount| (mount.center, mount.axis, mount.radius),
        );
        let outward = site.direction - axis * site.direction.dot(axis);
        let reach = outward.length();
        if reach > 1e-3 {
            node + outward * (radius / reach)
        } else {
            node
        }
    }

    /// Where and how the leaf in buffer position `slot`, of organ `organ`, is placed.
    fn place(&self, slot: usize, organ: u32) -> LeafInstance {
        let site = &self.graph.organs()[organ as usize];
        let foliage = self.foliage;
        let mut rng = Rng::at(self.seed, organ, Stream::FOLIAGE, 1);
        let size = self.length * site.scale * foliage.size_variation.mul_add(rng.signed(), 1.0);
        let normal = on_edge(site, foliage.on_edge, foliage.margin.droop > 0.0);
        let side = normal.cross(site.direction);
        let yaw = self.turn * rng.signed();
        let pitch = self.turn * rng.signed();
        let roll = self.turn * rng.signed();
        let forward = (site.direction + side * yaw + normal * pitch).normalize();
        let up = (normal + side * roll)
            .reject_from_normalized(forward)
            .normalize();
        let across = up.cross(forward);
        let shade = self.shades.get(slot).copied().unwrap_or([1.0; 3]);
        let brightness = foliage.brightness_variation.mul_add(-rng.f32(), 1.0);
        let hue = foliage.hue_variation * rng.signed();
        let color = [
            (brightness * shade[0] * (1.0 + hue)).min(1.0),
            brightness * shade[1],
            (brightness * shade[2] * (1.0 - hue)).min(1.0),
        ];
        let mount = self.mounts.get(slot);
        let anchor = self.anchor(site, mount);
        let variants = self.templates.variants.len();
        let variant = if variants > 1 {
            rng.below(variants as u32)
        } else {
            0
        };
        let chain = mount.map_or_else(|| self.graph.chain_of(site.node).0, |mount| mount.chain);
        LeafInstance {
            organ,
            chain,
            anchor: anchor.to_array(),
            axes: [forward.to_array(), across.to_array(), up.to_array()],
            size,
            color,
            variant,
        }
    }

    /// Writes the leaf in buffer position `slot`, of organ `organ`, into `out`, which
    /// holds exactly one leaf.
    fn write(&self, slot: usize, organ: u32, out: &mut LeafOut) {
        let placed = self.place(slot, organ);
        let [forward, across, up] = placed.axes.map(Vec3::from);
        let (anchor, size, color) = (Vec3::from(placed.anchor), placed.size, placed.color);
        let variant = placed.variant as usize;
        let template = &self.templates.variants[variant];
        for (slot, local) in out.positions.iter_mut().zip(&template.positions) {
            let offset = forward * local.x + across * local.y + up * local.z;
            *slot = (anchor + offset * size).to_array();
        }
        for (slot, local) in out.normals.iter_mut().zip(&template.normals) {
            *slot = (forward * local.x + across * local.y + up * local.z).to_array();
        }
        out.uvs.copy_from_slice(&template.uvs);
        for (slot, tint) in out.colors.iter_mut().zip(&template.tints) {
            *slot = [
                color[0] * tint[0],
                color[1] * tint[1],
                color[2] * tint[2],
                1.0,
            ];
        }
        for (slot, local) in out.indices.iter_mut().zip(&template.indices) {
            *slot = out.base + local;
        }
        if let Some(base) = self.wind.get(slot) {
            let flutter = &self.templates.flutter[variant];
            for (vertex, &amount) in out.wind.iter_mut().zip(flutter) {
                *vertex = *base;
                vertex[5] = amount;
            }
        }
    }

    /// Writes the leaves `organs`, the first of which is in buffer position `first`,
    /// into `out`, which holds exactly that many leaves.
    fn write_block(&self, first: usize, organs: &[u32], out: &mut LeafOut) {
        let (vertices, indices) = self.templates.instance_counts();
        let positions = out.positions.chunks_exact_mut(vertices);
        let normals = out.normals.chunks_exact_mut(vertices);
        let uvs = out.uvs.chunks_exact_mut(vertices);
        let colors = out.colors.chunks_exact_mut(vertices);
        let triangles = out.indices.chunks_exact_mut(indices);
        let windy = !out.wind.is_empty();
        let mut winds = out.wind.chunks_exact_mut(vertices.max(1));
        let slots = positions.zip(normals).zip(uvs).zip(colors).zip(triangles);
        for (leaf, ((((positions, normals), uvs), colors), indices)) in slots.enumerate() {
            let wind = if windy {
                winds.next().unwrap_or_default()
            } else {
                &mut []
            };
            let mut one = LeafOut {
                positions,
                normals,
                uvs,
                colors,
                wind,
                indices,
                base: out.base + (leaf * vertices) as u32,
            };
            self.write(first + leaf, organs[leaf], &mut one);
        }
    }
}

/// Number of vertices and of indices of the leaf part for `leaves` leaves.
pub(crate) fn leaf_counts(templates: &TemplateSet, leaves: usize) -> (usize, usize) {
    let (vertices, indices) = templates.instance_counts();
    (leaves * vertices, leaves * indices)
}

/// Where the leaves of one mesh come from.
#[derive(Debug, Clone, Copy)]
pub(crate) struct LeafSource<'a> {
    /// The plant.
    pub graph: &'a PlantGraph,
    /// Foliage layer of the species.
    pub foliage: &'a Foliage,
    /// Leaves to instance.
    pub set: &'a LeafSet,
    /// Geometry of one instance.
    pub templates: &'a TemplateSet,
    /// Wind data of each leaf in buffer order, with a zero flutter, or empty for none.
    pub wind: &'a [WindVertex],
}

/// The slices of the leaf buffers of one block of [`BLOCK`] leaves.
type BlockSlices<'a> = (
    usize,
    (
        (
            (
                ((&'a [u32], &'a mut [[f32; 3]]), &'a mut [[f32; 3]]),
                &'a mut [[f32; 2]],
            ),
            (&'a mut [[f32; 4]], &'a mut [u32]),
        ),
        &'a mut [WindVertex],
    ),
);

/// The placement of every leaf of `source`, in buffer order.
pub(crate) fn leaf_instances(source: &LeafSource, options: &MeshOptions) -> Vec<LeafInstance> {
    let instancer = Instancer {
        graph: source.graph,
        foliage: source.foliage,
        templates: source.templates,
        seed: options.seed,
        length: source.foliage.length * source.set.enlargement,
        turn: source
            .foliage
            .orientation_variation_deg
            .to_radians()
            .det_tan(),
        mounts: &source.set.mounts,
        wind: &[],
        shades: &source.set.shades,
    };
    let organs = source.set.organs.iter().enumerate();
    organs
        .map(|(slot, &organ)| instancer.place(slot, organ))
        .collect()
}

/// Sizes `buffers` for the leaves of `source` and fills them. Their allocations are
/// reused.
pub(crate) fn mesh_leaves(source: &LeafSource, options: &MeshOptions, buffers: &mut MeshBuffers) {
    let LeafSource {
        graph,
        foliage,
        set,
        templates,
        wind,
    } = *source;
    let (vertices, indices) = leaf_counts(templates, set.organs.len());
    buffers.positions.resize(vertices, [0.0; 3]);
    buffers.normals.resize(vertices, [0.0; 3]);
    buffers.uvs.resize(vertices, [0.0; 2]);
    buffers.colors.resize(vertices, [0.0; 4]);
    buffers.wind.clear();
    if !wind.is_empty() {
        buffers.wind.resize(vertices, [0.0; 6]);
    }
    buffers.indices.resize(indices, 0);
    if vertices == 0 {
        return;
    }
    let instancer = Instancer {
        graph,
        foliage,
        templates,
        seed: options.seed,
        length: foliage.length * set.enlargement,
        turn: foliage.orientation_variation_deg.to_radians().det_tan(),
        mounts: &set.mounts,
        wind,
        shades: &set.shades,
    };
    let (per_vertex, per_index) = leaf_counts(templates, BLOCK);
    let block = |slices: BlockSlices| {
        let (number, ((((organs, positions), normals), uvs), (colors, indices)), wind) =
            (slices.0, slices.1.0, slices.1.1);
        let mut out = LeafOut {
            positions,
            normals,
            uvs,
            colors,
            wind,
            indices,
            base: (number * per_vertex) as u32,
        };
        instancer.write_block(number * BLOCK, organs, &mut out);
    };
    let blocks = set.organs.len().div_ceil(BLOCK);
    let mut winds: Vec<&mut [WindVertex]> = if buffers.wind.is_empty() {
        (0..blocks).map(|_| Default::default()).collect()
    } else {
        buffers.wind.chunks_mut(per_vertex).collect()
    };
    if options.parallel {
        let organs = set.organs.par_chunks(BLOCK);
        let positions = buffers.positions.par_chunks_mut(per_vertex);
        let normals = buffers.normals.par_chunks_mut(per_vertex);
        let uvs = buffers.uvs.par_chunks_mut(per_vertex);
        let colors = buffers.colors.par_chunks_mut(per_vertex);
        let indices = buffers.indices.par_chunks_mut(per_index);
        let winds = winds.par_iter_mut().map(std::mem::take);
        let slots = organs.zip(positions).zip(normals).zip(uvs);
        let slots = slots.zip(colors.zip(indices)).zip(winds);
        slots.enumerate().for_each(block);
    } else {
        let organs = set.organs.chunks(BLOCK);
        let positions = buffers.positions.chunks_mut(per_vertex);
        let normals = buffers.normals.chunks_mut(per_vertex);
        let uvs = buffers.uvs.chunks_mut(per_vertex);
        let colors = buffers.colors.chunks_mut(per_vertex);
        let indices = buffers.indices.chunks_mut(per_index);
        let winds = winds.iter_mut().map(std::mem::take);
        let slots = organs.zip(positions).zip(normals).zip(uvs);
        let slots = slots.zip(colors.zip(indices)).zip(winds);
        slots.enumerate().for_each(block);
    }
}

#[cfg(test)]
mod tests {
    use super::{LeafSet, on_edge};
    use crate::MeshOptions;
    use crate::synthetic::{SkeletonParams, skeleton};
    use arbrume_core::graph::PlantGraph;
    use arbrume_core::species::{Foliage, Twig};

    fn select_leaves(graph: &PlantGraph, foliage: &Foliage, options: &MeshOptions) -> LeafSet {
        let mut arcs = Vec::new();
        crate::axes::node_arcs(graph, &mut arcs);
        let kept = vec![true; graph.chain_count()];
        let mounting = crate::axes::Mounting {
            graph,
            arcs: &arcs,
            kept: &kept,
            max_cycle: options.max_cycle,
        };
        let mut set = LeafSet::default();
        super::select_leaves(&mut set, &mounting, foliage, options);
        set
    }

    fn evergreen() -> Foliage {
        Foliage {
            retention_cycles: u16::MAX,
            ..Foliage::default()
        }
    }

    #[test]
    fn every_leaf_is_kept_once_at_full_detail() {
        let graph = skeleton(&SkeletonParams::small(3));
        let set = select_leaves(&graph, &Foliage::default(), &MeshOptions::default());
        let mut organs = set.organs.clone();
        organs.sort_unstable();
        let all: Vec<u32> = (0..graph.organs().len() as u32).collect();
        assert_eq!(organs, all);
        assert_ne!(set.organs, all, "leaves are not in site order");
        assert!((set.enlargement - 1.0).abs() < 1e-6);
    }

    #[test]
    fn a_leaf_on_edge_stands_in_a_vertical_plane() {
        let graph = skeleton(&SkeletonParams::small(3));
        for site in graph.organs() {
            assert_eq!(on_edge(site, 0.0, false), site.normal);
            let normal = on_edge(site, 1.0, false);
            assert!((normal.length() - 1.0).abs() < 1e-4);
            if site.direction.y.abs() < 0.98 {
                assert!(normal.y.abs() < 1e-4 && normal.dot(site.direction).abs() < 1e-4);
                let across = on_edge(site, 1.0, true).cross(site.direction);
                assert!(across.y > 0.0, "the upper edge is above");
            }
        }
    }

    #[test]
    fn a_fraction_keeps_a_prefix_and_preserves_area() {
        let graph = skeleton(&SkeletonParams::small(3));
        let foliage = Foliage::default();
        let full = select_leaves(&graph, &foliage, &MeshOptions::default());
        for fraction in [0.9, 0.5, 0.11] {
            let options = MeshOptions {
                leaf_fraction: fraction,
                ..MeshOptions::default()
            };
            let set = select_leaves(&graph, &foliage, &options);
            let kept = set.organs.len();
            assert_eq!(kept, (fraction * full.organs.len() as f32).ceil() as usize);
            assert_eq!(set.organs[..], full.organs[..kept]);
            let area = kept as f32 * set.enlargement * set.enlargement;
            assert!((area / full.organs.len() as f32 - 1.0).abs() < 1e-4);
        }
    }

    #[test]
    fn blades_as_long_as_the_plant_are_widened_rather_than_lengthened() {
        let graph = skeleton(&SkeletonParams::small(3));
        let size = graph.bounds().unwrap().size().max_element();
        let foliage = Foliage {
            length: size,
            width_ratio: 0.02,
            ..evergreen()
        };
        let options = |leaf_fraction| MeshOptions {
            leaf_fraction,
            ..MeshOptions::default()
        };
        let all = graph.organs().len() as f32;
        let area = |set: &LeafSet| {
            set.organs.len() as f32 * set.enlargement * set.enlargement * set.widening
        };
        let quarter = select_leaves(&graph, &foliage, &options(0.25));
        assert_eq!(quarter.organs.len(), (0.25 * all).ceil() as usize);
        assert!(quarter.enlargement <= 1.151 && quarter.widening > 2.0);
        assert!((area(&quarter) / all - 1.0).abs() < 1e-3);
        let few = select_leaves(&graph, &foliage, &options(1e-4));
        assert!(few.organs.len() > (1e-4 * all).ceil() as usize);
        assert!(few.enlargement <= 1.151);
        assert!((area(&few) / all - 1.0).abs() < 1e-3);
    }

    #[test]
    fn a_coarser_level_never_has_more_twigs() {
        let graph = skeleton(&SkeletonParams::small(3));
        let size = graph.bounds().unwrap().size().max_element();
        let foliage = Foliage {
            length: 0.05 * size,
            twig: Twig {
                leaves: 12,
                length: 0.1 * size,
                ..Twig::default()
            },
            ..evergreen()
        };
        let twigs = |quality: f32| {
            let options = MeshOptions {
                leaf_fraction: quality,
                twig_leaf_fraction: quality.sqrt(),
                ..MeshOptions::default()
            };
            select_leaves(&graph, &foliage, &options).organs.len()
        };
        let counts = [1.0, 0.5, 0.2, 0.05, 0.01].map(twigs);
        assert!(counts.is_sorted_by(|a, b| a >= b), "{counts:?}");
        assert!(counts[4] > (0.01 * counts[0] as f32).ceil() as usize);
    }

    #[test]
    fn a_young_plant_bounds_its_leaves_by_its_own_size() {
        let graph = skeleton(&SkeletonParams::small(3));
        let young = graph.bounds_at_cycle(2).unwrap().size().max_element();
        assert!(young < 0.7 * graph.bounds().unwrap().size().max_element());
        let foliage = Foliage {
            length: 0.1 * young,
            ..evergreen()
        };
        let options = MeshOptions {
            leaf_fraction: 1e-4,
            max_cycle: Some(2),
            ..MeshOptions::default()
        };
        let set = select_leaves(&graph, &foliage, &options);
        assert!(set.enlargement * foliage.length <= 0.351 * young);
    }

    #[test]
    fn order_does_not_depend_on_which_other_leaves_exist() {
        let graph = skeleton(&SkeletonParams::small(3));
        let foliage = evergreen();
        let full = select_leaves(&graph, &foliage, &MeshOptions::default());
        let young = MeshOptions {
            max_cycle: Some(6),
            ..MeshOptions::default()
        };
        let young = select_leaves(&graph, &foliage, &young);
        assert!(!young.organs.is_empty() && young.organs.len() < full.organs.len());
        let born = |organ: &&u32| graph.organs()[**organ as usize].birth <= 6;
        let expected: Vec<u32> = full.organs.iter().filter(born).copied().collect();
        assert_eq!(young.organs, expected);
        let reseeded = MeshOptions {
            seed: 1,
            ..MeshOptions::default()
        };
        assert_ne!(
            select_leaves(&graph, &foliage, &reseeded).organs,
            full.organs
        );
    }

    #[test]
    fn retention_drops_old_leaves_only_with_an_age_cut() {
        let graph = skeleton(&SkeletonParams::small(3));
        let foliage = Foliage::default();
        let last = *graph.births().iter().max().unwrap();
        let cut = MeshOptions {
            max_cycle: Some(last),
            ..MeshOptions::default()
        };
        let recent = select_leaves(&graph, &foliage, &cut);
        let sites = graph.organs();
        assert_ne!(recent.organs, []);
        assert!(
            recent
                .organs
                .iter()
                .all(|&organ| sites[organ as usize].birth == last)
        );
        let disabled = Foliage {
            enabled: false,
            ..foliage
        };
        assert_eq!(select_leaves(&graph, &disabled, &cut).organs, []);
    }
}
