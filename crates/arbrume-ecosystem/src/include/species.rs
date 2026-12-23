// Copyright (c) 2026 Arches Research Group (MIT, see THIRD_PARTY.md). Ported from GPUEcosys.
//! `shaders/include/species.glsl`.

use crate::data::SpeciesParams;
use arbrume_core::math::DetMath;

/// Height in meters at the nominal age `t` (`GetHeight`).
#[must_use]
pub fn get_height(t: f32, sp: &SpeciesParams) -> f32 {
    ((2.0 / (1.0 + ((t / sp.a_max) * sp.q).det_exp())) - 1.0) * sp.hmax
}

/// Canopy radius in meters of a tree of `h` meters (`GetCanopyRadius`).
#[must_use]
pub fn get_canopy_radius(h: f32, sp: &SpeciesParams) -> f32 {
    h * sp.cr_slope
}
