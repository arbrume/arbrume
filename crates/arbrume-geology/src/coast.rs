//! The coast in plan: the sea cuts inland from the first shore, fast along joints and through
//! the fill of sinkholes, slowly where headlands or stacks shelter the rock from the swell.
//!
//! What it cuts at the waterline opens to the sky where the roof is too wide to stand. What
//! is left over a narrow cut is an arch or a cave; the sinkholes that a cave reaches light it.

use arbrume_core::math::DetMath;
use arbrume_core::noise3::{fbm3, gradient3};
use glam::Vec2;
use rayon::prelude::*;

use crate::map::{Map, signed_distance, travel};
use crate::rock::{Rock, Sinkhole, bearing, mix, smoothstep};

/// Steps in which the sea does its work.
const STEPS: usize = 320;
/// Bearings along which a place looks for the open sea.
const RAYS: usize = 24;
/// Lines along which a roof can rest on two walls.
const LINES: usize = 12;
/// Rock that must be left over the top of a vault, in meters.
const LID: f32 = 3.0;
/// Half the width from which land counts as whole, in meters.
pub const STOUT: f32 = 14.0;
/// Height at which a vault starts, over the sea.
pub(crate) const SPRING: f32 = 1.2;

/// The coast that the sea has cut, in plan.
#[derive(Debug, Clone)]
pub struct Coast {
    /// The sinkholes about it.
    pub sinkholes: Vec<Sinkhole>,
    /// Distance to the nearest place open to the sky and cut by the sea: positive in the land
    /// and under roofs, negative in the open.
    pub cliff: Map,
    /// Half the width of the land about a place, up to [`STOUT`]: small in fins and stacks.
    pub girth: Map,
    /// Distance to the nearest rock at the waterline: positive where the sea came, negative in
    /// the rock.
    pub water: Map,
    /// Height of the roof, where there is one; elsewhere a value under the sea.
    pub roof: Map,
    /// Height of the land before the sea came, without its soil.
    pub ground: Map,
    /// Depth of the soil.
    pub soil: Map,
    /// Height of the rock under the sea and the sand.
    pub floor: Map,
    /// Height of the sand; it shows where it is over the rock.
    pub sand: Map,
}

/// Where the sea works on the rock, and when it took each cell.
struct Cut {
    /// Share of the work done when the cell went, `f32::INFINITY` for rock.
    when: Map,
}

impl Cut {
    fn is_sea(&self, i: usize) -> bool {
        self.when.data[i].is_finite()
    }
}

impl Coast {
    /// Lets the sea work on `rock` in a box of `size` meters from `origin`, in cells of `cell`
    /// meters. `sea` tells where it stands at the start.
    #[must_use]
    pub fn cut(
        rock: &Rock,
        origin: Vec2,
        size: Vec2,
        cell: f32,
        sea: impl Fn(Vec2) -> bool + Sync,
    ) -> Self {
        let count = [size.x, size.y].map(|s| (s / cell).ceil().max(4.0) as usize);
        let sinkholes = rock.sinkholes(origin - 30.0, origin + size + 30.0);
        let left = Map::from_fn(count, cell, origin, |at| {
            if sea(at) {
                return 0.0;
            }
            rock.resistance(at, &sinkholes)
        });
        let cut = wear(rock, left);
        let ground = Map::from_fn(count, cell, origin, |at| land(rock, at));
        let roof = roofs(rock, &cut, &ground, &sinkholes);
        let sky = cut
            .when
            .map(|i, _| cut.is_sea(i) && roof.data[i].is_infinite());
        let water = signed_distance(&cut.when.map(|i, _| cut.is_sea(i)));
        let cliff = signed_distance(&sky.map(|_, open| !open));
        let floor = platform(rock, &cut, &water);
        let sand = sand(rock, &cut, &sky, &floor);
        let soil = Map::from_fn(count, cell, origin, |at| {
            let about = 1.0 + 1.6 * fbm3((at / 38.0).extend(2.5), 3, rock.seed(31));
            rock.region().ground.soil * about.max(0.0)
        });
        Self {
            sinkholes,
            girth: girth(&cliff).blur(1.5),
            cliff: cliff.blur(0.8),
            water: water.blur(0.8),
            roof: roof.map(|_, h| h.max(-2.0)).blur(0.6),
            ground,
            soil,
            floor: floor.blur(0.8),
            sand: sand.blur(1.0),
        }
    }
}

