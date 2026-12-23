//! How much of the sky each vertex sees, cast through the mesh and the ground: written in
//! the vertex colours.

use arbrume_core::math::DetMath;
use glam::Vec3;
use rayon::prelude::*;

/// Triangles of a leaf of the hierarchy.
const LEAF: usize = 4;
/// Rays per vertex.
const RAYS: usize = 56;

#[derive(Debug, Clone, Copy)]
struct Node {
    min: Vec3,
    max: Vec3,
    /// First triangle of a leaf, or the second child (the first follows the node).
    at: u32,
    /// Triangles of a leaf, 0 for an inner node.
    count: u32,
}

/// A bounding volume hierarchy over triangles.
#[derive(Debug, Default)]
pub struct Shade {
    nodes: Vec<Node>,
    tris: Vec<[Vec3; 3]>,
}

impl Shade {
    /// Builds the hierarchy, split at the median of the longest side.
    pub fn new(mut tris: Vec<[Vec3; 3]>) -> Self {
        let mut nodes = Vec::new();
        if !tris.is_empty() {
            let count = tris.len();
            build(&mut nodes, &mut tris, 0, count);
        }
        Self { nodes, tris }
    }

    /// Distance to the first triangle met within `reach`.
    fn hit(&self, origin: Vec3, dir: Vec3, reach: f32) -> Option<f32> {
        let inverse = dir.recip();
        let (mut stack, mut nearest) = (vec![0_u32], reach);
        while let Some(index) = stack.pop() {
            let Some(node) = self.nodes.get(index as usize) else {
                continue;
            };
            let (a, b) = ((node.min - origin) * inverse, (node.max - origin) * inverse);
            let (near, far) = (a.min(b).max_element(), a.max(b).min_element());
            if near > far || far < 0.0 || near > nearest {
                continue;
            }
            if node.count == 0 {
                stack.extend([node.at, index + 1]);
                continue;
            }
            for t in &self.tris[node.at as usize..(node.at + node.count) as usize] {
                nearest = crossing(t, origin, dir).map_or(nearest, |d| d.min(nearest));
            }
        }
        (nearest < reach).then_some(nearest)
    }

    /// Share of the sky and of the lit surroundings seen from `at` along `normal`, in
    /// `[0, 1]`; what is farther than about `scale` hides little.
    fn open(&self, at: Vec3, normal: Vec3, scale: f32) -> f32 {
        let eps = 0.004 * scale;
        let origin = Vec3::new(at.x, at.y.max(eps), at.z) + normal * eps;
        let (side, other) = normal.any_orthonormal_pair();
        let mut open = 0.0;
        for ray in 0..RAYS {
            let r2 = (ray as f32 + 0.5) / RAYS as f32;
            let (sin, cos) = (ray as f32 * 2.399_963_2).det_sin_cos();
            let r = r2.sqrt();
            let dir = side * (r * cos) + other * (r * sin) + normal * (1.0 - r2).sqrt();
            let ground = if dir.y < -1e-4 {
                -origin.y / dir.y
            } else {
                f32::MAX
            };
            let reach = 3.0 * scale;
            let solid = self.hit(origin, dir, reach.min(ground));
            let distance = solid.unwrap_or(ground);
            let hidden = 1.0 / (1.0 + (distance / (0.4 * scale)).det_powi(2));
            open += 1.0
                - if solid.is_some() {
                    hidden
                } else {
                    0.7 * hidden
                };
        }
        open / RAYS as f32
    }

    /// [`Shade::open`] of every vertex, turned into a factor on its colour.
    pub fn bake(&self, pos: &[Vec3], normal: &[Vec3], scale: f32) -> Vec<f32> {
        pos.par_iter()
            .zip(normal)
            .map(|(p, n)| {
                let open = self.open(*p, *n, scale);
                0.16 + 0.84 * open * (0.4 + 0.6 * open)
            })
            .collect()
    }
}

fn build(nodes: &mut Vec<Node>, tris: &mut [[Vec3; 3]], from: usize, to: usize) {
    let (mut min, mut max) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
    for p in tris[from..to].iter().flatten() {
        min = min.min(*p);
        max = max.max(*p);
    }
    let index = nodes.len();
    nodes.push(Node {
        min,
        max,
        at: from as u32,
        count: (to - from) as u32,
    });
    if to - from <= LEAF {
        return;
    }
    let size = max - min;
    let axis = size.max_position();
    let middle = usize::midpoint(from, to);
    let center = |t: &[Vec3; 3]| t[0][axis] + t[1][axis] + t[2][axis];
    tris[from..to].select_nth_unstable_by(middle - from, |a, b| center(a).total_cmp(&center(b)));
    build(nodes, tris, from, middle);
    nodes[index].at = nodes.len() as u32;
    nodes[index].count = 0;
    build(nodes, tris, middle, to);
}

/// Distance along the ray to a triangle (Moeller and Trumbore 1997).
fn crossing([a, b, c]: &[Vec3; 3], origin: Vec3, dir: Vec3) -> Option<f32> {
    let (ab, ac) = (*b - *a, *c - *a);
    let across = dir.cross(ac);
    let det = ab.dot(across);
    if det.abs() < 1e-14 {
        return None;
    }
    let from = origin - *a;
    let first = from.dot(across) / det;
    let turned = from.cross(ab);
    let second = dir.dot(turned) / det;
    let distance = ac.dot(turned) / det;
    let inside = first >= 0.0 && second >= 0.0 && first + second <= 1.0;
    (inside && distance > 0.0).then_some(distance)
}
