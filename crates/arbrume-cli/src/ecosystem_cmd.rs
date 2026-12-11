//! `arbrume ecosystem`: years of forest succession over a terrain, written as a table of
//! trees and as instance tables for the forest tools (`docs/ecosystem.md`).

use std::fs::{self, File};
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::time::Instant;

use arbrume_ecosystem::gpu::{GpuBackend, GpuOptions};
use arbrume_ecosystem::saplings::{SaplingSettings, instantiate_saplings};
use arbrume_ecosystem::stand::{instances, write_trees_csv};
use arbrume_ecosystem::variants::{GroupSettings, GroupedForest, SaplingGrowth, grouped_forest};
use arbrume_ecosystem::{
    Backend, Buffers, Climate, CpuBackend, EcosystemData, EcosystemError, EcosystemSimulation,
    ResourceData, Settings, Site, StandOptions, TreeInfo,
};
use arbrume_export::ExportOptions;
use arbrume_forest::tiles::TileGrid;
use arbrume_forest::{Hills, LibrarySettings, OutputConfig, Terrain, table, write_forest};
use clap::{Args, ValueEnum};
use serde_json::json;

use crate::error::CliError;

/// Where the simulation runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum BackendChoice {
    /// The graphics card when there is one, else the processor.
    Auto,
    /// The graphics card.
    Gpu,
    /// The processor.
    Cpu,
}

/// Arguments of `arbrume ecosystem`.
#[derive(Debug, Args)]
pub struct EcosystemArgs {
    /// Species preset, in the JSON format of the upstream simulation (docs/ecosystem.md).
    #[arg(long)]
    species: PathBuf,
    /// Folder of light interference patterns, one subfolder per species; generated from
    /// the crown of each species when absent.
    #[arg(long)]
    lips: Option<PathBuf>,
    /// Environment folder in the format of the upstream simulation: terrain and abiotic maps.
    #[arg(long, conflicts_with_all = ["heightmap", "hills"])]
    env: Option<PathBuf>,
    /// Grayscale PNG of the terrain (8 or 16 bits); needs --size and --heights.
    #[arg(long, requires_all = ["size", "heights"], conflicts_with = "hills")]
    heightmap: Option<PathBuf>,
    /// Width and depth of the terrain, in meters.
    #[arg(long, num_args = 2, value_names = ["X", "Z"], requires = "heightmap")]
    size: Option<Vec<f32>>,
    /// Altitude of black and of white in the heightmap, in meters.
    #[arg(
        long,
        num_args = 2,
        value_names = ["LOW", "HIGH"],
        allow_negative_numbers = true,
        requires = "heightmap"
    )]
    heights: Option<Vec<f32>>,
    /// Procedural hills over a square of this many meters, to try the command.
    #[arg(long)]
    hills: Option<f32>,
    /// Latitude of the terrain in degrees, for the sunlight of --heightmap and --hills.
    #[arg(long, default_value_t = 45.0, allow_negative_numbers = true)]
    latitude: f64,
    /// Years to simulate.
    #[arg(long, default_value_t = 100)]
    years: usize,
    /// Where the simulation runs.
    #[arg(long, value_enum, default_value = "auto")]
    backend: BackendChoice,
    /// Leave out trees under this height, in meters.
    #[arg(long, default_value_t = 0.0)]
    min_height: f64,
    /// Variants per species to spread the instances over; with --grow, per group.
    #[arg(long, default_value_t = 1)]
    variants: u16,
    /// Grow the trees with Arbrume: group them by species, height and vigor, grow the
    /// variants of each group among their real neighbours, and write the forest files.
    #[arg(long)]
    grow: bool,
    /// With --grow: the Arbrume species of an ecosystem species, `KEY=PRESET` or
    /// `KEY=file.toml`, where KEY is the `species` of the preset; replaces its `model`.
    #[arg(long = "model", value_name = "KEY=SPECIES", requires = "grow")]
    models: Vec<String>,
    /// With --grow: also the young plants under 4 m, drawn from the mean trees of each
    /// cell (section 7.2 of the upstream paper).
    #[arg(long, requires = "grow")]
    saplings: bool,
    /// With --saplings: bands of height per species for their variants.
    #[arg(long, default_value_t = 3, requires = "saplings")]
    sapling_bands: usize,
    /// With --grow: bands of height per species.
    #[arg(long, default_value_t = 4, requires = "grow")]
    age_bands: usize,
    /// With --grow: bands of carbon pool per species.
    #[arg(long, default_value_t = 2, requires = "grow")]
    vigor_bands: usize,
    /// With --grow: neighbours within this distance shade a variant, in meters.
    #[arg(long, default_value_t = 6.0, requires = "grow")]
    stand_radius: f32,
    /// With --grow: mesh quality of level 0, 1 being full detail.
    #[arg(long, default_value_t = 1.0, requires = "grow")]
    quality: f32,
    /// With --grow: mesh levels of detail per variant.
    #[arg(long, default_value_t = 3, requires = "grow")]
    lods: usize,
    /// With --grow: no octahedral impostor after the mesh levels.
    #[arg(long, requires = "grow")]
    no_impostor: bool,
    /// Forest files of --grow.
    #[command(flatten)]
    files: ForestFiles,
    /// Output directory.
    #[arg(long)]
    out: PathBuf,
}

