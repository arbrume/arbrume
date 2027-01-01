//! The load of snow on a grown plant.
//!
//! [`under_snow`] takes a finished plant and gives the same plant with its branches bent
//! by snow: same nodes, radii and organ sites, moved and turned. It takes no part in the
//! growth and draws no random number, so the plant without snow is always the one it
//! started from.
//!
//! * The load is the mass of snow that rests on a level surface under the open sky, in
//!   kg/m² (1 kg/m² is 1 mm of water). The leaves and the wood catch it by the area they
//!   show from above, the upper ones sheltering the lower ones.
//! * Every internode is a cantilever: carrying a mass `m` whose centre is at the distance
//!   `R` from its base, it turns downwards by the angle `θ` for which its spring balances
//!   the load, `E I θ / l = m g R sin(α - θ)`, with `l` its length, `I = π r⁴ / 4`, `E`
//!   the Young's modulus of the wood and `α` the angle between the unturned lever and the
//!   vertical. It never turns past hanging straight down.
//! * The catch and the levers are taken again on the bent plant, in [`STEPS`] steps, so
//!   that a branch that tips down loses its snow, and what it carries weighs with a
//!   shorter lever.
//! * The only stem of a plant stays as it grew; several stems bend.
//! * The ground is the plane `y = 0`. A branch that reaches it lies on it, and its part on
//!   the ground no longer pulls on the rest.

mod catch;

use crate::math::{UP, reject};
use crate::water::GRAVITY;
use arbrume_core::graph::{NodeFlags, NodeId, PlantGraph};
use arbrume_core::math::DetMath;
use arbrume_core::species::Species;
use catch::{Cover, Held};
use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::f32::consts::FRAC_PI_4;

/// Number of steps towards the balance between snow and branches.
const STEPS: usize = 32;

/// Steps between two computations of where the snow rests.
const CATCH_EVERY: usize = 4;

/// Part of the way to the balance of the current shape taken at each step.
const RELAXATION: f32 = 0.5;

/// Halvings of the interval in which the angle of an internode is looked for.
const HALVINGS: usize = 12;

/// Snow on a plant. See the [module documentation](self).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snow {
    /// Snow resting on a level surface under the open sky, in kg/m²; 0 for none.
    pub load: f32,
    /// Young's modulus of the living branches, in Pa.
    #[serde(default = "Snow::default_young_modulus")]
    pub young_modulus: f32,
}

impl Snow {
    /// `load` kg/m² of snow on wood of the default stiffness.
    #[must_use]
    pub const fn new(load: f32) -> Self {
        Self {
            load,
            young_modulus: Self::default_young_modulus(),
        }
    }

    /// 3e9 Pa, inside the 0.7e9 to 4.6e9 that Cannell and Morgan (1987) measured on living
    /// branches of spruce, pine, larch and birch.
    const fn default_young_modulus() -> f32 {
        3.0e9
    }

    /// Checks that the load is finite and not negative and the modulus positive.
    ///
    /// # Errors
    ///
    /// The reason why a value is rejected.
    pub fn validate(&self) -> Result<(), String> {
        if !(self.load.is_finite() && self.load >= 0.0) {
            return Err(format!("load {} is not finite and at least 0", self.load));
        }
        if !(self.young_modulus.is_finite() && self.young_modulus > 0.0) {
            let modulus = self.young_modulus;
            return Err(format!(
                "young_modulus {modulus} is not positive and finite"
            ));
        }
        Ok(())
    }
}

/// `graph`, a grown plant of `species`, bent by `snow`; `None` when no snow bends it: no
/// load, an aquatic plant, or a climber, whose axes its support holds. With `cycle`, the
/// plant as it stood at the end of that growth cycle: what is younger holds no snow.
#[must_use]
pub fn under_snow(
    graph: &PlantGraph,
    species: &Species,
    snow: &Snow,
    cycle: Option<u16>,
) -> Option<PlantGraph> {
    let held_up = species.aquatic.is_some() || species.climbing.is_some();
    if held_up || snow.load <= 0.0 || graph.node_count() == 0 {
        return None;
    }
    let mut bending = Bending::new(
        graph,
        Cover::new(&species.foliage),
        snow.young_modulus,
        cycle,
    );
    for step in 0..STEPS {
        if step % CATCH_EVERY == 0 {
            bending.catch(snow.load, if step == 0 { 1.0 } else { RELAXATION });
        }
        bending.step();
    }
    Some(bending.bent)
}