/// Radius of the largest disc of land that holds each cell, up to [`STOUT`]; a cell just off
/// the land has that of the land beside it.
fn girth(cliff: &Map) -> Map {
    let reach = (STOUT / cliff.cell) as i32;
    cliff.map(|i, own| {
        if own >= STOUT || own < -6.0 {
            return STOUT;
        }
        let off = (-own).max(0.0);
        (-reach..=reach)
            .flat_map(|z| (-reach..=reach).map(move |x| (x, z)))
            .filter_map(|(x, z)| {
                let radius = cliff.data[cliff.step(i, x, z)?];
                let far = Vec2::new(x as f32, z as f32).length() * cliff.cell;
                (radius > 0.0 && far <= radius + off).then_some(radius.min(STOUT))
            })
            .fold(own.max(0.0), f32::max)
    })
}

/// Height of the land before the sea came.
fn land(rock: &Rock, at: Vec2) -> f32 {
    let g = &rock.region().ground;
    let far = fbm3((at / 120.0).extend(0.5), 3, rock.seed(30));
    let near = fbm3((at / 21.0).extend(0.5), 2, rock.seed(32));
    g.height + g.relief * (1.5 * far + 0.25 * near)
}

/// Runs the work of the sea: `left` holds the resistance of each cell, 0 for the sea.
fn wear(rock: &Rock, mut left: Map) -> Cut {
    let mut when = left.map(|_, r| if r > 0.0 { f32::INFINITY } else { 0.0 });
    let rate = rock.region().coast.retreat / (left.cell * STEPS as f32);
    let swell = Swell::new(rock);
    for step in 0..STEPS {
        let front: Vec<(usize, f32)> = (0..left.data.len())
            .into_par_iter()
            .filter(|i| left.data[*i] > 0.0)
            .filter_map(|i| {
                let faces = faces(&left, i);
                (faces > 0.0).then(|| (i, faces * rate * swell.at(&left, i)))
            })
            .collect();
        for (i, loss) in front {
            left.data[i] -= loss;
            if left.data[i] <= 0.0 {
                left.data[i] = 0.0;
                when.data[i] = (step + 1) as f32 / STEPS as f32;
            }
        }
    }
    Cut { when }
}

/// How much of a cell of rock lies open to the sea: 1 for one side.
fn faces(left: &Map, i: usize) -> f32 {
    let open = |dx, dz| left.step(i, dx, dz).is_some_and(|n| left.data[n] <= 0.0);
    let count = |steps: [(i32, i32); 4]| steps.iter().filter(|(x, z)| open(*x, *z)).count() as f32;
    let sides = count([(1, 0), (-1, 0), (0, 1), (0, -1)]);
    let corners = count([(1, 1), (-1, 1), (1, -1), (-1, -1)]);
    if sides <= 0.0 {
        return 0.0;
    }
    (0.7 * sides + 0.15 * corners).min(2.0)
}

/// The waves by bearing.
struct Swell {
    rays: Vec<(Vec2, f32)>,
}

impl Swell {
    fn new(rock: &Rock) -> Self {
        let coast = &rock.region().coast;
        let mut rays: Vec<(Vec2, f32)> = (0..RAYS)
            .map(|k| {
                let angle = k as f32 * 360.0 / RAYS as f32;
                let off = (angle - coast.swell_from + 540.0).rem_euclid(360.0) - 180.0;
                let t = off / coast.swell_spread;
                (bearing(angle), 0.04 + (-t * t).det_exp())
            })
            .collect();
        let total: f32 = rays.iter().map(|r| r.1).sum();
        for ray in &mut rays {
            ray.1 /= total;
        }
        Self { rays }
    }

    /// Strength of the waves at a cell of rock: about 1 on a straight coast that faces them.
    fn at(&self, left: &Map, i: usize) -> f32 {
        let from = left.place(i);
        let stride = 1.5 * left.cell;
        let sum: f32 = (self.rays.iter())
            .map(|(way, weight)| {
                let mut far = stride;
                loop {
                    match left.index(from + *way * far) {
                        None => return *weight,
                        Some(n) if left.data[n] > 0.0 => break,
                        Some(_) => far += stride,
                    }
                }
                // Behind an obstacle the water still moves, more the wider the basin.
                let run = far - stride;
                weight * 0.4 * run / (run + 20.0)
            })
            .sum();
        // Surge drives into every cleft.
        sum + 0.13
    }
}

