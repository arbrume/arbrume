//! Ecosystems: decades to centuries of forest succession over a landscape, on a grid.
//!
//! A port of `GPUEcosys`, the implementation of Louis-Itty et al., "Interactive Control of
//! Large-Scale Ecosystem Simulation" (ACM Transactions on Graphics, 2026), with two
//! backends that run the same passes on the same grids: [`cpu`] (rayon) and `gpu` (wgpu,
//! with the upstream GLSL compute shaders). `UPSTREAM.md` maps every upstream file and
//! function to this crate; `docs/ecosystem.md` is the guide.

pub mod buffers;
pub mod cpu;
pub mod data;
pub mod ecosystem_data;
pub mod ecosystem_simulation;
pub mod environment;
mod error;
pub mod example;
#[cfg(feature = "gpu")]
pub mod gpu;
pub mod include;
pub mod pipeline;
pub mod resource_map;
pub mod response;
pub mod saplings;
pub mod stand;
pub mod variants;
pub mod young;

pub use buffers::{Buffers, Dimensions};
pub use cpu::CpuBackend;
pub use data::SpeciesParams;
pub use ecosystem_data::{EcosystemData, Lip, PlantData};
pub use ecosystem_simulation::{Backend, EcosystemSimulation, Pass, PassTimes, Settings, TreeInfo};
pub use environment::Site;
pub use error::EcosystemError;
pub use pipeline::{Ground, GrowOptions, GrowReport};
pub use resource_map::{Climate, ResourceData, ScalarField2, TemperatureMap};
pub use stand::StandOptions;