/// Which forest files `--grow` writes.
#[derive(Debug, Args)]
struct ForestFiles {
    /// With --grow: side of the square tiles of `forest_tiles/`, in meters.
    #[arg(
        long,
        default_value_t = arbrume_forest::tiles::DEFAULT_TILE_SIZE,
        value_parser = parse_tile,
        requires = "grow"
    )]
    tile: f32,
    /// With --grow: also the whole-terrain files `forest_instanced.glb`,
    /// `forest_instances.bin` and `forest_instances.csv`.
    #[arg(long, requires = "grow")]
    whole_files: bool,
}

/// A tile side: a finite number of meters, at least `MIN_TILE_SIZE`.
fn parse_tile(text: &str) -> Result<f32, String> {
    let size: f32 = text.parse().map_err(|e| format!("{text}: {e}"))?;
    arbrume_forest::tiles::check_tile_size(size)
}

/// The terrain and the abiotic maps of the arguments.
fn scene(args: &EcosystemArgs) -> Result<(Terrain, ResourceData), CliError> {
    let site = Site {
        latitude: args.latitude,
        ..Site::default()
    };
    let pair = |values: &Option<Vec<f32>>| values.as_ref().map(|v| [v[0], v[1]]);
    if let Some(env) = &args.env {
        let resources =
            ResourceData::load_env(env, &Climate::default()).map_err(CliError::usage)?;
        let hf = &resources.height_field;
        let size = [resources.size[0] as f32, resources.size[1] as f32];
        let terrain = Terrain::from_grid([0.0, 0.0], size, hf.nx, hf.ny, hf.field.clone());
        return Ok((terrain.map_err(CliError::usage)?, resources));
    }
    let terrain = if let Some(path) = &args.heightmap {
        let (size, range) = (pair(&args.size), pair(&args.heights));
        let size = size.ok_or_else(|| CliError::usage("--heightmap needs --size"))?;
        let range = range.ok_or_else(|| CliError::usage("--heightmap needs --heights"))?;
        Terrain::from_png(path, [0.0, 0.0], size, range)
    } else {
        let side = args
            .hills
            .ok_or_else(|| CliError::usage("a terrain is needed: --env, --heightmap or --hills"))?;
        let hills = Hills {
            amplitude: 300.0,
            wavelength: 600.0,
            octaves: 4,
            resolution: 4.0,
            seed: 1,
        };
        Terrain::hills([0.0, 0.0], [side, side], &hills).map(|mut terrain| {
            terrain.heights_mut().iter_mut().for_each(|h| *h += 1200.0);
            terrain
        })
    };
    let terrain = terrain.map_err(CliError::usage)?;
    let resources = ResourceData::from_terrain(&terrain, &site).map_err(CliError::usage)?;
    Ok((terrain, resources))
}

/// What a simulation run gives.
struct Run {
    trees: Vec<TreeInfo>,
    seconds: f64,
    device: String,
    /// The grids at the end, for the young plants.
    state: Buffers,
}

/// Simulates the years on `backend` and returns the trees, the seconds it took and the
/// grids.
fn simulate<B: Backend>(
    backend: B,
    years: usize,
    ecosystem: &EcosystemData,
    device: String,
) -> Result<Run, EcosystemError> {
    let start = Instant::now();
    let mut sim = EcosystemSimulation::new(backend);
    sim.simulate_year(years)?;
    let trees = sim.get_tree_instances(ecosystem)?;
    let seconds = start.elapsed().as_secs_f64();
    let state = sim.backend.state()?.clone();
    Ok(Run {
        trees,
        seconds,
        device,
        state,
    })
}

