// Copyright (c) 2026 Arches Research Group (MIT, see THIRD_PARTY.md). Ported from GPUEcosys.
//! `shaders/include/vigor.glsl`: the response of a species to the conditions of a cell.

use crate::buffers::{Dimensions, LAYER_MOISTURE, LAYER_SLOPE, LAYER_TEMPERATURE, LAYER_WIND};
use crate::data::SpeciesParams;
use crate::ecosystem_simulation::Settings;
use crate::include::common::{PI, flatten};

/// The images, buffers and uniforms `ComputeVigor` reads.
#[derive(Debug, Clone, Copy)]
pub struct Abiotics<'a> {
    /// Grid sizes.
    pub dims: Dimensions,
    /// The `ressources` image.
    pub ressources: &'a [f32],
    /// The `boost` image.
    pub boost: &'a [f32],
    /// The `canopy` image.
    pub canopy: &'a [[f32; 2]],
    /// The `tempBounds` buffer.
    pub temp_bounds: &'a [f32],
    /// The `sParams` buffer.
    pub s_params: &'a [SpeciesParams],
    /// Year and climate change uniforms.
    pub settings: &'a Settings,
    /// The `useWind` uniform.
    pub use_wind: bool,
}

impl Abiotics<'_> {
    /// `imageLoad(ressources, ivec3(p, layer)).r`.
    fn ressource(&self, p: [i32; 2], layer: usize) -> f32 {
        let index = layer * self.dims.cells2() + flatten(p[0], p[1], self.dims.nx2);
        self.ressources[index]
    }

    /// `imageLoad(canopy, p / 5)`.
    #[must_use]
    pub fn canopy_at(&self, p: [i32; 2]) -> [f32; 2] {
        self.canopy[flatten(p[0] / 5, p[1] / 5, self.dims.nx10)]
    }
}

/// Progress of a change between the years `start` and `end`, in `[0, 1]`; 1 when the two
/// years are the same, like `max(0.0, min(1.0, x))` of the shader on a division by zero.
fn change_progress(year: i32, start: i32, end: i32) -> f32 {
    let progress = (year - start) as f32 / (end - start) as f32;
    if progress < 0.0 {
        0.0
    } else if progress < 1.0 {
        progress
    } else {
        1.0
    }
}

/// `sign` of GLSL: 0 for 0.
fn sign(x: f32) -> f32 {
    if x > 0.0 {
        1.0
    } else if x < 0.0 {
        -1.0
    } else {
        0.0
    }
}

/// How much of the shade reaches a plant of nominal size `h` under the canopy
/// (`layerResponse`).
#[must_use]
pub fn layer_response(ab: &Abiotics, p: [i32; 2], h: f32) -> f32 {
    let avg = ab.canopy_at(p)[1];
    if h >= avg {
        return 0.3;
    }
    if h < avg * 0.8 {
        return 1.0;
    }
    (1.0 - (PI * h / (0.4 * avg)).sin().abs().powf(3.0)) * 0.7 + 0.3
}

/// Bell-shaped response to `val` around `c` with range `r` and floor `-a`
/// (`responseFunction`).
///
/// `pow(x, 4.5)` of the shader is computed as `x^4 * sqrt(x)`: the same value within a
/// rounding or two, several times faster than a general power.
#[must_use]
pub fn response_function(val: f32, c: f32, r: f32, a: f32) -> f32 {
    let ln = 0.2_f32.ln();
    let ratio = (val - c).abs() / r;
    let squared = ratio * ratio;
    (1.0 + a) * (squared * squared * ratio.sqrt() * ln).exp() - a
}

/// Response to the temperature of month layer `i` (`tempResponse`).
#[must_use]
pub fn temp_response(ab: &Abiotics, p: [i32; 2], sp: &SpeciesParams, i: i32) -> f32 {
    let st = ab.settings;
    let min_t = ab.temp_bounds[(i * 2) as usize];
    let max_t = ab.temp_bounds[(i * 2 + 1) as usize];
    let mut t = ab.ressource(p, LAYER_TEMPERATURE) * (max_t - min_t) + min_t;
    if st.temp_change_end > 0 {
        let progress = change_progress(st.year, st.temp_change_start, st.temp_change_end);
        t += st.temp_change * progress;
    }
    response_function(t, sp.c_t, sp.r_t, sp.a)
}

