//! Evens out the stretch of a texture over a surface: the as-rigid-as-possible
//! parameterization of Liu et al. (2008), relaxed vertex after vertex.
//!
//! The first guess is what the surface was built with (polar around the top of a rock,
//! around and along a trunk), so the whole surface is one chart without a seam, but for the
//! line along a trunk where the texture closes on itself after a whole number of repeats.

use glam::{Mat2, Vec2, Vec3};

/// A corner of a triangle.
#[derive(Debug, Clone, Copy)]
struct Star {
    tri: u32,
    corner: usize,
}

/// A surface to lay flat.
#[derive(Debug)]
pub struct Flat<'a> {
    /// Positions of the vertices.
    pub pos: &'a [Vec3],
    /// The vertex that stands for each place.
    pub weld: &'a [u32],
    /// Triangles.
    pub tris: &'a [[u32; 3]],
    /// Texture coordinates to start from and to improve.
    pub uv: &'a mut [Vec2],
    /// Triangles lower than this are under the ground and may be squeezed.
    pub below: f32,
}

/// Each triangle in its own plane, with the cotangents of its angles.
struct Lying {
    points: [Vec2; 3],
    cot: [f32; 3],
    /// Offset of each corner from the vertex that stands for its place, for the seam.
    shift: [Vec2; 3],
}

impl Flat<'_> {
    fn lying(&self, tri: [u32; 3]) -> Lying {
        let [origin, second, third] = tri.map(|v| self.pos[v as usize]);
        let (first_edge, last_edge) = (second - origin, third - origin);
        let right = first_edge.normalize_or(Vec3::X);
        let up = first_edge.cross(last_edge).cross(right);
        let up = up.normalize_or(Vec3::Y);
        let points = [
            Vec2::ZERO,
            Vec2::new(first_edge.length(), 0.0),
            Vec2::new(last_edge.dot(right), last_edge.dot(up)),
        ];
        let deep = (origin.y + second.y + third.y) / 3.0 < self.below;
        let weight = if deep { 0.02 } else { 1.0 };
        let cot = [0, 1, 2].map(|k| {
            let one = points[(k + 1) % 3] - points[k];
            let two = points[(k + 2) % 3] - points[k];
            (one.dot(two) / one.perp_dot(two).abs().max(1e-9)).clamp(0.08, 8.0) * weight
        });
        let shift = tri.map(|v| self.uv[v as usize] - self.uv[self.weld[v as usize] as usize]);
        Lying { points, cot, shift }
    }

    /// The rotation (or reflection, when the chart is mirrored) that best takes the flat
    /// triangle to its place in the texture.
    fn rotation(&self, tri: [u32; 3], flat: &Lying, mirrored: bool) -> Mat2 {
        let uv = |k: usize| self.uv[self.weld[tri[k] as usize] as usize] + flat.shift[k];
        let mut sum = Mat2::ZERO;
        for k in 0..3 {
            let (from, to) = ((k + 1) % 3, (k + 2) % 3);
            let edge = flat.points[to] - flat.points[from];
            let mut image = uv(to) - uv(from);
            if mirrored {
                image.x = -image.x;
            }
            sum += Mat2::from_cols(image * edge.x, image * edge.y) * flat.cot[k];
        }
        let turn = Vec2::new(sum.x_axis.x + sum.y_axis.y, sum.x_axis.y - sum.y_axis.x);
        let turn = turn.normalize_or(Vec2::X);
        let sign = if mirrored { -1.0 } else { 1.0 };
        Mat2::from_cols(
            Vec2::new(sign * turn.x, turn.y),
            Vec2::new(-sign * turn.y, turn.x),
        )
    }

    /// Whether most of the surface is laid out face down.
    fn mirrored(&self) -> bool {
        let area = |t: &[u32; 3]| {
            let [a, b, c] = t.map(|v| self.uv[v as usize]);
            (b - a).perp_dot(c - a)
        };
        self.tris.iter().map(area).sum::<f32>() < 0.0
    }

    /// Relaxes the texture coordinates `rounds` times.
    pub fn relax(&mut self, rounds: usize) {
        let mirrored = self.mirrored();
        let flats: Vec<Lying> = self.tris.iter().map(|t| self.lying(*t)).collect();
        let shifts: Vec<Vec2> = (0..self.uv.len())
            .map(|v| self.uv[v] - self.uv[self.weld[v] as usize])
            .collect();
        let mut stars: Vec<Vec<Star>> = vec![Vec::new(); self.pos.len()];
        for (index, t) in self.tris.iter().enumerate() {
            for (corner, v) in t.iter().enumerate() {
                stars[self.weld[*v as usize] as usize].push(Star {
                    tri: index as u32,
                    corner,
                });
            }
        }
        for _ in 0..rounds {
            let turns: Vec<Mat2> = self
                .tris
                .iter()
                .zip(&flats)
                .map(|(t, flat)| self.rotation(*t, flat, mirrored))
                .collect();
            for _ in 0..4 {
                for (place, star) in stars.iter().enumerate().filter(|(_, s)| !s.is_empty()) {
                    self.uv[place] = self.settle(place, star, &flats, &turns);
                }
            }
        }
        for v in 0..self.uv.len() {
            self.uv[v] = self.uv[self.weld[v] as usize] + shifts[v];
        }
    }

    /// Where the triangles around a place want it, a little past it to converge sooner.
    fn settle(&self, place: usize, star: &[Star], flats: &[Lying], turns: &[Mat2]) -> Vec2 {
        let (mut sum, mut total) = (Vec2::ZERO, 0.0);
        for s in star {
            let (t, flat) = (self.tris[s.tri as usize], &flats[s.tri as usize]);
            for other in [(s.corner + 1) % 3, (s.corner + 2) % 3] {
                let weight = flat.cot[3 - s.corner - other];
                let to = self.uv[self.weld[t[other] as usize] as usize] + flat.shift[other];
                let edge = flat.points[s.corner] - flat.points[other];
                sum += weight * (to + turns[s.tri as usize] * edge - flat.shift[s.corner]);
                total += weight;
            }
        }
        let old = self.uv[place];
        old + (sum / f32::max(total, 1e-9) - old) * 1.6
    }
}
