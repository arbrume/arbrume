//! Fitting the parameters of a species to the silhouette of a plant in an image.
//!
//! The target is a [`Silhouette`]: the mask of one plant in a photograph, framed. The
//! objective of a point of the search space is the mean [`ImageTerms::total`] between the
//! target and the silhouettes of the plants the point grows with `seeds` plant seeds,
//! each meshed and drawn from the side at the azimuth of its seed ([`view_of`]): the
//! photograph does not say from where around the plant it was taken, so a candidate is
//! judged over several directions. The same seeds serve every candidate.
//!
//! **Screening.** A silhouette holds neither the age of the plant nor whether a
//! broadleaf is in leaf. The base species is first drawn young, at the middle and old
//! (the ends and the middle of its `variation.age`), with and without leaves when
//! [`Leaves::Auto`]; the closest of these is where the search starts.
//! [`fit_image_auto`] screens several species this way, ranks them and fits the closest.
//!
//! **Search.** As [`crate::fit`]: the fitted jitterable parameters are multiplied by
//! `exp(x)`, the age is `round(base_age * exp(x))`, every coordinate within
//! `ln(max_factor)` of its start and the age also within the `variation.age` of the base
//! species, and [`Cmaes`] minimises the objective. Without
//! `parameters`, the fitted ones are the jitterable parameters that change the
//! silhouette of the base species (each probed with [`PROBE_FACTORS`] on one plant),
//! plus the age. The scale is not searched: a framed silhouette has no size. With
//! `height`, the height of the plant in meters, the scale is the one that brings the
//! mean height of the fitted plants to it.
//!
//! The result is a species file, as [`crate::fit`] writes, and a report with the terms
//! before and after on held-out seeds. A fit depends on the target, the base species,
//! the options and the fit seed, never on the number of threads.

use arbrume_core::math::DetMath;
use std::fmt::Write as _;
use std::time::Instant;

use arbrume_core::rng::mix64;
use arbrume_core::species::{JITTERABLE, Species};
use arbrume_gen::{Budget, GenParams, Generator, Plant, plant_seed, run_batch};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::FitError;
use crate::cmaes::{Cmaes, CmaesSettings};
use crate::fit::{Generation, species_toml, spread_variation};
use crate::silhouette::{
    ImageTerms, Silhouette, SilhouetteDescriptor, SilhouetteOptions, SilhouetteRenderer, View,
};
use crate::space::{Decoded, PROBE_FACTORS, Parameter, Space};

/// Name of the report format.
pub const IMAGE_REPORT_FORMAT: &str = "arbrume-image-fit-report";

/// Silhouettes of the fitted species kept in an [`ImageFitResult`].
const KEPT_SILHOUETTES: usize = 4;

/// Whether the plants are drawn with their leaves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Leaves {
    /// With leaves.
    On,
    /// Wood only, as a deciduous plant in winter.
    Off,
    /// Whichever is closer to the target at the screening.
    Auto,
}

/// Settings of an image fit. The defaults are settings, not calibrated values.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ImageFitOptions {
    /// Names of the fitted parameters (`age`, jitterable names); `None` for the
    /// jitterable parameters that change the silhouette of the base species, plus age.
    pub parameters: Option<Vec<String>>,
    /// Plant seeds, and view azimuths, per candidate.
    pub seeds: usize,
    /// Largest number of candidates evaluated.
    pub budget: usize,
    /// Seed of the fit: of the search and of the plant seeds.
    pub seed: u64,
    /// Factors and the age ratio are searched in `[1 / max_factor, max_factor]`.
    pub max_factor: f64,
    /// Population of the evolution strategy; 0 for its default.
    pub lambda: usize,
    /// Generations without improvement before stopping.
    pub patience: usize,
    /// Smallest improvement of the best distance that counts.
    pub tolerance: f64,
    /// Stop when the largest standard deviation of the search is below this.
    pub min_std: f64,
    /// Weight of the squared distance to the bounds.
    pub penalty: f64,
    /// Seeds of the held-out evaluation.
    pub holdout: usize,
    /// Elevation of the camera above the horizon, degrees.
    pub elevation: f32,
    /// Whether the target is in leaf.
    pub leaves: Leaves,
    /// Mesh quality of the candidates (`GenParams::with_quality`).
    pub quality: f32,
    /// Largest number of triangles of a candidate mesh, whose quality is lowered to fit
    /// (`Generator::generate_within`); 0 for no limit.
    pub triangles: usize,
    /// Height of the target plant in meters, when known; sets the fitted scale.
    pub height: Option<f32>,
    /// Settings of the silhouettes and of their distance.
    pub silhouette: SilhouetteOptions,
}

