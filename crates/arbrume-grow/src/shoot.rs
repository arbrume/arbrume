//! The shoot builder: turns the decisions of the stages into metamers, buds and leaves.
//!
//! This is the part of the cycle that does not change with the growth mode. For each
//! [`Flush`] it appends the metamers of the shoot, asking the orientation stage for each
//! heading; the stage may end the shoot early. On every new node it places the leaves and the axillary buds given by the
//! phyllotaxis of the species, offering each bud to the fate stage. At the end of the
//! shoot it closes the apex, starts the relay of a sympodial axis, or forks.
//!
//! # Frames and azimuths
//!
//! Each meristem carries a unit `side` vector orthogonal to its heading, transported
//! along the axis by projection at every metamer (the rotation-minimizing frame of
//! Prusinkiewicz et al. 2001, equation 10 with no roll). Leaf `j` of the `k` leaves of
//! node `i` sits at azimuth `phase + i * divergence + j * 360 / k` from `side`. On a
//! plagiotropic axis the azimuth only selects one of the two horizontal sides of the
//! axis (the one whose cosine sign matches), which keeps leaves and laterals in one
//! plane, as in the model of Honda where the branch plane is closest to horizontal.
//!
//! # Random draws
//!
//! Every draw is seeded by the key of a meristem (see [`crate::plant`]), with a stream
//! and a counter derived from the index of the metamer, so it does not depend on node
//! ids, on meristem ids or on the order of processing.

use crate::clump;
use crate::math::{UP, horizontal_side, perpendicular, radial, tilt};
use crate::plant::SiteKind;
use crate::plant::{LeafyNode, Meristem, MeristemId, MeristemState, NodeFrame, Plant};
use crate::plant::{child_key, seed_key};
use crate::stage::{BudFate, BudSite, Context, Flush, HeadingInput, ShootOrientation};
use arbrume_core::graph::{BudId, BudKind, BudState, ChainId, ChainKind, Metamer, NodeFlags};
use arbrume_core::graph::{NodeId, OrganKind, OrganSite};
use arbrume_core::math::DetMath;
use arbrume_core::rng::{Rng, Stream};
use arbrume_core::species::{AxisOrientation, Branching, GrowthMode, GrowthRhythm};
use glam::Vec3;
use std::f32::consts::TAU;

/// Stream of the fork decisions.
const FORK: Stream = Stream::custom(0);
/// Stream of the irregularity of leaf sites.
const IRREGULAR: Stream = Stream::custom(4);

/// The shoot being built.
#[derive(Debug, Clone, Copy)]
struct Unit {
    id: MeristemId,
    cycle: u16,
    metamers: u16,
    internode: f32,
}

impl NodeFrame {
    /// Unit vector pointing away from the axis for organ `slot` of `count`.
    fn radial(&self, slot: u32, count: u32) -> Vec3 {
        let azimuth = self.azimuth + TAU * slot as f32 / count as f32;
        self.radial_at(azimuth)
    }

    /// Unit vector pointing away from the axis at `azimuth` radians.
    fn radial_at(&self, azimuth: f32) -> Vec3 {
        if self.plagiotropic {
            let horizontal = horizontal_side(self.heading, self.side);
            if azimuth.det_cos() >= 0.0 {
                horizontal
            } else {
                -horizontal
            }
        } else {
            radial(self.heading, self.side, azimuth)
        }
    }
}

/// Frame of the last node built by `meristem`.
fn node_frame(cx: &Context, meristem: &Meristem) -> NodeFrame {
    let architecture = &cx.species.architecture;
    let phyllotaxis = architecture.phyllotaxis_of(meristem.order);
    let node_index = meristem.nodes.saturating_sub(1);
    let mut azimuth = meristem.phase + node_index as f32 * phyllotaxis.divergence_deg.to_radians();
    let jitter = cx.species.growth.phyllotaxis_variation;
    if jitter > 0.0 {
        let mut rng = meristem.rng(Stream::PHYLLOTAXIS, u64::from(node_index));
        azimuth += jitter.to_radians() * rng.signed();
    }
    NodeFrame {
        heading: meristem.heading,
        side: meristem.side,
        azimuth,
        plagiotropic: architecture.axis(meristem.order).orientation
            == AxisOrientation::Plagiotropic,
    }
}

