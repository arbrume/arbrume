//! One cell of the leaf atlas that holds a flat spray of scale-leaved shoots, as an
//! arborvitae, a false cypress or a juniper bears them (`margin.kind = "spray"`).
//!
//! The blade of the species is the outline of the spray. Side shoots leave its axis in
//! turn on both sides, `margin.teeth` on each, at about `venation.angle_deg`, bend towards
//! the tip and stop near the outline, `margin.irregularity` of them well before it. Each
//! bears short shoots of its own on both sides, shorter towards its tip and too short to reach
//! the next side shoot, so that the gaps stay open to the outline. All are rounded
//! strokes of one width, which leaves `margin.depth` of the space between them open. A side
//! shoot has its own shade, paler at its young end (`texture_variation`).

use crate::leaf::Painter;
use crate::noise::{random, smoothstep};
use arbrume_core::math::DetMath;
use arbrume_core::species::{Foliage, LeafLayout};
use glam::Vec2;

/// A rounded stroke of a spray, in leaf lengths.
#[derive(Debug, Clone, Copy)]
struct Shoot {
    ends: [Vec2; 2],
    width: f32,
    /// Brightness factor at each end.
    shade: [f32; 2],
}

/// Coverage, rounded height and brightness factor of every texel of a cell.
pub(crate) struct Frond {
    pub alpha: Vec<f32>,
    pub heights: Vec<f32>,
    pub shades: Vec<f32>,
}

/// Direction at `angle` radians from the axis of the leaf.
fn heading(angle: f32) -> Vec2 {
    let (sin, cos) = angle.det_sin_cos();
    Vec2::new(cos, sin)
}

/// Lays the shoots of one spray out.
struct Spray<'a> {
    foliage: &'a Foliage,
    petiole: f32,
    /// Largest half-width of the outline.
    half: f32,
    /// Distance along the axis between two side shoots of one side.
    gap: f32,
    width: f32,
    seed: u64,
    shoots: Vec<Shoot>,
}

impl Spray<'_> {
    fn draw(&self, index: u32, salt: u64) -> f32 {
        random(self.seed, index, 0, salt)
    }

    /// Distance from `start` to the outline in the direction `angle`.
    fn reach(&self, start: Vec2, angle: f32) -> f32 {
        const STEP: f32 = 0.01;
        let step = heading(angle) * STEP;
        let inside = |p: Vec2| {
            let t = p.x - self.petiole;
            t < 1.0 && p.y.abs() <= self.half * self.foliage.blade_width(t)
        };
        let steps = (1..100).take_while(|&i| inside(start + step * i as f32));
        steps.count() as f32 * STEP
    }

    /// Adds side shoot `index`, the lowest being 0, and the short shoots it bears.
    fn side_shoot(&mut self, index: u32) {
        const PIECES: u32 = 4;
        let margin = self.foliage.margin;
        let side = if index.is_multiple_of(2) { 1.0 } else { -1.0 };
        let half_gap = 0.5 * self.gap;
        let along = half_gap * (index as f32 + 0.6 * self.draw(index, 0xC1));
        let mut point = Vec2::new(self.petiole + 0.03 + along, 0.0);
        let angle = self.foliage.venation.angle_deg.to_radians();
        let angle = angle * (1.1 - 0.35 * along) * (0.9 + 0.2 * self.draw(index, 0xC2));
        let short = margin.irregularity * 0.6 * self.draw(index, 0xC3).det_powi(2);
        let length = (self.reach(point, 0.85 * side * angle) * (1.0 - short)).max(0.7 * self.gap);
        let variation = self.foliage.texture_variation;
        let base = 1.0 - variation * self.draw(index, 0xC4);
        let shade = |t: f32| base * (1.0 - 0.5 * variation * (1.0 - t));
        for piece in 0..PIECES {
            let t = piece as f32 / PIECES as f32;
            let next = t + 1.0 / PIECES as f32;
            let turned = side * angle * (1.15 - 0.5 * t);
            let end = point + heading(turned) * (length / PIECES as f32);
            self.shoots.push(Shoot {
                ends: [point, end],
                width: self.width,
                shade: [shade(t), shade(next)],
            });
            let first = index * 64 + piece * 8;
            self.short_shoots([point, end], (turned, t), first, shade(next));
            point = end;
        }
    }

    /// Adds the short shoots on both sides of the stretch `ends` of a side shoot, which heads
    /// at `angle` and starts at the share `t` of its length.
    fn short_shoots(&mut self, ends: [Vec2; 2], (angle, t): (f32, f32), first: u32, shade: f32) {
        let stretch = ends[1] - ends[0];
        let count = (stretch.length() / (1.9 * self.width))
            .round()
            .clamp(1.0, 4.0) as u32;
        for k in 0..count {
            let turn = if (first / 8 + k).is_multiple_of(2) {
                1.0
            } else {
                -1.0
            };
            let start = ends[0] + stretch * ((k as f32 + 0.5) / count as f32);
            let length = self.gap * (0.46 - 0.2 * t) * (0.7 + 0.6 * self.draw(first + k, 0xC5));
            self.shoots.push(Shoot {
                ends: [start, start + heading(angle + turn * 0.6) * length],
                width: 0.9 * self.width,
                shade: [0.92 * shade, 1.05 * shade],
            });
        }
    }
}

