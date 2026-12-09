// Copyright (c) 2026 Arches Research Group (MIT, see THIRD_PARTY.md). Ported from GPUEcosys.
//! `shaders/compute_seeding.glsl`: a seed may start the saplings of one species in a cell.

use rayon::prelude::*;

use crate::buffers::{Buffers, SEED_MONTH, START_LGC};
use crate::ecosystem_simulation::Settings;
use crate::include::common::coord;
use crate::include::encoding::{FLAMMABLE, encode_burn_flag};
use crate::include::random::{hash01_cell, normal_dist};
use crate::include::vigor::{Abiotics, compute_vigor};

/// What the pass reads besides the cell it writes.
struct Inputs<'a> {
    abiotics: Abiotics<'a>,
    lif: &'a [f32],
    mask: &'a [f32],
    s_probs: &'a [f32],
}

/// The species a seed lands for at `uv`, if any: the two draws of the shader.
fn seeded_species(inputs: &Inputs, uv: [i32; 2]) -> Option<usize> {
    let ab = &inputs.abiotics;
    let d = ab.dims;
    let coarse = (uv[0] / 10 + d.nx20 * (uv[1] / 10)) as usize;
    let lif = inputs.lif[(uv[0] + d.nx2 * uv[1]) as usize];
    let seed_month = SEED_MONTH - START_LGC;
    let (mut max_v, mut total_v) = (0.0_f32, 0.0_f32);
    let mut cumulated_v = vec![0.0_f32; ab.s_params.len()];
    for (s, sp) in ab
        .s_params
        .iter()
        .enumerate()
        .filter(|(_, sp)| sp.enabled != 0)
    {
        let s_prob = inputs.s_probs[s * d.cells20() + coarse];
        let mut vigor = (s_prob * compute_vigor(ab, uv, s, seed_month, 0.0, lif)).max(0.0);
        max_v = max_v.max(vigor);
        vigor /= sp.a_max.powf(1.2);
        total_v += vigor;
        cumulated_v[s] = total_v;
    }
    if hash01_cell(uv, ab.settings.year, 0) >= max_v {
        return None;
    }
    let r = hash01_cell(uv, ab.settings.year, 1) * total_v;
    let enabled = ab
        .s_params
        .iter()
        .enumerate()
        .filter(|(_, sp)| sp.enabled != 0);
    enabled.map(|(s, _)| s).find(|s| r <= cumulated_v[*s])
}

/// Updates `regenLayers` and the burn state of `species`.
pub fn compute_seeding(b: &mut Buffers, settings: &Settings) {
    let (nx, ny) = (b.dims.nx2 as usize, b.dims.ny2 as usize);
    let inputs = Inputs {
        abiotics: super::abiotics!(b, settings),
        lif: &b.lif,
        mask: &b.mask,
        s_probs: &b.s_probs,
    };
    let regen = super::layer_rows(&mut b.regen_layers, b.nb_species, nx, ny);
    let rows = (regen, b.species.par_chunks_mut(nx))
        .into_par_iter()
        .enumerate();
    rows.for_each(|(y, (mut regen, species))| {
        for x in 0..nx {
            let uv = [coord(x), coord(y)];
            if inputs.mask[x + nx * y] != 0.0 {
                continue;
            }
            let Some(s) = seeded_species(&inputs, uv) else {
                continue;
            };
            if regen[s][x] <= 0.0 {
                let r1 = hash01_cell(uv, settings.year, 2);
                let r2 = hash01_cell(uv, settings.year, 3);
                regen[s][x] = normal_dist(r1, r2, 2.0, 1.5);
                species[x] = encode_burn_flag(species[x], FLAMMABLE);
            }
        }
    });
}
