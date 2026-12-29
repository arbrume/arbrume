//! Rocks: a convex block cut by fracture planes, its edges rounded by ice, water or
//! weather, then ledges along its bedding, joints and broken faces.

use arbrume_core::math::DetMath;
use arbrume_core::rng::{Rng, Stream, mix64};
use arbrume_texture::noise::smoothstep;
use glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};

use crate::FloorError;
use crate::levels::{Layer, Levels, Mapping, Model};
use crate::moss::{Bed, cover};
use crate::paint::{STONE_TILE, Skin, Skins};
use crate::shell::Shell;
use arbrume_core::noise3::{bits, cells3, fbm3, vector};

const SHAPE: Stream = Stream::custom(0x62);

/// Shape of a rock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RockKind {
    /// Rounded by a glacier, with a few flattened faces and a scar where a sheet came off.
    #[default]
    Boulder,
    /// Angular, bounded by joints and layered by its bedding.
    Block,
    /// A low outcrop of flat beds, its edge in steps.
    Slab,
    /// Rolled smooth by water.
    Cobble,
}

/// What a rock is made of: its colours and its grain.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Stone {
    /// Pale crystals with black mica.
    Granite,
    /// Tan to rusty sand.
    Sandstone,
    /// Dark, split in scales, with quartz veins.
    Schist,
    /// Pale grey, pitted by rain.
    Limestone,
    /// Close-grained, brown to grey.
    Quartzite,
}

/// Parameters of a rock.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RockParams {
    /// Shape.
    pub kind: RockKind,
    /// What it is made of; that of the kind when absent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stone: Option<Stone>,
    /// Longest horizontal size, in meters, from 0.05 to 6.
    pub size: f32,
    /// How much of it moss covers, in `[0, 1]`.
    pub moss: f32,
    /// Crusts of lichen, in `[0, 1]`, in steps of a quarter.
    pub lichen: f32,
    /// Seed of the shape.
    pub seed: u64,
}

impl Default for RockParams {
    fn default() -> Self {
        Self {
            kind: RockKind::Boulder,
            stone: None,
            size: 1.0,
            moss: 0.4,
            lichen: 0.5,
            seed: 1,
        }
    }
}

impl RockParams {
    /// The stone, that of the kind when none is given.
    #[must_use]
    pub fn stone(&self) -> Stone {
        self.stone.unwrap_or(match self.kind {
            RockKind::Boulder => Stone::Granite,
            RockKind::Block => Stone::Schist,
            RockKind::Slab => Stone::Limestone,
            RockKind::Cobble => Stone::Quartzite,
        })
    }

    /// Checks every field.
    ///
    /// # Errors
    ///
    /// Returns the first field out of its range.
    pub fn validate(&self) -> Result<(), FloorError> {
        crate::check("size", self.size, 0.05, 6.0)?;
        crate::check("moss", self.moss, 0.0, 1.0)?;
        crate::check("lichen", self.lichen, 0.0, 1.0)
    }

    /// The levels made by default: fewer triangles for a small rock.
    #[must_use]
    pub fn levels(&self) -> Levels {
        let factor = (0.25 + 0.75 * self.size).clamp(0.3, 1.0);
        Levels::new(&[6000, 1500, 300]).scaled(factor)
    }
}

/// Beds: their direction, the thickness of one and how far they recede.
#[derive(Debug, Clone, Copy)]
struct Beds {
    up: Vec3,
    thick: f32,
    recede: f32,
}

/// The shape of one rock, in units of half its length.
#[derive(Debug, Clone)]
struct Form {
    half: Vec3,
    /// Faces rounded into each other: outward normal over the distance to the centre.
    faces: Vec<Vec3>,
    /// How sharply they meet: the exponent of the norm they make.
    sharp: f32,
    /// Faces that cut the rounded shape with a fresh edge.
    cuts: Vec<Vec3>,
    beds: Option<Beds>,
    /// Height of the swells, of the broken faces and of the roughness.
    swell: f32,
    broken: f32,
    rough: f32,
    /// Share of the height under the ground.
    sunk: f32,
    size: f32,
    seed: u64,
}

