// Copyright (c) 2026 Arches Research Group (MIT, see THIRD_PARTY.md). Ported from GPUEcosys.
//! `shaders/include/vigor.glsl`: the response of a species to the conditions of a cell.
//!
//! Each response is split into its input (the temperature, sunlight, moisture, slope or
//! wind of the cell) and [`response_function`]. [`CellClimate`] reads the inputs of a cell
//! once for all species, and evaluates the responses of a species eight at a time with
//! the parameters laid out by [`SpeciesLanes`] (`crate::response` documents how): the
//! months of a season as the lanes of a vector, and the site terms with the terms of one
//! month in another.

use crate::buffers::{Dimensions, LAYER_MOISTURE, LAYER_SLOPE, LAYER_TEMPERATURE, LAYER_WIND};
use crate::data::SpeciesParams;
use crate::ecosystem_simulation::Settings;
use crate::include::common::{PI, coord, flatten};
pub use crate::response::response_function;
use crate::response::{LANES, response};
use arbrume_core::math::DetMath;
use wide::f32x8;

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
    pub(crate) fn ressource(&self, p: [i32; 2], layer: usize) -> f32 {
        let index = layer * self.dims.cells2() + flatten(p[0], p[1], self.dims.nx2);
        self.ressources[index]
    }

    /// `imageLoad(canopy, p / 5)`.
    #[must_use]
    pub fn canopy_at(&self, p: [i32; 2]) -> [f32; 2] {
        self.canopy[flatten(p[0] / 5, p[1] / 5, self.dims.nx10)]
    }

    /// The temperature of month layer `i` with the climate change (`tempResponse`).
    pub(crate) fn temperature(&self, p: [i32; 2], i: i32) -> f32 {
        let st = self.settings;
        let min_t = self.temp_bounds[(i * 2) as usize];
        let max_t = self.temp_bounds[(i * 2 + 1) as usize];
        let mut t = self.ressource(p, LAYER_TEMPERATURE) * (max_t - min_t) + min_t;
        if st.temp_change_end > 0 {
            let progress = change_progress(st.year, st.temp_change_start, st.temp_change_end);
            t += st.temp_change * progress;
        }
        t
    }

    /// The moisture with the climate change (`moistResponse`).
    pub(crate) fn moisture(&self, p: [i32; 2]) -> f32 {
        let st = self.settings;
        let mut m = self.ressource(p, LAYER_MOISTURE);
        if st.moist_change_end > 0 {
            let progress = change_progress(st.year, st.moist_change_start, st.moist_change_end);
            m *= 1.0 + (st.moist_change - 1.0) * progress;
        }
        m
    }

    /// The sunlight of month layer `i` under the shade `shadow` (`sunResponse`).
    pub(crate) fn sunlight(&self, p: [i32; 2], i: i32, shadow: f32) -> f32 {
        self.ressource(p, i as usize) * shadow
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
    (1.0 - (PI * h / (0.4 * avg)).det_sin().abs().det_powf(3.0)) * 0.7 + 0.3
}

/// Response to the temperature of month layer `i` (`tempResponse`).
#[must_use]
pub fn temp_response(ab: &Abiotics, p: [i32; 2], sp: &SpeciesParams, i: i32) -> f32 {
    response_function(ab.temperature(p, i), sp.c_t, sp.r_t, sp.a)
}

