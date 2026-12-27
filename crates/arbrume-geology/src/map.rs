//! Values on a square grid in plan, with the distance, smoothing and travel-time operations
//! that the coast needs.

use glam::Vec2;
use rayon::prelude::*;

/// Values at the centers of the cells of a grid in plan: rows along `x`, one per step in `z`.
#[derive(Debug, Clone, PartialEq)]
pub struct Map<T = f32> {
    /// Count of cells along `x` and along `z`.
    pub size: [usize; 2],
    /// Side of a cell in meters.
    pub cell: f32,
    /// Place of the corner of the first cell.
    pub origin: Vec2,
    /// The values, row by row.
    pub data: Vec<T>,
}

impl<T: Copy + Send + Sync> Map<T> {
    /// A map with the value `make(x, z)` of the center of each cell.
    pub fn from_fn(
        size: [usize; 2],
        cell: f32,
        origin: Vec2,
        make: impl Fn(Vec2) -> T + Sync,
    ) -> Self {
        let data = (0..size[0] * size[1])
            .into_par_iter()
            .map(|i| make(origin + center(size, cell, i)))
            .collect();
        Self {
            size,
            cell,
            origin,
            data,
        }
    }

    /// Another map on the same grid, made from each value and its index.
    pub fn map<U: Send>(&self, make: impl Fn(usize, T) -> U + Sync) -> Map<U> {
        Map {
            size: self.size,
            cell: self.cell,
            origin: self.origin,
            data: (self.data.par_iter().enumerate())
                .map(|(i, v)| make(i, *v))
                .collect(),
        }
    }

    /// The center of cell `i`.
    #[must_use]
    pub fn place(&self, i: usize) -> Vec2 {
        self.origin + center(self.size, self.cell, i)
    }

    /// Index of the cell at a place, if the grid holds it.
    #[must_use]
    pub fn index(&self, at: Vec2) -> Option<usize> {
        let q = ((at - self.origin) / self.cell).floor();
        let inside =
            q.x >= 0.0 && q.y >= 0.0 && q.x < self.size[0] as f32 && q.y < self.size[1] as f32;
        inside.then(|| q.y as usize * self.size[0] + q.x as usize)
    }

    /// The cell `dx`, `dz` steps from cell `i`, if the grid holds it.
    #[must_use]
    pub fn step(&self, i: usize, dx: i32, dz: i32) -> Option<usize> {
        let x = (i % self.size[0]).checked_add_signed(dx as isize)?;
        let z = (i / self.size[0]).checked_add_signed(dz as isize)?;
        (x < self.size[0] && z < self.size[1]).then(|| z * self.size[0] + x)
    }
}

fn center(size: [usize; 2], cell: f32, i: usize) -> Vec2 {
    Vec2::new((i % size[0]) as f32 + 0.5, (i / size[0]) as f32 + 0.5) * cell
}

impl Map<f32> {
    /// The value at a place, straight between the centers of cells; past the edge that of the
    /// edge.
    #[must_use]
    pub fn at(&self, at: Vec2) -> f32 {
        let place = (at - self.origin) / self.cell - 0.5;
        let last = Vec2::new((self.size[0] - 1) as f32, (self.size[1] - 1) as f32) - 1e-3;
        let place = place.clamp(Vec2::ZERO, last);
        let part = place.fract();
        let first = place.y as usize * self.size[0] + place.x as usize;
        let row = |i: usize| self.data[i] * (1.0 - part.x) + self.data[i + 1] * part.x;
        row(first) * (1.0 - part.y) + row(first + self.size[0]) * part.y
    }

    /// Smoothed by a bell of standard deviation about `sigma` meters: three running means.
    #[must_use]
    pub fn blur(&self, sigma: f32) -> Self {
        let reach = (sigma / self.cell).round() as usize;
        if reach == 0 {
            return self.clone();
        }
        let mut data = self.data.clone();
        for _ in 0..3 {
            data = means(&data, self.size[0], reach);
            data = transposed(&data, self.size[0]);
            data = means(&data, self.size[1], reach);
            data = transposed(&data, self.size[1]);
        }
        Self {
            data,
            ..self.clone()
        }
    }
}

/// Running means of `2 * reach + 1` values along each row; the ends repeat.
fn means(data: &[f32], width: usize, reach: usize) -> Vec<f32> {
    let mut out = vec![0.0; data.len()];
    out.par_chunks_mut(width)
        .zip(data.par_chunks(width))
        .for_each(|(out, row)| {
            for (i, slot) in out.iter_mut().enumerate() {
                let sum: f32 = (0..=2 * reach)
                    .map(|k| row[(i + k).saturating_sub(reach).min(width - 1)])
                    .sum();
                *slot = sum / (2 * reach + 1) as f32;
            }
        });
    out
}

fn transposed(data: &[f32], width: usize) -> Vec<f32> {
    let height = data.len() / width;
    (0..data.len())
        .into_par_iter()
        .map(|i| data[(i % height) * width + i / height])
        .collect()
}

/// Distance in meters to the border of the cells where `inside` holds: positive in them,
/// negative outside.
#[must_use]
pub fn signed_distance(inside: &Map<bool>) -> Map<f32> {
    let to_outside = squared_distance(inside, false);
    let to_inside = squared_distance(inside, true);
    inside.map(|i, is| {
        let far = if is { to_outside[i] } else { to_inside[i] };
        let far = (far.sqrt() - 0.5).min(1e5) * inside.cell;
        if is { far } else { -far }
    })
}

