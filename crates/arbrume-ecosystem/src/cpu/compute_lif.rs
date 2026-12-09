// Copyright (c) 2026 Arches Research Group (MIT, see THIRD_PARTY.md). Ported from GPUEcosys.
//! `shaders/compute_lif.glsl`: the light interference field, the product over the trees
//! around a cell of the light each one lets through.
//!
//! The shader stages the stamps of a work group in shared memory, one column strip at a
//! time, and multiplies the factors column by column (`i`), then row by row (`j`). This
//! port keeps that order of multiplication and reads the stamps from a column-major copy,
//! the counterpart of the strips.

use rayon::prelude::*;

use crate::buffers::{Buffers, DIM_LIP};
use crate::include::common::coord;
use crate::include::encoding::decode_species;
use crate::include::lip::Lips;

/// The stamps by columns, like `tileScale` and `tileBits`.
struct Tiles {
    scale: Vec<f32>,
    /// `species | bucket << 8 | LIP radius << 16`.
    bits: Vec<u32>,
    ny: usize,
}

impl Tiles {
    /// The loading half of the shader, for the whole grid.
    fn new(b: &Buffers) -> Self {
        let (nx, ny) = (b.dims.nx2 as usize, b.dims.ny2 as usize);
        let nb_lips = b.max_lips;
        let mut scale = vec![0.0; nx * ny];
        let mut bits = vec![0; nx * ny];
        let columns = scale.par_chunks_mut(ny).zip(bits.par_chunks_mut(ny));
        columns.enumerate().for_each(|(x, (scales, bits))| {
            for y in 0..ny {
                let st = b.stamp[x + nx * y];
                let bucket = (st[1] as i32).min(nb_lips - 1).max(0);
                scales[y] = st[0];
                bits[y] = decode_species(b.species[x + nx * y])
                    | ((st[1] as u32) << 8)
                    | ((b.lip_radius[bucket as usize] as u32) << 16);
            }
        });
        Self { scale, bits, ny }
    }
}

/// The accumulating half of the shader for the cell `(x, y)`.
fn gather(tiles: &Tiles, lips: &Lips, nx: i32, r: i32, x: i32, y: i32) -> f32 {
    let ny = coord(tiles.ny);
    let n = DIM_LIP;
    let mut result = 1.0;
    for i in (-r).max(-x)..=r.min(nx - 1 - x) {
        let column = (x + i) as usize * tiles.ny;
        for j in (-r).max(-y)..=r.min(ny - 1 - y) {
            let idx = column + (y + j) as usize;
            let scale = tiles.scale[idx];
            if scale == 0.0 {
                continue;
            }
            let bits = tiles.bits[idx];
            let radius = (bits >> 16).cast_signed();
            if i.abs() > radius || j.abs() > radius {
                continue;
            }
            let sp = bits & 0x3F;
            let bucket = ((bits >> 8) & 0xF).cast_signed();
            let lip = lips.load(n / 2 - i, n / 2 - j + bucket * n, sp);
            result *= 1.0 - scale * lip;
        }
    }
    result
}

/// Writes `lif` from `stamp`, `species` and `lips`.
pub fn compute_lif(b: &mut Buffers) {
    let tiles = Tiles::new(b);
    let lips = super::lips!(b);
    let (nx, r) = (b.dims.nx2, b.max_lip_radius);
    let rows = b.lif.par_chunks_mut(nx as usize).enumerate();
    rows.for_each(|(y, row)| {
        for (x, out) in row.iter_mut().enumerate() {
            *out = gather(&tiles, &lips, nx, r, coord(x), coord(y));
        }
    });
}
