// Copyright (c) 2026 Arches Research Group (MIT, see THIRD_PARTY.md). Ported from GPUEcosys.
//! `shaders/compute_stamp.glsl`: per cell, the shade scale and the height bucket of its
//! tree, which the light pass gathers.

use rayon::prelude::*;

use crate::buffers::Buffers;
use crate::data::MAX_SPECIES;
use crate::include::common::flatten;
use crate::include::encoding::decode_species;
use crate::include::lip::patch_index;
use crate::include::species::get_height;

/// Writes `stamp` from `species`, `age` and `canopy`.
pub fn compute_stamp(b: &mut Buffers) {
    let (d, species, age, s_params, canopy) = (b.dims, &b.species, &b.age, &b.s_params, &b.canopy);
    let rows = b.stamp.par_chunks_mut(d.nx2 as usize).enumerate();
    rows.for_each(|(y, row)| {
        for (x, out) in row.iter_mut().enumerate() {
            let cell = flatten(x as i32, y as i32, d.nx2);
            let (mut scale, mut bucket) = (0.0, 0.0);
            let s = decode_species(species[cell]);
            if s < MAX_SPECIES && s_params[s as usize].enabled != 0 {
                let h = get_height(age[cell], &s_params[s as usize]);
                if h >= 4.0 {
                    let c = canopy[flatten(x as i32 / 5, y as i32 / 5, d.nx10)][0];
                    scale = (h / c).min(1.0);
                    bucket = patch_index(h) as f32;
                }
            }
            *out = [scale, bucket];
        }
    });
}
