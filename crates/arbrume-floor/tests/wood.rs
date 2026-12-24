//! Stumps and fallen trunks: sane meshes, levels that keep the outline, determinism, and
//! the bark of the species.

mod common;

use arbrume_core::species::Species;
use arbrume_floor::{Cut, Floor, FloorError, Levels, LogParams, StumpParams};
use arbrume_gen::LodMesh;
use common::{bounds, check};

fn species(name: &str) -> Species {
    let root = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../crates/arbrume-gen/species"
    );
    Species::from_path(format!("{root}/{name}.toml")).unwrap()
}

fn names(level: &LodMesh) -> Vec<&str> {
    let parts = level.mesh.parts.iter();
    parts.map(|p| p.material.name.as_str()).collect()
}

#[test]
fn stumps_are_sane_and_keep_their_outline() {
    let floor = Floor::new();
    let cases = [
        ("spruce_like", Cut::Sawn, 0.0, 0.25),
        ("oak_like", Cut::Snapped, 0.5, 0.6),
        ("birch_like", Cut::Sawn, 1.0, 0.1),
    ];
    for (name, top, decay, radius) in cases {
        let params = StumpParams {
            radius,
            top,
            decay,
            ..StumpParams::default()
        };
        let levels = Levels::new(&[8000, 2500, 600]).meshes_only();
        check(&floor.stump_with(&species(name), &params, &levels).unwrap());
    }
}

#[test]
fn fallen_trunks_are_sane_and_keep_their_outline() {
    let floor = Floor::new();
    let cases = [
        ("spruce_like", 0.3, 8.0, true, 0.2),
        ("oak_like", 0.45, 4.0, false, 0.9),
        ("birch_like", 0.08, 2.0, false, 0.5),
    ];
    for (name, radius, length, root_plate, decay) in cases {
        let params = LogParams {
            radius,
            length,
            root_plate,
            decay,
            ..LogParams::default()
        };
        let levels = Levels::new(&[12_000, 4000, 900]).meshes_only();
        check(&floor.log_with(&species(name), &params, &levels).unwrap());
    }
}

#[test]
fn a_trunk_lies_along_its_axis() {
    let params = LogParams::default();
    let axis = params.axis(9);
    assert_eq!(axis.len(), 9);
    assert!((axis[0].position[0] + 0.5 * params.length).abs() < 1e-5);
    assert!((axis[8].position[0] - 0.5 * params.length).abs() < 1e-5);
    assert!(axis.windows(2).all(|a| a[0].radius > a[1].radius));
    // It touches the ground: its lower side is a little under it.
    assert!(axis.iter().all(|a| a.position[1] < 1.4 * a.radius));
    let levels = Levels::new(&[4000]).meshes_only();
    let floor = Floor::new();
    let log = floor
        .log_with(&species("spruce_like"), &params, &levels)
        .unwrap();
    let (low, high) = bounds(&log[0]);
    assert!(high.x - low.x > 0.95 * params.length);
}

#[test]
fn decay_takes_the_bark_and_moss_is_optional() {
    let floor = Floor::new();
    let levels = Levels::new(&[6000]).meshes_only();
    let make = |decay: f32, moss: f32| {
        let params = StumpParams {
            decay,
            moss,
            ..StumpParams::default()
        };
        let made = floor.stump_with(&species("oak_like"), &params, &levels);
        names(&made.unwrap()[0]).join(" ")
    };
    assert_eq!(make(0.0, 0.0), "bark cut_wood");
    assert!(make(0.6, 0.0).contains("bare_wood"));
    assert!(make(0.6, 0.6).contains("moss_tufts"));
}

#[test]
fn the_same_parameters_give_the_same_trunk_on_any_number_of_threads() {
    let make = |threads: usize| {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(threads);
        let levels = Levels::new(&[3000, 800]).meshes_only();
        let params = LogParams {
            root_plate: true,
            ..LogParams::default()
        };
        let spruce = species("spruce_like");
        pool.build()
            .unwrap()
            .install(|| Floor::new().log_with(&spruce, &params, &levels).unwrap())
    };
    for (a, b) in make(1).iter().zip(&make(4)) {
        assert_eq!(a.mesh, b.mesh);
    }
}

#[test]
fn wrong_parameters_are_named() {
    let params = LogParams {
        length: 90.0,
        ..LogParams::default()
    };
    let error = Floor::new().log(&species("oak_like"), &params).unwrap_err();
    let named = matches!(
        error,
        FloorError::Range {
            field: "length",
            ..
        }
    );
    assert!(named);
}
