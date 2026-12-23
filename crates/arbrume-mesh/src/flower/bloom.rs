//! One flower, drawn with about as many triangles as it is given.
//!
//! Detail follows a budget rather than a list of levels: a petal is a grid of quads as long
//! as the budget allows one, then a single quad; below that there are fewer and wider petals,
//! and at last the whole corolla is a fan around the centre. The outline and the mean colour
//! stay those of the flower.

use super::draft::{Draft, Frame, Petal};
use arbrume_core::math::DetMath;
use arbrume_core::species::{FadedForm, Flower, FlowerCell, FlowerKind, PetalShape};
use glam::Vec3;
use std::f32::consts::{PI, TAU};

/// Age of a flower.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Stage {
    Bud,
    Bloom,
    Faded,
}

/// What distinguishes one flower from the others of its inflorescence.
#[derive(Debug, Clone, Copy)]
pub(super) struct Bloom {
    pub stage: Stage,
    /// Factor on the size of the flower.
    pub scale: f32,
    /// Factor on its colours.
    pub tint: Vec3,
    /// Share of the aged colour, in `[0, 1]`.
    pub age: f32,
    /// Triangles to spend on it, about.
    pub budget: f32,
}

/// Golden angle in radians, by which successive hairs are turned.
pub(super) const GOLDEN: f32 = 2.399_963;

/// Smallest budget of a flower whose stamens, and whose sepals, are drawn.
const STAMEN_BUDGET: f32 = 110.0;
const SEPAL_BUDGET: f32 = 70.0;

/// Fewest petals a flower with many keeps before it becomes a fan.
const FEWEST_PETALS: f32 = 6.0;

fn color(rgb: [f32; 3]) -> Vec3 {
    Vec3::from(rgb)
}

/// Rows and columns of quads of a petal that may take `triangles`.
fn grid(shape: PetalShape, petals: u32, triangles: f32) -> (u32, u32) {
    let split = shape == PetalShape::Split;
    let steps: &[(u32, u32)] = match (split, petals) {
        (true, _) => &[(4, 4), (3, 4), (2, 4), (2, 2)],
        (_, 0..=9) => &[(5, 4), (4, 4), (3, 2), (2, 2), (2, 1)],
        _ => &[(3, 2), (2, 2), (2, 1)],
    };
    let fits = |&&(spans, cells): &&(u32, u32)| (2 * spans * cells) as f32 <= triangles;
    steps.iter().find(fits).copied().unwrap_or((1, 1))
}

impl Draft {
    /// Adds the flower `flower` standing in `frame`, whose `x` is its axis.
    pub(super) fn bloom(&mut self, frame: &Frame, flower: &Flower, bloom: &Bloom) {
        match (flower.kind, bloom.stage) {
            (FlowerKind::Spikelet, _) => self.spikelet(frame, flower, bloom),
            (FlowerKind::Tuft, _) => {
                let polar = flower.opening_deg.to_radians();
                let hair = color(flower.color) * bloom.tint;
                self.hairs(frame, flower, bloom, (flower.petals, polar, hair));
            }
            (_, Stage::Bud) => self.bud(frame, flower, bloom),
            (_, Stage::Faded) => self.faded(frame, flower, bloom),
            (FlowerKind::Bell, Stage::Bloom) => self.bell(frame, flower, bloom),
            (FlowerKind::Open, Stage::Bloom) => self.open(frame, flower, bloom),
        }
    }

