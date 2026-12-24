//! Guests on the branches of a plant: placement, determinism, meshes, wind and labels.

use arbrume_core::mesh::{PartKind, TreeMesh};
use arbrume_core::species::{Guest, Species};
use arbrume_gen::{
    Budget, GenError, GenParams, Generator, LodOptions, LodSettings, Plant, generate, preset,
};

/// A young broadleaf bearing `count` mistletoes.
fn host(count: u8) -> Species {
    let mut species = preset("broadleaf").unwrap();
    species.guests = vec![Guest {
        species: "mistletoe_like".to_owned(),
        count: [count, count],
        ..Guest::default()
    }];
    species.validate().unwrap();
    species
}

fn params() -> GenParams {
    let mut params = GenParams::new(5, 14).with_quality(0.3);
    params.mesh.wind = true;
    params
}

fn vertices(mesh: &TreeMesh) -> Vec<usize> {
    let parts = mesh.parts.iter();
    parts.map(|part| part.buffers.positions.len()).collect()
}

#[test]
fn guests_add_parts_after_those_of_an_unchanged_host() {
    let mut calm = host(3);
    calm.guests[0].swelling = 0.0;
    let plant = generate(&calm, &params()).unwrap();
    let bare = generate(&preset("broadleaf").unwrap(), &params()).unwrap();
    assert_eq!(bare.guests, []);
    assert_eq!(plant.guests.len(), 3);
    assert_eq!(plant.graph, bare.graph);
    assert_eq!(plant.mesh.parts[..2], bare.mesh.parts[..]);
    let kinds: Vec<PartKind> = plant.mesh.parts.iter().map(|part| part.kind).collect();
    let pair = [PartKind::Bark, PartKind::Leaf];
    assert_eq!(kinds, [pair, pair].concat());
    assert_eq!(generate(&calm, &params()).unwrap(), plant);
}

#[test]
fn a_guest_sits_on_its_branch_and_swells_it() {
    let bare = generate(&preset("broadleaf").unwrap(), &params()).unwrap();
    let plant = generate(&host(1), &params()).unwrap();
    let node = plant.guests[0].node;
    let site = plant.graph.position(node);
    let index = node.index();
    assert!(plant.graph.orders()[index] > 0);
    assert!(plant.graph.radii()[index] > 1.4 * bare.graph.radii()[index]);
    let near = plant.mesh.parts[2..]
        .iter()
        .flat_map(|part| &part.buffers.positions)
        .all(|point| glam::Vec3::from_array(*point).distance(site) < 2.0);
    assert!(near);
}

#[test]
fn a_guest_moves_with_the_point_that_bears_it() {
    let plant = generate(&host(1), &params()).unwrap();
    let guest = &plant.guests[0];
    let table = plant.mesh.wind.as_ref().unwrap();
    let chain = plant.graph.chain_of(guest.node);
    let bark = &plant.mesh.parts[2].buffers;
    assert_eq!(bark.wind.len(), bark.positions.len());
    let first = bark.wind[0];
    assert_eq!(table.branches[first[4] as usize].chain, chain.0);
    let bits = |vertex: &[f32; 6]| vertex.map(f32::to_bits);
    assert!(bark.wind.iter().all(|vertex| bits(vertex) == bits(&first)));
    let leaves = &plant.mesh.parts[3].buffers.wind;
    assert!(leaves.iter().all(|vertex| vertex[..5] == first[..5]));
    assert!(leaves.iter().any(|vertex| vertex[5] > 0.5));
}

#[test]
fn labels_cover_the_parts_of_the_guests() {
    let species = host(3);
    let mut generator = Generator::new();
    let plant = generator.generate(&species, &params()).unwrap();
    let provenance = generator.provenance(&plant, &species).unwrap();
    let covered: Vec<usize> = provenance
        .parts
        .iter()
        .map(|(_, runs)| {
            let mut next = 0;
            for run in runs {
                assert_eq!(run.start, next);
                next += run.len;
            }
            next as usize
        })
        .collect();
    assert_eq!(covered, vertices(&plant.mesh));
}

#[test]
fn every_way_to_mesh_a_plant_has_its_guests() {
    let species = host(2);
    let mut generator = Generator::new();
    let plant = generator.generate(&species, &params()).unwrap();
    let mut again = plant.clone();
    let options = plant.params.mesh;
    generator.remesh(&mut again, &species, &options).unwrap();
    assert_eq!(again, plant);
    let settings = LodSettings {
        lod: LodOptions::default(),
        wind: true,
        ..LodSettings::default()
    };
    for level in generator.lod_chain(&plant, &species, &settings).unwrap() {
        // The thin stems of a guest are left out of the coarse levels, as thin branches are.
        let leaves = level.mesh.parts.iter();
        let leaves = leaves.filter(|part| part.kind == PartKind::Leaf).count();
        assert_eq!(leaves, 2);
    }
    let timeline = generator.timeline(&species, &params()).unwrap();
    let mut last = Plant::default();
    generator.frame(&species, &timeline, 13, &mut last).unwrap();
    assert_eq!(last.mesh, plant.mesh);
    let labels = generator.provenance(&last, &species).unwrap();
    assert_eq!(labels, generator.provenance(&plant, &species).unwrap());
}

#[test]
fn the_last_cycle_of_the_host_does_not_bound_its_guests() {
    let species = host(2);
    let mut generator = Generator::new();
    let plant = generator.generate(&species, &params()).unwrap();
    let mut cut = plant.clone();
    let mut options = plant.params.mesh;
    options.max_cycle = Some(13);
    generator.remesh(&mut cut, &species, &options).unwrap();
    assert_eq!(cut.mesh.parts[2..], plant.mesh.parts[2..]);
    let labels = generator.provenance(&cut, &species).unwrap();
    let whole = generator.provenance(&plant, &species).unwrap();
    assert_eq!(labels.parts[2..], whole.parts[2..]);
}

#[test]
fn the_budget_counts_the_guests() {
    let species = host(3);
    let fine = params().with_quality(1.0);
    let mut generator = Generator::new();
    let full = generator.generate(&species, &fine).unwrap();
    let budget = Budget {
        triangles: Some(full.stats.triangles / 2),
        vertices: None,
    };
    let mut plant = Plant::default();
    generator
        .generate_within(&species, &fine, &budget, &mut plant)
        .unwrap();
    let (left, all) = (plant.stats.triangles, full.stats.triangles);
    assert!(left <= all / 2, "{left} of {all}");
}

#[test]
fn an_unknown_guest_is_an_error() {
    let mut species = host(1);
    species.guests[0].species = "no such preset".to_owned();
    let result = generate(&species, &params());
    assert!(matches!(result, Err(GenError::Species(_))));
}