/// Creates the resting meristems of the stems that rise from the ground.
///
/// A single stem starts at the origin and points up, several stems as [`clump::start`]
/// says.
pub(crate) fn plant_seeds<F: BudFate>(plant: &mut Plant, cx: &Context, fate: &mut F) {
    let growth = &cx.species.growth;
    let stems = u32::from(growth.stems);
    let turn = clump::turn(cx.seed);
    for stem in 0..stems {
        let key = seed_key(cx.seed, stem);
        let site = BudSite {
            id: plant.next_meristem(),
            key,
            kind: SiteKind::Seed,
            order: 0,
            parent: None,
            node_index: stem,
            slot: 0,
            position: 0.0,
            arc: 0.0,
            unit_position: 0.0,
            inward: 0.0,
            cycle: 0,
        };
        let Some(target) = fate.admit(plant, &site) else {
            continue;
        };
        let mut rng = clump::stem_rng(key);
        let start = if stems > 1 {
            clump::start(cx, stem, key, turn, &mut rng)
        } else {
            clump::Start {
                tip: Vec3::ZERO,
                heading: UP,
                lean: 0.0,
            }
        };
        let heading = start.heading;
        plant.meristems.push(Meristem {
            key,
            kind: SiteKind::Seed,
            parent: None,
            state: MeristemState::Resting,
            order: 0,
            born: 0,
            bud: BudId::NONE,
            chain: ChainId::NONE,
            tip: start.tip,
            heading,
            side: perpendicular(heading, Vec3::X),
            phase: rng.angle(),
            lean: start.lean,
            nodes: 0,
            shoots: 0,
            forks: 0,
            start: 0.0,
            length: 0.0,
            target,
            attach_position: 0.0,
        });
    }
}

/// Builds the shoot of one flush: its metamers with their leaves and buds, then the end
/// of the apex.
pub(crate) fn grow_shoot<F: BudFate, O: ShootOrientation>(
    plant: &mut Plant,
    cx: &Context,
    fate: &mut F,
    orientation: &mut O,
    flush: &Flush,
    cycle: u16,
) {
    let id = flush.meristem;
    let mut meristem = plant.meristems[id.index()];
    let unit = Unit {
        id,
        cycle,
        metamers: flush.metamers,
        internode: flush.length / f32::from(flush.metamers.max(1)),
    };
    let mut built = 0;
    for index in 0..flush.metamers {
        let Some(node) = add_metamer(plant, cx, orientation, &mut meristem, &unit, index) else {
            break;
        };
        built += 1;
        plant.meristems[id.index()] = meristem;
        let frame = node_frame(cx, &meristem);
        if cx.species.foliage.enabled {
            plant.leafy.push(LeafyNode {
                node,
                meristem: id,
                shoot: meristem.shoots,
                birth: cycle,
                index: meristem.nodes.saturating_sub(1),
                position: meristem.position(),
                frame,
            });
        }
        add_lateral_buds(plant, cx, fate, &unit, &frame, (index, node));
    }
    meristem.shoots += u16::from(built > 0);
    let grown = Flush {
        metamers: built,
        last: flush.last && built == flush.metamers,
        ..*flush
    };
    end_shoot(plant, cx, fate, &mut meristem, &grown, cycle);
    if meristem.bud.is_some() {
        plant.graph.buds_mut().directions[meristem.bud.index()] = meristem.heading;
    }
    plant.meristems[id.index()] = meristem;
}

