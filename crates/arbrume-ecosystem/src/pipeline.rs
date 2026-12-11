//! The steps around a simulation that `arbrume ecosystem` and the Python binding share:
//! the scene of a terrain source, the Arbrume species of each ecosystem species, the files
//! of the trees, and the grouped forest of `--grow`, young plants included.
//!
//! Both front ends call these functions with the same defaults, so a scene, a number of
//! years and the same options give the same files from either.

use std::fs::{self, File};
use std::io::{self, BufWriter};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use arbrume_forest::tiles::{DEFAULT_TILE_SIZE, TileGrid, check_tile_size};
use arbrume_forest::{Hills, LibrarySettings, OutputConfig, Terrain, table};
use serde_json::json;

use crate::buffers::Buffers;
use crate::ecosystem_data::EcosystemData;
use crate::ecosystem_simulation::{Settings, TreeInfo};
use crate::environment::Site;
use crate::error::EcosystemError;
use crate::resource_map::{Climate, ResourceData};
use crate::saplings::{SaplingSettings, instantiate_saplings};
use crate::stand::{StandOptions, instances, write_trees_csv};
use crate::variants::{GroupSettings, GroupedForest, grouped_forest};
use crate::young::SaplingGrowth;

/// Where the terrain and the abiotic maps of a scene come from.
#[derive(Debug, Clone, PartialEq)]
pub enum Ground {
    /// An environment folder in the upstream format: terrain and abiotic maps.
    Env(PathBuf),
    /// A grayscale PNG (8 or 16 bits) of `size` meters, black and white at the altitudes
    /// of `heights`.
    Heightmap {
        /// The PNG file.
        path: PathBuf,
        /// Width and depth in meters.
        size: [f32; 2],
        /// Altitude of black and of white, in meters.
        heights: [f32; 2],
    },
    /// Procedural hills over a square of this many meters.
    Hills(f32),
}

/// An environment error from anything printable.
fn environment(error: impl std::fmt::Display) -> EcosystemError {
    EcosystemError::Environment(error.to_string())
}

/// The terrain and the abiotic maps of `ground`; `latitude` (degrees) sets the sunlight
/// of a heightmap or of hills, and an environment folder brings its own.
///
/// The hills are 300 m high with a wavelength of 600 m (4 octaves, 4 m samples, seed 1),
/// raised to 1200 m and more.
///
/// # Errors
/// [`EcosystemError::Environment`] or [`EcosystemError::Io`] when the terrain or a map
/// cannot be read or is not valid.
pub fn load_scene(
    ground: &Ground,
    latitude: f64,
) -> Result<(Terrain, ResourceData), EcosystemError> {
    let terrain = match ground {
        Ground::Env(dir) => {
            let resources = ResourceData::load_env(dir, &Climate::default())?;
            let hf = &resources.height_field;
            let size = [resources.size[0] as f32, resources.size[1] as f32];
            let terrain = Terrain::from_grid([0.0, 0.0], size, hf.nx, hf.ny, hf.field.clone());
            return Ok((terrain.map_err(environment)?, resources));
        }
        Ground::Heightmap {
            path,
            size,
            heights,
        } => Terrain::from_png(path, [0.0, 0.0], *size, *heights).map_err(environment)?,
        Ground::Hills(side) => {
            let hills = Hills {
                amplitude: 300.0,
                wavelength: 600.0,
                octaves: 4,
                resolution: 4.0,
                seed: 1,
            };
            let mut terrain =
                Terrain::hills([0.0, 0.0], [*side, *side], &hills).map_err(environment)?;
            terrain.heights_mut().iter_mut().for_each(|h| *h += 1200.0);
            terrain
        }
    };
    let site = Site {
        latitude,
        ..Site::default()
    };
    let resources = ResourceData::from_terrain(&terrain, &site)?;
    Ok((terrain, resources))
}

/// Makes `model` the Arbrume species of the ecosystem species whose `species` key is
/// `key`: a preset name or a species file.
///
/// # Errors
/// [`EcosystemError::Preset`] when no species has that key.
pub fn set_model(
    ecosystem: &mut EcosystemData,
    key: &str,
    model: &str,
) -> Result<(), EcosystemError> {
    let plant = ecosystem.plants.iter_mut().find(|p| p.species == key);
    let plant = plant.ok_or_else(|| EcosystemError::Preset(format!("no species {key}")))?;
    model.clone_into(&mut plant.model);
    Ok(())
}

