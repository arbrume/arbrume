//! Guest layer: other plants that live on the branches of the plant.
//!
//! The table array `[[guests]]` is optional. Each entry places individuals of another
//! species on branches of the grown plant: a mistletoe, or a witches' broom, the dense
//! tuft of upright shoots that a rust fungus makes a conifer grow. The guest is a preset
//! named by `species`; it is grown on its own, without its own guests, and does not
//! change the growth of its host except for the swelling of the branch that bears it.

use super::{SpeciesError, check_range};
use serde::{Deserialize, Serialize};

/// Largest number of guests of one entry on one plant.
pub const MAX_GUESTS: u8 = 32;

/// One kind of guest. See the [module documentation](self).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Guest {
    /// Name of the preset of the guest.
    pub species: String,
    /// Probability in `[0, 1]` that a plant bears guests of this kind.
    pub probability: f32,
    /// Smallest and largest number of guests on a plant that bears some.
    pub count: [u8; 2],
    /// Lowest and highest place of a guest, as fractions of the height of the host.
    pub height: [f32; 2],
    /// Nearest and farthest place of a guest along its branch, 0 at the base of the branch
    /// and 1 at its tip.
    pub along: [f32; 2],
    /// Smallest radius in meters of a branch that can bear a guest.
    pub branch_radius: f32,
    /// Smallest and largest age of a guest, in growth cycles. A guest is never older than
    /// its host.
    pub age: [u16; 2],
    /// Smallest and largest scale of a guest.
    pub scale: [f32; 2],
    /// Weight in `[0, 1]` of the vertical in the direction in which a guest stands: 1 for
    /// upright, 0 for away from the axis of the host.
    pub upright: f32,
    /// Widening of the branch where a guest sits, as a fraction of its radius.
    pub swelling: f32,
}

impl Default for Guest {
    fn default() -> Self {
        Self {
            species: String::new(),
            probability: 1.0,
            count: [1, 1],
            height: [0.3, 0.9],
            along: [0.2, 0.9],
            branch_radius: 0.008,
            age: [6, 10],
            scale: [0.8, 1.2],
            upright: 0.7,
            swelling: 0.5,
        }
    }
}

impl Guest {
    pub(super) fn validate(&self) -> Result<(), SpeciesError> {
        if self.species.is_empty() {
            return Err(SpeciesError::Invalid {
                field: "guests.species",
                reason: "names no preset".to_owned(),
            });
        }
        check_range("guests.probability", self.probability, 0.0, 1.0)?;
        let [fewest, most] = self.count.map(f32::from);
        check_range("guests.count", most, 0.0, f32::from(MAX_GUESTS))?;
        check_range("guests.count", fewest, 0.0, most)?;
        check_range("guests.height", self.height[1], 0.0, 1.0)?;
        check_range("guests.height", self.height[0], 0.0, self.height[1])?;
        check_range("guests.along", self.along[1], 0.0, 1.0)?;
        check_range("guests.along", self.along[0], 0.0, self.along[1])?;
        check_range("guests.branch_radius", self.branch_radius, 0.0, f32::MAX)?;
        let [youngest, oldest] = self.age.map(f32::from);
        check_range("guests.age", youngest, 1.0, oldest)?;
        check_range("guests.scale", self.scale[1], f32::MIN_POSITIVE, f32::MAX)?;
        check_range(
            "guests.scale",
            self.scale[0],
            f32::MIN_POSITIVE,
            self.scale[1],
        )?;
        check_range("guests.upright", self.upright, 0.0, 1.0)?;
        check_range("guests.swelling", self.swelling, 0.0, 10.0)
    }
}
