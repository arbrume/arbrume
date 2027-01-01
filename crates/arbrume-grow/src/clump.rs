//! Clumps: where several stems start, how they lean, and which side of each is crowded.

use crate::math::{UP, tilt};
use crate::plant::Meristem;
use crate::stage::Context;
use arbrume_core::math::DetMath;
use arbrume_core::rng::{Rng, Stream};
use glam::Vec3;
use std::f32::consts::TAU;

/// Stream of the placement of basal stems.
const STEM: Stream = Stream::custom(2);

/// Turn between successive stems of a sunflower spiral, in radians.
const GOLDEN_ANGLE: f32 = 2.399_963_2;

/// Start of one stem.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Start {
    pub(crate) tip: Vec3,
    pub(crate) heading: Vec3,
    /// Angle of `heading` from the vertical, in radians.
    pub(crate) lean: f32,
}

/// Azimuth and relative distance from the centre of stem `stem` of `stems`, spread over a
/// disc by `scatter`: a sunflower spiral, which leaves neither gap nor crowd, jittered by
/// draws of `key` so that the spiral does not show.
fn scattered(key: u64, (stem, stems): (u32, u32), scatter: f32) -> (f32, f32) {
    let mut rng = Rng::at(key, 0, STEM, 1 << 32);
    let share = (stem as f32 + 0.5 + 0.4 * rng.signed()) / stems as f32;
    let azimuth = GOLDEN_ANGLE * stem as f32 + 0.5 * rng.signed();
    (azimuth, 1.0 + scatter * (share.max(0.0).sqrt() - 1.0))
}

/// Angle common to all stems of a plant, in radians.
pub(crate) fn turn(seed: u64) -> f32 {
    Rng::new(seed, u32::MAX, STEM).angle()
}

/// The generator of the own draws of the stem with key `key`.
pub(crate) fn stem_rng(key: u64) -> Rng {
    Rng::new(key, 0, STEM)
}

/// Start of stem `stem` of a clump turned by `turn`.
///
/// Several stems start evenly spaced on a circle of radius `stem_spread` and lean outwards
/// by `stem_angle`. With `stem_scatter` they spread over the disc ([`scattered`]). With
/// `stem_unevenness` the spacing and the lean vary, and the first stem is the most upright.
/// `rng` is the generator of the stem.
pub(crate) fn start(cx: &Context, stem: u32, key: u64, turn: f32, rng: &mut Rng) -> Start {
    let growth = &cx.species.growth;
    let stems = u32::from(growth.stems);
    let (azimuth, mut reach) = if growth.stem_scatter > 0.0 {
        scattered(key, (stem, stems), growth.stem_scatter)
    } else {
        (TAU * stem as f32 / stems as f32, 1.0)
    };
    let mut azimuth = turn + azimuth;
    let variation = growth.branching_angle_variation.eval(0, 0.0) * rng.signed();
    let uneven = growth.stem_unevenness;
    let mut angle = growth.stem_angle * reach;
    if uneven > 0.0 {
        let mut own = Rng::at(key, 0, STEM, 2 << 32);
        azimuth += uneven * 0.3 * TAU / stems as f32 * own.signed();
        reach *= 1.0 + 0.5 * uneven * own.signed();
        angle *= if stem == 0 {
            1.0 - 0.6 * uneven
        } else {
            1.0 + 0.5 * uneven * own.signed()
        };
    }
    let outward = Vec3::new(azimuth.det_cos(), 0.0, azimuth.det_sin());
    let lean = (angle + variation).max(0.0).to_radians();
    Start {
        tip: outward * (growth.stem_spread * reach) * cx.scale,
        heading: tilt(UP, outward, lean),
        lean,
    }
}

/// How much a bud at the tip of `bearing` that points to `outward` faces the middle of the
/// clump: the cosine of its angle with the horizontal way there, 0 when it faces away, and
/// 0 on an axis other than one of several stems or leaders.
pub(crate) fn inward(cx: &Context, bearing: &Meristem, outward: Vec3) -> f32 {
    let growth = &cx.species.growth;
    let alone = growth.stems < 2 && bearing.forks == 0;
    if growth.stem_crowding <= 0.0 || bearing.order > 0 || alone {
        return 0.0;
    }
    let away = Vec3::new(bearing.tip.x, 0.0, bearing.tip.z).normalize_or_zero();
    (-away.dot(outward)).max(0.0)
}
