//! The graphics backend against the processor backend, pass by pass and over years.
//!
//! Without a graphics card that can run the passes (a build server), every test here
//! returns early: it prints why and passes. `WGPU_BACKEND` picks the graphics interface
//! (`vulkan`, `dx12`, `metal`, `gl`); when it is set, a missing card fails the tests
//! instead, so a run that names a backend tests that backend:
//!
//! ```text
//! WGPU_BACKEND=dx12 cargo test --release -p arbrume-ecosystem --test gpu -- --nocapture
//! ```
//!
//! The two backends compute the same expressions in the same order, but their `exp`, `pow`
//! and trigonometry round differently, and a random draw that falls within that rounding of
//! its threshold decides differently. A grid therefore matches when all but a small share
//! of its texels ([`STRAY`]) agree within [`TOLERANCE`].

#![cfg(feature = "gpu")]

use arbrume_ecosystem::gpu::{GpuBackend, GpuOptions};
use arbrume_ecosystem::include::encoding::{
    BURNED, BURNING, FLAMMABLE, decode_burn_flag, encode_burn_flag,
};
use arbrume_ecosystem::{
    Backend, Buffers, CpuBackend, EcosystemError, EcosystemSimulation, Pass, PassTimes,
    ResourceData, ScalarField2, Settings, Site, example,
};

/// Largest difference of two matching values: absolute, or relative for large ones.
const TOLERANCE: f32 = 1e-4;
/// Share of the texels of a grid that may differ after one pass.
const STRAY: f64 = 1e-3;

/// A graphics backend on `buffers`, or `None` without a suitable card when
/// `WGPU_BACKEND` is unset.
fn gpu(buffers: Buffers, timings: bool) -> Option<GpuBackend> {
    let options = GpuOptions {
        timings,
        ..GpuOptions::default()
    };
    let named = std::env::var("WGPU_BACKEND").ok();
    match GpuBackend::new(buffers, &options) {
        Ok(backend) => {
            println!("on {}", backend.adapter());
            Some(backend)
        }
        Err(EcosystemError::NoGpu(reason)) if named.is_none() => {
            println!("skipped: {reason}");
            None
        }
        Err(error) => panic!("{error}"),
    }
}

/// Share of the values of `a` and `b` that differ by more than the tolerance.
fn mismatch(a: &[f32], b: &[f32]) -> f64 {
    assert_eq!(a.len(), b.len());
    let same = |(x, y): (&f32, &f32)| {
        x.to_bits() == y.to_bits() || (x - y).abs() <= TOLERANCE * x.abs().max(1.0)
    };
    a.iter().zip(b).filter(|pair| !same(*pair)).count() as f64 / a.len() as f64
}

/// Asserts that every grid the passes write matches between the two states.
fn assert_matches(label: &str, cpu: &Buffers, gpu: &Buffers) {
    let flat = |pairs: &[[f32; 2]]| pairs.iter().flatten().copied().collect::<Vec<f32>>();
    let bytes = |s: &[u8]| s.iter().map(|v| f32::from(*v)).collect::<Vec<f32>>();
    let grids: [(&str, Vec<f32>, Vec<f32>); 10] = [
        ("species", bytes(&cpu.species), bytes(&gpu.species)),
        ("age", cpu.age.clone(), gpu.age.clone()),
        (
            "carbonPool",
            cpu.carbon_pool.clone(),
            gpu.carbon_pool.clone(),
        ),
        (
            "regenLayers",
            cpu.regen_layers.clone(),
            gpu.regen_layers.clone(),
        ),
        ("lif", cpu.lif.clone(), gpu.lif.clone()),
        ("sProbs", cpu.s_probs.clone(), gpu.s_probs.clone()),
        ("seedCount", cpu.seed_count.clone(), gpu.seed_count.clone()),
        (
            "seedHeight",
            cpu.seed_height.clone(),
            gpu.seed_height.clone(),
        ),
        ("canopy", flat(&cpu.canopy), flat(&gpu.canopy)),
        ("stamp", flat(&cpu.stamp), flat(&gpu.stamp)),
    ];
    for (name, a, b) in grids {
        let share = mismatch(&a, &b);
        println!(
            "{label}: {name} differs on {:.4} % of its texels",
            share * 100.0
        );
        assert!(
            share <= STRAY,
            "{label}: {name} differs on {share} of its texels"
        );
    }
}

/// The test scene after `years` on the processor, with a wind map: a forest with saplings,
/// mature trees of every age and gaps.
fn grown(years: usize) -> Buffers {
    let terrain = example::terrain([250.0, 190.0]).unwrap();
    let mut resources = ResourceData::from_terrain(&terrain, &Site::default()).unwrap();
    let [nx, ny] = resources.cells();
    let wind = (0..nx * ny).map(|k| (k % nx) as f32 / nx as f32).collect();
    resources.wind_map = Some(ScalarField2 {
        nx,
        ny,
        field: wind,
    });
    let buffers = Buffers::new(&resources, &example::ecosystem()).unwrap();
    let mut sim = EcosystemSimulation::new(CpuBackend::new(buffers));
    sim.settings.use_wind = true;
    sim.simulate_year(years).unwrap();
    sim.backend.buffers
}

/// One pass of a backend.
type Step = fn(&mut dyn Backend, &Settings);

/// The settings of the pass tests: year 80, a climate change under way, wind.
fn settings() -> Settings {
    Settings {
        year: 80,
        temp_change: 3.0,
        temp_change_start: 60,
        temp_change_end: 100,
        moist_change: 0.8,
        moist_change_start: 70,
        moist_change_end: 90,
        use_wind: true,
        ..Settings::default()
    }
}

