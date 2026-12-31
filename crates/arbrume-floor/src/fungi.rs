//! Mushrooms with a cap and a stem, in groups of all ages, and brackets growing out of
//! wood.

use arbrume_core::math::DetMath;
use arbrume_core::rng::{Rng, Stream, mix64};
use arbrume_texture::noise::smoothstep;
use glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};

use crate::FloorError;
use crate::levels::{COARSE, Layer, Levels, Mapping, Model};
use crate::paint::{Skin, Skins, cap_uv, stem_uv, under_uv};
use crate::shell::Shell;
use arbrume_core::noise3::fbm3;

const GROUP: Stream = Stream::custom(0x68);
const BODY: Stream = Stream::custom(0x69);
const COLONY: Stream = Stream::custom(0x6A);

/// Mushrooms that stand on a stem.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MushroomKind {
    /// A brown bolete with a thick stem and pores (*Boletus edulis*).
    #[default]
    Bolete,
    /// The fly agaric, red with white warts (*Amanita muscaria*).
    FlyAgaric,
    /// The chanterelle, a yellow funnel with ridges (*Cantharellus cibarius*).
    Chanterelle,
    /// Honey fungus, in dense clusters on wood (*Armillaria*).
    Honey,
    /// Small bonnets on thin stems, in clusters on wood (*Mycena*).
    Bonnet,
}

/// Mushrooms that grow as shelves out of wood.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BracketKind {
    /// The tinder fungus, a grey hoof (*Fomes fomentarius*).
    #[default]
    Tinder,
    /// Turkey tail, thin banded fans in tiers (*Trametes versicolor*).
    TurkeyTail,
}

/// Every kind, for the textures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Fungus {
    Bolete,
    FlyAgaric,
    Chanterelle,
    Honey,
    Bonnet,
    Tinder,
    TurkeyTail,
}

impl From<MushroomKind> for Fungus {
    fn from(kind: MushroomKind) -> Self {
        match kind {
            MushroomKind::Bolete => Self::Bolete,
            MushroomKind::FlyAgaric => Self::FlyAgaric,
            MushroomKind::Chanterelle => Self::Chanterelle,
            MushroomKind::Honey => Self::Honey,
            MushroomKind::Bonnet => Self::Bonnet,
        }
    }
}

impl From<BracketKind> for Fungus {
    fn from(kind: BracketKind) -> Self {
        match kind {
            BracketKind::Tinder => Self::Tinder,
            BracketKind::TurkeyTail => Self::TurkeyTail,
        }
    }
}

impl Fungus {
    /// Radius of a full-grown cap, in meters, chosen by eye within what field guides give.
    pub fn radius(self) -> f32 {
        match self {
            Self::Bolete => 0.065,
            Self::FlyAgaric => 0.062,
            Self::Chanterelle => 0.032,
            Self::Honey => 0.030,
            Self::Bonnet => 0.013,
            Self::Tinder => 0.095,
            Self::TurkeyTail => 0.045,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Bolete => "bolete",
            Self::FlyAgaric => "fly_agaric",
            Self::Chanterelle => "chanterelle",
            Self::Honey => "honey_fungus",
            Self::Bonnet => "bonnet",
            Self::Tinder => "tinder_fungus",
            Self::TurkeyTail => "turkey_tail",
        }
    }
}

/// Parameters of a group of mushrooms standing on the ground.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MushroomParams {
    /// Kind.
    pub kind: MushroomKind,
    /// Number of mushrooms, from 1 to 60; when absent, drawn by lot around what is usual
    /// for the kind.
    pub count: Option<u32>,
    /// Size over that of the kind, from 0.3 to 3.
    pub size: f32,
    /// Age of the oldest, from buttons at 0 to spread caps at 1.
    pub age: f32,
    /// Seed of the group.
    pub seed: u64,
}

impl Default for MushroomParams {
    fn default() -> Self {
        Self {
            kind: MushroomKind::Bolete,
            count: None,
            size: 1.0,
            age: 0.9,
            seed: 1,
        }
    }
}