/// Height of the roof over each cell that the sea has cut, `f32::NEG_INFINITY` where none stands.
fn roofs(rock: &Rock, cut: &Cut, ground: &Map, holes: &[Sinkhole]) -> Map {
    let coast = &rock.region().coast;
    let mut open = cut.when.map(|i, _| {
        let at = rock.wavering(cut.when.place(i));
        cut.is_sea(i) && holes.iter().any(|h| at.distance(h.center) < h.radius)
    });
    let widest = cut.when.map(|i, _| {
        let at = cut.when.place(i) / 48.0;
        let massive = smoothstep(-0.35, 0.45, gradient3(at.extend(6.0), rock.seed(33)));
        mix(coast.roof_span[0], coast.roof_span[1], massive)
    });
    // A roof that falls may have carried its neighbour: a few rounds settle it.
    let mut roof = cut.when.clone();
    for _ in 0..6 {
        roof = cut.when.map(|i, _| {
            if !cut.is_sea(i) || open.data[i] {
                return f32::NEG_INFINITY;
            }
            vault(cut, &open, i, widest.data[i], coast.vault)
                .filter(|(_, crown)| crown + LID < ground.data[i])
                .map_or(f32::NEG_INFINITY, |(height, _)| height)
        });
        let next = roof.map(|i, h| cut.is_sea(i) && h.is_infinite());
        if next == open {
            break;
        }
        open = next;
    }
    roof
}

/// Height of the lowest vault over a cell that rests on rock at both ends, and of its crown.
fn vault(cut: &Cut, open: &Map<bool>, i: usize, widest: f32, rise: f32) -> Option<(f32, f32)> {
    let at = open.place(i);
    let wall = |way: Vec2| {
        let mut far = open.cell;
        while far <= widest {
            let n = open.index(at + way * far)?;
            if !cut.is_sea(n) {
                return Some(far - 0.5 * open.cell);
            }
            if open.data[n] {
                return None;
            }
            far += open.cell;
        }
        None
    };
    (0..LINES)
        .filter_map(|k| {
            let way = bearing(k as f32 * 180.0 / LINES as f32);
            let (a, b) = (wall(way)?, wall(-way)?);
            let crown = SPRING + rise * 0.5 * (a + b);
            (a + b <= widest).then(|| (SPRING + rise * (a * b).sqrt(), crown))
        })
        .min_by(|p, q| p.0.total_cmp(&q.0))
}

/// Height of the rock under the water: lower the longer the sea has been there.
fn platform(rock: &Rock, cut: &Cut, water: &Map) -> Map {
    let coast = &rock.region().coast;
    cut.when.map(|i, when| {
        let at = cut.when.place(i);
        let age = if when.is_infinite() { 0.0 } else { 1.0 - when };
        let rough = fbm3((at / 9.0).extend(0.5), 3, rock.seed(34));
        let reef = smoothstep(0.1, 0.5, gradient3((at / 27.0).extend(1.0), rock.seed(35)));
        let seaward = water.data[i].max(0.0);
        let deep = 0.5 + coast.platform * (coast.retreat * age + 0.8 * seaward);
        -deep.min(12.0) + 0.8 * rough + 0.9 * reef
    })
}

/// Height of the sand. The shoreline of a cove lies where the swell arrives at one time, so
/// sand is as high as the way of the waves is long: it fills the heads of coves and caves.
fn sand(rock: &Rock, cut: &Cut, sky: &Map<bool>, floor: &Map) -> Map {
    let region = rock.region();
    let sea = cut.when.map(|i, _| cut.is_sea(i));
    let edge = |i: usize| {
        let border = [(1, 0), (-1, 0), (0, 1), (0, -1)];
        cut.when.data[i] <= 0.0 && border.iter().any(|(x, z)| sea.step(i, *x, *z).is_none())
    };
    // The shallows turn the swell toward the shore.
    let from = (bearing(region.coast.swell_from) + 2.5 * seaward(&sea)).normalize_or(Vec2::Y);
    let ahead = |at: Vec2| -at.dot(from);
    let least = (0..sea.data.len())
        .filter(|i| edge(*i))
        .map(|i| ahead(sea.place(i)))
        .fold(f32::MAX, f32::min);
    let start = sea.map(|i, _| {
        if edge(i) {
            ahead(sea.place(i)) - least
        } else {
            f32::INFINITY
        }
    });
    // The swell drags on the shallows by the rock, so its fronts bend round into the coves.
    let near = signed_distance(&sea);
    let slow = near.map(|_, d| 1.0 + 1.1 * (-d.max(0.0) / 14.0).det_exp());
    let far = travel(&sea, &slow, &start);
    let taken = |i: &usize| sky.data[*i] && cut.when.data[*i] > 0.0;
    let mut ways: Vec<f32> = (0..far.data.len())
        .filter(taken)
        .map(|i| far.data[i])
        .collect();
    ways.sort_unstable_by(f32::total_cmp);
    let dry = ((1.0 - region.beach.sand) * ways.len() as f32) as usize;
    let Some(shore) = ways.get(dry).copied() else {
        return floor.map(|_, h| h - 1.0);
    };
    let height = far.map(|i, way| {
        if way.is_infinite() {
            return f32::NEG_INFINITY;
        }
        let swash = 0.35 * gradient3((far.place(i) / 14.0).extend(0.0), rock.seed(36));
        beach(&region.beach, way - shore + 3.0 * swash)
    });
    spread(&height)
}