#[test]
fn every_pass_matches_the_processor() {
    let mut start = grown(80);
    start.s_probs.fill(3.0);
    start.seed_count.fill(0.0);
    let Some(mut on_gpu) = gpu(start.clone(), false) else {
        return;
    };
    let mut on_cpu = CpuBackend::new(start.clone());
    let st = settings();
    let passes: [(&str, Step); 6] = [
        ("canopy", |b, st| b.compute_canopy_height(st)),
        ("lif", |b, st| b.compute_lif(st)),
        ("regenLayers", |b, st| b.step_regen_layers(st)),
        ("individuals", |b, st| b.step_individuals(st)),
        ("seeding", |b, st| b.seeding(st)),
        ("seedProb", |b, st| b.compute_seed_prob(st)),
    ];
    for (name, step) in passes {
        on_cpu.load_state(&start).unwrap();
        on_gpu.load_state(&start).unwrap();
        step(&mut on_cpu, &st);
        step(&mut on_gpu, &st);
        on_gpu.sync_end_of_year().unwrap();
        let after = on_cpu.state().unwrap().clone();
        assert!(after != start || name == "canopy", "{name} changed nothing");
        assert_matches(name, &after, on_gpu.state().unwrap());
    }
}

#[test]
fn a_century_gives_the_same_forest() {
    let start = scene([250.0, 190.0]);
    let Some(backend) = gpu(start.clone(), false) else {
        return;
    };
    let mut on_gpu = EcosystemSimulation::new(backend);
    let mut on_cpu = EcosystemSimulation::new(CpuBackend::new(start));
    for _ in 0..5 {
        on_gpu.simulate_year(1).unwrap();
        on_cpu.simulate_year(1).unwrap();
    }
    assert_matches(
        "year 5",
        &on_cpu.backend.buffers,
        on_gpu.backend.state().unwrap(),
    );
    on_gpu.simulate_year(95).unwrap();
    on_cpu.simulate_year(95).unwrap();
    let ecosystem = example::ecosystem();
    let count = |trees: &[arbrume_ecosystem::TreeInfo]| {
        let mut per_species = [0_usize; 3];
        for tree in trees {
            per_species[tree.s] += 1;
        }
        per_species
    };
    let cpu_trees = count(&on_cpu.get_tree_instances(&ecosystem).unwrap());
    let gpu_trees = count(&on_gpu.get_tree_instances(&ecosystem).unwrap());
    println!("processor {cpu_trees:?}, graphics {gpu_trees:?}");
    let (a, b) = (
        on_cpu.backend.buffers.species.clone(),
        on_gpu.backend.state().unwrap().species.clone(),
    );
    let differing = a.iter().zip(&b).filter(|(x, y)| x != y).count();
    println!("{differing} of {} cells hold another species", a.len());
    assert!(
        differing as f64 <= 0.02 * a.len() as f64,
        "{differing} cells differ"
    );
}

#[test]
fn fire_spreads_at_least_as_far_as_on_the_processor() {
    let mut start = grown(80);
    let d = start.dims;
    let row = d.ny2 / 2;
    let flammable = |b: &Buffers, x: i32| decode_burn_flag(b.species[b.cell(x, row)]) == FLAMMABLE;
    let origins: Vec<i32> = (0..d.nx2).filter(|x| flammable(&start, *x)).collect();
    assert!(
        origins.len() > 20,
        "{} flammable cells in the middle row",
        origins.len()
    );
    start.canopy.iter_mut().for_each(|c| c[0] = c[0].max(30.0));
    for x in &origins {
        let cell = start.cell(*x, row);
        start.species[cell] = encode_burn_flag(start.species[cell], BURNING);
    }
    let Some(backend) = gpu(start.clone(), false) else {
        return;
    };
    let mut on_gpu = EcosystemSimulation::new(backend);
    let mut on_cpu = EcosystemSimulation::new(CpuBackend::new(start));
    on_cpu.simulate_fire(2).unwrap();
    on_gpu.simulate_fire(2).unwrap();
    let cpu = on_cpu.backend.buffers.species.clone();
    let gpu = on_gpu.backend.state().unwrap().species.clone();
    let on_fire = |s: u8| matches!(decode_burn_flag(s), BURNING | BURNED);
    for x in &origins {
        let cell = on_cpu.backend.buffers.cell(*x, row);
        assert_eq!(decode_burn_flag(cpu[cell]), BURNED);
        assert_eq!(decode_burn_flag(gpu[cell]), BURNED);
    }
    let cpu_fire = cpu.iter().filter(|s| on_fire(**s)).count();
    let gpu_fire = gpu.iter().filter(|s| on_fire(**s)).count();
    println!("cells burning or burned: processor {cpu_fire}, graphics {gpu_fire}");
    assert!(cpu_fire > origins.len(), "the fire did not spread");
    assert!(
        cpu.iter()
            .zip(&gpu)
            .all(|(c, g)| !on_fire(*c) || on_fire(*g))
    );
}

#[test]
fn pass_times_are_recorded_per_year() {
    let Some(backend) = gpu(scene([250.0, 190.0]), true) else {
        return;
    };
    if !backend.has_timings() {
        println!("skipped: no timestamp queries on this card");
        return;
    }
    let mut sim = EcosystemSimulation::new(backend);
    sim.simulate_year(7).unwrap();
    let history = sim.backend.collect_timings().unwrap();
    assert_eq!(history.len(), 7);
    assert!(
        history.iter().all(|year| year[Pass::Lif as usize] > 0),
        "{history:?}"
    );
    assert_eq!(
        sim.backend.collect_timings().unwrap(),
        Vec::<PassTimes>::new()
    );
}

/// The grids of the example scene over hills of `size` meters.
fn scene(size: [f32; 2]) -> Buffers {
    example::buffers(&example::terrain(size).unwrap()).unwrap()
}