/// A face looking along `normal`, `distance` away in the unit ball.
fn face(normal: Vec3, distance: f32) -> Vec3 {
    normal.normalize_or(Vec3::Y) / distance
}

impl Form {
    fn new(params: &RockParams) -> Self {
        let mut rng = Rng::new(params.seed, params.kind as u32, SHAPE);
        let mut form = match params.kind {
            RockKind::Boulder => Self::boulder(&mut rng),
            RockKind::Block => Self::block(&mut rng),
            RockKind::Slab => Self::slab(&mut rng),
            RockKind::Cobble => Self::cobble(&mut rng),
        };
        form.size = 0.5 * params.size;
        form.seed = mix64(params.seed ^ 0x70CC);
        form
    }

    fn empty(half: Vec3, sharp: f32) -> Self {
        Self {
            half,
            faces: Vec::new(),
            sharp,
            cuts: Vec::new(),
            beds: None,
            swell: 0.0,
            broken: 0.0,
            rough: 0.0,
            sunk: 0.2,
            size: 1.0,
            seed: 0,
        }
    }

    fn boulder(rng: &mut Rng) -> Self {
        let half = Vec3::new(1.0, rng.range(0.62, 0.85), rng.range(0.72, 0.95));
        let mut form = Self::empty(half, 9.0);
        for i in 0..15 {
            // Directions spread over the ball (Fibonacci lattice), shaken.
            let y = 1.0 - (i as f32 + 0.5) / 7.5;
            let (sin, cos) = (i as f32 * 2.4).det_sin_cos();
            let ring = (1.0 - y * y).sqrt();
            let normal = Vec3::new(ring * cos, y, ring * sin) + 0.45 * rng.unit_sphere();
            form.faces.push(face(normal, rng.range(0.78, 1.0)));
        }
        let scar = rng.unit_sphere();
        let scar = Vec3::new(scar.x, 0.35 + 0.4 * rng.f32(), scar.z);
        form.cuts.push(face(scar, rng.range(0.72, 0.80)));
        form.swell = 0.10;
        form.rough = 0.022;
        form.broken = 0.012;
        form.sunk = rng.range(0.16, 0.30);
        form
    }

    /// Two sets of joints and the beds, none quite square to the others, and corners
    /// knocked off.
    fn block(rng: &mut Rng) -> Self {
        let half = Vec3::new(1.0, rng.range(0.55, 0.85), rng.range(0.65, 0.95));
        let mut form = Self::empty(half, 70.0);
        let tilt = |rng: &mut Rng, axis: Vec3| axis + 0.16 * rng.unit_sphere();
        let up = tilt(rng, Vec3::Y).normalize();
        for axis in [Vec3::X, Vec3::Z] {
            let skew = 0.35 * rng.signed() * Vec3::new(axis.z, 0.0, axis.x);
            for sign in [1.0, -1.0] {
                let normal = tilt(rng, sign * (axis + skew));
                form.faces.push(face(normal, rng.range(0.70, 0.86)));
            }
        }
        form.faces.push(face(up, rng.range(0.72, 0.9)));
        form.faces.push(face(-up, 0.9));
        for i in 0..9 {
            let side = |k: i32| if i & k == 0 { 1.0 } else { -1.0 };
            let corner = Vec3::new(side(1), 0.1 + 0.9 * rng.f32(), side(2));
            let normal = corner + 1.1 * rng.unit_sphere();
            form.cuts.push(face(normal, rng.range(0.80, 1.12)));
        }
        form.beds = Some(Beds {
            up,
            thick: rng.range(0.16, 0.30),
            recede: 0.075,
        });
        form.swell = 0.012;
        form.broken = 0.022;
        form.rough = 0.009;
        form.sunk = rng.range(0.15, 0.28);
        form
    }

