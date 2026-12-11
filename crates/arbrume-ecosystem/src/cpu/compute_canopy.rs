// Copyright (c) 2026 Arches Research Group (MIT, see THIRD_PARTY.md). Ported from GPUEcosys.
//! `shaders/compute_canopy.glsl`: tallest and mean mature tree of every 10 m block.

use rayon::prelude::*;

use crate::buffers::Buffers;
use crate::data::MAX_SPECIES;
use crate::include::common::{coord, flatten};
use crate::include::encoding::decode_species;
use crate::include::species::get_height;

/// Writes `canopy` from `species` and `age`.
pub fn compute_canopy(b: &mut Buffers) {
    let (d, species, age, s_params) = (b.dims, &b.species, &b.age, &b.s_params);
    let rows = b.canopy.par_chunks_mut(d.nx10 as usize).enumerate();
    rows.for_each(|(v, row)| {
        for (u, out) in row.iter_mut().enumerate() {
            let (mut h_max, mut avg, mut nb) = (0.0_f32, 0.0_f32, 0);
            for (i, j) in (0..5).flat_map(|i| (0..5).map(move |j| (i, j))) {
                let pos = [5 * coord(u) + i, 5 * coord(v) + j];
                if pos[0] >= d.nx2 || pos[1] >= d.ny2 {
                    continue;
                }
                let cell = flatten(pos[0], pos[1], d.nx2);
                let sp = decode_species(species[cell]);
                if sp < MAX_SPECIES {
                    let h = get_height(age[cell], &s_params[sp as usize]);
                    h_max = h.max(h_max);
                    avg += h;
                    nb += 1;
                }
            }
            if nb > 0 {
                avg /= nb as f32;
            }
            *out = [h_max, avg];
        }
    });
}
