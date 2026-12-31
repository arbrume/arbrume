//! The coast in plan: the sea cuts inland from the first shore, fast along joints and through
//! the fill of sinkholes, slowly where headlands or stacks shelter the rock from the swell.
//!
//! What it cuts at the waterline opens to the sky where the roof is too wide to stand. What
//! is left over a narrow cut is an arch or a cave; the sinkholes that a cave reaches light it.

use arbrume_core::math::DetMath;
use arbrume_core::noise3::{fbm3, gradient3};
use glam::Vec2;
use rayon::prelude::*;

use crate::filed::Filed;
use crate::map::{Map, signed_distance, travel};
use crate::region::RegionError;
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
/// Way from its edge at which a sinkhole still matters, in meters.
const BESIDE: f32 = 16.0;
/// Way over open water past which land no longer shelters a place, in meters.
const FETCH: f32 = 400.0;
/// Way within which even a thin stack is met, in meters.
const NEAR: f32 = 80.0;
/// Length of coast that shares its sand, in meters.
const SHARED: f32 = 400.0;
/// Height at which a vault starts, over the sea.
pub(crate) const SPRING: f32 = 1.2;

/// The coast that the sea has cut, in plan.
#[derive(Debug, Clone)]
pub struct Coast {
    pub(crate) holes: Filed<Sinkhole>,
    /// Distance to the nearest place open to the sky and cut by the sea: positive in the land
    /// and under roofs, negative in the open.
    pub cliff: Map,
    /// Half the width of the land about a place, up to [`STOUT`]: small in fins and stacks.
    pub girth: Map,
    /// Distance to the nearest rock at the waterline: positive where the sea came, negative in
    /// the rock.
    pub water: Map,
    /// Height of the roof over what the sea has cut. It goes on up to 8 cells past its edge;
    /// farther off it is a value under the sea.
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
    /// Lets the sea work on the land of [`Rock::land`] in a box of `size` meters from `origin`,
    /// in cells of `cell` meters. `sea` tells where it stands at the start.
    ///
    /// # Errors
    /// As [`Self::cut_into`].
    pub fn cut(
        rock: &Rock,
        origin: Vec2,
        size: Vec2,
        cell: f32,
        sea: impl Fn(Vec2) -> bool + Sync,
    ) -> Result<Self, RegionError> {
        let count = [size.x, size.y].map(|s| (s / cell).ceil().max(4.0) as usize);
        let ground = Map::from_fn(count, cell, origin, |at| rock.land(at));
        Self::cut_into(rock, ground, |at| if sea(at) { 0.0 } else { 1.0 })
    }

    /// Lets the sea work on land of the heights `ground`, on the same grid. `hold` is 0 where the
    /// sea stands at the start and elsewhere a factor on the resistance of the rock:
    /// `f32::INFINITY` keeps a place. Under the first sea, `ground` goes on as beside it.
    ///
    /// # Errors
    /// [`RegionError::Retreat`] when the retreat of the region is more than 320 cells, the
    /// farthest that the sea can cut.
    pub fn cut_into(
        rock: &Rock,
        ground: Map,
        hold: impl Fn(Vec2) -> f32 + Sync,
    ) -> Result<Self, RegionError> {
        let (retreat, most) = (rock.region().coast.retreat, STEPS as f32 * ground.cell);
        if retreat > most {
            return Err(RegionError::Retreat { retreat, most });
        }
        let (count, cell, origin) = (ground.size, ground.cell, ground.origin);
        let size = Vec2::new(count[0] as f32, count[1] as f32) * cell;
        let holes = rock.sinkholes(origin - 30.0, origin + size + 30.0);
        let holes = Filed::new(holes, |h| (h.center, h.radius.max(h.base) + BESIDE));
        let left = ground.map(|i, height| {
            let at = ground.place(i);
            let hold = hold(at);
            if hold <= 0.0 {
                return 0.0;
            }
            // Of low land there is less to take away.
            let tall = smoothstep(0.0, 0.6, height / rock.region().ground.height);
            hold * rock.resistance(at, holes.near(at)) * mix(0.35, 1.0, tall)
        });
        let cut = wear(rock, left);
        let roof = roofs(rock, &cut, &ground, &holes);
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
        Ok(Self {
            holes,
            girth: girth(&cliff).blur(1.5),
            cliff: cliff.blur(0.8),
            water: water.blur(0.8),
            // Past its lip a roof goes on, so that the face above ends there and does not hang down.
            roof: spread(&roof)
                .map(|i, h| h.min(ground.data[i] - LID).max(-2.0))
                .blur(0.6),
            ground,
            soil,
            floor: floor.blur(0.8),
            sand: sand.blur(1.0),
        })
    }
}