    fn open(&mut self, frame: &Frame, flower: &Flower, bloom: &Bloom) {
        let size = flower.size * bloom.scale;
        let mut outer = color(flower.color);
        if let Some(aged) = flower.aged_color {
            outer = outer.lerp(color(aged), bloom.age);
        }
        let outer = outer * bloom.tint;
        let inner = flower.base_color.map_or(outer, |c| color(c) * bloom.tint);
        let spread = 0.7 * bloom.budget;
        let opening = flower.opening_deg.to_radians();
        let bend = flower.curvature_deg.to_radians();
        let reach = opening + 0.4 * bend;
        if spread < 2.0 * FEWEST_PETALS.min(flower.petals as f32) {
            if bloom.budget >= 4.5 && flower.petals > 2 {
                self.star(frame, flower, bloom, [inner, outer]);
                return;
            }
            let sides = (bloom.budget as u32).clamp(3, 6);
            let (sin, cos) = reach.det_sin_cos();
            let share = flower.center.radius.min(1.0);
            let middle = inner
                .lerp(outer, 0.4)
                .lerp(color(flower.center.color), share);
            let rim = [0.75 * size * cos, size * (0.9 * sin + 0.1)];
            self.fan(frame, (0.0, middle), (rim, outer), sides, FlowerCell::Petal);
            return;
        }
        let kept = (0.5 * spread).floor().min(flower.petals as f32) as u32;
        let widened = flower.petals as f32 / kept.max(1) as f32;
        let (spans, cells) = grid(flower.shape, kept, spread / kept.max(1) as f32);
        let spans = if flower.petals < 3 {
            spans.max(2)
        } else {
            spans
        };
        let each = kept.div_ceil(flower.layers);
        for petal in 0..kept {
            let (layer, place) = (petal / each, petal % each);
            let inside = layer as f32 / flower.layers as f32;
            let uneven = 0.06 * (((petal * 7) % 5) as f32 - 2.0) / 2.0;
            let turn = TAU * (place as f32 + 0.5 * (layer % 2) as f32 + uneven) / each as f32;
            let length = size * (1.0 - 0.5 * inside) * (1.0 + uneven);
            let blade = Petal {
                length,
                width: size * flower.width_ratio * widened * (1.0 - 0.3 * inside),
                shape: flower.shape,
                opening: opening * (1.0 - 0.75 * inside) + uneven,
                bend,
                cup: flower.cup,
                start: 0.6 * flower.center.radius.min(0.6) * size,
                colors: [inner, outer * (1.0 - 1.2 * uneven.abs())],
                spans,
                cells,
                cell: FlowerCell::Petal,
            };
            self.petal(
                &frame.at(frame.origin + frame.x * (0.01 * size * uneven)),
                turn,
                &blade,
            );
        }
        self.center(frame, flower, bloom);
        if bloom.budget >= SEPAL_BUDGET {
            self.sepals(frame, flower, bloom);
        }
    }

    /// Adds the coarsest flower that still has petals: one triangle each, and a centre when
    /// the budget allows one.
    fn star(&mut self, frame: &Frame, flower: &Flower, bloom: &Bloom, colors: [Vec3; 2]) {
        let size = flower.size * bloom.scale;
        let centered = bloom.budget >= 8.0;
        let spare = bloom.budget - if centered { 3.0 } else { 0.0 };
        let kept = (spare.round() as u32).clamp(4, flower.petals.clamp(4, 7));
        let opening = flower.opening_deg.to_radians() + 0.4 * flower.curvature_deg.to_radians();
        let (sin, cos) = opening.det_sin_cos();
        let half = (0.5 * flower.width_ratio * flower.petals as f32 / kept as f32).min(0.55);
        for petal in 0..kept {
            let radial = frame.radial(TAU * petal as f32 / kept as f32);
            let end = frame.origin + (frame.x * cos + radial * sin) * (0.95 * size);
            let across = frame.x.cross(radial) * (half * size);
            let points = [frame.origin, end - across, end + across];
            self.triangle(points, [colors[0], colors[1], colors[1]], FlowerCell::Petal);
        }
        let center = &flower.center;
        let stamens = f32::from(u8::from(center.stamens > 0));
        let radius = center.radius.max(0.6 * stamens * center.stamen_length) * size;
        if centered && radius > 0.0 {
            let middle = color(center.color).lerp(color(center.stamen_color), 0.5 * stamens);
            let rim = [0.45 * radius * cos.max(0.0) + 0.05 * size, 1.2 * radius];
            let top = rim[0] + center.height * center.radius * size;
            self.fan(frame, (top, middle), (rim, middle), 3, FlowerCell::Grain);
        }
    }

