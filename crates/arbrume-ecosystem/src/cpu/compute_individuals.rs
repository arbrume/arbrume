// Copyright (c) 2026 Arches Research Group (MIT, see THIRD_PARTY.md). Ported from GPUEcosys.
//! `shaders/compute_individuals.glsl`: one month of the mature trees: light, vigor, carbon,
//! growth, and death at the end of the season.
//!
//! A tree only reads its own cell and grids the pass does not write, so the nine
//! dispatches of a season commute with the loop over the cells. [`compute_individuals_season`]
//! runs the months of each cell in a row, which visits the grids once instead of nine
//! times and lets a cell keep what does not change from month to month: the responses to
//! slope, moisture and wind, and the light over its crown while the tree has not grown.
//!
//! The trees of a row run eight at a time, month by month together, so that the
//! temperature and sunlight responses of the eight trees in a month take one vector each
//! (`crate::response`). A tree reads and writes the same values as alone: the grouping
//! changes nothing in the result.

use arbrume_core::math::DetMath;
use std::ops::Range;

use rayon::prelude::*;

use crate::buffers::{Buffers, DIM_LIP, LAYER_SLOPE, LAYER_WIND};
use crate::data::{MAX_SPECIES, SpeciesParams};
use crate::ecosystem_simulation::Settings;
use crate::include::common::coord;
use crate::include::encoding::{decode_species, encode_species};
use crate::include::lip::{Lips, patch_index};
use crate::include::random::hash01_uvec3;
use crate::include::species::{get_canopy_radius, get_height};
use crate::include::vigor::{Abiotics, SiteVigor, shadow, vigor_of};
use crate::response::{LANES, Terms};

/// What the pass reads besides the cell it writes.
struct Inputs<'a> {
    abiotics: Abiotics<'a>,
    lif: &'a [f32],
    lips: Lips<'a>,
    /// `1 - pow(pa_max, 1 / a_max)` of each species.
    p_death_age: Vec<f32>,
    /// The values of `monthIndex` to run.
    months: Range<i32>,
}

/// The texels of one cell the pass writes.
struct Cell<'a> {
    uv: [i32; 2],
    species: &'a mut u8,
    age: &'a mut f32,
    carbon_pool: &'a mut f32,
}

/// Mean light over the crown of the tree at `uv`, without its own shade ("Get LIF value"),
/// summed along the rows of the light field where the shader sums along its columns.
fn crown_light(inputs: &Inputs, uv: [i32; 2], sp: u32, height: f32) -> f32 {
    let dims = inputs.abiotics.dims;
    let cr = get_canopy_radius(height, &inputs.abiotics.s_params[sp as usize]);
    let scale = (height / inputs.abiotics.canopy_at(uv)[0]).min(1.0);
    let center = [DIM_LIP / 2, DIM_LIP / 2 + patch_index(height) * DIM_LIP];
    let reach = (cr / 2.0).floor() as i32;
    let (mut nb, mut f_light) = (0, 0.0);
    for j in (-reach).max(-uv[1])..=reach.min(dims.ny2 - 1 - uv[1]) {
        for i in (-reach).max(-uv[0])..=reach.min(dims.nx2 - 1 - uv[0]) {
            if ((i * 2 * i * 2 + j * 2 * j * 2) as f32).sqrt() > cr {
                continue;
            }
            nb += 1;
            let light = inputs.lif[(uv[0] + i + dims.nx2 * (uv[1] + j)) as usize].max(0.0);
            let lip = if height < 4.0 {
                0.0
            } else {
                inputs.lips.load(center[0] + i, center[1] + j, sp)
            };
            let contrib = 1.0 - scale * lip;
            f_light += if contrib == 0.0 { 1.0 } else { light / contrib };
        }
    }
    if nb > 0 {
        f_light /= nb as f32;
    }
    f_light.min(1.0)
}

