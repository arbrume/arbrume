//! The solid rock of a coast in space: the faces that the weather gives to each bed, the notch
//! at the waterline, vaults, pits, and the blocks that have fallen.

use arbrume_core::math::DetMath;
use arbrume_core::noise3::{bits, cells3, fbm3, gradient3, hash3};
use glam::{Quat, Vec2, Vec3};

use crate::coast::{Coast, STOUT};
use crate::filed::Filed;
use crate::region::{RegionError, shades};
use crate::rock::{Rock, blend, mix, smoothstep};

/// Way from a fallen block within which it is known, in meters.
const CLEAR: f32 = 3.0;

/// What a place of the surface is made of.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Skin {
    /// Colour, sRGB from 0 to 1, without the fine bands of the beds.
    pub color: [f32; 3],
    /// Height in the stack of beds.
    pub stratum: f32,
    /// How much of it is the red sand of a sinkhole or its stain, from 0 to 1.
    pub fill: f32,
    /// How much of it is soil, from 0 to 1.
    pub soil: f32,
    /// Whether it is on a fallen block.
    pub fallen: bool,
}

/// A fallen block.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Block {
    /// Its center.
    pub center: Vec3,
    /// Half its size along its own axes.
    pub half: Vec3,
    /// How it lies.
    pub turn: Quat,
    /// Height in the stack of the bed that it fell from.
    pub stratum: f32,
}

impl Block {
    fn distance(&self, p: Vec3) -> f32 {
        let own = self.turn.conjugate() * (p - self.center);
        let q = own.abs() - self.half * 0.86;
        let slab = q.max(Vec3::ZERO).length() + q.max_element().min(0.0);
        // Three corners have broken off.
        let small = self.half.min_element();
        let cut = |x: f32, y: f32, z: f32| {
            let way = Vec3::new(x, y, z).normalize();
            own.dot(way) - 0.72 * (self.half * way).abs().element_sum()
        };
        let broken = cut(0.9, 0.7, 0.3)
            .max(cut(-0.5, 0.8, 0.9))
            .max(cut(-0.8, 0.2, -1.0));
        round_max(slab - 0.14 * small, broken, 0.3 * small)
    }

    /// Radius of a ball that holds it.
    #[must_use]
    pub fn reach(&self) -> f32 {
        self.half.length() + 0.5
    }
}

/// The colours of a region, read once.
#[derive(Debug, Clone)]
struct Palette {
    fill: [[f32; 3]; 2],
    soil: [[f32; 3]; 2],
    sand: [[f32; 3]; 2],
}

/// The rock, the coast that the sea cut in it, and the blocks at its foot.
#[derive(Debug, Clone)]
pub struct Cliffs {
    rock: Rock,
    coast: Coast,
    blocks: Filed<Block>,
    palette: Palette,
}

/// What does not change with the height at a place in plan.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Column {
    at: Vec2,
    stratum: f32,
    cliff: f32,
    water: f32,
    roof: f32,
    ground: f32,
    soil: f32,
    floor: f32,
    foot: f32,
    lean: f32,
    slim: f32,
    notch: f32,
    crack: f32,
    fill: [f32; 2],
}

impl Cliffs {
    /// The cliffs of `coast`, cut in `rock`.
    ///
    /// # Errors
    /// When a colour of the region cannot be read.
    pub fn new(rock: Rock, coast: Coast) -> Result<Self, RegionError> {
        let region = rock.region();
        let palette = Palette {
            fill: shades(&region.sinkholes.color)?,
            soil: shades(&region.cover.color)?,
            sand: shades(&region.beach.color)?,
        };
        let blocks = Filed::new(fallen(&rock, &coast), |b| {
            (Vec2::new(b.center.x, b.center.z), b.reach() + CLEAR)
        });
        Ok(Self {
            rock,
            coast,
            blocks,
            palette,
        })
    }

    /// The rock.
    #[must_use]
    pub fn rock(&self) -> &Rock {
        &self.rock
    }

    /// The coast in plan.
    #[must_use]
    pub fn coast(&self) -> &Coast {
        &self.coast
    }

    /// The fallen blocks.
    #[must_use]
    pub fn blocks(&self) -> &[Block] {
        self.blocks.all()
    }

    /// The two colours of the sand, sRGB from 0 to 1.
    #[must_use]
    pub fn sand_colors(&self) -> [[f32; 3]; 2] {
        self.palette.sand
    }

