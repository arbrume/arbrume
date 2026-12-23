//! Mushrooms and brackets: sane meshes, levels that keep the outline, determinism.

mod common;

use arbrume_core::species::Species;
use arbrume_floor::{
    BracketKind, BracketParams, Floor, FloorError, Levels, MushroomKind, MushroomParams,
    StumpParams,
};
use arbrume_gen::LodMesh;
use common::check;
use glam::Vec3;

const KINDS: [MushroomKind; 5] = [
    MushroomKind::Bolete,
    MushroomKind::FlyAgaric,
    MushroomKind::Chanterelle,
    MushroomKind::Honey,
    MushroomKind::Bonnet,
];

fn names(level: &LodMesh) -> Vec<&str> {
    let parts = level.mesh.parts.iter();
    parts.map(|p| p.material.name.as_str()).collect()
}

#[test]
fn every_kind_is_sane_and_keeps_its_outline() {
    let floor = Floor::new();
    for kind in KINDS {
        for seed in 1..4 {
            let params = MushroomParams {
                kind,
                seed,
                ..MushroomParams::default()
            };
            let levels = floor
                .mushrooms_with(&params, &params.levels().meshes_only())
                .unwrap();
            check(&levels);
            assert_eq!(levels[0].mesh.parts.len(), 1);
        }
    }
}

#[test]
fn a_group_has_the_count_asked_for() {
    let floor = Floor::new();
    let make = |count: u32| {
        let params = MushroomParams {
            count: Some(count),
            ..MushroomParams::default()
        };
        let levels = Levels::new(&[100_000]).meshes_only();
        floor.mushrooms_with(&params, &levels).unwrap()[0].triangles
    };
    // All are made of the same faces, but for the ring of the older ones.
    assert!(make(6) > 5 * make(1) && make(6) < 7 * make(1));
}

#[test]
fn brackets_come_out_of_the_trunk() {
    let floor = Floor::new();
    for kind in [BracketKind::Tinder, BracketKind::TurkeyTail] {
        let params = BracketParams {
            kind,
            trunk: 0.25,
            count: 8,
            ..BracketParams::default()
        };
        let levels = floor
            .brackets_with(&params, &params.levels().meshes_only())
            .unwrap();
        let points = &levels[0].mesh.parts[0].buffers.positions;
        let far = |p: &[f32; 3]| Vec3::from(*p).with_y(0.0).length();
        assert!(points.iter().any(|p| far(p) < 0.25), "nothing in the wood");
        assert!(points.iter().any(|p| far(p) > 0.28), "nothing out of it");
        assert!(levels.windows(2).all(|l| l[0].triangles > l[1].triangles));
    }
}

#[test]
fn wood_carries_mushrooms_when_asked() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../arbrume-gen/species");
    let oak = Species::from_path(format!("{root}/oak_like.toml")).unwrap();
    let floor = Floor::new();
    let own = ["honey_fungus", "bonnet", "tinder_fungus", "turkey_tail"];
    for seed in 1..5 {
        let make = |fungi: f32| {
            let params = StumpParams {
                fungi,
                seed,
                ..StumpParams::default()
            };
            let levels = Levels::new(&[8000]).meshes_only();
            floor.stump_with(&oak, &params, &levels).unwrap()
        };
        let count = |levels: &[LodMesh]| {
            let names = names(&levels[0]);
            names.iter().filter(|n| own.contains(n)).count()
        };
        assert_eq!(count(&make(0.0)), 0);
        assert!(count(&make(0.8)) >= 2);
    }
}

#[test]
fn the_same_parameters_give_the_same_group() {
    let params = MushroomParams {
        kind: MushroomKind::Honey,
        ..MushroomParams::default()
    };
    let levels = Levels::new(&[2000, 400]).meshes_only();
    let make = |threads: usize| {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(threads);
        pool.build()
            .unwrap()
            .install(|| Floor::new().mushrooms_with(&params, &levels).unwrap())
    };
    for (a, b) in make(1).iter().zip(&make(4)) {
        assert_eq!(a.mesh, b.mesh);
    }
}

#[test]
fn wrong_parameters_are_named() {
    let params = MushroomParams {
        count: Some(0),
        ..MushroomParams::default()
    };
    let error = Floor::new().mushrooms(&params).unwrap_err();
    assert!(matches!(error, FloorError::Range { field: "count", .. }));
}