impl Coast {
    /// The sinkholes about it.
    #[must_use]
    pub fn sinkholes(&self) -> &[Sinkhole] {
        self.holes.all()
    }

    /// Height of the land at a place: a fin or stack too slender for its height has broken off.
    #[must_use]
    pub fn top(&self, at: Vec2) -> f32 {
        let (girth, ground) = (self.girth.at(at), self.ground.at(at));
        let slim = 1.0 - smoothstep(0.8 * STOUT, STOUT, girth);
        ground - slim * (ground - 5.0 - 3.4 * girth).max(0.0)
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

/// Runs the work of the sea: `left` holds the resistance of each cell, 0 for the sea.
fn wear(rock: &Rock, mut left: Map) -> Cut {
    let mut when = left.map(|_, r| if r > 0.0 { f32::INFINITY } else { 0.0 });
    let rate = rock.region().coast.retreat / (left.cell * STEPS as f32);
    let swell = Swell::new(rock);
    for step in 0..STEPS {
        let front: Vec<(usize, f32)> = (0..left.data.len())
            .into_par_iter()
            .filter(|i| left.data[*i] > 0.0 && left.data[*i].is_finite())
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
                        _ if far > FETCH => return *weight,
                        None => return *weight,
                        Some(n) if left.data[n] > 0.0 => break,
                        // Far off, where only large things shelter, the steps grow.
                        Some(_) => far += stride * (far / NEAR).max(1.0),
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
fn roofs(rock: &Rock, cut: &Cut, ground: &Map, holes: &Filed<Sinkhole>) -> Map {
    let coast = &rock.region().coast;
    let mut open = cut.when.map(|i, _| {
        let at = rock.wavering(cut.when.place(i));
        let first = cut.when.data[i] <= 0.0;
        cut.is_sea(i)
            && (first
                || holes
                    .near(at)
                    .iter()
                    .any(|h| at.distance(h.center) < h.radius))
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
    // The swell of the open sea does not reach a pond in the land.
    let taken = |i: &usize| sky.data[*i] && cut.when.data[*i] > 0.0 && far.data[*i].is_finite();
    let ways: Vec<(Vec2, f32)> = (0..far.data.len())
        .filter(taken)
        .map(|i| (far.place(i), far.data[i]))
        .collect();
    let shores = shores(&far, &ways, 1.0 - region.beach.sand);
    if shores.is_empty() {
        return floor.map(|_, h| h - 1.0);
    }
    let height = far.map(|i, way| {
        if way.is_infinite() {
            return f32::NEG_INFINITY;
        }
        let at = far.place(i);
        let swash = 0.35 * gradient3((at / 14.0).extend(0.0), rock.seed(36));
        beach(&region.beach, way - shore_at(&shores, at) + 3.0 * swash)
    });
    spread(&height)
}

/// Way of the waves to the waterline, about places spread over the grid: `sea` is the share of
/// what the sea took there that stays under water.
fn shores(far: &Map, ways: &[(Vec2, f32)], sea: f32) -> Vec<(Vec2, f32)> {
    let size = Vec2::new(far.size[0] as f32, far.size[1] as f32) * far.cell;
    let count = (size / SHARED).round().max(Vec2::ONE);
    let part = size / count;
    (0..(count.x * count.y) as usize)
        .into_par_iter()
        .filter_map(|k| {
            let cell = Vec2::new(k as f32 % count.x, (k as f32 / count.x).floor());
            let low = far.origin + cell * part;
            let inside = |at: Vec2| at.cmpge(low).all() && at.cmplt(low + part).all();
            let mut own: Vec<f32> = (ways.iter().filter(|w| inside(w.0))).map(|w| w.1).collect();
            own.sort_unstable_by(f32::total_cmp);
            let middle = low + 0.5 * part;
            own.get((sea * own.len() as f32) as usize)
                .map(|way| (middle, *way))
        })
        .collect()
}

/// That way at a place, blended from the places about it.
fn shore_at(shores: &[(Vec2, f32)], at: Vec2) -> f32 {
    let (mut sum, mut weights) = (0.0, 0.0);
    for (place, way) in shores {
        let t = place.distance(at) / (0.5 * SHARED);
        let weight = (-t * t).det_exp() + 1e-12;
        sum += weight * way;
        weights += weight;
    }
    sum / weights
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

/// Carries heights a few cells past their edge, so that the edge is hidden in the rock or the air.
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
        let coast = Coast::cut(&rock, Vec2::ZERO, size, 1.0, |at| at.y > 120.0).unwrap();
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
        let coast = Coast::cut(&rock, Vec2::ZERO, size, 1.0, |at| at.y > 80.0).unwrap();
        assert!(coast.water.at(hole.center) > 1.0);
        assert!(coast.cliff.at(hole.center) < 0.0);
    }

    #[test]
    fn a_coast_of_ones_own_keeps_what_is_held_and_opens_at_its_valley() {
        let region = Region::named("algarve_like").unwrap();
        let rock = Rock::new(&region, 7).unwrap();
        let valley = |at: Vec2| (at.x - 250.0).abs() < 40.0;
        let ground = Map::from_fn([400, 200], 1.0, Vec2::ZERO, |at| {
            if valley(at) { 3.0 } else { rock.land(at) }
        });
        let coast = Coast::cut_into(&rock, ground, |at| match at {
            _ if at.y > 160.0 => 0.0,
            _ if at.x < 60.0 => f32::INFINITY,
            _ => 1.0,
        })
        .unwrap();
        let lost = |low: f32, high: f32| {
            let columns = (low as i32..high as i32).map(|x| {
                let sea = |z: &i32| coast.water.at(Vec2::new(x as f32, *z as f32)) > 0.0;
                (0..160).filter(sea).count() as f32
            });
            columns.sum::<f32>() / (high - low)
        };
        assert!(lost(2.0, 55.0) < 1.0, "{}", lost(2.0, 55.0));
        let (open, beside) = (lost(215.0, 285.0), lost(80.0, 200.0));
        assert!(open > 1.2 * beside, "{open} {beside}");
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

    #[test]
    fn a_pond_in_the_land_leaves_the_beaches_of_the_shore() {
        let region = Region::named("algarve_like").unwrap();
        let rock = Rock::new(&region, 7).unwrap();
        let size = Vec2::new(200.0, 700.0);
        let dry = |pond: f32| {
            let sea = |at: Vec2| at.y > 560.0 || at.distance(Vec2::new(100.0, 100.0)) < pond;
            let coast = Coast::cut(&rock, Vec2::ZERO, size, 2.0, sea).unwrap();
            (0..coast.sand.data.len())
                .filter(|i| coast.sand.place(*i).y > 400.0 && coast.sand.data[*i] > 0.0)
                .count()
        };
        let (without, with) = (dry(0.0), dry(30.0));
        assert!(without > 50, "{without}");
        assert!(with > without / 2, "{with} of {without}");
    }

    #[test]
    fn a_retreat_past_the_reach_of_the_grid_is_refused() {
        let mut region = Region::named("algarve_like").unwrap();
        region.coast.retreat = 200.0;
        let rock = Rock::new(&region, 7).unwrap();
        let cut = |cell| Coast::cut(&rock, Vec2::ZERO, Vec2::splat(20.0), cell, |at| at.y > 10.0);
        assert_eq!(
            cut(0.5).unwrap_err(),
            RegionError::Retreat {
                retreat: 200.0,
                most: 160.0
            }
        );
        assert!(cut(1.0).is_ok());
    }
}
