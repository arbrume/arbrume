//! The body of a dense plant: the volume its foliage closes, shrunk by a depth, as a
//! closed surface. Used by [`crate::hollow`].

use crate::Bounds3;
use crate::hollow::HollowOptions;
use arbrume_core::math::DetMath;
use arbrume_core::mesh::{PartKind, TreeMesh};
use glam::{IVec3, UVec3, Vec3};

/// Most voxels along the plant.
const MAX_CELLS: f32 = 256.0;

/// Corners of a cell, bit `k` of the index being the step along axis `k`.
const CORNERS: [IVec3; 8] = [
    IVec3::new(0, 0, 0),
    IVec3::new(1, 0, 0),
    IVec3::new(0, 1, 0),
    IVec3::new(1, 1, 0),
    IVec3::new(0, 0, 1),
    IVec3::new(1, 0, 1),
    IVec3::new(0, 1, 1),
    IVec3::new(1, 1, 1),
];

/// A closed surface, its normals pointing out.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Body {
    pub(crate) positions: Vec<Vec3>,
    pub(crate) normals: Vec<Vec3>,
    /// Share of the light around the plant that reaches each vertex.
    pub(crate) light: Vec<f32>,
    pub(crate) indices: Vec<u32>,
}

/// A regular grid of cubic voxels.
#[derive(Debug, Clone, Copy)]
struct Grid {
    origin: Vec3,
    cell: f32,
    dims: IVec3,
}

impl Grid {
    /// The grid of `cell` meters that covers `bounds` and `margin` meters around.
    fn new(bounds: &Bounds3, cell: f32, margin: f32) -> Self {
        let rim = (margin / cell).ceil() + 1.0;
        let size = (bounds.max - bounds.min) / cell;
        Self {
            origin: bounds.min - rim * cell,
            cell,
            dims: (size.ceil() + 2.0 * rim).as_ivec3() + 1,
        }
    }

    fn len(&self) -> usize {
        (self.dims.x * self.dims.y * self.dims.z) as usize
    }

    fn holds(&self, at: IVec3) -> bool {
        at.cmpge(IVec3::ZERO).all() && at.cmplt(self.dims).all()
    }

    fn index(&self, at: IVec3) -> usize {
        ((at.z * self.dims.y + at.y) * self.dims.x + at.x) as usize
    }

    fn at(&self, index: usize) -> IVec3 {
        let (width, height) = (self.dims.x as usize, self.dims.y as usize);
        let row = index / width;
        UVec3::new(
            (index % width) as u32,
            (row % height) as u32,
            (row / height) as u32,
        )
        .as_ivec3()
    }

    fn voxel(&self, point: Vec3) -> IVec3 {
        ((point - self.origin) / self.cell).round().as_ivec3()
    }

    fn point(&self, at: Vec3) -> Vec3 {
        self.origin + at * self.cell
    }
}

/// The body of the foliage of `mesh`; `None` when nothing is that deep inside it.
pub(crate) fn body_of(mesh: &TreeMesh, bounds: &Bounds3, options: &HollowOptions) -> Option<Body> {
    let longest = (bounds.max - bounds.min).max_element();
    let cell = options.cell.max(longest / MAX_CELLS).max(1e-3);
    let reach = 0.5 * options.gap.max(0.0);
    let grid = Grid::new(bounds, cell, reach);
    let area = foliage_area(mesh, &grid);
    let leaves: Vec<bool> = area.iter().map(|&a| a > 0.0).collect();
    let closed: Vec<bool> = (distances(&grid, &leaves).iter())
        .map(|&d| d * cell <= reach)
        .collect();
    let outside = flood(&grid, &closed);
    let depths = distances(&grid, &outside);
    let under = reach + options.depth.max(0.0);
    let field: Vec<f32> = depths.iter().map(|&d| d * cell - under).collect();
    let mut body = surface(&grid, &field);
    if body.indices.is_empty() {
        return None;
    }
    let shades = Shades::new(&grid, &area);
    let lit = body.positions.iter().zip(&body.normals);
    body.light = lit.map(|(&p, &n)| shades.light(p, n)).collect();
    Some(body)
}

/// Area of the foliage of `mesh` in each voxel, long triangles being cut in pieces.
fn foliage_area(mesh: &TreeMesh, grid: &Grid) -> Vec<f32> {
    let mut area = vec![0.0; grid.len()];
    for part in mesh.parts.iter().filter(|part| part.kind == PartKind::Leaf) {
        for tri in part.buffers.indices.as_chunks::<3>().0 {
            let corners = tri.map(|i| Vec3::from(part.buffers.positions[i as usize]));
            add_triangle(&mut area, grid, corners);
        }
    }
    area
}

