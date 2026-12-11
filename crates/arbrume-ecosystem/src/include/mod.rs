// Copyright (c) 2026 Arches Research Group (MIT, see THIRD_PARTY.md). Ported from GPUEcosys.
//! The shared functions of the passes, one module per file of `shaders/include/`.
//!
//! Arithmetic is in `f32` and in the order of the shader source, so that a pass computes
//! the same values on the processor as on the graphics card up to the rounding of the
//! transcendental functions.

pub mod common;
pub mod encoding;
pub mod lip;
pub mod random;
pub mod species;
pub mod vigor;