    fn slab(rng: &mut Rng) -> Self {
        let half = Vec3::new(1.0, rng.range(0.20, 0.30), rng.range(0.6, 0.9));
        let mut form = Self::empty(half, 26.0);
        let up = Vec3::Y + 0.10 * rng.unit_sphere();
        form.faces.push(face(up, 0.8));
        form.faces.push(face(-Vec3::Y, 0.95));
        let sides = 5 + rng.below(3);
        for i in 0..sides {
            let angle = (i as f32 + rng.range(-0.25, 0.25)) / sides as f32 * std::f32::consts::TAU;
            let normal = Vec3::new(angle.det_cos(), rng.range(0.0, 0.3), angle.det_sin());
            form.faces.push(face(normal, rng.range(0.74, 0.92)));
        }
        form.beds = Some(Beds {
            up: up.normalize(),
            thick: rng.range(0.38, 0.55),
            recede: 0.20,
        });
        form.swell = 0.022;
        form.broken = 0.03;
        form.rough = 0.008;
        form.sunk = rng.range(0.10, 0.22);
        form
    }

    fn cobble(rng: &mut Rng) -> Self {
        let half = Vec3::new(1.0, rng.range(0.50, 0.72), rng.range(0.66, 0.9));
        let mut form = Self::empty(half, 3.2);
        for i in 0..10 {
            let y = 1.0 - (i as f32 + 0.5) / 5.0;
            let (sin, cos) = (i as f32 * 2.4).det_sin_cos();
            let ring = (1.0 - y * y).sqrt();
            let normal = Vec3::new(ring * cos, y, ring * sin) + 0.4 * rng.unit_sphere();
            form.faces.push(face(normal, rng.range(0.93, 1.06)));
        }
        form.swell = 0.05;
        form.rough = 0.004;
        form.sunk = rng.range(0.12, 0.35);
        form
    }

    /// Distance from the centre to the faces along `u`, in the unit ball.
    fn reach(&self, u: Vec3) -> f32 {
        let norm = |faces: &[Vec3], sharp: f32| -> f32 {
            let sum: f32 = faces
                .iter()
                .map(|f| f.dot(u).max(0.0).det_powf(sharp))
                .sum();
            sum.det_powf(1.0 / sharp)
        };
        let round = norm(&self.faces, self.sharp).max(0.4);
        let cut = norm(&self.cuts, 90.0);
        (round.det_powf(90.0) + cut.det_powf(90.0)).det_powf(-1.0 / 90.0)
    }

    /// How far the bed at height `h` recedes towards the axis at `angle`, and the depth of
    /// the gap between beds there.
    fn ledge(&self, beds: &Beds, p: Vec3) -> (f32, f32) {
        let wave = 0.10 * fbm3(p * 1.3, 2, self.seed ^ 3);
        let h = p.dot(beds.up) / beds.thick + wave + 100.0;
        let own = |bed: f32| {
            let id = mix64(self.seed ^ (bed as u64) << 8);
            let along = fbm3(p * Vec3::new(1.6, 0.0, 1.6) + bed * 9.7, 3, self.seed ^ 4);
            beds.recede * (0.45 * bits(id, 0) + 1.1 * along)
        };
        let (bed, t) = (h.floor(), h.fract());
        let blend = smoothstep(0.94, 1.0, t);
        let back = own(bed) + (own(bed + 1.0) - own(bed)) * blend;
        let gap = 1.0 - smoothstep(0.0, 0.05, (t - 0.95).abs());
        // Higher beds are worn back farther.
        let worn = beds.recede * 0.5 * (h - 100.0).max(0.0) * beds.thick;
        (
            (back + worn).max(0.0),
            gap * smoothstep(0.3, 0.7, bits(mix64(bed as u64), 16)),
        )
    }