/// Appends metamer `index` of the shoot and advances the meristem. `None` when the
/// orientation stage ends the shoot before this metamer.
fn add_metamer<O: ShootOrientation>(
    plant: &mut Plant,
    cx: &Context,
    orientation: &mut O,
    meristem: &mut Meristem,
    unit: &Unit,
    index: u16,
) -> Option<NodeId> {
    let preferred = if meristem.bud.is_some() {
        plant.graph.bud_preferred()[meristem.bud.index()]
    } else {
        Vec3::ZERO
    };
    let heading = orientation.heading(&HeadingInput {
        meristem: unit.id,
        key: meristem.key,
        order: meristem.order,
        heading: meristem.heading,
        side: meristem.side,
        tip: meristem.tip,
        preferred,
        position: meristem.position(),
        internode: unit.internode,
        axis_length: meristem.target,
        lean: meristem.lean,
        node_index: meristem.nodes,
        unit_metamers: unit.metamers,
        cycle: unit.cycle,
    });
    if heading == Vec3::ZERO {
        return None;
    }
    meristem.side = perpendicular(heading, meristem.side);
    meristem.heading = heading;
    let rhythmic = cx.species.architecture.growth_rhythm == GrowthRhythm::Rhythmic;
    let metamer = Metamer {
        position: meristem.tip + heading * (unit.internode * cx.scale),
        radius: 0.0,
        birth: unit.cycle,
        flags: if index == 0 && rhythmic {
            NodeFlags::GROWTH_UNIT_START
        } else {
            NodeFlags::NONE
        },
    };
    let node = if meristem.chain.is_none() {
        start_chain(plant, meristem, unit.id, metamer)
    } else {
        plant.graph.extend_chain(meristem.chain, metamer)
    };
    meristem.tip = metamer.position;
    meristem.length += unit.internode;
    meristem.nodes += 1;
    Some(node)
}

/// Starts the chain of a resting meristem with its first metamer.
fn start_chain(
    plant: &mut Plant,
    meristem: &mut Meristem,
    id: MeristemId,
    metamer: Metamer,
) -> NodeId {
    let graph = &mut plant.graph;
    let node = match meristem.kind {
        SiteKind::Seed => {
            let node = graph.add_root_chain(meristem.tip, metamer);
            meristem.bud = graph.add_bud(node, BudKind::Terminal, meristem.heading);
            graph.set_bud_state(meristem.bud, BudState::Active);
            node
        }
        SiteKind::Lateral => graph.sprout(meristem.bud, ChainKind::Lateral, metamer),
        SiteKind::Relay => graph.sprout(meristem.bud, ChainKind::Relay, metamer),
    };
    meristem.chain = graph.chain_of(node);
    meristem.state = MeristemState::Growing;
    debug_assert_eq!(meristem.chain.index(), plant.chain_meristems.len());
    plant.chain_meristems.push(id);
    node
}

