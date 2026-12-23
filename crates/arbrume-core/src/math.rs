//! Math functions that return the same bits on every platform.
//!
//! The methods of `f32` and `f64` such as `sin` or `powf` call the math library of the platform, which may round
//! the last bit differently, and a plant grown from such numbers differs from one system to another. These call
//! the `libm` crate instead, compiled into the program. `clippy.toml` refuses the methods of the standard library.
//! `powi` is among them: on Windows it calls the `powf` of the platform. `sqrt`, `mul_add` and the rounding methods
//! are used as they are: IEEE 754 fixes their result to the last bit.

/// `$x` to the integer power `$n` by repeated squaring, the reciprocal taken last.
macro_rules! power {
    ($x:expr, $n:expr) => {{
        let (mut base, mut left, mut power) = ($x, $n.unsigned_abs(), 1.0);
        while left > 0 {
            if left & 1 == 1 {
                power *= base;
            }
            base *= base;
            left >>= 1;
        }
        if $n < 0 { 1.0 / power } else { power }
    }};
}

/// The transcendental functions of `f32` and `f64`, each named after the standard method it replaces.
pub trait DetMath: Copy {
    /// `sin` of the standard library, with the same bits on every platform.
    #[must_use]
    fn det_sin(self) -> Self;
    /// `cos` of the standard library, with the same bits on every platform.
    #[must_use]
    fn det_cos(self) -> Self;
    /// `tan` of the standard library, with the same bits on every platform.
    #[must_use]
    fn det_tan(self) -> Self;
    /// `asin` of the standard library, with the same bits on every platform.
    #[must_use]
    fn det_asin(self) -> Self;
    /// `acos` of the standard library, with the same bits on every platform.
    #[must_use]
    fn det_acos(self) -> Self;
    /// `atan` of the standard library, with the same bits on every platform.
    #[must_use]
    fn det_atan(self) -> Self;
    /// `sinh` of the standard library, with the same bits on every platform.
    #[must_use]
    fn det_sinh(self) -> Self;
    /// `cosh` of the standard library, with the same bits on every platform.
    #[must_use]
    fn det_cosh(self) -> Self;
    /// `tanh` of the standard library, with the same bits on every platform.
    #[must_use]
    fn det_tanh(self) -> Self;
    /// `exp` of the standard library, with the same bits on every platform.
    #[must_use]
    fn det_exp(self) -> Self;
    /// `exp2` of the standard library, with the same bits on every platform.
    #[must_use]
    fn det_exp2(self) -> Self;
    /// `exp_m1` of the standard library, with the same bits on every platform.
    #[must_use]
    fn det_exp_m1(self) -> Self;
    /// `ln` of the standard library, with the same bits on every platform.
    #[must_use]
    fn det_ln(self) -> Self;
    /// `ln_1p` of the standard library, with the same bits on every platform.
    #[must_use]
    fn det_ln_1p(self) -> Self;
    /// `log2` of the standard library, with the same bits on every platform.
    #[must_use]
    fn det_log2(self) -> Self;
    /// `log10` of the standard library, with the same bits on every platform.
    #[must_use]
    fn det_log10(self) -> Self;
    /// `cbrt` of the standard library, with the same bits on every platform.
    #[must_use]
    fn det_cbrt(self) -> Self;
    /// `asinh` of the standard library, with the same bits on every platform.
    #[must_use]
    fn det_asinh(self) -> Self;
    /// `acosh` of the standard library, with the same bits on every platform.
    #[must_use]
    fn det_acosh(self) -> Self;
    /// `atanh` of the standard library, with the same bits on every platform.
    #[must_use]
    fn det_atanh(self) -> Self;
    /// `log` of the standard library: the logarithm in base `base`, as a ratio of two `ln`.
    #[must_use]
    fn det_log(self, base: Self) -> Self;
    /// `powf` of the standard library, with the same bits on every platform.
    #[must_use]
    fn det_powf(self, other: Self) -> Self;
    /// `atan2` of the standard library, with the same bits on every platform.
    #[must_use]
    fn det_atan2(self, other: Self) -> Self;
    /// `hypot` of the standard library, with the same bits on every platform.
    #[must_use]
    fn det_hypot(self, other: Self) -> Self;
    /// `powi` of the standard library, with the same bits on every platform.
    #[must_use]
    fn det_powi(self, exponent: i32) -> Self;
    /// `sin_cos` of the standard library, with the same bits on every platform.
    #[must_use]
    fn det_sin_cos(self) -> (Self, Self)
    where
        Self: Sized;
}

