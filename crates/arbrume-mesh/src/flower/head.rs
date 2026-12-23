//! One inflorescence: its stalks, and where each of its flowers goes.
//!
//! The axis starts at the origin along `x` and bends towards `-z`, the side the plant leans
//! to; the ground is taken to be in the direction `-x`, as it is for an axis that stands up.

use super::bloom::{Bloom, GOLDEN, Stage};
use super::draft::{Draft, Frame, Ring};
use arbrume_core::math::DetMath;
use arbrume_core::rng::Rng;
use arbrume_core::species::{Arrangement, FlowerCell, FlowerKind, Flowers, Inflorescence};
use glam::{Vec3, Vec4};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

/// Drawings tried to come near a number of triangles.
const TRIES: usize = 6;
/// Excess of triangles, as a factor, that a drawing may have.
const SLACK: f32 = 1.15;
/// Share of its outline that the flowers of a head must cover for one body to stand for it.
const SOLID: f32 = 0.25;
/// That share for one body to be better, in a spike, than fewer than [`SPARSE`] of the
/// flowers.
const DENSE: f32 = 0.45;
const SPARSE: f32 = 0.35;
/// Fewest flowers of a head that has more.
const FEWEST: f32 = 3.0;
/// Largest factor on the size of a flower that stands for others.
const MAX_ENLARGEMENT: f32 = 3.2;
/// Radius of the dome that stands for an umbel, as a share of the reach of its flowers.
const CAP: f32 = 0.92;
/// Slices along the axis whose flowers are averaged into the rings of that body.
const SLICES: usize = 4;

/// Position and unit direction of the axis of an inflorescence of `length` at the fraction
/// `t`, bent by `bend` radians.
fn axis_at(length: f32, bend: f32, t: f32) -> (Vec3, Vec3) {
    let steps = 6;
    let mut point = Vec3::ZERO;
    for step in 0..steps {
        let (sin, cos) = (bend * t * (step as f32 + 0.5) / steps as f32).det_sin_cos();
        point += Vec3::new(cos, 0.0, -sin) * (length * t / steps as f32);
    }
    let (sin, cos) = (bend * t).det_sin_cos();
    (point, Vec3::new(cos, 0.0, -sin))
}

/// A stalk that leaves `from` along `direction` and sags by `droop`: its points and its
/// direction at the end.
fn sagging(
    from: Vec3,
    direction: Vec3,
    length: f32,
    droop: f32,
    segments: usize,
) -> (Vec<Vec3>, Vec3) {
    let at = |t: f32| {
        let weight = 1.6 * droop * t;
        (direction * (1.0 - weight).max(0.0) - Vec3::X * weight).normalize_or(direction)
    };
    let fine = segments * 3;
    let (mut point, mut points) = (from, vec![from]);
    for step in 0..fine {
        point += at((step as f32 + 0.5) / fine as f32) * (length / fine as f32);
        if step % 3 == 2 {
            points.push(point);
        }
    }
    (points, at(1.0))
}

/// State of the drawing of one inflorescence.
struct Head<'a> {
    draft: Draft,
    flowers: &'a Flowers,
    rng: Rng,
    /// Triangles per flower drawn.
    budget: f32,
    /// Share of the flowers drawn, and factor on their size that makes up for the others.
    share: f32,
    enlarged: f32,
    /// Flowers met so far, drawn or not.
    met: u32,
}

