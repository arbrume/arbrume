//! The flowers of the presets and of small made-up species: geometry, colours, labels, wind
//! and levels of detail.

use arbrume_core::graph::OrganKind;
use arbrume_core::mesh::{MeshPart, PartKind, SemanticClass, TreeMesh};
use arbrume_core::species::{FlowerPlace, Flowers, Guest, Species};
use arbrume_gen::{
    GenParams, Generator, LodSettings, Plant, TextureCache, TextureOptions, generate, preset,
    presets,
};
use arbrume_mesh::{LodOptions, MeshOptions, mesh_counts, mesh_provenance, mesh_tree};
use glam::{Vec3, Vec4};
use std::sync::Arc;

/// Heads of every arrangement.
const HEADS: [&str; 5] = [
    "kind = \"single\", length = 0.02, bend_deg = 40.0",
    "kind = \"raceme\", count = 14, length = 0.1, droop = 0.8, one_sided = 0.6",
    "kind = \"umbel\", count = 7, branches = 5, pedicel_length = 0.03",
    "kind = \"umbel\", count = 9, pedicel_length = 0.02, droop = 1.0",
    "kind = \"panicle\", count = 4, branches = 9, per_node = 3, length = 0.1, droop = 0.2",
];

/// Flowers of every kind, shape and faded form.
const FLOWERS: [&str; 7] = [
    "petals = 5, shape = \"split\", center = { stamens = 9 }, faded = \"pod\"",
    "petals = 24, layers = 3, shape = \"strap\", width_ratio = 0.2, faded = \"clock\"",
    "petals = 1, shape = \"pointed\", cup = 1.0, opening_deg = 0.0, sepals = 0",
    "kind = \"bell\", petals = 6, curvature_deg = 90.0",
    "kind = \"spikelet\", awns = { count = 3, bend_deg = 40.0 }",
    "kind = \"spikelet\", awns = { count = 1, length = 0.1, width = 0.01, feathery = true }",
    "kind = \"tuft\", petals = 20, opening_deg = 120.0, width_ratio = 0.5",
];

fn species(head: &str, flower: &str) -> Species {
    let text = format!(
        "[growth]\nstems = 4\nstem_spread = 0.05\naxis_length = 0.3\nshoot_length = 0.4\n\
         branch_probability = 0.0\n\
         [flowers]\nbuds = 0.2\nfaded = 0.3\ninflorescence = {{ {head} }}\n\
         flower = {{ {flower} }}\n"
    );
    Species::from_toml_str(&text).unwrap()
}

fn flowers(mesh: &TreeMesh) -> &MeshPart {
    mesh.parts.iter().find(|part| part.is_flowers()).unwrap()
}

fn check_part(part: &MeshPart, name: &str) {
    let buffers = &part.buffers;
    let count = buffers.positions.len();
    assert_eq!(part.kind, PartKind::Leaf);
    assert_eq!(
        [
            buffers.normals.len(),
            buffers.uvs.len(),
            buffers.colors.len()
        ],
        [count; 3]
    );
    assert_eq!(buffers.wind.len(), count, "{name}");
    let unit = |v: &f32| (0.0..=1.0).contains(v);
    assert!(buffers.colors.iter().flatten().all(unit), "{name}");
    assert!(buffers.uvs.iter().flatten().all(unit), "{name}");
    assert!(part.material.base_color.iter().all(unit), "{name}");
    let finite = |v: &f32| v.is_finite();
    assert!(buffers.positions.iter().flatten().all(finite), "{name}");
    for normal in &buffers.normals {
        assert!((Vec3::from(*normal).length() - 1.0).abs() < 1e-3, "{name}");
    }
    let mut used = vec![false; count];
    for face in buffers.indices.as_chunks::<3>().0 {
        let [a, b, c] = face.map(|i| Vec3::from(buffers.positions[i as usize]));
        assert!(a != b && b != c && a != c, "{name}: repeated corner");
        for &i in face {
            used[i as usize] = true;
        }
    }
    assert!(used.iter().all(|&u| u), "{name}: unused vertex");
}

#[test]
fn every_head_of_every_flower_is_well_formed_at_every_level() {
    for head in HEADS {
        for flower in FLOWERS {
            let species = species(head, flower);
            let name = format!("{head} / {flower}");
            let plant = generate(&species, &GenParams::new(5, 2)).unwrap();
            let mut before = usize::MAX;
            for quality in [2.0, 1.0, 0.5, 0.25, 0.1, 0.02] {
                let options = MeshOptions {
                    wind: true,
                    ..MeshOptions::with_quality(quality)
                };
                let mesh = mesh_tree(&plant.graph, &species, &options).unwrap();
                let part = flowers(&mesh);
                check_part(part, &name);
                let counts = mesh_counts(&plant.graph, &species, &options).unwrap();
                assert_eq!(counts.flower_vertices, part.buffers.positions.len());
                assert_eq!(counts.flower_triangles, part.buffers.triangle_count());
                assert_eq!(counts.triangles(), mesh.triangle_count());
                let limit = before.saturating_add(before / 10);
                assert!(counts.flower_triangles <= limit, "{name} at {quality}");
                before = counts.flower_triangles;
            }
        }
    }
}

