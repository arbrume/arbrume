//! Snow on a generated plant.

use arbrume_core::graph::PlantGraph;
use arbrume_core::species::Species;
use arbrume_grow::{Snow, under_snow};

use crate::batch::Generator;
use crate::params::{GenError, GenParams};
use crate::plant::{Plant, Stats};

/// `graph` under the snow of `params`, as it stood at `cycle` if given; unchanged without
/// snow.
pub(crate) fn load(
    species: &Species,
    params: &GenParams,
    cycle: Option<u16>,
    graph: PlantGraph,
) -> PlantGraph {
    params
        .snow
        .as_ref()
        .and_then(|snow| under_snow(&graph, species, snow, cycle))
        .unwrap_or(graph)
}

impl Generator {
    /// `plant`, generated from `species` without snow, with `snow` on it: the same as
    /// generating it with this snow, but it is not grown again. `plant` is not changed,
    /// so any other amount of snow can be put on it later.
    ///
    /// # Errors
    ///
    /// Returns [`GenError::InvalidParam`] for invalid snow or when `plant` already
    /// carries some, and the errors of [`Generator::remesh`].
    pub fn under_snow(
        &mut self,
        plant: &Plant,
        species: &Species,
        snow: Snow,
    ) -> Result<Plant, GenError> {
        if plant.params.snow.is_some() {
            return Err(GenError::InvalidParam {
                field: "snow",
                reason: "the plant already carries snow".to_owned(),
            });
        }
        let params = plant.params.clone().with_snow(snow);
        params.validate()?;
        let options = params.mesh;
        let graph = load(species, &params, plant.shown_cycle(), plant.graph.clone());
        let mut loaded = Plant {
            params,
            graph,
            guests: plant.guests.clone(),
            guides: plant.guides.clone(),
            frame_cycle: plant.frame_cycle,
            ..Plant::default()
        };
        self.mesh_graph(&loaded.graph.clone(), species, &options, &mut loaded)?;
        loaded.stats = Stats::of(&loaded.graph, &loaded.mesh);
        Ok(loaded)
    }
}
