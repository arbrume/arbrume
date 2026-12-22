//! Round and open tips: rings added beyond the last ring of an axis.
//!
//! The tube of an axis without a child at its tip ends in the low cone of
//! `tube::Writer::cap`. A species whose `geometry.tip` is not a cone gets more rings
//! after the last one, all centred on the line of its last tangent `t` or on the axis
//! itself, so that the writer closes them as it closes any tube:
//!
//! * **round**: a hemisphere of the radius `r` of the last ring, rings at the angles
//!   `a` in `(0, pi/2)`, radius `r cos a`, raised by `r sin a`;
//! * **open**: a lip, half a torus of the wall thickness `w` from the outer radius `r`
//!   over to the inner radius `r - w`, then the inner wall, which goes back down along
//!   the rings of the axis at their radius less `w` until the cavity is `depth` radii
//!   deep or reaches the last tenth of the axis, and a flat floor, a ring a twentieth
//!   of the radius of the cavity in the plane of its last ring, which the writer closes.
//!   The normal of the last ring of the wall is halfway between the wall and the floor.
//!
//! The rings of the inner wall keep the tangent of the axis while they go down it, so
//! the writer winds their triangles facing the axis, into the cavity. Each added ring
//! carries the normal of the surface of revolution (`Ring::surface`): radial part
//! `cos a` and axial part `sin a` on the hemisphere and the lip, `-1` and `0` on the
//! inner wall. The angle steps keep the chord within the mesh tolerance.

use crate::ring::{Ring, Sweep};
use arbrume_core::math::DetMath;
use arbrume_core::species::{Tip, TipShape};
use std::f32::consts::{FRAC_1_SQRT_2, FRAC_PI_2, PI};

/// Most rings of a hemisphere or a lip.
const MAX_TIP_RINGS: f32 = 16.0;

/// Radius of the ring that flattens the floor of a cavity, as a fraction of the radius
/// of the cavity; the writer closes it with its low cone.
const FLOOR: f32 = 0.05;

/// Fraction of the axis length an open tip never digs below, from the base.
const KEEP_BASE: f32 = 0.1;

/// Number of steps that follow an arc of `angle` radians on a circle of `radius` within
/// `tolerance`.
fn arc_steps(angle: f32, radius: f32, tolerance: f32) -> u32 {
    let step = 2.0 * (1.0 - (tolerance / radius).min(1.0)).det_acos();
    let steps = if step > 0.0 {
        (angle / step).ceil()
    } else {
        1.0
    };
    steps.clamp(2.0, MAX_TIP_RINGS) as u32
}

/// A ring at `offset` along the tangent of `last`, of radius `radius` and surface
/// normal `surface`.
fn ring_after(last: &Ring, sweep: &Sweep, offset: f32, radius: f32, surface: [f32; 2]) -> Ring {
    Ring {
        center: last.center + last.tangent * offset,
        arc: last.arc + offset,
        radius,
        lobe: 0.0,
        sides: sweep.sides(radius, 0.0),
        surface: Some(surface),
        ..*last
    }
}

/// Adds the rings of the tip shape of the species to the axis whose rings are
/// `out[first..]` (at least two), which has no child at its tip.
pub(crate) fn close_tip(out: &mut Vec<Ring>, first: usize, sweep: &Sweep) {
    let tip = sweep.geometry.tip;
    match tip.shape {
        TipShape::Cone => {}
        TipShape::Round => round(out, sweep),
        TipShape::Open => open(out, first, sweep, &tip),
    }
}

/// A hemisphere on the last ring.
fn round(out: &mut Vec<Ring>, sweep: &Sweep) {
    let Some(&last) = out.last() else {
        return;
    };
    let steps = arc_steps(FRAC_PI_2, last.radius, sweep.tolerance);
    for step in 1..steps {
        let (sin, cos) = (FRAC_PI_2 * step as f32 / steps as f32).det_sin_cos();
        out.push(ring_after(
            &last,
            sweep,
            last.radius * sin,
            last.radius * cos,
            [cos, sin],
        ));
    }
}

/// A lip and a cavity down the axis.
fn open(out: &mut Vec<Ring>, first: usize, sweep: &Sweep, tip: &Tip) {
    let Some(&last) = out.last() else {
        return;
    };
    let wall = last.radius * tip.wall;
    let half = 0.5 * wall;
    let steps = arc_steps(PI, half, sweep.tolerance);
    for step in 1..=steps {
        let (sin, cos) = (PI * step as f32 / steps as f32).det_sin_cos();
        let radius = last.radius - half + half * cos;
        out.push(ring_after(&last, sweep, half * sin, radius, [cos, sin]));
    }
    let base = out[first].arc;
    let bottom = (last.arc - last.radius * tip.depth).max(base + KEEP_BASE * (last.arc - base));
    let end = out.len() - steps as usize - 1;
    for index in (first..end).rev() {
        let (upper, ring) = (out[index + 1], out[index]);
        let lower = if ring.arc < bottom {
            let u = (bottom - ring.arc) / (upper.arc - ring.arc).max(f32::MIN_POSITIVE);
            Ring {
                center: ring.center.lerp(upper.center, u),
                tangent: ring
                    .tangent
                    .lerp(upper.tangent, u)
                    .normalize_or(upper.tangent),
                arc: bottom,
                radius: ring.radius + (upper.radius - ring.radius) * u,
                ..ring
            }
        } else {
            ring
        };
        let radius = (lower.radius - wall).max(0.05 * lower.radius);
        out.push(Ring {
            radius,
            lobe: 0.0,
            sides: sweep.sides(radius, 0.0),
            skew: None,
            surface: Some([-1.0, 0.0]),
            ..lower
        });
        if ring.arc <= bottom {
            break;
        }
    }
    if let Some(corner) = out.last_mut() {
        corner.surface = Some([-FRAC_1_SQRT_2, FRAC_1_SQRT_2]);
    }
    if let Some(&floor) = out.last() {
        let radius = FLOOR * floor.radius;
        out.push(Ring {
            radius,
            sides: sweep.sides(radius, 0.0),
            surface: Some([0.0, 1.0]),
            ..floor
        });
    }
}