/// State of the search for the balance.
struct Bending<'a> {
    /// The plant as it grew.
    grown: &'a PlantGraph,
    /// The plant at the current step.
    bent: PlantGraph,
    cover: Cover,
    /// Nodes that exist and are not shed.
    present: Vec<bool>,
    /// `E I / l` of each internode, in N m; infinite where it does not bend.
    springs: Vec<f32>,
    /// Lowest height of each node.
    floors: Vec<f32>,
    /// Snow of each node, its moment taken about the node.
    held: Vec<Held>,
    /// Rotation vector of each internode relative to the one below it.
    turns: Vec<Vec3>,
    /// Part of the snow of each node that the ground carries.
    resting: Vec<f32>,
    /// Rotation of each internode from its grown direction, and that of the step before.
    rotations: Vec<Quat>,
    before: Vec<Quat>,
}

impl<'a> Bending<'a> {
    fn new(grown: &'a PlantGraph, cover: Cover, young_modulus: f32, cycle: Option<u16>) -> Self {
        let count = grown.node_count();
        let last = cycle.unwrap_or(u16::MAX);
        let is_root = |node: NodeId| grown.flags()[node.index()].contains(NodeFlags::ROOT);
        let mut stems = grown
            .chain_ids()
            .filter(|&id| grown.chain(id).attach.is_none() && !is_root(grown.chain(id).first));
        let stem = stems.next().filter(|_| stems.next().is_none());
        let shoots = shoot_radii(grown, cover);
        let springs = grown.node_ids().map(|node| {
            if is_root(node) || stem == Some(grown.chain_of(node)) {
                return f32::INFINITY;
            }
            let second_moment = FRAC_PI_4 * shoots[node.index()].det_powi(4);
            let length = grown.internode_length(node);
            young_modulus * second_moment / length.max(f32::MIN_POSITIVE)
        });
        let floors = grown.node_ids().map(|node| {
            let clearance = grown.radii()[node.index()] + cover.clearance();
            clearance.min(grown.position(node).y)
        });
        Self {
            present: grown
                .node_ids()
                .map(|node| !grown.is_shed(node) && grown.births()[node.index()] <= last)
                .collect(),
            springs: springs.collect(),
            floors: floors.collect(),
            held: vec![Held::default(); count],
            turns: vec![Vec3::ZERO; count],
            resting: vec![0.0; count],
            rotations: vec![Quat::IDENTITY; count],
            before: vec![Quat::IDENTITY; count],
            bent: grown.clone(),
            cover,
            grown,
        }
    }

    /// Lets the snow fall on the current shape and moves the snow held by the fraction
    /// `share` towards what rests there.
    fn catch(&mut self, load: f32, share: f32) {
        let mut caught = catch::catch(&self.bent, self.cover, &self.present, load);
        for ((held, new), position) in self
            .held
            .iter_mut()
            .zip(&mut caught)
            .zip(self.bent.positions())
        {
            new.moment -= *position * new.mass;
            held.mass += share * (new.mass - held.mass);
            held.moment += share * (new.moment - held.moment);
        }
    }

    /// Snow carried by each internode, without the part that the ground holds.
    fn carried(&self) -> Vec<Held> {
        let own = self.held.iter().zip(self.bent.positions());
        let mut carried: Vec<Held> = own
            .zip(&self.resting)
            .map(|((held, position), resting)| Held {
                mass: held.mass * (1.0 - resting),
                moment: (held.moment + *position * held.mass) * (1.0 - resting),
            })
            .collect();
        self.bent.accumulate_basipetal(&mut carried, Held::add);
        carried
    }

