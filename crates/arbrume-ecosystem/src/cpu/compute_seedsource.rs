// Copyright (c) 2026 Arches Research Group (MIT, see THIRD_PARTY.md). Ported from GPUEcosys.
//! `shaders/compute_seedsource.glsl`: mature trees and their summed heights per species
//! in every 20 m cell.

use rayon::prelude::*;

use crate::buffers::Buffers;
use crate::include::common::coord;
use crate::include::encoding::decode_species;
use crate::include::species::get_height;

/// Writes `seedCount` and `seedHeight` from `species` and `age`.
pub fn compute_seedsource(b: &mut Buffers) {
    let d = b.dims;
    let (nx, ny) = (d.nx20 as usize, d.ny20 as usize);
    let (species, age, s_params) = (&b.species, &b.age, &b.s_params);
    let nb_species = b.nb_species;
    let counts = super::layer_rows(&mut b.seed_count, nb_species, nx, ny);
    let heights = super::layer_rows(&mut b.seed_height, nb_species, nx, ny);
    let rows = (counts, heights).into_par_iter().enumerate();
    rows.for_each(|(v, (mut counts, mut heights))| {
        for u in 0..nx {
            let mut count = vec![0; nb_species];
            let mut total_heights = vec![0.0_f32; nb_species];
            for (x, y) in (0..10).flat_map(|x| (0..10).map(move |y| (x, y))) {
                let pos = [10 * coord(u) + x, 10 * coord(v) + y];
                if pos[0] >= d.nx2 || pos[1] >= d.ny2 {
                    continue;
                }
                let cell = (pos[0] + d.nx2 * pos[1]) as usize;
                let s = decode_species(species[cell]) as usize;
                if s >= nb_species {
                    continue;
                }
                total_heights[s] += get_height(age[cell], &s_params[s]);
                count[s] += 1;
            }
            for s in 0..nb_species {
                counts[s][u] = count[s] as f32;
                heights[s][u] = total_heights[s];
            }
        }
    });
}
