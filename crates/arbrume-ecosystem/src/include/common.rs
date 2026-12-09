// Copyright (c) 2026 Arches Research Group (MIT, see THIRD_PARTY.md). Ported from GPUEcosys.
//! `shaders/include/common.glsl`.

/// Index of the cell `(x, y)` in a row-major grid `nx` wide (`flatten`).
#[must_use]
pub fn flatten(x: i32, y: i32, nx: i32) -> usize {
    (x + nx * y) as usize
}
