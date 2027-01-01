//! Changes of direction of a crooked axis that do not add up.
//!
//! An axis with a `meander_angle` runs in stretches about `meander_length` long. On each
//! one its heading is turned away from the *course* of the axis by an offset, and the
//! offsets of successive stretches point to roughly opposite sides, so that the axis
//! zigzags about its course. The offset never exceeds `meander_angle`: below 90 degrees no
//! stretch runs backwards, however long the axis, unlike the sum of random bends that
//! `gnarl` makes. An axis whose heading keeps the angle `a` from its course is `1 / cos a`
//! times as long as its chord.

use crate::math::radial;
use crate::stage::HeadingInput;
use arbrume_core::rng::{Rng, Stream};
use arbrume_core::species::Growth;
use glam::Vec3;
use std::f32::consts::PI;

/// Stream of the offsets and lengths of the stretches.
const MEANDER: Stream = Stream::custom(3);

/// Largest displacement of the end of a stretch, as a fraction of `meander_length`.
const UNEVEN: f32 = 0.28;

/// Part of `meander_length` over which the heading turns at the start of a stretch; at most
/// the shortest stretch, `1 - 2 UNEVEN`.
const ELBOW: f32 = 0.44;

/// The meander of one axis.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Meander {
    key: u64,
    /// Mean length of a stretch in meters.
    stretch: f32,
}

impl Meander {
    /// The meander of the axis of `input`; `None` for an axis that follows its course.
    pub(crate) fn of(growth: &Growth, input: &HeadingInput) -> Option<Self> {
        (growth.meander_angle.order(input.order).bounds().1 > 0.0).then(|| Self {
            key: input.key,
            stretch: growth.meander_length.eval(input.order, 0.0),
        })
    }

    /// Arc length at which stretch `index` begins.
    fn start(&self, index: u32) -> f32 {
        if index == 0 {
            return 0.0;
        }
        let mut rng = Rng::at(self.key, 0, MEANDER, u64::from(index) << 8);
        self.stretch * (index as f32 + UNEVEN * rng.signed())
    }

    /// Offset of stretch `index` as azimuth (in radians) and share of `meander_angle`. The
    /// first stretch has none: the axis leaves its parent at its insertion angle.
    fn offset(&self, index: u32) -> (f32, f32) {
        if index == 0 {
            return (0.0, 0.0);
        }
        let phase = Rng::at(self.key, 0, MEANDER, 0).angle();
        let mut rng = Rng::at(self.key, 0, MEANDER, (u64::from(index) << 8) + 8);
        let azimuth = phase + PI * (index % 2) as f32 + 1.1 * rng.signed();
        (azimuth, 0.45 + 0.55 * rng.f32())
    }

    /// Rotation vector of the offset at the arc length `arc`, in the frame of `heading` and
    /// `side`, for a largest offset of `angle` radians.
    pub(crate) fn bend(&self, arc: f32, angle: f32, (heading, side): (Vec3, Vec3)) -> Vec3 {
        let near = (arc / self.stretch) as u32;
        let index = if arc >= self.start(near + 1) {
            near + 1
        } else if near > 0 && arc < self.start(near) {
            near - 1
        } else {
            near
        };
        let vector = |index: u32| {
            let (azimuth, share) = self.offset(index);
            radial(heading, side, azimuth) * (share * angle)
        };
        if index == 0 {
            return Vec3::ZERO;
        }
        let turned = ((arc - self.start(index)) / (ELBOW * self.stretch)).min(1.0);
        vector(index - 1).lerp(vector(index), turned)
    }
}
