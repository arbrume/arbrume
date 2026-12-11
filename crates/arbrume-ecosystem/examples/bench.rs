//! Times the passes of a simulation, like the "Timings" buttons of the upstream
//! application: warm-up years, then measured years, and the mean time of every pass.
//!
//! ```text
//! cargo run --release -p arbrume-ecosystem --example bench -- \
//!     --env <environment folder> --preset <species.json> --lips <patterns folder> \
//!     [--backend gpu|cpu] [--warmup 100] [--years 600]
//! cargo run --release -p arbrume-ecosystem --example bench -- --size 2000 --preset <species.json>
//! ```
//!
//! `--env` reads an upstream environment folder; `--size` makes procedural hills of that
//! many meters instead. Without `--lips`, light patterns are generated.

use std::path::PathBuf;
use std::time::Instant;

use arbrume_ecosystem::example;
use arbrume_ecosystem::gpu::{GpuBackend, GpuOptions};
use arbrume_ecosystem::{
    Backend, Buffers, Climate, CpuBackend, EcosystemData, EcosystemError, EcosystemSimulation,
    Pass, PassTimes, ResourceData, Site,
};

/// The command line.
#[derive(Debug, Default)]
struct Args {
    env: Option<PathBuf>,
    size: f32,
    preset: PathBuf,
    lips: Option<PathBuf>,
    cpu: bool,
    warmup: usize,
    years: usize,
    no_timings: bool,
    in_flight: Option<u64>,
}

impl Args {
    fn parse() -> Self {
        let mut args = Self {
            size: 1000.0,
            warmup: 100,
            years: 600,
            ..Self::default()
        };
        let mut words = std::env::args().skip(1);
        while let Some(flag) = words.next() {
            let value = words
                .next()
                .unwrap_or_else(|| panic!("{flag} needs a value"));
            match flag.as_str() {
                "--env" => args.env = Some(value.into()),
                "--size" => args.size = value.parse().expect("--size in meters"),
                "--preset" => args.preset = value.into(),
                "--lips" => args.lips = Some(value.into()),
                "--backend" => args.cpu = value == "cpu",
                "--warmup" => args.warmup = value.parse().expect("--warmup in years"),
                "--years" => args.years = value.parse().expect("--years"),
                "--timings" => args.no_timings = value == "off",
                "--in-flight" => args.in_flight = value.parse().ok(),
                other => panic!("unknown argument {other}"),
            }
        }
        args
    }
}

/// The grids of the scene of the command line.
fn scene(args: &Args) -> Result<(Buffers, EcosystemData), EcosystemError> {
    let mut ecosystem = EcosystemData::from_path(&args.preset)?;
    if let Some(lips) = &args.lips {
        ecosystem.load_lips(lips)?;
    }
    ecosystem.generate_lips();
    let resources = if let Some(env) = &args.env {
        ResourceData::load_env(env, &Climate::default())?
    } else {
        let terrain = example::terrain([args.size, args.size])?;
        ResourceData::from_terrain(&terrain, &Site::default())?
    };
    Ok((Buffers::new(&resources, &ecosystem)?, ecosystem))
}

/// Runs the warm-up and the measured years, and prints the report.
fn run<B: Backend>(backend: B, args: &Args) -> Result<(), EcosystemError> {
    let mut sim = EcosystemSimulation::new(backend);
    sim.simulate_year(args.warmup)?;
    sim.backend.collect_timings()?;
    let start = Instant::now();
    sim.simulate_year(args.years)?;
    let wall = start.elapsed().as_secs_f64() * 1e3;
    let history = sim.backend.collect_timings()?;
    println!(
        "{} years in {:.1} ms: {:.3} ms per year (wall clock)",
        args.years,
        wall,
        wall / args.years as f64
    );
    println!("mature trees: {}", sim.get_nb_trees()?);
    if history.is_empty() {
        println!("no pass timings on this device");
        return Ok(());
    }
    let mut mean = PassTimes::default();
    for year in &history {
        mean.iter_mut().zip(year).for_each(|(sum, t)| *sum += t);
    }
    let per_year = |ns: u64| ns as f64 / history.len() as f64 / 1e6;
    println!(
        "mean time per year in the passes: {:.3} ms",
        per_year(mean.iter().sum())
    );
    for pass in Pass::ALL {
        println!("  {}: {:.3} ms", pass.name(), per_year(mean[pass as usize]));
    }
    Ok(())
}

fn main() -> Result<(), EcosystemError> {
    let args = Args::parse();
    let start = Instant::now();
    let (buffers, _) = scene(&args)?;
    let d = buffers.dims;
    println!(
        "grid {} x {} cells of 2 m, {} species, loaded in {:.1} s",
        d.nx2,
        d.ny2,
        buffers.nb_species,
        start.elapsed().as_secs_f64()
    );
    if args.cpu {
        println!(
            "processor backend, {} threads",
            rayon::current_num_threads()
        );
        run(CpuBackend::new(buffers), &args)
    } else {
        let mut options = GpuOptions {
            timings: !args.no_timings,
            ..GpuOptions::default()
        };
        options.years_in_flight = args.in_flight.unwrap_or(options.years_in_flight);
        let backend = GpuBackend::new(buffers, &options)?;
        println!("graphics backend, {}", backend.adapter());
        run(backend, &args)
    }
}
