// Copyright (c) 2026 Arches Research Group (MIT, see THIRD_PARTY.md). Ported from GPUEcosys.
//! `shaders/include/lip.glsl`: reading the light interference patterns.

use crate::buffers::DIM_LIP;

/// The pattern texture `lips`.
#[derive(Debug, Clone, Copy)]
pub struct Lips<'a> {
    /// Texels, one layer per species.
    pub texels: &'a [f32],
    /// Height of a layer: `DIM_LIP` rows per bucket.
    pub height: i32,
}

impl Lips<'_> {
    /// `imageLoad(lips, ivec3(x, y, s)).r`, zero outside the texture.
    #[must_use]
    pub fn load(&self, x: i32, y: i32, s: u32) -> f32 {
        if x < 0 || y < 0 || x >= DIM_LIP || y >= self.height {
            return 0.0;
        }
        let layer = (DIM_LIP * self.height) as usize;
        let index = s as usize * layer + (x + DIM_LIP * y) as usize;
        self.texels.get(index).copied().unwrap_or(0.0)
    }
}

/// Height bucket of a pattern: one per 5 m (`patchIndex` of `getLIP`).
#[must_use]
pub fn patch_index(h: f32) -> i32 {
    (h.min(49.9) / 5.0) as i32
}

/// Shade a tree of species `s` and height `h` casts at `offset` cells from it (`getLIP`).
#[must_use]
pub fn get_lip(lips: &Lips, s: u32, h: f32, offset: [i32; 2]) -> f32 {
    if h < 4.0 {
        return 0.0;
    }
    let center = DIM_LIP / 2;
    let x = center + offset[0];
    let y = center + offset[1] + patch_index(h) * DIM_LIP;
    lips.load(x, y, s)
}

/// Factor the tree brought to the light field at `offset` cells from it, where `c` is the
/// tallest tree of its 10 m block (`GetLIFContribution`).
#[must_use]
pub fn get_lif_contribution(lips: &Lips, s: u32, h: f32, c: f32, offset: [i32; 2]) -> f32 {
    let scale = (h / c).min(1.0);
    1.0 - scale * get_lip(lips, s, h, offset)
}
