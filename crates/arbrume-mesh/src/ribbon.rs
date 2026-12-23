//! A leaf drawn as a ribbon ([`LeafGeometry::Ribbon`](arbrume_core::species::LeafGeometry)):
//! two edges that meet at the tip, for the blades of grass that a plant has by the dozen.
//!
//! The ribbon follows its midrib in spans of equal length. A blade of grass stands straight
//! at its base and falls over near its tip, so the bend is not spread evenly as on a leaf:
//! the angle turned from the base grows as the power [`FALL`] of the position. The edges are
//! at the half-width of the outline of the blade, never less than [`FOOT`] of the largest in
//! the lower third, where a blade is a sheath. The normals of the two edges lean outwards by
//! [`ROUND`], which shades the flat strip as a channelled blade and lets neighbouring blades
//! differ in the light.
//!
//! The number of spans keeps the bent midrib within the tolerance. Whatever it is, the
//! ribbon is widened so that its area is that of the smooth outline. A ribbon of `n` spans
//! has `2 n + 1` vertices and `2 n - 1` triangles; one span is a single triangle.
//!
//! Texture coordinates stay inside the outline drawn on the leaf cell, so that the alpha
//! mask of a leaf texture never cuts the ribbon.

use crate::leaf::LeafTemplate;
use crate::ripple::Ripple;
use arbrume_core::math::DetMath;
use arbrume_core::species::Foliage;
use glam::Vec3;

/// Exponent of the bend along the blade. Chosen by eye.
const FALL: f32 = 1.7;

/// Smallest width of the lower third, as a share of the largest. Chosen by eye.
const FOOT: f32 = 0.7;

/// Tangent of the angle by which the normals of the edges lean outwards. Chosen by eye.
const ROUND: f32 = 0.6;

/// Largest widening that makes up for the area lost by a coarse outline.
const MOST_FILL: f32 = 1.7;

/// Steps per span of the integration of the midrib.
const STEPS: u32 = 6;

/// Half-width of the ribbon at `t`, as a share of the largest.
fn half_width(foliage: &Foliage, t: f32) -> f32 {
    let outline = foliage.blade_width(t);
    if t < 0.33 { outline.max(FOOT) } else { outline }
}

/// Widening that gives a ribbon of `spans` spans the area of the smooth one.
fn fill(foliage: &Foliage, spans: u32) -> f32 {
    let area = |n: u32| {
        let edge = |i: u32| {
            if i == n {
                0.0
            } else {
                half_width(foliage, i as f32 / n as f32)
            }
        };
        (0..n)
            .map(|i| f32::midpoint(edge(i), edge(i + 1)))
            .sum::<f32>()
            / n as f32
    };
    (area(24) / area(spans)).clamp(1.0, MOST_FILL)
}

/// The ribbon of `foliage`, `widening` times as wide, bending `bend` times as much as the
/// species asks.
pub(crate) fn template(
    foliage: &Foliage,
    tolerance: f32,
    widening: f32,
    bend: f32,
) -> LeafTemplate {
    let most = foliage.segments.saturating_sub(1).max(1);
    let width = foliage.length * foliage.width_ratio;
    let turn = foliage.curvature_deg.to_radians();
    let ripple = Ripple::new(foliage);
    let bent = (foliage.length * turn.abs() / (8.0 * tolerance))
        .sqrt()
        .ceil() as u32;
    let spans = bent
        .max(ripple.segments(foliage.length, width, turn, tolerance))
        .clamp(1, most);
    let half = 0.5 * foliage.width_ratio * widening * fill(foliage, spans);
    let mut out = LeafTemplate::default();
    let mut point = Vec3::ZERO;
    for station in 0..=spans {
        let t = station as f32 / spans as f32;
        let angle = |t: f32| (bend * turn * t.det_powf(FALL)).det_sin_cos();
        let (sin, cos) = angle(t);
        let up = Vec3::new(sin, 0.0, cos);
        if station == spans {
            push(&mut out, (point, up), [0.5, 0.93]);
        } else {
            let share = half_width(foliage, t);
            for side in [1.0_f32, -1.0] {
                let edge = point + Vec3::Y * (side * share * half);
                let normal = (up + Vec3::Y * (side * ROUND)).normalize();
                let placed = ripple.apply(t, (point, up), (edge, normal), side);
                let inside = 0.6 * foliage.blade_width(t.max(0.04));
                push(&mut out, placed, [0.5 + 0.5 * side * inside, t.max(0.04)]);
            }
        }
        for step in 0..STEPS {
            let (sin, cos) = angle(t + (step as f32 + 0.5) / (STEPS * spans) as f32);
            point += Vec3::new(cos, 0.0, -sin) / (STEPS * spans) as f32;
        }
    }
    for span in 0..spans {
        let (left, right) = (2 * span, 2 * span + 1);
        if span + 1 == spans {
            out.indices.extend([left, right, left + 2]);
        } else {
            out.indices
                .extend([right, right + 2, left + 2, right, left + 2, left]);
        }
    }
    out.tint_along(foliage);
    out
}

