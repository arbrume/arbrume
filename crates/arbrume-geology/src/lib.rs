//! Layered rock, and the coast that the sea cuts in it.
//!
//! [`Rock`] is a stack of beds described by a [`Region`]: tilted, folded, shifted by faults,
//! cut by joints and pierced by sinkholes full of sand. [`Coast`] lets the sea work on it in
//! plan. [`Cliffs`] is the solid that is left, with the faces that the weather gives to each
//! bed, and makes meshes of it.
//!
//! Meters, Y up, the sea at `y = 0`; north is `-z`.
//!
//! ```
//! use arbrume_geology::{Cliffs, Coast, Region, Rock};
//! use glam::{Vec2, Vec3};
//!
//! let rock = Rock::new(&Region::named("algarve_like")?, 1)?;
//! let coast = Coast::cut(&rock, Vec2::ZERO, Vec2::new(60.0, 160.0), 1.0, |at| at.y > 130.0)?;
//! let cliffs = Cliffs::new(rock, coast)?;
//! let tiles = cliffs.mesh(Vec3::new(0.0, -8.0, 0.0), Vec3::new(60.0, 32.0, 160.0), 1.0);
//! assert!(!tiles.is_empty());
//! # Ok::<(), arbrume_geology::RegionError>(())
//! ```
//!
//! Output depends on the region, the seed, the box, the first shore and the size of the cells.
//! The guide is `docs/geology.md`.

#![forbid(unsafe_code)]

mod cliff;
mod coast;
mod filed;
mod map;
mod region;
mod rock;
mod surface;

pub use cliff::{Block, Cliffs, Skin};
pub use coast::Coast;
pub use map::{Map, signed_distance};
pub use region::{
    Beach, BedKind, Coast as CoastKind, Cover, Fallen, Ground, JointSet, Region, RegionError,
    Sinkholes, Structure,
};
pub use rock::{Bed, Rock, Sinkhole};
pub use surface::Surface;
