//! Physical sense of a grown forest: meters, trees per hectare, and Arbrume trees at the
//! size they are drawn.

use std::collections::HashSet;
use std::path::Path;

use arbrume_ecosystem::variants::{GroupSettings, grouped_forest};
use arbrume_ecosystem::{CpuBackend, EcosystemSimulation, example};

/// Trees per hectare at one tree per 2 m cell, the most the simulation holds (upstream
/// paper, section 4: about 2500 per hectare in mature temperate forests).
const MOST_PER_HECTARE: f64 = 2500.0;

#[test]
fn a_grown_forest_has_physical_sizes() {
    let size = [120.0_f32, 80.0];
    let terrain = example::terrain(size).unwrap();
    let ecosystem = example::ecosystem();
    let buffers = example::buffers(&terrain).unwrap();
    assert_eq!(
        [buffers.dims.nx2 * 2, buffers.dims.ny2 * 2],
        [120, 80],
        "the grid covers the terrain in 2 m cells"
    );
    let mut sim = EcosystemSimulation::new(CpuBackend::new(buffers));
    sim.simulate_year(80).unwrap();
    let trees = sim.get_tree_instances(&ecosystem).unwrap();

    let hectares = f64::from(size[0] * size[1]) / 10_000.0;
    let per_hectare = trees.len() as f64 / hectares;
    assert!(
        per_hectare > 0.0 && per_hectare <= MOST_PER_HECTARE,
        "{per_hectare} trees/ha"
    );
    let cells: HashSet<(i32, i32)> = trees.iter().map(|t| (t.cx, t.cy)).collect();
    assert_eq!(cells.len(), trees.len(), "one mature tree per cell");
    for tree in &trees {
        let plant = &ecosystem.plants[tree.s];
        assert!(tree.h >= 0.0 && tree.h <= plant.hmax, "{tree:?}");
        let inside = (0.0..f64::from(size[0])).contains(&tree.x)
            && (0.0..f64::from(size[1])).contains(&tree.y);
        assert!(inside, "{tree:?} outside the terrain");
    }

    let mut settings = GroupSettings {
        variants: 1,
        stand_radius: 2.0,
        max_age: 60,
        ..GroupSettings::default()
    };
    settings.library.quality = 0.3;
    settings.library.lod.lod.levels = 1;
    settings.library.textures = false;
    let grouped = grouped_forest(&trees, &ecosystem, &terrain, Path::new("."), &settings).unwrap();
    let forest = &grouped.forest;
    let mut scales: Vec<f32> = Vec::new();
    for (tree, instance) in trees.iter().zip(&forest.instances) {
        let variant =
            &forest.library[usize::from(instance.species)].variants[usize::from(instance.variant)];
        let top = grouped.curves[tree.s].iter().copied().fold(0.0, f32::max);
        assert!(
            variant.crown_radius > 0.0 && variant.crown_radius <= variant.height,
            "{} m crown, {} m tall",
            variant.crown_radius,
            variant.height
        );
        let [x, y, z] = instance.position;
        assert!(
            (y - terrain.height(x, z)).abs() < 1e-3,
            "a tree off the ground"
        );
        if (tree.h as f32) <= top {
            scales.push(instance.scale);
        }
    }
    scales.sort_by(f32::total_cmp);
    let median = scales[scales.len() / 2];
    assert!(
        (0.8..=1.25).contains(&median),
        "a tree is drawn at {median} times the size it was grown at"
    );
}
