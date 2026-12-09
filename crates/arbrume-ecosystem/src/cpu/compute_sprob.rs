// Copyright (c) 2026 Arches Research Group (MIT, see THIRD_PARTY.md). Ported from GPUEcosys.
//! `shaders/compute_sprob.glsl`: seed probability per species and 20 m cell, the mature
//! trees around it weighted by the dispersal kernel of the species.

use rayon::prelude::*;

use crate::buffers::{Buffers, DIM_SEED};
use crate::data::SpeciesParams;
use crate::include::common::coord;

/// Smallest seed probability (`pSeedMin`).
const P_SEED_MIN: f32 = 0.0015;
/// Bounds of the summed kernel (`minV`, `maxV`).
const BOUNDS: [f32; 2] = [0.5, 2.0];

/// Density of seeds of a species at `dist` meters from a tree (`getSeedProb`).
#[must_use]
pub fn get_seed_prob(sp: &SpeciesParams, dist: f32) -> f32 {
    let (k1, k2, k3) = (sp.k1, sp.k2, sp.k3);
    (1.0 - k3) * (-dist / k1).exp() / k1 + k3 * (-dist / k2).exp() / k2
}

/// [`get_seed_prob`] of every species at every offset of the kernel, `i` then `j`.
fn kernels(s_params: &[SpeciesParams]) -> Vec<Vec<f32>> {
    let center = DIM_SEED / 2;
    let offsets = (-center..=center).flat_map(|i| (-center..=center).map(move |j| (i, j)));
    let dists: Vec<f32> = offsets
        .map(|(i, j)| ((400 * (i * i + j * j)) as f32).sqrt())
        .collect();
    let kernel = |sp: &SpeciesParams| dists.iter().map(|d| get_seed_prob(sp, *d)).collect();
    s_params.iter().map(kernel).collect()
}

/// Writes `sProbs` from `seedCount`.
pub fn compute_sprob(b: &mut Buffers) {
    let d = b.dims;
    let (nx, ny) = (d.nx20 as usize, d.ny20 as usize);
    let center = DIM_SEED / 2;
    let kernels = kernels(&b.s_params);
    let seed_count = &b.seed_count;
    let rows = super::layer_rows(&mut b.s_probs, b.nb_species, nx, ny);
    rows.into_par_iter().enumerate().for_each(|(v, mut probs)| {
        for u in 0..nx {
            let here = [coord(u), coord(v)];
            let mut results = vec![0.0_f32; kernels.len()];
            let offsets = (-center..=center).flat_map(|i| (-center..=center).map(move |j| (i, j)));
            for (k, (i, j)) in offsets.enumerate() {
                let p = [here[0] + i, here[1] + j];
                if p[0].min(p[1]) < 0 || p[0] >= d.nx20 || p[1] >= d.ny20 {
                    continue;
                }
                let cell = (p[0] + d.nx20 * p[1]) as usize;
                for (s, result) in results.iter_mut().enumerate() {
                    *result += seed_count[s * nx * ny + cell] * kernels[s][k];
                }
            }
            for (layer, result) in probs.iter_mut().zip(&results) {
                layer[u] = result.clamp(BOUNDS[0], BOUNDS[1]).max(P_SEED_MIN);
            }
        }
    });
}
