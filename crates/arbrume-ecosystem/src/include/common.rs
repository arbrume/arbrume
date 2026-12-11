// Copyright (c) 2026 Arches Research Group (MIT, see THIRD_PARTY.md). Ported from GPUEcosys.
//! `shaders/include/common.glsl`.

/// Index of the cell `(x, y)` in a row-major grid `nx` wide (`flatten`).
#[must_use]
pub fn flatten(x: i32, y: i32, nx: i32) -> usize {
    (x + nx * y) as usize
}

/// A grid index as a signed coordinate, like `ivec2(gl_GlobalInvocationID.xy)`.
#[must_use]
pub fn coord(index: usize) -> i32 {
    i32::try_from(index).unwrap_or(i32::MAX)
}

/// The value the shaders write for pi.
pub const PI: f32 = 314.0 / 100.0;