/// Squared distance in cells to the nearest cell with the value `target`, exact
/// (Felzenszwalb and Huttenlocher 2012).
fn squared_distance(map: &Map<bool>, target: bool) -> Vec<f32> {
    let start: Vec<f32> = (map.data.iter())
        .map(|v| if *v == target { 0.0 } else { 1e12 })
        .collect();
    let along = envelopes(&start, map.size[0]);
    let across = envelopes(&transposed(&along, map.size[0]), map.size[1]);
    transposed(&across, map.size[1])
}

/// The lower envelope of the parabolas that stand on the values of each row.
fn envelopes(data: &[f32], width: usize) -> Vec<f32> {
    let mut out = vec![0.0; data.len()];
    out.par_chunks_mut(width)
        .zip(data.par_chunks(width))
        .for_each(|(out, row)| envelope(row, out));
    out
}

fn envelope(row: &[f32], out: &mut [f32]) {
    let meet = |p: usize, q: usize| {
        let (a, b) = (p as f64, q as f64);
        ((f64::from(row[q]) + b * b) - (f64::from(row[p]) + a * a)) / (2.0 * (b - a))
    };
    let mut hull: Vec<(usize, f64)> = vec![(0, f64::MIN)];
    for q in 1..row.len() {
        let mut from = meet(hull[hull.len() - 1].0, q);
        while from <= hull[hull.len() - 1].1 {
            hull.pop();
            from = meet(hull[hull.len() - 1].0, q);
        }
        hull.push((q, from));
    }
    let mut k = 0;
    for (i, slot) in out.iter_mut().enumerate() {
        while k + 1 < hull.len() && hull[k + 1].1 < i as f64 {
            k += 1;
        }
        let d = i as f32 - hull[k].0 as f32;
        *slot = d * d + row[hull[k].0];
    }
}

/// How long a front has traveled from the cells of `start`, given its travel there, to each cell
/// where `open` holds, at `slow` seconds per meter; the rest stays at `f32::INFINITY`. Fast sweeping (Zhao 2005).
#[must_use]
pub fn travel(open: &Map<bool>, slow: &Map<f32>, start: &Map<f32>) -> Map<f32> {
    let mut far = start.clone();
    let [nx, nz] = open.size;
    for round in 0..16 {
        let mut change = 0.0f32;
        for n in 0..nx * nz {
            let (x, z) = (n % nx, n / nx);
            let x = if round & 1 == 0 { x } else { nx - 1 - x };
            let z = if round & 2 == 0 { z } else { nz - 1 - z };
            let k = z * nx + x;
            if !open.data[k] {
                continue;
            }
            let new = arrival(&far, k, slow.data[k] * far.cell);
            if new < far.data[k] {
                change = change.max((far.data[k] - new).min(1e6));
                far.data[k] = new;
            }
        }
        if change < 0.01 && round >= 4 {
            break;
        }
    }
    far
}

/// The time at a cell that its neighbours give, when it takes `step` to cross.
fn arrival(far: &Map<f32>, k: usize, step: f32) -> f32 {
    let near = |dx, dz| far.step(k, dx, dz).map_or(f32::INFINITY, |n| far.data[n]);
    let a = near(-1, 0).min(near(1, 0));
    let b = near(0, -1).min(near(0, 1));
    let (low, high) = (a.min(b), a.max(b));
    if low.is_infinite() {
        return f32::INFINITY;
    }
    if high - low >= step {
        return low + step;
    }
    let d = high - low;
    0.5 * (low + high + (2.0 * step * step - d * d).sqrt())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distances_are_those_of_a_disc() {
        let disc = Map::from_fn([80, 60], 0.5, Vec2::new(-20.0, -15.0), |p| p.length() < 8.0);
        let far = signed_distance(&disc);
        for (i, d) in far.data.iter().enumerate() {
            let told = 8.0 - far.place(i).length();
            assert!((d - told).abs() < 0.5, "{d} {told} at {}", far.place(i));
        }
    }

    #[test]
    fn a_front_goes_round_a_wall() {
        let open = Map::from_fn([100, 60], 1.0, Vec2::ZERO, |p| {
            (p.x - 50.0).abs() > 1.5 || p.y > 40.0
        });
        let start = open.map(|i, _| {
            let near = open.place(i).distance(Vec2::new(10.5, 10.5)) < 0.1;
            if near { 0.0 } else { f32::INFINITY }
        });
        let far = travel(&open, &open.map(|_, _| 1.0), &start);
        let straight = far.data[open.index(Vec2::new(40.5, 10.5)).unwrap()];
        assert!((straight - 30.0).abs() < 1.0, "{straight}");
        let round = far.data[open.index(Vec2::new(90.5, 10.5)).unwrap()];
        let told = 2.0 * Vec2::new(39.0, 30.0).length() + 2.0;
        assert!((round / told - 1.0).abs() < 0.06, "{round} {told}");
        assert!(far.data[open.index(Vec2::new(50.5, 10.5)).unwrap()].is_infinite());
    }

    #[test]
    fn a_blur_keeps_the_mean() {
        let map = Map::from_fn([64, 64], 1.0, Vec2::ZERO, |p| {
            if p.distance(Vec2::splat(32.0)) < 5.0 {
                1.0
            } else {
                0.0
            }
        });
        let soft = map.blur(3.0);
        let sum = |m: &Map| m.data.iter().sum::<f32>();
        assert!((sum(&soft) / sum(&map) - 1.0).abs() < 1e-3);
        assert!(soft.at(Vec2::splat(32.0)) < 0.9);
    }
}
