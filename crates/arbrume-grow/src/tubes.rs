//! Tubes: a volume made of tapered capsules, such as the wood of a grown plant.
//!
//! [`Tubes`] holds one capsule per internode: a segment with a radius at each end,
//! the radius interpolated along it. The distance from a point to one capsule is the
//! distance to the nearest point of its segment less the radius there, a close
//! approximation of the distance to a tapered capsule when the taper is small, as it is
//! for an internode. The volume is the union of the capsules.
//!
//! The capsules are listed in a sparse grid of cubic cells: each capsule in every cell
//! its bounding box overlaps. A distance query visits the cells in rings of growing
//! Chebyshev distance around the cell of the point and stops after ring `k` as soon as
//! the nearest capsule found is within `k` cells, which makes it exact; it stops at ring
//! [`MAX_RING`] with a lower bound, and a point farther than that from the bounding box
//! of all the capsules gets the distance to that box, also a lower bound. Queries near
//! the wood, the only ones a climbing shoot needs exactly, visit a few cells.
//!
//! [`Tubes::from_graph`] takes the wood of a plant graph: every internode that is not
//! shed, not a root and not thinner than a given radius.

use arbrume_core::graph::{Aabb, NodeFlags, NodeId, PlantGraph};
use glam::{IVec3, Vec3};

/// Rings of cells visited by a query before it settles for a lower bound.
pub const MAX_RING: i32 = 4;

/// Default edge of a cell of the grid, in meters.
pub const DEFAULT_CELL: f32 = 0.25;

/// Bits of one cell coordinate in a cell key.
const KEY_BITS: u32 = 21;

/// A union of tapered capsules. See the [module documentation](self).
#[derive(Debug, Clone, PartialEq)]
pub struct Tubes {
    starts: Vec<Vec3>,
    ends: Vec<Vec3>,
    /// Radius at the start and at the end of each capsule.
    radii: Vec<[f32; 2]>,
    bounds: Aabb,
    cell: f32,
    /// Sorted keys of the cells that hold a capsule.
    keys: Vec<u64>,
    /// Start of the capsules of each key in `items`, one more entry than `keys`.
    ranges: Vec<u32>,
    items: Vec<u32>,
}

impl Tubes {
    /// The capsules from `starts[i]` to `ends[i]` with radii `radii[i]`, in a grid of
    /// cells of edge `cell` (positive). The three slices have the same length.
    ///
    /// # Panics
    ///
    /// When the slices differ in length or hold more than `u32::MAX` capsules.
    #[must_use]
    pub fn new(starts: Vec<Vec3>, ends: Vec<Vec3>, radii: Vec<[f32; 2]>, cell: f32) -> Self {
        assert!(starts.len() == ends.len() && ends.len() == radii.len());
        let count = u32::try_from(starts.len()).expect("fewer than 2^32 capsules");
        let boxes: Vec<Aabb> = (0..count as usize)
            .map(|i| capsule_box(starts[i], ends[i], radii[i]))
            .collect();
        let bounds = boxes.iter().fold(
            Aabb {
                min: Vec3::splat(f32::MAX),
                max: Vec3::splat(f32::MIN),
            },
            |all, b| Aabb {
                min: all.min.min(b.min),
                max: all.max.max(b.max),
            },
        );
        let mut tubes = Self {
            starts,
            ends,
            radii,
            bounds,
            cell,
            keys: Vec::new(),
            ranges: Vec::new(),
            items: Vec::new(),
        };
        tubes.index(&boxes);
        tubes
    }