/// The way from the middle of the land to the middle of the sea.
fn seaward(sea: &Map<bool>) -> Vec2 {
    let middle = |side: bool| {
        let places = (0..sea.data.len()).filter(|i| sea.data[*i] == side);
        let (sum, count) = places.fold((Vec2::ZERO, 0.0), |(s, n), i| (s + sea.place(i), n + 1.0));
        sum / f32::max(count, 1.0)
    };
    (middle(true) - middle(false)).normalize_or(Vec2::Y)
}

/// Height of the sand `inland` meters up from the waterline.
fn beach(beach: &crate::region::Beach, inland: f32) -> f32 {
    if inland < 0.0 {
        // The profile that waves give to coarse sand (Dean 1991).
        return -0.16 * (-inland).det_powf(2.0 / 3.0);
    }
    let face = inland * beach.slope.to_radians().det_tan();
    let over = (face - beach.berm).max(0.0);
    face - over + 0.18 * over
}

/// Carries the height of the sand a few cells into the rock, so that its edge is hidden in it.
fn spread(height: &Map) -> Map {
    let mut now = height.clone();
    for _ in 0..8 {
        now = now.map(|i, h| {
            if h.is_finite() {
                return h;
            }
            let near = [(1, 0), (-1, 0), (0, 1), (0, -1)];
            let found: Vec<f32> = (near.iter())
                .filter_map(|(x, z)| now.step(i, *x, *z).map(|n| now.data[n]))
                .filter(|v| v.is_finite())
                .collect();
            if found.is_empty() {
                return f32::NEG_INFINITY;
            }
            found.iter().sum::<f32>() / found.len() as f32
        });
    }
    now.map(|_, h| if h.is_infinite() { -20.0 } else { h })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::region::Region;

    fn cove() -> (Rock, Coast) {
        let region = Region::named("algarve_like").unwrap();
        let rock = Rock::new(&region, 7).unwrap();
        let size = Vec2::new(200.0, 150.0);
        let coast = Coast::cut(&rock, Vec2::ZERO, size, 1.0, |at| at.y > 120.0);
        (rock, coast)
    }

    #[test]
    fn the_sea_cuts_unevenly_and_not_past_the_reach_of_its_waves() {
        let (rock, coast) = cove();
        let land = |x: f32| {
            (0..150)
                .rev()
                .find(|z| coast.water.at(Vec2::new(x, *z as f32)) < 0.0)
                .map_or(0.0, |z| z as f32)
        };
        let shore: Vec<f32> = (5..195).map(|x| land(x as f32)).collect();
        let (low, high) =
            (shore.iter()).fold((f32::MAX, 0.0f32), |(a, b), z| (a.min(*z), b.max(*z)));
        assert!(
            high - low > 15.0,
            "headlands and coves from {low} to {high}"
        );
        let far = rock.region().coast.retreat;
        assert!(high <= 121.0 && low > 120.0 - 3.0 * far, "{low} {high}");
    }

    #[test]
    fn a_sinkhole_at_the_shore_is_washed_out_and_open_to_the_sky() {
        let region = Region::named("algarve_like").unwrap();
        let hole = Sinkhole {
            center: Vec2::new(60.0, 72.0),
            radius: 6.0,
            base: 9.0,
        };
        let rock = Rock::new(&region, 7).unwrap().with_sinkholes(vec![hole]);
        let size = Vec2::new(120.0, 110.0);
        let coast = Coast::cut(&rock, Vec2::ZERO, size, 1.0, |at| at.y > 80.0);
        assert!(coast.water.at(hole.center) > 1.0);
        assert!(coast.cliff.at(hole.center) < 0.0);
    }

    #[test]
    fn roofs_stand_over_narrow_cuts_only() {
        let (_, coast) = cove();
        for (i, roof) in coast.roof.data.iter().enumerate() {
            if *roof > 6.0 {
                assert!(roof + 1.0 < coast.ground.data[i]);
            }
        }
        // In the open sea there is none.
        assert!(coast.roof.at(Vec2::new(100.0, 145.0)) < 0.0);
    }

    #[test]
    fn sand_lies_highest_far_from_the_open_sea() {
        let (_, coast) = cove();
        let dry = |coast: &Coast, i: usize| {
            coast.water.data[i] > 1.0 && coast.sand.data[i] > coast.floor.data[i].max(0.0)
        };
        let count = (0..coast.sand.data.len())
            .filter(|i| dry(&coast, *i))
            .count();
        assert!(count > 50, "{count}");
        assert!(coast.sand.at(Vec2::new(100.0, 148.0)) < -1.0);
    }
}