/// Adds the area of the triangle `corners` to the voxels it crosses.
fn add_triangle(area: &mut [f32], grid: &Grid, corners: [Vec3; 3]) {
    let [start, second, third] = corners;
    let (along, across) = (second - start, third - start);
    let longest = along.length().max(across.length());
    let pieces = (longest.max((third - second).length()) / grid.cell)
        .ceil()
        .max(1.0);
    let share = 0.5 * along.cross(across).length() / (pieces * pieces);
    for row in 0..pieces as u32 {
        for slot in 0..=2 * row {
            let turned = (slot % 2) as f32 / 3.0;
            let far = (row as f32 + 2.0 / 3.0 - turned) / pieces;
            let aside = ((slot / 2) as f32 + 1.0 / 3.0 + turned) / pieces;
            let at = grid.voxel(start + along * (far - aside) + across * aside);
            if grid.holds(at) {
                area[grid.index(at)] += share;
            }
        }
    }
}

/// Distance in voxels from each voxel to the nearest one in `set`: the exact transform of
/// Felzenszwalb and Huttenlocher (2012), one axis after the other.
fn distances(grid: &Grid, set: &[bool]) -> Vec<f32> {
    let far = (grid.dims.x + grid.dims.y + grid.dims.z) as f32;
    let mut squares: Vec<f32> = (set.iter())
        .map(|&inside| if inside { 0.0 } else { far * far })
        .collect();
    let strides = [1, grid.dims.x, grid.dims.x * grid.dims.y];
    let (mut line, mut hull) = (Vec::new(), Vec::new());
    for axis in 0..3 {
        let (stride, count) = (strides[axis] as usize, grid.dims[axis] as usize);
        for start in (0..squares.len()).filter(|&i| grid.at(i)[axis] == 0) {
            line.clear();
            line.extend((0..count).map(|k| squares[start + k * stride]));
            envelope(&line, &mut hull);
            let mut piece = 0;
            for k in 0..count {
                while piece + 1 < hull.len() && hull[piece + 1].1 <= k as f32 {
                    piece += 1;
                }
                let from = hull[piece].0;
                let step = k as f32 - from as f32;
                squares[start + k * stride] = step * step + line[from];
            }
        }
    }
    squares.into_iter().map(f32::sqrt).collect()
}

/// Lower envelope of the parabolas of height `line[k]` standing at `k`: the parabolas on
/// it, each with the abscissa it starts at.
fn envelope(line: &[f32], hull: &mut Vec<(usize, f32)>) {
    hull.clear();
    for (k, &height) in line.iter().enumerate() {
        let x = k as f32;
        let mut start = f32::NEG_INFINITY;
        while let Some(&(last, from)) = hull.last() {
            let at = last as f32;
            start = (height + x * x - line[last] - at * at) / (2.0 * (x - at));
            if start > from {
                break;
            }
            hull.pop();
            start = f32::NEG_INFINITY;
        }
        hull.push((k, start));
    }
}

/// The voxels reached from the corner of the grid without crossing `closed`.
fn flood(grid: &Grid, closed: &[bool]) -> Vec<bool> {
    let mut reached = vec![false; closed.len()];
    let mut stack = vec![IVec3::ZERO];
    reached[0] = true;
    while let Some(at) = stack.pop() {
        for step in [IVec3::X, IVec3::Y, IVec3::Z] {
            for next in [at + step, at - step] {
                if grid.holds(next) && !closed[grid.index(next)] && !reached[grid.index(next)] {
                    reached[grid.index(next)] = true;
                    stack.push(next);
                }
            }
        }
    }
    reached
}

/// The surface where `field` changes sign, positive inside, by surface nets.
fn surface(grid: &Grid, field: &[f32]) -> Body {
    let mut body = Body::default();
    let mut vertex = vec![u32::MAX; field.len()];
    for (index, slot) in vertex.iter_mut().enumerate() {
        let at = grid.at(index);
        if !grid.holds(at + 1) {
            continue;
        }
        let values = CORNERS.map(|corner| field[grid.index(at + corner)]);
        if let Some(offset) = crossing(&values) {
            *slot = body.positions.len() as u32;
            body.positions.push(grid.point(at.as_vec3() + offset));
        }
    }
    for index in 0..field.len() {
        let at = grid.at(index);
        for axis in 0..3 {
            let step = IVec3::AXES[axis];
            let (side, up) = (IVec3::AXES[(axis + 1) % 3], IVec3::AXES[(axis + 2) % 3]);
            if at[(axis + 1) % 3] == 0 || at[(axis + 2) % 3] == 0 || !grid.holds(at + step) {
                continue;
            }
            let (here, next) = (field[index], field[grid.index(at + step)]);
            if (here > 0.0) == (next > 0.0) {
                continue;
            }
            let cells = [at, at - side, at - side - up, at - up];
            let ring = cells.map(|cell| vertex[grid.index(cell)]);
            let turn = if here > 0.0 {
                [0, 1, 2, 0, 2, 3]
            } else {
                [0, 2, 1, 0, 3, 2]
            };
            body.indices.extend(turn.map(|corner| ring[corner]));
        }
    }
    body.normals = normals(&body);
    body
}

