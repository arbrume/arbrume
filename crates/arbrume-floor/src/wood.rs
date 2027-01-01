//! What stumps and fallen trunks share: ends sawn or snapped, bark that comes off the
//! wood, stems swept along a line, and the colours of decay.

use std::sync::Arc;

use arbrume_core::math::DetMath;
use arbrume_core::rng::{Rng, Stream, mix64};
use arbrume_core::species::Species;
use arbrume_texture::noise::smoothstep;
use glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};

use crate::FloorError;
use crate::levels::{Layer, Mapping, Model};
use crate::paint::{Paint, Skin, Skins, WOOD_TILE};
use crate::shell::Shell;
use arbrume_core::noise3::{Cell3, bits, cells3, fbm3};

const SHARDS: Stream = Stream::custom(0x63);

/// How a trunk was parted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Cut {
    /// Cut by a saw: rings and cracks.
    #[default]
    Sawn,
    /// Broken by the wind: splinters.
    Snapped,
}

/// The materials of one trunk.
#[derive(Debug, Clone)]
pub struct Timber {
    pub bark: Arc<Paint>,
    pub bare: Arc<Paint>,
    pub cut: Arc<Paint>,
    /// Size of a tile of the bark, around and along, in meters.
    pub bark_tile: [f32; 2],
}

impl Timber {
    pub fn new(species: &Species, skins: &Skins) -> Result<Self, FloorError> {
        Ok(Self {
            bark: skins.bark(species)?,
            bare: skins.get(Skin::Grain),
            cut: skins.get(Skin::Rings),
            bark_tile: species.bark.texture_size,
        })
    }

    /// Length around a trunk of radius `radius` that holds whole tiles of bark.
    pub fn period(&self, radius: f32) -> f32 {
        let around = std::f32::consts::TAU * radius / self.bark_tile[0];
        around.round().max(1.0) * self.bark_tile[0]
    }
}

/// Colour factor of wood without bark after `decay` in `[0, 1]`: pale, then grey, then
/// brown and dark.
pub fn aged(decay: f32) -> Vec3 {
    let grey = Vec3::new(0.50, 0.51, 0.54);
    let rotten = Vec3::new(0.34, 0.24, 0.18);
    if decay < 0.4 {
        Vec3::splat(0.96).lerp(grey, decay / 0.4)
    } else {
        grey.lerp(rotten, (decay - 0.4) / 0.6)
    }
}

/// The end of a trunk, in a frame of its own.
#[derive(Debug, Clone, Copy)]
pub struct End {
    pub center: Vec3,
    /// Axes of the plane of the cut.
    pub right: Vec3,
    pub up: Vec3,
    /// Out of the wood.
    pub out: Vec3,
    pub radius: f32,
    pub cut: Cut,
    pub decay: f32,
    /// Shows the notch and the hinge of a felled tree.
    pub felled: bool,
    /// Rings of vertices of the dense surface.
    pub rings: usize,
    pub seed: u64,
}

impl End {
    /// How far the surface stands out of the plane at `q`, in meters.
    pub fn height(&self, q: Vec2) -> f32 {
        let p = q / self.radius;
        let flat = Vec3::new(p.x, 0.0, p.y);
        let turn = bits(self.seed, 5) * std::f32::consts::TAU;
        let side = p.dot(Vec2::new(turn.det_cos(), turn.det_sin()));
        let rough = fbm3(flat * 3.0, 4, self.seed);
        let rot = self.decay * self.decay;
        // The heart rots first and leaves a bowl.
        let bowl = rot * 0.55 * (1.0 - smoothstep(0.2, 0.9, p.length() + 0.25 * rough));
        let height = match self.cut {
            Cut::Sawn => {
                let worn = (0.02 + 0.22 * rot) * rough - bowl;
                worn + if self.felled {
                    felling(side, flat, self.seed)
                } else {
                    0.02 * side
                }
            }
            Cut::Snapped => {
                // Slabs parted along the fibres, each with a slanting top, and a few spikes.
                let warp = Vec3::new(rough, 0.0, -rough) * 0.25;
                let big = cells3(flat * 3.6 + warp, self.seed ^ 1);
                let small = cells3(flat * 9.0 + warp, self.seed ^ 2);
                let slab = |cell: Cell3| {
                    let lean = Vec3::new(bits(cell.id, 9) - 0.5, 0.0, bits(cell.id, 17) - 0.5);
                    bits(cell.id, 3).det_powf(1.6) + 1.7 * lean.dot(cell.offset)
                };
                let spike = (1.0 - 1.5 * small.near).max(0.0) * bits(small.id, 25);
                let peak = 0.75 * slab(big) + 0.42 * slab(small) + 0.30 * spike;
                let long = 0.35 + 0.75 * smoothstep(-0.4, 0.9, side + 0.5 * rough);
                (0.40 * side + 0.95 * long * peak) * (1.0 - 0.5 * rot) - bowl
            }
        };
        height * self.radius
    }