/// The shoots of the spray of `foliage` drawn from `seed`.
fn shoots(foliage: &Foliage, layout: &LeafLayout, seed: u64) -> Vec<Shoot> {
    let sides = foliage.margin.teeth.max(1);
    let gap = 0.93 / sides as f32;
    let width = 0.5 * gap * (1.0 - foliage.margin.depth);
    let tip = Vec2::new(layout.petiole + 0.97, 0.0);
    let mut spray = Spray {
        foliage,
        petiole: layout.petiole,
        half: 0.5 * foliage.width_ratio,
        gap,
        width,
        seed,
        shoots: vec![Shoot {
            ends: [Vec2::ZERO, tip],
            width: 1.2 * width,
            shade: [0.7, 1.0],
        }],
    };
    for index in 0..2 * sides {
        spray.side_shoot(index);
    }
    spray.shoots
}

/// Draws the spray of `foliage` from `seed` over the cell of `painter`, of `width` by
/// `height` texels.
pub(crate) fn frond(
    painter: &Painter,
    foliage: &Foliage,
    [width, height]: [usize; 2],
    seed: u64,
) -> Frond {
    let count = width * height;
    let mut out = Frond {
        alpha: vec![0.0; count],
        heights: vec![0.0; count],
        shades: vec![1.0; count],
    };
    let aa = painter.aa();
    for shoot in shoots(foliage, painter.layout(), seed) {
        let [a, b] = shoot.ends;
        let half = (0.5 * shoot.width).max(0.7 * aa);
        let [low, high] = painter.texels_around(shoot.ends, half + aa);
        let segment = b - a;
        let length = segment.length_squared().max(1e-12);
        for y in low[1]..high[1] {
            for x in low[0]..high[0] {
                let p = painter.point(x, y);
                let f = ((p - a).dot(segment) / length).clamp(0.0, 1.0);
                let distance = p.distance(a + segment * f);
                let round = 1.0 - (distance / half).min(1.0).det_powi(2);
                let slot = y * width + x;
                let cover = 1.0 - smoothstep(half - 0.5 * aa, half + 0.5 * aa, distance);
                out.alpha[slot] = out.alpha[slot].max(cover);
                if round > out.heights[slot] {
                    out.heights[slot] = round;
                    let [from, to] = shoot.shade;
                    out.shades[slot] = (from + (to - from) * f) * (0.75 + 0.25 * round);
                }
            }
        }
    }
    out
}
