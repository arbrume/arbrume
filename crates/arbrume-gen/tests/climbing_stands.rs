//! Climbers in a stand: they grow on the wood of the other plants, held at the gap
//! from the bark, the same on any number of threads and in any order of the entries.

use arbrume_core::graph::PlantGraph;
use arbrume_gen::{GenParams, Generator, preset};
use arbrume_grow::{GrowParams, Standing, Surroundings, Tubes, grow_together};
use glam::Vec3;

fn params(seed: u64, age: u16) -> GrowParams {
    GrowParams {
        seed,
        age,
        scale: 1.0,
    }
}

/// An oak of age `oak_age` and a climber of age `age` planted at `at` from its trunk,
/// grown together.
fn on_oak(climber: &str, oak_age: u16, age: u16, at: Vec3) -> (PlantGraph, PlantGraph) {
    let oak = preset("oak_like").unwrap();
    let climber = preset(climber).unwrap();
    let stand = [
        Standing {
            species: &oak,
            params: params(1, oak_age),
            position: Vec3::ZERO,
        },
        Standing {
            species: &climber,
            params: params(4, age),
            position: at,
        },
    ];
    let mut graphs = grow_together(&stand, &Surroundings::none());
    let climber = graphs.pop().unwrap();
    (graphs.pop().unwrap(), climber)
}

/// Node positions, radii and parents as bits.
fn fingerprint(graph: &PlantGraph) -> Vec<u32> {
    let positions = graph.positions().iter().flat_map(Vec3::to_array);
    let mut bits: Vec<u32> = positions.map(f32::to_bits).collect();
    bits.extend(graph.radii().iter().map(|r| r.to_bits()));
    bits.extend(graph.parents().iter().map(|parent| parent.0));
    bits
}

/// Height of the highest live node.
fn top(graph: &PlantGraph) -> f32 {
    (0..graph.node_count())
        .filter(|&i| !graph.flags()[i].is_shed())
        .map(|i| graph.positions()[i].y)
        .fold(0.0, f32::max)
}

#[test]
fn ivy_climbs_the_trunk_of_an_oak() {
    let at = Vec3::new(0.45, 0.0, 0.2);
    let (oak, ivy) = on_oak("ivy_like", 40, 18, at);
    ivy.check_invariants().unwrap();
    let alone = arbrume_grow::grow(&preset("ivy_like").unwrap(), &params(4, 18));
    let wood = Tubes::from_graph(&oak, -at, 0.01);
    let high: Vec<f32> = (0..ivy.node_count())
        .filter(|&i| !ivy.flags()[i].is_shed() && ivy.positions()[i].y > 0.5)
        .map(|i| wood.distance(ivy.positions()[i]) - ivy.radii()[i])
        .collect();
    let inside = high.iter().filter(|&&d| d < -1e-3).count();
    let near = high.iter().filter(|&&d| d < 0.1).count();
    assert!(top(&ivy) > 3.0, "ivy reaches {} m", top(&ivy));
    assert!(top(&alone) < 1.0, "ivy alone reaches {} m", top(&alone));
    assert!(
        inside == 0,
        "{inside} of {} nodes inside the oak",
        high.len()
    );
    assert!(
        near * 10 >= high.len() * 7,
        "{near} of {} nodes near the oak",
        high.len()
    );
}

#[test]
fn tendrils_climb_a_young_trunk_and_not_an_old_one() {
    let at = Vec3::new(0.3, 0.0, 0.2);
    let (_, young) = on_oak("vine_like", 12, 12, at);
    let (_, old) = on_oak("vine_like", 40, 12, at);
    assert!(
        top(&young) > 2.0,
        "vine reaches {} m on a young oak",
        top(&young)
    );
    assert!(
        top(&old) < 1.0,
        "vine reaches {} m on an old oak",
        top(&old)
    );
}

#[test]
fn climbers_in_stands_do_not_depend_on_threads_or_order() {
    let oak = preset("oak_like").unwrap();
    let ivy = preset("ivy_like").unwrap();
    let stand = [
        Standing {
            species: &ivy,
            params: params(4, 12),
            position: Vec3::new(0.45, 0.0, 0.2),
        },
        Standing {
            species: &oak,
            params: params(1, 25),
            position: Vec3::ZERO,
        },
        Standing {
            species: &ivy,
            params: params(5, 12),
            position: Vec3::new(-0.4, 0.0, -0.3),
        },
    ];
    let run = |threads: usize, stand: &[Standing]| -> Vec<Vec<u32>> {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .unwrap();
        let graphs = pool.install(|| grow_together(stand, &Surroundings::none()));
        graphs.iter().map(fingerprint).collect()
    };
    let want = run(1, &stand);
    assert_eq!(run(4, &stand), want);
    let reversed: Vec<Standing> = stand.iter().rev().copied().collect();
    let mut got = run(3, &reversed);
    got.reverse();
    assert_eq!(got, want);
}

#[test]
fn ivy_follows_a_rooted_oak_lowered_to_its_collar() {
    let oak = preset("oak_like_rooted").unwrap();
    let ivy = preset("ivy_like").unwrap();
    let at = [0.45, 0.0, 0.2];
    let entries = [
        (&oak, GenParams::new(1, 30), [0.0, 0.0, 0.0]),
        (&ivy, GenParams::new(4, 14), at),
    ];
    let plants = Generator::new().generate_group(&entries).unwrap();
    let wood = Tubes::from_graph(&plants[0].graph, -Vec3::from_array(at), 0.01);
    let ivy = &plants[1].graph;
    let gaps: Vec<f32> = (0..ivy.node_count())
        .filter(|&i| !ivy.flags()[i].is_shed() && ivy.positions()[i].y > 1.0)
        .map(|i| wood.distance(ivy.positions()[i]) - ivy.radii()[i])
        .collect();
    assert!(gaps.len() > 100, "{} nodes above 1 m", gaps.len());
    let inside = gaps.iter().filter(|&&d| d < -1e-3).count();
    assert!(
        inside == 0,
        "{inside} of {} nodes inside the oak",
        gaps.len()
    );
}
