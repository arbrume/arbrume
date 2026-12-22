//! Validation runs of the silhouette distance and the image fit, as recorded in
//! `docs/image-fitting.md`.
//!
//! ```sh
//! cargo run --release -p arbrume-fit --example image_validate -- separation
//! cargo run --release -p arbrume-fit --example image_validate -- timing
//! cargo run --release -p arbrume-fit --example image_validate -- ranking
//! cargo run --release -p arbrume-fit --example image_validate -- recovery OUT_DIR
//! ```
//!
//! * `separation`: for some presets and seeds, the mean of every term between silhouettes
//!   of the same preset and of different presets, with the default and the outline
//!   settings.
//! * `timing`: milliseconds to grow, mesh, draw and describe one candidate.
//! * `ranking`: a plant of every preset, drawn from a direction and at an age the fit
//!   does not know, screened against all presets: the rank of its own preset.
//! * `recovery`: targets grown from presets with four perturbed parameters at a random
//!   age, with and without leaves, fitted from their own preset and from the presets the
//!   screening ranks first; the silhouette distance before and after, and the skeleton
//!   distance of `arbrume fit` between the target plant and the fitted plants, which the
//!   image fit never reads. Writes a sheet per fit to `OUT_DIR`: the target silhouette,
//!   then four of the fitted species.
//!
//! Targets are drawn 256 pixels wide by the thumbnail renderer with a perspective lens,
//! and framed from its coverage: another path than the one that draws the candidates.

use arbrume_core::math::DetMath;
use std::path::Path;
use std::time::Instant;

use arbrume_core::mesh::PartKind;
use arbrume_core::rng::{Rng, Stream};
use arbrume_core::species::Species;
use arbrume_fit::{
    Descriptor, DistanceOptions, ImageFitOptions, ImageFitResult, ImageTerms, Silhouette,
    SilhouetteDescriptor, SilhouetteOptions, SilhouetteRenderer, View, fit_image, fit_image_auto,
    grow_skeleton, pruned_height, rank_species, silhouette_sheet, step_for, view_of,
};
use arbrume_gen::{GenParams, Generator, plant_seed, preset, preset_toml, presets};
use arbrume_raster::raster::NO_TRIANGLE;
use arbrume_raster::{Background, Renderer, ThumbnailOptions};

/// Presets of the separation table.
const SEPARATION: [&str; 10] = [
    "broadleaf",
    "maple_like",
    "oak_like",
    "birch_like",
    "poplar_like",
    "willow_like",
    "pine_like",
    "spruce_like",
    "shrub",
    "palm_like",
];

/// Presets of the recovery targets.
const RECOVERY: [&str; 8] = [
    "broadleaf",
    "maple_like",
    "oak_like",
    "birch_like",
    "poplar_like",
    "pine_like",
    "spruce_like",
    "shrub",
];

/// Parameters perturbed in the recovery targets.
const PERTURBED: [&str; 4] = [
    "growth.axis_length",
    "growth.branching_angle",
    "growth.gravitropic_setpoint",
    "growth.branch_probability",
];

/// Random stream of the targets.
const TARGETS: Stream = Stream(0x1A6E);

fn middle_age(species: &Species) -> u16 {
    let [young, old] = species.variation.age;
    u16::midpoint(young, old)
}

/// The presets a screening considers: all but the rooted copies, whose silhouettes above
/// the ground are those of their unrooted presets.
fn candidates() -> Vec<(String, String)> {
    presets()
        .iter()
        .filter(|(name, _)| !name.ends_with("_rooted"))
        .map(|(name, text)| ((*name).to_owned(), (*text).to_owned()))
        .collect()
}

/// A target: a plant and its silhouette as a photograph would give it.
struct Target {
    name: String,
    preset: &'static str,
    species: Species,
    params: GenParams,
    leaves: bool,
    silhouette: Silhouette,
}

/// The silhouette of a plant framed from a perspective thumbnail: the samples a triangle
/// covers, and among them those whose nearest triangle is bark when `labels`.
fn photograph(species: &Species, params: &GenParams, azimuth: f32, labels: bool) -> Silhouette {
    let plant = Generator::new().generate(species, params).unwrap();
    let options = ThumbnailOptions {
        azimuth,
        elevation: 4.0,
        fov: 35.0,
        ground: false,
        background: Background::Transparent,
        supersampling: 2,
        ..ThumbnailOptions::default()
    };
    let mut renderer = Renderer::new();
    renderer.thumbnail_target(&plant.mesh, &options);
    let visibility = renderer.visibility();
    let mut bark = Vec::new();
    let mut first = 0;
    for part in &plant.mesh.parts {
        let count = part.buffers.triangle_count() as u32;
        if part.kind == PartKind::Bark {
            bark.push(first..first + count);
        }
        first += count;
    }
    let covered = |id: &u32| f32::from(u8::from(*id != NO_TRIANGLE));
    let wooden = |id: &u32| f32::from(u8::from(bark.iter().any(|range| range.contains(id))));
    let mask: Vec<f32> = visibility.id.iter().map(covered).collect();
    let wood: Vec<f32> = visibility.id.iter().map(wooden).collect();
    Silhouette::from_masks(
        visibility.width as usize,
        visibility.height as usize,
        &mask,
        labels.then_some(wood.as_slice()),
        &SilhouetteOptions::default(),
    )
    .unwrap()
}

