//! Simplification of dense meshes with quadric error metrics (Garland and Heckbert 1997).
//!
//! A vertex is only ever moved onto a neighbour, so what is left is a subset of the
//! vertices, each with its own normal, colour and texture coordinates, and every coarser
//! level uses vertices of the finer one. Borders are held by planes standing on them, and
//! the two sides of a texture seam move together.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use glam::{DVec3, Vec3};

/// A sum of squared distances to planes, each weighted by an area.
#[derive(Debug, Clone, Copy, Default)]
struct Quadric([f64; 10]);

impl Quadric {
    fn plane(normal: DVec3, point: DVec3, weight: f64) -> Self {
        let (n, d) = (normal, -normal.dot(point));
        Self(
            [
                n.x * n.x,
                n.x * n.y,
                n.x * n.z,
                n.x * d,
                n.y * n.y,
                n.y * n.z,
                n.y * d,
                n.z * n.z,
                n.z * d,
                d * d,
            ]
            .map(|v| v * weight),
        )
    }

    fn add(&mut self, other: &Self) {
        for (a, b) in self.0.iter_mut().zip(other.0) {
            *a += b;
        }
    }

    fn error(&self, at: DVec3) -> f64 {
        let [xx, xy, xz, xw, yy, yz, yw, zz, zw, ww] = self.0;
        let row_x = xx * at.x + 2.0 * (xy * at.y + xz * at.z + xw);
        let row_y = yy * at.y + 2.0 * (yz * at.z + yw);
        let row_z = zz * at.z + 2.0 * zw;
        (row_x * at.x + row_y * at.y + row_z * at.z + ww).max(0.0)
    }

    /// Total weight of the planes.
    fn weight(&self) -> f64 {
        self.0[0] + self.0[4] + self.0[7]
    }
}

/// Positive floats as keys that sort like them.
fn key(cost: f64) -> u32 {
    (cost as f32).max(0.0).to_bits()
}

/// A mesh being simplified. Places are vertices with `weld[v] == v`.
#[derive(Debug)]
pub struct Simplifier<'a> {
    pos: &'a [Vec3],
    weld: &'a [u32],
    tris: Vec<[u32; 3]>,
    live: Vec<bool>,
    count: usize,
    around: Vec<Vec<u32>>,
    quadrics: Vec<Quadric>,
    /// Factor on the error of each place.
    weight: Vec<f32>,
    border: Vec<bool>,
    stamp: Vec<u32>,
    heap: BinaryHeap<Reverse<(u32, u32, u32, u32)>>,
    /// Largest error so far, in meters.
    pub error: f32,
}

impl<'a> Simplifier<'a> {
    /// Prepares the mesh; `weight` is the importance of the error at each vertex.
    pub fn new(pos: &'a [Vec3], weld: &'a [u32], tris: Vec<[u32; 3]>, weight: Vec<f32>) -> Self {
        let n = pos.len();
        let mut this = Self {
            pos,
            weld,
            live: vec![true; tris.len()],
            count: tris.len(),
            around: vec![Vec::new(); n],
            quadrics: vec![Quadric::default(); n],
            weight,
            border: vec![false; n],
            stamp: vec![0; n],
            heap: BinaryHeap::new(),
            tris,
            error: 0.0,
        };
        for t in 0..this.tris.len() {
            let places = this.places(t);
            if places[0] == places[1] || places[1] == places[2] || places[0] == places[2] {
                this.live[t] = false;
                this.count -= 1;
                continue;
            }
            for p in places {
                this.around[p as usize].push(t as u32);
            }
        }
        this.faces();
        this.borders();
        for p in 0..n as u32 {
            this.offer(p);
        }
        this
    }

    fn places(&self, t: usize) -> [u32; 3] {
        self.tris[t].map(|v| self.weld[v as usize])
    }

    fn at(&self, p: u32) -> DVec3 {
        self.pos[p as usize].as_dvec3()
    }

    /// Twice the area vector of a triangle.
    fn area(&self, t: usize) -> DVec3 {
        let [a, b, c] = self.places(t).map(|p| self.at(p));
        (b - a).cross(c - a)
    }

    fn faces(&mut self) {
        for t in (0..self.tris.len())
            .filter(|t| self.live[*t])
            .collect::<Vec<_>>()
        {
            let area = self.area(t);
            let places = self.places(t);
            let q = Quadric::plane(
                area.normalize_or_zero(),
                self.at(places[0]),
                area.length() / 6.0,
            );
            for p in places {
                self.quadrics[p as usize].add(&q);
            }
        }
    }

