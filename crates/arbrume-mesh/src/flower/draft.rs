//! The buffers a flower template is drawn into, and the few shapes flowers are made of:
//! petals, turned bodies, strands and fans.
//!
//! Colours are linear reflectances here; [`super`] turns them into factors on the base colour
//! of the material. Front faces are counter-clockwise, and normals are those of the drawn
//! surface, smooth within one shape.

use arbrume_core::math::DetMath;
use arbrume_core::species::{FlowerCell, PetalShape};
use glam::Vec3;
use std::f32::consts::TAU;

/// Position and axes of a shape: `x` along it, `y` and `z` across.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Frame {
    pub origin: Vec3,
    pub x: Vec3,
    pub y: Vec3,
    pub z: Vec3,
}

impl Frame {
    /// The frame at `origin` along the unit vector `x`, `z` as close to `hint` as possible.
    pub(super) fn new(origin: Vec3, x: Vec3, hint: Vec3) -> Self {
        let z = (hint - x * hint.dot(x))
            .try_normalize()
            .unwrap_or_else(|| x.any_orthonormal_vector());
        Self {
            origin,
            x,
            y: z.cross(x),
            z,
        }
    }

    /// Unit vector across the axis at `azimuth` radians.
    pub(super) fn radial(&self, azimuth: f32) -> Vec3 {
        let (sin, cos) = azimuth.det_sin_cos();
        self.y * cos + self.z * sin
    }

    /// The same frame moved to `origin`.
    pub(super) const fn at(self, origin: Vec3) -> Self {
        Self { origin, ..self }
    }
}

/// Buffers of a template being drawn.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Draft {
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub uvs: Vec<[f32; 2]>,
    pub colors: Vec<Vec3>,
    pub indices: Vec<u32>,
}

/// A cross-section of a swept body.
#[derive(Debug, Clone, Copy)]
pub(super) struct Ring {
    pub center: Vec3,
    pub radius: f32,
    pub color: Vec3,
}

/// One petal, sepal or any other flat blade that leaves the axis of a flower.
#[derive(Debug, Clone, Copy)]
pub(super) struct Petal {
    pub length: f32,
    pub width: f32,
    pub shape: PetalShape,
    /// Angle from the axis at the base, and turned along the length, in radians.
    pub opening: f32,
    pub bend: f32,
    pub cup: f32,
    /// Distance from the axis where the petal starts.
    pub start: f32,
    /// Colours of the base and of the outer part.
    pub colors: [Vec3; 2],
    /// Rows of quads along the petal and across it.
    pub spans: u32,
    pub cells: u32,
    pub cell: FlowerCell,
}

/// Width of a petal of `shape` at `t`, as a share of the largest.
fn width_at(shape: PetalShape, t: f32) -> f32 {
    let keys: [f32; 5] = match shape {
        PetalShape::Round => [0.3, 0.72, 1.0, 0.98, 0.62],
        PetalShape::Pointed => [0.45, 0.95, 0.9, 0.55, 0.0],
        PetalShape::Notched => [0.25, 0.65, 0.95, 1.0, 0.8],
        PetalShape::Split => [0.25, 0.55, 0.8, 1.0, 0.7],
        PetalShape::Strap => [0.5, 0.85, 1.0, 1.0, 0.65],
    };
    let at = t.clamp(0.0, 1.0) * 4.0;
    let low = (at as usize).min(3);
    keys[low] + (keys[low + 1] - keys[low]) * (at - low as f32)
}

/// Length of a petal of `shape` at `side`, 0 on its midrib and 1 at its edges, as a share of
/// the largest.
fn reach_at(shape: PetalShape, side: f32) -> f32 {
    match shape {
        PetalShape::Round | PetalShape::Pointed => 1.0 - 0.16 * side * side,
        PetalShape::Strap => 1.0 - 0.06 * side * side,
        PetalShape::Notched => 0.84 + 0.12 * side,
        PetalShape::Split if side < 0.5 => 0.4 + 1.2 * side,
        PetalShape::Split => 1.2 - 0.4 * side,
    }
}

impl Draft {
    /// Adds a vertex, its normal left to [`Self::smooth`], and returns its index.
    fn vertex(&mut self, position: Vec3, color: Vec3, uv: [f32; 2]) -> u32 {
        self.positions.push(position);
        self.normals.push(Vec3::ZERO);
        self.uvs.push(uv);
        self.colors.push(color);
        (self.positions.len() - 1) as u32
    }

