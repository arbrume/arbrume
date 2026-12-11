//! `arbrume fit-image`: fitting a species to the mask of a plant in an image
//! ([`arbrume_fit::fit_image`], `docs/image-fitting.md`).
//!
//! The mask is a PNG: the alpha of a cut-out, a grey image, white where the plant is, or
//! labels, red for wood and green for foliage on black or transparent.
//! `--from` names one base species, several separated by commas, or `auto` for every
//! built-in preset but the rooted copies; several are screened against the mask and the
//! `--top` closest fitted. The command writes the species file of the best fit (`--out`),
//! the report as JSON (`--report`) and a sheet of silhouettes (`--sheet`): the target,
//! then plants of the fitted species.

use std::path::{Path, PathBuf};

use arbrume_fit::{
    ImageAutoFit, ImageFitOptions, ImageTerms, Leaves, Silhouette, SilhouetteOptions,
    fit_image_auto, silhouette_sheet,
};
use arbrume_gen::presets;
use clap::{Args, ValueEnum};
use serde_json::json;

use crate::error::CliError;
use crate::source::resolve;

/// Whether the plant of the mask is in leaf.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum LeavesChoice {
    /// Whichever is closer to the mask.
    Auto,
    /// In leaf.
    On,
    /// Wood only.
    Off,
}

/// What the mask holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum MaskKind {
    /// The plant down to the gaps between its leaves and branches.
    Fine,
    /// The outline of the plant, as segmentation models give it.
    Outline,
}

/// Arguments of `arbrume fit-image`.
#[derive(Debug, Args)]
pub struct FitImageArgs {
    /// Mask of the plant: a PNG, its alpha when it has one, else white on black; or
    /// labels, red wood and green foliage on black or transparent.
    #[arg(long)]
    mask: PathBuf,
    /// Base species: preset names or species files separated by commas, or `auto`.
    #[arg(long, value_delimiter = ',', default_value = "auto")]
    from: Vec<String>,
    /// Number of the closest base species that are fitted.
    #[arg(long, default_value_t = 3)]
    top: usize,
    /// Whether the plant is in leaf.
    #[arg(long, value_enum, default_value = "auto")]
    leaves: LeavesChoice,
    /// What the mask holds.
    #[arg(long, value_enum, default_value = "fine")]
    mask_kind: MaskKind,
    /// Elevation of the camera above the horizon, degrees.
    #[arg(long, default_value_t = 0.0, allow_negative_numbers = true)]
    elevation: f32,
    /// Height of the plant in meters; sets the scale of the fitted species.
    #[arg(long)]
    height: Option<f32>,
    /// Fitted parameters: `age` and jitterable names [default: the jitterable
    /// parameters that change the silhouette of the base species, and age].
    #[arg(long, value_delimiter = ',')]
    params: Vec<String>,
    /// Plant seeds, and view directions, per candidate.
    #[arg(long, default_value_t = 4)]
    seeds: usize,
    /// Largest number of candidates evaluated per fitted species.
    #[arg(long, default_value_t = 600)]
    budget: usize,
    /// Seed of the fit.
    #[arg(long, default_value_t = 0)]
    seed: u64,
    /// Held-out seeds of the final evaluation.
    #[arg(long, default_value_t = 16)]
    holdout: usize,
    /// Search factors in [1/F, F].
    #[arg(long, value_name = "F", default_value_t = ImageFitOptions::default().max_factor)]
    max_factor: f64,
    /// Mesh quality of the candidates.
    #[arg(long, default_value_t = 1.0)]
    quality: f32,
    /// Fitted species file to write.
    #[arg(long, default_value = "fitted.toml")]
    out: PathBuf,
    /// Report to write as JSON.
    #[arg(long)]
    report: Option<PathBuf>,
    /// Sheet of silhouettes to write as PNG: the target, then the fitted species.
    #[arg(long)]
    sheet: Option<PathBuf>,
    /// Worker threads [default: all cores].
    #[arg(long)]
    jobs: Option<usize>,
    /// Print errors only.
    #[arg(long, short)]
    quiet: bool,
}

