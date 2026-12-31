//! The rock before the sea came: a stack of beds, tilted, folded and shifted by faults, cut by
//! joints and pierced by sinkholes.

use arbrume_core::math::DetMath;
use arbrume_core::noise3::{bits, fbm3, gradient3, hash3};
use glam::{IVec3, Vec2, Vec3};

use crate::region::{Region, RegionError, shades};

/// Height in the stack of its lowest and highest bed, relative to the sea. Past both ends the
/// same beds come again.
const STACK: [f32; 2] = [-40.0, 240.0];
/// Step of the tables over the height in the stack.
const STEP: f32 = 0.05;
/// Side of the cells that sinkholes are drawn in, in meters: four to a hectare.
const CELL: f32 = 50.0;
/// Height over the sea up to which waves work.
const WAVES: [f32; 2] = [-1.0, 3.0];

/// One bed of the stack.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bed {
    /// Height in the stack of its base.
    pub base: f32,
    /// Its thickness in meters.
    pub thickness: f32,
    /// Index of its kind in [`Region::beds`].
    pub kind: usize,
    /// Hardness from 0 to 1.
    pub hardness: f32,
    /// Its colour, sRGB from 0 to 1.
    pub color: [f32; 3],
}

/// A pipe filled with soft sand.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sinkhole {
    /// Its axis, `x` and `z`.
    pub center: Vec2,
    /// Radius at the top.
    pub radius: f32,
    /// Radius at sea level.
    pub base: f32,
}

/// What the rock is at a height in the stack.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Layer {
    /// How far the weather has brought the face back, from the bottom of the stack.
    pub setback: f32,
    /// How far the face stands out, from -0.5 to 0.5.
    pub relief: f32,
    /// How much of it has pits.
    pub pits: f32,
}

/// The rock of a region, grown from a seed.
#[derive(Debug, Clone)]
pub struct Rock {
    region: Region,
    seed: u64,
    beds: Vec<Bed>,
    layers: Vec<Layer>,
    sinkholes: Vec<Sinkhole>,
    placed: bool,
}

