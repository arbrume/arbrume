//! The sites of the inflorescences of a species with a `[flowers]` layer.
//!
//! Every axis of a branching order of at least `flowers.min_order` that ends in the open,
//! relayed by no axis of its own order, bears one inflorescence at its last node with the
//! probability `flowers.share`, drawn from the seed and the chain of the axis. The site points
//! along the last internode; its normal is the upper side of a leaning tip, so that an
//! inflorescence that bends away from it nods to the side the plant leans to, and a random
//! direction for a tip that stands upright. Sites come after every leaf site, so the leaves
//! of a plant do not depend on its flowers.
//!
//! With `place = "leaves"`, the leaf and twig sites of the grown plant take the part of the
//! axes: a share of them bear an inflorescence, at the same node and turned the same way.

use crate::math::{UP, perpendicular};
use arbrume_core::graph::{OrganKind, OrganSite, PlantGraph};
use arbrume_core::math::DetMath;
use arbrume_core::rng::{Rng, Stream};
use arbrume_core::species::{FlowerPlace, Flowers};
use glam::Vec3;

/// Sine of the lean under which a tip stands upright.
const UPRIGHT: f32 = 0.05;

/// Adds the flower sites of `flowers` to `graph`, a finished plant grown from `seed` whose
/// first `shown` organ sites are its foliage.
pub(crate) fn add(graph: &mut PlantGraph, flowers: &Flowers, seed: u64, shown: usize) {
    let sites = match flowers.place {
        FlowerPlace::Tips => tips(graph, flowers, seed),
        FlowerPlace::Leaves => leaves(graph, flowers, seed, shown),
    };
    for site in sites {
        graph.add_organ(site);
    }
}

/// One site for a share of the first `shown` organ sites of `graph`.
fn leaves(graph: &PlantGraph, flowers: &Flowers, seed: u64, shown: usize) -> Vec<OrganSite> {
    let foliage = graph.organs()[..shown].iter().enumerate();
    foliage
        .filter(|(index, site)| {
            graph.orders()[site.node.index()] >= flowers.min_order
                && Rng::new(seed, *index as u32, Stream::FLOWER).chance(flowers.share)
        })
        .map(|(_, site)| OrganSite {
            kind: OrganKind::Flower,
            ..*site
        })
        .collect()
}

/// One site at the tip of a share of the axes of `graph` that end in the open.
fn tips(graph: &PlantGraph, flowers: &Flowers, seed: u64) -> Vec<OrganSite> {
    let mut relayed = vec![false; graph.node_count()];
    for chain in graph.chains() {
        if chain.attach.is_some() && graph.orders()[chain.attach.index()] == chain.order {
            relayed[chain.attach.index()] = true;
        }
    }
    let mut sites = Vec::new();
    for (index, chain) in graph.chains().iter().enumerate() {
        let tip = chain.last;
        let flags = graph.flags()[tip.index()];
        if chain.order < flowers.min_order || relayed[tip.index()] || flags.is_shed() {
            continue;
        }
        let mut rng = Rng::new(seed, index as u32, Stream::FLOWER);
        if flags.is_root() || !rng.chance(flowers.share) {
            continue;
        }
        let along = graph.position(tip) - graph.proximal(tip);
        let direction = along.normalize_or(UP);
        let (sin, cos) = rng.angle().det_sin_cos();
        let normal = if direction.cross(UP).length() < UPRIGHT {
            perpendicular(direction, Vec3::new(cos, 0.0, sin))
        } else {
            perpendicular(direction, UP)
        };
        sites.push(OrganSite {
            node: tip,
            kind: OrganKind::Flower,
            direction,
            normal,
            scale: 1.0,
            birth: graph.births()[tip.index()],
        });
    }
    sites
}