    /// The wood of `graph` moved by `offset`: one capsule per internode that is not
    /// shed, not a root and whose radius at its tip is at least `min_radius`.
    #[must_use]
    pub fn from_graph(graph: &PlantGraph, offset: Vec3, min_radius: f32) -> Self {
        let radii = graph.radii();
        let flags = graph.flags();
        let (mut starts, mut ends, mut ends_radii) = (Vec::new(), Vec::new(), Vec::new());
        for node in graph.node_ids() {
            let index = node.index();
            let wood = !graph.is_shed(node) && !flags[index].contains(NodeFlags::ROOT);
            if !wood || radii[index] < min_radius {
                continue;
            }
            let parent = graph.parent(node).map_or(index, NodeId::index);
            let base_radius = radii[parent].max(radii[index]);
            starts.push(graph.proximal(node) + offset);
            ends.push(graph.position(node) + offset);
            ends_radii.push([base_radius, radii[index]]);
        }
        Self::new(starts, ends, ends_radii, DEFAULT_CELL)
    }

    /// The same capsules with every point mapped by `map`, which must keep distances
    /// (a translation, a rotation or a reflection).
    #[must_use]
    pub fn mapped(&self, map: impl Fn(Vec3) -> Vec3) -> Self {
        let starts = self.starts.iter().map(|&p| map(p)).collect();
        let ends = self.ends.iter().map(|&p| map(p)).collect();
        Self::new(starts, ends, self.radii.clone(), self.cell)
    }

    /// Number of capsules.
    #[must_use]
    pub fn len(&self) -> usize {
        self.starts.len()
    }

