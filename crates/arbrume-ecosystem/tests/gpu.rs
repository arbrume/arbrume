//! The graphics backend against the processor backend, pass by pass and over years.
//!
//! Without a graphics card that can run the passes (a build server), every test here
//! returns early: it prints why and passes.

#![cfg(feature = "gpu")]

mod common;

use arbrume_ecosystem::gpu::{GpuBackend, GpuOptions};
use arbrume_ecosystem::{
    Backend, Buffers, CpuBackend, EcosystemError, EcosystemSimulation, Settings,
};

/// A graphics backend on `buffers`, or `None` without a suitable card.
fn gpu(buffers: Buffers) -> Option<GpuBackend> {
    match GpuBackend::new(buffers, &GpuOptions::default()) {
        Ok(backend) => Some(backend),
        Err(EcosystemError::NoGpu(reason)) => {
            println!("skipped: {reason}");
            None
        }
        Err(error) => panic!("{error}"),
    }
}

/// Largest difference between two grids, and how many texels differ by more than `tol`.
fn compare(a: &[f32], b: &[f32], tol: f32) -> (f32, usize) {
    assert_eq!(a.len(), b.len());
    let diff = |(x, y): (&f32, &f32)| {
        if x.is_nan() && y.is_nan() {
            0.0
        } else {
            (x - y).abs()
        }
    };
    let diffs = a.iter().zip(b).map(diff);
    diffs.fold((0.0_f32, 0), |(max, count), d| {
        (max.max(d), count + usize::from(!(d <= tol)))
    })
}

/// Prints how every grid of `gpu` differs from `cpu`.
fn report(label: &str, cpu: &Buffers, gpu: &Buffers) {
    let flat = |pairs: &[[f32; 2]]| pairs.iter().flatten().copied().collect::<Vec<f32>>();
    println!("{label}");
    let species = cpu
        .species
        .iter()
        .zip(&gpu.species)
        .filter(|(a, b)| a != b)
        .count();
    println!("  species: {species} of {} differ", cpu.species.len());
    let grids: [(&str, &[f32], &[f32]); 7] = [
        ("age", &cpu.age, &gpu.age),
        ("carbonPool", &cpu.carbon_pool, &gpu.carbon_pool),
        ("regenLayers", &cpu.regen_layers, &gpu.regen_layers),
        ("lif", &cpu.lif, &gpu.lif),
        ("sProbs", &cpu.s_probs, &gpu.s_probs),
        ("seedCount", &cpu.seed_count, &gpu.seed_count),
        ("seedHeight", &cpu.seed_height, &gpu.seed_height),
    ];
    for (name, a, b) in grids {
        let (max, count) = compare(a, b, 1e-4);
        println!("  {name}: max {max:e}, {count} of {} beyond 1e-4", a.len());
    }
    let (max, count) = compare(&flat(&cpu.canopy), &flat(&gpu.canopy), 1e-4);
    println!("  canopy: max {max:e}, {count} beyond 1e-4");
    let (max, count) = compare(&flat(&cpu.stamp), &flat(&gpu.stamp), 1e-4);
    println!("  stamp: max {max:e}, {count} beyond 1e-4");
}

#[test]
fn spike_years() {
    let start = common::buffers([250.0, 190.0]);
    let Some(backend) = gpu(start.clone()) else {
        return;
    };
    println!("{}", backend.adapter());
    let mut on_gpu = EcosystemSimulation::new(backend);
    let mut on_cpu = EcosystemSimulation::new(CpuBackend::new(start));
    for year in 0..3 {
        on_gpu.simulate_year(1).unwrap();
        on_cpu.simulate_year(1).unwrap();
        let (c, g) = (
            on_cpu.backend.state().unwrap().clone(),
            on_gpu.backend.state().unwrap().clone(),
        );
        report(&format!("year {year}"), &c, &g);
    }
    let _ = Settings::default();
}