#[test]
fn a_plant_without_the_table_is_the_same_plant_without_its_flowers() {
    let with = preset("bluebell_like").unwrap();
    let without = Species {
        flowers: None,
        ..with.clone()
    };
    let params = GenParams::new(9, 2);
    let (a, b) = (
        generate(&with, &params).unwrap(),
        generate(&without, &params).unwrap(),
    );
    assert_eq!(a.graph.positions(), b.graph.positions());
    assert_eq!(a.mesh.parts[..2], b.mesh.parts[..]);
    let sites = a.graph.organs().iter();
    let sites = sites.filter(|site| site.kind == OrganKind::Flower).count();
    assert!(sites > 0);
    assert_eq!(a.graph.organs().len() - sites, b.graph.organs().len());
}

#[test]
fn flowers_in_the_axils_stand_with_the_leaves() {
    let mut species = preset("shrub").unwrap();
    let mut flowers = Flowers {
        place: FlowerPlace::Leaves,
        ..Flowers::default()
    };
    let mut sites = |share: f32| {
        flowers.share = share;
        species.flowers = Some(flowers.clone());
        let plant = generate(&species, &GenParams::new(3, 5)).unwrap();
        let organs = plant.graph.organs().to_vec();
        organs
            .into_iter()
            .partition::<Vec<_>, _>(|site| site.kind == OrganKind::Flower)
    };
    let (all, foliage) = sites(1.0);
    assert!(foliage.len() > 100, "{} leaves", foliage.len());
    assert_eq!(all.len(), foliage.len());
    for (flower, leaf) in all.iter().zip(&foliage) {
        assert_eq!((flower.node, flower.direction), (leaf.node, leaf.direction));
    }
    let (some, same) = sites(0.3);
    assert_eq!(same, foliage);
    let share = some.len() as f32 / foliage.len() as f32;
    assert!((share - 0.3).abs() < 0.1, "{share}");
}

#[test]
fn a_mesh_without_leaves_has_no_flowers() {
    let species = preset("bluebell_like").unwrap();
    let plant = grown(&species);
    let options = MeshOptions {
        leaf_fraction: 0.0,
        ..MeshOptions::default()
    };
    let mesh = mesh_tree(&plant.graph, &species, &options).unwrap();
    let kinds: Vec<PartKind> = mesh.parts.iter().map(|part| part.kind).collect();
    assert_eq!(kinds, [PartKind::Bark]);
}

#[test]
fn a_flower_is_the_same_in_every_frame() {
    let mut species = preset("sapling").unwrap();
    species.flowers = Some(Flowers::default());
    let mut generator = Generator::new();
    let timeline = generator.timeline(&species, &GenParams::new(3, 6)).unwrap();
    let last = timeline.record.at_cycle(&species, 1.0, 5);
    assert!(last.organs().len() < timeline.record.graph.organs().len());
    // The same flowers on the grown graph and on the record, which has more leaf sites.
    let part = |graph| {
        let mesh = mesh_tree(graph, &species, &MeshOptions::default()).unwrap();
        flowers(&mesh).buffers.clone()
    };
    assert_eq!(part(&last), part(&timeline.record.graph));
}

#[test]
fn guests_keep_their_flowers_apart_from_their_leaves() {
    let mut species = preset("broadleaf").unwrap();
    species.guests = vec![Guest {
        species: "heather_like".to_owned(),
        count: [2, 2],
        ..Guest::default()
    }];
    let mut generator = Generator::new();
    let params = GenParams::new(5, 10).with_quality(0.3);
    let plant = generator.generate(&species, &params).unwrap();
    let flowering: Vec<bool> = plant.mesh.parts.iter().map(MeshPart::is_flowers).collect();
    assert_eq!(flowering, [false, false, false, false, true]);
    let labels = generator.provenance(&plant, &species).unwrap();
    assert_eq!(labels.parts.len(), 5);
    for ((_, runs), part) in labels.parts.iter().zip(&plant.mesh.parts) {
        let covered: u32 = runs.iter().map(|run| run.len).sum();
        assert_eq!(covered as usize, part.buffers.positions.len());
    }
}

