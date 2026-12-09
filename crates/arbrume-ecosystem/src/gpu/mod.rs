//! The graphics backend: the upstream GLSL compute shaders, run with wgpu.
//!
//! [`shader`] adapts the upstream sources and parses them with the GLSL front end of
//! naga; [`gpu_shader`], [`gpu_texture`] and [`gpu_timer`] are the counterparts of the
//! upstream OpenGL wrappers of the same names; [`ecosystem_simulation_gpu`] is the
//! backend, one method per upstream pass. The state stays on the device from year to
//! year: nothing is read back unless the grids or the timings are asked for.

pub mod ecosystem_simulation_gpu;
pub mod gpu_shader;
pub mod gpu_texture;
pub mod gpu_timer;
pub mod shader;

pub use ecosystem_simulation_gpu::{GpuBackend, GpuOptions};