/// Moves the leaf sites that are retained into the graph. `remap` is the node id mapping
/// of a compaction done since the nodes were built.
///
/// With `r` the `retention_cycles` of the species, a node keeps its leaves when it was
/// born in the last `r` cycles of the plant, or when it belongs to the last `r` shoots
/// of a meristem whose axis is finished: the tip of a full-grown axis stays leafy, as
/// if it kept producing short shoots. In the self-organizing mode the same holds for
/// an axis whose apex is alive but received too little to extend.
///
/// With `lasting`, every node of the leaf-bearing orders keeps its leaves, for a plant
/// that is to be shown at earlier ages, and `lasting` receives one cycle per leaf site
/// added: the cycle from which the site stays leafy for good (that of the last shoot of
/// its axis, for the tip of a stopped axis), or `u16::MAX` for a site that drops its
/// leaves after `r` cycles. The sites the grown plant keeps then come first, in the
/// order they have without `lasting`, and the others after them.
///
/// Returns the number of sites the grown plant keeps.
pub(crate) fn retain_leaves(
    plant: &mut Plant,
    cx: &Context,
    remap: Option<&[NodeId]>,
    mut lasting: Option<&mut Vec<u16>>,
) -> usize {
    let retention = u32::from(cx.species.foliage.retention_cycles);
    let stalls = cx.species.growth.mode == GrowthMode::SelfOrganizing;
    let leafy = std::mem::take(&mut plant.leafy);
    let mut last_shoot = vec![0_u16; plant.meristems.len()];
    let mut shown = Vec::new();
    for leaf in &leafy {
        let latest = &mut last_shoot[leaf.meristem.index()];
        *latest = (*latest).max(leaf.birth);
    }
    for leaf in &leafy {
        let meristem = plant.meristem(leaf.meristem);
        let recent = u32::from(leaf.birth) + retention >= u32::from(cx.age);
        let stopped = match meristem.state {
            MeristemState::Done => true,
            MeristemState::Growing => stalls,
            _ => false,
        };
        let terminal = stopped && u32::from(leaf.shoot) + retention >= u32::from(meristem.shoots);
        let bears = meristem.order >= cx.species.foliage.min_order;
        if bears && (recent || terminal || lasting.is_some()) {
            let node = remap.map_or(leaf.node, |remap| remap[leaf.node.index()]);
            let before = plant.graph.organs().len();
            add_leaves(plant, cx, leaf, (node, meristem.order));
            let added = plant.graph.organs().len() - before;
            if let Some(lasting) = lasting.as_deref_mut() {
                let from = if terminal {
                    last_shoot[leaf.meristem.index()]
                } else {
                    u16::MAX
                };
                lasting.resize(lasting.len() + added, from);
                shown.resize(shown.len() + added, recent || terminal);
            }
        }
    }
    match lasting {
        Some(lasting) => put_shown_first(plant, lasting, &shown),
        None => plant.graph.organs().len(),
    }
}

/// Moves the organ sites whose `shown` flag is set before the others, keeping the order
/// within each group, and `lasting` with them. Returns the number of shown sites.
fn put_shown_first(plant: &mut Plant, lasting: &mut [u16], shown: &[bool]) -> usize {
    let organs = plant.graph.organs_mut();
    let start = organs.len() - shown.len();
    let flagged = |keep: bool| {
        let sites = organs[start..].iter().zip(lasting.iter()).zip(shown);
        sites
            .filter(move |(_, flag)| **flag == keep)
            .map(|(pair, _)| (*pair.0, *pair.1))
    };
    let sorted: Vec<(OrganSite, u16)> = flagged(true).chain(flagged(false)).collect();
    let count = shown.iter().filter(|flag| **flag).count();
    for ((site, from), (sorted_site, sorted_from)) in organs[start..]
        .iter_mut()
        .zip(lasting.iter_mut())
        .zip(sorted)
    {
        *site = sorted_site;
        *from = sorted_from;
    }
    count
}

/// Direction and size of the leaf at one position of a node.
struct LeafSite {
    outward: Vec3,
    /// Sine and cosine of its angle with the axis.
    sin: f32,
    cos: f32,
    /// Factor on the size of the leaf.
    size: f32,
}

