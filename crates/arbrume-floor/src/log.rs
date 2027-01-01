//! Fallen trunks: tapered and slightly bent, lying along x, with broken limbs and, for a
//! tree thrown by the wind, its root plate standing at the thick end.

use arbrume_core::math::DetMath;
use arbrume_core::rng::{Rng, Stream, mix64};
use arbrume_core::species::Species;
use arbrume_texture::noise::smoothstep;
use glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};

use crate::FloorError;
use crate::fungi::Colony;
use crate::levels::{COARSE, Layer, Levels, Mapping, Model};
use crate::moss::{Bed, cover};
use crate::paint::{SOIL_TILE, Skin, Skins, WOOD_TILE};
use crate::shell::Shell;
use crate::wood::{Cut, End, Timber, aged, bark_loss, peel, sweep};
use arbrume_core::noise3::{bits, cells3, fbm3};

const SHAPE: Stream = Stream::custom(0x65);
const LIMBS: Stream = Stream::custom(0x66);
const PLATE: Stream = Stream::custom(0x67);

/// Columns of the dense surface of the trunk.
const COLUMNS: usize = 120;

/// Parameters of a fallen trunk. It lies along x, the thick end at `-length / 2`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LogParams {
    /// Radius at the thick end, in meters, from 0.04 to 1.5.
    pub radius: f32,
    /// Length of the trunk, in meters, from 0.3 to 30.
    pub length: f32,
    /// Radius of the thin end over that of the thick end, from 0.15 to 1.
    pub taper: f32,
    /// How far the middle is off the line between the ends, over the length, from 0 to 0.1.
    pub bend: f32,
    /// How the thick end was parted; not seen when there is a root plate.
    pub butt: Cut,
    /// How the thin end was parted.
    pub top: Cut,
    /// Number of broken limbs, from 0 to 40.
    pub limbs: u32,
    /// Whether the tree was thrown with its roots.
    pub root_plate: bool,
    /// From a fresh trunk at 0 to a rotten one without bark, sunk in the ground, at 1.
    pub decay: f32,
    /// How much of it moss covers, in `[0, 1]`.
    pub moss: f32,
    /// How many mushrooms grow on it, in `[0, 1]`; the seed chooses their kinds.
    pub fungi: f32,
    /// Seed of the shape.
    pub seed: u64,
}

impl Default for LogParams {
    fn default() -> Self {
        Self {
            radius: 0.22,
            length: 5.0,
            taper: 0.6,
            bend: 0.015,
            butt: Cut::Snapped,
            top: Cut::Snapped,
            limbs: 9,
            root_plate: false,
            decay: 0.35,
            moss: 0.45,
            fungi: 0.0,
            seed: 1,
        }
    }
}

/// A point of the axis of a fallen trunk.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AxisPoint {
    /// Position in the frame of the mesh, in meters.
    pub position: [f32; 3],
    /// Radius of the trunk there, in meters.
    pub radius: f32,
}

impl LogParams {
    /// Checks every field.
    ///
    /// # Errors
    ///
    /// Returns the first field out of its range.
    pub fn validate(&self) -> Result<(), FloorError> {
        crate::check("radius", self.radius, 0.04, 1.5)?;
        crate::check("length", self.length, 0.3, 30.0)?;
        crate::check("taper", self.taper, 0.15, 1.0)?;
        crate::check("bend", self.bend, 0.0, 0.1)?;
        crate::check("limbs", self.limbs as f32, 0.0, 40.0)?;
        crate::check("decay", self.decay, 0.0, 1.0)?;
        crate::check("moss", self.moss, 0.0, 1.0)?;
        crate::check("fungi", self.fungi, 0.0, 1.0)
    }

    /// The levels made by default.
    #[must_use]
    pub fn levels(&self) -> Levels {
        let area = self.radius * self.length;
        Levels::new(&[20_000, 5000, 900])
            .scaled((area / 1.1).sqrt().clamp(0.3, 1.0))
            .with_fungi(self.fungi)
    }

