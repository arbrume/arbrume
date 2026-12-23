//! From the trees of a simulation to a forest of Arbrume: one instance per mature tree,
//! and a table of the trees themselves.
//!
//! A species of a preset names its Arbrume counterpart with the two keys upstream uses for
//! its own tree models: `model`, here an Arbrume preset or species file, and `hModel`, the
//! height in meters of that model at scale 1. A tree becomes an
//! [`arbrume_forest::Instance`] of that species, scaled to its height, standing on the
//! terrain at its cell, moved by up to one meter and turned by a fixed hash of the cell so
//! that the grid does not show.

use arbrume_core::math::DetMath;
use std::io::{self, Write};

use arbrume_forest::{Instance, Terrain};

use crate::ecosystem_data::EcosystemData;
use crate::ecosystem_simulation::{TreeInfo, jitter};

/// How trees become instances.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StandOptions {
    /// Trees under this height, in meters, are left out.
    pub min_height: f64,
    /// Variants of each species to spread the trees over.
    pub variants: u16,
    /// Move every tree off the center of its cell.
    pub jitter: bool,
}

impl Default for StandOptions {
    fn default() -> Self {
        Self {
            min_height: 0.0,
            variants: 1,
            jitter: true,
        }
    }
}

/// Position of `tree` in the ground plane of `terrain`: `x`, then `z`.
#[must_use]
pub fn ground_position(tree: &TreeInfo, terrain: &Terrain, options: &StandOptions) -> [f32; 2] {
    let shift = |axis: u32| f64::from(u8::from(options.jitter)) * jitter(tree.cx, tree.cy, axis);
    let [ox, oz] = terrain.origin();
    [
        ox + (tree.x + shift(0)) as f32,
        oz + (tree.y + shift(1)) as f32,
    ]
}

/// The instances of `trees` on `terrain`, the species index being that of the preset.
#[must_use]
pub fn instances(
    trees: &[TreeInfo],
    ecosystem: &EcosystemData,
    terrain: &Terrain,
    options: &StandOptions,
) -> Vec<Instance> {
    let kept = trees.iter().filter(|tree| tree.h >= options.min_height);
    let instance = |tree: &TreeInfo| {
        let [x, z] = ground_position(tree, terrain, options);
        let plant = &ecosystem.plants[tree.s];
        let model_height = if plant.h_model > 0.0 {
            plant.h_model
        } else {
            plant.hmax
        };
        let scale = if model_height > 0.0 {
            tree.h / model_height
        } else {
            1.0
        };
        let half_yaw = jitter(tree.cx, tree.cy, 2) * std::f64::consts::FRAC_PI_2;
        let unit = f64::midpoint(jitter(tree.cx, tree.cy, 3), 1.0);
        let spread = unit * f64::from(options.variants);
        Instance {
            position: [x, terrain.height(x, z), z],
            rotation: [
                0.0,
                half_yaw.det_sin() as f32,
                0.0,
                half_yaw.det_cos() as f32,
            ],
            scale: scale as f32,
            species: tree.s as u16,
            variant: (spread as u16).min(options.variants.saturating_sub(1)),
            tint: [128; 4],
        }
    };
    kept.map(instance).collect()
}

/// Writes `trees` as CSV: `species,name,x,y,z,height,dbh,age,carbon`, one line per tree,
/// with the position in meters (`y` up, on the terrain), the height and the diameter at
/// breast height in meters, the nominal age and the carbon pool.
///
/// # Errors
/// When writing fails.
pub fn write_trees_csv(
    trees: &[TreeInfo],
    ecosystem: &EcosystemData,
    terrain: &Terrain,
    options: &StandOptions,
    mut out: impl Write,
) -> io::Result<()> {
    writeln!(out, "species,name,x,y,z,height,dbh,age,carbon")?;
    for tree in trees.iter().filter(|tree| tree.h >= options.min_height) {
        let [x, z] = ground_position(tree, terrain, options);
        let name = &ecosystem.plants[tree.s].name;
        let y = terrain.height(x, z);
        let TreeInfo {
            s, h, dbh, age, c, ..
        } = tree;
        writeln!(
            out,
            "{s},{name},{x:.2},{y:.2},{z:.2},{h:.2},{dbh:.3},{age:.1},{c:.3}"
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ecosystem_data::PlantData;

    fn tree(cx: i32, cy: i32, h: f64) -> TreeInfo {
        let (x, y) = (f64::from(cx) * 2.0 + 1.0, f64::from(cy) * 2.0 + 1.0);
        TreeInfo {
            s: 0,
            h,
            cx,
            cy,
            x,
            y,
            c: 1.0,
            age: 40.0,
            dbh: 0.2,
        }
    }

    fn ecosystem() -> EcosystemData {
        let plant = PlantData {
            name: "Fir".to_owned(),
            h_model: 10.0,
            ..PlantData::default()
        };
        EcosystemData {
            plants: vec![plant],
        }
    }

    #[test]
    fn instances_stand_on_the_terrain_within_a_meter_of_their_cell() {
        let terrain = Terrain::flat([100.0, -50.0], [40.0, 40.0], 12.0);
        let trees = [tree(3, 4, 25.0), tree(10, 2, 3.0)];
        let options = StandOptions {
            min_height: 4.0,
            variants: 3,
            jitter: true,
        };
        let placed = instances(&trees, &ecosystem(), &terrain, &options);
        assert_eq!(placed.len(), 1);
        let [x, y, z] = placed[0].position;
        assert!(
            (x - 107.0).abs() <= 1.0 && (z + 41.0).abs() <= 1.0,
            "{x} {z}"
        );
        assert_eq!(y, 12.0);
        assert_eq!(placed[0].scale, 2.5);
        assert!(placed[0].variant < 3);
        let [_, qy, _, qw] = placed[0].rotation;
        assert!((qy * qy + qw * qw - 1.0).abs() < 1e-6);
    }

    #[test]
    fn the_table_has_one_line_per_tree() {
        let terrain = Terrain::flat([0.0, 0.0], [40.0, 40.0], 0.0);
        let options = StandOptions {
            jitter: false,
            ..StandOptions::default()
        };
        let mut text = Vec::new();
        write_trees_csv(
            &[tree(1, 2, 8.0)],
            &ecosystem(),
            &terrain,
            &options,
            &mut text,
        )
        .unwrap();
        let text = String::from_utf8(text).unwrap();
        let expected = "species,name,x,y,z,height,dbh,age,carbon\n0,Fir,3.00,0.00,5.00,8.00,0.200,40.0,1.000\n";
        assert_eq!(text, expected);
    }
}
