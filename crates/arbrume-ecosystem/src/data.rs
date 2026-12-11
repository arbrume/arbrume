// Copyright (c) 2026 Arches Research Group (MIT, see THIRD_PARTY.md). Ported from GPUEcosys.
//! Species parameters as the passes read them (`shaders/include/data.glsl`).

use bytemuck::{Pod, Zeroable};

use crate::ecosystem_data::PlantData;

/// Species index of an empty cell, and the upper bound of real species (`maxSpecies`).
pub const MAX_SPECIES: u32 = 63;

/// One species in the storage buffer `sParams` (`SpeciesParams`, 96 bytes, std430).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct SpeciesParams {
    /// Growth function parameter.
    pub q: f32,
    /// Seed dispersal: short distance scale, in meters.
    pub k1: f32,
    /// Seed dispersal: long distance scale, in meters.
    pub k2: f32,
    /// Seed dispersal: share of the long distance kernel.
    pub k3: f32,
    /// Response to sunlight: optimum.
    pub c_s: f32,
    /// Response to sunlight: range.
    pub r_s: f32,
    /// Response to moisture: optimum.
    pub c_m: f32,
    /// Response to moisture: range.
    pub r_m: f32,
    /// Response to temperature: optimum.
    pub c_t: f32,
    /// Response to temperature: range.
    pub r_t: f32,
    /// Response to slope: optimum, in radians.
    pub c_sl: f32,
    /// Response to slope: range, in radians.
    pub r_sl: f32,
    /// Maximum age.
    pub a_max: f32,
    /// Maximum stress value.
    pub a: f32,
    /// 1 for a growth season of nine months, 0 for six.
    pub long_growth_season: i32,
    /// Maximum attainable height, in meters.
    pub hmax: f32,
    /// Share of the individuals that reach the maximum age.
    pub pa_max: f32,
    /// 1 when the species takes part in the simulation.
    pub enabled: i32,
    /// Crown transparency.
    pub ct: f32,
    /// Canopy radius per meter of height.
    pub cr_slope: f32,
    /// Browsing probability.
    pub p_b: f32,
    /// Padding to a multiple of 16 bytes.
    pub pad_1: f32,
    /// Padding.
    pub pad_2: f32,
    /// Padding.
    pub pad_3: f32,
}

impl From<&PlantData> for SpeciesParams {
    /// `SpeciesParamGPU::SpeciesParamGPU` of `ecosystem-simulation-gpu.cpp`.
    fn from(sp: &PlantData) -> Self {
        Self {
            q: sp.q as f32,
            k1: sp.k1 as f32,
            k2: sp.k2 as f32,
            k3: sp.k3 as f32,
            c_s: sp.c_s as f32,
            r_s: sp.r_s as f32,
            c_m: sp.c_m as f32,
            r_m: sp.r_m as f32,
            c_t: sp.c_t as f32,
            r_t: sp.r_t as f32,
            c_sl: sp.c_sl as f32,
            r_sl: sp.r_sl as f32,
            a_max: sp.a_max as f32,
            a: sp.a as f32,
            long_growth_season: i32::from(sp.long_growth_season),
            hmax: sp.hmax as f32,
            pa_max: sp.pa_max as f32,
            enabled: i32::from(sp.enabled),
            ct: sp.ct as f32,
            cr_slope: sp.rad_slope as f32,
            p_b: sp.p_b as f32,
            pad_1: 0.0,
            pad_2: 0.0,
            pad_3: 0.0,
        }
    }
}