impl Default for ImageFitOptions {
    fn default() -> Self {
        Self {
            parameters: None,
            seeds: 4,
            budget: 600,
            seed: 0,
            max_factor: 1.5,
            lambda: 0,
            patience: 30,
            tolerance: 1e-4,
            min_std: 1e-3,
            penalty: 1.0,
            holdout: 16,
            elevation: 0.0,
            leaves: Leaves::Auto,
            quality: 1.0,
            triangles: 150_000,
            height: None,
            silhouette: SilhouetteOptions::default(),
        }
    }
}

impl ImageFitOptions {
    fn validate(&self) -> Result<(), FitError> {
        if self.seeds == 0 || self.max_factor <= 1.0 || !self.max_factor.is_finite() {
            return Err(FitError::invalid("seeds must be >= 1 and max_factor > 1"));
        }
        if !(self.quality > 0.0 && self.quality.is_finite()) {
            return Err(FitError::invalid("quality must be positive"));
        }
        if self.height.is_some_and(|h| !(h > 0.0 && h.is_finite())) {
            return Err(FitError::invalid("height must be positive"));
        }
        self.silhouette.validate()
    }
}

/// The view in which the plant of seed `seed` is drawn: an azimuth drawn from the seed,
/// uniform over the turn, at `elevation`.
#[must_use]
pub fn view_of(seed: u64, elevation: f32) -> View {
    let turn = (mix64(seed ^ 0xA21_0717) >> 40) as f32 / (1_u64 << 24) as f32;
    View {
        azimuth: 360.0 * turn,
        elevation,
    }
}

/// One evaluated candidate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImageCandidate {
    /// Point of the search space.
    pub x: Vec<f64>,
    /// Mean terms over the seeds.
    pub terms: ImageTerms,
    /// Standard deviation of the total over the seeds.
    pub spread: f64,
    /// Objective: the mean total plus the bound penalty.
    pub value: f64,
    /// Generation that sampled it.
    pub generation: u64,
}

/// How close a species is to the target before any search.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Screening {
    /// Label of the species.
    pub label: String,
    /// Age of the closest draw.
    pub age: u16,
    /// Whether the closest draw has leaves.
    pub leaves: bool,
    /// Mean terms of the closest draw over the training seeds.
    pub terms: ImageTerms,
}

/// The result of an image fit.
#[derive(Debug, Clone, PartialEq)]
pub struct ImageFitResult {
    /// Label of the base species.
    pub label: String,
    /// The fitted species file.
    pub toml: String,
    /// The fitted species, parsed from `toml`.
    pub species: Species,
    /// Age, scale and factors of the best candidate.
    pub fitted: Decoded,
    /// Whether the fitted plants are drawn with leaves.
    pub leaves: bool,
    /// Mean terms of the base species at the screened age on the held-out seeds.
    pub before: ImageTerms,
    /// Mean terms of the best candidate on the held-out seeds.
    pub after: ImageTerms,
    /// Silhouettes of the fitted species on the first held-out seeds.
    pub silhouettes: Vec<Silhouette>,
    /// The report: screening, distances, settings and history.
    pub report: Value,
}

