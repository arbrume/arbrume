//! Plants cut year after year ([`arbrume_grow::shears`]).

use arbrume_core::graph::{ChainId, NodeId, PlantGraph};
use arbrume_core::species::Species;
use arbrume_grow::{Cut, GrowParams, Shape, Surroundings, Trim, grow_in};
use glam::Vec3;

const AGE: u16 = 14;

fn osmanthus() -> Species {
    let text = include_str!("../../arbrume-gen/species/osmanthus_like.toml");
    let mut species = Species::from_toml_str(text).unwrap();
    species.flowers = None;
    species
}

/// A ball of radius 0.8 m, cut as `trim` says.
fn ball(regrowth: f32, trim: Option<Trim>) -> Surroundings {
    let cut = Cut {
        relief: 0.0,
        regrowth,
        trim,
        ..Cut::default()
    };
    Surroundings {
        envelope: Some(Shape::Sphere {
            center: Vec3::Y,
            radius: 0.8,
        }),
        cut: Some(cut),
        ..Surroundings::none()
    }
}

fn grown(surroundings: &Surroundings, age: u16) -> PlantGraph {
    let params = GrowParams {
        seed: 3,
        age,
        scale: 1.0,
    };
    let graph = grow_in(&osmanthus(), &params, surroundings);
    graph.check_invariants().unwrap();
    graph
}

fn live(graph: &PlantGraph) -> impl Iterator<Item = NodeId> + '_ {
    graph.node_ids().filter(|&node| !graph.is_shed(node))
}

/// How far the live nodes stand past the ball at most, the stem below it left out.
fn past(graph: &PlantGraph) -> f32 {
    let node = |node| graph.position(node);
    let crown = live(graph).map(node).filter(|p| p.y > 0.3);
    let out = crown.map(|p| p.distance(Vec3::Y) - 0.8);
    out.fold(f32::MIN, f32::max)
}

/// Number of live nodes born in the last two cycles.
fn young(graph: &PlantGraph) -> usize {
    let births = graph.births();
    let new = |node: &NodeId| births[node.index()] + 2 >= AGE;
    live(graph).filter(new).count()
}

/// The axes started in `cycle` on the last 10 cm of an axis cut one cycle earlier, and
/// the number of axes cut then.
fn woken(graph: &PlantGraph, cycle: u16) -> (Vec<ChainId>, usize) {
    let cut_tip = |chain: ChainId| {
        let gone = |n: &NodeId| graph.is_shed(*n) && graph.shed_cycles()[n.index()] < cycle;
        let first = graph.chain_nodes_rev(chain).filter(gone).last()?;
        let kept = graph.chain(chain).first != first;
        let last = graph.shed_cycles()[first.index()] + 1 == cycle;
        (kept && last).then(|| graph.parent(first))?
    };
    let tips: Vec<Option<NodeId>> = graph.chain_ids().map(cut_tip).collect();
    let new = |&chain: &ChainId| {
        let axis = graph.chain(chain);
        if axis.attach.is_none() || graph.births()[axis.first.index()] != cycle {
            return false;
        }
        let bearer = graph.node_chains()[axis.attach.index()];
        tips[bearer.index()]
            .is_some_and(|tip| graph.position(tip).distance(graph.position(axis.attach)) <= 0.1)
    };
    let cuts = tips.iter().flatten().count();
    (graph.chain_ids().filter(new).collect(), cuts)
}

#[test]
fn a_fresh_cut_leaves_nothing_past_the_line_and_regrowth_is_bounded() {
    let fresh = grown(&ball(0.0, Some(Trim::default())), AGE);
    assert!(past(&fresh) <= 1e-5, "{}", past(&fresh));
    let regrown = grown(&ball(0.05, Some(Trim::default())), AGE);
    let out = past(&regrown);
    assert!(out > 0.01 && out <= 0.05 + 1e-5, "{out}");
    assert!(live(&regrown).count() > live(&fresh).count());
}

#[test]
fn cut_axes_are_relayed_by_the_buds_behind_the_cut_at_their_own_order() {
    let graph = grown(&ball(0.0, Some(Trim::default())), AGE);
    let (mut shoots, mut cuts) = (0, 0);
    for cycle in 5..AGE {
        let (new, cut) = woken(&graph, cycle);
        for &chain in &new {
            let bearer = graph.parent_chain(chain).unwrap();
            assert_eq!(graph.chain(chain).order, graph.chain(bearer).order);
        }
        shoots += new.len();
        cuts += cut;
    }
    assert!(cuts > 100, "{cuts} axes cut");
    assert!(2 * shoots > cuts, "{shoots} shoots for {cuts} axes cut");
}

#[test]
fn frequent_cuts_give_more_young_shoots() {
    let every = |every| {
        let trim = Trim {
            every,
            ..Trim::default()
        };
        young(&grown(&ball(0.0, Some(trim)), AGE))
    };
    let (yearly, rare) = (every(1), every(4));
    assert!(yearly > rare, "{yearly} against {rare}");
}

#[test]
fn a_plant_younger_than_the_first_cut_grows_freely() {
    let trim = Trim {
        first: AGE + 1,
        ..Trim::default()
    };
    let graph = grown(&ball(0.0, Some(trim)), AGE);
    assert!(past(&graph) > 0.1, "{}", past(&graph));
}