    /// The point of the surface seen from the centre along `u`, in meters.
    fn point(&self, u: Vec3) -> Vec3 {
        let mut p = u * self.reach(u) * self.half;
        if let Some(beds) = &self.beds {
            let (back, gap) = self.ledge(beds, p);
            let flat = p - beds.up * p.dot(beds.up);
            let side = flat.length().max(1e-4);
            let steep = smoothstep(0.35, 0.8, side);
            p -= flat * back;
            p -= flat / side * gap * 0.022 * steep;
        }
        let n = (u / self.half).normalize();
        let swell = fbm3(p * 1.4 + 7.0, 3, self.seed);
        let mut out = self.swell * swell + self.rough * fbm3(p * 7.0, 4, self.seed ^ 1);
        if self.broken > 0.0 {
            // Each patch of a broken face is a small plane of its own tilt.
            let warp = 0.12 * Vec3::new(swell, -swell, swell);
            let chip = cells3(p * 3.1 + warp, self.seed ^ 2);
            let tilt = vector(mix64(chip.id));
            let step = tilt.dot(chip.offset) + 0.4 * (bits(chip.id, 40) - 0.5);
            out += self.broken * step * smoothstep(0.0, 0.06, chip.border);
            let small = cells3(p * 8.0, self.seed ^ 6);
            out += 0.3 * self.broken * vector(mix64(small.id)).dot(small.offset);
        }
        let half = self.half.y;
        let lift = half * (1.0 - 2.0 * self.sunk);
        (p + n * out + Vec3::Y * lift) * self.size
    }

    /// The dense surface, open under the ground, its texture polar around the top.
    fn shell(&self) -> Shell {
        // Past the equator by enough to stay in the ground on a slope.
        let end = 2.45;
        // Every rock shows another place of the texture.
        let shift = Vec2::new(bits(self.seed, 8), bits(self.seed, 24));
        let mut shell = Shell::disc(118, |r, angle| {
            let polar = r * end;
            let (sin, cos) = polar.det_sin_cos();
            let (s, c) = angle.det_sin_cos();
            let p = self.point(Vec3::new(sin * c, cos, sin * s));
            let along = polar * self.size * 0.85;
            (p, Vec2::new(c, s) * along + shift, Vec3::ONE)
        });
        shell.flip();
        shell.shade();
        self.stain(&mut shell);
        shell
    }

    /// Broad colours: weathered edges, dark hollows, damp soil at the foot, and beds that
    /// differ a little.
    fn stain(&self, shell: &mut Shell) {
        let relief = shell.blur(shell.relief(), 1);
        let mean = relief.iter().map(|r| r.abs()).sum::<f32>() / relief.len() as f32;
        for (v, relief) in relief.iter().enumerate() {
            let p = shell.pos[v];
            let q = p / self.size;
            let edge = (relief / (4.0 * mean.max(1e-7))).clamp(-1.0, 1.0);
            let cloud = fbm3(q * 1.1 + 3.0, 4, self.seed ^ 7);
            let hue = fbm3(q * 0.8 - 8.0, 2, self.seed ^ 8);
            let damp = 0.05 + 0.04 * fbm3(p * 9.0, 2, self.seed ^ 9);
            let foot = 1.0 - smoothstep(0.0, damp, p.y);
            let streak = fbm3(q * Vec3::new(5.0, 0.7, 5.0), 3, self.seed ^ 0xA).max(0.0);
            let steep = 1.0 - shell.normal[v].y.abs();
            let mut tone = 0.80 + 0.12 * edge + 0.22 * cloud - 0.35 * streak * steep;
            if let Some(beds) = &self.beds {
                let bed = (q.dot(beds.up) / beds.thick + 100.0).floor();
                tone += 0.12 * (bits(mix64(self.seed ^ bed as u64), 8) - 0.5);
            }
            let color = tone * Vec3::new(1.0 + 0.06 * hue, 1.0, 1.0 - 0.08 * hue);
            let soil = Vec3::new(0.50, 0.42, 0.33);
            shell.tint[v] = color.lerp(color * soil, foot).clamp(Vec3::ZERO, Vec3::ONE);
        }
    }
}

/// The surfaces of a rock.
pub fn model(params: &RockParams, skins: &Skins) -> Model {
    let shell = Form::new(params).shell();
    let mut model = Model::default();
    let bed = Bed::new(params.moss, params.size, params.seed);
    let lichen = (params.lichen * 4.0).round() as u8;
    let material = skins.get(Skin::Stone(params.stone(), lichen));
    let mapping = Mapping::Relaxed {
        tile: [STONE_TILE; 2],
    };
    model.layers.push(Layer::new(shell, material, mapping));
    let host = model.layers[0].shell.clone();
    cover(&mut model, &host, &[0], &bed, skins);
    model
}