    /// Whether there is no capsule.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.starts.is_empty()
    }

    /// The capsules: start, end and the radius at each.
    pub fn capsules(&self) -> impl Iterator<Item = (Vec3, Vec3, [f32; 2])> + '_ {
        (0..self.len()).map(|i| (self.starts[i], self.ends[i], self.radii[i]))
    }

    /// Bounding box of all the capsules.
    #[must_use]
    pub const fn bounds(&self) -> Aabb {
        self.bounds
    }

    /// Signed distance from `point` to the surface, negative inside: exact within
    /// [`MAX_RING`] cells of the wood, a lower bound farther. [`f32::MAX`] when empty.
    #[must_use]
    pub fn distance(&self, point: Vec3) -> f32 {
        if self.is_empty() {
            return f32::MAX;
        }
        let far = MAX_RING as f32 * self.cell;
        let box_distance = self.box_distance(point);
        if box_distance > far {
            return box_distance;
        }
        self.search(point, far)
            .map_or(far, |(distance, _)| distance)
    }

    /// The signed distance from `point` to the surface when it is at most `limit`,
    /// `None` when it is larger. Visits only the cells within `limit` of the point.
    #[must_use]
    pub fn within(&self, point: Vec3, limit: f32) -> Option<f32> {
        self.nearest(point, limit).map(|(distance, _)| distance)
    }

    /// The signed distance from `point` to the surface and the outward unit normal
    /// there, when the distance is at most `limit`: the direction from the axis of the
    /// nearest capsule to the point, `None` on the axis itself.
    #[must_use]
    pub fn nearest(&self, point: Vec3, limit: f32) -> Option<(f32, Option<Vec3>)> {
        if self.is_empty() || self.box_distance(point) > limit {
            return None;
        }
        let far = MAX_RING as f32 * self.cell;
        let (distance, capsule) = if limit < far {
            self.search(point, limit)?
        } else {
            let found = self.search(point, far)?;
            (found.0 <= limit).then_some(found)?
        };
        let (axis_point, _) = self.closest_on_axis(capsule, point);
        Some((distance, (point - axis_point).try_normalize()))
    }

    /// Distance from `point` to the bounding box of all the capsules.
    fn box_distance(&self, point: Vec3) -> f32 {
        let outside = (self.bounds.min - point).max(point - self.bounds.max);
        outside.max(Vec3::ZERO).length()
    }

    /// The nearest capsule to `point` and its distance, when it is at most `limit`.
    /// Rings of cells are visited until the cube they cover holds the sphere of the
    /// best distance found, or of `limit`.
    fn search(&self, point: Vec3, limit: f32) -> Option<(f32, u32)> {
        let local = (point - self.bounds.min) / self.cell;
        let center = local.floor();
        let inner = (local - center).min(center + 1.0 - local).min_element() * self.cell;
        let center = center.as_ivec3();
        let mut best = (f32::MAX, u32::MAX);
        for ring in 0..=MAX_RING {
            self.visit_ring(center, ring, |capsule| {
                let distance = self.capsule_distance(capsule, point);
                let order = distance.total_cmp(&best.0).then(capsule.cmp(&best.1));
                if order.is_lt() {
                    best = (distance, capsule);
                }
            });
            let covered = (ring as f32).mul_add(self.cell, inner);
            if best.0 <= covered || limit < covered {
                break;
            }
        }
        (best.0 <= limit).then_some(best)
    }

    /// The point of the axis of capsule `index` nearest `point` and its parameter.
    #[inline]
    fn closest_on_axis(&self, index: u32, point: Vec3) -> (Vec3, f32) {
        let i = index as usize;
        let start = self.starts[i];
        let axis = self.ends[i] - start;
        let length_sq = axis.length_squared();
        let t = if length_sq > 0.0 {
            ((point - start).dot(axis) / length_sq).clamp(0.0, 1.0)
        } else {
            0.0
        };
        (start + axis * t, t)
    }

    /// Distance from `point` to capsule `index`.
    #[inline]
    fn capsule_distance(&self, index: u32, point: Vec3) -> f32 {
        let [r0, r1] = self.radii[index as usize];
        let (axis_point, t) = self.closest_on_axis(index, point);
        point.distance(axis_point) - (r1 - r0).mul_add(t, r0)
    }

    /// Cell of `point`, counted from the corner of the bounding box.
    fn cell_of(&self, point: Vec3) -> IVec3 {
        ((point - self.bounds.min) / self.cell).floor().as_ivec3()
    }

    /// Calls `visit` with every capsule listed in a cell at Chebyshev distance `ring`
    /// from `center`; a capsule in several cells is visited once per cell.
    fn visit_ring(&self, center: IVec3, ring: i32, mut visit: impl FnMut(u32)) {
        for dz in -ring..=ring {
            for dy in -ring..=ring {
                let face = dz.abs() == ring || dy.abs() == ring;
                let step = if face { 1 } else { (2 * ring).max(1) };
                let mut dx = -ring;
                while dx <= ring {
                    self.visit_cell(center + IVec3::new(dx, dy, dz), &mut visit);
                    dx += step;
                }
            }
        }
    }

    /// Calls `visit` with every capsule listed in `cell`.
    fn visit_cell(&self, cell: IVec3, visit: &mut impl FnMut(u32)) {
        let Some(key) = key(cell) else {
            return;
        };
        if let Ok(slot) = self.keys.binary_search(&key) {
            let range = self.ranges[slot] as usize..self.ranges[slot + 1] as usize;
            self.items[range].iter().for_each(|&capsule| visit(capsule));
        }
    }

    /// Lists every capsule in the cells its box `boxes[i]` overlaps.
    fn index(&mut self, boxes: &[Aabb]) {
        let mut pairs: Vec<(u64, u32)> = Vec::new();
        for (capsule, b) in (0_u32..).zip(boxes) {
            let (low, high) = (self.cell_of(b.min), self.cell_of(b.max));
            let cells = (low.z..=high.z).flat_map(|z| {
                (low.y..=high.y)
                    .flat_map(move |y| (low.x..=high.x).map(move |x| IVec3::new(x, y, z)))
            });
            pairs.extend(cells.filter_map(key).map(|key| (key, capsule)));
        }
        pairs.sort_unstable();
        self.items = pairs.iter().map(|&(_, capsule)| capsule).collect();
        self.keys.clear();
        self.ranges.clear();
        for (slot, &(key, _)) in (0_u32..).zip(&pairs) {
            if self.keys.last() != Some(&key) {
                self.keys.push(key);
                self.ranges.push(slot);
            }
        }
        self.ranges
            .push(u32::try_from(pairs.len()).expect("fewer than 2^32 cell entries"));
    }
}