/// Mean of the points where the edges of a unit cell cross zero, `values` being given at
/// its [`CORNERS`]; `None` when none does.
fn crossing(values: &[f32; 8]) -> Option<Vec3> {
    let (mut sum, mut count) = (Vec3::ZERO, 0.0);
    for from in 0..8 {
        for axis in [1, 2, 4] {
            let to = from | axis;
            if to == from || (values[from] > 0.0) == (values[to] > 0.0) {
                continue;
            }
            let t = values[from] / (values[from] - values[to]);
            sum += CORNERS[from].as_vec3().lerp(CORNERS[to].as_vec3(), t);
            count += 1.0;
        }
    }
    (count > 0.0).then(|| sum / count)
}

/// Unit normals of the vertices of `body`, by the area of the triangles around them.
fn normals(body: &Body) -> Vec<Vec3> {
    let mut sums = vec![Vec3::ZERO; body.positions.len()];
    for tri in body.indices.as_chunks::<3>().0 {
        let [a, b, c] = tri.map(|i| body.positions[i as usize]);
        let normal = (b - a).cross(c - a);
        for &i in tri {
            sums[i as usize] += normal;
        }
    }
    sums.into_iter()
        .map(|sum| sum.try_normalize().unwrap_or(Vec3::Y))
        .collect()
}

/// Shade of the foliage, for the light on the core.
struct Shades<'a> {
    grid: &'a Grid,
    area: &'a [f32],
}

impl<'a> Shades<'a> {
    const fn new(grid: &'a Grid, area: &'a [f32]) -> Self {
        Self { grid, area }
    }

    /// Share of the light that reaches `point` on a surface of normal `normal`: the mean
    /// over a few directions, by their cosine, of what the foliage lets through. Leaves
    /// turned at random hide half their area (Beer-Lambert).
    fn light(&self, point: Vec3, normal: Vec3) -> f32 {
        let side = normal.any_orthonormal_vector();
        let (mut sum, mut weights) = (0.0, 0.0);
        for (tilt, turns) in [(0.0_f32, 1), (0.6, 5), (1.1, 8)] {
            for turn in 0..turns {
                let angle = std::f32::consts::TAU * turn as f32 / turns as f32;
                let around = side * angle.det_cos() + normal.cross(side) * angle.det_sin();
                let towards = normal * tilt.det_cos() + around * tilt.det_sin();
                let weight = tilt.det_cos();
                sum += weight * (-self.depth(point, towards)).det_exp();
                weights += weight;
            }
        }
        sum / weights
    }

    /// Optical depth of the foliage from `point` out of the grid along `towards`.
    fn depth(&self, point: Vec3, towards: Vec3) -> f32 {
        let volume = self.grid.cell * self.grid.cell * self.grid.cell;
        let mut depth = 0.0;
        let mut step = 1.0;
        loop {
            let at = self.grid.voxel(point + towards * (step * self.grid.cell));
            if !self.grid.holds(at) {
                return depth;
            }
            depth += 0.5 * self.area[self.grid.index(at)] / volume * self.grid.cell;
            step += 1.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Grid, distances, surface};
    use crate::Bounds3;
    use glam::{IVec3, Vec3};

    fn grid(cell: f32) -> Grid {
        let bounds = Bounds3 {
            min: Vec3::ZERO,
            max: Vec3::new(1.0, 0.8, 1.2),
        };
        Grid::new(&bounds, cell, 0.1)
    }

    #[test]
    fn distances_match_a_search_of_every_voxel() {
        let grid = grid(0.1);
        let points = [IVec3::new(2, 3, 4), IVec3::new(9, 9, 1)];
        let mut set = vec![false; grid.len()];
        for p in points {
            set[grid.index(p)] = true;
        }
        for (index, distance) in distances(&grid, &set).into_iter().enumerate() {
            let at = grid.at(index).as_vec3();
            let nearest = points.map(|p| p.as_vec3().distance(at));
            assert!((distance - nearest[0].min(nearest[1])).abs() < 1e-4);
        }
    }

    #[test]
    fn the_surface_of_a_ball_is_closed_and_faces_out() {
        let grid = grid(0.04);
        let center = Vec3::new(0.5, 0.4, 0.6);
        let field: Vec<f32> = (0..grid.len())
            .map(|i| 0.3 - grid.point(grid.at(i).as_vec3()).distance(center))
            .collect();
        let body = surface(&grid, &field);
        let mut volume = 0.0;
        for tri in body.indices.as_chunks::<3>().0 {
            let [a, b, c] = tri.map(|i| body.positions[i as usize] - center);
            volume += a.dot(b.cross(c)) / 6.0;
        }
        let ball = 4.0 / 3.0 * std::f32::consts::PI * 0.027;
        assert!((volume / ball - 1.0).abs() < 0.1, "{volume} {ball}");
        for (p, n) in body.positions.iter().zip(&body.normals) {
            assert!((p.distance(center) - 0.3).abs() < 0.03);
            assert!(n.dot((*p - center).normalize()) > 0.8);
        }
    }
}
