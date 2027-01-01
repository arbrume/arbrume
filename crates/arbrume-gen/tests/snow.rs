//! Snow on generated plants: the same plant, its branches in another place.

use arbrume_gen::{GenParams, Generator, LodMesh, LodSettings, Plant, Snow, generate, preset};

/// The preset at `age`, meshed coarsely, with `load` kg/m² of snow or none.
fn plant(name: &str, age: u16, load: Option<f32>) -> Plant {
    let mut params = GenParams::new(2, age).with_quality(0.3);
    params.snow = load.map(Snow::new);
    generate(&preset(name).unwrap(), &params).unwrap()
}

#[test]
fn only_places_and_directions_change() {
    for (name, age) in [("ascending_spruce_like", 14), ("broadleaf", 12)] {
        let bare = plant(name, age, None);
        let snowy = plant(name, age, Some(15.0));
        snowy.graph.check_invariants().unwrap();
        assert_eq!(bare.graph.parents(), snowy.graph.parents(), "{name}");
        assert_eq!(bare.graph.radii(), snowy.graph.radii(), "{name}");
        assert_eq!(bare.graph.organs().len(), snowy.graph.organs().len());
        for node in bare.graph.node_ids() {
            let (before, after) = (bare.graph.position(node), snowy.graph.position(node));
            assert!(after.y >= before.y.min(0.0) - 1e-4, "{name} {after}");
            let length = bare.graph.internode_length(node);
            assert!((length - snowy.graph.internode_length(node)).abs() < 1e-4);
        }
        assert!(bare.mesh != snowy.mesh, "{name}");
    }
}

#[test]
fn no_load_gives_the_plant_without_snow_bit_for_bit() {
    let (bare, empty) = (plant("shrub", 8, None), plant("shrub", 8, Some(0.0)));
    assert_eq!(bare.graph, empty.graph);
    assert_eq!(bare.mesh, empty.mesh);
}

#[test]
fn a_grown_plant_takes_any_snow_without_growing_again() {
    let species = preset("ascending_spruce_like").unwrap();
    let mut generator = Generator::new();
    let bare = plant("ascending_spruce_like", 12, None);
    for load in [20.0, 5.0] {
        let loaded = generator
            .under_snow(&bare, &species, Snow::new(load))
            .unwrap();
        assert_eq!(loaded, plant("ascending_spruce_like", 12, Some(load)));
        let again = generator.under_snow(&loaded, &species, Snow::new(load));
        assert!(again.is_err());
    }
}

#[test]
fn levels_of_detail_and_the_last_frame_carry_the_snow() {
    let species = preset("ascending_spruce_like").unwrap();
    let mut generator = Generator::new();
    let snowy = plant("ascending_spruce_like", 12, Some(20.0));
    let bare = plant("ascending_spruce_like", 12, None);
    let mut settings = LodSettings::default();
    settings.lod.levels = 3;
    // Widest point above the lowest boughs, which lie outstretched on the ground.
    let spread = |plant: &Plant, generator: &mut Generator| -> Vec<f32> {
        let chain = generator.lod_chain(plant, &species, &settings).unwrap();
        let widest = |level: &LodMesh| {
            let points = level.mesh.parts.iter().flat_map(|p| &p.buffers.positions);
            let high = points.filter(|point| point[1] > 1.5);
            high.map(|point| point[0]).fold(0.0, f32::max)
        };
        chain.iter().map(widest).collect()
    };
    let (narrow, wide) = (
        spread(&snowy, &mut generator),
        spread(&bare, &mut generator),
    );
    assert!(
        narrow.iter().zip(&wide).all(|(a, b)| *a < 0.95 * b),
        "{narrow:?} {wide:?}"
    );
    let timeline = generator.timeline(&species, &snowy.params).unwrap();
    let mut frame = Plant::default();
    generator
        .frame(&species, &timeline, 11, &mut frame)
        .unwrap();
    assert_eq!(frame.graph, snowy.graph);
    assert_eq!(frame.mesh, snowy.mesh);
}

#[test]
fn plants_held_up_by_water_or_a_wall_take_no_snow() {
    for name in ["kelp_like", "ivy_like"] {
        let (bare, snowy) = (plant(name, 6, None), plant(name, 6, Some(20.0)));
        assert_eq!(bare.graph, snowy.graph, "{name}");
    }
}
