//! Succulent leaves ([`BladeForm::thickness`](arbrume_core::species::BladeForm)): a closed
//! body with an upper and a lower face.
//!
//! The section across the blade is an ellipse as wide as the outline and as thick as the
//! species says, bent into a channel by the fold of the blade. Sections of [`SIDES`] points
//! follow the midrib and close in a point at the tip; the base is open, at the stem. The
//! sections are at least [`FOOT`] of the largest width near the base, where a succulent leaf
//! clasps its stem, and thin out more slowly than they narrow, so that the tip is a blunt
//! point. Texture coordinates stay inside the outline drawn on the leaf cell; both faces
//! share them.

use crate::leaf::{LeafTemplate, midrib};
use arbrume_core::math::DetMath;
use arbrume_core::species::Foliage;
use glam::Vec3;
use std::f32::consts::{PI, TAU};

/// Points around a section.
const SIDES: u32 = 8;

/// Smallest width of the lower third, as a share of the largest. Chosen by eye.
const FOOT: f32 = 0.45;

/// Half-width of the body at `t`, as a share of the largest.
fn half_width(foliage: &Foliage, t: f32) -> f32 {
    let outline = foliage.blade_width(t);
    if t < 0.33 { outline.max(FOOT) } else { outline }
}

/// The body of a leaf of `foliage`, `widening` times as wide.
pub(crate) fn template(foliage: &Foliage, tolerance: f32, widening: f32) -> LeafTemplate {
    let bend = foliage.curvature_deg.to_radians();
    let width = foliage.length * foliage.width_ratio;
    let curve = PI * (width / (16.0 * tolerance)).sqrt();
    let sag = (foliage.length * bend.abs() / (8.0 * tolerance)).sqrt();
    let most = foliage.segments.max(3);
    let spans = (curve.max(sag).ceil() as u32).clamp(3, most);
    let half = 0.5 * foliage.width_ratio;
    let mut out = LeafTemplate::default();
    for station in 0..spans {
        // Stations close up towards the tip, where the outline turns fastest.
        let x = station as f32 / spans as f32;
        let t = x * (1.35 - 0.35 * x);
        section(&mut out, foliage, t, [half, widening]);
    }
    let (point, _) = midrib(1.0, bend);
    let (sin, cos) = bend.det_sin_cos();
    out.positions.push(point);
    out.normals.push(Vec3::new(cos, 0.0, -sin));
    out.uvs.push([0.5, 0.93]);
    let tip = spans * SIDES;
    for span in 0..spans {
        for side in 0..SIDES {
            let (a, b) = (span * SIDES + side, span * SIDES + (side + 1) % SIDES);
            if span + 1 == spans {
                out.indices.extend([a, tip, b]);
            } else {
                out.indices
                    .extend([a, a + SIDES, b + SIDES, a, b + SIDES, b]);
            }
        }
    }
    out.tint_along(foliage);
    out
}

/// Adds the section at `t` of a blade of half-width `half`, `widening` times as wide.
fn section(out: &mut LeafTemplate, foliage: &Foliage, t: f32, [half, widening]: [f32; 2]) {
    let (point, up) = midrib(t, foliage.curvature_deg.to_radians());
    let share = half_width(foliage, t);
    let across = share * half * widening;
    let thick = (foliage.blade.thickness * half * share.sqrt()).max(1e-4);
    let channel = foliage.fold_deg.to_radians().det_tan().min(2.0);
    for side in 0..SIDES {
        let (sin, cos) = (TAU * side as f32 / SIDES as f32).det_sin_cos();
        let (y, z) = (across * sin, thick * cos + channel * across * sin * sin);
        out.positions.push(point + Vec3::Y * y + up * z);
        // Normal of the section: its tangent (dy, dz) turned by a right angle.
        let slope = -thick * sin + 2.0 * channel * across * sin * cos;
        let normal = Vec3::Y * -slope + up * (across * cos);
        out.normals.push(normal.normalize_or(up));
        let inside = 0.85 * foliage.blade_width(t.max(0.05));
        out.uvs.push([0.5 + 0.5 * sin * inside, t.max(0.05)]);
    }
}

#[cfg(test)]
mod tests {
    use super::{SIDES, template};
    use arbrume_core::species::{BladeForm, Foliage};

    fn succulent(fold_deg: f32) -> Foliage {
        Foliage {
            length: 0.3,
            width_ratio: 0.15,
            fold_deg,
            segments: 8,
            petiole_length: 0.0,
            blade: BladeForm {
                thickness: 0.3,
                ..BladeForm::default()
            },
            ..Foliage::default()
        }
    }

    #[test]
    fn a_fleshy_leaf_is_closed_but_at_its_base() {
        let leaf = template(&succulent(0.0), 0.0005, 1.0);
        let mut edges = std::collections::HashMap::new();
        for t in leaf.indices.as_chunks::<3>().0 {
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                *edges.entry((a.min(b), a.max(b))).or_insert(0) += 1;
            }
        }
        let open = edges.values().filter(|&&count| count == 1).count();
        assert_eq!(open, SIDES as usize);
    }

    #[test]
    fn its_faces_look_outwards() {
        for fold in [0.0, 20.0] {
            let leaf = template(&succulent(fold), 0.0005, 1.0);
            for t in leaf.indices.as_chunks::<3>().0 {
                let [a, b, c] = t.map(|i| leaf.positions[i as usize]);
                let face = (b - a).cross(c - a);
                let normal: glam::Vec3 = t.iter().map(|&i| leaf.normals[i as usize]).sum();
                assert!(normal.dot(face) > 0.0, "fold {fold}, triangle {t:?}");
            }
        }
    }
}
