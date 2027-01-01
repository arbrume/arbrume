//! Succulent leaves ([`BladeForm::thickness`](arbrume_core::species::BladeForm)): a closed
//! body with an upper and a lower face.
//!
//! The section across the blade is an ellipse as wide as the outline and as thick as the
//! species says, bent into a channel by the fold of the blade. Sections of up to [`SIDES`]
//! points follow the midrib and close in a point at the tip. The base is open at the stem; a
//! leaf with a petiole, or attached away from its base, has it closed by a flat fan. The
//! sections are at least [`FOOT`] of the largest width near the base, where a succulent leaf
//! clasps its stem, and thin out more slowly than they narrow, so that the tip is a blunt
//! point. Texture coordinates stay inside the outline drawn on the leaf cell; both faces
//! share them.
//!
//! **Detail.** A section has 8, 6 or 4 points, two of them always at its edges, so that its
//! chords stay within half the tolerance where 8 allow it. The spans along the midrib follow
//! the tolerance as those of a flat blade do, at least 2. A leaf thinner than the tolerance is
//! a flat strip of `2 n - 1` triangles for `n` spans. In two spans the leaf is widened to the
//! area of its smooth outline.

use crate::leaf::{LeafTemplate, midrib};
use arbrume_core::math::DetMath;
use arbrume_core::species::Foliage;
use glam::Vec3;
use std::f32::consts::{PI, TAU};

/// Most points around a section.
const SIDES: u32 = 8;

/// Smallest width of the lower third, as a share of the largest. Chosen by eye.
const FOOT: f32 = 0.45;

/// Half-width of the body at `t`, as a share of the largest.
fn half_width(foliage: &Foliage, t: f32) -> f32 {
    let outline = foliage.blade_width(t);
    if t < 0.33 { outline.max(FOOT) } else { outline }
}

/// Position of section `station` of `spans`: they close up towards the tip, where the outline
/// turns fastest.
fn place(station: u32, spans: u32) -> f32 {
    let x = station as f32 / spans as f32;
    x * (1.35 - 0.35 * x)
}

/// Widening that gives a leaf of two spans the area of its smooth outline.
fn fill(foliage: &Foliage) -> f32 {
    const SAMPLES: u32 = 64;
    let smooth = (0..SAMPLES)
        .map(|i| half_width(foliage, (i as f32 + 0.5) / SAMPLES as f32))
        .sum::<f32>()
        / SAMPLES as f32;
    let middle = place(1, 2);
    smooth
        / f32::midpoint(
            middle * half_width(foliage, 0.0),
            half_width(foliage, middle),
        )
}

/// Points around a section of a leaf of width `width`: 2 for a flat strip.
fn sides(foliage: &Foliage, width: f32, tolerance: f32) -> u32 {
    if width * foliage.blade.thickness < tolerance {
        return 2;
    }
    let ideal = PI * (0.5 * width / tolerance).sqrt();
    (ideal.ceil() as u32).next_multiple_of(2).clamp(4, SIDES)
}

/// The body of a leaf of `foliage`, `widening` times as wide.
pub(crate) fn template(foliage: &Foliage, tolerance: f32, widening: f32) -> LeafTemplate {
    let bend = foliage.curvature_deg.to_radians();
    let width = foliage.length * foliage.width_ratio;
    let curve = PI * (width / (16.0 * tolerance)).sqrt();
    let sag = (foliage.length * bend.abs() / (8.0 * tolerance)).sqrt();
    let most = foliage.segments.max(3);
    let spans = (curve.max(sag).ceil() as u32).clamp(2, most);
    let sides = sides(foliage, width, tolerance);
    let wide = if spans == 2 {
        widening * fill(foliage)
    } else {
        widening
    };
    let mut out = LeafTemplate::default();
    for station in 0..spans {
        section(&mut out, foliage, place(station, spans), (sides, wide));
    }
    let (point, _) = midrib(1.0, bend);
    let (sin, cos) = bend.det_sin_cos();
    out.positions.push(point);
    out.normals.push(Vec3::new(cos, 0.0, -sin));
    out.uvs.push([0.5, 0.93]);
    let tip = spans * sides;
    // The two points of a strip have one edge between them, those of a section a loop.
    let edges = if sides == 2 { 1 } else { sides };
    for span in 0..spans {
        for side in 0..edges {
            let (a, b) = (span * sides + side, span * sides + (side + 1) % sides);
            if span + 1 == spans {
                out.indices.extend([a, tip, b]);
            } else {
                out.indices
                    .extend([a, a + sides, b + sides, a, b + sides, b]);
            }
        }
    }
    if sides > 2 && (foliage.petiole_length > 0.0 || foliage.blade.attachment > 0.0) {
        close_base(&mut out, sides);
    }
    out.tint_along(foliage);
    out
}

