//! Where falling snow comes to rest on a plant.
//!
//! Snow falls straight down on square columns of the plan of the plant. The wood and the
//! leaf sites of a column are met from the top down. A piece whose outline seen from
//! above covers `a` of a column of section `A` takes the fraction `1 - exp(-a / A)` of
//! the snow that reaches it, the Beer-Lambert law for pieces placed at random in the
//! column, and the rest falls further. A branch below others is therefore sheltered, and
//! a column never holds more snow than fell on it.

use arbrume_core::graph::{NodeId, OrganKind, OrganSite, PlantGraph};
use arbrume_core::math::DetMath;
use arbrume_core::species::Foliage;
use glam::Vec3;
use std::f32::consts::PI;

/// Part of the bounding rectangle of a blade that the blade covers, a round figure.
const BLADE_FILL: f32 = 0.65;

/// Side of a column over the side of a square as large as the largest piece.
const COLUMN_SIDE: f32 = 2.0;

/// Outline seen from above of the leaves of one organ site of size 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Cover {
    /// Flat blades of this total area, facing as their site does, on a twig of this length.
    Blades { area: f32, length: f32 },
    /// A shoot clad in needles, which snow bridges: a rod of this half-width and length
    /// around a stem of radius `stem`.
    Shoot {
        half_width: f32,
        length: f32,
        stem: f32,
    },
}

impl Cover {
    /// The cover of the sites of `foliage`.
    pub(super) fn new(foliage: &Foliage) -> Self {
        let twig = &foliage.twig;
        let blade = foliage.length;
        let leaf_angle = twig.inclination_deg.to_radians();
        if !twig.enabled() {
            let area = blade_area(foliage);
            return Self::Blades {
                area: if foliage.bare { 0.0 } else { area },
                length: blade,
            };
        }
        if foliage.bare {
            return Self::Shoot {
                half_width: twig.stem_radius,
                length: twig.length,
                stem: twig.stem_radius,
            };
        }
        if twig.radial || twig.fins > 0 {
            let needles = blade * leaf_angle.det_sin();
            return Self::Shoot {
                half_width: twig.fin_width.max(needles),
                length: twig.length,
                stem: twig.stem_radius,
            };
        }
        Self::Blades {
            area: blade_area(foliage) * twig.leaves as f32,
            length: twig.length,
        }
    }

    /// Area seen from above of the leaves of `site`, in m².
    fn seen_from_above(self, site: &OrganSite) -> f32 {
        let size = site.scale * site.scale;
        match self {
            Self::Blades { area, .. } => size * area * site.normal.y.abs(),
            Self::Shoot {
                half_width, length, ..
            } => {
                let rise = site.direction.y.abs().min(1.0);
                let level = (1.0 - rise * rise).sqrt();
                let side = 2.0 * half_width * length * level;
                size * PI.mul_add(half_width * half_width * rise, side)
            }
        }
    }

    /// Half the reach of the leaves of a site of size 1 along its direction.
    const fn half_reach(self) -> f32 {
        match self {
            Self::Blades { length, .. } | Self::Shoot { length, .. } => 0.5 * length,
        }
    }

    /// Radius of the stem of a shoot of size 1, 0 for blades.
    pub(super) const fn stem_radius(self) -> f32 {
        match self {
            Self::Blades { .. } => 0.0,
            Self::Shoot { stem, .. } => stem,
        }
    }

    /// Height at which the leaves of a site of size 1 rest on the ground.
    pub(super) const fn clearance(self) -> f32 {
        match self {
            Self::Blades { .. } => 0.0,
            Self::Shoot { half_width, .. } => half_width,
        }
    }
}

/// Area of one simple leaf, or of all the leaflets of a compound one, in m². The size of
/// a leaflet is that of the mesher.
fn blade_area(foliage: &Foliage) -> f32 {
    let pairs = foliage.leaflet_pairs as f32;
    let leaflet = foliage.length / 0.5_f32.mul_add(pairs, 1.0);
    leaflet * leaflet * foliage.width_ratio * BLADE_FILL * 2.0_f32.mul_add(pairs, 1.0)
}

/// Snow resting on something: its mass in kg, and the sum of mass times position.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(super) struct Held {
    pub(super) mass: f32,
    pub(super) moment: Vec3,
}

