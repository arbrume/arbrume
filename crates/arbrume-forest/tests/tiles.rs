//! Forest tiles: quantization within the documented steps, one tile per tree,
//! determinism, and the tiles of a written forest.

use arbrume_core::math::DetMath;
use std::f64::consts::{PI, TAU};
use std::path::Path;

use arbrume_export::ExportOptions;
use arbrume_forest::tiles::{
    TileGrid, TileTree, frame, read_tile, split, tile_bytes, write_tile_files, y_step,
};
use arbrume_forest::{
    Exclusions, Forest, ForestConfig, Hills, Instance, OutputConfig, PlaceSettings, SpeciesRule,
    Terrain, place, write_forest,
};
use glam::{Quat, Vec3};
use serde_json::Value;

/// A small xorshift generator for the synthetic trees.
struct Draw(u64);

impl Draw {
    fn unit(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
}

/// Trees with any yaw, leans up to 30 degrees and scales from 0.05 to 20, some of them
/// outside the 300 m by 200 m terrain at (-150, -100).
fn synthetic(count: usize) -> Vec<Instance> {
    let mut draw = Draw(0x9e37_79b9_7f4a_7c15);
    (0..count)
        .map(|k| {
            let x = -170.0 + 340.0 * draw.unit();
            let z = -110.0 + 220.0 * draw.unit();
            let y = 900.0 + 400.0 * draw.unit();
            let yaw = std::f32::consts::TAU * draw.unit();
            let lean = 30f32.to_radians() * draw.unit();
            let heading = std::f32::consts::TAU * draw.unit();
            let axis = Vec3::new(heading.det_cos(), 0.0, heading.det_sin());
            let rotation = Quat::from_axis_angle(axis, lean) * Quat::from_rotation_y(yaw);
            Instance {
                position: [x, y, z],
                rotation: rotation.normalize().to_array(),
                scale: 0.05 * 400f32.det_powf(draw.unit()),
                species: (k % 3) as u16,
                variant: (k % 2) as u16,
                tint: [128; 4],
            }
        })
        .collect()
}

fn grid(trees: &[Instance], size: f32) -> TileGrid {
    TileGrid::covering([-150.0, -100.0], [300.0, 200.0], size, trees).unwrap()
}

/// Variant id of a synthetic tree.
fn id(_: usize, tree: &Instance) -> u16 {
    2 * tree.species + tree.variant
}

/// Angle between the trunk axes of two rotations, in radians.
fn axis_angle(a: [f32; 4], b: [f32; 4]) -> f64 {
    let up = |q: [f32; 4]| (Quat::from_array(q) * Vec3::Y).as_dvec3();
    let (a, b) = (up(a), up(b));
    a.cross(b).length().det_atan2(a.dot(b))
}

#[test]
fn quantization_stays_within_its_steps() {
    let trees = synthetic(20_000);
    let grid = grid(&trees, 64.0);
    let tiles = split(&trees, &grid, |i, t| Some(id(i, t)));
    let step = y_step(&tiles);
    assert!((step - 0.01).abs() < 1e-9, "y step {step}");
    let half_xz = grid.size / 65535.0 / 2.0 + 1e-6;
    let mut checked = 0;
    for tile in &tiles {
        let (read, decoded) =
            read_tile(&tile_bytes(&trees, tile, &frame(&grid, tile, step))).unwrap();
        assert_eq!(read, frame(&grid, tile, step));
        for (&(variant, index), back) in tile.trees.iter().zip(&decoded) {
            let tree = &trees[index as usize];
            assert_eq!(back.variant, variant);
            let p = tree.position.map(f64::from);
            assert!((p[0] - back.position[0]).abs() <= half_xz);
            assert!((p[2] - back.position[2]).abs() <= half_xz);
            assert!((p[1] - back.position[1]).abs() <= step / 2.0 + 1e-4);
            let ratio = back.scale / f64::from(tree.scale);
            assert!(
                ratio.det_log2().abs() <= 1.0 / 4096.0 + 1e-6,
                "scale {ratio}"
            );
            check_rotation(tree, back);
            checked += 1;
        }
    }
    assert_eq!(checked, trees.len());
}

/// The yaw within half a step and the trunk axis within the tilt steps.
fn check_rotation(tree: &Instance, back: &TileTree) {
    let (yaw, axis) = arbrume_forest::tiles::yaw_and_axis(tree.rotation);
    let mut dyaw = (yaw - back.yaw).rem_euclid(TAU);
    if dyaw > PI {
        dyaw = TAU - dyaw;
    }
    assert!(dyaw <= PI / 65536.0 + 1e-5, "yaw off by {dyaw}");
    let unit = 1.0 / 254.0 + 1e-6;
    assert!((axis.x - back.tilt[0]).abs() <= unit && (axis.z - back.tilt[1]).abs() <= unit);
    let lean = f64::from(axis.y.min(1.0)).det_acos();
    let off = axis_angle(tree.rotation, back.rotation());
    assert!(
        off <= 0.0056 / lean.det_cos(),
        "axis off by {off} at lean {lean} {axis:?} {back:?}"
    );
    let (yaw_back, _) = arbrume_forest::tiles::yaw_and_axis(back.rotation());
    let mut again = (yaw_back - back.yaw).rem_euclid(TAU);
    if again > PI {
        again = TAU - again;
    }
    assert!(
        again < 1e-4,
        "rotation of the decoded tree has yaw off by {again}"
    );
}

#[test]
fn every_tree_falls_in_exactly_one_tile() {
    let trees = synthetic(5_000);
    for size in [16.0, 64.0, 256.0, 1000.0] {
        let grid = grid(&trees, size);
        let tiles = split(&trees, &grid, |i, t| Some(id(i, t)));
        let mut seen = vec![0u32; trees.len()];
        for tile in &tiles {
            let [x0, z0] = grid.corner(tile.column, tile.row);
            for &(_, index) in &tile.trees {
                seen[index as usize] += 1;
                let p = trees[index as usize].position.map(f64::from);
                assert!(p[0] >= x0 && p[0] < x0 + grid.size, "x {} in {x0}", p[0]);
                assert!(p[2] >= z0 && p[2] < z0 + grid.size, "z {} in {z0}", p[2]);
            }
        }
        assert!(seen.iter().all(|&n| n == 1), "tile side {size}");
    }
}

#[test]
fn placed_trees_fall_in_one_tile_each() {
    let hills = Hills {
        amplitude: 40.0,
        wavelength: 120.0,
        octaves: 4,
        resolution: 2.0,
        seed: 3,
    };
    let terrain = Terrain::hills([-150.0, -100.0], [300.0, 200.0], &hills).unwrap();
    let rule = SpeciesRule {
        density: 150.0,
        spacing: 3.0,
        ..SpeciesRule::default()
    };
    let settings = PlaceSettings::default();
    let (trees, _) = place(&terrain, &Exclusions::default(), &[rule], &settings).unwrap();
    let grid = TileGrid::covering(terrain.origin(), terrain.size(), 50.0, &trees).unwrap();
    assert_eq!((grid.columns, grid.rows), (6, 4));
    let tiles = split(&trees, &grid, |_, t| Some(t.variant));
    let total: usize = tiles.iter().map(|t| t.trees.len()).sum();
    assert_eq!(total, trees.len());
}

#[test]
fn tiles_do_not_depend_on_threads() {
    let trees = synthetic(30_000);
    let run = |threads: usize| {
        let dir = tempfile::tempdir().unwrap();
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .unwrap();
        let grid = grid(&trees, 32.0);
        let tiles = split(&trees, &grid, |i, t| Some(id(i, t)));
        let step = y_step(&tiles);
        pool.install(|| write_tile_files(&trees, &grid, &tiles, step, dir.path()))
            .unwrap();
        let mut files: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        files.sort();
        files
            .iter()
            .map(|f| (f.file_name().unwrap().to_owned(), std::fs::read(f).unwrap()))
            .collect::<Vec<_>>()
    };
    let one = run(1);
    assert!(one.len() > 50);
    assert_eq!(one, run(6));
}

const CONFIG: &str = r#"
name = "tiled"
seed = 9

[terrain]
size = [40.0, 30.0]
hills = { amplitude = 6.0, wavelength = 30.0 }

[[species]]
species = "shrub"
density = 250.0
age = 3
variants = 2
lean = 3.0

[library]
lods = 1
textures = false

[output]
instanced = false
tables = []
tile = 16.0
"#;

#[test]
fn a_forest_is_written_as_tiles() {
    let config = ForestConfig::from_toml_str(CONFIG).unwrap();
    assert_eq!(config.output.tile, Some(16.0));
    let forest = Forest::build(&config, Path::new("."), true).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let output: &OutputConfig = &config.output;
    write_forest(&forest, output, &ExportOptions::default(), dir.path()).unwrap();
    assert!(!dir.path().join("tiled_instanced.glb").exists());
    let text = std::fs::read_to_string(dir.path().join("tiled_tiles.json")).unwrap();
    let index: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(
        (index["columns"].as_u64(), index["rows"].as_u64()),
        (Some(3), Some(2))
    );
    assert_eq!(index["trees"].as_u64(), Some(forest.instances.len() as u64));
    assert_eq!(index["variants"][1]["file"], "shrub_v1.glb");
    let mut found = 0;
    for tile in index["tiles"].as_array().unwrap() {
        let bytes = std::fs::read(dir.path().join(tile["file"].as_str().unwrap())).unwrap();
        let (_, trees) = read_tile(&bytes).unwrap();
        assert_eq!(tile["trees"].as_u64(), Some(trees.len() as u64));
        for back in trees {
            let near = forest.instances.iter().any(|t| {
                usize::from(t.variant) == usize::from(back.variant)
                    && (f64::from(t.position[0]) - back.position[0]).abs() < 0.002
                    && (f64::from(t.position[2]) - back.position[2]).abs() < 0.002
            });
            assert!(near, "{back:?}");
            found += 1;
        }
    }
    assert_eq!(found, forest.instances.len());
}

#[test]
fn bad_tile_sides_are_rejected_up_front() {
    let trees = synthetic(10);
    for size in [0.0, 0.5, -4.0, f32::NAN, f32::INFINITY] {
        assert!(TileGrid::covering([0.0, 0.0], [100.0, 100.0], size, &trees).is_err());
    }
    let huge = TileGrid::covering([0.0, 0.0], [1.0e5, 1.0e5], 1.0, &trees);
    assert!(huge.unwrap_err().contains("use larger tiles"));
    let config = CONFIG.replace("tile = 16.0", "tile = 0.001");
    assert!(ForestConfig::from_toml_str(&config).is_err());
}