/// Target `index` of `preset`: perturbed parameters when `perturb`, a random age of its
/// range, a random direction, leaves off for every third deciduous target.
fn target(name: &'static str, index: u32, perturb: bool, labels: bool) -> Target {
    let mut rng = Rng::new(0x1A6E_7A26, index, TARGETS);
    let mut species = preset(name).unwrap();
    if perturb {
        for parameter in PERTURBED {
            let factor = (rng.range(-0.35, 0.35)).det_exp();
            species = species.with_factor(parameter, factor).unwrap();
        }
    }
    let [young, old] = species.variation.age;
    let age = young + (rng.range(0.0, 1.0) * f32::from(old - young + 1)) as u16;
    let evergreen = ["pine_like", "spruce_like", "palm_like"].contains(&name);
    let leaves = evergreen || index % 3 != 2;
    let mut params = GenParams::new(plant_seed(0x7A26, index), age.min(old));
    if !leaves {
        params.mesh.leaf_fraction = 0.0;
    }
    let silhouette = photograph(&species, &params, 360.0 * rng.range(0.0, 1.0), labels);
    Target {
        name: format!("{name}_{index}"),
        preset: name,
        species,
        params,
        leaves,
        silhouette,
    }
}

/// The silhouettes of `seeds` plants of every preset of [`SEPARATION`] at its middle age.
fn separation_set(options: &SilhouetteOptions, seeds: u32) -> Vec<(usize, SilhouetteDescriptor)> {
    let mut renderer = SilhouetteRenderer::new();
    let mut generator = Generator::new();
    let mut set = Vec::new();
    for (p, name) in SEPARATION.iter().enumerate() {
        let species = preset(name).unwrap();
        for s in 0..seeds {
            let seed = plant_seed(7, s);
            let params = GenParams::new(seed, middle_age(&species));
            let plant = generator.generate(&species, &params).unwrap();
            let silhouette = renderer
                .render(&plant.mesh, view_of(seed, 0.0), options)
                .unwrap();
            set.push((p, SilhouetteDescriptor::new(&silhouette, options)));
        }
    }
    set
}

/// Mean terms within a preset and between presets with `options`.
fn within_between(options: &SilhouetteOptions) -> (ImageTerms, ImageTerms) {
    let set = separation_set(options, 4);
    let (mut within, mut between) = (Vec::new(), Vec::new());
    for (i, (pa, a)) in set.iter().enumerate() {
        for (pb, b) in &set[i + 1..] {
            let terms = a.compare(b, &options.weights);
            if pa == pb {
                within.push(terms);
            } else {
                between.push(terms);
            }
        }
    }
    (ImageTerms::mean(&within), ImageTerms::mean(&between))
}

fn separation() {
    let settings = [
        ("default", SilhouetteOptions::default()),
        ("outline", SilhouetteOptions::outline()),
    ];
    for (label, options) in settings {
        let (within, between) = within_between(&options);
        println!("\n{label} settings\n");
        println!("| term | within a preset | between presets | ratio |\n|---|---|---|---|");
        for (name, (w, b)) in ImageTerms::NAMES
            .iter()
            .zip(within.values().into_iter().zip(between.values()))
        {
            println!("| {name} | {w:.4} | {b:.4} | {:.2} |", b / w.max(1e-12));
        }
    }
    println!("\nOther cell and band counts, default settings\n");
    println!(
        "| cells | bands | overlap ratio | profile ratio | density ratio | total within | between | ratio |"
    );
    println!("|---|---|---|---|---|---|---|---|");
    for (cells, bands) in [(4, 8), (8, 8), (8, 16), (16, 16), (16, 32), (32, 32)] {
        let options = SilhouetteOptions {
            cells,
            bands,
            ..SilhouetteOptions::default()
        };
        let (w, b) = within_between(&options);
        println!(
            "| {cells} | {bands} | {:.2} | {:.2} | {:.2} | {:.4} | {:.4} | {:.2} |",
            b.overlap / w.overlap,
            b.profile / w.profile,
            b.density / w.density,
            w.total,
            b.total,
            b.total / w.total
        );
    }
}

