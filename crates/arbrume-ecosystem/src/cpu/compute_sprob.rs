// Copyright (c) 2026 Arches Research Group (MIT, see THIRD_PARTY.md). Ported from GPUEcosys.
//! `shaders/compute_sprob.glsl`: seed probability per species and 20 m cell, the mature
//! trees around it weighted by the dispersal kernel of the species.

use arbrume_core::math::DetMath;
use rayon::prelude::*;

use crate::buffers::{Buffers, DIM_SEED};
use crate::data::SpeciesParams;

/// Smallest seed probability (`pSeedMin`).
const P_SEED_MIN: f32 = 0.0015;
/// Bounds of the summed kernel (`minV`, `maxV`).
const BOUNDS: [f32; 2] = [0.5, 2.0];

/// Density of seeds of a species at `dist` meters from a tree (`getSeedProb`).
#[must_use]
pub fn get_seed_prob(sp: &SpeciesParams, dist: f32) -> f32 {
    let (k1, k2, k3) = (sp.k1, sp.k2, sp.k3);
    (1.0 - k3) * (-dist / k1).det_exp() / k1 + k3 * (-dist / k2).det_exp() / k2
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

/// The trees of one species around the 20 m cell `(u, v)`, weighted by `kernel`: the
/// kernel loop of the shader for one species, row of the kernel by row.
fn dispersal(count: &[f32], kernel: &[f32], nx: usize, u: usize, v: usize) -> f32 {
    let (width, center) = (DIM_SEED as usize, DIM_SEED as usize / 2);
    let first = u.saturating_sub(center);
    let last = (u + center).min(nx - 1);
    let mut result = 0.0;
    for (j, weights) in kernel.chunks_exact(width).enumerate() {
        let Some(row) = (v + j)
            .checked_sub(center)
            .filter(|row| (row + 1) * nx <= count.len())
        else {
            continue;
        };
        let counts = &count[row * nx + first..=row * nx + last];
        let weights = &weights[first + center - u..];
        for (n, weight) in counts.iter().zip(weights) {
            result += n * weight;
        }
    }
    result
}

/// Writes `sProbs` from `seedCount`.
///
/// The shader sums the kernel by columns, then rows; here the sum runs along the rows of
/// the count grid, which the kernel, symmetric in its two offsets, weights the same way.
pub fn compute_sprob(b: &mut Buffers) {
    let (nx, ny) = (b.dims.nx20 as usize, b.dims.ny20 as usize);
    let kernels = kernels(&b.s_params);
    let layers = b
        .s_probs
        .par_chunks_mut(nx * ny)
        .zip(b.seed_count.par_chunks(nx * ny));
    layers.zip(&kernels).for_each(|((probs, count), kernel)| {
        probs.par_chunks_mut(nx).enumerate().for_each(|(v, row)| {
            for (u, prob) in row.iter_mut().enumerate() {
                let result = dispersal(count, kernel, nx, u, v);
                *prob = result.clamp(BOUNDS[0], BOUNDS[1]).max(P_SEED_MIN);
            }
        });
    });
}
