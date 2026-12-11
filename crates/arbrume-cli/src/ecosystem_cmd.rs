//! `arbrume ecosystem`: years of forest succession over a terrain, written as a table of
//! trees and as instance tables for the forest tools (`docs/ecosystem.md`).

use std::path::{Path, PathBuf};
use std::time::Instant;

use arbrume_ecosystem::gpu::{GpuBackend, GpuOptions};
use arbrume_ecosystem::pipeline::{grow_forest, load_scene, set_model, write_outputs};
use arbrume_ecosystem::variants::GroupedForest;
use arbrume_ecosystem::{
    Backend, Buffers, CpuBackend, EcosystemData, EcosystemError, EcosystemSimulation, Ground,
    GrowOptions, ResourceData, StandOptions, TreeInfo,
};
use arbrume_export::ExportOptions;
use arbrume_forest::{Terrain, write_forest};
use clap::{Args, ValueEnum};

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
    /// With --saplings: bands of light per species, at the quantiles of the light their
    /// cells receive under the canopy; 0 grows them in the open.
    #[arg(long, default_value_t = 2, requires = "saplings")]
    sapling_light_bands: usize,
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
    let pair = |values: &Option<Vec<f32>>| values.as_ref().map(|v| [v[0], v[1]]);
    let ground = if let Some(env) = &args.env {
        Ground::Env(env.clone())
    } else if let Some(path) = &args.heightmap {
        let size = pair(&args.size).ok_or_else(|| CliError::usage("--heightmap needs --size"))?;
        let heights =
            pair(&args.heights).ok_or_else(|| CliError::usage("--heightmap needs --heights"))?;
        Ground::Heightmap {
            path: path.clone(),
            size,
            heights,
        }
    } else {
        let side = args
            .hills
            .ok_or_else(|| CliError::usage("a terrain is needed: --env, --heightmap or --hills"))?;
        Ground::Hills(side)
    };
    load_scene(&ground, args.latitude).map_err(CliError::usage)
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
        let options = grow_options(args);
        options.check_tiles(&terrain).map_err(CliError::usage)?;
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

/// Writes `trees.csv`, `instances.bin`, `instances.csv`, `ecosystem.json` and the
/// terrain files to the output directory.
fn write(
    args: &EcosystemArgs,
    ecosystem: &EcosystemData,
    terrain: &Terrain,
    trees: &[TreeInfo],
    options: &StandOptions,
) -> std::io::Result<()> {
    write_outputs(&args.out, args.years, ecosystem, terrain, trees, options)
}

/// The grow options of the arguments.
fn grow_options(args: &EcosystemArgs) -> GrowOptions {
    GrowOptions {
        min_height: args.min_height,
        variants: args.variants.max(1),
        age_bands: args.age_bands,
        vigor_bands: args.vigor_bands,
        stand_radius: args.stand_radius,
        quality: args.quality,
        lods: args.lods,
        impostor: !args.no_impostor,
        saplings: args.saplings.then_some(args.sapling_bands),
        sapling_light_bands: args.sapling_light_bands,
        tile: args.files.tile,
        whole_files: args.files.whole_files,
    }
}

/// Groups the trees, grows the variants of each group and writes the forest files.
fn grow(
    args: &EcosystemArgs,
    ecosystem: &EcosystemData,
    terrain: &Terrain,
    trees: &[TreeInfo],
    state: &Buffers,
) -> Result<(), CliError> {
    let base = args.species.parent().unwrap_or(Path::new("."));
    let options = grow_options(args);
    let (grouped, report) =
        grow_forest(trees, ecosystem, terrain, state, base, &options).map_err(CliError::usage)?;
    if args.saplings {
        println!(
            "{} young plants drawn in {:.2} s, {} groups, added in {:.2} s",
            report.saplings,
            report.sapling_draw.as_secs_f64(),
            grouped.sapling_groups,
            report.sapling_total.as_secs_f64()
        );
        print_sapling_groups(&grouped);
    }
    let output = options.output();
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

/// Prints the light and age of every group of young plants.
fn print_sapling_groups(grouped: &GroupedForest) {
    let first = grouped.forest.library.len() - grouped.sapling_groups;
    let groups = grouped.forest.library[first..].iter();
    for ((group, spec), light) in groups
        .zip(&grouped.forest.specs[first..])
        .zip(&grouped.sapling_light)
    {
        let light = light.map_or("open".to_owned(), |l| format!("light {l:.3}"));
        println!("  {}: {light}, age {}", group.name, spec.age);
    }
}

/// Applies the `--model KEY=SPECIES` arguments.
fn set_models(ecosystem: &mut EcosystemData, models: &[String]) -> Result<(), CliError> {
    for entry in models {
        let (key, model) = entry
            .split_once('=')
            .ok_or_else(|| CliError::usage(format!("--model {entry}: expected KEY=SPECIES")))?;
        set_model(ecosystem, key, model).map_err(|e| CliError::usage(format!("--model: {e}")))?;
    }
    Ok(())
}