/// The result of [`fit_image_auto`].
#[derive(Debug, Clone, PartialEq)]
pub struct ImageAutoFit {
    /// Every species screened, closest first.
    pub ranking: Vec<Screening>,
    /// The fits of the closest species, best held-out distance first.
    pub fits: Vec<ImageFitResult>,
}

/// One thing to draw: a species at an age, with or without leaves.
struct Trial<'s> {
    species: Option<&'s Species>,
    age: u16,
    leaves: bool,
}

/// Everything a fit reads, prepared once.
struct Problem<'a> {
    label: &'a str,
    base_toml: &'a str,
    base: Species,
    target: &'a SilhouetteDescriptor,
    options: &'a ImageFitOptions,
    train: Vec<u64>,
    holdout: Vec<u64>,
}

/// The state of a search.
struct Search {
    space: Space,
    dropped: Vec<String>,
    leaves: bool,
    cmaes: Cmaes,
    archive: Vec<ImageCandidate>,
    best: usize,
    history: Vec<Generation>,
    stall: usize,
    stopped: Option<&'static str>,
}

/// Grows and meshes `trial` with `seed` into `plant`; whether it succeeded.
fn grow(
    generator: &mut Generator,
    plant: &mut Plant,
    trial: &Trial<'_>,
    seed: u64,
    options: &ImageFitOptions,
) -> bool {
    let Some(species) = trial.species else {
        return false;
    };
    let mut params = GenParams::new(seed, trial.age).with_quality(options.quality);
    if !trial.leaves {
        params.mesh.leaf_fraction = 0.0;
    }
    let budget = Budget {
        triangles: (options.triangles > 0).then_some(options.triangles),
        vertices: None,
    };
    generator
        .generate_within(species, &params, &budget, plant)
        .is_ok()
}

/// The silhouette of every trial with every seed, in trial then seed order.
fn draw(problem: &Problem<'_>, trials: &[Trial<'_>], seeds: &[u64]) -> Vec<Option<Silhouette>> {
    let options = problem.options;
    run_batch(trials.len() * seeds.len(), |generator, plant, job| {
        let (trial, seed) = (&trials[job / seeds.len()], seeds[job % seeds.len()]);
        if !grow(generator, plant, trial, seed, options) {
            return None;
        }
        let view = view_of(seed, options.elevation);
        SilhouetteRenderer::new().render(&plant.mesh, view, &options.silhouette)
    })
}

