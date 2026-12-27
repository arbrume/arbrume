//! Things filed by place, so that those about a point are found at once.

use std::collections::HashMap;

use glam::Vec2;

/// Side of the cells of the file, in meters.
const CELL: f32 = 32.0;

/// Things that lie in discs in plan.
#[derive(Debug, Clone)]
pub(crate) struct Filed<T> {
    all: Vec<T>,
    cells: HashMap<[i32; 2], Vec<T>>,
}

impl<T: Copy> Filed<T> {
    /// Files each thing under all places within the disc that `disc` gives.
    pub fn new(all: Vec<T>, disc: impl Fn(&T) -> (Vec2, f32)) -> Self {
        let mut cells: HashMap<[i32; 2], Vec<T>> = HashMap::new();
        for one in &all {
            let (center, reach) = disc(one);
            let [low, high] = [center - reach, center + reach].map(cell);
            for x in low[0]..=high[0] {
                for z in low[1]..=high[1] {
                    cells.entry([x, z]).or_default().push(*one);
                }
            }
        }
        Self { all, cells }
    }

    pub fn all(&self) -> &[T] {
        &self.all
    }

    /// All things whose disc holds a place, and some others.
    pub fn near(&self, at: Vec2) -> &[T] {
        self.cells.get(&cell(at)).map_or(&[], Vec::as_slice)
    }
}

fn cell(at: Vec2) -> [i32; 2] {
    (at / CELL).floor().to_array().map(|v| v as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_knows_the_discs_that_hold_it() {
        let discs: Vec<(Vec2, f32)> = (0..200)
            .map(|k| {
                let k = k as f32;
                let center = Vec2::new((k * 37.0) % 301.0 - 150.0, (k * 53.0) % 211.0 - 100.0);
                (center, k % 41.0)
            })
            .collect();
        let filed = Filed::new(discs.clone(), |d| *d);
        assert_eq!(filed.all(), discs);
        for k in 0..500 {
            let k = k as f32;
            let at = Vec2::new((k * 29.0) % 310.0 - 155.0, (k * 17.0) % 220.0 - 110.0);
            let holds = |d: &&(Vec2, f32)| d.0.distance(at) < d.1;
            let near = filed.near(at).iter().filter(holds).count();
            assert_eq!(near, discs.iter().filter(holds).count(), "{at}");
        }
    }
}