    /// The live triangles holding both places.
    fn shared(&self, a: u32, b: u32) -> impl Iterator<Item = usize> + '_ {
        self.around[a as usize]
            .iter()
            .map(|t| *t as usize)
            .filter(move |t| self.live[*t] && self.places(*t).contains(&b))
    }

    fn borders(&mut self) {
        for t in 0..self.tris.len() {
            if !self.live[t] {
                continue;
            }
            let places = self.places(t);
            for k in 0..3 {
                let (a, b) = (places[k], places[(k + 1) % 3]);
                if self.shared(a, b).count() != 1 {
                    continue;
                }
                let along = self.at(b) - self.at(a);
                let wall = along.cross(self.area(t)).normalize_or_zero();
                let q = Quadric::plane(wall, self.at(a), along.length_squared());
                for p in [a, b] {
                    self.quadrics[p as usize].add(&q);
                    self.border[p as usize] = true;
                }
            }
        }
    }

    /// The places next to `p`, in increasing order.
    fn neighbours(&self, p: u32) -> Vec<u32> {
        let mut out: Vec<u32> = self.around[p as usize]
            .iter()
            .filter(|t| self.live[**t as usize])
            .flat_map(|t| self.places(*t as usize))
            .filter(|q| *q != p)
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Puts the best move of `p` on the heap.
    fn offer(&mut self, p: u32) {
        let from = &self.quadrics[p as usize];
        let near = self.neighbours(p);
        let mut moves: Vec<(u32, u32)> = near
            .iter()
            .map(|q| {
                let to = self.at(*q);
                let mut sum = *from;
                sum.add(&self.quadrics[*q as usize]);
                // The length keeps the triangles of flat faces even.
                let length = (to - self.at(p)).length_squared();
                let cost = sum.error(to) + 1e-7 * length * length;
                (key(cost * f64::from(self.weight[p as usize])), *q)
            })
            .collect();
        moves.sort_unstable();
        let best = moves.into_iter().find(|(_, q)| self.allowed(p, *q, &near));
        self.stamp[p as usize] += 1;
        if let Some((cost, q)) = best {
            self.heap
                .push(Reverse((cost, p, q, self.stamp[p as usize])));
        }
    }

    /// Which vertex of `b` takes the place of each vertex of `a`, `None` when a side of
    /// a seam would have none.
    fn wedges(&self, a: u32, b: u32) -> Option<Vec<(u32, u32)>> {
        let mut map: Vec<(u32, u32)> = Vec::with_capacity(2);
        for t in self.shared(a, b) {
            let find = |place: u32| {
                self.tris[t]
                    .into_iter()
                    .find(|v| self.weld[*v as usize] == place)
            };
            let (from, to) = (find(a)?, find(b)?);
            match map.iter().find(|(f, _)| *f == from) {
                Some((_, known)) if *known != to => return None,
                Some(_) => {}
                None => map.push((from, to)),
            }
        }
        let all = self.around[a as usize]
            .iter()
            .filter(|t| self.live[**t as usize])
            .flat_map(|t| self.tris[*t as usize])
            .filter(|v| self.weld[*v as usize] == a)
            .all(|v| map.iter().any(|(f, _)| *f == v));
        all.then_some(map)
    }

    fn allowed(&self, a: u32, b: u32, near: &[u32]) -> bool {
        let shared = self.shared(a, b).count();
        if shared == 0 || shared > 2 || (self.border[a as usize] && shared != 1) {
            return false;
        }
        let to = self.at(b);
        let kept = self.around[a as usize].iter().map(|t| *t as usize);
        let mut kept = kept.filter(|t| self.live[*t] && !self.places(*t).contains(&b));
        let upright = kept.all(|t| {
            let corners = self.places(t).map(|p| if p == a { to } else { self.at(p) });
            let after = (corners[1] - corners[0]).cross(corners[2] - corners[0]);
            let before = self.area(t);
            after.dot(before) > 0.2 * after.length() * before.length()
        });
        if !upright {
            return false;
        }
        // More common neighbours than faces would fold the surface onto itself.
        let common = self.neighbours(b);
        let common = common.iter().filter(|p| near.binary_search(p).is_ok());
        common.count() == shared && self.wedges(a, b).is_some()
    }

    fn collapse(&mut self, a: u32, b: u32) {
        let Some(map) = self.wedges(a, b) else {
            return;
        };
        for t in std::mem::take(&mut self.around[a as usize]) {
            let i = t as usize;
            if !self.live[i] {
                continue;
            }
            if self.places(i).contains(&b) {
                self.live[i] = false;
                self.count -= 1;
                continue;
            }
            for v in &mut self.tris[i] {
                if let Some((_, to)) = map.iter().find(|(from, _)| from == v) {
                    *v = *to;
                }
            }
            self.around[b as usize].push(t);
        }
        let moved = self.quadrics[a as usize];
        self.quadrics[b as usize].add(&moved);
        self.stamp[a as usize] += 1;
        let live = &self.live;
        self.around[b as usize].retain(|t| live[*t as usize]);
        for p in self.neighbours(b) {
            self.offer(p);
        }
        self.offer(b);
    }

    /// Removes the triangles of the vertices `range`, a surface of its own.
    pub fn remove(&mut self, range: std::ops::Range<u32>) {
        for (t, live) in self.tris.iter().zip(&mut self.live) {
            if *live && range.contains(&t[0]) {
                *live = false;
                self.count -= 1;
            }
        }
        for v in range {
            self.stamp[v as usize] += 1;
        }
    }

    /// Simplifies down to `target` triangles, or as far as the shape allows, and returns
    /// the triangles left.
    pub fn reduce(&mut self, target: usize) -> Vec<[u32; 3]> {
        while self.count > target {
            let Some(Reverse((cost, a, b, stamp))) = self.heap.pop() else {
                break;
            };
            if self.stamp[a as usize] != stamp {
                continue;
            }
            if !self.allowed(a, b, &self.neighbours(a)) {
                continue;
            }
            let area = self.quadrics[a as usize].weight() + self.quadrics[b as usize].weight();
            let area = area.max(1e-12) as f32;
            let weight = self.weight[a as usize].max(1e-6);
            self.error = self
                .error
                .max((f32::from_bits(cost) / area / weight).sqrt());
            self.collapse(a, b);
        }
        let live = self.tris.iter().zip(&self.live);
        live.filter(|(_, l)| **l).map(|(t, _)| *t).collect()
    }
}
