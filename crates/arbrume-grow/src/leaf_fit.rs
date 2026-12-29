//! Leaves fitted to the surroundings.
//!
//! The envelope and the blocking occluders act on metamers while the plant grows; its
//! leaves are placed afterwards, at meshing, and could reach out of the envelope or into
//! a wall. [`fit_leaves`] runs on the finished graph of a plant grown in surroundings and
//! shortens each leaf (or twig) site whose reach would leave the free space: the site
//! keeps the largest fraction of its size whose segment from the node to the tip stays
//! inside the envelope, unless it is soft, and out of the blocking occluders. A node
//! outside the envelope (a trunk below a floating crown envelope, a tip bent out of it)
//! is held to the occluders only. A site that keeps less than [`MIN_FIT`] of its size
//! gets size 0: it stays in the graph, so organ indices do not change, and the mesher
//! leaves it out. Past an envelope cut with shears, a site may stand out by [`STUB`] of
//! its reach.
//!
//! The reach of a leaf is its nominal reach along the site direction at full detail:
//! blade and petiole, plus the stem of a twig, at the largest random sizes of the
//! species. A curved leaf is shortened a little more than it needs. Known limits: the
//! mesher turns each leaf by up to `orientation_variation_deg` and moves it out to the
//! bark, and enlarges leaves at a `leaf_fraction` below 1, so a leaf near a wall can
//! still touch it, more so at lower levels of detail. Self-organizing plants and
//! climbers (whatever their mode) are fitted; parametric plants ignore the surroundings,
//! and aquatic plants are shaped by their water instead.

use crate::surroundings::Surroundings;
use arbrume_core::graph::{OrganKind, PlantGraph};
use arbrume_core::species::{FlowerPlace, GrowthMode, Species};
use glam::Vec3;
use rayon::prelude::*;

/// Smallest fraction of its size a fitted leaf keeps; below it the leaf is left out.
pub const MIN_FIT: f32 = 0.25;
/// Fewest and most points tested along the reach of a leaf before the boundary is
/// refined.
const SAMPLES: (f32, f32) = (8.0, 64.0);
/// Spacing in meters of the points tested, within the bounds of [`SAMPLES`]: the
/// thinnest wall a leaf cannot cross.
const STEP: f32 = 0.02;
/// Share of the reach of a leaf that may stand out of an envelope cut with shears.
const STUB: f32 = 0.5;
/// Halvings of the interval that holds the boundary.
const REFINE: u32 = 8;

/// Whether the leaves of `species` grown in `surroundings` are fitted to them.
#[must_use]
pub fn fits_leaves(species: &Species, surroundings: &Surroundings) -> bool {
    let adaptive = species.growth.mode == GrowthMode::SelfOrganizing || species.climbing.is_some();
    let held = surroundings.envelope.is_some() && !surroundings.soft_envelope;
    let closed = held || surroundings.occluders.iter().any(|o| o.blocks);
    adaptive && species.aquatic.is_none() && closed
}

/// Length from its node to the farthest point of a leaf instance of size factor 1.
#[must_use]
pub fn leaf_reach(species: &Species) -> f32 {
    let foliage = &species.foliage;
    let largest = 1.0 + foliage.size_variation.max(0.0);
    let leaf = foliage.length * (1.0 + foliage.petiole_length);
    if foliage.twig.enabled() {
        (foliage.twig.length + leaf * largest) * largest
    } else {
        leaf * largest
    }
}

/// Largest fraction in `[0, 1]` of the segment `from..from + reach` that stays free; a
/// segment starting outside the envelope is held to the occluders only.
fn free_fraction(surroundings: &Surroundings, from: Vec3, reach: Vec3) -> f32 {
    if surroundings.obstructed(from) {
        return 0.0;
    }
    let enclosed = surroundings.soft_envelope || surroundings.blocked(from);
    let stub = surroundings.cut.map_or(0.0, |_| STUB * reach.length());
    let free = |t: f32| {
        let point = from + reach * t;
        if enclosed {
            !surroundings.obstructed(point)
        } else {
            !surroundings.obstructed(point) && surroundings.within(point, stub)
        }
    };
    let samples = (reach.length() / STEP).ceil().clamp(SAMPLES.0, SAMPLES.1) as u32;
    let mut low = 0.0;
    for step in 1..=samples {
        let t = step as f32 / samples as f32;
        if !free(t) {
            let mut high = t;
            for _ in 0..REFINE {
                let middle = f32::midpoint(low, high);
                if free(middle) {
                    low = middle;
                } else {
                    high = middle;
                }
            }
            return low;
        }
        low = t;
    }
    1.0
}