/// Writes `trees.csv`, `instances.bin`, `instances.csv`, `ecosystem.json`, `terrain.json`
/// and `terrain.f32` into `out`, creating it; `years` goes into the manifest.
///
/// # Errors
/// When a file cannot be written.
pub fn write_outputs(
    out: &Path,
    years: usize,
    ecosystem: &EcosystemData,
    terrain: &Terrain,
    trees: &[TreeInfo],
    options: &StandOptions,
) -> io::Result<()> {
    fs::create_dir_all(out)?;
    let file = |name: &str| File::create(out.join(name)).map(BufWriter::new);
    write_trees_csv(trees, ecosystem, terrain, options, file("trees.csv")?)?;
    let placed = instances(trees, ecosystem, terrain, options);
    table::write_table(&placed, &out.join("instances.bin"))?;
    table::write_table(&placed, &out.join("instances.csv"))?;
    write_terrain(terrain, out)?;
    let count = |s: usize| {
        placed
            .iter()
            .filter(|i| usize::from(i.species) == s)
            .count()
    };
    let species = ecosystem.plants.iter().enumerate().map(|(s, plant)| {
        json!({
            "name": plant.name,
            "species": plant.species,
            "model": plant.model,
            "model_height": plant.h_model,
            "trees": count(s),
        })
    });
    let species: Vec<_> = species.collect();
    let manifest = json!({
        "years": years,
        "size": terrain.size(),
        "origin": terrain.origin(),
        "variants": options.variants,
        "species": species,
        "files": ["trees.csv", "instances.bin", "instances.csv", "terrain.json", "terrain.f32"],
    });
    write_manifest(&out.join("ecosystem.json"), &manifest)
}

/// Writes `manifest` as indented JSON.
fn write_manifest(path: &Path, manifest: &serde_json::Value) -> io::Result<()> {
    let text = serde_json::to_string_pretty(manifest).map_err(io::Error::other)?;
    fs::write(path, text + "\n")
}

/// Writes the heights of `terrain` for viewers: `terrain.f32`, the heights as little-endian
/// `f32` row by row, and `terrain.json`, its origin, size and samples.
fn write_terrain(terrain: &Terrain, out: &Path) -> io::Result<()> {
    let bytes: Vec<u8> = terrain
        .heights()
        .iter()
        .flat_map(|h| h.to_le_bytes())
        .collect();
    fs::write(out.join("terrain.f32"), bytes)?;
    let [columns, rows] = terrain.samples();
    let info = json!({
        "origin": terrain.origin(),
        "size": terrain.size(),
        "columns": columns,
        "rows": rows,
        "heights": "terrain.f32",
    });
    write_manifest(&out.join("terrain.json"), &info)
}

/// How the trees of a simulation are grouped and grown into a forest.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GrowOptions {
    /// Trees under this height, in meters, are left out.
    pub min_height: f64,
    /// Variants grown per group.
    pub variants: u16,
    /// Bands of height per species.
    pub age_bands: usize,
    /// Bands of carbon pool per species.
    pub vigor_bands: usize,
    /// Neighbours within this distance shade a variant, in meters.
    pub stand_radius: f32,
    /// Mesh quality of level 0, 1 being full detail.
    pub quality: f32,
    /// Mesh levels of detail per variant.
    pub lods: usize,
    /// An octahedral impostor after the mesh levels.
    pub impostor: bool,
    /// The young plants under the sapling limit, in this many bands of height per
    /// species; none when `None`.
    pub saplings: Option<usize>,
    /// Bands of light per species for the young plants, at the quantiles of the light
    /// their cells receive under the canopy; 0 grows them in the open.
    pub sapling_light_bands: usize,
    /// Side of the square forest tiles, in meters (`arbrume_forest::tiles`).
    pub tile: f32,
    /// Also the whole-terrain files: the instanced `.glb` and the instance tables.
    pub whole_files: bool,
}