impl MushroomParams {
    /// Checks every field.
    ///
    /// # Errors
    ///
    /// Returns the first field out of its range.
    pub fn validate(&self) -> Result<(), FloorError> {
        crate::check("count", self.count.unwrap_or(1) as f32, 1.0, 60.0)?;
        crate::check("size", self.size, 0.3, 3.0)?;
        crate::check("age", self.age, 0.0, 1.0)
    }

    /// The levels made by default: more triangles for the kinds that grow in clusters.
    #[must_use]
    pub fn levels(&self) -> Levels {
        let crowd = self.build().usual[1] as f32;
        let count = self.count.map_or(crowd, |c| c as f32);
        Levels::new(&[4000, 1000, 200]).scaled((count / 7.0).sqrt().clamp(0.4, 1.8))
    }

    fn build(&self) -> Build {
        Build::of(self.kind)
    }
}

/// Parameters of brackets on the trunk of a standing tree: the trunk is a cylinder around
/// the y axis, the brackets grow on its side towards +z.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BracketParams {
    /// Kind.
    pub kind: BracketKind,
    /// Radius of the trunk, in meters, from 0.03 to 2.
    pub trunk: f32,
    /// Number of brackets, from 1 to 80.
    pub count: u32,
    /// Height above `y = 0` over which they spread, in meters, from 0 to 4.
    pub spread: f32,
    /// Size over that of the kind, from 0.3 to 3.
    pub size: f32,
    /// Seed of the group.
    pub seed: u64,
}

impl Default for BracketParams {
    fn default() -> Self {
        Self {
            kind: BracketKind::Tinder,
            trunk: 0.2,
            count: 3,
            spread: 0.6,
            size: 1.0,
            seed: 1,
        }
    }
}

impl BracketParams {
    /// Checks every field.
    ///
    /// # Errors
    ///
    /// Returns the first field out of its range.
    pub fn validate(&self) -> Result<(), FloorError> {
        crate::check("trunk", self.trunk, 0.03, 2.0)?;
        crate::check("count", self.count as f32, 1.0, 80.0)?;
        crate::check("spread", self.spread, 0.0, 4.0)?;
        crate::check("size", self.size, 0.3, 3.0)
    }

    /// The levels made by default.
    #[must_use]
    pub fn levels(&self) -> Levels {
        let factor = (self.count as f32 / 10.0).sqrt().clamp(0.4, 1.8);
        Levels::new(&[4000, 1000, 200]).scaled(factor)
    }
}

/// Proportions of a kind; lengths in radii of the full-grown cap, pairs young and old.
#[derive(Debug, Clone, Copy)]
struct Build {
    /// Height of the stem.
    height: f32,
    /// Radius of the stem under the cap.
    stem: f32,
    /// How much wider the foot is, young and old.
    foot: [f32; 2],
    /// Height of the dome over the radius of the cap.
    dome: [f32; 2],
    /// Angle from the top of the dome at which the cap ends, in degrees.
    turn: [f32; 2],
    /// Depth of the funnel; 0 for a domed cap.
    funnel: f32,
    /// How far the underside bulges down.
    bulge: f32,
    /// Waves of the rim.
    wave: f32,
    /// Width of the ring around the stem, over the radius of the stem.
    ring: f32,
    /// Fewest and most mushrooms of a group.
    usual: [u32; 2],
    /// Whether they grow from one foot.
    tuft: bool,
}