    /// About the distance from `p` to the surface of the rock, negative inside.
    #[must_use]
    pub fn distance(&self, p: Vec3) -> f32 {
        let at = Vec2::new(p.x, p.z);
        self.solid(&self.column(at), p.y, self.blocks.near(at))
    }

    /// The same at each of `heights` over one place: faster than point by point.
    #[must_use]
    pub fn distances(&self, at: Vec2, heights: &[f32]) -> Vec<f32> {
        let (column, blocks) = (self.column(at), self.blocks.near(at));
        (heights.iter())
            .map(|y| self.solid(&column, *y, blocks))
            .collect()
    }

    pub(crate) fn column(&self, at: Vec2) -> Column {
        let (rock, coast) = (&self.rock, &self.coast);
        let sea = &rock.region().coast;
        let stratum = rock.stratum(Vec3::new(at.x, 0.0, at.y));
        let slow = gradient3((at / 34.0).extend(0.0), rock.seed(40));
        let deep = smoothstep(-0.4, 0.4, gradient3((at / 13.0).extend(2.0), rock.seed(41)));
        let crack = (0..rock.region().joints.len())
            .map(|k| rock.joint(k, at))
            .fold(f32::MAX, f32::min);
        let q = rock.wavering(at);
        let fill = coast.holes.near(q).iter().fold([1e3f32; 2], |near, h| {
            let d = q.distance(h.center);
            [near[0].min(d - h.radius), near[1].min(d - h.base)]
        });
        // Fins and stacks keep their height: what the weather takes is a share of their width.
        let girth = coast.girth.at(at);
        let ground = coast.top(at);
        let foot = rock.layer(stratum).setback;
        let whole = (rock.layer(stratum + ground).setback - foot).max(0.1);
        let thin = 1.0 - smoothstep(0.6 * STOUT, 0.95 * STOUT, girth);
        let most = 0.5 * girth / (whole * thin.max(1e-3));
        // The walls of a washed-out sinkhole are young, so the weather has hardly touched them.
        let young = mix(0.25, 1.0, smoothstep(2.0, 11.0, fill[0]));
        Column {
            at,
            stratum,
            cliff: coast.cliff.at(at),
            water: coast.water.at(at),
            roof: coast.roof.at(at),
            ground,
            soil: coast.soil.at(at),
            floor: coast.floor.at(at),
            foot,
            slim: smoothstep(1.0, 9.0, girth),
            lean: (1.0 + 1.9 * slow).max(0.25).min(most) * young,
            notch: mix(sea.notch[0], sea.notch[1], deep).min(0.22 * girth),
            crack,
            fill,
        }
    }

    /// Distance to the edge of the sinkhole at a height: negative in its fill.
    fn fill(column: &Column, y: f32) -> f32 {
        let t = (y / column.ground.max(1.0)).clamp(0.0, 1.0);
        mix(column.fill[1], column.fill[0], t.sqrt())
    }

    pub(crate) fn solid(&self, column: &Column, y: f32, blocks: &[Block]) -> f32 {
        let c = column;
        let p = Vec3::new(c.at.x, y, c.at.y);
        let region = self.rock.region();
        let seed = |k| self.rock.seed(k);
        let bumps = fbm3(p / 4.2, 5, seed(42));
        let layer = self.rock.layer(c.stratum + y + 0.25 * bumps);
        // Buttresses and hollows of the face, long upward.
        let folds = 2.6 * gradient3(Vec3::new(p.x / 10.5, y / 24.0, p.z / 10.5), seed(43))
            + 1.2 * gradient3(Vec3::new(p.x / 4.1, y / 8.0, p.z / 4.1), seed(44));
        let folds = folds * mix(0.35, 1.0, c.slim);
        // A joint opens and closes on its way up, and wanders.
        let split = c.crack + 0.5 * bumps;
        let open = smoothstep(-0.15, 0.45, gradient3(p / 6.5, seed(48)));
        let crack = 0.8 * open * (-(split / 0.55) * (split / 0.55)).det_exp();
        let inside = Self::fill(c, y);
        let soft = 2.2 * smoothstep(0.6, -1.2, inside) * smoothstep(0.0, 5.0, y);
        let stand = mix(0.55, 1.0, c.slim) * (region.coast.ledge * layer.relief + 1.3 * bumps);

        let slope = (layer.setback - c.foot).max(0.0) * c.lean;
        let face = slope + folds + soft + crack - stand - c.cliff;
        let top = y - c.ground - 0.35 * bumps;
        let rock = round_max(face, top, 0.9);
        let edge = (y - c.ground).max(0.0) / region.cover.slope.to_radians().det_tan();
        let earth = round_max(
            face + 0.4 + edge,
            0.8 * (y - c.ground - c.soil + 0.12 * bumps),
            0.5,
        );
        let mut solid = rock.min(earth).max(Self::carved(c, y, stand));
        // Water stands and dissolves in the faces; the soil closes the holes on the top.
        if solid.abs() < 2.0 && y < c.ground - 0.8 {
            // Holes would cut the head off a slender stack.
            let hole = self.pits(p, layer.pits, bumps) - 1.6 * (1.0 - c.slim);
            solid = solid.max(hole.min(solid + 0.9));
        }
        let bed = 0.35 * gradient3(p / 1.3, seed(45));
        let floor = y - c.floor - 0.5 * bumps - 0.3 * bed;
        solid = round_min(solid, floor, 0.5);
        for block in blocks {
            solid = solid.min(block.distance(p) - 0.5 * bumps - 0.12 * bed);
        }
        solid
    }

