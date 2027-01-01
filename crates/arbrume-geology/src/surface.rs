//! Meshes of the cliffs and of the sand, in tiles.

use std::collections::{HashMap, HashSet};

use glam::{Vec2, Vec3};
use rayon::prelude::*;

use crate::cliff::{Block, Cliffs, Skin};

/// Cells along a side of the blocks of space that are meshed one by one.
const SIDE: usize = 32;
/// Corners along a side: the cells, one more ring on each side, and the closing corner.
const CORNERS: usize = SIDE + 3;
/// Distance from the surface, in meters, past which nothing shows between two samples.
const CLEAR: f32 = 3.4;

/// A mesh: points, normals, what each point is made of, and triangles that turn
/// counterclockwise seen from outside.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Surface {
    /// Points in meters, `y` up from the sea.
    pub points: Vec<Vec3>,
    /// Unit normals.
    pub normals: Vec<Vec3>,
    /// Material of each point.
    pub skins: Vec<Skin>,
    /// Three indices per triangle.
    pub triangles: Vec<u32>,
}

/// The first point of the piece that holds point `i`.
fn head(up: &mut [u32], mut i: u32) -> u32 {
    while up[i as usize] != i {
        up[i as usize] = up[up[i as usize] as usize];
        i = up[i as usize];
    }
    i
}

impl Surface {
    /// Joins meshes whose points along their seams are the same to the last bit, and leaves out
    /// the pieces that hang loose: those less than `least` meters across. Fallen blocks stay.
    #[must_use]
    pub fn joined(parts: &[Self], least: f32) -> Self {
        let mut whole = Self::default();
        let mut own: HashMap<[u32; 3], u32> = HashMap::new();
        for part in parts {
            let new: Vec<u32> = (0..part.points.len())
                .map(|i| {
                    let key = part.points[i].to_array().map(f32::to_bits);
                    *own.entry(key).or_insert_with(|| {
                        whole.points.push(part.points[i]);
                        whole.normals.push(part.normals[i]);
                        whole.skins.push(part.skins[i]);
                        whole.points.len() as u32 - 1
                    })
                })
                .collect();
            (whole.triangles).extend(part.triangles.iter().map(|i| new[*i as usize]));
        }
        whole.drop_loose(least);
        whole
    }

    /// Takes out the triangles of pieces less than `least` meters across, fallen blocks aside.
    fn drop_loose(&mut self, least: f32) {
        let mut up: Vec<u32> = (0..self.points.len() as u32).collect();
        for t in self.triangles.chunks(3) {
            for other in [t[1], t[2]] {
                let (a, b) = (head(&mut up, t[0]), head(&mut up, other));
                up[a.max(b) as usize] = a.min(b);
            }
        }
        let mut boxes: HashMap<u32, (Vec3, Vec3)> = HashMap::new();
        for (i, p) in self.points.iter().enumerate() {
            let held = boxes
                .entry(head(&mut up, i as u32))
                .or_insert((Vec3::MAX, Vec3::MIN));
            *held = (held.0.min(*p), held.1.max(*p));
        }
        let blocks: HashSet<u32> = (0..self.points.len())
            .filter(|i| self.skins[*i].fallen)
            .map(|i| head(&mut up, i as u32))
            .collect();
        let kept = |i: u32, up: &mut Vec<u32>| {
            let piece = head(up, i);
            let (low, high) = boxes[&piece];
            (high - low).max_element() >= least || blocks.contains(&piece)
        };
        self.triangles = (self.triangles.chunks(3))
            .filter(|t| kept(t[0], &mut up))
            .flatten()
            .copied()
            .collect();
    }
}

impl Cliffs {
    /// The surface of the rock between two corners, in cells of `cell` meters, by surface nets
    /// (Gibson 1998). One mesh per block of 32 cells that holds any; neighbours share the
    /// places of the points along their seam.
    #[must_use]
    pub fn mesh(&self, low: Vec3, high: Vec3, cell: f32) -> Vec<Surface> {
        let side = SIDE as f32 * cell;
        let count = ((high - low) / side).ceil().max(Vec3::ONE);
        let [nx, ny, nz] = count.to_array().map(|v| v as usize);
        (0..nx * ny * nz)
            .into_par_iter()
            .filter_map(|i| {
                let block = [i % nx, i / nx % ny, i / nx / ny].map(|b| b * SIDE);
                let net = Net::new(
                    self,
                    Grid {
                        low,
                        cell,
                        first: block,
                    },
                )?;
                let surface = net.surface(self);
                (!surface.triangles.is_empty()).then_some(surface)
            })
            .collect()
    }