/// Smooth step from 0 at `low` to 1 at `high`.
pub(crate) fn smoothstep(low: f32, high: f32, x: f32) -> f32 {
    let t = ((x - low) / (high - low)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The unit vector of a bearing in degrees, clockwise from north (`-z`).
pub(crate) fn bearing(degrees: f32) -> Vec2 {
    let (s, c) = degrees.to_radians().det_sin_cos();
    Vec2::new(s, -c)
}

pub(crate) fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

pub(crate) fn blend(pair: [[f32; 3]; 2], t: f32) -> [f32; 3] {
    std::array::from_fn(|k| mix(pair[0][k], pair[1][k], t))
}

impl Rock {
    /// The rock of `region` that `seed` gives.
    ///
    /// # Errors
    /// When the region is not valid.
    pub fn new(region: &Region, seed: u64) -> Result<Self, RegionError> {
        region.check()?;
        let beds = stack(region, seed)?;
        let layers = tables(region, &beds);
        Ok(Self {
            region: region.clone(),
            seed,
            beds,
            layers,
            sinkholes: Vec::new(),
            placed: false,
        })
    }

    /// Puts these sinkholes in the rock in place of those that the seed scatters.
    #[must_use]
    pub fn with_sinkholes(mut self, sinkholes: Vec<Sinkhole>) -> Self {
        self.sinkholes = sinkholes;
        self.placed = true;
        self
    }

    /// The region that it was made from.
    #[must_use]
    pub fn region(&self) -> &Region {
        &self.region
    }

    /// Seed of one kind of noise.
    pub(crate) fn seed(&self, kind: u64) -> u64 {
        self.seed.wrapping_mul(0x9E37_79B9).wrapping_add(kind << 8)
    }

    /// The beds from the lowest to the highest, once: the stack repeats every 280 m of height.
    #[must_use]
    pub fn beds(&self) -> &[Bed] {
        &self.beds
    }

    /// Height in the stack of a place: beds lie level in it.
    #[must_use]
    pub fn stratum(&self, p: Vec3) -> f32 {
        let s = &self.region.structure;
        let at = Vec2::new(p.x, p.z);
        let dip = s.dip.to_radians().det_tan() * at.dot(bearing(s.dip_toward));
        let q = Vec3::new(p.x, 0.0, p.z) / s.fold_length;
        let fold = s.fold_height * 1.6 * fbm3(q, 2, self.seed(1));
        p.y + dip - fold - self.throw(at)
    }

    /// Shift of the beds in the block between faults that holds a place.
    fn throw(&self, at: Vec2) -> f32 {
        let s = &self.region.structure;
        let along = bearing(s.fault_strike);
        let across = Vec2::new(-along.y, along.x);
        let bend = 0.12 * gradient3((at / 60.0).extend(3.0), self.seed(2));
        let (block, _) = slab(at.dot(across) / s.fault_spacing + bend, self.seed(3));
        s.fault_throw * (2.0 * bits(hash3(self.seed(4), Vec3::new(block, 0.0, 0.0)), 0) - 1.0)
    }

    /// The bed at a height in the stack; [`Bed::base`] is that of its first occurrence.
    #[must_use]
    pub fn bed(&self, stratum: f32) -> &Bed {
        let (_, within) = turn(stratum);
        let i = self.beds.partition_point(|b| b.base <= within);
        &self.beds[i.saturating_sub(1)]
    }

    pub(crate) fn layer(&self, stratum: f32) -> Layer {
        let (turns, within) = turn(stratum);
        let last = self.layers.len() - 1;
        let place = ((within - STACK[0]) / STEP).max(0.0);
        let i = (place as usize).min(last);
        let whole = self.layers[last].setback;
        let (low, mut high) = (self.layers[i], self.layers[(i + 1) % self.layers.len()]);
        if i == last {
            high.setback += whole;
        }
        let between = |f: fn(&Layer) -> f32| mix(f(&low), f(&high), place.fract());
        Layer {
            setback: turns * whole + between(|l| l.setback),
            relief: between(|l| l.relief),
            pits: between(|l| l.pits),
        }
    }

    /// Distance in plan to the middle of the nearest joint of set `set`, which wavers.
    #[must_use]
    pub fn joint(&self, set: usize, at: Vec2) -> f32 {
        let joints = &self.region.joints[set];
        let along = bearing(joints.strike);
        let across = Vec2::new(-along.y, along.x);
        let seed = self.seed(10 + set as u64);
        let bend = 1.4 * gradient3((at / 23.0).extend(set as f32 * 7.0), seed);
        slab((at.dot(across) + bend) / joints.spacing, seed).1 * joints.spacing
    }

    /// The sinkholes about a box in plan: those that the seed scatters in the cells that touch
    /// it, or all those of [`Rock::with_sinkholes`].
    #[must_use]
    pub fn sinkholes(&self, low: Vec2, high: Vec2) -> Vec<Sinkhole> {
        if self.placed {
            return self.sinkholes.clone();
        }
        let holes = &self.region.sinkholes;
        let (from, to) = ((low / CELL).floor(), (high / CELL).floor());
        let tries = (holes.per_hectare / 2.0).ceil().max(1.0);
        let draw = |cell: Vec3| {
            let hash = hash3(self.seed(20), cell);
            let within = Vec2::new(bits(hash, 16), bits(hash, 32));
            let center = (Vec2::new(cell.x, cell.z) + within) * CELL;
            // They come in swarms, over the places where water gathers.
            let swarm = gradient3((center / 85.0).extend(0.5), self.seed(25));
            let many = 2.0 * smoothstep(-0.3, 0.3, swarm);
            let size = bits(hash, 48) * bits(hash, 48);
            let radius = mix(holes.radius[0], holes.radius[1], size);
            (bits(hash, 0) * tries * 4.0 <= holes.per_hectare * many).then_some(Sinkhole {
                center,
                radius,
                base: radius * holes.bell,
            })
        };
        (from.x as i32..=to.x as i32)
            .flat_map(|x| (from.y as i32..=to.y as i32).map(move |z| (x, z)))
            .flat_map(|(x, z)| (0..tries as i32).map(move |k| IVec3::new(x, k, z)))
            .filter_map(|cell| draw(cell.as_vec3()))
            .collect()
    }

    /// Height of the level land of the region at a place, before the sea came.
    #[must_use]
    pub fn land(&self, at: Vec2) -> f32 {
        let g = &self.region.ground;
        let far = fbm3((at / 120.0).extend(0.5), 3, self.seed(30));
        let near = fbm3((at / 21.0).extend(0.5), 2, self.seed(32));
        g.height + g.relief * (1.5 * far + 0.25 * near)
    }

    /// Resistance to the sea of the rock at the waterline, 1 for sound rock of middling
    /// hardness.
    #[must_use]
    pub fn resistance(&self, at: Vec2, holes: &[Sinkhole]) -> f32 {
        let hard = (0..5)
            .map(|k| {
                let y = mix(WAVES[0], WAVES[1], k as f32 / 4.0);
                self.bed(self.stratum(Vec3::new(at.x, y, at.y))).hardness
            })
            .sum::<f32>()
            / 5.0;
        // Cementation changes from place to place over tens of meters.
        let cement = 4.2 * fbm3((at / 62.0).extend(1.5), 4, self.seed(21));
        let mut resistance = (0.55 + 0.9 * hard) * cement.det_exp();
        for (set, joints) in self.region.joints.iter().enumerate() {
            // A joint is open in places and tight in others.
            let open = smoothstep(
                -0.25,
                0.35,
                gradient3((at / 31.0).extend(9.0 + set as f32), self.seed(22)),
            );
            let inside = 1.0 - smoothstep(0.4, 1.0, self.joint(set, at) / joints.width.max(1e-3));
            resistance *= mix(1.0, joints.resistance, inside * open);
        }
        let edge = self.wavering(at);
        if holes.iter().any(|h| edge.distance(h.center) < h.base) {
            resistance = self.region.sinkholes.resistance;
        }
        resistance
    }

    /// A place in plan moved a little, so that round things get uneven outlines.
    pub(crate) fn wavering(&self, at: Vec2) -> Vec2 {
        let q = (at / 7.0).extend(4.0);
        at + 1.6 * Vec2::new(gradient3(q, self.seed(23)), gradient3(q, self.seed(24)))
    }
}

/// Which slab between uneven parallel planes holds `t`, and the distance to the nearest plane;
/// the planes are one unit apart on average.
fn slab(t: f32, seed: u64) -> (f32, f32) {
    let plane = |i: f32| i + 0.36 * (2.0 * bits(hash3(seed, Vec3::new(i, 1.0, 0.0)), 0) - 1.0);
    let base = t.floor();
    let mut below = base - 1.0;
    let mut near = f32::MAX;
    for i in [base - 1.0, base, base + 1.0, base + 2.0] {
        let at = plane(i);
        near = near.min((t - at).abs());
        if at <= t {
            below = i;
        }
    }
    (below, near)
}

/// How often the stack has come before a height in it, and the height in its first occurrence.
fn turn(stratum: f32) -> (f32, f32) {
    let whole = STACK[1] - STACK[0];
    let turns = ((stratum - STACK[0]) / whole).floor();
    (turns, stratum - turns * whole)
}

fn stack(region: &Region, seed: u64) -> Result<Vec<Bed>, RegionError> {
    let total: f32 = region.beds.iter().map(|b| b.share).sum();
    let colors = region
        .beds
        .iter()
        .map(|b| shades(&b.color))
        .collect::<Result<Vec<_>, _>>()?;
    let (mut beds, mut base): (Vec<Bed>, f32) = (Vec::new(), STACK[0]);
    while base < STACK[1] {
        let hash = |k: f32| hash3(seed ^ 0xBED, Vec3::new(beds.len() as f32, k, 0.0));
        let (first, second) = (hash(0.0), hash(1.0));
        let mut kind = pick(region, bits(first, 0) * total);
        if beds.last().is_some_and(|b| b.kind == kind) {
            kind = pick(region, bits(second, 32) * total);
        }
        let about = &region.beds[kind];
        let thickness = mix(about.thickness[0], about.thickness[1], bits(first, 16));
        beds.push(Bed {
            base,
            thickness,
            kind,
            hardness: mix(about.hardness[0], about.hardness[1], bits(first, 32)),
            color: blend(colors[kind], bits(second, 0)),
        });
        base += thickness;
    }
    Ok(beds)
}

fn pick(region: &Region, mut draw: f32) -> usize {
    for (i, bed) in region.beds.iter().enumerate() {
        draw -= bed.share;
        if draw < 0.0 {
            return i;
        }
    }
    region.beds.len() - 1
}

/// Tables over the height in the stack: the profile that the weather gives to a face.
fn tables(region: &Region, beds: &[Bed]) -> Vec<Layer> {
    let count = ((STACK[1] - STACK[0]) / STEP) as usize;
    let mut sharp = Vec::with_capacity(count);
    let (mut i, mut setback) = (0, 0.0);
    for k in 0..count {
        let s = STACK[0] + k as f32 * STEP;
        while i + 1 < beds.len() && beds[i + 1].base <= s {
            i += 1;
        }
        let kind = &region.beds[beds[i].kind];
        setback += STEP / kind.slope.min(89.9).to_radians().det_tan();
        sharp.push(Layer {
            setback,
            relief: beds[i].hardness - 0.5,
            pits: kind.pits,
        });
    }
    let reach = 2;
    (0..count)
        .map(|k| {
            let near = &sharp[k.saturating_sub(reach)..(k + reach + 1).min(count)];
            let mean = |f: fn(&Layer) -> f32| near.iter().map(f).sum::<f32>() / near.len() as f32;
            Layer {
                setback: sharp[k].setback,
                relief: mean(|l| l.relief),
                pits: mean(|l| l.pits),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rock(seed: u64) -> Rock {
        Rock::new(&Region::named("algarve_like").unwrap(), seed).unwrap()
    }

    #[test]
    fn beds_fill_the_stack_and_keep_to_their_kind() {
        let rock = rock(3);
        for pair in rock.beds().windows(2) {
            assert!((pair[0].base + pair[0].thickness - pair[1].base).abs() < 1e-3);
        }
        for bed in rock.beds() {
            let kind = &rock.region().beds[bed.kind];
            assert!((kind.thickness[0]..=kind.thickness[1]).contains(&bed.thickness));
            assert!((kind.hardness[0]..=kind.hardness[1]).contains(&bed.hardness));
        }
        let found = rock.bed(10.0);
        assert!(found.base <= 10.0 && found.base + found.thickness > 10.0);
    }

    #[test]
    fn far_from_the_origin_the_beds_come_again() {
        let rock = rock(28);
        let beds = |at: Vec2| {
            let foot = rock.stratum(Vec3::new(at.x, 0.0, at.y));
            let mut bases: Vec<f32> = (0..230)
                .map(|k| rock.bed(foot + k as f32 * 0.1).base)
                .collect();
            bases.dedup();
            bases.len()
        };
        for far in [-9000.0, -3000.0, 3000.0, 9000.0] {
            let count = beds(Vec2::splat(far));
            assert!(count > 8, "{count} beds at {far}");
        }
        for end in STACK {
            let (below, above) = (rock.layer(end - 0.01), rock.layer(end + 0.01));
            let step = above.setback - below.setback;
            assert!((0.0..0.1).contains(&step), "{step} at {end}");
        }
        assert_eq!(rock.bed(250.0), rock.bed(-30.0));
        assert_eq!(turn(239.0), (0.0, 239.0));
    }

    #[test]
    fn soft_places_resist_the_sea_less() {
        let hole = Sinkhole {
            center: Vec2::new(40.0, 40.0),
            radius: 5.0,
            base: 6.0,
        };
        let rock = rock(3);
        let inside = rock.resistance(hole.center, &[hole]);
        let bare = rock.resistance(hole.center, &[]);
        assert!(inside < 0.5 * bare, "{inside} {bare}");
    }

    #[test]
    fn sinkholes_come_as_often_as_told() {
        let rock = rock(5);
        let found = rock.sinkholes(Vec2::ZERO, Vec2::splat(1999.0));
        let per_hectare = found.len() as f32 / 400.0;
        let told = rock.region().sinkholes.per_hectare;
        assert!((per_hectare / told - 1.0).abs() < 0.12, "{per_hectare}");
    }
}