/// Leaf `slot` of the `count` of the node of `leaf`, on the axis with key `key`.
///
/// With an `irregularity` the leaves of a node leave their even spacing and their common
/// angle and close up towards the tip of the axis. A few are long and many short; with leaves
/// on, lengths differ less, because the size of a site also scales its leaves. An axis misses
/// up to 40 % of its leaves, by its own draw, and the first one of the `last` node continues
/// the axis. `None` for a missing leaf.
fn leaf_site(
    cx: &Context,
    (key, leaf): (u64, &LeafyNode),
    (slot, count): (u32, u32),
    last: bool,
) -> Option<LeafSite> {
    let foliage = &cx.species.foliage;
    let uneven = foliage.irregularity;
    let angle = foliage.inclination_deg.to_radians();
    if uneven <= 0.0 {
        let (sin, cos) = angle.det_sin_cos();
        let outward = leaf.frame.radial(slot, count);
        let size = 1.0;
        return Some(LeafSite {
            outward,
            sin,
            cos,
            size,
        });
    }
    let missing = 0.4 * uneven * Rng::at(key, 0, IRREGULAR, 0).f32();
    let draw = (u64::from(leaf.index + 1) << 16) | (u64::from(slot) << 8);
    let mut rng = Rng::at(key, 0, IRREGULAR, draw);
    let leads = last && slot == 0;
    if rng.chance(missing) && !leads {
        return None;
    }
    let turn = uneven * 0.5 * TAU / count as f32 * rng.signed();
    let azimuth = leaf.frame.azimuth + TAU * slot as f32 / count as f32 + turn;
    let (opening, length) = (rng.signed(), rng.f32());
    let bend = if leads {
        1.0 - uneven * (0.8 + 0.2 * opening)
    } else {
        1.0 - uneven * (0.3 - 0.45 * opening)
    };
    let spread = if foliage.bare { uneven } else { 0.35 * uneven };
    let size = if leads {
        1.0 + 0.5 * spread * length
    } else {
        1.0 + spread * (0.45 + 1.2 * length * length - 1.0)
    };
    let (sin, cos) = (angle * bend).min(std::f32::consts::PI).det_sin_cos();
    Some(LeafSite {
        outward: leaf.frame.radial_at(azimuth),
        sin,
        cos,
        size,
    })
}

/// Adds the leaf sites of one node of an axis of `order` to the graph.
///
/// A leaf points away from the axis at the inclination of the species. Its normal lies
/// in the plane of the axis and the leaf and faces the tip of the axis; on a
/// plagiotropic axis it faces up instead. Each leaf position is kept with the
/// probability `foliage.density`, drawn from the key of its meristem, the index of its
/// node and its slot.
fn add_leaves(plant: &mut Plant, cx: &Context, leaf: &LeafyNode, (node, order): (NodeId, u8)) {
    let foliage = &cx.species.foliage;
    let frame = &leaf.frame;
    let phyllotaxis = cx.species.architecture.phyllotaxis_of(order);
    let count = if foliage.per_node > 0 {
        u32::from(foliage.per_node)
    } else {
        u32::from(phyllotaxis.leaves_per_node)
    };
    let age = cx.age.saturating_sub(leaf.birth + 1);
    let scale = foliage.size_along_axis.eval(leaf.position) * foliage.age_factor(age);
    let meristem = plant.meristem(leaf.meristem);
    let (key, last) = (meristem.key, leaf.index + 1 == meristem.nodes);
    for slot in 0..count {
        if foliage.density < 1.0 {
            let draw = (u64::from(leaf.index) << 8) | u64::from(slot);
            if !Rng::at(key, 0, Stream::FOLIAGE, draw).chance(foliage.density) {
                continue;
            }
        }
        let Some(site) = leaf_site(cx, (key, leaf), (slot, count), last) else {
            continue;
        };
        let (outward, sin, cos) = (site.outward, site.sin, site.cos);
        let direction = (frame.heading * cos + outward * sin).normalize();
        let adaxial = frame.heading * sin - outward * cos;
        let normal = if frame.plagiotropic {
            perpendicular(direction, UP)
        } else {
            perpendicular(direction, adaxial)
        };
        plant.graph.add_organ(OrganSite {
            node,
            kind: OrganKind::Leaf,
            direction,
            normal,
            scale: scale * site.size,
            birth: leaf.birth,
        });
    }
}

