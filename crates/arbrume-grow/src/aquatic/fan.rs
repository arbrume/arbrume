//! Branches kept in one plane: sea fans and the plates of table corals.
//!
//! [`Fanned`] wraps the orientation stage of an aquatic species with `[aquatic.fan]`.
//! For an axis of order `from_order` to `to_order`, the heading `H` of the wrapped stage
//! loses the part normal to the plane, `H' = H - f (H . n) n` with `f` the `flatness`
//! and `n` the normal of the plane, and is normalized again; a heading along `n` is
//! replaced by the side vector of the axis projected on the plane.
//!
//! The plane `across_current` is vertical, through the base of the plant, and faces the
//! horizontal current: gorgonian sea fans grow with their blade across the prevailing
//! flow (Wainwright and Dillon 1969, see `docs/underwater.md`). In still water its
//! azimuth is drawn from the seed. A shoot that has left the plane is also steered back
//! to it, by at most half its internode per metamer. The plane `horizontal` only levels
//! the headings, so each axis spreads at the height where it starts, as the plate of a
//! table coral on its stalk.

use crate::math::{UP, reject};
use crate::stage::{Context, HeadingInput, ShootOrientation};
use crate::water::Water;
use arbrume_core::math::DetMath;
use arbrume_core::rng::{Rng, Stream};
use arbrume_core::species::{Aquatic, FanPlane};
use glam::Vec3;
use std::f32::consts::TAU;

/// Random azimuth of a sea fan in still water.
const AZIMUTH: Stream = Stream::custom(0x5A04);

/// Largest return towards the plane per metamer, in internodes.
const MAX_RETURN: f32 = 0.5;

/// The plane of a fan, resolved for one plant.
#[derive(Debug, Clone)]
struct Plane {
    normal: Vec3,
    through_base: bool,
    flatness: f32,
    orders: std::ops::RangeInclusive<u8>,
}

/// An orientation stage that keeps branches in a plane. See the
/// [module documentation](self).
#[derive(Debug, Clone)]
pub struct Fanned<O> {
    inner: O,
    plane: Option<Plane>,
    scale: f32,
}

impl<O> Fanned<O> {
    /// `inner` for the run `cx` of a species with the layer `aquatic`, in `water`. Without
    /// `aquatic.fan` the stage returns the headings of `inner` unchanged.
    #[must_use]
    pub fn new(inner: O, cx: &Context, aquatic: &Aquatic, water: &Water) -> Self {
        let plane = aquatic.fan.as_ref().map(|fan| {
            let normal = match fan.plane {
                FanPlane::Horizontal => UP,
                FanPlane::AcrossCurrent => reject(water.current, UP)
                    .try_normalize()
                    .unwrap_or_else(|| {
                        let azimuth = Rng::new(cx.seed, 0, AZIMUTH).f32() * TAU;
                        Vec3::new(azimuth.det_cos(), 0.0, azimuth.det_sin())
                    }),
            };
            Plane {
                normal,
                through_base: fan.plane == FanPlane::AcrossCurrent,
                flatness: fan.flatness,
                orders: fan.from_order..=fan.to_order,
            }
        });
        Self {
            inner,
            plane,
            scale: cx.scale,
        }
    }
}

impl<O: ShootOrientation> ShootOrientation for Fanned<O> {
    fn heading(&mut self, input: &HeadingInput) -> Vec3 {
        let heading = self.inner.heading(input);
        let Some(plane) = &self.plane else {
            return heading;
        };
        if heading == Vec3::ZERO || !plane.orders.contains(&input.order) {
            return heading;
        }
        let n = plane.normal;
        let mut flat = heading - n * (plane.flatness * heading.dot(n));
        if plane.through_base {
            let step = (input.internode * self.scale).max(f32::MIN_POSITIVE);
            let back = (-input.tip.dot(n) / step).clamp(-MAX_RETURN, MAX_RETURN);
            flat += n * (plane.flatness * back);
        }
        flat.try_normalize()
            .or_else(|| reject(input.side, n).try_normalize())
            .unwrap_or(heading)
    }
}

#[cfg(test)]
mod tests {
    use super::Fanned;
    use crate::stage::{Context, HeadingInput, ShootOrientation, Straight};
    use crate::water::Water;
    use arbrume_core::species::{Aquatic, Fan, FanPlane, Species};
    use glam::Vec3;

    fn input(order: u8, tip: Vec3, heading: Vec3) -> HeadingInput {
        HeadingInput {
            meristem: crate::plant::MeristemId(0),
            key: 1,
            order,
            heading,
            side: Vec3::Z,
            tip,
            preferred: Vec3::ZERO,
            position: 0.5,
            internode: 0.1,
            axis_length: 1.0,
            lean: 0.0,
            node_index: 3,
            unit_metamers: 2,
            cycle: 2,
        }
    }

    fn stage(plane: FanPlane, from_order: u8, water: &Water) -> Fanned<Straight> {
        let species = Species::default();
        let cx = Context {
            species: &species,
            seed: 7,
            age: 5,
            scale: 1.0,
        };
        let aquatic = Aquatic {
            fan: Some(Fan {
                plane,
                flatness: 1.0,
                from_order,
                to_order: 2,
            }),
            ..Aquatic::default()
        };
        Fanned::new(Straight, &cx, &aquatic, water)
    }

    #[test]
    fn sea_fans_face_the_current_and_plates_are_level() {
        let current = Water {
            current: Vec3::new(0.4, 0.0, 0.0),
            ..Water::still(10.0)
        };
        let mut fan = stage(FanPlane::AcrossCurrent, 0, &current);
        let oblique = Vec3::new(0.6, 0.6, 0.53).normalize();
        let heading = fan.heading(&input(1, Vec3::ZERO, oblique));
        assert!(heading.x.abs() < 1e-5 && (heading.length() - 1.0).abs() < 1e-5);
        let drifted = fan.heading(&input(1, Vec3::new(0.02, 0.5, 0.0), Vec3::Y));
        assert!(drifted.x < 0.0, "steered back to the plane: {drifted}");
        let mut table = stage(FanPlane::Horizontal, 1, &Water::still(10.0));
        let stalk = table.heading(&input(0, Vec3::ZERO, oblique));
        assert_eq!(stalk, oblique);
        let plate = table.heading(&input(1, Vec3::new(0.3, 0.4, 0.0), oblique));
        assert!(plate.y.abs() < 1e-5 && (plate.length() - 1.0).abs() < 1e-5);
        let up = table.heading(&input(2, Vec3::ZERO, Vec3::Y));
        assert!(
            up.y.abs() < 1e-5,
            "a vertical heading falls back to the side"
        );
    }

    #[test]
    fn still_water_fans_take_their_azimuth_from_the_seed() {
        let still = Water::still(10.0);
        let mut a = stage(FanPlane::AcrossCurrent, 0, &still);
        let mut b = stage(FanPlane::AcrossCurrent, 0, &still);
        let probe = input(1, Vec3::ZERO, Vec3::new(0.3, 0.8, 0.5).normalize());
        assert_eq!(a.heading(&probe), b.heading(&probe));
    }
}
