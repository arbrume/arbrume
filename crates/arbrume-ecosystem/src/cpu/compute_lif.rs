// Copyright (c) 2026 Arches Research Group (MIT, see THIRD_PARTY.md). Ported from GPUEcosys.
//! `shaders/compute_lif.glsl`: the light interference field, the product over the trees
//! around a cell of the light each one lets through.
//!
//! The shader gathers: every cell visits the 41 x 41 cells around it, staged in shared
//! memory one column strip at a time, and most of them hold no tree or one whose pattern
//! does not reach. This port computes the same product the other way round. The loading
//! half of the shader becomes [`Shades`], the trees of each row that cast shade, and
//! [`Patterns`], the light patterns laid out by rows; the accumulating half walks, for an
//! output row, the trees of the rows within reach and multiplies one row of the pattern
//! of each into the cells it covers, a short contiguous loop.
//!
//! The factors of a cell are multiplied by rows (`j`), then by columns, where the shader
//! goes by columns (`i`), then by rows: the two products differ by the rounding of a few
//! multiplications. The order does not depend on the thread count.

use rayon::prelude::*;

use crate::buffers::{Buffers, DIM_LIP};
use crate::include::common::coord;
use crate::include::encoding::decode_species;
use crate::include::lip::Lips;

/// A tree that casts shade (a texel of `tileScale` and `tileBits` that is not zero).
#[derive(Debug, Clone, Copy)]
struct Shade {
    /// Column of the tree.
    x: i32,
    /// `scale` of its stamp.
    scale: f32,
    /// Index of its pattern in [`Patterns`].
    pattern: u32,
    /// Largest offset its pattern reaches, in cells.
    radius: i32,
}

/// The shading trees of every row, by increasing column.
struct Shades {
    rows: Vec<Vec<Shade>>,
}

impl Shades {
    /// The loading half of the shader, for the whole grid.
    fn new(b: &Buffers) -> Self {
        let nx = b.dims.nx2 as usize;
        let nb_lips = b.max_lips;
        let stamps = b.stamp.par_chunks(nx).zip(b.species.par_chunks(nx));
        let row = |(stamps, species): (&[[f32; 2]], &[u8])| {
            let mut shades = Vec::new();
            for (x, (st, byte)) in (0..).zip(stamps.iter().zip(species)) {
                let bucket = st[1] as i32;
                if st[0] == 0.0 || bucket >= nb_lips {
                    continue;
                }
                shades.push(Shade {
                    x,
                    scale: st[0],
                    pattern: decode_species(*byte) * nb_lips as u32 + bucket as u32,
                    radius: b.lip_radius[bucket as usize],
                });
            }
            shades
        };
        let rows = stamps.map(row).collect();
        Self { rows }
    }
}

/// The light patterns by species and bucket, each `width` rows of `width` values around
/// its tree: row `j + reach` is the shade cast on the row `j` rows before the tree.
struct Patterns {
    values: Vec<f32>,
    reach: i32,
    width: usize,
}

impl Patterns {
    /// Copies the patterns out of the `lips` texture, within `reach` cells of the tree.
    fn new(lips: &Lips, nb_species: usize, nb_lips: i32, reach: i32) -> Self {
        let n = DIM_LIP;
        let width = (2 * reach + 1) as usize;
        let mut values = Vec::with_capacity(nb_species * nb_lips as usize * width * width);
        for (sp, bucket) in (0..nb_species as u32).flat_map(|s| (0..nb_lips).map(move |b| (s, b))) {
            for (j, dx) in (-reach..=reach).flat_map(|j| (-reach..=reach).map(move |dx| (j, dx))) {
                values.push(lips.load(n / 2 + dx, n / 2 - j + bucket * n, sp));
            }
        }
        Self {
            values,
            reach,
            width,
        }
    }

    /// The row of `pattern` cast on the row `j` rows before its tree.
    fn row(&self, pattern: u32, j: i32) -> &[f32] {
        let row = pattern as usize * self.width + (j + self.reach) as usize;
        &self.values[row * self.width..(row + 1) * self.width]
    }
}

/// The accumulating half of the shader for the row `y`.
fn gather(shades: &Shades, patterns: &Patterns, y: usize, out: &mut [f32]) {
    out.fill(1.0);
    let nx = coord(out.len());
    let reach = patterns.reach;
    for j in -reach..=reach {
        let Some(source) = y.checked_add_signed(j as isize) else {
            continue;
        };
        let Some(row) = shades.rows.get(source) else {
            continue;
        };
        for shade in row.iter().filter(|shade| j.abs() <= shade.radius) {
            let first = (shade.x - shade.radius).max(0);
            let last = (shade.x + shade.radius).min(nx - 1);
            let offset = (first - shade.x + reach) as usize;
            let cells = &mut out[first as usize..=last as usize];
            let lip = &patterns.row(shade.pattern, j)[offset..offset + cells.len()];
            for (cell, shadow) in cells.iter_mut().zip(lip) {
                *cell *= 1.0 - shade.scale * shadow;
            }
        }
    }
}

/// Writes `lif` from `stamp`, `species` and `lips`.
pub fn compute_lif(b: &mut Buffers) {
    let shades = Shades::new(b);
    let lips = super::lips!(b);
    let patterns = Patterns::new(&lips, b.nb_species, b.max_lips, b.max_lip_radius);
    let rows = b.lif.par_chunks_mut(b.dims.nx2 as usize).enumerate();
    rows.for_each(|(y, row)| gather(&shades, &patterns, y, row));
}