/// Runs the simulation where `choice` says, and names the device.
fn run_backend(
    choice: BackendChoice,
    buffers: Buffers,
    years: usize,
    ecosystem: &EcosystemData,
) -> Result<Run, CliError> {
    let on_cpu = |buffers: Buffers| {
        let device = format!("processor, {} threads", rayon::current_num_threads());
        simulate(CpuBackend::new(buffers), years, ecosystem, device)
    };
    if choice == BackendChoice::Cpu {
        return on_cpu(buffers).map_err(CliError::failed);
    }
    match GpuBackend::new(buffers.clone(), &GpuOptions::default()) {
        Ok(backend) => {
            let device = backend.adapter();
            simulate(backend, years, ecosystem, device).map_err(CliError::failed)
        }
        Err(EcosystemError::NoGpu(_)) if choice == BackendChoice::Auto => {
            on_cpu(buffers).map_err(CliError::failed)
        }
        Err(error) => Err(CliError::failed(error)),
    }
}

/// Runs `arbrume ecosystem`.
pub fn run(args: &EcosystemArgs) -> Result<(), CliError> {
    let mut ecosystem = EcosystemData::from_path(&args.species).map_err(CliError::usage)?;
    if let Some(lips) = &args.lips {
        ecosystem.load_lips(lips).map_err(CliError::usage)?;
    }
    ecosystem.generate_lips();
    set_models(&mut ecosystem, &args.models)?;
    let (terrain, resources) = scene(args)?;
    if args.grow {
        let tile = args.files.tile;
        TileGrid::covering(terrain.origin(), terrain.size(), tile, &[]).map_err(CliError::usage)?;
    }
    let buffers = Buffers::new(&resources, &ecosystem).map_err(CliError::usage)?;
    let cells = [buffers.dims.nx2, buffers.dims.ny2];
    let Run {
        trees,
        seconds,
        device,
        state,
    } = run_backend(args.backend, buffers, args.years, &ecosystem)?;
    let options = StandOptions {
        min_height: args.min_height,
        variants: args.variants.max(1),
        jitter: true,
    };
    write(args, &ecosystem, &terrain, &trees, &options).map_err(CliError::failed)?;
    if args.grow {
        grow(args, &ecosystem, &terrain, &trees, &state)?;
    }
    println!(
        "{} years over {} x {} cells of 2 m on {device}: {seconds:.2} s, {} mature trees",
        args.years,
        cells[0],
        cells[1],
        trees.len()
    );
    for (s, plant) in ecosystem.plants.iter().enumerate() {
        let of_species: Vec<f64> = trees.iter().filter(|t| t.s == s).map(|t| t.h).collect();
        if of_species.is_empty() {
            println!("  {}: no tree", plant.name);
            continue;
        }
        let mean = of_species.iter().sum::<f64>() / of_species.len() as f64;
        println!(
            "  {}: {} trees, mean height {mean:.1} m",
            plant.name,
            of_species.len()
        );
    }
    Ok(())
}

/// Writes `trees.csv`, `instances.bin`, `instances.csv` and `ecosystem.json` to the output
/// directory.
fn write(
    args: &EcosystemArgs,
    ecosystem: &EcosystemData,
    terrain: &Terrain,
    trees: &[TreeInfo],
    options: &StandOptions,
) -> std::io::Result<()> {
    fs::create_dir_all(&args.out)?;
    let file = |name: &str| File::create(args.out.join(name)).map(BufWriter::new);
    write_trees_csv(trees, ecosystem, terrain, options, file("trees.csv")?)?;
    let placed = instances(trees, ecosystem, terrain, options);
    table::write_table(&placed, &args.out.join("instances.bin"))?;
    table::write_table(&placed, &args.out.join("instances.csv"))?;
    write_terrain(terrain, &args.out)?;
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
        "years": args.years,
        "size": terrain.size(),
        "origin": terrain.origin(),
        "variants": options.variants,
        "species": species,
        "files": ["trees.csv", "instances.bin", "instances.csv", "terrain.json", "terrain.f32"],
    });
    write_manifest(&args.out.join("ecosystem.json"), &manifest)
}

/// Writes the manifest as indented JSON.
fn write_manifest(path: &Path, manifest: &serde_json::Value) -> std::io::Result<()> {
    let text = serde_json::to_string_pretty(manifest).map_err(std::io::Error::other)?;
    fs::write(path, text + "\n")
}

