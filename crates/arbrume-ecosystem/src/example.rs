//! A small scene to try the simulation with: three species of our own and procedural
//! hills. The tests, the benchmark and `arbrume ecosystem --hills` use it.

use arbrume_forest::{Hills, Terrain};

use crate::buffers::Buffers;
use crate::ecosystem_data::EcosystemData;
use crate::environment::Site;
use crate::error::EcosystemError;
use crate::resource_map::ResourceData;

/// The preset of the example species (`data/example_species.json`): a light-demanding
/// pioneer, a shade-tolerant conifer and a shrub.
pub const SPECIES_JSON: &str = include_str!("../data/example_species.json");

/// Altitude of the lowest ground of the hills, in meters.
const BASE_ALTITUDE: f32 = 1300.0;

/// The example species, with generated light patterns.
///
/// # Panics
/// Never: the embedded preset is valid.
#[must_use]
pub fn ecosystem() -> EcosystemData {
    let mut ecosystem = EcosystemData::from_json(SPECIES_JSON).expect("the embedded preset");
    ecosystem.generate_lips();
    ecosystem
}

/// Hills of `size` meters, a few hundred meters apart and about a hundred high.
///
/// # Errors
/// [`EcosystemError::Environment`] when a size is not positive.
pub fn terrain(size: [f32; 2]) -> Result<Terrain, EcosystemError> {
    let hills = Hills {
        amplitude: 120.0,
        wavelength: 180.0,
        octaves: 3,
        resolution: 5.0,
        seed: 7,
    };
    let mut terrain = Terrain::hills([0.0, 0.0], size, &hills)
        .map_err(|e| EcosystemError::Environment(e.to_string()))?;
    terrain
        .heights_mut()
        .iter_mut()
        .for_each(|h| *h += BASE_ALTITUDE);
    Ok(terrain)
}

/// The grids of the example species on `terrain`, before the first year.
///
/// # Errors
/// [`EcosystemError::Environment`] for a terrain smaller than 20 m.
pub fn buffers(terrain: &Terrain) -> Result<Buffers, EcosystemError> {
    let resources = ResourceData::from_terrain(terrain, &Site::default())?;
    Buffers::new(&resources, &ecosystem())
}