impl Build {
    fn of(kind: MushroomKind) -> Self {
        let base = Self {
            height: 1.5,
            stem: 0.16,
            foot: [0.6, 0.3],
            dome: [0.95, 0.4],
            turn: [118.0, 88.0],
            funnel: 0.0,
            bulge: 0.0,
            wave: 0.04,
            ring: 0.0,
            usual: [3, 7],
            tuft: false,
        };
        match kind {
            MushroomKind::Bolete => Self {
                height: 1.25,
                stem: 0.27,
                foot: [1.1, 0.55],
                dome: [0.85, 0.52],
                turn: [112.0, 98.0],
                bulge: 0.12,
                wave: 0.05,
                usual: [2, 5],
                ..base
            },
            MushroomKind::FlyAgaric => Self {
                height: 2.1,
                stem: 0.135,
                foot: [1.4, 0.9],
                dome: [1.0, 0.26],
                turn: [125.0, 84.0],
                ring: 0.85,
                usual: [3, 7],
                ..base
            },
            MushroomKind::Chanterelle => Self {
                height: 1.15,
                stem: 0.24,
                foot: [-0.2, -0.35],
                dome: [0.35, 0.10],
                funnel: 0.55,
                wave: 0.22,
                usual: [6, 13],
                ..base
            },
            MushroomKind::Honey => Self {
                height: 2.9,
                stem: 0.12,
                foot: [0.5, 0.3],
                dome: [0.95, 0.36],
                turn: [115.0, 86.0],
                ring: 0.7,
                wave: 0.07,
                usual: [14, 26],
                tuft: true,
                ..base
            },
            MushroomKind::Bonnet => Self {
                height: 3.8,
                stem: 0.075,
                foot: [0.1, 0.2],
                dome: [1.35, 0.85],
                turn: [100.0, 82.0],
                wave: 0.03,
                usual: [12, 24],
                tuft: true,
                ..base
            },
        }
    }
}

/// One mushroom of a group.
#[derive(Debug, Clone, Copy)]
struct Body {
    foot: Vec3,
    /// Direction it leans to and how far, over its height.
    lean: Vec3,
    /// Radius of the cap when full-grown, in meters.
    radius: f32,
    age: f32,
    columns: usize,
    seed: u64,
}

/// A surface of revolution made of the cap, its underside and maybe a stem, each with its
/// place in the image.
#[derive(Debug, Default)]
struct Turned {
    shell: Shell,
    /// Vertices of the last row, for the next part to join on.
    last: Vec<u32>,
}

impl Turned {
    /// Adds `rows` rows of `columns` vertices joined on what is there. A row whose places
    /// fall together, marked by `point`, is one vertex; `seam` repeats the first column.
    fn add(
        &mut self,
        (rows, columns): (usize, usize),
        (point, seam): (Option<usize>, bool),
        at: impl Fn(usize, usize) -> (Vec3, Vec2, Vec3),
    ) {
        let mut before: Option<Vec<u32>> = None;
        for i in 0..rows {
            let mut row: Vec<u32> = Vec::with_capacity(columns + 1);
            for j in 0..=columns {
                if (j > 0 && point == Some(i)) || (j == columns && !seam) {
                    row.push(row[0]);
                    continue;
                }
                let (mut pos, uv, tint) = at(i, j);
                let join = (i == 0).then(|| self.last.get(j)).flatten().copied();
                let join = join.map(|v| self.shell.weld[v as usize]);
                let join =
                    join.or_else(|| (j == columns).then(|| self.shell.weld[row[0] as usize]));
                if let Some(place) = join {
                    pos = self.shell.pos[place as usize];
                }
                let v = self.shell.push(pos, uv, tint);
                if let Some(place) = join {
                    self.shell.weld[v as usize] = place;
                }
                row.push(v);
            }
            if let Some(up) = before {
                for j in 0..columns {
                    self.shell.quad([up[j], up[j + 1], row[j + 1], row[j]]);
                }
            }
            before = Some(row);
        }
        self.last = before.unwrap_or_default();
    }

    fn finish(mut self) -> Shell {
        self.shell
            .tris
            .retain(|t| t[0] != t[1] && t[1] != t[2] && t[0] != t[2]);
        self.shell.orient();
        self.shell.shade();
        self.shell
    }
}

/// The value between those of the young and the old.
fn aged([young, old]: [f32; 2], age: f32) -> f32 {
    young + (old - young) * age
}

