//! The image fit: improvement on held-out seeds, determinism, ranking and scale.

use arbrume_fit::{
    ImageFitOptions, Leaves, Silhouette, SilhouetteOptions, SilhouetteRenderer, View, fit_image,
    fit_image_auto, rank_species,
};
use arbrume_gen::{GenParams, generate, preset, preset_toml};

/// The silhouette of a plant of `name` with one parameter moved, seen from `azimuth`.
fn target(name: &str, age: u16, azimuth: f32) -> Silhouette {
    let species = preset(name)
        .unwrap()
        .with_factor("growth.axis_length", 1.3)
        .unwrap();
    let plant = generate(&species, &GenParams::new(11, age)).unwrap();
    let view = View {
        azimuth,
        elevation: 0.0,
    };
    SilhouetteRenderer::new()
        .render(&plant.mesh, view, &SilhouetteOptions::default())
        .unwrap()
}

fn quick() -> ImageFitOptions {
    ImageFitOptions {
        seeds: 2,
        budget: 60,
        holdout: 4,
        leaves: Leaves::On,
        ..ImageFitOptions::default()
    }
}

fn bases(names: &[&str]) -> Vec<(String, String)> {
    names
        .iter()
        .map(|name| ((*name).to_owned(), preset_toml(name).unwrap().to_owned()))
        .collect()
}

#[test]
fn fit_writes_a_valid_species_and_does_not_depend_on_threads() {
    let target = target("sapling", 6, 40.0);
    let options = quick();
    let run = |threads: usize| {
        rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .unwrap()
            .install(|| {
                fit_image(
                    &target,
                    preset_toml("sapling").unwrap(),
                    "sapling",
                    &options,
                )
            })
            .unwrap()
    };
    let (one, four) = (run(1), run(4));
    assert_eq!(one.toml, four.toml);
    assert_eq!(one.after, four.after);
    assert!(
        one.toml
            .starts_with("# Fitted by `arbrume fit-image` from `sapling`")
    );
    assert!(one.species.name.ends_with("(fitted)"));
    let [young, old] = preset("sapling").unwrap().variation.age;
    assert!((young..=old).contains(&one.fitted.age));
    assert_eq!(one.report["format"], "arbrume-image-fit-report");
    assert_eq!(one.silhouettes.len(), 4);
    let train = one.report["after"]["train"]["total"].as_f64().unwrap();
    assert!(train <= one.report["screening"]["terms"]["total"].as_f64().unwrap());
}

#[test]
fn ranking_puts_the_species_of_the_target_first_and_fits_the_closest() {
    let target = target("spruce_like", 30, 200.0);
    let bases = bases(&["palm_like", "spruce_like", "shrub"]);
    let ranking = rank_species(&target, &bases, &quick()).unwrap();
    assert_eq!(ranking[0].label, "spruce_like");
    assert!(ranking[0].terms.total < ranking[1].terms.total);
    let auto = fit_image_auto(&target, &bases, 1, &quick()).unwrap();
    assert_eq!(auto.fits.len(), 1);
    assert_eq!(auto.fits[0].label, "spruce_like");
    assert_eq!(auto.ranking.len(), 3);
}

#[test]
fn height_sets_the_scale_and_bad_options_are_errors() {
    let target = target("sapling", 6, 40.0);
    let toml = preset_toml("sapling").unwrap();
    let options = ImageFitOptions {
        height: Some(3.0),
        budget: 20,
        ..quick()
    };
    let result = fit_image(&target, toml, "sapling", &options).unwrap();
    let mean = result.report["after"]["mean_height_at_scale_1"]
        .as_f64()
        .unwrap();
    assert!((f64::from(result.fitted.scale) * mean - 3.0).abs() < 1e-3);
    let written = result.species.variation.scale;
    assert!((written[0] - result.fitted.scale).abs() < 1e-4);
    assert!((written[0] - written[1]).abs() < f32::EPSILON);
    let scale = ImageFitOptions {
        parameters: Some(vec!["scale".to_owned()]),
        ..quick()
    };
    assert!(fit_image(&target, toml, "sapling", &scale).is_err());
    assert!(fit_image(&target, "not toml", "x", &quick()).is_err());
    assert!(fit_image_auto(&target, &[], 1, &quick()).is_err());
}

#[test]
fn bases_with_one_label_are_refused() {
    let target = target("sapling", 6, 40.0);
    let twice = bases(&["sapling", "sapling"]);
    assert!(fit_image_auto(&target, &twice, 1, &quick()).is_err());
}