    /// Adds the disc and the stamens of `flower`.
    fn center(&mut self, frame: &Frame, flower: &Flower, bloom: &Bloom) {
        let (center, size) = (&flower.center, flower.size * bloom.scale);
        let (disc, anther) = (color(center.color), color(center.stamen_color));
        let radius = center.radius * size;
        let height = center.height * radius;
        if center.stamens > 0 && bloom.budget < STAMEN_BUDGET {
            let rim = [
                0.5 * center.stamen_length * size,
                0.6 * center.stamen_length * size,
            ];
            let sides = (0.12 * bloom.budget).clamp(4.0, 8.0) as u32;
            self.fan(
                frame,
                (height.max(0.3 * rim[1]), disc),
                (rim, anther),
                sides,
                FlowerCell::Grain,
            );
            return;
        }
        if radius > 0.0 {
            let sides = (0.08 * bloom.budget).clamp(4.0, 12.0) as u32;
            let shade = 0.75 * disc;
            if bloom.budget < SEPAL_BUDGET {
                self.fan(
                    frame,
                    (height, disc),
                    ([0.0, radius], shade),
                    sides,
                    FlowerCell::Grain,
                );
            } else {
                let rings = [
                    ([0.0, radius], shade),
                    ([0.7 * height, 0.75 * radius], disc),
                    ([height, 0.0], disc),
                ];
                self.turned(frame, &rings, sides, 0.0, FlowerCell::Grain);
            }
        }
        for stamen in 0..center.stamens {
            let share = (stamen as f32 + 0.5) / center.stamens as f32;
            let radial = frame.radial(GOLDEN * stamen as f32);
            let lean = 0.35 + 0.75 * share.sqrt();
            let (sin, cos) = lean.det_sin_cos();
            let along = frame.x * cos + radial * sin;
            let length = center.stamen_length * size * (0.75 + 0.25 * share);
            let foot = frame.origin + radial * (0.5 * radius) + frame.x * (0.4 * height);
            let top = foot + along * length;
            let pale = anther.lerp(Vec3::splat(0.6), 0.4);
            self.wedge(&[foot, top], 0.012 * size, [pale; 2], radial);
            let head = Frame::new(top - along * (0.02 * size), along, radial);
            let knob = [([0.0, 0.028 * size], anther), ([0.075 * size, 0.0], anther)];
            self.turned(&head, &knob, 3, 0.0, FlowerCell::Petal);
        }
    }

    /// Adds the sepals under the petals of `flower`.
    fn sepals(&mut self, frame: &Frame, flower: &Flower, bloom: &Bloom) {
        let size = flower.size * bloom.scale;
        let green = color(flower.sepal_color);
        let length = flower.sepal_length * size;
        for sepal in 0..flower.sepals {
            let blade = Petal {
                length,
                width: (0.4 * length)
                    .max(1.3 * TAU * 0.3 * flower.center.radius * size / flower.sepals as f32),
                shape: PetalShape::Pointed,
                opening: (flower.opening_deg + 6.0).min(100.0).to_radians(),
                bend: 0.6 * flower.curvature_deg.to_radians(),
                cup: 0.3,
                start: 0.5 * flower.center.radius.min(0.6) * size,
                colors: [0.8 * green, green],
                spans: 2,
                cells: 1,
                cell: FlowerCell::Petal,
            };
            let turn = TAU * (sepal as f32 + 0.5) / flower.sepals as f32;
            self.petal(
                &frame.at(frame.origin - frame.x * (0.03 * size)),
                turn,
                &blade,
            );
        }
    }

    fn bell(&mut self, frame: &Frame, flower: &Flower, bloom: &Bloom) {
        let size = flower.size * bloom.scale;
        let half = 0.5 * flower.width_ratio * size;
        let outer = flower.aged_color.map_or(color(flower.color), |aged| {
            color(flower.color).lerp(color(aged), bloom.age)
        }) * bloom.tint;
        let inner = flower.base_color.map_or(outer, |c| color(c) * bloom.tint);
        let (sin, cos) = flower.curvature_deg.to_radians().det_sin_cos();
        let mouth = [size * (0.8 + 0.2 * cos), half + 0.2 * size * sin];
        let fine = [
            ([0.0, 0.3 * half], inner),
            ([0.12 * size, 0.75 * half], inner),
            ([0.45 * size, 0.98 * half], inner.lerp(outer, 0.7)),
            ([0.8 * size, half], outer),
            (mouth, outer),
        ];
        let lobes = 2 * flower.petals.max(2);
        let step = |rings: usize| (2 * (rings - 1)) as f32;
        if bloom.budget >= step(fine.len()) * lobes as f32 {
            self.turned(frame, &fine, lobes, 0.85, FlowerCell::Petal);
        } else if bloom.budget >= 24.0 {
            let sides = ((bloom.budget / 6.0) as u32).min(lobes);
            let rings = [fine[0], fine[1], fine[3], fine[4]];
            let lobed = if sides == lobes { 0.85 } else { 0.0 };
            self.turned(frame, &rings, sides, lobed, FlowerCell::Petal);
        } else {
            let sides = if bloom.budget >= 8.0 { 4 } else { 3 };
            let foot = ([0.02 * size, 0.65 * half], inner);
            if bloom.budget >= 16.0 {
                self.turned(
                    frame,
                    &[foot, fine[2], fine[4]],
                    sides,
                    0.0,
                    FlowerCell::Petal,
                );
            } else {
                self.turned(frame, &[foot, fine[4]], sides, 0.0, FlowerCell::Petal);
            }
        }
        if flower.center.radius > 0.0 && bloom.budget >= SEPAL_BUDGET {
            let throat = color(flower.center.color);
            let rim = ([0.7 * size, 0.97 * half], throat.lerp(outer, 0.4));
            self.fan(
                frame,
                (0.3 * size, throat),
                rim,
                lobes / 2,
                FlowerCell::Grain,
            );
        }
        if flower.sepals > 0 && bloom.budget >= SEPAL_BUDGET {
            let green = color(flower.sepal_color);
            let length = flower.sepal_length * size;
            let cup = [
                ([-0.02 * size, 0.2 * half], 0.8 * green),
                ([0.3 * length, 0.85 * half], green),
                ([length, 1.12 * half], green),
            ];
            self.turned(
                frame,
                &cup,
                2 * flower.sepals.max(2),
                0.9,
                FlowerCell::Petal,
            );
        }
    }

