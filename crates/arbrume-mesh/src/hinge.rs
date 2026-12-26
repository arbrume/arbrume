//! Leaves whose blade is set on the petiole at an angle or away from its base
//! ([`BladeForm::hinged`](arbrume_core::species::BladeForm::hinged)): the leaves of aroids,
//! which hold the blade across the end of a long stalk, and peltate leaves.
//!
//! The blade is built alone, its base at the origin, then turned about the point of its
//! midrib where the petiole ends. The petiole is a prism of three sides, or one triangle
//! when it is thinner than the tolerance, textured with a point of the midrib.

use crate::leaf::{LeafTemplate, midrib};
use arbrume_core::math::DetMath;
use arbrume_core::species::Foliage;
use glam::Vec3;
use std::f32::consts::TAU;

/// Radius of the petiole at its middle, in leaf lengths. Chosen by eye.
const RADIUS: f32 = 0.013;

/// Radius at the stem and at the blade, relative to the middle.
const TAPER: [f32; 2] = [1.3, 0.8];

/// Sets the blade `template` of `foliage` on its petiole.
pub(crate) fn attach(template: &mut LeafTemplate, foliage: &Foliage, tolerance: f32) {
    let form = &foliage.blade;
    let bend = foliage.curvature_deg.to_radians();
    let (point, _) = midrib(form.attachment, bend);
    let turn = form.hinge_deg.to_radians() - bend * form.attachment;
    let (sin, cos) = turn.det_sin_cos();
    let pitch = |v: Vec3| Vec3::new(v.x * cos + v.z * sin, v.y, v.z * cos - v.x * sin);
    let end = Vec3::X * foliage.petiole_length;
    for position in &mut template.positions {
        *position = pitch(*position - point) + end;
    }
    for normal in &mut template.normals {
        *normal = pitch(*normal);
    }
    if foliage.petiole_length > 0.0 {
        let uv = [0.5, (form.attachment + 0.04).min(0.9)];
        petiole(template, foliage, tolerance, uv);
    }
}

/// Adds the petiole from the stem to the blade, every vertex at the texture point `uv`.
fn petiole(template: &mut LeafTemplate, foliage: &Foliage, tolerance: f32, uv: [f32; 2]) {
    let first = template.positions.len() as u32;
    let length = foliage.petiole_length;
    let mut add = |position: Vec3, normal: Vec3| {
        template.positions.push(position);
        template.normals.push(normal);
        template.uvs.push(uv);
    };
    if 2.0 * RADIUS * foliage.length < tolerance {
        let side = Vec3::Y * (RADIUS * TAPER[0]);
        for position in [-side, Vec3::X * length, side] {
            add(position, Vec3::Z);
        }
        template.indices.extend([first, first + 1, first + 2]);
        return;
    }
    for (x, taper) in [(0.0, TAPER[0]), (length, TAPER[1])] {
        for side in 0..3 {
            let (sin, cos) = (TAU * side as f32 / 3.0).det_sin_cos();
            let out = Vec3::new(0.0, sin, cos);
            add(Vec3::X * x + out * (RADIUS * taper), out);
        }
    }
    for side in 0..3 {
        let (a, b) = (first + side, first + (side + 1) % 3);
        template.indices.extend([a, a + 3, b + 3, a, b + 3, b]);
    }
}

#[cfg(test)]
mod tests {
    use crate::leaf::LeafTemplate;
    use arbrume_core::species::{BladeForm, Foliage, LeafGeometry};
    use glam::Vec3;

    fn leaf(blade: BladeForm) -> LeafTemplate {
        let foliage = Foliage {
            geometry: LeafGeometry::Card,
            length: 0.3,
            petiole_length: 1.0,
            curvature_deg: 40.0,
            blade,
            ..Foliage::default()
        };
        LeafTemplate::new(&foliage, 0.001)
    }

    fn faces_agree_with_normals(template: &LeafTemplate) {
        for t in template.indices.as_chunks::<3>().0 {
            let [a, b, c] = t.map(|i| template.positions[i as usize]);
            let face = (b - a).cross(c - a);
            for i in t {
                assert!(template.normals[*i as usize].dot(face) > 0.0);
            }
        }
    }

    #[test]
    fn the_blade_hangs_from_the_end_of_the_petiole() {
        let template = leaf(BladeForm {
            hinge_deg: 90.0,
            ..BladeForm::default()
        });
        faces_agree_with_normals(&template);
        let low = template.positions.iter().map(|p| p.z).fold(0.0, f32::min);
        assert!(low < -0.8, "the tip is {low} below the petiole");
        let end = Vec3::X;
        assert!(template.positions.iter().any(|p| p.distance(end) < 1e-5));
    }

    #[test]
    fn an_attached_blade_reaches_back_past_its_petiole() {
        let template = leaf(BladeForm {
            attachment: 0.4,
            ..BladeForm::default()
        });
        faces_agree_with_normals(&template);
        let blade = &template.positions[..template.positions.len() - 6];
        let back = blade.iter().map(|p| p.x).fold(f32::MAX, f32::min);
        assert!((back - 0.6).abs() < 0.03, "the base is at {back}");
    }
}