/// Mean terms, seed-to-seed standard deviation of the total and mean plant height of
/// every trial over `seeds`; a trial that cannot be grown or drawn gets the largest
/// distance.
fn measure(
    problem: &Problem<'_>,
    trials: &[Trial<'_>],
    seeds: &[u64],
) -> Vec<(ImageTerms, f64, f32)> {
    let options = problem.options;
    let per_seed = run_batch(trials.len() * seeds.len(), |generator, plant, job| {
        let (trial, seed) = (&trials[job / seeds.len()], seeds[job % seeds.len()]);
        if !grow(generator, plant, trial, seed, options) {
            return (ImageTerms::WORST, 0.0);
        }
        let view = view_of(seed, options.elevation);
        let terms = SilhouetteRenderer::new()
            .render(&plant.mesh, view, &options.silhouette)
            .map_or(ImageTerms::WORST, |silhouette| {
                let descriptor = SilhouetteDescriptor::new(&silhouette, &options.silhouette);
                problem
                    .target
                    .compare(&descriptor, &options.silhouette.weights)
            });
        (terms, plant.stats.height)
    });
    per_seed
        .chunks(seeds.len())
        .map(|results| {
            let terms: Vec<ImageTerms> = results.iter().map(|r| r.0).collect();
            let mean = ImageTerms::mean(&terms);
            let count = terms.len() as f64;
            let var = terms
                .iter()
                .map(|t| (t.total - mean.total).det_powi(2))
                .sum::<f64>()
                / count;
            let grown = results.iter().filter(|r| r.1 > 0.0).count().max(1);
            let height = results.iter().map(|r| r.1).sum::<f32>() / grown as f32;
            (mean, var.sqrt(), height)
        })
        .collect()
}

/// The closest of the base species young, at the middle and old, with and without
/// leaves as the options allow.
fn screen(problem: &Problem<'_>) -> Screening {
    let [young, old] = problem.base.variation.age;
    let mut ages = vec![young, u16::midpoint(young, old), old];
    ages.dedup();
    let leaves: &[bool] = match problem.options.leaves {
        Leaves::On => &[true],
        Leaves::Off => &[false],
        Leaves::Auto => &[true, false],
    };
    let trials: Vec<Trial<'_>> = ages
        .iter()
        .flat_map(|&age| {
            leaves.iter().map(move |&leaves| Trial {
                species: Some(&problem.base),
                age,
                leaves,
            })
        })
        .collect();
    let results = measure(problem, &trials, &problem.train);
    let mut best = 0;
    for (index, result) in results.iter().enumerate() {
        if result.0.total < results[best].0.total {
            best = index;
        }
    }
    Screening {
        label: problem.label.to_owned(),
        age: trials[best].age,
        leaves: trials[best].leaves,
        terms: results[best].0,
    }
}

/// Splits the jitterable parameters into those whose factors [`PROBE_FACTORS`] change the
/// silhouette of the base species as screened, and the others.
fn silhouette_parameters(
    problem: &Problem<'_>,
    screening: &Screening,
) -> (Vec<String>, Vec<String>) {
    let probes: Vec<Option<Species>> = std::iter::once(Some(problem.base.clone()))
        .chain(JITTERABLE.iter().flat_map(|name| {
            PROBE_FACTORS.map(|factor| {
                problem
                    .base
                    .with_factor(name, factor)
                    .filter(|s| s.validate().is_ok())
            })
        }))
        .collect();
    let trials: Vec<Trial<'_>> = probes
        .iter()
        .map(|species| Trial {
            species: species.as_ref(),
            age: screening.age,
            leaves: screening.leaves,
        })
        .collect();
    let drawn = draw(problem, &trials, &problem.train[..1]);
    let per = PROBE_FACTORS.len();
    let (mut kept, mut dropped) = (Vec::new(), Vec::new());
    for (index, name) in JITTERABLE.iter().enumerate() {
        let probes = &drawn[(1 + index * per)..=((index + 1) * per)];
        let changes = probes.iter().any(|s| s.is_some() && *s != drawn[0]);
        if changes {
            kept.push((*name).to_owned());
        } else {
            dropped.push((*name).to_owned());
        }
    }
    (kept, dropped)
}

/// Mean terms and spread of every point of `xs` over `seeds`.
fn evaluate(
    problem: &Problem<'_>,
    search: &Search,
    xs: &[Vec<f64>],
    seeds: &[u64],
) -> Vec<(ImageTerms, f64, f32)> {
    let decoded: Vec<Decoded> = xs.iter().map(|x| search.space.decode(x)).collect();
    let species: Vec<Option<Species>> = decoded
        .iter()
        .map(|d| d.species(&problem.base).ok())
        .collect();
    let trials: Vec<Trial<'_>> = decoded
        .iter()
        .zip(&species)
        .map(|(decoded, species)| Trial {
            species: species.as_ref(),
            age: decoded.age,
            leaves: search.leaves,
        })
        .collect();
    measure(problem, &trials, seeds)
}

/// Adds the evaluated `points` to the archive and updates the best; returns their
/// objective values.
fn record(
    search: &mut Search,
    points: &[Vec<f64>],
    results: &[(ImageTerms, f64, f32)],
    penalty: f64,
) -> Vec<f64> {
    let mut values = Vec::with_capacity(points.len());
    for (x, (terms, spread, _)) in points.iter().zip(results) {
        let value = terms.total + penalty * search.space.outside(x);
        values.push(value);
        search.archive.push(ImageCandidate {
            x: x.clone(),
            terms: *terms,
            spread: *spread,
            value,
            generation: search.cmaes.generation,
        });
        let index = search.archive.len() - 1;
        if value < search.archive[search.best].value {
            search.best = index;
        }
    }
    values
}

/// The search space around the screened species, its strategy and its first point.
fn start(problem: &Problem<'_>, screening: &Screening) -> Result<Search, FitError> {
    let options = problem.options;
    let (names, dropped) = if let Some(names) = &options.parameters {
        (names.clone(), Vec::new())
    } else {
        let (mut kept, dropped) = silhouette_parameters(problem, screening);
        kept.push("age".to_owned());
        (kept, dropped)
    };
    let parameters: Vec<Parameter> = names
        .iter()
        .map(|n| Parameter::parse(n))
        .collect::<Result<_, _>>()?;
    if parameters.is_empty() || parameters.contains(&Parameter::Scale) {
        return Err(FitError::invalid(
            "an image fit needs parameters, and cannot fit `scale` (use the height)",
        ));
    }
    let width = options.max_factor.det_ln();
    let count = parameters.len();
    let base_age = f64::from(screening.age);
    let [young, old] = problem
        .base
        .variation
        .age
        .map(|age| (f64::from(age) / base_age).det_ln());
    let bound =
        |p: &Parameter, age: f64, other: f64| if *p == Parameter::Age { age } else { other };
    let space = Space {
        lower: parameters
            .iter()
            .map(|p| bound(p, young.max(-width), -width))
            .collect(),
        upper: parameters
            .iter()
            .map(|p| bound(p, old.min(width), width))
            .collect(),
        parameters,
        start: vec![0.0; count],
        base_age: f64::from(screening.age),
        base_scale: 1.0,
    };
    let settings = CmaesSettings {
        lambda: options.lambda,
        sigma: 0.3 * width,
        seed: options.seed,
    };
    let mut search = Search {
        cmaes: Cmaes::new(space.start.clone(), &settings),
        space,
        dropped,
        leaves: screening.leaves,
        archive: Vec::new(),
        best: 0,
        history: Vec::new(),
        stall: 0,
        stopped: None,
    };
    let points = [search.space.start.clone()];
    let results = evaluate(problem, &search, &points, &problem.train);
    record(&mut search, &points, &results, options.penalty);
    Ok(search)
}

/// Runs one generation: samples, evaluates, updates the strategy and the stop reason.
fn generation(problem: &Problem<'_>, search: &mut Search) {
    let options = problem.options;
    let lambda = search.cmaes.lambda();
    if search.archive.len() + lambda > options.budget {
        search.stopped = Some("budget");
        return;
    }
    let xs = search.cmaes.ask();
    let results = evaluate(problem, search, &xs, &problem.train);
    let previous = search.archive[search.best].value;
    let values = record(search, &xs, &results, options.penalty);
    let best = search.archive[search.best].value;
    search.stall = if best < previous - options.tolerance {
        0
    } else {
        search.stall + 1
    };
    search.cmaes.tell(&xs, &values);
    search.history.push(Generation {
        generation: search.cmaes.generation - 1,
        evaluations: search.archive.len(),
        best,
        mean: values.iter().sum::<f64>() / values.len() as f64,
        sigma: search.cmaes.sigma,
    });
    if search.stall >= options.patience {
        search.stopped = Some("no improvement");
    } else if search.cmaes.max_std() < options.min_std {
        search.stopped = Some("converged");
    }
}

/// The two comment lines at the top of the fitted species file.
fn header(problem: &Problem<'_>, fitted: &Decoded, leaves: bool, held: [f64; 2]) -> String {
    let mut header = String::new();
    let _ = writeln!(
        header,
        "# Fitted by `arbrume fit-image` from `{}`: age {}, scale {:.4}, leaves {}.",
        problem.label,
        fitted.age,
        fitted.scale,
        if leaves { "on" } else { "off" }
    );
    let _ = writeln!(
        header,
        "# Silhouette distance on {} held-out seeds: {:.4} for the base, {:.4} fitted.",
        problem.holdout.len(),
        held[0],
        held[1]
    );
    header
}

/// Held-out evaluation, scale, variation, species file and report.
fn finish(
    problem: &Problem<'_>,
    screening: &Screening,
    search: &Search,
    seconds: f64,
) -> Result<ImageFitResult, FitError> {
    let options = problem.options;
    let best = &search.archive[search.best];
    let space = &search.space;
    let mut fitted = space.decode(&best.x);
    let points = [space.start.clone(), best.x.clone()];
    let held = evaluate(problem, search, &points, &problem.holdout);
    if let Some(height) = options.height.filter(|_| held[1].2 > 0.0) {
        fitted.scale = height / held[1].2;
    }
    let limit = best.terms.total + best.spread;
    let good: Vec<&[f64]> = search
        .archive
        .iter()
        .filter(|c| c.value <= limit && space.outside(&c.x) == 0.0)
        .map(|c| c.x.as_slice())
        .collect();
    let mut variation = spread_variation(space, &good, &best.x);
    variation.scale = if options.height.is_some() {
        [fitted.scale; 2]
    } else {
        problem.base.variation.scale
    };
    let species = fitted.species(&problem.base)?;
    let totals = [held[0].0.total, held[1].0.total];
    let header = header(problem, &fitted, search.leaves, totals);
    let toml = species_toml(problem.base_toml, &species, &fitted, &variation, &header)?;
    let parsed = Species::from_toml_str(&toml)
        .map_err(|e| FitError::invalid(format!("fitted species: {e}")))?;
    let trial = Trial {
        species: Some(&species),
        age: fitted.age,
        leaves: search.leaves,
    };
    let kept = KEPT_SILHOUETTES.min(problem.holdout.len());
    let silhouettes = draw(problem, &[trial], &problem.holdout[..kept]);
    let names: Vec<&str> = space.parameters.iter().map(Parameter::name).collect();
    let factors: serde_json::Map<String, Value> = fitted
        .factors
        .iter()
        .map(|(n, f)| (n.clone(), json!(f)))
        .collect();
    let report = json!({
        "format": IMAGE_REPORT_FORMAT,
        "base": problem.label,
        "screening": screening,
        "parameters": names,
        "dropped_parameters": search.dropped,
        "options": options,
        "seeds": { "train": problem.train, "holdout": problem.holdout },
        "before": { "holdout": held[0].0, "holdout_spread": held[0].1, "age": screening.age },
        "after": {
            "train": best.terms, "train_spread": best.spread,
            "holdout": held[1].0, "holdout_spread": held[1].1,
            "mean_height_at_scale_1": held[1].2,
        },
        "fitted": {
            "age": fitted.age, "scale": fitted.scale, "leaves": search.leaves,
            "factors": factors,
        },
        "variation": variation,
        "generations": search.history.len(),
        "evaluations": search.archive.len(),
        "growths": search.archive.len() * problem.train.len(),
        "stopped": search.stopped,
        "seconds": seconds,
        "history": search.history,
    });
    Ok(ImageFitResult {
        label: problem.label.to_owned(),
        toml,
        species: parsed,
        fitted,
        leaves: search.leaves,
        before: held[0].0,
        after: held[1].0,
        silhouettes: silhouettes.into_iter().flatten().collect(),
        report,
    })
}

/// The problem of fitting `base_toml` to `target`.
fn problem<'a>(
    target: &'a SilhouetteDescriptor,
    base_toml: &'a str,
    label: &'a str,
    options: &'a ImageFitOptions,
) -> Result<Problem<'a>, FitError> {
    let base = Species::from_toml_str(base_toml).map_err(arbrume_gen::GenError::from)?;
    base.validate().map_err(arbrume_gen::GenError::from)?;
    let seeds = |seed: u64, count: usize| (0..count as u32).map(|k| plant_seed(seed, k)).collect();
    Ok(Problem {
        label,
        base_toml,
        base,
        target,
        options,
        train: seeds(options.seed, options.seeds),
        holdout: seeds(!options.seed, options.holdout.max(1)),
    })
}