/// Profile of a cap from its middle to its rim, then of its underside to the stem: radius
/// and height in radii of the cap.
fn profile(build: &Build, age: f32, stem: f32) -> (Vec<Vec2>, Vec<Vec2>) {
    let (over, below) = (14, 8);
    let dome = aged(build.dome, age);
    if build.funnel > 0.0 {
        let deep = build.funnel * smoothstep(0.15, 0.9, age);
        let top: Vec<Vec2> = (0..=over)
            .map(|i| {
                let r = i as f32 / over as f32;
                // The rim of a young one is still rolled in.
                let lip = dome * smoothstep(0.72, 1.0, r);
                Vec2::new(
                    r,
                    deep * (r.det_powf(1.3) - 1.0) + dome * 0.4 * (1.0 - r * r) - lip,
                )
            })
            .collect();
        let rim = top[over];
        let low = -deep - 0.55;
        let under = (0..=below)
            .map(|i| {
                let u = i as f32 / below as f32;
                let r = stem + (1.0 - stem) * (1.0 - u).det_powf(1.5);
                Vec2::new(
                    r,
                    rim.y + (low - rim.y) * u.det_powf(0.85) - 0.02 * (1.0 - u),
                )
            })
            .collect();
        return (top, under);
    }
    let end = aged(build.turn, age).to_radians();
    let top: Vec<Vec2> = (0..=over)
        .map(|i| {
            let (sin, cos) = (end * i as f32 / over as f32).det_sin_cos();
            Vec2::new(sin, dome * cos)
        })
        .collect();
    let rim = top[over];
    // The gills run up to the flesh of the cap, pores bulge down when old.
    let inner = rim.y + (0.35 * dome + 0.10) * (0.4 + 0.6 * age);
    let under = (0..=below)
        .map(|i| {
            let u = i as f32 / below as f32;
            let bow = (u * std::f32::consts::PI).det_sin();
            let y = rim.y + (inner - rim.y) * u.det_powf(0.8) - (build.bulge * (0.3 + age)) * bow;
            Vec2::new(rim.x + (stem - rim.x) * u, y)
        })
        .collect();
    (top, under)
}

/// Rows of the stem from the cap to the foot: way down and radius over that at the top.
fn stem_rows(build: &Build, age: f32) -> Vec<Vec2> {
    let foot = aged(build.foot, age);
    let wide = |t: f32| 1.0 + foot * smoothstep(0.25, 0.95, t) - 0.35 * smoothstep(0.95, 1.0, t);
    let mut out = vec![Vec2::new(0.0, 1.0), Vec2::new(0.12, wide(0.12))];
    if build.ring > 0.0 && age > 0.45 {
        let ring = 1.0 + build.ring;
        for (t, r) in [
            (0.22, 1.0),
            (0.25, 0.65 * ring),
            (0.33, ring),
            (0.335, 0.93 * ring),
        ] {
            out.push(Vec2::new(t, r.max(wide(t))));
        }
        out.push(Vec2::new(0.26, 1.02));
    }
    out.extend([0.4, 0.52, 0.64, 0.74, 0.82, 0.90, 1.0].map(|t| Vec2::new(t, wide(t))));
    out
}

