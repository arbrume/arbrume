//! Hollow plants on a ball of leaves with a stem inside.

use arbrume_core::math::DetMath;
use arbrume_core::mesh::{Material, MeshBuffers, MeshPart, PartKind, TreeMesh};
use arbrume_lod::{HollowOptions, hollow};
use glam::Vec3;

fn part(kind: PartKind, triangles: &[[Vec3; 3]]) -> MeshPart {
    let mut buffers = MeshBuffers::default();
    for tri in triangles {
        let normal = (tri[1] - tri[0]).cross(tri[2] - tri[0]).normalize();
        for p in tri {
            buffers.indices.push(buffers.positions.len() as u32);
            buffers.positions.push(p.to_array());
            buffers.normals.push(normal.to_array());
            buffers.uvs.push([0.0; 2]);
            buffers.colors.push([1.0; 4]);
        }
    }
    MeshPart {
        kind,
        material: Material {
            name: "test".to_owned(),
            base_color: [0.1, 0.3, 0.05, 1.0],
            roughness: 0.5,
            double_sided: true,
            alpha_cutoff: None,
            base_color_texture: None,
            normal_texture: None,
            roughness_texture: None,
        },
        buffers,
    }
}

/// Leaves over balls of radius 1, 0.9 and 0.3, and a stem of radius 0.05 at the centre.
fn plant() -> TreeMesh {
    let mut leaves = Vec::new();
    for radius in [1.0, 0.9, 0.3_f32] {
        let count = (3000.0 * radius * radius) as u32;
        for i in 0..count {
            let y = 1.0 - 2.0 * (i as f32 + 0.5) / count as f32;
            let (sin, cos) = (2.399_963 * i as f32).det_sin_cos();
            let ring = (1.0 - y * y).sqrt();
            let out = Vec3::new(ring * cos, y, ring * sin);
            let (u, v) = out.any_orthonormal_pair();
            let at = out * radius;
            leaves.push([
                at - u * 0.06 - v * 0.04,
                at + u * 0.06 - v * 0.04,
                at + v * 0.08,
            ]);
        }
    }
    let side = |k: u32| {
        let (sin, cos) = (std::f32::consts::TAU * k as f32 / 6.0).det_sin_cos();
        Vec3::new(0.05 * cos, 0.0, 0.05 * sin)
    };
    let top = Vec3::Y * 0.2;
    let stem: Vec<[Vec3; 3]> = (0..6)
        .map(|k| [side(k) - top, side(k) + top, side(k + 1) - top])
        .collect();
    TreeMesh {
        parts: vec![part(PartKind::Bark, &stem), part(PartKind::Leaf, &leaves)],
        wind: None,
    }
}

fn options() -> HollowOptions {
    HollowOptions {
        views: 24,
        pixel: 0.01,
        glimpse: 1,
        ..HollowOptions::default()
    }
}

#[test]
fn the_inside_is_replaced_by_a_core_under_the_surface() {
    let plant = plant();
    let hollowed = hollow(&plant, &options());
    let core = hollowed.parts.iter().find(|part| part.is_core()).unwrap();
    for p in &core.buffers.positions {
        let radius = Vec3::from(*p).length();
        let under = 1.0 - options().depth;
        assert!((radius - under).abs() < options().cell, "core at {radius}");
    }
    let bark = |p: &&MeshPart| p.kind == PartKind::Bark && !p.is_core();
    assert_eq!(hollowed.parts.iter().filter(bark).count(), 0);
    let leaves = hollowed.parts.iter().find(|p| p.kind == PartKind::Leaf);
    let leaves = &leaves.unwrap().buffers;
    let inner = |p: &&[f32; 3]| Vec3::from(**p).length() < 0.5;
    assert_eq!(leaves.positions.iter().filter(inner).count(), 0);
    let outer = |p: &&[f32; 3]| Vec3::from(**p).length() > 0.95;
    let upper = |p: &&[f32; 3]| outer(p) && p[1] > 0.0;
    let all = &plant.parts[1].buffers.positions;
    let kept = leaves.positions.iter().filter(upper).count();
    assert_eq!(kept, all.iter().filter(upper).count());
    assert_eq!(leaves.positions.len(), leaves.normals.len());
    assert_eq!(leaves.positions.len(), leaves.colors.len());
}

#[test]
fn the_result_is_the_same_on_every_run() {
    let plant = plant();
    assert_eq!(hollow(&plant, &options()), hollow(&plant, &options()));
}

#[test]
fn a_mesh_without_foliage_or_triangles_gets_no_core() {
    let mut bare = plant();
    bare.parts.truncate(1);
    let hollowed = hollow(&bare, &options());
    assert!(!hollowed.parts.iter().any(MeshPart::is_core));
    assert!(hollowed.triangle_count() > 0);
    let empty = TreeMesh::default();
    assert_eq!(hollow(&empty, &options()), empty);
}
