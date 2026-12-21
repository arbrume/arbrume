//! Sizes measured without meshing agree with the mesh.

use arbrume_gen::{GenParams, generate, preset, sizes};

#[test]
fn sizes_without_meshing_match_the_mesh() {
    for name in ["oak_like", "clump_grass_like", "spruce_like"] {
        let species = preset(name).unwrap();
        let params = GenParams::new(3, 0);
        let measured = sizes(&species, &params, &[5, 9]).unwrap();
        assert_eq!(
            measured.iter().map(|size| size.age).collect::<Vec<_>>(),
            [5, 9]
        );
        let plant = generate(&species, &GenParams::new(3, 9)).unwrap();
        let bounds = plant.stats.bounds.unwrap();
        let size = &measured[1];
        assert!(
            (size.height - bounds.max[1]).abs() < 0.02 * bounds.max[1],
            "{name}"
        );
        let [x, _, z] = bounds.size();
        assert!((size.width[0] - x).abs() < 0.02 * x, "{name}");
        assert!((size.width[1] - z).abs() < 0.02 * z, "{name}");
        assert!(size.crown_base.is_some());
    }
}

#[test]
fn thick_tips_do_not_add_their_radius_to_the_height() {
    let species = preset("barrel_sponge_like").unwrap();
    let measured = sizes(&species, &GenParams::new(3, 0), &[species.variation.age[1]]).unwrap();
    let plant = generate(&species, &GenParams::new(3, species.variation.age[1])).unwrap();
    let top = plant.stats.bounds.unwrap().max[1];
    assert!((measured[0].height - top).abs() < 0.06 * top);
}
