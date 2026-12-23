//! Rocks: sane meshes, levels that keep the outline, determinism and parameters.

mod common;

use arbrume_floor::{Floor, FloorError, Levels, RockKind, RockParams};
use arbrume_gen::LodKind;
use common::check;

const KINDS: [RockKind; 4] = [
    RockKind::Boulder,
    RockKind::Block,
    RockKind::Slab,
    RockKind::Cobble,
];

#[test]
fn every_kind_is_sane_and_keeps_its_outline() {
    let floor = Floor::new();
    for kind in KINDS {
        for (seed, size) in [(1, 0.3), (2, 2.5)] {
            let params = RockParams {
                kind,
                seed,
                size,
                ..RockParams::default()
            };
            let levels = floor
                .rock_with(&params, &Levels::new(&[4000, 1200, 300]).meshes_only())
                .unwrap();
            check(&levels);
            for (level, most) in levels.iter().zip([4000, 1200, 300]) {
                assert!(level.triangles <= most, "{kind:?}: {}", level.triangles);
            }
        }
    }
}

#[test]
fn the_same_parameters_give_the_same_mesh_on_any_number_of_threads() {
    let params = RockParams::default();
    let make = |threads: usize| {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(threads);
        let levels = Levels::new(&[1500, 300]).meshes_only();
        pool.build()
            .unwrap()
            .install(|| Floor::new().rock_with(&params, &levels).unwrap())
    };
    let (one, four) = (make(1), make(4));
    for (a, b) in one.iter().zip(&four) {
        assert_eq!(a.mesh, b.mesh);
    }
}

#[test]
fn moss_is_a_part_of_its_own_and_can_be_left_out() {
    let floor = Floor::new();
    let names = |moss: f32| -> Vec<String> {
        let params = RockParams {
            moss,
            ..RockParams::default()
        };
        let levels = Levels::new(&[3000]).meshes_only();
        let levels = floor.rock_with(&params, &levels).unwrap();
        let parts = levels[0].mesh.parts.iter();
        parts.map(|p| p.material.name.clone()).collect()
    };
    assert_eq!(names(0.0), ["granite"]);
    assert_eq!(names(0.6), ["granite", "moss", "moss_tufts"]);
}

#[test]
fn the_chain_ends_with_an_impostor() {
    let params = RockParams {
        size: 0.2,
        ..RockParams::default()
    };
    let levels = Floor::new().rock(&params).unwrap();
    let last = levels.last().unwrap();
    assert!(last.kind == LodKind::Impostor && last.impostor.is_some());
    let heights: Vec<f32> = levels.iter().map(|l| l.max_screen_height).collect();
    assert!(heights.windows(2).all(|w| w[0] >= w[1]), "{heights:?}");
}

#[test]
fn parameters_are_checked_and_read_from_partial_files() {
    let params: RockParams = serde_json::from_str(r#"{"kind": "slab", "size": 2.0}"#).unwrap();
    assert_eq!(params.kind, RockKind::Slab);
    let wrong = RockParams {
        moss: 1.5,
        ..params
    };
    let error = Floor::new().rock(&wrong).unwrap_err();
    assert!(matches!(error, FloorError::Range { field: "moss", .. }));
}
