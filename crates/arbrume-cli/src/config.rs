//! The batch to generate: from the `gen` flags or from a batch config file.
//!
//! A config file lists species with their counts and parameter distributions:
//!
//! ```toml
//! out = "dataset"                 # output directory, `--out` takes precedence
//! seed = 42                       # base seed of every entry that sets none
//! quality = 1.0                   # mesh quality of every entry that sets none
//! lods = 1                        # levels of detail per plant
//! manifest = true                 # write manifest.jsonl, like `--manifest`
//! thumb = 256                     # write a thumbnail of this size next to each plant
//! thumb_format = "jpg"            # or "png"
//! age = { uniform = [10, 30] }    # default age distribution
//! scale = 1.0                     # default scale distribution
//! growth_frames = 0               # frames of a growth sequence per plant, 0 for none
//! annotations = "skeleton,labels" # ML annotations, as `--annotations`
//! textures = "files"             # "none", "embed" or "files", like `--textures`
//! junctions = "tier-b"           # "tier-a" (default) or "tier-b", like `--junctions`
//! lod = { wind = "texcoord", billboard = "cloud" } # as `--wind`, `--billboard`; also
//!                                 # `file`, `skin`, `instance_leaves` (docs/lod.md)
//!
//! [surroundings]                  # around every plant that sets none, in meters
//! envelope = { shape = "ellipsoid", center = [0.0, 4.0, 0.0], radii = [3.0, 4.0, 3.0] }
//! occluders = [{ shape = "box", min = [1.5, 0.0, -5.0], max = [1.8, 3.0, 5.0] }]
//!
//! [[species]]
//! preset = "broadleaf"            # or `path = "oak.toml"`, relative to this file
//! count = 100
//!
//! [[species]]
//! path = "oak.toml"
//! name = "oak_tall"               # label in file names, default the preset or file stem
//! count = 50
//! age = { normal = [25, 5], min = 5, max = 40 }
//! scale = { uniform = [0.8, 1.2] }
//! overrides = { "growth.axis_length" = 18.0 }
//! surroundings = { occluders = [{ shape = "sphere", center = [4.0, 6.0, 0.0], radius = 3.0, blocks = false, shade = 3.0 }] }
//! ```
//!
//! Surroundings act on species in the self-organizing mode; `docs/growth.md` describes
//! the shapes.
//!
//! A config file may also, or instead, list the plants of one stand, grown together so
//! that they shade one another (see [`crate::stand`]):
//!
//! ```toml
//! stand_file = true               # also write the whole stand as stand.glb
//!
//! [[stand]]
//! species = "open_grown_broadleaf" # preset, pack species or file
//! position = [0.0, 0.0, 0.0]      # meters, Y up
//! age = 18
//! seed = 1
//! scale = 1.0                     # optional
//! name = "big_tree"               # optional label in file names
//! ```
//!
//! The top-level `quality`, `textures`, `junctions` and `[surroundings]` apply to the
//! stand; its surroundings are in the frame of the stand.
//!
//! `snow = { load = 10.0 }` at the top level puts snow on every plant (docs/snow.md); an
//! optional `young_modulus` in it is in Pa.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use arbrume_core::species::Species;
use arbrume_gen::species_with_overrides;
use arbrume_gen::{
    Distribution, GenParams, Guides, Junctions, RandomSampler, Sampler, Snow, Surroundings,
};
use clap::ValueEnum;
use serde::Deserialize;

use crate::annotate::AnnotationSet;
use crate::batch::ThumbFormat;
use crate::error::CliError;
use crate::lods::{LodConfig, LodFile};
use crate::source::{SpeciesSource, resolve, sanitize};
use crate::stand::{StandPlant, load_stand};
use crate::textures::TextureChoice;
use arbrume_pack::split_species_id;

/// One species of a batch.
#[derive(Debug, Clone)]
pub struct Entry {
    /// Label in file names and in the manifest, unique within the batch.
    pub label: String,
    /// The species, overrides applied.
    pub species: Species,
    /// Number of plants, indexed `0..count`.
    pub count: u32,
    /// Parameters of each plant.
    pub sampler: Sampler,
    /// What stands around each plant; `None` for open ground.
    pub surroundings: Option<Arc<Surroundings>>,
    /// Strokes and freezes that steer the growth of each plant; `None` for none.
    pub guides: Option<Arc<Guides>>,
    /// Ground and resources the roots grow in; `None` for homogeneous soil.
    pub soil: Option<Arc<arbrume_gen::Soil>>,
}

/// Thumbnails to write next to the plants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Thumb {
    /// Width and height in pixels.
    pub size: u32,
    /// File format.
    pub format: ThumbFormat,
}