/// Whether the tree dies this year ("Test death only at the end of the growth season").
fn dies(st: &Settings, uv: [i32; 2], p_death_age: f32, carbon: f32) -> bool {
    let p_death_stress = (-carbon).max(0.0);
    let p_death = (p_death_age + p_death_stress).min(1.0);
    hash01_uvec3([uv[0] as u32, uv[1] as u32, st.year as u32]) <= p_death
}

/// The month layer, the length of the season and its last month for `month_index`, or
/// `None` when the species does not grow that month.
fn season(params: &SpeciesParams, month_index: i32) -> Option<(i32, i32, i32)> {
    if params.long_growth_season != 0 {
        Some((month_index, 9, 8))
    } else if month_index >= 6 {
        None
    } else {
        Some((month_index + 1, 6, 6))
    }
}

/// A mature tree of a row, and what it keeps from month to month.
struct Tree<'a> {
    cell: Cell<'a>,
    sp: u32,
    /// The age the shade was computed for, as bits, and the shade.
    shade: Option<(u32, f32)>,
    site: SiteVigor,
    /// Whether the tree is still to run the next month.
    growing: bool,
}

impl Tree<'_> {
    /// The shade over the tree at age `t`, kept while the tree does not grow.
    fn shadow(&mut self, inputs: &Inputs, t: f32) -> f32 {
        match self.shade {
            Some((age, shadow)) if age == t.to_bits() => shadow,
            _ => {
                let ab = &inputs.abiotics;
                let (uv, sp) = (self.cell.uv, self.sp);
                let h = get_height(t, &ab.s_params[sp as usize]);
                let shadow = shadow(ab, uv, h, crown_light(inputs, uv, sp, h));
                self.shade = Some((t.to_bits(), shadow));
                shadow
            }
        }
    }

    /// Carbon, growth and death of a month of vigor `vigor` in month layer `i`.
    fn grow(&mut self, inputs: &Inputs, vigor: f32, (i, s_length, last_month): (i32, i32, i32)) {
        let st = inputs.abiotics.settings;
        let cell = &mut self.cell;
        let mut t = *cell.age;
        let mut c = *cell.carbon_pool + vigor;
        if c > 1.0 {
            let vitality = (c - 1.0).max(0.0);
            c = 1.0;
            t += vitality.max(0.0) / s_length as f32;
        }
        let checked = st.do_death && i == last_month;
        let dead = checked && dies(st, cell.uv, inputs.p_death_age[self.sp as usize], c);
        *cell.age = if dead { 0.0 } else { t };
        *cell.carbon_pool = c;
        if dead {
            *cell.species = encode_species(*cell.species, MAX_SPECIES);
            self.growing = false;
        }
    }
}

/// The site terms of up to eight trees: their moisture, slope and wind responses, one
/// vector each.
fn site_terms(ab: &Abiotics, trees: &mut [Tree]) {
    let mut terms = [Terms::default(); 3];
    for (lane, tree) in trees.iter().enumerate() {
        let (p, sp) = (tree.cell.uv, &ab.s_params[tree.sp as usize]);
        terms[0].set(lane, [ab.moisture(p), sp.c_m, sp.r_m, sp.a]);
        terms[1].set(lane, [ab.ressource(p, LAYER_SLOPE), sp.c_sl, sp.r_sl, sp.a]);
        if ab.use_wind {
            terms[2].set(lane, [ab.ressource(p, LAYER_WIND), 0.0, 0.7, sp.a]);
        }
    }
    let f_m = terms[0].evaluate();
    let f_sl = terms[1].evaluate();
    let f_w = if ab.use_wind {
        terms[2].evaluate()
    } else {
        [1.0; LANES]
    };
    for (lane, tree) in trees.iter_mut().enumerate() {
        let f = [f_m[lane], f_sl[lane], f_w[lane]];
        tree.site = SiteVigor::new(ab, tree.cell.uv, tree.sp as usize, f);
    }
}

