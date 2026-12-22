// Copyright (c) 2026 Arches Research Group (MIT, see THIRD_PARTY.md). Ported from GPUEcosys.
//! `shaders/compute_seeding.glsl`: a seed may start the saplings of one species in a cell.

use arbrume_core::math::DetMath;
use rayon::prelude::*;

use crate::buffers::{Buffers, SEED_MONTH, START_LGC};
use crate::data::MAX_SPECIES;
use crate::ecosystem_simulation::Settings;
use crate::include::common::coord;
use crate::include::encoding::{FLAMMABLE, encode_burn_flag};
use crate::include::random::{hash01_cell, normal_dist};
use crate::include::vigor::{Abiotics, CellClimate, SpeciesLanes, shadow};

/// What the pass reads besides the cell it writes.
struct Inputs<'a> {
    abiotics: Abiotics<'a>,
    lif: &'a [f32],
    mask: &'a [f32],
    s_probs: &'a [f32],
    /// `pow(a_max, 1.2)` of each species.
    age_weights: Vec<f32>,
    lanes: Vec<SpeciesLanes>,
}

/// The species a seed lands for at `uv`, if any: the two draws of the shader.
fn seeded_species(inputs: &Inputs, uv: [i32; 2]) -> Option<usize> {
    let ab = &inputs.abiotics;
    let d = ab.dims;
    let coarse = (uv[0] / 10 + d.nx20 * (uv[1] / 10)) as usize;
    let lif = inputs.lif[(uv[0] + d.nx2 * uv[1]) as usize];
    let seed_month = SEED_MONTH - START_LGC;
    let first_draw = hash01_cell(uv, ab.settings.year, 0);
    // A vigor is at most 1, so the largest seed probability bounds `maxV`.
    let enabled = ab
        .s_params
        .iter()
        .enumerate()
        .filter(|(_, sp)| sp.enabled != 0);
    let probs = enabled.map(|(s, _)| inputs.s_probs[s * d.cells20() + coarse]);
    if first_draw >= probs.fold(0.0, f32::max) {
        return None;
    }
    let (mut max_v, mut total_v) = (0.0_f32, 0.0_f32);
    let mut cumulated_v = [0.0_f32; MAX_SPECIES as usize + 1];
    let shadow = shadow(ab, uv, 0.0, lif);
    let climate = CellClimate::of_month(ab, uv, seed_month as usize);
    for (s, _) in ab
        .s_params
        .iter()
        .enumerate()
        .filter(|(_, sp)| sp.enabled != 0)
    {
        let s_prob = inputs.s_probs[s * d.cells20() + coarse];
        let month = climate.site(ab, uv, (s, &inputs.lanes[s]), seed_month as usize, shadow);
        let mut vigor = (s_prob * month.vigor()).max(0.0);
        max_v = max_v.max(vigor);
        vigor /= inputs.age_weights[s];
        total_v += vigor;
        cumulated_v[s] = total_v;
    }
    if first_draw >= max_v {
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
    let abiotics = super::abiotics!(b, settings);
    let inputs = Inputs {
        lanes: SpeciesLanes::all(&abiotics),
        abiotics,
        lif: &b.lif,
        mask: &b.mask,
        s_probs: &b.s_probs,
        age_weights: b.s_params.iter().map(|sp| sp.a_max.det_powf(1.2)).collect(),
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