    /// Sets the normals of the vertices from `first` on to the mean of the triangles from
    /// index `from` on.
    fn smooth(&mut self, first: usize, from: usize) {
        for face in self.indices[from..].as_chunks::<3>().0 {
            let [a, b, c] = face.map(|i| self.positions[i as usize]);
            let normal = (b - a).cross(c - a);
            for &i in face {
                self.normals[i as usize] += normal;
            }
        }
        for normal in &mut self.normals[first..] {
            *normal = normal.normalize_or(Vec3::Y);
        }
    }

    /// Adds `petal` to the flower standing in `frame`, towards `azimuth`.
    pub(super) fn petal(&mut self, frame: &Frame, azimuth: f32, petal: &Petal) {
        let (first, from) = (self.positions.len(), self.indices.len());
        let radial = frame.radial(azimuth);
        let side = frame.x.cross(radial);
        let half = 0.5 * petal.width;
        let (spans, cells) = (petal.spans.max(1), petal.cells.max(1));
        let path = |along: f32| {
            let (mut point, steps) = (frame.origin + radial * petal.start, 4);
            for step in 0..steps {
                let t = along * (step as f32 + 0.5) / steps as f32;
                let (sin, cos) = (petal.opening + petal.bend * t).det_sin_cos();
                point += (frame.x * cos + radial * sin) * (along * petal.length / steps as f32);
            }
            let (sin, cos) = (petal.opening + petal.bend * along).det_sin_cos();
            (point, frame.x * sin - radial * cos)
        };
        let mut rows = Vec::with_capacity(spans as usize + 1);
        for row in 0..=spans {
            let t = row as f32 / spans as f32;
            let width = width_at(petal.shape, t);
            let color = petal.colors[0].lerp(petal.colors[1], (1.6 * t).min(1.0));
            let count = if width > 0.0 { cells + 1 } else { 1 };
            rows.push(self.positions.len() as u32);
            for column in 0..count {
                let s = if count > 1 {
                    2.0 * column as f32 / cells as f32 - 1.0
                } else {
                    0.0
                };
                let (point, up) = path(t * reach_at(petal.shape, s.abs()));
                let rise = up * (petal.cup * s * s * width * half);
                let across = side * (s * width * half * (1.0 - 0.4 * petal.cup));
                let uv = petal.cell.map([0.5 + 0.5 * s * width, t]);
                self.vertex(point + across + rise, color, uv);
            }
        }
        for row in 0..spans as usize {
            let (low, high) = (rows[row], rows[row + 1]);
            let pointed = self.positions.len() as u32 == high + 1;
            for k in 0..cells {
                if pointed {
                    self.indices.extend([low + k, high, low + k + 1]);
                } else {
                    self.indices.extend([low + k, high + k, high + k + 1]);
                    self.indices.extend([low + k, high + k + 1, low + k + 1]);
                }
            }
        }
        self.smooth(first, from);
    }

    /// Adds a body turned about the `x` axis of `frame`: `rings` of `[x, radius]` with their
    /// colours, a ring of radius 0 being a point, `sides` faces around. The last ring is cut
    /// in lobes when `lobes` is not 0: every other vertex is pulled back by that share of the
    /// last step along the axis, and in towards it.
    pub(super) fn turned(
        &mut self,
        frame: &Frame,
        rings: &[([f32; 2], Vec3)],
        sides: u32,
        lobes: f32,
        cell: FlowerCell,
    ) {
        let first = self.positions.len();
        let rings: Vec<Ring> = rings
            .iter()
            .map(|&([x, radius], color)| Ring {
                center: frame.origin + frame.x * x,
                radius,
                color,
            })
            .collect();
        self.swept(frame, &rings, sides, cell);
        let [.., below, last] = rings.as_slice() else {
            return;
        };
        if lobes <= 0.0 {
            return;
        }
        let start = self.positions.len() - sides as usize;
        for corner in (1..sides as usize).step_by(2) {
            let radial = frame.radial(TAU * corner as f32 / sides as f32);
            let inner = below.center + radial * below.radius;
            let outer = last.center + radial * last.radius;
            self.positions[start + corner] = outer.lerp(inner, lobes);
        }
        self.normals[first..].fill(Vec3::ZERO);
        let from = self.indices.iter().rposition(|&i| (i as usize) < first);
        self.smooth(first, from.map_or(0, |index| index + 1));
    }

