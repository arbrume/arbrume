//! Yearly cuts: the shoots past the line of the shears are removed and the buds behind
//! the cuts woken, cycle after cycle ([`crate::surroundings::Trim`]).
//!
//! A shoot is cut at its last node inside the line, with all it bears past it. A trunk
//! that has not reached the envelope yet is left alone; any other axis that starts
//! outside is removed. The cut axis is over. The lateral buds still dormant on its last
//! [`WAKE`] meters take its place: they continue it with its order, as the relay of a
//! sympodial axis does, so a plant cut many times never runs out of branching orders.
//! The share of the resource that went to the removed shoots goes to them.
//!
//! In hawthorn hedges 95 % of the shoots that follow a clean cut stand within 10 cm of
//! it (Semple et al. 1994).

use crate::plant::{Meristem, MeristemState, Plant, SiteKind};
use crate::stage::Context;
use crate::surroundings::Surroundings;
use arbrume_core::graph::{BudState, NodeId, PlantGraph};
use glam::Vec3;

/// Length in meters behind a cut whose dormant buds wake.
const WAKE: f32 = 0.1;

/// The shears of one plant. See the [module documentation](self).
#[derive(Debug, Clone)]
pub struct Shears {
    surroundings: Surroundings,
    origin: Vec3,
    age: u16,
}

/// An axis cut in the current cycle.
#[derive(Debug, Clone, Copy)]
struct Stump {
    /// Its last node left.
    tip: Vec3,
    /// Whether a bud took its place.
    relayed: bool,
}

impl Shears {
    /// The shears of the run `cx` in `surroundings`, `None` when they have no yearly cut.
    #[must_use]
    pub fn new(cx: &Context, surroundings: &Surroundings, origin: Vec3) -> Option<Self> {
        surroundings.trim()?;
        Some(Self {
            surroundings: surroundings.clone(),
            origin,
            age: cx.age,
        })
    }

    /// Cuts `plant` at the end of cycle `cycle`, when a cut is due.
    pub fn cut(&self, plant: &mut Plant, cycle: u16) {
        let Some(left) = (self.surroundings.trim()).and_then(|t| t.cuts_after(cycle, self.age))
        else {
            return;
        };
        let graph = &plant.graph;
        let past: Vec<f32> = (graph.positions().iter())
            .map(|p| self.surroundings.past_cut(*p + self.origin, left))
            .collect();
        let kept = if left == 0 {
            self.regrowth(plant, &past, cycle)
        } else {
            vec![0.0; graph.chain_count()]
        };
        let roots = severed(plant, &past, &kept, cycle);
        plant.graph.shed_subtrees(&roots, cycle);
        let mut stumps = end_axes(plant, &roots);
        wake(plant, &mut stumps);
        for (meristem, stump) in plant.meristems.iter_mut().zip(&stumps) {
            if stump.is_some_and(|stump| stump.relayed) {
                meristem.state = MeristemState::Relayed;
            }
        }
    }

    /// How far past the line the shoots of the last cycle may stand, for each chain: the
    /// longest by the regrowth of the cut, the others in proportion.
    fn regrowth(&self, plant: &Plant, past: &[f32], cycle: u16) -> Vec<f32> {
        let graph = &plant.graph;
        let births = graph.births();
        let tips = graph.chains().iter().map(|chain| {
            let tip = chain.last.index();
            let new = births[tip] == cycle && !graph.is_shed(chain.last);
            if new { past[tip].max(0.0) } else { 0.0 }
        });
        let mut kept: Vec<f32> = tips.collect();
        let longest = kept.iter().copied().fold(0.0, f32::max);
        let regrowth = self.surroundings.cut.map_or(0.0, |cut| cut.regrowth);
        if longest > regrowth {
            for past in &mut kept {
                *past *= regrowth / longest;
            }
        }
        kept
    }
}