/// Everything to generate.
#[derive(Debug, Clone)]
pub struct Batch {
    /// Output directory from the config file.
    pub out: Option<PathBuf>,
    /// Levels of detail per plant, at least 1.
    pub lods: u32,
    /// Whether the config asks for a manifest.
    pub manifest: bool,
    /// Thumbnails, if any.
    pub thumb: Option<Thumb>,
    /// Frames of the growth sequence written for each plant; 0 writes the plant only.
    pub growth_frames: u16,
    /// ML annotations written next to each plant.
    pub annotations: AnnotationSet,
    /// Levels of detail, wind and billboard.
    pub lod: LodConfig,
    /// The species to generate.
    pub entries: Vec<Entry>,
    /// Random plants to generate: their sampler and their number.
    pub random: Option<(RandomSampler, u32)>,
    /// Procedural textures, when the config file or the command line chooses.
    pub textures: Option<TextureChoice>,
    /// How branches are joined, when the config file or the command line chooses.
    pub junctions: Option<JunctionChoice>,
    /// The plants of the stand of the config file, grown together.
    pub stand: Vec<StandPlant>,
    /// Whether to write the whole stand as one file too.
    pub stand_file: bool,
    /// Snow on every plant, when the config file or the command line gives some.
    pub snow: Option<Snow>,
}

/// What `--junctions` asks for (docs/junctions.md).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum JunctionChoice {
    /// A branch starts inside its parent with a flared collar: fast, not watertight.
    TierA,
    /// A branch is stitched into a hole in its parent: one closed bark surface.
    TierB,
}

impl From<JunctionChoice> for Junctions {
    fn from(choice: JunctionChoice) -> Self {
        match choice {
            JunctionChoice::TierA => Self::TierA,
            JunctionChoice::TierB => Self::TierB,
        }
    }
}

/// Top level of a batch config file.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfigFile {
    out: Option<PathBuf>,
    seed: Option<u64>,
    quality: Option<f32>,
    lods: Option<u32>,
    #[serde(default)]
    manifest: bool,
    thumb: Option<u32>,
    thumb_format: Option<ThumbFormat>,
    age: Option<Distribution>,
    scale: Option<Distribution>,
    #[serde(default)]
    growth_frames: u16,
    #[serde(default)]
    annotations: AnnotationSet,
    #[serde(default)]
    lod: LodFile,
    surroundings: Option<Surroundings>,
    textures: Option<TextureChoice>,
    junctions: Option<JunctionChoice>,
    #[serde(default)]
    species: Vec<EntryFile>,
    #[serde(default)]
    stand: Vec<StandFile>,
    #[serde(default)]
    stand_file: bool,
    snow: Option<Snow>,
}

/// One `[[stand]]` entry of a config file: a plant of the stand.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StandFile {
    /// Preset name, pack species or species file, relative to the config file.
    pub species: String,
    /// Where the plant stands, in meters.
    pub position: [f32; 3],
    /// Number of growth cycles.
    pub age: u16,
    /// Seed of the plant.
    pub seed: u64,
    /// Scale factor, 1 by default.
    pub scale: Option<f32>,
    /// Label in file names, the species label by default.
    pub name: Option<String>,
}

/// One `[[species]]` entry of a batch config file.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct EntryFile {
    preset: Option<String>,
    path: Option<String>,
    name: Option<String>,
    count: u32,
    seed: Option<u64>,
    quality: Option<f32>,
    age: Option<Distribution>,
    scale: Option<Distribution>,
    #[serde(default)]
    overrides: toml::Table,
    surroundings: Option<Surroundings>,
}

/// Defaults applied to the entries of a batch.
#[derive(Debug, Clone, Copy)]
pub struct Defaults {
    /// Base seed.
    pub seed: u64,
    /// Mesh quality.
    pub quality: f32,
    /// Age distribution.
    pub age: Distribution,
    /// Scale distribution.
    pub scale: Distribution,
}

impl Default for Defaults {
    /// Seed 0, quality 1, the default age of `GenParams`, scale 1.
    fn default() -> Self {
        Self {
            seed: 0,
            quality: 1.0,
            age: Distribution::Fixed(f32::from(GenParams::default().age)),
            scale: Distribution::Fixed(1.0),
        }
    }
}

/// Builds the entry of `source` and checks its sampler.
pub fn entry(
    source: &SpeciesSource,
    overrides: &toml::Table,
    count: u32,
    sampler: Sampler,
) -> Result<Entry, CliError> {
    let mut species = species_with_overrides(&source.text, overrides)
        .map_err(|error| CliError::usage(format!("species `{}`: {error}", source.label)))?;
    species.asset_dir.clone_from(&source.asset_dir);
    sampler
        .validate()
        .map_err(|error| CliError::usage(format!("species `{}`: {error}", source.label)))?;
    Ok(Entry {
        label: source.label.clone(),
        species,
        count,
        sampler,
        surroundings: None,
        guides: None,
        soil: None,
    })
}