/// The fit options of `args`.
fn options(args: &FitImageArgs) -> ImageFitOptions {
    ImageFitOptions {
        parameters: (!args.params.is_empty()).then(|| args.params.clone()),
        seeds: args.seeds,
        budget: args.budget,
        seed: args.seed,
        holdout: args.holdout,
        max_factor: args.max_factor,
        elevation: args.elevation,
        leaves: match args.leaves {
            LeavesChoice::Auto => Leaves::Auto,
            LeavesChoice::On => Leaves::On,
            LeavesChoice::Off => Leaves::Off,
        },
        quality: args.quality,
        height: args.height,
        silhouette: match args.mask_kind {
            MaskKind::Fine => SilhouetteOptions::default(),
            MaskKind::Outline => SilhouetteOptions::outline(),
        },
        ..ImageFitOptions::default()
    }
}

/// Label and species file of every base species of `--from`.
fn bases(from: &[String]) -> Result<Vec<(String, String)>, CliError> {
    if from.iter().any(|name| name == "auto") {
        return Ok(presets()
            .iter()
            .filter(|(name, _)| !name.ends_with("_rooted"))
            .map(|(name, text)| ((*name).to_owned(), (*text).to_owned()))
            .collect());
    }
    from.iter()
        .map(|spec| resolve(spec, Path::new(".")).map(|source| (source.label, source.text)))
        .collect()
}

/// One line with every term.
fn terms_line(terms: &ImageTerms) -> String {
    ImageTerms::NAMES
        .iter()
        .zip(terms.values())
        .map(|(name, value)| format!("{name} {value:.4}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Writes `bytes` to `path`.
fn write(path: &Path, bytes: &[u8]) -> Result<(), CliError> {
    std::fs::write(path, bytes).map_err(|e| CliError::failed(format!("{}: {e}", path.display())))
}

/// Writes the species file, the report and the sheet of the best fit.
fn write_outputs(
    args: &FitImageArgs,
    target: &Silhouette,
    fit: &ImageAutoFit,
) -> Result<(), CliError> {
    let best = &fit.fits[0];
    write(&args.out, best.toml.as_bytes())?;
    if let Some(path) = &args.report {
        let others: Vec<_> = fit.fits.iter().skip(1).map(|f| &f.report).collect();
        let report = json!({
            "ranking": fit.ranking,
            "best": best.report,
            "others": others,
        });
        let text = serde_json::to_string_pretty(&report).map_err(CliError::failed)?;
        write(path, text.as_bytes())?;
    }
    if let Some(path) = &args.sheet {
        let mut row = vec![target];
        row.extend(best.silhouettes.iter());
        silhouette_sheet(&row)
            .write_png(path)
            .map_err(CliError::failed)?;
    }
    Ok(())
}

/// Runs `arbrume fit-image`.
pub fn run(args: &FitImageArgs) -> Result<(), CliError> {
    let options = options(args);
    let bytes = std::fs::read(&args.mask)
        .map_err(|e| CliError::usage(format!("{}: {e}", args.mask.display())))?;
    let target = Silhouette::from_png(&bytes, &options.silhouette).map_err(CliError::usage)?;
    let bases = bases(&args.from)?;
    let run = || fit_image_auto(&target, &bases, args.top, &options);
    let fit = match args.jobs {
        Some(jobs) => rayon::ThreadPoolBuilder::new()
            .num_threads(jobs.max(1))
            .build()
            .map_err(CliError::failed)?
            .install(run),
        None => run(),
    }
    .map_err(CliError::usage)?;
    write_outputs(args, &target, &fit)?;
    if !args.quiet {
        for screening in fit.ranking.iter().take(args.top.max(5)) {
            println!(
                "screened {}: {:.4} at age {}, leaves {}",
                screening.label,
                screening.terms.total,
                screening.age,
                if screening.leaves { "on" } else { "off" }
            );
        }
        for result in &fit.fits {
            println!(
                "fitted {}: {:.4} before, {:.4} after",
                result.label, result.before.total, result.after.total
            );
        }
        let best = &fit.fits[0];
        println!("best:   {}", terms_line(&best.after));
        println!(
            "{}: age {}, scale {:.4}, leaves {}, {} candidates in {:.1} s; wrote {}",
            best.label,
            best.fitted.age,
            best.fitted.scale,
            if best.leaves { "on" } else { "off" },
            best.report["evaluations"],
            best.report["seconds"].as_f64().unwrap_or(0.0),
            args.out.display()
        );
    }
    Ok(())
}
