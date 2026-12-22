//! Snapshot of every preset of the library, and of two settings that no preset uses.
//!
//! One line per plant: its name, then a hash of the exact `f32` bits of the graph node
//! positions and one of the mesh vertex positions, compared with the golden file (see
//! `golden`). The aquatic and twisted presets and the bent tree turn vectors with
//! quaternions, the part of `glam` that vector instructions would change.

mod golden;

use std::fmt::Write as _;

use arbrume_core::species::Species;
use arbrume_gen::{GenParams, generate, preset, presets};

const AGE: u16 = 8;

/// FNV-1a over the bits of `values`.
fn hash_floats<'a>(values: impl Iterator<Item = &'a f32>) -> u64 {
    values
        .flat_map(|value| value.to_bits().to_le_bytes())
        .fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        })
}

/// The golden line of one plant of `species`.
fn line(name: &str, species: &Species) -> String {
    let plant = generate(species, &GenParams::new(1, AGE).with_quality(0.5)).unwrap();
    let nodes = plant.graph.positions().iter();
    let parts = plant.mesh.parts.iter();
    let graph = hash_floats(nodes.flat_map(AsRef::<[f32; 3]>::as_ref));
    let mesh = hash_floats(parts.flat_map(|part| part.buffers.positions.iter().flatten()));
    format!("{name} graph={graph:016x} mesh={mesh:016x}")
}

#[test]
fn every_preset_matches_the_golden_file() {
    let mut text = String::new();
    for (name, _) in presets() {
        writeln!(text, "{}", line(name, &preset(name).unwrap())).unwrap();
    }
    let mut bent = preset("broadleaf").unwrap();
    bent.growth.weight_bending = 1e-5;
    writeln!(text, "{}", line("broadleaf/weight_bending", &bent)).unwrap();
    let mut shaded = preset("open_grown_broadleaf").unwrap();
    shaded.growth.self_organization.shadow_decay = 1.6;
    writeln!(
        text,
        "{}",
        line("open_grown_broadleaf/shadow_decay", &shaded)
    )
    .unwrap();
    golden::check("library", &text);
}
