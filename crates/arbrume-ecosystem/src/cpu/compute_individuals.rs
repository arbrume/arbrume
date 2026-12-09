// Copyright (c) 2026 Arches Research Group (MIT, see THIRD_PARTY.md). Ported from GPUEcosys.
//! `shaders/compute_individuals.glsl`: one month of the mature trees: light, vigor, carbon,
//! growth, and death at the end of the season.

use rayon::prelude::*;

use crate::buffers::Buffers;
use crate::data::{MAX_SPECIES, SpeciesParams};
use crate::ecosystem_simulation::Settings;
use crate::include::common::coord;
use crate::include::encoding::{decode_species, encode_species};
use crate::include::lip::{Lips, get_lif_contribution};
use crate::include::random::hash01_uvec3;
use crate::include::species::{get_canopy_radius, get_height};
use crate::include::vigor::{Abiotics, compute_vigor};

/// What the pass reads besides the cell it writes.
struct Inputs<'a> {
    abiotics: Abiotics<'a>,
    lif: &'a [f32],
    lips: Lips<'a>,
    month_index: i32,
}

/// Mean light over the crown of the tree at `uv`, without its own shade ("Get LIF value").
fn crown_light(inputs: &Inputs, uv: [i32; 2], sp: u32, height: f32) -> f32 {
    let dims = inputs.abiotics.dims;
    let cr = get_canopy_radius(height, &inputs.abiotics.s_params[sp as usize]);
    let tallest = inputs.abiotics.canopy_at(uv)[0];
    let r = (cr / 2.0).floor() as i32;
    let (mut nb, mut f_light) = (0, 0.0);
    for (i, j) in (-r..=r).flat_map(|i| (-r..=r).map(move |j| (i, j))) {
        let coords = [uv[0] + i, uv[1] + j];
        let length = ((i * 2 * i * 2 + j * 2 * j * 2) as f32).sqrt();
        let outside =
            coords[0].min(coords[1]) < 0 || coords[0] >= dims.nx2 || coords[1] >= dims.ny2;
        if length > cr || outside {
            continue;
        }
        nb += 1;
        let light = inputs.lif[(coords[0] + dims.nx2 * coords[1]) as usize].max(0.0);
        let contrib = get_lif_contribution(&inputs.lips, sp, height, tallest, [i, j]);
        f_light += if contrib == 0.0 { 1.0 } else { light / contrib };
    }
    if nb > 0 {
        f_light /= nb as f32;
    }
    f_light.min(1.0)
}

/// Whether the tree dies this year ("Test death only at the end of the growth season").
fn dies(st: &Settings, uv: [i32; 2], sp: &SpeciesParams, carbon: f32) -> bool {
    let p_death_age = 1.0 - sp.pa_max.powf(1.0 / sp.a_max);
    let p_death_stress = (-carbon).max(0.0);
    let p_death = (p_death_age + p_death_stress).min(1.0);
    hash01_uvec3([uv[0] as u32, uv[1] as u32, st.year as u32]) <= p_death
}

/// `main` of the shader for the cell `uv`.
fn step(inputs: &Inputs, uv: [i32; 2], species: &mut u8, age: &mut f32, carbon_pool: &mut f32) {
    let st = inputs.abiotics.settings;
    let sp = decode_species(*species);
    if sp >= MAX_SPECIES || inputs.abiotics.s_params[sp as usize].enabled != 1 {
        return;
    }
    let params = &inputs.abiotics.s_params[sp as usize];
    let mut i = inputs.month_index;
    let (s_length, last_month) = if params.long_growth_season != 0 {
        (9, 8)
    } else {
        if inputs.month_index >= 6 {
            return;
        }
        i += 1;
        (6, 6)
    };
    let mut t = *age;
    let h = get_height(t, params);
    let f_light = crown_light(inputs, uv, sp, h);
    let vigor = compute_vigor(&inputs.abiotics, uv, sp as usize, i, h, f_light);

    let mut c = *carbon_pool + vigor;
    if c > 1.0 {
        let vitality = (c - 1.0).max(0.0);
        c = 1.0;
        t += vitality.max(0.0) / s_length as f32;
    }
    if st.do_death && i == last_month && dies(st, uv, params, c) {
        t = 0.0;
        *species = encode_species(*species, MAX_SPECIES);
    }
    *age = t;
    *carbon_pool = c;
}

/// Updates `age`, `carbonPool` and `species` for month layer `month_index` (0 to 8).
pub fn compute_individuals(b: &mut Buffers, settings: &Settings, month_index: i32) {
    let nx = b.dims.nx2 as usize;
    let inputs = Inputs {
        abiotics: super::abiotics!(b, settings),
        lif: &b.lif,
        lips: super::lips!(b),
        month_index,
    };
    let rows = (
        b.species.par_chunks_mut(nx),
        b.age.par_chunks_mut(nx),
        b.carbon_pool.par_chunks_mut(nx),
    );
    let rows = rows.into_par_iter().enumerate();
    rows.for_each(|(y, (species, age, carbon_pool))| {
        for x in 0..nx {
            let uv = [coord(x), coord(y)];
            step(
                &inputs,
                uv,
                &mut species[x],
                &mut age[x],
                &mut carbon_pool[x],
            );
        }
    });
}
