//! The scene of the tests: procedural hills that are not a multiple of 20 m, the example
//! species and generated light patterns.

use arbrume_ecosystem::{Buffers, EcosystemData, ResourceData, Site};
use arbrume_forest::{Hills, Terrain};

/// The example species with their generated light patterns.
pub fn ecosystem() -> EcosystemData {
    let text = include_str!("../../../../examples/ecosystem/species.json");
    let mut ecosystem = EcosystemData::from_json(text).unwrap();
    ecosystem.generate_lips();
    ecosystem
}

/// Hills of `size` meters around 1300 m of altitude.
pub fn resources(size: [f32; 2]) -> ResourceData {
    let hills = Hills {
        amplitude: 120.0,
        wavelength: 180.0,
        octaves: 3,
        resolution: 5.0,
        seed: 7,
    };
    let mut terrain = Terrain::hills([0.0, 0.0], size, &hills).unwrap();
    terrain.heights_mut().iter_mut().for_each(|h| *h += 1300.0);
    ResourceData::from_terrain(&terrain, &Site::default()).unwrap()
}

/// The grids of the test scene before the first year.
pub fn buffers(size: [f32; 2]) -> Buffers {
    Buffers::new(&resources(size), &ecosystem()).unwrap()
}