/// A mushroom with its stem.
fn mushroom(kind: MushroomKind, body: &Body) -> Shell {
    let build = Build::of(kind);
    let mut rng = Rng::new(body.seed, 0, BODY);
    let Body { radius, age, .. } = *body;
    // A button has a cap little wider than its stem.
    let cap = radius * (0.32 + 0.68 * age.det_powf(0.9));
    let thick = (radius * build.stem * (0.62 + 0.38 * age)) / cap;
    let height = radius * build.height * (0.35 + 0.65 * age.det_powf(0.7)) * rng.range(0.85, 1.15);
    let top = body.foot + Vec3::Y * height + body.lean * height;
    // Caps right themselves, but for a small tilt.
    let tilt = 0.45 * body.lean + 0.13 * rng.unit_sphere();
    let axis = (Vec3::Y + tilt).normalize();
    let right = Vec3::X.reject_from(axis).normalize();
    let ahead = right.cross(axis);
    let (over, under) = profile(&build, age, thick);
    let inner = under[under.len() - 1];
    let lobes = [rng.angle(), rng.angle(), rng.angle()];
    let edge = build.wave * (0.3 + 0.7 * age);
    let place = |p: Vec2, angle: f32| {
        let (sin, cos) = angle.det_sin_cos();
        let far = p.x * p.x;
        let wave = 0.55 * (2.0 * angle + lobes[0]).det_sin()
            + 0.5 * (3.0 * angle + lobes[1]).det_sin()
            + 0.4 * (5.0 * angle + lobes[2]).det_sin();
        let wide = p.x * (1.0 + 0.8 * edge * far * (3.0 * angle + lobes[2]).det_cos());
        let up = p.y - inner.y + edge * wave * far;
        top + ((right * cos + ahead * sin) * wide + axis * up) * cap
    };
    let columns = body.columns;
    let turn = |j: usize| j as f32 / columns as f32;
    let angle = |j: usize| turn(j) * std::f32::consts::TAU;
    // Lots of colour from one to the next, and old caps fade.
    let hue = Vec3::new(1.0, rng.range(0.90, 1.0), rng.range(0.82, 1.0));
    let tint = hue * rng.range(0.78, 0.96) * (1.0 - 0.10 * age);
    let mut out = Turned::default();
    let last = (over.len() - 1) as f32;
    out.add((over.len(), columns), (Some(0), false), |i, j| {
        let uv = cap_uv(i as f32 / last, angle(j));
        (place(over[i], angle(j)), uv, tint)
    });
    let rim = under[0].x;
    out.add((under.len(), columns), (None, false), |i, j| {
        let r = (under[i].x / rim).min(1.0);
        (place(under[i], angle(j)), under_uv(r, angle(j)), tint)
    });
    let rows = stem_rows(&build, age);
    let deep = 0.018_f32.max(0.12 * height);
    let base = body.foot - Vec3::Y * deep;
    // Leaves the ground upright and bends into the lean.
    let knee = body.foot + Vec3::Y * (0.5 * height) + body.lean * (0.75 * height);
    let share = height / (height + deep);
    out.add((rows.len(), columns), (None, true), |i, j| {
        let Vec2 { x: t, y: wide } = rows[i];
        let along = (t / share).min(1.0);
        let (one, two) = (top.lerp(knee, along), knee.lerp(body.foot, along));
        let mut center = one.lerp(two, along);
        if t > share {
            center = body.foot.lerp(base, (t - share) / (1.0 - share));
        }
        let (sin, cos) = angle(j).det_sin_cos();
        let out = right.lerp(Vec3::X, t) * cos + ahead.lerp(Vec3::Z, t) * sin;
        let ragged = 1.0 + 0.10 * fbm3((center + out * cap) / cap * 2.0, 2, body.seed);
        let pos = center + out * (thick * cap * wide * ragged);
        (pos, stem_uv(turn(j), t), tint)
    });
    out.finish()
}

/// Where a bracket grows.
#[derive(Debug, Clone, Copy)]
struct Ledge {
    at: Vec3,
    /// Out of the wood, level.
    out: Vec3,
    radius: f32,
    seed: u64,
}

