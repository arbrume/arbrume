//! Each pass of the processor backend on a hand-made state.

use arbrume_ecosystem::cpu::{
    compute_canopy::compute_canopy, compute_fire::compute_fire,
    compute_individuals::compute_individuals, compute_lif::compute_lif,
    compute_regen_layers::compute_regen_layers, compute_seeding::compute_seeding,
    compute_seedsource::compute_seedsource, compute_sprob::compute_sprob,
    compute_stamp::compute_stamp,
};
use arbrume_ecosystem::include::encoding::{
    BURNED, BURNING, FLAMMABLE, decode_burn_flag, decode_species, encode_burn_flag,
};
use arbrume_ecosystem::{Buffers, Settings, example};
use arbrume_forest::Terrain;

const PIONEER: usize = 0;
const CONIFER: usize = 1;

#[test]
fn canopy_holds_the_tallest_and_the_mean_tree_of_a_block() {
    let mut b = flat_buffers([60.0, 40.0]);
    b.set_tree(5, 5, PIONEER, 10.0);
    b.set_tree(9, 9, CONIFER, 30.0);
    compute_canopy(&mut b);
    let block = b.canopy[(1 + b.dims.nx10) as usize];
    assert!(
        (block[0] - 30.0).abs() < 1e-3 && (block[1] - 20.0).abs() < 1e-3,
        "{block:?}"
    );
    assert_eq!(b.canopy[0], [0.0, 0.0]);
}

#[test]
fn stamp_ignores_trees_under_four_meters() {
    let mut b = flat_buffers([60.0, 40.0]);
    b.set_tree(2, 2, PIONEER, 3.0);
    b.set_tree(12, 2, PIONEER, 12.0);
    b.set_tree(13, 3, CONIFER, 24.0);
    compute_canopy(&mut b);
    compute_stamp(&mut b);
    assert_eq!(b.stamp[b.cell(2, 2)], [0.0, 0.0]);
    let low = b.stamp[b.cell(12, 2)];
    assert!(
        (low[0] - 0.5).abs() < 1e-3 && low[1].to_bits() == 2.0_f32.to_bits(),
        "{low:?}"
    );
    let tall = b.stamp[b.cell(13, 3)];
    assert!(
        (tall[0] - 1.0).abs() < 1e-6 && tall[1].to_bits() == 4.0_f32.to_bits(),
        "{tall:?}"
    );
}

#[test]
fn a_tree_shades_its_surroundings_symmetrically_and_nothing_beyond_its_pattern() {
    let mut b = flat_buffers([120.0, 120.0]);
    b.set_tree(30, 30, CONIFER, 30.0);
    compute_canopy(&mut b);
    compute_stamp(&mut b);
    compute_lif(&mut b);
    let at = |x: i32, y: i32| b.lif[b.cell(x, y)];
    assert!((at(30, 30) - 0.25).abs() < 1e-5, "{}", at(30, 30));
    assert!(at(31, 30) < 1.0 && at(31, 30) > at(30, 30));
    assert_eq!(at(31, 30), at(29, 30));
    assert_eq!(at(30, 31), at(30, 29));
    assert_eq!(at(31, 30), at(30, 31));
    assert_eq!(at(30, 52), 1.0);
    assert_eq!(at(0, 0), 1.0);
}

#[test]
fn saplings_grow_then_become_a_tree_with_a_full_carbon_pool() {
    let mut b = flat_buffers([40.0, 40.0]);
    let st = Settings::default();
    let layer = PIONEER * b.dims.cells2();
    let young = b.age_for_height(PIONEER, 1.0);
    let ready = b.age_for_height(PIONEER, 3.99);
    let seedling = layer + b.cell(3, 3);
    b.regen_layers[seedling] = young;
    for x in 0..20 {
        let index = layer + b.cell(x, 10);
        b.regen_layers[index] = ready;
    }
    compute_regen_layers(&mut b, &st);
    let grown = b.regen_layers[layer + b.cell(3, 3)];
    assert!(grown == 0.0 || grown > young, "{grown} after {young}");
    let row = (0..20).map(|x| b.cell(x, 10));
    let promoted: Vec<usize> = row.filter(|c| decode_species(b.species[*c]) == 0).collect();
    assert!(promoted.len() > 10, "{} of 20 promoted", promoted.len());
    for c in promoted {
        assert_eq!(b.carbon_pool[c], 1.0);
        assert_eq!(b.regen_layers[layer + c], 0.0);
        assert!(!b.age[c].is_nan());
    }
}

