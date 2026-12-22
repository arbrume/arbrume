//! The response functions of the vigor, eight at a time.
//!
//! A cell's vigor for one species is the minimum of bell-shaped responses
//! (`responseFunction` of `shaders/include/vigor.glsl`) to its temperature and sunlight of
//! every month of the season and to its moisture, slope and wind. Each response costs an
//! exponential, and three passes of the processor backend (the saplings, the mature trees
//! and the seeding) evaluate them for every species in every cell.
//! [`response`] evaluates eight of them with [`wide::f32x8`], whose instructions are
//! chosen when the crate is compiled: one instruction per operation where the target has
//! AVX, two four-lane halves with the SSE2 every `x86_64` processor has, two NEON halves
//! on `aarch64`, two `simd128` halves on `wasm32` built with that feature, and arrays of
//! `f32` on other targets. The passes keep their structure and fill the lanes with what
//! is at hand:
//!
//! - the saplings: the months of a season of one species in one vector, and the moisture,
//!   slope and wind with the last month in another (`include::vigor::CellClimate`);
//! - the seeding: the five terms of one species in one vector;
//! - the mature trees: eight trees of a row run their months together, one vector for
//!   their temperatures and one for their sunlight each month ([`Terms`]).
//!
//! # Results
//!
//! The exponential is the polynomial of Cephes `expf` (range reduction by `ln 2` in two
//! parts, a degree 5 polynomial, the power of two built in the exponent bits), written with
//! separate multiplications and additions, never fused. Each of these instruction sets
//! rounds addition, subtraction, multiplication, division and `sqrt` to nearest as IEEE
//! 754 requires, keeps subnormals, and gives the same `abs`, `min`, `max` and comparisons
//! on numbers, so a lane gives the same bits on every target and whatever the lanes beside
//! it hold. The targets differ in what `min` and `max` return for NaN: a NaN argument of
//! [`exp`] is returned as NaN explicitly, like `f32::det_exp`, so that a NaN term (a zero
//! range, a NaN input) is still passed over by the `f32::min` of the vigor. [`response_function`]
//! is the same code on a single lane: whichever lane a term lands in, it gives the same
//! value, and the result does not depend on the thread count.
//!
//! The polynomial is within 2 units in the last place of `e^x` (the test checks it
//! against `f64`), where `f32::det_exp` of the C runtime is within 1, so a response differs
//! from one through `f32::det_exp` by a few `1e-7`. That is the same kind of difference as the
//! one from the `exp` of the graphics card, and far inside the `1e-4` relative tolerance of
//! the comparison with it (`tests/gpu.rs`, which passes). A seed or a death drawn against a
//! vigor within that difference of the draw can go the other way: on the 2 km scene, 50
//! measured years after 100 warm-up years end with 242 751 mature trees instead of
//! 242 750. Arguments below -87 give 0 instead of a value under `1.7e-38`.

use arbrume_core::math::DetMath;
use bytemuck::cast;
use wide::{f32x8, i32x8};

/// Lanes of [`f32x8`].
pub const LANES: usize = 8;

/// Arguments below this give 0: `e^x` is under the smallest normal `f32`.
const EXP_MIN: f32 = -87.0;
/// Arguments above this are clamped: `e^88` is near the largest `f32`.
const EXP_MAX: f32 = 88.0;
/// Adding then subtracting `1.5 * 2^23` rounds an `f32` to the nearest integer.
const ROUND: f32 = 12_582_912.0;
/// `ln 2` in two parts: the first times any exponent is exact.
const LN2_HI: f32 = 0.693_359_4;
/// The rest of `ln 2`.
const LN2_LO: f32 = -2.121_944_4e-4;
/// The polynomial of Cephes `expf`, highest degree first.
const EXP_POLY: [f32; 6] = [
    1.987_569_2e-4,
    1.398_199_9e-3,
    8.333_452e-3,
    4.166_579_6e-2,
    1.666_666_5e-1,
    0.5,
];

/// `e^x` lane by lane (see the module header).
#[must_use]
#[inline]
pub fn exp(x: f32x8) -> f32x8 {
    let underflow = x.simd_lt(f32x8::splat(EXP_MIN));
    let arg = x.max(f32x8::splat(EXP_MIN)).min(f32x8::splat(EXP_MAX));
    let round = f32x8::splat(ROUND);
    let power = (arg * f32x8::splat(std::f32::consts::LOG2_E) + round) - round;
    let rest = arg - power * f32x8::splat(LN2_HI);
    let rest = rest - power * f32x8::splat(LN2_LO);
    let mut poly = f32x8::splat(EXP_POLY[0]);
    for coef in &EXP_POLY[1..] {
        poly = poly * rest + f32x8::splat(*coef);
    }
    let mantissa = (poly * (rest * rest) + rest) + f32x8::ONE;
    let biased = power + f32x8::splat(127.0 + 8_388_608.0);
    let scale: f32x8 = cast(cast::<f32x8, i32x8>(biased) << 23);
    let result = underflow.select(f32x8::ZERO, mantissa * scale);
    // The clamp above turns NaN into -87 on some targets: keep NaN as `f32::det_exp` does.
    x.is_nan().select(x, result)
}