impl DetMath for f32 {
    fn det_sin(self) -> Self {
        libm::sinf(self)
    }
    fn det_cos(self) -> Self {
        libm::cosf(self)
    }
    fn det_tan(self) -> Self {
        libm::tanf(self)
    }
    fn det_asin(self) -> Self {
        libm::asinf(self)
    }
    fn det_acos(self) -> Self {
        libm::acosf(self)
    }
    fn det_atan(self) -> Self {
        libm::atanf(self)
    }
    fn det_sinh(self) -> Self {
        libm::sinhf(self)
    }
    fn det_cosh(self) -> Self {
        libm::coshf(self)
    }
    fn det_tanh(self) -> Self {
        libm::tanhf(self)
    }
    fn det_exp(self) -> Self {
        libm::expf(self)
    }
    fn det_exp2(self) -> Self {
        libm::exp2f(self)
    }
    fn det_exp_m1(self) -> Self {
        libm::expm1f(self)
    }
    fn det_ln(self) -> Self {
        libm::logf(self)
    }
    fn det_ln_1p(self) -> Self {
        libm::log1pf(self)
    }
    fn det_log2(self) -> Self {
        libm::log2f(self)
    }
    fn det_log10(self) -> Self {
        libm::log10f(self)
    }
    fn det_cbrt(self) -> Self {
        libm::cbrtf(self)
    }
    fn det_asinh(self) -> Self {
        libm::asinhf(self)
    }
    fn det_acosh(self) -> Self {
        libm::acoshf(self)
    }
    fn det_atanh(self) -> Self {
        libm::atanhf(self)
    }
    fn det_log(self, base: Self) -> Self {
        self.det_ln() / base.det_ln()
    }
    fn det_powf(self, other: Self) -> Self {
        libm::powf(self, other)
    }
    fn det_atan2(self, other: Self) -> Self {
        libm::atan2f(self, other)
    }
    fn det_hypot(self, other: Self) -> Self {
        libm::hypotf(self, other)
    }
    fn det_powi(self, exponent: i32) -> Self {
        power!(self, exponent)
    }
    fn det_sin_cos(self) -> (Self, Self) {
        libm::sincosf(self)
    }
}

impl DetMath for f64 {
    fn det_sin(self) -> Self {
        libm::sin(self)
    }
    fn det_cos(self) -> Self {
        libm::cos(self)
    }
    fn det_tan(self) -> Self {
        libm::tan(self)
    }
    fn det_asin(self) -> Self {
        libm::asin(self)
    }
    fn det_acos(self) -> Self {
        libm::acos(self)
    }
    fn det_atan(self) -> Self {
        libm::atan(self)
    }
    fn det_sinh(self) -> Self {
        libm::sinh(self)
    }
    fn det_cosh(self) -> Self {
        libm::cosh(self)
    }
    fn det_tanh(self) -> Self {
        libm::tanh(self)
    }
    fn det_exp(self) -> Self {
        libm::exp(self)
    }
    fn det_exp2(self) -> Self {
        libm::exp2(self)
    }
    fn det_exp_m1(self) -> Self {
        libm::expm1(self)
    }
    fn det_ln(self) -> Self {
        libm::log(self)
    }
    fn det_ln_1p(self) -> Self {
        libm::log1p(self)
    }
    fn det_log2(self) -> Self {
        libm::log2(self)
    }
    fn det_log10(self) -> Self {
        libm::log10(self)
    }
    fn det_cbrt(self) -> Self {
        libm::cbrt(self)
    }
    fn det_asinh(self) -> Self {
        libm::asinh(self)
    }
    fn det_acosh(self) -> Self {
        libm::acosh(self)
    }
    fn det_atanh(self) -> Self {
        libm::atanh(self)
    }
    fn det_log(self, base: Self) -> Self {
        self.det_ln() / base.det_ln()
    }
    fn det_powf(self, other: Self) -> Self {
        libm::pow(self, other)
    }
    fn det_atan2(self, other: Self) -> Self {
        libm::atan2(self, other)
    }
    fn det_hypot(self, other: Self) -> Self {
        libm::hypot(self, other)
    }
    fn det_powi(self, exponent: i32) -> Self {
        power!(self, exponent)
    }
    fn det_sin_cos(self) -> (Self, Self) {
        libm::sincos(self)
    }
}

#[cfg(test)]
mod tests {
    use super::DetMath;

    #[test]
    fn inverse_hyperbolic_functions_and_logarithms_undo_their_inverses() {
        for x in [0.3_f64, 0.9, 1.7] {
            assert!((x.det_sinh().det_asinh() - x).abs() < 1e-14);
            assert!((x.det_cosh().det_acosh() - x).abs() < 1e-14);
            assert!((x.det_tanh().det_atanh() - x).abs() < 1e-14);
            assert!((3.0_f64.det_powf(x).det_log(3.0) - x).abs() < 1e-14);
        }
        for x in [0.3_f32, 0.9, 1.7] {
            assert!((x.det_sinh().det_asinh() - x).abs() < 1e-6);
            assert!((x.det_cosh().det_acosh() - x).abs() < 1e-6);
            assert!((x.det_tanh().det_atanh() - x).abs() < 1e-6);
            assert!((3.0_f32.det_powf(x).det_log(3.0) - x).abs() < 1e-6);
        }
    }

    #[test]
    fn integer_powers_are_products() {
        for x in [1.6_f32, -0.7, 2.0, 1e-3] {
            assert_eq!(x.det_powi(0).to_bits(), 1.0_f32.to_bits());
            assert_eq!(x.det_powi(1).to_bits(), x.to_bits());
            assert_eq!(x.det_powi(3).to_bits(), (x * (x * x)).to_bits());
            assert_eq!(
                x.det_powi(-4).to_bits(),
                (1.0 / ((x * x) * (x * x))).to_bits()
            );
        }
        assert!((1.5_f64.det_powi(40) / 1.5_f64.det_powf(40.0) - 1.0).abs() < 1e-14);
    }
}