/// Offers the axillary buds of a new node to the fate stage and creates the admitted
/// ones.
///
/// The buds follow the leaves, except on the last node of a growth unit with a `whorl`
/// of at least one bud, where that many buds are spread evenly. On the last node of a
/// sympodial shoot the first position is left to the relay.
fn add_lateral_buds<F: BudFate>(
    plant: &mut Plant,
    cx: &Context,
    fate: &mut F,
    unit: &Unit,
    frame: &NodeFrame,
    (index, node): (u16, NodeId),
) {
    let meristem = plant.meristems[unit.id.index()];
    let architecture = &cx.species.architecture;
    let order = meristem.order;
    if order >= architecture.max_order || architecture.axis(order).short {
        return;
    }
    let position = meristem.position();
    let last = index + 1 == unit.metamers;
    let rhythmic = architecture.growth_rhythm == GrowthRhythm::Rhythmic;
    let whorl = if last && rhythmic {
        cx.species.growth.whorl.eval(order, position).round() as u32
    } else {
        0
    };
    let leaves = u32::from(architecture.phyllotaxis_of(order).leaves_per_node);
    let count = if whorl >= 1 { whorl } else { leaves };
    let relayed = last && architecture.branching == Branching::Sympodial;
    for slot in u32::from(relayed)..count {
        let outward = frame.radial(slot, count);
        let site = BudSite {
            id: plant.next_meristem(),
            key: child_key(meristem.key, SiteKind::Lateral, meristem.nodes - 1, slot),
            kind: SiteKind::Lateral,
            order: order + 1,
            parent: Some(unit.id),
            node_index: meristem.nodes - 1,
            slot,
            position,
            arc: meristem.length,
            unit_position: f32::from(index + 1) / f32::from(unit.metamers),
            inward: clump::inward(cx, &meristem, outward),
            cycle: unit.cycle,
        };
        if let Some(target) = fate.admit(plant, &site) {
            add_lateral(plant, cx, &site, (node, outward), target);
        }
    }
}

/// Creates the bud and the resting meristem of an admitted lateral site.
fn add_lateral(
    plant: &mut Plant,
    cx: &Context,
    site: &BudSite,
    (node, outward): (NodeId, Vec3),
    target: f32,
) {
    let growth = &cx.species.growth;
    let parent = site.parent.unwrap_or(site.id);
    let bearing = plant.meristems[parent.index()];
    let mut rng = Rng::new(site.key, 0, Stream::BRANCH_ANGLE);
    let variation = growth
        .branching_angle_variation
        .eval(site.order, site.position);
    let mut angle =
        growth.branching_angle.eval(site.order, site.position) + variation * rng.signed();
    let lifespan = growth.branch_lifespan.eval(bearing.order, site.position);
    if lifespan >= 0.5 {
        let age = f32::from(cx.age.saturating_sub(site.cycle + 1));
        let relative = (age / (lifespan - 1.0).max(1.0)).min(1.0);
        angle = (angle + growth.aging_angle.eval(relative)).clamp(0.0, 180.0);
    }
    let heading = tilt(bearing.heading, outward, angle.to_radians()).normalize();
    let orientation = cx.species.architecture.axis(site.order).orientation;
    let phase = if orientation == AxisOrientation::Orthotropic {
        rng.angle()
    } else {
        0.0
    };
    let bud = plant.graph.add_bud(node, BudKind::Lateral, heading);
    plant.meristems.push(Meristem {
        key: site.key,
        kind: SiteKind::Lateral,
        parent: site.parent,
        state: MeristemState::Resting,
        order: site.order,
        born: site.cycle,
        bud,
        chain: ChainId::NONE,
        tip: plant.graph.position(node),
        heading,
        side: perpendicular(heading, bearing.heading),
        phase,
        lean: 0.0,
        nodes: 0,
        shoots: 0,
        forks: 0,
        start: 0.0,
        length: 0.0,
        target,
        attach_position: site.position,
    });
}