/// Draws one inflorescence of `flowers` with about `triangles` triangles.
///
/// The stalks cost triangles too, so the share of each flower is corrected until the whole
/// fits. When even the fewest flowers do not, one body stands for all of them if the head is
/// dense; a loose head keeps those few flowers.
pub(super) fn draw(flowers: &Flowers, rng: Rng, triangles: f32) -> Draft {
    let several = flowers.inflorescence.flowers() > 1;
    let mut each = triangles / flowers.inflorescence.flowers() as f32;
    let mut best: Option<Draft> = None;
    let mut smallest: Option<Draft> = None;
    let mut sparse = false;
    for _ in 0..TRIES {
        let draft = arranged(flowers, rng, each);
        let size = (draft.indices.len() / 3) as f32;
        let fits = size <= SLACK * triangles || !several;
        let less = |b: &Draft| draft.indices.len() < b.indices.len();
        if fits && !best.as_ref().is_some_and(less) {
            best = Some(draft);
        } else if !fits && smallest.as_ref().is_none_or(less) {
            smallest = Some(draft);
        }
        if !several || (fits && size > 0.85 * triangles) {
            let spike = flowers.inflorescence.kind == Arrangement::Raceme;
            sparse = spike && each < SPARSE * least(flowers);
            break;
        }
        each *= (triangles / size.max(1.0)).clamp(0.3, 2.0);
    }
    match best {
        Some(best) if !sparse => best,
        best => {
            let (solid, cover) = body(&arranged(flowers, rng, 12.0), triangles);
            let enough = if best.is_some() { DENSE } else { SOLID };
            let head = &flowers.inflorescence;
            let flat = head.kind == Arrangement::Umbel && head.droop < 0.5;
            let whole = arranged(flowers, rng, 12.0);
            best.or(smallest)
                .filter(|_| cover < enough)
                .unwrap_or_else(|| {
                    if flat {
                        cap(&whole, head, triangles)
                    } else {
                        solid
                    }
                })
        }
    }
}

/// Fewest triangles worth spending on one flower: below, fewer and larger flowers stand for
/// all of them.
const fn least(flowers: &Flowers) -> f32 {
    match flowers.flower.kind {
        FlowerKind::Spikelet if flowers.flower.awns.count == 0 => 3.0,
        FlowerKind::Spikelet if flowers.flower.awns.feathery => 12.0,
        FlowerKind::Open => 5.0,
        FlowerKind::Spikelet => 4.0,
        FlowerKind::Bell => 6.0,
        FlowerKind::Tuft => 8.0,
    }
}

fn arranged(flowers: &Flowers, rng: Rng, each: f32) -> Draft {
    let count = flowers.inflorescence.flowers();
    let share = (each / least(flowers)).max(FEWEST / count as f32).min(1.0);
    let share = if count > 1 { share } else { 1.0 };
    let mut head = Head {
        draft: Draft::default(),
        flowers,
        rng,
        budget: each / share,
        share,
        enlarged: (1.0 / share).sqrt().min(MAX_ENLARGEMENT),
        met: 0,
    };
    match flowers.inflorescence.kind {
        Arrangement::Single => head.single(),
        Arrangement::Raceme => head.raceme(),
        Arrangement::Umbel => head.umbel(),
        Arrangement::Panicle => head.panicle(),
    }
    head.draft
}