/// Shortens or leaves out the leaf and twig sites of `graph`, a plant of `species`
/// standing at `origin` in the frame of `surroundings`, that would not fit. See the
/// [module documentation](self). Does nothing when [`fits_leaves`] is false.
pub fn fit_leaves(
    graph: &mut PlantGraph,
    species: &Species,
    surroundings: &Surroundings,
    origin: Vec3,
) {
    if !fits_leaves(species, surroundings) {
        return;
    }
    let reach = leaf_reach(species);
    let axillary = (species.flowers.as_ref()).is_some_and(|f| f.place == FlowerPlace::Leaves);
    let positions = graph.positions().to_vec();
    graph.organs_mut().par_iter_mut().for_each(|site| {
        let fitted = match site.kind {
            OrganKind::Leaf | OrganKind::Twig => true,
            OrganKind::Flower => axillary,
            OrganKind::Fruit => false,
        };
        if !fitted {
            return;
        }
        let from = positions[site.node.index()] + origin;
        let fit = free_fraction(surroundings, from, site.direction * (reach * site.scale));
        if fit < 1.0 {
            site.scale = if fit < MIN_FIT { 0.0 } else { site.scale * fit };
        }
    });
}

#[cfg(test)]
mod tests {
    use super::free_fraction;
    use crate::surroundings::{Cut, Occluder, Shape, Surroundings};
    use glam::Vec3;

    #[test]
    fn beside_a_wall_a_soft_envelope_does_not_shorten_leaves() {
        let beside = |soft_envelope: bool| Surroundings {
            envelope: Some(Shape::Sphere {
                center: Vec3::ZERO,
                radius: 1.0,
            }),
            soft_envelope,
            cut: None,
            occluders: vec![Occluder::obstacle(Shape::Box {
                min: Vec3::new(-2.0, -1.0, -1.0),
                max: Vec3::new(-0.5, 1.0, 1.0),
            })],
            ..Surroundings::none()
        };
        let fit = |soft, reach| free_fraction(&beside(soft), Vec3::ZERO, reach);
        assert!((fit(false, Vec3::X * 2.0) - 0.5).abs() < 0.01);
        assert_eq!(fit(true, Vec3::X * 2.0).to_bits(), 1.0_f32.to_bits());
        assert!((fit(true, Vec3::X * -1.0) - 0.5).abs() < 0.01);
    }

    #[test]
    fn a_leaf_stands_out_of_a_cut_by_half_its_reach() {
        let clipped = Surroundings {
            envelope: Some(Shape::Sphere {
                center: Vec3::ZERO,
                radius: 1.0,
            }),
            cut: Some(Cut {
                relief: 0.0,
                regrowth: 0.0,
                ..Cut::default()
            }),
            ..Surroundings::none()
        };
        let fit = |from, reach| free_fraction(&clipped, from, reach);
        assert!((fit(Vec3::X * 0.99, Vec3::X * 0.4) - 0.525).abs() < 0.01);
        assert!((fit(Vec3::X * 0.7, Vec3::X * 0.4) - 1.0).abs() < 1e-6);
        assert!((fit(Vec3::X * 0.99, Vec3::Y * 0.4) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn the_free_fraction_stops_at_the_envelope_and_at_a_wall() {
        let envelope = Surroundings {
            envelope: Some(Shape::Sphere {
                center: Vec3::ZERO,
                radius: 1.0,
            }),
            ..Surroundings::none()
        };
        let fit = free_fraction(&envelope, Vec3::ZERO, Vec3::X * 2.0);
        assert!((fit - 0.5).abs() < 0.01, "{fit}");
        assert_eq!(
            free_fraction(&envelope, Vec3::ZERO, Vec3::X * 0.5).to_bits(),
            1.0_f32.to_bits()
        );
        let below = free_fraction(&envelope, Vec3::Y * -3.0, Vec3::X);
        assert_eq!(below.to_bits(), 1.0_f32.to_bits());
        let wall = Surroundings {
            occluders: vec![Occluder::obstacle(Shape::Box {
                min: Vec3::new(0.3, -1.0, -1.0),
                max: Vec3::new(0.35, 1.0, 1.0),
            })],
            ..Surroundings::none()
        };
        let fit = free_fraction(&wall, Vec3::ZERO, Vec3::X);
        assert!(fit < 0.3 && fit > 0.2, "{fit}");
        assert_eq!(
            free_fraction(&wall, Vec3::X * 0.32, Vec3::X).to_bits(),
            0.0_f32.to_bits()
        );
    }
}
