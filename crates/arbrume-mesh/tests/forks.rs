//! Bark of axes that continue their parent at the same order: relays and stems of a fork.

use arbrume_core::graph::{ChainId, ChainKind, Metamer, NodeId, PlantGraph};
use arbrume_core::mesh::{MeshBuffers, PartKind};
use arbrume_core::species::Species;
use arbrume_mesh::{Junctions, MeshOptions, mesh_provenance, mesh_tree};
use glam::Vec3;

const TRUNK: f32 = 0.3;

/// Adds a straight axis of four internodes of 0.5 m to `attach`; returns its last node.
fn axis(
    graph: &mut PlantGraph,
    attach: NodeId,
    kind: ChainKind,
    direction: Vec3,
    radius: f32,
) -> NodeId {
    let origin = graph.position(attach);
    let metamer = |k: u8| Metamer::new(origin + direction * 0.5 * f32::from(k), radius, 0);
    let mut last = graph.add_chain(attach, kind, metamer(1));
    let chain = graph.chain_of(last);
    for k in 2..=4 {
        last = graph.extend_chain(chain, metamer(k));
    }
    last
}

/// A vertical trunk of radius [`TRUNK`] and its top node.
fn trunk() -> (PlantGraph, NodeId) {
    let mut graph = PlantGraph::default();
    let first = graph.add_root_chain(Vec3::ZERO, Metamer::new(Vec3::Y, TRUNK, 0));
    let top = graph.extend_chain(graph.chain_of(first), Metamer::new(Vec3::Y * 2.0, TRUNK, 0));
    (graph, top)
}

fn bark(graph: &PlantGraph, species: &Species, options: &MeshOptions) -> MeshBuffers {
    let mesh = mesh_tree(graph, species, options).unwrap();
    let mut parts = mesh.parts.into_iter();
    parts
        .find(|part| part.kind == PartKind::Bark)
        .unwrap()
        .buffers
}

/// Bark vertices of `chain`.
fn vertices(
    graph: &PlantGraph,
    species: &Species,
    options: &MeshOptions,
    chain: ChainId,
) -> Vec<usize> {
    let provenance = mesh_provenance(graph, species, options).unwrap();
    let mut parts = provenance.parts.iter();
    let (_, runs) = parts.find(|(kind, _)| *kind == PartKind::Bark).unwrap();
    runs.iter()
        .filter(|run| run.instance == chain.0)
        .flat_map(|run| run.start as usize..(run.start + run.len) as usize)
        .collect()
}

/// Direction of a stem leaving the trunk, 37 degrees from the vertical.
const SIDE: Vec3 = Vec3::new(0.6, 0.8, 0.0);

/// Largest distance to the axis of a relay along [`SIDE`] on a trunk that goes on, over its vertices between the
/// arc lengths `from` and `to`.
fn width(options: &MeshOptions, from: f32, to: f32) -> f32 {
    let species = Species::from_toml_str("[geometry]\ncollar_length = 12.0").unwrap();
    let (mut graph, top) = trunk();
    graph.extend_chain(graph.chain_of(top), Metamer::new(Vec3::Y * 3.0, TRUNK, 0));
    let end = axis(&mut graph, top, ChainKind::Relay, SIDE, 0.2);
    let buffers = bark(&graph, &species, options);
    vertices(&graph, &species, options, graph.chain_of(end))
        .into_iter()
        .map(|i| Vec3::from(buffers.positions[i]) - graph.position(top))
        .filter(|offset| (from..to).contains(&offset.dot(SIDE)))
        .map(|offset| offset.reject_from(SIDE).length())
        .fold(0.0, f32::max)
}

#[test]
fn a_relay_starts_as_wide_as_its_parent_except_with_stitched_junctions() {
    let tier_a = MeshOptions::default();
    let base = 0.8_f32.mul_add(TRUNK - 0.2, 0.2);
    assert!((width(&tier_a, -0.01, 0.01) - base).abs() < 1e-4);
    assert!(width(&tier_a, 1.0, 1.4) > 0.205);
    let tier_b = MeshOptions {
        junctions: Junctions::TierB,
        ..tier_a
    };
    let plain = width(&tier_b, 1.0, 2.1);
    assert!((plain - 0.2).abs() < 1e-3, "{plain}");
}

#[test]
fn the_base_of_a_relay_at_the_end_of_its_parent_stays_inside_the_cap() {
    let (species, options) = (Species::default(), MeshOptions::default());
    for (radius, along) in [(0.03_f32, 0.9_f32), (0.03, 0.6), (0.1, 0.35)] {
        let (mut graph, top) = trunk();
        let direction = Vec3::new((1.0 - along * along).sqrt(), along, 0.0);
        let end = axis(&mut graph, top, ChainKind::Relay, direction, radius);
        let buffers = bark(&graph, &species, &options);
        let base: Vec<Vec3> = vertices(&graph, &species, &options, graph.chain_of(end))
            .into_iter()
            .map(|i| Vec3::from(buffers.positions[i]) - graph.position(top))
            .filter(|offset| offset.dot(direction).abs() < 1e-3)
            .collect();
        assert!(base.iter().any(|p| p.length() > 1.05 * radius));
        for p in base {
            let cone = 0.5 * (TRUNK - p.reject_from(Vec3::Y).length());
            assert!(p.y < cone + 1e-4, "radius {radius} along {along}: {p}");
        }
    }
}

#[test]
fn a_relay_without_width_gives_a_finite_mesh() {
    for radius in [0.0, 1e-7, 1e-6] {
        let (mut graph, top) = trunk();
        axis(&mut graph, top, ChainKind::Relay, Vec3::Y, radius);
        let buffers = bark(&graph, &Species::default(), &MeshOptions::default());
        let all = buffers.positions.iter().chain(&buffers.normals).flatten();
        assert!(all.copied().all(f32::is_finite), "radius {radius}");
        let mut sides = buffers.positions.iter().flat_map(|p| [p[0], p[2]]);
        assert!(sides.all(|x| x.abs() < 0.5), "radius {radius}");
    }
}

#[test]
fn relays_share_the_shade_of_the_axis_they_continue() {
    let species = Species::from_toml_str("[bark]\ncolor_variation = 0.5").unwrap();
    let options = MeshOptions::default();
    let (mut graph, top) = trunk();
    let first = axis(&mut graph, top, ChainKind::Relay, SIDE, 0.2);
    let second = axis(&mut graph, first, ChainKind::Relay, Vec3::Y, 0.15);
    let stem = axis(&mut graph, top, ChainKind::Relay, Vec3::Y, 0.2);
    let lateral = axis(&mut graph, top, ChainKind::Lateral, Vec3::X, 0.1);
    let buffers = bark(&graph, &species, &options);
    let color = |node: NodeId| {
        let of_chain = vertices(&graph, &species, &options, graph.chain_of(node));
        buffers.colors[of_chain[0]]
    };
    for relay in [first, second, stem] {
        assert_eq!(color(relay), color(top));
    }
    assert_ne!(color(lateral), color(top));
}