/// Searches from `screening` and writes the result.
fn search(problem: &Problem<'_>, screening: &Screening) -> Result<ImageFitResult, FitError> {
    let clock = Instant::now();
    let mut search = start(problem, screening)?;
    while search.stopped.is_none() {
        generation(problem, &mut search);
    }
    finish(problem, screening, &search, clock.elapsed().as_secs_f64())
}

/// Fits `base_toml`, a species file labelled `label`, to the silhouette `target`.
///
/// # Errors
///
/// Returns [`FitError::Gen`] for an invalid base species and [`FitError::Invalid`] for
/// bad options or a parameter name that is not known.
pub fn fit_image(
    target: &Silhouette,
    base_toml: &str,
    label: &str,
    options: &ImageFitOptions,
) -> Result<ImageFitResult, FitError> {
    options.validate()?;
    let target = SilhouetteDescriptor::new(target, &options.silhouette);
    let problem = problem(&target, base_toml, label, options)?;
    let screening = screen(&problem);
    search(&problem, &screening)
}

/// Screens every species of `bases` (label and species file) against `target`: the
/// closest draw of each, closest species first. No search.
///
/// # Errors
///
/// As [`fit_image`].
pub fn rank_species(
    target: &Silhouette,
    bases: &[(String, String)],
    options: &ImageFitOptions,
) -> Result<Vec<Screening>, FitError> {
    options.validate()?;
    let target = SilhouetteDescriptor::new(target, &options.silhouette);
    let mut ranking = bases
        .iter()
        .map(|(label, toml)| Ok(screen(&problem(&target, toml, label, options)?)))
        .collect::<Result<Vec<Screening>, FitError>>()?;
    ranking.sort_by(|a, b| a.terms.total.total_cmp(&b.terms.total));
    Ok(ranking)
}