impl Default for GrowOptions {
    /// The defaults of `arbrume ecosystem --grow`: one variant per group, four height
    /// bands, two vigor bands, neighbours within 6 m, quality 1, three mesh levels and an
    /// impostor, no young plants (two bands of light when they are added), 256 m tiles
    /// and no whole-terrain files.
    fn default() -> Self {
        Self {
            min_height: 0.0,
            variants: 1,
            age_bands: 4,
            vigor_bands: 2,
            stand_radius: 6.0,
            quality: 1.0,
            lods: 3,
            impostor: true,
            saplings: None,
            sapling_light_bands: 2,
            tile: DEFAULT_TILE_SIZE,
            whole_files: false,
        }
    }
}

impl GrowOptions {
    /// The levels of detail, textures and quality of the variants.
    #[must_use]
    pub fn library(&self) -> LibrarySettings {
        let mut library = GroupSettings::default().library;
        library.quality = self.quality;
        library.lod.lod.levels = self.lods.max(1);
        if !self.impostor {
            library.lod.impostor = None;
        }
        library
    }

    /// The forest files to write: the variants and the tiles, and with `whole_files` the
    /// instanced file and the `csv` and `bin` tables.
    #[must_use]
    pub fn output(&self) -> OutputConfig {
        OutputConfig {
            instanced: self.whole_files,
            tables: if self.whole_files {
                OutputConfig::default().tables
            } else {
                Vec::new()
            },
            tile: Some(self.tile),
            ..OutputConfig::default()
        }
    }

    /// Checks the tile side and the number of tiles over `terrain`, before any work.
    ///
    /// # Errors
    /// [`EcosystemError::Scene`] when the side is not a finite number of meters of at
    /// least `arbrume_forest::tiles::MIN_TILE_SIZE`, or the grid has too many tiles.
    pub fn check_tiles(&self, terrain: &Terrain) -> Result<(), EcosystemError> {
        check_tile_size(self.tile).map_err(EcosystemError::Scene)?;
        TileGrid::covering(terrain.origin(), terrain.size(), self.tile, &[])
            .map(|_| ())
            .map_err(EcosystemError::Scene)
    }
}

/// What [`grow_forest`] did besides the forest.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct GrowReport {
    /// Young plants drawn.
    pub saplings: usize,
    /// Time spent drawing them.
    pub sapling_draw: Duration,
    /// Time spent drawing them, growing their variants and instancing them.
    pub sapling_total: Duration,
}

/// Side in texels of an impostor frame of a young plant, which is a few meters tall.
const YOUNG_FRAME: u32 = 64;

/// Groups `trees`, grows the variants of each group and, with `options.saplings`, adds
/// the young plants of `state`. The models of species files are relative to `base`.
///
/// # Errors
/// [`EcosystemError::Preset`] when a species has no usable `model`, or a variant cannot
/// be grown or meshed.
pub fn grow_forest(
    trees: &[TreeInfo],
    ecosystem: &EcosystemData,
    terrain: &Terrain,
    state: &Buffers,
    base: &Path,
    options: &GrowOptions,
) -> Result<(GroupedForest, GrowReport), EcosystemError> {
    let settings = GroupSettings {
        age_bands: options.age_bands,
        vigor_bands: options.vigor_bands,
        variants: options.variants.max(1),
        stand_radius: options.stand_radius,
        library: options.library(),
        ..GroupSettings::default()
    };
    let kept: Vec<TreeInfo> = trees
        .iter()
        .filter(|t| t.h >= options.min_height)
        .copied()
        .collect();
    let mut grouped = grouped_forest(&kept, ecosystem, terrain, base, &settings)?;
    let mut report = GrowReport::default();
    let Some(bands) = options.saplings else {
        return Ok((grouped, report));
    };
    let start = Instant::now();
    let saplings = SaplingSettings {
        height_bands: bands.max(1),
        ..SaplingSettings::default()
    };
    let limit = f64::from(Settings::default().limit);
    let plants = instantiate_saplings(state, ecosystem, limit, &saplings);
    report.sapling_draw = start.elapsed();
    let mut library = options.library();
    library.lod.lod.levels = 1;
    if let Some(impostor) = &mut library.lod.impostor {
        impostor.frame_size = YOUNG_FRAME;
    }
    let growth = SaplingGrowth {
        saplings,
        limit,
        light_bands: options.sapling_light_bands,
        variants: options.variants.max(1),
        seed: 1,
        library,
    };
    grouped.add_saplings(&plants, ecosystem, terrain, &growth)?;
    report.saplings = plants.len();
    report.sapling_total = start.elapsed();
    Ok((grouped, report))
}