/// Ends the shoot of `flush`: closes the apex after its last shoot, starts the relay of
/// a sympodial axis, or tests for a fork. Both axes of a fork count one fork more than
/// the axis that forked, and an axis that has reached `fork_limit` forks no more.
fn end_shoot<F: BudFate>(
    plant: &mut Plant,
    cx: &Context,
    fate: &mut F,
    meristem: &mut Meristem,
    flush: &Flush,
    cycle: u16,
) {
    let id = flush.meristem;
    if flush.last {
        close(plant, meristem);
        return;
    }
    if flush.metamers == 0 {
        return;
    }
    let growth = &cx.species.growth;
    let (order, position) = (meristem.order, meristem.position());
    let frame = node_frame(cx, meristem);
    if cx.species.architecture.branching == Branching::Sympodial {
        let angle = growth.relay_angle.eval(order, position).to_radians();
        let heading = tilt(meristem.heading, frame.radial(0, 1), angle).normalize();
        let divergence = cx.species.architecture.phyllotaxis_of(order).divergence_deg;
        let phase = frame.azimuth + divergence.to_radians();
        let relayed = add_relay(plant, fate, (id, meristem), (heading, phase), cycle);
        close(plant, meristem);
        if relayed {
            meristem.state = MeristemState::Relayed;
        }
        return;
    }
    let probability = growth.fork_probability.eval(order, position);
    if probability <= 0.0 || meristem.forks >= growth.fork_limit {
        return;
    }
    let mut rng = meristem.rng(FORK, u64::from(meristem.nodes) << 8);
    if rng.chance(probability) {
        let angle = growth.fork_angle.eval(order, position).to_radians();
        let outward = frame.radial_at(rng.angle());
        let heading = tilt(meristem.heading, outward, angle).normalize();
        let phase = rng.angle();
        meristem.forks += 1;
        if add_relay(plant, fate, (id, meristem), (heading, phase), cycle) {
            meristem.heading = tilt(meristem.heading, -outward, angle).normalize();
            meristem.side = perpendicular(meristem.heading, meristem.side);
            if order == 0 && growth.stems < 2 {
                meristem.lean = lean_of(meristem.heading);
            }
        }
    }
}

/// Angle of the unit vector `heading` from the vertical, in radians.
fn lean_of(heading: Vec3) -> f32 {
    heading.y.clamp(-1.0, 1.0).det_acos()
}

/// Stops the apex of `meristem` for good.
fn close(plant: &mut Plant, meristem: &mut Meristem) {
    meristem.state = MeristemState::Done;
    if meristem.bud.is_some() {
        plant.graph.set_bud_state(meristem.bud, BudState::Dead);
    }
}

/// Offers a relay bud at the tip of `meristem` to the fate stage and creates it when
/// admitted. The relay continues the arc length of the axis; `phase` is the azimuth of
/// the leaves of its first node.
fn add_relay<F: BudFate>(
    plant: &mut Plant,
    fate: &mut F,
    (id, meristem): (MeristemId, &Meristem),
    (heading, phase): (Vec3, f32),
    cycle: u16,
) -> bool {
    if meristem.chain.is_none() {
        return false;
    }
    let node_index = meristem.nodes.saturating_sub(1);
    let site = BudSite {
        id: plant.next_meristem(),
        key: child_key(meristem.key, SiteKind::Relay, node_index, 0),
        kind: SiteKind::Relay,
        order: meristem.order,
        parent: Some(id),
        node_index,
        slot: 0,
        position: meristem.position(),
        arc: meristem.length,
        unit_position: 1.0,
        inward: 0.0,
        cycle,
    };
    let Some(target) = fate.admit(plant, &site) else {
        return false;
    };
    let tip = plant.graph.chain(meristem.chain).last;
    let bud = plant.graph.add_bud(tip, BudKind::Lateral, heading);
    plant.meristems.push(Meristem {
        key: site.key,
        kind: SiteKind::Relay,
        parent: Some(id),
        state: MeristemState::Resting,
        order: meristem.order,
        born: cycle,
        bud,
        chain: ChainId::NONE,
        tip: meristem.tip,
        heading,
        side: perpendicular(heading, meristem.side),
        phase,
        lean: if meristem.order == 0 && meristem.forks > 0 && meristem.lean <= 0.0 {
            lean_of(heading)
        } else {
            meristem.lean
        },
        nodes: 0,
        shoots: 0,
        forks: meristem.forks,
        start: meristem.length,
        length: meristem.length,
        target,
        attach_position: meristem.attach_position,
    });
    true
}