    /// Adds a closed ovoid of `length` and largest radius `radius`, from its base colour to
    /// that of its tip.
    fn ovoid(&mut self, frame: &Frame, size: [f32; 2], colors: [Vec3; 2], budget: f32) {
        let [length, radius] = size;
        let sides = if budget >= 40.0 { 6 } else { 3 };
        let middle = colors[0].lerp(colors[1], 0.2);
        if budget >= 24.0 {
            let rings = [
                ([0.0, 0.35 * radius], colors[0]),
                ([0.35 * length, radius], middle),
                (
                    [0.75 * length, 0.7 * radius],
                    colors[0].lerp(colors[1], 0.65),
                ),
                ([length, 0.0], colors[1]),
            ];
            self.turned(frame, &rings, sides, 0.0, FlowerCell::Petal);
        } else {
            let rings = [
                ([0.0, 0.0], colors[0]),
                ([0.45 * length, radius], middle),
                ([length, 0.0], colors[1]),
            ];
            self.turned(frame, &rings, 3, 0.0, FlowerCell::Petal);
        }
    }

    fn bud(&mut self, frame: &Frame, flower: &Flower, bloom: &Bloom) {
        let size = flower.size * bloom.scale;
        let disc = 0.6 * flower.center.radius * size;
        let shape = if flower.kind == FlowerKind::Bell {
            [0.7 * size, 0.38 * flower.width_ratio * size]
        } else {
            [(0.5 * size).max(2.0 * disc), (0.2 * size).max(disc)]
        };
        let petal = color(flower.color) * bloom.tint;
        self.ovoid(
            frame,
            shape,
            [color(flower.sepal_color), petal],
            bloom.budget,
        );
    }

    fn faded(&mut self, frame: &Frame, flower: &Flower, bloom: &Bloom) {
        let size = flower.size * bloom.scale;
        let brown = color(flower.faded_color);
        match flower.faded {
            FadedForm::Pod => {
                let slender = 0.5 * flower.width_ratio.min(0.5);
                let shape = [size, (0.5 * slender * size).max(0.05 * size)];
                self.ovoid(frame, shape, [0.8 * brown, brown], bloom.budget);
            }
            FadedForm::Clock => {
                let hairs = (0.4 * bloom.budget).clamp(8.0, 70.0) as u32;
                self.hairs(frame, flower, bloom, (hairs, 0.9 * PI, brown));
                let core = [0.16 * size, 0.08 * size];
                self.ovoid(frame, core, [0.3 * brown; 2], 0.3 * bloom.budget);
            }
            FadedForm::Wilted => {
                let count = (0.25 * bloom.budget).clamp(3.0, flower.petals.max(3) as f32) as u32;
                for petal in 0..count {
                    let blade = Petal {
                        length: 0.6 * size,
                        width: 0.4 * size * flower.width_ratio,
                        shape: PetalShape::Pointed,
                        opening: 0.5,
                        bend: 1.7,
                        cup: 0.6,
                        start: 0.0,
                        colors: [0.8 * brown, brown],
                        spans: 2,
                        cells: 1,
                        cell: FlowerCell::Petal,
                    };
                    self.petal(frame, GOLDEN * petal as f32, &blade);
                }
                let radius = (0.5 * flower.center.radius).max(0.12) * size;
                let green = color(flower.sepal_color).lerp(brown, 0.4);
                self.ovoid(frame, [2.0 * radius, radius], [green; 2], bloom.budget);
            }
        }
    }

