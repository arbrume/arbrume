//! Checks every thing of the floor must pass.

use arbrume_core::mesh::{MeshPart, PartKind};
use arbrume_gen::LodMesh;
use glam::{Vec2, Vec3};

/// Smallest and largest corner of the part of a level above the ground.
pub fn bounds(level: &LodMesh) -> (Vec3, Vec3) {
    let (mut low, mut high) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
    let mut see = |p: Vec3| (low, high) = (low.min(p), high.max(p));
    for part in level.mesh.parts.iter().filter(|p| p.kind == PartKind::Bark) {
        for t in part.buffers.indices.as_chunks::<3>().0 {
            let p = t.map(|i| Vec3::from(part.buffers.positions[i as usize]));
            for (a, b) in [(p[0], p[1]), (p[1], p[2]), (p[2], p[0])] {
                if a.y >= 0.0 {
                    see(a);
                }
                if (a.y < 0.0) != (b.y < 0.0) {
                    see(a
                        .lerp(b, a.y / (a.y - b.y))
                        .max(Vec3::new(f32::MIN, 0.0, f32::MIN)));
                }
            }
        }
    }
    (low, high)
}

fn sane(part: &MeshPart) {
    let b = &part.buffers;
    let n = b.positions.len();
    assert!(n > 0 && b.normals.len() == n && b.uvs.len() == n && b.colors.len() == n);
    assert!(b.indices.iter().all(|i| (*i as usize) < n));
    for p in &b.positions {
        assert!(Vec3::from(*p).is_finite());
    }
    for normal in &b.normals {
        assert!((Vec3::from(*normal).length() - 1.0).abs() < 1e-3);
    }
    for c in b.colors.iter().flatten() {
        assert!((0.0..=1.0).contains(c), "colour {c}");
    }
    for t in b.indices.as_chunks::<3>().0 {
        assert!(t[0] != t[1] && t[1] != t[2] && t[0] != t[2]);
    }
}

/// Fails when a triangle of a tiled part is stretched far beyond the others, as one
/// across a seam of the texture is.
fn seamless(part: &MeshPart) {
    let b = &part.buffers;
    let mut stretch: Vec<f32> = b
        .indices
        .as_chunks::<3>()
        .0
        .iter()
        .filter_map(|t| {
            let p = |i: usize| Vec3::from(b.positions[t[i] as usize]);
            let uv = |i: usize| Vec2::from(b.uvs[t[i] as usize]);
            let area = (p(1) - p(0)).cross(p(2) - p(0)).length();
            let longest = (0..3).map(|i| (p((i + 1) % 3) - p(i)).length());
            let flat = (0..3).map(|i| (uv((i + 1) % 3) - uv(i)).length());
            let above = (0..3).all(|i| p(i).y > 0.02);
            let (longest, flat) = (longest.fold(0.0, f32::max), flat.fold(0.0, f32::max));
            (above && area > 1e-9).then(|| flat / longest)
        })
        .collect();
    stretch.sort_by(f32::total_cmp);
    let (middle, most) = (stretch[stretch.len() / 2], stretch[stretch.len() - 1]);
    assert!(
        most < 6.0 * middle,
        "{}: stretch {most} against {middle}",
        part.material.name
    );
}

/// The mushrooms, whose image holds cap, underside and stem side by side.
const ATLAS: [&str; 7] = [
    "bolete",
    "fly_agaric",
    "chanterelle",
    "honey_fungus",
    "bonnet",
    "tinder_fungus",
    "turkey_tail",
];

/// Fails when a triangle of a mushroom lies across two places of the image, or goes
/// around the stem the wrong way.
fn within_its_place(part: &MeshPart) {
    let place = |uv: Vec2| if uv.y > 0.5 { 2 } else { u8::from(uv.x > 0.5) };
    for t in part.buffers.indices.as_chunks::<3>().0 {
        let uv = t.map(|i| Vec2::from(part.buffers.uvs[i as usize]));
        assert!(uv.iter().all(|p| place(*p) == place(uv[0])), "{uv:?}");
        let wide = uv.iter().fold(0.0_f32, |a, p| a.max((p.x - uv[0].x).abs()));
        assert!(wide < 0.9, "{}: {uv:?}", part.material.name);
    }
}

/// Checks the meshes of a chain, and that every level keeps the outline of the first.
pub fn check(levels: &[LodMesh]) {
    let (low, high) = bounds(&levels[0]);
    let size = (high - low).max_element();
    for (index, level) in levels.iter().enumerate() {
        for part in &level.mesh.parts {
            sane(part);
            if ATLAS.contains(&part.material.name.as_str()) {
                within_its_place(part);
            } else if part.material.alpha_cutoff.is_none() && level.triangles > 700 {
                seamless(part);
            }
        }
        let (a, b) = bounds(level);
        let off = (a - low).abs().max((b - high).abs()).max_element();
        assert!(off < 0.12 * size, "level {index} is off by {off} of {size}");
        assert!(index == 0 || level.triangles < levels[index - 1].triangles);
    }
    assert!(low.y >= 0.0 && high.y > 0.0);
    let deep = levels[0]
        .mesh
        .parts
        .iter()
        .flat_map(|p| &p.buffers.positions);
    assert!(
        deep.map(|p| p[1]).fold(0.0, f32::min) < 0.0,
        "nothing in the ground"
    );
}