fn timing() {
    let options = SilhouetteOptions::default();
    println!("| preset | age | triangles | grow and mesh ms | draw ms | describe us |");
    println!("|---|---|---|---|---|---|");
    for name in [
        "sapling",
        "shrub",
        "broadleaf",
        "maple_like",
        "oak_like",
        "pine_like",
    ] {
        let species = preset(name).unwrap();
        let age = species.variation.age[1];
        let params = GenParams::new(1, age);
        let mut generator = Generator::new();
        let mut renderer = SilhouetteRenderer::new();
        let repeats = 20;
        let clock = Instant::now();
        let mut plant = generator.generate(&species, &params).unwrap();
        for _ in 1..repeats {
            generator
                .generate_into(&species, &params, &mut plant)
                .unwrap();
        }
        let grow = clock.elapsed().as_secs_f64() * 1e3 / f64::from(repeats);
        let view = View {
            azimuth: 30.0,
            elevation: 0.0,
        };
        let clock = Instant::now();
        let mut silhouette = renderer.render(&plant.mesh, view, &options).unwrap();
        for _ in 1..repeats {
            silhouette = renderer.render(&plant.mesh, view, &options).unwrap();
        }
        let draw = clock.elapsed().as_secs_f64() * 1e3 / f64::from(repeats);
        let clock = Instant::now();
        for _ in 0..repeats {
            std::hint::black_box(SilhouetteDescriptor::new(&silhouette, &options));
        }
        let describe = clock.elapsed().as_secs_f64() * 1e6 / f64::from(repeats);
        println!(
            "| {name} | {age} | {} | {grow:.2} | {draw:.2} | {describe:.1} |",
            plant.stats.triangles
        );
    }
}

fn ranking(labels: bool) {
    let bases = candidates();
    let options = ImageFitOptions::default();
    let names: Vec<&'static str> = presets()
        .iter()
        .map(|(name, _)| *name)
        .filter(|name| !name.ends_with("_rooted"))
        .collect();
    println!(
        "| target | age | leaves | rank of its preset | first three | s |\n|---|---|---|---|---|---|"
    );
    let (mut first, mut top3, mut count) = (0, 0, 0);
    for (index, name) in names.iter().enumerate() {
        let target = target(name, index as u32, false, labels);
        let clock = Instant::now();
        let ranked = rank_species(&target.silhouette, &bases, &options).unwrap();
        let rank = 1 + ranked.iter().position(|s| s.label == *name).unwrap();
        let head: Vec<String> = ranked
            .iter()
            .take(3)
            .map(|s| format!("{} {:.3}", s.label, s.terms.total))
            .collect();
        first += usize::from(rank == 1);
        top3 += usize::from(rank <= 3);
        count += 1;
        println!(
            "| {} | {} | {} | {rank} | {} | {:.1} |",
            target.name,
            target.params.age,
            if target.leaves { "on" } else { "off" },
            head.join(", "),
            clock.elapsed().as_secs_f64()
        );
    }
    println!("\nOwn preset first: {first}/{count}; in the first three: {top3}/{count}.");
}

/// Mean skeleton distance between the target plant and `seeds` plants of `species`.
fn skeleton_distance(target: &Target, species: &Species, age: u16, seeds: u32) -> f64 {
    let options = DistanceOptions::default();
    let truth = grow_skeleton(&target.species, &target.params);
    let step = step_for(pruned_height(&truth, 0.0), &options);
    let truth = Descriptor::new(&truth, step, &options).unwrap();
    let total: f64 = (0..seeds)
        .map(|k| {
            let params = GenParams::new(plant_seed(0xD157, k), age);
            let skeleton = grow_skeleton(species, &params);
            let scale = pruned_height(&grow_skeleton(&target.species, &target.params), 0.0)
                / pruned_height(&skeleton, 0.0).max(1e-6);
            let scaled = grow_skeleton(species, &params.with_scale(scale));
            Descriptor::new(&scaled, step, &options)
                .map_or(1.0, |d| truth.compare(&d, &options).total)
        })
        .sum();
    total / f64::from(seeds)
}

