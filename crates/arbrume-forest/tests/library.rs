//! Variant libraries: sizes of the variants, and species that bear guests.

use arbrume_forest::{
    CoupledSettings, Instance, LibrarySettings, VariantSpec, build_library, grow_coupled,
};
use arbrume_gen::preset;

fn spec(name: &str, age: u16) -> VariantSpec {
    VariantSpec {
        name: name.to_owned(),
        species: preset(name).unwrap(),
        age,
        count: 1,
        seed: 3,
    }
}

#[test]
fn the_roots_do_not_count_in_the_size_of_a_variant() {
    let settings = LibrarySettings {
        quality: 0.3,
        ..LibrarySettings::default()
    };
    let specs = [spec("spruce_like", 12), spec("spruce_like_rooted", 12)];
    let library = build_library(&specs, &settings).unwrap();
    let [bare, rooted] = [&library[0].variants[0], &library[1].variants[0]];
    assert!(rooted.plant.stats.height > bare.plant.stats.height + 0.2);
    let top = bare.plant.stats.bounds.unwrap().max[1];
    // The collar, at the ground, is the first node of the trunk of a plant with roots.
    let graph = &bare.plant.graph;
    let first = graph.positions()[graph.chains()[0].first.index()].y;
    let height = rooted.height + first;
    assert!((height - top).abs() < 0.01, "{height} m, {top} m bare");
    assert!((rooted.crown_radius - bare.crown_radius).abs() < 0.2);
}

#[test]
fn a_rooted_variant_without_foliage_has_a_width() {
    let mut specs = [spec("spruce_like", 12), spec("spruce_like_rooted", 12)];
    for spec in &mut specs {
        spec.species.foliage.enabled = false;
    }
    let library = build_library(&specs, &LibrarySettings::default()).unwrap();
    let [bare, rooted] = [library[0].crown_radius(), library[1].crown_radius()];
    assert!(bare > 0.5);
    assert!((rooted - bare).abs() < 0.2, "{rooted} m, {bare} m bare");
}

#[test]
fn a_textured_library_grows_plants_with_guests() {
    let settings = LibrarySettings {
        quality: 0.3,
        textures: true,
        ..LibrarySettings::default()
    };
    let specs = [VariantSpec {
        count: 2,
        ..spec("excurrent_conifer_broomed", 16)
    }];
    let library = build_library(&specs, &settings).unwrap();
    for variant in &library[0].variants {
        assert_ne!(variant.plant.guests, []);
        let parts = &variant.levels[0].mesh.parts;
        assert_eq!(parts.len(), 4);
        let textured =
            |part: &arbrume_core::mesh::MeshPart| part.material.base_color_texture.is_some();
        assert!(parts.iter().all(textured));
        assert_ne!(parts[1].material, parts[3].material);
    }
}

#[test]
fn trees_grown_in_a_stand_have_their_roots_and_guests() {
    let mut rooted = spec("excurrent_conifer_broomed", 12);
    rooted.species.roots = preset("spruce_like_rooted").unwrap().roots;
    let tree = |x: f32| Instance {
        position: [x, 0.0, 0.0],
        rotation: [0.0, 0.0, 0.0, 1.0],
        scale: 1.0,
        species: 0,
        variant: 0,
        tint: [128; 4],
    };
    let settings = CoupledSettings {
        region: [-1.0, -1.0, 1.0, 1.0],
        tile: 2.0,
        halo: 4.0,
        quality: 0.3,
    };
    let grown = grow_coupled(&[tree(0.0), tree(3.0)], &[rooted], &settings).unwrap();
    assert_eq!(grown.trees.len(), 1);
    let plant = &grown.trees[0].plant;
    let is_root = |flags: &arbrume_core::graph::NodeFlags| flags.is_root();
    assert!(plant.graph.flags().iter().any(is_root));
    assert_ne!(plant.guests, []);
}