/// Bell-shaped response to `val` around `c` with range `r` and floor `-a`
/// (`responseFunction`), lane by lane.
///
/// `pow(x, 4.5)` of the shader is computed as `x^4 * sqrt(x)`: the same value within a
/// rounding or two, several times faster than a general power.
#[must_use]
#[inline]
pub fn response(val: f32x8, c: f32x8, r: f32x8, a: f32x8) -> f32x8 {
    let ln = f32x8::splat(0.2_f32.det_ln());
    let ratio = (val - c).abs() / r;
    let squared = ratio * ratio;
    (f32x8::ONE + a) * exp(squared * squared * ratio.sqrt() * ln) - a
}

/// [`response`] of one value: the first lane of a splat.
#[must_use]
pub fn response_function(val: f32, c: f32, r: f32, a: f32) -> f32 {
    let lanes = response(
        f32x8::splat(val),
        f32x8::splat(c),
        f32x8::splat(r),
        f32x8::splat(a),
    );
    lanes.as_array()[0]
}

/// The arguments of [`response`] for the lanes of one vector, set lane by lane; unset
/// lanes give 1.
#[derive(Debug, Clone, Copy)]
pub struct Terms {
    val: [f32; LANES],
    c: [f32; LANES],
    r: [f32; LANES],
    a: [f32; LANES],
}

impl Default for Terms {
    fn default() -> Self {
        Self {
            val: [0.0; LANES],
            c: [0.0; LANES],
            r: [1.0; LANES],
            a: [0.0; LANES],
        }
    }
}

impl Terms {
    /// Sets lane `lane` to the term `response_function(val, c, r, a)`.
    pub fn set(&mut self, lane: usize, [val, c, r, a]: [f32; 4]) {
        self.val[lane] = val;
        self.c[lane] = c;
        self.r[lane] = r;
        self.a[lane] = a;
    }

    /// The responses of the lanes.
    #[must_use]
    pub fn evaluate(&self) -> [f32; LANES] {
        let lanes = [self.val, self.c, self.r, self.a].map(f32x8::new);
        response(lanes[0], lanes[1], lanes[2], lanes[3]).to_array()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exp_is_within_two_ulps() {
        let mut worst = 0.0_f64;
        for k in -870_000..=880_000 {
            let x = k as f32 * 1e-4;
            let got = f64::from(exp(f32x8::splat(x)).as_array()[0]);
            let want = f64::from(x).det_exp();
            let ulp = f64::from(f32::EPSILON) * want;
            worst = worst.max((got - want).abs() / ulp);
        }
        assert!(worst <= 2.0, "{worst} ulps");
    }

    #[test]
    fn exp_saturates() {
        let lanes = exp(f32x8::new([
            -1e30, -88.0, -87.0, 0.0, 1.0, 88.0, 1e30, -0.0,
        ]));
        let [tiny, below, min, one, e, _, high, zero] = lanes.to_array();
        assert_eq!((tiny, below), (0.0, 0.0));
        assert!(min > 0.0 && min.is_normal());
        assert_eq!((one, zero), (1.0, 1.0));
        assert!((e - std::f32::consts::E).abs() <= f32::EPSILON * 3.0);
        assert!(high.is_finite());
    }

    #[test]
    fn nan_stays_nan() {
        let lanes = exp(f32x8::new([
            f32::NAN,
            0.0,
            -f32::NAN,
            1.0,
            0.0,
            0.0,
            0.0,
            0.0,
        ]));
        let [nan, one, neg_nan, e, ..] = lanes.to_array();
        assert!(nan.is_nan() && neg_nan.is_nan());
        assert_eq!(one, 1.0);
        assert!((e - std::f32::consts::E).abs() <= f32::EPSILON * 3.0);
        assert!(response_function(5.0, 5.0, 0.0, 0.2).is_nan());
        assert!(response_function(f32::NAN, 5.0, 2.0, 0.2).is_nan());
        let limit = response_function(6.0, 5.0, 2.0, 0.2);
        assert_eq!(response_function(5.0, 5.0, 0.0, 0.2).min(limit), limit);
    }

    #[test]
    fn response_peaks_at_the_optimum_and_reaches_the_floor() {
        assert_eq!(response_function(5.0, 5.0, 2.0, 0.2), 1.0);
        let at_range = response_function(7.0, 5.0, 2.0, 0.2);
        assert!((at_range - (1.2 * 0.2 - 0.2)).abs() < 1e-6);
        assert!((response_function(50.0, 5.0, 2.0, 0.2) + 0.2).abs() < 1e-6);
    }

    #[test]
    fn lanes_match_single_values() {
        let terms: [[f32; 4]; LANES] = std::array::from_fn(|k| {
            let k = k as f32;
            [
                k * 0.97 - 2.0,
                1.5 - k * 0.1,
                0.5 + k * 0.05,
                0.1 * (k % 3.0),
            ]
        });
        let mut lanes = Terms::default();
        for (i, t) in terms.iter().enumerate() {
            lanes.set(i, *t);
        }
        let out = lanes.evaluate();
        for (i, t) in terms.iter().enumerate() {
            let single = response_function(t[0], t[1], t[2], t[3]);
            assert_eq!(out[i].to_bits(), single.to_bits());
            let f64_ratio = (f64::from(t[0]) - f64::from(t[1])).abs() / f64::from(t[2]);
            let f64_ref = (1.0 + f64::from(t[3]))
                * (f64_ratio.det_powf(4.5) * 0.2_f64.det_ln()).det_exp()
                - f64::from(t[3]);
            assert!((f64::from(out[i]) - f64_ref).abs() < 2e-6, "{i}");
        }
    }
}
