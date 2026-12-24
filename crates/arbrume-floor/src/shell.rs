//! The working surface: a dense triangle mesh with its texture coordinates, from which
//! the levels are taken.

use glam::{Vec2, Vec3};

/// A dense surface. A vertex on a texture seam is stored once per side; `weld` gives the
/// vertex that stands for all those at one place.
#[derive(Debug, Clone, Default)]
pub struct Shell {
    /// Positions, in meters.
    pub pos: Vec<Vec3>,
    /// Unit normals.
    pub normal: Vec<Vec3>,
    /// Texture coordinates, in meters along the surface.
    pub uv: Vec<Vec2>,
    /// Colour factors.
    pub tint: Vec<Vec3>,
    /// The vertex that stands for the place of each vertex.
    pub weld: Vec<u32>,
    /// Triangles, counter-clockwise seen from outside.
    pub tris: Vec<[u32; 3]>,
}

impl Shell {
    /// Adds a vertex of its own place and returns its index.
    pub fn push(&mut self, pos: Vec3, uv: Vec2, tint: Vec3) -> u32 {
        let index = self.pos.len() as u32;
        self.pos.push(pos);
        self.normal.push(Vec3::Y);
        self.uv.push(uv);
        self.tint.push(tint);
        self.weld.push(index);
        index
    }

    /// Adds the triangles of a quad, `a b c d` counter-clockwise, cut along its shorter
    /// diagonal.
    pub fn quad(&mut self, [a, b, c, d]: [u32; 4]) {
        let far = |i: u32, j: u32| self.pos[i as usize].distance_squared(self.pos[j as usize]);
        if far(a, c) <= far(b, d) {
            self.tris.extend([[a, b, c], [a, c, d]]);
        } else {
            self.tris.extend([[a, b, d], [b, c, d]]);
        }
    }

    /// A grid of `rows` by `columns` quads closed around its columns: row `i`, column `j`
    /// is at `at(i, j)`, which also gives texture coordinates and tint. The last column
    /// repeats the first for the seam.
    pub fn tube(
        rows: usize,
        columns: usize,
        at: impl Fn(usize, usize) -> (Vec3, Vec2, Vec3),
    ) -> Self {
        let mut shell = Self::default();
        let wide = columns + 1;
        for i in 0..=rows {
            for j in 0..=columns {
                let (mut pos, uv, tint) = at(i, j);
                if j == columns {
                    pos = shell.pos[i * wide];
                }
                let index = shell.push(pos, uv, tint);
                if j == columns {
                    shell.weld[index as usize] = (i * wide) as u32;
                }
            }
        }
        for i in 0..rows {
            for j in 0..columns {
                let a = (i * wide + j) as u32;
                let up = wide as u32;
                shell.quad([a, a + 1, a + 1 + up, a + up]);
            }
        }
        shell.orient();
        shell
    }

    /// A disc of `rings` rings with `6 k` vertices on ring `k`; `at(r, angle)` places the
    /// point at relative radius `r` and gives its texture coordinates and tint.
    pub fn disc(rings: usize, at: impl Fn(f32, f32) -> (Vec3, Vec2, Vec3)) -> Self {
        let mut shell = Self::default();
        let (pos, uv, tint) = at(0.0, 0.0);
        shell.push(pos, uv, tint);
        let first = |k: usize| if k == 0 { 0 } else { 1 + 3 * k * (k - 1) };
        for k in 1..=rings {
            for j in 0..6 * k {
                let angle = j as f32 / (6 * k) as f32 * std::f32::consts::TAU;
                let (pos, uv, tint) = at(k as f32 / rings as f32, angle);
                shell.push(pos, uv, tint);
            }
            let inner = |s: usize, j: usize| {
                let n = (6 * (k - 1)).max(1);
                (first(k - 1) + (s * (k - 1) + j) % n) as u32
            };
            let outer = |s: usize, j: usize| (first(k) + (s * k + j) % (6 * k)) as u32;
            for (s, j) in (0..6 * k).map(|i| (i / k, i % k)) {
                let near = inner(s, j);
                shell.tris.push([outer(s, j), outer(s, j + 1), near]);
                if j + 1 < k {
                    shell.tris.push([outer(s, j + 1), inner(s, j + 1), near]);
                }
            }
        }
        shell
    }

    /// Reverses every triangle.
    pub fn flip(&mut self) {
        for t in &mut self.tris {
            t.swap(1, 2);
        }
    }

