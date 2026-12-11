//! The processor backend over decades of the test scene.

use arbrume_ecosystem::{Buffers, CpuBackend, EcosystemSimulation, example};

/// The grids of the example scene over hills of `size` meters.
fn scene(size: [f32; 2]) -> Buffers {
    example::buffers(&example::terrain(size).unwrap()).unwrap()
}

#[test]
fn a_forest_grows_and_species_stay_within_their_height() {
    let ecosystem = example::ecosystem();
    let mut sim = EcosystemSimulation::new(CpuBackend::new(scene([250.0, 190.0])));
    sim.simulate_year(120).unwrap();
    let trees = sim.get_tree_instances(&ecosystem).unwrap();
    let mut per_species = [0; 3];
    for tree in &trees {
        per_species[tree.s] += 1;
        assert!(tree.h <= ecosystem.plants[tree.s].hmax, "{tree:?}");
        assert!(tree.dbh.is_finite() && tree.dbh >= 0.0, "{tree:?}");
    }
    println!("{} trees, per species {per_species:?}", trees.len());
    assert!(trees.len() > 500, "{} trees", trees.len());
    assert!(
        per_species.iter().all(|count| *count > 0),
        "{per_species:?}"
    );
    assert_eq!(sim.get_nb_trees().unwrap(), trees.len());
}

#[test]
fn the_result_does_not_depend_on_the_thread_count() {
    let run = |threads: usize| {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .unwrap();
        pool.install(|| {
            let backend = CpuBackend::new(scene([130.0, 90.0]));
            let mut sim = EcosystemSimulation::new(backend);
            sim.simulate_year(40).unwrap();
            sim.backend.buffers
        })
    };
    assert_eq!(run(1), run(4));
}