    /// The axis of the trunk at `count` points (at least 2) from the thick end to the thin
    /// one. The trunk rests on flat ground at `y = 0`: to lay it on another ground, move
    /// each vertex up by the height of the ground under the nearest point.
    #[must_use]
    pub fn axis(&self, count: usize) -> Vec<AxisPoint> {
        let line = Line::new(self);
        let last = count.max(2) - 1;
        (0..=last)
            .map(|i| {
                let t = i as f32 / last as f32;
                AxisPoint {
                    position: line.at(t).into(),
                    radius: line.radius(t),
                }
            })
            .collect()
    }
}

/// The axis, by the share `t` of the length from the thick end.
struct Line<'a> {
    params: &'a LogParams,
    seed: u64,
    /// Bends sideways and up.
    bends: Vec2,
}

impl<'a> Line<'a> {
    fn new(params: &'a LogParams) -> Self {
        let mut rng = Rng::new(params.seed, 0, SHAPE);
        let side = if rng.f32() < 0.5 { -1.0 } else { 1.0 };
        Self {
            params,
            seed: mix64(params.seed ^ 0x106),
            bends: Vec2::new(side * rng.range(0.6, 1.0), rng.range(0.0, 0.3)) * params.bend,
        }
    }

    fn radius(&self, t: f32) -> f32 {
        let p = self.params;
        let along = t * p.length / p.radius;
        // The flare of the foot, larger where the roots are still on.
        let flare = if p.root_plate { 0.85 } else { 0.10 };
        let foot = flare * (-along / 1.3).det_exp();
        p.radius * (1.0 + (p.taper - 1.0) * t + foot)
    }

    /// Share of the radius that is under the ground.
    fn sunk(&self) -> f32 {
        0.12 + 0.30 * self.params.decay * self.params.decay
    }

    fn at(&self, t: f32) -> Vec3 {
        let p = self.params;
        let swing = (t * std::f32::consts::PI).det_sin();
        let slow = fbm3(Vec3::new(t * 1.7, 0.0, 0.0), 2, self.seed);
        let mut y = (1.0 - self.sunk()) * p.radius * (1.0 + (p.taper - 1.0) * t);
        y += p.length * self.bends.y * swing;
        if p.root_plate {
            // The plate holds the foot up.
            let hold = (1.0 - t * p.length / (14.0 * p.radius).min(p.length)).max(0.0);
            y += 0.75 * p.radius * hold * hold;
        }
        let z = p.length * (self.bends.x * swing + 0.25 * p.bend * slow * swing);
        Vec3::new((t - 0.5) * p.length, y, z)
    }

    /// Unit axes at `t`: along, to the side and up.
    fn frame(&self, t: f32) -> [Vec3; 3] {
        let along = (self.at((t + 0.01).min(1.0)) - self.at((t - 0.01).max(0.0))).normalize();
        let side = along.cross(Vec3::Y).normalize();
        [along, side, side.cross(along)]
    }

    fn end(&self, thick: bool) -> End {
        let t = if thick { 0.0 } else { 1.0 };
        let cut = if thick {
            self.params.butt
        } else {
            self.params.top
        };
        let [along, side, up] = self.frame(t);
        End {
            center: self.at(t),
            right: side,
            up,
            out: if thick { -along } else { along },
            radius: self.radius(t),
            cut,
            decay: self.params.decay,
            felled: false,
            rings: if cut == Cut::Snapped { 50 } else { 30 },
            seed: mix64(self.seed ^ u64::from(thick)),
        }
    }

