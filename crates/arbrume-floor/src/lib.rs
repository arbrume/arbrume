//! Things of the forest floor that do not grow by the growth cycle: rocks, stumps, fallen
//! trunks, the moss on them, and mushrooms.
//!
//! [`Floor`] makes each thing from a parameter struct and returns its levels of detail as
//! [`LodMesh`] values, like those of a plant: mesh levels, then an octahedral impostor.
//! Meters, Y up, the ground at `y = 0`; every thing reaches below the ground so that it
//! can stand on a slope. Occlusion and broad colours are in the vertex colours.
//!
//! ```
//! use arbrume_floor::{Floor, Levels, RockKind, RockParams};
//!
//! let floor = Floor::new();
//! let rock = RockParams { kind: RockKind::Block, size: 0.8, ..RockParams::default() };
//! let levels = floor.rock_with(&rock, &Levels::new(&[1200, 300]).meshes_only())?;
//! assert_eq!(levels.len(), 2);
//! # Ok::<(), arbrume_floor::FloorError>(())
//! ```
//!
//! Output depends on the parameters alone. The guide is `docs/floor.md`.

#![forbid(unsafe_code)]

mod fungi;
mod levels;
mod light;
mod log;
mod moss;
mod noise3;
mod paint;
mod rock;
mod shell;
mod simplify;
mod stump;
mod unwrap;
mod wood;

pub use fungi::{BracketKind, BracketParams, MushroomKind, MushroomParams};
pub use levels::Levels;
pub use log::{AxisPoint, LogParams};
pub use rock::{RockKind, RockParams, Stone};
pub use stump::StumpParams;
pub use wood::Cut;

use arbrume_core::species::Species;
use arbrume_gen::LodMesh;
use arbrume_texture::TextureError;
use paint::Skins;

/// Why a thing cannot be made.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum FloorError {
    /// A parameter is outside its range.
    #[error("`{field}` is {value}, not in [{low}, {high}]")]
    Range {
        /// Name of the field.
        field: &'static str,
        /// Its value.
        value: f32,
        /// Least value allowed.
        low: f32,
        /// Largest value allowed.
        high: f32,
    },
    /// An image file named by the species cannot be used.
    #[error(transparent)]
    Texture(#[from] TextureError),
}

/// Fails unless `value` is a number from `low` to `high`.
fn check(field: &'static str, value: f32, low: f32, high: f32) -> Result<(), FloorError> {
    if (low..=high).contains(&value) {
        return Ok(());
    }
    Err(FloorError::Range {
        field,
        value,
        low,
        high,
    })
}

/// Makes the things of the forest floor. It keeps the textures it has made, which things
/// of one kind share.
#[derive(Debug, Default)]
pub struct Floor {
    skins: Skins,
}

impl Floor {
    /// A maker without any texture yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// A rock with its default levels.
    ///
    /// # Errors
    ///
    /// Returns the first parameter out of its range.
    pub fn rock(&self, params: &RockParams) -> Result<Vec<LodMesh>, FloorError> {
        self.rock_with(params, &params.levels())
    }

    /// A rock with the given levels.
    ///
    /// # Errors
    ///
    /// Returns the first parameter out of its range.
    pub fn rock_with(
        &self,
        params: &RockParams,
        levels: &Levels,
    ) -> Result<Vec<LodMesh>, FloorError> {
        params.validate()?;
        Ok(rock::model(params, &self.skins).chain(levels))
    }

    /// The stump of a tree of `species` with its default levels.
    ///
    /// # Errors
    ///
    /// Returns the first parameter out of its range, or the error of a bark image.
    pub fn stump(
        &self,
        species: &Species,
        params: &StumpParams,
    ) -> Result<Vec<LodMesh>, FloorError> {
        self.stump_with(species, params, &params.levels())
    }

    /// The stump of a tree of `species` with the given levels.
    ///
    /// # Errors
    ///
    /// Same as [`Floor::stump`].
    pub fn stump_with(
        &self,
        species: &Species,
        params: &StumpParams,
        levels: &Levels,
    ) -> Result<Vec<LodMesh>, FloorError> {
        params.validate()?;
        Ok(stump::model(params, species, &self.skins)?.chain(levels))
    }

    /// A fallen trunk of a tree of `species` with its default levels.
    ///
    /// # Errors
    ///
    /// Returns the first parameter out of its range, or the error of a bark image.
    pub fn log(&self, species: &Species, params: &LogParams) -> Result<Vec<LodMesh>, FloorError> {
        self.log_with(species, params, &params.levels())
    }

    /// A fallen trunk of a tree of `species` with the given levels.
    ///
    /// # Errors
    ///
    /// Same as [`Floor::log`].
    pub fn log_with(
        &self,
        species: &Species,
        params: &LogParams,
        levels: &Levels,
    ) -> Result<Vec<LodMesh>, FloorError> {
        params.validate()?;
        Ok(log::model(params, species, &self.skins)?.chain(levels))
    }

    /// A group of mushrooms on the ground with its default levels.
    ///
    /// # Errors
    ///
    /// Returns the first parameter out of its range.
    pub fn mushrooms(&self, params: &MushroomParams) -> Result<Vec<LodMesh>, FloorError> {
        self.mushrooms_with(params, &params.levels())
    }

    /// A group of mushrooms with the given levels.
    ///
    /// # Errors
    ///
    /// Returns the first parameter out of its range.
    pub fn mushrooms_with(
        &self,
        params: &MushroomParams,
        levels: &Levels,
    ) -> Result<Vec<LodMesh>, FloorError> {
        params.validate()?;
        Ok(fungi::model(params, &self.skins).chain(levels))
    }

    /// Brackets for the trunk of a standing tree, with their default levels.
    ///
    /// # Errors
    ///
    /// Returns the first parameter out of its range.
    pub fn brackets(&self, params: &BracketParams) -> Result<Vec<LodMesh>, FloorError> {
        self.brackets_with(params, &params.levels())
    }

    /// Brackets with the given levels.
    ///
    /// # Errors
    ///
    /// Returns the first parameter out of its range.
    pub fn brackets_with(
        &self,
        params: &BracketParams,
        levels: &Levels,
    ) -> Result<Vec<LodMesh>, FloorError> {
        params.validate()?;
        Ok(fungi::brackets(params, &self.skins).chain(levels))
    }
}