/// First node past the line on every live axis that crosses it. `kept` is how far past
/// the line the metamers of `cycle` may stand, for each chain.
fn severed(plant: &Plant, past: &[f32], kept: &[f32], cycle: u16) -> Vec<NodeId> {
    let graph = &plant.graph;
    let (births, chains) = (graph.births(), graph.node_chains());
    let mut entered = vec![false; past.len()];
    let mut severed = vec![false; past.len()];
    let mut roots = Vec::new();
    for (index, &out) in past.iter().enumerate() {
        let node = NodeId::new(index);
        let chain = chains[index];
        let parent = graph.parent(node);
        let above = parent.is_some_and(|parent| severed[parent.index()]);
        let reached = parent.is_some_and(|parent| entered[parent.index()]);
        entered[index] = reached || out <= 0.0;
        if above || graph.is_shed(node) {
            severed[index] = above;
            continue;
        }
        let trunk = plant.meristem(plant.meristem_of(chain)).kind == SiteKind::Seed;
        let regrown = births[index] == cycle && out <= kept[chain.index()];
        if out > 0.0 && (reached || !trunk) && !regrown {
            severed[index] = true;
            roots.push(node);
        }
    }
    roots
}

/// Ends the meristems whose bud died with the shoots cut at `roots`, and returns what is
/// left of each cut axis, by meristem.
fn end_axes(plant: &mut Plant, roots: &[NodeId]) -> Vec<Option<Stump>> {
    let mut stumps = vec![None; plant.meristems.len()];
    for &root in roots {
        let chain = plant.graph.chain_of(root);
        let first = plant.graph.chain(chain).first == root;
        let Some(last) = plant.graph.parent(root).filter(|_| !first) else {
            continue;
        };
        let id = plant.meristem_of(chain).index();
        let (nodes, shoots) = removed(&plant.graph, chain);
        let meristem = &mut plant.meristems[id];
        meristem.nodes = meristem.nodes.saturating_sub(nodes);
        meristem.shoots = meristem.shoots.saturating_sub(shoots);
        stumps[id] = Some(Stump {
            tip: plant.graph.position(last),
            relayed: false,
        });
    }
    let states = plant.graph.bud_states();
    for meristem in &mut plant.meristems {
        if meristem.bud.is_some() && states[meristem.bud.index()] == BudState::Dead {
            let open =
                |m: &Meristem| matches!(m.state, MeristemState::Resting | MeristemState::Growing);
            if open(meristem) {
                meristem.state = MeristemState::Done;
            }
        }
    }
    stumps
}

/// Number of shed metamers at the end of `chain`, and of shoots that lost all of theirs.
fn removed(graph: &PlantGraph, chain: arbrume_core::graph::ChainId) -> (u32, u16) {
    let births = graph.births();
    let (mut nodes, mut shoots, mut birth) = (0, 0, None);
    for node in graph.chain_nodes_rev(chain) {
        let of = births[node.index()];
        if !graph.is_shed(node) {
            shoots -= u16::from(birth == Some(of));
            break;
        }
        nodes += 1;
        shoots += u16::from(birth != Some(of));
        birth = Some(of);
    }
    (nodes, shoots)
}

/// Turns the dormant lateral buds close behind each cut into relays of the cut axis.
fn wake(plant: &mut Plant, stumps: &mut [Option<Stump>]) {
    for id in 0..plant.meristems.len() {
        let bud = plant.meristems[id];
        let (SiteKind::Lateral, MeristemState::Resting) = (bud.kind, bud.state) else {
            continue;
        };
        let Some(parent) = bud.parent else {
            continue;
        };
        let Some(stump) = &mut stumps[parent.index()] else {
            continue;
        };
        if bud.tip.distance(stump.tip) > WAKE {
            continue;
        }
        stump.relayed = true;
        let axis = plant.meristems[parent.index()];
        plant.meristems[id] = Meristem {
            kind: SiteKind::Relay,
            order: axis.order,
            forks: axis.forks,
            target: axis.target,
            attach_position: axis.attach_position,
            ..bud
        };
    }
}
