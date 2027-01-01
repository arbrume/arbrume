//! Clumps, inner shade and winter colour of the foliage (`foliage.clumping`,
//! `foliage.inner_shade`, `foliage.winter`).
//!
//! **Clumps.** Real crowns hold their leaves in clumps and layers with gaps between them.
//! A smooth random field over space, value noise on a cubic lattice of spacing
//! `clump_size` interpolated with a smoothstep, gives every point a value in `[0, 1]`.
//! A leaf is kept with the probability `1 - clumping + clumping * s`, where `s` rises
//! from 0 to 1 as the field goes from 0.3 to 0.7, so that the emptiest cells lose a
//! fraction `clumping` of their leaves and the fullest none. The field is keyed by the
//! seed and the lattice cell, the draw by the organ: whether a leaf is kept depends only
//! on its own position and index, which keeps the order of the level of detail stable.
//!
//! **Inner shade.** Leaves deep inside a crown get less light and look darker. The
//! depth of a leaf is measured from the centre of all the leaves: directions from the
//! centre are binned by azimuth and elevation, and a leaf's distance to the centre is
//! divided by the largest distance of a leaf in its bin. Its colour is multiplied by
//! `1 - inner_shade * (1 - that ratio)`.
//!
//! **Winter.** The same depth tells how far a leaf has gone from `foliage.color` to
//! `foliage.winter_color`: by `foliage.winter` on the surface, a third of that at the centre.

use arbrume_core::graph::PlantGraph;
use arbrume_core::math::DetMath;
use arbrume_core::rng::{Rng, Stream, mix64};
use arbrume_core::species::Foliage;
use glam::Vec3;

/// Bins of azimuth and of elevation for the depth of the inner shade.
const AZIMUTHS: usize = 16;
const ELEVATIONS: usize = 8;

/// Share of the winter colour that a leaf at the centre of the crown takes.
const SHELTERED: f32 = 1.0 / 3.0;

/// Counter of the draw that keeps a leaf, far past the draws of `Instancer::place`
/// (counters 2 to 8 of the same organ stream).
const KEEP_DRAW: u64 = 1 << 32;

/// Counter of the draws of a whole plant, in the stream of an organ no plant has.
const PLANT_DRAW: u64 = 1 << 33;

/// Value of the lattice point `cell` of the clump field of `seed`, in `[0, 1)`.
fn lattice(seed: u64, cell: [i32; 3]) -> f32 {
    let packed = cell
        .iter()
        .fold(0_u64, |acc, &c| mix64(acc ^ u64::from(c as u32)));
    Rng::at(seed, (packed >> 32) as u32, Stream::FOLIAGE, packed).f32()
}

fn smooth(t: f32) -> f32 {
    t * t * 2.0f32.mul_add(-t, 3.0)
}

/// Value of the clump field of `seed` at `point`, for cells `size` meters across.
pub(crate) fn field(seed: u64, point: Vec3, size: f32) -> f32 {
    let p = point / size;
    let base = p.floor();
    let f = p - base;
    let cell = [base.x as i32, base.y as i32, base.z as i32];
    let weights = [f.x, f.y, f.z].map(smooth);
    let mut value = 0.0;
    for corner in 0..8_u8 {
        let mut weight = 1.0;
        let mut at = cell;
        for (axis, w) in weights.iter().enumerate() {
            if corner >> axis & 1 == 1 {
                at[axis] = at[axis].wrapping_add(1);
                weight *= w;
            } else {
                weight *= 1.0 - w;
            }
        }
        value += weight * lattice(seed, at);
    }
    value
}

/// Whether the leaf of organ `organ` at `point` survives the clumping of `foliage`.
pub(crate) fn kept(foliage: &Foliage, seed: u64, organ: usize, point: Vec3) -> bool {
    if foliage.clumping <= 0.0 || foliage.bare {
        return true;
    }
    let s = smooth(((field(seed, point, foliage.clump_size) - 0.3) / 0.4).clamp(0.0, 1.0));
    let probability = foliage.clumping.mul_add(s - 1.0, 1.0);
    Rng::at(seed, organ as u32, Stream::FOLIAGE, KEEP_DRAW).chance(probability)
}

/// Bin of the direction `d` from the centre of the crown.
fn bin(d: Vec3) -> usize {
    let azimuth = d.z.det_atan2(d.x) / std::f32::consts::TAU + 0.5;
    let elevation = (d.y / d.length().max(f32::MIN_POSITIVE)).clamp(-1.0, 1.0) * 0.5 + 0.5;
    let a = ((azimuth * AZIMUTHS as f32) as usize).min(AZIMUTHS - 1);
    let e = ((elevation * ELEVATIONS as f32) as usize).min(ELEVATIONS - 1);
    e * AZIMUTHS + a
}

/// Depth of every leaf in `organs` in the crown, in that order: 0 on its surface, 1 at its
/// centre.
fn depths(graph: &PlantGraph, organs: &[u32]) -> Vec<f32> {
    let sites = graph.organs();
    let points: Vec<Vec3> = organs
        .iter()
        .map(|&organ| graph.position(sites[organ as usize].node))
        .collect();
    let centre = points.iter().copied().sum::<Vec3>() / points.len() as f32;
    let mut reach = [0.0_f32; AZIMUTHS * ELEVATIONS];
    for p in &points {
        let d = *p - centre;
        let slot = &mut reach[bin(d)];
        *slot = slot.max(d.length());
    }
    points
        .iter()
        .map(|p| {
            let d = *p - centre;
            1.0 - d.length() / reach[bin(d)].max(f32::MIN_POSITIVE)
        })
        .collect()
}