    /// The point of the end over `q`.
    pub fn at(&self, q: Vec2) -> Vec3 {
        self.center + self.right * q.x + self.up * q.y + self.out * self.height(q)
    }

    /// The surface of the end: `reach` gives the radius of the rim by angle, `full` that
    /// with the bark on.
    pub fn cap(&self, reach: impl Fn(f32) -> f32, full: impl Fn(f32) -> f32) -> Shell {
        let turn = bits(self.seed, 21) * std::f32::consts::TAU;
        // The last rings hang inside the wood, so that no gap opens at the rim.
        let rings = self.rings + 2;
        let flat = self.rings as f32 / rings as f32;
        let mut shell = Shell::disc(rings, |r, angle| {
            let (sin, cos) = angle.det_sin_cos();
            let hang = ((r - flat) / (1.0 - flat)).max(0.0);
            let r = (r / flat).min(1.0);
            let q = Vec2::new(cos, sin) * (r * reach(angle));
            let height = self.height(q);
            let uv = match self.cut {
                Cut::Sawn => {
                    let (sin, cos) = (angle + turn).det_sin_cos();
                    Vec2::splat(0.5) + 0.496 * q.length() / full(angle) * Vec2::new(cos, sin)
                }
                Cut::Snapped => {
                    Vec2::new(q.x + 0.6 * q.y, height + 0.3 * (q.y - 0.6 * q.x)) / WOOD_TILE
                }
            };
            let drop = self.out * (0.30 * hang * self.radius);
            let at = self.center
                + (self.right * q.x + self.up * q.y) * (1.0 - 0.08 * hang)
                + self.out * height;
            let stain = fbm3(Vec3::new(q.x, q.y, 0.0) * 9.0, 3, self.seed ^ 3);
            let deep = smoothstep(-0.3, 0.1, height / self.radius);
            let own = aged((self.decay + 0.25 * stain * self.decay.sqrt()).clamp(0.0, 1.0));
            (
                at - drop,
                uv,
                own * (0.62 + 0.38 * deep) * (1.0 - 0.5 * hang),
            )
        });
        shell.shade();
        let facing: f32 = shell.normal.iter().map(|n| n.dot(self.out)).sum();
        if facing < 0.0 {
            shell.flip();
            shell.shade();
        }
        shell
    }