    /// The outside of the bark, with the ends `ends`, and its number of rows.
    fn side(&self, period: f32, ends: &[End; 2]) -> (Shell, usize) {
        let p = self.params;
        let step = (std::f32::consts::TAU * p.radius / COLUMNS as f32 * 1.6).max(p.length / 420.0);
        let rows = ((p.length / step) as usize).clamp(60, 420);
        // The torn ends reach this far into the trunk.
        let reach = (3.0 * p.radius / p.length).min(0.5);
        let mut shell = Shell::tube(rows, COLUMNS, |i, j| {
            let t = ((i as f32 - 1.0) / (rows as f32 - 2.0)).clamp(0.0, 1.0);
            let tucked = i == 0 || i == rows;
            let turn = j as f32 / COLUMNS as f32;
            let (sin, cos) = (turn * std::f32::consts::TAU).det_sin_cos();
            let [along, side, up] = self.frame(t);
            let out = side * cos + up * sin;
            let radius = self.radius(t);
            let center = self.at(t);
            let rough = (center + out * radius) / p.radius;
            let lumps = 0.05 * fbm3(rough * 0.9, 3, self.seed ^ 1)
                + 0.018 * fbm3(rough * 6.0, 3, self.seed ^ 2)
                + 0.03 * p.decay * fbm3(rough * 2.6, 3, self.seed ^ 3);
            // Rotten wood spreads on the ground.
            let slump = 1.0 - 0.22 * p.decay * p.decay * sin.max(0.0);
            let radius = radius * (1.0 + lumps);
            let mut at = center + (side * cos + up * sin * slump) * radius;
            for (end, near) in ends.iter().zip([1.0 - t / reach, 1.0 - (1.0 - t) / reach]) {
                let q = at - end.center;
                let q = Vec2::new(q.dot(end.right), q.dot(end.up)) * 0.985;
                let held = p.root_plate && i < rows / 2;
                let torn = if held { 0.0 } else { end.height(q) };
                at += end.out * (torn * smoothstep(0.0, 1.0, near));
            }
            if tucked {
                let inward = if i == 0 { along } else { -along };
                at += (center - at).reject_from(along) * 0.1 + inward * (0.10 * p.radius);
            }
            (at, Vec2::new(turn * period, t * p.length), Vec3::ONE)
        });
        shell.shade();
        // The rims are peeled sideways like the rest, not along the trunk.
        let row = |i: usize| i * (COLUMNS + 1)..(i + 1) * (COLUMNS + 1);
        for (from, to) in [(2, 1), (2, 0), (rows - 2, rows - 1), (rows - 2, rows)] {
            shell.copy_normals(row(from).start, row(to));
        }
        self.stain(&mut shell);
        (shell, rows)
    }

    /// Damp and soiled below, clouded, darker with decay.
    fn stain(&self, shell: &mut Shell) {
        for v in 0..shell.pos.len() {
            let p = shell.pos[v];
            let cloud = fbm3(p * 2.4, 4, self.seed ^ 5);
            let foot = 1.0 - smoothstep(0.0, 0.05 + 0.04 * cloud, p.y);
            let tone = 0.88 + 0.22 * cloud - 0.18 * self.params.decay;
            let color = tone * Vec3::ONE.lerp(Vec3::new(0.60, 0.53, 0.45), foot);
            shell.tint[v] = color.clamp(Vec3::ZERO, Vec3::ONE);
        }
    }

    /// The broken limbs: their sides, with and without bark, and their ends.
    fn limbs(&self, timber: &Timber) -> [Shell; 3] {
        let p = self.params;
        let mut rng = Rng::new(p.seed, 0, LIMBS);
        let mut out = [Shell::default(), Shell::default(), Shell::default()];
        for i in 0..p.limbs {
            let from = if p.length > 12.0 * p.radius {
                0.25
            } else {
                0.12
            };
            let t = from + (0.95 - from) * (i as f32 + rng.range(0.1, 0.9)) / p.limbs as f32;
            let [along, side, up] = self.frame(t);
            // Those below are broken off or in the ground.
            let (sin, cos) = (rng.range(-0.15, 1.15) * std::f32::consts::PI).det_sin_cos();
            let away = side * cos + up * sin;
            let trunk = self.radius(t);
            let thick = trunk * rng.range(0.10, 0.27);
            let long = thick * rng.range(1.5, 9.0) * (1.0 - 0.5 * p.decay);
            let lean = along * rng.range(0.15, 0.7) + 0.2 * rng.unit_sphere();
            let toward = (away + lean).normalize();
            let foot = self.at(t) + away * (0.80 * trunk);
            let whole = long + 0.25 * trunk;
            let line: Vec<(Vec3, f32)> = (0..=9)
                .map(|k| {
                    let s = k as f32 / 9.0;
                    let droop = Vec3::Y * (0.10 * whole * s * s);
                    let collar = 1.0 + 0.8 * (-s * whole / (0.9 * thick)).det_exp();
                    let at = foot + toward * (s * whole) + droop;
                    (at, thick * collar * (1.0 - 0.25 * s))
                })
                .collect();
            let seed = mix64(self.seed ^ u64::from(i) << 8);
            let barked = rng.f32() > 1.3 * p.decay;
            let (tile, tint) = if barked {
                (timber.bark_tile, Vec3::splat(0.85))
            } else {
                let old = (0.35 + 0.6 * p.decay + 0.1 * rng.signed()).clamp(0.0, 1.0);
                ([WOOD_TILE; 2], aged(old))
            };
            let stem = sweep(&line, 14, tile, tint, seed);
            let (tip, radius) = line[line.len() - 1];
            let toward = (tip - line[line.len() - 2].0).normalize();
            let right = toward.any_orthonormal_vector();
            let end = End {
                center: tip,
                right,
                up: toward.cross(right),
                out: toward,
                radius,
                cut: Cut::Snapped,
                decay: p.decay,
                felled: false,
                rings: 6,
                seed,
            };
            let ring = &stem.pos[stem.pos.len() - 15..stem.pos.len() - 1];
            out[2].append(&end.cap(end.rim(ring), end.rim(ring)));
            out[usize::from(!barked)].append(&stem);
        }
        out
    }