/// Closes the base by a flat fan over its own copy of the first section, which faces back.
fn close_base(out: &mut LeafTemplate, sides: u32) {
    let first = out.positions.len() as u32;
    for side in 0..sides as usize {
        let (position, uv) = (out.positions[side], out.uvs[side]);
        out.positions.push(position);
        out.normals.push(Vec3::NEG_X);
        out.uvs.push(uv);
    }
    for side in 1..sides - 1 {
        out.indices.extend([first, first + side, first + side + 1]);
    }
}

/// Adds the section at `t` of a blade `widening` times as wide, in `sides` points.
fn section(out: &mut LeafTemplate, foliage: &Foliage, t: f32, (sides, widening): (u32, f32)) {
    let (point, up) = midrib(t, foliage.curvature_deg.to_radians());
    let half = 0.5 * foliage.width_ratio;
    let share = half_width(foliage, t);
    let across = share * half * widening;
    let thick = (foliage.blade.thickness * half * share.sqrt()).max(1e-4);
    let channel = foliage.fold_deg.to_radians().det_tan().min(2.0);
    // Six points start half a step from the top, which puts two of them at the edges.
    let shift = if sides == 6 { 0.5 } else { 0.0 };
    for side in 0..sides {
        let (sin, cos) = if sides == 2 {
            ([-1.0, 1.0][side as usize], 0.0)
        } else {
            (TAU * (side as f32 + shift) / sides as f32).det_sin_cos()
        };
        let (y, z) = (across * sin, thick * cos + channel * across * sin * sin);
        out.positions.push(point + Vec3::Y * y + up * z);
        // Normal of the section: its tangent (dy, dz) turned by a right angle.
        let slope = -thick * sin + 2.0 * channel * across * sin * cos;
        let normal = Vec3::Y * -slope + up * (across * cos);
        let normal = if sides == 2 { up } else { normal };
        out.normals.push(normal.normalize_or(up));
        let inside = 0.85 * foliage.blade_width(t.max(0.05));
        out.uvs.push([0.5 + 0.5 * sin * inside, t.max(0.05)]);
    }
}

#[cfg(test)]
mod tests {
    use super::{SIDES, template};
    use crate::leaf::LeafTemplate;
    use arbrume_core::species::{BladeForm, Foliage};
    use glam::Vec3;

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

    fn faces_look_outwards(leaf: &LeafTemplate, label: &str) {
        for t in leaf.indices.as_chunks::<3>().0 {
            let [a, b, c] = t.map(|i| leaf.positions[i as usize]);
            let face = (b - a).cross(c - a);
            let normal: Vec3 = t.iter().map(|&i| leaf.normals[i as usize]).sum();
            assert!(normal.dot(face) > 0.0, "{label}, triangle {t:?}");
        }
    }

    #[test]
    fn its_faces_look_outwards() {
        for fold in [0.0, 20.0] {
            for tolerance in [0.0005, 0.005, 0.01, 0.1] {
                let leaf = template(&succulent(fold), tolerance, 1.0);
                faces_look_outwards(&leaf, &format!("fold {fold}, tolerance {tolerance}"));
            }
        }
    }

    #[test]
    fn a_coarse_leaf_has_fewer_sides_and_spans_then_is_flat() {
        let flat = succulent(0.0);
        let counts = [0.0005, 0.005, 0.01, 0.1].map(|tolerance| {
            let leaf = template(&flat, tolerance, 1.0);
            let wide = leaf.positions.iter().map(|p| p.y).fold(0.0, f32::max);
            assert!(wide > 0.8 * 0.075, "{wide} at {tolerance}");
            leaf.indices.len() / 3
        });
        assert!(counts.is_sorted_by(|a, b| a > b), "{counts:?}");
        assert_eq!(counts[3], 3);
    }

    #[test]
    fn a_petiole_keeps_the_body_on_the_blade_of_the_texture() {
        let bare = succulent(10.0);
        let whole = LeafTemplate::new(&bare, 0.0005);
        for hinge_deg in [0.0, 60.0] {
            let mut stalked = bare.clone();
            stalked.petiole_length = 0.3;
            stalked.blade.hinge_deg = hinge_deg;
            assert!(stalked.leaf_layout().petiole.abs() < 1e-6);
            let leaf = LeafTemplate::new(&stalked, 0.0005);
            faces_look_outwards(&leaf, &format!("hinge {hinge_deg}"));
            let count = whole.positions.len();
            assert_eq!(leaf.uvs[..count], whole.uvs);
            // The closed base and the prism of the petiole follow the body.
            assert_eq!(leaf.positions.len(), count + SIDES as usize + 6);
            let tip = leaf.positions[count - 1].distance(Vec3::X * 0.3);
            assert!((tip - whole.positions[count - 1].length()).abs() < 1e-5);
            let back = leaf.positions.iter().map(|p| p.x).fold(f32::MAX, f32::min);
            assert!(back.abs() < 1e-5, "the petiole starts at {back}");
        }
    }
}