/// A bracket: a whole disc whose back is pressed into the wood.
fn bracket(kind: BracketKind, ledge: &Ledge) -> Shell {
    let mut rng = Rng::new(ledge.seed, 0, BODY);
    let hoof = kind == BracketKind::Tinder;
    let tilt = if hoof { 0.0 } else { rng.range(-0.25, 0.2) };
    let axis =
        (Vec3::Y - ledge.out * tilt + 0.10 * rng.signed() * ledge.out.cross(Vec3::Y)).normalize();
    let out = ledge.out.reject_from(axis).normalize();
    let side = out.cross(axis);
    let lobes = [rng.angle(), rng.angle(), rng.angle()];
    let (tall, thin) = if hoof {
        (rng.range(0.55, 0.95), 0.0)
    } else {
        (0.10, 0.030)
    };
    let edge = if hoof { 0.03 } else { 0.11 };
    let place = |r: f32, y: f32, angle: f32| {
        let (sin, cos) = angle.det_sin_cos();
        let wave = (3.0 * angle + lobes[0]).det_sin() + 0.7 * (5.0 * angle + lobes[1]).det_sin();
        let wide = r * (1.0 + 0.8 * edge * r * (4.0 * angle + lobes[2]).det_cos());
        let ahead = if cos > 0.0 { cos } else { 0.35 * cos };
        let flat = out * (ahead * wide) + side * (sin * wide * 1.15);
        ledge.at + (flat + axis * (y + edge * wave * r * r)) * ledge.radius
    };
    let columns = if hoof { 30 } else { 22 };
    let angle = |j: usize| j as f32 / columns as f32 * std::f32::consts::TAU;
    let tint = Vec3::new(1.0, rng.range(0.90, 1.0), rng.range(0.80, 1.0)) * rng.range(0.85, 1.0);
    let rows = if hoof { 20 } else { 9 };
    let mut body = Turned::default();
    body.add((rows + 1, columns), (Some(0), false), |i, j| {
        let r = i as f32 / rows as f32;
        // Each year adds a ridge at the lower edge of the hoof.
        let ridge = if hoof {
            0.028 * (r * 7.5 * std::f32::consts::TAU).det_cos()
        } else {
            0.0
        };
        let y = tall * (1.0 - r.det_powf(1.9)) - ridge * (1.0 - r);
        let bulge = if hoof {
            1.0 - (1.0 - r).det_powf(1.7)
        } else {
            r
        };
        (place(bulge, y, angle(j)), cap_uv(r, angle(j)), tint)
    });
    let below = 7;
    body.add((below + 1, columns), (Some(below), false), |i, j| {
        let r = 1.0 - i as f32 / below as f32;
        let y = if hoof {
            -0.16 * (1.0 - r.det_powi(4)).max(0.0) - 0.05 * (1.0 - r)
        } else {
            -thin * (1.0 - r.det_powi(6)) - 0.05 * (1.0 - r)
        };
        (place(r, y, angle(j)), under_uv(r, angle(j)), tint)
    });
    body.finish()
}

/// Adds mushrooms of one kind, given with their sizes; the coarsest level shows only the
/// largest. Those `on` wood count for more in its simplification, and most are left out of
/// its coarsest level.
fn plant(model: &mut Model, kind: Fungus, mut shells: Vec<(f32, Shell)>, skins: &Skins, on: bool) {
    shells.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut parts = [Shell::default(), Shell::default()];
    for (index, (_, shell)) in shells.iter().enumerate() {
        parts[usize::from(index >= 10)].append(shell);
    }
    let least = match (on, kind) {
        (false, _) | (true, Fungus::Tinder) => [0, COARSE / 2],
        _ => [COARSE; 2],
    };
    let paint = skins.get(Skin::Fungus(kind));
    for (shell, least) in parts.into_iter().zip(least) {
        if shell.tris.is_empty() {
            continue;
        }
        let mut layer = Layer::new(shell, paint.clone(), Mapping::Fixed);
        layer.weight = if on { 20.0 } else { 1.0 };
        layer.least = least;
        model.layers.push(layer);
    }
}

/// The mushrooms of a group around `center`, leaning along `away` when they grow out of
/// the side of something.
fn group(params: &MushroomParams, center: Vec3, away: Vec3) -> Vec<(f32, Shell)> {
    let build = params.build();
    let mut rng = Rng::new(params.seed, 0, GROUP);
    let [few, many] = build.usual;
    let drawn = few + rng.below(many - few + 1);
    let count = params.count.unwrap_or(drawn);
    let full = Fungus::from(params.kind).radius() * params.size;
    let mut known: Vec<(Vec2, f32)> = Vec::new();
    let mut out = Vec::new();
    for i in 0..count {
        // The first is the oldest; the others are of any age, more of them old.
        let young = if i == 0 {
            1.0
        } else {
            1.0 - 0.95 * rng.f32() * rng.f32().sqrt()
        };
        let age = (params.age * young).clamp(0.02, 1.0);
        let radius = full * rng.range(0.72, 1.12);
        let own = radius * (0.32 + 0.68 * age);
        let reach = if build.tuft { 0.30 } else { 1.35 } * full * (count as f32).sqrt();
        let mut spot = Vec2::ZERO;
        for attempt in 0..24 {
            if i == 0 {
                break;
            }
            let angle = rng.angle();
            let far = rng.f32().sqrt() * reach * (1.0 + 0.05 * attempt as f32);
            spot = Vec2::new(angle.det_cos(), angle.det_sin()) * far;
            let near = if build.tuft { 0.16 } else { 0.92 };
            let free = |(p, r): &(Vec2, f32)| p.distance(spot) > near * (r + own);
            if known.iter().all(free) {
                break;
            }
        }
        known.push((spot, own));
        let flat = Vec3::new(spot.x, 0.0, spot.y);
        // Those of a tuft spread from the common foot to make room for their caps.
        let spread = if build.tuft {
            flat / (0.9 * reach) * 0.55
        } else {
            Vec3::ZERO
        };
        let sway = rng.unit_sphere() * 0.10;
        let body = Body {
            foot: center + flat,
            lean: spread + Vec3::new(sway.x, 0.0, sway.z) + away * 0.35,
            radius,
            age,
            columns: if build.tuft { 18 } else { 28 },
            seed: mix64(params.seed ^ 0xF00 ^ u64::from(i) << 16),
        };
        out.push((own, mushroom(params.kind, &body)));
    }
    out
}