impl Head<'_> {
    /// Adds the main axis, its radius tapering to `tip` of that at its base.
    fn axis(&mut self, tip: f32) {
        let plan = &self.flowers.inflorescence;
        if plan.length <= 0.0 {
            return;
        }
        let turned = plan.bend_deg.to_radians().abs();
        let segments = if self.budget < 12.0 { 0.35 } else { 0.18 };
        let segments = ((turned / segments).ceil() as u32).clamp(1, 12);
        let points: Vec<Vec3> = (0..=segments)
            .map(|i| {
                let t = i as f32 / segments as f32;
                axis_at(plan.length, plan.bend_deg.to_radians(), t).0
            })
            .collect();
        let radii = [plan.radius, plan.radius * tip];
        let color = Vec3::from(plan.color);
        if self.share < 0.7 {
            self.draft
                .wedge(&points, 1.4 * plan.radius, [color; 2], Vec3::Y);
        } else {
            self.draft.stalk(&points, radii, color, Vec3::Z);
        }
    }

    /// Adds a thin stalk through `points`, as finely as the budget allows.
    fn pedicel(&mut self, points: &[Vec3], radius: f32, facing: Vec3) {
        let green = Vec3::from(self.flowers.inflorescence.color);
        if self.budget >= 50.0 {
            self.draft
                .stalk(points, [radius, 0.8 * radius], green, facing);
        } else {
            let radius = if self.budget < 20.0 { 2.0 } else { 1.4 } * radius;
            self.draft.wedge(points, radius, [green; 2], facing);
        }
    }

    /// Direction that leaves the axis `along` at `angle` radians, at the turn `azimuth`.
    fn outwards(&self, along: Vec3, angle: f32, azimuth: f32) -> Vec3 {
        let wrapped = azimuth - TAU * (azimuth / TAU).round();
        let turn = wrapped * (1.0 - self.flowers.inflorescence.one_sided) - FRAC_PI_2;
        let (sin, cos) = angle.det_sin_cos();
        along * cos + Frame::new(Vec3::ZERO, along, Vec3::Z).radial(turn) * sin
    }

    /// Whether the next flower is drawn, so that `share` of them are, evenly.
    fn takes_next(&mut self) -> bool {
        self.met += 1;
        let before = ((self.met - 1) as f32 * self.share).floor();
        (self.met as f32 * self.share).floor() > before
    }

    /// Adds a flower at `point` along `direction`. `rank` is its age, 0 the youngest and 1
    /// the oldest, and decides its stage when `ordered`.
    fn flower(&mut self, point: Vec3, direction: Vec3, size: f32, rank: f32, ordered: bool) {
        let flowers = self.flowers;
        let (draw, shine, hue) = (self.rng.f32(), self.rng.signed(), self.rng.signed());
        let turn = flowers.orientation_variation_deg.to_radians();
        let axis = self.rng.unit_cone(direction, turn.max(1e-4));
        let hint = self.rng.unit_sphere();
        let order = if ordered {
            (rank + 0.06 * hue).clamp(0.0, 0.999)
        } else {
            draw
        };
        let (stage, mut scale) = if order < flowers.buds {
            (Stage::Bud, 0.45 + 0.55 * order / flowers.buds)
        } else if order >= 1.0 - flowers.faded {
            (Stage::Faded, 1.0)
        } else {
            (Stage::Bloom, 1.0)
        };
        if !ordered {
            scale = scale.max(0.75);
        }
        let varied = flowers.flower.color_variation;
        let shine = 1.0 - varied * (0.5 + 0.5 * shine);
        let bloom = Bloom {
            stage,
            scale: scale * size * self.enlarged,
            tint: shine * Vec3::new(1.0 + 0.3 * varied * hue, 1.0, 1.0 - 0.3 * varied * hue),
            age: rank,
            budget: self.budget,
        };
        let hint = if flowers.flower.kind == FlowerKind::Spikelet {
            Vec3::X + 0.3 * hint
        } else {
            hint
        };
        let frame = Frame::new(point, axis, hint);
        self.draft.bloom(&frame, &flowers.flower, &bloom);
    }

    fn single(&mut self) {
        let plan = &self.flowers.inflorescence;
        self.axis(0.85);
        let (point, along) = axis_at(plan.length, plan.bend_deg.to_radians(), 1.0);
        self.flower(point, along, 1.0, 0.0, false);
    }

    /// Adds the flower at the end of a pedicel that leaves `foot` towards `direction`.
    fn on_pedicel(&mut self, foot: Vec3, direction: Vec3, size: f32, rank: f32, ordered: bool) {
        let plan = &self.flowers.inflorescence;
        if !self.takes_next() {
            return;
        }
        let (mut point, mut end) = (foot, direction);
        if plan.pedicel_length > 0.0 && (self.share > 0.5 || plan.kind != Arrangement::Panicle) {
            let segments = match (plan.droop > 0.2, self.budget >= 30.0) {
                (true, true) => 3,
                (true, false) if self.budget >= 9.0 => 2,
                _ => 1,
            };
            let length =
                plan.pedicel_length * size.clamp(0.4, 1.0) * (1.0 + 0.15 * self.rng.signed());
            let (points, last) = sagging(foot, direction, length, plan.droop, segments);
            self.pedicel(&points, 0.45 * plan.radius, Vec3::X);
            (point, end) = (points[points.len() - 1], last);
        }
        self.flower(point, end, size, rank, ordered);
    }

    fn raceme(&mut self) {
        let plan = &self.flowers.inflorescence;
        self.axis(0.4);
        let nodes = plan.count.div_ceil(plan.per_node);
        let bend = plan.bend_deg.to_radians();
        for index in 0..plan.count {
            let (node, place) = (index / plan.per_node, index % plan.per_node);
            let t = (node as f32 + 0.5 + 0.25 * self.rng.signed()) / nodes as f32;
            let (point, along) = axis_at(plan.length, bend, t);
            let azimuth = plan.divergence_deg.to_radians() * node as f32
                + TAU * place as f32 / plan.per_node as f32
                + 0.2 * self.rng.signed();
            let angle = plan.pedicel_angle_deg.to_radians() * (1.0 - 0.45 * t * t);
            let direction = self.outwards(along, angle, azimuth);
            self.on_pedicel(point, direction, plan.size_along.eval(t), 1.0 - t, true);
        }
    }

    fn umbel(&mut self) {
        let plan = &self.flowers.inflorescence;
        self.axis(0.9);
        let (center, along) = axis_at(plan.length, plan.bend_deg.to_radians(), 1.0);
        let widest = plan.pedicel_angle_deg.to_radians();
        let segments = if self.budget >= 9.0 { 2 } else { 1 };
        for ray in 0..plan.count {
            let share = (ray as f32 + 0.5) / plan.count as f32;
            let angle = widest * share.sqrt() * (1.0 + 0.08 * self.rng.signed());
            let azimuth = GOLDEN * ray as f32 + 0.25 * self.rng.signed();
            let direction = self.outwards(along, angle, azimuth);
            let size = plan.size_along.eval(1.0 - share);
            if plan.branches == 0 {
                self.on_pedicel(center, direction, size, share, false);
                continue;
            }
            let length = plan.pedicel_length * (1.0 + 0.1 * self.rng.signed());
            let bent = -0.25 * share;
            let (points, last) = sagging(center, direction, length, bent.max(-0.9), segments);
            self.pedicel(&points, 0.5 * plan.radius, along);
            self.umbellet(points[points.len() - 1], last, size);
        }
    }

    /// Adds a secondary umbel standing at `center` along `along`.
    fn umbellet(&mut self, center: Vec3, along: Vec3, size: f32) {
        let plan = &self.flowers.inflorescence;
        let widest = plan.pedicel_angle_deg.to_radians() * 1.25;
        let green = Vec3::from(plan.color);
        for flower in 0..plan.branches {
            let share = (flower as f32 + 0.5) / plan.branches as f32;
            let angle = widest * share.sqrt() * (1.0 + 0.15 * self.rng.signed());
            let azimuth = GOLDEN * flower as f32 + 0.4 * self.rng.signed();
            if !self.takes_next() {
                continue;
            }
            let direction = self.outwards(along, angle, azimuth);
            let length = 0.24 * plan.pedicel_length * size;
            let point = center + direction * length;
            if self.budget >= 6.0 {
                let radius = 0.35 * plan.radius;
                self.draft
                    .wedge(&[center, point], radius, [green; 2], Vec3::X);
            }
            let facing = (direction + 0.8 * along).normalize_or(along);
            self.flower(point, facing, size, share, false);
        }
    }

    fn panicle(&mut self) {
        let plan = &self.flowers.inflorescence;
        self.axis(0.25);
        let nodes = plan.branches.div_ceil(plan.per_node);
        let bend = plan.bend_deg.to_radians();
        for index in 0..plan.branches {
            let (node, place) = (index / plan.per_node, index % plan.per_node);
            let t = (node as f32 + 0.3 + 0.2 * self.rng.signed()) / nodes as f32;
            let t = t.clamp(0.0, 1.0);
            let (point, along) = axis_at(plan.length, bend, t);
            let azimuth = plan.divergence_deg.to_radians() * node as f32
                + TAU * place as f32 / plan.per_node as f32
                + 0.35 * self.rng.signed();
            let angle = plan.branch_angle_deg.to_radians() * (1.0 + 0.2 * self.rng.signed());
            let direction = self.outwards(along, angle * (1.0 - 0.4 * t), azimuth);
            let reach = plan.size_along.eval(t) * (1.0 + 0.2 * self.rng.signed());
            self.branch(point, direction, plan.branch_length * reach);
        }
    }

    /// Adds a branch of a panicle with its flowers.
    fn branch(&mut self, foot: Vec3, direction: Vec3, length: f32) {
        let plan: &Inflorescence = &self.flowers.inflorescence;
        let segments = match plan.droop {
            droop if droop < 0.1 || self.share < 0.6 => 1,
            _ => 3,
        };
        let (points, _) = sagging(foot, direction, length, plan.droop, segments);
        let next = (self.met as f32 * self.share).floor();
        if ((self.met + plan.count) as f32 * self.share).floor() > next {
            self.pedicel(&points, 0.45 * plan.radius, Vec3::X);
        }
        let bare = if length > 4.0 * plan.pedicel_length {
            0.25
        } else {
            0.1
        };
        for flower in 0..plan.count {
            let t = bare + (1.0 - bare) * (flower as f32 + 1.0) / plan.count as f32;
            let at = t * segments as f32;
            let low = (at as usize).min(segments - 1);
            let point = points[low].lerp(points[low + 1], at - low as f32);
            let along = (points[low + 1] - points[low]).normalize_or(direction);
            let last = flower + 1 == plan.count;
            let angle = if last {
                0.0
            } else {
                plan.pedicel_angle_deg.to_radians()
            };
            let azimuth = PI * flower as f32 + 0.8 * self.rng.signed();
            let side = Frame::new(point, along, Vec3::Z).radial(azimuth);
            let (sin, cos) = angle.det_sin_cos();
            self.on_pedicel(point, along * cos + side * sin, 1.0, 0.5, false);
        }
    }
}