    /// The sand between two corners in plan, in cells of `cell` meters, where it lies over the
    /// rock.
    #[must_use]
    pub fn sand(&self, low: Vec2, high: Vec2, cell: f32) -> Surface {
        let coast = self.coast();
        let [nx, nz] = ((high - low) / cell)
            .ceil()
            .to_array()
            .map(|v| v as usize + 1);
        let place = |i: usize| low + Vec2::new((i % nx) as f32, (i / nx) as f32) * cell;
        let height = |at: Vec2| coast.sand.at(at);
        let shows = |i: usize| {
            let at = place(i);
            height(at) > coast.floor.at(at) - 1.2 && coast.water.at(at) > -2.5
        };
        let mut own = vec![u32::MAX; nx * nz];
        let mut out = Surface::default();
        for (j, i) in (0..nz - 1).flat_map(|j| (0..nx - 1).map(move |i| (j, i))) {
            let quad = [
                j * nx + i,
                (j + 1) * nx + i,
                (j + 1) * nx + i + 1,
                j * nx + i + 1,
            ];
            if !quad.iter().all(|k| shows(*k)) {
                continue;
            }
            let quad = quad.map(|k| {
                if own[k] == u32::MAX {
                    own[k] = out.points.len() as u32;
                    let at = place(k);
                    let slope =
                        |way: Vec2| (height(at - way * cell) - height(at + way * cell)) * 0.5;
                    out.points.push(Vec3::new(at.x, height(at), at.y));
                    let normal = Vec3::new(slope(Vec2::X), cell, slope(Vec2::Y));
                    out.normals.push(normal.normalize());
                    out.skins.push(self.grains(at));
                }
                own[k]
            });
            out.triangles
                .extend([quad[0], quad[1], quad[2], quad[0], quad[2], quad[3]]);
        }
        out
    }

    fn grains(&self, at: Vec2) -> Skin {
        let tone = arbrume_core::noise3::fbm3((at / 6.0).extend(0.0), 3, self.rock().seed(70));
        Skin {
            color: crate::rock::blend(self.sand_colors(), (0.5 + 0.6 * tone).clamp(0.0, 1.0)),
            stratum: 0.0,
            fill: 0.0,
            soil: 0.0,
            fallen: false,
        }
    }
}

/// Where the corners of a block lie. Neighbours count from the same `low`, so that the points on
/// their seam are the same to the last bit.
#[derive(Debug, Clone, Copy)]
struct Grid {
    low: Vec3,
    cell: f32,
    /// Count of cells from `low` to the first one that the block meshes.
    first: [usize; 3],
}

impl Grid {
    /// The place of corner `i`, `j`, `k` of the block, which starts one cell early, moved by
    /// `more` cells.
    fn place(&self, corner: [usize; 3], more: Vec3) -> Vec3 {
        let [x, y, z] = std::array::from_fn(|a| (self.first[a] + corner[a]) as f32 - 1.0);
        self.low + (Vec3::new(x, y, z) + more) * self.cell
    }
}

/// The samples of one block of space.
struct Net {
    grid: Grid,
    field: Vec<f32>,
}

fn corner(i: usize, j: usize, k: usize) -> usize {
    (k * CORNERS + i) * CORNERS + j
}

impl Net {
    /// Samples a block, or tells that no surface passes through it.
    fn new(cliffs: &Cliffs, grid: Grid) -> Option<Self> {
        let (from, cell) = (grid.place([1; 3], Vec3::ZERO), grid.cell);
        let side = SIDE as f32 * cell;
        let middle = from + 0.5 * side;
        let near: Vec<Block> = (cliffs.blocks().iter())
            .filter(|b| {
                let q = (b.center - middle).abs() - 0.5 * side - 2.0 * cell;
                q.max(Vec3::ZERO).length() < b.reach()
            })
            .copied()
            .collect();
        if near.is_empty() && !crossed(cliffs, from, side) {
            return None;
        }
        let mut field = vec![0.0; CORNERS * CORNERS * CORNERS];
        for (n, line) in field.chunks_mut(CORNERS).enumerate() {
            let at = |j| grid.place([n % CORNERS, j, n / CORNERS], Vec3::ZERO);
            let column = cliffs.column(Vec2::new(at(0).x, at(0).z));
            for (j, slot) in line.iter_mut().enumerate() {
                *slot = cliffs.solid(&column, at(j).y, &near);
            }
        }
        Some(Self { grid, field })
    }

