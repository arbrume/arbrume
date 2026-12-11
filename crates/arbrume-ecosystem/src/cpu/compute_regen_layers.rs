// Copyright (c) 2026 Arches Research Group (MIT, see THIRD_PARTY.md). Ported from GPUEcosys.
//! `shaders/compute_regenLayers.glsl`: one year of the saplings, a mean tree per cell and
//! species, and their promotion to a mature tree above the height limit.

use rayon::prelude::*;

use crate::buffers::Buffers;
use crate::data::{MAX_SPECIES, SpeciesParams};
use crate::ecosystem_simulation::Settings;
use crate::include::common::coord;
use crate::include::encoding::{decode_species, encode_species};
use crate::include::random::{hash01_cell, hash01_uvec3, normal_dist};
use crate::include::species::get_height;
use crate::include::vigor::{Abiotics, monthly_vigor, shadow, site_vigor};

/// What the pass reads besides the cell it writes.
struct Inputs<'a> {
    abiotics: Abiotics<'a>,
    lif: &'a [f32],
}

/// The texels of one cell the pass writes.
struct Cell<'a, 'b> {
    uv: [i32; 2],
    /// The row of each regeneration layer.
    regen: &'a mut [&'b mut [f32]],
    species: &'a mut u8,
    age: &'a mut f32,
    carbon_pool: &'a mut f32,
}

impl Cell<'_, '_> {
    /// A mature tree of species `s` replaces the saplings of the cell ("Instantiation").
    fn instantiate(&mut self, s: usize, a: f32) {
        *self.age = a;
        *self.carbon_pool = 1.0;
        *self.species = encode_species(*self.species, s as u32);
        let x = self.uv[0] as usize;
        self.regen.iter_mut().for_each(|layer| layer[x] = 0.0);
    }

    /// Whether the cell has no mature tree.
    fn is_free(&self) -> bool {
        decode_species(*self.species) >= MAX_SPECIES
    }
}

/// Mean vigor of species `s` over its growth season: the month loop of the shader, with
/// the terms of `ComputeVigor` that do not change over the year computed once.
fn season_vigor(inputs: &Inputs, uv: [i32; 2], s: usize, sp: &SpeciesParams, rl: f32) -> f32 {
    let ab = &inputs.abiotics;
    let lif = inputs.lif[(uv[0] + ab.dims.nx2 * uv[1]) as usize];
    let site = site_vigor(ab, uv, s);
    let shadow = shadow(ab, uv, rl, lif);
    let (start, end, s_length) = if sp.long_growth_season == 1 {
        (0, 9, 9)
    } else {
        (1, 7, 6)
    };
    let mut vigor = 0.0;
    for m in start..end {
        vigor += monthly_vigor(ab, uv, s, m, shadow, &site);
    }
    vigor / s_length as f32
}

/// The age a sapling of nominal age `rl` gets as a mature tree.
fn mature_age(uv: [i32; 2], year: i32, rl: f32) -> f32 {
    let r1 = hash01_cell(uv, year, 6);
    let r2 = hash01_cell(uv, year, 7);
    let sigma = (rl * 0.3) as i32;
    normal_dist(r1, r2, rl, sigma as f32)
}

/// The body of the species loop of the shader for species `s`.
fn step_species(inputs: &Inputs, cell: &mut Cell, s: usize) {
    let st = inputs.abiotics.settings;
    let sp = &inputs.abiotics.s_params[s];
    let (uv, x) = (cell.uv, cell.uv[0] as usize);
    if sp.enabled == 0 {
        return;
    }
    let mut rl = cell.regen[s][x];
    if rl <= 0.0 && st.limit <= 100.0 {
        return;
    }
    let h = get_height(rl, sp);
    if st.limit > 100.0 {
        let p_death_age = 1.0 - sp.pa_max.powf(1.0 / sp.a_max);
        let rand = hash01_uvec3([uv[0] as u32, uv[1] as u32, st.year as u32]);
        if rand < p_death_age {
            cell.regen[s][x] = 0.0;
            return;
        }
    }
    if rl <= 0.0 || h >= st.limit {
        return;
    }
    let vigor = season_vigor(inputs, uv, s, sp, rl);
    if st.limit < 1.0 {
        if cell.is_free() {
            let a = mature_age(uv, st.year, rl);
            if hash01_cell(uv, st.year, 8) < vigor {
                cell.instantiate(s, a);
            }
        }
        return;
    }
    if hash01_cell(uv, st.year, 5) < sp.p_b {
        return;
    }
    if vigor > 0.0 {
        rl += vigor;
        if get_height(rl, sp) > st.limit {
            if cell.is_free() {
                cell.instantiate(s, mature_age(uv, st.year, rl));
            }
        } else {
            cell.regen[s][x] = rl;
        }
    } else {
        cell.regen[s][x] = 0.0;
    }
}

/// Updates `regenLayers`, and `species`, `age` and `carbonPool` where a sapling matures.
pub fn compute_regen_layers(b: &mut Buffers, settings: &Settings) {
    let (nx, ny) = (b.dims.nx2 as usize, b.dims.ny2 as usize);
    let nb_species = b.nb_species;
    let inputs = Inputs {
        abiotics: super::abiotics!(b, settings),
        lif: &b.lif,
    };
    let regen = super::layer_rows(&mut b.regen_layers, nb_species, nx, ny);
    let rows = (
        regen,
        b.species.par_chunks_mut(nx),
        b.age.par_chunks_mut(nx),
        b.carbon_pool.par_chunks_mut(nx),
    );
    let rows = rows.into_par_iter().enumerate();
    rows.for_each(|(y, (mut regen, species, age, carbon_pool))| {
        for x in 0..nx {
            let mut cell = Cell {
                uv: [coord(x), coord(y)],
                regen: &mut regen,
                species: &mut species[x],
                age: &mut age[x],
                carbon_pool: &mut carbon_pool[x],
            };
            for s in 0..nb_species {
                step_species(&inputs, &mut cell, s);
            }
        }
    });
}