    /// Radius of the plate of roots and soil.
    fn plate_radius(&self) -> f32 {
        self.params.radius * 3.1
    }

    /// The soil the roots still hold: a thick, ragged disc behind the foot.
    fn soil(&self) -> Shell {
        let r = self.params.radius;
        let [along, side, up] = self.frame(0.0);
        let center = self.at(0.0);
        let big = self.plate_radius();
        let mut shell = Shell::tube(64, 96, |i, j| {
            // From the middle of the outer face, over the rim, to the trunk.
            let s = i as f32 / 64.0;
            let turn = j as f32 / 96.0 * std::f32::consts::TAU;
            let (sin, cos) = turn.det_sin_cos();
            let ray = side * cos + up * sin;
            let ragged = 0.80
                + 0.30 * fbm3(ray * 1.6, 3, self.seed ^ 31)
                + 0.10 * fbm3(ray * 7.0, 2, self.seed ^ 32);
            let (sin, cos) = ((s * 0.94 + 0.001) * std::f32::consts::PI).det_sin_cos();
            let wide = sin.max(0.0).det_powf(0.8) * big * ragged;
            let face = if cos > 0.0 { 0.62 } else { 0.50 };
            let deep = -along * (face * r * cos.signum() * cos.abs().det_powf(0.8));
            let at = center - along * (0.45 * r) + ray * wide + deep;
            let clods = cells3(at / (0.42 * r), self.seed ^ 0x33);
            let bump = 0.24 * (0.6 - clods.near) + 0.20 * fbm3(at / r * 2.2, 4, self.seed ^ 0x34);
            let push = (ray * sin - along * cos).normalize_or(ray) * (bump * r * sin.max(0.35));
            let uv = Vec2::new(turn / std::f32::consts::TAU, 0.0) + Vec2::Y * (s * 2.0 * big);
            (at + push, uv, Vec3::splat(0.75 + 0.5 * bump))
        });
        shell.shade();
        // Laid flat from the sides: seen from the front the soil has no direction.
        for v in 0..shell.pos.len() {
            let p = shell.pos[v] - center;
            shell.uv[v] = Vec2::new(p.dot(side) + 0.7 * p.dot(along), p.dot(up)) / SOIL_TILE;
            shell.weld[v] = shell.weld[v].min(v as u32);
        }
        shell
    }