    fn surface(&self, cliffs: &Cliffs) -> Surface {
        let cells = CORNERS - 1;
        let mut out = Surface::default();
        let mut own = vec![u32::MAX; self.field.len()];
        for (i, j, k) in steps(0, cells) {
            if let Some((within, normal)) = self.point([i, j, k]) {
                own[corner(i, j, k)] = out.points.len() as u32;
                let p = self.grid.place([i, j, k], within);
                out.points.push(p);
                out.normals.push(normal);
                out.skins.push(cliffs.skin(p, normal));
            }
        }
        for (i, j, k) in steps(1, SIDE + 1) {
            self.quads([i, j, k], &own, &mut out.triangles);
        }
        out
    }

    /// Where the surface crosses a cell, from its first corner in cells, and the normal there.
    fn point(&self, cell: [usize; 3]) -> Option<(Vec3, Vec3)> {
        let side = |n: usize| [n & 1, n >> 1 & 1, n >> 2];
        let value: [f32; 8] = std::array::from_fn(|n| {
            let [x, y, z] = side(n);
            self.field[corner(cell[0] + x, cell[1] + y, cell[2] + z)]
        });
        let place = |n: usize| Vec3::from_array(side(n).map(|v| v as f32));
        let (mut sum, mut hits) = (Vec3::ZERO, 0.0);
        for (from, way) in (0..8).flat_map(|from| [1, 2, 4].map(|way| (from, way))) {
            let to = from | way;
            if from & way == 0 && (value[from] < 0.0) != (value[to] < 0.0) {
                let share = value[from] / (value[from] - value[to]);
                sum += place(from).lerp(place(to), share);
                hits += 1.0;
            }
        }
        if hits == 0.0 {
            return None;
        }
        let normal = (0..8)
            .map(|n| (place(n) * 2.0 - 1.0) * value[n])
            .sum::<Vec3>();
        Some((sum / hits, normal.normalize_or(Vec3::Y)))
    }

    /// The faces about the edges that start at a corner, along `x`, `y` and `z`.
    fn quads(&self, from: [usize; 3], own: &[u32], triangles: &mut Vec<u32>) {
        let at = |step: [usize; 3]| corner(from[0] + step[0], from[1] + step[1], from[2] + step[2]);
        let before = |s: [usize; 3]| own[corner(from[0] - s[0], from[1] - s[1], from[2] - s[2])];
        let here = self.field[at([0; 3])] < 0.0;
        let rings = [
            ([1, 0, 0], [[0, 1, 1], [0, 0, 1], [0, 0, 0], [0, 1, 0]]),
            ([0, 1, 0], [[1, 0, 1], [1, 0, 0], [0, 0, 0], [0, 0, 1]]),
            ([0, 0, 1], [[1, 1, 0], [0, 1, 0], [0, 0, 0], [1, 0, 0]]),
        ];
        for (end, ring) in rings {
            if here == (self.field[at(end)] < 0.0) {
                continue;
            }
            let quad = ring.map(before);
            let order = if here {
                [0, 1, 2, 0, 2, 3]
            } else {
                [0, 2, 1, 0, 3, 2]
            };
            triangles.extend(order.map(|n| quad[n]));
        }
    }
}

fn steps(from: usize, to: usize) -> impl Iterator<Item = (usize, usize, usize)> {
    (from..to).flat_map(move |k| (from..to).flat_map(move |i| (from..to).map(move |j| (i, j, k))))
}