/// The surfaces of a group on the ground.
pub fn model(params: &MushroomParams, skins: &Skins) -> Model {
    let mut model = Model::default();
    let shells = group(params, Vec3::ZERO, Vec3::ZERO);
    plant(&mut model, params.kind.into(), shells, skins, false);
    model
}

/// The surfaces of brackets on a standing trunk.
pub fn brackets(params: &BracketParams, skins: &Skins) -> Model {
    let mut rng = Rng::new(params.seed, 0, COLONY);
    let full = Fungus::from(params.kind).radius() * params.size;
    let mut known: Vec<Vec3> = Vec::new();
    let mut shells = Vec::new();
    for i in 0..params.count {
        let radius = full * rng.range(0.45, 1.1);
        let mut at = (Vec3::ZERO, Vec3::Z);
        for _ in 0..24 {
            let turn = rng.signed() * if params.count > 5 { 0.9 } else { 0.4 };
            let out = Vec3::new(turn.det_sin(), 0.0, turn.det_cos());
            let y = params.spread * rng.f32();
            at = (out * (params.trunk * 0.99) + Vec3::Y * y, out);
            if apart(&known, at.0, params.kind, full) {
                break;
            }
        }
        known.push(at.0);
        let ledge = Ledge {
            at: at.0,
            out: at.1,
            radius,
            seed: mix64(params.seed ^ 0xB0 ^ u64::from(i) << 16),
        };
        shells.push((radius, bracket(params.kind, &ledge)));
    }
    let mut model = Model::default();
    plant(&mut model, params.kind.into(), shells, skins, false);
    model
}

/// Whether a bracket at `at` has room among those at `known`: fans overlap in tiers.
fn apart(known: &[Vec3], at: Vec3, kind: BracketKind, full: f32) -> bool {
    let (wide, tall) = match kind {
        BracketKind::Tinder => (1.6, 1.5),
        BracketKind::TurkeyTail => (0.75, 0.30),
    };
    known.iter().all(|p| {
        let d = (*p - at) / full;
        Vec2::new(d.x, d.z).length() > wide || d.y.abs() > tall
    })
}

/// How mushrooms take a stump or a fallen trunk.
#[derive(Debug, Clone, Copy)]
pub struct Colony {
    /// From none at 0 to many at 1.
    pub amount: f32,
    /// Radius of the wood, in meters.
    pub radius: f32,
    /// Whether bonnets may also stand on top.
    pub lying: bool,
    pub seed: u64,
}