/// The skeleton distances before and after of a fit, and its table line.
fn recovery_line(target: &Target, result: &ImageFitResult, kind: &str, seconds: f64) -> [f64; 4] {
    let base = preset(&result.label).unwrap();
    let screened = result.report["screening"]["age"].as_u64().unwrap() as u16;
    let before = skeleton_distance(target, &base, screened, 8);
    let after = skeleton_distance(target, &result.species, result.fitted.age, 8);
    println!(
        "| {} | {} | {kind} | {} | {:.4} | {:.4} | {before:.4} | {after:.4} | {}/{} | {}/{} | {seconds:.1} |",
        target.name,
        result.label,
        result.report["evaluations"],
        result.before.total,
        result.after.total,
        target.params.age,
        result.fitted.age,
        if target.leaves { "on" } else { "off" },
        if result.leaves { "on" } else { "off" },
    );
    [result.before.total, result.after.total, before, after]
}

fn median(values: impl Iterator<Item = f64>) -> f64 {
    let mut values: Vec<f64> = values.collect();
    values.sort_by(f64::total_cmp);
    values[values.len() / 2]
}

/// Parameters a silhouette can be expected to hold: the outline and the filling.
const SHAPE: [&str; 9] = [
    "age",
    "growth.axis_length",
    "growth.branching_angle",
    "growth.gravitropic_setpoint",
    "growth.branch_probability",
    "growth.bare_base",
    "growth.apical_dominance",
    "foliage.length",
    "foliage.density",
];

fn recovery(out: &Path, max_factor: f64, shape: bool, labels: bool) {
    std::fs::create_dir_all(out).unwrap();
    let bases = candidates();
    let options = ImageFitOptions {
        max_factor,
        parameters: shape.then(|| SHAPE.map(str::to_owned).to_vec()),
        ..ImageFitOptions::default()
    };
    println!(
        "\nmax_factor {max_factor}, parameters {}, {} targets\n",
        if shape { "shape" } else { "default" },
        if labels { "labelled" } else { "plain" }
    );
    println!(
        "| target | from | choice | candidates | silhouette before | after | skeleton before | after | age true/fit | leaves true/fit | s |"
    );
    println!("|---|---|---|---|---|---|---|---|---|---|---|");
    let mut rows: [Vec<[f64; 4]>; 2] = [Vec::new(), Vec::new()];
    for (index, name) in RECOVERY.iter().enumerate() {
        let target = target(name, 100 + index as u32, true, labels);
        let clock = Instant::now();
        let own = fit_image(
            &target.silhouette,
            preset_toml(name).unwrap(),
            name,
            &options,
        );
        let own = own.unwrap();
        rows[0].push(recovery_line(
            &target,
            &own,
            "own preset",
            clock.elapsed().as_secs_f64(),
        ));
        let clock = Instant::now();
        let auto = fit_image_auto(&target.silhouette, &bases, 3, &options).unwrap();
        let best = &auto.fits[0];
        let rank = 1 + auto
            .ranking
            .iter()
            .position(|s| s.label == target.preset)
            .unwrap();
        let kind = format!("screened (own preset ranked {rank})");
        rows[1].push(recovery_line(
            &target,
            best,
            &kind,
            clock.elapsed().as_secs_f64(),
        ));
        for (result, kind) in [(&own, "own"), (best, "auto")] {
            let mut row = vec![&target.silhouette];
            row.extend(result.silhouettes.iter());
            silhouette_sheet(&row)
                .write_png(out.join(format!("{}_{kind}.png", target.name)))
                .unwrap();
            std::fs::write(
                out.join(format!("{}_{kind}.toml", target.name)),
                &result.toml,
            )
            .unwrap();
        }
    }
    println!(
        "\n| fit | median silhouette before | after | median skeleton before | after | skeleton closer |\n|---|---|---|---|---|---|"
    );
    for (label, rows) in ["own preset", "screened"].iter().zip(&rows) {
        let column = |k: usize| median(rows.iter().map(|r| r[k]));
        let closer = rows.iter().filter(|r| r[3] < r[2]).count();
        println!(
            "| {label} | {:.4} | {:.4} | {:.4} | {:.4} | {closer}/{} |",
            column(0),
            column(1),
            column(2),
            column(3),
            rows.len()
        );
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |name: &str| args.iter().any(|a| a == name);
    let (labels, shape) = (flag("labels"), flag("shape"));
    let out = args.get(1).map(Path::new);
    let max_factor = args.get(2).and_then(|f| f.parse().ok()).unwrap_or(1.5);
    match (args.first().map(String::as_str), out) {
        (Some("separation"), _) => separation(),
        (Some("timing"), _) => timing(),
        (Some("ranking"), _) => ranking(labels),
        (Some("recovery"), Some(out)) => recovery(out, max_factor, shape, labels),
        _ => eprintln!(
            "usage: image_validate separation|timing|ranking [labels]|recovery OUT_DIR F [shape] [labels]"
        ),
    }
}
