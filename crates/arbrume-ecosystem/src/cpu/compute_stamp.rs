// Copyright (c) 2026 Arches Research Group (MIT, see THIRD_PARTY.md). Ported from GPUEcosys.
//! `shaders/compute_stamp.glsl`: per cell, the shade scale and the height bucket of its
//! tree, which the light pass gathers.

use rayon::prelude::*;

use crate::buffers::Buffers;
use crate::data::MAX_SPECIES;
use crate::include::common::{coord, flatten};
use crate::include::encoding::decode_species;
use crate::include::lip::patch_index;
use crate::include::species::get_height;

/// Writes `stamp` from `species`, `age` and `canopy`.
pub fn compute_stamp(b: &mut Buffers) {
    let (dims, species, age, s_params, canopy) =
        (b.dims, &b.species, &b.age, &b.s_params, &b.canopy);
    let rows = b.stamp.par_chunks_mut(dims.nx2 as usize).enumerate();
    rows.for_each(|(y, row)| {
        for (x, out) in row.iter_mut().enumerate() {
            let (x, y) = (coord(x), coord(y));
            let cell = flatten(x, y, dims.nx2);
            let (mut scale, mut bucket) = (0.0, 0.0);
            let s = decode_species(species[cell]);
            if s < MAX_SPECIES && s_params[s as usize].enabled != 0 {
                let height = get_height(age[cell], &s_params[s as usize]);
                if height >= 4.0 {
                    let tallest = canopy[flatten(x / 5, y / 5, dims.nx10)][0];
                    scale = (height / tallest).min(1.0);
                    bucket = patch_index(height) as f32;
                }
            }
            *out = [scale, bucket];
        }
    });
}