    /// Long splinters standing on a snapped end.
    pub fn shards(&self, reach: impl Fn(f32) -> f32) -> Shell {
        let mut rng = Rng::new(self.seed, 0, SHARDS);
        let mut shell = Shell::default();
        for _ in 0..22 {
            let angle = rng.angle();
            let (sin, cos) = angle.det_sin_cos();
            let away = Vec2::new(cos, sin);
            let q = away * (reach(angle) * rng.range(0.25, 1.0).sqrt() * 0.94);
            let foot = self.at(q) - self.out * (0.12 * self.radius);
            let radial = self.right * cos + self.up * sin;
            let around = self.up * cos - self.right * sin;
            let half = self.radius * rng.range(0.022, 0.06);
            let tall = self.radius * rng.range(0.25, 0.8) * (1.0 - 0.4 * self.decay);
            let lean = 0.22 * (rng.signed() * around + rng.f32() * radial);
            let tip = foot + (self.out + lean) * (tall + 0.12 * self.radius);
            let tint = aged((self.decay + 0.2 * rng.signed()).clamp(0.0, 1.0));
            let mut ring = [0; 4];
            for (k, (along, across)) in [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)]
                .into_iter()
                .enumerate()
            {
                let at = foot + around * (along * half) + radial * (across * half * 0.45);
                let uv = Vec2::new(q.x + along * half, 0.0) / WOOD_TILE;
                ring[k] = shell.push(at, uv, tint * 0.8);
            }
            let top = shell.push(tip, Vec2::new(q.x, tall) / WOOD_TILE, tint);
            for k in 0..4 {
                shell.tris.push([ring[k], ring[(k + 1) % 4], top]);
            }
        }
        shell.shade();
        let mean: Vec3 = self.center;
        let outward = |t: &[u32; 3]| {
            let [a, b, c] = t.map(|v| shell.pos[v as usize]);
            (b - a).cross(c - a).dot((a + b + c) / 3.0 - mean)
        };
        if shell.tris.iter().map(outward).sum::<f32>() < 0.0 {
            shell.flip();
            shell.shade();
        }
        shell
    }

    /// Radius of the rim by angle, through the places `ring` of the side of the trunk.
    pub fn rim(&self, ring: &[Vec3]) -> impl Fn(f32) -> f32 + use<> {
        let mut known: Vec<(f32, f32)> = ring
            .iter()
            .map(|p| {
                let away = *p - self.center;
                let q = Vec2::new(away.dot(self.right), away.dot(self.up));
                (
                    q.y.det_atan2(q.x).rem_euclid(std::f32::consts::TAU),
                    q.length(),
                )
            })
            .collect();
        known.sort_by(|a, b| a.0.total_cmp(&b.0));
        move |angle| {
            let angle = angle.rem_euclid(std::f32::consts::TAU);
            let next = known.partition_point(|k| k.0 <= angle);
            let (low, high) = (
                known[(next + known.len() - 1) % known.len()],
                known[next % known.len()],
            );
            let span = (high.0 - low.0).rem_euclid(std::f32::consts::TAU);
            let part = (angle - low.0).rem_euclid(std::f32::consts::TAU) / span.max(1e-6);
            low.1 + (high.1 - low.1) * part.min(1.0)
        }
    }

    /// Adds the end to `model`.
    pub fn add(
        &self,
        model: &mut Model,
        timber: &Timber,
        reach: impl Fn(f32) -> f32,
        full: impl Fn(f32) -> f32,
    ) {
        let mut shell = self.cap(&reach, full);
        let paint = match self.cut {
            Cut::Sawn => timber.cut.clone(),
            Cut::Snapped => {
                shell.append(&self.shards(&reach));
                timber.bare.clone()
            }
        };
        model.layers.push(Layer::new(shell, paint, Mapping::Fixed));
    }
}

/// The steps left by felling: the level back cut, the torn hinge, and the notch sloping
/// down on the side the tree fell to.
fn felling(side: f32, flat: Vec3, seed: u64) -> f32 {
    let hinge = smoothstep(0.24, 0.27, side) * (1.0 - smoothstep(0.38, 0.41, side));
    let notch = smoothstep(0.38, 0.42, side);
    let fibre = cells3(flat * 15.0, seed ^ 7);
    let torn = 0.03 + 0.17 * bits(fibre.id, 0).det_powi(2) * (1.1 - fibre.near);
    hinge * torn - notch * (0.07 + 0.30 * (side - 0.4))
}