    /// Adds the body through `rings`, circles across the `x` axis of `frame`, a ring of
    /// radius 0 being a point.
    pub(super) fn swept(&mut self, frame: &Frame, rings: &[Ring], sides: u32, cell: FlowerCell) {
        let (first, from) = (self.positions.len(), self.indices.len());
        let last = rings.len().saturating_sub(1).max(1);
        let mut starts = Vec::with_capacity(rings.len());
        for (index, ring) in rings.iter().enumerate() {
            starts.push((self.positions.len() as u32, ring.radius > 0.0));
            let v = index as f32 / last as f32;
            if ring.radius <= 0.0 {
                self.vertex(ring.center, ring.color, cell.map([0.5, v]));
                continue;
            }
            for corner in 0..sides {
                let u = corner as f32 / sides as f32;
                let point = ring.center + frame.radial(TAU * u) * ring.radius;
                let u = 1.0 - (2.0 * u - 1.0).abs();
                self.vertex(point, ring.color, cell.map([u, v]));
            }
        }
        for pair in starts.windows(2) {
            let [(low, open), (high, wide)] = [pair[0], pair[1]];
            for corner in 0..sides {
                let next = (corner + 1) % sides;
                if wide && open {
                    self.indices.extend([low + corner, low + next, high + next]);
                    self.indices
                        .extend([low + corner, high + next, high + corner]);
                } else if open {
                    self.indices.extend([low + corner, low + next, high]);
                } else if wide {
                    self.indices.extend([low, high + next, high + corner]);
                }
            }
        }
        self.smooth(first, from);
    }

    /// Adds a flat strand through `points` that narrows from the half-width `radius` to a
    /// point, facing `facing`, its colour going from the first to the second of `colors`.
    pub(super) fn wedge(&mut self, points: &[Vec3], radius: f32, colors: [Vec3; 2], facing: Vec3) {
        let (first, from) = (self.positions.len(), self.indices.len());
        let Some((&tip, body)) = points.split_last() else {
            return;
        };
        let last = body.len().max(1) as f32;
        for (index, &point) in body.iter().enumerate() {
            let t = index as f32 / last;
            let ahead = points[index + 1] - points[index.saturating_sub(1)];
            let frame = Frame::new(point, ahead.normalize_or(Vec3::X), facing);
            let color = colors[0].lerp(colors[1], t);
            for side in [-1.0, 1.0] {
                let offset = frame.y * (side * radius * (1.0 - 0.6 * t));
                let uv = FlowerCell::Petal.map([0.5 + 0.5 * side, t]);
                self.vertex(point + offset, color, uv);
            }
        }
        let end = self.vertex(tip, colors[1], FlowerCell::Petal.map([0.5, 1.0]));
        for low in (first as u32..end).step_by(2) {
            if low + 2 == end {
                self.indices.extend([low, end, low + 1]);
            } else {
                self.indices.extend([low, low + 2, low + 3]);
                self.indices.extend([low, low + 3, low + 1]);
            }
        }
        self.smooth(first, from);
    }

    /// Adds a stalk of three sides through `points`, its radius going from the first to the
    /// second of `radii`.
    pub(super) fn stalk(&mut self, points: &[Vec3], radii: [f32; 2], color: Vec3, facing: Vec3) {
        let (first, from) = (self.positions.len(), self.indices.len());
        let last = points.len().saturating_sub(1).max(1);
        for (index, &point) in points.iter().enumerate() {
            let t = index as f32 / last as f32;
            let ahead = points[(index + 1).min(points.len() - 1)] - points[index.saturating_sub(1)];
            let frame = Frame::new(point, ahead.normalize_or(Vec3::X), facing);
            let radius = radii[0] + (radii[1] - radii[0]) * t;
            for corner in 0..3 {
                let u = corner as f32 / 3.0;
                let offset = frame.radial(TAU * u) * radius;
                self.vertex(point + offset, color, FlowerCell::Petal.map([u, t]));
            }
        }
        for low in (first as u32..self.positions.len() as u32 - 3).step_by(3) {
            for corner in 0..3 {
                let next = (corner + 1) % 3;
                let high = low + 3;
                self.indices.extend([low + corner, low + next, high + next]);
                self.indices
                    .extend([low + corner, high + next, high + corner]);
            }
        }
        self.smooth(first, from);
    }