#[test]
fn a_tree_in_the_open_grows_over_a_season_and_survives_without_death() {
    let mut b = flat_buffers([40.0, 40.0]);
    b.set_tree(8, 8, PIONEER, 8.0);
    let c = b.cell(8, 8);
    let before = b.age[c];
    let st = Settings {
        do_death: false,
        ..Settings::default()
    };
    compute_canopy(&mut b);
    for month in 0..9 {
        compute_individuals(&mut b, &st, month);
    }
    assert!(b.age[c] > before, "{} after {before}", b.age[c]);
    assert_eq!(b.carbon_pool[c], 1.0);
    assert_eq!(decode_species(b.species[c]), 0);
    assert_eq!(b.age[b.cell(2, 2)], 0.0);
}

#[test]
fn seeds_land_only_outside_the_mask_and_make_the_cell_flammable() {
    let mut b = flat_buffers([200.0, 100.0]);
    let nx = b.dims.nx2;
    for y in 0..b.dims.ny2 {
        for x in 0..nx / 2 {
            let c = b.cell(x, y);
            b.mask[c] = 1.0;
        }
    }
    b.s_probs.fill(2.0);
    let width = nx as usize;
    compute_seeding(&mut b, &Settings::default());
    let seeded =
        |c: usize| (0..b.nb_species).any(|s| b.regen_layers[s * b.dims.cells2() + c] != 0.0);
    let mut count = 0;
    for (c, byte) in b.species.iter().enumerate() {
        let masked = c % width < width / 2;
        assert!(!(masked && seeded(c)), "a seed in the masked cell {c}");
        assert_eq!(seeded(c), decode_burn_flag(*byte) == FLAMMABLE);
        count += usize::from(seeded(c));
    }
    assert!(count > 100, "{count} seeds");
}

#[test]
fn seed_sources_are_counted_per_species_and_set_the_probability() {
    let mut b = flat_buffers([400.0, 400.0]);
    compute_seedsource(&mut b);
    compute_sprob(&mut b);
    assert!(
        b.s_probs.iter().all(|p| p.to_bits() == 0.5_f32.to_bits()),
        "bare ground gives the lower bound"
    );
    for (x, y) in (100..110).flat_map(|x| (100..110).map(move |y| (x, y))) {
        b.set_tree(x, y, CONIFER, 20.0);
    }
    compute_seedsource(&mut b);
    let coarse = (10 + b.dims.nx20 * 10) as usize;
    let layer = CONIFER * b.dims.cells20();
    assert_eq!(b.seed_count[layer + coarse], 100.0);
    assert!((b.seed_height[layer + coarse] - 2000.0).abs() < 0.1);
    assert_eq!(b.seed_count[coarse], 0.0);
    compute_sprob(&mut b);
    assert_eq!(b.s_probs[layer + coarse], 2.0);
    assert_eq!(b.s_probs[coarse], 0.5);
    let far = b.s_probs[layer];
    assert!((0.5..2.0).contains(&far), "{far}");
}

#[test]
fn a_burning_cell_burns_out_and_only_flammable_neighbours_catch_fire() {
    let mut b = flat_buffers([60.0, 60.0]);
    for (x, y) in (0..30).flat_map(|x| (0..30).map(move |y| (x, y))) {
        b.set_tree(x, y, CONIFER, 35.0);
        let c = b.cell(x, y);
        let state = if x < 15 { FLAMMABLE } else { 0 };
        b.species[c] = encode_burn_flag(b.species[c], state);
    }
    compute_canopy(&mut b);
    let origin = b.cell(14, 14);
    b.species[origin] = encode_burn_flag(b.species[origin], BURNING);
    let st = Settings::default();
    compute_fire(&mut b, &st);
    assert_eq!(decode_burn_flag(b.species[origin]), BURNED);
    assert_eq!(decode_species(b.species[origin]), 63);
    assert_eq!(b.age[origin], 0.0);
    let state = |x: i32, y: i32| decode_burn_flag(b.species[b.cell(x, y)]);
    let lit = (13..=14).flat_map(|x| (13..=15).map(move |y| (x, y)));
    assert!(lit.filter(|(x, y)| state(*x, *y) == BURNING).count() > 0);
    assert!(
        (13..=15).all(|y| state(15, y) == 0),
        "a cell that cannot burn caught fire"
    );
    for _ in 0..40 {
        compute_fire(&mut b, &st);
    }
    let burned = b
        .species
        .iter()
        .filter(|s| decode_burn_flag(**s) == BURNED)
        .count();
    assert!(burned > 50, "{burned} cells burned");
    assert!(
        b.species
            .iter()
            .enumerate()
            .all(|(c, s)| c % 30 < 15 || decode_burn_flag(*s) == 0)
    );
}

/// Flat ground of `size` meters with the example species: every cell alike.
fn flat_buffers(size: [f32; 2]) -> Buffers {
    example::buffers(&Terrain::flat([0.0, 0.0], size, 1300.0)).unwrap()
}