/// The rays that stand for the umbel `model` of `head`, one triangle each and at most about
/// `triangles` with the stalk: a dome as wide as its flowers, every other ray in its
/// middle, of the colours of the flowers there and around.
fn cap(model: &Draft, head: &Inflorescence, triangles: f32) -> Draft {
    let ends = |(a, b): (f32, f32), p: &Vec3| (a.min(p.x), b.max(p.x));
    let (low, high) = model.positions.iter().fold((f32::MAX, f32::MIN), ends);
    let upper = || {
        let points = model.positions.iter().zip(&model.colors);
        points.filter(|(point, _)| point.x > low.midpoint(high))
    };
    let count = upper().count().max(1) as f32;
    let center = upper().map(|(point, _)| *point).sum::<Vec3>() / count;
    let reach = |point: Vec3| (point - center).reject_from(Vec3::X).length();
    let radius = CAP * upper().map(|(p, _)| reach(*p)).fold(0.0, f32::max);
    let mean = |outside: bool| {
        let (mut sum, mut count) = (Vec4::ZERO, 0.0);
        for (point, color) in upper().filter(|(p, _)| (reach(**p) > 0.6 * radius) == outside) {
            sum += color.extend(point.x);
            count += 1.0;
        }
        sum / f32::max(count, 1.0)
    };
    let (inner, outer) = (mean(false), mean(true));
    let top = Vec3::new(high, center.y, center.z);
    let frame = Frame::new(Vec3::new(outer.w, center.y, center.z), Vec3::X, Vec3::Z);
    let mut draft = Draft::default();
    let foot = Vec3::X * low;
    let stalk = Vec3::from(head.color);
    draft.wedge(&[foot, top], 1.5 * head.radius, [stalk; 2], Vec3::Z);
    let rays = (triangles as u32).saturating_sub(1).clamp(5, 9);
    for ray in 0..rays {
        let (from, to, half) = [(0.4, 1.0, 0.55), (-0.1, 0.62, 0.7)][ray as usize % 2];
        let at = |share: f32, side: f32| {
            let azimuth = TAU * (ray as f32 + side) / rays as f32;
            let (rim, out) = (frame.origin, frame.radial(azimuth) * (radius * share));
            top.lerp(rim, share * share) + out
        };
        let color = if ray % 2 == 0 { outer } else { inner }.truncate();
        let corners = [at(from, 0.0), at(to, -half), at(to, half)];
        draft.triangle(corners, [color; 3], FlowerCell::Petal);
    }
    draft
}