    /// Adds two triangles through the base, the widest place and the tip of a grain.
    pub(super) fn kite(&mut self, points: [Vec3; 3], half: f32, colors: [Vec3; 2], facing: Vec3) {
        let (first, from) = (self.positions.len(), self.indices.len());
        let [base, middle, tip] = points;
        let frame = Frame::new(middle, (tip - base).normalize_or(Vec3::X), facing);
        let cell = FlowerCell::Petal;
        let a = self.vertex(base, colors[0], cell.map([0.5, 0.0]));
        let mean = colors[0].midpoint(colors[1]);
        self.vertex(middle - frame.y * half, mean, cell.map([0.0, 0.45]));
        self.vertex(middle + frame.y * half, mean, cell.map([1.0, 0.45]));
        self.vertex(tip, colors[1], cell.map([0.5, 1.0]));
        self.indices.extend([a, a + 1, a + 2, a + 1, a + 3, a + 2]);
        self.smooth(first, from);
        let sides = [-0.8 * frame.x, -frame.y, frame.y, 0.8 * frame.x];
        for (normal, side) in self.normals[first..].iter_mut().zip(sides) {
            *normal = (*normal + side).normalize();
        }
    }

    /// Adds a ribbon of long hairs along `points`, `half` wide on each side, lit from above
    /// whatever its attitude, as hair is.
    pub(super) fn feather(&mut self, points: &[Vec3], half: f32, color: Vec3, facing: Vec3) {
        let (first, from) = (self.positions.len(), self.indices.len());
        let last = points.len().saturating_sub(1).max(1);
        for (index, &point) in points.iter().enumerate() {
            let t = index as f32 / last as f32;
            let ahead = points[(index + 1).min(points.len() - 1)] - points[index.saturating_sub(1)];
            let frame = Frame::new(point, ahead.normalize_or(Vec3::X), facing);
            let width = half * (0.35 + 1.3 * t).min(1.0) * (1.0 - 0.55 * t * t);
            for side in [-1.0, 1.0] {
                let uv = FlowerCell::Hair.map([0.5 + 0.5 * side, t]);
                self.vertex(point + frame.y * (side * width), color, uv);
            }
        }
        for low in (first as u32..self.positions.len() as u32 - 2).step_by(2) {
            self.indices.extend([low, low + 2, low + 3]);
            self.indices.extend([low, low + 3, low + 1]);
        }
        self.smooth(first, from);
        for normal in &mut self.normals[first..] {
            *normal = (0.4 * *normal + Vec3::X).normalize_or(Vec3::X);
        }
    }

    /// Adds one triangle.
    pub(super) fn triangle(&mut self, points: [Vec3; 3], colors: [Vec3; 3], cell: FlowerCell) {
        let (first, from) = (self.positions.len(), self.indices.len());
        let places = [[0.5, 0.0], [0.0, 1.0], [1.0, 1.0]];
        for ((point, color), place) in points.into_iter().zip(colors).zip(places) {
            let corner = self.vertex(point, color, cell.map(place));
            self.indices.push(corner);
        }
        self.smooth(first, from);
    }

    /// Adds a fan of `sides` triangles facing the axis of `frame`: a centre and a rim given
    /// as `[x, radius]` with their colours.
    pub(super) fn fan(
        &mut self,
        frame: &Frame,
        center: (f32, Vec3),
        rim: ([f32; 2], Vec3),
        sides: u32,
        cell: FlowerCell,
    ) {
        let (first, from) = (self.positions.len(), self.indices.len());
        let middle = self.vertex(
            frame.origin + frame.x * center.0,
            center.1,
            cell.map([0.5; 2]),
        );
        for corner in 0..sides {
            let turn = TAU * corner as f32 / sides as f32;
            let [x, radius] = rim.0;
            let (sin, cos) = turn.det_sin_cos();
            let point = frame.origin + frame.x * x + frame.radial(turn) * radius;
            self.vertex(point, rim.1, cell.map([0.5 + 0.5 * cos, 0.5 + 0.5 * sin]));
        }
        for corner in 0..sides {
            let rim = [corner, (corner + 1) % sides].map(|c| middle + 1 + c);
            self.indices.extend([middle, rim[0], rim[1]]);
        }
        self.smooth(first, from);
    }
}