#[test]
fn every_inflorescence_has_its_own_label() {
    for name in ["cow_parsley_like", "reed_like"] {
        let species = preset(name).unwrap();
        let plant = generate(&species, &GenParams::new(4, 2)).unwrap();
        let options = MeshOptions::with_quality(0.6);
        let mesh = mesh_tree(&plant.graph, &species, &options).unwrap();
        let labels = mesh_provenance(&plant.graph, &species, &options).unwrap();
        assert_eq!(labels.parts.len(), mesh.parts.len());
        let (kind, runs) = labels.parts.last().unwrap();
        assert_eq!(*kind, PartKind::Leaf);
        let mut end = 0;
        for run in runs {
            assert_eq!((run.start, run.class), (end, SemanticClass::Flower));
            let site = &plant.graph.organs()[run.instance as usize];
            assert_eq!(site.kind, OrganKind::Flower);
            end += run.len;
        }
        assert_eq!(end as usize, flowers(&mesh).buffers.positions.len());
    }
}

/// Lowest and highest corner of the flowers of `mesh`.
fn bounds(mesh: &TreeMesh) -> [Vec3; 2] {
    let points = flowers(mesh).buffers.positions.iter();
    points.fold([Vec3::INFINITY, Vec3::NEG_INFINITY], |[low, high], &p| {
        [low.min(p.into()), high.max(p.into())]
    })
}

/// Mean colour of the surface of the flowers of `mesh`.
fn mean_color(mesh: &TreeMesh) -> Vec3 {
    let part = flowers(mesh);
    let buffers = &part.buffers;
    let (mut sum, mut total) = (Vec3::ZERO, 0.0);
    for face in buffers.indices.as_chunks::<3>().0 {
        let corners = face.map(|i| Vec3::from(buffers.positions[i as usize]));
        let area = (corners[1] - corners[0])
            .cross(corners[2] - corners[0])
            .length();
        for &i in face {
            sum += area / 3.0 * Vec4::from(buffers.colors[i as usize]).truncate();
        }
        total += area;
    }
    sum / total * Vec4::from(part.material.base_color).truncate()
}

fn flowering() -> Vec<(&'static str, Species)> {
    let all = presets()
        .iter()
        .map(|(name, _)| (*name, preset(name).unwrap()));
    all.filter(|(_, species)| species.flowers.is_some())
        .collect()
}

fn grown(species: &Species) -> Plant {
    generate(species, &GenParams::new(3, 2)).unwrap()
}

#[test]
fn levels_keep_the_extent_and_the_colour_of_the_flowers() {
    let flowering = flowering();
    assert!(flowering.len() >= 20);
    for (name, species) in flowering {
        assert!(species.variation.weight == 0.0, "{name}");
        let plant = grown(&species);
        let settings = LodSettings {
            lod: LodOptions {
                levels: 4,
                triangle_ratio: 0.3,
                ..LodOptions::default()
            },
            ..LodSettings::default()
        };
        let levels = Generator::new()
            .lod_chain(&plant, &species, &settings)
            .unwrap();
        let [low, high] = bounds(&levels[0].mesh);
        let size = (high - low).max_element();
        let color = mean_color(&levels[0].mesh);
        for (k, level) in levels[1..3].iter().enumerate() {
            let [l, h] = bounds(&level.mesh);
            let off = (l - low).abs().max((h - high).abs()).max_element();
            // The bristles of the spikes shorten the most.
            let most = if name == "wild_barley_like" {
                0.28
            } else {
                0.22
            };
            assert!(off < most * size, "{name} level {}: off by {off} m", k + 1);
            let change = (mean_color(&level.mesh) - color).abs().max_element();
            // Yellow heads and grey clocks do not thin out alike.
            let most = if name == "dandelion_like" { 0.36 } else { 0.18 };
            assert!(change < most, "{name} level {}: colour {change}", k + 1);
        }
    }
}

#[test]
fn flowers_are_textured_apart_from_the_leaves() {
    let cache = Arc::new(TextureCache::new(TextureOptions {
        seed: 0,
        max_resolution: 64,
    }));
    let mut generator = Generator::new();
    generator.set_textures(Some(cache));
    let species = preset("poppy_like").unwrap();
    let plain = generate(&species, &GenParams::new(2, 2)).unwrap();
    let plant = generator.generate(&species, &GenParams::new(2, 2)).unwrap();
    let [leaf, flower] = [1, 2].map(|index| &plant.mesh.parts[index]);
    assert!(flower.is_flowers() && !leaf.is_flowers());
    assert_ne!(
        flower.material.base_color_texture,
        leaf.material.base_color_texture
    );
    assert!(flower.material.normal_texture.is_some());
    assert_eq!(flower.material.alpha_cutoff, Some(0.5));
    let untextured = flowers(&plain.mesh);
    assert_eq!(flower.buffers.uvs, untextured.buffers.uvs);
    assert!(flower.material.base_color[0] >= untextured.material.base_color[0]);
}