    /// How deep a place lies in what the sea has cut under a roof or in the notch.
    fn carved(c: &Column, y: f32, stand: f32) -> f32 {
        let vault = (c.roof - y) * 0.6;
        let cave = round_min(c.water, vault, 1.2);
        // Sharp at its foot, rising slowly to the face above.
        let t = (y - 0.3) / if y < 0.3 { 0.9 } else { 2.1 };
        let bite = c.notch * (1.0 - t * t).max(0.0);
        let notch = if bite > 0.0 { c.water + bite } else { -1e3 };
        cave.max(notch) - 0.6 * stand
    }

    /// Hollows that salt and rain have dissolved: hand-sized pits, and a few caverns.
    fn pits(&self, p: Vec3, share: f32, bumps: f32) -> f32 {
        let small = cells3(p / 0.95, self.rock.seed(46));
        let own = bits(small.id, 48);
        let mut hollow = -1e3f32;
        if own < share * 0.55 {
            hollow = 0.95 * (0.16 + 0.2 * bits(small.id, 32) - small.near);
        }
        let large = cells3(p * Vec3::new(0.2, 0.34, 0.2), self.rock.seed(47));
        if bits(large.id, 48) < 0.13 {
            hollow =
                hollow.max(3.6 * (0.12 + 0.24 * bits(large.id, 32) - large.near) + 0.9 * bumps);
        }
        hollow
    }

    /// What the surface is made of at a place on it that faces `normal`.
    #[must_use]
    pub fn skin(&self, p: Vec3, normal: Vec3) -> Skin {
        let c = self.column(Vec2::new(p.x, p.z));
        let block =
            self.blocks.near(Vec2::new(p.x, p.z)).iter().find(|b| {
                b.center.distance_squared(p) < b.reach() * b.reach() && b.distance(p) < 0.35
            });
        if let Some(block) = block {
            let own = block.turn.conjugate() * (p - block.center);
            let stone = self.stone(p, block.stratum + own.y, 1e3);
            return Skin {
                fallen: true,
                ..stone
            };
        }
        let mut skin = self.stone(p, c.stratum + p.y, Self::fill(&c, p.y));
        let over = p.y - c.ground;
        let level = smoothstep(0.35, 0.8, normal.y);
        let deep = smoothstep(0.02, 0.3, c.soil) * smoothstep(-0.9, -0.1, over);
        skin.soil = (level * deep).max(smoothstep(0.05, 0.4, over));
        let tone = 0.5 + 0.7 * fbm3(p / 2.6, 3, self.rock.seed(50));
        let soil = blend(self.palette.soil, tone.clamp(0.0, 1.0));
        skin.color = blend([skin.color, soil], skin.soil);
        skin
    }