/// One month `month_index` of up to eight trees: the shade of each, then their temperature
/// and sunlight responses in one vector each, then the growth of each.
fn step_month(inputs: &Inputs, trees: &mut [Tree], month_index: i32) {
    let ab = &inputs.abiotics;
    let (mut temp, mut sun) = (Terms::default(), Terms::default());
    let mut months = [None; LANES];
    for (lane, tree) in trees.iter_mut().enumerate().filter(|(_, t)| t.growing) {
        let sp = &ab.s_params[tree.sp as usize];
        let Some(month) = season(sp, month_index) else {
            tree.growing = false;
            continue;
        };
        let shadow = tree.shadow(inputs, *tree.cell.age);
        let (p, i) = (tree.cell.uv, month.0);
        temp.set(lane, [ab.temperature(p, i), sp.c_t, sp.r_t, sp.a]);
        sun.set(lane, [ab.sunlight(p, i, shadow), sp.c_s, sp.r_s, sp.a]);
        months[lane] = Some(month);
    }
    let (f_t, f_s) = (temp.evaluate(), sun.evaluate());
    for (lane, tree) in trees.iter_mut().enumerate() {
        if let Some(month) = months[lane] {
            tree.grow(inputs, vigor_of(f_t[lane], f_s[lane], &tree.site), month);
        }
    }
}

/// `main` of the shader for up to eight trees, once per month of `inputs.months`.
fn step(inputs: &Inputs, trees: &mut [Tree]) {
    site_terms(&inputs.abiotics, trees);
    for month_index in inputs.months.clone() {
        if trees.iter().all(|t| !t.growing) {
            return;
        }
        step_month(inputs, trees, month_index);
    }
}

/// The trees of row `y`, eight at a time.
fn run_row(inputs: &Inputs, y: usize, species: &mut [u8], age: &mut [f32], carbon: &mut [f32]) {
    let ab = &inputs.abiotics;
    let mut trees = Vec::with_capacity(LANES);
    let cells = species.iter_mut().zip(age).zip(carbon).enumerate();
    for (x, ((species, age), carbon_pool)) in cells {
        let sp = decode_species(*species);
        if sp >= MAX_SPECIES || ab.s_params[sp as usize].enabled != 1 {
            continue;
        }
        let cell = Cell {
            uv: [coord(x), coord(y)],
            species,
            age,
            carbon_pool,
        };
        trees.push(Tree {
            cell,
            sp,
            shade: None,
            site: SiteVigor {
                limit: 0.0,
                boost: 0.0,
            },
            growing: true,
        });
        if trees.len() == LANES {
            step(inputs, &mut trees);
            trees.clear();
        }
    }
    step(inputs, &mut trees);
}

/// Runs the dispatches `months` of the shader, eight trees at a time.
fn run(b: &mut Buffers, settings: &Settings, months: Range<i32>) {
    let nx = b.dims.nx2 as usize;
    let p_death_age = |sp: &SpeciesParams| 1.0 - sp.pa_max.det_powf(1.0 / sp.a_max);
    let inputs = Inputs {
        abiotics: super::abiotics!(b, settings),
        lif: &b.lif,
        lips: super::lips!(b),
        p_death_age: b.s_params.iter().map(p_death_age).collect(),
        months,
    };
    let rows = (
        b.species.par_chunks_mut(nx),
        b.age.par_chunks_mut(nx),
        b.carbon_pool.par_chunks_mut(nx),
    );
    let rows = rows.into_par_iter().enumerate();
    rows.for_each(|(y, (species, age, carbon))| run_row(&inputs, y, species, age, carbon));
}

/// Updates `age`, `carbonPool` and `species` for month layer `month_index` (0 to 8): one
/// dispatch of the shader.
pub fn compute_individuals(b: &mut Buffers, settings: &Settings, month_index: i32) {
    run(b, settings, month_index..month_index + 1);
}

/// The nine dispatches of a growth season (the month loop of `StepIndividuals`).
pub fn compute_individuals_season(b: &mut Buffers, settings: &Settings) {
    run(b, settings, 0..9);
}
