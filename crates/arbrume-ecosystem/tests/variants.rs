//! Arbrume variants for the mature trees of a short simulation of the example scene.

use std::path::Path;

use arbrume_ecosystem::saplings::{SaplingSettings, instantiate_saplings};
use arbrume_ecosystem::variants::{GroupSettings, grouped_forest};
use arbrume_ecosystem::young::SaplingGrowth;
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

#[test]
fn young_plants_join_the_forest_at_their_height() {
    let terrain = example::terrain([60.0, 60.0]).unwrap();
    let ecosystem = example::ecosystem();
    let mut sim = EcosystemSimulation::new(CpuBackend::new(example::buffers(&terrain).unwrap()));
    sim.simulate_year(30).unwrap();
    let trees = sim.get_tree_instances(&ecosystem).unwrap();
    let mut settings = GroupSettings {
        age_bands: 1,
        vigor_bands: 1,
        variants: 1,
        stand_radius: 2.0,
        max_age: 30,
        ..GroupSettings::default()
    };
    settings.library.quality = 0.3;
    settings.library.lod.lod.levels = 1;
    let mut grouped =
        grouped_forest(&trees, &ecosystem, &terrain, Path::new("."), &settings).unwrap();
    let saplings = SaplingSettings::default();
    let plants = instantiate_saplings(&sim.backend.buffers, &ecosystem, 4.0, &saplings);
    assert!(!plants.is_empty(), "no young plant after 30 years");
    let growth = SaplingGrowth {
        saplings,
        limit: 4.0,
        light_bands: 2,
        variants: 2,
        seed: 1,
        library: settings.library,
    };
    let mature_groups = grouped.forest.library.len();
    grouped
        .add_saplings(&plants, &ecosystem, &terrain, &growth)
        .unwrap();
    let forest = &grouped.forest;
    assert_eq!(forest.instances.len(), trees.len() + plants.len());
    assert_eq!(forest.library.len(), mature_groups + grouped.sapling_groups);
    let most = ecosystem.size() * saplings.height_bands * growth.light_bands;
    assert!(grouped.sapling_groups <= most);
    assert_eq!(grouped.sapling_light.len(), grouped.sapling_groups);
    assert!(
        grouped
            .sapling_light
            .iter()
            .flatten()
            .all(|l| (0.0..=1.0).contains(l))
    );
    let young = &forest.specs[mature_groups..];
    let mut seeds: Vec<u64> = young.iter().map(|spec| spec.seed).collect();
    seeds.sort_unstable();
    seeds.dedup();
    assert_eq!(seeds.len(), young.len(), "two groups share a seed");
    let step = (4.0 - saplings.min_height) / saplings.height_bands as f64;
    for (g, light) in grouped.sapling_light.iter().enumerate() {
        let group = &forest.library[mature_groups + g];
        let band = young[g].name.split("_young").nth(1).unwrap()[..1].parse::<f64>();
        let bottom = saplings.min_height + band.unwrap() * step;
        let short = group.variants.iter().any(|v| f64::from(v.height) < bottom);
        assert!(
            light.is_none() || !short,
            "{} stops under {bottom} m",
            group.name
        );
    }
    assert_eq!(forest.specs.len(), forest.library.len());
    assert_eq!(forest.placement.species.len(), forest.library.len());
    for (plant, instance) in plants.iter().zip(&forest.instances[trees.len()..]) {
        let group = usize::from(instance.species);
        assert!(group >= mature_groups);
        let variant = &forest.library[group].variants[usize::from(instance.variant)];
        assert!((instance.scale * variant.height - plant.height).abs() < 1e-3);
    }
}