/// Response to the moisture (`moistResponse`).
#[must_use]
pub fn moist_response(ab: &Abiotics, p: [i32; 2], sp: &SpeciesParams) -> f32 {
    let st = ab.settings;
    let mut m = ab.ressource(p, LAYER_MOISTURE);
    if st.moist_change_end > 0 {
        let progress = change_progress(st.year, st.moist_change_start, st.moist_change_end);
        m *= 1.0 + (st.moist_change - 1.0) * progress;
    }
    response_function(m, sp.c_m, sp.r_m, sp.a)
}

/// Response to the slope (`slopeResponse`).
#[must_use]
pub fn slope_response(ab: &Abiotics, p: [i32; 2], sp: &SpeciesParams) -> f32 {
    let sl = ab.ressource(p, LAYER_SLOPE);
    response_function(sl, sp.c_sl, sp.r_sl, sp.a)
}

/// Response to the sunlight of month layer `i` under the shade `shadow` (`sunResponse`).
#[must_use]
pub fn sun_response(ab: &Abiotics, p: [i32; 2], sp: &SpeciesParams, i: i32, shadow: f32) -> f32 {
    let s = ab.ressource(p, i as usize) * shadow;
    response_function(s, sp.c_s, sp.r_s, sp.a)
}

/// Response to the wind (`windResponse`).
#[must_use]
pub fn wind_response(ab: &Abiotics, p: [i32; 2], sp: &SpeciesParams) -> f32 {
    if !ab.use_wind {
        return 1.0;
    }
    let w = ab.ressource(p, LAYER_WIND);
    response_function(w, 0.0, 0.7, sp.a)
}

/// The part of the vigor of a species in a cell that is the same every month of a year:
/// the smallest of the slope, moisture and wind responses, and the boost.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SiteVigor {
    /// `min(f_sl, min(f_m, f_w))`.
    pub limit: f32,
    /// The boost term `B`.
    pub boost: f32,
}

/// The monthly terms of `ComputeVigor` a caller can reuse within a year.
#[must_use]
pub fn site_vigor(ab: &Abiotics, p: [i32; 2], s: usize) -> SiteVigor {
    let sp = &ab.s_params[s];
    let f_m = moist_response(ab, p, sp);
    let f_sl = slope_response(ab, p, sp);
    let f_w = wind_response(ab, p, sp);
    let layer = s * ab.dims.cells10();
    let raw = ab.boost[layer + flatten(p[0] / 5, p[1] / 5, ab.dims.nx10)];
    SiteVigor {
        limit: f_sl.min(f_m.min(f_w)),
        boost: sign(raw) * (raw * raw).min(1.0),
    }
}

/// The shade a plant of nominal size `size` gets under the light `light` (`shadow` of
/// `ComputeVigor`).
#[must_use]
pub fn shadow(ab: &Abiotics, p: [i32; 2], size: f32, light: f32) -> f32 {
    1.0 - (1.0 - light) * layer_response(ab, p, size)
}

/// `ComputeVigor` from its yearly terms: the vigor of species `s` at cell `p` in month
/// layer `month` under the shade `shadow`.
#[must_use]
pub fn monthly_vigor(
    ab: &Abiotics,
    p: [i32; 2],
    s: usize,
    month: i32,
    shadow: f32,
    site: &SiteVigor,
) -> f32 {
    let sp = &ab.s_params[s];
    let f_t = temp_response(ab, p, sp, month);
    let f_s = sun_response(ab, p, sp, month, shadow);
    (f_s.min(f_t.min(site.limit)) + site.boost).min(1.0)
}

/// Vigor of species `s` at cell `p` in month layer `month`, for a plant of nominal size
/// `size` under the light `light` (`ComputeVigor`).
#[must_use]
pub fn compute_vigor(
    ab: &Abiotics,
    p: [i32; 2],
    s: usize,
    month: i32,
    size: f32,
    light: f32,
) -> f32 {
    let site = site_vigor(ab, p, s);
    monthly_vigor(ab, p, s, month, shadow(ab, p, size, light), &site)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn response_peaks_at_the_optimum_and_reaches_the_floor() {
        assert_eq!(response_function(5.0, 5.0, 2.0, 0.2), 1.0);
        let at_range = response_function(7.0, 5.0, 2.0, 0.2);
        assert!((at_range - (1.2 * 0.2 - 0.2)).abs() < 1e-6);
        assert!((response_function(50.0, 5.0, 2.0, 0.2) + 0.2).abs() < 1e-6);
    }

    #[test]
    fn sign_of_zero_is_zero() {
        assert_eq!(sign(0.0), 0.0);
        assert_eq!(sign(-3.0), -1.0);
        assert_eq!(sign(0.5), 1.0);
    }
}