/// Bounding box of one capsule.
fn capsule_box(start: Vec3, end: Vec3, [r0, r1]: [f32; 2]) -> Aabb {
    let r = r0.max(r1);
    Aabb {
        min: start.min(end) - Vec3::splat(r),
        max: start.max(end) + Vec3::splat(r),
    }
}

/// Key of `cell`, `None` outside the cells a key can name.
fn key(cell: IVec3) -> Option<u64> {
    let limit = 1_i32 << KEY_BITS;
    if cell.min_element() < 0 || cell.max_element() >= limit {
        return None;
    }
    let [x, y, z] = cell.to_array().map(i64::from).map(i64::unsigned_abs);
    Some((z << (2 * KEY_BITS)) | (y << KEY_BITS) | x)
}

#[cfg(test)]
mod tests {
    use super::{DEFAULT_CELL, MAX_RING, Tubes};
    use glam::Vec3;

    fn brute(tubes: &Tubes, point: Vec3) -> f32 {
        tubes
            .capsules()
            .map(|(a, b, [r0, r1])| {
                let axis = b - a;
                let t = ((point - a).dot(axis) / axis.length_squared()).clamp(0.0, 1.0);
                point.distance(a + axis * t) - (r0 + (r1 - r0) * t)
            })
            .fold(f32::MAX, f32::min)
    }

    fn y_shape() -> Tubes {
        let fork = Vec3::new(0.0, 2.0, 0.0);
        Tubes::new(
            vec![Vec3::ZERO, fork, fork],
            vec![fork, Vec3::new(1.2, 3.5, 0.3), Vec3::new(-0.9, 3.2, -0.4)],
            vec![[0.3, 0.25], [0.15, 0.05], [0.12, 0.04]],
            DEFAULT_CELL,
        )
    }

    #[test]
    fn distance_is_exact_near_the_wood_and_a_lower_bound_far() {
        let tubes = y_shape();
        let exact = MAX_RING as f32 * DEFAULT_CELL;
        for i in 0..2000_u32 {
            let f = |k: u32| ((i.wrapping_mul(k) % 1000) as f32 / 1000.0).mul_add(6.0, -3.0);
            let point = Vec3::new(f(7919), f(104_729).abs() + 0.5 * f(31), f(1_299_709));
            let want = brute(&tubes, point);
            let got = tubes.distance(point);
            if want <= exact {
                assert!((got - want).abs() < 1e-5, "{point}: {got} vs {want}");
            } else {
                assert!(got <= want + 1e-5, "{point}: {got} vs {want}");
            }
        }
    }

    #[test]
    fn inside_is_negative_and_mapping_keeps_distances() {
        let tubes = y_shape();
        assert!(tubes.distance(Vec3::new(0.0, 1.0, 0.0)) < -0.2);
        let by = Vec3::new(5.0, -1.0, 2.0);
        let moved = tubes.mapped(|p| p + by);
        let point = Vec3::new(0.4, 1.0, 0.1);
        assert!((moved.distance(point + by) - tubes.distance(point)).abs() < 1e-5);
        assert!(Tubes::new(vec![], vec![], vec![], 0.25).distance(point) >= f32::MAX);
        let (_, normal) = tubes.nearest(Vec3::new(0.5, 1.0, 0.0), 1.0).unwrap();
        assert!(normal.unwrap().distance(Vec3::X) < 1e-5);
        for limit in [0.0, 0.1, 0.3, 0.6, 0.95] {
            for y in [-0.5, 1.0, 2.2, 3.0, 4.5] {
                let point = Vec3::new(0.35, y, 0.1);
                let want = tubes.distance(point);
                let got = tubes.within(point, limit);
                let want = (want <= limit).then_some(want.to_bits());
                assert_eq!(got.map(f32::to_bits), want, "{point} {limit}");
            }
        }
    }
}