    /// Reverses a closed tube whose triangles look inwards.
    pub fn orient(&mut self) {
        let center = self.pos.iter().sum::<Vec3>() / self.pos.len().max(1) as f32;
        let volume: f32 = self
            .tris
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| self.pos[i as usize] - center);
                a.dot(b.cross(c))
            })
            .sum();
        if volume < 0.0 {
            self.flip();
        }
    }

    /// Computes the normals: the mean of the faces around each place, by their area.
    pub fn shade(&mut self) {
        self.normal = smooth_normals(&self.pos, &self.weld, &self.tris);
    }

    /// Gives the vertices `to` the normals of as many vertices from `from` on.
    pub fn copy_normals(&mut self, from: usize, to: std::ops::Range<usize>) {
        for (k, v) in to.enumerate() {
            self.normal[v] = self.normal[from + k];
        }
    }

    /// Adds `other` to the surface.
    pub fn append(&mut self, other: &Self) {
        let base = self.pos.len() as u32;
        self.pos.extend(&other.pos);
        self.normal.extend(&other.normal);
        self.uv.extend(&other.uv);
        self.tint.extend(&other.tint);
        self.weld.extend(other.weld.iter().map(|w| w + base));
        self.tris
            .extend(other.tris.iter().map(|t| t.map(|i| i + base)));
    }

    /// How much each place stands out of its neighbours, in meters: positive on ridges,
    /// negative in hollows.
    pub fn relief(&self) -> Vec<f32> {
        let n = self.pos.len();
        let (mut sum, mut count) = (vec![Vec3::ZERO; n], vec![0.0_f32; n]);
        for t in &self.tris {
            for k in 0..3 {
                let a = self.weld[t[k] as usize] as usize;
                let b = self.weld[t[(k + 1) % 3] as usize] as usize;
                sum[a] += self.pos[b];
                sum[b] += self.pos[a];
                count[a] += 1.0;
                count[b] += 1.0;
            }
        }
        (0..n)
            .map(|v| {
                let w = self.weld[v] as usize;
                (self.pos[w] - sum[w] / count[w].max(1.0)).dot(self.normal[w])
            })
            .collect()
    }

    /// Mean of `values` over each place and its neighbours, `rounds` times.
    pub fn blur(&self, mut values: Vec<f32>, rounds: usize) -> Vec<f32> {
        for _ in 0..rounds {
            let mut sum = values.clone();
            let mut count = vec![1.0_f32; values.len()];
            for t in &self.tris {
                for k in 0..3 {
                    let a = self.weld[t[k] as usize] as usize;
                    let b = self.weld[t[(k + 1) % 3] as usize] as usize;
                    sum[a] += values[b];
                    sum[b] += values[a];
                    count[a] += 1.0;
                    count[b] += 1.0;
                }
            }
            for v in 0..values.len() {
                let w = self.weld[v] as usize;
                values[v] = sum[w] / count[w];
            }
        }
        values
    }

    /// Keeps the triangles for which `keep` holds and the vertices they use.
    pub fn retain(&mut self, keep: impl Fn([u32; 3]) -> bool) {
        self.tris.retain(|t| keep(*t));
        let mut used = vec![false; self.pos.len()];
        for v in self.tris.iter().flatten() {
            used[*v as usize] = true;
            used[self.weld[*v as usize] as usize] = true;
        }
        let mut place = vec![0_u32; self.pos.len()];
        let mut out = Self::default();
        for v in (0..used.len()).filter(|v| used[*v]) {
            place[v] = out.pos.len() as u32;
            out.pos.push(self.pos[v]);
            out.normal.push(self.normal[v]);
            out.uv.push(self.uv[v]);
            out.tint.push(self.tint[v]);
            out.weld.push(place[self.weld[v] as usize]);
        }
        out.tris = self
            .tris
            .iter()
            .map(|t| t.map(|v| place[v as usize]))
            .collect();
        *self = out;
    }
}

/// Normals of a mesh, the faces around a place weighted by their area.
pub fn smooth_normals(pos: &[Vec3], weld: &[u32], tris: &[[u32; 3]]) -> Vec<Vec3> {
    let mut sum = vec![Vec3::ZERO; pos.len()];
    for t in tris {
        let [a, b, c] = t.map(|i| pos[i as usize]);
        let normal = (b - a).cross(c - a);
        for v in t {
            sum[weld[*v as usize] as usize] += normal;
        }
    }
    weld.iter()
        .map(|w| sum[*w as usize].normalize_or(Vec3::Y))
        .collect()
}
