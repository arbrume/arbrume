// Copyright (c) 2026 Arches Research Group (MIT, see THIRD_PARTY.md). Ported from GPUEcosys.
//! `shaders/compute_individuals.glsl`: one month of the mature trees: light, vigor, carbon,
//! growth, and death at the end of the season.
//!
//! A tree only reads its own cell and grids the pass does not write, so the nine
//! dispatches of a season commute with the loop over the cells. [`compute_individuals_season`]
//! runs the months of each cell in a row, which visits the grids once instead of nine
//! times and lets a cell keep what does not change from month to month: the responses to
//! slope, moisture and wind, and the light over its crown while the tree has not grown.

use std::ops::Range;

use rayon::prelude::*;

use crate::buffers::{Buffers, DIM_LIP};
use crate::data::{MAX_SPECIES, SpeciesParams};
use crate::ecosystem_simulation::Settings;
use crate::include::common::coord;
use crate::include::encoding::{decode_species, encode_species};
use crate::include::lip::{Lips, patch_index};
use crate::include::random::hash01_uvec3;
use crate::include::species::{get_canopy_radius, get_height};
use crate::include::vigor::{Abiotics, monthly_vigor, shadow, site_vigor};

/// What the pass reads besides the cell it writes.
struct Inputs<'a> {
    abiotics: Abiotics<'a>,
    lif: &'a [f32],
    lips: Lips<'a>,
    /// `1 - pow(pa_max, 1 / a_max)` of each species.
    p_death_age: Vec<f32>,
    /// The values of `monthIndex` to run.
    months: Range<i32>,
}

/// The texels of one cell the pass writes.
struct Cell<'a> {
    uv: [i32; 2],
    species: &'a mut u8,
    age: &'a mut f32,
    carbon_pool: &'a mut f32,
}

/// Mean light over the crown of the tree at `uv`, without its own shade ("Get LIF value"),
/// summed along the rows of the light field where the shader sums along its columns.
fn crown_light(inputs: &Inputs, uv: [i32; 2], sp: u32, height: f32) -> f32 {
    let dims = inputs.abiotics.dims;
    let cr = get_canopy_radius(height, &inputs.abiotics.s_params[sp as usize]);
    let scale = (height / inputs.abiotics.canopy_at(uv)[0]).min(1.0);
    let center = [DIM_LIP / 2, DIM_LIP / 2 + patch_index(height) * DIM_LIP];
    let reach = (cr / 2.0).floor() as i32;
    let (mut nb, mut f_light) = (0, 0.0);
    for j in (-reach).max(-uv[1])..=reach.min(dims.ny2 - 1 - uv[1]) {
        for i in (-reach).max(-uv[0])..=reach.min(dims.nx2 - 1 - uv[0]) {
            if ((i * 2 * i * 2 + j * 2 * j * 2) as f32).sqrt() > cr {
                continue;
            }
            nb += 1;
            let light = inputs.lif[(uv[0] + i + dims.nx2 * (uv[1] + j)) as usize].max(0.0);
            let lip = if height < 4.0 {
                0.0
            } else {
                inputs.lips.load(center[0] + i, center[1] + j, sp)
            };
            let contrib = 1.0 - scale * lip;
            f_light += if contrib == 0.0 { 1.0 } else { light / contrib };
        }
    }
    if nb > 0 {
        f_light /= nb as f32;
    }
    f_light.min(1.0)
}

/// Whether the tree dies this year ("Test death only at the end of the growth season").
fn dies(st: &Settings, uv: [i32; 2], p_death_age: f32, carbon: f32) -> bool {
    let p_death_stress = (-carbon).max(0.0);
    let p_death = (p_death_age + p_death_stress).min(1.0);
    hash01_uvec3([uv[0] as u32, uv[1] as u32, st.year as u32]) <= p_death
}

/// The month layer, the length of the season and its last month for `month_index`, or
/// `None` when the species does not grow that month.
fn season(params: &SpeciesParams, month_index: i32) -> Option<(i32, i32, i32)> {
    if params.long_growth_season != 0 {
        Some((month_index, 9, 8))
    } else if month_index >= 6 {
        None
    } else {
        Some((month_index + 1, 6, 6))
    }
}

/// `main` of the shader for one cell, once per month of `inputs.months`.
fn step(inputs: &Inputs, cell: &mut Cell) {
    let ab = &inputs.abiotics;
    let sp = decode_species(*cell.species);
    if sp >= MAX_SPECIES || ab.s_params[sp as usize].enabled != 1 {
        return;
    }
    let params = &ab.s_params[sp as usize];
    let site = site_vigor(ab, cell.uv, sp as usize);
    let mut shade: Option<(u32, f32)> = None;
    for month_index in inputs.months.clone() {
        let Some((i, s_length, last_month)) = season(params, month_index) else {
            return;
        };
        let mut t = *cell.age;
        let shadow = match shade {
            Some((age, shadow)) if age == t.to_bits() => shadow,
            _ => {
                let h = get_height(t, params);
                let f_light = crown_light(inputs, cell.uv, sp, h);
                shadow(ab, cell.uv, h, f_light)
            }
        };
        shade = Some((t.to_bits(), shadow));
        let vigor = monthly_vigor(ab, cell.uv, sp as usize, i, shadow, &site);

        let mut c = *cell.carbon_pool + vigor;
        if c > 1.0 {
            let vitality = (c - 1.0).max(0.0);
            c = 1.0;
            t += vitality.max(0.0) / s_length as f32;
        }
        let checked = ab.settings.do_death && i == last_month;
        let dead = checked && dies(ab.settings, cell.uv, inputs.p_death_age[sp as usize], c);
        *cell.age = if dead { 0.0 } else { t };
        *cell.carbon_pool = c;
        if dead {
            *cell.species = encode_species(*cell.species, MAX_SPECIES);
            return;
        }
    }
}

/// Runs the dispatches `months` of the shader, cell by cell.
fn run(b: &mut Buffers, settings: &Settings, months: Range<i32>) {
    let nx = b.dims.nx2 as usize;
    let p_death_age = |sp: &SpeciesParams| 1.0 - sp.pa_max.powf(1.0 / sp.a_max);
    let inputs = Inputs {
        abiotics: super::abiotics!(b, settings),
        lif: &b.lif,
        lips: super::lips!(b),
        p_death_age: b.s_params.iter().map(p_death_age).collect(),
        months,
    };
    let rows = (
        b.species.par_chunks_mut(nx),
        b.age.par_chunks_mut(nx),
        b.carbon_pool.par_chunks_mut(nx),
    );
    let rows = rows.into_par_iter().enumerate();
    rows.for_each(|(y, (species, age, carbon_pool))| {
        for (x, species) in species.iter_mut().enumerate() {
            let mut cell = Cell {
                uv: [coord(x), coord(y)],
                species,
                age: &mut age[x],
                carbon_pool: &mut carbon_pool[x],
            };
            step(&inputs, &mut cell);
        }
    });
}

/// Updates `age`, `carbonPool` and `species` for month layer `month_index` (0 to 8): one
/// dispatch of the shader.
pub fn compute_individuals(b: &mut Buffers, settings: &Settings, month_index: i32) {
    run(b, settings, month_index..month_index + 1);
}

/// The nine dispatches of a growth season (the month loop of `StepIndividuals`).
pub fn compute_individuals_season(b: &mut Buffers, settings: &Settings) {
    run(b, settings, 0..9);
}
