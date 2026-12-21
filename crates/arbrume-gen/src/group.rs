//! Stands: several plants grown together in one environment, then meshed one by one.

use std::sync::Arc;

use arbrume_core::species::Species;
use arbrume_grow::{EngineOptions, Standing, Surroundings, grow_together_to};
use glam::Vec3;

use crate::batch::{Budget, Generator};
use crate::params::{GenError, GenParams};
use crate::plant::Plant;

/// One plant of a stand for [`Generator::generate_group`]: its species, its parameters
/// and where it stands, in meters (X, Y up, Z).
pub type GroupEntry<'a> = (&'a Species, GenParams, [f32; 3]);

impl Generator {
    /// Grows the plants of `entries` together, so that they shade one another
    /// (`arbrume_grow::grow_together`), and meshes each. Returns one plant per entry, in
    /// the order of `entries`, each in its own frame with its base at the origin: place
    /// the plant of entry `i` at `entries[i].2`.
    ///
    /// The surroundings of a stand are in the frame of the stand, not of a plant: every
    /// entry gives the same `surroundings` (or none). The result does not depend on the
    /// order of the entries, nor on the number of threads; a stand of one plant at the
    /// origin gives the plant of [`Generator::generate`].
    ///
    /// A climbing species grows after the other plants, on their wood (see
    /// `arbrume_grow::grow_together`).
    ///
    /// A species with a `[roots]` layer grows its roots after the stand, in the soil of
    /// its parameters, without the obstacles of the stand.
    ///
    /// # Errors
    ///
    /// The errors of [`Generator::generate`] for any entry, and
    /// [`GenError::InvalidParam`] when the entries give different surroundings or a
    /// position that is not finite.
    pub fn generate_group(&mut self, entries: &[GroupEntry]) -> Result<Vec<Plant>, GenError> {
        self.generate_group_to(entries, &vec![None; entries.len()])
    }

    /// [`Generator::generate_group`] with a target height per entry, in meters above the
    /// base of the plant (`None` for none): a self-organizing plant shaded below its
    /// target grows on for up to as many extra cycles as its age
    /// (`arbrume_grow::grow_together_to`). The `age` in the parameters of each returned
    /// plant is the number of cycles it grew.
    ///
    /// # Errors
    ///
    /// Those of [`Generator::generate_group`], and [`GenError::InvalidParam`] when
    /// `targets` and `entries` differ in length or a target is not positive and finite.
    pub fn generate_group_to(
        &mut self,
        entries: &[GroupEntry],
        targets: &[Option<f32>],
    ) -> Result<Vec<Plant>, GenError> {
        check_targets(entries, targets)?;
        let surroundings = group_surroundings(entries)?;
        let open = Surroundings::none();
        let standing = entries
            .iter()
            .map(|(species, params, position)| standing(species, params, *position))
            .collect::<Result<Vec<_>, _>>()?;
        let shared = surroundings.as_deref().unwrap_or(&open);
        let options = EngineOptions::default();
        let graphs = grow_together_to(&standing, shared, options, targets);
        let mut plants = Vec::with_capacity(entries.len());
        for ((species, params, _), (graph, age)) in entries.iter().zip(graphs) {
            let mut plant = Plant::default();
            let params = GenParams {
                age,
                ..params.clone()
            };
            let graph = crate::rooted::add(species, &params, &open, graph);
            self.mesh_grown(species, &params, &Budget::NONE, graph, &mut plant)?;
            plants.push(plant);
        }
        Ok(plants)
    }
}

/// Checks that `targets` has one positive, finite height or `None` per entry.
fn check_targets(entries: &[GroupEntry], targets: &[Option<f32>]) -> Result<(), GenError> {
    if targets.len() != entries.len() {
        return Err(GenError::InvalidParam {
            field: "target_height",
            reason: format!("{} targets for {} plants", targets.len(), entries.len()),
        });
    }
    match targets
        .iter()
        .flatten()
        .find(|h| !(h.is_finite() && **h > 0.0))
    {
        Some(bad) => Err(GenError::InvalidParam {
            field: "target_height",
            reason: format!("{bad} is not positive and finite"),
        }),
        None => Ok(()),
    }
}

/// The checked plant of a stand.
fn standing<'a>(
    species: &'a Species,
    params: &GenParams,
    position: [f32; 3],
) -> Result<Standing<'a>, GenError> {
    species.validate()?;
    params.validate()?;
    let position = Vec3::from_array(position);
    if !position.is_finite() {
        return Err(GenError::InvalidParam {
            field: "position",
            reason: format!("{position} is not finite"),
        });
    }
    Ok(Standing {
        species,
        params: params.grow_params(),
        position,
    })
}

/// The surroundings shared by every entry.
fn group_surroundings(entries: &[GroupEntry]) -> Result<Option<Arc<Surroundings>>, GenError> {
    let Some((_, first, _)) = entries.first() else {
        return Ok(None);
    };
    let shared = &first.surroundings;
    if entries
        .iter()
        .any(|(_, params, _)| &params.surroundings != shared)
    {
        return Err(GenError::InvalidParam {
            field: "surroundings",
            reason: "the plants of a stand share one surroundings".to_owned(),
        });
    }
    Ok(shared.clone())
}