/// The bark and the bare wood of a trunk whose outside is `outer`, and the surface seen
/// where one or the other lies on top.
///
/// `lost` is how far the bark is gone at each vertex, from 0 to 1; where it is gone the
/// surface is `thick` meters farther in.
pub fn peel(
    model: &mut Model,
    outer: &Shell,
    lost: &[f32],
    thick: f32,
    (timber, decay): (&Timber, f32),
) -> Shell {
    let inside = |depth: &dyn Fn(usize) -> f32| {
        let mut shell = outer.clone();
        for (v, p) in shell.pos.iter_mut().enumerate() {
            *p -= outer.normal[v] * depth(v);
        }
        shell.shade();
        shell
    };
    let mut bark = inside(&|v| thick * 1.6 * lost[v]);
    bark.tris
        .retain(|t| t.iter().any(|v| lost[*v as usize] < 0.95));
    let mapping = Mapping::Relaxed {
        tile: timber.bark_tile,
    };
    let mut layer = Layer::new(bark, timber.bark.clone(), mapping);
    layer.weight = 1.2;
    model.layers.push(layer);
    let mut bare = inside(&|_| thick);
    bare.tris
        .retain(|t| t.iter().any(|v| lost[*v as usize] > 0.3));
    if !bare.tris.is_empty() {
        for (v, tint) in bare.tint.iter_mut().enumerate() {
            let p = outer.pos[v];
            let stain = fbm3(p * 4.0, 4, 0x57);
            // Fresh wounds are pale, old ones as grey or rotten as the trunk.
            *tint = aged((0.25 + 0.75 * decay + 0.3 * stain).clamp(0.0, 1.0));
        }
        let mapping = Mapping::Relaxed {
            tile: [WOOD_TILE; 2],
        };
        let mut layer = Layer::new(bare, timber.bare.clone(), mapping);
        layer.weight = 0.8;
        model.layers.push(layer);
    }
    inside(&|v| thick * smoothstep(0.35, 0.65, lost[v]))
}

/// How far the bark is gone at `p` of a trunk of radius `radius`, a random `shade` of the
/// places kept longer.
pub fn bark_loss(p: Vec3, radius: f32, decay: f32, bias: f32, seed: u64) -> f32 {
    let q = p / radius.max(0.05);
    let sheet = fbm3(q * 0.9, 3, mix64(seed ^ 0xBA));
    let edge = fbm3(q * 4.5, 3, mix64(seed ^ 0xBB));
    let wish = 1.25 * decay - 0.62 + bias + 0.55 * sheet + 0.12 * edge;
    smoothstep(-0.02, 0.06, wish)
}

/// A thin stem along `line` (points and radii), of `columns` faces. Its texture, of tiles of
/// `tile` meters, runs along it and is mirrored halfway around, which leaves no seam.
pub fn sweep(line: &[(Vec3, f32)], columns: usize, tile: [f32; 2], tint: Vec3, seed: u64) -> Shell {
    let mut frames = Vec::with_capacity(line.len());
    let mut side = None::<Vec3>;
    let mut length = 0.0;
    for i in 0..line.len() {
        let (before, after) = (
            line[i.saturating_sub(1)].0,
            line[(i + 1).min(line.len() - 1)].0,
        );
        let along = (after - before).normalize_or(Vec3::Y);
        let right = side
            .map_or_else(|| along.any_orthonormal_vector(), |s| s.reject_from(along))
            .normalize_or(Vec3::X);
        side = Some(right);
        length += line[i].0.distance(line[i.saturating_sub(1)].0);
        frames.push((right, along.cross(right), length));
    }
    let mut shell = Shell::tube(line.len() - 1, columns, |i, j| {
        let (right, up, length) = frames[i];
        let turn = j as f32 / columns as f32;
        let (sin, cos) = (turn * std::f32::consts::TAU).det_sin_cos();
        let out = right * cos + up * sin;
        let (center, radius) = line[i];
        let lumps = 1.0 + 0.16 * fbm3((center + out * radius) / line[0].1 * 1.5, 3, seed);
        let half = 1.0 - (2.0 * turn - 1.0).abs();
        let uv = Vec2::new(half * std::f32::consts::PI * line[0].1, length) / Vec2::from(tile);
        (center + out * radius * lumps, uv, tint)
    });
    shell.shade();
    shell
}