    /// Adds `hairs = (count, polar, color)`: tufts of hair spread over a cap of half-angle
    /// `polar` around the axis, as long as `flower`. They are lit from above, as light
    /// goes through them, and their front faces look up.
    fn hairs(&mut self, frame: &Frame, flower: &Flower, bloom: &Bloom, hairs: (u32, f32, Vec3)) {
        let (count, polar, color) = hairs;
        let size = flower.size * bloom.scale;
        let kept = (0.4 * bloom.budget).clamp(3.0, count.max(3) as f32) as u32;
        let widened = (count as f32 / kept as f32).max(1.0).sqrt();
        let spans = if bloom.budget >= 5.0 * kept as f32 {
            2
        } else {
            1
        };
        for hair in 0..kept {
            let share = (hair as f32 + 0.5) / kept as f32;
            let uneven = 0.12 * (((hair * 7) % 5) as f32 - 2.0) / 2.0;
            let blade = Petal {
                length: size * (1.0 + uneven),
                width: size * flower.width_ratio.max(0.4) * widened,
                shape: PetalShape::Round,
                opening: polar * share.sqrt(),
                bend: flower.curvature_deg.to_radians() * share,
                cup: 0.0,
                start: 0.0,
                colors: [0.85 * color, color],
                spans,
                cells: 1,
                cell: FlowerCell::Wisp,
            };
            let (first, from) = (self.positions.len(), self.indices.len());
            self.petal(frame, GOLDEN * hair as f32, &blade);
            if self.normals[first..].iter().sum::<Vec3>().x < 0.0 {
                for face in self.indices[from..].as_chunks_mut::<3>().0 {
                    face.swap(1, 2);
                }
            }
            for at in first..self.positions.len() {
                let out = (self.positions[at] - frame.origin).normalize_or(frame.x);
                self.normals[at] = (0.6 * out + Vec3::X).normalize_or(frame.x);
            }
        }
    }

    fn spikelet(&mut self, frame: &Frame, flower: &Flower, bloom: &Bloom) {
        let size = flower.size * bloom.scale;
        let half = 0.5 * flower.width_ratio * size;
        let outer = color(flower.color) * bloom.tint;
        let inner = flower
            .base_color
            .map_or(0.75 * outer, |c| color(c) * bloom.tint);
        let first = self.positions.len();
        if bloom.budget >= 6.0 {
            let sides = if bloom.budget >= 16.0 { 5 } else { 3 };
            let rings = [
                ([0.0, 0.0], inner),
                ([0.38 * size, half], inner.lerp(outer, 0.6)),
                ([size, 0.0], outer),
            ];
            self.turned(frame, &rings, sides, 0.0, FlowerCell::Petal);
            for point in &mut self.positions[first..] {
                *point -= frame.z * (0.45 * (*point - frame.origin).dot(frame.z));
            }
        } else {
            let points = [0.0, 0.45, 1.0].map(|t| frame.origin + frame.x * (t * size));
            self.kite(points, half, [inner, outer], frame.z);
        }
        self.awns(frame, flower, bloom, size);
    }

    fn awns(&mut self, frame: &Frame, flower: &Flower, bloom: &Bloom, size: f32) {
        let awns = &flower.awns;
        if awns.count == 0 || awns.length <= 0.0 {
            return;
        }
        let spare = if awns.feathery {
            bloom.budget - 8.0
        } else {
            0.5 * bloom.budget
        };
        let count = (spare as u32).clamp(1, awns.count);
        let widened = awns.count as f32 / count as f32;
        let segments = ((spare / (2 * count) as f32) as usize).clamp(1, 7);
        let segments = match (awns.bend_deg.abs() < 5.0, awns.feathery) {
            (true, false) => 1,
            (_, true) => segments.max(3),
            _ => segments,
        };
        let tint = color(awns.color) * bloom.tint;
        for awn in 0..count {
            let share = if count == 1 {
                0.0
            } else {
                awn as f32 / (count - 1) as f32
            };
            let radial = frame.radial(GOLDEN * awn as f32 + 0.5);
            let spread = awns.spread_deg.to_radians() * share.sqrt();
            let bend = awns.bend_deg.to_radians();
            let length = awns.length * bloom.scale * (1.0 - 0.15 * share);
            let mut point = frame.origin + frame.x * (0.7 * size);
            let mut points = vec![point];
            for step in 0..segments {
                let t = (step as f32 + 0.5) / segments as f32;
                let (sin, cos) = spread.det_sin_cos();
                let (dip, keep) = (bend * t).det_sin_cos();
                let along = (frame.x * cos + radial * sin) * keep - frame.z * dip;
                point += along * (length / segments as f32);
                points.push(point);
            }
            if awns.feathery {
                self.feather(&points, 0.5 * awns.width, tint, Vec3::X + 0.5 * frame.y);
            } else {
                let half = 0.5 * awns.width * widened.sqrt();
                self.wedge(&points, half, [0.8 * tint, tint], frame.z);
            }
        }
    }
}