/// Response to the moisture (`moistResponse`).
#[must_use]
pub fn moist_response(ab: &Abiotics, p: [i32; 2], sp: &SpeciesParams) -> f32 {
    response_function(ab.moisture(p), sp.c_m, sp.r_m, sp.a)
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
    response_function(ab.sunlight(p, i, shadow), sp.c_s, sp.r_s, sp.a)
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

impl SiteVigor {
    /// The site terms of species `s` at `p` from its three responses.
    pub(crate) fn new(ab: &Abiotics, p: [i32; 2], s: usize, [f_m, f_sl, f_w]: [f32; 3]) -> Self {
        let layer = s * ab.dims.cells10();
        let raw = ab.boost[layer + flatten(p[0] / 5, p[1] / 5, ab.dims.nx10)];
        Self {
            limit: f_sl.min(f_m.min(f_w)),
            boost: sign(raw) * (raw * raw).min(1.0),
        }
    }
}

/// The monthly terms of `ComputeVigor` a caller can reuse within a year.
#[must_use]
pub fn site_vigor(ab: &Abiotics, p: [i32; 2], s: usize) -> SiteVigor {
    let sp = &ab.s_params[s];
    let f_m = moist_response(ab, p, sp);
    let f_sl = slope_response(ab, p, sp);
    let f_w = wind_response(ab, p, sp);
    SiteVigor::new(ab, p, s, [f_m, f_sl, f_w])
}

/// The shade a plant of nominal size `size` gets under the light `light` (`shadow` of
/// `ComputeVigor`).
#[must_use]
pub fn shadow(ab: &Abiotics, p: [i32; 2], size: f32, light: f32) -> f32 {
    1.0 - (1.0 - light) * layer_response(ab, p, size)
}

/// `ComputeVigor` from its terms: the temperature response `f_t` and sunlight response
/// `f_s` of a month, and the site terms.
#[must_use]
pub fn vigor_of(f_t: f32, f_s: f32, site: &SiteVigor) -> f32 {
    (f_s.min(f_t.min(site.limit)) + site.boost).min(1.0)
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
    vigor_of(f_t, f_s, site)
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

/// Lane of the moisture in [`CellClimate::site`].
const LANE_MOIST: usize = 0;
/// Lane of the slope.
const LANE_SLOPE: usize = 1;
/// Lane of the wind.
const LANE_WIND: usize = 2;
/// Lane of the temperature of the month asked for.
const LANE_TEMP: usize = 3;
/// Lane of the sunlight of the month asked for.
const LANE_SUN: usize = 4;

/// The parameters of a species laid out for [`CellClimate`]: the site vector holds the
/// moisture, slope, wind, temperature and sunlight terms in lanes 0 to 4, the month
/// vectors one month per lane.
#[derive(Debug, Clone, Copy)]
pub struct SpeciesLanes {
    site_c: f32x8,
    site_r: f32x8,
    c_t: f32x8,
    r_t: f32x8,
    c_s: f32x8,
    r_s: f32x8,
    a: f32x8,
}

impl SpeciesLanes {
    /// The lanes of `sp`.
    #[must_use]
    pub fn new(sp: &SpeciesParams) -> Self {
        let mut site_c = [0.0; LANES];
        let mut site_r = [1.0; LANES];
        site_c[..5].copy_from_slice(&[sp.c_m, sp.c_sl, 0.0, sp.c_t, sp.c_s]);
        site_r[..5].copy_from_slice(&[sp.r_m, sp.r_sl, 0.7, sp.r_t, sp.r_s]);
        Self {
            site_c: f32x8::new(site_c),
            site_r: f32x8::new(site_r),
            c_t: f32x8::splat(sp.c_t),
            r_t: f32x8::splat(sp.r_t),
            c_s: f32x8::splat(sp.c_s),
            r_s: f32x8::splat(sp.r_s),
            a: f32x8::splat(sp.a),
        }
    }

    /// The lanes of every species of `ab`.
    #[must_use]
    pub fn all(ab: &Abiotics) -> Vec<Self> {
        ab.s_params.iter().map(Self::new).collect()
    }
}

/// What the responses read from a cell, the same for every species: its moisture, slope
/// and wind, and its temperature and sunlight (before the shade) of the nine month
/// layers, months 0 to 7 as the lanes of a vector.
#[derive(Debug, Clone, Copy)]
pub struct CellClimate {
    site: [f32; 3],
    temp: [f32; 9],
    sun: [f32; 9],
    temp_lanes: f32x8,
    sun_lanes: f32x8,
}

/// The responses of a species in a cell for one month, with its site terms.
#[derive(Debug, Clone, Copy)]
pub struct MonthResponses {
    /// The site terms.
    pub site: SiteVigor,
    /// The temperature response.
    pub f_t: f32,
    /// The sunlight response.
    pub f_s: f32,
}

impl MonthResponses {
    /// `ComputeVigor` of the month.
    #[must_use]
    pub fn vigor(&self) -> f32 {
        vigor_of(self.f_t, self.f_s, &self.site)
    }
}

impl CellClimate {
    /// The climate of cell `p`.
    #[must_use]
    pub fn new(ab: &Abiotics, p: [i32; 2]) -> Self {
        let temp: [f32; 9] = std::array::from_fn(|i| ab.temperature(p, coord(i)));
        let sun: [f32; 9] = std::array::from_fn(|i| ab.ressource(p, i));
        let first = |v: &[f32; 9]| f32x8::new(std::array::from_fn(|i| v[i]));
        Self {
            site: Self::site_inputs(ab, p),
            temp_lanes: first(&temp),
            sun_lanes: first(&sun),
            temp,
            sun,
        }
    }

    /// The climate of cell `p` for [`CellClimate::site`] in month layer `month` only.
    #[must_use]
    pub fn of_month(ab: &Abiotics, p: [i32; 2], month: usize) -> Self {
        let mut temp = [0.0; 9];
        let mut sun = [0.0; 9];
        temp[month] = ab.temperature(p, coord(month));
        sun[month] = ab.ressource(p, month);
        Self {
            site: Self::site_inputs(ab, p),
            temp_lanes: f32x8::ZERO,
            sun_lanes: f32x8::ZERO,
            temp,
            sun,
        }
    }

    /// The moisture, slope and wind of cell `p`.
    fn site_inputs(ab: &Abiotics, p: [i32; 2]) -> [f32; 3] {
        let wind = if ab.use_wind {
            ab.ressource(p, LAYER_WIND)
        } else {
            0.0
        };
        [ab.moisture(p), ab.ressource(p, LAYER_SLOPE), wind]
    }

    /// The site terms of species `s` and its responses in month layer `month` under
    /// `shadow`, in one vector.
    #[must_use]
    pub fn site(
        &self,
        ab: &Abiotics,
        p: [i32; 2],
        (s, lanes): (usize, &SpeciesLanes),
        month: usize,
        shadow: f32,
    ) -> MonthResponses {
        let mut val = [0.0; LANES];
        val[..3].copy_from_slice(&self.site);
        val[LANE_TEMP] = self.temp[month];
        val[LANE_SUN] = self.sun[month] * shadow;
        let f = response(f32x8::new(val), lanes.site_c, lanes.site_r, lanes.a).to_array();
        let f_w = if ab.use_wind { f[LANE_WIND] } else { 1.0 };
        MonthResponses {
            site: SiteVigor::new(ab, p, s, [f[LANE_MOIST], f[LANE_SLOPE], f_w]),
            f_t: f[LANE_TEMP],
            f_s: f[LANE_SUN],
        }
    }

    /// The temperature responses of months 0 to 7, and their sunlight responses under
    /// `shadow`.
    #[must_use]
    pub fn months(&self, lanes: &SpeciesLanes, shadow: f32) -> ([f32; LANES], [f32; LANES]) {
        let f_t = response(self.temp_lanes, lanes.c_t, lanes.r_t, lanes.a);
        let sun = self.sun_lanes * f32x8::splat(shadow);
        let f_s = response(sun, lanes.c_s, lanes.r_s, lanes.a);
        (f_t.to_array(), f_s.to_array())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sign_of_zero_is_zero() {
        assert_eq!(sign(0.0), 0.0);
        assert_eq!(sign(-3.0), -1.0);
        assert_eq!(sign(0.5), 1.0);
    }
}
