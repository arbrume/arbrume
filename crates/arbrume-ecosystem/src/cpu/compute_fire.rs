// Copyright (c) 2026 Arches Research Group (MIT, see THIRD_PARTY.md). Ported from GPUEcosys.
//! `shaders/compute_fire.glsl`: one step of a wildfire. A burning cell burns out, loses its
//! tree and saplings, and may ignite each of its eight neighbours.
//!
//! The shader lets a burning cell write the burn state of its neighbours while they run,
//! so a neighbour ignited early in a dispatch may itself burn out in the same dispatch.
//! Here every cell reads the state from before the step: fire spreads by one cell per
//! step and the outcome does not depend on the order of execution. `GetDensity` of the
//! shader only feeds two factors that are commented out of the burn probability, so it is
//! not evaluated.

use arbrume_core::math::DetMath;
use rayon::prelude::*;

use crate::buffers::{Buffers, LAYER_TEMPERATURE};
use crate::data::MAX_SPECIES;
use crate::ecosystem_simulation::Settings;
use crate::include::common::{PI, coord};
use crate::include::encoding::{
    BURNED, BURNING, FLAMMABLE, decode_burn_flag, encode_burn_flag, encode_species,
};
use crate::include::random::hash01_cell;

/// Base probability of ignition (`p0`).
const P0: f32 = 0.6;
/// Wind coefficients (`wind_c1`, `wind_c2`).
const WIND_C: [f32; 2] = [0.045, 0.191];
/// Exponent of the canopy height (`height_d`).
const HEIGHT_D: f32 = 0.932;
/// Coefficient of the slope in degrees (`slope_a`).
const SLOPE_A: f32 = 0.063;

/// Terrain height in meters at `uv` (`GetTerrainHeight`).
fn get_terrain_height(b: &Buffers, uv: [i32; 2]) -> f32 {
    let cell = (uv[0] + b.dims.nx2 * uv[1]) as usize;
    let [min_h, max_h] = b.height_range;
    b.resources[LAYER_TEMPERATURE * b.dims.cells2() + cell] * (max_h - min_h) + min_h
}

/// The neighbours the burning cell `uv` ignites, as cell indices.
fn ignited(b: &Buffers, st: &Settings, uv: [i32; 2]) -> Vec<usize> {
    let d = b.dims;
    let h0 = get_terrain_height(b, uv);
    let wind = st.wind_dir;
    let canopy = b.canopy[(uv[0] / 5 + d.nx10 * (uv[1] / 5)) as usize][0];
    let p_height = (canopy / 50.0).det_powf(HEIGHT_D);
    let mut cells = Vec::new();
    for (i, j) in (-1..2).flat_map(|i| (-1..2).map(move |j| (i, j))) {
        let pos = [uv[0] + i, uv[1] + j];
        let outside = pos[0] >= d.nx2 || pos[1] >= d.ny2 || pos[0].min(pos[1]) < 0;
        if (i == 0 && j == 0) || outside {
            continue;
        }
        let h1 = get_terrain_height(b, pos);
        let dist = ((i * i * 2 * 2 + j * j * 2 * 2) as f32).sqrt();
        let slope = ((h1 - h0) / dist).det_atan() * 180.0 / PI;
        let dir = [i as f32 / dist, j as f32 / dist];
        let p_slope = (SLOPE_A * slope).det_exp();
        let lengths = dir[0].det_hypot(dir[1]) * wind[0].det_hypot(wind[1]);
        let cos_w = (dir[0] * wind[0] + dir[1] * wind[1]) / lengths;
        let p_wind = (st.wind_speed * (WIND_C[0] + WIND_C[1] * (cos_w - 1.0))).det_exp();
        let p_burn = P0 * p_height * p_slope * p_wind;
        let r = hash01_cell(uv, st.year, 8 + (i + 1) * 3 + (j + 1));
        let cell = (pos[0] + d.nx2 * pos[1]) as usize;
        if decode_burn_flag(b.species[cell]) == FLAMMABLE && r < p_burn {
            cells.push(cell);
        }
    }
    cells
}

/// Advances the fire by one step: `species`, `age` and `regenLayers`.
pub fn compute_fire(b: &mut Buffers, settings: &Settings) {
    let nx = b.dims.nx2;
    let burning: Vec<usize> = (0..b.species.len())
        .into_par_iter()
        .filter(|cell| decode_burn_flag(b.species[*cell]) == BURNING)
        .collect();
    let uv = |cell: usize| [coord(cell) % nx, coord(cell) / nx];
    let spread = burning
        .par_iter()
        .map(|cell| ignited(b, settings, uv(*cell)));
    let spread: Vec<Vec<usize>> = spread.collect();
    let cells = b.dims.cells2();
    for cell in burning {
        let burned = encode_burn_flag(b.species[cell], BURNED);
        b.species[cell] = encode_species(burned, MAX_SPECIES);
        b.age[cell] = 0.0;
        for s in 0..b.nb_species {
            b.regen_layers[s * cells + cell] = 0.0;
        }
    }
    for cell in spread.into_iter().flatten() {
        b.species[cell] = encode_burn_flag(b.species[cell], BURNING);
    }
}
