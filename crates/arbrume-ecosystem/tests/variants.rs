//! Arbrume variants for the mature trees of a short simulation of the example scene.

use std::path::Path;

use arbrume_ecosystem::variants::{GroupSettings, grouped_forest};
use arbrume_ecosystem::{CpuBackend, EcosystemSimulation, example};

#[test]
fn every_tree_gets_a_variant_of_its_group_at_its_height() {
    let terrain = example::terrain([80.0, 60.0]).unwrap();
    let ecosystem = example::ecosystem();
    let mut sim = EcosystemSimulation::new(CpuBackend::new(example::buffers(&terrain).unwrap()));
    sim.simulate_year(60).unwrap();
    let trees = sim.get_tree_instances(&ecosystem).unwrap();
    assert!(trees.len() > 100, "{} trees", trees.len());
    let mut settings = GroupSettings {
        age_bands: 2,
        vigor_bands: 1,
        variants: 2,
        stand_radius: 3.0,
        max_age: 30,
        ..GroupSettings::default()
    };
    settings.library.quality = 0.3;
    settings.library.lod.lod.levels = 1;
    let grouped = grouped_forest(&trees, &ecosystem, &terrain, Path::new("."), &settings).unwrap();
    let forest = &grouped.forest;
    assert_eq!(forest.instances.len(), trees.len());
    assert!(grouped.unique_meshes() <= ecosystem.size() * 2 * 2);
    assert!(
        grouped.stand_trees > grouped.unique_meshes(),
        "the stands hold neighbours"
    );
    for (tree, instance) in trees.iter().zip(&forest.instances) {
        let group = &grouped.groups[usize::from(instance.species)];
        assert_eq!(group.species, tree.s);
        let variant =
            &forest.library[usize::from(instance.species)].variants[usize::from(instance.variant)];
        let height = f64::from(instance.scale * variant.height);
        assert!(
            (height - tree.h).abs() < 1e-3 * tree.h.max(1.0),
            "{height} for {}",
            tree.h
        );
    }
    let conifer: Vec<_> = grouped
        .groups
        .iter()
        .enumerate()
        .filter(|(_, g)| g.species == 1)
        .collect();
    if let [(low, _), (high, _), ..] = conifer.as_slice() {
        let mean = |g: usize| {
            let variants = &forest.library[g].variants;
            variants.iter().map(|v| v.height).sum::<f32>() / variants.len() as f32
        };
        assert!(mean(*low) < mean(*high), "taller band, taller variants");
    }
    let again = grouped_forest(&trees, &ecosystem, &terrain, Path::new("."), &settings).unwrap();
    assert_eq!(again.forest.instances, forest.instances);
}