    /// Turns every internode part of the way to the angle at which it balances the snow it
    /// carries, from base to tips: the lever of an internode follows what turned below it.
    fn step(&mut self) {
        let carried = self.carried();
        let old = self.bent.positions().to_vec();
        for (node, held) in carried.iter().enumerate() {
            let id = NodeId::new(node);
            let origin = self.grown.proximal(id);
            let (base, old_base, below, old_below) = match self.grown.parent(id) {
                Some(parent) => {
                    let parent = parent.index();
                    let (now, before) = (self.rotations[parent], self.before[parent]);
                    (self.bent.positions()[parent], old[parent], now, before)
                }
                None => (origin, origin, Quat::IDENTITY, Quat::IDENTITY),
            };
            let spring = self.springs[node];
            let wanted = if held.mass > 0.0 && spring.is_finite() {
                let lever = below * (old_below.inverse() * (held.moment / held.mass - old_base));
                balance(lever, held.mass * GRAVITY, spring, self.turns[node])
            } else {
                Vec3::ZERO
            };
            self.turns[node] = self.turns[node].lerp(wanted, RELAXATION);
            self.place(id, base, below);
        }
        self.before.clone_from(&self.rotations);
        for (site, grown) in self.bent.organs_mut().iter_mut().zip(self.grown.organs()) {
            let rotation = self.rotations[site.node.index()];
            site.direction = (rotation * grown.direction).normalize();
            site.normal = (rotation * grown.normal).normalize();
        }
    }

    /// Lays the internode of `id` out from `base` with its current turn on the rotation
    /// `below` of the internode it stands on, no lower than the ground.
    fn place(&mut self, id: NodeId, base: Vec3, below: Quat) {
        let node = id.index();
        let grown = self.grown.position(id) - self.grown.proximal(id);
        let mut rotation = Quat::from_scaled_axis(self.turns[node]) * below;
        let mut reach = rotation * grown;
        let rise = self.floors[node] - base.y;
        let grounded = self.present[node] && reach.y < rise;
        if grounded {
            let raised = laid(grown, rise);
            let lift = Quat::from_rotation_arc(reach.normalize_or(UP), raised.normalize_or(UP));
            rotation = lift * rotation;
            reach = raised;
        }
        self.rotations[node] = rotation.normalize();
        self.bent.positions_mut()[node] = base + reach;
        let on_ground = if grounded { 1.0 } else { 0.0 };
        self.resting[node] += RELAXATION * (on_ground - self.resting[node]);
    }
}

/// Radius of the wood of each internode: that of the graph, or that of the stem of the
/// needle-clad shoot which the mesh draws along it when that is thicker.
fn shoot_radii(graph: &PlantGraph, cover: Cover) -> Vec<f32> {
    let mut radii = graph.radii().to_vec();
    for site in graph.organs() {
        let radius = &mut radii[site.node.index()];
        *radius = radius.max(cover.stem_radius() * site.scale);
    }
    radii
}

/// `grown`, an internode as it grew, laid so that it rises by `rise`, as far as its length
/// allows, in its own vertical plane.
fn laid(grown: Vec3, rise: f32) -> Vec3 {
    let length = grown.length();
    let rise = rise.clamp(-length, length);
    let along = reject(grown, UP).normalize_or(Vec3::X);
    along * rise.mul_add(-rise, length * length).max(0.0).sqrt() + UP * rise
}

/// Rotation vector of an internode with the spring constant `spring` (N m) that balances
/// `weight` (N) at the end of `lever`, which its rotation vector `turned` already moved.
fn balance(lever: Vec3, weight: f32, spring: f32, turned: Vec3) -> Vec3 {
    let level = reject(lever, UP);
    let Some(axis) = UP.cross(level).try_normalize() else {
        return Vec3::ZERO;
    };
    let hanging = level.length().det_atan2(-lever.y) + turned.dot(axis);
    let pull = weight * lever.length() / spring;
    let (mut low, mut high) = (0.0, hanging.min(pull).max(0.0));
    for _ in 0..HALVINGS {
        let angle = f32::midpoint(low, high);
        if angle < pull * (hanging - angle).det_sin() {
            low = angle;
        } else {
            high = angle;
        }
    }
    axis * f32::midpoint(low, high)
}

#[cfg(test)]
mod tests {
    use super::{Snow, under_snow};
    use arbrume_core::graph::{ChainKind, Metamer, NodeId, PlantGraph};
    use arbrume_core::species::Species;
    use glam::Vec3;

    fn species() -> Species {
        Species::from_toml_str("name = \"test\"").unwrap()
    }