impl Colony {
    /// Adds the mushrooms growing on `host`.
    pub fn settle(&self, model: &mut Model, host: &Shell, skins: &Skins) {
        if self.amount <= 0.0 {
            return;
        }
        let mut rng = Rng::new(self.seed, 0, COLONY);
        let high = host.pos.iter().fold(0.0_f32, |a, p| a.max(p.y));
        let of = |keep: &dyn Fn(Vec3, Vec3) -> bool| -> Vec<usize> {
            let all = 0..host.pos.len();
            all.filter(|v| keep(host.pos[*v], host.normal[*v]))
                .collect()
        };
        let side = of(&|p, n| n.y.abs() < 0.5 && p.y > 0.15 * high && p.y < 0.90 * high);
        let near = |p: Vec3| self.lying || p.with_y(0.0).length() < 2.0 * self.radius;
        let foot = of(&|p, n| near(p) && n.y < 0.75 && p.y > 0.0 && p.y < 0.10 * high);
        let top = of(&|p, n| n.y > 0.7 && p.y > 0.5 * high);
        // Small wood carries small brackets.
        let size = (self.radius / 0.2).clamp(0.4, 1.0);
        let fans = rng.f32() < 0.6;
        if fans {
            let count = 6 + (self.amount * rng.range(18.0, 34.0)) as u32;
            let patches = if self.lying { 3 } else { 2 };
            self.shelves(
                model,
                host,
                &side,
                (BracketKind::TurkeyTail, count, size, patches),
                skins,
            );
        }
        if !fans || rng.f32() < 0.35 {
            let count = 1 + (self.amount * rng.range(1.5, 5.0)) as u32;
            self.shelves(
                model,
                host,
                &side,
                (BracketKind::Tinder, count, size, 1),
                skins,
            );
        }
        let kind = if rng.f32() < 0.5 {
            MushroomKind::Honey
        } else {
            MushroomKind::Bonnet
        };
        let up = self.lying && kind == MushroomKind::Bonnet && !top.is_empty();
        let places = if up { &top } else { &foot };
        if places.is_empty() {
            return;
        }
        let mut shells = Vec::new();
        for i in 0..=(self.amount * 2.6) as u64 {
            let v = places[rng.below(places.len() as u32) as usize];
            let level = Vec3::new(host.normal[v].x, 0.0, host.normal[v].z);
            let away = if up {
                Vec3::ZERO
            } else {
                level.normalize_or_zero()
            };
            let params = MushroomParams {
                kind,
                count: Some(5 + rng.below(5 + (14.0 * self.amount) as u32)),
                size: rng.range(0.9, 1.25),
                age: rng.range(0.6, 1.0),
                seed: mix64(self.seed ^ 0xC0 ^ i << 8),
            };
            let at = host.pos[v] + away * 0.012;
            let at = if up { at } else { Vec3::new(at.x, 0.0, at.z) };
            shells.extend(group(&params, at, away));
        }
        plant(model, kind.into(), shells, skins, true);
    }

    /// Brackets on the vertices `side` of `host`, in `patches` patches.
    fn shelves(
        &self,
        model: &mut Model,
        host: &Shell,
        side: &[usize],
        (kind, count, size, patches): (BracketKind, u32, f32, u32),
        skins: &Skins,
    ) {
        let mut rng = Rng::new(self.seed, 1 + kind as u32, COLONY);
        if side.is_empty() {
            return;
        }
        let pick = |rng: &mut Rng| side[rng.below(side.len() as u32) as usize];
        let hearts: Vec<Vec3> = (0..patches).map(|_| host.pos[pick(&mut rng)]).collect();
        let full = Fungus::from(kind).radius() * size;
        let mut known = Vec::new();
        let mut shells = Vec::new();
        for i in 0..count {
            let heart = hearts[(i % patches) as usize];
            let found = (0..400).find_map(|_| {
                let v = pick(&mut rng);
                let p = host.pos[v];
                let near = kind == BracketKind::Tinder || p.distance(heart) < 3.2 * full;
                (near && apart(&known, p, kind, full)).then_some(v)
            });
            let Some(v) = found else {
                continue;
            };
            known.push(host.pos[v]);
            let normal = host.normal[v];
            let radius = full * rng.range(0.45, 1.05);
            let ledge = Ledge {
                at: host.pos[v] - normal * (0.05 * radius),
                out: Vec3::new(normal.x, 0.0, normal.z).normalize_or(Vec3::X),
                radius,
                seed: mix64(self.seed ^ 0xB1 ^ u64::from(i) << 16),
            };
            shells.push((radius, bracket(kind, &ledge)));
        }
        plant(model, kind.into(), shells, skins, true);
    }
}