/// Adds a vertex; its tint is set at the end.
fn push(out: &mut LeafTemplate, (position, normal): (Vec3, Vec3), uv: [f32; 2]) {
    out.positions.push(position);
    out.normals.push(normal);
    out.uvs.push(uv);
}

#[cfg(test)]
mod tests {
    use super::template;
    use crate::leaf::LeafTemplate;
    use arbrume_core::species::{Foliage, LeafGeometry, Species};
    use glam::Vec3;

    fn blade(extra: &str) -> Foliage {
        let text = format!(
            "[foliage]\ngeometry = \"ribbon\"\nshape = \"lanceolate\"\nsegments = 6\nlength = 0.2\n\
             width_ratio = 0.02\ncurvature_deg = 60.0\n{extra}"
        );
        Species::from_toml_str(&text).unwrap().foliage
    }

    fn area(leaf: &LeafTemplate) -> f32 {
        let corner = |i: u32| leaf.positions[i as usize];
        let faces = leaf.indices.as_chunks::<3>().0.iter();
        faces
            .map(|t| {
                0.5 * (corner(t[1]) - corner(t[0]))
                    .cross(corner(t[2]) - corner(t[0]))
                    .length()
            })
            .sum()
    }

    #[test]
    fn a_ribbon_loses_triangles_but_neither_its_area_nor_its_reach() {
        let foliage = blade("");
        assert_eq!(foliage.geometry, LeafGeometry::Ribbon);
        let fine = template(&foliage, 1e-5, 1.0, 1.0);
        assert_eq!(fine.indices.len(), 3 * 9, "five spans");
        let tip = |leaf: &LeafTemplate| *leaf.positions.last().unwrap();
        for (tolerance, triangles) in [(0.005, 5), (0.01, 3), (0.1, 1)] {
            let coarse = template(&foliage, tolerance, 1.0, 1.0);
            assert_eq!(coarse.indices.len(), 3 * triangles, "at {tolerance}");
            assert!(
                (area(&coarse) / area(&fine) - 1.0).abs() < 0.2,
                "at {tolerance}"
            );
            assert!(tip(&coarse).distance(tip(&fine)) < 0.03, "at {tolerance}");
        }
    }

    #[test]
    fn faces_look_the_way_of_their_normals() {
        for extra in ["", "twist_deg = 70.0"] {
            let leaf = template(&blade(extra), 1e-4, 1.0, 1.0);
            for t in leaf.indices.as_chunks::<3>().0 {
                let [a, b, c] = t.map(|i| leaf.positions[i as usize]);
                let normal: Vec3 = t.iter().map(|&i| leaf.normals[i as usize]).sum();
                assert!((b - a).cross(c - a).dot(normal) > 0.0, "{extra}");
            }
        }
    }

    #[test]
    fn the_base_is_shaded_and_the_tip_tinted() {
        let leaf = template(
            &blade("base_shade = 0.6\ntip_tint = [1.0, 0.8, 0.5]"),
            1e-4,
            1.0,
            1.0,
        );
        let (first, last) = (leaf.tints[0], leaf.tints[leaf.tints.len() - 1]);
        assert!(first[1] < 0.5);
        assert!(last[2] < 0.7 && last[0] > 0.99);
    }
}