/// What sets the foliage of the plant of `seed` apart (`foliage.plant_variation`): its colour
/// factor per channel and the share of `foliage.winter` it takes.
fn individual(foliage: &Foliage, seed: u64) -> ([f32; 3], f32) {
    let amount = foliage.plant_variation;
    let mut rng = Rng::at(seed, u32::MAX, Stream::FOLIAGE, PLANT_DRAW);
    let (dark, hue, late) = (rng.f32(), rng.signed(), rng.f32());
    let light = 1.0 - 0.5 * amount * dark;
    // The hue never scales a channel above 1, so that the colours stay within the material.
    let hue = 0.2 * amount * hue;
    let most = 1.0 + hue.abs();
    let color = [1.0 + hue, 1.0, 1.0 - hue].map(|c| light * c / most);
    (color, 1.0 - amount * late)
}

/// Colour factor per channel, on [`Foliage::peak_color`], of every leaf in `organs`, in that
/// order, for the inner shade and the winter colour of `foliage` and for what is particular to
/// the plant of `seed`; empty when there is none.
pub(crate) fn shades(
    graph: &PlantGraph,
    foliage: &Foliage,
    seed: u64,
    organs: &[u32],
) -> Vec<[f32; 3]> {
    let plain =
        foliage.inner_shade <= 0.0 && foliage.winter <= 0.0 && foliage.plant_variation <= 0.0;
    if plain || foliage.bare || organs.is_empty() {
        return Vec::new();
    }
    let peak = foliage.peak_color();
    let (own, late) = individual(foliage, seed);
    let shade_of = |depth: f32| {
        let shade = foliage.inner_shade.mul_add(-depth, 1.0);
        if foliage.winter <= 0.0 && foliage.plant_variation <= 0.0 {
            return [shade; 3];
        }
        let exposure = (1.0 - depth).mul_add(1.0 - SHELTERED, SHELTERED);
        let color = foliage.winter_color_at(foliage.winter * late * exposure);
        std::array::from_fn(|c| shade * own[c] * color[c] / peak[c].max(1e-6))
    };
    depths(graph, organs).into_iter().map(shade_of).collect()
}

#[cfg(test)]
mod tests {
    use super::{field, kept, shades};
    use crate::synthetic::{SkeletonParams, skeleton};
    use arbrume_core::species::Foliage;
    use glam::Vec3;

    #[test]
    fn field_is_smooth_and_bounded() {
        let mut last = field(7, Vec3::ZERO, 1.0);
        for i in 1..400 {
            let v = field(7, Vec3::new(i as f32 * 0.01, 0.3, -0.2), 1.0);
            assert!((0.0..1.0).contains(&v));
            assert!((v - last).abs() < 0.05, "jump at {i}");
            last = v;
        }
    }

    #[test]
    fn clumping_thins_some_places_and_not_others() {
        let foliage = Foliage {
            clumping: 1.0,
            clump_size: 0.5,
            ..Foliage::default()
        };
        let share = |x: f32| {
            let n = (0..400)
                .filter(|&k| kept(&foliage, 3, k, Vec3::new(x, 1.0, 0.0)))
                .count();
            n as f32 / 400.0
        };
        let shares: Vec<f32> = (0..40).map(|i| share(i as f32 * 0.25)).collect();
        let lowest = shares.iter().copied().fold(1.0, f32::min);
        let highest = shares.iter().copied().fold(0.0, f32::max);
        assert!(lowest < 0.2 && highest > 0.9, "{shares:?}");
        assert!((0..50).all(|k| kept(&Foliage::default(), 3, k, Vec3::ZERO)));
    }

    /// Colour factors of the leaves of a small plant of `seed`.
    fn colors(foliage: &Foliage, seed: u64) -> Vec<[f32; 3]> {
        let graph = skeleton(&SkeletonParams::small(3));
        let organs: Vec<u32> = (0..graph.organs().len() as u32).collect();
        shades(&graph, foliage, seed, &organs)
    }

    #[test]
    fn exposed_leaves_take_the_winter_colour_and_sheltered_ones_a_third_of_it() {
        let foliage = Foliage {
            color: [0.1, 0.2, 0.05],
            winter: 1.0,
            winter_color: [0.4, 0.1, 0.05],
            ..Foliage::default()
        };
        let red: Vec<f32> = colors(&foliage, 1).iter().map(|c| c[0] * 0.4).collect();
        let highest = red.iter().copied().fold(0.0, f32::max);
        let lowest = red.iter().copied().fold(1.0, f32::min);
        assert!((highest - 0.4).abs() < 1e-5, "{highest}");
        assert!((0.199..0.4).contains(&lowest), "{lowest}");
        assert_eq!(colors(&Foliage::default(), 1), Vec::<[f32; 3]>::new());
    }

    #[test]
    fn plants_of_other_seeds_differ_and_never_exceed_the_material() {
        let foliage = Foliage {
            plant_variation: 1.0,
            ..Foliage::default()
        };
        let plants: Vec<[f32; 3]> = (0..50).map(|seed| colors(&foliage, seed)[0]).collect();
        assert!(plants.iter().flatten().all(|c| (0.0..=1.0).contains(c)));
        let greens = plants.iter().map(|c| c[1]);
        let (low, high) = greens.fold((1.0_f32, 0.0_f32), |(l, h), g| (l.min(g), h.max(g)));
        assert!(low < 0.5 && high > 0.85, "{low} to {high}");
    }
}
