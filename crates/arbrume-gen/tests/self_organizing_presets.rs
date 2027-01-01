//! The genus presets grown in the self-organizing mode, as a caller does with the
//! override `growth.mode = "self_organizing"`, are about as dense, tall and wide as the
//! same presets grown parametrically at the middle of their age range.

use arbrume_core::graph::{OrganKind, PlantGraph};
use arbrume_core::species::{GrowthMode, Sensing, Species};
use arbrume_grow::{GrowParams, grow};

/// The presets whose `[growth.self_organization]` is tuned against their parametric
/// growth.
const TUNED: [&str; 28] = [
    "acacia_like",
    "ascending_spruce_like",
    "bamboo_like",
    "birch_clump_like",
    "birch_like",
    "broadleaf",
    "conifer",
    "crab_apple_like",
    "cypress_like",
    "fern_like",
    "larch_like",
    "low_forked_maple_like",
    "maple_like",
    "maple_like_rooted",
    "oak_like",
    "oak_like_rooted",
    "old_oak_like",
    "palm_like",
    "pine_like",
    "poplar_like",
    "sapling",
    "shrub",
    "skirted_spruce_like",
    "spreading_shrub",
    "spruce_like",
    "spruce_like_rooted",
    "upright_shrub",
    "willow_like",
];

/// Leaf sites of the live nodes, height and largest horizontal extent of `graph`.
fn measure(graph: &PlantGraph) -> [f32; 3] {
    let leaves = graph
        .organs()
        .iter()
        .filter(|site| site.kind == OrganKind::Leaf && !graph.is_shed(site.node))
        .count();
    let (mut low, mut high) = (glam::Vec3::splat(f32::MAX), glam::Vec3::splat(f32::MIN));
    for (index, position) in graph.positions().iter().enumerate() {
        if !graph.is_shed(arbrume_core::graph::NodeId(index as u32)) {
            low = low.min(*position);
            high = high.max(*position);
        }
    }
    let extent = high - low;
    [leaves as f32, high.y, extent.x.max(extent.z)]
}

#[test]
fn tuned_presets_grow_alike_in_both_modes() {
    for name in TUNED {
        let parametric: Species = arbrume_gen::preset(name).unwrap();
        let mut adaptive = parametric.clone();
        adaptive.growth.mode = GrowthMode::SelfOrganizing;
        let [low, high] = parametric.variation.age;
        let mut ratios = [0.0_f32; 3];
        for seed in 1..=2 {
            let params = GrowParams {
                seed,
                age: u16::midpoint(low, high),
                scale: 1.0,
            };
            let a = measure(&grow(&parametric, &params));
            let b = measure(&grow(&adaptive, &params));
            for (ratio, (a, b)) in ratios.iter_mut().zip(a.iter().zip(b)) {
                *ratio += 0.5 * b / a;
            }
        }
        let [leaves, height, width] = ratios;
        assert!(
            (0.75..1.35).contains(&leaves),
            "{name}: leaf sites x{leaves}"
        );
        assert!((0.8..1.3).contains(&height), "{name}: height x{height}");
        assert!((0.8..1.25).contains(&width), "{name}: width x{width}");
    }
}

/// A conifer with a short last internode needs more markers in its default envelope
/// than the limit allows; spread apart, they still reach its buds and it grows full size.
#[test]
fn a_conifer_sensing_markers_grows_as_tall_as_its_parametric_twin() {
    let parametric: Species = arbrume_gen::preset("spruce_like").unwrap();
    let mut adaptive = parametric.clone();
    adaptive.growth.mode = GrowthMode::SelfOrganizing;
    adaptive.growth.self_organization.sensing = Sensing::Markers;
    let [low, high] = parametric.variation.age;
    let params = GrowParams {
        seed: 1,
        age: u16::midpoint(low, high),
        scale: 1.0,
    };
    let [_, a, _] = measure(&grow(&parametric, &params));
    let [leaves, b, _] = measure(&grow(&adaptive, &params));
    assert!((0.8..1.3).contains(&(b / a)), "height x{}", b / a);
    assert!(leaves > 1000.0, "{leaves} leaf sites");
}