    /// A trunk of 2 m with a level branch of ten internodes of 0.1 m and radius `radius`
    /// at the height `height`.
    fn branch(height: f32, radius: f32) -> PlantGraph {
        let mut graph = PlantGraph::new();
        let base = graph.add_root_chain(Vec3::ZERO, Metamer::new(Vec3::Y * height, 0.05, 0));
        graph.extend_chain(graph.chain_of(base), Metamer::new(Vec3::Y * 2.0, 0.03, 0));
        let at = |step: u8| Vec3::new(0.1 * f32::from(step), height, 0.0);
        let first = graph.add_chain(base, ChainKind::Lateral, Metamer::new(at(1), radius, 0));
        let chain = graph.chain_of(first);
        for step in 2..=10 {
            graph.extend_chain(chain, Metamer::new(at(step), radius, 0));
        }
        graph
    }

    fn tip(graph: &PlantGraph) -> Vec3 {
        graph.position(NodeId::new(graph.node_count() - 1))
    }

    #[test]
    fn no_load_changes_nothing() {
        let graph = branch(1.0, 0.004);
        assert!(under_snow(&graph, &species(), &Snow::new(0.0), None).is_none());
    }

    #[test]
    fn a_stiff_branch_sags_as_a_cantilever_under_an_even_load() {
        let (graph, load) = (branch(1.0, 0.01), 5.0);
        let bent = under_snow(&graph, &species(), &Snow::new(load), None).unwrap();
        // Deflection q L⁴ / (8 E I) of a beam with the load q of a strip as wide as it.
        let stiffness = 3.0e9 * std::f32::consts::FRAC_PI_4 * 1e-8;
        let expected = load * 0.02 * 9.81 / (8.0 * stiffness);
        let sag = 1.0 - tip(&bent).y;
        assert!(
            sag > 0.8 * expected && sag < 1.2 * expected,
            "{sag} {expected}"
        );
    }

    #[test]
    fn more_snow_bends_more_and_the_stem_stays() {
        let graph = branch(1.0, 0.003);
        let heights: Vec<f32> = [1.0, 5.0, 20.0, 80.0]
            .iter()
            .map(|&load| {
                let bent = under_snow(&graph, &species(), &Snow::new(load), None).unwrap();
                assert_eq!(bent.positions()[..2], graph.positions()[..2]);
                let chain = bent.chain_of(NodeId::new(2));
                assert!((bent.chain_length(chain) - 1.0).abs() < 1e-3);
                tip(&bent).y
            })
            .collect();
        assert!(
            heights.windows(2).all(|pair| pair[1] < pair[0]),
            "{heights:?}"
        );
    }

    #[test]
    fn a_limp_branch_hangs_but_stops_at_the_ground() {
        let high = under_snow(&branch(1.5, 0.0005), &species(), &Snow::new(50.0), None).unwrap();
        assert!(tip(&high).y > 0.45 && tip(&high).y < 0.9, "{}", tip(&high));
        let low = under_snow(&branch(0.3, 0.0005), &species(), &Snow::new(50.0), None).unwrap();
        assert!(low.positions().iter().all(|p| p.y >= 0.0 && p.is_finite()));
        assert!(tip(&low).y < 0.01 && tip(&low).x > 0.4, "{}", tip(&low));
    }

    #[test]
    fn what_is_not_yet_born_holds_no_snow() {
        let mut graph = branch(1.0, 0.003);
        let chain = graph.chain_of(NodeId::new(2));
        graph.extend_chain(chain, Metamer::new(Vec3::new(2.0, 1.0, 0.0), 0.05, 7));
        let snow = Snow::new(10.0);
        let young = under_snow(&graph, &species(), &snow, Some(3)).unwrap();
        let short = under_snow(&branch(1.0, 0.003), &species(), &snow, None).unwrap();
        let drop = young.position(NodeId::new(11)).y - short.position(NodeId::new(11)).y;
        assert!(drop.abs() < 1e-3, "{drop}");
    }

    #[test]
    fn bad_snow_is_rejected() {
        assert!(Snow::new(f32::NAN).validate().is_err());
        assert!(Snow::new(-1.0).validate().is_err());
        let limp = Snow {
            load: 1.0,
            young_modulus: 0.0,
        };
        assert!(limp.validate().is_err());
        assert!(Snow::new(10.0).validate().is_ok());
    }
}