impl Held {
    pub(super) fn add(&mut self, other: &Self) {
        self.mass += other.mass;
        self.moment += other.moment;
    }
}

/// A piece of the plant that can hold snow.
#[derive(Debug, Clone, Copy)]
struct Piece {
    column: [i32; 2],
    center: Vec3,
    area: f32,
    node: NodeId,
}

/// Snow held by each node with its own leaves, for `load` kg of snow per m² of plan.
/// Only the nodes where `present` is true exist.
pub(super) fn catch(graph: &PlantGraph, cover: Cover, present: &[bool], load: f32) -> Vec<Held> {
    let mut held = vec![Held::default(); graph.node_count()];
    let mut pieces = pieces(graph, cover, present);
    let largest = pieces.iter().map(|piece| piece.area).fold(0.0, f32::max);
    if largest <= 0.0 {
        return held;
    }
    let side = COLUMN_SIDE * largest.sqrt();
    for piece in &mut pieces {
        let cell = |x: f32| (x / side).floor() as i32;
        piece.column = [cell(piece.center.x), cell(piece.center.z)];
    }
    // The sort is stable, so pieces at one height keep the order of the graph.
    pieces.sort_by(|a, b| {
        let highest_first = b.center.y.total_cmp(&a.center.y);
        a.column.cmp(&b.column).then(highest_first)
    });
    let mut column = None;
    let mut falling = 0.0;
    for piece in &pieces {
        if column != Some(piece.column) {
            column = Some(piece.column);
            falling = load * side * side;
        }
        let mass = -falling * (-piece.area / (side * side)).det_exp_m1();
        falling -= mass;
        held[piece.node.index()].add(&Held {
            mass,
            moment: piece.center * mass,
        });
    }
    held
}

/// The internodes and leaf sites of `graph` that are present, their column not set.
fn pieces(graph: &PlantGraph, cover: Cover, present: &[bool]) -> Vec<Piece> {
    let wood = graph.node_ids().map(|node| {
        let (base, tip) = (graph.proximal(node), graph.position(node));
        let across = tip - base;
        let level = Vec3::new(across.x, 0.0, across.z).length();
        Piece {
            column: [0; 2],
            center: 0.5 * (base + tip),
            area: 2.0 * graph.radii()[node.index()] * level,
            node,
        }
    });
    let leaves = graph.organs().iter().filter_map(|site| {
        let reach = cover.half_reach() * site.scale;
        (site.kind == OrganKind::Leaf && site.scale > 0.0).then(|| Piece {
            column: [0; 2],
            center: graph.position(site.node) + site.direction * reach,
            area: cover.seen_from_above(site),
            node: site.node,
        })
    });
    wood.chain(leaves)
        .filter(|piece| piece.area > 0.0 && present[piece.node.index()])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{Cover, catch};
    use arbrume_core::graph::{Metamer, PlantGraph};
    use arbrume_core::species::Foliage;
    use glam::Vec3;

    /// Level bars of 1 m by 4 cm, one above the other, the highest last.
    fn ladder(count: u8) -> PlantGraph {
        let mut graph = PlantGraph::new();
        for step in 0..count {
            let base = Vec3::new(-0.5, f32::from(step) + 1.0, 0.0);
            graph.add_root_chain(base, Metamer::new(base + Vec3::X, 0.02, 0));
        }
        graph
    }

    #[test]
    fn upper_branches_shelter_the_lower_ones_and_no_snow_is_made() {
        let graph = ladder(12);
        let cover = Cover::new(&Foliage::default());
        let held = catch(&graph, cover, &[true; 12], 10.0);
        assert!(held.windows(2).all(|pair| pair[0].mass < pair[1].mass));
        let total: f32 = held.iter().map(|held| held.mass).sum();
        // The column is 0.4 m wide: 10 kg/m² times its section, at most.
        assert!(total > 0.9 && total <= 1.6, "{total}");
        let top = held[11];
        assert!((top.moment / top.mass - Vec3::Y * 12.0).length() < 1e-4);
    }

    #[test]
    fn absent_nodes_hold_nothing() {
        let mut present = [true; 3];
        present[2] = false;
        let cover = Cover::new(&Foliage::default());
        let held = catch(&ladder(3), cover, &present, 10.0);
        assert!(held[2].mass <= 0.0 && held[1].mass > held[0].mass);
    }
}