/// Screens every species of `bases` (label and species file) against `target`, fits the
/// `top` closest and returns them best first, with the ranking of all.
///
/// # Errors
///
/// As [`fit_image`], and [`FitError::Invalid`] when `bases` is empty, `top` is 0 or two
/// bases share a label.
pub fn fit_image_auto(
    target: &Silhouette,
    bases: &[(String, String)],
    top: usize,
    options: &ImageFitOptions,
) -> Result<ImageAutoFit, FitError> {
    if bases.is_empty() || top == 0 {
        return Err(FitError::invalid("no base species to fit"));
    }
    let repeated = |(at, (label, _)): (usize, &(String, String))| {
        bases[..at].iter().any(|(other, _)| other == label)
    };
    if bases.iter().enumerate().any(repeated) {
        return Err(FitError::invalid("two base species share a label"));
    }
    let ranking = rank_species(target, bases, options)?;
    let target = SilhouetteDescriptor::new(target, &options.silhouette);
    let mut fits = Vec::new();
    for screening in ranking.iter().take(top) {
        let toml = bases
            .iter()
            .find(|(label, _)| *label == screening.label)
            .map_or("", |(_, toml)| toml.as_str());
        let problem = problem(&target, toml, &screening.label, options)?;
        fits.push(search(&problem, screening)?);
    }
    fits.sort_by(|a, b| a.after.total.total_cmp(&b.after.total));
    Ok(ImageAutoFit { ranking, fits })
}