/// Groups the trees, grows the variants of each group and writes the forest files.
fn grow(
    args: &EcosystemArgs,
    ecosystem: &EcosystemData,
    terrain: &Terrain,
    trees: &[TreeInfo],
    state: &Buffers,
) -> Result<(), CliError> {
    let mut settings = GroupSettings {
        age_bands: args.age_bands,
        vigor_bands: args.vigor_bands,
        variants: args.variants.max(1),
        stand_radius: args.stand_radius,
        ..GroupSettings::default()
    };
    settings.library = grouped_library(args);
    let kept: Vec<TreeInfo> = trees
        .iter()
        .filter(|t| t.h >= args.min_height)
        .copied()
        .collect();
    let base = args.species.parent().unwrap_or(Path::new("."));
    let mut grouped =
        grouped_forest(&kept, ecosystem, terrain, base, &settings).map_err(CliError::usage)?;
    if args.saplings {
        add_saplings(args, &mut grouped, ecosystem, terrain, state)?;
    }
    let output = OutputConfig {
        instanced: args.files.whole_files,
        tables: if args.files.whole_files {
            OutputConfig::default().tables
        } else {
            Vec::new()
        },
        tile: Some(args.files.tile),
        ..OutputConfig::default()
    };
    let writing = Instant::now();
    let written = write_forest(
        &grouped.forest,
        &output,
        &ExportOptions::default(),
        &args.out,
    )
    .map_err(CliError::failed)?;
    println!(
        "{} groups, {} meshes grown in stands of {} trees: calibrated in {:.2} s, grown in {:.2} s, written in {:.2} s",
        grouped.groups.len(),
        grouped.unique_meshes(),
        grouped.stand_trees,
        grouped.calibration_time.as_secs_f64(),
        grouped.forest.library_time.as_secs_f64(),
        writing.elapsed().as_secs_f64()
    );
    for file in written {
        println!("  {} ({} bytes)", file.path.display(), file.bytes);
    }
    Ok(())
}

/// Applies the `--model KEY=SPECIES` arguments.
fn set_models(ecosystem: &mut EcosystemData, models: &[String]) -> Result<(), CliError> {
    for entry in models {
        let (key, model) = entry
            .split_once('=')
            .ok_or_else(|| CliError::usage(format!("--model {entry}: expected KEY=SPECIES")))?;
        let plant = ecosystem.plants.iter_mut().find(|p| p.species == key);
        let plant = plant.ok_or_else(|| CliError::usage(format!("--model: no species {key}")))?;
        model.clone_into(&mut plant.model);
    }
    Ok(())
}

/// Draws the young plants of `state`, grows their variants and adds them to `grouped`.
fn add_saplings(
    args: &EcosystemArgs,
    grouped: &mut GroupedForest,
    ecosystem: &EcosystemData,
    terrain: &Terrain,
    state: &Buffers,
) -> Result<(), CliError> {
    let start = Instant::now();
    let saplings = SaplingSettings {
        height_bands: args.sapling_bands.max(1),
        ..SaplingSettings::default()
    };
    let limit = f64::from(Settings::default().limit);
    let plants = instantiate_saplings(state, ecosystem, limit, &saplings);
    let drawn = start.elapsed().as_secs_f64();
    let mut library = grouped_library(args);
    library.lod.lod.levels = 1;
    if let Some(impostor) = &mut library.lod.impostor {
        impostor.frame_size = YOUNG_FRAME;
    }
    let growth = SaplingGrowth {
        saplings,
        limit,
        variants: args.variants.max(1),
        seed: 1,
        library,
    };
    grouped
        .add_saplings(&plants, ecosystem, terrain, &growth)
        .map_err(CliError::usage)?;
    println!(
        "{} young plants drawn in {drawn:.2} s, {} groups, added in {:.2} s",
        plants.len(),
        grouped.sapling_groups,
        start.elapsed().as_secs_f64()
    );
    Ok(())
}

/// The library settings of the arguments.
fn grouped_library(args: &EcosystemArgs) -> LibrarySettings {
    let mut library = GroupSettings::default().library;
    library.quality = args.quality;
    library.lod.lod.levels = args.lods.max(1);
    if args.no_impostor {
        library.lod.impostor = None;
    }
    library
}

/// Side in texels of an impostor frame of a young plant, which is a few meters tall.
const YOUNG_FRAME: u32 = 64;

/// Writes the heights of `terrain` for viewers: `terrain.f32`, the heights as little-endian
/// `f32` row by row, and `terrain.json`, its origin, size and samples.
fn write_terrain(terrain: &Terrain, out: &Path) -> std::io::Result<()> {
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