/// Whether a surface may pass through a block of space, from samples two meters apart.
fn crossed(cliffs: &Cliffs, from: Vec3, side: f32) -> bool {
    let steps = (side / 2.0).ceil() as usize;
    let step = side / steps as f32;
    let (mut out, mut inside) = (false, false);
    for n in 0..(steps + 1) * (steps + 1) {
        let q = Vec2::new((n % (steps + 1)) as f32, (n / (steps + 1)) as f32) * step;
        let column = cliffs.column(Vec2::new(from.x, from.z) + q);
        for j in 0..=steps {
            let d = cliffs.solid(&column, from.y + j as f32 * step, &[]);
            if d.abs() < CLEAR {
                return true;
            }
            out |= d > 0.0;
            inside |= d < 0.0;
        }
    }
    out && inside
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coast::Coast;
    use crate::region::Region;
    use crate::rock::Rock;

    fn cliffs() -> Cliffs {
        let region = Region::named("algarve_like").unwrap();
        let rock = Rock::new(&region, 7).unwrap();
        let size = Vec2::new(96.0, 180.0);
        let coast = Coast::cut(&rock, Vec2::ZERO, size, 1.0, |at| at.y > 156.0).unwrap();
        Cliffs::new(rock, coast).unwrap()
    }

    #[test]
    fn the_mesh_is_closed_and_faces_out() {
        let cliffs = cliffs();
        let (low, high) = (Vec3::new(16.0, -16.0, 64.0), Vec3::new(80.0, 48.0, 128.0));
        let whole = Surface::joined(&cliffs.mesh(low, high, 0.5), 0.0);
        assert!(whole.triangles.len() > 30_000);
        let key = |i: u32| whole.points[i as usize].to_array().map(f32::to_bits);
        let mut edges: HashMap<_, i32> = HashMap::new();
        let mut good = 0;
        for t in whole.triangles.chunks(3) {
            let corner = |n: usize| whole.points[t[n] as usize];
            let face = (corner(1) - corner(0)).cross(corner(2) - corner(0));
            good += usize::from(face.dot(whole.normals[t[0] as usize]) >= 0.0);
            for pair in [[t[0], t[1]], [t[1], t[2]], [t[2], t[0]]] {
                let ends = pair.map(key);
                let ends = [ends[0].min(ends[1]), ends[0].max(ends[1])];
                *edges.entry(ends).or_default() += 1;
            }
        }
        assert!(good as f32 > 0.97 * whole.triangles.len() as f32 / 3.0);
        let inner = |p: &[u32; 3]| {
            let p = Vec3::from_array(p.map(f32::from_bits));
            p.cmpgt(low + 1.0).all() && p.cmplt(high - 1.0).all()
        };
        let torn = (edges.iter())
            .filter(|(ends, n)| ends.iter().all(inner) && *n % 2 != 0)
            .count();
        assert_eq!(torn, 0, "of {} edges", edges.len());
    }

    #[test]
    fn the_same_seed_gives_the_same_cliffs() {
        let (low, high) = (Vec3::new(32.0, 0.0, 80.0), Vec3::new(64.0, 16.0, 112.0));
        assert_eq!(cliffs().mesh(low, high, 0.5), cliffs().mesh(low, high, 0.5));
    }

    #[test]
    fn the_land_stands_under_its_soil_and_sand_fills_the_coves() {
        let cliffs = cliffs();
        let coast = cliffs.coast();
        let inmost = (0..coast.cliff.data.len())
            .max_by(|a, b| coast.cliff.data[*a].total_cmp(&coast.cliff.data[*b]))
            .unwrap();
        let (at, top) = (coast.cliff.place(inmost), coast.ground.data[inmost]);
        let deep = cliffs.distance(Vec3::new(at.x, top - 4.0, at.y));
        let far = coast.cliff.data[inmost];
        assert!(far > crate::coast::STOUT, "{far} m from the cliff at {at}");
        assert!(deep < 0.0, "{deep} at {at}, {far} m from the cliff");
        assert!(cliffs.distance(Vec3::new(at.x, top + 4.0, at.y)) > 0.0);
        let sand = cliffs.sand(Vec2::ZERO, Vec2::new(96.0, 180.0), 1.0);
        assert_ne!(sand.triangles.len(), 0);
    }

    #[test]
    fn pieces_that_hang_loose_are_left_out() {
        let triangle = |size: f32, x: f32| Surface {
            points: [Vec3::ZERO, Vec3::X, Vec3::Z]
                .map(|p| p * size + Vec3::X * x)
                .to_vec(),
            normals: vec![Vec3::Y; 3],
            skins: vec![cliffs().skin(Vec3::ZERO, Vec3::Y); 3],
            triangles: vec![0, 1, 2],
        };
        let parts = [triangle(1.0, 0.0), triangle(20.0, 50.0)];
        assert_eq!(Surface::joined(&parts, 8.0).triangles, [3, 4, 5]);
        assert_eq!(Surface::joined(&parts, 0.0).triangles.len(), 6);
    }

    #[test]
    fn a_block_that_lies_on_the_sand_stays() {
        let cliffs = cliffs();
        let coast = cliffs.coast();
        let on_sand = |b: &&Block| {
            let at = Vec2::new(b.center.x, b.center.z);
            let low = b.center.y - b.reach();
            low > coast.floor.at(at) + 1.0 && coast.cliff.at(at) < -b.reach() - 2.0
        };
        let block = (cliffs.blocks().iter().find(on_sand)).expect("a block on sand");
        let ball = Vec3::splat(block.reach() + 1.0);
        let parts = cliffs.mesh(block.center - ball, block.center + ball, 0.25);
        let whole = Surface::joined(&parts, 8.0);
        let near = |i: &u32| whole.points[*i as usize].distance(block.center) < block.reach();
        assert!(whole.triangles.iter().any(near));
    }
}