/// Reads and checks the surroundings file at `path`.
pub fn load_surroundings(path: &Path) -> Result<Arc<Surroundings>, CliError> {
    let text = std::fs::read_to_string(path)
        .map_err(|error| CliError::usage(format!("{}: {error}", path.display())))?;
    let surroundings: Surroundings = toml::from_str(&text)
        .map_err(|error| CliError::usage(format!("{}: {error}", path.display())))?;
    checked(surroundings).map_err(|error| CliError::usage(format!("{}: {error}", path.display())))
}

/// Reads and checks the guides file (JSON) at `path`.
pub fn load_guides(path: &Path) -> Result<Arc<Guides>, CliError> {
    let fail = |error: String| CliError::usage(format!("{}: {error}", path.display()));
    let text = std::fs::read_to_string(path).map_err(|error| fail(error.to_string()))?;
    let guides: Guides = serde_json::from_str(&text).map_err(|error| fail(error.to_string()))?;
    guides.validate().map_err(fail)?;
    Ok(Arc::new(guides))
}

/// `surroundings` once validated.
fn checked(surroundings: Surroundings) -> Result<Arc<Surroundings>, String> {
    surroundings.validate()?;
    Ok(Arc::new(surroundings))
}

/// Reads the batch config file at `path`.
pub fn load(path: &Path) -> Result<Batch, CliError> {
    let text = std::fs::read_to_string(path)
        .map_err(|error| CliError::usage(format!("{}: {error}", path.display())))?;
    let file: ConfigFile = toml::from_str(&text)
        .map_err(|error| CliError::usage(format!("{}: {error}", path.display())))?;
    let base = path.parent().unwrap_or_else(|| Path::new(""));
    let fallback = Defaults::default();
    let defaults = Defaults {
        seed: file.seed.unwrap_or(fallback.seed),
        quality: file.quality.unwrap_or(fallback.quality),
        age: file.age.unwrap_or(fallback.age),
        scale: file.scale.unwrap_or(fallback.scale),
    };
    let shared = file
        .surroundings
        .map(checked)
        .transpose()
        .map_err(|error| CliError::usage(format!("surroundings: {error}")))?;
    let mut entries = file
        .species
        .iter()
        .map(|entry| load_entry(entry, base, &defaults))
        .collect::<Result<Vec<_>, _>>()?;
    for entry in &mut entries {
        if entry.surroundings.is_none() {
            entry.surroundings.clone_from(&shared);
        }
    }
    if let Some(snow) = &file.snow {
        snow.validate()
            .map_err(|reason| CliError::usage(format!("snow: {reason}")))?;
    }
    let lods = file.lods.unwrap_or(1);
    check_batch(&entries, lods)?;
    let stand = load_stand(&file.stand, base, defaults.quality, shared.as_ref())?;
    Ok(Batch {
        out: file.out.map(|out| base.join(out)),
        lods,
        manifest: file.manifest,
        thumb: file.thumb.map(|size| Thumb {
            size,
            format: file.thumb_format.unwrap_or(ThumbFormat::Jpg),
        }),
        growth_frames: file.growth_frames,
        annotations: file.annotations,
        lod: file.lod.config(),
        entries,
        random: None,
        textures: file.textures,
        junctions: file.junctions,
        stand,
        stand_file: file.stand_file,
        snow: file.snow,
    })
}

fn load_entry(file: &EntryFile, base: &Path, defaults: &Defaults) -> Result<Entry, CliError> {
    let spec = match (&file.preset, &file.path) {
        (Some(preset), None) => preset,
        (None, Some(path)) => path,
        _ => {
            return Err(CliError::usage(
                "each [[species]] needs one of `preset` or `path`",
            ));
        }
    };
    let known = arbrume_gen::preset_toml(spec).is_some() || split_species_id(spec).is_some();
    if file.preset.is_some() && !known {
        return Err(CliError::usage(format!("no preset `{spec}`")));
    }
    let mut source = resolve(spec, base)?;
    if let Some(name) = &file.name {
        source.label = sanitize(name);
    }
    let sampler = Sampler {
        seed: file.seed.unwrap_or(defaults.seed),
        age: file.age.unwrap_or(defaults.age),
        scale: file.scale.unwrap_or(defaults.scale),
        quality: file.quality.unwrap_or(defaults.quality),
    };
    let mut entry = entry(&source, &file.overrides, file.count, sampler)?;
    entry.surroundings = file
        .surroundings
        .clone()
        .map(checked)
        .transpose()
        .map_err(|error| CliError::usage(format!("species `{}`: {error}", entry.label)))?;
    Ok(entry)
}

/// Checks that labels are unique and that `lods` is at least 1.
pub fn check_batch(entries: &[Entry], lods: u32) -> Result<(), CliError> {
    if lods == 0 {
        return Err(CliError::usage("lods must be at least 1"));
    }
    let mut labels = BTreeSet::new();
    for entry in entries {
        if !labels.insert(entry.label.as_str()) {
            return Err(CliError::usage(format!(
                "two species are labelled `{}`; set `name` on one of them",
                entry.label
            )));
        }
    }
    Ok(())
}