    /// The bare rock at a height in the stack, `inside` meters from the edge of a sinkhole.
    fn stone(&self, p: Vec3, stratum: f32, inside: f32) -> Skin {
        let seed = |k| self.rock.seed(k);
        let stratum = stratum + 0.3 * fbm3(p / 3.5, 4, seed(51));
        let bed = self.rock.bed(stratum);
        let broad = fbm3(p / 11.0, 3, seed(52));
        let stain = smoothstep(2.4, -0.4, inside + 4.0 * broad);
        let tone = (0.5 + 0.8 * fbm3(p / 1.7, 3, seed(53))).clamp(0.0, 1.0);
        let shade = 1.0 + 0.16 * broad + 0.10 * (tone - 0.5);
        let color = blend([bed.color, blend(self.palette.fill, tone)], 0.85 * stain);
        Skin {
            color: color.map(|v| (v * shade).clamp(0.0, 1.0)),
            stratum,
            fill: stain,
            soil: 0.0,
            fallen: false,
        }
    }
}

/// The larger of two values, rounded over `soft` where they meet.
fn round_max(a: f32, b: f32, soft: f32) -> f32 {
    -round_min(-a, -b, soft)
}

fn round_min(a: f32, b: f32, soft: f32) -> f32 {
    let h = (0.5 + 0.5 * (b - a) / soft).clamp(0.0, 1.0);
    mix(b, a, h) - soft * h * (1.0 - h)
}

/// Blocks from the rock falls that still show at the foot of the cliffs.
fn fallen(rock: &Rock, coast: &Coast) -> Vec<Block> {
    let about = &rock.region().fallen;
    let map = &coast.cliff;
    let foot = |i: usize| {
        let near = [(1, 0), (0, 1), (-1, 0), (0, -1)];
        map.data[i] <= 0.0
            && near
                .iter()
                .any(|(x, z)| map.step(i, *x, *z).is_some_and(|n| map.data[n] > 0.0))
    };
    let chance = about.per_100_m * map.cell / 100.0;
    let mut blocks = Vec::new();
    for i in (0..map.data.len()).filter(|i| foot(*i)) {
        let hash = hash3(rock.seed(60), Vec3::new(i as f32, 0.0, 0.0));
        let at = map.place(i);
        // Low shores have no falls.
        let tall = coast.ground.at(at) / rock.region().ground.height;
        if bits(hash, 0) >= chance * tall.min(1.0) {
            continue;
        }
        let e = map.cell;
        let slope = Vec2::new(
            map.at(at + Vec2::X * e) - map.at(at - Vec2::X * e),
            map.at(at + Vec2::Y * e) - map.at(at - Vec2::Y * e),
        );
        let out = -slope.normalize_or(Vec2::Y);
        let runout = about.runout * coast.ground.at(at) * (0.35 + 1.3 * bits(hash, 16));
        let count = 2 + (bits(hash, 32) * bits(hash, 48) * 11.0) as u32;
        for k in 0..count {
            blocks.extend(block(rock, coast, at, out * runout, (i, k)));
        }
    }
    blocks
}

fn block(rock: &Rock, coast: &Coast, at: Vec2, run: Vec2, id: (usize, u32)) -> Option<Block> {
    let size = rock.region().fallen.size;
    let hash = |k: f32| hash3(rock.seed(61), Vec3::new(id.0 as f32, id.1 as f32, k));
    let (a, b, c) = (hash(0.0), hash(1.0), hash(2.0));
    // Few large ones, many small: the volumes of falls follow a power law (Marques 2008).
    let t = bits(a, 0);
    let ratio = size[1] / size[0];
    let whole = size[0] * ratio.det_powf(t * t);
    let far = bits(a, 16) * bits(a, 16);
    let across = Vec2::new(-run.y, run.x) * (bits(a, 32) - 0.5) * 0.7;
    let place = at + run * far + across * (0.3 + far);
    if coast.cliff.at(place) > -0.3 * whole {
        return None;
    }
    let half = Vec3::new(0.5, 0.3 + 0.18 * bits(b, 0), 0.34 + 0.16 * bits(b, 16)) * whole;
    let base = coast.sand.at(place).max(coast.floor.at(place));
    let sunk = 0.55 - 0.8 * bits(b, 32);
    let lie = Quat::from_rotation_y(bits(c, 0) * std::f32::consts::TAU)
        * Quat::from_rotation_x(0.9 * (bits(c, 16) - 0.5))
        * Quat::from_rotation_z(0.9 * (bits(c, 32) - 0.5));
    let height = mix(3.0, coast.ground.at(place), bits(c, 48));
    Some(Block {
        center: Vec3::new(place.x, base + sunk * half.y, place.y),
        half,
        turn: lie,
        stratum: rock.stratum(Vec3::new(place.x, height, place.y)),
    })
}