/// The body that stands for `model` with at most about `triangles` triangles: rings around
/// the mean of the surface in slices along the axis, of its colour, and thinner than its
/// outline where the surface covers little of it. Also returns that share, averaged over the
/// slices.
fn body(model: &Draft, triangles: f32) -> (Draft, f32) {
    let (low, high) = model
        .positions
        .iter()
        .fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.x), b.max(p.x)));
    let slices = if triangles >= 20.0 { SLICES } else { 2 };
    let depth = ((high - low) / slices as f32).max(1e-9);
    let mut sums = vec![(0.0_f32, Vec3::ZERO, Vec3::ZERO, 0.0_f32); slices];
    let faces = || model.indices.as_chunks::<3>().0.iter();
    let corners = |face: &[u32; 3], of: &[Vec3]| face.map(|i| of[i as usize]);
    let slice_of = |center: Vec3| (((center.x - low) / depth) as usize).min(slices - 1);
    for face in faces() {
        let [a, b, c] = corners(face, &model.positions);
        let (area, center) = (0.5 * (b - a).cross(c - a).length(), (a + b + c) / 3.0);
        let sum = &mut sums[slice_of(center)];
        sum.0 += area;
        sum.1 += area * center;
        sum.2 += area * corners(face, &model.colors).into_iter().sum::<Vec3>() / 3.0;
    }
    for face in faces() {
        let [a, b, c] = corners(face, &model.positions);
        let (area, center) = (0.5 * (b - a).cross(c - a).length(), (a + b + c) / 3.0);
        let sum = &mut sums[slice_of(center)];
        let offset = center - sum.1 / sum.0.max(1e-12);
        sum.3 += area * (offset.y * offset.y + offset.z * offset.z);
    }
    let mut covered = 0.0;
    let mut rings: Vec<Ring> = sums
        .iter()
        .filter(|sum| sum.0 > 1e-12)
        .map(|&(area, center, color, spread)| {
            let reach = 1.5 * (spread / area).sqrt();
            let cover = 1.0 - (-0.25 * area / (reach * depth).max(1e-12)).det_exp();
            covered += cover / slices as f32;
            Ring {
                center: center / area,
                radius: (reach * cover.det_powf(0.75)).max(1e-5),
                color: color / area,
            }
        })
        .collect();
    let mut draft = Draft::default();
    let (Some(&first), Some(&last)) = (rings.first(), rings.last()) else {
        return (draft, 1.0);
    };
    let end = |ring: Ring, x: f32| Ring {
        center: Vec3::new(x, ring.center.y, ring.center.z),
        radius: 0.0,
        ..ring
    };
    rings.insert(0, end(first, low));
    rings.push(end(last, high));
    let sides = if triangles >= 50.0 { 5 } else { 3 };
    let frame = Frame::new(Vec3::ZERO, Vec3::X, Vec3::Z);
    draft.swept(&frame, &rings, sides, FlowerCell::Petal);
    (draft, covered)
}