    /// Roots out of the plate, torn off at their ends: the large ones and the rootlets.
    fn roots(&self, timber: &Timber) -> [Shell; 2] {
        let r = self.params.radius;
        let [along, side, up] = self.frame(0.0);
        let mut rng = Rng::new(self.params.seed, 0, PLATE);
        let mut out = [Shell::default(), Shell::default()];
        let count = 34;
        for i in 0..count {
            let big = i < 9;
            let turn = if big {
                (i as f32 + rng.range(-0.3, 0.3)) / 9.0
            } else {
                rng.f32()
            } * std::f32::consts::TAU;
            let (sin, cos) = turn.det_sin_cos();
            let ray = side * cos + up * sin;
            let around = up * cos - side * sin;
            let thick = r * if big {
                rng.range(0.16, 0.28)
            } else {
                rng.range(0.03, 0.09)
            };
            let start = if big {
                0.35 * r
            } else {
                rng.range(0.5, 2.3) * r
            };
            let long = r * if big {
                rng.range(2.4, 3.7)
            } else {
                rng.range(0.7, 1.8)
            };
            // From inside the soil to standing out of its face.
            let layer = if big {
                rng.range(0.0, 1.2)
            } else {
                rng.range(0.7, 1.35)
            };
            let (bow, back) = (rng.range(-0.5, 0.5), rng.range(-0.3, 0.55));
            let wave = rng.angle();
            let foot = self.at(0.0) + ray * start - along * (layer * r);
            let line: Vec<(Vec3, f32)> = (0..=14)
                .map(|k| {
                    let s = k as f32 / 14.0;
                    let wiggle = 0.10 * (s * 7.0 + wave).det_sin() * s;
                    let at = foot + ray * (long * s) + around * (long * (bow * s * s + wiggle))
                        - along * (long * back * s * s);
                    (at, thick * (1.0 - s).max(0.02).det_powf(0.6))
                })
                .collect();
            let tint = Vec3::new(0.62, 0.50, 0.42) * rng.range(0.8, 1.1);
            let seed = mix64(self.seed ^ 0x700 ^ i as u64);
            let columns = if big { 14 } else { 7 };
            out[usize::from(!big)].append(&sweep(&line, columns, timber.bark_tile, tint, seed));
        }
        out
    }
}

/// The surfaces of a fallen trunk of `species`.
pub fn model(params: &LogParams, species: &Species, skins: &Skins) -> Result<Model, FloorError> {
    let timber = Timber::new(species, skins)?;
    let line = Line::new(params);
    let r = params.radius;
    let ends = [line.end(true), line.end(false)];
    let (outer, rows) = line.side(timber.period(r), &ends);
    let lost: Vec<f32> = outer
        .pos
        .iter()
        .zip(&outer.normal)
        .map(|(p, n)| {
            // Rain and beetles open the top first; the ends dry and shed theirs.
            let near = (0.5 * params.length - p.x.abs()) / (2.0 * r);
            let bias = 0.10 * n.y + 0.12 * (1.0 - smoothstep(0.0, 1.0, near)) - 0.10;
            bark_loss(*p, r, params.decay, bias, line.seed)
        })
        .collect();
    let mut model = Model::default();
    let thick = 0.008 + 0.045 * r;
    let host = peel(&mut model, &outer, &lost, thick, (&timber, params.decay));
    let trunk: Vec<usize> = (0..model.layers.len()).collect();
    let row = |i: usize| i * (COLUMNS + 1)..i * (COLUMNS + 1) + COLUMNS;
    if params.root_plate {
        let soil = Mapping::Fixed;
        let paint = skins.get(Skin::Soil);
        model.layers.push(Layer::new(line.soil(), paint, soil));
        for (shell, least) in line.roots(&timber).into_iter().zip([0, 2 * COARSE]) {
            let mut layer = Layer::new(shell, timber.bark.clone(), Mapping::Fixed);
            layer.least = least;
            model.layers.push(layer);
        }
    } else {
        let rim = |shell: &Shell| ends[0].rim(&shell.pos[row(1)]);
        ends[0].add(&mut model, &timber, rim(&host), rim(&outer));
    }
    let rim = |shell: &Shell| ends[1].rim(&shell.pos[row(rows - 1)]);
    ends[1].add(&mut model, &timber, rim(&host), rim(&outer));
    let [barked, bare, torn] = line.limbs(&timber);
    for (shell, paint) in [
        (barked, &timber.bark),
        (bare, &timber.bare),
        (torn, &timber.bare),
    ] {
        if !shell.tris.is_empty() {
            let layer = Layer::new(shell, paint.clone(), Mapping::Fixed);
            model.layers.push(layer);
        }
    }
    let mut bed = Bed::new(params.moss, 2.0 * r, params.seed);
    bed.thickness *= 1.0 + 0.5 * params.decay;
    bed.damp *= 0.4 + bits(line.seed, 3);
    bed.tufts = 1800;
    cover(&mut model, &host, &trunk, &bed, skins);
    let colony = Colony {
        amount: params.fungi,
        radius: r,
        lying: true,
        seed: line.seed ^ 0xF6,
    };
    colony.settle(&mut model, &host, skins);
    Ok(model)
}
